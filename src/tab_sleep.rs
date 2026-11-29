use crate::workspace_settings::Item;
use crate::*;
use std::time::{Duration, SystemTime, UNIX_EPOCH};
use webview2_com::TrySuspendCompletedHandler;

use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
use windows::Win32::System::Memory::{
    CreateMemoryResourceNotification, LowMemoryResourceNotification,
    QueryMemoryResourceNotification,
};

pub struct MemoryPressure {
    signal: Option<OwnedHandle>,
    low: bool,
}
impl MemoryPressure {
    pub(super) unsafe fn new() -> Self {
        let signal = CreateMemoryResourceNotification(LowMemoryResourceNotification)
            .ok()
            .map(|h| OwnedHandle::from_raw_handle(h.0));
        Self { signal, low: false }
    }
    fn sample(&self) -> Option<bool> {
        let mut state = BOOL(0);
        unsafe {
            QueryMemoryResourceNotification(
                HANDLE(self.signal.as_ref()?.as_raw_handle()),
                &mut state,
            )
        }
        .ok()?;
        Some(state.as_bool())
    }
}

fn close_due(hours: u64, idle: Duration, protected: bool) -> bool {
    !protected && hours != 0 && idle >= Duration::from_secs(hours * 3600)
}

pub struct Rest {
    seen: Cell<Instant>,
    last_left: Cell<u64>,
    retry: Cell<Option<Instant>>,
    pending: Cell<bool>,
    asleep: Cell<bool>,
}
impl Default for Rest {
    fn default() -> Self {
        Self {
            seen: Cell::new(Instant::now()),
            last_left: Cell::new(unix_seconds()),
            retry: Cell::new(None),
            pending: Cell::new(false),
            asleep: Cell::new(false),
        }
    }
}
fn unix_seconds() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs()
}
impl Rest {
    pub(super) fn touched(&self) -> u64 {
        self.last_left.get()
    }
    pub(super) fn restore_touch(&self, previous: Option<u64>) {
        let now = unix_seconds();
        self.last_left
            .set(previous.filter(|v| *v > 0).unwrap_or(now).min(now));
    }
    pub(super) fn touch(&self) {
        self.last_left.set(unix_seconds());
        self.seen.set(Instant::now());
        self.retry.set(None);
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

const SAFE_TO_REST: &str = include_str!("../target/web/tab-safe-to-rest.js");

impl App {
    pub(crate) unsafe fn verify_native_sleep(&mut self) -> Result<()> {
        const PAGE: &str = "https://allowed.aeris.test/index.html?sleep";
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
                let normal = self.idle_action(&self.tabs[i]).is_none();
                let signal = self.memory_pressure.sample().is_some();
                self.inspect_idle_tabs(true)?;
                self.smoke_results["memory_pressure_signal_and_policy_pass"] = (signal
                    && normal
                    && self.idle_action(&self.tabs[i]) == Some(false)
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
                self.smoke_step = 249;
            }
            249 => {
                let id = self.tabs[index.unwrap()].id;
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
        self.library
            .query_row(
                "SELECT EXISTS(SELECT 1 FROM awake_sites WHERE profile=? AND host=?)",
                rusqlite::params![profile, host],
                |r| r.get(0),
            )
            .map_err(spaces::database_error)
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
    fn visible_for_rest(&self, id: u64) -> bool {
        self.current().is_some_and(|active| {
            active.id == id
                || self.fullscreen_tab().is_none()
                    && self
                        .split
                        .is_some_and(|p| p.contains(&active.id) && p.contains(&id))
        })
    }
    fn idle_action(&self, t: &Tab) -> Option<bool> {
        if t.pinned
            || self.detached.as_ref().is_some_and(|d| d.id == t.id)
            || self.floating_video.as_ref().is_some_and(|p| p.id == t.id)
            || self.visible_for_rest(t.id)
            || self.download_shelf.has_active_downloads()
        {
            return None;
        }
        let now = t.rest.seen.get().elapsed();
        let hours = [0, 12, 24, 168, 720][self.workspace.number(Item::Lifetime)];
        let protected = self.private_folder.is_some()
            || t.named
            || t.group.is_some()
            || self.split.is_some_and(|pair| pair.contains(&t.id))
            || self.share_tabs && t.twin.is_some();
        let lifetime = Duration::from_secs(unix_seconds().saturating_sub(t.rest.touched()));
        if close_due(hours, lifetime, protected) && self.tabs.iter().any(|t2| t2.id == t.id) {
            return Some(true);
        }
        let minutes = [30, 10, 120][self.workspace.number(Item::Pace)];
        let minutes = if self.effects.power_saver
            && self.visual.on(crate::visual_settings::Item::PowerSaver)
        {
            minutes.min(10)
        } else {
            minutes
        };
        if self.workspace.on(Item::Sleep)
            && (self.memory_pressure.low || now >= Duration::from_secs(minutes * 60))
            && t.web.is_some()
            && !t.rest.asleep.get()
        {
            Some(false)
        } else {
            None
        }
    }
    pub(crate) unsafe fn manage_idle_tabs(&mut self) -> Result<()> {
        let low = self.memory_pressure.sample().unwrap_or(false);
        self.inspect_idle_tabs(low)
    }
    unsafe fn inspect_idle_tabs(&mut self, low: bool) -> Result<()> {
        self.memory_pressure.low = low;
        for tab in &self.tabs {
            if self.visible_for_rest(tab.id) {
                tab.rest.touch();
            }
        }
        for tab in self.tabs.iter().chain(
            self.spaces
                .parked
                .values()
                .flat_map(|deck| deck.tabs.iter()),
        ) {
            let Some(close) = self.idle_action(tab) else {
                continue;
            };
            if tab.rest.pending.get()
                || tab
                    .rest
                    .retry
                    .get()
                    .is_some_and(|tick| tick.elapsed() < Duration::from_secs(60))
            {
                continue;
            }
            let Some(host) = shield::host(&tab.url) else {
                continue;
            };
            if self.site_keeps_awake(tab.profile, &host)? {
                tab.rest.retry.set(Some(Instant::now()));
                continue;
            }
            tab.rest.retry.set(Some(Instant::now()));
            let (id, generation) = (tab.id, tab.generation);
            if tab.rest.asleep.get() || tab.web.is_none() {
                if close {
                    self.close_tab(id)?;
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
            web.ExecuteScript(
                PCWSTR(wide(SAFE_TO_REST).as_ptr()),
                &ExecuteScriptCompletedHandler::create(Box::new(move |r, data| {
                    emit(
                        hwnd,
                        Event::IdleProbe(id, generation, close, r.is_ok() && data == "true"),
                    );
                    Ok(())
                })),
            )?;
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
        if !safe || self.idle_action(tab) != Some(close) {
            return Ok(());
        }
        if let Some(host) = shield::host(&tab.url) {
            if self.site_keeps_awake(tab.profile, &host)? {
                return Ok(());
            }
        }
        if close {
            return self.close_tab(id);
        }
        let Some(web) = &tab.web else {
            return Ok(());
        };
        let hwnd = self.hwnd;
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
            let should_wake = tab.generation != generation || self.idle_action(tab).is_none();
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
