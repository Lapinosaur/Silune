//! Shared geometry for resizing a docked sidebar and its compact controls.
use crate::*;
use std::time::Duration;
use windows::Win32::Graphics::Direct2D::Common::D2D_RECT_F;

pub(super) const RAIL: f32 = 52.;
pub(super) const MIN_EXPANDED: f32 = 132.;
const SNAP_MARGIN: f32 = 12.;
pub(super) const TIMER: usize = 0x79e;

pub(super) fn drag_width(distance: f32, previous: f32, overlay: bool) -> f32 {
    let threshold = if previous <= RAIL {
        MIN_EXPANDED + SNAP_MARGIN
    } else {
        MIN_EXPANDED - SNAP_MARGIN
    };
    if !overlay && distance < threshold {
        RAIL
    } else {
        distance.clamp(MIN_EXPANDED, 440.)
    }
}

#[derive(Clone, Copy)]
pub(super) enum DragOrigin {
    Handle,
    Edge,
}

pub(super) unsafe fn hand_cursor(held: bool) -> Option<HCURSOR> {
    let resource = if held { 104 } else { 103 };
    let instance = HINSTANCE(GetModuleHandleW(None).ok()?.0);
    LoadCursorW(Some(instance), PCWSTR(resource as *const u16)).ok()
}

#[derive(Default)]
pub(super) struct Handle {
    target: u8,
    from: f32,
    start: Option<Instant>,
}
impl Handle {
    fn value(&self) -> f32 {
        let target = f32::from(self.target);
        let Some(start) = self.start else {
            return target;
        };
        let t = (start.elapsed().as_secs_f32() / 0.12).min(1.);
        target + (self.from - target) * (1. - t).powi(3)
    }
}
impl App {
    pub(super) fn stacked_rail(&self) -> bool {
        self.preferences.side_width <= RAIL && self.icon_column() && !self.compact_header()
    }
    pub(super) fn rail_nav_rect(&self, index: f32) -> D2D_RECT_F {
        let x = self.column_origin() + 26.;
        let top = 73. + 24. * index;
        rect(x - 14., top, x + 14., top + 24.)
    }
    pub(super) fn rail_tabs_top(&self) -> f32 {
        if self.stacked_rail() && !self.page_toolbar() {
            80. + 24. * self.navigation_slots() as f32
        } else {
            82.
        }
    }
    pub(super) fn rail_control_at(&self, x: f32, y: f32) -> Option<i32> {
        if !self.stacked_rail() {
            return None;
        }
        let local = x - self.column_origin();
        if !(9. ..43.).contains(&local) {
            return None;
        }
        if (16. ..36.).contains(&local) {
            for (id, center) in [(12, 19.), (10, 39.), (11, 59.)] {
                if (center - 10. ..center + 10.).contains(&y) {
                    return Some(id);
                }
            }
        }
        if (self.height - 40. ..self.height - 8.).contains(&y) {
            return Some(2);
        }
        if !self.page_toolbar() {
            for (n, (id, _)) in self.nav_controls().enumerate() {
                let r = self.rail_nav_rect(n as f32);
                if (r.top..r.bottom).contains(&y) {
                    return Some(id);
                }
            }
        }
        None
    }
    pub(super) unsafe fn paint_rail_controls(&self, ink: u32) {
        if !self.stacked_rail() {
            return;
        }
        let paint = |id, icon, r: D2D_RECT_F| {
            components::Palette::new(self.preferences.dark).surface(
                &self.graphics,
                r,
                components::SMALL_RADIUS,
                self.control_state(id),
            );
            self.graphics.icon(
                icon,
                (r.left + r.right) / 2.,
                (r.top + r.bottom) / 2.,
                14.,
                ink,
            );
        };
        if !self.page_toolbar() {
            for (n, (id, icon)) in self.nav_controls().enumerate() {
                paint(id, icon, self.rail_nav_rect(n as f32));
            }
        }
        let x = self.column_origin() + 26.;
        paint(
            2,
            graphics::Icon::Settings,
            rect(x - 16., self.height - 40., x + 16., self.height - 8.),
        );
    }
    fn side_edge_distance(&self, x: f32, y: f32) -> Option<f32> {
        if self.preferences.horizontal
            || self.column_hidden()
            || self.compact_header()
            || self.fullscreen_tab().is_some()
            || !(0. ..self.height).contains(&y)
        {
            return None;
        }
        let distance = self.side_width() - self.distance_from_column_edge(x);
        (0. ..=16.).contains(&distance).then_some(distance)
    }
    pub(super) fn on_side_handle(&self, x: f32, y: f32) -> bool {
        (y - self.height / 2.).abs() <= 24. && self.side_edge_distance(x, y).is_some()
    }
    pub(crate) fn on_side_edge(&self, x: f32, y: f32) -> bool {
        self.side_edge_distance(x, y)
            .is_some_and(|d| d <= 7. || (y - self.height / 2.).abs() <= 24.)
    }
    pub(super) unsafe fn track_side_handle(&mut self, x: f32, y: f32) {
        let target = match self.side_edge_distance(x, y) {
            Some(_) if (y - self.height / 2.).abs() <= 24. => 2,
            Some(_) => 1,
            None => 0,
        };
        if target == self.side_handle.target {
            return;
        }
        self.side_handle.from = self.side_handle.value();
        self.side_handle.target = target;
        self.side_handle.start = self.chrome_motion().then(Instant::now);
        if self.side_handle.start.is_some() {
            SetTimer(Some(self.hwnd), TIMER, 16, None);
        }
        self.invalidate();
    }
    pub(super) unsafe fn tick_side_handle(&mut self) {
        if self
            .side_handle
            .start
            .is_none_or(|t| t.elapsed() >= Duration::from_millis(120))
        {
            let _ = KillTimer(Some(self.hwnd), TIMER);
            self.side_handle.start = None;
        }
        self.invalidate();
    }
    pub(super) unsafe fn paint_side_handle(&self, ink: u32) {
        if self.preferences.horizontal
            || self.compact_header()
            || self.column_hidden()
            || self.fullscreen_tab().is_some()
        {
            return;
        }
        let progress = if self.dragging_side.is_some() {
            2.
        } else {
            self.side_handle.value()
        };
        if progress <= 0. {
            return;
        }
        let scale = 1. + 0.16 * (progress - 1.).max(0.);
        let half_height = 12. + 3. * progress;
        let d = self.side_width() - 4.;
        let x = if self.right_column() {
            self.width - d
        } else {
            d
        };
        let y = self.height / 2.;
        self.graphics.panel(
            rect(
                x - 1.5 * scale,
                y - half_height,
                x + 1.5 * scale,
                y + half_height,
            ),
            2. * scale,
            ink,
            progress.min(1.) * (0.38 + progress * 0.26),
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn resize_keeps_rail_stable_near_threshold_and_respects_overlay() {
        assert_eq!(drag_width(136., 170., false), 136.);
        assert_eq!(drag_width(131., 136., false), MIN_EXPANDED);
        assert_eq!(drag_width(120., MIN_EXPANDED, false), MIN_EXPANDED);
        assert_eq!(drag_width(119., MIN_EXPANDED, false), RAIL);
        assert_eq!(drag_width(141., RAIL, false), RAIL);
        assert_eq!(drag_width(145., RAIL, false), 145.);
        assert_eq!(drag_width(12., 170., true), MIN_EXPANDED);
    }
}
