//! Native release action, with an accessible name and keyboard focus.
use crate::*;
use windows::Win32::Graphics::Direct2D::Common::D2D_RECT_F;
use windows::Win32::UI::Shell::{DefSubclassProc, RemoveWindowSubclass, SetWindowSubclass};

pub(crate) const ID: usize = 0x75b;
pub(crate) const HIT: i32 = 9469;

pub(crate) struct Button {
    pub(super) hwnd: HWND,
    bounds: Cell<Option<(i32, i32, i32, i32)>>,
    tooltip: Option<HWND>,
    text: RefCell<Vec<u16>>,
    visible: Cell<bool>,
}

impl Button {
    pub(crate) unsafe fn new(owner: HWND) -> Result<Self> {
        Self::new_action(owner, ID, "Silune update (F6)")
    }

    pub(super) unsafe fn new_action(owner: HWND, id: usize, label: &str) -> Result<Self> {
        let name = wide(label);
        let hwnd = CreateWindowExW(
            WS_EX_LAYERED,
            w!("BUTTON"),
            PCWSTR(name.as_ptr()),
            WS_CHILD | WS_TABSTOP,
            0,
            0,
            0,
            0,
            Some(owner),
            Some(HMENU(id as _)),
            None,
            None,
        )?;
        // The shared DirectComposition surface paints the glyph and its states.
        // A nonzero alpha retains native button hit testing, UI Automation and focus.
        SetLayeredWindowAttributes(hwnd, COLORREF(0), 1, LWA_ALPHA)?;
        if !SetWindowSubclass(hwnd, Some(input_changed), id, owner.0 as usize).as_bool() {
            return Err(Error::from_thread());
        }
        let tooltip = CreateWindowExW(
            WS_EX_TOPMOST | WS_EX_NOACTIVATE,
            TOOLTIPS_CLASSW,
            None,
            WS_POPUP | WINDOW_STYLE(TTS_ALWAYSTIP),
            0,
            0,
            0,
            0,
            Some(owner),
            None,
            None,
            None,
        )
        .ok();
        if let Some(tip) = tooltip {
            native_bubbles::attach(tip, native_bubbles::Role::Tooltip);
            let scale = GetDpiForWindow(owner) as f32 / 96.;
            let margin = RECT {
                left: (4. * scale) as i32,
                top: (3. * scale) as i32,
                right: (14. * scale) as i32,
                bottom: (3. * scale) as i32,
            };
            SendMessageW(
                tip,
                TTM_SETMARGIN,
                None,
                Some(LPARAM((&raw const margin) as isize)),
            );
        }
        let button = Self {
            hwnd,
            bounds: Cell::new(None),
            tooltip,
            text: RefCell::new(name),
            visible: Cell::new(false),
        };
        button.set_tool(owner, TTM_ADDTOOLW);
        Ok(button)
    }

    unsafe fn set_tool(&self, owner: HWND, message: u32) {
        if let Some(tooltip) = self.tooltip {
            let tool = TTTOOLINFOW {
                cbSize: size_of::<TTTOOLINFOW>() as u32,
                uFlags: TTF_SUBCLASS | TTF_IDISHWND,
                hwnd: owner,
                uId: self.hwnd.0 as usize,
                lpszText: PWSTR(self.text.borrow_mut().as_mut_ptr()),
                ..Default::default()
            };
            SendMessageW(
                tooltip,
                message,
                None,
                Some(LPARAM(&raw const tool as isize)),
            );
        }
    }

    pub(crate) fn visible(&self) -> bool {
        self.visible.get()
    }

    pub(crate) unsafe fn focus(&self) {
        if self.visible() {
            let _ = SetFocus(Some(self.hwnd));
        }
    }

    pub(crate) unsafe fn paint(&self, app: &App) {
        if !app.shows_update_action() {
            return;
        }
        self.paint_at(
            app,
            app.update_action_rect(),
            crate::graphics::Icon::Download,
        );
    }

    pub(super) unsafe fn paint_at(
        &self,
        app: &App,
        target: D2D_RECT_F,
        icon: crate::graphics::Icon,
    ) {
        let mut cursor = POINT::default();
        let mut bounds = RECT::default();
        let hot = GetCursorPos(&mut cursor).is_ok()
            && GetWindowRect(self.hwnd, &mut bounds).is_ok()
            && (bounds.left..bounds.right).contains(&cursor.x)
            && (bounds.top..bounds.bottom).contains(&cursor.y);
        let state = components::ControlState {
            hot,
            pressed: SendMessageW(self.hwnd, BM_GETSTATE, None, None).0 & 4 != 0,
            focused: GetFocus() == self.hwnd,
            ..Default::default()
        };
        let palette = components::Palette::new(app.preferences.dark);
        palette.surface(&app.graphics, target, components::SMALL_RADIUS, state);
        app.graphics.icon(
            icon,
            (target.left + target.right) / 2.,
            (target.top + target.bottom) / 2.,
            15.,
            native_bubbles::rgb(native_bubbles::palette().text),
        );
    }

    pub(crate) unsafe fn layout(&self, app: &App) {
        let Some(label) = app
            .shows_update_action()
            .then(|| app.update_state.notice_label())
            .flatten()
        else {
            self.hide(app);
            return;
        };
        self.show_at(app, app.update_action_rect(), &format!("{label} (F6)"));
    }

    pub(super) unsafe fn hide(&self, app: &App) {
        if self.visible.replace(false) {
            self.bounds.set(None);
            if GetFocus() == self.hwnd {
                app.focus_page();
            }
            let _ = ShowWindow(self.hwnd, SW_HIDE);
        }
    }

    pub(super) unsafe fn show_at(&self, app: &App, target: D2D_RECT_F, label: &str) {
        let label = wide(label);
        if *self.text.borrow() != label {
            let _ = SetWindowTextW(self.hwnd, PCWSTR(label.as_ptr()));
            let old_label = self.text.replace(label);
            self.set_tool(app.hwnd, TTM_UPDATETIPTEXTW);
            drop(old_label);
        }
        let px = |v: f32| (v * app.scale).round() as i32;
        let bounds = (
            px(target.left),
            px(target.top),
            px(target.right),
            px(target.bottom),
        );
        if self.bounds.replace(Some(bounds)) == Some(bounds) {
            return;
        }
        self.visible.set(true);
        let _ = SetWindowPos(
            self.hwnd,
            Some(HWND_TOP),
            px(target.left),
            px(target.top),
            px(target.right) - px(target.left),
            px(target.bottom) - px(target.top),
            SWP_NOACTIVATE | SWP_SHOWWINDOW,
        );
    }
}

unsafe extern "system" fn input_changed(
    hwnd: HWND,
    msg: u32,
    w: WPARAM,
    l: LPARAM,
    id: usize,
    owner: usize,
) -> LRESULT {
    if msg == WM_NCDESTROY {
        let _ = RemoveWindowSubclass(hwnd, Some(input_changed), id);
    }
    if msg == WM_MOUSEMOVE {
        let _ = TrackMouseEvent(&mut TRACKMOUSEEVENT {
            cbSize: size_of::<TRACKMOUSEEVENT>() as u32,
            dwFlags: TME_LEAVE,
            hwndTrack: hwnd,
            ..Default::default()
        });
    }
    let result = DefSubclassProc(hwnd, msg, w, l);
    if id == tab_strip::ID
        && matches!(
            msg,
            WM_MOUSEMOVE | WM_MOUSELEAVE | WM_SETFOCUS | WM_KILLFOCUS
        )
    {
        let _ = PostMessageW(
            Some(HWND(owner as _)),
            tab_strip::INPUT_CHANGED,
            WPARAM(msg as usize),
            LPARAM(0),
        );
    }
    if matches!(
        msg,
        WM_MOUSEMOVE
            | WM_MOUSELEAVE
            | WM_SETFOCUS
            | WM_KILLFOCUS
            | WM_LBUTTONDOWN
            | WM_LBUTTONUP
            | WM_CAPTURECHANGED
            | BM_SETSTATE
    ) {
        let _ = InvalidateRect(Some(HWND(owner as _)), None, false);
    }
    result
}

impl App {
    pub(crate) fn shows_update_action(&self) -> bool {
        self.private_folder.is_none()
            && self.smoke.is_none()
            && !self.field_open
            && !self.settings_open
            && !self.workspace.cycle.visible
            && self.fullscreen_tab().is_none()
            && self.peek.is_none()
            && self.tile_editor.is_none()
            && !(self.edge_mode() && self.column_hidden() && !self.compact_header())
            && self.update_state.notice().is_some()
    }
}

pub(crate) fn available() -> bool {
    APP.with(|cell| {
        cell.try_borrow()
            .ok()
            .is_some_and(|a| a.as_ref().is_some_and(|app| app.update_button.visible()))
    })
}

pub(crate) unsafe fn handle_key(msg: &MSG) -> bool {
    APP.with(|cell| {
        let Ok(borrow) = cell.try_borrow() else {
            return false;
        };
        let Some(app) = borrow.as_ref() else {
            return false;
        };
        if msg.hwnd != app.update_button.hwnd || !app.update_button.visible() {
            return false;
        }
        match VIRTUAL_KEY(msg.wParam.0 as u16) {
            VK_RETURN => emit(app.hwnd, Event::UpdateButton(false)),
            VK_APPS => emit(app.hwnd, Event::UpdateButton(true)),
            VK_F10 if GetKeyState(VK_SHIFT.0 as i32) < 0 => {
                emit(app.hwnd, Event::UpdateButton(true))
            }
            VK_ESCAPE | VK_F6 | VK_TAB => app.focus_page(),
            _ => return false,
        }
        true
    })
}

pub(crate) unsafe fn activate(app: &mut App, menu: bool) -> Result<()> {
    if !app.update_button.visible() || app.update_state.notice().is_none() {
        return Ok(());
    }
    if menu {
        let mut rect = RECT::default();
        GetWindowRect(app.update_button.hwnd, &mut rect)?;
        let mut anchor = POINT {
            x: rect.left,
            y: rect.bottom,
        };
        let _ = ScreenToClient(app.hwnd, &mut anchor);
        if app
            .choose(
                anchor.x as f32 / app.scale,
                anchor.y as f32 / app.scale,
                ["Hide for this release"].into_iter(),
                "",
            )?
            .is_some()
        {
            app.update_state
                .dismiss_notice(&app.library)
                .map_err(spaces::database_error)?;
        }
    } else {
        package_updates::Control::Check.activate(app)?;
    }
    app.layout();
    app.invalidate();
    Ok(())
}
