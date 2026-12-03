//! The player has one edge-to-edge client. Content and sizing use the decoded video's display ratio.
use super::*;

const MEDIA_SIZE: u32 = WM_APP + 0x321;

pub(super) fn media_ratio(json: &str) -> Option<f64> {
    let [width, height]: [u16; 2] = serde_json::from_str(json).ok()?;
    (width > 0 && height > 0).then(|| f64::from(width) / f64::from(height))
}

pub(super) fn fit(preferred_width: i32, ratio: f64, area: RECT) -> (i32, i32) {
    let max_h = (area.bottom - area.top).max(1);
    let max_w = (area.right - area.left).max(1);
    let width = preferred_width
        .min(max_w)
        .min((max_h as f64 * ratio).round() as i32)
        .max(1);
    (
        width,
        ((width as f64 / ratio).round() as i32).clamp(1, max_h),
    )
}

pub(super) unsafe fn style(hwnd: HWND) {
    let corners = DWMWCP_ROUND;
    let _ = DwmSetWindowAttribute(
        hwnd,
        DWMWA_WINDOW_CORNER_PREFERENCE,
        (&raw const corners).cast(),
        size_of_val(&corners) as u32,
    );
    // DWM_COLOR_NONE lets the compositor antialias the silhouette without a second outline.
    let border = COLORREF(0xfffffffe);
    let _ = DwmSetWindowAttribute(
        hwnd,
        DWMWA_BORDER_COLOR,
        (&raw const border).cast(),
        size_of_val(&border) as u32,
    );
}

pub(super) unsafe fn receive(hwnd: HWND, value: &str) -> bool {
    let Some(input) = value.strip_prefix("aeris-size-") else {
        return false;
    };
    if let Some(direction) = input.strip_prefix("edge-") {
        if let Some(hit) = direction
            .parse::<usize>()
            .ok()
            .and_then(|index| index.checked_sub(1))
            .and_then(|i| {
                [
                    HTLEFT,
                    HTRIGHT,
                    HTTOP,
                    HTTOPLEFT,
                    HTTOPRIGHT,
                    HTBOTTOM,
                    HTBOTTOMLEFT,
                    HTBOTTOMRIGHT,
                ]
                .get(i)
                .copied()
            })
        {
            let mut point = POINT::default();
            if GetCursorPos(&mut point).is_ok() && GetKeyState(VK_LBUTTON.0 as i32) < 0 {
                let _ = ReleaseCapture();
                let coords = (point.x as u16 as u32) | ((point.y as u16 as u32) << 16);
                let _ = PostMessageW(
                    Some(hwnd),
                    WM_NCLBUTTONDOWN,
                    WPARAM(hit as usize),
                    LPARAM(coords as isize),
                );
            }
        }
    } else if let Some((w, h)) = input.split_once('x') {
        if let (Ok(w), Ok(h)) = (w.parse::<u16>(), h.parse::<u16>()) {
            if w > 0 && h > 0 {
                let _ = PostMessageW(
                    Some(hwnd),
                    MEDIA_SIZE,
                    WPARAM(w as usize),
                    LPARAM(h as isize),
                );
            }
        }
    }
    true
}

fn snap_size(mut area: RECT, edge: u32, ratio: f64, tolerance: i32) -> Option<RECT> {
    if !(1..=8).contains(&edge) || ratio <= 0. {
        return None;
    }
    let width = area.right - area.left;
    let height = area.bottom - area.top;
    let dx = (height as f64 * ratio).round() as i32 - width;
    let dy = (width as f64 / ratio).round() as i32 - height;
    let resize_width =
        matches!(edge, 1 | 2) || (matches!(edge, 4 | 5 | 7 | 8) && dx.abs() < dy.abs());
    if resize_width {
        if dx.abs() > tolerance {
            return None;
        }
        if matches!(edge, 1 | 4 | 7) {
            area.left -= dx;
        } else {
            area.right += dx;
        }
    } else {
        if dy.abs() > tolerance {
            return None;
        }
        if matches!(edge, 3..=5) {
            area.top -= dy;
        } else {
            area.bottom += dy;
        }
    }
    Some(area)
}

pub(super) unsafe fn handle(
    state: &WindowState,
    hwnd: HWND,
    msg: u32,
    w: WPARAM,
    l: LPARAM,
) -> Option<LRESULT> {
    match msg {
        MEDIA_SIZE
            if w.0 > 0 && w.0 <= u16::MAX as usize && l.0 > 0 && l.0 <= u16::MAX as isize =>
        {
            let ratio = w.0 as f64 / l.0 as f64;
            let previous = state.ratio.replace(ratio);
            let mut r = RECT::default();
            if let (Ok(()), Ok(work)) = (GetWindowRect(hwnd, &mut r), work_area(hwnd)) {
                let width = r.right - r.left;
                let height = r.bottom - r.top;
                // Keep an intentionally freeform size when adaptive playback changes resolution.
                if previous == 0. || (width as f64 / previous - height as f64).abs() <= 2. {
                    let (w, h) = fit(width, ratio, work);
                    let x = (r.right - w).clamp(work.left, work.right - w);
                    let y = (r.bottom - h).clamp(work.top, work.bottom - h);
                    if (x, y, w, h) != (r.left, r.top, width, height) {
                        let _ = SetWindowPos(hwnd, None, x, y, w, h, SWP_NOZORDER | SWP_NOACTIVATE);
                    }
                }
            }
            Some(LRESULT(0))
        }
        WM_SIZING if l.0 != 0 => {
            let r = &mut *(l.0 as *mut RECT);
            let tolerance = (10. * GetDpiForWindow(hwnd) as f64 / 96.).round() as i32;
            if let Some(next) = snap_size(*r, w.0 as u32, state.ratio.get(), tolerance) {
                *r = next;
                return Some(LRESULT(1));
            }
            None
        }
        _ => None,
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn snaps_only_near_the_media_ratio_and_anchors_the_opposite_edge() {
        for edge in 1..=8 {
            let area = RECT {
                left: -100,
                top: -30,
                right: 384,
                bottom: 240,
            };
            let r = snap_size(area, edge, 16. / 9., 10).unwrap();
            assert!(
                ((r.right - r.left) as f64 * 9. / 16. - (r.bottom - r.top) as f64).abs() <= 0.51
            );
            if matches!(edge, 1 | 4 | 7) {
                assert_eq!(r.right, area.right);
            }
            if matches!(edge, 3..=5) {
                assert_eq!(r.bottom, area.bottom);
            }
        }
        let square = RECT {
            left: 0,
            top: 0,
            right: 400,
            bottom: 400,
        };
        assert!(snap_size(square, 8, 16. / 9., 10).is_none());
        assert!(snap_size(square, 8, 0., 10).is_none());
    }
}
