use super::*;

const DIAL: i32 = 702;
struct Direction {
    gradient: home::Background,
    angle: Cell<f32>,
    start_handle: Cell<bool>,
}

pub(crate) unsafe fn choose(owner: HWND, gradient: home::Background) -> Result<Option<f32>> {
    let draft = Direction {
        gradient,
        angle: Cell::new(gradient.angle),
        start_handle: Cell::new(false),
    };
    let result = native_dialog::show(
        owner,
        true,
        148,
        144,
        Some(dialog),
        LPARAM((&raw const draft) as isize),
    )?;
    Ok((result == IDOK.0 as isize).then(|| draft.angle.get()))
}

unsafe extern "system" fn dialog(hwnd: HWND, msg: u32, w: WPARAM, l: LPARAM) -> isize {
    match msg {
        WM_INITDIALOG => {
            let _ = SetWindowTextW(hwnd, w!("Gradient direction"));
            native_bubbles::attach(hwnd, native_bubbles::Role::Panel);
            let setup = (|| -> Result<()> {
                let dial = child(
                    hwnd,
                    w!("STATIC"),
                    "Gradient direction",
                    DIAL,
                    WS_TABSTOP.0 | 0x100,
                    bounds(6, 4, 142, 112),
                )?;
                SetWindowSubclass(dial, Some(control), 1, l.0 as usize).ok()?;
                child(
                    hwnd,
                    w!("BUTTON"),
                    "Cancel",
                    IDCANCEL.0,
                    WS_TABSTOP.0,
                    bounds(20, 117, 78, 136),
                )?;
                child(
                    hwnd,
                    w!("BUTTON"),
                    "Apply",
                    IDOK.0,
                    WS_TABSTOP.0 | BS_DEFPUSHBUTTON as u32,
                    bounds(82, 117, 140, 136),
                )?;
                let _ = SetFocus(Some(dial));
                Ok(())
            })();
            if setup.is_err() {
                let _ = EndDialog(hwnd, -1);
            }
            0
        }
        WM_COMMAND if [IDOK.0, IDCANCEL.0].contains(&((w.0 & 65535) as i32)) => {
            let _ = EndDialog(hwnd, (w.0 & 65535) as isize);
            1
        }
        WM_CLOSE => {
            let _ = EndDialog(hwnd, IDCANCEL.0 as isize);
            1
        }
        _ => 0,
    }
}

unsafe extern "system" fn control(
    hwnd: HWND,
    msg: u32,
    w: WPARAM,
    l: LPARAM,
    _: usize,
    data: usize,
) -> LRESULT {
    let draft = &*(data as *const Direction);
    let mut area = RECT::default();
    let _ = GetClientRect(hwnd, &mut area);
    let (cx, cy) = (area.right as f32 / 2., area.bottom as f32 / 2.);
    let radius = cx.min(cy) * 0.79;
    let angle = draft.angle.get();
    let (dx, cos) = angle.to_radians().sin_cos();
    let dy = -cos;
    match msg {
        WM_GETDLGCODE => LRESULT(DLGC_WANTARROWS as isize),
        WM_KEYDOWN if (0x25..=0x28).contains(&w.0) => {
            let delta = if matches!(w.0, 0x25 | 0x28) { -1. } else { 1. };
            draft.angle.set((angle + delta).rem_euclid(360.));
            let _ = InvalidateRect(Some(hwnd), None, false);
            LRESULT(0)
        }
        WM_LBUTTONDOWN | WM_MOUSEMOVE | WM_LBUTTONUP
            if msg == WM_LBUTTONDOWN || GetCapture() == hwnd =>
        {
            let x = l.0 as i16 as f32 - cx;
            let y = (l.0 >> 16) as i16 as f32 - cy;
            if msg == WM_LBUTTONDOWN {
                let _ = SetFocus(Some(hwnd));
                SetCapture(hwnd);
                draft
                    .start_handle
                    .set((x + dx * radius).hypot(y + dy * radius) < radius * 0.24);
            }
            if x.hypot(y) > 1. {
                let offset = if draft.start_handle.get() { 180. } else { 0. };
                draft
                    .angle
                    .set((x.atan2(-y).to_degrees() + offset).round().rem_euclid(360.));
            }
            if msg == WM_LBUTTONUP {
                let _ = ReleaseCapture();
            }
            let _ = InvalidateRect(Some(hwnd), None, false);
            LRESULT(0)
        }
        WM_PAINT | WM_PRINTCLIENT => {
            let mut ps = PAINTSTRUCT::default();
            let dc = if msg == WM_PAINT {
                BeginPaint(hwnd, &mut ps)
            } else {
                HDC(w.0 as _)
            };
            let p = native_bubbles::palette();
            let ground = native_bubbles::rgb(p.background);
            let rim = native_bubbles::rgb(if GetFocus() == hwnd {
                p.accent().0
            } else {
                p.hover
            });
            let g = draft.gradient;
            let bits = samples(
                area.right.max(1) as usize,
                area.bottom.max(1) as usize,
                |u, v| {
                    let (x, y) = ((2. * u - 1.) * cx, (2. * v - 1.) * cy);
                    let distance = x.hypot(y);
                    let colour = blend(
                        g.start,
                        g.end,
                        (0.5 + (x * dx + y * dy) / (2. * radius)).clamp(0., 1.),
                    );
                    let mut pixel = blend(ground, colour, (radius - distance + 0.5).clamp(0., 1.));
                    for (side, fill) in [(-1., g.start), (1., g.end)] {
                        let d = (x - side * dx * radius).hypot(y - side * dy * radius);
                        let handle = (radius * 0.095).max(4.);
                        pixel = blend(pixel, rim, (handle + 0.5 - d).clamp(0., 1.));
                        pixel = blend(pixel, fill, (handle - 1.5 - d).clamp(0., 1.));
                    }
                    pixel
                },
            );
            ramp(
                dc,
                area,
                area.right.max(1) as usize,
                area.bottom.max(1) as usize,
                &bits,
            );
            let mut label: Vec<u16> = format!("{angle:.0}°").encode_utf16().collect();
            let badge = bounds(
                cx as i32 - 23,
                cy as i32 - 11,
                cx as i32 + 23,
                cy as i32 + 11,
            );
            native_bubbles::rounded(dc, badge, 8, Some(p.background), None);
            SetBkMode(dc, TRANSPARENT);
            SetTextColor(dc, p.text);
            let mut text = badge;
            DrawTextW(
                dc,
                &mut label,
                &mut text,
                DT_CENTER | DT_VCENTER | DT_SINGLELINE,
            );
            if msg == WM_PAINT {
                let _ = EndPaint(hwnd, &ps);
            }
            LRESULT(0)
        }
        _ => DefSubclassProc(hwnd, msg, w, l),
    }
}
