use crate::*;
use rusqlite::OptionalExtension;
use std::sync::OnceLock;

// Windows on this desktop can belong to another portable copy or another data folder.
fn property() -> Option<PCWSTR> {
    static NAME: OnceLock<Option<Vec<u16>>> = OnceLock::new();
    NAME.get_or_init(|| {
        let home = PathBuf::from(std::env::var_os("LOCALAPPDATA")?);
        let home = home.canonicalize().unwrap_or(home);
        let exe = std::env::current_exe().ok()?;
        let identity = format!("{}\n{}", exe.display(), home.display()).to_lowercase();
        let digest = ring::digest::digest(&ring::digest::SHA256, identity.as_bytes());
        let mut name = String::from("Aeris.WindowGroup.");
        use std::fmt::Write;
        for byte in digest.as_ref() {
            write!(name, "{byte:02x}").ok()?;
        }
        Some(wide(&name))
    })
    .as_ref()
    .map(|name| PCWSTR(name.as_ptr()))
}

pub(super) unsafe fn is_peer(hwnd: HWND) -> bool {
    property().is_some_and(|name| !GetPropW(hwnd, name).is_invalid())
}

pub(super) unsafe fn register(hwnd: HWND) -> Result<()> {
    if let Some(name) = property() {
        SetPropW(hwnd, name, Some(HANDLE(1usize as _)))?;
    }
    Ok(())
}

pub(super) unsafe fn unregister(hwnd: HWND) {
    if let Some(name) = property() {
        let _ = RemovePropW(hwnd, name);
    }
}

pub(super) unsafe fn peer_windows(owner: HWND) -> Vec<HWND> {
    let mut peers = Vec::new();
    if let Some(name) = property() {
        let mut after = None;
        while let Ok(hwnd) = FindWindowExW(None, after, w!("AerisPrototypeWindow"), None) {
            after = Some(hwnd);
            if hwnd != owner && !GetPropW(hwnd, name).is_invalid() {
                peers.push(hwnd);
            }
        }
    }
    peers
}

impl App {
    pub(super) unsafe fn quit_browser(&self) -> Result<()> {
        let confirm = if let Some((db, _)) = &self.private_home {
            db.query_row(
                "SELECT value FROM workspace_settings WHERE key='quit.confirm'",
                [],
                |row| row.get::<_, bool>(0),
            )
            .optional()
            .map_err(spaces::database_error)?
            .unwrap_or(false)
        } else {
            self.workspace.on(workspace_settings::Item::ConfirmQuit)
        };
        if confirm
            && MessageBoxW(
                Some(self.hwnd),
                w!("Quit Silune? Your windows and tabs will close."),
                w!("Quit Silune"),
                MB_OKCANCEL | MB_DEFBUTTON2 | MB_ICONQUESTION,
            ) != IDOK
        {
            return Ok(());
        }
        self.close_browser_windows()
    }

    pub(super) unsafe fn close_browser_windows(&self) -> Result<()> {
        if property().is_some_and(|name| !GetPropW(self.hwnd, name).is_invalid()) {
            for hwnd in peer_windows(self.hwnd) {
                let _ = PostMessageW(Some(hwnd), WM_CLOSE, WPARAM(0), LPARAM(0));
            }
        }
        PostMessageW(Some(self.hwnd), WM_CLOSE, WPARAM(0), LPARAM(0))
    }
}
