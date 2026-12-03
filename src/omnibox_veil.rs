//! A layered native sibling dims the live WebView while the existing field
//! remains above it. The rounded cut-out exposes the Direct2D field frame.
use crate::*;
use windows::Win32::Graphics::Direct2D::Common::D2D_RECT_F;

impl App {
    pub(crate) fn live_omnibox(&self) -> bool {
        self.field_open
            && (!self.new_tab_draft() || self.workspace.on(workspace_settings::Item::Floating))
            && !self.editing_address_line()
            && !self.settings_open
            && self.switcher.is_none()
            && self.name_target.is_none()
            && self
                .current()
                .is_some_and(|t| t.url != navigation::HOME && t.controller.is_some())
    }
}

pub unsafe fn create(parent: HWND) -> Result<HWND> {
    create_layer(parent, w!("AerisOmniboxVeil"), veil_proc, 189)
}

pub(crate) unsafe fn create_layer(
    parent: HWND,
    name: PCWSTR,
    proc: unsafe extern "system" fn(HWND, u32, WPARAM, LPARAM) -> LRESULT,
    opacity: u8,
) -> Result<HWND> {
    let instance = HINSTANCE(GetModuleHandleW(None)?.0);
    let class = WNDCLASSW {
        lpfnWndProc: Some(proc),
        hInstance: instance,
        lpszClassName: name,
        hCursor: LoadCursorW(None, IDC_ARROW)?,
        ..Default::default()
    };
    RegisterClassW(&class);
    let veil = CreateWindowExW(
        WS_EX_LAYERED | WS_EX_NOACTIVATE,
        class.lpszClassName,
        w!(""),
        WS_CHILD,
        0,
        0,
        1,
        1,
        Some(parent),
        None,
        Some(instance),
        None,
    )?;
    if let Err(error) = SetLayeredWindowAttributes(veil, COLORREF(0), opacity, LWA_ALPHA) {
        let _ = DestroyWindow(veil);
        return Err(error);
    }
    Ok(veil)
}

pub unsafe fn exclude_field(region: HRGN, bounds: RECT, field: D2D_RECT_F, scale: f32) {
    let corner = (28. * scale).round() as i32;
    let opening = CreateRoundRectRgn(
        (field.left * scale).round() as i32 - bounds.left,
        (field.top * scale).round() as i32 - bounds.top,
        (field.right * scale).round() as i32 - bounds.left + 1,
        (field.bottom * scale).round() as i32 - bounds.top + 1,
        corner,
        corner,
    );
    CombineRgn(Some(region), Some(region), Some(opening), RGN_DIFF);
    let _ = DeleteObject(opening.into());
}

pub unsafe fn show(veil: HWND, region: HRGN, bounds: RECT, dark: bool) {
    let copy = CreateRectRgn(0, 0, 0, 0);
    CombineRgn(Some(copy), Some(region), None, RGN_COPY);
    if SetWindowRgn(veil, Some(copy), false) == 0 {
        let _ = DeleteObject(copy.into());
    }
    SetWindowLongPtrW(veil, GWLP_USERDATA, if dark { 0x1c1c1c } else { 0xffffff });
    let _ = SetWindowPos(
        veil,
        Some(HWND_TOP),
        bounds.left,
        bounds.top,
        (bounds.right - bounds.left).max(1),
        (bounds.bottom - bounds.top).max(1),
        SWP_NOACTIVATE | SWP_SHOWWINDOW,
    );
    let _ = InvalidateRect(Some(veil), None, false);
}

unsafe extern "system" fn veil_proc(hwnd: HWND, msg: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    match msg {
        WM_PAINT => {
            let mut paint = PAINTSTRUCT::default();
            let dc = BeginPaint(hwnd, &mut paint);
            let brush = CreateSolidBrush(COLORREF(GetWindowLongPtrW(hwnd, GWLP_USERDATA) as u32));
            FillRect(dc, &paint.rcPaint, brush);
            let _ = DeleteObject(brush.into());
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
                emit(parent, Event::Action(Action::BlurEdit));
            }
            LRESULT(0)
        }
        WM_MOUSEACTIVATE => LRESULT(MA_NOACTIVATE as isize),
        _ => DefWindowProcW(hwnd, msg, w, l),
    }
}
