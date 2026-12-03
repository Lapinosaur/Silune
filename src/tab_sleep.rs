use crate::workspace_settings::Item;
use crate::*;
use std::time::{Duration, SystemTime, UNIX_EPOCH};
use webview2_com::{
    AddScriptToExecuteOnDocumentCreatedCompletedHandler, TrySuspendCompletedHandler,
};

use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
use windows::Win32::System::Memory::{
    CreateMemoryResourceNotification, LowMemoryResourceNotification,
    QueryMemoryResourceNotification,
};

use windows::Win32::System::JobObjects::{
    JobObjectExtendedLimitInformation, QueryInformationJobObject,
    JOBOBJECT_EXTENDED_LIMIT_INFORMATION, JOB_OBJECT_LIMIT_PROCESS_MEMORY,
};
use windows::Win32::System::SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX};
use windows::Win32::System::Threading::{
    GetCurrentProcess, GetProcessInformation, ProcessAppMemoryInfo, APP_MEMORY_INFORMATION,
};

#[derive(Clone, Copy, Debug, Default, Eq, Ord, PartialEq, PartialOrd)]
enum Pressure {
    #[default]
    Normal,
    Warning,
    Critical,
}

impl Pressure {
    fn headroom(available: u64, total: u64) -> Self {
        // Cap the watermarks so a large workstation with gigabytes free keeps its normal pace.
        const MIB: u64 = 1024 * 1024;
        if total == 0 {
            Self::Normal
        } else if available <= (total / 25).min(256 * MIB) {
            Self::Critical
        } else if available <= (total / 10).min(1024 * MIB) {
            Self::Warning
        } else {
            Self::Normal
        }
    }

    fn system(status: &MEMORYSTATUSEX) -> Self {
        // Windows reports the smaller of the system and this process's commit limits.
        Self::headroom(status.ullAvailPhys, status.ullTotalPhys).max(Self::headroom(
            status.ullAvailPageFile,
            status.ullTotalPageFile,
        ))
    }

    fn sleep_after(self, normal: Duration) -> Duration {
        match self {
            Self::Normal => normal,
            Self::Warning => normal.min(Duration::from_secs(5 * 60)),
            Self::Critical => Duration::ZERO,
        }
    }
}

pub struct MemoryPressure {
    signal: Option<OwnedHandle>,
    level: Pressure,
}
impl MemoryPressure {
    pub(super) unsafe fn new() -> Self {
        let signal = CreateMemoryResourceNotification(LowMemoryResourceNotification)
            .ok()
            .map(|h| OwnedHandle::from_raw_handle(h.0));
        Self {
            signal,
            level: Pressure::Normal,
        }
    }
    fn private_commit() -> Option<u64> {
        let mut usage = APP_MEMORY_INFORMATION::default();
        unsafe {
            GetProcessInformation(
                GetCurrentProcess(),
                ProcessAppMemoryInfo,
                (&raw mut usage).cast(),
                size_of::<APP_MEMORY_INFORMATION>() as u32,
            )
        }
        .ok()?;
        Some(usage.PrivateCommitUsage)
    }

    fn job_pressure() -> Option<Pressure> {
        let mut info = JOBOBJECT_EXTENDED_LIMIT_INFORMATION::default();
        unsafe {
            QueryInformationJobObject(
                None,
                JobObjectExtendedLimitInformation,
                (&raw mut info).cast(),
                size_of::<JOBOBJECT_EXTENDED_LIMIT_INFORMATION>() as u32,
                None,
            )
        }
        .ok()?;
        if !info
            .BasicLimitInformation
            .LimitFlags
            .contains(JOB_OBJECT_LIMIT_PROCESS_MEMORY)
        {
            return None;
        }
        let limit = info.ProcessMemoryLimit as u64;
        Some(Pressure::headroom(
            limit.saturating_sub(Self::private_commit()?),
            limit,
        ))
    }

    fn sample(&self) -> Option<Pressure> {
        let mut state = BOOL(0);
        let low = self.signal.as_ref().and_then(|handle| unsafe {
            QueryMemoryResourceNotification(HANDLE(handle.as_raw_handle()), &mut state)
                .ok()
                .map(|()| state.as_bool())
        });
        if low == Some(true) {
            return Some(Pressure::Critical);
        }
        let mut status = MEMORYSTATUSEX {
            dwLength: size_of::<MEMORYSTATUSEX>() as u32,
            ..Default::default()
        };
        unsafe { GlobalMemoryStatusEx(&mut status) }
            .ok()
            .map(|()| Pressure::system(&status))
            .or(low.map(|_| Pressure::Normal))
            .max(Self::job_pressure())
    }
}

fn close_due(hours: u64, idle: Duration, protected: bool) -> bool {
    !protected && hours != 0 && idle >= Duration::from_secs(hours * 3600)
}

pub struct Rest {
    seen: Cell<Instant>,
    last_left: Cell<u64>,
    pub(super) last_viewed: Cell<Option<u64>>,
    retry: Cell<Option<Instant>>,
    split_retry: Cell<Option<Instant>>,
    pub(super) pending: Cell<bool>,
    asleep: Cell<bool>,
    pub(super) retiring_twin: Cell<bool>,
    pub(super) peer_check: Rc<Cell<Option<crate::twin_idle::Check>>>,
}
impl Default for Rest {
    fn default() -> Self {
        Self {
            seen: Cell::new(Instant::now()),
            last_left: Cell::new(unix_seconds()),
            last_viewed: Cell::new(None),
            retry: Cell::new(None),
            split_retry: Cell::new(None),
            pending: Cell::new(false),
            asleep: Cell::new(false),
            retiring_twin: Cell::new(false),
            peer_check: Default::default(),
        }
    }
}
pub(super) fn unix_seconds() -> u64 {
    #[cfg(test)]
    if let Some(now) = tests::fixture_time() {
        return now;
    }
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs()
}
impl Rest {
    pub(super) fn inactive_seconds(&self) -> Option<u64> {
        self.last_viewed
            .get()
            .map(|t| unix_seconds().saturating_sub(t))
    }
    pub(super) fn viewed(&self) {
        self.touch();
        self.last_viewed.set(Some(self.touched()));
    }
    pub(super) fn retry_peer_check(&self, seconds: u64) {
        let due = Instant::now().checked_sub(Duration::from_secs(60 - seconds));
        self.retry.set(due);
        self.split_retry.set(due);
    }
    pub(super) fn touched(&self) -> u64 {
        self.last_left.get()
    }
    pub(super) fn restore_touch(&self, previous: Option<u64>) {
        let now = unix_seconds();
        self.last_left
            .set(previous.filter(|v| *v > 0).unwrap_or(now).min(now));
    }
    pub(super) fn touch(&self) {
        self.peer_check.set(None);
        self.last_left.set(unix_seconds());
        self.seen.set(Instant::now());
        self.retry.set(None);
        self.split_retry.set(None);
    }
    pub(super) fn asleep(&self) -> bool {
        self.asleep.get()
    }
    pub(super) unsafe fn wake(&self, tab: &Tab) -> Result<()> {
        self.touch();
        // A TrySuspend already in flight will recheck visibility in its callback.
        if self.asleep.get() {
            if let Some(web) = &tab.web {
                web.cast::<ICoreWebView2_3>()?.Resume()?;
            }
            self.asleep.set(false);
        }
        Ok(())
    }
}

pub(crate) unsafe fn watch_capture(web: &ICoreWebView2, preview: bool) -> Result<()> {
    web.AddScriptToExecuteOnDocumentCreated(
        PCWSTR(
            wide(
                &include_str!("../target/web/capture-activity.js")
                    .replace("PEEK_CAPTURE", if preview { "true" } else { "false" }),
            )
            .as_ptr(),
        ),
        &AddScriptToExecuteOnDocumentCreatedCompletedHandler::create(Box::new(|status, _| status)),
    )
}

impl Tab {
    pub(super) unsafe fn probe_idle_documents(
        &self,
        web: &ICoreWebView2,
        done: impl Fn(bool) + 'static,
    ) {
        let Some((frames, revision)) = self.player_documents.idle_snapshot() else {
            done(false);
            return;
        };
        let documents = Rc::downgrade(&self.player_documents);
        let started = Instant::now();
        let frame_count = frames.len();
        let remaining = Cell::new(frame_count + 1);
        let children = Cell::new(0usize);
        let safe = Cell::new(true);
        let report = Rc::new(move |count: Option<usize>| {
            if let Some(count) = count.filter(|&n| n <= frame_count) {
                children.set(children.get() + count);
            } else {
                safe.set(false);
            }
            remaining.set(remaining.get() - 1);
            if remaining.get() == 0 {
                // Every live child must have answered, including descendants of frames
                // on runtimes that do not expose the nested-frame notification.
                done(documents.upgrade().is_some_and(|docs| {
                    docs.confirm_idle(
                        revision,
                        started,
                        safe.get() && children.get() == frame_count,
                    )
                }));
            }
        });
        let handler = || {
            let report = report.clone();
            ExecuteScriptCompletedHandler::create(Box::new(move |status, value| {
                report(if status.is_ok() {
                    value.parse::<usize>().ok()
                } else {
                    None
                });
                Ok(())
            }))
        };
        let activity = include_str!("../target/web/tab-safe-to-rest.js")
            .trim()
            .trim_end_matches(';');
        let probe = format!("({activity}) ? window.frames.length : -1");
        let root = if self.assistant.is_some() {
            let assistant = include_str!("../target/web/assistant-idle.js")
                .trim()
                .trim_end_matches(';');
            wide(&format!("({assistant}) ? ({probe}) : -1"))
        } else {
            wide(&probe)
        };
        if web
            .ExecuteScript(PCWSTR(root.as_ptr()), &handler())
            .is_err()
        {
            report(None);
        }
        if !frames.is_empty() {
            let source = wide(&probe);
            for frame in frames {
                if frame
                    .ExecuteScript(PCWSTR(source.as_ptr()), &handler())
                    .is_err()
                {
                    report(None);
                }
            }
        }
    }
}

impl App {
    pub(crate) unsafe fn verify_native_sleep(&mut self) -> Result<()> {
        const PAGE: &str = "https://allowed.aeris.test/index.html?sleep";
        const SITE: &str = "https://allowed.aeris.test";
        const PARKED: i64 = -249;
        let index = self.tabs.iter().position(|tab| tab.url == PAGE);
        match self.smoke_step {
            246 => {
                self.add_tab(PAGE.into())?;
                self.smoke_step = 247;
            }
            247 if index.is_some_and(|i| self.tabs[i].progress.ready) => {
                let i = index.unwrap();
                self.action(Action::Select(0))?;
                let profile = self.tabs[i].profile;
                self.toggle_awake(profile, "allowed.aeris.test", false)?;
                self.tabs[i]
                    .rest
                    .seen
                    .set(Instant::now() - Duration::from_secs(31 * 60));
                self.manage_idle_tabs()?;
                let excluded =
                    self.tabs[i].rest.retry.get().is_some() && !self.tabs[i].rest.pending.get();
                self.smoke_results["idle_site_exception_pass"] = excluded.into();
                self.toggle_awake(profile, "allowed.aeris.test", true)?;
                self.tabs[i].rest.retry.set(None);
                self.tabs[i].rest.seen.set(Instant::now());
                self.memory_pressure.level = Pressure::Normal;
                let normal = self.idle_action(&self.tabs[i]).is_none();
                let signal = self.memory_pressure.sample().is_some();
                self.memory_pressure.level = Pressure::Critical;
                let critical_sleeps = self.idle_action(&self.tabs[i]) == Some(false);
                self.memory_pressure.level = Pressure::Warning;
                self.tabs[i]
                    .rest
                    .seen
                    .set(Instant::now() - Duration::from_secs(299));
                let recent_stays_awake = self.idle_action(&self.tabs[i]).is_none();
                self.tabs[i]
                    .rest
                    .seen
                    .set(Instant::now() - Duration::from_secs(300));
                let older_sleeps = self.idle_action(&self.tabs[i]) == Some(false);
                self.inspect_idle_tabs(Pressure::Warning)?;
                self.smoke_results["graded_memory_pressure_deadlines_pass"] =
                    (recent_stays_awake && older_sleeps && critical_sleeps).into();
                self.smoke_results["memory_pressure_signal_and_policy_pass"] = (signal
                    && normal
                    && critical_sleeps
                    && self.idle_action(&self.tabs[0]).is_none())
                .into();
                self.smoke_step = 248;
            }
            248 if index.is_some_and(|i| self.tabs[i].rest.asleep.get()) => {
                let i = index.unwrap();
                let web = self.tabs[i]
                    .web
                    .as_ref()
                    .unwrap()
                    .cast::<ICoreWebView2_3>()?;
                let mut status = BOOL(0);
                web.IsSuspended(&mut status)?;
                if !status.as_bool() {
                    return Err(Error::new(
                        E_FAIL,
                        "The background WebView did not suspend.",
                    ));
                }
                self.action(Action::Select(i))?;
                web.IsSuspended(&mut status)?;
                if status.as_bool() {
                    return Err(Error::new(
                        E_FAIL,
                        "Selecting the sleeping tab did not resume it.",
                    ));
                }
                if self.smoke_results["memory_warning_suspend_and_resume_pass"].is_null() {
                    self.smoke_results["memory_warning_suspend_and_resume_pass"] = true.into();
                    self.action(Action::Select(0))?;
                    self.inspect_idle_tabs(Pressure::Critical)?;
                    return Ok(());
                }
                self.smoke_results["memory_critical_suspend_and_resume_pass"] = true.into();
                self.smoke_step = 249;
            }
            249 => {
                let i = index.unwrap();
                self.set_pin(i, true)?;
                self.action(Action::Select(0))?;
                self.tabs[i]
                    .rest
                    .seen
                    .set(Instant::now() - Duration::from_secs(121 * 60));
                if self.idle_action(&self.tabs[i]).is_some() {
                    return Err(Error::new(
                        E_FAIL,
                        "An active-Space pin was eligible to sleep.",
                    ));
                }
                let tab = self.tabs.remove(i);
                self.spaces.parked.entry(PARKED).or_default().tabs.push(tab);
                let hwnd = self.hwnd;
                self.smoke_step = 174;
                self.write_site_permission(
                    SITE,
                    COREWEBVIEW2_PERMISSION_KIND_NOTIFICATIONS,
                    COREWEBVIEW2_PERMISSION_STATE_ALLOW,
                    move |r| emit(hwnd, Event::ClickProbe(174, r.is_ok())),
                )?;
            }
            175 | 179 => {
                let tab = &self.spaces.parked[&PARKED].tabs[0];
                tab.rest.retry.set(None);
                self.smoke_step += 1;
                self.inspect_idle_tabs(Pressure::Normal)?;
            }
            177 => {
                let tab = &self.spaces.parked[&PARKED].tabs[0];
                let mut suspended = BOOL(0);
                tab.web
                    .as_ref()
                    .unwrap()
                    .cast::<ICoreWebView2_3>()?
                    .IsSuspended(&mut suspended)?;
                if suspended.as_bool() || tab.rest.pending.get() {
                    return Err(Error::new(
                        E_FAIL,
                        "A notification-enabled pin was suspended.",
                    ));
                }
                let hwnd = self.hwnd;
                self.smoke_step = 178;
                self.write_site_permission(
                    SITE,
                    COREWEBVIEW2_PERMISSION_KIND_NOTIFICATIONS,
                    COREWEBVIEW2_PERMISSION_STATE_DEFAULT,
                    move |r| emit(hwnd, Event::ClickProbe(178, r.is_ok())),
                )?;
            }
            180 if self.spaces.parked[&PARKED].tabs[0].rest.asleep() => {
                let tab = self.spaces.parked.remove(&PARKED).unwrap().tabs.remove(0);
                let web = tab.web.as_ref().unwrap().cast::<ICoreWebView2_3>()?;
                let mut suspended = BOOL(0);
                web.IsSuspended(&mut suspended)?;
                let slept = suspended.as_bool();
                let id = tab.id;
                self.tabs.push(tab);
                self.action(Action::Select(self.tabs.len() - 1))?;
                web.IsSuspended(&mut suspended)?;
                self.smoke_results["parked_pin_suspend_and_resume_pass"] =
                    (slept && !suspended.as_bool()).into();
                self.remove_tab(id, false)?;
                self.action(Action::Select(0))?;
                self.smoke_results["idle_webview_suspends_and_resumes_pass"] = true.into();
                self.smoke_step = 2;
            }
            _ => {}
        }
        Ok(())
    }
    pub(crate) fn site_keeps_awake(&self, profile: i64, host: &str) -> Result<bool> {
        sleep_exceptions::matches(&self.library, profile, host).map_err(spaces::database_error)
    }
    pub(crate) fn toggle_awake(&self, profile: i64, host: &str, was_set: bool) -> Result<()> {
        let sql = if was_set {
            "DELETE FROM awake_sites WHERE profile=? AND host=?"
        } else {
            "INSERT OR IGNORE INTO awake_sites(profile,host) VALUES(?,?)"
        };
        self.library
            .execute(sql, rusqlite::params![profile, host])
            .map_err(spaces::database_error)?;
        Ok(())
    }
    pub(crate) fn dim_tab(&self, tab: &Tab) -> bool {
        self.workspace.on(Item::DimSleep)
            && (tab.rest.asleep.get() || tab.web.is_none() && !tab.requested.get())
    }
    pub(crate) fn visible_in_deck(&self, id: u64) -> bool {
        self.current().is_some_and(|active| {
            active.id == id
                || self.fullscreen_tab().is_none()
                    && self
                        .split
                        .is_some_and(|p| p.contains(&active.id) && p.contains(&id))
        })
    }
    pub(super) fn idle_blocked(&self, t: &Tab) -> bool {
        self.side_panel.as_ref().is_some_and(|p| p.id == t.id)
            || t.pinned && self.tabs.iter().any(|tab| tab.id == t.id)
            || self.detached.as_ref().is_some_and(|d| d.id == t.id)
            || self.floating_video.as_ref().is_some_and(|p| p.id == t.id)
            || self.system_float == Some(t.id)
            || self
                .video
                .as_ref()
                .is_some_and(|player| player.owns_tab(t.id))
            || self
                .site_popups
                .iter()
                .any(|popup| popup.call_opener == Some(t.id))
            || self.tabs.iter().any(|child| {
                child
                    .opener
                    .as_ref()
                    .is_some_and(|opener| opener.id == t.id)
                    && self.visible_in_deck(child.id)
            })
            || self.visible_in_deck(t.id)
            || self.download_shelf.tab_is_downloading(t.id)
    }
    pub(super) fn touch_expired(&self, touched: u64) -> bool {
        let hours = [0, 12, 24, 168, 720][self.workspace.number(Item::Lifetime)];
        close_due(
            hours,
            Duration::from_secs(unix_seconds().saturating_sub(touched)),
            false,
        )
    }
    pub(super) fn retirement_due(&self, t: &Tab) -> bool {
        let protected = self.private_folder.is_some() || t.pinned || t.named || t.group.is_some();
        !protected && self.touch_expired(t.rest.touched())
    }
    fn idle_action(&self, t: &Tab) -> Option<bool> {
        if self.idle_blocked(t) {
            return None;
        }
        if self.retirement_due(t) && !self.split.is_some_and(|pair| pair.contains(&t.id)) {
            let loose_tab =
                self.tabs.iter().any(|tab| tab.id == t.id)
                    || self.spaces.parked.values().any(|deck| {
                        !deck.in_split(t.id) && deck.tabs.iter().any(|tab| tab.id == t.id)
                    });
            if loose_tab {
                return Some(true);
            }
        }
        let now = t.rest.seen.get().elapsed();
        let minutes = workspace_settings::SLEEP_DELAYS[self.workspace.number(Item::Pace)].0;
        let minutes = if self.workspace.on(Item::SleepBattery)
            && self.effects.power_saver
            && self.visual.on(crate::visual_settings::Item::PowerSaver)
        {
            minutes.min(10)
        } else {
            minutes
        };
        let pressure = if self.workspace.on(Item::SleepPressure) {
            self.memory_pressure.level
        } else {
            Pressure::Normal
        };
        if self.workspace.on(Item::Sleep)
            && now >= pressure.sleep_after(Duration::from_secs(minutes * 60))
            && t.web.is_some()
            && !t.rest.asleep.get()
        {
            Some(false)
        } else {
            None
        }
    }
    pub(super) fn split_decks(&self) -> impl Iterator<Item = ([u64; 2], &[Tab])> {
        self.split
            .map(|pair| (pair, self.tabs.as_slice()))
            .into_iter()
            .chain(
                self.spaces
                    .parked
                    .values()
                    .filter_map(|deck| Some((deck.split?, deck.tabs.as_slice()))),
            )
    }

    fn split_members(pair: [u64; 2], tabs: &[Tab]) -> Option<[&Tab; 2]> {
        let [a, b] = pair;
        if a == b {
            return None;
        }
        Some([
            tabs.iter().find(|t| t.id == a)?,
            tabs.iter().find(|t| t.id == b)?,
        ])
    }

    pub(super) fn idle_address_allowed(&self, tab: &Tab, close: bool) -> Result<bool> {
        if self.page_activity_blocks_idle(tab) {
            return Ok(false);
        }
        if let Some(host) = shield::host(&tab.url) {
            Ok(!self.site_keeps_awake(tab.profile, &host)?)
        } else {
            Ok(close && tab.selected_file())
        }
    }

    pub(super) unsafe fn split_member_ready(&self, t: &Tab) -> Result<bool> {
        if self.idle_blocked(t) || !self.retirement_due(t) || t.rest.pending.get() {
            return Ok(false);
        }
        if !self.idle_address_allowed(t, true)? {
            return Ok(false);
        }
        if let Some(web) = &t.web {
            if !t.progress.ready {
                return Ok(false);
            }
            let mut audio = BOOL(0);
            web.cast::<ICoreWebView2_8>()?
                .IsDocumentPlayingAudio(&mut audio)?;
            Ok(!audio.as_bool())
        } else {
            Ok(!t.requested.get())
        }
    }

    pub(crate) unsafe fn check_split_retirement(
        &mut self,
        members: [(u64, u64); 2],
        checked: usize,
        started: Instant,
    ) -> Result<()> {
        let pair = members.map(|(id, _)| id);
        let Some(tabs) = self
            .split_decks()
            .find(|(ids, _)| *ids == pair)
            .and_then(|(_, tabs)| Self::split_members(pair, tabs))
        else {
            return Ok(());
        };
        if started.elapsed() > Duration::from_secs(30) {
            return Ok(());
        }
        for (index, tab) in tabs.iter().enumerate() {
            let invalidated = index < checked
                && tab.web.is_some()
                && !tab.rest.asleep()
                && !tab.player_documents.idle_confirmed();
            if invalidated || tab.generation != members[index].1 || !self.split_member_ready(tab)? {
                return Ok(());
            }
        }
        for (index, tab) in tabs.iter().enumerate().skip(checked) {
            if let Some(web) = tab.web.as_ref().filter(|_| !tab.rest.asleep.get()) {
                let hwnd = self.hwnd;
                tab.probe_idle_documents(web, move |safe| {
                    if safe {
                        emit(hwnd, Event::SplitIdleProbe(members, index + 1, started));
                    }
                });
                return Ok(());
            }
        }
        self.retire_split(pair)
    }

    pub(crate) unsafe fn manage_idle_tabs(&mut self) -> Result<()> {
        crate::page_activity::resolve_inspector_requests();
        let level = self.memory_pressure.sample().unwrap_or_default();
        self.inspect_idle_tabs(level)
    }
    unsafe fn inspect_idle_tabs(&mut self, level: Pressure) -> Result<()> {
        self.memory_pressure.level = level;
        for tab in &self.tabs {
            if self.visible_in_deck(tab.id) {
                tab.rest.viewed();
            }
        }
        if self.workspace.number(Item::Lifetime) != 0 {
            let due = self
                .split_decks()
                .filter_map(|(pair, tabs)| Self::split_members(pair, tabs))
                .find(|tabs| {
                    tabs.iter().all(|t| {
                        self.retirement_due(t)
                            && !self.idle_blocked(t)
                            && !self.page_activity_blocks_idle(t)
                            && t.rest
                                .split_retry
                                .get()
                                .is_none_or(|tick| tick.elapsed() >= Duration::from_secs(60))
                    })
                });
            if let Some(tabs) = due {
                let started = Instant::now();
                let members = tabs.map(|tab| {
                    tab.rest.split_retry.set(Some(started));
                    (tab.id, tab.generation)
                });
                self.check_split_retirement(members, 0, started)?;
            }
        }
        let mut candidates: Vec<_> = self
            .tabs
            .iter()
            .chain(self.assistant_tabs.iter())
            .chain(self.spaces.parked.values().flat_map(|deck| {
                deck.tabs
                    .iter()
                    .chain(deck.assistants.iter())
                    .chain(deck.panel.iter().filter(|t| t.assistant.is_some()))
            }))
            .filter(|tab| {
                !tab.rest.pending.get()
                    && tab
                        .rest
                        .retry
                        .get()
                        .is_none_or(|tick| tick.elapsed() >= Duration::from_secs(60))
            })
            .filter_map(|tab| self.idle_action(tab).map(|close| (tab, close)))
            .filter(|(tab, _)| !self.page_activity_blocks_idle(tab))
            .collect();
        candidates.sort_by_key(|(tab, _)| tab.rest.seen.get());
        for (tab, close) in candidates {
            if !self.idle_address_allowed(tab, close)? {
                tab.rest.retry.set(Some(Instant::now()));
                continue;
            }
            tab.rest.retry.set(Some(Instant::now()));
            let (id, generation) = (tab.id, tab.generation);
            if tab.rest.asleep.get() || tab.web.is_none() {
                if close {
                    self.retire_tab(id)?;
                }
                return Ok(());
            }
            if !tab.progress.ready {
                continue;
            }
            let web = tab.web.as_ref().unwrap();
            let mut audio = BOOL(0);
            web.cast::<ICoreWebView2_8>()?
                .IsDocumentPlayingAudio(&mut audio)?;
            if audio.as_bool() {
                continue;
            }
            let hwnd = self.hwnd;
            tab.probe_idle_documents(web, move |safe| {
                emit(hwnd, Event::IdleProbe(id, generation, close, safe));
            });
            break;
        }
        Ok(())
    }
    pub(crate) unsafe fn apply_idle_probe(
        &mut self,
        id: u64,
        generation: u64,
        close: bool,
        safe: bool,
    ) -> Result<()> {
        let Some(tab) = self
            .pages()
            .find(|t| t.id == id && t.generation == generation)
        else {
            return Ok(());
        };
        if !safe || !tab.player_documents.idle_confirmed() || self.idle_action(tab) != Some(close) {
            return Ok(());
        }
        if !self.idle_address_allowed(tab, close)? {
            return Ok(());
        }
        if close {
            return self.retire_tab(id);
        }
        if tab.pinned {
            if let Some(web) = &tab.web {
                let hwnd = self.hwnd;
                // An unavailable permission API leaves the pin awake.
                let _ = site_permissions::check_pin_notifications(web, move |granted| {
                    emit(hwnd, Event::ParkedPinChecked(id, generation, granted));
                });
            }
            return Ok(());
        }
        self.suspend_idle(id, generation)
    }
    pub(crate) unsafe fn parked_pin_checked(
        &mut self,
        id: u64,
        generation: u64,
        granted: Option<bool>,
    ) -> Result<()> {
        if self.smoke_step == 176 && self.smoke.is_some() {
            self.smoke_results["parked_notification_pin_stays_awake_pass"] =
                (granted == Some(true)).into();
            self.smoke_step = 177;
        }
        if granted == Some(false) {
            self.suspend_idle(id, generation)?;
        }
        Ok(())
    }
    unsafe fn suspend_idle(&self, id: u64, generation: u64) -> Result<()> {
        let Some(tab) = self
            .pages()
            .find(|tab| tab.id == id && tab.generation == generation)
        else {
            return Ok(());
        };
        if !tab.player_documents.idle_confirmed()
            || self.idle_action(tab) != Some(false)
            || !self.idle_address_allowed(tab, false)?
        {
            return Ok(());
        }
        let Some(web) = &tab.web else {
            return Ok(());
        };
        let hwnd = self.hwnd;
        if !self.preferences.hide_pin_previews && tab.insights.renderer.is_none() {
            tab_insights::request_heap(web, hwnd, id, generation);
        }
        web.cast::<ICoreWebView2_3>()?
            .TrySuspend(&TrySuspendCompletedHandler::create(Box::new(
                move |r, ok| {
                    emit(hwnd, Event::Suspended(id, generation, r.is_ok() && ok));
                    Ok(())
                },
            )))?;
        tab.rest.pending.set(true);
        Ok(())
    }
    pub(crate) unsafe fn finish_suspension(
        &self,
        id: u64,
        generation: u64,
        ok: bool,
    ) -> Result<()> {
        let Some(tab) = self.pages().find(|t| t.id == id) else {
            return Ok(());
        };
        tab.rest.pending.set(false);
        if ok {
            let should_wake = !tab.player_documents.idle_confirmed()
                || tab.generation != generation
                || self.idle_action(tab).is_none()
                || !self.idle_address_allowed(tab, false)?;
            tab.rest.asleep.set(true);
            if should_wake {
                tab.rest.wake(tab)?;
            }
        }
        self.invalidate();
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    thread_local! {
        static CLOCK_FILE: std::cell::OnceCell<PathBuf> = const { std::cell::OnceCell::new() };
    }

    pub(super) fn fixture_time() -> Option<u64> {
        CLOCK_FILE.with(|clock| {
            std::fs::read_to_string(clock.get()?)
                .ok()?
                .trim()
                .parse()
                .ok()
        })
    }

    #[test]
    #[ignore = "Driven by tests/windows/verify_split_archive.py on a disposable desktop"]
    fn split_archive_window() {
        let root = std::fs::canonicalize(std::env::var_os("LOCALAPPDATA").unwrap()).unwrap();
        assert!(root.starts_with(std::fs::canonicalize(std::env::temp_dir()).unwrap()));
        let clock = root.join("split-clock");
        assert!(clock.is_file());
        CLOCK_FILE.with(|slot| slot.set(clock).unwrap());
        assert_eq!(unsafe { crate::run() }.unwrap(), 0);
    }

    #[test]
    fn physical_and_process_commit_headroom_shorten_only_the_sleep_deadline() {
        const MIB: u64 = 1024 * 1024;
        let mut status = MEMORYSTATUSEX {
            ullTotalPhys: 32 * 1024 * MIB,
            ullAvailPhys: 8 * 1024 * MIB,
            ullTotalPageFile: 1024 * MIB,
            ullAvailPageFile: 1024 * MIB,
            ..Default::default()
        };
        assert_eq!(Pressure::system(&status), Pressure::Normal);
        status.ullAvailPhys = 1024 * MIB;
        assert_eq!(Pressure::system(&status), Pressure::Warning);
        status.ullAvailPageFile = 40 * MIB;
        assert_eq!(Pressure::system(&status), Pressure::Critical);
        status.ullAvailPageFile = 100 * MIB;
        status.ullAvailPhys = 2048 * MIB;
        assert_eq!(Pressure::system(&status), Pressure::Warning);
        status.ullAvailPhys = 256 * MIB;
        assert_eq!(Pressure::system(&status), Pressure::Critical);
        let normal = Duration::from_secs(1_800);
        assert_eq!(Pressure::Normal.sleep_after(normal), normal);
        assert_eq!(
            Pressure::Warning.sleep_after(normal),
            Duration::from_secs(300)
        );
        assert_eq!(Pressure::Critical.sleep_after(normal), Duration::ZERO);
    }

    #[test]
    fn a_private_process_limit_supplies_real_windows_pressure_levels() {
        use windows::Win32::System::JobObjects::{
            AssignProcessToJobObject, CreateJobObjectW, SetInformationJobObject,
        };
        const CHILD: &str = "SILUNE_TEST_MEMORY_LIMIT_CHILD";
        if std::env::var_os(CHILD).is_none() {
            let status = std::process::Command::new(std::env::current_exe().unwrap())
                .args(["--exact", "tab_sleep::tests::a_private_process_limit_supplies_real_windows_pressure_levels"])
                .env(CHILD, "1")
                .status().unwrap();
            assert!(status.success());
            return;
        }
        // The limit is scoped to this disposable test process, and never applied to the test runner.
        unsafe {
            let job = CreateJobObjectW(None, None).unwrap();
            let _handle = OwnedHandle::from_raw_handle(job.0);
            AssignProcessToJobObject(job, GetCurrentProcess()).unwrap();
            let mut info = JOBOBJECT_EXTENDED_LIMIT_INFORMATION::default();
            info.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_PROCESS_MEMORY;
            let mut set_limit = |n: u64| {
                info.ProcessMemoryLimit = n as usize;
                SetInformationJobObject(
                    job,
                    JobObjectExtendedLimitInformation,
                    (&raw const info).cast(),
                    size_of::<JOBOBJECT_EXTENDED_LIMIT_INFORMATION>() as u32,
                )
                .unwrap();
            };
            // Reserving heap capacity charges commit without touching the pages or pressuring the desktop.
            let reserve = Vec::<u8>::with_capacity(64 * 1024 * 1024);
            std::hint::black_box(&reserve);
            let used = MemoryPressure::private_commit().unwrap();
            for (budget, expected) in [
                (used * 2, Pressure::Normal),
                (used + used / 13, Pressure::Warning),
                (used + used / 40, Pressure::Critical),
            ] {
                set_limit(budget);
                assert_eq!(MemoryPressure::job_pressure(), Some(expected));
            }
        }
    }

    #[test]
    fn automatic_closure_honors_age_and_protection() {
        assert!(!close_due(0, Duration::from_secs(u64::MAX), false));
        for hours in [12, 24, 168, 720] {
            let threshold = Duration::from_secs(hours * 3600);
            assert!(!close_due(hours, threshold - Duration::from_secs(1), false));
            assert!(close_due(hours, threshold, false));
            assert!(!close_due(hours, threshold, true));
        }
    }
}
