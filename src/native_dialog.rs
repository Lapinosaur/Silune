//! Shared dialog units and font for native modal choices.
use crate::*;

#[repr(C, align(4))]
struct Template {
    header: DLGTEMPLATE,
    menu: u16,
    class: u16,
    title: u16,
    points: u16,
    font: [u16; 9],
}

pub(crate) unsafe fn show(
    owner: HWND,
    caption: bool,
    width: i16,
    height: i16,
    proc: DLGPROC,
    data: LPARAM,
) -> Result<isize> {
    let template = Template {
        header: DLGTEMPLATE {
            style: WS_POPUP.0
                | (DS_SETFONT | DS_CENTER) as u32
                | if caption {
                    (WS_CAPTION | WS_SYSMENU).0 | DS_MODALFRAME as u32
                } else {
                    0
                },
            cx: width,
            cy: height,
            ..Default::default()
        },
        menu: 0,
        class: 0,
        title: 0,
        points: 9,
        font: [83, 101, 103, 111, 101, 32, 85, 73, 0],
    };
    let result = DialogBoxIndirectParamW(None, &template.header, Some(owner), proc, data);
    if result < 0 {
        return Err(Error::from_thread());
    }
    Ok(result)
}

pub(crate) unsafe fn child(
    dlg: HWND,
    class: PCWSTR,
    label: &str,
    id: i32,
    flags: u32,
    bounds: RECT,
) -> Result<HWND> {
    create_child(dlg, class, label, id, flags, bounds, false)
}

pub(crate) unsafe fn icon_button(
    dlg: HWND,
    label: &str,
    id: i32,
    flags: u32,
    bounds: RECT,
) -> Result<HWND> {
    create_child(dlg, w!("BUTTON"), label, id, flags, bounds, true)
}

unsafe fn create_child(
    dlg: HWND,
    class: PCWSTR,
    label: &str,
    id: i32,
    flags: u32,
    mut bounds: RECT,
    icon_only: bool,
) -> Result<HWND> {
    MapDialogRect(dlg, &mut bounds)?;
    let ctrl = CreateWindowExW(
        WINDOW_EX_STYLE(0),
        class,
        PCWSTR(wide(label).as_ptr()),
        WS_CHILD | WS_VISIBLE | WINDOW_STYLE(flags),
        bounds.left,
        bounds.top,
        bounds.right - bounds.left,
        bounds.bottom - bounds.top,
        Some(dlg),
        Some(HMENU(id as usize as _)),
        None,
        None,
    )?;
    let font = SendMessageW(dlg, WM_GETFONT, None, None);
    SendMessageW(
        ctrl,
        WM_SETFONT,
        Some(WPARAM(font.0 as usize)),
        Some(LPARAM(1)),
    );
    let sheet = GetWindowLongW(dlg, GWL_STYLE) as u32 & WS_CAPTION.0 != WS_CAPTION.0;
    native_buttons::attach_dialog(ctrl, sheet, icon_only);
    Ok(ctrl)
}

pub(crate) fn bounds(left: i32, top: i32, right: i32, bottom: i32) -> RECT {
    RECT {
        left,
        top,
        right,
        bottom,
    }
}

/// Spacing and dimensions in logical pixels for native sheets.
pub(crate) struct Sheet;
impl Sheet {
    pub const GAP: i32 = components::PAD_BLOCK as i32;
    pub const PAD: i32 = components::PAD_INLINE as i32 * 2;
    pub const LINE: i32 = Self::GAP * 2;
    pub const CONTROL: i32 = Self::LINE + Self::GAP * 2;
    pub const BODY_FONT: f32 = 13.;
    pub const TITLE_FONT: f32 = 17.;

    pub unsafe fn set_dpi(hwnd: HWND, dpi: u32) -> Result<()> {
        SetPropW(hwnd, w!("SiluneSheetDpi"), Some(HANDLE(dpi as usize as _)))
    }
    pub unsafe fn control_dpi(hwnd: HWND) -> u32 {
        if let Ok(parent) = GetParent(hwnd) {
            let dpi = GetPropW(parent, w!("SiluneSheetDpi")).0 as usize as u32;
            if dpi != 0 {
                return dpi;
            }
        }
        GetDpiForWindow(hwnd).max(96)
    }

    pub fn pixels(dip: i32, dpi: u32) -> i32 {
        ((i64::from(dip) * i64::from(dpi) + 48) / 96) as i32
    }

    pub fn at_dpi(rect: RECT, dpi: u32) -> RECT {
        let px = |v| Self::pixels(v, dpi);
        bounds(px(rect.left), px(rect.top), px(rect.right), px(rect.bottom))
    }

    pub unsafe fn place(hwnd: HWND, rect: RECT) -> Result<()> {
        SetWindowPos(
            hwnd,
            None,
            rect.left,
            rect.top,
            rect.right - rect.left,
            rect.bottom - rect.top,
            SWP_NOZORDER | SWP_NOACTIVATE,
        )
    }

    /// Single-line Win32 edits top-align text. Fit the child around its actual
    /// selected font and center that line in the surrounding field surface.
    pub unsafe fn center_edit(edit: HWND, mut rect: RECT, dpi: u32) -> Result<()> {
        let dc = GetDC(Some(edit));
        let font = SendMessageW(edit, WM_GETFONT, None, None);
        let old = SelectObject(dc, HGDIOBJ(font.0 as _));
        let mut metrics = TEXTMETRICW::default();
        let measured = GetTextMetricsW(dc, &mut metrics).as_bool();
        SelectObject(dc, old);
        ReleaseDC(Some(edit), dc);
        let line = if measured {
            metrics.tmHeight
        } else {
            Self::pixels(Self::LINE, dpi)
        };
        let inset = Self::pixels(Self::GAP, dpi);
        rect.left += inset;
        rect.right -= inset;
        rect.top += (rect.bottom - rect.top - line) / 2;
        rect.bottom = rect.top + line;
        Self::place(edit, rect)
    }
}
