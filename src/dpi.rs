//! Per-monitor DPI updates for native text controls.
use crate::*;

pub(crate) unsafe fn control_font(size: f32, scale: f32) -> Result<HFONT> {
    control_font_family(w!("Segoe UI"), size, scale)
}

pub(crate) unsafe fn control_font_family(family: PCWSTR, size: f32, scale: f32) -> Result<HFONT> {
    let font = CreateFontW(
        -(size * scale).round() as i32,
        0,
        0,
        0,
        400,
        0,
        0,
        0,
        DEFAULT_CHARSET,
        OUT_DEFAULT_PRECIS,
        CLIP_DEFAULT_PRECIS,
        CLEARTYPE_QUALITY,
        0,
        family,
    );
    if font.is_invalid() {
        Err(Error::new(E_FAIL, "Could not create the interface font."))
    } else {
        Ok(font)
    }
}

pub(crate) unsafe fn assign_font(hwnd: HWND, font: HFONT) {
    SendMessageW(
        hwnd,
        WM_SETFONT,
        Some(WPARAM(font.0 as usize)),
        Some(LPARAM(1)),
    );
}

impl App {
    pub(crate) unsafe fn update_control_scale(&mut self, dpi: u32) {
        if dpi == 0 {
            return;
        }
        let scale = dpi as f32 / 96.;
        if scale != self.scale {
            if let Ok(next) = control_font(15., scale) {
                assign_font(self.edit, next);
                if let Some(find) = &self.find {
                    find.set_font(next);
                }
                let previous = std::mem::replace(&mut self.font, next);
                let _ = DeleteObject(previous.into());
            }
            self.scale = scale;
        }
    }

    pub(crate) unsafe fn apply_dpi(&mut self, dpi: u32, suggested: &RECT) {
        self.update_control_scale(dpi);
        let _ = SetWindowPos(
            self.hwnd,
            None,
            suggested.left,
            suggested.top,
            suggested.right - suggested.left,
            suggested.bottom - suggested.top,
            SWP_NOZORDER | SWP_NOACTIVATE,
        );
        self.resize_surface();
    }
}

impl App {
    // Exercise the monitor-change handler with native controls. Win32 and GDI
    // must report the expected bounds and font on every transition.
    pub(crate) unsafe fn verify_control_scales(
        &mut self,
        controls: &[(HWND, f32, f32)],
    ) -> Result<()> {
        let original_dpi = (self.scale * 96.).round() as u32;
        let mut original = RECT::default();
        GetWindowRect(self.hwnd, &mut original)?;
        let result = (|| -> Result<()> {
            for dpi in [120, 144, 192, 96] {
                let scale = dpi as f32 / 96.;
                let mut suggested = original;
                suggested.right = original.left
                    + ((original.right - original.left) as f32 * dpi as f32 / original_dpi as f32)
                        .round() as i32;
                suggested.bottom = original.top
                    + ((original.bottom - original.top) as f32 * dpi as f32 / original_dpi as f32)
                        .round() as i32;
                self.apply_dpi(dpi, &suggested);
                for &(hwnd, font_size, height) in controls {
                    let mut rect = RECT::default();
                    GetWindowRect(hwnd, &mut rect)?;
                    let font = SendMessageW(hwnd, WM_GETFONT, None, None);
                    let mut description = LOGFONTW::default();
                    let bytes = GetObjectW(
                        HGDIOBJ(font.0 as _),
                        size_of::<LOGFONTW>() as i32,
                        Some((&mut description as *mut LOGFONTW).cast()),
                    );
                    let expected_font = -(font_size * scale).round() as i32;
                    let expected_height = (height * scale).round() as i32;
                    let actual_height = rect.bottom - rect.top;
                    if bytes == 0
                        || description.lfHeight != expected_font
                        || actual_height != expected_height
                    {
                        let message = format!(
                            "Native control at {dpi} DPI has font {} and height {actual_height}, expected {expected_font} and {expected_height}.",
                            description.lfHeight
                        );
                        return Err(Error::new(E_FAIL, message));
                    }
                }
            }
            Ok(())
        })();
        self.apply_dpi(original_dpi, &original);
        result
    }
}
