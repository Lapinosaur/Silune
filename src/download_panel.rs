use crate::*;
use rusqlite::{params, OptionalExtension};
use serde_json::{json, Value};
use std::path::Path;

pub const PAGE: &str = "aeris://downloads";
pub const SCHEMA: &str = "CREATE TABLE IF NOT EXISTS completed_downloads(id INTEGER PRIMARY KEY, profile INTEGER NOT NULL, path TEXT NOT NULL, bytes INTEGER NOT NULL, finished INTEGER NOT NULL DEFAULT(unixepoch()))";

#[derive(Default)]
pub(crate) struct Transfers {
    active: Vec<(u64, i64, ICoreWebView2DownloadOperation)>,
    next: u64,
}
impl Transfers {
    pub(crate) fn track(&mut self, profile: i64, operation: ICoreWebView2DownloadOperation) {
        self.next += 1;
        self.active.push((self.next, profile, operation));
    }
    unsafe fn collect(&mut self, db: &rusqlite::Connection) -> Result<()> {
        let mut i = 0;
        while i < self.active.len() {
            let (_, profile, op) = &self.active[i];
            let mut state = COREWEBVIEW2_DOWNLOAD_STATE_IN_PROGRESS;
            op.State(&mut state)?;
            if state == COREWEBVIEW2_DOWNLOAD_STATE_COMPLETED {
                let path = browser::take_string(|p| op.ResultFilePath(p))?;
                let mut bytes = 0;
                op.BytesReceived(&mut bytes)?;
                db.execute(
                    "INSERT INTO completed_downloads(profile,path,bytes) VALUES(?,?,?)",
                    params![profile, path, bytes],
                )
                .map_err(spaces::database_error)?;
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
            let (status, actions) = if state == COREWEBVIEW2_DOWNLOAD_STATE_IN_PROGRESS {
                ("Downloading", vec!["pause", "cancel"])
            } else if resumable.as_bool() {
                ("Paused", vec!["resume", "cancel"])
            } else {
                ("Interrupted", vec!["dismiss"])
            };
            items.push(json!({"id":id,"name":filename(&path),"status":status,"received":got,"total":total,"actions":actions}));
        }
        let mut stmt=db.prepare_cached("SELECT id,path,bytes FROM completed_downloads WHERE profile=? ORDER BY id DESC LIMIT 200").map_err(spaces::database_error)?;
        let result=stmt.query_map([profile],|r|{let id:i64=r.get(0)?;let path:String=r.get(1)?;let bytes:i64=r.get(2)?;Ok(json!({"id":id,"name":filename(&path),"status":"Completed","received":bytes,"total":bytes,"actions":["reveal","remove"]}))}).map_err(spaces::database_error)?;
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
            Self::Floating => "Floating by the button",
            Self::Panel => "In the side panel",
        }
    }
}
pub(crate) fn document(style: &str, token: u128) -> String {
    include_str!("downloads.html")
        .replace(
            "PAGE_SCRIPT",
            include_str!("../target/web/downloads-page.js"),
        )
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
            Destination::Tab => {
                if let Some(index) = self
                    .tabs
                    .iter()
                    .position(|t| t.url == PAGE && t.profile == self.spaces.profile)
                {
                    self.action(Action::Select(index))?
                } else {
                    self.add_tab(PAGE.into())?
                }
            }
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
        for tab in self.pages().filter(|t| t.url == PAGE) {
            if let Some(web) = &tab.web {
                let mut rows = self.transfers.rows(&self.library, tab.profile)?;
                for path in self.download_shelf.screenshots() {
                    rows.push(json!({"id":capture_id(path).to_string(),"name":filename(&path.to_string_lossy()),"status":"Screenshot","received":null,"actions":["capture"]}));
                }
                let js = format!("if(location.href==='about:blank' && window.aerisDownloadsKey==='{:032x}')window.aerisUpdateDownloads?.({})",tab.download_document.get(),json!(rows));
                // Only send download metadata to the embedded document while it is live.
                if browser::take_string(|p| web.Source(p))? == "about:blank" {
                    web.ExecuteScript(PCWSTR(wide(&js).as_ptr()), None)?;
                }
            }
        }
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
        if action == "capture" {
            if let Some(path) = self
                .download_shelf
                .screenshots()
                .find(|p| capture_id(p) == id)
            {
                reveal(path)?
            }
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
            match action {
                "pause" => op.Pause()?,
                "resume" => op.Resume()?,
                "cancel" => op.Cancel()?,
                "dismiss" => {
                    self.transfers.active.remove(index);
                }
                _ => return Ok(()),
            }
        }
        self.update_downloads()
    }
}
