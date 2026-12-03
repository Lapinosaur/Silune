//! App-owned Win32 push buttons keep BUTTON accessibility and its keyboard/click contract.
use crate::*;
use windows::Win32::UI::Shell::{DefSubclassProc, RemoveWindowSubclass, SetWindowSubclass};

const TIP: PCWSTR = w!("Silune.ButtonTooltips");

unsafe extern "system" fn tip_owner(
    owner: HWND,
    msg: u32,
    w: WPARAM,
    l: LPARAM,
    id: usize,
    _: usize,
) -> LRESULT {
    if msg == WM_NCDESTROY {
        let _ = RemoveWindowSubclass(owner, Some(tip_owner), id);
        if let Ok(handle) = RemovePropW(owner, TIP) {
            if !handle.is_invalid() {
                let _ = DestroyWindow(HWND(handle.0));
            }
        }
    }
    DefSubclassProc(owner, msg, w, l)
}

unsafe fn add_tip(button: HWND, label: &mut [u16]) -> Option<HWND> {
    let owner = GetParent(button).ok()?;
    let mut tip = HWND(GetPropW(owner, TIP).0);
    if tip.is_invalid() {
        tip = CreateWindowExW(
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
        .ok()?;
        if !SetWindowSubclass(owner, Some(tip_owner), 1, 0).as_bool()
            || SetPropW(owner, TIP, Some(HANDLE(tip.0))).is_err()
        {
            let _ = DestroyWindow(tip);
            return None;
        }
        native_bubbles::attach(tip, native_bubbles::Role::Tooltip);
    }
    let tool = TTTOOLINFOW {
        cbSize: size_of::<TTTOOLINFOW>() as u32,
        uFlags: TTF_SUBCLASS | TTF_IDISHWND,
        hwnd: owner,
        uId: button.0 as usize,
        lpszText: PWSTR(label.as_mut_ptr()),
        ..Default::default()
    };
    SendMessageW(
        tip,
        TTM_ADDTOOLW,
        None,
        Some(LPARAM((&raw const tool) as isize)),
    );
    Some(tip)
}

fn glyph(label: &str) -> Option<u16> {
    Some(match label {
        "New tab" | "Always open a new tab" | "Add" => 0xe710,
        "Switch to tab" | "Always switch" | "Return to tab" | "Open as tab" | "Open in Silune"
        | "Use site player" => 0xe8a7,
        "Open beside" | "Remove from Split View" => 0xe8a1,
        "Close" | "Close tab" | "Close Find on Page" | "Cancel" => 0xe711,
        "Move left" => 0xe72b,
        "Move right" => 0xe72a,
        "Previous match" => 0xe70e,
        "Next match" => 0xe70d,
        "Search options" => 0xe712,
        "Palette" => 0xe790,
        "Save" | "Done" | "Apply" => 0xe73e,
        "Remove" | "Clear" => 0xe74d,
        "Inspect" => 0xe943,
        "Hard reload" => 0xe72c,
        "Minimize" => 0xe921,
        "Open" | "Choose" => 0xe8e5,
        name if name.starts_with("Close ") => 0xe711,
        _ => return None,
    })
}

struct Button {
    menu_glyph: Option<u16>,
    menu: bool,
    art: Option<native_bubbles::Bitmap>,
    check: bool,
    toggle: bool,
    compact: bool,
    sheet: bool,
    hot: Cell<bool>,
    tooltip: Option<HWND>,
    // Comctl32 retains the pointer for the lifetime of the tooltip registration.
    label: Vec<u16>,
    font: Cell<(u32, HFONT)>,
}
impl Drop for Button {
    fn drop(&mut self) {
        unsafe {
            let (_, font) = self.font.get();
            if !font.is_invalid() {
                let _ = DeleteObject(font.into());
            }
        }
    }
}

pub(crate) unsafe fn attach(hwnd: HWND, compact: bool) {
    attach_with_style(hwnd, compact, false, false, None, None);
}

pub(crate) unsafe fn attach_dialog(hwnd: HWND, sheet: bool, icon_only: bool) {
    attach_with_style(
        hwnd,
        icon_only || (sheet && GetDlgCtrlID(hwnd) == IDCANCEL.0),
        sheet,
        false,
        None,
        None,
    );
}

pub(crate) unsafe fn attach_menu(
    hwnd: HWND,
    compact: bool,
    art: Option<native_bubbles::Bitmap>,
    menu_glyph: Option<u16>,
) {
    attach_with_style(hwnd, compact, false, true, art, menu_glyph);
}
unsafe fn attach_with_style(
    hwnd: HWND,
    compact: bool,
    sheet: bool,
    menu: bool,
    art: Option<native_bubbles::Bitmap>,
    menu_glyph: Option<u16>,
) {
    let mut class = [0u16; 16];
    let n = GetClassNameW(hwnd, &mut class) as usize;
    if !String::from_utf16_lossy(&class[..n]).eq_ignore_ascii_case("BUTTON") {
        return;
    }
    let style = GetWindowLongW(hwnd, GWL_STYLE);
    let check = matches!(
        style & BS_TYPEMASK,
        BS_CHECKBOX | BS_AUTOCHECKBOX | BS_3STATE | BS_AUTO3STATE
    );
    if (!check
        && !matches!(
            style & BS_TYPEMASK,
            BS_PUSHBUTTON | BS_DEFPUSHBUTTON | BS_OWNERDRAW
        ))
        || style & (BS_ICON | BS_BITMAP) != 0
    {
        return;
    }
    let mut label = vec![0; GetWindowTextLengthW(hwnd) as usize + 1];
    let n = GetWindowTextW(hwnd, &mut label) as usize;
    let compact = compact && glyph(&String::from_utf16_lossy(&label[..n])).is_some();
    let toggle = check && style & BS_PUSHLIKE != 0;
    let mut button = Box::new(Button {
        menu_glyph,
        menu,
        art,
        check: check && !toggle,
        toggle,
        compact,
        sheet,
        hot: Cell::new(false),
        tooltip: None,
        label,
        font: Cell::new((0, HFONT::default())),
    });
    if !SetWindowSubclass(hwnd, Some(proc), 1, (&mut *button) as *mut Button as usize).as_bool() {
        return;
    }
    if compact {
        button.tooltip = add_tip(hwnd, &mut button.label);
    }
    let _ = Box::into_raw(button);
}

impl Button {
    unsafe fn paint(&self, hwnd: HWND, dc: HDC) {
        let mut r = RECT::default();
        let _ = GetClientRect(hwnd, &mut r);
        let dpi = if self.sheet {
            native_dialog::Sheet::control_dpi(hwnd)
        } else {
            GetDpiForWindow(hwnd).max(96)
        };
        let scale = dpi as f32 / 96.;
        let px = |v: f32| (v * scale).round() as i32;
        let p = native_bubbles::palette();
        let disabled = !IsWindowEnabled(hwnd).as_bool();
        let pressed = SendMessageW(hwnd, BM_GETSTATE, None, None).0 & BST_PUSHED as isize != 0;
        if self.check {
            choice_mark::paint(
                hwnd,
                dc,
                components::ControlState {
                    pressed,
                    disabled,
                    focused: GetFocus() == hwnd,
                    hot: self.hot.get(),
                },
            );
            return;
        }
        let primary = !self.menu
            && if self.sheet {
                GetDlgCtrlID(hwnd) == IDOK.0
            } else {
                GetWindowLongW(hwnd, GWL_STYLE) & BS_TYPEMASK == BS_DEFPUSHBUTTON
            };
        let selected = self.toggle && SendMessageW(hwnd, BM_GETCHECK, None, None).0 != 0;
        let focused = GetFocus() == hwnd;
        let highlight = (pressed || primary) && !disabled;
        let text_toggle = self.toggle && !self.compact;
        let background = if self.menu && !disabled && (pressed || self.hot.get()) {
            p.command_hover(self.compact)
        } else if text_toggle && self.hot.get() && !pressed && !disabled {
            p.hover
        } else if primary && self.hot.get() && !disabled && !pressed && !p.high_contrast {
            let mix = |shift: u32| {
                (((p.text.0 >> shift & 255) * 7 + (p.background.0 >> shift & 255)) / 8) << shift
            };
            COLORREF(mix(0) | mix(8) | mix(16))
        } else if highlight {
            p.text
        } else if selected {
            p.selection_surface()
        } else if self.hot.get() && !disabled {
            p.hover
        } else {
            p.background
        };
        let ink = if disabled {
            p.secondary
        } else if self.menu {
            p.command_ink(self.compact && self.hot.get(), self.hot.get() || pressed)
        } else if highlight {
            p.background
        } else if self.hot.get() {
            p.hover_text
        } else {
            p.text
        };
        let (accent, on_accent) = p.accent();
        let (background, ink) = if self.sheet && primary && !disabled {
            if pressed {
                (p.text, p.background)
            } else if self.hot.get() {
                (
                    p.selection_surface(),
                    if p.high_contrast {
                        p.hover_text
                    } else {
                        p.text
                    },
                )
            } else {
                (accent, on_accent)
            }
        } else {
            (background, ink)
        };
        let saved = SaveDC(dc);
        let brush = GetStockObject(DC_BRUSH);
        SetDCBrushColor(dc, p.background);
        FillRect(dc, &r, HBRUSH(brush.0));
        let _ = InflateRect(&mut r, -px(1.), -px(1.));
        if pressed && !disabled {
            r.top += px(1.);
        }
        let border = if self.menu || text_toggle || (self.sheet && (self.compact || primary)) {
            background
        } else if selected {
            accent
        } else if focused || highlight {
            p.text
        } else {
            p.border
        };
        native_bubbles::rounded(dc, r, px(4.5), Some(background), Some(border));
        if text_toggle && selected {
            let center = (r.left + r.right) / 2;
            let bottom = r.bottom - px(2.);
            let indicator =
                native_dialog::bounds(center - px(7.), bottom - px(2.), center + px(7.), bottom);
            let marker = if p.high_contrast || pressed {
                ink
            } else {
                accent
            };
            native_bubbles::rounded(dc, indicator, px(1.), Some(marker), None);
        }
        SetBkMode(dc, TRANSPARENT);
        SetTextColor(dc, ink);
        let font = SendMessageW(hwnd, WM_GETFONT, None, None);
        if font.0 != 0 {
            SelectObject(dc, HGDIOBJ(font.0 as _));
        }
        let mut text = vec![0; GetWindowTextLengthW(hwnd) as usize + 1];
        let n = GetWindowTextW(hwnd, &mut text) as usize;
        let mut size = SIZE::default();
        let _ = GetTextExtentPoint32W(dc, &text[..n], &mut size);
        let symbol = if self.menu && !self.compact {
            self.menu_glyph
        } else {
            glyph(&String::from_utf16_lossy(&text[..n]))
        };
        let icon = px(14.);
        let gap = px(5.);
        let inset = px(4.);
        let show_icon = symbol.is_some()
            && (self.menu || self.compact || r.right - r.left >= icon + gap + size.cx + 2 * inset);
        let center = (r.left + r.right) / 2;
        if show_icon {
            let (old_dpi, old) = self.font.get();
            if dpi != old_dpi {
                if let Ok(next) = dpi::control_font_family(w!("Segoe MDL2 Assets"), 13., scale) {
                    self.font.set((dpi, next));
                    if !old.is_invalid() {
                        let _ = DeleteObject(old.into());
                    }
                }
            }
            let face = self.font.get().1;
            if !face.is_invalid() {
                let prior = SelectObject(dc, face.into());
                let x = if self.compact {
                    center - icon / 2
                } else if self.menu {
                    r.left + px(8.)
                } else {
                    center - (icon + gap + size.cx) / 2
                };
                let mut bounds = RECT {
                    left: x,
                    right: x + icon,
                    ..r
                };
                DrawTextW(
                    dc,
                    &mut [symbol.unwrap()],
                    &mut bounds,
                    DT_CENTER | DT_VCENTER | DT_SINGLELINE | DT_NOPREFIX,
                );
                SelectObject(dc, prior);
                if !self.compact {
                    r.left = x + icon + gap;
                    if !self.menu {
                        r.right = r.left + size.cx + 1;
                    }
                }
            }
        }
        if self.menu && !self.compact {
            if !show_icon {
                r.left += px(8.);
            }
            r.right -= px(8.);
            if let Ok(child) = GetWindow(hwnd, GW_CHILD) {
                let mut bounds = RECT::default();
                if GetWindowRect(child, &mut bounds).is_ok() {
                    r.right -= bounds.right - bounds.left;
                }
            }
            if let Some(art) = &self.art {
                let size =
                    native_bubbles::paint_menu_art(dc, art.0, r.left, (r.top + r.bottom) / 2);
                r.left += size + px(8.);
            }
        }
        if !self.compact {
            DrawTextW(
                dc,
                &mut text[..n],
                &mut r,
                (if self.menu { DT_LEFT } else { DT_CENTER })
                    | DT_VCENTER
                    | DT_SINGLELINE
                    | DT_END_ELLIPSIS
                    | DT_NOPREFIX,
            );
        }
        let keyboard_focus = (!self.menu && !text_toggle)
            || SendMessageW(hwnd, WM_QUERYUISTATE, None, None).0 & UISF_HIDEFOCUS as isize == 0;
        if focused && (self.sheet || self.menu) && keyboard_focus {
            let _ = GetClientRect(hwnd, &mut r);
            let _ = InflateRect(&mut r, -px(3.), -px(3.));
            native_bubbles::rounded(
                dc,
                r,
                px(4.),
                None,
                Some(if primary { ink } else { accent }),
            );
        } else if focused && keyboard_focus {
            let _ = GetClientRect(hwnd, &mut r);
            let _ = InflateRect(&mut r, -px(3.), -px(3.));
            let _ = DrawFocusRect(dc, &r);
        }
        let _ = RestoreDC(dc, saved);
    }
}

unsafe extern "system" fn proc(
    hwnd: HWND,
    msg: u32,
    w: WPARAM,
    l: LPARAM,
    id: usize,
    data: usize,
) -> LRESULT {
    let state = &*(data as *const Button);
    if msg == WM_COMMAND && state.menu {
        if let Ok(parent) = GetParent(hwnd) {
            return SendMessageW(parent, msg, Some(w), Some(l));
        }
    }
    if msg == WM_NCDESTROY {
        let _ = RemoveWindowSubclass(hwnd, Some(proc), id);
        if let (Some(tip), Ok(owner)) = (state.tooltip, GetParent(hwnd)) {
            let tool = TTTOOLINFOW {
                cbSize: size_of::<TTTOOLINFOW>() as u32,
                hwnd: owner,
                uId: hwnd.0 as usize,
                ..Default::default()
            };
            SendMessageW(
                tip,
                TTM_DELTOOLW,
                None,
                Some(LPARAM((&raw const tool) as isize)),
            );
        }
        drop(Box::from_raw(data as *mut Button));
        return DefSubclassProc(hwnd, msg, w, l);
    }
    if matches!(msg, WM_PAINT | WM_PRINTCLIENT) {
        if msg == WM_PAINT {
            let mut ps = PAINTSTRUCT::default();
            let dc = BeginPaint(hwnd, &mut ps);
            state.paint(hwnd, dc);
            let _ = EndPaint(hwnd, &ps);
        } else {
            state.paint(hwnd, HDC(w.0 as _));
        }
        return LRESULT(0);
    }
    if msg == WM_ERASEBKGND {
        return LRESULT(1);
    }
    if msg == WM_MOUSEMOVE && !state.hot.replace(true) {
        let _ = TrackMouseEvent(&mut TRACKMOUSEEVENT {
            cbSize: size_of::<TRACKMOUSEEVENT>() as u32,
            dwFlags: TME_LEAVE,
            hwndTrack: hwnd,
            ..Default::default()
        });
        let _ = InvalidateRect(Some(hwnd), None, false);
    } else if msg == WM_MOUSELEAVE {
        state.hot.set(false);
        let _ = InvalidateRect(Some(hwnd), None, false);
    }
    let changed = matches!(
        msg,
        WM_ENABLE
            | WM_SETFOCUS
            | WM_KILLFOCUS
            | WM_LBUTTONDOWN
            | WM_LBUTTONUP
            | WM_CAPTURECHANGED
            | WM_KEYDOWN
            | WM_KEYUP
            | BM_SETSTATE
            | BM_SETCHECK
            | BM_SETSTYLE
            | WM_SETTEXT
            | WM_DPICHANGED_AFTERPARENT
    );
    let result = DefSubclassProc(hwnd, msg, w, l);
    if changed && IsWindow(Some(hwnd)).as_bool() {
        let _ = InvalidateRect(Some(hwnd), None, false);
    }
    result
}
