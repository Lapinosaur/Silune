use crate::*;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::io::{Read, Write};
use std::process::{Child, Command, Stdio};
use std::sync::mpsc::{self, Receiver, TryRecvError};
use std::time::Duration;

pub(super) const TIMER: usize = 0x762;
pub(super) const ACK: &[u8; 5] = b"TABOK";
pub(super) const MAX_PACKET: usize = 4 * 1024 * 1024;

#[derive(Serialize, Deserialize)]
pub(super) struct Arrival {
    context: Value,
    url: String,
    extension_origin: Option<String>,
    title: String,
    named: bool,
    group: Option<String>,
    pub(super) pinned: bool,
    pin_id: Option<i64>,
    twin: Value,
    muted: bool,
    memory: tab_restore::Keepsake,
    pub(super) private_session: Option<String>,
    space_name: String,
    profile_name: String,
    storage: i64,
    profile: i64,
    pub(super) bounds: [i32; 4],
}

fn io_error(e: impl std::fmt::Display) -> Error {
    Error::new(E_FAIL, e.to_string())
}

pub(super) fn transferable(url: &str, extension_origin: Option<&str>) -> bool {
    if session::safe_url(url) == url {
        return true;
    }
    let Some((id, path)) = url
        .strip_prefix("chrome-extension://")
        .and_then(|rest| rest.split_once('/'))
    else {
        return false;
    };
    crx::valid_id(id)
        && !path.is_empty()
        && !path.contains('\\')
        && !url.chars().any(char::is_control)
        && extension_origin == Some(&url[..url.len() - path.len()])
}

impl Arrival {
    pub(super) fn valid(&self) -> bool {
        transferable(&self.url, self.extension_origin.as_deref())
    }
    pub(super) fn read() -> Result<Self> {
        let mut bytes = Vec::new();
        std::io::stdin()
            .take(MAX_PACKET as u64 + 1)
            .read_to_end(&mut bytes)
            .map_err(io_error)?;
        if bytes.len() > MAX_PACKET {
            return Err(Error::from(E_INVALIDARG));
        }
        let packet: Self = serde_json::from_slice(&bytes).map_err(io_error)?;
        if !packet.valid() {
            return Err(Error::new(
                E_INVALIDARG,
                "This tab cannot be opened in another window.",
            ));
        }
        Ok(packet)
    }

    pub(super) unsafe fn open(self, app: &mut App) -> Result<()> {
        if self.private_session.is_some() {
            let space = self.context["space"].as_i64().unwrap_or(1);
            app.library
                .execute(
                    "INSERT OR REPLACE INTO profiles(id,name) VALUES(?,?)",
                    rusqlite::params![self.profile, self.profile_name],
                )
                .map_err(spaces::database_error)?;
            app.library
                .execute(
                    "INSERT OR REPLACE INTO spaces(id,profile,name) VALUES(?,?,?)",
                    rusqlite::params![space, self.profile, self.space_name],
                )
                .map_err(spaces::database_error)?;
            if self.storage < 0 {
                app.library
                    .execute("INSERT OR IGNORE INTO isolated_spaces VALUES(?)", [space])
                    .map_err(spaces::database_error)?;
            }
        }
        app.restore_window_context(&self.context)?;
        app.follow_windows_appearance()?;
        self.insert(app, None, tab_drop::Receipt::NewWindow)
    }

    pub(super) unsafe fn insert(
        mut self,
        app: &mut App,
        destination: Option<usize>,
        receipt: tab_drop::Receipt,
    ) -> Result<()> {
        let same_space = self.context["space"].as_i64() == Some(app.spaces.id);
        let shared_identity = same_space && self.private_session.is_none();
        if destination.is_some() && shared_identity {
            let twin = twins::Twin::restore(&self.twin);
            if let Some(i) = app.tabs.iter().position(|t| {
                self.pin_id.is_some() && self.pin_id == t.pin_id
                    || twin
                        .as_ref()
                        .zip(t.twin.as_ref())
                        .is_some_and(|(a, b)| a.id == b.id)
            }) {
                app.action(Action::Select(i))?;
                app.save_session().map_err(spaces::database_error)?;
                return receipt.finish(true);
            }
        }
        if app.tabs.len() >= 32 {
            return Err(Error::new(E_FAIL, "This window has reached its tab limit."));
        }
        if !shared_identity {
            self.pin_id = None;
            self.twin = Value::Null;
        }
        let previous = app.current().map(|t| t.id);
        let index = destination.unwrap_or(app.tabs.len());
        if destination.is_some() {
            if let Some(group) = self.group.as_ref() {
                app.spaces.folded.remove(group);
            }
        }
        app.append_tab(self.url)?;
        let t = app.tabs.last_mut().unwrap();
        if t.url.starts_with("chrome-extension://") {
            t.extension_origin = self.extension_origin;
        }
        t.title = self.title;
        t.named = self.named;
        t.pinned = self.pinned;
        t.pin_id = self.pin_id;
        t.group = self.group;
        t.twin = twins::Twin::restore(&self.twin);
        t.muted.set(self.muted);
        t.keepsake = self.memory;
        t.keepsake.resume(&t.url);
        let id = t.id;
        let needs_pin = t.pinned && t.pin_id.is_none();
        app.tabs[index..].rotate_right(1);
        if let Some(active) = previous.and_then(|id| app.tabs.iter().position(|t| t.id == id)) {
            app.active = active;
        }
        app.arrival_ack = Some((id, receipt));
        let selected = (|| {
            if needs_pin {
                app.set_pin(index, true)?;
            }
            app.action(Action::Select(index))
        })();
        if let Err(e) = selected {
            app.reject_arrival(id);
            return Err(e);
        }
        app.layout();
        app.invalidate();
        Ok(())
    }
}

pub(super) struct Departure {
    preview: Option<(drag_card::Card, f32)>,
    mouse: (f32, f32),
    id: u64,
    url: String,
    child: Option<Child>,
    ready: Receiver<bool>,
    started: Instant,
}

impl App {
    pub(super) unsafe fn reject_arrival(&mut self, id: u64) {
        if self.arrival_ack.as_ref().is_some_and(|(tab, _)| *tab == id) {
            let (_, receipt) = self.arrival_ack.take().unwrap();
            let peer = receipt.is_peer();
            let _ = receipt.finish(false);
            if peer {
                let _ = self.remove_tab_inner(id, false, true);
                let _ = self.save_session();
            }
        }
    }

    pub(super) fn acknowledge_tab(&mut self, id: u64) -> Result<()> {
        if self.arrival_ack.as_ref().is_some_and(|(tab, _)| *tab == id) {
            let (_, receipt) = self.arrival_ack.take().unwrap();
            let saved = self.save_session();
            let peer = receipt.is_peer();
            let signaled = receipt.finish(saved.is_ok());
            if peer && (saved.is_err() || signaled.is_err()) {
                unsafe {
                    self.remove_tab_inner(id, false, true)?;
                }
                self.save_session().map_err(spaces::database_error)?;
            }
            signaled?;
            saved.map_err(spaces::database_error)?;
        }
        Ok(())
    }
    pub(super) unsafe fn detach_at(
        &mut self,
        id: u64,
        x: f32,
        y: f32,
        peer: Option<HWND>,
        preview: Option<(drag_card::Card, f32)>,
    ) -> Result<()> {
        if self.test_session.is_some() || self.departures.iter().any(|d| d.id == id) {
            return Ok(());
        }
        let Some(tab) = self.tabs.iter().find(|t| t.id == id) else {
            return Ok(());
        };
        if !transferable(&tab.url, tab.extension_origin.as_deref()) {
            return Err(Error::new(
                E_INVALIDARG,
                "This tab cannot be opened in another window.",
            ));
        }
        let mut drop_point = POINT {
            x: (x * self.scale).round() as i32,
            y: (y * self.scale).round() as i32,
        };
        ClientToScreen(self.hwnd, &mut drop_point).ok()?;
        let mut info = MONITORINFO {
            cbSize: size_of::<MONITORINFO>() as u32,
            ..Default::default()
        };
        GetMonitorInfoW(
            MonitorFromPoint(drop_point, MONITOR_DEFAULTTONEAREST),
            &mut info,
        )
        .ok()?;
        let area = info.rcWork;
        let mut source = RECT::default();
        GetWindowRect(self.hwnd, &mut source)?;
        let w = (source.right - source.left)
            .min(area.right - area.left)
            .max(1);
        let h = (source.bottom - source.top)
            .min(area.bottom - area.top)
            .max(1);
        let left = (drop_point.x - (78. * self.scale) as i32).clamp(area.left, area.right - w);
        let top = (drop_point.y - (24. * self.scale) as i32).clamp(area.top, area.bottom - h);
        let mut packet = Arrival {
            context: self.window_preferences(),
            url: tab.url.clone(),
            extension_origin: tab.extension_origin.clone(),
            title: tab.title.clone(),
            named: tab.named,
            group: tab.group.clone(),
            pinned: tab.pinned,
            pin_id: tab.pin_id,
            twin: tab
                .twin
                .as_ref()
                .map(twins::Twin::snapshot)
                .unwrap_or_default(),
            muted: tab.muted.get(),
            memory: tab.keepsake.clone(),
            private_session: self
                .private_folder
                .as_ref()
                .and_then(|p| p.file_name())
                .map(|s| s.to_string_lossy().into_owned()),
            space_name: self.spaces.name.clone(),
            profile_name: self.spaces.profile_name.clone(),
            profile: self.spaces.profile,
            storage: self.spaces.store,
            bounds: [left, top, w, h],
        };
        let (sample, position) = mpsc::channel::<Option<(String, i64, i64)>>();
        if let Some(web) = tab
            .web
            .as_ref()
            .filter(|_| tab.url.starts_with("https://") || tab.url.starts_with("http://"))
        {
            let _ = web.ExecuteScript(
                tab_restore::SCROLL_POSITION,
                &ExecuteScriptCompletedHandler::create(Box::new(move |result, data| {
                    let _ = sample.send(if result.is_ok() {
                        serde_json::from_str(&data).ok()
                    } else {
                        None
                    });
                    Ok(())
                })),
            );
        } else {
            drop(sample);
        }
        let peer_delivery = peer
            .map(|hwnd| tab_drop::Delivery::new(self, hwnd, drop_point))
            .transpose()?;
        let mut child = if peer_delivery.is_none() {
            let mut cmd = Command::new(std::env::current_exe().map_err(io_error)?);
            cmd.arg("--take-tab")
                .stdin(Stdio::piped())
                .stdout(Stdio::piped());
            if self.private_folder.is_some() {
                cmd.arg("--private").arg("--home-profile").arg(
                    self.private_home
                        .as_ref()
                        .map_or(self.spaces.profile, |(_, p)| *p)
                        .to_string(),
                );
            }
            let child = cmd.spawn().map_err(io_error)?;
            let _ = AllowSetForegroundWindow(child.id());
            Some(child)
        } else {
            None
        };
        let pipes = child
            .as_mut()
            .map(|c| (c.stdin.take().unwrap(), c.stdout.take().unwrap()));
        let (send, ready) = mpsc::channel();
        let original_url = packet.url.clone();
        std::thread::spawn(move || {
            // The renderer sample and process startup run concurrently. An unresponsive page
            // falls back to its last known reading position without blocking the UI thread.
            if let Ok(Some(at)) = position.recv_timeout(Duration::from_millis(120)) {
                if at.0 == packet.url {
                    packet.memory.position = Some(at);
                }
            }
            if let Some(delivery) = peer_delivery {
                let _ = send.send(delivery.send(&packet));
                return;
            }
            let (mut input, mut output) = pipes.unwrap();
            let wrote = serde_json::to_vec(&packet)
                .is_ok_and(|bytes| bytes.len() <= MAX_PACKET && input.write_all(&bytes).is_ok());
            drop(input);
            let mut ack = [0; 5];
            let _ = send.send(wrote && output.read_exact(&mut ack).is_ok() && &ack == ACK);
        });
        self.departures.push(Departure {
            preview,
            mouse: (x, y),
            id,
            url: original_url,
            child,
            ready,
            started: Instant::now(),
        });
        SetTimer(Some(self.hwnd), TIMER, 16, None);
        Ok(())
    }

    pub(super) unsafe fn poll_departures(&mut self) -> Result<()> {
        for index in (0..self.departures.len()).rev() {
            let d = &mut self.departures[index];
            if let Some((card, grip)) = &d.preview {
                if d.started.elapsed() < Duration::from_millis(160) {
                    card.follow(self.hwnd, self.scale, d.mouse, *grip);
                    if card.landing_active() {
                        continue;
                    }
                }
            }
            let accepted = match d.ready.try_recv() {
                Ok(ok) => ok,
                Err(TryRecvError::Empty)
                    if d.started.elapsed() < Duration::from_secs(30)
                        && d.child
                            .as_mut()
                            .map(Child::try_wait)
                            .transpose()
                            .map_err(io_error)?
                            .flatten()
                            .is_none() =>
                {
                    continue
                }
                Err(_) => false,
            };
            let mut d = self.departures.swap_remove(index);
            if !accepted {
                self.status = if let Some(child) = &mut d.child {
                    let _ = child.kill();
                    "The new window couldn't open the tab."
                } else {
                    "Couldn't move the tab. Use a window with the same profile and browsing session, with room for another tab."
                }.into();
                self.invalidate();
                continue;
            }
            if self.tabs.iter().any(|t| t.id == d.id && t.url == d.url) {
                self.media_chrome.forget(d.id);
                self.extension_panels.retain(|p| p.owner_tab != d.id);
                self.site_popups.retain(|p| p.call_opener != Some(d.id));
                self.remove_tab_inner(d.id, false, true)?;
                self.save_session().map_err(spaces::database_error)?;
            } else if let Some(deck) = self
                .spaces
                .parked
                .values_mut()
                .find(|deck| deck.tabs.iter().any(|t| t.id == d.id && t.url == d.url))
            {
                deck.remove_transferred(d.id);
                self.save_session().map_err(spaces::database_error)?;
            }
        }
        if self.departures.is_empty() {
            let _ = KillTimer(Some(self.hwnd), TIMER);
            if std::mem::take(&mut self.close_after_departure) {
                PostMessageW(Some(self.hwnd), WM_CLOSE, WPARAM(0), LPARAM(0))?;
            }
        }
        Ok(())
    }
}
