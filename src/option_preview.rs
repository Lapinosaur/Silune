//! Small previews shared by Settings rows and native choice menus.
use crate::*;
use windows::Win32::Graphics::Direct2D::Common::D2D_RECT_F;

#[derive(Clone)]
pub(crate) enum Sample {
    Colour(u32),
    Photo {
        thumbnail: wallpaper::Thumbnail,
        ground: u32,
        intensity: f32,
    },
    Gradient(home::Background),
    Tabs(usize),
    PageFrame(bool),
    Glass {
        clear: f32,
        grain: u8,
        dark: bool,
    },
    Density(components::Density),
    BlendStop(home::Background, bool),
    BlendDirection(home::Background),
}

fn preview_colours() -> (u32, u32) {
    let p = native_bubbles::palette();
    (
        native_bubbles::rgb(p.edit),
        native_bubbles::rgb(p.accent().0),
    )
}
impl Sample {
    pub(crate) unsafe fn paint_example(self, g: &Graphics, r: D2D_RECT_F, edge: u32) {
        let (ground, ink) = preview_colours();
        let frame = r;
        g.panel(frame, components::SMALL_RADIUS, edge, 0.09);
        let r = crate::settings_choices::miniature(g, frame, 1, true, edge);
        let x = (r.left + r.right) * 0.5;
        let y = (r.top + r.bottom) * 0.5;
        match self {
            Self::BlendStop(b, first) => {
                let _ = g.wash(r, &[b.start, b.end], 90., 1., 5.);
                let cx = if first { r.left + 14. } else { r.right - 14. };
                g.panel(rect(cx - 4., y - 4., cx + 4., y + 4.), 8., ground, 1.);
                g.panel(
                    rect(cx - 2.5, y - 2.5, cx + 2.5, y + 2.5),
                    5.,
                    if first { b.start } else { b.end },
                    1.,
                );
            }
            Self::BlendDirection(b) => {
                let _ = g.wash(r, &[b.start, b.end], b.angle, 1., 5.);
                let badge = rect(x - 8., y - 8., x + 8., y + 8.);
                g.panel(badge, 14., ground, 1.);
                let arrows = ["↑", "↗", "→", "↘", "↓", "↙", "←", "↖"];
                g.centered(
                    arrows[((b.angle.rem_euclid(360.) / 45.).round() as usize) % 8],
                    badge,
                    11.,
                    edge,
                );
            }
            _ => {
                match self {
                    Self::Gradient(b) => {
                        let _ = g.wash(r, &[b.start, b.end], b.angle, 1., 5.);
                    }
                    Self::Photo {
                        thumbnail,
                        ground,
                        intensity,
                    } => {
                        g.cover(&thumbnail.bitmap, r);
                        g.panel(r, 0., ground, 1. - intensity);
                    }
                    Self::Colour(c) => g.panel(r, 5., c, 1.),
                    _ => {}
                }
                let inset = (r.right - r.left) * 0.2;
                let field = rect(r.left + inset, y - 7., r.right - inset, y + 7.);
                g.panel(field, 5., ground, 0.95);
                g.icon(graphics::Icon::Search, field.left + 9., y, 8., edge);
                g.panel(
                    rect(field.left + 17., y - 1., x + 10., y + 1.),
                    1.,
                    ink,
                    0.5,
                );
            }
        }
        g.border(frame, components::SMALL_RADIUS, edge, 0.29);
    }

    fn tab_strip(index: usize) -> (f32, f32, f32, f32) {
        match index {
            0 => (0.08, 0.10, 0.92, 0.32),
            2 => (0.68, 0.1, 0.93, 0.9),
            3 => (0.07, 0.1, 0.20, 0.9),
            _ => (0.07, 0.1, 0.32, 0.9),
        }
    }

    pub(crate) unsafe fn paint(self, g: &Graphics, r: D2D_RECT_F, edge: u32) {
        let (ground, ink) = preview_colours();
        let radius = graphics::preview_radius(r);
        match self {
            Self::BlendStop(..) | Self::BlendDirection(_) => self.paint_example(g, r, edge),
            Self::Density(d) => g.with_preview_clip(r, || {
                g.panel(r, 0., ground, 1.);
                let gap = d.padding().1 / 2.;
                let mut y = r.top + 2.;
                while y < r.bottom {
                    g.panel(rect(r.left + 3., y, r.right - 3., y + 1.5), 0.75, ink, 1.);
                    y += gap;
                }
            }),
            Self::Glass { clear, grain, dark } => g.with_preview_clip(r, || {
                g.panel(r, 0., ground, 1.);
                let mid = (r.left + r.right) * 0.5;
                g.panel(rect(mid, r.top, r.right, r.bottom), 0., ink, 1.);
                g.panel(r, 0., home::plain_colour(dark), 0.85 - 0.7 * clear);
                for i in 0..grain / 5 {
                    let x = r.left + (i as f32 * 7.3) % (r.right - r.left);
                    let y = r.top + (i as f32 * 3.7) % (r.bottom - r.top);
                    g.panel(rect(x, y, x + 1., y + 1.), 0., ink, 0.7);
                }
            }),
            Self::Photo {
                ref thumbnail,
                ground,
                intensity,
            } => g.with_preview_clip(r, || {
                g.cover(&thumbnail.bitmap, r);
                if intensity < 1. {
                    g.panel(r, 0., ground, 1. - intensity);
                }
            }),
            Self::Colour(rgb) => g.panel(r, radius, rgb, 1.),
            Self::Gradient(b) => {
                let _ = g.wash(r, &[b.start, b.end], b.angle, 1., radius);
            }
            Self::PageFrame(inset) => g.with_preview_clip(r, || {
                let w = r.right - r.left;
                let h = r.bottom - r.top;
                g.panel(r, 0., ground, 1.);
                let pad = if inset { h * 0.16 } else { 0. };
                g.panel(
                    rect(
                        r.left + w * 0.3 + pad,
                        r.top + pad,
                        r.right - pad,
                        r.bottom - pad,
                    ),
                    if inset { pad / 2. } else { 0. },
                    ink,
                    1.,
                );
            }),
            Self::Tabs(index) => g.with_preview_clip(r, || {
                let (x, y, u, v) = Self::tab_strip(index);
                let w = r.right - r.left;
                let h = r.bottom - r.top;
                g.panel(r, 0., ground, 1.);
                g.panel(
                    rect(r.left + w * x, r.top + h * y, r.left + w * u, r.top + h * v),
                    1.,
                    ink,
                    1.,
                );
            }),
        }
        g.border(r, radius, edge, 0.72);
    }

    unsafe fn bitmap(self, scale: f32) -> Result<MenuBitmap> {
        let (ground, ink) = preview_colours();
        let w = (26. * scale).round().max(2.) as i32;
        let h = (16. * scale).round().max(2.) as i32;
        MenuBitmap::from_pixels(w, h, |output| {
            for (i, pixel) in output.iter_mut().enumerate() {
                let x = (i as i32 % w) as f32 + 0.5;
                let y = (i as i32 / w) as f32 + 0.5;
                let (wf, hf) = (w as f32, h as f32);
                let rgb = match self {
                    Self::Photo {
                        ref thumbnail,
                        ground,
                        intensity,
                    } => mix(ground, thumbnail.rgb_at(x / wf, y / hf), intensity),
                    Self::Density(d) => {
                        if x > 3. * scale
                            && x < wf - 3. * scale
                            && (y / scale - 2.).rem_euclid(d.padding().1 / 2.) < 1.5
                        {
                            ink
                        } else {
                            ground
                        }
                    }
                    Self::Glass { clear, grain, dark } => {
                        let base = mix(
                            if x < wf / 2. { ground } else { ink },
                            home::plain_colour(dark),
                            0.85 - 0.7 * clear,
                        );
                        if grain > 0
                            && ((x as u32 * 17 + y as u32 * 31) % 499) < u32::from(grain) / 3
                        {
                            mix(base, ink, 0.7)
                        } else {
                            base
                        }
                    }
                    Self::Colour(rgb) => rgb,
                    Self::PageFrame(inset) => {
                        let pad = if inset { hf * 0.16 } else { 0. };
                        if x >= wf * 0.30 + pad && x <= wf - pad && y >= pad && y <= hf - pad {
                            ink
                        } else {
                            ground
                        }
                    }
                    Self::Tabs(index) => {
                        let (l, t, r, b) = Self::tab_strip(index);
                        if x >= l * wf && x <= r * wf && y >= t * hf && y <= b * hf {
                            ink
                        } else {
                            ground
                        }
                    }
                    Self::BlendStop(b, _) | Self::BlendDirection(b) | Self::Gradient(b) => {
                        let (dx, cos) = b.angle.to_radians().sin_cos();
                        let f = (0.5
                            + ((x - wf / 2.) * dx - (y - hf / 2.) * cos)
                                / (wf * dx.abs() + hf * cos.abs()))
                        .clamp(0., 1.);
                        mix(b.start, b.end, f)
                    }
                };
                let radius = wf.min(hf) * 0.5;
                let dx = x - x.clamp(radius, wf - radius);
                let dy = y - y.clamp(radius, hf - radius);
                let coverage = (radius + 0.5 - dx.hypot(dy)).clamp(0., 1.);
                *pixel = ((coverage * 255.).round() as u32) << 24 | mix(0, rgb, coverage);
            }
        })
    }
}

pub(super) use native_bubbles::Bitmap as MenuBitmap;
pub(super) enum MenuArt {
    Preview(Sample),
    Symbol(&'static str),
}

impl MenuBitmap {
    // Render the same vector assets as onboarding, in native menu ink at the current DPI.
    pub(crate) unsafe fn symbol(graphics: &Graphics, source: &str, scale: f32) -> Result<Self> {
        use windows::Win32::Graphics::Direct2D::{Common::*, *};
        let context = graphics
            .context
            .GetDevice()?
            .CreateDeviceContext(D2D1_DEVICE_CONTEXT_OPTIONS_NONE)?
            .cast::<ID2D1DeviceContext5>()?;
        let h = (16. * scale).round().max(2.) as u32;
        let w = h;
        let size = D2D_SIZE_U {
            width: h,
            height: h,
        };
        let bitmap = |options| {
            context.CreateBitmap(
                size,
                None,
                0,
                &D2D1_BITMAP_PROPERTIES1 {
                    pixelFormat: graphics.context.GetPixelFormat(),
                    dpiX: 96.,
                    dpiY: 96.,
                    bitmapOptions: options,
                    ..Default::default()
                },
            )
        };
        let target = bitmap(D2D1_BITMAP_OPTIONS_TARGET)?;
        let staging = bitmap(D2D1_BITMAP_OPTIONS_CPU_READ | D2D1_BITMAP_OPTIONS_CANNOT_DRAW)?;
        let ink = native_bubbles::rgb(native_bubbles::palette().text);
        let xml = source.replace("currentColor", &format!("#{ink:06x}"));
        let stream = windows::Win32::UI::Shell::SHCreateMemStream(Some(xml.as_bytes()))
            .ok_or_else(|| Error::from(E_OUTOFMEMORY))?;
        let doc = context.CreateSvgDocument(
            &stream,
            D2D_SIZE_F {
                width: h as f32,
                height: h as f32,
            },
        )?;
        context.SetTarget(&target);
        context.SetDpi(96., 96.);
        context.BeginDraw();
        context.Clear(None);
        context.DrawSvgDocument(&doc);
        context.EndDraw(None, None)?;
        context.SetTarget(None);
        staging.CopyFromBitmap(None, &target, None)?;
        let data = staging.Map(D2D1_MAP_OPTIONS_READ)?;
        let bitmap = Self::from_pixels(w as i32, h as i32, |out| {
            let offset = ((w - h) / 2) as usize;
            for (y, row) in out.chunks_exact_mut(w as usize).enumerate() {
                row.fill(0);
                let src = std::slice::from_raw_parts(
                    data.bits.add(y * data.pitch as usize).cast::<u32>(),
                    h as usize,
                );
                row[offset..offset + h as usize].copy_from_slice(src);
            }
        });
        staging.Unmap()?;
        bitmap
    }

    pub(super) unsafe fn attach(
        menu: HMENU,
        index: usize,
        artwork: &MenuArt,
        graphics: &Graphics,
        scale: f32,
    ) -> Result<Self> {
        let bitmap = match artwork {
            MenuArt::Preview(sample) => sample.clone().bitmap(scale)?,
            MenuArt::Symbol(svg) => Self::symbol(graphics, svg, scale)?,
        };
        let info = MENUITEMINFOW {
            cbSize: size_of::<MENUITEMINFOW>() as u32,
            fMask: MIIM_BITMAP,
            hbmpItem: bitmap.0,
            ..Default::default()
        };
        SetMenuItemInfoW(menu, index as u32, true, &info)?;
        Ok(bitmap)
    }
}
fn mix(start: u32, end: u32, fraction: f32) -> u32 {
    let channel = |shift: u32| {
        let a = ((start >> shift) & 255) as f32;
        let b = ((end >> shift) & 255) as f32;
        ((a + (b - a) * fraction).round() as u32) << shift
    };
    channel(16) | channel(8) | channel(0)
}

impl App {
    pub(crate) fn background_sample(&self, index: usize) -> Option<Sample> {
        let ground = home::plain_colour(self.preferences.dark);
        let intensity = self.intensity_value() as f32 / 100.;
        if index == home::IMAGE {
            self.wallpaper.as_ref().map(|w| Sample::Photo {
                thumbnail: w.thumbnail.clone(),
                ground,
                intensity,
            })
        } else if index == 0 {
            Some(Sample::Colour(ground))
        } else {
            let mut background = self.visual.background(index);
            background.start = mix(ground, background.start, intensity);
            background.end = mix(ground, background.end, intensity);
            Some(Sample::Gradient(background))
        }
    }
}
