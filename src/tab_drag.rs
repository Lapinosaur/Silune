use crate::*;
use std::time::{Duration, Instant};

pub(crate) const TIMER: usize = 0x761;
const TRAVEL: Duration = Duration::from_millis(155);

#[derive(Clone, Copy, PartialEq)]
enum Phase {
    Press,
    Drag,
    Settle,
}

struct BatchTarget<'a> {
    hit: i32,
    destination: &'a str,
    anchor: Option<(u64, bool)>,
}

struct Slot {
    id: u64,
    start: f32,
    width: f32,
    from: f32,
    to: f32,
    since: Instant,
}

impl Slot {
    fn offset(&self, now: Instant) -> f32 {
        let t = (now.duration_since(self.since).as_secs_f32() / TRAVEL.as_secs_f32()).min(1.);
        self.to + (self.from - self.to) * (1. - t).powi(3)
    }
    fn move_to(&mut self, offset: f32, now: Instant, animate: bool) {
        if self.to != offset {
            self.from = if animate { self.offset(now) } else { offset };
            self.to = offset;
            self.since = now;
        }
    }
}

struct PinGrid {
    columns: usize,
    step: f32,
    left: f32,
    top: f32,
    grab: (f32, f32),
    displacement: (f32, f32),
}
impl PinGrid {
    fn point(&self, index: usize) -> (f32, f32) {
        (
            (index % self.columns) as f32 * self.step,
            (index / self.columns) as f32 * self.step,
        )
    }
    fn cursor(&self, x: f32, y: f32) -> f32 {
        let row = ((y - self.top) / self.step).floor().max(0.);
        row * self.columns as f32 * self.step
            + (x - self.left).clamp(0., self.columns as f32 * self.step)
    }
}

#[derive(Clone, Copy)]
struct HeaderCell {
    index: usize,
    x: f32,
    y: f32,
    width: f32,
    lane_end: bool,
    bounds: (f32, f32),
}

#[derive(Clone, Copy)]
struct Travel {
    from: (f32, f32),
    to: (f32, f32),
    since: Instant,
}
impl Travel {
    fn sample(self, now: Instant) -> (f32, f32) {
        let t = (1. - now.duration_since(self.since).as_secs_f32() / TRAVEL.as_secs_f32())
            .clamp(0., 1.)
            .powi(3);
        (
            self.to.0 + (self.from.0 - self.to.0) * t,
            self.to.1 + (self.from.1 - self.to.1) * t,
        )
    }
    fn go(&mut self, target: (f32, f32), now: Instant, animate: bool) -> (f32, f32) {
        if self.to != target || !animate {
            self.from = if animate { self.sample(now) } else { target };
            self.to = target;
            self.since = now;
        }
        self.sample(now)
    }
}

struct HeaderDrag {
    // Stationary positions come from the unmodified order. Drawn positions follow
    // the reordered layout, whose wrapping can change when unequal widths trade places.
    cells: Vec<HeaderCell>,
    visible: (usize, usize),
    viewport: (f32, f32),
    grip_offset: (f32, f32),
    held_width: f32,
    compact_inset: f32,
    size: (f32, f32),
    wrap: bool,
    changed: Instant,
    motion: bool,
    drawn: std::cell::RefCell<Vec<(u64, Travel)>>,
}
impl HeaderDrag {
    fn lane(&self, y: f32) -> Option<&HeaderCell> {
        let y = y + self.compact_inset;
        self.cells
            .iter()
            .min_by(|a, b| (a.y + 14. - y).abs().total_cmp(&(b.y + 14. - y).abs()))
    }
    fn target(&self, x: f32, y: f32, source: usize, current: usize) -> usize {
        let Some(lane) = self.lane(y) else {
            return current;
        };
        let mut cells = self.cells.iter().filter(|c| c.y == lane.y).peekable();
        let mut boundary = cells.peek().unwrap().index;
        for c in cells {
            let margin = if current > source && c.index == current {
                -4.
            } else if current < source && c.index == current {
                4.
            } else {
                0.
            };
            if x < c.x + c.width * 0.5 + margin {
                break;
            }
            boundary = c.index + 1;
        }
        boundary.saturating_sub(usize::from(boundary > source))
    }
    fn contains(&self, x: f32, y: f32) -> bool {
        self.cells.iter().any(|c| {
            let right = if c.lane_end {
                c.bounds.1.max(c.x + c.width)
            } else {
                c.x + c.width
            };
            (c.x..right).contains(&x) && (c.y - 2. ..c.y + 30.).contains(&(y + self.compact_inset))
        })
    }
    fn held(&self, mouse: (f32, f32)) -> (f32, f32) {
        let stretch = |p: f32, lo: f32, hi: f32| {
            let edge = p.clamp(lo, hi.max(lo));
            edge + resisted(p - edge)
        };
        let bounds = self.lane(mouse.1).map_or(self.viewport, |lane| lane.bounds);
        let (y_first, y_last) = self
            .cells
            .first()
            .zip(self.cells.last())
            .map_or((12., 12.), |(a, b)| (a.y, b.y));
        (
            stretch(
                mouse.0 + self.grip_offset.0,
                bounds.0,
                bounds.1 - self.held_width,
            ),
            stretch(mouse.1 + self.grip_offset.1, y_first, y_last),
        )
    }
}

pub(crate) struct BatchDrag {
    start: (f32, f32),
    space: i64,
    pins: bool,
    marker: Option<(u64, bool)>,
    ids: Vec<u64>,
    moving: bool,
}

pub(crate) struct Gesture {
    press: (f32, f32),
    card: Option<crate::drag_card::Card>,
    contact: Option<drop_preview::Contact>,
    worker: Option<std::sync::mpsc::Sender<tab_drop::Offer>>,
    grip: f32,
    grid: Option<PinGrid>,
    header: Option<HeaderDrag>,
    viewport: (f32, f32),
    original_offset: usize,
    mouse: (f32, f32),
    edge: i8,
    next_scroll: Instant,
    ticking: bool,
    slots: Vec<Slot>,
    source: usize,
    target: usize,
    anchor: f32,
    across_anchor: f32,
    lift: f32,
    horizontal: bool,
    phase: Phase,
}

// Unit slope at the grab point, progressively less travel as the tab pulls against the strip.
pub(super) fn snap_distance(firm: bool) -> f32 {
    if firm {
        26.
    } else {
        10.
    }
}
pub(super) fn resisted(distance: f32) -> f32 {
    distance / (1. + distance.abs() / 14.)
}

impl Gesture {
    fn update(&mut self, cursor: f32, now: Instant, animate: bool) -> bool {
        if self.phase == Phase::Settle {
            return false;
        }
        let delta = cursor - self.anchor;
        if self.phase == Phase::Press && delta.abs() < 4. {
            return false;
        }
        self.phase = Phase::Drag;
        let source = self.slots[self.source].start;
        let first = self.slots[0].start;
        let last = self.slots.last().unwrap().start;
        let offset = (source + delta).clamp(first, last) - source;
        // Compare against the stationary slot centers. Animated neighbors never
        // move the threshold under the pointer, including when reversing direction.
        let proposed = if delta >= 0. {
            (self.source + 1..self.slots.len())
                .take_while(|&i| cursor >= self.slots[i].start + self.slots[i].width / 2.)
                .last()
                .unwrap_or(self.source)
        } else {
            (0..self.source)
                .rev()
                .take_while(|&i| cursor <= self.slots[i].start + self.slots[i].width / 2.)
                .last()
                .unwrap_or(self.source)
        };
        let previous = &self.slots[self.target];
        let mid = previous.start + previous.width / 2.;
        let reversing = self.target > self.source && proposed < self.target && cursor > mid - 4.
            || self.target < self.source && proposed > self.target && cursor < mid + 4.;
        if !reversing {
            self.target = proposed;
        }
        for i in 0..self.slots.len() {
            let dest = self.destination(i);
            let shift = self.slots[dest].start - self.slots[i].start;
            if i == self.source {
                self.slots[i].from = offset;
                self.slots[i].to = offset;
            } else {
                self.slots[i].move_to(shift, now, animate);
            }
        }
        true
    }

    fn pointer(&mut self, x: f32, y: f32, now: Instant, animate: bool) -> bool {
        self.mouse = (x, y);
        if let Some(h) = &mut self.header {
            if self.phase == Phase::Settle
                || self.phase == Phase::Press && (x - self.press.0).hypot(y - self.press.1) < 4.
            {
                return false;
            }
            self.phase = Phase::Drag;
            h.motion = animate;
            let next = h.target(x, y, self.source, self.target);
            if self.target != next {
                self.target = next;
                h.changed = now;
            }
            let (lo, hi) = h.viewport;
            let margin = ((hi - lo) / 5.).clamp(6., 22.);
            let edge = if h.wrap {
                0
            } else if h.visible.0 > 0 && (lo - 8. ..=lo + margin).contains(&x) {
                -1
            } else if h.visible.1 + 1 < self.slots.len() && (hi - margin..=hi + 8.).contains(&x) {
                1
            } else {
                0
            };
            if self.edge != edge {
                self.edge = edge;
                self.next_scroll = now + Duration::from_millis(260);
            }
            return true;
        }
        let cursor = if let Some(grid) = &mut self.grid {
            let width = grid.columns.min(self.slots.len()) as f32 * grid.step;
            let height = self.slots.len().div_ceil(grid.columns) as f32 * grid.step;
            let stretch = |p: f32, start: f32, extent: f32| {
                let edge = p.clamp(start, start + extent);
                edge + resisted(p - edge)
            };
            grid.displacement = (
                stretch(x, grid.left, width) - grid.grab.0,
                stretch(y, grid.top, height) - grid.grab.1,
            );
            grid.cursor(x, y)
        } else if self.horizontal {
            x
        } else {
            y
        };
        let dragging = self.update(cursor, now, animate);
        if dragging && self.grid.is_none() {
            let (lo, hi) = self.viewport;
            let margin = ((hi - lo) / 5.).clamp(6., 22.);
            let dir =
                if cursor >= lo - 8. && cursor <= lo + margin && self.slots[0].start < lo - 0.5 {
                    -1
                } else if cursor >= hi - margin
                    && cursor <= hi + 8.
                    && self
                        .slots
                        .last()
                        .is_some_and(|s| s.start + s.width > hi + 0.5)
                {
                    1
                } else {
                    0
                };
            if dir != self.edge {
                self.edge = dir;
                self.next_scroll = now + Duration::from_millis(260);
            }
        }
        dragging
    }
    fn destination(&self, index: usize) -> usize {
        if index == self.source {
            self.target
        } else if self.source < index && index <= self.target {
            index - 1
        } else if self.target <= index && index < self.source {
            index + 1
        } else {
            index
        }
    }

    fn settle(&mut self, moved: bool, now: Instant) {
        if let Some(h) = &mut self.header {
            // Header positions animate back to the committed row geometry on the next paint.
            h.changed = now;
            self.phase = Phase::Settle;
            return;
        }
        if let Some(grid) = &mut self.grid {
            let (sx, sy) = grid.point(self.source);
            let (tx, ty) = grid.point(if moved { self.target } else { self.source });
            grid.displacement.0 += sx - tx;
            grid.displacement.1 += sy - ty;
        }
        for i in 0..self.slots.len() {
            let dest = if moved { self.destination(i) } else { i };
            let drawn = self.slots[i].start + self.slots[i].offset(now);
            self.slots[i].from = drawn - self.slots[dest].start;
            self.slots[i].to = 0.;
            self.slots[i].since = now;
        }
        self.phase = Phase::Settle;
    }
}

impl App {
    pub(super) unsafe fn begin_detach_trial(&mut self, l: LPARAM) -> bool {
        if !self.settings_open || self.settings_search.active() {
            return false;
        }
        let (x, y) = (
            l.0 as i16 as f32 / self.scale,
            (l.0 >> 16) as i16 as f32 / self.scale,
        );
        let slice = self.settings_slice();
        let layout = self.settings_card();
        let Some(row) = layout.hit(x, y, slice.len()) else {
            return false;
        };
        if self.visible_settings().get(slice.start + row)
            != Some(&setting_controls::Setting::Visual(
                visual_settings::Item::FirmDetach,
            ))
        {
            return false;
        }
        let r = layout.row(row);
        if y < (r.top + r.bottom) * 0.5 || x < r.left + 8. || x > r.left + 94. {
            return false;
        }
        self.detach_trial = Some((x, 0.));
        self.pressed = -1;
        SetCapture(self.hwnd);
        self.invalidate();
        true
    }
    pub(crate) fn arm_tab_drag(&mut self, hit: i32, x: f32, y: f32) {
        self.tab_drag = None;
        if !(1000..2000).contains(&hit) {
            return;
        }
        let source = (hit - 1000) as usize;
        let Some(tab) = self.tabs.get(source) else {
            return;
        };
        if self.selected_tabs.contains(&tab.id) && self.selected_tabs.len() > 1 {
            let ids: Vec<_> = self
                .tabs
                .iter()
                .filter(|t| t.pinned == tab.pinned && self.selected_tabs.contains(&t.id))
                .map(|t| t.id)
                .collect();
            if ids.len() > 1 {
                self.batch_drag = Some(BatchDrag {
                    start: (x, y),
                    space: self.spaces.id,
                    pins: tab.pinned,
                    marker: None,
                    ids,
                    moving: false,
                });
                return;
            }
        }
        let horizontal = self.preferences.horizontal;
        let rows = self.column_rows();
        let grid =
            (tab.pinned && !horizontal && self.expanded_column() && !self.listed(tab)).then(|| {
                PinGrid {
                    columns: self.pin_columns(),
                    step: self.pin_size() + 4.,
                    left: self.column_origin() + 10.,
                    top: self.pins_top(),
                    grab: (x, y),
                    displacement: (0., 0.),
                }
            });
        let cells = if let Some(grid) = &grid {
            self.pins()
                .into_iter()
                .enumerate()
                .map(|(n, i)| (Row::Tab(i), n as f32 * grid.step, grid.step))
                .collect()
        } else {
            self.visible_drag_slots(&rows, self.tab_offset)
        };
        let Some((_, start, width)) = cells
            .iter()
            .find(|(r, _, _)| *r == Row::Tab(source))
            .copied()
        else {
            return;
        };
        let members: Vec<_> = if grid.is_some() {
            cells.iter().map(|c| c.0).collect()
        } else {
            rows
        };
        let Some(origin) = members.iter().position(|r| *r == Row::Tab(source)) else {
            return;
        };
        let eligible =
            |row: Row| matches!(row, Row::Tab(i) if self.same_drag_section(tab,&self.tabs[i]));
        let first = members[..origin]
            .iter()
            .rposition(|r| !eligible(*r))
            .map_or(0, |i| i + 1);
        let now = Instant::now();
        let slots: Vec<_> = members[first..]
            .iter()
            .take_while(|r| eligible(**r))
            .enumerate()
            .filter_map(|(n, r)| {
                let Row::Tab(i) = *r else { return None };
                Some(Slot {
                    id: self.tabs[i].id,
                    start: start + (n as f32 - (origin - first) as f32) * width,
                    width,
                    from: 0.,
                    to: 0.,
                    since: now,
                })
            })
            .collect();
        if !slots.is_empty() {
            self.tab_drag = Some(Gesture {
                press: (x, y),
                grip: if horizontal {
                    (x - start).clamp(10., 148.)
                } else {
                    (x - self.column_origin()).clamp(10., 148.)
                },
                card: None,
                contact: None,
                worker: None,
                header: None,
                slots,
                viewport: (
                    cells.first().unwrap().1,
                    cells.last().unwrap().1 + cells.last().unwrap().2,
                ),
                original_offset: self.tab_offset,
                mouse: (x, y),
                edge: 0,
                next_scroll: now,
                ticking: false,
                source: origin - first,
                target: origin - first,
                anchor: grid
                    .as_ref()
                    .map_or(if horizontal { x } else { y }, |g| g.cursor(x, y)),
                grid,
                across_anchor: if horizontal { y } else { x },
                lift: 0.,
                horizontal,
                phase: Phase::Press,
            });
        }
        if horizontal {
            let Some(mut g) = self.tab_drag.take() else {
                return;
            };
            self.sync_header_grab(&mut g, self.tab_offset);
            self.tab_drag = Some(g);
        }
    }

    fn sync_header_grab(&self, g: &mut Gesture, offset: usize) {
        let layout = self.strip_layout(&self.column_rows(), offset, false);
        let now = Instant::now();
        let compact_inset = if self.visual.on(visual_settings::Item::Compact) {
            8.
        } else {
            0.
        };
        let mut cells = Vec::new();
        let mut drawn = Vec::new();
        for (n, s) in layout.slots.iter().enumerate() {
            let Row::Tab(i) = s.row else { continue };
            let id = self.tabs[i].id;
            let pos = (s.x, s.y);
            if g.header.is_none() {
                drawn.push((
                    id,
                    Travel {
                        from: pos,
                        to: pos,
                        since: now,
                    },
                ));
            }
            if let Some(index) = g.slots.iter().position(|slot| slot.id == id) {
                cells.push(HeaderCell {
                    index,
                    x: s.x,
                    y: s.y,
                    width: s.w,
                    lane_end: layout.slots.get(n + 1).is_none_or(|next| next.y != s.y),
                    bounds: layout.bounds(s.y),
                });
            }
        }
        let (Some(first), Some(last)) = (cells.first(), cells.last()) else {
            g.edge = 0;
            return;
        };
        let viewport = layout.bounds(12.);
        let visibility = (first.index, last.index);
        let size = (self.width, self.base_page_top());
        if let Some(h) = &mut g.header {
            h.cells = cells;
            h.viewport = viewport;
            h.visible = visibility;
            h.size = size;
            h.compact_inset = compact_inset;
        } else if let Some(source) = cells.iter().find(|c| c.index == g.source) {
            let grip_offset = (source.x - g.press.0, source.y - g.press.1);
            let held_width = source.width;
            g.header = Some(HeaderDrag {
                cells,
                visible: visibility,
                viewport,
                grip_offset,
                held_width,
                compact_inset,
                size,
                wrap: self.visual.on(visual_settings::Item::WrapRows),
                changed: now,
                motion: self.chrome_motion(),
                drawn: drawn.into(),
            });
        }
    }

    pub(crate) fn header_drag_position(&self, row: Row, x: f32, y: f32) -> (f32, f32) {
        let pos = (x, y);
        let Some(g) = self.tab_drag.as_ref().filter(|g| g.phase != Phase::Press) else {
            return pos;
        };
        let (Some(h), Row::Tab(i)) = (&g.header, row) else {
            return pos;
        };
        let id = self.tabs[i].id;
        let held = g.phase == Phase::Drag && id == g.slots[g.source].id;
        let target = if held { h.held(g.mouse) } else { pos };
        let now = Instant::now();
        let mut drawn = h.drawn.borrow_mut();
        if let Some((_, travel)) = drawn.iter_mut().find(|(tab, _)| *tab == id) {
            travel.go(target, now, !held && h.motion)
        } else {
            drawn.push((
                id,
                Travel {
                    from: target,
                    to: target,
                    since: now,
                },
            ));
            target
        }
    }

    fn visible_drag_slots(&self, rows: &[Row], offset: usize) -> Vec<(Row, f32, f32)> {
        if self.preferences.horizontal {
            return self.strip_slots(rows, offset);
        }
        let (top, step) = if self.icon_column() {
            (self.rail_tabs_top(), 36.)
        } else {
            (self.rows_top(), self.row_step())
        };
        rows.iter()
            .copied()
            .skip(offset)
            .take(self.capacity())
            .enumerate()
            .map(|(n, row)| (row, top + n as f32 * step, step))
            .collect()
    }

    pub(super) unsafe fn incoming_index(&self, point: POINT, pinned: bool) -> usize {
        if pinned && !self.preferences.horizontal && self.expanded_column() {
            let mut local = point;
            if ScreenToClient(self.hwnd, &mut local).as_bool() {
                let x = local.x as f32 / self.scale - self.column_origin() - 10.;
                let y = local.y as f32 / self.scale - self.pins_top();
                let step = self.pin_size() + 4.;
                if x >= 0. && x < self.pin_columns() as f32 * step && y >= 0. {
                    let cell = (y / step) as usize * self.pin_columns() + (x / step) as usize;
                    if let Some(&i) = self.pins().get(cell) {
                        return i + usize::from(x % step >= step * 0.5);
                    }
                }
            }
        }
        self.drop_slot(point).unwrap_or(self.tabs.len())
    }
    pub(super) unsafe fn drop_slot(&self, mut point: POINT) -> Option<usize> {
        ScreenToClient(self.hwnd, &mut point).ok().ok()?;
        let (x, y) = (point.x as f32 / self.scale, point.y as f32 / self.scale);
        let horizontal = self.preferences.horizontal;
        if horizontal {
            if !(0. ..self.base_page_top()).contains(&y) {
                return None;
            }
            let drawing_y = y + if self.visual.on(visual_settings::Item::Compact) {
                8.
            } else {
                0.
            };
            let layout = self.strip_layout(&self.column_rows(), self.tab_offset, false);
            return layout.slots.into_iter().find_map(|slot| match slot.row {
                Row::Tab(i)
                    if (slot.y - 2. ..slot.y + 30.).contains(&drawing_y)
                        && (slot.x..slot.x + slot.w).contains(&x) =>
                {
                    Some(i + usize::from(x >= slot.x + slot.w / 2.))
                }
                _ => None,
            });
        }
        if !(0. ..self.side_width()).contains(&self.distance_from_column_edge(x)) {
            return None;
        }
        let axis = y;
        self.visible_drag_slots(&self.column_rows(), self.tab_offset)
            .into_iter()
            .find_map(|(row, start, width)| match row {
                Row::Tab(i) if (start..start + width).contains(&axis) => {
                    Some(i + usize::from(axis >= start + width / 2.))
                }
                _ => None,
            })
    }

    // Project the proposed order for painting only. Capture, hit testing, and storage
    // keep their original identities until the user drops the tab.
    pub(crate) fn preview_drag_rows(&self, rows: &mut [Row]) {
        let Some(g) = self
            .tab_drag
            .as_ref()
            .filter(|g| g.phase == Phase::Drag && g.grid.is_none() && g.source != g.target)
        else {
            return;
        };
        let where_is = |id| {
            rows.iter()
                .position(|r| matches!(r,Row::Tab(i) if self.tabs[*i].id==id))
        };
        if let (Some(a), Some(b)) = (
            where_is(g.slots[g.source].id),
            where_is(g.slots[g.target].id),
        ) {
            if a < b {
                rows[a..=b].rotate_left(1);
            } else if b < a {
                rows[b..=a].rotate_right(1);
            }
        }
    }

    fn autoscroll_drag(&mut self, now: Instant) {
        let Some(mut g) = self.tab_drag.take() else {
            return;
        };
        if g.phase == Phase::Drag && g.edge != 0 && now >= g.next_scroll {
            let next = self.tab_offset.saturating_add_signed(g.edge as isize);
            if g.header.is_some() {
                self.sync_header_grab(&mut g, next);
                if g.edge != 0 {
                    self.tab_offset = next;
                    g.pointer(g.mouse.0, g.mouse.1, now, self.chrome_motion());
                    g.next_scroll = now + Duration::from_millis(145);
                }
                self.tab_drag = Some(g);
                return;
            }
            let rows = self.column_rows();
            let cells = self.visible_drag_slots(&rows, next);
            let visible = cells.iter().find_map(|(row, p, w)| match row {
                Row::Tab(i) => g
                    .slots
                    .iter()
                    .position(|s| s.id == self.tabs[*i].id)
                    .map(|n| (n, *p, *w)),
                _ => None,
            });
            if let Some((reference, origin, width)) = visible {
                let motion = self.chrome_motion();
                let old: Vec<_> = g.slots.iter().map(|s| s.start + s.offset(now)).collect();
                let grab_fraction = (g.anchor - g.slots[g.source].start) / g.slots[g.source].width;
                self.tab_offset = next;
                g.viewport = (
                    cells.first().unwrap().1,
                    cells.last().unwrap().1 + cells.last().unwrap().2,
                );
                for (n, slot) in g.slots.iter_mut().enumerate() {
                    slot.start = origin + (n as f32 - reference as f32) * width;
                    slot.width = width;
                }
                g.anchor = g.slots[g.source].start + grab_fraction * width;
                let (x, y) = g.mouse;
                g.pointer(x, y, now, false);
                for (n, s) in g.slots.iter_mut().enumerate() {
                    if n != g.source {
                        s.from = if motion { old[n] - s.start } else { s.to };
                        s.since = now;
                    }
                }
                g.next_scroll = now + Duration::from_millis(145);
            } else {
                g.edge = 0;
            }
        }
        self.tab_drag = Some(g);
    }

    pub(crate) fn cancel_drag_viewport(&mut self) {
        if self.batch_drag.take().is_some() {
            self.hover = -1;
        }
        if let Some(g) = self.tab_drag.take().filter(|g| g.phase == Phase::Drag) {
            self.tab_offset = g.original_offset;
        }
    }

    pub(crate) fn pin_drag_position(&self, i: usize, n: usize, x: f32, y: f32) -> (f32, f32) {
        if let Some(c) = self.preview_row(Row::Tab(i)) {
            return (c.x, c.y);
        }
        let Some(g) = &self.tab_drag else {
            return (x, y);
        };
        let Some(grid) = &g.grid else { return (x, y) };
        let Some(slot) = g.slots.iter().find(|s| s.id == self.tabs[i].id) else {
            return (x, y);
        };
        if self.lifted_row(Row::Tab(i)) {
            let amount = if g.phase == Phase::Settle {
                (1. - (slot.since.elapsed().as_secs_f32() / TRAVEL.as_secs_f32()).min(1.)).powi(3)
            } else {
                1.
            };
            return (
                x + grid.displacement.0 * amount,
                y + grid.displacement.1 * amount,
            );
        }
        let fraction = slot.offset(Instant::now()) / grid.step;
        let (sx, sy) = grid.point(n);
        let other = if fraction < 0. {
            n.saturating_sub(1)
        } else {
            n + 1
        };
        let (tx, ty) = grid.point(other);
        (
            x + (tx - sx) * fraction.abs(),
            y + (ty - sy) * fraction.abs(),
        )
    }
    pub(crate) unsafe fn paint_drag_surface(
        &self,
        row: Row,
        area: windows::Win32::Graphics::Direct2D::Common::D2D_RECT_F,
        radius: f32,
        fill: u32,
        edge: u32,
    ) {
        if matches!(row, Row::Tab(i) if self.tabs.get(i).is_some_and(|t| self.selected_tabs.contains(&t.id)))
        {
            self.graphics.border(
                area,
                radius,
                components::Palette::new(self.preferences.dark).accent,
                1.,
            );
        }
        if let (Row::Tab(i), Some((id, after))) =
            (row, self.batch_drag.as_ref().and_then(|b| b.marker))
        {
            if self.tabs[i].id == id {
                let marker = if self.preferences.horizontal {
                    let x = if after { area.right - 2. } else { area.left };
                    rect(x, area.top + 3., x + 2., area.bottom - 3.)
                } else {
                    let y = if after { area.bottom - 2. } else { area.top };
                    rect(area.left + 4., y, area.right - 4., y + 2.)
                };
                self.graphics.panel(
                    marker,
                    1.,
                    components::Palette::new(self.preferences.dark).accent,
                    1.,
                );
            }
        }
        if self.lifted_row(row) {
            self.graphics.panel(area, radius, fill, 1.);
            self.graphics.border(area, radius, edge, 0.35);
        }
    }

    pub(crate) fn lifted_tab(&self) -> Option<u64> {
        self.tab_drag
            .as_ref()
            .filter(|g| g.phase != Phase::Press)
            .map(|g| g.slots[g.source].id)
    }
    pub(crate) fn lifted_row(&self, row: Row) -> bool {
        matches!(row, Row::Tab(i) if Some(self.tabs[i].id) == self.lifted_tab())
    }
    pub(crate) fn tab_in_drag_card(&self, row: Row) -> bool {
        self.tab_drag.as_ref().is_some_and(|g| g.card.is_some()) && self.lifted_row(row)
    }
    pub(crate) fn drag_position(&self, row: Row, coord: f32) -> f32 {
        if !self.preferences.horizontal {
            if let Some(cell) = self.preview_row(row) {
                return cell.y;
            }
        }
        let Some(g) = &self.tab_drag else {
            return coord;
        };
        let Row::Tab(i) = row else { return coord };
        let Some(n) = g.slots.iter().position(|slot| slot.id == self.tabs[i].id) else {
            return coord;
        };
        let slot = &g.slots[n];
        let shift = if g.grid.is_none() && g.phase == Phase::Drag {
            g.slots[g.destination(n)].start - slot.start
        } else {
            0.
        };
        coord + slot.offset(Instant::now()) - shift
    }

    // Move the floating card across the strip with the pointer without shifting its drop slot.
    pub(crate) unsafe fn lift_tab_paint(&self, id: u64) -> Option<windows_numerics::Matrix3x2> {
        let g = self.tab_drag.as_ref()?;
        if g.header.is_some() || self.lifted_tab() != Some(id) || g.lift == 0. {
            return None;
        }
        let lift = if g.phase == Phase::Settle {
            let t =
                (g.slots[g.source].since.elapsed().as_secs_f32() / TRAVEL.as_secs_f32()).min(1.);
            g.lift * (1. - t).powi(3)
        } else {
            g.lift
        };
        let mut prior = windows_numerics::Matrix3x2::identity();
        self.graphics.context.GetTransform(&mut prior);
        let mut transform = prior;
        if g.horizontal {
            transform.M32 += lift;
        } else {
            transform.M31 += lift;
        }
        self.graphics.context.SetTransform(&transform);
        Some(prior)
    }
    fn batch_target(&self, pins: bool, x: f32, y: f32) -> Option<BatchTarget<'_>> {
        if x < 0. || x >= self.width || y < 0. || y >= self.height {
            return None;
        }
        let hit = self.hit(x, y);
        if pins && (1000..3000).contains(&hit) {
            let index = (hit % 1000) as usize;
            let id = self.tabs.get(index)?.id;
            if self.selected_tabs.contains(&id) {
                return None;
            }
            let folder = self.pin_folder_target(index)?;
            let horizontal = self.preferences.horizontal;
            let (_, start, size) = self
                .visible_drag_slots(&self.sidebar_rows(), self.tab_offset)
                .into_iter()
                .find(|(row, _, _)| *row == Row::Tab(index))?;
            let after = (if horizontal { x } else { y }) >= start + size / 2.;
            return Some(BatchTarget {
                hit: 1000 + index as i32,
                destination: folder,
                anchor: Some((id, after)),
            });
        }
        let destination = match hit {
            20000..=29999 if pins => self.drop_folder_id((hit - 20000) as usize),
            5000..=5999 if !pins => self.tabs.get((hit - 5000) as usize)?.group.as_ref(),
            1000..=1999 if !pins => self.tabs.get((hit - 1000) as usize)?.group.as_ref(),
            _ => None,
        }?;
        Some(BatchTarget {
            hit,
            destination,
            anchor: None,
        })
    }
    pub(crate) unsafe fn track_tab_drag(&mut self, x: f32, y: f32) -> bool {
        if let Some(batch) = &mut self.batch_drag {
            batch.moving |= (x - batch.start.0).hypot(y - batch.start.1) >= 4.;
            if !batch.moving {
                return false;
            }
            let pins = batch.pins;
            let (target, marker) = self
                .batch_target(pins, x, y)
                .map_or((-1, None), |target| (target.hit, target.anchor));
            let changed = self.batch_drag.as_ref().is_some_and(|b| b.marker != marker);
            if let Some(batch) = &mut self.batch_drag {
                batch.marker = marker;
            }
            SetCursor(if target < 0 {
                LoadCursorW(None, IDC_NO).ok()
            } else {
                sidebar_resize::hand_cursor(true)
            });
            if self.hover != target || changed {
                self.hover = target;
                self.invalidate();
            }
            return true;
        }
        if !self.tab_drag_capturing() {
            return false;
        }
        let motion = self.chrome_motion();
        let outside = x < 0. || x >= self.width || y < 0. || y >= self.height;
        let threshold = snap_distance(self.visual.on(visual_settings::Item::FirmDetach));
        let beyond = (-x).max(x - self.width).max(-y).max(y - self.height);
        let distance = if self.preferences.horizontal {
            (-y).max(y - self.page_top())
        } else {
            let local = self.distance_from_column_edge(x);
            (-local).max(local - self.side_width())
        };
        let in_strip = if self.preferences.horizontal {
            (0. ..self.page_top()).contains(&y)
        } else {
            (0. ..self.side_width()).contains(&self.distance_from_column_edge(x))
        };
        let size = (self.width, self.base_page_top());
        if self
            .tab_drag
            .as_ref()
            .and_then(|g| g.header.as_ref())
            .is_some_and(|h| h.size != size)
        {
            let mut g = self.tab_drag.take().unwrap();
            self.sync_header_grab(&mut g, self.tab_offset);
            self.tab_drag = Some(g);
        }
        let Some(g) = &mut self.tab_drag else {
            return false;
        };
        let first = g.phase == Phase::Press;
        let across = if g.horizontal { y } else { x };
        let pull = across - g.across_anchor;
        // A drag straight out of a row has no movement along its sorting axis.
        if first && ((outside && (x - g.press.0).hypot(y - g.press.1) >= 4.) || pull.abs() >= 8.) {
            g.phase = Phase::Drag;
        }
        if !g.pointer(x, y, Instant::now(), motion) {
            return false;
        }
        g.lift = if motion { resisted(pull) } else { 0. };
        if !outside && in_strip {
            g.card = None;
        } else if distance.max(beyond) >= threshold
            && g.card.is_none()
            && self.test_session.is_none()
        {
            let id = g.slots[g.source].id;
            if let Some(tab) = self.tabs.iter().find(|t| t.id == id) {
                let slot = &g.slots[g.source];
                let correction = if motion {
                    let (dx, dy) = if let Some(grid) = &g.grid {
                        grid.displacement
                    } else if let Some(h) = &g.header {
                        let (hx, hy) = h.held(g.mouse);
                        (
                            hx - h.grip_offset.0 - g.press.0,
                            hy - h.grip_offset.1 - g.press.1,
                        )
                    } else if g.horizontal {
                        (slot.offset(Instant::now()), g.lift)
                    } else {
                        (g.lift, slot.offset(Instant::now()))
                    };
                    (g.press.0 + dx - x, g.press.1 + dy - y)
                } else {
                    (0., 0.)
                };
                g.card = crate::drag_card::Card::new(
                    self.hwnd,
                    &tab.title,
                    &tab.monogram(),
                    favicon::list_icon(
                        &self.library,
                        tab.history_store.get(),
                        &tab.url,
                        self.preferences.dark,
                        (16. * self.scale).round() as i32,
                    ),
                    native_bubbles::palette(),
                    correction,
                )
                .ok();
            }
        }
        if !in_strip {
            g.edge = 0;
        }
        let start_timer = !g.ticking && (motion || g.edge != 0 || g.card.is_some());
        g.ticking |= start_timer;
        let source_id = g.slots[g.source].id;
        let mut contact = g.contact.take();
        let mut worker = g.worker.take();
        let mut screen = POINT {
            x: (x * self.scale).round() as i32,
            y: (y * self.scale).round() as i32,
        };
        let peer =
            if self.test_session.is_none() && ClientToScreen(self.hwnd, &mut screen).as_bool() {
                tab_drop::target(self.hwnd, screen)
            } else {
                None
            };
        if contact.as_ref().map(|c| c.window()) != peer {
            if contact.as_ref().is_some_and(|c| c.blocked()) {
                let _ = SetCursor(LoadCursorW(None, IDC_ARROW).ok());
            }
            contact.take();
            contact = peer.and_then(|hwnd| {
                if worker.is_none() {
                    worker = tab_drop::preview_worker(self);
                }
                drop_preview::Contact::start(self, hwnd, source_id, worker.as_ref()?)
            });
        }
        if let Some(c) = &mut contact {
            c.point(screen);
        }
        let g = self.tab_drag.as_mut().unwrap();
        let was_ticking = g.ticking;
        let send_frame = contact.is_some() && !was_ticking;
        g.ticking |= send_frame;
        if let Some(card) = g.card.as_mut() {
            card.notice(contact.as_ref().and_then(|c| c.notice()));
        }
        g.worker = worker;
        g.contact = contact;
        if first {
            self.hide_glance();
            let _ = SetFocus(Some(self.hwnd));
        }
        if start_timer || send_frame {
            SetTimer(Some(self.hwnd), TIMER, 16, None);
        }
        self.invalidate();
        true
    }
    pub(super) unsafe fn contact_reply(&mut self, msg: u32, ticket: usize, l: LPARAM) {
        if let Some(g) = self.tab_drag.as_mut() {
            if let Some(c) = g.contact.as_mut() {
                c.update(msg, ticket, l);
                if let Some(card) = &mut g.card {
                    card.notice(c.notice());
                }
                if GetCapture() == self.hwnd {
                    let _ = SetCursor(
                        LoadCursorW(None, if c.blocked() { IDC_NO } else { IDC_ARROW }).ok(),
                    );
                }
                if !g.ticking {
                    SetTimer(Some(self.hwnd), TIMER, 16, None);
                    g.ticking = true;
                }
            }
        }
    }
    pub(super) fn drag_blocked(&self) -> bool {
        self.tab_drag
            .as_ref()
            .and_then(|g| g.contact.as_ref())
            .is_some_and(|c| c.blocked())
    }
    pub(crate) unsafe fn finish_tab_drag(&mut self, x: f32, y: f32) -> Result<bool> {
        if let Some(batch) = self.batch_drag.take() {
            if !batch.moving {
                return Ok(false);
            }
            self.hover = -1;
            if batch.space == self.spaces.id {
                if let Some(target) = self.batch_target(batch.pins, x, y) {
                    let destination = target.destination.to_owned();
                    let anchor = target.anchor;
                    if batch.pins {
                        self.place_selected_pins(&batch.ids, Some(&destination), None, anchor)?;
                    } else {
                        self.group_selected_tabs(&batch.ids, &destination)?;
                    }
                }
            }
            return Ok(true);
        }
        let outside = x < 0. || x >= self.width || y < 0. || y >= self.height;
        if outside && self.tab_drag_capturing() {
            self.track_tab_drag(x, y);
        }
        let Some(mut g) = self.tab_drag.take() else {
            return Ok(false);
        };
        if g.phase != Phase::Drag {
            return Ok(false);
        }
        let mut release = POINT {
            x: (x * self.scale).round() as i32,
            y: (y * self.scale).round() as i32,
        };
        let peer =
            if self.test_session.is_none() && ClientToScreen(self.hwnd, &mut release).as_bool() {
                tab_drop::target(self.hwnd, release)
            } else {
                None
            };
        if (outside || peer.is_some()) && g.card.is_some() && self.test_session.is_none() {
            self.tab_offset = g.original_offset;
            let id = g.slots[g.source].id;
            let _ = KillTimer(Some(self.hwnd), TIMER);
            self.invalidate();
            if let Some(contact) = g.contact.as_mut().filter(|c| Some(c.window()) == peer) {
                if contact.blocked() {
                    let _ = SetCursor(LoadCursorW(None, IDC_ARROW).ok());
                    self.status = contact.notice().unwrap_or("Window unavailable").into();
                    return Ok(true);
                }
                contact.released();
                if self.chrome_motion() {
                    if let (Some(card), Some(center)) = (&mut g.card, contact.anchor) {
                        card.land(center);
                    }
                }
            }
            self.detach_at(id, x, y, peer, g.card.take().map(|card| (card, g.grip)))?;
            return Ok(true);
        }
        g.card = None;
        let now = Instant::now();
        let inside = if let Some(h) = &g.header {
            h.contains(x, y)
        } else if let Some(grid) = &g.grid {
            let col = ((x - grid.left) / grid.step).floor() as isize;
            let row = ((y - grid.top) / grid.step).floor() as isize;
            col >= 0
                && col < grid.columns as isize
                && row >= 0
                && (row as usize * grid.columns + col as usize) < g.slots.len()
        } else if g.horizontal {
            (0. ..self.page_top()).contains(&y)
        } else {
            (0. ..self.side_width()).contains(&self.distance_from_column_edge(x))
        };
        let axis = if g.horizontal { x } else { y };
        let inside = inside
            && (g.header.is_some()
                || g.grid.is_some()
                || ((g.viewport.0..g.viewport.1).contains(&axis)
                    && (g.slots[0].start
                        ..g.slots.last().unwrap().start + g.slots.last().unwrap().width)
                        .contains(&axis)));
        g.pointer(x, y, now, self.chrome_motion());
        let source = self.tabs.iter().position(|t| t.id == g.slots[g.source].id);
        let target = self.tabs.iter().position(|t| t.id == g.slots[g.target].id);
        let mut moved = false;
        if let (Some(a), Some(b)) = (source, target) {
            if inside && a != b && self.same_drag_section(&self.tabs[a], &self.tabs[b]) {
                let offset = self.tab_offset;
                self.move_tab_to_row(a, b)?;
                self.tab_offset = offset;
                moved = true;
            }
        }
        let scrolled = self.tab_offset != g.original_offset;
        if !inside {
            self.tab_offset = g.original_offset;
        }
        if self.chrome_motion() && (inside || !scrolled) {
            g.settle(moved, now);
            g.ticking = true;
            self.tab_drag = Some(g);
            SetTimer(Some(self.hwnd), TIMER, 16, None);
        }
        Ok(true)
    }
    pub(crate) unsafe fn tab_drag_tick(&mut self) {
        let now = Instant::now();
        self.autoscroll_drag(now);
        if let Some(c) = self.tab_drag.as_mut().and_then(|g| g.contact.as_mut()) {
            c.flush();
        }
        let animating = self.tab_drag.as_ref().is_some_and(|g| {
            let spring = g.card.as_ref().is_some_and(|card| {
                card.follow(self.hwnd, self.scale, g.mouse, g.grip);
                card.settling()
            });
            spring
                || g.header
                    .as_ref()
                    .is_some_and(|h| h.motion && now.duration_since(h.changed) < TRAVEL)
                || (g.phase == Phase::Drag && g.edge != 0)
                || (g.phase == Phase::Settle
                    && g.lift != 0.
                    && now.duration_since(g.slots[g.source].since) < TRAVEL)
                || g.slots
                    .iter()
                    .any(|s| s.from != s.to && now.duration_since(s.since) < TRAVEL)
        });
        if !animating {
            let _ = KillTimer(Some(self.hwnd), TIMER);
            if let Some(g) = self.tab_drag.as_mut() {
                g.ticking = false;
            }
            if self
                .tab_drag
                .as_ref()
                .is_some_and(|g| g.phase == Phase::Settle)
            {
                self.tab_drag = None;
            }
        }
        self.invalidate();
    }
    pub(crate) fn tab_drag_capturing(&self) -> bool {
        self.batch_drag.is_some()
            || self
                .tab_drag
                .as_ref()
                .is_some_and(|g| g.phase != Phase::Settle)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn wrapped_header() -> HeaderDrag {
        let now = Instant::now();
        HeaderDrag {
            cells: [
                (76., 12., 60.),
                (136., 12., 124.),
                (76., 44., 80.),
                (156., 44., 130.),
            ]
            .into_iter()
            .enumerate()
            .map(|(index, (x, y, width))| HeaderCell {
                index,
                x,
                y,
                width,
                lane_end: index % 2 == 1,
                bounds: if y == 12. { (76., 300.) } else { (8., 460.) },
            })
            .collect(),
            visible: (0, 3),
            viewport: (76., 300.),
            grip_offset: (-20., -14.),
            held_width: 60.,
            compact_inset: 0.,
            size: (500., 84.),
            wrap: true,
            changed: now,
            motion: true,
            drawn: Default::default(),
        }
    }

    #[test]
    fn unequal_tab_centers_and_rows_choose_the_drop_target() {
        let mut h = wrapped_header();
        assert_eq!(h.target(197., 24., 0, 0), 0);
        assert_eq!(h.target(199., 24., 0, 0), 1);
        assert_eq!(h.target(196., 24., 0, 1), 1);
        assert_eq!(h.target(191., 24., 0, 1), 0);
        assert_eq!(h.target(140., 56., 0, 1), 2);
        assert_eq!(h.target(140., 24., 3, 3), 1);
        h.compact_inset = 8.;
        assert_eq!(h.target(240., 38., 0, 0), 3);
        assert!(h.contains(90., 38.));
        assert!(h.contains(300., 38.));
        assert!(!h.contains(461., 38.));
        assert_eq!(h.held((30., 52.)).0, 10.);
    }
    #[test]
    fn animated_header_reflow_is_continuous_in_both_axes() {
        let now = Instant::now();
        let mut travel = Travel {
            from: (150., 12.),
            to: (150., 12.),
            since: now,
        };
        assert_eq!(travel.go((76., 44.), now, true), (150., 12.));
        let mid = now + TRAVEL / 2;
        let p = travel.sample(mid);
        assert!(p.0 < 150. && p.0 > 76. && p.1 > 12. && p.1 < 44.);
        assert_eq!(travel.go((150., 12.), mid, true), p);
        assert_eq!(travel.go((80., 76.), mid, false), (80., 76.));
    }
    #[test]
    fn pulling_away_from_the_strip_has_progressively_less_travel() {
        assert_eq!(resisted(0.), 0.);
        assert_eq!(resisted(-25.), -resisted(25.));
        let first = resisted(8.);
        let second = resisted(16.) - first;
        let third = resisted(24.) - resisted(16.);
        assert!(first > second && second > third && third > 0.);
        assert!(resisted(10_000.) < 14.);
    }

    fn strip(now: Instant) -> Gesture {
        Gesture {
            press: (50., 0.),
            card: None,
            contact: None,
            worker: None,
            grip: 50.,
            grid: None,
            header: None,
            viewport: (0., 300.),
            original_offset: 0,
            mouse: (50., 0.),
            edge: 0,
            next_scroll: now,
            ticking: false,
            slots: (0..3)
                .map(|index| Slot {
                    id: index,
                    start: index as f32 * 100.,
                    width: 100.,
                    from: 0.,
                    to: 0.,
                    since: now,
                })
                .collect(),
            source: 0,
            target: 0,
            anchor: 50.,
            across_anchor: 0.,
            lift: 0.,
            horizontal: true,
            phase: Phase::Press,
        }
    }

    #[test]
    fn crossed_midpoint_opens_slot_and_reversal_continues_from_current_frame() {
        let now = Instant::now();
        let mut g = strip(now);
        assert!(!g.update(53., now, true));
        assert!(g.update(149., now, true));
        assert_eq!(g.target, 0);
        assert_eq!(g.slots[1].to, 0.);
        g.update(151., now, true);
        assert_eq!(g.target, 1);
        assert_eq!(g.slots[1].offset(now), 0.);
        let half = now + TRAVEL / 2;
        let frame = g.slots[1].offset(half);
        assert!((-100. ..0.).contains(&frame));
        g.update(149., half, true);
        assert_eq!(g.target, 1);
        g.update(145., half, true);
        assert_eq!(g.slots[1].offset(half), frame);
        assert_eq!(g.slots[1].offset(half + TRAVEL), 0.);
    }

    #[test]
    fn release_keeps_positions_continuous_and_reduced_motion_swaps_immediately() {
        let now = Instant::now();
        let mut g = strip(now);
        g.update(251., now, false);
        assert_eq!(g.target, 2);
        assert_eq!(g.slots[1].offset(now), -100.);
        assert_eq!(g.slots[2].offset(now), -100.);
        g.update(175., now, true);
        let tick = now + TRAVEL / 3;
        let drawn: Vec<_> = g.slots.iter().map(|s| s.start + s.offset(tick)).collect();
        g.settle(true, tick);
        for (i, slot) in g.slots.iter().enumerate() {
            let new = g.slots[g.destination(i)].start;
            assert!((new + slot.offset(tick) - drawn[i]).abs() < 0.001);
            assert_eq!(slot.offset(tick + TRAVEL), 0.);
        }
    }
}
