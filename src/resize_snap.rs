//! Light detents during interactive window sizing, measured on the active web viewport.
use crate::*;

pub(crate) const MIN_WINDOW_DIP: f32 = 768.;
const WIDTHS_CSS: [i32; 8] = [768, 820, 1024, 1280, 1366, 1440, 1536, 1920];
const ATTRACTION_DIP: f32 = 4.;

pub(crate) fn pane_edges(width: i32, ratio: f32, pair: Option<[u64; 2]>, tab: u64) -> (i32, i32) {
    let divider = (width as f32 * ratio) as i32;
    match pair {
        Some([left, _]) if tab == left => (0, divider - 3),
        Some([_, right]) if tab == right => (divider + 3, width),
        _ => (0, width),
    }
}

pub(crate) struct Gesture {
    tab: u64,
    zoom: f64,
    frame_width: i32,
}

impl Gesture {
    pub(crate) unsafe fn begin(app: &App) -> Option<Self> {
        if app.presentation.is_some()
            || app.settings_open
            || app.field_open
            || app.workspace.cycle.visible
            || IsZoomed(app.hwnd).as_bool()
        {
            return None;
        }
        let tab = app.current()?;
        let mut zoom = 1.;
        tab.controller.as_ref()?.ZoomFactor(&mut zoom).ok()?;
        let mut outer = RECT::default();
        let mut client = RECT::default();
        GetWindowRect(app.hwnd, &mut outer).ok()?;
        GetClientRect(app.hwnd, &mut client).ok()?;
        Some(Self {
            tab: tab.id,
            zoom,
            frame_width: outer.right - outer.left - (client.right - client.left),
        })
    }

    pub(crate) unsafe fn adjust(&self, app: &App, edge: u32, proposed: &mut RECT) -> bool {
        let left = match edge {
            WMSZ_LEFT | WMSZ_TOPLEFT | WMSZ_BOTTOMLEFT => true,
            WMSZ_RIGHT | WMSZ_TOPRIGHT | WMSZ_BOTTOMRIGHT => false,
            _ => return false,
        };
        if GetKeyState(VK_MENU.0 as i32) < 0
            || app.presentation.is_some()
            || IsZoomed(app.hwnd).as_bool()
            || app.current().is_none_or(|tab| tab.id != self.tab)
        {
            return false;
        }
        let width = proposed.right - proposed.left;
        let tolerance = (ATTRACTION_DIP * app.scale).round() as i32;
        let min_width = if COMPACT_WINDOW.get() {
            400.
        } else {
            MIN_WINDOW_DIP
        };
        let pixels_per_css = f64::from(app.scale) * self.zoom;
        let viewport = |outer| {
            let (start, end) = app.page_pixel_edges((outer - self.frame_width) as f32 / app.scale);
            let (start, end) = pane_edges(end - start, app.split_ratio, app.split, self.tab);
            end - start
        };
        let Some(snapped) = nearest_width(
            width,
            (min_width * app.scale) as i32,
            tolerance,
            pixels_per_css,
            viewport,
        ) else {
            return false;
        };
        if left {
            proposed.left = proposed.right - snapped;
        } else {
            proposed.right = proposed.left + snapped;
        }
        true
    }
}

fn nearest_width(
    width: i32,
    min_width: i32,
    tolerance: i32,
    pixels_per_css: f64,
    viewport: impl Fn(i32) -> i32,
) -> Option<i32> {
    let page = viewport(width);
    let target = WIDTHS_CSS
        .iter()
        .filter_map(|css| {
            // A fractional physical pixel cannot satisfy an exact CSS width media query.
            // Ignore only floating-point noise from WebView2's zoom representation.
            let pixels = f64::from(*css) * pixels_per_css;
            let rounded = pixels.round();
            ((pixels - rounded).abs() < 0.001).then_some(rounded as i32)
        })
        .min_by_key(|px| px.abs_diff(page))?;
    let delta = target - page;
    if delta.abs() > tolerance {
        return None;
    }
    // Keep the attraction radius in pointer coordinates even for a narrow split pane.
    (0..=tolerance)
        .map(|step| width + step * delta.signum())
        .take_while(|candidate| *candidate >= min_width)
        .find(|candidate| viewport(*candidate) == target)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn widths_measure_the_page_and_release_on_both_sides() {
        for (scale, zoom) in [(1., 1.), (1.25, 1.), (1.5, 1.25), (2., 0.875)] {
            let chrome = (224. * scale) as i32;
            let target = (768_f64 * scale * zoom).ceil() as i32 + chrome;
            let radius = (4. * scale).round() as i32;
            let snap =
                |width| nearest_width(width, 0, radius, scale * zoom, |outer| outer - chrome);
            for offset in [-radius, -1, 0, 1, radius] {
                assert_eq!(snap(target + offset), Some(target));
            }
            assert_eq!(snap(target + radius + 1), None);
            assert_eq!(snap(target - radius - 1), None);
        }
    }

    #[test]
    fn unrepresentable_css_widths_do_not_create_false_snaps() {
        for zoom in [0.65, 0.675, 1.1] {
            let width = (1366_f64 * zoom).round() as i32;
            assert_eq!(nearest_width(width + 1, 0, 4, zoom, |w| w), None);
        }
    }

    #[test]
    fn split_panes_keep_a_light_pointer_radius_and_respect_tracking_limits() {
        let page = |w| {
            let (l, r) = pane_edges(w - 24, 0.5, Some([1, 2]), 2);
            r - l
        };
        let width = 1566;
        assert_eq!(page(width), 768);
        assert_eq!(
            nearest_width(width - 3, 700, 4, 1., page).map(page),
            Some(768)
        );
        assert_eq!(nearest_width(width - 8, 700, 4, 1., page), None);
        assert_eq!(nearest_width(770, 769, 4, 1., |w| w), None);
    }
}
