//! Rotate loading marks in the compositor while the browser's UI thread sleeps.
use super::*;
use std::collections::BTreeMap;
use windows_numerics::{Matrix3x2, Vector2};

#[derive(Clone, Copy, PartialEq, Eq)]
struct Mark {
    x: i32,
    y: i32,
    diameter: u32,
    ink: u32,
    moving: bool,
}

#[derive(Default)]
pub(super) struct Rings {
    requested: BTreeMap<u64, Mark>,
    visible: BTreeMap<u64, (Mark, IDCompositionVisual)>,
}

impl Graphics {
    pub(crate) unsafe fn loading_ring(
        &self,
        id: u64,
        x: f32,
        y: f32,
        size: f32,
        ink: u32,
        moving: bool,
    ) {
        let mut transform = Matrix3x2::identity();
        self.context.GetTransform(&mut transform);
        let scale = self.scale.get();
        let diameter = (size * scale).round().max(1.) as u32;
        self.rings.borrow_mut().requested.insert(
            id,
            Mark {
                x: ((x + transform.M31) * scale - diameter as f32 / 2.).round() as i32,
                y: ((y + transform.M32) * scale - diameter as f32 / 2.).round() as i32,
                diameter,
                ink,
                moving,
            },
        );
    }
}

impl Rings {
    pub(super) fn begin(&mut self) {
        self.requested.clear();
    }

    pub(super) unsafe fn present(&mut self, g: &Graphics) -> Result<()> {
        let mut changed = false;
        for id in self
            .visible
            .keys()
            .filter(|id| !self.requested.contains_key(id))
            .copied()
            .collect::<Vec<_>>()
        {
            if let Some((_, visual)) = self.visible.remove(&id) {
                g.visual.RemoveVisual(&visual)?;
                changed = true;
            }
        }
        for (&id, &mark) in &self.requested {
            if self.visible.get(&id).is_some_and(|(old, _)| *old == mark) {
                continue;
            }
            let visual = match self.visible.get(&id) {
                Some((old, visual))
                    if old.diameter == mark.diameter
                        && old.ink == mark.ink
                        && old.moving == mark.moving =>
                {
                    visual.clone()
                }
                old => {
                    let visual = create_ring(g, mark)?;
                    if let Some((_, previous)) = old {
                        g.visual.RemoveVisual(previous)?;
                    }
                    g.visual.AddVisual(&visual, true, None)?;
                    visual
                }
            };
            visual.SetOffsetX2(mark.x as f32)?;
            visual.SetOffsetY2(mark.y as f32)?;
            self.visible.insert(id, (mark, visual));
            changed = true;
        }
        if changed {
            g.composition.Commit()?;
        }
        Ok(())
    }
}

unsafe fn create_ring(g: &Graphics, mark: Mark) -> Result<IDCompositionVisual> {
    let side = mark.diameter;
    let surface = g.composition.CreateSurface(
        side,
        side,
        DXGI_FORMAT_B8G8R8A8_UNORM,
        DXGI_ALPHA_MODE_PREMULTIPLIED,
    )?;
    let mut offset = POINT::default();
    let dxgi: IDXGISurface = surface.BeginDraw(None, &mut offset)?;
    let result = (|| -> Result<()> {
        let context = g
            .context
            .GetDevice()?
            .CreateDeviceContext(D2D1_DEVICE_CONTEXT_OPTIONS_NONE)?;
        let bitmap = context.CreateBitmapFromDxgiSurface(
            &dxgi,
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
        context.SetTarget(&bitmap);
        let brush = context.CreateSolidColorBrush(&color(mark.ink, 0.7), None)?;
        let factory = context.GetFactory()?;
        let path = factory.CreatePathGeometry()?;
        let sink = path.Open()?;
        let half = side as f32 * 0.5;
        let stroke = 1.4 * g.scale.get();
        let radius = (half - stroke / 2.).max(0.1);
        let radians = 0.78 * std::f32::consts::TAU;
        let start = Vector2 {
            X: half,
            Y: half - radius,
        };
        let end = Vector2 {
            X: half + radius * radians.sin(),
            Y: half - radius * radians.cos(),
        };
        sink.BeginFigure(start, D2D1_FIGURE_BEGIN_HOLLOW);
        sink.AddArc(&D2D1_ARC_SEGMENT {
            point: end,
            size: D2D_SIZE_F {
                width: radius,
                height: radius,
            },
            rotationAngle: 0.,
            sweepDirection: D2D1_SWEEP_DIRECTION_CLOCKWISE,
            arcSize: D2D1_ARC_SIZE_LARGE,
        });
        sink.EndFigure(D2D1_FIGURE_END_OPEN);
        sink.Close()?;
        context.BeginDraw();
        context.SetTransform(&Matrix3x2::translation(offset.x as f32, offset.y as f32));
        // A composition update can share a backing texture with other surfaces.
        context.PushAxisAlignedClip(
            &rect(0., 0., side as f32, side as f32),
            D2D1_ANTIALIAS_MODE_ALIASED,
        );
        context.Clear(Some(&color(0, 0.)));
        context.DrawGeometry(&path, &brush, stroke, &g.symbols.stroke);
        context.PopAxisAlignedClip();
        context.EndDraw(None, None)
    })();
    surface.EndDraw()?;
    result?;
    let visual = g.composition.CreateVisual()?;
    visual.SetContent(&surface)?;
    if mark.moving {
        let turn = g.composition.CreateAnimation()?;
        turn.AddCubic(0., 0., 360. / 0.85, 0., 0.)?;
        turn.AddRepeat(0.85, 0.85)?;
        let spin = g.composition.CreateRotateTransform()?;
        spin.SetCenterX2(side as f32 / 2.)?;
        spin.SetCenterY2(side as f32 / 2.)?;
        spin.SetAngle(&turn)?;
        visual.SetTransform(&spin)?;
    }
    Ok(visual)
}
