use crate::*;
use base64::{engine::general_purpose::STANDARD, Engine};
use rusqlite::{params, Connection, OptionalExtension};
use serde_json::json;
use webview2_com::{FaviconChangedEventHandler, GetFaviconCompletedHandler};
use windows::Win32::Graphics::{Direct2D::ID2D1Bitmap1, Imaging::*};

pub(crate) const SCHEMA: &str = "
CREATE TABLE IF NOT EXISTS tab_icons(store INTEGER NOT NULL, origin TEXT NOT NULL, path TEXT NOT NULL,
    dark INTEGER NOT NULL, fingerprint BLOB NOT NULL, icon BLOB NOT NULL, PRIMARY KEY(store,origin,path,dark));
CREATE TRIGGER IF NOT EXISTS bound_tab_icons AFTER INSERT ON tab_icons BEGIN
    DELETE FROM tab_icons WHERE rowid IN (SELECT rowid FROM tab_icons WHERE store=NEW.store ORDER BY rowid DESC LIMIT -1 OFFSET 256);
END;
CREATE TABLE IF NOT EXISTS tab_icon_details(parent INTEGER PRIMARY KEY, fingerprint BLOB NOT NULL, icon BLOB NOT NULL);
CREATE TRIGGER IF NOT EXISTS discard_tab_icon_detail AFTER DELETE ON tab_icons BEGIN
    DELETE FROM tab_icon_details WHERE parent=OLD.rowid;
END;
CREATE TRIGGER IF NOT EXISTS reset_tab_icon_detail AFTER UPDATE OF fingerprint ON tab_icons BEGIN
    DELETE FROM tab_icon_details WHERE parent=NEW.rowid;
END;";

fn location(url: &str) -> Option<(String, &str)> {
    let (scheme, rest) = url.split_once("://")?;
    if !matches!(scheme, "http" | "https") {
        return None;
    }
    let clean = rest.split(['?', '#']).next()?;
    let end = clean.find('/').unwrap_or(clean.len());
    let host = clean[..end].rsplit('@').next()?.to_ascii_lowercase();
    if host.is_empty() {
        return None;
    }
    let host = host
        .strip_suffix(if scheme == "https" { ":443" } else { ":80" })
        .unwrap_or(&host);
    let path = if end == clean.len() {
        "/"
    } else {
        &clean[end..]
    };
    Some((format!("{scheme}://{host}"), path))
}

fn remember(
    db: &Connection,
    store: i64,
    url: &str,
    dark: bool,
    bytes: &[u8],
) -> rusqlite::Result<()> {
    let Some((origin, path)) = location(url) else {
        return Ok(());
    };
    let hash = ring::digest::digest(&ring::digest::SHA256, bytes);
    db.execute("INSERT INTO tab_icons(store,origin,path,dark,fingerprint,icon) VALUES(?,?,?,?,?,?)
        ON CONFLICT(store,origin,path,dark) DO UPDATE SET fingerprint=excluded.fingerprint,icon=excluded.icon
        WHERE fingerprint!=excluded.fingerprint",
        params![store,origin,path,dark,hash.as_ref(),bytes])?;
    Ok(())
}

fn lookup(db: &Connection, store: i64, url: &str, dark: bool) -> rusqlite::Result<Option<i64>> {
    let Some((origin, path)) = location(url) else {
        return Ok(None);
    };
    let exact = db.query_row("SELECT rowid FROM tab_icons WHERE store=? AND origin=? AND path=? ORDER BY dark=? DESC LIMIT 1",
        params![store,origin,path,dark], |r| r.get(0)).optional()?;
    if exact.is_some() {
        return Ok(exact);
    }
    // A host can serve unrelated apps. Prefer shared path segments, and only use
    // an unrelated page if its icon is common to the site or belongs to its root.
    let mut stmt = db.prepare_cached("SELECT rowid,path,fingerprint FROM tab_icons WHERE store=? AND origin=? ORDER BY dark=? DESC,rowid DESC")?;
    let mut rows = stmt.query(params![store, origin, dark])?;
    let mut paths = std::collections::HashSet::new();
    let mut hashes = std::collections::HashSet::new();
    let mut best = None;
    while let Some(row) = rows.next()? {
        let candidate: String = row.get(1)?;
        if !paths.insert(candidate.clone()) {
            continue;
        }
        hashes.insert(row.get::<_, Vec<u8>>(2)?);
        let overlap = path
            .split('/')
            .filter(|s| !s.is_empty())
            .zip(candidate.split('/').filter(|s| !s.is_empty()))
            .take_while(|(a, b)| a == b)
            .count();
        let score = (overlap, candidate == "/");
        if best.as_ref().is_none_or(|(previous, _)| score > *previous) {
            best = Some((score, row.get::<_, i64>(0)?));
        }
    }
    match best {
        Some(((depth, root), id)) if depth > 0 || root || hashes.len() == 1 => Ok(Some(id)),
        _ => Ok(None),
    }
}

#[derive(Default)]
pub(crate) struct Artwork {
    pub compact: Option<ID2D1Bitmap1>,
    detail: Option<ID2D1Bitmap1>,
}

impl Artwork {
    pub(crate) unsafe fn for_pixels(&self, needed: f32) -> Option<&ID2D1Bitmap1> {
        if let Some(compact) = &self.compact {
            let size = compact.GetPixelSize();
            if size.width.min(size.height) >= needed.ceil() as u32 {
                return Some(compact);
            }
        }
        self.detail.as_ref().or(self.compact.as_ref())
    }
}

unsafe fn decode_bytes(graphics: &Graphics, bytes: &[u8]) -> Option<ID2D1Bitmap1> {
    let stream = windows::Win32::UI::Shell::SHCreateMemStream(Some(bytes))?;
    decode(graphics, &stream).ok()
}

pub(crate) fn list_icon(
    db: &Connection,
    store: i64,
    url: &str,
    dark: bool,
    pixels: i32,
) -> Option<HICON> {
    let id = lookup(db, store, url, dark).ok().flatten()?;
    let png: Vec<u8> = db
        .query_row("SELECT icon FROM tab_icons WHERE rowid=?", [id], |r| {
            r.get(0)
        })
        .ok()?;
    unsafe { CreateIconFromResourceEx(&png, true, 0x30000, pixels, pixels, LR_DEFAULTCOLOR).ok() }
}

pub(crate) unsafe fn cached(
    db: &Connection,
    graphics: &Graphics,
    store: i64,
    url: &str,
    dark: bool,
) -> Artwork {
    let Some(id) = lookup(db, store, url, dark).ok().flatten() else {
        return Artwork::default();
    };
    db.query_row("SELECT t.icon,d.icon FROM tab_icons t LEFT JOIN tab_icon_details d ON d.parent=t.rowid WHERE t.rowid=?", [id], |row| {
        let bytes:Vec<u8> = row.get(0)?;
        let detail:Option<Vec<u8>> = row.get(1)?;
        Ok(Artwork {compact:decode_bytes(graphics,&bytes),detail:detail.and_then(|v|decode_bytes(graphics,&v))})
    }).unwrap_or_default()
}

pub(crate) unsafe fn listen(web: &ICoreWebView2, owner: HWND, id: u64) -> Result<()> {
    if let Ok(view) = web.cast::<ICoreWebView2_15>() {
        let mut token = 0;
        view.add_FaviconChanged(
            &FaviconChangedEventHandler::create(Box::new(move |_, _| {
                emit(owner, Event::IconChanged(id));
                Ok(())
            })),
            &mut token,
        )?;
    }
    Ok(())
}

#[derive(Clone)]
pub(crate) struct Detail {
    id: u64,
    generation: u64,
    url: String,
    uri: String,
    dark: bool,
    compact_pixels: u32,
    fingerprint: Vec<u8>,
}

unsafe fn request_detail(web: &ICoreWebView2, owner: HWND, site: Detail) -> Result<()> {
    let page = web.clone();
    page_capture::command(web, w!("Page.getFrameTree"), json!({}), move |reply| {
        let Some(frame) = reply
            .ok()
            .and_then(|tree| tree["frameTree"]["frame"]["id"].as_str().map(str::to_owned))
        else {
            return Ok(());
        };
        let target = page.clone();
        let site = site.clone();
        page_capture::command(
            &page,
            w!("Page.createIsolatedWorld"),
            json!({"frameId":frame,"worldName":"SiluneFavicons"}),
            move |reply| {
                let Some(world) = reply
                    .ok()
                    .and_then(|context| context["executionContextId"].as_i64())
                else {
                    return Ok(());
                };
                let script=format!("(()=>{{if(location.href!=={})return null;const SILUNE_ICON_URI={};const SILUNE_ICON_MIN={};return {}\n}})()", json!(site.url),json!(site.uri),site.compact_pixels,include_str!("../target/web/favicon-detail.js"));
                let site = site.clone();
                page_capture::command(
                    &target,
                    w!("Runtime.evaluate"),
                    json!({"contextId":world,"expression":script,"returnByValue":true,"awaitPromise":true}),
                    move |reply| {
                        if let Ok(value) = reply {
                            if let Some(encoded) = value["result"]["value"]
                                .as_str()
                                .and_then(|s| s.strip_prefix("data:image/png;base64,"))
                                .filter(|s| s.len() <= 80_000)
                            {
                                if let Ok(bytes) = STANDARD.decode(encoded) {
                                    emit(owner, Event::IconDetail(site.clone(), bytes));
                                }
                            }
                        }
                        Ok(())
                    },
                )
            },
        )
    })
}

impl App {
    pub(crate) unsafe fn tab_with_icon(&self, id: u64, url: String) -> Tab {
        let icon = cached(
            &self.library,
            &self.graphics,
            self.spaces.store,
            &url,
            self.preferences.dark,
        );
        let mut tab = Tab::new(id, url, self.spaces.profile);
        tab.history_store.set(self.spaces.store);
        tab.icon = icon;
        tab
    }
    pub(crate) unsafe fn request_icon(&self, id: u64) -> Result<()> {
        let Some(tab) = self.pages().find(|t| t.id == id) else {
            return Ok(());
        };
        let Some(view) = tab
            .web
            .as_ref()
            .and_then(|w| w.cast::<ICoreWebView2_15>().ok())
        else {
            return Ok(());
        };
        let uri = browser::take_string(|p| view.FaviconUri(p))?;
        let generation = tab.generation;
        let owner = self.hwnd;
        let dark = self.preferences.dark;
        if uri.is_empty() {
            emit(owner, Event::Icon(id, generation, dark, uri, None));
            return Ok(());
        }
        view.GetFavicon(
            COREWEBVIEW2_FAVICON_IMAGE_FORMAT_PNG,
            &GetFaviconCompletedHandler::create(Box::new(move |r, image| {
                emit(
                    owner,
                    Event::Icon(id, generation, dark, uri.clone(), r.ok().and(image)),
                );
                Ok(())
            })),
        )
    }
    pub(crate) unsafe fn receive_icon(
        &mut self,
        id: u64,
        generation: u64,
        uri: &str,
        image: Option<IStream>,
    ) -> Result<()> {
        let Some(view) = self
            .pages()
            .find(|t| t.id == id && t.generation == generation)
            .and_then(|t| t.web.as_ref())
            .and_then(|w| w.cast::<ICoreWebView2_15>().ok())
        else {
            return Ok(());
        };
        if browser::take_string(|p| view.FaviconUri(p))? != uri {
            return Ok(());
        }
        let Some(image) = image else { return Ok(()) };
        let Some(bytes) = home_folder::icon_bytes(&image) else {
            return Ok(());
        };
        let Ok(bitmap) = decode(&self.graphics, &image) else {
            return Ok(());
        };
        let Some(tab) = self.pages().find(|t| t.id == id) else {
            return Ok(());
        };
        let url = tab.url.clone();
        if browser::take_string(|p| view.Source(p))? != url {
            return Ok(());
        }
        let store = tab.history_store.get();
        let profile = tab.profile;
        let dark = self.preferences.dark;
        let mut detail = None;
        if self.private_folder.is_none() {
            remember(&self.library, store, &url, dark, &bytes).map_err(spaces::database_error)?;
            if let Some((origin, path)) = location(&url) {
                let cached:Option<Vec<u8>>=self.library.query_row("SELECT d.icon FROM tab_icons t JOIN tab_icon_details d ON d.parent=t.rowid WHERE t.store=? AND t.origin=? AND t.path=? AND t.dark=?", params![store,origin,path,dark], |r|r.get(0)).optional().map_err(spaces::database_error)?;
                detail = cached
                    .as_deref()
                    .and_then(|v| decode_bytes(&self.graphics, v));
                if self.home_tiles.iter().any(|s| s.url == url) && store == self.spaces.profile {
                    self.library.execute("INSERT INTO home_favicons VALUES(?,?,?) ON CONFLICT(profile,url) DO UPDATE SET icon=excluded.icon WHERE icon!=excluded.icon",params![profile,url,cached.as_deref().unwrap_or(&bytes)]).map_err(spaces::database_error)?;
                }
            }
        }
        let size = bitmap.GetPixelSize();
        if detail.is_none() && size.width.min(size.height) < 96 && location(&url).is_some() {
            let site = Detail {
                id,
                generation,
                url,
                uri: uri.to_owned(),
                dark,
                compact_pixels: size.width.min(size.height),
                fingerprint: ring::digest::digest(&ring::digest::SHA256, &bytes)
                    .as_ref()
                    .to_vec(),
            };
            let _ = request_detail(&view.cast()?, self.hwnd, site);
        }
        if let Some(tab) = self
            .tabs
            .iter_mut()
            .chain(self.side_panel.iter_mut())
            .chain(self.assistant_tabs.iter_mut())
            .chain(self.peek.iter_mut().map(|p| &mut p.page))
            .chain(self.spaces.parked.values_mut().flat_map(|d| d.pages_mut()))
            .find(|t| t.id == id)
        {
            tab.icon = Artwork {
                compact: Some(bitmap),
                detail,
            };
        }
        self.invalidate();
        Ok(())
    }

    pub(crate) unsafe fn receive_icon_detail(&mut self, site: Detail, bytes: &[u8]) -> Result<()> {
        let Some(tab) = self.pages().find(|t| {
            t.id == site.id
                && t.generation == site.generation
                && t.url == site.url
                && self.preferences.dark == site.dark
        }) else {
            return Ok(());
        };
        let Some(view) = tab
            .web
            .as_ref()
            .and_then(|w| w.cast::<ICoreWebView2_15>().ok())
        else {
            return Ok(());
        };
        if browser::take_string(|p| view.FaviconUri(p))? != site.uri
            || browser::take_string(|p| view.Source(p))? != site.url
        {
            return Ok(());
        }
        let Some(dim) = bytes
            .get(16..24)
            .filter(|_| bytes.starts_with(b"\x89PNG\r\n\x1a\n\x00\x00\x00\x0dIHDR"))
        else {
            return Ok(());
        };
        let w = u32::from_be_bytes(dim[..4].try_into().unwrap());
        let h = u32::from_be_bytes(dim[4..].try_into().unwrap());
        if w.max(h) > 96 || w.min(h) <= site.compact_pixels {
            return Ok(());
        };
        let Some(bitmap) = decode_bytes(&self.graphics, bytes) else {
            return Ok(());
        };
        let store = tab.history_store.get();
        let profile = tab.profile;
        if self.private_folder.is_none() {
            let Some((origin, path)) = location(&site.url) else {
                return Ok(());
            };
            let hash = ring::digest::digest(&ring::digest::SHA256, bytes);
            // Attach only to the same compact icon. History may have been cleared while the image loaded.
            let changed=self.library.execute("INSERT INTO tab_icon_details(parent,fingerprint,icon)
                SELECT rowid,?,? FROM tab_icons WHERE store=? AND origin=? AND path=? AND dark=? AND fingerprint=?
                ON CONFLICT(parent) DO UPDATE SET fingerprint=excluded.fingerprint,icon=excluded.icon WHERE fingerprint!=excluded.fingerprint",params![hash.as_ref(),bytes,store,origin,path,site.dark,site.fingerprint]).map_err(spaces::database_error)?;
            if changed > 0 {
                self.library
                    .execute(
                        "UPDATE library_revision SET revision=revision+1 WHERE id=1",
                        [],
                    )
                    .map_err(spaces::database_error)?;
                if store == self.spaces.profile && self.home_tiles.iter().any(|t| t.url == site.url)
                {
                    self.library
                        .execute(
                            "UPDATE home_favicons SET icon=? WHERE profile=? AND url=?",
                            params![bytes, profile, site.url],
                        )
                        .map_err(spaces::database_error)?;
                    self.home_tile_icons
                        .insert((profile, site.url.clone()), bitmap.clone());
                }
            }
        }
        if let Some(tab) = self
            .tabs
            .iter_mut()
            .chain(self.side_panel.iter_mut())
            .chain(self.assistant_tabs.iter_mut())
            .chain(self.peek.iter_mut().map(|p| &mut p.page))
            .chain(self.spaces.parked.values_mut().flat_map(|d| d.pages_mut()))
            .find(|t| t.id == site.id)
        {
            tab.icon.detail = Some(bitmap);
        }
        self.invalidate();
        Ok(())
    }
}

pub(crate) unsafe fn decode(graphics: &Graphics, source: &IStream) -> Result<ID2D1Bitmap1> {
    source.Seek(0, STREAM_SEEK_SET, None)?;
    let factory: IWICImagingFactory =
        CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER)?;
    let decoder =
        factory.CreateDecoderFromStream(source, std::ptr::null(), WICDecodeMetadataCacheOnLoad)?;
    let frame = decoder.GetFrame(0)?;
    let (mut w, mut h) = (0, 0);
    frame.GetSize(&mut w, &mut h)?;
    if w == 0 || h == 0 {
        return Err(Error::from(E_INVALIDARG));
    }
    let scale = (96. / f64::from(w.max(h))).min(1.);
    let scaled = factory.CreateBitmapScaler()?;
    scaled.Initialize(
        &frame,
        (f64::from(w) * scale).round().max(1.) as u32,
        (f64::from(h) * scale).round().max(1.) as u32,
        WICBitmapInterpolationModeFant,
    )?;
    let converter = factory.CreateFormatConverter()?;
    converter.Initialize(
        &scaled,
        &GUID_WICPixelFormat32bppPBGRA,
        WICBitmapDitherTypeNone,
        None,
        0.,
        WICBitmapPaletteTypeCustom,
    )?;
    graphics.context.CreateBitmapFromWicBitmap(&converter, None)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn detailed_artwork_expires_with_its_source_icon() -> rusqlite::Result<()> {
        let db = library::open(true)?;
        let page = "https://icons.example/article";
        remember(&db, 1, page, false, b"small")?;
        let row = lookup(&db, 1, page, false)?.unwrap();
        db.execute(
            "INSERT INTO tab_icon_details VALUES(?,?,?)",
            params![row, b"hash", b"large"],
        )?;
        let details = || {
            db.query_row("SELECT count(*) FROM tab_icon_details", [], |r| {
                r.get::<_, i64>(0)
            })
        };
        remember(&db, 1, page, false, b"small")?;
        remember(&db, 1, page, true, b"night")?;
        remember(&db, 2, page, false, b"other profile")?;
        assert_eq!(details()?, 1);
        remember(&db, 1, page, false, b"changed artwork")?;
        assert_eq!(details()?, 0);
        db.execute(
            "INSERT INTO tab_icon_details VALUES(?,?,?)",
            params![row, b"hash", b"new large"],
        )?;
        library::clear_history(&db, 1)?;
        assert_eq!(details()?, 0);
        Ok(())
    }

    #[test]
    fn cached_icons_follow_the_page_appearance_store_and_history_lifetime() {
        fn lookup(
            db: &Connection,
            store: i64,
            url: &str,
            dark: bool,
        ) -> rusqlite::Result<Option<Vec<u8>>> {
            let Some(id) = super::lookup(db, store, url, dark)? else {
                return Ok(None);
            };
            db.query_row("SELECT icon FROM tab_icons WHERE rowid=?", [id], |r| {
                r.get(0)
            })
            .optional()
        }
        let db = library::open(true).unwrap();
        let url = "https://a.example:443/docs/page?search=private#view";
        remember(&db, 1, url, false, b"docs").unwrap();
        remember(&db, 1, url, true, b"night").unwrap();
        remember(&db, 1, "https://a.example/mail/inbox", false, b"mail").unwrap();
        remember(&db, -2, url, false, b"isolated").unwrap();
        assert_eq!(
            lookup(&db, 1, "https://a.example/docs/page", true)
                .unwrap()
                .unwrap(),
            b"night"
        );
        assert_eq!(
            lookup(&db, 1, "https://a.example/docs/other", false)
                .unwrap()
                .unwrap(),
            b"docs"
        );
        assert!(lookup(&db, 1, "https://a.example/unknown", false)
            .unwrap()
            .is_none());
        assert!(lookup(&db, 1, "https://a.example:8443/docs/page", false)
            .unwrap()
            .is_none());
        assert_eq!(
            location("https://name:secret@a.example/path?token=one#anchor"),
            Some(("https://a.example".into(), "/path"))
        );
        library::clear_history(&db, 1).unwrap();
        assert!(lookup(&db, 1, url, false).unwrap().is_none());
        assert_eq!(lookup(&db, -2, url, false).unwrap().unwrap(), b"isolated");
    }
}
