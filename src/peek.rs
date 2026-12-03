use crate::*;
use std::time::Instant;

pub(crate) const FADE_TIMER: usize = 124;
const DIM_ALPHA: u8 = 56;

#[derive(Clone, Copy, PartialEq)]
pub enum Command {
    Close,
    OpenTab,
    OpenBeside,
}

// Keep the preview's controller in its own child window above the original page.
pub struct Peek {
    pub page: Tab,
    pub(crate) owner: u64,
    host: HWND,
    backdrop: HWND,
    keep: HWND,
    beside: HWND,
    close: HWND,
    visible: Cell<bool>,
    playback_visible: Cell<Option<bool>>,
    reveal_started: Cell<Option<Instant>>,
    origin: Option<POINT>,
    exit: Cell<Option<(Instant, Command, f32)>>,
    shape: Cell<(i32, i32, i32)>,
    playback: Rc<Playback>,
    pub preview_keys: Rc<Cell<bool>>,
}
impl Drop for Peek {
    fn drop(&mut self) {
        unsafe {
            if let Some(controller) = self.page.controller.take() {
                let _ = controller.Close();
            }
            let _ = DestroyWindow(self.host);
            if !self.backdrop.is_invalid() {
                let _ = DestroyWindow(self.backdrop);
            }
        }
    }
}
unsafe extern "system" fn proc(hwnd: HWND, msg: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    if msg == WM_COMMAND && matches!(w.0 & 0xffff, 1..=3) {
        if let Ok(parent) = GetParent(hwnd) {
            emit(
                parent,
                Event::PeekControl(
                    GetWindowLongPtrW(hwnd, GWLP_USERDATA) as u64,
                    match w.0 & 0xffff {
                        1 if GetKeyState(VK_MENU.0 as i32) < 0 => Command::OpenBeside,
                        1 => Command::OpenTab,
                        3 => Command::OpenBeside,
                        _ => Command::Close,
                    },
                ),
            );
        }
        return LRESULT(0);
    }
    DefWindowProcW(hwnd, msg, w, l)
}

unsafe extern "system" fn backdrop_proc(hwnd: HWND, msg: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    match msg {
        WM_PAINT => {
            let mut paint = PAINTSTRUCT::default();
            let dc = BeginPaint(hwnd, &mut paint);
            FillRect(dc, &paint.rcPaint, HBRUSH(GetStockObject(BLACK_BRUSH).0));
            let _ = EndPaint(hwnd, &paint);
            LRESULT(0)
        }
        WM_LBUTTONDOWN => {
            SetCapture(hwnd);
            LRESULT(0)
        }
        WM_LBUTTONUP if GetCapture() == hwnd => {
            let _ = ReleaseCapture();
            if let Ok(parent) = GetParent(hwnd) {
                emit(
                    parent,
                    Event::PeekControl(
                        GetWindowLongPtrW(hwnd, GWLP_USERDATA) as u64,
                        Command::Close,
                    ),
                );
            }
            LRESULT(0)
        }
        WM_MOUSEACTIVATE => LRESULT(MA_NOACTIVATE as isize),
        _ => DefWindowProcW(hwnd, msg, w, l),
    }
}

fn reveal_progress(start: Instant) -> f32 {
    let t = (start.elapsed().as_secs_f32() / 0.24).min(1.) - 1.;
    1. + t * t * (1.58 * t + 0.58)
}

// Frame events run on the UI thread. Weak callbacks disappear with the Peek, so
// promotion gives the live document back to normal tab playback immediately.
#[derive(Default)]
struct Playback {
    hidden: Cell<bool>,
    frames: RefCell<Vec<ICoreWebView2Frame2>>,
}

impl Playback {
    fn script(hidden: bool) -> Vec<u16> {
        wide(
            &include_str!("../target/web/peek-playback.js")
                .replace("PEEK_HIDDEN", if hidden { "true" } else { "false" }),
        )
    }

    unsafe fn apply(&self, web: &ICoreWebView2, hidden: bool) {
        self.hidden.set(hidden);
        let script = Self::script(hidden);
        let _ = web.ExecuteScript(PCWSTR(script.as_ptr()), None);
        self.frames.borrow_mut().retain(|frame| {
            let mut destroyed = BOOL(0);
            if frame.IsDestroyed(&mut destroyed).is_err() || destroyed.as_bool() {
                return false;
            }
            let _ = frame.ExecuteScript(PCWSTR(script.as_ptr()), None);
            true
        });
    }

    unsafe fn watch(self: &Rc<Self>, frame: ICoreWebView2Frame) -> Result<()> {
        let frame = frame.cast::<ICoreWebView2Frame2>()?;
        let mut token = 0;
        let state = Rc::downgrade(self);
        frame.add_DOMContentLoaded(
            &webview2_com::FrameDOMContentLoadedEventHandler::create(Box::new(move |frame, _| {
                if let (Some(_), Some(frame)) = (state.upgrade().filter(|p| p.hidden.get()), frame)
                {
                    frame
                        .cast::<ICoreWebView2Frame2>()?
                        .ExecuteScript(PCWSTR(Self::script(true).as_ptr()), None)?;
                }
                Ok(())
            })),
            &mut token,
        )?;
        if let Ok(parent) = frame.cast::<ICoreWebView2Frame7>() {
            let state = Rc::downgrade(self);
            parent.add_FrameCreated(
                &webview2_com::FrameChildFrameCreatedEventHandler::create(Box::new(
                    move |_, args| {
                        if let (Some(s), Some(a)) = (state.upgrade(), args) {
                            s.watch(a.Frame()?)?;
                        }
                        Ok(())
                    },
                )),
                &mut token,
            )?;
        }
        self.frames.borrow_mut().retain(|f| {
            let mut dead = BOOL(0);
            f.IsDestroyed(&mut dead).is_ok() && !dead.as_bool()
        });
        self.frames.borrow_mut().push(frame);
        Ok(())
    }
}

impl Peek {
    pub(crate) unsafe fn attach_playback(&self, web: &ICoreWebView2) -> Result<()> {
        let state = Rc::downgrade(&self.playback);
        let mut token = 0;
        web.cast::<ICoreWebView2_2>()?.add_DOMContentLoaded(
            &webview2_com::DOMContentLoadedEventHandler::create(Box::new(move |web, _| {
                if let (Some(_), Some(web)) = (state.upgrade().filter(|p| p.hidden.get()), web) {
                    web.ExecuteScript(PCWSTR(Playback::script(true).as_ptr()), None)?;
                }
                Ok(())
            })),
            &mut token,
        )?;
        let state = Rc::downgrade(&self.playback);
        web.cast::<ICoreWebView2_4>()?.add_FrameCreated(
            &webview2_com::FrameCreatedEventHandler::create(Box::new(move |_, args| {
                if let (Some(s), Some(a)) = (state.upgrade(), args) {
                    s.watch(a.Frame()?)?;
                }
                Ok(())
            })),
            &mut token,
        )
    }

    pub(crate) fn is_visible(&self) -> bool {
        self.visible.get()
    }
}
impl App {
    pub(crate) unsafe fn peek_link(&mut self, owner: u64, url: String, split: bool) -> Result<()> {
        if self.current().is_none_or(|t| t.id != owner) || !navigation::allowed(&url) {
            return Ok(());
        }
        if split {
            if !self.preferences.input.alt_split.get() {
                return Ok(());
            }
            self.add_tab(url)?;
            if let Some(other) = self.current().map(|t| t.id).filter(|id| *id != owner) {
                self.split = Some([owner, other]);
                self.layout();
            }
            return Ok(());
        }
        if !self.preferences.input.peek.get() {
            return Ok(());
        }
        self.show_peek(owner, url)
    }
    pub(crate) unsafe fn show_peek(&mut self, owner: u64, url: String) -> Result<()> {
        let env = self.env.as_ref().ok_or_else(|| Error::from(E_POINTER))?;
        if let Some(tab) = self.tabs.iter().find(|tab| tab.id == owner) {
            pin_navigation::remember_peek(tab, &url);
        }
        self.peek.take();
        let instance = HINSTANCE(GetModuleHandleW(None)?.0);
        let class = w!("AerisLinkPeek");
        RegisterClassW(&WNDCLASSW {
            hInstance: instance,
            lpszClassName: class,
            lpfnWndProc: Some(proc),
            hCursor: LoadCursorW(None, IDC_ARROW)?,
            hbrBackground: GetSysColorBrush(COLOR_WINDOW),
            ..Default::default()
        });
        let host = CreateWindowExW(
            WS_EX_CONTROLPARENT,
            class,
            w!("Link preview"),
            WS_CHILD | WS_CLIPCHILDREN,
            0,
            0,
            10,
            10,
            Some(self.hwnd),
            None,
            Some(instance),
            None,
        )?;
        native_bubbles::attach(host, native_bubbles::Role::Panel);
        let id = self.next_id;
        self.next_id += 1;
        let mut pointer = POINT::default();
        let origin = (GetCursorPos(&mut pointer).is_ok()
            && ScreenToClient(self.hwnd, &mut pointer).as_bool())
        .then_some(pointer);
        let mut peek = Peek {
            origin,
            exit: Cell::new(None),
            page: Tab::new(id, url, self.spaces.profile),
            owner,
            host,
            backdrop: HWND::default(),
            keep: HWND::default(),
            beside: HWND::default(),
            close: HWND::default(),
            visible: Cell::new(false),
            playback_visible: Cell::new(None),
            reveal_started: Cell::new(None),
            shape: Cell::new((0, 0, 0)),
            playback: Rc::new(Playback::default()),
            preview_keys: Rc::new(Cell::new(true)),
        };
        peek.backdrop = omnibox_veil::create_layer(
            self.hwnd,
            w!("SilunePeekBackdrop"),
            backdrop_proc,
            DIM_ALPHA,
        )?;
        SetWindowLongPtrW(peek.backdrop, GWLP_USERDATA, id as isize);
        SetWindowLongPtrW(host, GWLP_USERDATA, id as isize);
        for (cmd, title, slot) in [
            (1, w!("Open as tab"), &mut peek.keep),
            (3, w!("Open beside"), &mut peek.beside),
            (2, w!("Close"), &mut peek.close),
        ] {
            *slot = CreateWindowExW(
                WINDOW_EX_STYLE::default(),
                w!("BUTTON"),
                title,
                WS_CHILD | WS_VISIBLE | WS_TABSTOP,
                0,
                0,
                1,
                1,
                Some(host),
                Some(HMENU(cmd as *mut _)),
                Some(instance),
                None,
            )?;
            native_buttons::attach(*slot, true);
            SendMessageW(
                *slot,
                WM_SETFONT,
                Some(WPARAM(GetStockObject(DEFAULT_GUI_FONT).0 as usize)),
                Some(LPARAM(0)),
            );
        }
        browser::controller(
            self.hwnd,
            host,
            id,
            env,
            self.spaces.store,
            self.private_folder.is_some(),
        )?;
        self.peek = Some(peek);
        self.layout();
        Ok(())
    }
    pub(crate) unsafe fn layout_peek(&self) {
        let Some(peek) = &self.peek else { return };
        let owner = self.current().is_some_and(|t| {
            t.id == peek.owner
                || self.preferences.input.peek_stays.get()
                    && self
                        .split
                        .is_some_and(|pair| pair.contains(&t.id) && pair.contains(&peek.owner))
        });
        let visible = owner
            && peek.page.controller.is_some()
            && !self.settings_open
            && !self.field_open
            && self.presentation.is_none()
            && !self.workspace.cycle.visible;
        if !owner
            && (!self.preferences.input.peek_stays.get()
                || !self.tabs.iter().any(|t| t.id == peek.owner))
        {
            emit(self.hwnd, Event::PeekControl(peek.page.id, Command::Close));
        }
        if peek.visible.replace(visible) != visible {
            if visible && self.chrome_motion() {
                peek.reveal_started.set(Some(Instant::now()));
                let _ = SetLayeredWindowAttributes(peek.backdrop, COLORREF(0), 1, LWA_ALPHA);
                if SetTimer(Some(self.hwnd), FADE_TIMER, USER_TIMER_MINIMUM, None) == 0 {
                    peek.reveal_started.set(None);
                    let _ = SetLayeredWindowAttributes(
                        peek.backdrop,
                        COLORREF(0),
                        DIM_ALPHA,
                        LWA_ALPHA,
                    );
                }
            } else {
                peek.reveal_started.set(None);
                let _ =
                    SetLayeredWindowAttributes(peek.backdrop, COLORREF(0), DIM_ALPHA, LWA_ALPHA);
            }
        }
        if let Some(web) = &peek.page.web {
            if peek.playback_visible.replace(Some(visible)) != Some(visible) {
                if let Ok(audio) = web.cast::<ICoreWebView2_8>() {
                    let _ = audio.SetIsMuted(!visible);
                }
                peek.playback.apply(web, !visible);
            }
        }
        if !visible {
            let _ = ShowWindow(peek.host, SW_HIDE);
            let _ = ShowWindow(peek.backdrop, SW_HIDE);
            if let Some(ctrl) = &peek.page.controller {
                let _ = ctrl.SetIsVisible(false);
            }
            return;
        }
        let horizontal = (self.content_right() - self.left()).max(1.);
        let vertical = (self.height - self.page_top()).max(1.);
        let level = peek.reveal_started.get().map(reveal_progress).unwrap_or(1.);
        let (level, growth) = if let Some((start, command, initial)) = peek.exit.get() {
            let t = (start.elapsed().as_secs_f32() / 0.16).min(1.);
            let eased = t * t * (3. - 2. * t);
            match command {
                Command::Close => (initial * (1. - eased), 0.),
                Command::OpenTab => (initial + (1. - initial) * eased, eased),
                Command::OpenBeside => (1., 0.),
            }
        } else {
            (level, 0.)
        };
        let factor = 0.35 + 0.65 * level + growth * (1. / 0.86 - 1.);
        let width = (horizontal * 0.82 * factor).max(1.);
        let height = (vertical * 0.86 * factor).max(1.);
        let px = |dip: f32| (dip * self.scale).round() as i32;
        let bounds = self.bounds();
        let _ = SetWindowPos(
            peek.backdrop,
            Some(HWND_TOP),
            bounds.left,
            bounds.top,
            bounds.right - bounds.left,
            bounds.bottom - bounds.top,
            SWP_NOACTIVATE | SWP_SHOWWINDOW,
        );
        // Center the document itself. The tools sit in their own gutter so that
        // the dimmed page is still interactive between and beneath the buttons.
        let size = px(28.)
            .min((px(height) / 3).max(1))
            .min((px(width) / 3).max(1))
            .max(1);
        let gap = px(10.).min((px(width) - size - 1).max(0));
        let stride = size + px(8.).min(((px(height) - 3 * size) / 2).max(0));
        let doc_width = (px(width) - size - gap).max(1);
        let region_key = (px(width), px(height), px(28.));
        if peek.shape.get() != region_key {
            let radius = px(24.);
            let shape = CreateRoundRectRgn(0, 0, doc_width + 1, px(height) + 1, radius, radius);
            if !shape.is_invalid() {
                for row in 0..3 {
                    let x = doc_width + gap;
                    let y = row * stride;
                    let knob = CreateEllipticRgn(x, y, x + size + 1, y + size + 1);
                    if !knob.is_invalid() {
                        CombineRgn(Some(shape), Some(shape), Some(knob), RGN_OR);
                        let _ = DeleteObject(knob.into());
                    }
                }
                if SetWindowRgn(peek.host, Some(shape), false) == 0 {
                    let _ = DeleteObject(shape.into());
                } else {
                    peek.shape.set(region_key);
                }
            }
        }
        let x = ((px(horizontal) - doc_width) / 2)
            .min(px(horizontal) - px(width))
            .max(0);
        let travel = 1. - level.clamp(0., 1.);
        let left = px(self.left()) + x;
        let top = px(self.page_top() + (vertical - height) / 2.);
        let (dx, dy) = peek.origin.map_or((0, 0), |point| {
            let ax = point.x.clamp(bounds.left, bounds.right.max(bounds.left));
            let ay = point.y.clamp(bounds.top, bounds.bottom.max(bounds.top));
            (
                ((ax - left - doc_width / 2) as f32 * travel).round() as i32,
                ((ay - top - px(height) / 2) as f32 * travel).round() as i32,
            )
        });
        let _ = SetWindowPos(
            peek.host,
            Some(HWND_TOP),
            (left + dx).clamp(bounds.left, (bounds.right - px(width)).max(bounds.left)),
            (top + dy).clamp(bounds.top, (bounds.bottom - px(height)).max(bounds.top)),
            px(width),
            px(height),
            SWP_NOACTIVATE | SWP_SHOWWINDOW,
        );
        for (row, button) in [peek.close, peek.keep, peek.beside].into_iter().enumerate() {
            let _ = SetWindowPos(
                button,
                None,
                doc_width + gap,
                row as i32 * stride,
                size,
                size,
                SWP_NOZORDER | SWP_NOACTIVATE,
            );
        }
        if let Some(ctrl) = &peek.page.controller {
            let _ = ctrl.SetBounds(RECT {
                left: 1,
                top: 1,
                right: (doc_width - 1).max(1),
                bottom: (px(height) - 1).max(1),
            });
            let _ = ctrl.SetIsVisible(true);
        }
    }
    pub(crate) unsafe fn tick_peek_backdrop(&mut self) {
        if let Some(peek) = &self.peek {
            if let Some((start, cmd, _)) = peek.exit.get() {
                if self.chrome_motion() && peek.is_visible() && start.elapsed().as_millis() < 160 {
                    self.layout_peek();
                    return;
                }
                let id = peek.page.id;
                let _ = KillTimer(Some(self.hwnd), FADE_TIMER);
                peek.exit.set(None);
                if let Err(error) = self.complete_peek(id, cmd) {
                    self.status = error.to_string();
                }
                return;
            }
        }
        if let Some(peek) = &self.peek {
            if let Some(start) = peek.reveal_started.get() {
                let level = reveal_progress(start);
                let alpha = if self.chrome_motion() {
                    (f32::from(DIM_ALPHA) * level.clamp(0., 1.)).round() as u8
                } else {
                    DIM_ALPHA
                };
                let _ =
                    SetLayeredWindowAttributes(peek.backdrop, COLORREF(0), alpha.max(1), LWA_ALPHA);
                if self.chrome_motion() && start.elapsed().as_millis() < 240 {
                    self.layout_peek();
                    return;
                }
                peek.reveal_started.set(None);
                self.layout_peek();
            }
        }
        let _ = KillTimer(Some(self.hwnd), FADE_TIMER);
    }

    pub(crate) unsafe fn finish_peek(&mut self, id: u64, command: Command) -> Result<()> {
        if let Some(peek) = self.peek.as_ref().filter(|p| p.page.id == id) {
            if peek.exit.get().is_some() {
                return Ok(());
            }
            if peek.is_visible()
                && self.chrome_motion()
                && command != Command::OpenBeside
                && (command == Command::Close || self.tabs.len() < 32)
                && SetTimer(Some(self.hwnd), FADE_TIMER, USER_TIMER_MINIMUM, None) != 0
            {
                let level = peek.reveal_started.get().map(reveal_progress).unwrap_or(1.);
                peek.exit.set(Some((Instant::now(), command, level)));
                return Ok(());
            }
        }
        self.complete_peek(id, command)
    }

    unsafe fn complete_peek(&mut self, id: u64, command: Command) -> Result<()> {
        if self.peek.as_ref().is_some_and(|p| p.page.id == id) {
            let keep = command != Command::Close;
            if keep && self.tabs.len() >= 32 {
                self.status = "This space has reached its tab limit.".into();
                return Ok(());
            }
            if keep {
                let preview = self.peek.as_ref().unwrap();
                let Some(index) = self.tabs.iter().position(|tab| tab.id == preview.owner) else {
                    return Ok(());
                };
                let Some(controller) = preview.page.controller.as_ref() else {
                    return Ok(());
                };
                controller.SetParentWindow(self.host)?;
                let mut preview = self.peek.take().unwrap();
                preview.preview_keys.set(false);
                let profile = preview.page.profile;
                let mut page =
                    std::mem::replace(&mut preview.page, Tab::new(0, String::new(), profile));
                if self.private_folder.is_none() {
                    page.group.clone_from(&self.tabs[index].group);
                }
                if command == Command::OpenBeside {
                    self.split = Some([preview.owner, page.id]);
                }
                self.active = index + 1;
                self.tabs.insert(self.active, page);
                self.animate_new_tab(id);
                self.reveal_active();
            } else {
                self.peek.take();
            }
            self.layout();
            self.focus_page();
            self.invalidate();
        }
        Ok(())
    }
}
