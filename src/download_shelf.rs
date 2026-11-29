use crate::*;
use rusqlite::OptionalExtension;
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};
use webview2_com::StateChangedEventHandler;
use windows::Win32::UI::Shell::{
    FOLDERID_Screenshots, SHGetKnownFolderPath, ShellExecuteW, KF_FLAG_DONT_VERIFY,
};

pub struct Shelf {
    always: bool,
    watch: bool,
    active: Rc<Cell<usize>>,
    folder: Option<PathBuf>,
    seen: Option<BTreeSet<PathBuf>>,
    recent: Vec<PathBuf>,
    checked: Instant,
}
impl Default for Shelf {
    fn default() -> Self {
        Self {
            always: true,
            watch: false,
            active: Default::default(),
            folder: None,
            seen: None,
            recent: Vec::new(),
            checked: Instant::now(),
        }
    }
}
impl Shelf {
    pub(crate) fn screenshots(&self) -> impl Iterator<Item = &PathBuf> {
        self.recent.iter().filter(|_| self.watch)
    }
    pub(crate) fn has_active_downloads(&self) -> bool {
        self.active.get() > 0
    }
    pub fn show_button(&self) -> bool {
        self.always || self.active.get() > 0
    }
    pub unsafe fn attach(&self, web: &ICoreWebView2, hwnd: HWND, profile: i64) -> Result<()> {
        let active = self.active.clone();
        let mut token = 0;
        web.cast::<ICoreWebView2_4>()?.add_DownloadStarting(
            &webview2_com::DownloadStartingEventHandler::create(Box::new(move |_, args| {
                let Some(args) = args else { return Ok(()) };
                let operation = args.DownloadOperation()?;
                emit(hwnd, Event::TrackDownload(profile, operation.clone()));
                let counted = Rc::new(Cell::new(false));
                let count = active.clone();
                let done = counted.clone();
                operation.add_StateChanged(
                    &StateChangedEventHandler::create(Box::new(move |operation, _| {
                        if let Some(operation) = operation {
                            let mut state = COREWEBVIEW2_DOWNLOAD_STATE_IN_PROGRESS;
                            operation.State(&mut state)?;
                            if state != COREWEBVIEW2_DOWNLOAD_STATE_IN_PROGRESS
                                && done.replace(false)
                            {
                                count.set(count.get().saturating_sub(1));
                                if state == COREWEBVIEW2_DOWNLOAD_STATE_COMPLETED {
                                    emit(hwnd, Event::DownloadMotion(true));
                                }
                                let _ = InvalidateRect(Some(hwnd), None, false);
                            } else if state == COREWEBVIEW2_DOWNLOAD_STATE_IN_PROGRESS
                                && !done.replace(true)
                            {
                                count.set(count.get() + 1);
                                let _ = InvalidateRect(Some(hwnd), None, false);
                            }
                        }
                        Ok(())
                    })),
                    &mut 0,
                )?;
                emit(hwnd, Event::DownloadMotion(false));
                counted.set(true);
                active.set(active.get() + 1);
                let _ = InvalidateRect(Some(hwnd), None, false);
                Ok(())
            })),
            &mut token,
        )
    }
    fn scan(&mut self, folder: &Path) {
        let Ok(entries) = std::fs::read_dir(folder) else {
            return;
        };
        let mut next = BTreeSet::new();
        let mut added = BTreeMap::new();
        for entry in entries.flatten() {
            let path = entry.path();
            if !path
                .extension()
                .and_then(|v| v.to_str())
                .is_some_and(|ext| {
                    ["png", "jpg", "jpeg", "webp"]
                        .iter()
                        .any(|v| v.eq_ignore_ascii_case(ext))
                })
            {
                continue;
            }
            if !entry.file_type().is_ok_and(|t| t.is_file()) {
                continue;
            }
            if self.seen.as_ref().is_some_and(|seen| !seen.contains(&path)) {
                let stamp = entry.metadata().and_then(|m| m.modified()).ok();
                added.insert((stamp, path.clone()), ());
            }
            next.insert(path);
        }
        self.recent.retain(|p| next.contains(p));
        for ((_, path), ()) in added {
            self.recent.insert(0, path);
        }
        self.recent.truncate(24);
        self.seen = Some(next);
    }
    pub unsafe fn tick(&mut self) {
        if !self.watch || self.checked.elapsed() < Duration::from_secs(2) {
            return;
        }
        self.checked = Instant::now();
        if self.folder.is_none() {
            if let Ok(p) = SHGetKnownFolderPath(&FOLDERID_Screenshots, KF_FLAG_DONT_VERIFY, None) {
                self.folder = Some(webview2_com::take_pwstr(p).into());
            }
        }
        if let Some(path) = self.folder.clone() {
            self.scan(&path);
        }
    }
}
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Item {
    Always,
    Screenshots,
}
impl Item {
    pub fn label(self) -> &'static str {
        match self {
            Self::Always => "Always show the downloads button",
            Self::Screenshots => "Show screenshots in Downloads",
        }
    }
    pub fn value(self, app: &App) -> components::Value {
        components::Value::Toggle(match self {
            Self::Always => app.download_shelf.always,
            Self::Screenshots => app.download_shelf.watch,
        })
    }
    pub unsafe fn activate(self, app: &mut App) -> Result<()> {
        let (key, value) = match self {
            Self::Always => ("downloads_always", !app.download_shelf.always),
            Self::Screenshots => ("downloads_screenshots", !app.download_shelf.watch),
        };
        app.library
            .execute(
                "INSERT OR REPLACE INTO desktop_settings VALUES(?,?)",
                rusqlite::params![key, value],
            )
            .map_err(spaces::database_error)?;
        app.sync_download_shelf()?;
        app.invalidate();
        Ok(())
    }
}
impl App {
    pub(crate) unsafe fn sync_download_shelf(&mut self) -> Result<()> {
        let read = |key: &str, default: bool| {
            self.library
                .query_row(
                    "SELECT value FROM desktop_settings WHERE key=?",
                    [key],
                    |r| r.get::<_, bool>(0),
                )
                .optional()
                .map(|v| v.unwrap_or(default))
                .map_err(spaces::database_error)
        };
        let always = read("downloads_always", true)?;
        let watch = self.private_folder.is_none() && read("downloads_screenshots", false)?;
        self.download_shelf.always = always;
        if self.download_shelf.watch != watch {
            self.download_shelf.watch = watch;
            self.download_shelf.recent.clear();
            self.download_shelf.seen = None;
            self.download_shelf.checked = Instant::now() - Duration::from_secs(3);
            self.download_shelf.tick();
        }
        Ok(())
    }
    pub(crate) unsafe fn show_recent_screenshots(&self) -> Result<bool> {
        let files = &self.download_shelf.recent;
        if !self.download_shelf.watch || files.is_empty() {
            return Ok(false);
        }
        let names: Vec<_> = std::iter::once("Open Downloads".to_string())
            .chain(files.iter().map(|p| {
                p.file_name()
                    .unwrap_or_default()
                    .to_string_lossy()
                    .into_owned()
            }))
            .collect();
        let Some(i) = self.choose(
            self.left() + 80.,
            self.height - 60.,
            names.iter().map(String::as_str),
            "",
        )?
        else {
            return Ok(true);
        };
        if i == 0 {
            return Ok(false);
        }
        let path = &files[i - 1];
        if path.is_file() {
            let r = ShellExecuteW(
                Some(self.hwnd),
                w!("open"),
                PCWSTR(wide(&path.to_string_lossy()).as_ptr()),
                None,
                None,
                SW_SHOWNORMAL,
            );
            if r.0 as isize <= 32 {
                return Err(Error::new(E_FAIL, "Could not open this screenshot."));
            }
        }
        Ok(true)
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn screenshot_tracking_starts_with_new_images() {
        let dir = std::env::temp_dir().join(format!("Aeris-Shelf-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let old = dir.join("old.png");
        let new = dir.join("new.png");
        std::fs::write(&old, []).unwrap();
        let mut shelf = Shelf::default();
        shelf.scan(&dir);
        assert!(shelf.recent.is_empty());
        std::fs::write(&new, []).unwrap();
        shelf.scan(&dir);
        assert_eq!(shelf.recent, vec![new.clone()]);
        std::fs::remove_file(new).unwrap();
        shelf.scan(&dir);
        assert!(shelf.recent.is_empty());
        std::fs::remove_file(old).unwrap();
        std::fs::remove_dir(dir).unwrap();
    }
}
