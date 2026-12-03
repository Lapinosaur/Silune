//! Antialiased rounded surfaces for owner-drawn GDI controls. Only the corner tiles
//! depend on the curve, so resizing a button or menu never allocates a full bitmap.
use super::*;

pub(crate) struct Bitmap(pub(crate) HBITMAP);

impl Bitmap {
    pub(crate) unsafe fn from_pixels(
        w: i32,
        h: i32,
        paint: impl FnOnce(&mut [u32]),
    ) -> Result<Self> {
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
        let mut pixels = std::ptr::null_mut();
        let handle = CreateDIBSection(None, &info, DIB_RGB_COLORS, &mut pixels, None, 0)?;
        let output = std::slice::from_raw_parts_mut(pixels.cast::<u32>(), (w * h) as usize);
        paint(output);
        Ok(Self(handle))
    }
}
/// Draw menu artwork at its intrinsic DPI-scaled size. Provider icons are square;
/// setting previews may supply wider bitmaps.
pub(crate) unsafe fn paint_menu_art(dc: HDC, bitmap: HBITMAP, x: i32, center_y: i32) -> i32 {
    let mut info = BITMAP::default();
    if GetObjectW(
        bitmap.into(),
        size_of::<BITMAP>() as i32,
        Some((&raw mut info).cast()),
    ) == 0
    {
        return 0;
    }
    let source = CreateCompatibleDC(Some(dc));
    if source.is_invalid() {
        return 0;
    }
    let old = SelectObject(source, bitmap.into());
    let (w, h) = (info.bmWidth, info.bmHeight.abs());
    let _ = AlphaBlend(
        dc,
        x,
        center_y - h / 2,
        w,
        h,
        source,
        0,
        0,
        w,
        h,
        BLENDFUNCTION {
            BlendOp: AC_SRC_OVER as u8,
            SourceConstantAlpha: 255,
            AlphaFormat: AC_SRC_ALPHA as u8,
            ..Default::default()
        },
    );
    SelectObject(source, old);
    let _ = DeleteDC(source);
    w
}

impl Drop for Bitmap {
    fn drop(&mut self) {
        unsafe {
            let _ = DeleteObject(self.0.into());
        }
    }
}

#[derive(Clone, Copy, PartialEq)]
struct Tile {
    radius: i32,
    fill: Option<COLORREF>,
    stroke: Option<COLORREF>,
}

impl Tile {
    unsafe fn bitmap(self) -> Result<Bitmap> {
        let side = self.radius * 2;
        let color = rgb(self.fill.unwrap_or_default());
        let edge = rgb(self.stroke.unwrap_or_default());
        Bitmap::from_pixels(side, side, |pixels| {
            for (i, pixel) in pixels.iter_mut().enumerate() {
                let x = (i as i32 % side - self.radius) as f32 + 0.5;
                let y = (i as i32 / side - self.radius) as f32 + 0.5;
                let depth = self.radius as f32 + 0.5 - x.hypot(y);
                let outer = depth.clamp(0., 1.);
                let inner = if self.stroke.is_some() {
                    (depth - 1.).clamp(0., 1.)
                } else {
                    outer
                };
                let ink = outer - inner;
                let fill = if self.fill.is_some() { inner } else { 0. };
                let channel = |shift: u32| {
                    ((((color >> shift) & 255) as f32 * fill + ((edge >> shift) & 255) as f32 * ink)
                        .round() as u32)
                        << shift
                };
                *pixel = (((ink + fill) * 255.).round() as u32) << 24
                    | channel(16)
                    | channel(8)
                    | channel(0);
            }
        })
    }
}

thread_local! {
    static TILES: RefCell<Vec<(Tile, Bitmap)>> = const { RefCell::new(Vec::new()) };
}

/// Coordinates and radius are device pixels. A stroke occupies one physical pixel
/// inside the bounds. Omitted fill leaves existing content intact.
pub(crate) unsafe fn rounded(
    dc: HDC,
    r: RECT,
    radius: i32,
    fill: Option<COLORREF>,
    stroke: Option<COLORREF>,
) {
    let radius = radius
        .min((r.right - r.left) / 2)
        .min((r.bottom - r.top) / 2);
    if radius <= 0 {
        return;
    }
    let rect = |color, left, top, right, bottom| {
        SetDCBrushColor(dc, color);
        FillRect(
            dc,
            &RECT {
                left,
                top,
                right,
                bottom,
            },
            HBRUSH(GetStockObject(DC_BRUSH).0),
        );
    };
    if let Some(c) = fill {
        rect(c, r.left + radius, r.top, r.right - radius, r.bottom);
        rect(
            c,
            r.left,
            r.top + radius,
            r.left + radius,
            r.bottom - radius,
        );
        rect(
            c,
            r.right - radius,
            r.top + radius,
            r.right,
            r.bottom - radius,
        );
    }
    if let Some(c) = stroke {
        rect(c, r.left + radius, r.top, r.right - radius, r.top + 1);
        rect(c, r.left + radius, r.bottom - 1, r.right - radius, r.bottom);
        rect(c, r.left, r.top + radius, r.left + 1, r.bottom - radius);
        rect(c, r.right - 1, r.top + radius, r.right, r.bottom - radius);
    }
    let tile = Tile {
        radius,
        fill,
        stroke,
    };
    let ok = TILES.with_borrow_mut(|cache| {
        let index = if let Some(index) = cache.iter().position(|(key, _)| *key == tile) {
            index
        } else {
            let Ok(bitmap) = tile.bitmap() else {
                return false;
            };
            if cache.len() >= 32 {
                cache.remove(0);
            }
            cache.push((tile, bitmap));
            cache.len() - 1
        };
        let source = CreateCompatibleDC(Some(dc));
        if source.is_invalid() {
            return false;
        }
        let (_, bitmap) = &cache[index];
        let old = SelectObject(source, bitmap.0.into());
        let blend = BLENDFUNCTION {
            BlendOp: AC_SRC_OVER as u8,
            SourceConstantAlpha: 255,
            AlphaFormat: AC_SRC_ALPHA as u8,
            ..Default::default()
        };
        let mut drawn = true;
        for (y, sy) in [(r.top, 0), (r.bottom - radius, radius)] {
            for (x, sx) in [(r.left, 0), (r.right - radius, radius)] {
                drawn &= AlphaBlend(
                    dc, x, y, radius, radius, source, sx, sy, radius, radius, blend,
                )
                .as_bool();
            }
        }
        SelectObject(source, old);
        let _ = DeleteDC(source);
        drawn
    });
    if !ok {
        let saved = SaveDC(dc);
        SelectObject(
            dc,
            GetStockObject(if fill.is_some() { DC_BRUSH } else { NULL_BRUSH }),
        );
        SelectObject(
            dc,
            GetStockObject(if stroke.is_some() { DC_PEN } else { NULL_PEN }),
        );
        if let Some(color) = fill {
            SetDCBrushColor(dc, color);
        }
        if let Some(color) = stroke {
            SetDCPenColor(dc, color);
        }
        let _ = RoundRect(dc, r.left, r.top, r.right, r.bottom, radius * 2, radius * 2);
        let _ = RestoreDC(dc, saved);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn blends_curves_without_filling_transparent_pixels_at_windows_scales() {
        unsafe {
            for radius in [8, 10, 12, 16] {
                let side = 4 * radius;
                let bitmap =
                    Bitmap::from_pixels(side, side, |pixels| pixels.fill(0xff000000)).unwrap();
                let dc = CreateCompatibleDC(None);
                let old = SelectObject(dc, bitmap.0.into());
                let bounds = RECT {
                    left: 1,
                    top: 1,
                    right: side - 1,
                    bottom: side - 1,
                };
                let center = side / 2;
                let white = COLORREF(0xffffff);
                rounded(dc, bounds, radius, None, Some(white));
                assert_eq!(
                    GetPixel(dc, center, center).0,
                    0,
                    "outline must preserve original contents"
                );
                assert_eq!(GetPixel(dc, center, 1), white);
                rounded(dc, bounds, radius, Some(white), None);
                assert_eq!(GetPixel(dc, center, center), white);
                assert_eq!(GetPixel(dc, 1, 1).0, 0);
                assert_eq!(GetPixel(dc, side - 2, side - 2).0, 0);
                let mut blended = 0;
                for y in 1..=radius {
                    for x in 1..=radius {
                        let pixel = GetPixel(dc, x, y);
                        assert_eq!(pixel, GetPixel(dc, side - 1 - x, y));
                        assert_eq!(pixel, GetPixel(dc, x, side - 1 - y));
                        if pixel.0 > 0 && pixel != white {
                            blended += 1;
                        }
                    }
                }
                assert!(blended >= radius as usize / 2);
                SelectObject(dc, old);
                let _ = DeleteDC(dc);
            }
        }
    }
}
