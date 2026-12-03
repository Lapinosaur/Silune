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
    Schedule,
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
pub(crate) const SCHEMA: &str = "
CREATE TABLE IF NOT EXISTS portable_update_stage(
    installation TEXT PRIMARY KEY COLLATE NOCASE, tag TEXT NOT NULL, sha256 TEXT NOT NULL);
CREATE TABLE IF NOT EXISTS portable_update_status(
    installation TEXT PRIMARY KEY COLLATE NOCASE, last_check INTEGER NOT NULL DEFAULT 0,
    hidden_tag TEXT NOT NULL DEFAULT '', attempted_tag TEXT NOT NULL DEFAULT '');
CREATE TABLE IF NOT EXISTS portable_update_feed(
    installation TEXT PRIMARY KEY COLLATE NOCASE, checked_at INTEGER NOT NULL DEFAULT 0,
    tag TEXT NOT NULL DEFAULT '', notes TEXT NOT NULL DEFAULT '', install_tag TEXT NOT NULL DEFAULT '');";

#[derive(Clone, PartialEq)]
struct Staged {
    tag: String,
    expected: String,
}

enum PortableResult {
    Checked(Option<portable_updates::Release>),
    Prepared(Staged, bool),
}
type PortableJob = Receiver<std::io::Result<PortableResult>>;

pub(crate) struct State {
    channel: Option<Channel>,
    repo: Option<&'static str>,
    installation: String,
    automatic: bool,
    scheduled: bool,
    downloading: bool,
    checked_at: i64,
    install_tag: String,
    portable_job: Option<PortableJob>,
    release: Option<portable_updates::Release>,
    staged: Option<Staged>,
    hidden_tag: String,
    attempted_tag: String,
    issue: Option<String>,
    next: Instant,
    sync_at: Instant,
    pending: Option<Receiver<Update>>,
    last: Option<Update>,
    notices: bool,
    refresh_policy: bool,
}

fn preference(db: &rusqlite::Connection, key: &str) -> bool {
    saved_preference(db, key).unwrap_or(true)
}

fn saved_preference(db: &rusqlite::Connection, key: &str) -> Option<bool> {
    db.query_row(
        "SELECT value FROM desktop_settings WHERE key=?",
        [key],
        |r| r.get(0),
    )
    .ok()
}

impl State {
    pub(crate) fn new(db: &rusqlite::Connection) -> Self {
        let channel = channel();
        let installation = portable_updates::install_path().unwrap_or_default();
        let repo = if !installation.is_empty() && channel.is_none() && Package::Current().is_err() {
            portable_updates::repository()
        } else {
            None
        };
        let mut state = Self {
            channel,
            repo,
            installation,
            automatic: true,
            scheduled: true,
            downloading: false,
            checked_at: 0,
            install_tag: String::new(),
            portable_job: None,
            release: None,
            staged: None,
            hidden_tag: String::new(),
            attempted_tag: String::new(),
            issue: None,
            next: Instant::now(),
            sync_at: Instant::now(),
            pending: None,
            last: None,
            notices: true,
            refresh_policy: false,
        };
        state.refresh(db);
        state
    }

    pub(crate) fn refresh(&mut self, db: &rusqlite::Connection) {
        use rusqlite::OptionalExtension;
        if let Some(repo) = self.repo {
            self.automatic = preference(db, "updates.automatic");
            // Preserve the older combined switch until the user chooses separate preferences.
            self.scheduled = saved_preference(db, "updates.schedule").unwrap_or(self.automatic);
            if let Ok(feed) = db.query_row(
                "SELECT checked_at,tag,notes,install_tag FROM portable_update_feed WHERE installation=?",
                [&self.installation], |row| Ok((row.get(0)?,row.get(1)?,row.get(2)?,row.get(3)?)),
            ).optional() {
                let (checked,tag,notes,install_tag) = feed.unwrap_or_default();
                self.checked_at = checked;
                self.install_tag = install_tag;
                self.release = portable_updates::Release::cached(repo,tag,notes);
            }
            if let Ok(pair) = db.query_row(
                "SELECT hidden_tag,attempted_tag FROM portable_update_status WHERE installation=?",
                [&self.installation], |r| Ok((r.get(0)?,r.get(1)?)),
            ).optional() {
                (self.hidden_tag,self.attempted_tag)=pair.unwrap_or_default();
            }
            if let Ok(stage) = db
                .query_row(
                    "SELECT tag,sha256 FROM portable_update_stage WHERE installation=?",
                    [&self.installation],
                    |r| {
                        Ok(Staged {
                            tag: r.get(0)?,
                            expected: r.get(1)?,
                        })
                    },
                )
                .optional()
            {
                self.staged = stage.filter(|s| {
                    portable_updates::newer_release(&s.tag)
                        && s.expected.len() == 64
                        && s.expected.bytes().all(|c| c.is_ascii_hexdigit())
                });
            }
        } else if self.channel.is_none() {
            return;
        }
        if self.refresh_policy {
            self.channel = channel();
            self.refresh_policy = false;
        }
        self.notices = preference(db, "updates.notice");
        self.sync_at = Instant::now() + Duration::from_secs(3);
    }

    pub(crate) fn has_portable_channel(&self) -> bool {
        self.repo.is_some()
    }

    pub(crate) fn about_title(&self) -> String {
        if self.downloading {
            if let Some(r) = &self.release {
                return format!("Downloading Silune {}", r.tag);
            }
        }
        if let Some(stage) = &self.staged {
            return format!("Silune {} is ready", stage.tag);
        }
        if let Some(r) = &self.release {
            return format!("Silune {} is available", r.tag);
        }
        format!("Silune {}", env!("CARGO_PKG_VERSION"))
    }

    fn about_action(&self) -> &'static str {
        if self.downloading {
            "Fetching"
        } else if self.portable_job.is_some() {
            "Checking"
        } else if self.staged.is_some() {
            "Restart"
        } else if self.release.is_some() {
            "Install"
        } else if self.issue.is_some() {
            "Retry"
        } else {
            "Check now"
        }
    }

    fn about_detail(&self) -> String {
        if let Some(error) = &self.issue {
            return error.clone();
        }
        let relevant = self
            .release
            .as_ref()
            .filter(|r| self.downloading || self.tag() == Some(&r.tag));
        if let Some(notes) = relevant.map(|r| r.notes.as_str()).filter(|n| !n.is_empty()) {
            return notes.split_whitespace().collect::<Vec<_>>().join(" ");
        }
        if let Some(stage) = &self.staged {
            return if self.automatic || self.install_tag == stage.tag {
                "Ready the next time you open Silune.".into()
            } else {
                "Choose Restart to install this release.".into()
            };
        }
        if self.downloading {
            return "Downloading and checking the release in the background.".into();
        }
        if self.release.is_some() {
            return "Choose Install to download and verify this release.".into();
        }
        let schedule = if self.scheduled {
            "Hourly checks"
        } else {
            "Manual checks"
        };
        if self.checked_at == 0 {
            return schedule.to_owned();
        }
        let elapsed = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .as_secs()
            .saturating_sub(self.checked_at.max(0) as u64);
        let checked = match elapsed {
            0..60 => "just now".into(),
            60..3600 => format!("{} min ago", elapsed / 60),
            3600..86400 => format!("{} h ago", elapsed / 3600),
            _ => format!("{} d ago", elapsed / 86400),
        };
        format!("Up to date. Checked {checked}. {schedule}.")
    }

    pub(crate) fn issue(&self) -> Option<&str> {
        self.issue.as_deref()
    }

    fn tag(&self) -> Option<&str> {
        self.staged
            .as_ref()
            .map(|s| s.tag.as_str())
            .or_else(|| self.release.as_ref().map(|r| r.tag.as_str()))
    }

    pub(crate) fn notice(&self) -> Option<&'static str> {
        if !self.notices || self.portable_job.is_some() || self.pending.is_some() {
            return None;
        }
        if self.repo.is_some() {
            let tag = self.tag()?;
            if self.hidden_tag == tag {
                return None;
            }
            return Some(if self.staged.is_some() {
                "Restart to update"
            } else {
                "Download update"
            });
        }
        self.last.filter(|u| u.ready()).map(Update::label)
    }

    pub(crate) fn notice_label(&self) -> Option<String> {
        let action = self.notice()?;
        Some(
            self.tag()
                .map_or_else(|| action.to_owned(), |tag| format!("{action} ({tag})")),
        )
    }

    pub(crate) fn dismiss_notice(&mut self, db: &rusqlite::Connection) -> rusqlite::Result<()> {
        if let Some(tag) = self.tag().map(str::to_owned) {
            db.execute(
                "INSERT INTO portable_update_status(installation,hidden_tag) VALUES(?,?)
                ON CONFLICT(installation) DO UPDATE SET hidden_tag=excluded.hidden_tag",
                rusqlite::params![self.installation, tag],
            )?;
            self.hidden_tag = tag;
        } else {
            self.last = None;
        }
        Ok(())
    }

    fn start(&mut self) {
        if let Some(repo) = self.repo {
            if self.portable_job.is_some() {
                return;
            }
            let (tx, rx) = mpsc::channel();
            self.next = Instant::now() + Duration::from_secs(3600);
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

    fn download(&mut self, release: portable_updates::Release, manual: bool) {
        self.downloading = true;
        let (tx, rx) = mpsc::channel();
        self.portable_job = Some(rx);
        self.issue = None;
        std::thread::spawn(move || {
            let result = portable_updates::prepare(&release).map(|expected| {
                PortableResult::Prepared(
                    Staged {
                        tag: release.tag,
                        expected,
                    },
                    manual,
                )
            });
            let _ = tx.send(result);
        });
    }

    fn record_stage(
        &self,
        db: &rusqlite::Connection,
        staged: Staged,
        manual: bool,
    ) -> rusqlite::Result<()> {
        use rusqlite::{OptionalExtension, Transaction, TransactionBehavior};
        let tx = Transaction::new_unchecked(db, TransactionBehavior::Immediate)?;
        let current: Option<String> = tx
            .query_row(
                "SELECT tag FROM portable_update_stage WHERE installation=?",
                [&self.installation],
                |row| row.get(0),
            )
            .optional()?;
        if current.is_none_or(|tag| !portable_updates::newer_than(&tag, &staged.tag)) {
            tx.execute(
                "INSERT OR REPLACE INTO portable_update_stage(installation,tag,sha256) VALUES(?,?,?)",
                rusqlite::params![self.installation, staged.tag, staged.expected],
            )?;
            if manual {
                tx.execute(
                    "INSERT INTO portable_update_feed(installation,install_tag) VALUES(?,?)
                    ON CONFLICT(installation) DO UPDATE SET install_tag=excluded.install_tag",
                    rusqlite::params![self.installation, staged.tag],
                )?;
            }
        }
        tx.commit()
    }

    fn restart(&mut self, db: &rusqlite::Connection) -> std::io::Result<()> {
        let staged = self
            .staged
            .as_ref()
            .ok_or_else(|| std::io::Error::other("The update is no longer ready."))?;
        let sql = std::io::Error::other;
        let tx = db.unchecked_transaction().map_err(sql)?;
        let ours = tx
            .execute(
                "DELETE FROM portable_update_stage WHERE installation=? AND tag=? AND sha256=?",
                rusqlite::params![self.installation, staged.tag, staged.expected],
            )
            .map_err(sql)?;
        if ours == 0 {
            return Err(std::io::Error::other(
                "Another window already handled this update.",
            ));
        }
        if let Err(err) = portable_updates::restart(&staged.expected) {
            if matches!(
                err.kind(),
                std::io::ErrorKind::InvalidData | std::io::ErrorKind::NotFound
            ) {
                tx.commit().map_err(sql)?;
                self.staged = None;
            }
            return Err(err);
        }
        tx.execute(
            "INSERT INTO portable_update_status(installation,attempted_tag) VALUES(?,?)
            ON CONFLICT(installation) DO UPDATE SET attempted_tag=excluded.attempted_tag",
            rusqlite::params![self.installation, staged.tag],
        )
        .map_err(sql)?;
        // The helper waits for this process to exit. Persist the attempt before yielding to it.
        tx.commit().map_err(sql)?;
        let staged = self.staged.take().unwrap();
        self.attempted_tag = staged.tag;
        Ok(())
    }

    pub(crate) fn apply_on_launch(&mut self, db: &rusqlite::Connection) -> bool {
        if self
            .staged
            .as_ref()
            .is_none_or(|stage| !self.automatic && self.install_tag != stage.tag)
            || std::env::var_os("SILUNE_UPDATE_HEALTH_TOKEN").is_some()
        {
            return false;
        }
        match self.restart(db) {
            Ok(()) => true,
            Err(err) => {
                self.issue = Some(err.to_string());
                false
            }
        }
    }

    pub(crate) fn poll(&mut self, db: &rusqlite::Connection) -> bool {
        let mut changed = false;
        if self.repo.is_some() && Instant::now() >= self.sync_at {
            let previous = (
                self.notice_label(),
                self.checked_at,
                self.scheduled,
                self.automatic,
            );
            self.refresh(db);
            changed = previous
                != (
                    self.notice_label(),
                    self.checked_at,
                    self.scheduled,
                    self.automatic,
                );
        }
        if let Some(rx) = &self.portable_job {
            let result = match rx.try_recv() {
                Ok(result) => result,
                Err(TryRecvError::Empty) => return changed,
                Err(_) => Err(std::io::Error::other("Update worker stopped.")),
            };
            self.portable_job = None;
            self.downloading = false;
            match result {
                Ok(PortableResult::Checked(release)) => {
                    self.last = Some(if release.is_some() {
                        Update::Available
                    } else {
                        Update::Current
                    });
                    let (tag, notes) = release
                        .as_ref()
                        .map_or(("", ""), |r| (r.tag.as_str(), r.notes.as_str()));
                    if let Err(error) = db.execute(
                        "INSERT INTO portable_update_feed(installation,checked_at,tag,notes)
                        VALUES(?,unixepoch(),?,?) ON CONFLICT(installation) DO UPDATE SET
                        checked_at=excluded.checked_at, tag=excluded.tag, notes=excluded.notes",
                        rusqlite::params![self.installation, tag, notes],
                    ) {
                        self.issue = Some(error.to_string());
                        return true;
                    }
                    self.refresh(db);
                    if let Some(release) = self.release.clone().filter(|release| {
                        self.automatic
                            && self.attempted_tag != release.tag
                            && self
                                .staged
                                .as_ref()
                                .is_none_or(|s| portable_updates::newer_than(&release.tag, &s.tag))
                    }) {
                        self.download(release, false);
                    }
                }
                Ok(PortableResult::Prepared(staged, manual)) => {
                    if let Err(err) = self.record_stage(db, staged, manual) {
                        self.issue = Some(err.to_string());
                    }
                    self.refresh(db);
                }
                Err(err) => {
                    self.last = Some(Update::Failed);
                    self.issue = Some(err.to_string());
                }
            }
            return true;
        }
        if let Some(rx) = &self.pending {
            let result = match rx.try_recv() {
                Ok(u) => u,
                Err(TryRecvError::Empty) => return changed,
                Err(_) => Update::Failed,
            };
            self.pending = None;
            self.last = Some(result);
            return true;
        }
        if Instant::now() < self.next {
            return changed;
        }
        if self.repo.is_some() && self.scheduled {
            // A persistent lease keeps all windows on one hourly schedule across restarts.
            let due = db.execute(
                "INSERT INTO portable_update_status(installation,last_check) VALUES(?,unixepoch())
                ON CONFLICT(installation) DO UPDATE SET last_check=excluded.last_check
                WHERE last_check<=unixepoch()-3600 OR last_check>unixepoch()",
                [&self.installation],
            );
            if matches!(due, Ok(1)) {
                self.start();
                return true;
            } else {
                self.next = Instant::now() + Duration::from_secs(30);
            }
        } else if self.channel.is_some() {
            self.start();
        }
        changed
    }
}
impl Control {
    pub(crate) fn label(self) -> &'static str {
        match self {
            Self::Policy => "Automatic app updates",
            Self::Schedule => "Check for releases hourly",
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
                Self::Schedule => Toggle(s.scheduled),
                Self::Check => components::Value::ActionDetail {
                    detail: s.about_detail(),
                    action: s.about_action(),
                },
            };
        }
        let Some(c) = &s.channel else {
            return Text("No update channel configured".into());
        };
        match self {
            Self::Policy | Self::Schedule => Text(format!("{}…", c.policy)),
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
            && (self != Self::Schedule || app.update_state.repo.is_some())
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
                    if let Err(error) = state.restart(&app.library) {
                        state.staged = None;
                        return Err(Error::new(E_FAIL, error.to_string()));
                    }
                    app.close_browser_windows()?;
                }
            }
            Self::Check if state.release.is_some() => {
                let release = state.release.clone().unwrap();
                state.download(release, true);
            }
            Self::Check => state.start(),
            Self::Policy if state.repo.is_some() => {
                let value = !state.automatic;
                let tx = app
                    .library
                    .unchecked_transaction()
                    .map_err(spaces::database_error)?;
                tx.execute(
                    "INSERT OR IGNORE INTO desktop_settings VALUES('updates.schedule',?)",
                    [state.scheduled || value],
                )
                .map_err(spaces::database_error)?;
                tx.execute(
                    "INSERT OR REPLACE INTO desktop_settings VALUES('updates.automatic',?)",
                    [value],
                )
                .map_err(spaces::database_error)?;
                tx.commit().map_err(spaces::database_error)?;
                state.refresh(&app.library);
                state.next = Instant::now();
            }
            Self::Schedule => {
                app.library
                    .execute(
                        "INSERT OR REPLACE INTO desktop_settings VALUES('updates.schedule',?)",
                        [!state.scheduled],
                    )
                    .map_err(spaces::database_error)?;
                state.refresh(&app.library);
                state.next = Instant::now();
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
pub(super) fn verify_automatic_download() {
    let db = library::open(true).unwrap();
    let state = || {
        let mut state = State::new(&db);
        state.repo = Some("test/repo");
        state.refresh(&db);
        state
    };
    let mut running = state();
    assert!(running.automatic && running.scheduled && running.notices);
    assert_eq!(running.about_action(), "Check now");
    assert_eq!(running.about_detail(), "Hourly checks");
    assert!(running.poll(&db));
    assert!(running.portable_job.is_some());
    assert_eq!(running.about_action(), "Checking");
    assert!(running.notice().is_none());
    let mut second = state();
    assert!(!second.poll(&db));
    assert!(second.portable_job.is_none());
    let deadline = Instant::now() + Duration::from_secs(15);
    while running.staged.is_none() {
        assert!(
            Instant::now() < deadline && running.issue.is_none(),
            "{:?}",
            running.issue
        );
        std::thread::sleep(Duration::from_millis(20));
        running.poll(&db);
        if running.downloading {
            assert_eq!(running.about_title(), "Downloading Silune v9.0.0");
            assert_eq!(running.about_action(), "Fetching");
        }
    }
    let mut peer = state();
    assert_eq!(peer.tag(), Some("v9.0.0"));
    assert_eq!(peer.about_title(), "Silune v9.0.0 is ready");
    assert_eq!(peer.about_detail(), "Faster startup. Improved playback.");
    assert_eq!(peer.about_action(), "Restart");
    assert!(peer.checked_at > 0);
    assert_eq!(peer.notice(), Some("Restart to update"));
    peer.dismiss_notice(&db).unwrap();
    running.refresh(&db);
    assert!(running.notice().is_none());
    db.execute(
        "INSERT INTO desktop_settings(key,value) VALUES('updates.automatic',0)",
        [],
    )
    .unwrap();
    let mut disabled = state();
    assert!(!disabled.automatic && !disabled.scheduled && !disabled.apply_on_launch(&db));
    let newer = Staged {
        tag: "v10.0.0".into(),
        expected: "a".repeat(64),
    };
    disabled.record_stage(&db, newer, false).unwrap();
    disabled
        .record_stage(&db, running.staged.unwrap(), false)
        .unwrap();
    let mut reopened = state();
    assert_eq!(
        reopened.notice_label().as_deref(),
        Some("Restart to update (v10.0.0)")
    );
    reopened.installation.push_str(".other");
    reopened.refresh(&db);
    assert!(reopened.notice().is_none());

    // The user can retain hourly metadata-only checks while deciding which release to install.
    db.execute(
        "INSERT INTO desktop_settings VALUES('updates.schedule',1)",
        [],
    )
    .unwrap();
    db.execute("DELETE FROM portable_update_stage", []).unwrap();
    db.execute("DELETE FROM portable_update_feed", []).unwrap();
    db.execute("DELETE FROM portable_update_status", [])
        .unwrap();
    let mut offered = state();
    assert!(offered.scheduled && !offered.automatic);
    assert!(offered.poll(&db));
    let settle = |s: &mut State| {
        let deadline = Instant::now() + Duration::from_secs(10);
        while s.portable_job.is_some() {
            assert!(Instant::now() < deadline);
            std::thread::sleep(Duration::from_millis(15));
            s.poll(&db);
        }
        assert!(s.issue.is_none());
    };
    settle(&mut offered);
    assert!(offered.staged.is_none());
    assert_eq!(offered.about_title(), "Silune v9.0.0 is available");
    assert_eq!(offered.about_action(), "Install");
    let mut fresh = state();
    assert_eq!(fresh.about_title(), offered.about_title());
    assert!(fresh.staged.is_none());
    fresh.download(fresh.release.clone().unwrap(), true);
    settle(&mut fresh);
    let reopened = state();
    assert!(!reopened.automatic && reopened.staged.is_some());
    assert_eq!(reopened.install_tag, "v9.0.0");

    // A successful check without a newer version records its completion time for About.
    db.execute("DELETE FROM portable_update_stage", []).unwrap();
    db.execute(
        "UPDATE portable_update_feed SET tag='',notes='',checked_at=unixepoch()-7201",
        [],
    )
    .unwrap();
    let current = state();
    assert_eq!(
        current.about_title(),
        concat!("Silune ", env!("CARGO_PKG_VERSION"))
    );
    assert_eq!(
        current.about_detail(),
        "Up to date. Checked 2 h ago. Hourly checks."
    );
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn portable_has_no_feed_or_activity_and_only_available_updates_raise_a_notice() {
        let db = library::open(true).unwrap();
        let mut s = State::new(&db);
        assert!(s.channel.is_none());
        assert!(!s.poll(&db));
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
