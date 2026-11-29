//! A floating player reparents the live WebView so streams retain their original page and playback position.
use crate::visual_settings::Item;
use crate::*;
use std::cell::Cell;
use std::time::{Duration, Instant};
use windows::Win32::Graphics::Gdi::{
    GetMonitorInfoW, MonitorFromWindow, MONITORINFO, MONITOR_DEFAULTTONEAREST,
};

pub(crate) fn focused_smoke() -> bool {
    std::env::var_os("AERIS_SMOKE_FLOAT_ONLY").is_some()
}
const PLAY: u16 = 1;
const MUTE: u16 = 2;
const COMPACT: u16 = 3;
const RETURN: u16 = 4;
pub(crate) enum Command {
    Close,
    Return,
    Play,
    Mute,
    Rewind,
    Forward,
}
pub(crate) struct Candidate {
    pub tab: u64,
    pub address: String,
    pub automatic: bool,
    pub found: bool,
}
pub(crate) struct Player {
    pub id: u64,
    pub automatic: bool,
    window: HWND,
    host: HWND,
    web: ICoreWebView2,
    messages: i64,
    original_messages: bool,
    state: Box<WindowState>,
}
struct WindowState {
    id: u64,
    owner: HWND,
    controller: ICoreWebView2Controller,
    buttons: [HWND; 6],
    compact: Cell<bool>,
    minimizes: Cell<bool>,
    flicks: Cell<bool>,
    saved: Cell<RECT>,
    drag: Cell<Option<(Instant, RECT)>>,
    latest: Cell<Option<(Instant, i32, i32)>>,
}
fn script(cmd: &str, automatic: bool) -> Vec<u16> {
    wide(
        &include_str!("../target/web/floating-video.js")
            .replace("PLAYER_COMMAND", cmd)
            .replace("AUTOMATIC", if automatic { "true" } else { "false" }),
    )
}
pub(crate) unsafe fn request(app: &App, automatic: bool) -> Result<()> {
    let Some(tab) = app.current() else {
        return Ok(());
    };
    let Some(web) = tab.web.as_ref() else {
        return Ok(());
    };
    let (hwnd, id, address) = (app.hwnd, tab.id, tab.url.clone());
    web.ExecuteScript(
        PCWSTR(script("check", automatic).as_ptr()),
        &ExecuteScriptCompletedHandler::create(Box::new(move |result, data| {
            emit(
                hwnd,
                Event::FloatCandidate(Candidate {
                    tab: id,
                    address: address.clone(),
                    automatic,
                    found: result.is_ok() && data == "true",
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
    let horizontal = if delta.0.abs() >= (20. * px) as i32 {
        delta.0 > 0
    } else {
        r.left + r.right > area.left + area.right
    };
    let vertical = if delta.1.abs() >= (20. * px) as i32 {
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
        let s = GetDpiForWindow(hwnd) as f32 / 96.;
        let h = (32. * s) as i32;
        let top = (r.bottom - h).max(0);
        let small = self.compact.get();
        let _ = self.controller.SetBounds(RECT {
            left: 0,
            top: 0,
            right: r.right.max(1),
            bottom: top.max(1),
        });
        let _ = self.controller.SetIsVisible(!small);
        let active: Vec<_> = self
            .buttons
            .iter()
            .enumerate()
            .filter(|(i, _)| {
                if small {
                    matches!(*i, 2 | 3)
                } else {
                    *i != 2 || self.minimizes.get()
                }
            })
            .collect();
        for b in self.buttons {
            let _ = ShowWindow(b, SW_HIDE);
        }
        for (n, (_, button)) in active.iter().enumerate() {
            let x = n as i32 * r.right / active.len() as i32;
            let next = (n + 1) as i32 * r.right / active.len() as i32;
            let _ = SetWindowPos(
                **button,
                Some(HWND_TOP),
                x,
                top,
                (next - x).max(1),
                h.min(r.bottom).max(1),
                SWP_NOACTIVATE | SWP_SHOWWINDOW,
            );
        }
        let _ = self.controller.NotifyParentWindowPositionChanged();
    }
    unsafe fn toggle_compact(&self, hwnd: HWND) -> Result<()> {
        let mut r = RECT::default();
        GetWindowRect(hwnd, &mut r)?;
        let small = !self.compact.get();
        let s = GetDpiForWindow(hwnd) as f32 / 96.;
        let (width, height) = if small {
            self.saved.set(r);
            let mut client = RECT::default();
            GetClientRect(hwnd, &mut client)?;
            (
                (210. * s) as i32,
                (32. * s) as i32 + (r.bottom - r.top - client.bottom),
            )
        } else {
            let saved = self.saved.get();
            (saved.right - saved.left, saved.bottom - saved.top)
        };
        self.compact.set(small);
        SetWindowTextW(
            self.buttons[2],
            if small { w!("Expand") } else { w!("Minimize") },
        )?;
        let area = work_area(hwnd)?;
        let x = r.left.clamp(area.left, (area.right - width).max(area.left));
        let y = r.top.clamp(area.top, (area.bottom - height).max(area.top));
        SetWindowPos(
            hwnd,
            None,
            x,
            y,
            width,
            height,
            SWP_NOZORDER | SWP_NOACTIVATE,
        )?;
        self.layout(hwnd);
        Ok(())
    }
}
unsafe extern "system" fn window_proc(hwnd: HWND, msg: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *const WindowState;
    if let Some(st) = ptr.as_ref() {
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
                    COMPACT => {
                        let _ = st.toggle_compact(hwnd);
                        None
                    }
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
    unsafe fn create(app: &App, tab: &Tab, automatic: bool) -> Result<Self> {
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
        let width = (440. * s) as i32;
        let height = (308. * s) as i32;
        let (x, y) = corner(area, (width, height), true, true, (12. * s) as i32);
        let win = CreateWindowExW(
            WS_EX_TOOLWINDOW | WS_EX_TOPMOST,
            class,
            w!("Floating video"),
            WS_POPUP | WS_CAPTION | WS_THICKFRAME | WS_SYSMENU | WS_CLIPCHILDREN,
            x,
            y,
            width,
            height,
            None,
            None,
            Some(h),
            None,
        )?;
        let result = (|| -> Result<Self> {
            let mut buttons = [HWND::default(); 6];
            for (i, label) in [
                w!("Play / pause"),
                w!("Mute / unmute"),
                w!("Minimize"),
                w!("Return to tab"),
                w!("−15 s"),
                w!("+15 s"),
            ]
            .into_iter()
            .enumerate()
            {
                buttons[i] = CreateWindowExW(
                    WINDOW_EX_STYLE::default(),
                    w!("BUTTON"),
                    label,
                    WS_CHILD | WS_TABSTOP,
                    0,
                    0,
                    1,
                    1,
                    Some(win),
                    Some(HMENU((i + 1) as *mut _)),
                    Some(h),
                    None,
                )?;
                SendMessageW(
                    buttons[i],
                    WM_SETFONT,
                    Some(WPARAM(GetStockObject(DEFAULT_GUI_FONT).0 as usize)),
                    None,
                );
            }
            ctrl.SetParentWindow(win)?;
            let state = Box::new(WindowState {
                id: tab.id,
                owner: app.hwnd,
                controller: ctrl.clone(),
                buttons,
                compact: Cell::new(false),
                minimizes: Cell::new(app.visual.on(Item::FloatMinimize)),
                flicks: Cell::new(app.visual.on(Item::FloatFlick)),
                saved: Cell::new(RECT::default()),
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
                        if value == "aeris-float-gone" {
                            emit(owner, Event::FloatControl(id, Command::Close));
                            return Ok(());
                        }
                        if let Some(flags) = value.strip_prefix("aeris-player-") {
                            if matches!(flags, "00" | "01" | "10" | "11") {
                                emit(
                                    owner,
                                    Event::FloatStatus(
                                        id,
                                        flags.as_bytes()[0] == b'1',
                                        flags.as_bytes()[1] == b'1',
                                    ),
                                );
                            }
                            return Ok(());
                        }
                        let delta = match value.as_str() {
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
            if let Err(e) = settings
                .SetIsWebMessageEnabled(true)
                .and_then(|_| web.ExecuteScript(PCWSTR(script("open", automatic).as_ptr()), None))
            {
                let _ = web.remove_WebMessageReceived(messages);
                let _ = settings.SetIsWebMessageEnabled(original.as_bool());
                return Err(e);
            }
            SetWindowLongPtrW(win, GWLP_USERDATA, &*state as *const WindowState as isize);
            state.layout(win);
            let _ = ShowWindow(win, SW_SHOWNOACTIVATE);
            Ok(Self {
                id: tab.id,
                automatic,
                window: win,
                host: app.host,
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
    pub(crate) unsafe fn labels(&self, playing: bool, muted: bool) {
        let _ = SetWindowTextW(
            self.state.buttons[0],
            if playing { w!("Pause") } else { w!("Play") },
        );
        let _ = SetWindowTextW(
            self.state.buttons[1],
            if muted { w!("Unmute") } else { w!("Mute") },
        );
    }
    pub(crate) unsafe fn flick(&self, dx: i32, dy: i32) -> Result<()> {
        if self.state.flicks.get() {
            snap(self.window, (dx, dy))?;
        }
        Ok(())
    }
    pub(crate) unsafe fn refresh(&self, app: &App) {
        self.state.minimizes.set(app.visual.on(Item::FloatMinimize));
        self.state.flicks.set(app.visual.on(Item::FloatFlick));
        if self.state.compact.get() && !self.state.minimizes.get() {
            let _ = self.state.toggle_compact(self.window);
        }
        self.state.layout(self.window);
    }
}
impl Drop for Player {
    fn drop(&mut self) {
        unsafe {
            let _ = self
                .web
                .ExecuteScript(PCWSTR(script("restore", false).as_ptr()), None);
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
    // A foreground app on another screen leaves this browser's video in view.
    pub(crate) unsafe fn leaving_visible_monitor(&self, other: HWND) -> bool {
        if other.is_invalid() {
            return true;
        }
        if GetAncestor(other, GA_ROOTOWNER) == self.hwnd {
            return false;
        }
        IsIconic(self.hwnd).as_bool()
            || MonitorFromWindow(self.hwnd, MONITOR_DEFAULTTONEAREST)
                == MonitorFromWindow(other, MONITOR_DEFAULTTONEAREST)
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
        if self.floating_video.is_some() || self.detached.is_some() {
            return Ok(());
        }
        let Some(tab) = self
            .tabs
            .iter()
            .find(|t| t.id == c.tab && t.url == c.address)
        else {
            return Ok(());
        };
        if !c.automatic && self.current().is_none_or(|t| t.id != c.tab) {
            return Ok(());
        }
        if !c.found {
            if !c.automatic {
                emit(self.hwnd, Event::PictureState("unavailable".into()));
            }
            return Ok(());
        }
        if c.automatic
            && self.current().is_some_and(|t| t.id == c.tab)
            && GetForegroundWindow() == self.hwnd
        {
            return Ok(());
        }
        self.floating_video = Some(Player::create(self, tab, c.automatic)?);
        self.layout();
        emit(self.hwnd, Event::PictureState("open".into()));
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
                let expression = include_str!("../target/web/floating-video.js")
                    .replace("PLAYER_COMMAND", action)
                    .replace("AUTOMATIC", "false");
                let args = serde_json::json!({"expression":expression,"userGesture":true,"awaitPromise":true});
                p.web.CallDevToolsProtocolMethod(
                    w!("Runtime.evaluate"),
                    PCWSTR(wide(&args.to_string()).as_ptr()),
                    &webview2_com::CallDevToolsProtocolMethodCompletedHandler::create(Box::new(
                        |_, _| Ok(()),
                    )),
                )?;
            }
            Command::Close | Command::Return => {
                let id = p.id;
                self.floating_video.take();
                self.layout();
                if matches!(cmd, Command::Return) {
                    if let Some(i) = self.tabs.iter().position(|t| t.id == id) {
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
                let mut normal = RECT::default();
                GetWindowRect(p.window, &mut normal)?;
                SendMessageW(p.window, WM_COMMAND, Some(WPARAM(COMPACT as usize)), None);
                let mut shrunk = RECT::default();
                GetWindowRect(p.window, &mut shrunk)?;
                let mut visible = BOOL(1);
                p.state.controller.IsVisible(&mut visible)?;
                let compact =
                    !visible.as_bool() && shrunk.bottom - shrunk.top < normal.bottom - normal.top;
                SendMessageW(p.window, WM_COMMAND, Some(WPARAM(COMPACT as usize)), None);
                p.state.controller.IsVisible(&mut visible)?;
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
                self.smoke_results["floating_video_minimize_restore_pass"] =
                    (compact && visible.as_bool()).into();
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
                        "floating_video_minimize_restore_pass",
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
