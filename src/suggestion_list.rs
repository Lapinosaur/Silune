//! Win32 listbox visuals for address and search suggestions. Its strings, selection,
//! notifications and accessibility provider remain owned by the standard control.
use crate::*;
use windows::Win32::UI::Shell::{DefSubclassProc, SetWindowSubclass};

pub(crate) unsafe fn attach(hwnd: HWND) -> Result<()> {
    SetLayeredWindowAttributes(hwnd, COLORREF(0), 255, LWA_ALPHA)?;
    SetWindowSubclass(hwnd, Some(list_proc), 1, 0).ok()?;
    native_bubbles::attach(hwnd, native_bubbles::Role::Control);
    Ok(())
}

fn px(dip: f32, dpi: u32) -> i32 {
    (dip * dpi as f32 / 96.).round() as i32
}

unsafe fn outline(hwnd: HWND, dc: HDC) {
    let rgn = CreateRectRgn(0, 0, 0, 0);
    if !rgn.is_invalid() {
        if GetWindowRgn(hwnd, rgn).0 > 0 {
            SetDCBrushColor(dc, native_bubbles::palette().border);
            let weight = px(1., GetDpiForWindow(hwnd)).max(1);
            let _ = FrameRgn(dc, rgn, HBRUSH(GetStockObject(DC_BRUSH).0), weight, weight);
        }
        let _ = DeleteObject(rgn.into());
    }
}

unsafe extern "system" fn list_proc(
    hwnd: HWND,
    msg: u32,
    w: WPARAM,
    l: LPARAM,
    _: usize,
    _: usize,
) -> LRESULT {
    match msg {
        WM_MOUSEMOVE | WM_MOUSELEAVE => {
            let mut over = 0;
            if msg == WM_MOUSEMOVE {
                let _ = TrackMouseEvent(&mut TRACKMOUSEEVENT {
                    cbSize: size_of::<TRACKMOUSEEVENT>() as u32,
                    dwFlags: TME_LEAVE,
                    hwndTrack: hwnd,
                    ..Default::default()
                });
                let item = SendMessageW(hwnd, LB_ITEMFROMPOINT, None, Some(l)).0;
                if item >> 16 == 0 {
                    over = (item & 0xffff) + 1;
                }
            }
            if SetWindowLongPtrW(hwnd, GWLP_USERDATA, over) != over {
                let _ = InvalidateRect(Some(hwnd), None, false);
            }
        }
        WM_SIZE => {
            let diameter = px(18., GetDpiForWindow(hwnd));
            let region = CreateRoundRectRgn(
                0,
                0,
                (l.0 & 0xffff) as i32 + 1,
                ((l.0 >> 16) & 0xffff) as i32 + 1,
                diameter,
                diameter,
            );
            if !region.is_invalid() && SetWindowRgn(hwnd, Some(region), true) == 0 {
                let _ = DeleteObject(region.into());
            }
        }
        WM_PAINT | WM_PRINTCLIENT => {
            let result = DefSubclassProc(hwnd, msg, w, l);
            let dc = if msg == WM_PAINT {
                GetDC(Some(hwnd))
            } else {
                HDC(w.0 as _)
            };
            if !dc.is_invalid() {
                outline(hwnd, dc);
                if msg == WM_PAINT {
                    ReleaseDC(Some(hwnd), dc);
                }
            }
            return result;
        }
        WM_ERASEBKGND => {
            let dc = HDC(w.0 as _);
            let brush = HBRUSH(native_bubbles::control_color(dc).0 as _);
            let mut r = RECT::default();
            let _ = GetClientRect(hwnd, &mut r);
            FillRect(dc, &r, brush);
            return LRESULT(1);
        }
        _ => {}
    }
    DefSubclassProc(hwnd, msg, w, l)
}

pub(crate) unsafe fn draw(draw: &DRAWITEMSTRUCT) {
    if draw.itemID == u32::MAX {
        return;
    }
    let hwnd = draw.hwndItem;
    let dc = draw.hDC;
    let saved = SaveDC(dc);
    let p = native_bubbles::palette();
    let dpi = GetDpiForWindow(hwnd);
    let selected = draw.itemState.0 & ODS_SELECTED.0 != 0;
    let hovered = GetWindowLongPtrW(hwnd, GWLP_USERDATA) == draw.itemID as isize + 1;
    let brush = HBRUSH(native_bubbles::control_color(dc).0 as _);
    FillRect(dc, &draw.rcItem, brush);
    let mut r = draw.rcItem;
    let _ = InflateRect(&mut r, -px(4., dpi), -px(2., dpi));
    if selected || hovered {
        let fill = if selected {
            p.selection_surface()
        } else {
            p.hover
        };
        native_bubbles::rounded(dc, r, px(6., dpi), Some(fill), None);
        SetTextColor(dc, p.hover_text);
    }
    if selected {
        SetDCBrushColor(
            dc,
            if p.high_contrast {
                p.hover_text
            } else {
                p.accent().0
            },
        );
        let inset = px(6., dpi);
        let edge = RECT {
            left: r.left + inset,
            right: r.left + inset + px(2., dpi),
            top: r.top + inset,
            bottom: r.bottom - inset,
        };
        FillRect(dc, &edge, brush);
    }
    let length = SendMessageW(
        hwnd,
        LB_GETTEXTLEN,
        Some(WPARAM(draw.itemID as usize)),
        None,
    )
    .0;
    if (0..=65535).contains(&length) {
        let mut label = vec![0; length as usize + 1];
        let n = SendMessageW(
            hwnd,
            LB_GETTEXT,
            Some(WPARAM(draw.itemID as usize)),
            Some(LPARAM(label.as_mut_ptr() as isize)),
        )
        .0;
        if n >= 0 {
            let font = SendMessageW(hwnd, WM_GETFONT, None, None);
            if font.0 != 0 {
                SelectObject(dc, HGDIOBJ(font.0 as _));
            }
            SetBkMode(dc, TRANSPARENT);
            r.left += px(14., dpi);
            r.right -= px(10., dpi);
            let text = &mut label[..n as usize];
            let title_end = text.iter().position(|ch| *ch == 9).unwrap_or(text.len());
            if title_end < text.len() {
                let shortcut = &mut text[title_end + 1..];
                let width = keycaps::gdi(
                    dc,
                    &String::from_utf16_lossy(shortcut),
                    r,
                    dpi as f32 / 96.,
                    false,
                );
                r.right -= width + px(8., dpi);
            }
            DrawTextW(
                dc,
                &mut text[..title_end],
                &mut r,
                DT_SINGLELINE | DT_VCENTER | DT_NOPREFIX | DT_END_ELLIPSIS,
            );
        }
    }
    let _ = RestoreDC(dc, saved);
}
