//! Native controls for the page under the pointer in a two-page split.
use crate::*;

pub const TIMER: usize = 84;
const NAMES: [&str; 4] = [
    "Move left",
    "Move right",
    "Remove from Split View",
    "Close tab",
];
#[derive(Copy, Clone, PartialEq)]
pub enum Command {
    Left,
    Right,
    Separate,
    Close,
}
const COMMANDS: [Command; 4] = [
    Command::Left,
    Command::Right,
    Command::Separate,
    Command::Close,
];
fn enabled(command: Command, index: usize) -> bool {
    match command {
        Command::Left => index == 1,
        Command::Right => index == 0,
        _ => true,
    }
}
#[derive(Copy, Clone, PartialEq)]
struct Placement {
    tab: u64,
    x: i32,
    y: i32,
    size: i32,
    dark: bool,
    side: usize,
}
pub struct Capsule {
    hwnd: HWND,
    buttons: Vec<HWND>,
    tracking: Cell<bool>,
    geometry: Cell<Option<Placement>>,
}
unsafe extern "system" fn proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    match msg {
        WM_COMMAND if wp.0 >> 16 == 0 => {
            if let (Some(command), Ok(owner)) = (
                COMMANDS.get((wp.0 as u16).saturating_sub(1) as usize),
                GetParent(hwnd),
            ) {
                let tab = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as u64;
                if tab != 0 {
                    emit(owner, Event::Action(Action::Pane(tab, *command)));
                }
            }
            LRESULT(0)
        }
        WM_DRAWITEM if lp.0 != 0 => {
            let draw = &*(lp.0 as *const DRAWITEMSTRUCT);
            let Some(icon) = ["‹", "›", "↗", "×"].get(draw.CtlID.wrapping_sub(1) as usize)
            else {
                return LRESULT(0);
            };
            let dark = GetWindowLongPtrW(draw.hwndItem, GWLP_USERDATA) != 0;
            let hot = draw.itemState.0 & (ODS_HOTLIGHT.0 | ODS_SELECTED.0) != 0;
            let disabled = draw.itemState.0 & ODS_DISABLED.0 != 0;
            let bg = if dark {
                if hot {
                    0x565656
                } else {
                    0x353535
                }
            } else if hot {
                0xe2e2e2
            } else {
                0xf7f7f7
            };
            SetDCBrushColor(draw.hDC, COLORREF(bg));
            FillRect(draw.hDC, &draw.rcItem, HBRUSH(GetStockObject(DC_BRUSH).0));
            SetBkMode(draw.hDC, TRANSPARENT);
            SetTextColor(
                draw.hDC,
                COLORREF(if disabled {
                    0x999999
                } else if dark {
                    0xffffff
                } else {
                    0x252525
                }),
            );
            let old = SelectObject(
                draw.hDC,
                HGDIOBJ(SendMessageW(draw.hwndItem, WM_GETFONT, None, None).0 as _),
            );
            let mut r = draw.rcItem;
            DrawTextW(
                draw.hDC,
                &mut icon.encode_utf16().collect::<Vec<_>>(),
                &mut r,
                DT_CENTER | DT_VCENTER | DT_SINGLELINE,
            );
            if !old.is_invalid() {
                SelectObject(draw.hDC, old);
            }
            if draw.itemState.0 & ODS_FOCUS.0 != 0 {
                let _ = DrawFocusRect(draw.hDC, &r);
            }
            LRESULT(1)
        }
        _ => DefWindowProcW(hwnd, msg, wp, lp),
    }
}
impl Capsule {
    pub unsafe fn new(owner: HWND) -> Result<Self> {
        let inst = HINSTANCE(GetModuleHandleW(None)?.0);
        let class = WNDCLASSW {
            lpfnWndProc: Some(proc),
            hInstance: inst,
            lpszClassName: w!("AerisSplitControls"),
            hCursor: LoadCursorW(None, IDC_ARROW)?,
            ..Default::default()
        };
        RegisterClassW(&class);
        let hwnd = CreateWindowExW(
            WS_EX_CONTROLPARENT,
            class.lpszClassName,
            w!("Split View controls"),
            WS_CHILD | WS_CLIPCHILDREN,
            0,
            0,
            0,
            0,
            Some(owner),
            None,
            Some(inst),
            None,
        )?;
        let mut buttons = Vec::new();
        for (i, label) in NAMES.iter().enumerate() {
            buttons.push(CreateWindowExW(
                WINDOW_EX_STYLE(0),
                w!("BUTTON"),
                PCWSTR(wide(label).as_ptr()),
                WS_CHILD | WS_VISIBLE | WS_TABSTOP | WINDOW_STYLE(BS_OWNERDRAW as u32),
                0,
                0,
                0,
                0,
                Some(hwnd),
                Some(HMENU((i + 1) as _)),
                Some(inst),
                None,
            )?);
        }
        Ok(Self {
            hwnd,
            buttons,
            tracking: Cell::new(false),
            geometry: Cell::new(None),
        })
    }
    unsafe fn hide(&self) {
        if self.geometry.take().is_some() {
            SetWindowLongPtrW(self.hwnd, GWLP_USERDATA, 0);
            let _ = ShowWindow(self.hwnd, SW_HIDE);
        }
    }
    pub unsafe fn layout(&self, app: &App) {
        let active = app.preferences.input.split_controls.get() && app.visible_pair().is_some();
        if self.tracking.replace(active) != active {
            if active {
                SetTimer(Some(app.hwnd), TIMER, 90, None);
            } else {
                let _ = KillTimer(Some(app.hwnd), TIMER);
            }
        }
        if !active {
            self.hide();
            return;
        }
        self.tick(app);
    }
    pub unsafe fn tick(&self, app: &App) {
        let mut p = POINT::default();
        if GetForegroundWindow() != app.hwnd
            || GetCursorPos(&mut p).is_err()
            || !ScreenToClient(app.hwnd, &mut p).as_bool()
        {
            self.hide();
            return;
        }
        self.show_at(app, p);
    }
    unsafe fn show_at(&self, app: &App, p: POINT) {
        let Some(pair) = app.visible_pair() else {
            self.hide();
            return;
        };
        let b = app.bounds();
        if p.x < b.left || p.x >= b.right || p.y < b.top || p.y >= b.bottom {
            self.hide();
            return;
        }
        let divider = b.left + ((b.right - b.left) as f32 * app.split_ratio) as i32;
        let index = usize::from(p.x >= divider);
        let (left, right) = if index == 0 {
            (b.left, divider - 3)
        } else {
            (divider + 3, b.right)
        };
        let size = (26. * app.scale).round().max(1.) as i32;
        if right - left < 4 * size + 4 {
            self.hide();
            return;
        }
        let x = (left + right) / 2 - size * 2;
        let y = b.top + (8. * app.scale).round() as i32;
        let geometry = Placement {
            tab: pair[index],
            x,
            y,
            size,
            dark: app.preferences.dark,
            side: index,
        };
        if self.geometry.replace(Some(geometry)) == Some(geometry) {
            return;
        }
        SetWindowLongPtrW(self.hwnd, GWLP_USERDATA, pair[index] as isize);
        for (i, button) in self.buttons.iter().enumerate() {
            SetWindowLongPtrW(*button, GWLP_USERDATA, app.preferences.dark as isize);
            let _ = EnableWindow(*button, enabled(COMMANDS[i], index));
            dpi::assign_font(*button, app.font);
            let _ = SetWindowPos(
                *button,
                None,
                (i as i32) * size,
                0,
                size,
                size,
                SWP_NOACTIVATE | SWP_NOZORDER,
            );
            let _ = InvalidateRect(Some(*button), None, true);
        }
        let region = CreateRoundRectRgn(0, 0, size * 4 + 1, size + 1, size, size);
        if SetWindowRgn(self.hwnd, Some(region), true) == 0 {
            let _ = DeleteObject(region.into());
        }
        let _ = SetWindowPos(
            self.hwnd,
            Some(HWND_TOP),
            x,
            y,
            size * 4,
            size,
            SWP_NOACTIVATE | SWP_SHOWWINDOW,
        );
    }
}
impl App {
    fn visible_pair(&self) -> Option<[u64; 2]> {
        self.split.filter(|pair| {
            !self.field_open
                && !self.settings_open
                && self
                    .peek
                    .as_ref()
                    .is_none_or(|p| self.current().is_none_or(|t| t.id != p.owner))
                && self.find.is_none()
                && self.fullscreen_tab().is_none()
                && self.floating_video.is_none()
                && self.detached.is_none()
                && self.current().is_some_and(|t| pair.contains(&t.id))
        })
    }
    pub(crate) unsafe fn pane_command(&mut self, id: u64, command: Command) -> Result<()> {
        let Some(pair) = self.visible_pair() else {
            return Ok(());
        };
        let Some(i) = pair.iter().position(|t| *t == id) else {
            return Ok(());
        };
        if !enabled(command, i) {
            return Ok(());
        }
        match command {
            Command::Left | Command::Right => self.split = Some([pair[1], pair[0]]),
            Command::Separate => {
                self.split = None;
                if let Some(row) = self.tabs.iter().position(|t| t.id == id) {
                    self.action(Action::Select(row))?;
                }
            }
            Command::Close => self.close_tab(id)?,
        }
        self.layout();
        self.invalidate();
        Ok(())
    }
    pub(crate) unsafe fn divider_menu(&mut self, x: i32, y: i32) -> Result<()> {
        let Some(pair) = self.visible_pair() else {
            return Ok(());
        };
        let Some(id) = self.current().map(|t| t.id) else {
            return Ok(());
        };
        let index = usize::from(pair[1] == id);
        let menu = NAMES
            .iter()
            .enumerate()
            .map(|(i, label)| components::MenuItem {
                label,
                checked: false,
                enabled: enabled(COMMANDS[i], index),
            });
        if let Some(i) = self.choose_items(x as f32 / self.scale, y as f32 / self.scale, menu)? {
            self.pane_command(id, COMMANDS[i])?;
        }
        Ok(())
    }
    pub(crate) unsafe fn probe_pane_controls(&mut self) -> Result<bool> {
        let Some(pair) = self.visible_pair() else {
            return Ok(false);
        };
        self.preferences.input.split_controls.set(true);
        let b = self.bounds();
        self.split_capsule.show_at(
            self,
            POINT {
                x: b.left + 5,
                y: b.top + 10,
            },
        );
        let displayed = IsWindowVisible(self.split_capsule.hwnd).as_bool()
            && !IsWindowEnabled(self.split_capsule.buttons[0]).as_bool()
            && IsWindowEnabled(self.split_capsule.buttons[1]).as_bool();
        self.pane_command(pair[0], Command::Left)?;
        let guarded = self.split == Some(pair);
        self.pane_command(pair[0], Command::Right)?;
        let swapped = self.split == Some([pair[1], pair[0]]);
        self.pane_command(pair[0], Command::Left)?;
        self.pane_command(pair[0], Command::Separate)?;
        let separate = self.split.is_none() && self.tabs.iter().any(|t| t.id == pair[1]);
        self.preferences.input.split_controls.set(false);
        self.split = Some(pair);
        self.layout();
        Ok(displayed && guarded && swapped && separate)
    }
}
