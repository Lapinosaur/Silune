use crate::native_dialog::{bounds, child};
use crate::*;
use windows::Win32::UI::Shell::{DefSubclassProc, SetWindowSubclass};

pub(crate) const SETTING_LABEL: &str = "When an internal page is already open";
const NEW_TAB: i32 = 104;
const ALWAYS: i32 = 102;
const HINT: i32 = 105;
const WIDTH: i32 = 222;
const HEIGHT: i32 = 76;

pub(crate) unsafe fn choose(app: &App, page: &str) -> Option<(bool, bool)> {
    let result = native_dialog::show(
        app.hwnd,
        false,
        WIDTH as i16,
        HEIGHT as i16,
        Some(dialog_proc),
        LPARAM(&page as *const &str as isize),
    )
    .ok()?;
    match result {
        1 => Some((true, false)),
        2 => Some((false, false)),
        3 => Some((true, true)),
        4 => Some((false, true)),
        _ => None,
    }
}

unsafe fn populate(dlg: HWND, page: &str) -> Result<()> {
    let title = format!("{page} is open in this workspace");
    SetWindowTextW(dlg, PCWSTR(wide(&title).as_ptr()))?;
    native_bubbles::attach(dlg, native_bubbles::Role::Panel);
    SetWindowSubclass(dlg, Some(hint_color), 2, 0).ok()?;
    let corner = DWMWCP_ROUND;
    let _ = DwmSetWindowAttribute(
        dlg,
        DWMWA_WINDOW_CORNER_PREFERENCE,
        (&raw const corner).cast(),
        size_of_val(&corner) as u32,
    );
    let heading = child(
        dlg,
        w!("STATIC"),
        &title,
        103,
        0x80, /* SS_NOPREFIX */
        bounds(12, 10, WIDTH - 27, 26),
    )?;
    let font = dpi::control_font_family(
        w!("Segoe UI Semibold"),
        17.,
        GetDpiForWindow(dlg) as f32 / 96.,
    )?;
    dpi::assign_font(heading, font);
    SetWindowLongPtrW(dlg, GWLP_USERDATA, font.0 as isize);
    let switch = child(
        dlg,
        w!("BUTTON"),
        "Switch to tab",
        IDOK.0,
        WS_TABSTOP.0 | BS_DEFPUSHBUTTON as u32,
        bounds(119, 31, WIDTH - 12, 52),
    )?;
    child(
        dlg,
        w!("BUTTON"),
        "New tab",
        NEW_TAB,
        WS_TABSTOP.0 | BS_PUSHBUTTON as u32,
        bounds(12, 31, 113, 52),
    )?;
    child(
        dlg,
        w!("BUTTON"),
        "Remember my choice",
        ALWAYS,
        WS_TABSTOP.0 | BS_AUTOCHECKBOX as u32,
        bounds(12, 56, WIDTH - 12, 71),
    )?;
    let hint = child(
        dlg,
        w!("STATIC"),
        &format!("Settings › Tabs › {SETTING_LABEL}"),
        HINT,
        0x80, /* SS_NOPREFIX */
        bounds(12, 73, WIDTH - 7, 92),
    )?;
    let _ = ShowWindow(hint, SW_HIDE);
    child(
        dlg,
        w!("BUTTON"),
        "Close",
        IDCANCEL.0,
        WS_TABSTOP.0 | BS_PUSHBUTTON as u32,
        bounds(WIDTH - 25, 6, WIDTH - 6, 24),
    )?;
    SendMessageW(dlg, DM_SETDEFID, Some(WPARAM(IDOK.0 as usize)), None);
    let _ = SetFocus(Some(switch));
    Ok(())
}

unsafe extern "system" fn hint_color(
    hwnd: HWND,
    msg: u32,
    w: WPARAM,
    l: LPARAM,
    _: usize,
    _: usize,
) -> LRESULT {
    if msg == WM_CTLCOLORSTATIC && GetDlgCtrlID(HWND(l.0 as _)) == HINT {
        let dc = HDC(w.0 as _);
        let brush = native_bubbles::control_color(dc);
        SetTextColor(dc, native_bubbles::palette().secondary);
        return brush;
    }
    DefSubclassProc(hwnd, msg, w, l)
}

unsafe fn remember(dlg: HWND) -> bool {
    GetDlgItem(Some(dlg), ALWAYS)
        .is_ok_and(|checkbox| SendMessageW(checkbox, BM_GETCHECK, None, None).0 == 1)
}

unsafe extern "system" fn dialog_proc(dlg: HWND, msg: u32, w: WPARAM, l: LPARAM) -> isize {
    match msg {
        WM_INITDIALOG => {
            if populate(dlg, *(l.0 as *const &str)).is_err() {
                let _ = EndDialog(dlg, 0);
            }
            0
        }
        WM_COMMAND => {
            let id = (w.0 & 0xffff) as i32;
            if id == ALWAYS {
                let checked = remember(dlg);
                let (switch, new) = if checked {
                    ("Always switch", "Always open a new tab")
                } else {
                    ("Switch to tab", "New tab")
                };
                for (id, label) in [(IDOK.0, switch), (NEW_TAB, new)] {
                    let _ = SetDlgItemTextW(dlg, id, PCWSTR(wide(label).as_ptr()));
                }
                let mut rect = bounds(0, 0, WIDTH, HEIGHT + if checked { 21 } else { 0 });
                let style = WINDOW_STYLE(GetWindowLongW(dlg, GWL_STYLE) as u32);
                let ex = WINDOW_EX_STYLE(GetWindowLongW(dlg, GWL_EXSTYLE) as u32);
                if MapDialogRect(dlg, &mut rect).is_ok()
                    && AdjustWindowRectExForDpi(&mut rect, style, false, ex, GetDpiForWindow(dlg))
                        .is_ok()
                {
                    let _ = SetWindowPos(
                        dlg,
                        None,
                        0,
                        0,
                        rect.right - rect.left,
                        rect.bottom - rect.top,
                        SWP_NOMOVE | SWP_NOACTIVATE | SWP_NOZORDER,
                    );
                }
                if let Ok(hint) = GetDlgItem(Some(dlg), HINT) {
                    let _ = ShowWindow(hint, if checked { SW_SHOWNOACTIVATE } else { SW_HIDE });
                }
            } else if id == IDOK.0 || id == NEW_TAB {
                let result = if id == IDOK.0 { 1 } else { 2 };
                let _ = EndDialog(dlg, result + 2 * isize::from(remember(dlg)));
            } else if id == IDCANCEL.0 {
                let _ = EndDialog(dlg, 0);
            } else {
                return 0;
            }
            1
        }
        WM_CLOSE => {
            let _ = EndDialog(dlg, 0);
            1
        }
        WM_NCDESTROY => {
            let font = HFONT(SetWindowLongPtrW(dlg, GWLP_USERDATA, 0) as _);
            if !font.is_invalid() {
                let _ = DeleteObject(font.into());
            }
            0
        }
        _ => 0,
    }
}
