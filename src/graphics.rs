//! GPU-composed transparent chrome. No continuous rendering loop: pages scroll independently.
#[path = "column_fade.rs"]
mod column_fade;
#[path = "loading_ring.rs"]
mod loading_ring;
#[path = "pictograms.rs"]
mod pictograms;
pub(crate) use pictograms::Icon;
use windows::{
    core::*,
    Win32::{
        Foundation::*,
        Graphics::{
            Direct2D::{Common::*, *},
            Direct3D::*,
            Direct3D11::*,
            DirectComposition::*,
            DirectWrite::*,
            Dxgi::{Common::*, *},
        },
    },
};

pub fn rect(l: f32, t: f32, r: f32, b: f32) -> D2D_RECT_F {
    D2D_RECT_F {
        left: l,
        top: t,
        right: r,
        bottom: b,
    }
}
pub fn color(rgb: u32, a: f32) -> D2D1_COLOR_F {
    D2D1_COLOR_F {
        r: ((rgb >> 16) & 255) as f32 / 255.,
        g: ((rgb >> 8) & 255) as f32 / 255.,
        b: (rgb & 255) as f32 / 255.,
        a,
    }
}

pub(crate) fn preview_radius(r: D2D_RECT_F) -> f32 {
    (r.right - r.left).min(r.bottom - r.top).max(0.) * 0.5
}

fn lens_source(
    area: D2D_RECT_F,
    scale: f32,
    dx: f32,
    dy: f32,
    width: u32,
    height: u32,
) -> D2D_RECT_U {
    D2D_RECT_U {
        left: ((area.left + dx) * scale).floor().max(0.) as u32,
        top: ((area.top + dy) * scale).floor().max(0.) as u32,
        right: (((area.right + dx) * scale).ceil() as u32).min(width),
        bottom: (((area.bottom + dy) * scale).ceil() as u32).min(height),
    }
}
#[cfg(test)]
mod lens_tests {
    use super::*;
    #[test]
    fn translated_glass_samples_the_visible_strip_at_each_dpi() {
        let area = rect(11., 13., 109., 39.);
        for scale in [1_f32, 1.25, 1.5, 2.] {
            let right = lens_source(area, scale, 770., 0., 2400, 1600);
            assert_eq!(right.left, (781. * scale).floor() as u32);
            assert_eq!(right.right, (879. * scale).ceil() as u32);
            let compact = lens_source(area, scale, 0., -8., 2400, 1600);
            assert_eq!(compact.top, (5. * scale).floor() as u32);
            assert_eq!(compact.bottom, (31. * scale).ceil() as u32);
        }
    }
}
#[derive(Clone, Copy, PartialEq, Eq, Ord, PartialOrd)]
enum Alignment {
    Leading,
    Center,
    Trailing,
    Wrapped,
}
#[derive(Clone)]
struct Mark {
    layout: IDWriteTextLayout,
    center: windows_numerics::Vector2,
    width: f32,
}

fn snap(value: f32, scale: f32) -> f32 {
    (value * scale).round() / scale
}
fn snapped(r: D2D_RECT_F, scale: f32) -> D2D_RECT_F {
    rect(
        snap(r.left, scale),
        snap(r.top, scale),
        snap(r.right, scale),
        snap(r.bottom, scale),
    )
}

pub struct Graphics {
    pub(crate) context: ID2D1DeviceContext,
    chain: IDXGISwapChain1,
    composition: IDCompositionDevice,
    _target: IDCompositionTarget,
    visual: IDCompositionVisual,
    column_target: std::cell::RefCell<Option<IDCompositionTarget>>,
    pub(crate) drawing_column: std::cell::Cell<bool>,
    write: IDWriteFactory,
    gradients: std::cell::RefCell<std::collections::BTreeMap<Vec<u32>, ID2D1LinearGradientBrush>>,
    formats: std::cell::RefCell<std::collections::BTreeMap<(u32, Alignment), IDWriteTextFormat>>,
    address_label: std::cell::RefCell<Option<(String, f32, String)>>,
    provider_icons: std::cell::RefCell<std::collections::BTreeMap<(usize, u32), ID2D1SvgDocument>>,
    marks: std::cell::RefCell<std::collections::BTreeMap<(u32, String), Mark>>,
    scale: std::cell::Cell<f32>,
    symbols: pictograms::Symbols,
    rings: std::cell::RefCell<loading_ring::Rings>,
    brush: ID2D1SolidColorBrush,
    grain_brush: ID2D1BitmapBrush1,
    preview_masks: std::cell::RefCell<std::collections::BTreeMap<(u32, u32), ID2D1Geometry>>,
    lens_surface: std::cell::RefCell<Option<ID2D1Bitmap1>>,
    width: u32,
    height: u32,
}
impl Graphics {
    pub unsafe fn new(hwnd: HWND, width: u32, height: u32) -> Result<Self> {
        let mut device = None;
        let flags = D3D11_CREATE_DEVICE_BGRA_SUPPORT;
        if D3D11CreateDevice(
            None,
            D3D_DRIVER_TYPE_HARDWARE,
            HMODULE::default(),
            flags,
            None,
            D3D11_SDK_VERSION,
            Some(&mut device),
            None,
            None,
        )
        .is_err()
        {
            D3D11CreateDevice(
                None,
                D3D_DRIVER_TYPE_WARP,
                HMODULE::default(),
                flags,
                None,
                D3D11_SDK_VERSION,
                Some(&mut device),
                None,
                None,
            )?;
        }
        let dxgi: IDXGIDevice = device.ok_or_else(|| Error::from(E_FAIL))?.cast()?;
        let factory: ID2D1Factory1 = D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, None)?;
        let d2d = factory.CreateDevice(&dxgi)?;
        let context = d2d.CreateDeviceContext(D2D1_DEVICE_CONTEXT_OPTIONS_NONE)?;
        let adapter = dxgi.GetAdapter()?;
        let dx_factory: IDXGIFactory2 = adapter.GetParent()?;
        let description = DXGI_SWAP_CHAIN_DESC1 {
            Width: width.max(1),
            Height: height.max(1),
            Format: DXGI_FORMAT_B8G8R8A8_UNORM,
            SampleDesc: DXGI_SAMPLE_DESC {
                Count: 1,
                Quality: 0,
            },
            BufferUsage: DXGI_USAGE_RENDER_TARGET_OUTPUT,
            BufferCount: 2,
            Scaling: DXGI_SCALING_STRETCH,
            SwapEffect: DXGI_SWAP_EFFECT_FLIP_SEQUENTIAL,
            AlphaMode: DXGI_ALPHA_MODE_PREMULTIPLIED,
            ..Default::default()
        };
        let chain = dx_factory.CreateSwapChainForComposition(&dxgi, &description, None)?;
        let composition: IDCompositionDevice = DCompositionCreateDevice(&dxgi)?;
        let target = composition.CreateTargetForHwnd(hwnd, false)?;
        let visual = composition.CreateVisual()?;
        visual.SetContent(&chain)?;
        target.SetRoot(&visual)?;
        composition.Commit()?;
        let write = DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED)?;
        let brush = context.CreateSolidColorBrush(&color(0xffffff, 1.), None)?;
        // Match Search's fixed 128-pixel, two-pixels-per-point grain tile.
        let mut seed = 0x9e3779b9u32;
        let mut pixels = Vec::with_capacity(128 * 128 * 4);
        for _ in 0..128 * 128 {
            seed ^= seed << 13;
            seed ^= seed >> 17;
            seed ^= seed << 5;
            let noise = f64::from(seed) / f64::from(u32::MAX) * 2. - 1.;
            let alpha = (noise.abs() * 255.) as u8;
            let ink = if noise > 0. { alpha } else { 0 };
            pixels.extend([ink, ink, ink, alpha]);
        }
        let tile = context.CreateBitmap(
            D2D_SIZE_U {
                width: 128,
                height: 128,
            },
            Some(pixels.as_ptr().cast()),
            512,
            &D2D1_BITMAP_PROPERTIES1 {
                pixelFormat: D2D1_PIXEL_FORMAT {
                    format: DXGI_FORMAT_B8G8R8A8_UNORM,
                    alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED,
                },
                dpiX: 192.,
                dpiY: 192.,
                ..Default::default()
            },
        )?;
        let grain_brush = context.CreateBitmapBrush(
            &tile,
            Some(&D2D1_BITMAP_BRUSH_PROPERTIES1 {
                extendModeX: D2D1_EXTEND_MODE_WRAP,
                extendModeY: D2D1_EXTEND_MODE_WRAP,
                interpolationMode: D2D1_INTERPOLATION_MODE_NEAREST_NEIGHBOR,
            }),
            None,
        )?;
        let result = Self {
            context,
            chain,
            composition,
            _target: target,
            visual,
            column_target: Default::default(),
            drawing_column: Default::default(),
            write,
            gradients: Default::default(),
            formats: Default::default(),
            provider_icons: Default::default(),
            marks: Default::default(),
            address_label: Default::default(),
            scale: std::cell::Cell::new(1.),
            symbols: pictograms::Symbols::new(&factory)?,
            rings: Default::default(),
            brush,
            grain_brush,
            preview_masks: Default::default(),
            lens_surface: Default::default(),
            width: width.max(1),
            height: height.max(1),
        };
        result.bind()?;
        Ok(result)
    }
    unsafe fn bind(&self) -> Result<()> {
        let surface: IDXGISurface = self.chain.GetBuffer(0)?;
        let bitmap = self.context.CreateBitmapFromDxgiSurface(
            &surface,
            Some(&D2D1_BITMAP_PROPERTIES1 {
                pixelFormat: D2D1_PIXEL_FORMAT {
                    format: DXGI_FORMAT_B8G8R8A8_UNORM,
                    alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED,
                },
                dpiX: 96.,
                dpiY: 96.,
                bitmapOptions: D2D1_BITMAP_OPTIONS_TARGET | D2D1_BITMAP_OPTIONS_CANNOT_DRAW,
                ..Default::default()
            }),
        )?;
        self.context.SetTarget(&bitmap);
        self.context
            .SetTextAntialiasMode(D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE);
        Ok(())
    }
    pub unsafe fn fade_in(&self) -> Result<()> {
        let fade = self.composition.CreateAnimation()?;
        fade.AddCubic(0., 0., 1. / 0.12, 0., 0.)?;
        fade.End(0.12, 1.)?;
        let group = self.composition.CreateEffectGroup()?;
        group.SetOpacity(&fade)?;
        self.visual.SetEffect(&group)?;
        self.composition.Commit()
    }
    pub unsafe fn resize(&mut self, w: u32, h: u32) -> Result<()> {
        if w == 0 || h == 0 || (w == self.width && h == self.height) {
            return Ok(());
        }
        self.context.SetTarget(None);
        self.chain
            .ResizeBuffers(0, w, h, DXGI_FORMAT_UNKNOWN, DXGI_SWAP_CHAIN_FLAG(0))?;
        self.width = w;
        self.height = h;
        self.bind()
    }
    pub unsafe fn begin(&self, scale: f32, opaque: bool) {
        self.rings.borrow_mut().begin();
        self.scale.set(scale);
        self.text_surface(opaque);
        self.context.BeginDraw();
        self.context.SetDpi(96. * scale, 96. * scale);
        self.context
            .Clear(Some(&color(0x152128, if opaque { 1. } else { 0. })));
    }
    // Subpixel colour is only valid when the pixels behind the text are already opaque.
    pub unsafe fn text_surface(&self, opaque: bool) {
        self.context.SetTextAntialiasMode(if opaque {
            D2D1_TEXT_ANTIALIAS_MODE_CLEARTYPE
        } else {
            D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE
        });
    }
    pub unsafe fn end(&self) -> Result<()> {
        self.context.EndDraw(None, None)?;
        if self.drawing_column.get() {
            return Ok(());
        }
        self.chain.Present(1, DXGI_PRESENT(0)).ok()?;
        self.rings.borrow_mut().present(self)
    }
    pub unsafe fn grain(&self, area: D2D_RECT_F, intensity: u8) {
        if intensity != 0 {
            self.grain_brush
                .SetOpacity(f32::from(intensity) / 100. * 0.113);
            self.context.FillRectangle(&area, &self.grain_brush);
        }
    }
    pub unsafe fn gradient(&self, area: D2D_RECT_F, preset: crate::home::Background) -> Result<()> {
        self.wash(area, &[preset.start, preset.end], preset.angle, 1., 10.)
    }
    pub unsafe fn wash(
        &self,
        area: D2D_RECT_F,
        colours: &[u32],
        angle: f32,
        opacity: f32,
        corner: f32,
    ) -> Result<()> {
        let target: &ID2D1RenderTarget = &self.context;
        let mut brushes = self.gradients.borrow_mut();
        let brush = if let Some(b) = brushes.get(colours) {
            b
        } else {
            let stops: Vec<_> = colours
                .iter()
                .enumerate()
                .map(|(i, &rgb)| D2D1_GRADIENT_STOP {
                    position: i as f32 / (colours.len() - 1) as f32,
                    color: color(rgb, 1.),
                })
                .collect();
            let stops = target.CreateGradientStopCollection(
                &stops,
                D2D1_GAMMA_2_2,
                D2D1_EXTEND_MODE_CLAMP,
            )?;
            let brush = target.CreateLinearGradientBrush(
                &D2D1_LINEAR_GRADIENT_BRUSH_PROPERTIES::default(),
                None,
                &stops,
            )?;
            brushes.entry(colours.to_vec()).or_insert(brush)
        };
        let (dx, cos) = angle.to_radians().sin_cos();
        let dy = -cos;
        let radius =
            ((area.right - area.left) * dx.abs() + (area.bottom - area.top) * dy.abs()) / 2.;
        let cx = (area.left + area.right) / 2.;
        let cy = (area.top + area.bottom) / 2.;
        brush.SetStartPoint(windows_numerics::Vector2 {
            X: cx - dx * radius,
            Y: cy - dy * radius,
        });
        brush.SetEndPoint(windows_numerics::Vector2 {
            X: cx + dx * radius,
            Y: cy + dy * radius,
        });
        brush.SetOpacity(opacity);
        target.FillRoundedRectangle(
            &D2D1_ROUNDED_RECT {
                rect: area,
                radiusX: corner,
                radiusY: corner,
            },
            brush,
        );
        Ok(())
    }
    pub(crate) unsafe fn with_preview_clip(&self, area: D2D_RECT_F, draw: impl FnOnce()) {
        let radius = preview_radius(area);
        if radius == 0. {
            return;
        }
        let (w, h) = (area.right - area.left, area.bottom - area.top);
        let key = (w.to_bits(), h.to_bits());
        let geometry = {
            let mut masks = self.preview_masks.borrow_mut();
            if let Some(mask) = masks.get(&key) {
                mask.clone()
            } else {
                let mask = self.context.GetFactory().and_then(|factory| {
                    factory
                        .CreateRoundedRectangleGeometry(&D2D1_ROUNDED_RECT {
                            rect: rect(0., 0., w, h),
                            radiusX: radius,
                            radiusY: radius,
                        })?
                        .cast::<ID2D1Geometry>()
                });
                let Ok(mask) = mask else { return };
                if masks.len() >= 32 {
                    masks.clear();
                }
                masks.insert(key, mask.clone());
                mask
            }
        };
        let mut transform = windows_numerics::Matrix3x2::identity();
        transform.M31 = area.left;
        transform.M32 = area.top;
        let mut layer = D2D1_LAYER_PARAMETERS1 {
            contentBounds: area,
            geometricMask: std::mem::ManuallyDrop::new(Some(geometry)),
            maskAntialiasMode: D2D1_ANTIALIAS_MODE_PER_PRIMITIVE,
            maskTransform: transform,
            opacity: 1.,
            ..Default::default()
        };
        self.context.PushLayer(&layer, None);
        std::mem::ManuallyDrop::drop(&mut layer.geometricMask);
        draw();
        self.context.PopLayer();
    }

    pub unsafe fn cover(&self, bitmap: &ID2D1Bitmap1, area: D2D_RECT_F) {
        let size = bitmap.GetSize();
        let width = area.right - area.left;
        let height = area.bottom - area.top;
        let ratio = (width / size.width).max(height / size.height);
        let dx = (size.width - width / ratio) / 2.;
        let dy = (size.height - height / ratio) / 2.;
        self.context.DrawBitmap(
            bitmap,
            Some(&area),
            1.,
            D2D1_INTERPOLATION_MODE_LINEAR,
            Some(&rect(dx, dy, size.width - dx, size.height - dy)),
            None,
        );
    }
    pub(crate) unsafe fn provider_icon(
        &self,
        index: usize,
        x: f32,
        y: f32,
        size: f32,
        ink: u32,
    ) -> bool {
        let Ok(context) = self.context.cast::<ID2D1DeviceContext5>() else {
            return false;
        };
        let mut icons = self.provider_icons.borrow_mut();
        if let std::collections::btree_map::Entry::Vacant(entry) = icons.entry((index, ink)) {
            let source = crate::side_panel::ASSISTANTS[index]
                .icon
                .replace("currentColor", &format!("#{ink:06x}"));
            let Some(stream) =
                windows::Win32::UI::Shell::SHCreateMemStream(Some(source.as_bytes()))
            else {
                return false;
            };
            let Ok(doc) = context.CreateSvgDocument(
                &stream,
                D2D_SIZE_F {
                    width: 24.,
                    height: 24.,
                },
            ) else {
                return false;
            };
            entry.insert(doc);
        }
        let mut previous = windows_numerics::Matrix3x2::identity();
        context.GetTransform(&mut previous);
        let mut local = windows_numerics::Matrix3x2::identity();
        local.M11 = size / 24.;
        local.M22 = size / 24.;
        local.M31 = x - size / 2.;
        local.M32 = y - size / 2.;
        context.SetTransform(&(local * previous));
        context.DrawSvgDocument(&icons[&(index, ink)]);
        context.SetTransform(&previous);
        true
    }
    pub unsafe fn favicon(&self, bitmap: &ID2D1Bitmap1, area: D2D_RECT_F, opacity: f32) {
        let scale = self.scale.get();
        let source = bitmap.GetPixelSize();
        let width = source.width as f32 / scale;
        let height = source.height as f32 / scale;
        let ratio = 1.0_f32
            .min((area.right - area.left) / width)
            .min((area.bottom - area.top) / height);
        let cx = (area.left + area.right) * 0.5;
        let cy = (area.top + area.bottom) * 0.5;
        let dest = snapped(
            rect(
                cx - width * ratio * 0.5,
                cy - height * ratio * 0.5,
                cx + width * ratio * 0.5,
                cy + height * ratio * 0.5,
            ),
            scale,
        );
        self.context.DrawBitmap(
            bitmap,
            Some(&dest),
            opacity,
            D2D1_INTERPOLATION_MODE_HIGH_QUALITY_CUBIC,
            None,
            None,
        );
    }
    pub unsafe fn image(&self, bitmap: &ID2D1Bitmap1, area: D2D_RECT_F) {
        self.image_opacity(bitmap, area, 1.);
    }
    pub unsafe fn image_opacity(&self, bitmap: &ID2D1Bitmap1, area: D2D_RECT_F, opacity: f32) {
        let area = snapped(area, self.scale.get());
        self.context.DrawBitmap(
            bitmap,
            Some(&area),
            opacity,
            D2D1_INTERPOLATION_MODE_LINEAR,
            None,
            None,
        );
    }
    pub(crate) unsafe fn reading_fill(&self, r: D2D_RECT_F, radius: f32, ink: u32, percent: u8) {
        let edge = r.left + (r.right - r.left) * f32::from(percent) / 100.;
        self.context.PushAxisAlignedClip(
            &rect(r.left, r.top, edge, r.bottom),
            D2D1_ANTIALIAS_MODE_ALIASED,
        );
        self.panel(r, radius, ink, 0.10);
        self.context.PopAxisAlignedClip();
    }

    pub unsafe fn panel(&self, r: D2D_RECT_F, radius: f32, rgb: u32, alpha: f32) {
        self.brush.SetColor(&color(rgb, alpha));
        self.context.FillRoundedRectangle(
            &D2D1_ROUNDED_RECT {
                rect: r,
                radiusX: radius,
                radiusY: radius,
            },
            &self.brush,
        );
    }
    pub unsafe fn liquid_frame(&self, room: D2D_RECT_F, scale: f32, dark: bool) {
        let px = 1. / scale;
        for (inset, rgb, opacity) in [
            (0.5, 0xffffff, if dark { 0.39 } else { 0.66 }),
            (1.5, 0x182537, 0.14),
        ] {
            let inset = inset * px;
            self.stroke(
                rect(
                    room.left + inset,
                    room.top + inset,
                    room.right - inset,
                    room.bottom - inset,
                ),
                8.,
                rgb,
                opacity,
                px,
            );
        }
    }
    /// Sample the already-painted tab strip through the moving selection lens.
    /// Only this small region is copied; browser surfaces stay independently composed.
    pub unsafe fn refract(&self, area: D2D_RECT_F, scale: f32, strength: f32) -> Result<()> {
        // Sampling uses device pixels while drawing uses the column's local coordinates.
        let mut transform = windows_numerics::Matrix3x2::identity();
        self.context.GetTransform(&mut transform);
        let dx = transform.M31;
        let dy = transform.M32;
        let source = lens_source(area, scale, dx, dy, self.width, self.height);
        if source.right <= source.left || source.bottom <= source.top {
            return Ok(());
        }
        let width = source.right - source.left;
        let height = source.bottom - source.top;
        let mut buffer = self.lens_surface.borrow_mut();
        if buffer
            .as_ref()
            .is_none_or(|b| b.GetPixelSize().width < width || b.GetPixelSize().height < height)
        {
            *buffer = Some(self.context.CreateBitmap(
                D2D_SIZE_U {
                    width,
                    height: height.max((44. * scale).ceil() as u32),
                },
                None,
                0,
                &D2D1_BITMAP_PROPERTIES1 {
                    pixelFormat: self.context.GetPixelFormat(),
                    dpiX: 96.,
                    dpiY: 96.,
                    ..Default::default()
                },
            )?);
        }
        let bitmap = buffer.as_ref().unwrap();
        bitmap.CopyFromRenderTarget(None, &self.context, Some(&source))?;
        let left = source.left as f32 / scale - dx;
        let top = source.top as f32 / scale - dy;
        let w = width as f32;
        let h = height as f32;
        let bands = height.min(32);
        for n in 0..bands {
            let a = n as f32 / bands as f32;
            let b = (n + 1) as f32 / bands as f32;
            let depth = (std::f32::consts::PI * (a + b) * 0.5).sin();
            let inset = scale * (1.0 + strength) * depth;
            // Round the two ends and bend sampling toward the centre of the lens.
            let rim = 6. * scale * (1. - depth).powi(3);
            let warp = |t: f32| h * (t + 0.055 * (2. * std::f32::consts::PI * t).sin());
            self.context.DrawBitmap(
                bitmap,
                Some(&rect(
                    left + rim / scale,
                    top + a * h / scale,
                    left + (w - rim) / scale,
                    top + b * h / scale,
                )),
                1.,
                D2D1_INTERPOLATION_MODE_LINEAR,
                Some(&rect(rim + inset, warp(a), w - rim - inset, warp(b))),
                None,
            );
        }
        Ok(())
    }
    pub unsafe fn border(&self, r: D2D_RECT_F, radius: f32, rgb: u32, alpha: f32) {
        self.stroke(r, radius, rgb, alpha, 1.);
    }
    unsafe fn stroke(&self, r: D2D_RECT_F, radius: f32, rgb: u32, alpha: f32, width: f32) {
        self.brush.SetColor(&color(rgb, alpha));
        self.context.DrawRoundedRectangle(
            &D2D1_ROUNDED_RECT {
                rect: r,
                radiusX: radius,
                radiusY: radius,
            },
            &self.brush,
            width,
            None,
        );
    }
    // Design.swift's Greys uses translucent ink so the selection follows its Space colour.
    pub unsafe fn tab_ground(&self, area: D2D_RECT_F, dark: bool, sidebar: bool, liquid: bool) {
        let tone = if dark { 0xffffff } else { 0 };
        let alpha = match (dark, sidebar, liquid) {
            (false, _, true) => 0.07,
            (false, true, false) => 0.0628,
            (false, false, false) => 0.063,
            (true, true, _) => 0.0865,
            (true, false, _) => 0.073,
        };
        self.panel(area, 9., tone, alpha);
        if liquid && !dark {
            let inset = 0.25;
            self.stroke(
                rect(
                    area.left + inset,
                    area.top + inset,
                    area.right - inset,
                    area.bottom - inset,
                ),
                9.,
                0,
                0.12,
                0.5,
            );
        }
    }
    unsafe fn format(&self, size: f32, alignment: Alignment) -> Result<IDWriteTextFormat> {
        let key = (size.to_bits(), alignment);
        let wrap = alignment == Alignment::Wrapped;
        if let Some(f) = self.formats.borrow().get(&key) {
            return Ok(f.clone());
        }
        let format = self.write.CreateTextFormat(
            w!("Segoe UI"),
            None,
            if wrap {
                DWRITE_FONT_WEIGHT_MEDIUM
            } else {
                DWRITE_FONT_WEIGHT_NORMAL
            },
            DWRITE_FONT_STYLE_NORMAL,
            DWRITE_FONT_STRETCH_NORMAL,
            size,
            w!("en-US"),
        )?;
        format.SetTextAlignment(match alignment {
            Alignment::Leading | Alignment::Wrapped => DWRITE_TEXT_ALIGNMENT_LEADING,
            Alignment::Center => DWRITE_TEXT_ALIGNMENT_CENTER,
            Alignment::Trailing => DWRITE_TEXT_ALIGNMENT_TRAILING,
        })?;
        format.SetWordWrapping(if wrap {
            DWRITE_WORD_WRAPPING_WRAP
        } else {
            DWRITE_WORD_WRAPPING_NO_WRAP
        })?;
        format.SetParagraphAlignment(if wrap {
            DWRITE_PARAGRAPH_ALIGNMENT_NEAR
        } else {
            DWRITE_PARAGRAPH_ALIGNMENT_CENTER
        })?;
        if let Ok(ellipsis) = self.write.CreateEllipsisTrimmingSign(&format) {
            let _ = format.SetTrimming(
                &DWRITE_TRIMMING {
                    granularity: DWRITE_TRIMMING_GRANULARITY_CHARACTER,
                    ..Default::default()
                },
                &ellipsis,
            );
        }
        self.formats.borrow_mut().insert(key, format.clone());
        Ok(format)
    }
    pub unsafe fn card_title(&self, text: &str, width: f32) -> Result<(IDWriteTextLayout, f32)> {
        let text: Vec<u16> = text.encode_utf16().collect();
        let layout = self.write.CreateTextLayout(
            &text,
            &self.format(12., Alignment::Wrapped)?,
            width,
            32.,
        )?;
        let mut metrics = DWRITE_TEXT_METRICS::default();
        layout.GetMetrics(&mut metrics)?;
        Ok((layout, metrics.height.ceil().clamp(16., 32.)))
    }
    pub unsafe fn draw_layout(&self, layout: &IDWriteTextLayout, x: f32, y: f32, rgb: u32) {
        self.brush.SetColor(&color(rgb, 1.));
        self.context.DrawTextLayout(
            windows_numerics::Vector2 {
                X: snap(x, self.scale.get()),
                Y: snap(y, self.scale.get()),
            },
            layout,
            &self.brush,
            D2D1_DRAW_TEXT_OPTIONS_CLIP,
        );
    }
    unsafe fn shape_mark(&self, text: &str, size: f32) -> Result<Mark> {
        let key = (size.to_bits(), text.to_owned());
        if let Some(mark) = self.marks.borrow().get(&key) {
            return Ok(mark.clone());
        }
        let units: Vec<_> = text.encode_utf16().collect();
        let side = size * 4.;
        let width = side.max(size * units.len() as f32);
        let layout = self.write.CreateTextLayout(
            &units,
            &self.format(size, Alignment::Leading)?,
            width,
            side,
        )?;
        let ink = layout.GetOverhangMetrics()?;
        let center = windows_numerics::Vector2 {
            X: (width + ink.right - ink.left) / 2.,
            Y: (side + ink.bottom - ink.top) / 2.,
        };
        let mut metrics = DWRITE_TEXT_METRICS::default();
        layout.GetMetrics(&mut metrics)?;
        let mark = Mark {
            layout,
            center,
            width: metrics.width,
        };
        let mut marks = self.marks.borrow_mut();
        if marks.len() >= 256 {
            marks.clear();
        }
        marks.insert(key, mark.clone());
        Ok(mark)
    }
    pub unsafe fn label_width(&self, text: &str, size: f32) -> f32 {
        self.shape_mark(text, size).map_or(0., |mark| mark.width)
    }
    /// Fixed symbol slots center their painted glyph bounds, independent of the font's side bearings.
    pub unsafe fn monogram(&self, text: &str, r: D2D_RECT_F, size: f32, rgb: u32) {
        if text.is_empty() {
            return;
        }
        let r = snapped(r, self.scale.get());
        if let Ok(mark) = self.shape_mark(text, size) {
            let x = (r.left + r.right) / 2. - mark.center.X;
            let y = (r.top + r.bottom) / 2. - mark.center.Y;
            self.context
                .PushAxisAlignedClip(&r, D2D1_ANTIALIAS_MODE_ALIASED);
            self.draw_layout(&mark.layout, x, y, rgb);
            self.context.PopAxisAlignedClip();
        }
    }
    /// Preserve the two ends of a resting address at DirectWrite cluster boundaries.
    unsafe fn fit_address(&self, address: &str, width: f32) -> Result<String> {
        let units: Vec<_> = address.encode_utf16().collect();
        let layout = self.write.CreateTextLayout(
            &units,
            &self.format(12., Alignment::Leading)?,
            width.max(1.),
            28.,
        )?;
        layout.SetTrimming(&DWRITE_TRIMMING::default(), None)?;
        let mut metrics = DWRITE_TEXT_METRICS::default();
        layout.GetMetrics(&mut metrics)?;
        if metrics.widthIncludingTrailingWhitespace <= width {
            return Ok(address.to_owned());
        }
        let mut remaining = width - self.label_width("…", 12.);
        if remaining < 0. {
            return Ok(String::new());
        }
        let mut clusters = vec![DWRITE_CLUSTER_METRICS::default(); units.len()];
        let mut count = 0;
        layout.GetClusterMetrics(Some(&mut clusters), &mut count)?;
        let mut clusters = clusters[..count as usize].iter();
        let (mut prefix, mut suffix) = (0, units.len());
        let (mut left_width, mut right_width) = (0., 0.);
        while clusters.len() > 0 {
            let left = left_width <= right_width;
            let cluster = if left {
                clusters.next()
            } else {
                clusters.next_back()
            }
            .unwrap();
            if cluster.width > remaining {
                break;
            }
            remaining -= cluster.width;
            if left {
                prefix += usize::from(cluster.length);
                left_width += cluster.width;
            } else {
                suffix -= usize::from(cluster.length);
                right_width += cluster.width;
            }
        }
        Ok(format!(
            "{}…{}",
            String::from_utf16_lossy(&units[..prefix]),
            String::from_utf16_lossy(&units[suffix..])
        ))
    }

    pub(crate) unsafe fn address_text(&self, address: &str, area: D2D_RECT_F, ink: u32) {
        let width = area.right - area.left;
        if width <= 0. {
            return;
        }
        let mut cache = self.address_label.borrow_mut();
        if !cache
            .as_ref()
            .is_some_and(|(previous, room, _)| previous == address && *room == width)
        {
            let label = self
                .fit_address(address, width)
                .unwrap_or_else(|_| address.to_owned());
            *cache = Some((address.to_owned(), width, label));
        }
        if let Some((_, _, label)) = cache.as_ref() {
            self.text(label, area, 12., ink);
        }
    }

    pub unsafe fn text(&self, text: &str, r: D2D_RECT_F, size: f32, rgb: u32) {
        self.aligned_text(text, r, size, rgb, Alignment::Leading);
    }
    pub unsafe fn centered(&self, text: &str, r: D2D_RECT_F, size: f32, rgb: u32) {
        self.aligned_text(text, r, size, rgb, Alignment::Center);
    }
    pub unsafe fn trailing(&self, text: &str, r: D2D_RECT_F, size: f32, rgb: u32) {
        self.aligned_text(text, r, size, rgb, Alignment::Trailing);
    }
    unsafe fn aligned_text(
        &self,
        text: &str,
        r: D2D_RECT_F,
        size: f32,
        rgb: u32,
        alignment: Alignment,
    ) {
        let r = snapped(r, self.scale.get());
        if r.right <= r.left || r.bottom <= r.top {
            return;
        }
        if let Ok(format) = self.format(size, alignment) {
            self.brush.SetColor(&color(rgb, 1.));
            let content: Vec<u16> = text.encode_utf16().collect();
            self.context.DrawText(
                &content,
                &format,
                &r,
                &self.brush,
                D2D1_DRAW_TEXT_OPTIONS_CLIP,
                DWRITE_MEASURING_MODE_NATURAL,
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows::Win32::UI::WindowsAndMessaging::*;
    #[test]
    fn native_glyphs_center_on_pixel_grid_and_keep_transparent_edges_neutral() -> Result<()> {
        unsafe {
            let hwnd = CreateWindowExW(
                WINDOW_EX_STYLE(0),
                w!("STATIC"),
                w!("Text raster fixture"),
                WS_POPUP,
                0,
                0,
                64,
                64,
                None,
                None,
                None,
                None,
            )?;
            let g = Graphics::new(hwnd, 64, 64)?;
            let pixels = g.context.CreateBitmap(
                D2D_SIZE_U {
                    width: 64,
                    height: 64,
                },
                None,
                0,
                &D2D1_BITMAP_PROPERTIES1 {
                    pixelFormat: g.context.GetPixelFormat(),
                    dpiX: 96.,
                    dpiY: 96.,
                    bitmapOptions: D2D1_BITMAP_OPTIONS_CPU_READ | D2D1_BITMAP_OPTIONS_CANNOT_DRAW,
                    ..Default::default()
                },
            )?;
            for scale in [1., 1.25, 1.5, 2.] {
                for mark in ["W", "I", "X", "8"] {
                    g.begin(scale, false);
                    assert_eq!(
                        g.context.GetTextAntialiasMode(),
                        D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE
                    );
                    g.monogram(mark, rect(3., 3., 29., 29.), 12., 0xffffff);
                    g.context.EndDraw(None, None)?;
                    pixels.CopyFromRenderTarget(None, &g.context, None)?;
                    let data = pixels.Map(D2D1_MAP_OPTIONS_READ)?;
                    let mut left = 64usize;
                    let mut top = 64usize;
                    let mut right = 0;
                    let mut bottom = 0;
                    let mut soft = false;
                    for y in 0..64 {
                        let row =
                            std::slice::from_raw_parts(data.bits.add(y * data.pitch as usize), 256);
                        for (x, p) in row.chunks_exact(4).enumerate() {
                            assert_eq!(p[0], p[1], "blue-green edge on transparent ground");
                            assert_eq!(p[1], p[2], "green-red edge on transparent ground");
                            if p[3] > 16 {
                                left = left.min(x);
                                right = right.max(x);
                                top = top.min(y);
                                bottom = bottom.max(y);
                                soft |= p[3] < 240;
                            }
                        }
                    }
                    pixels.Unmap()?;
                    assert!(soft, "missing antialiased glyph {mark}");
                    let cx = (left + right + 1) as f32 * 0.5;
                    let cy = (top + bottom + 1) as f32 * 0.5;
                    let target = 16. * scale;
                    assert!(
                        (cx - target).abs() <= 1. && (cy - target).abs() <= 1.,
                        "{mark} at {scale}x has center ({cx},{cy}), expected {target}"
                    );
                }
            }
            g.begin(1., true);
            assert_eq!(
                g.context.GetTextAntialiasMode(),
                D2D1_TEXT_ANTIALIAS_MODE_CLEARTYPE
            );
            g.centered("Actions", rect(0., 0., 64., 32.), 12., 0x333333);
            g.end()?;
            drop(g);
            DestroyWindow(hwnd)?;
        }
        Ok(())
    }
}
