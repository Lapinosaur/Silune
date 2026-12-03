use super::*;
use std::collections::HashMap;
use windows::Win32::Graphics::Direct2D::{Common::D2D_RECT_F, ID2D1Bitmap1};
use windows_numerics::Matrix3x2;

pub(crate) const TIMER: usize = 0x79f;
pub(crate) const DRAFT: u64 = u64::MAX;
const OPEN_MS: f32 = 180.;
const CLOSE_MS: f32 = 120.;

struct Departing {
    rect: D2D_RECT_F,
    title: String,
    icon: Option<ID2D1Bitmap1>,
}

struct Departure {
    start: Instant,
    space: i64,
    previous: HashMap<u64, D2D_RECT_F>,
    rows: Vec<Departing>,
}

#[derive(Default)]
pub(crate) struct Motion {
    visible: RefCell<HashMap<u64, D2D_RECT_F>>,
    arrivals: HashMap<u64, Instant>,
    departure: Option<Departure>,
}

fn phase(start: Instant, duration: f32) -> f32 {
    (start.elapsed().as_secs_f32() * 1000. / duration).min(1.)
}

fn opening_scale(t: f32) -> f32 {
    let u = t - 1.;
    1. + 0.10 * u * u * (3. * u + 2.)
}

impl App {
    pub(crate) unsafe fn animate_new_tab(&mut self, id: u64) {
        if !self.chrome_motion() {
            return;
        }
        let running = !self.tab_motion.arrivals.is_empty() || self.tab_motion.departure.is_some();
        if running || SetTimer(Some(self.hwnd), TIMER, 16, None) != 0 {
            self.tab_motion.arrivals.insert(id, Instant::now());
        }
    }

    pub(crate) fn begin_tab_paint(&self) {
        self.tab_motion.visible.borrow_mut().clear();
    }

    pub(crate) unsafe fn tab_paint_transform(&self, id: u64, r: D2D_RECT_F) -> Option<Matrix3x2> {
        let mut prior = Matrix3x2::identity();
        self.graphics.context.GetTransform(&mut prior);
        self.tab_motion.visible.borrow_mut().insert(
            id,
            rect(
                r.left + prior.M31,
                r.top + prior.M32,
                r.right + prior.M31,
                r.bottom + prior.M32,
            ),
        );
        if let Some(drag) = self.lift_tab_paint(id) {
            return Some(drag);
        }
        let arrival = self.tab_motion.arrivals.get(&id);
        let departure = self
            .tab_motion
            .departure
            .as_ref()
            .filter(|b| b.space == self.spaces.id)
            .and_then(|b| Some((b.start, b.previous.get(&id)?)));
        if arrival.is_none() && departure.is_none() {
            return None;
        }
        if !self.chrome_motion() {
            return None;
        }
        let scale = arrival.map_or(1., |start| opening_scale(phase(*start, OPEN_MS)));
        let mut local = Matrix3x2::identity();
        local.M11 = scale;
        local.M22 = scale;
        local.M31 = (1. - scale) * (r.left + r.right) / 2.;
        local.M32 = (1. - scale) * (r.top + r.bottom) / 2.;
        if let Some((start, old)) = departure {
            let remaining = (1. - phase(start, CLOSE_MS)).powi(3);
            local.M31 += (old.left - r.left - prior.M31) * remaining;
            local.M32 += (old.top - r.top - prior.M32) * remaining;
        }
        self.graphics.context.SetTransform(&(local * prior));
        Some(prior)
    }

    pub(crate) unsafe fn animate_closed_tabs(&mut self, ids: &[(usize, u64)]) {
        if !self.chrome_motion() {
            return;
        }
        let visible = self.tab_motion.visible.borrow();
        let rows: Vec<_> = ids
            .iter()
            .filter_map(|&(i, id)| {
                let tab = self.tabs.get(i)?;
                Some(Departing {
                    rect: *visible.get(&id)?,
                    title: tab.title.clone(),
                    icon: tab.icon.for_pixels(16. * self.scale).cloned(),
                })
            })
            .collect();
        if !rows.is_empty() && SetTimer(Some(self.hwnd), TIMER, 16, None) != 0 {
            self.tab_motion.departure = Some(Departure {
                start: Instant::now(),
                space: self.spaces.id,
                previous: visible.clone(),
                rows,
            });
        }
    }

    pub(crate) unsafe fn paint_departing_tabs(&self, ink: u32, wash: u32) {
        let Some(batch) = &self.tab_motion.departure else {
            return;
        };
        if batch.space != self.spaces.id || !self.chrome_motion() {
            return;
        }
        let t = phase(batch.start, CLOSE_MS);
        let opacity = 1. - t * t * (3. - 2. * t);
        if opacity <= 0. {
            return;
        }
        let g = &self.graphics;
        for row in &batch.rows {
            let r = row.rect;
            let inset = (1. - opacity) * 0.045;
            let dx = (r.right - r.left) * inset;
            let dy = (r.bottom - r.top) * inset;
            let r = rect(r.left + dx, r.top + dy, r.right - dx, r.bottom - dy);
            g.context.PushLayer(
                &windows::Win32::Graphics::Direct2D::D2D1_LAYER_PARAMETERS1 {
                    contentBounds: r,
                    opacity,
                    ..Default::default()
                },
                None,
            );
            g.panel(r, 7., wash, 1.);
            let cy = (r.top + r.bottom) * 0.5;
            let icon = rect(r.left + 6., cy - 7., r.left + 20., cy + 7.);
            if let Some(image) = &row.icon {
                g.favicon(image, icon, 1.);
            } else {
                g.monogram(
                    &row.title.chars().next().unwrap_or('•').to_string(),
                    icon,
                    10.,
                    ink,
                );
            }
            if r.right - r.left > 48. {
                g.text(
                    &row.title,
                    rect(r.left + 25., r.top, r.right - 5., r.bottom),
                    12.,
                    ink,
                );
            }
            g.context.PopLayer();
        }
    }
    pub(crate) unsafe fn tick_tab_motion(&mut self) {
        self.tab_motion
            .arrivals
            .retain(|_, start| phase(*start, OPEN_MS) < 1.);
        if self
            .tab_motion
            .departure
            .as_ref()
            .is_some_and(|b| phase(b.start, CLOSE_MS) >= 1.)
        {
            self.tab_motion.departure = None;
        }
        if self.tab_motion.arrivals.is_empty() && self.tab_motion.departure.is_none() {
            let _ = KillTimer(Some(self.hwnd), TIMER);
        }
        self.invalidate();
    }
}
