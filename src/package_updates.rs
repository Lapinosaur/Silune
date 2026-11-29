use crate::*;
use std::{
    sync::mpsc::{self, Receiver, TryRecvError},
    time::{Duration, Instant},
};
use windows::{
    core::HSTRING,
    ApplicationModel::{Package, PackageSignatureKind, PackageUpdateAvailability as Availability},
    Management::Deployment::PackageManager,
    Win32::System::WinRT::{RoInitialize, RoUninitialize, RO_INIT_MULTITHREADED},
};

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Control {
    Policy,
    Notice,
    Check,
}
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Update {
    Current,
    Available,
    Required,
    Unknown,
    Failed,
}
impl Update {
    fn from_availability(value: Availability) -> Self {
        match value {
            Availability::NoUpdates => Self::Current,
            Availability::Available => Self::Available,
            Availability::Required => Self::Required,
            Availability::Unknown => Self::Unknown,
            _ => Self::Failed,
        }
    }
    fn label(self) -> &'static str {
        match self {
            Self::Current => "Up to date",
            Self::Available => "Update available",
            Self::Required => "Update required",
            Self::Unknown => "Update status unknown",
            Self::Failed => "Could not check",
        }
    }
    fn ready(self) -> bool {
        matches!(self, Self::Available | Self::Required)
    }
}
struct Channel {
    family: String,
    full: HSTRING,
    policy: &'static str,
}
fn channel() -> Option<Channel> {
    let package = Package::Current().ok()?;
    if package.IsDevelopmentMode().ok()?
        || package.SignatureKind().ok()? == PackageSignatureKind::None
    {
        return None;
    }
    let id = package.Id().ok()?;
    let full = id.FullName().ok()?;
    let installed = PackageManager::new()
        .ok()?
        .FindPackageByUserSecurityIdPackageFullName(&HSTRING::new(), &full)
        .ok()?;
    let info = installed.GetAppInstallerInfo().ok()?;
    info.Uri().ok()?;
    let policy = match (info.AutomaticBackgroundTask().ok(), info.OnLaunch().ok()) {
        (Some(true), _) => "Background updates",
        (_, Some(true)) => "Check on launch",
        (Some(false), Some(false)) => "Manual",
        _ => "Managed by Windows",
    };
    Some(Channel {
        family: id.FamilyName().ok()?.to_string(),
        full,
        policy,
    })
}
fn check(full: &HSTRING) -> Result<Update> {
    unsafe {
        RoInitialize(RO_INIT_MULTITHREADED)?;
    }
    let result = (|| {
        let package = PackageManager::new()?
            .FindPackageByUserSecurityIdPackageFullName(&HSTRING::new(), full)?;
        Ok(Update::from_availability(
            package
                .CheckUpdateAvailabilityAsync()?
                .join()?
                .Availability()?,
        ))
    })();
    unsafe {
        RoUninitialize();
    }
    result
}
enum PortableResult {
    Checked(Option<portable_updates::Release>),
    Prepared(String),
}
type PortableJob = Receiver<std::io::Result<PortableResult>>;

pub(crate) struct State {
    channel: Option<Channel>,
    repo: Option<&'static str>,
    automatic: bool,
    portable_job: Option<PortableJob>,
    release: Option<portable_updates::Release>,
    staged: Option<String>,
    issue: Option<String>,
    next: Instant,
    pending: Option<Receiver<Update>>,
    last: Option<Update>,
    notices: bool,
    refresh_policy: bool,
}
impl State {
    pub(crate) fn new(db: &rusqlite::Connection) -> Self {
        let channel = channel();
        let repo = if channel.is_none() && Package::Current().is_err() {
            portable_updates::repository()
        } else {
            None
        };
        Self {
            channel,
            repo,
            automatic: db
                .query_row(
                    "SELECT value FROM desktop_settings WHERE key='updates.automatic'",
                    [],
                    |r| r.get(0),
                )
                .unwrap_or(false),
            portable_job: None,
            release: None,
            staged: None,
            issue: None,
            next: Instant::now(),
            pending: None,
            last: None,
            refresh_policy: false,
            notices: db
                .query_row(
                    "SELECT value FROM desktop_settings WHERE key='updates.notice'",
                    [],
                    |r| r.get(0),
                )
                .unwrap_or(true),
        }
    }
    pub(crate) fn refresh(&mut self, db: &rusqlite::Connection) {
        if self.repo.is_some() {
            self.automatic = db
                .query_row(
                    "SELECT value FROM desktop_settings WHERE key='updates.automatic'",
                    [],
                    |r| r.get(0),
                )
                .unwrap_or(false);
        } else if self.channel.is_none() {
            return;
        }
        if self.refresh_policy {
            self.channel = channel();
            self.refresh_policy = false;
        }
        self.notices = db
            .query_row(
                "SELECT value FROM desktop_settings WHERE key='updates.notice'",
                [],
                |r| r.get(0),
            )
            .unwrap_or(true);
    }
    pub(crate) fn issue(&self) -> Option<&str> {
        self.issue.as_deref()
    }
    pub(crate) fn notice(&self) -> Option<&'static str> {
        self.last
            .filter(|u| self.notices && u.ready())
            .map(Update::label)
    }
    fn start(&mut self) {
        if let Some(repo) = self.repo {
            if self.portable_job.is_some() {
                return;
            }
            let (tx, rx) = mpsc::channel();
            self.next = Instant::now() + Duration::from_secs(6 * 3600);
            self.portable_job = Some(rx);
            self.issue = None;
            std::thread::spawn(move || {
                let _ = tx.send(portable_updates::check(repo).map(PortableResult::Checked));
            });
            return;
        }
        let Some(c) = &self.channel else { return };
        if self.pending.is_some() {
            return;
        }
        let full = c.full.clone();
        let (tx, rx) = mpsc::channel();
        self.next = Instant::now() + Duration::from_secs(3600);
        self.pending = Some(rx);
        std::thread::spawn(move || {
            let _ = tx.send(check(&full).unwrap_or(Update::Failed));
        });
    }
    pub(crate) fn poll(&mut self) -> bool {
        if let Some(rx) = &self.portable_job {
            let result = match rx.try_recv() {
                Ok(result) => result,
                Err(TryRecvError::Empty) => return false,
                Err(_) => Err(std::io::Error::other("Update worker stopped.")),
            };
            self.portable_job = None;
            match result {
                Ok(PortableResult::Checked(release)) => {
                    self.last = Some(if release.is_some() {
                        Update::Available
                    } else {
                        Update::Current
                    });
                    self.release = release;
                }
                Ok(PortableResult::Prepared(expected)) => self.staged = Some(expected),
                Err(err) => {
                    self.last = Some(Update::Failed);
                    self.issue = Some(err.to_string());
                }
            }
            return true;
        }
        if self.channel.is_none()
            && (self.repo.is_none() || !self.automatic || self.release.is_some())
        {
            return false;
        }
        if let Some(rx) = &self.pending {
            let result = match rx.try_recv() {
                Ok(u) => u,
                Err(TryRecvError::Empty) => return false,
                Err(_) => Update::Failed,
            };
            self.pending = None;
            self.last = Some(result);
            return true;
        }
        if Instant::now() >= self.next {
            self.start();
        }
        false
    }
}
impl Control {
    pub(crate) fn label(self) -> &'static str {
        match self {
            Self::Policy => "Automatic app updates",
            Self::Notice => "Show when an update is ready",
            Self::Check => "Check for an app update",
        }
    }
    pub(crate) fn value(self, app: &App) -> components::Value {
        use components::Value::{Text, Toggle};
        let s = &app.update_state;
        if s.repo.is_some() {
            return match self {
                Self::Policy => Toggle(s.automatic),
                Self::Notice => Toggle(s.notices),
                Self::Check => Text(if s.portable_job.is_some() {
                    if s.release.is_some() {
                        "Downloading…".into()
                    } else {
                        "Checking…".into()
                    }
                } else if s.staged.is_some() {
                    "Restart to update…".into()
                } else if let Some(release) = &s.release {
                    format!("Download {}…", release.tag)
                } else if s.issue.is_some() {
                    "Check failed · Retry…".into()
                } else {
                    s.last.map_or("Check now…", Update::label).into()
                }),
            };
        }
        let Some(c) = &s.channel else {
            return Text("No update channel configured".into());
        };
        match self {
            Self::Policy => Text(format!("{}…", c.policy)),
            Self::Notice => Toggle(s.notices),
            Self::Check => Text(
                if s.pending.is_some() {
                    "Checking…"
                } else {
                    s.last.map_or("Check now…", Update::label)
                }
                .into(),
            ),
        }
    }
    pub(crate) fn enabled(self, app: &App) -> bool {
        app.private_folder.is_none()
            && (app.update_state.channel.is_some() || app.update_state.repo.is_some())
            && (self != Self::Check
                || (app.update_state.pending.is_none() && app.update_state.portable_job.is_none()))
    }
    pub(crate) unsafe fn activate(self, app: &mut App) -> Result<()> {
        if !self.enabled(app) {
            return Ok(());
        }
        let state = &mut app.update_state;
        match self {
            Self::Check if state.staged.is_some() => {
                if MessageBoxW(
                    Some(app.hwnd),
                    w!("Close Silune windows and restart to install the verified update?"),
                    w!("Restart to update"),
                    MB_OKCANCEL | MB_DEFBUTTON2 | MB_ICONQUESTION,
                ) == IDOK
                {
                    if let Err(error) = portable_updates::restart(state.staged.as_ref().unwrap()) {
                        state.staged = None;
                        return Err(Error::new(E_FAIL, error.to_string()));
                    }
                    app.close_browser_windows()?;
                }
            }
            Self::Check if state.release.is_some() => {
                let release = state.release.clone().unwrap();
                let (tx, rx) = mpsc::channel();
                state.portable_job = Some(rx);
                state.issue = None;
                std::thread::spawn(move || {
                    let _ =
                        tx.send(portable_updates::prepare(&release).map(PortableResult::Prepared));
                });
            }
            Self::Check => state.start(),
            Self::Policy if state.repo.is_some() => {
                let value = !state.automatic;
                app.library
                    .execute(
                        "INSERT OR REPLACE INTO desktop_settings VALUES('updates.automatic',?)",
                        [value],
                    )
                    .map_err(spaces::database_error)?;
                state.automatic = value;
            }
            Self::Policy => {
                if let Some(current) = &state.channel {
                    desktop_settings::open_uri(
                        app.hwnd,
                        &format!("ms-settings:appsfeatures-app?{}", current.family),
                    )?;
                    state.refresh_policy = true;
                }
            }
            Self::Notice => {
                let value = !state.notices;
                app.library
                    .execute(
                        "INSERT OR REPLACE INTO desktop_settings VALUES('updates.notice',?)",
                        [value],
                    )
                    .map_err(spaces::database_error)?;
                state.notices = value;
            }
        }
        app.invalidate();
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn portable_has_no_feed_or_activity_and_only_available_updates_raise_a_notice() {
        let db = library::open(true).unwrap();
        let mut s = State::new(&db);
        assert!(s.channel.is_none());
        assert!(!s.poll());
        assert!(s.pending.is_none());
        for (value, expected) in [
            (Availability::Available, true),
            (Availability::Required, true),
            (Availability::Unknown, false),
            (Availability::Error, false),
            (Availability::NoUpdates, false),
        ] {
            s.last = Some(Update::from_availability(value));
            s.notices = true;
            assert_eq!(s.notice().is_some(), expected);
            s.notices = false;
            assert!(s.notice().is_none());
        }
    }
}
