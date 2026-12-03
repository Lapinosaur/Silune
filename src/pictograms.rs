//! Small monochrome chrome symbols, drawn in a shared 16-point coordinate space.
use super::*;
use windows_numerics::{Matrix3x2, Vector2};

#[derive(Clone, Copy)]
pub(crate) enum Icon {
    Back,
    Forward,
    Reload,
    Puzzle,
    Settings,
    Bookmark,
    History,
    Download,
    Sidebar,
    Spaces,
    Add,
    Close,
    Disclosure,
    Search,
    Profile,
    Folder,
    Muted,
    Check,
    Minimize,
    Maximize,
    Restore,
    WrapRows,
    SingleRow,
    DropUp,
    Image,
    Swatch,
    Trash,
    Angle,
    Intensity,
    Upload,
}
const ALL: [Icon; 30] = [
    Icon::Back,
    Icon::Forward,
    Icon::Reload,
    Icon::Puzzle,
    Icon::Settings,
    Icon::Bookmark,
    Icon::History,
    Icon::Download,
    Icon::Sidebar,
    Icon::Spaces,
    Icon::Add,
    Icon::Close,
    Icon::Disclosure,
    Icon::Search,
    Icon::Profile,
    Icon::Folder,
    Icon::Muted,
    Icon::Check,
    Icon::Minimize,
    Icon::Maximize,
    Icon::Restore,
    Icon::WrapRows,
    Icon::SingleRow,
    Icon::DropUp,
    Icon::Image,
    Icon::Swatch,
    Icon::Trash,
    Icon::Angle,
    Icon::Intensity,
    Icon::Upload,
];

enum Segment {
    To(f32, f32),
    Curve(f32, f32, f32, f32),
}
type Point = (f32, f32);
fn point((x, y): Point) -> Vector2 {
    Vector2 { X: x, Y: y }
}

struct Outline(ID2D1GeometrySink);
impl Outline {
    unsafe fn path(&self, from: Point, segments: &[Segment], closed: bool) {
        self.0.BeginFigure(point(from), D2D1_FIGURE_BEGIN_HOLLOW);
        for segment in segments {
            match *segment {
                Segment::To(x, y) => self.0.AddLine(point((x, y))),
                Segment::Curve(cx, cy, x, y) => {
                    self.0.AddQuadraticBezier(&D2D1_QUADRATIC_BEZIER_SEGMENT {
                        point1: point((cx, cy)),
                        point2: point((x, y)),
                    })
                }
            }
        }
        self.0.EndFigure(if closed {
            D2D1_FIGURE_END_CLOSED
        } else {
            D2D1_FIGURE_END_OPEN
        });
    }
    unsafe fn box_at(&self, x: f32, y: f32, w: f32, h: f32, r: f32) {
        use Segment::{Curve, To};
        self.path(
            (x + r, y),
            &[
                To(x + w - r, y),
                Curve(x + w, y, x + w, y + r),
                To(x + w, y + h - r),
                Curve(x + w, y + h, x + w - r, y + h),
                To(x + r, y + h),
                Curve(x, y + h, x, y + h - r),
                To(x, y + r),
                Curve(x, y, x + r, y),
            ],
            true,
        );
    }
    unsafe fn draw(&self, icon: Icon) {
        use Segment::{Curve, To};
        match icon {
            Icon::Upload => {
                self.path((8., 11.), &[To(8., 2.)], false);
                self.path((4., 6.), &[To(8., 2.), To(12., 6.)], false);
                self.path((2., 10.), &[To(2., 14.), To(14., 14.), To(14., 10.)], false);
            }
            Icon::Image => {
                self.box_at(1.5, 2.5, 13., 11., 2.);
                self.path(
                    (3., 11.),
                    &[To(6., 8.), To(8., 10.), To(11., 6.), To(14., 10.)],
                    false,
                );
            }
            Icon::Swatch => {
                self.box_at(3., 3., 10., 10., 2.);
                self.path((4., 11.), &[To(11., 4.)], false);
            }
            Icon::Trash => {
                self.box_at(4.5, 5., 7., 9., 1.);
                self.path((2.5, 4.), &[To(13.5, 4.)], false);
                self.path((6., 2.), &[To(10., 2.)], false);
            }
            Icon::Angle => self.path((13., 3.), &[To(3., 13.), To(14., 13.)], false),
            Icon::Intensity => {
                self.box_at(2., 2., 12., 12., 6.);
                self.path((8., 2.), &[To(8., 14.)], false);
            }
            Icon::Check => self.path((2.4, 8.1), &[To(6.2, 11.6), To(13.7, 4.1)], false),
            Icon::Muted => {
                self.path(
                    (2., 6.),
                    &[
                        To(4.7, 6.),
                        To(8.5, 2.5),
                        To(8.5, 13.5),
                        To(4.7, 10.),
                        To(2., 10.),
                    ],
                    true,
                );
                self.path((10.5, 6.), &[To(14., 10.)], false);
                self.path((14., 6.), &[To(10.5, 10.)], false);
            }
            Icon::Folder => self.path(
                (1.5, 4.),
                &[
                    Curve(1.5, 3., 2.5, 3.),
                    To(6., 3.),
                    To(7.5, 5.),
                    To(13.5, 5.),
                    Curve(14.5, 5., 14.5, 6.),
                    To(14.5, 12.),
                    Curve(14.5, 13., 13.5, 13.),
                    To(2.5, 13.),
                    Curve(1.5, 13., 1.5, 12.),
                ],
                true,
            ),
            Icon::Profile => {
                self.box_at(5., 1.5, 6., 6., 3.);
                self.path(
                    (1.5, 14.),
                    &[Curve(2., 9., 8., 9.), Curve(14., 9., 14.5, 14.)],
                    false,
                );
            }
            Icon::Search => {
                self.box_at(2., 2., 8.5, 8.5, 4.25);
                self.path((9.5, 9.5), &[To(14., 14.)], false);
            }
            Icon::Back => self.path((10., 2.5), &[To(4.5, 8.), To(10., 13.5)], false),
            Icon::Forward => self.path((6., 2.5), &[To(11.5, 8.), To(6., 13.5)], false),
            Icon::SingleRow => {
                self.box_at(1.3, 4.5, 5.5, 7., 1.3);
                self.box_at(9., 4.5, 5.7, 7., 1.3);
            }
            Icon::WrapRows => {
                self.path((2., 4.), &[To(14., 4.), To(14., 10.), To(6., 10.)], false);
                self.path((9., 7.), &[To(6., 10.), To(9., 13.)], false);
            }
            Icon::DropUp => self.path((3., 10.), &[To(8., 5.), To(13., 10.)], false),
            Icon::Disclosure => self.path((3., 6.), &[To(8., 11.), To(13., 6.)], false),
            Icon::Reload => {
                self.path(
                    (13., 6.),
                    &[
                        Curve(12., 2., 8., 2.),
                        Curve(2., 2., 2., 8.),
                        Curve(2., 14., 8., 14.),
                        Curve(12., 14., 13.7, 10.),
                    ],
                    false,
                );
                self.path((13.5, 2.), &[To(13.5, 6.5), To(9., 6.5)], false);
            }
            Icon::Puzzle => self.path(
                (2., 5.),
                &[
                    To(5.2, 5.),
                    Curve(4.4, 1.4, 7.2, 1.4),
                    Curve(10., 1.4, 9.1, 5.),
                    To(12., 5.),
                    To(12., 7.9),
                    Curve(15.4, 7.0, 15.1, 9.8),
                    Curve(15., 12.4, 12., 11.6),
                    To(12., 14.3),
                    To(8.5, 14.3),
                    Curve(9.3, 11.2, 6.8, 11.2),
                    Curve(4.3, 11.2, 5.1, 14.3),
                    To(2., 14.3),
                ],
                true,
            ),
            Icon::Settings => {
                for (y, knob) in [(4., 5.), (8., 11.), (12., 6.5)] {
                    self.path((1.5, y), &[To(knob - 1.5, y)], false);
                    self.path((knob + 1.5, y), &[To(14.5, y)], false);
                    self.box_at(knob - 1.3, y - 1.5, 2.6, 3., 1.);
                }
            }
            Icon::Bookmark => self.path(
                (3.5, 14.),
                &[
                    To(3.5, 3.),
                    Curve(3.5, 2., 4.5, 2.),
                    To(11.5, 2.),
                    Curve(12.5, 2., 12.5, 3.),
                    To(12.5, 14.),
                    To(8., 10.6),
                ],
                true,
            ),
            Icon::History => {
                self.box_at(1.7, 1.7, 12.6, 12.6, 6.3);
                self.path((8., 4.), &[To(8., 8.4), To(10.8, 9.9)], false);
            }
            Icon::Download => {
                self.path((8., 1.6), &[To(8., 10.3)], false);
                self.path((4.5, 7.), &[To(8., 10.5), To(11.5, 7.)], false);
                self.path(
                    (2., 10.3),
                    &[
                        To(2., 13.),
                        Curve(2., 14., 3., 14.),
                        To(13., 14.),
                        Curve(14., 14., 14., 13.),
                        To(14., 10.3),
                    ],
                    false,
                );
            }
            Icon::Sidebar => {
                self.box_at(1., 2.2, 14., 11.6, 2.);
                self.path((10.2, 2.5), &[To(10.2, 13.5)], false);
            }
            Icon::Spaces => {
                for y in [2., 9.] {
                    for x in [2., 9.] {
                        self.box_at(x, y, 5., 5., 1.2);
                    }
                }
            }
            Icon::Add => {
                self.path((8., 2.5), &[To(8., 13.5)], false);
                self.path((2.5, 8.), &[To(13.5, 8.)], false);
            }
            Icon::Close => {
                self.path((3.2, 3.2), &[To(12.8, 12.8)], false);
                self.path((12.8, 3.2), &[To(3.2, 12.8)], false);
            }
            Icon::Minimize => self.path((2.5, 8.), &[To(13.5, 8.)], false),
            Icon::Maximize => self.box_at(3., 3., 10., 10., 1.),
            Icon::Restore => {
                self.path((5.5, 3.), &[To(13., 3.), To(13., 10.5)], false);
                self.box_at(2.5, 6., 7.5, 7.5, 0.8);
            }
        }
    }
}

pub(super) struct Symbols {
    paths: Vec<ID2D1PathGeometry>,
    pub(super) stroke: ID2D1StrokeStyle,
}
impl Symbols {
    pub(super) unsafe fn new(factory: &ID2D1Factory) -> Result<Self> {
        let stroke = factory.CreateStrokeStyle(
            &D2D1_STROKE_STYLE_PROPERTIES {
                startCap: D2D1_CAP_STYLE_ROUND,
                endCap: D2D1_CAP_STYLE_ROUND,
                lineJoin: D2D1_LINE_JOIN_ROUND,
                miterLimit: 1.,
                ..Default::default()
            },
            None,
        )?;
        let mut paths = Vec::with_capacity(ALL.len());
        for icon in ALL {
            let path = factory.CreatePathGeometry()?;
            let sink = Outline(path.Open()?);
            sink.draw(icon);
            sink.0.Close()?;
            paths.push(path);
        }
        Ok(Self { paths, stroke })
    }
}
impl Graphics {
    pub(crate) unsafe fn icon(&self, icon: Icon, x: f32, y: f32, size: f32, ink: u32) {
        let dpi = self.scale.get();
        let size = snap(size, dpi);
        let scale = size / 16.;
        self.brush.SetColor(&color(ink, 1.));
        let mut previous = Matrix3x2::identity();
        self.context.GetTransform(&mut previous);
        self.context.SetTransform(
            &(Matrix3x2 {
                M11: scale,
                M22: scale,
                M31: snap(x - size / 2., dpi),
                M32: snap(y - size / 2., dpi),
                ..Default::default()
            } * previous),
        );
        self.context.DrawGeometry(
            &self.symbols.paths[icon as usize],
            &self.brush,
            1.5,
            &self.symbols.stroke,
        );
        self.context.SetTransform(&previous);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_chrome_icon_has_visible_geometry_inside_its_slot() -> Result<()> {
        unsafe {
            let factory: ID2D1Factory = D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, None)?;
            let icons = Symbols::new(&factory)?;
            for (index, icon) in ALL.into_iter().enumerate() {
                assert_eq!(index, icon as usize);
                let path = &icons.paths[index];
                let bounds = path.GetWidenedBounds(1., &icons.stroke, None, 0.05)?;
                assert!(
                    bounds.left >= 0.
                        && bounds.top >= 0.
                        && bounds.right <= 16.
                        && bounds.bottom <= 16.
                );
                let minimum_height = if matches!(icon, Icon::Minimize) {
                    1.
                } else {
                    5.
                };
                assert!(
                    bounds.right - bounds.left >= 5.
                        && bounds.bottom - bounds.top >= minimum_height
                );
                assert!(path.ComputeLength(None, 0.05)? > 10.);
            }
        }
        Ok(())
    }
}
