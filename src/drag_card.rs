use crate::*;

pub(super) struct Card {
    window: HWND,
    label: Label,
    surface: RefCell<Option<Surface>>,
    landing: Option<(Instant, POINT, POINT)>,
    correction: (f32, f32),
    since: Instant,
}

struct Label {
    title: Vec<u16>,
    notice: Option<&'static str>,
    mark: Vec<u16>,
    icon: Option<HICON>,
    palette: native_bubbles::Palette,
}
impl Drop for Label {
    fn drop(&mut self) {
        if let Some(icon) = self.icon {
            unsafe {
                let _ = DestroyIcon(icon);
            }
        }
    }
}

impl Card {
    pub(super) unsafe fn new(
        owner: HWND,
        title: &str,
        mark: &str,
        icon: Option<HICON>,
        palette: native_bubbles::Palette,
        correction: (f32, f32),
    ) -> Result<Self> {
        let instance = HINSTANCE(GetModuleHandleW(None)?.0);
        let class = w!("SiluneDraggedTab");
        RegisterClassW(&WNDCLASSW {
            lpfnWndProc: Some(paint),
            hInstance: instance,
            lpszClassName: class,
            ..Default::default()
        });
        let label = Label {
            title: wide(title),
            notice: None,
            mark: wide(mark),
            icon,
            palette,
        };
        let window = CreateWindowExW(
            WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE | WS_EX_TRANSPARENT | WS_EX_LAYERED,
            class,
            w!(""),
            WS_POPUP,
            0,
            0,
            1,
            1,
            Some(owner),
            None,
            Some(instance),
            None,
        )?;
        Ok(Self {
            window,
            label,
            surface: RefCell::default(),
            landing: None,
            correction,
            since: Instant::now(),
        })
    }

    pub(super) unsafe fn notice(&mut self, notice: Option<&'static str>) {
        if self.label.notice != notice {
            self.label.notice = notice;
            let _ = SetWindowTextW(self.window, PCWSTR(wide(notice.unwrap_or("")).as_ptr()));
            if let Some(surface) = self.surface.get_mut().as_mut() {
                surface.draw(&self.label);
                let _ = surface.present(self.window, None, 250);
            }
        }
    }
    pub(super) unsafe fn land(&mut self, center: POINT) {
        let mut r = RECT::default();
        if GetWindowRect(self.window, &mut r).is_err() {
            return;
        }
        let max_travel = (64. * GetDpiForWindow(self.window) as f32 / 96.) as i32;
        let dx = center.x - (r.left + (r.right - r.left) / 2);
        let dy = center.y - (r.top + (r.bottom - r.top) / 2);
        let travel = ((dx as f32).hypot(dy as f32)).max(1.);
        let fraction = (max_travel as f32 / travel).min(1.);
        self.landing = Some((
            Instant::now(),
            POINT {
                x: r.left,
                y: r.top,
            },
            POINT {
                x: r.left + (dx as f32 * fraction).round() as i32,
                y: r.top + (dy as f32 * fraction).round() as i32,
            },
        ));
    }
    pub(super) fn landing_active(&self) -> bool {
        self.landing
            .is_some_and(|(t, _, _)| t.elapsed().as_millis() < 100)
    }
    pub(super) fn settling(&self) -> bool {
        self.since.elapsed().as_millis() < 95
    }

    pub(super) unsafe fn follow(&self, owner: HWND, scale: f32, mouse: (f32, f32), grip: f32) {
        if let Some((t, a, b)) = self.landing {
            let f = 1. - (1. - (t.elapsed().as_secs_f32() / 0.1).min(1.)).powi(3);
            let pos = |a: i32, b: i32| (a as f32 + (b - a) as f32 * f).round() as i32;
            let _ = SetWindowPos(
                self.window,
                None,
                pos(a.x, b.x),
                pos(a.y, b.y),
                0,
                0,
                SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE,
            );
            if let Some(surface) = self.surface.borrow().as_ref() {
                let _ = surface.present(self.window, None, (250. * (1. - f)) as u8);
            }
            return;
        }
        let left = (1. - self.since.elapsed().as_secs_f32() / 0.095)
            .clamp(0., 1.)
            .powi(3);
        let mut point = POINT {
            x: (mouse.0 * scale).round() as i32,
            y: (mouse.1 * scale).round() as i32,
        };
        if !ClientToScreen(owner, &mut point).as_bool() {
            return;
        }
        let monitor = MonitorFromPoint(point, MONITOR_DEFAULTTONEAREST);
        let (mut dx, mut dy) = (0, 0);
        let dpi = if GetDpiForMonitor(monitor, MDT_EFFECTIVE_DPI, &mut dx, &mut dy).is_ok() {
            dx as f32 / 96.
        } else {
            scale
        };
        point = card_origin(
            point,
            grip,
            dpi,
            (
                self.correction.0 * left * scale,
                self.correction.1 * left * scale,
            ),
        );
        let (w, h) = ((168. * dpi).round() as i32, (32. * dpi).round() as i32);
        let mut old = RECT::default();
        let _ = GetWindowRect(self.window, &mut old);
        if (
            old.left,
            old.top,
            old.right - old.left,
            old.bottom - old.top,
        ) == (point.x, point.y, w, h)
            && IsWindowVisible(self.window).as_bool()
        {
            return;
        }
        let mut cache = self.surface.borrow_mut();
        if cache
            .as_ref()
            .is_none_or(|s| s.size.cx != w || s.size.cy != h)
        {
            let Ok(surface) = Surface::new(w, h, dpi) else {
                return;
            };
            surface.draw(&self.label);
            if surface.present(self.window, Some(&point), 250).is_err() {
                return;
            }
            *cache = Some(surface);
        }
        let _ = SetWindowPos(
            self.window,
            Some(HWND_TOPMOST),
            point.x,
            point.y,
            w,
            h,
            SWP_NOACTIVATE | SWP_SHOWWINDOW,
        );
    }
}
fn card_origin(pointer: POINT, grip: f32, scale: f32, correction: (f32, f32)) -> POINT {
    POINT {
        x: pointer.x + (correction.0 - grip * scale).round() as i32,
        y: pointer.y + (correction.1 - 16. * scale).round() as i32,
    }
}

impl Drop for Card {
    fn drop(&mut self) {
        unsafe {
            let _ = DestroyWindow(self.window);
        }
    }
}

unsafe extern "system" fn paint(hwnd: HWND, msg: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    if msg == WM_NCHITTEST {
        return LRESULT(HTTRANSPARENT as isize);
    }
    DefWindowProcW(hwnd, msg, w, l)
}

// Windows moves the existing layered image during the drag. Only a label or
// DPI change rasterizes it again. Landing fades reuse the same memory DC.
struct Surface {
    size: SIZE,
    dpi: f32,
    dc: HDC,
    bitmap: HBITMAP,
    previous: HGDIOBJ,
    bits: *mut u32,
}

impl Surface {
    unsafe fn new(w: i32, h: i32, dpi: f32) -> Result<Self> {
        let info = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: w,
                biHeight: -h,
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB.0,
                ..Default::default()
            },
            ..Default::default()
        };
        let mut data = std::ptr::null_mut();
        let bitmap = CreateDIBSection(None, &info, DIB_RGB_COLORS, &mut data, None, 0)?;
        let dc = CreateCompatibleDC(None);
        if dc.is_invalid() {
            let error = Error::from_thread();
            let _ = DeleteObject(bitmap.into());
            return Err(error);
        }
        let previous = SelectObject(dc, bitmap.into());
        if previous.is_invalid() {
            let error = Error::from_thread();
            let _ = DeleteDC(dc);
            let _ = DeleteObject(bitmap.into());
            return Err(error);
        }
        Ok(Self {
            size: SIZE { cx: w, cy: h },
            dpi,
            dc,
            bitmap,
            previous,
            bits: data.cast(),
        })
    }
    unsafe fn present(&self, hwnd: HWND, position: Option<&POINT>, opacity: u8) -> Result<()> {
        let blend = BLENDFUNCTION {
            BlendOp: AC_SRC_OVER as u8,
            BlendFlags: 0,
            SourceConstantAlpha: opacity,
            AlphaFormat: AC_SRC_ALPHA as u8,
        };
        UpdateLayeredWindow(
            hwnd,
            None,
            position.map(|p| p as *const POINT),
            Some(&self.size),
            Some(self.dc),
            Some(&POINT::default()),
            COLORREF(0),
            Some(&blend),
            ULW_ALPHA,
        )
    }
    unsafe fn draw(&self, label: &Label) {
        let (w, h) = (self.size.cx, self.size.cy);
        let dpi = self.dpi;
        let dc = self.dc;
        let mut area = RECT {
            left: 0,
            top: 0,
            right: w,
            bottom: h,
        };
        let fill = CreateSolidBrush(label.palette.background);
        FillRect(dc, &area, fill);
        let _ = DeleteObject(fill.into());
        SetBkMode(dc, TRANSPARENT);
        SetTextColor(dc, label.palette.text);
        let font = dpi::control_font(13., dpi).ok();
        let prior = font.map(|f| SelectObject(dc, f.into()));
        let mut mark = label.mark[..label.mark.len() - 1].to_vec();
        let mut icon_area = RECT {
            left: (5. * dpi) as i32,
            right: (29. * dpi) as i32,
            ..area
        };
        if let Some(icon) = label.icon {
            let side = (16. * dpi).round() as i32;
            let _ = DrawIconEx(
                dc,
                (icon_area.left + icon_area.right - side) / 2,
                (area.bottom - side) / 2,
                icon,
                side,
                side,
                0,
                None,
                DI_NORMAL,
            );
        } else {
            DrawTextW(
                dc,
                &mut mark,
                &mut icon_area,
                DT_CENTER | DT_VCENTER | DT_SINGLELINE | DT_NOPREFIX,
            );
        }
        area.left = (34. * dpi) as i32;
        area.right -= (9. * dpi) as i32;
        let mut title = label
            .notice
            .map(|s| s.encode_utf16().collect())
            .unwrap_or_else(|| label.title[..label.title.len() - 1].to_vec());
        DrawTextW(
            dc,
            &mut title,
            &mut area,
            DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS | DT_NOPREFIX,
        );
        if let Some(prior) = prior {
            SelectObject(dc, prior);
        }
        if let Some(font) = font {
            let _ = DeleteObject(font.into());
        }
        let _ = GdiFlush();
        let pixels = std::slice::from_raw_parts_mut(self.bits, (w * h) as usize);
        for pixel in pixels.iter_mut() {
            *pixel |= 0xff00_0000;
        }
        let radius = (8. * dpi).min(h as f32 / 2.);
        for y in 0..radius.ceil() as i32 {
            for x in 0..radius.ceil() as i32 {
                let alpha = corner_alpha(x, y, radius);
                for (xx, yy) in [
                    (x, y),
                    (w - 1 - x, y),
                    (x, h - 1 - y),
                    (w - 1 - x, h - 1 - y),
                ] {
                    let p = &mut pixels[(yy * w + xx) as usize];
                    let channel = |shift: u32| (((*p >> shift) & 255) * alpha + 127) / 255;
                    *p = (alpha << 24) | (channel(16) << 16) | (channel(8) << 8) | channel(0);
                }
            }
        }
    }
}
fn corner_alpha(x: i32, y: i32, r: f32) -> u32 {
    let distance = (r - x as f32 - 0.5).hypot(r - y as f32 - 0.5);
    ((r + 0.5 - distance).clamp(0., 1.) * 255.).round() as u32
}
impl Drop for Surface {
    fn drop(&mut self) {
        unsafe {
            SelectObject(self.dc, self.previous);
            let _ = DeleteObject(self.bitmap.into());
            let _ = DeleteDC(self.dc);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn corners_have_transparent_and_antialiased_pixels_at_display_scales() {
        let label = Label {
            title: wide("Test tab"),
            notice: None,
            mark: wide("T"),
            icon: None,
            palette: native_bubbles::palette(),
        };
        for scale in [1., 1.25, 1.5, 2.] {
            let (w, h) = ((168. * scale) as i32, (32. * scale) as i32);
            unsafe {
                let surface = Surface::new(w, h, scale).unwrap();
                surface.draw(&label);
                let pixels = std::slice::from_raw_parts(surface.bits, (w * h) as usize);
                assert_eq!(pixels[0], 0);
                assert_eq!(pixels[(w / 2) as usize] >> 24, 255);
                let mut translucent = 0;
                for y in 0..(8. * scale) as i32 {
                    for x in 0..(8. * scale) as i32 {
                        let pixel = pixels[(y * w + x) as usize];
                        let alpha = pixel >> 24;
                        if (1..255).contains(&alpha) {
                            translucent += 1;
                        }
                        for shift in [0, 8, 16] {
                            assert!((pixel >> shift) & 255 <= alpha);
                        }
                        assert_eq!(pixel, pixels[(y * w + w - 1 - x) as usize]);
                        assert_eq!(pixel, pixels[((h - 1 - y) * w + x) as usize]);
                    }
                }
                assert!(translucent >= 4);
            }
        }
    }
    #[test]
    fn grip_tracks_the_pointer_at_the_destination_scale() {
        for (x, scale, dx, dy) in [(-40, 1.5, 60, 24), (1925, 1., 40, 16)] {
            let origin = card_origin(POINT { x, y: 250 }, 40., scale, (0., 0.));
            assert_eq!((x - origin.x, 250 - origin.y), (dx, dy));
        }
    }
}
