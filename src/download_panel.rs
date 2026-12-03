use crate::*;
use rusqlite::{params, OptionalExtension};
use serde_json::{json, Value};
use std::path::Path;
use windows::Win32::{
    System::Ole::{OleInitialize, OleUninitialize, DROPEFFECT_COPY},
    UI::Shell::{BHID_DataObject, IShellItem, SHCreateItemFromParsingName, SHDoDragDrop},
};

/// Offer a copy of the on-disk file to the drop target selected by the user.
unsafe fn drag_screenshot(owner: HWND, path: &Path) -> Result<()> {
    // Only regular captures observed by the shelf can get here. Check again if the file changed.
    if !path
        .symlink_metadata()
        .is_ok_and(|m| m.file_type().is_file())
    {
        return Ok(());
    }
    let item: IShellItem =
        SHCreateItemFromParsingName(PCWSTR(wide(&path.to_string_lossy()).as_ptr()), None)?;
    let data: IDataObject = item.BindToHandler(None, &BHID_DataObject)?;
    OleInitialize(None)?;
    let outcome = SHDoDragDrop(Some(owner), &data, None, DROPEFFECT_COPY);
    OleUninitialize();
    outcome.map(|_| ())
}

pub const PAGE: &str = "aeris://downloads";
pub const SCHEMA: &str = "CREATE TABLE IF NOT EXISTS completed_downloads(id INTEGER PRIMARY KEY, profile INTEGER NOT NULL, path TEXT NOT NULL, bytes INTEGER NOT NULL, finished INTEGER NOT NULL DEFAULT(unixepoch()));
    CREATE TABLE IF NOT EXISTS canceled_downloads(id INTEGER PRIMARY KEY, profile INTEGER NOT NULL, name TEXT NOT NULL, bytes INTEGER NOT NULL, finished INTEGER NOT NULL DEFAULT(unixepoch()));
    CREATE TABLE IF NOT EXISTS screenshot_folder(id INTEGER PRIMARY KEY CHECK(id=1),path TEXT NOT NULL)";

#[derive(Default)]
pub(crate) struct Transfers {
    active: Vec<(u64, i64, ICoreWebView2DownloadOperation)>,
    next: u64,
    encoding: download_encoding::Queue,
    // Keep the live row's identity until every open Downloads document gets the new record.
    handoffs: std::collections::HashMap<(&'static str, i64), u64>,
}
impl Transfers {
    pub(crate) fn busy(&self) -> bool {
        !self.active.is_empty() || self.encoding.busy()
    }

    pub(crate) fn track(&mut self, profile: i64, operation: ICoreWebView2DownloadOperation) {
        self.next += 1;
        self.active.push((self.next, profile, operation));
    }
    unsafe fn collect(&mut self, db: &rusqlite::Connection) -> Result<()> {
        let mut i = 0;
        while i < self.active.len() {
            let (active_id, profile, op) = &self.active[i];
            let mut state = COREWEBVIEW2_DOWNLOAD_STATE_IN_PROGRESS;
            op.State(&mut state)?;
            if state == COREWEBVIEW2_DOWNLOAD_STATE_COMPLETED {
                let path = browser::take_string(|p| op.ResultFilePath(p))?;
                let mut bytes = 0;
                op.BytesReceived(&mut bytes)?;
                let mime = browser::take_string(|p| op.MimeType(p)).unwrap_or_default();
                let uri = browser::take_string(|p| op.Uri(p)).unwrap_or_default();
                let tx = db.unchecked_transaction().map_err(spaces::database_error)?;
                tx.execute(
                    "INSERT INTO completed_downloads(profile,path,bytes) VALUES(?,?,?)",
                    params![profile, path, bytes],
                )
                .map_err(spaces::database_error)?;
                let id = tx.last_insert_rowid();
                tx.execute(
                    "INSERT INTO download_sources(download,original,url) VALUES(?,?,?)",
                    params![id, path, download_encoding::source_url(&uri)],
                )
                .map_err(spaces::database_error)?;
                tx.commit().map_err(spaces::database_error)?;
                self.encoding
                    .schedule(id, *profile, &path, &mime, db)
                    .map_err(spaces::database_error)?;
                self.handoffs.insert(("completed", id), *active_id);
                self.active.remove(i);
            } else {
                i += 1;
            }
        }
        Ok(())
    }
    unsafe fn rows(&self, db: &rusqlite::Connection, profile: i64) -> Result<Vec<Value>> {
        let mut items = Vec::new();
        for (id, _, op) in self.active.iter().rev().filter(|(_, p, _)| *p == profile) {
            let mut state = COREWEBVIEW2_DOWNLOAD_STATE_IN_PROGRESS;
            let mut got = 0;
            let mut total = 0;
            let mut resumable = BOOL(0);
            op.State(&mut state)?;
            op.BytesReceived(&mut got)?;
            op.TotalBytesToReceive(&mut total)?;
            op.CanResume(&mut resumable)?;
            let path = browser::take_string(|p| op.ResultFilePath(p))?;
            let mut reason = COREWEBVIEW2_DOWNLOAD_INTERRUPT_REASON_NONE;
            op.InterruptReason(&mut reason)?;
            let (status, actions) = if state == COREWEBVIEW2_DOWNLOAD_STATE_IN_PROGRESS {
                ("Downloading", vec!["pause", "cancel"])
            } else if resumable.as_bool()
                && (reason == COREWEBVIEW2_DOWNLOAD_INTERRUPT_REASON_USER_PAUSED
                    || reason == COREWEBVIEW2_DOWNLOAD_INTERRUPT_REASON_USER_CANCELED)
            {
                ("Paused", vec!["resume", "cancel"])
            } else if resumable.as_bool() {
                ("Interrupted", vec!["resume", "cancel"])
            } else if reason == COREWEBVIEW2_DOWNLOAD_INTERRUPT_REASON_USER_CANCELED {
                ("Canceled", vec!["dismiss"])
            } else {
                ("Interrupted", vec!["dismiss"])
            };
            items.push(json!({"kind":"active","id":id,"name":filename(&path),"status":status,"received":got,"total":total,"actions":actions}));
        }
        let mut stmt=db.prepare_cached("SELECT c.id,c.path,c.bytes,0 AS canceled,c.finished,s.original,s.url,s.detail
            FROM completed_downloads c LEFT JOIN download_sources s ON s.download=c.id WHERE c.profile=?1
            UNION ALL SELECT id,name,bytes,1,finished,NULL,NULL,NULL FROM canceled_downloads WHERE profile=?1
            ORDER BY 5 DESC,1 DESC LIMIT 200").map_err(spaces::database_error)?;
        let result = stmt
            .query_map([profile], |r| {
                let id: i64 = r.get(0)?;
                let path: String = r.get(1)?;
                let bytes: i64 = r.get(2)?;
                let canceled: bool = r.get(3)?;
                let url: Option<String> = r.get(6)?;
                let message = r.get::<_, Option<String>>(7)?.unwrap_or_default();
                let (mut status, mut detail) = message
                    .split_once('\n')
                    .unwrap_or(("Completed", message.as_str()));
                let mut actions = vec!["reveal", "original", "remove"];
                let mut progress = None;
                let job_detail;
                if canceled {
                    status = "Canceled";
                    actions = vec!["forget"];
                } else if let Some((state, p, info)) = self.encoding.active(id, profile) {
                    status = state;
                    job_detail = info;
                    detail = &job_detail;
                    progress = p;
                    actions = vec!["stop"];
                } else if url.as_deref().is_some_and(|u| !u.is_empty()) {
                    actions.insert(2, "redownload");
                }
                let kind = if canceled { "canceled" } else { "completed" };
                Ok(json!({
                    "kind":kind,"previousActive":self.handoffs.get(&(kind, id)),
                    "id":id,"name":filename(&path),"status":status,"received":bytes,
                    "total":bytes,"actions":actions,"detail":detail,"progress":progress
                }))
            })
            .map_err(spaces::database_error)?;
        for row in result {
            items.push(row.map_err(spaces::database_error)?);
        }
        Ok(items)
    }
}
fn capture_id(path: &Path) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut hash = std::hash::DefaultHasher::new();
    path.hash(&mut hash);
    hash.finish()
}
unsafe fn reveal(path: &Path) -> Result<()> {
    if path.is_absolute() && path.is_file() {
        let pidl = windows::Win32::UI::Shell::ILCreateFromPathW(PCWSTR(
            wide(&path.to_string_lossy()).as_ptr(),
        ));
        if !pidl.is_null() {
            let result = windows::Win32::UI::Shell::SHOpenFolderAndSelectItems(pidl, None, 0);
            windows::Win32::System::Com::CoTaskMemFree(Some(pidl.cast()));
            result?;
        }
    }
    Ok(())
}
fn filename(path: &str) -> &str {
    Path::new(path)
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or(path)
}

#[derive(Clone, Copy, PartialEq)]
pub(crate) enum Destination {
    Tab,
    Floating,
    Panel,
}
const DESTINATIONS: [Destination; 3] =
    [Destination::Tab, Destination::Floating, Destination::Panel];
impl Destination {
    pub(crate) fn label(self) -> &'static str {
        match self {
            Self::Tab => "In a tab",
            Self::Floating => "In a popover",
            Self::Panel => "In the side panel",
        }
    }
}
pub(crate) fn document(style: &str, token: u128) -> String {
    include_str!("downloads.html")
        .replace(
            "SEARCH_FIELD",
            &crate::keycaps::search_field("download-search", "Search downloads"),
        )
        .replace(
            "PAGE_SCRIPT",
            &crate::tooltip::install(include_str!("../target/web/downloads-page.js")),
        )
        .replace("PAGE_CONTROLS", crate::components::INTERNAL_PAGE_CSS)
        .replace(
            "DOWNLOAD_STYLE",
            concat!(
                include_str!("design_system/downloads-components.css"),
                "\n",
                include_str!("downloads.css")
            ),
        )
        .replace("BUTTON_CSS", crate::components::ACTION_CSS)
        .replace("CONTROL_STYLE", style)
        .replace("DOCUMENT_KEY", &format!("{token:032x}"))
}
impl App {
    pub(crate) fn download_destination(&self) -> Destination {
        let value = self
            .library
            .query_row(
                "SELECT value FROM desktop_settings WHERE key='downloads.open'",
                [],
                |r| r.get::<_, usize>(0),
            )
            .optional()
            .ok()
            .flatten()
            .unwrap_or(0);
        DESTINATIONS.get(value).copied().unwrap_or(Destination::Tab)
    }
    pub(crate) unsafe fn choose_download_destination(&mut self, x: f32, y: f32) -> Result<()> {
        let current = self.download_destination();
        if let Some(i) = self.choose(
            x,
            y,
            DESTINATIONS.iter().map(|d| d.label()),
            current.label(),
        )? {
            self.library
                .execute(
                    "INSERT OR REPLACE INTO desktop_settings VALUES('downloads.open',?)",
                    [i],
                )
                .map_err(spaces::database_error)?;
            self.invalidate();
        }
        Ok(())
    }
    pub(crate) unsafe fn open_downloads(&mut self) -> Result<()> {
        if self.download_destination() == Destination::Floating && self.show_recent_screenshots()? {
            return Ok(());
        }
        self.field_open = false;
        self.settings_open = false;
        let _ = ShowWindow(self.edit, SW_HIDE);
        match self.download_destination() {
            Destination::Panel if self.side_panel.as_ref().is_some_and(|t| t.url == PAGE) => {
                self.close_panel()
            }
            Destination::Panel => self.open_panel(PAGE.into())?,
            Destination::Tab => self.request_tab(PAGE.into())?,
            Destination::Floating => self.toggle_floating_downloads()?,
        }
        self.layout();
        self.invalidate();
        Ok(())
    }
    pub(crate) unsafe fn toggle_floating_downloads(&self) -> Result<()> {
        if let Some(web) = self.current().and_then(|t| t.web.as_ref()) {
            let view = web.cast::<ICoreWebView2_9>()?;
            let mut open = BOOL(0);
            view.IsDefaultDownloadDialogOpen(&mut open)?;
            if open.as_bool() {
                view.CloseDefaultDownloadDialog()?
            } else {
                view.OpenDefaultDownloadDialog()?
            }
        }
        Ok(())
    }
    pub(crate) unsafe fn update_downloads(&mut self) -> Result<()> {
        self.transfers.collect(&self.library)?;
        self.transfers
            .encoding
            .tick(&self.library)
            .map_err(spaces::database_error)?;
        for tab in self.pages().filter(|t| t.url == PAGE) {
            if let Some(web) = &tab.web {
                let mut rows = Vec::new();
                for path in self.download_shelf.screenshots() {
                    rows.push(json!({"kind":"capture","id":capture_id(path).to_string(),"name":filename(&path.to_string_lossy()),"status":"Screenshot","received":null,"actions":["capture"]}));
                }
                rows.extend(self.transfers.rows(&self.library, tab.profile)?);
                let js = format!("if(location.href==='about:blank' && window.aerisDownloadsKey==='{:032x}')window.aerisUpdateDownloads?.({},{})",tab.download_document.get(),json!(rows), download_encoding::settings(&self.library)?);
                // Only send download metadata to the embedded document while it is live.
                if browser::take_string(|p| web.Source(p))? == "about:blank" {
                    web.ExecuteScript(PCWSTR(wide(&js).as_ptr()), None)?;
                }
            }
        }
        self.transfers.handoffs.clear();
        Ok(())
    }
    pub(crate) unsafe fn download_action(&mut self, source: u64, command: &str) -> Result<()> {
        let Some(tab) = self.pages().find(|t| t.id == source && t.url == PAGE) else {
            return Ok(());
        };
        let Some(web) = &tab.web else { return Ok(()) };
        if browser::take_string(|p| web.Source(p))? != "about:blank" {
            return Ok(());
        }
        let profile = tab.profile;
        let Some((token, command)) = command.split_once('-') else {
            return Ok(());
        };
        if tab.download_document.get() == 0
            || u128::from_str_radix(token, 16).ok() != Some(tab.download_document.get())
        {
            return Ok(());
        }
        let Some((action, id)) = command.split_once('-') else {
            return Ok(());
        };
        let Ok(id) = id.parse::<u64>() else {
            return Ok(());
        };
        if matches!(action, "video" | "image" | "settings") {
            use download_encoding::OptionKey;
            match action {
                "video" => OptionKey::Video.save(&self.library, id)?,
                "image" => OptionKey::Image.save(&self.library, id)?,
                "settings" if id == 0 => self.reveal_settings_control(
                    Page::Downloads,
                    setting_controls::Setting::Encoding(OptionKey::Quality),
                )?,
                _ => return Ok(()),
            }
            self.invalidate();
        } else if action == "stop" {
            self.transfers
                .encoding
                .cancel(id as i64, profile, &self.library)
                .map_err(spaces::database_error)?;
        } else if matches!(action, "original" | "redownload") {
            let source=self.library.query_row("SELECT COALESCE(s.original,c.path),COALESCE(s.url,'') FROM completed_downloads c LEFT JOIN download_sources s ON c.id=s.download WHERE c.profile=? AND c.id=?",params![profile,id],|r|Ok((r.get::<_,String>(0)?,r.get::<_,String>(1)?))).optional().map_err(spaces::database_error)?;
            if let Some((file, url)) = source {
                let save = if action == "original" {
                    if !Path::new(&file).is_file() {
                        MessageBoxW(
                            Some(self.hwnd),
                            w!("The saved original is no longer in its download folder."),
                            w!("Original file"),
                            MB_OK | MB_ICONINFORMATION,
                        );
                        return Ok(());
                    }
                    let Some(path) = download_original::destination(self.hwnd, Path::new(&file))?
                    else {
                        return Ok(());
                    };
                    if std::fs::canonicalize(&file)
                        .ok()
                        .is_some_and(|input| std::fs::canonicalize(&path).ok() == Some(input))
                    {
                        return Ok(());
                    }
                    Some(path)
                } else {
                    None
                };
                self.library.execute("INSERT OR IGNORE INTO download_sources(download,original,url) VALUES(?,?,?)",params![id,file,url]).map_err(spaces::database_error)?;
                self.transfers
                    .encoding
                    .original(id as i64, profile, file, save, url);
            }
        } else if matches!(action, "capture" | "drag") {
            if let Some(path) = self
                .download_shelf
                .screenshots()
                .find(|p| capture_id(p) == id)
            {
                if action == "drag" {
                    if GetKeyState(VK_LBUTTON.0 as i32) < 0 {
                        drag_screenshot(self.hwnd, path)?;
                    }
                } else {
                    reveal(path)?;
                }
            }
        } else if action == "forget" {
            self.library
                .execute(
                    "DELETE FROM canceled_downloads WHERE profile=? AND id=?",
                    params![profile, id],
                )
                .map_err(spaces::database_error)?;
        } else if matches!(action, "remove" | "reveal") {
            if action == "remove" {
                self.library
                    .execute(
                        "DELETE FROM completed_downloads WHERE profile=? AND id=?",
                        params![profile, id],
                    )
                    .map_err(spaces::database_error)?;
            } else {
                let path = self
                    .library
                    .query_row(
                        "SELECT path FROM completed_downloads WHERE profile=? AND id=?",
                        params![profile, id],
                        |r| r.get::<_, String>(0),
                    )
                    .optional()
                    .map_err(spaces::database_error)?;
                if let Some(path) = path {
                    reveal(Path::new(&path))?;
                }
            }
        } else if let Some(index) = self
            .transfers
            .active
            .iter()
            .position(|(n, p, _)| *n == id && *p == profile)
        {
            let op = &self.transfers.active[index].2;
            let mut state = COREWEBVIEW2_DOWNLOAD_STATE_IN_PROGRESS;
            op.State(&mut state)?;
            let mut resumable = BOOL(0);
            op.CanResume(&mut resumable)?;
            match action {
                "pause" if state == COREWEBVIEW2_DOWNLOAD_STATE_IN_PROGRESS => op.Pause()?,
                "resume"
                    if state == COREWEBVIEW2_DOWNLOAD_STATE_INTERRUPTED && resumable.as_bool() =>
                {
                    op.Resume()?
                }
                "cancel" if state != COREWEBVIEW2_DOWNLOAD_STATE_COMPLETED => {
                    let path = browser::take_string(|p| op.ResultFilePath(p))?;
                    let mut bytes = 0;
                    op.BytesReceived(&mut bytes)?;
                    op.Cancel()?;
                    op.State(&mut state)?;
                    if state != COREWEBVIEW2_DOWNLOAD_STATE_COMPLETED {
                        self.library
                            .execute(
                                "INSERT INTO canceled_downloads(profile,name,bytes) VALUES(?,?,?)",
                                params![profile, filename(&path), bytes],
                            )
                            .map_err(spaces::database_error)?;
                        self.transfers
                            .handoffs
                            .insert(("canceled", self.library.last_insert_rowid()), id);
                        self.transfers.active.remove(index);
                    }
                }
                "dismiss"
                    if state == COREWEBVIEW2_DOWNLOAD_STATE_INTERRUPTED && !resumable.as_bool() =>
                {
                    self.transfers.active.remove(index);
                }
                _ => return Ok(()),
            }
        }
        self.update_downloads()
    }
}
