use crate::webmail::compose;
use crate::*;
use rusqlite::OptionalExtension;
use windows::Win32::{System::Registry::*, UI::Shell::ShellExecuteW};

pub const MAIL: [&str; 5] = [
    "Your mail app",
    "Gmail",
    "Outlook.com",
    "Fastmail",
    "Proton Mail",
];
pub const HOTKEY: usize = 0x513;
#[derive(Default)]
pub struct Desktop {
    provider: usize,
    launcher: bool,
    key: usize,
    small: bool,
    registered: Option<usize>,
    second_slot: bool,
    pub(super) recording: bool,
    hint: String,
}
impl Desktop {
    pub(super) fn hotkey_id(&self) -> i32 {
        HOTKEY as i32 + i32::from(self.second_slot)
    }
}
#[derive(Clone, Copy, Eq, PartialEq)]
pub enum Item {
    RefreshRate,
    Version,
    Welcome,
    Autocorrect,
    Predictions,
    DefaultBrowser,
    DefaultMail,
    Provider,
    Launcher,
    Key,
    Small,
    Feedback,
}
impl Item {
    pub fn label(self) -> &'static str {
        match self {
            Self::RefreshRate => "Display refresh rate for browsing",
            Self::Version => "Installed version and updates",
            Self::Welcome => "Welcome to Silune",
            Self::Autocorrect => "Correct spelling as you type",
            Self::Predictions => "Show text suggestions while typing",
            Self::DefaultBrowser => "Open links from other apps",
            Self::DefaultMail => "Make Silune open email links",
            Self::Provider => "Email links open in",
            Self::Launcher => "Open the address field from any app",
            Self::Key => "Launcher shortcut",
            Self::Small => "Open in a small window",
            Self::Feedback => "Report a problem",
        }
    }
    pub fn value(self, app: &App) -> components::Value {
        use components::Value::*;
        match self {
            Self::RefreshRate => Text(
                display_rate(app.hwnd)
                    .map(|hz| format!("{hz} Hz · Display settings…"))
                    .unwrap_or_else(|| "Advanced display…".into()),
            ),
            Self::Version => Text(format!("Build {} · Release notes…", release_notes::BUILD)),
            Self::Welcome => Text("Open setup…".into()),
            Self::Provider => Text(MAIL[app.desktop.provider].into()),
            Self::Launcher => Toggle(app.desktop.launcher),
            Self::Key if !app.desktop.recording && app.desktop.key != launcher_keys::NONE => {
                Keys(launcher_keys::label(app.desktop.key))
            }
            Self::Key => Text(if app.desktop.recording {
                app.desktop.hint.clone()
            } else {
                launcher_keys::label(app.desktop.key)
            }),
            Self::Small => Toggle(app.desktop.small),
            Self::Feedback => Text("Draft a GitHub issue…".into()),
            _ => Text("Choose in Windows…".into()),
        }
    }
    pub fn enabled(self, app: &App) -> bool {
        match self {
            Self::Launcher | Self::Provider | Self::DefaultBrowser => app.private_folder.is_none(),
            Self::Key | Self::Small => app.private_folder.is_none() && app.desktop.launcher,
            Self::DefaultMail => app.private_folder.is_none() && app.desktop.provider != 0,
            Self::Welcome => app.private_folder.is_none(),
            Self::RefreshRate
            | Self::Version
            | Self::Autocorrect
            | Self::Predictions
            | Self::Feedback => true,
        }
    }
    pub unsafe fn activate(self, app: &mut App, x: f32, y: f32) -> Result<()> {
        let (key, value) = match self {
            Self::RefreshRate => return open_uri(app.hwnd, "ms-settings:display-advanced"),
            Self::DefaultBrowser | Self::DefaultMail => {
                register_associations(self == Self::DefaultMail)?;
                return open_uri(
                    app.hwnd,
                    "ms-settings:defaultapps?registeredAppUser=AerisBrowser",
                );
            }
            Self::Autocorrect | Self::Predictions => {
                return open_uri(app.hwnd, "ms-settings:typing")
            }
            Self::Version => return app.action(Action::New(release_notes::PAGE.into())),
            Self::Welcome => return app.action(Action::New(welcome::PAGE.into())),
            Self::Feedback => return app.draft_feedback(false),
            Self::Provider => {
                let Some(i) = app.choose(x, y, MAIL.into_iter(), MAIL[app.desktop.provider])?
                else {
                    return Ok(());
                };
                ("mail_provider", i)
            }
            Self::Key => {
                app.desktop.recording = true;
                app.desktop.hint = "Press a shortcut · Esc cancels".into();
                let _ = SetFocus(Some(app.hwnd));
                app.invalidate();
                return Ok(());
            }
            Self::Small => ("launcher_small", usize::from(!app.desktop.small)),
            Self::Launcher => ("launcher_enabled", usize::from(!app.desktop.launcher)),
        };
        app.library
            .execute(
                "INSERT OR REPLACE INTO desktop_settings VALUES(?,?)",
                rusqlite::params![key, value as i64],
            )
            .map_err(spaces::database_error)?;
        app.sync_desktop()?;
        app.invalidate();
        Ok(())
    }
}
impl App {
    pub(crate) unsafe fn draft_feedback(&mut self, by_email: bool) -> Result<()> {
        let subject = navigation::encode_query("Silune feedback");
        let body = navigation::encode_query(&format!(
            "\n\nSilune {} for Windows x64 (build {})",
            env!("CARGO_PKG_VERSION"),
            release_notes::BUILD
        ));
        if by_email {
            self.open_mail(&format!("mailto:?subject={subject}&body={body}"), false)
        } else {
            self.action(Action::New(format!(
                "https://github.com/Lapinosaur/Silune/issues/new?title={subject}&body={body}"
            )))
        }
    }
    pub(crate) unsafe fn sync_desktop(&mut self) -> Result<()> {
        let mut stmt = self
            .library
            .prepare("SELECT key,value FROM desktop_settings")
            .map_err(spaces::database_error)?;
        let values = stmt
            .query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?)))
            .map_err(spaces::database_error)?;
        for row in values {
            let (key, value) = row.map_err(spaces::database_error)?;
            match key.as_str() {
                "mail_provider" => self.desktop.provider = (value as usize).min(MAIL.len() - 1),
                "launcher_enabled" => self.desktop.launcher = value == 1,
                "launcher_key" => {
                    self.desktop.key = if value == launcher_keys::NONE as i64
                        || launcher_keys::chord(value as usize).is_some()
                    {
                        value as usize
                    } else {
                        0
                    }
                }
                "launcher_small" => self.desktop.small = value == 1,
                _ => {}
            }
        }
        drop(stmt);
        self.refresh_launcher();
        Ok(())
    }
    pub(crate) unsafe fn refresh_launcher(&mut self) {
        if self.smoke.is_some() || self.private_folder.is_some() {
            return;
        }
        let key = self
            .desktop
            .launcher
            .then_some(self.desktop.key)
            .filter(|c| launcher_keys::chord(*c).is_some());
        if self.desktop.registered != key {
            if self.desktop.registered.take().is_some() {
                let _ = UnregisterHotKey(Some(self.hwnd), self.desktop.hotkey_id());
            }
            if let Some((i, (mods, vk))) =
                key.and_then(|i| launcher_keys::chord(i).map(|chord| (i, chord)))
            {
                if RegisterHotKey(
                    Some(self.hwnd),
                    self.desktop.hotkey_id(),
                    HOT_KEY_MODIFIERS(mods) | MOD_NOREPEAT,
                    vk,
                )
                .is_ok()
                {
                    self.desktop.registered = Some(i);
                }
            }
        }
    }
    pub(crate) unsafe fn record_launcher_key(&mut self, key: u32, mods: u32) -> Result<()> {
        if key == VK_ESCAPE.0 as u32 {
            self.desktop.recording = false;
            self.invalidate();
            return Ok(());
        }
        if matches!(key,0x10..=0x12|0x5b|0x5c|0xa0..=0xa5) {
            return Ok(());
        }
        let code = match (key, mods) {
            (0x08, 0) => 0,
            (0x2e, 0) => launcher_keys::NONE,
            _ => match launcher_keys::encode(mods, key) {
                Some(code) => code,
                None => {
                    self.desktop.hint = "Include Ctrl, Alt or Win · Esc cancels".into();
                    self.invalidate();
                    return Ok(());
                }
            },
        };
        if code != self.desktop.key {
            let next_id = HOTKEY as i32 + i32::from(!self.desktop.second_slot);
            let reserved = if let Some((modifiers, vk)) = launcher_keys::chord(code) {
                if RegisterHotKey(
                    Some(self.hwnd),
                    next_id,
                    HOT_KEY_MODIFIERS(modifiers) | MOD_NOREPEAT,
                    vk,
                )
                .is_err()
                {
                    self.desktop.hint = "Shortcut in use · Try another".into();
                    self.invalidate();
                    return Ok(());
                }
                true
            } else {
                false
            };
            if let Err(error) = self.library.execute(
                "INSERT OR REPLACE INTO desktop_settings VALUES('launcher_key',?)",
                [code as i64],
            ) {
                if reserved {
                    let _ = UnregisterHotKey(Some(self.hwnd), next_id);
                }
                return Err(spaces::database_error(error));
            }
            if self.desktop.registered.take().is_some() {
                let _ = UnregisterHotKey(Some(self.hwnd), self.desktop.hotkey_id());
            }
            self.desktop.second_slot = !self.desktop.second_slot;
            self.desktop.registered = reserved.then_some(code);
            self.sync_desktop()?;
        }
        self.desktop.recording = false;
        self.invalidate();
        Ok(())
    }
    pub(crate) unsafe fn verify_launcher_recording(&mut self) -> Result<()> {
        let original = self.desktop.key;
        let original_enabled = self.desktop.launcher;
        self.desktop.launcher = true;
        let mods = MOD_CONTROL.0 | MOD_ALT.0 | MOD_SHIFT.0;
        let key = VK_F8.0 as u32;
        Item::Key.activate(self, 0., 0.)?;
        self.record_launcher_key(key, 0)?;
        let invalid = self.desktop.recording && self.desktop.key == original;
        RegisterHotKey(Some(self.hwnd), 0x598, HOT_KEY_MODIFIERS(mods), key)?;
        let conflict = self.record_launcher_key(key, mods);
        UnregisterHotKey(Some(self.hwnd), 0x598)?;
        conflict?;
        let kept = self.desktop.recording && self.desktop.key == original;
        self.record_launcher_key(key, mods)?;
        let recorded = self.desktop.key == launcher_keys::encode(mods, key).unwrap()
            && !self.desktop.recording;
        self.desktop.key = launcher_keys::NONE;
        self.sync_desktop()?;
        let saved = launcher_keys::label(self.desktop.key) == "Ctrl+Alt+Shift+F8";
        Item::Key.activate(self, 0., 0.)?;
        self.record_launcher_key(VK_ESCAPE.0 as u32, 0)?;
        let cancelled = saved && !self.desktop.recording;
        Item::Key.activate(self, 0., 0.)?;
        self.record_launcher_key(VK_DELETE.0 as u32, 0)?;
        let cleared = self.desktop.key == launcher_keys::NONE;
        self.library
            .execute(
                "INSERT OR REPLACE INTO desktop_settings VALUES('launcher_key',?)",
                [original as i64],
            )
            .map_err(spaces::database_error)?;
        self.sync_desktop()?;
        self.desktop.launcher = original_enabled;
        self.smoke_results["launcher_record_conflict_clear_and_restore_pass"] =
            (invalid && kept && recorded && saved && cancelled && cleared).into();
        Ok(())
    }
    pub(crate) unsafe fn show_launcher(&mut self) -> Result<()> {
        if self.desktop.small {
            std::process::Command::new(
                std::env::current_exe().map_err(|e| Error::new(E_FAIL, e.to_string()))?,
            )
            .arg("--quick-window")
            .spawn()
            .map_err(|e| Error::new(E_FAIL, e.to_string()))?;
        } else {
            if IsIconic(self.hwnd).as_bool() {
                let _ = ShowWindow(self.hwnd, SW_RESTORE);
            }
            let _ = SetForegroundWindow(self.hwnd);
            self.action(Action::Address)?;
        }
        Ok(())
    }
    pub(crate) unsafe fn open_mail(&mut self, uri: &str, external: bool) -> Result<()> {
        if !valid_mailto(uri) {
            return Err(Error::new(E_INVALIDARG, "Invalid email link."));
        }
        let mut provider = if let Some((db, _)) = &self.private_home {
            db.query_row(
                "SELECT value FROM desktop_settings WHERE key='mail_provider'",
                [],
                |r| r.get::<_, usize>(0),
            )
            .optional()
            .map_err(spaces::database_error)?
            .unwrap_or(0)
            .min(MAIL.len() - 1)
        } else {
            self.desktop.provider
        };
        if external && provider == 0 {
            let Some(i) = self.choose(90., 70., MAIL[1..].iter().copied(), "")? else {
                return Ok(());
            };
            provider = i + 1;
        }
        if provider == 0 {
            return open_uri(self.hwnd, uri);
        }
        if let Some(url) = compose(uri, provider) {
            if self.private_folder.is_some() {
                std::process::Command::new(
                    std::env::current_exe().map_err(|e| Error::new(E_FAIL, e.to_string()))?,
                )
                .args(["--open-full", &url])
                .spawn()
                .map_err(|e| Error::new(E_FAIL, e.to_string()))?;
            } else {
                self.action(Action::New(url))?;
            }
        }
        Ok(())
    }
}
pub(crate) unsafe fn open_uri(hwnd: HWND, uri: &str) -> Result<()> {
    let result = ShellExecuteW(
        Some(hwnd),
        w!("open"),
        PCWSTR(wide(uri).as_ptr()),
        None,
        None,
        SW_SHOWNORMAL,
    );
    if result.0 as isize <= 32 {
        return Err(Error::new(
            E_FAIL,
            "Windows could not open this destination.",
        ));
    }
    Ok(())
}
unsafe fn set_value(path: &str, name: &str, value: &str) -> Result<()> {
    let data = wide(value);
    RegSetKeyValueW(
        HKEY_CURRENT_USER,
        PCWSTR(wide(path).as_ptr()),
        PCWSTR(wide(name).as_ptr()),
        REG_SZ.0,
        Some(data.as_ptr().cast()),
        (data.len() * 2) as u32,
    )
    .ok()
}
unsafe fn register_associations(mail: bool) -> Result<()> {
    let exe = std::env::current_exe().map_err(|e| Error::new(E_FAIL, e.to_string()))?;
    let exe = exe
        .to_str()
        .ok_or_else(|| Error::new(E_FAIL, "Invalid application path."))?;
    let cap = r"Software\AerisBrowser\Capabilities";
    let id = if mail {
        "AerisBrowser.Mail"
    } else {
        "AerisBrowser.URL"
    };
    let verb = if mail { "--compose" } else { "--open" };
    let class = format!(r"Software\Classes\{id}");
    set_value(
        &class,
        "",
        if mail {
            "Silune email link"
        } else {
            "Silune web link"
        },
    )?;
    set_value(&class, "URL Protocol", "")?;
    set_value(
        &format!(r"{class}\shell\open\command"),
        "",
        &format!(r#""{exe}" {verb} "%1""#),
    )?;
    set_value(cap, "ApplicationName", "Silune")?;
    set_value(
        cap,
        "ApplicationDescription",
        "Silune web browser for Windows",
    )?;
    set_value(cap, "ApplicationIcon", &format!("{exe},0"))?;
    for protocol in if mail {
        &["mailto"][..]
    } else {
        &["http", "https"][..]
    } {
        set_value(&format!(r"{cap}\URLAssociations"), protocol, id)?;
    }
    set_value(r"Software\RegisteredApplications", "AerisBrowser", cap)
}
pub fn valid_mailto(uri: &str) -> bool {
    uri.get(..7)
        .is_some_and(|s| s.eq_ignore_ascii_case("mailto:"))
        && uri.len() <= 16384
        && !uri.chars().any(char::is_control)
}
fn display_rate(hwnd: HWND) -> Option<u32> {
    use windows::Win32::Graphics::Gdi::*;
    unsafe {
        let monitor = MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST);
        let mut info = MONITORINFOEXW::default();
        info.monitorInfo.cbSize = std::mem::size_of::<MONITORINFOEXW>() as u32;
        if !GetMonitorInfoW(monitor, &mut info.monitorInfo).as_bool() {
            return None;
        }
        let mut mode = DEVMODEW {
            dmSize: std::mem::size_of::<DEVMODEW>() as u16,
            ..Default::default()
        };
        (EnumDisplaySettingsW(
            PCWSTR(info.szDevice.as_ptr()),
            ENUM_CURRENT_SETTINGS,
            &mut mode,
        )
        .as_bool()
            && mode.dmDisplayFrequency > 1)
            .then_some(mode.dmDisplayFrequency)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn mail_fields_keep_addresses_and_escaping() {
        let s = "mailto:ann+work@example.test?to=b%40test&subject=R%26D&body=Line%201%0ALine%202";
        assert_eq!(compose(s,1).unwrap(),"https://mail.google.com/mail/?view=cm&fs=1&to=ann%2Bwork%40example.test%2Cb%40test&su=R%26D&body=Line%201%0ALine%202");
        assert!(compose("mailto:a?subject=x%0Ay", 1)
            .unwrap()
            .ends_with("su=x%20y"));
        assert!(compose("https://example.test", 4).is_none());
    }
}
