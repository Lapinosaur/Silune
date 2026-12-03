//! Windows selection colors and a pixel-coverage renderer for small GDI dialog checkboxes.
use crate::*;
use components::ControlState;

pub(crate) struct Colors {
    pub fill: u32,
    pub edge: u32,
    pub mark: u32,
    pub focus: u32,
}

use native_bubbles::blend;

pub(crate) unsafe fn colors(on: bool, state: ControlState) -> Colors {
    let p = native_bubbles::palette();
    let rgb = native_bubbles::rgb;
    let (accent, on_accent) = p.accent();
    let (accent, on_accent) = (rgb(accent), rgb(on_accent));
    if state.disabled {
        let ink = if p.high_contrast {
            rgb(COLORREF(GetSysColor(COLOR_GRAYTEXT)))
        } else {
            rgb(p.secondary)
        };
        return Colors {
            fill: rgb(p.background),
            edge: ink,
            mark: ink,
            focus: ink,
        };
    }
    let base = if on { accent } else { rgb(p.edit) };
    let ink = if on { on_accent } else { rgb(p.text) };
    let amount = if state.pressed {
        0.24
    } else if state.hot {
        0.12
    } else {
        0.
    };
    let fill = if p.high_contrast {
        base
    } else {
        blend(base, ink, amount)
    };
    let edge = if state.hot || state.pressed {
        ink
    } else if on {
        accent
    } else {
        rgb(p.border)
    };
    Colors {
        fill,
        edge,
        mark: ink,
        focus: accent,
    }
}

// Signed distance to a rounded square, in device-independent pixels.
fn rounded(x: f32, y: f32, half: f32, radius: f32) -> f32 {
    let dx = x.abs() - (half - radius);
    let dy = y.abs() - (half - radius);
    dx.max(0.).hypot(dy.max(0.)) + dx.max(dy).min(0.) - radius
}

fn segment(x: f32, y: f32, from: (f32, f32), to: (f32, f32)) -> f32 {
    let dx = to.0 - from.0;
    let dy = to.1 - from.1;
    let t = (((x - from.0) * dx + (y - from.1) * dy) / (dx * dx + dy * dy)).clamp(0., 1.);
    (x - from.0 - t * dx).hypot(y - from.1 - t * dy)
}

pub(crate) unsafe fn glyph(
    dc: HDC,
    left: i32,
    top: i32,
    size: i32,
    value: isize,
    state: ControlState,
    background: u32,
) {
    let c = colors(value != 0, state);
    let scale = size as f32 / 22.;
    let half = if state.pressed && !state.disabled {
        7.8
    } else {
        8.5
    };
    let coverage = |distance: f32| (0.5 - distance * scale).clamp(0., 1.);
    let mut pixels = Vec::with_capacity((size * size) as usize);
    for row in 0..size {
        let y = (row as f32 + 0.5) / scale - 11.;
        for column in 0..size {
            let x = (column as f32 + 0.5) / scale - 11.;
            let edge = rounded(x, y, half, 4.5);
            let mut pixel = background;
            if state.focused && !state.disabled {
                let ring = rounded(x, y, 10.4, 6.);
                pixel = blend(pixel, c.focus, coverage(ring) - coverage(ring + 1.2));
            }
            pixel = blend(pixel, c.edge, coverage(edge));
            pixel = blend(pixel, c.fill, coverage(edge + 1.4));
            let distance = match value {
                1 => segment(x, y, (-4.2, 0.1), (-1.2, 3.1)).min(segment(
                    x,
                    y,
                    (-1.2, 3.1),
                    (4.7, -3.2),
                )),
                2 => segment(x, y, (-3.7, 0.), (3.7, 0.)),
                _ => f32::INFINITY,
            };
            pixels.push(blend(pixel, c.mark, coverage(distance - 1.05)));
        }
    }
    let bitmap = BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER {
            biSize: size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: size,
            biHeight: -size,
            biPlanes: 1,
            biBitCount: 32,
            biCompression: BI_RGB.0,
            ..Default::default()
        },
        ..Default::default()
    };
    SetDIBitsToDevice(
        dc,
        left,
        top,
        size as u32,
        size as u32,
        0,
        0,
        0,
        size as u32,
        pixels.as_ptr().cast(),
        &bitmap,
        DIB_RGB_COLORS,
    );
}

pub(crate) unsafe fn paint(hwnd: HWND, dc: HDC, state: ControlState) {
    let p = native_bubbles::palette();
    let mut area = RECT::default();
    let _ = GetClientRect(hwnd, &mut area);
    let scale = GetDpiForWindow(hwnd).max(96) as f32 / 96.;
    let size = ((22. * scale).round() as i32)
        .min(area.bottom)
        .min(area.right);
    if size <= 0 {
        return;
    }
    let saved = SaveDC(dc);
    let brush = HBRUSH(GetStockObject(DC_BRUSH).0);
    SetDCBrushColor(dc, p.background);
    FillRect(dc, &area, brush);
    let value = SendMessageW(hwnd, BM_GETCHECK, None, None).0;
    glyph(
        dc,
        0,
        (area.bottom - size) / 2,
        size,
        value,
        state,
        native_bubbles::rgb(p.background),
    );
    let font = SendMessageW(hwnd, WM_GETFONT, None, None);
    if font.0 != 0 {
        SelectObject(dc, HGDIOBJ(font.0 as _));
    }
    SetTextColor(dc, if state.disabled { p.secondary } else { p.text });
    SetBkMode(dc, TRANSPARENT);
    let mut label = vec![0; GetWindowTextLengthW(hwnd) as usize + 1];
    let n = GetWindowTextW(hwnd, &mut label) as usize;
    area.left = size + (4. * scale).round() as i32;
    DrawTextW(
        dc,
        &mut label[..n],
        &mut area,
        DT_SINGLELINE | DT_VCENTER | DT_END_ELLIPSIS,
    );
    let _ = RestoreDC(dc, saved);
}
