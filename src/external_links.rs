use crate::*;
use rusqlite::{Connection, OptionalExtension};
use windows::Win32::System::DataExchange::COPYDATASTRUCT;

const ROUTED_LINK: usize = 0x41524c32;
const MAX_PACKET: usize = 65_536;
const MATCH_LINK: usize = 0x41524c31;
const FIND_INTERNAL: usize = 0x53494c31;
const JOIN_INTERNAL: usize = 0x53494c32;
const COMPACT_CARD: usize = 0x53494c33;
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Item {
    Compact,
    Reuse,
}
impl Item {
    fn key(self) -> &'static str {
        match self {
            Self::Compact => "external_compact",
            Self::Reuse => "external_reuse",
        }
    }
    pub fn label(self) -> &'static str {
        match self {
            Self::Compact => "Open links from other apps in a small window",
            Self::Reuse => "Go to a tab that has the page",
        }
    }
    pub fn value(self, app: &App) -> components::Value {
        components::Value::Toggle(read(&app.library, self).unwrap_or(false))
    }
    pub unsafe fn activate(self, app: &App) -> Result<()> {
        let next = !read(&app.library, self).map_err(spaces::database_error)?;
        app.library
            .execute(
                "INSERT OR REPLACE INTO desktop_settings VALUES(?,?)",
                rusqlite::params![self.key(), next],
            )
            .map_err(spaces::database_error)?;
        app.invalidate();
        Ok(())
    }
}
fn read(db: &Connection, which: Item) -> rusqlite::Result<bool> {
    db.query_row(
        "SELECT value FROM desktop_settings WHERE key=?",
        [which.key()],
        |r| r.get::<_, bool>(0),
    )
    .optional()
    .map(|v| v.unwrap_or(false))
}
fn local_key(db: &Connection) -> rusqlite::Result<ring::hmac::Key> {
    let key: Vec<u8> =
        db.query_row("SELECT salt FROM external_link_scope WHERE id=1", [], |r| {
            r.get(0)
        })?;
    Ok(ring::hmac::Key::new(ring::hmac::HMAC_SHA256, &key))
}
fn signature(key: &ring::hmac::Key, url: &str) -> [u8; 32] {
    let mac = ring::hmac::sign(key, url.as_bytes());
    mac.as_ref().try_into().expect("SHA-256 produces 32 bytes")
}
// The HWND class is shared across installations. Encrypt delivery with a domain-separated
// key from the common data folder so an unrelated receiver never sees a browsing address.
pub(super) fn delivery_cipher(db: &Connection, domain: &[u8]) -> Option<ring::aead::LessSafeKey> {
    use ring::aead::{LessSafeKey, UnboundKey, AES_256_GCM};
    let key = local_key(db).ok()?;
    let derived = ring::hmac::sign(&key, domain);
    Some(LessSafeKey::new(
        UnboundKey::new(&AES_256_GCM, derived.as_ref()).ok()?,
    ))
}
pub(super) unsafe fn deliver_route(
    db: &Connection,
    skip: Option<HWND>,
    space: i64,
    url: &str,
) -> bool {
    use ring::{
        aead::{Aad, Nonce},
        rand::{SecureRandom, SystemRandom},
    };
    if url.len() > MAX_PACKET - 36 || shield::host(url).is_none() {
        return false;
    }
    let Some(cipher) = delivery_cipher(db, b"Aeris route delivery v1") else {
        return false;
    };
    let mut nonce = [0; 12];
    if SystemRandom::new().fill(&mut nonce).is_err() {
        return false;
    }
    let mut payload = space.to_le_bytes().to_vec();
    payload.extend_from_slice(url.as_bytes());
    if cipher
        .seal_in_place_append_tag(
            Nonce::assume_unique_for_key(nonce),
            Aad::empty(),
            &mut payload,
        )
        .is_err()
    {
        return false;
    }
    let mut packet = nonce.to_vec();
    packet.extend_from_slice(&payload);
    send_to_peer(ROUTED_LINK, &packet, skip)
}
fn internal_signature(key: &ring::hmac::Key, app: &App, page: &str, join: bool) -> [u8; 32] {
    signature(
        key,
        &format!(
            "Silune internal tab v1|{}|{}|{join}|{page}",
            app.spaces.profile, app.spaces.id
        ),
    )
}
fn compact_signature(key: &ring::hmac::Key, app: &App, hwnd: HWND, command: u8) -> [u8; 32] {
    signature(
        key,
        &format!(
            "Silune compact card v1|{}|{}|{}|{command}",
            app.spaces.profile, app.spaces.id, hwnd.0 as usize
        ),
    )
}

pub(crate) unsafe fn compact_peer(app: &App, hwnd: HWND, command: u8) -> bool {
    if app.private_folder.is_some()
        || GetDlgItem(Some(hwnd), compact_window::BUTTON_ID as i32).is_err()
    {
        return false;
    }
    let Ok(key) = local_key(&app.library) else {
        return false;
    };
    let mut packet = [0u8; 33];
    packet[0] = command;
    packet[1..].copy_from_slice(&compact_signature(&key, app, hwnd, command));
    send_to_window(hwnd, COMPACT_CARD, &packet)
}

pub(crate) unsafe fn internal_peer(app: &App, hwnd: HWND, page: &str, join: bool) -> bool {
    let Ok(key) = local_key(&app.library) else {
        return false;
    };
    let packet = internal_signature(&key, app, page, join);
    send_to_window(
        hwnd,
        if join { JOIN_INTERNAL } else { FIND_INTERNAL },
        &packet,
    )
}

unsafe fn send_to_window(hwnd: HWND, kind: usize, packet: &[u8]) -> bool {
    let data = COPYDATASTRUCT {
        dwData: kind,
        cbData: packet.len() as u32,
        lpData: packet.as_ptr() as *mut _,
    };
    let mut found = 0;
    SendMessageTimeoutW(
        hwnd,
        WM_COPYDATA,
        WPARAM(0),
        LPARAM(&raw const data as isize),
        SMTO_ABORTIFHUNG | SMTO_BLOCK,
        150,
        Some(&mut found),
    )
    .0 != 0
        && found == 1
}
fn accept_route(app: &App, packet: &[u8]) -> Option<()> {
    use ring::aead::{Aad, Nonce};
    if !(36..=MAX_PACKET).contains(&packet.len()) || app.quick_window || app.tabs.len() >= 32 {
        return None;
    }
    let mut body = packet[12..].to_vec();
    let plain = delivery_cipher(&app.library, b"Aeris route delivery v1")?
        .open_in_place(
            Nonce::try_assume_unique_for_key(&packet[..12]).ok()?,
            Aad::empty(),
            &mut body,
        )
        .ok()?;
    let space = i64::from_le_bytes(plain.get(..8)?.try_into().ok()?);
    let url = std::str::from_utf8(plain.get(8..)?).ok()?;
    if space != app.spaces.id || shield::host(url).is_none() {
        return None;
    }
    emit(app.hwnd, Event::ArriveInSpace(space, url.to_owned()));
    Some(())
}
unsafe fn send_to_peer(kind: usize, bytes: &[u8], skip: Option<HWND>) -> bool {
    let data = COPYDATASTRUCT {
        dwData: kind,
        cbData: bytes.len() as u32,
        lpData: bytes.as_ptr() as *mut _,
    };
    let mut after = None;
    while let Ok(hwnd) = FindWindowExW(None, after, w!("AerisPrototypeWindow"), None) {
        after = Some(hwnd);
        if Some(hwnd) == skip {
            continue;
        }
        let mut matched = 0;
        let sent = SendMessageTimeoutW(
            hwnd,
            WM_COPYDATA,
            WPARAM(0),
            LPARAM(&data as *const _ as isize),
            SMTO_ABORTIFHUNG | SMTO_BLOCK,
            250,
            Some(&mut matched),
        );
        if sent.0 != 0 && matched == 1 {
            if IsIconic(hwnd).as_bool() {
                let _ = ShowWindow(hwnd, SW_RESTORE);
            }
            let _ = SetForegroundWindow(hwnd);
            return true;
        }
    }
    false
}
pub enum Startup {
    Regular,
    Compact,
    Handled,
}
pub unsafe fn startup(args: &[String]) -> Result<Startup> {
    if args.len() != 3 || args[1] != "--open" || shield::host(&args[2]).is_none() {
        return Ok(Startup::Regular);
    }
    let db = library::open(false).map_err(spaces::database_error)?;
    let setting = |key: &str| -> Result<bool> {
        db.query_row(
            "SELECT value FROM workspace_settings WHERE key=?",
            [key],
            |r| r.get::<_, bool>(0),
        )
        .optional()
        .map(|v| v.unwrap_or(false))
        .map_err(spaces::database_error)
    };
    if setting("spaces.links")? {
        let fallback = !setting("links.ask")?;
        if let Some(space) =
            space_routes::destination(&db, &args[2], fallback).map_err(spaces::database_error)?
        {
            return Ok(if deliver_route(&db, None, space, &args[2]) {
                Startup::Handled
            } else {
                Startup::Regular
            });
        }
    }
    if read(&db, Item::Reuse).map_err(spaces::database_error)? {
        let digest = signature(&local_key(&db).map_err(spaces::database_error)?, &args[2]);
        if send_to_peer(MATCH_LINK, &digest, None) {
            return Ok(Startup::Handled);
        }
    }
    Ok(
        if read(&db, Item::Compact).map_err(spaces::database_error)? {
            Startup::Compact
        } else {
            Startup::Regular
        },
    )
}
pub unsafe fn receive(data: LPARAM) -> LRESULT {
    let Some(packet) = (data.0 as *const COPYDATASTRUCT).as_ref() else {
        return LRESULT(0);
    };
    if packet.lpData.is_null()
        || !matches!(
            (packet.dwData, packet.cbData as usize),
            (MATCH_LINK | FIND_INTERNAL | JOIN_INTERNAL, 32)
                | (COMPACT_CARD, 33)
                | (ROUTED_LINK, 36..=MAX_PACKET)
        )
    {
        return LRESULT(0);
    }
    let digest = std::slice::from_raw_parts(packet.lpData as *const u8, packet.cbData as usize);
    let matched = APP.with(|cell| {
        let Ok(app) = cell.try_borrow() else {
            return false;
        };
        let Some(app) = app
            .as_ref()
            .filter(|a| a.private_folder.is_none() && a.smoke.is_none())
        else {
            return false;
        };
        if packet.dwData == COMPACT_CARD {
            let command = digest[0];
            let Some(tab) = app.current().filter(|t| t.profile == app.spaces.profile) else {
                return false;
            };
            let Ok(key) = local_key(&app.library) else {
                return false;
            };
            if !app.quick_window
                || !matches!(command, 0 | 0x57 | 0x52 | 0x4d | 0x4f)
                || compact_signature(&key, app, app.hwnd, command) != digest[1..]
            {
                return false;
            }
            if command != 0 {
                emit(
                    app.hwnd,
                    Event::CompactCard(app.spaces.id, app.spaces.profile, tab.id, command.into()),
                );
            }
            return true;
        }
        if packet.dwData == ROUTED_LINK {
            return accept_route(app, digest).is_some();
        }
        if matches!(packet.dwData, FIND_INTERNAL | JOIN_INTERNAL) {
            let Ok(key) = local_key(&app.library) else {
                return false;
            };
            let join = packet.dwData == JOIN_INTERNAL;
            use history_panel::View;
            let archive =
                internal_signature(&key, app, View::Archived.peer_key(library::HIST), join)
                    == digest;
            let view = if archive {
                View::Archived
            } else {
                View::Visits
            };
            let Some(tab) = app.tabs.iter().find(|t| {
                t.profile == app.spaces.profile
                    && view.matches(t, app.spaces.store)
                    && (archive || internal_signature(&key, app, &t.url, join) == digest)
            }) else {
                return false;
            };
            if join {
                emit(
                    app.hwnd,
                    Event::SelectInternal(app.spaces.id, app.spaces.profile, tab.id, view),
                );
            }
            return true;
        }
        if !read(&app.library, Item::Reuse).unwrap_or(false) {
            return false;
        }
        let Ok(key) = local_key(&app.library) else {
            return false;
        };
        if let Some(tab) = app.tabs.iter().find(|t| signature(&key, &t.url) == digest) {
            emit(app.hwnd, Event::SelectExternal(app.spaces.id, tab.id));
            return true;
        }
        for (space, deck) in &app.spaces.parked {
            if let Some(tab) = deck.tabs.iter().find(|t| signature(&key, &t.url) == digest) {
                emit(app.hwnd, Event::SelectExternal(*space, tab.id));
                return true;
            }
        }
        false
    });
    LRESULT(isize::from(matched))
}
