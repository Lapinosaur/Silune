//! A floating player reparents the live WebView so streams retain their original page and playback position.
use crate::visual_settings::Item;
use crate::*;
use std::cell::Cell;
use std::time::{Duration, Instant};
mod geometry;
use windows::Win32::Graphics::Gdi::{
    GetMonitorInfoW, MonitorFromWindow, MONITORINFO, MONITOR_DEFAULTTONEAREST,
};

pub(crate) fn focused_smoke() -> bool {
    std::env::var_os("AERIS_SMOKE_FLOAT_ONLY").is_some()
}
const PLAY: u16 = 1;
const MUTE: u16 = 2;
const RETURN: u16 = 4;
pub(crate) const OCCLUSION_TIMER: usize = 106;
pub(crate) enum Command {
    Close,
    Return,
    Play,
    Mute,
    Drag,
    Rewind,
    Forward,
}
pub(crate) struct Candidate {
    pub tab: u64,
    pub profile: i64,
    pub address: String,
    pub automatic: bool,
    ratio: Option<f64>,
    from_site: bool,
    frame: Option<ICoreWebView2Frame2>,
}
pub(crate) struct Player {
    pub id: u64,
    pub automatic: bool,
    pub(super) window: HWND,
    host: HWND,
    web: ICoreWebView2,
    frame: Option<ICoreWebView2Frame2>,
    documents: Rc<sidebar_playback::Documents>,
    messages: i64,
    original_messages: bool,
    state: Box<WindowState>,
}
struct WindowState {
    id: u64,
    owner: HWND,
    controller: ICoreWebView2Controller,
    flicks: Cell<bool>,
    ratio: Cell<f64>,
    drag: Cell<Option<(Instant, RECT)>>,
    latest: Cell<Option<(Instant, i32, i32)>>,
}
fn expression(cmd: &str, automatic: bool) -> String {
    let controls = if matches!(cmd, "handover" | "open") {
        include_str!("../target/web/pip-controls.js")
            .trim()
            .trim_end_matches(';')
    } else {
        "undefined"
    };
    include_str!("../target/web/floating-video.js")
        .replace(
            "SILUNE_MOUNT_CAPTIONS",
            &format!(
                "({})",
                if matches!(cmd, "handover" | "open") {
                    include_str!("../target/web/pip-captions.js")
                        .trim()
                        .trim_end_matches(';')
                } else {
                    "undefined"
                }
            ),
        )
        .replace(
            "SILUNE_MOUNT_GEOMETRY",
            if matches!(cmd, "open" | "handover") {
                include_str!("../target/web/pip-geometry.js")
                    .trim()
                    .trim_end_matches(';')
            } else {
                "undefined"
            },
        )
        .replace(
            "SILUNE_VIDEO_CSS",
            &serde_json::json!(include_str!("design_system/pip-video.css")).to_string(),
        )
        .replace(
            "SILUNE_CAPTION_CSS",
            &serde_json::json!(include_str!("design_system/pip-captions.css")).to_string(),
        )
        .replace(
            "SILUNE_RESIZE_CSS",
            &serde_json::json!(include_str!("design_system/pip-resize.css")).to_string(),
        )
        .replace("PLAYER_COMMAND", cmd)
        .replace("AUTOMATIC", if automatic { "true" } else { "false" })
        .replace("SILUNE_MOUNT_CONTROLS", &format!("({controls})"))
        .replace(
            "SILUNE_PIP_STYLE",
            &serde_json::json!(include_str!("design_system/pip-controls.css")).to_string(),
        )
}
fn script(cmd: &str, automatic: bool) -> Vec<u16> {
    wide(&expression(cmd, automatic))
}

/// A site may enter system PiP before Silune can identify the exact media element.
pub(crate) unsafe fn site_request(app: &App, id: u64) -> Result<()> {
    if app.visual.on(Item::SystemPlayer) || app.floating_video.is_some() {
        return Ok(());
    }
    let Some(tab) = app.current().filter(|t| t.id == id) else {
        return Ok(());
    };
    let Some(web) = tab.web.as_ref() else {
        return Ok(());
    };
    let hwnd = app.hwnd;
    let profile = app.spaces.profile;
    for frame in std::iter::once(None).chain(tab.player_documents.frames().into_iter().map(Some)) {
        let source = frame.clone();
        let address = tab.url.clone();
        let check = ExecuteScriptCompletedHandler::create(Box::new(move |result, data| {
            if let Some(ratio) = result.ok().and_then(|_| geometry::media_ratio(&data)) {
                emit(
                    hwnd,
                    Event::FloatCandidate(Candidate {
                        tab: id,
                        profile,
                        address: address.clone(),
                        automatic: false,
                        from_site: true,
                        ratio: Some(ratio),
                        frame: source.clone(),
                    }),
                );
            }
            Ok(())
        }));
        let query = w!("(()=>{const v=document.pictureInPictureElement;return v instanceof HTMLVideoElement && [v.videoWidth,v.videoHeight]})()");
        if let Some(f) = frame {
            let _ = f.ExecuteScript(query, &check);
        } else {
            web.ExecuteScript(query, &check)?;
        }
    }
    Ok(())
}
pub(crate) unsafe fn request(app: &App, automatic: bool) -> Result<()> {
    let Some(tab) = app.current() else {
        return Ok(());
    };
    let Some(web) = tab.web.as_ref() else {
        return Ok(());
    };
    let (hwnd, id, address) = (app.hwnd, tab.id, tab.url.clone());
    let profile = app.spaces.profile;
    web.ExecuteScript(
        PCWSTR(script("check", automatic).as_ptr()),
        &ExecuteScriptCompletedHandler::create(Box::new(move |result, data| {
            emit(
                hwnd,
                Event::FloatCandidate(Candidate {
                    tab: id,
                    profile,
                    address: address.clone(),
                    automatic,
                    from_site: false,
                    frame: None,
                    ratio: result.ok().and_then(|_| geometry::media_ratio(&data)),
                }),
            );
            Ok(())
        })),
    )
}
unsafe fn work_area(hwnd: HWND) -> Result<RECT> {
    let mut info = MONITORINFO {
        cbSize: size_of::<MONITORINFO>() as u32,
        ..Default::default()
    };
    GetMonitorInfoW(MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST), &mut info).ok()?;
    Ok(info.rcWork)
}
fn corner(area: RECT, size: (i32, i32), right: bool, bottom: bool, margin: i32) -> (i32, i32) {
    let (w, h) = size;
    (
        if right {
            area.right - w - margin
        } else {
            area.left + margin
        },
        if bottom {
            area.bottom - h - margin
        } else {
            area.top + margin
        },
    )
}
unsafe fn snap(hwnd: HWND, delta: (i32, i32)) -> Result<()> {
    let area = work_area(hwnd)?;
    let mut r = RECT::default();
    GetWindowRect(hwnd, &mut r)?;
    let px = GetDpiForWindow(hwnd) as f32 / 96.;
    let (dx, dy) = (i64::from(delta.0).abs(), i64::from(delta.1).abs());
    let horizontal = if dx * 5 >= dy * 2 {
        delta.0 > 0
    } else {
        r.left + r.right > area.left + area.right
    };
    let vertical = if dy * 5 >= dx * 2 {
        delta.1 > 0
    } else {
        r.top + r.bottom > area.top + area.bottom
    };
    let (x, y) = corner(
        area,
        (r.right - r.left, r.bottom - r.top),
        horizontal,
        vertical,
        (12. * px) as i32,
    );
    SetWindowPos(
        hwnd,
        None,
        x,
        y,
        0,
        0,
        SWP_NOSIZE | SWP_NOACTIVATE | SWP_NOZORDER,
    )
}
impl WindowState {
    unsafe fn layout(&self, hwnd: HWND) {
        let mut r = RECT::default();
        if GetClientRect(hwnd, &mut r).is_err() {
            return;
        }
        let _ = self.controller.SetBounds(r);
        let _ = self.controller.NotifyParentWindowPositionChanged();
    }
}
unsafe extern "system" fn window_proc(hwnd: HWND, msg: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *const WindowState;
    if msg == WM_NCCALCSIZE {
        return LRESULT(0);
    }
    if let Some(st) = ptr.as_ref() {
        if let Some(result) = geometry::handle(st, hwnd, msg, w, l) {
            return result;
        }

        match msg {
            WM_DPICHANGED if l.0 != 0 => {
                let r = *(l.0 as *const RECT);
                let _ = SetWindowPos(
                    hwnd,
                    None,
                    r.left,
                    r.top,
                    r.right - r.left,
                    r.bottom - r.top,
                    SWP_NOZORDER | SWP_NOACTIVATE,
                );
                st.layout(hwnd);
                return LRESULT(0);
            }
            WM_SIZE => {
                st.layout(hwnd);
                return LRESULT(0);
            }
            WM_CLOSE => {
                emit(st.owner, Event::FloatControl(st.id, Command::Close));
                return LRESULT(0);
            }
            WM_COMMAND => {
                if w.0 >> 16 != 0 {
                    return DefWindowProcW(hwnd, msg, w, l);
                }
                let cmd = match w.0 as u16 {
                    PLAY => Some(Command::Play),
                    MUTE => Some(Command::Mute),
                    5 => Some(Command::Rewind),
                    6 => Some(Command::Forward),
                    RETURN => Some(Command::Return),
                    _ => None,
                };
                if let Some(c) = cmd {
                    emit(st.owner, Event::FloatControl(st.id, c));
                }
                return LRESULT(0);
            }
            WM_ENTERSIZEMOVE => {
                let mut r = RECT::default();
                if GetWindowRect(hwnd, &mut r).is_ok() {
                    st.drag.set(Some((Instant::now(), r)));
                    st.latest.set(None);
                }
            }
            WM_MOVING => {
                if let Some((when, old)) = st.drag.get() {
                    let r = *(l.0 as *const RECT);
                    let dx = r.left - old.left;
                    let dy = r.top - old.top;
                    if when.elapsed() >= Duration::from_millis(35) {
                        let now = Instant::now();
                        let speed = ((dx as f32).hypot(dy as f32))
                            / when.elapsed().as_secs_f32().max(0.001);
                        let px = GetDpiForWindow(hwnd) as f32 / 96.;
                        st.latest.set(if speed > 550. * px {
                            Some((now, dx, dy))
                        } else {
                            None
                        });
                        st.drag.set(Some((now, r)));
                    }
                }
            }
            WM_EXITSIZEMOVE => {
                st.drag.set(None);
                if let Some((when, dx, dy)) = st.latest.take() {
                    if st.flicks.get() && when.elapsed() < Duration::from_millis(160) {
                        let _ = snap(hwnd, (dx, dy));
                    }
                }
            }
            WM_MOVE => {
                let _ = st.controller.NotifyParentWindowPositionChanged();
            }
            _ => {}
        }
    }
    DefWindowProcW(hwnd, msg, w, l)
}

impl Player {
    unsafe fn create(
        app: &App,
        tab: &Tab,
        ratio: f64,
        automatic: bool,
        from_site: bool,
        frame: Option<ICoreWebView2Frame2>,
    ) -> Result<Self> {
        let ctrl = tab
            .controller
            .clone()
            .ok_or_else(|| Error::from(E_POINTER))?;
        let web = tab.web.clone().ok_or_else(|| Error::from(E_POINTER))?;
        let h = HINSTANCE(GetModuleHandleW(None)?.0);
        let class = w!("AerisFloatingVideo");
        RegisterClassW(&WNDCLASSW {
            lpfnWndProc: Some(window_proc),
            hInstance: h,
            lpszClassName: class,
            hCursor: LoadCursorW(None, IDC_ARROW)?,
            ..Default::default()
        });
        let s = app.scale;
        let area = work_area(app.hwnd)?;
        let (width, height) = geometry::fit((440. * s).round() as i32, ratio, area);
        let (x, y) = corner(area, (width, height), true, true, (12. * s) as i32);
        let win = CreateWindowExW(
            WS_EX_TOOLWINDOW | WS_EX_TOPMOST,
            class,
            w!("Floating video"),
            WS_POPUP | WS_THICKFRAME | WS_CLIPCHILDREN,
            x,
            y,
            width,
            height,
            None,
            None,
            Some(h),
            None,
        )?;
        geometry::style(win);
        let result = (|| -> Result<Self> {
            ctrl.SetParentWindow(win)?;
            let state = Box::new(WindowState {
                id: tab.id,
                owner: app.hwnd,
                controller: ctrl.clone(),
                flicks: Cell::new(app.visual.on(Item::FloatFlick)),
                ratio: Cell::new(ratio),
                drag: Cell::new(None),
                latest: Cell::new(None),
            });
            let settings = web.Settings()?;
            let mut original = BOOL(0);
            settings.IsWebMessageEnabled(&mut original)?;
            let mut messages = 0;
            let owner = app.hwnd;
            let id = tab.id;
            web.add_WebMessageReceived(
                &webview2_com::WebMessageReceivedEventHandler::create(Box::new(move |_, arg| {
                    if let Some(arg) = arg {
                        let value = browser::take_string(|p| arg.TryGetWebMessageAsString(p))
                            .unwrap_or_default();
                        if geometry::receive(win, &value) {
                            return Ok(());
                        }
                        let control = match value.as_str() {
                            "aeris-float-gone" | "aeris-float-close" => Some(Command::Close),
                            "aeris-float-return" => Some(Command::Return),
                            "aeris-float-drag" => Some(Command::Drag),
                            _ => None,
                        };
                        if let Some(control) = control {
                            emit(owner, Event::FloatControl(id, control));
                            return Ok(());
                        }
                        let delta = match value.as_str() {
                            "aeris-float-e" => Some((100, 0)),
                            "aeris-float-w" => Some((-100, 0)),
                            "aeris-float-n" => Some((0, -100)),
                            "aeris-float-s" => Some((0, 100)),
                            "aeris-float-en" => Some((100, -100)),
                            "aeris-float-es" => Some((100, 100)),
                            "aeris-float-wn" => Some((-100, -100)),
                            "aeris-float-ws" => Some((-100, 100)),
                            _ => None,
                        };
                        if let Some((dx, dy)) = delta {
                            emit(owner, Event::FloatFlick(id, dx, dy));
                        }
                    }
                    Ok(())
                })),
                &mut messages,
            )?;
            let mount = script(if from_site { "handover" } else { "open" }, automatic);
            let mounted = ExecuteScriptCompletedHandler::create(Box::new(move |result, value| {
                emit(
                    owner,
                    Event::FloatMounted(win, result.is_ok() && value == "true"),
                );
                Ok(())
            }));
            if let Err(e) = settings.SetIsWebMessageEnabled(true).and_then(|_| {
                if let Some(source) = &frame {
                    let expand = w!("document.dispatchEvent(new Event('silune-pip-expand-frame'))");
                    web.ExecuteScript(expand, None)?;
                    tab.player_documents.execute_in_frames(expand);
                    source.ExecuteScript(PCWSTR(mount.as_ptr()), &mounted)
                } else {
                    web.ExecuteScript(PCWSTR(mount.as_ptr()), &mounted)
                }
            }) {
                if frame.is_some() {
                    let collapse =
                        w!("document.dispatchEvent(new Event('silune-pip-restore-frame'))");
                    let _ = web.ExecuteScript(collapse, None);
                    tab.player_documents.execute_in_frames(collapse);
                }
                let _ = web.remove_WebMessageReceived(messages);
                let _ = settings.SetIsWebMessageEnabled(original.as_bool());
                return Err(e);
            }
            SetWindowLongPtrW(win, GWLP_USERDATA, &*state as *const WindowState as isize);
            state.layout(win);
            ctrl.SetIsVisible(true)?;
            Ok(Self {
                id: tab.id,
                automatic,
                window: win,
                host: app.host,
                frame,
                documents: tab.player_documents.clone(),
                messages,
                original_messages: original.as_bool(),
                web,
                state,
            })
        })();
        if result.is_err() {
            let _ = ctrl.SetParentWindow(app.host);
            let _ = DestroyWindow(win);
        }
        result
    }
    pub(super) unsafe fn present(&self) {
        let _ = ShowWindow(self.window, SW_SHOWNOACTIVATE);
        self.state.layout(self.window);
    }
    pub(crate) unsafe fn flick(&self, dx: i32, dy: i32) -> Result<()> {
        if self.state.flicks.get() {
            snap(self.window, (dx, dy))?;
        }
        Ok(())
    }
    pub(crate) unsafe fn refresh(&self, app: &App) {
        self.state.flicks.set(app.visual.on(Item::FloatFlick));
        self.state.layout(self.window);
    }
}
impl Drop for Player {
    fn drop(&mut self) {
        unsafe {
            let restore = script("restore", false);
            if let Some(source) = &self.frame {
                let _ = source.ExecuteScript(PCWSTR(restore.as_ptr()), None);
                let collapse = w!("document.dispatchEvent(new Event('silune-pip-restore-frame'))");
                let _ = self.web.ExecuteScript(collapse, None);
                self.documents.execute_in_frames(collapse);
            } else {
                let _ = self.web.ExecuteScript(PCWSTR(restore.as_ptr()), None);
            }
            let _ = self.web.remove_WebMessageReceived(self.messages);
            if let Ok(settings) = self.web.Settings() {
                let _ = settings.SetIsWebMessageEnabled(self.original_messages);
            }
            let _ = self.state.controller.SetParentWindow(self.host);
            SetWindowLongPtrW(self.window, GWLP_USERDATA, 0);
            let _ = DestroyWindow(self.window);
        }
    }
}
impl App {
    // A window beside the browser or on another monitor leaves the video in sight.
    pub(crate) unsafe fn leaving_visible_monitor(&self, other: HWND) -> bool {
        if other.is_invalid() || GetAncestor(other, GA_ROOTOWNER) == self.hwnd {
            return false;
        }
        if IsIconic(self.hwnd).as_bool() {
            return true;
        }
        let (mut page, mut cover) = (RECT::default(), RECT::default());
        if GetClientRect(self.host, &mut page).is_err() || GetWindowRect(other, &mut cover).is_err()
        {
            return false;
        }
        let mut origin = POINT::default();
        if !ClientToScreen(self.host, &mut origin).as_bool() {
            return false;
        }
        cover.left <= origin.x
            && cover.top <= origin.y
            && cover.right >= origin.x + page.right
            && cover.bottom >= origin.y + page.bottom
    }
    pub(crate) unsafe fn restore_system_player(&mut self, id: u64) {
        if self.system_float != Some(id) {
            return;
        }
        self.system_float = None;
        if let Some(web) = self
            .pages()
            .find(|t| t.id == id)
            .and_then(|t| t.web.as_ref())
        {
            let _=web.ExecuteScript(w!("if(document.pictureInPictureElement)document.exitPictureInPicture().catch(()=>{})"),None);
        }
    }
    pub(crate) unsafe fn accept_float(&mut self, c: Candidate) -> Result<()> {
        if (c.from_site && self.visual.on(Item::SystemPlayer))
            || c.profile != self.spaces.profile
            || self.floating_video.is_some()
            || self.detached.is_some()
        {
            return Ok(());
        }
        let Some(tab) = self.pages().find(|t| t.id == c.tab && t.url == c.address) else {
            return Ok(());
        };
        if !c.automatic && self.current().is_none_or(|t| t.id != c.tab) {
            return Ok(());
        }
        let Some(ratio) = c.ratio else {
            if !c.automatic {
                emit(self.hwnd, Event::PictureState("unavailable".into()));
            }
            return Ok(());
        };
        if c.automatic
            && self.visible_in_deck(c.tab)
            && !self.leaving_visible_monitor(GetForegroundWindow())
        {
            return Ok(());
        }
        let player = Player::create(self, tab, ratio, c.automatic, c.from_site, c.frame)?;
        self.floating_video = Some(player);
        self.layout();
        Ok(())
    }
    pub(crate) unsafe fn float_command(&mut self, cmd: Command) -> Result<()> {
        let Some(p) = self.floating_video.as_ref() else {
            return Ok(());
        };
        match cmd {
            Command::Play | Command::Mute | Command::Forward | Command::Rewind => {
                let action = match cmd {
                    Command::Play => "play",
                    Command::Mute => "mute",
                    Command::Rewind => "rewind",
                    _ => "forward",
                };
                let expression = expression(action, false);
                if let Some(source) = &p.frame {
                    return source.ExecuteScript(PCWSTR(wide(&expression).as_ptr()), None);
                }
                let args = serde_json::json!({"expression":expression,"userGesture":true,"awaitPromise":true});
                p.web.CallDevToolsProtocolMethod(
                    w!("Runtime.evaluate"),
                    PCWSTR(wide(&args.to_string()).as_ptr()),
                    &webview2_com::CallDevToolsProtocolMethodCompletedHandler::create(Box::new(
                        |_, _| Ok(()),
                    )),
                )?;
            }
            Command::Drag => {
                let _ = windows::Win32::UI::Input::KeyboardAndMouse::ReleaseCapture();
                PostMessageW(
                    Some(p.window),
                    WM_NCLBUTTONDOWN,
                    WPARAM(HTCAPTION as usize),
                    LPARAM(0),
                )?;
            }
            Command::Close | Command::Return => {
                let id = p.id;
                if matches!(cmd, Command::Return) {
                    let source = self.spaces.parked.iter().find_map(|(space, deck)| {
                        deck.tabs.iter().any(|t| t.id == id).then_some(*space)
                    });
                    if let Some(space) = source {
                        self.switch_space(space)?;
                    }
                }
                self.floating_video.take();
                self.layout();
                if !self.visible_in_deck(id) {
                    if let Some(controller) = self
                        .pages()
                        .find(|t| t.id == id)
                        .and_then(|t| t.controller.as_ref())
                    {
                        let _ = controller.SetIsVisible(false);
                    }
                }
                if matches!(cmd, Command::Return) {
                    if let Some(i) = self.tabs.iter().position(|t| t.id == id) {
                        if IsIconic(self.hwnd).as_bool() {
                            let _ = ShowWindow(self.hwnd, SW_RESTORE);
                        }
                        let _ = SetForegroundWindow(self.hwnd);
                        self.action(Action::Select(i))?;
                        self.focus_page();
                    }
                }
                emit(self.hwnd, Event::PictureState("closed".into()));
            }
        }
        Ok(())
    }
}
impl App {
    pub(crate) unsafe fn test_float_state(&mut self, state: &str) -> Result<()> {
        match (self.smoke_step, state) {
            (73, "ready") => {
                self.store_visual(&[(Item::SystemPlayer, 0)])?;
                self.smoke_step = 77;
                self.picture_in_picture()?;
            }
            (77, "open") => {
                let p = self
                    .floating_video
                    .as_ref()
                    .ok_or_else(|| Error::from(E_POINTER))?;
                let mut parent = HWND::default();
                p.state.controller.ParentWindow(&mut parent)?;
                let topmost =
                    GetWindowLongPtrW(p.window, GWL_EXSTYLE) & WS_EX_TOPMOST.0 as isize != 0;
                let area = work_area(p.window)?;
                p.flick(-100, -100)?;
                let mut nw = RECT::default();
                GetWindowRect(p.window, &mut nw)?;
                p.flick(100, 100)?;
                let mut se = RECT::default();
                GetWindowRect(p.window, &mut se)?;
                let dx = nw.left - area.left;
                let dy = nw.top - area.top;
                let corners = dx > 0
                    && dy > 0
                    && (area.right - se.right - dx).abs() <= 1
                    && (area.bottom - se.bottom - dy).abs() <= 1;
                self.smoke_results["floating_video_native_window_pass"] =
                    (parent == p.window && topmost && IsWindowVisible(p.window).as_bool()).into();
                self.smoke_results["floating_video_corner_placement_pass"] = corners.into();
                let web = p.web.clone();
                let hwnd = self.hwnd;
                self.float_command(Command::Play)?;
                self.float_command(Command::Mute)?;
                self.smoke_step = 78;
                web.ExecuteScript(w!("(()=>{let v=document.querySelector('video[data-aeris-floating-video]');return !!v && !!document.querySelector('[data-aeris-float-track]') && v.paused && !v.muted && v.srcObject instanceof MediaStream;})()"),&ExecuteScriptCompletedHandler::create(Box::new(move|r,data|{
                    emit(hwnd,Event::PictureState(if r.is_ok() && data=="true"{"controls-ok"}else{"controls-failed"}.into()));Ok(())
                })))?;
            }
            (78, "controls-ok") => {
                self.smoke_results["floating_video_playback_controls_pass"] = true.into();
                let p = self
                    .floating_video
                    .as_ref()
                    .ok_or_else(|| Error::from(E_POINTER))?;
                self.smoke_step = 82;
                p.web.ExecuteScript(
                    w!("window.chrome.webview.postMessage('aeris-float-wn')"),
                    None,
                )?;
            }
            (82, "corner-message") => {
                let p = self
                    .floating_video
                    .as_ref()
                    .ok_or_else(|| Error::from(E_POINTER))?;
                let mut r = RECT::default();
                GetWindowRect(p.window, &mut r)?;
                let area = work_area(p.window)?;
                let margin = (12. * GetDpiForWindow(p.window) as f32 / 96.) as i32;
                self.smoke_results["floating_video_gesture_channel_pass"] =
                    ((r.left - area.left - margin).abs() <= 1
                        && (r.top - area.top - margin).abs() <= 1)
                        .into();
                self.float_command(Command::Play)?;
                self.float_command(Command::Mute)?;
                self.smoke_step = 79;
                self.float_command(Command::Return)?;
            }
            (79, "closed") => {
                let t = self.current().ok_or_else(|| Error::from(E_POINTER))?;
                let mut parent = HWND::default();
                t.controller
                    .as_ref()
                    .ok_or_else(|| Error::from(E_POINTER))?
                    .ParentWindow(&mut parent)?;
                self.smoke_results["floating_video_return_to_tab_pass"] =
                    (parent == self.host).into();
                self.store_visual(&[(Item::SystemPlayer, 1)])?;
                self.smoke_step = 80;
                self.picture_in_picture()?;
            }
            (80, "open") => {
                self.smoke_step = 81;
                self.picture_in_picture()?;
            }
            (81, "closed") => {
                self.smoke_results["picture_in_picture_pass"] = true.into();
                if focused_smoke() {
                    let pass = [
                        "floating_video_native_window_pass",
                        "floating_video_corner_placement_pass",
                        "floating_video_gesture_channel_pass",
                        "floating_video_playback_controls_pass",
                        "floating_video_return_to_tab_pass",
                        "picture_in_picture_pass",
                    ]
                    .iter()
                    .all(|k| self.smoke_results[*k] == true);
                    self.finish_smoke(pass, "floating video fixture completed");
                    return Ok(());
                }
                self.store_visual(&[(Item::SystemPlayer, 0)])?;
                self.smoke_step = 2;
                self.add_tab(navigation::HOME.into())?;
            }
            _ => {
                self.smoke_results["floating_video_failure"] =
                    format!("{} / {}", self.smoke_step, state).into();
                self.smoke_results["picture_in_picture_pass"] = false.into();
                if focused_smoke() {
                    self.finish_smoke(false, "floating video fixture failed");
                    return Ok(());
                }
                self.smoke_step = 2;
                self.add_tab(navigation::HOME.into())?;
            }
        }
        Ok(())
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn corners_respect_negative_monitor_origins_and_taskbar() {
        let area = RECT {
            left: -1600,
            top: 22,
            right: 0,
            bottom: 960,
        };
        assert_eq!(corner(area, (420, 290), false, false, 12), (-1588, 34));
        assert_eq!(corner(area, (420, 290), true, true, 12), (-432, 658));
    }
}
