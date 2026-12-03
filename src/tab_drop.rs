use crate::*;
use ring::aead::{Aad, LessSafeKey, Nonce};
use ring::rand::{SecureRandom, SystemRandom};
use serde::{Deserialize, Serialize};
use std::io::Write;
use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
use std::time::Duration;
use windows::Win32::System::DataExchange::COPYDATASTRUCT;
use windows::Win32::System::Threading::{
    CreateEventW, OpenEventW, SetEvent, WaitForMultipleObjects, EVENT_MODIFY_STATE,
};

const DROP: usize = 0x534c5442;
const DOMAIN: &[u8] = b"Silune tab drop v1";
const MAX: usize = tab_window::MAX_PACKET + 1024;

pub(super) unsafe fn target(owner: HWND, screen: POINT) -> Option<HWND> {
    // Use the top visible desktop child so the transparent drag card and WebView children
    // do not obscure the browser underneath. Other applications occlude Silune normally.
    let desktop = GetDesktopWindow();
    let mut pt = screen;
    ScreenToClient(desktop, &mut pt).ok().ok()?;
    let hit = ChildWindowFromPointEx(desktop, pt, CWP_SKIPINVISIBLE | CWP_SKIPTRANSPARENT);
    (hit != owner && quit::is_peer(hit)).then_some(hit)
}

fn cipher(app: &App) -> Option<LessSafeKey> {
    match &app.private_folder {
        Some(folder) => private_window::Directory::tab_cipher(folder),
        None => external_links::delivery_cipher(&app.library, DOMAIN),
    }
}

pub(super) fn scope(app: &App, target: usize) -> Vec<u8> {
    // Private siblings share the WebView directory. Other private sessions and isolated
    // Spaces must not receive even the URL or the tab's navigation history.
    let private = app
        .private_folder
        .as_ref()
        .and_then(|p| p.file_name())
        .and_then(|p| p.to_str())
        .unwrap_or("");
    format!(
        "{target}:{}:{}:{private}",
        app.spaces.profile, app.spaces.store
    )
    .into_bytes()
}

#[derive(Serialize, Deserialize)]
struct DropPacket<T> {
    tab: T,
    receipt: u128,
    point: [i32; 2],
}

fn event_name(receipt: u128, accepted: bool) -> Vec<u16> {
    wide(&format!(
        "Local\\Silune.TabDrop.{receipt:032x}.{}",
        u8::from(accepted)
    ))
}

pub(super) enum Receipt {
    NewWindow,
    Peer(u128),
}

impl Receipt {
    pub(super) fn is_peer(&self) -> bool {
        matches!(self, Self::Peer(_))
    }
    pub(super) fn finish(self, accepted: bool) -> Result<()> {
        match self {
            Self::NewWindow => {
                let mut out = std::io::stdout().lock();
                out.write_all(if accepted { tab_window::ACK } else { b"TABNO" })
                    .and_then(|_| out.flush())
                    .map_err(|e| Error::new(E_FAIL, e.to_string()))
            }
            Self::Peer(receipt) => unsafe {
                let name = event_name(receipt, accepted);
                let handle = OpenEventW(EVENT_MODIFY_STATE, false, PCWSTR(name.as_ptr()))?;
                let _owner = OwnedHandle::from_raw_handle(handle.0);
                SetEvent(handle)
            },
        }
    }
}

pub(super) struct Delivery {
    target: usize,
    cipher: LessSafeKey,
    scope: Vec<u8>,
    point: [i32; 2],
    receipt: u128,
    events: [OwnedHandle; 2],
}
impl Delivery {
    pub(super) unsafe fn new(app: &App, hwnd: HWND, point: POINT) -> Result<Self> {
        let receipt = CoCreateGuid()?.to_u128();
        let event = |accepted| -> Result<OwnedHandle> {
            let handle = CreateEventW(
                None,
                true,
                false,
                PCWSTR(event_name(receipt, accepted).as_ptr()),
            )?;
            Ok(OwnedHandle::from_raw_handle(handle.0))
        };
        let target = hwnd.0 as usize;
        let mut pid = 0;
        GetWindowThreadProcessId(hwnd, Some(&mut pid));
        let _ = AllowSetForegroundWindow(pid);
        Ok(Self {
            target,
            cipher: cipher(app).ok_or_else(|| Error::from(E_FAIL))?,
            scope: scope(app, target),
            point: [point.x, point.y],
            receipt,
            events: [event(true)?, event(false)?],
        })
    }
    pub(super) fn send(&self, tab: &tab_window::Arrival) -> bool {
        let Ok(bytes) = serde_json::to_vec(&DropPacket {
            tab,
            receipt: self.receipt,
            point: self.point,
        }) else {
            return false;
        };
        unsafe {
            send_packet(self.target, DROP, &self.cipher, &self.scope, bytes, 3000) == 1
                && WaitForMultipleObjects(
                    &self.events.each_ref().map(|e| HANDLE(e.as_raw_handle())),
                    false,
                    22_000,
                ) == WAIT_OBJECT_0
        }
    }
}

pub(super) struct Offer {
    pub hwnd: usize,
    pub hint: drop_preview::Hint,
    pub scope: Vec<u8>,
}

pub(super) fn preview_worker(app: &App) -> Option<std::sync::mpsc::Sender<Offer>> {
    let key = cipher(app)?;
    let (tx, rx) = std::sync::mpsc::channel::<Offer>();
    std::thread::Builder::new()
        .name("tab-preview".into())
        .spawn(move || {
            while let Ok(job) = rx.recv() {
                let job = rx.try_iter().last().unwrap_or(job);
                let hint = &job.hint;
                let owner = HWND(hint.owner as _);
                unsafe {
                    if !drop_preview::current_contact(owner, hint.ticket) {
                        continue;
                    }
                    let Ok(bytes) = serde_json::to_vec(hint) else {
                        continue;
                    };
                    let started = Instant::now();
                    let mut busy = false;
                    while drop_preview::current_contact(owner, hint.ticket) {
                        let result = send_packet(
                            job.hwnd,
                            drop_preview::OFFER,
                            &key,
                            &job.scope,
                            bytes.clone(),
                            50,
                        );
                        if result != 0 || !busy && started.elapsed() >= Duration::from_millis(350) {
                            let _ = PostMessageW(
                                Some(owner),
                                drop_preview::REPLY,
                                WPARAM(hint.ticket),
                                LPARAM(result as isize),
                            );
                            if result != 0 {
                                break;
                            }
                            busy = true;
                        }
                        std::thread::sleep(Duration::from_millis(if busy { 80 } else { 20 }));
                    }
                }
            }
        })
        .ok()?;
    Some(tx)
}
unsafe fn send_packet(
    target: usize,
    kind: usize,
    cipher: &LessSafeKey,
    scope: &[u8],
    mut bytes: Vec<u8>,
    timeout: u32,
) -> usize {
    let mut nonce = [0; 12];
    if bytes.len() > MAX - 28
        || SystemRandom::new().fill(&mut nonce).is_err()
        || cipher
            .seal_in_place_append_tag(
                Nonce::assume_unique_for_key(nonce),
                Aad::from(scope),
                &mut bytes,
            )
            .is_err()
    {
        return 0;
    }
    bytes.extend_from_slice(&nonce);
    let data = COPYDATASTRUCT {
        dwData: kind,
        cbData: bytes.len() as u32,
        lpData: bytes.as_mut_ptr().cast(),
    };
    let mut matched = 0;
    unsafe {
        let delivered = SendMessageTimeoutW(
            HWND(target as _),
            WM_COPYDATA,
            WPARAM(0),
            LPARAM(&raw const data as isize),
            SMTO_ABORTIFHUNG | SMTO_BLOCK,
            timeout,
            Some(&mut matched),
        );
        if delivered.0 != 0 {
            matched
        } else {
            0
        }
    }
}

pub(super) unsafe fn receive(data: LPARAM) -> Option<LRESULT> {
    let packet = (data.0 as *const COPYDATASTRUCT).as_ref()?;
    if !matches!(packet.dwData, DROP | drop_preview::OFFER) {
        return None;
    }
    if packet.lpData.is_null() || !(28..=MAX).contains(&(packet.cbData as usize)) {
        return Some(LRESULT(0));
    }
    let accepted = APP.with(|cell| -> Option<usize> {
        let mut state = cell.try_borrow_mut().ok()?;
        let app = state.as_mut()?;
        if app.quick_window
            || app.tabs.is_empty()
            || app.arrival_ack.is_some()
            || app.close_after_departure
            || app.test_session.is_some()
        {
            return None;
        }
        let wire = std::slice::from_raw_parts(packet.lpData.cast::<u8>(), packet.cbData as usize);
        let (bytes, nonce) = wire.split_at(wire.len() - 12);
        let mut bytes = bytes.to_vec();
        let key = cipher(app)?;
        let plain = match key.open_in_place(
            Nonce::try_assume_unique_for_key(nonce).ok()?,
            Aad::from(scope(app, app.hwnd.0 as usize)),
            &mut bytes,
        ) {
            Ok(bytes) => bytes,
            Err(_) if packet.dwData == drop_preview::OFFER => return Some(drop_preview::SCOPE),
            Err(_) => return None,
        };
        if packet.dwData == drop_preview::OFFER {
            let hint = serde_json::from_slice(plain).ok()?;
            return Some(app.begin_peer_preview(hint));
        }
        let offer: DropPacket<tab_window::Arrival> = serde_json::from_slice(plain).ok()?;
        if !offer.tab.valid() {
            return None;
        }
        let point = POINT {
            x: offer.point[0],
            y: offer.point[1],
        };
        let index = app.received_index(point, offer.tab.pinned);
        offer
            .tab
            .insert(app, Some(index), Receipt::Peer(offer.receipt))
            .ok()?;
        let _ = SetForegroundWindow(app.hwnd);
        Some(1)
    });
    Some(LRESULT(accepted.unwrap_or(0) as isize))
}
