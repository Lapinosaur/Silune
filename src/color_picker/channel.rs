//! The edit and its track share the colour draft. The native slider also exposes its range to Windows.
use super::*;
use windows::Win32::UI::Controls::{TBM_SETPOS, TBM_SETPOSNOTIFY, TBM_SETRANGEMAX};

const SYNC_POSITION: u32 = WM_APP + 0x41d;

pub(super) fn slider(frame: i32) -> Option<(Model, usize)> {
    field_channel(frame - 30).filter(|(model, _)| *model != Model::Rgb)
}

pub(super) unsafe fn attach(hwnd: HWND, model: Model, index: usize) -> Result<()> {
    SendMessageW(
        hwnd,
        TBM_SETRANGEMAX,
        None,
        Some(LPARAM(model.bounds()[index] as isize)),
    );
    SetWindowSubclass(hwnd, Some(slider_proc), 2, 0).ok()
}

pub(super) unsafe fn sync(dlg: HWND, color: Hsv) {
    for model in [Model::Hsl, Model::Hsv] {
        for (index, value) in model.channels(color).into_iter().enumerate() {
            if let Ok(hwnd) = GetDlgItem(Some(dlg), frame_for(model.first() + index as i32)) {
                SendMessageW(
                    hwnd,
                    SYNC_POSITION,
                    None,
                    Some(LPARAM(value.round() as isize)),
                );
            }
        }
    }
}

fn track(area: RECT, dpi: u32) -> RECT {
    let px = |n| Sheet::pixels(n, dpi);
    bounds(
        px(4),
        area.bottom - px(4),
        area.right - px(4),
        area.bottom - px(1),
    )
}

fn slider_track(area: RECT, dpi: u32) -> RECT {
    let px = |n| Sheet::pixels(n, dpi);
    bounds(
        px(5),
        area.bottom - px(6),
        area.right - px(5),
        area.bottom - px(3),
    )
}

pub(super) fn hit(area: RECT, dpi: u32, x: i32, y: i32) -> bool {
    x >= area.left && x < area.right && y >= area.bottom - Sheet::pixels(9, dpi) && y < area.bottom
}

fn set_value(dlg: HWND, draft: &Draft<'_>, model: Model, index: usize, next: f32) {
    let color = draft.color.get();
    let mut values = model.channels(color);
    let precision = if model == Model::Rgb { 1. } else { 10. };
    let next = (next.clamp(0., f32::from(model.bounds()[index])) * precision).round() / precision;
    if (values[index] - next).abs() > 0.0001 || !draft.valid.get() {
        values[index] = next;
        unsafe {
            draft.update(dlg, model.color(values, color.h), 0);
        }
    }
}

pub(super) unsafe fn drag(
    dlg: HWND,
    draft: &Draft<'_>,
    area: RECT,
    model: Model,
    index: usize,
    x: i32,
) {
    let r = if model == Model::Rgb {
        track(area, draft.dpi.get())
    } else {
        slider_track(area, draft.dpi.get())
    };
    let ratio = (x - r.left) as f32 / (r.right - r.left - 1).max(1) as f32;
    set_value(
        dlg,
        draft,
        model,
        index,
        ratio * f32::from(model.bounds()[index]),
    );
}

pub(super) unsafe fn paint(dc: HDC, draft: &Draft<'_>, area: RECT, model: Model, index: usize) {
    let palette = native_bubbles::palette();
    let color = draft.color.get();
    let dpi = draft.dpi.get();
    let ratio = (model.channels(color)[index] / f32::from(model.bounds()[index])).clamp(0., 1.);
    if model == Model::Rgb {
        let r = track(area, dpi);
        let radius = ((r.bottom - r.top) / 2).max(1);
        native_bubbles::rounded(dc, r, radius, Some(palette.hover), None);
        let fill = RECT {
            right: r.left + (ratio * (r.right - r.left) as f32).round() as i32,
            ..r
        };
        let ink = if palette.high_contrast {
            palette.text
        } else {
            COLORREF(native_bubbles::rgb(COLORREF(
                model.channel_preview(color, index, ratio),
            )))
        };
        if fill.right > fill.left {
            // Clip the fill to the outline, including quantities as small as a single pixel.
            let saved = SaveDC(dc);
            let clip = CreateRoundRectRgn(
                r.left,
                r.top,
                r.right + 1,
                r.bottom + 1,
                radius * 2,
                radius * 2,
            );
            ExtSelectClipRgn(dc, Some(clip), RGN_AND);
            let _ = DeleteObject(clip.into());
            SetDCBrushColor(dc, ink);
            FillRect(dc, &fill, HBRUSH(GetStockObject(DC_BRUSH).0));
            let _ = RestoreDC(dc, saved);
        }
        return;
    }

    let r = slider_track(area, dpi);
    let width = r.right - r.left;
    let height = r.bottom - r.top;
    if width < 2 || height < 1 {
        return;
    }
    let stops: [u32; 73] =
        std::array::from_fn(|i| model.channel_preview(color, index, i as f32 / 72.));
    let saved = SaveDC(dc);
    let _ = SetViewportOrgEx(dc, r.left, r.top, None);
    ramp(dc, bounds(0, 0, width, height), stops.len(), 1, &stops);
    let _ = RestoreDC(dc, saved);

    let x = r.left + (ratio * (width - 1) as f32).round() as i32;
    let y = (r.top + r.bottom) / 2;
    let radius = Sheet::pixels(3, dpi).max(2);
    let ring = if palette.high_contrast {
        palette.text
    } else {
        COLORREF(0x272727)
    };
    let center = if palette.high_contrast {
        palette.edit
    } else {
        COLORREF(0xffffff)
    };
    for (size, ink) in [
        (radius, ring),
        ((radius - Sheet::pixels(1, dpi)).max(1), center),
    ] {
        native_bubbles::rounded(
            dc,
            bounds(x - size, y - size, x + size + 1, y + size + 1),
            size,
            Some(ink),
            None,
        );
    }
}

fn arrow_value(current: f32, model: Model, increase: bool) -> f32 {
    let step = unsafe {
        if GetKeyState(VK_SHIFT.0 as i32) < 0 {
            10.
        } else if model != Model::Rgb && GetKeyState(VK_CONTROL.0 as i32) < 0 {
            0.1
        } else {
            1.
        }
    };
    current + if increase { step } else { -step }
}

unsafe extern "system" fn slider_proc(
    hwnd: HWND,
    msg: u32,
    w: WPARAM,
    l: LPARAM,
    _: usize,
    _: usize,
) -> LRESULT {
    if msg == SYNC_POSITION {
        return DefSubclassProc(hwnd, TBM_SETPOS, WPARAM(0), l);
    }
    let Some((model, index)) = slider(GetDlgCtrlID(hwnd)) else {
        return DefSubclassProc(hwnd, msg, w, l);
    };
    let Ok(dlg) = GetParent(hwnd) else {
        return DefSubclassProc(hwnd, msg, w, l);
    };
    let Some(draft) = (GetWindowLongPtrW(dlg, GWLP_USERDATA) as *const Draft).as_ref() else {
        return DefSubclassProc(hwnd, msg, w, l);
    };
    match msg {
        WM_GETDLGCODE => {
            return LRESULT(DefSubclassProc(hwnd, msg, w, l).0 | DLGC_WANTARROWS as isize)
        }
        TBM_SETPOS | TBM_SETPOSNOTIFY => {
            // A range-value client can set the same draft through the native control.
            set_value(dlg, draft, model, index, l.0 as f32);
            return LRESULT(0);
        }
        WM_LBUTTONDOWN => {
            let mut area = RECT::default();
            let _ = GetClientRect(hwnd, &mut area);
            let x = l.0 as i16 as i32;
            let y = (l.0 >> 16) as i16 as i32;
            if hit(area, draft.dpi.get(), x, y) {
                let _ = SetFocus(Some(hwnd));
                SetCapture(hwnd);
                drag(dlg, draft, area, model, index, x);
                return LRESULT(0);
            }
        }
        WM_KEYDOWN => {
            let value = match w.0 as u16 {
                key if key == VK_HOME.0 => 0.,
                key if key == VK_END.0 => model.bounds()[index] as f32,
                key if [VK_LEFT.0, VK_DOWN.0, VK_RIGHT.0, VK_UP.0].contains(&key) => arrow_value(
                    model.channels(draft.color.get())[index],
                    model,
                    key == VK_RIGHT.0 || key == VK_UP.0,
                ),
                _ => return DefSubclassProc(hwnd, msg, w, l),
            };
            set_value(dlg, draft, model, index, value);
            return LRESULT(0);
        }
        _ => {}
    }
    DefSubclassProc(hwnd, msg, w, l)
}

pub(super) unsafe extern "system" fn keys(
    hwnd: HWND,
    msg: u32,
    w: WPARAM,
    l: LPARAM,
    _: usize,
    _: usize,
) -> LRESULT {
    if msg == WM_KEYDOWN && matches!(w.0, 0x26 | 0x28) {
        if let (Ok(dlg), Some((model, index))) =
            (GetParent(hwnd), field_channel(GetDlgCtrlID(hwnd)))
        {
            if let Some(draft) = (GetWindowLongPtrW(dlg, GWLP_USERDATA) as *const Draft).as_ref() {
                let updated = arrow_value(
                    model.channels(draft.color.get())[index],
                    model,
                    w.0 == VK_UP.0 as usize,
                );
                set_value(dlg, draft, model, index, updated);
                return LRESULT(0);
            }
        }
    }
    DefSubclassProc(hwnd, msg, w, l)
}
