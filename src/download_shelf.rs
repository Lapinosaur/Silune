use crate::*;
use rusqlite::OptionalExtension;
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};
use webview2_com::StateChangedEventHandler;
use windows::Win32::UI::Shell::{
    FOLDERID_Screenshots, SHGetKnownFolderPath, ShellExecuteW, KF_FLAG_DONT_VERIFY,
};

type DownloadCounts = Rc<RefCell<BTreeMap<u64, usize>>>;

struct TransferActivity {
    counts: DownloadCounts,
    tab: u64,
    active: Cell<bool>,
}

impl TransferActivity {
    fn update(&self, running: bool) -> bool {
        if self.active.replace(running) == running {
            return false;
        }
        let mut counts = self.counts.borrow_mut();
        if running {
            *counts.entry(self.tab).or_default() += 1;
        } else if let Some(count) = counts.get_mut(&self.tab) {
            *count -= 1;
            if *count == 0 {
                counts.remove(&self.tab);
            }
        }
        true
    }
}

impl Drop for TransferActivity {
    fn drop(&mut self) {
        self.update(false);
    }
}

pub struct Shelf {
    always: bool,
    watch: bool,
    active: DownloadCounts,
    folder: Option<PathBuf>,
    configured_folder: Option<PathBuf>,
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
            configured_folder: None,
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
        !self.active.borrow().is_empty()
    }
    pub(crate) fn tab_is_downloading(&self, id: u64) -> bool {
        self.active.borrow().contains_key(&id)
    }
    pub fn show_button(&self) -> bool {
        self.always || self.has_active_downloads()
    }
    pub unsafe fn attach(
        &self,
        web: &ICoreWebView2,
        hwnd: HWND,
        profile: i64,
        tab: u64,
    ) -> Result<()> {
        let active = self.active.clone();
        let mut token = 0;
        web.cast::<ICoreWebView2_4>()?.add_DownloadStarting(
            &webview2_com::DownloadStartingEventHandler::create(Box::new(move |_, args| {
                let Some(args) = args else { return Ok(()) };
                let operation = args.DownloadOperation()?;
                emit(hwnd, Event::TrackDownload(profile, operation.clone()));
                let activity = Rc::new(TransferActivity {
                    counts: active.clone(),
                    tab,
                    active: Cell::new(false),
                });
                let observer = activity.clone();
                operation.add_StateChanged(
                    &StateChangedEventHandler::create(Box::new(move |operation, _| {
                        if let Some(operation) = operation {
                            let mut state = COREWEBVIEW2_DOWNLOAD_STATE_IN_PROGRESS;
                            operation.State(&mut state)?;
                            if observer.update(state == COREWEBVIEW2_DOWNLOAD_STATE_IN_PROGRESS) {
                                if state == COREWEBVIEW2_DOWNLOAD_STATE_COMPLETED {
                                    emit(hwnd, Event::DownloadMotion(true));
                                }
                                let _ = InvalidateRect(Some(hwnd), None, false);
                            }
                        }
                        Ok(())
                    })),
                    &mut 0,
                )?;
                let mut state = COREWEBVIEW2_DOWNLOAD_STATE_IN_PROGRESS;
                operation.State(&mut state)?;
                activity.update(state == COREWEBVIEW2_DOWNLOAD_STATE_IN_PROGRESS);
                emit(hwnd, Event::DownloadMotion(false));
                let _ = InvalidateRect(Some(hwnd), None, false);
                Ok(())
            })),
            &mut token,
        )
    }
    fn scan(&mut self, folder: &Path) {
        let entries = match std::fs::read_dir(folder) {
            Ok(entries) => entries,
            Err(error) => {
                if error.kind() == std::io::ErrorKind::NotFound {
                    self.recent.clear();
                    self.seen = Some(BTreeSet::new());
                }
                return;
            }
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
    Folder,
}
impl Item {
    pub fn label(self) -> &'static str {
        match self {
            Self::Always => "Always show the downloads button",
            Self::Screenshots => "Show screenshots in Downloads",
            Self::Folder => "Screenshot folder",
        }
    }
    pub fn value(self, app: &App) -> components::Value {
        match self {
            Self::Always => components::Value::Toggle(app.download_shelf.always),
            Self::Screenshots => components::Value::Toggle(app.download_shelf.watch),
            Self::Folder => components::Value::Text(
                app.download_shelf
                    .configured_folder
                    .as_ref()
                    .map(|p| p.display().to_string())
                    .unwrap_or_else(|| "Windows Screenshots folder".into()),
            ),
        }
    }
    pub unsafe fn activate(self, app: &mut App, x: f32, y: f32) -> Result<()> {
        let (key, value) = match self {
            Self::Always => ("downloads_always", !app.download_shelf.always),
            Self::Screenshots => ("downloads_screenshots", !app.download_shelf.watch),
            Self::Folder => {
                match app.choose(
                    x,
                    y,
                    ["Windows Screenshots folder", "Choose folder…"].into_iter(),
                    if app.download_shelf.configured_folder.is_none() {
                        "Windows Screenshots folder"
                    } else {
                        ""
                    },
                )? {
                    Some(0) => {
                        app.library
                            .execute("DELETE FROM screenshot_folder", [])
                            .map_err(spaces::database_error)?;
                    }
                    Some(1) => {
                        let Some(path) = app.folder_picker(
                            w!("Choose a screenshot folder"),
                            app.download_shelf.folder.as_ref().and_then(|p| p.to_str()),
                        )?
                        else {
                            return Ok(());
                        };
                        app.library
                            .execute(
                                "INSERT OR REPLACE INTO screenshot_folder(id,path) VALUES(1,?)",
                                [path],
                            )
                            .map_err(spaces::database_error)?;
                    }
                    _ => return Ok(()),
                }
                app.sync_download_shelf()?;
                app.invalidate();
                return Ok(());
            }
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
        let configured: Option<String> = self
            .library
            .query_row("SELECT path FROM screenshot_folder WHERE id=1", [], |row| {
                row.get(0)
            })
            .optional()
            .map_err(spaces::database_error)?;
        let configured = configured.map(PathBuf::from);
        if self.download_shelf.watch != watch || self.download_shelf.configured_folder != configured
        {
            self.download_shelf.folder.clone_from(&configured);
            self.download_shelf.configured_folder = configured;
            self.download_shelf.watch = watch;
            self.download_shelf.recent.clear();
            self.download_shelf.seen = None;
            self.download_shelf.checked = Instant::now() - Duration::from_secs(3);
            self.download_shelf.tick();
        }
        Ok(())
    }
    pub(crate) unsafe fn show_recent_screenshots(&mut self) -> Result<bool> {
        let files = &self.download_shelf.recent;
        if !self.download_shelf.watch || files.is_empty() {
            return Ok(false);
        }
        let names: Vec<_> = [
            "Open Downloads".to_owned(),
            "Open screenshots in side panel".to_owned(),
        ]
        .into_iter()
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
        if i == 1 {
            self.open_panel(crate::download_panel::PAGE.into())?;
            self.layout();
            self.invalidate();
            return Ok(true);
        }
        let path = &files[i - 2];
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
