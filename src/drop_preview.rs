use crate::*;
use serde::{Deserialize, Serialize};
use std::time::{Duration, Instant};

pub(super) const OFFER: usize = 0x534c5450;
pub(super) const MOVE: u32 = WM_APP + 91;
pub(super) const LEAVE: u32 = WM_APP + 92;
pub(super) const RELEASE: u32 = WM_APP + 93;
pub(super) const REPLY: u32 = WM_APP + 94;
pub(super) const ANCHOR: u32 = WM_APP + 95;
pub(super) const FULL: usize = 2;
pub(super) const SCOPE: usize = 3;
const EXISTING: usize = 4;
pub(super) unsafe fn current_contact(hwnd: HWND, ticket: usize) -> bool {
    ticket != 0 && GetPropW(hwnd, w!("Silune.TabDrag.Contact")).0 as usize == ticket
}

pub(super) const TIMER: usize = 0x763;
const TRAVEL: Duration = Duration::from_millis(150);

#[derive(Serialize, Deserialize)]
pub(super) struct Hint {
    pub(super) owner: usize,
    pub(super) ticket: usize,
    pinned: bool,
    #[serde(default)]
    width: Option<f32>,
    group: Option<String>,
    space: i64,
    pin: Option<i64>,
    twin: Option<i64>,
}

pub(super) struct Contact {
    hwnd: HWND,
    owner: HWND,
    ticket: usize,
    reply: Option<usize>,
    latest: Option<LPARAM>,
    sent: Option<LPARAM>,
    pub anchor: Option<POINT>,
    released: bool,
}
impl Contact {
    pub(super) unsafe fn start(
        app: &App,
        hwnd: HWND,
        id: u64,
        worker: &std::sync::mpsc::Sender<tab_drop::Offer>,
    ) -> Option<Self> {
        let i = app.tabs.iter().position(|t| t.id == id)?;
        let tab = &app.tabs[i];
        let ticket = CoCreateGuid().ok()?.to_u128() as usize | 1;
        let contact = Self {
            hwnd,
            owner: app.hwnd,
            ticket,
            reply: None,
            latest: None,
            sent: None,
            anchor: None,
            released: false,
        };
        SetPropW(
            app.hwnd,
            w!("Silune.TabDrag.Contact"),
            Some(HANDLE(ticket as _)),
        )
        .ok()?;
        let hint = Hint {
            owner: app.hwnd.0 as usize,
            ticket,
            pinned: tab.pinned,
            width: Some(app.strip_row_width(Row::Tab(i), tab.pinned)),
            group: tab.group.clone(),
            space: app.spaces.id,
            pin: tab.pin_id,
            twin: tab.twin.as_ref().map(|t| t.id),
        };
        worker
            .send(tab_drop::Offer {
                hwnd: hwnd.0 as usize,
                hint,
                scope: tab_drop::scope(app, hwnd.0 as usize),
            })
            .ok()?;
        Some(contact)
    }
    pub(super) fn window(&self) -> HWND {
        self.hwnd
    }
    pub(super) unsafe fn update(&mut self, msg: u32, ticket: usize, data: LPARAM) {
        if self.ticket != ticket {
            return;
        }
        if msg == REPLY {
            self.reply = Some(data.0 as usize);
        } else {
            let mut p = POINT {
                x: data.0 as i16 as i32,
                y: (data.0 >> 16) as i16 as i32,
            };
            if ClientToScreen(self.hwnd, &mut p).as_bool() {
                self.anchor = Some(p);
            }
        }
    }
    pub(super) fn notice(&self) -> Option<&'static str> {
        match self.reply {
            Some(FULL) => Some("Window is full"),
            Some(SCOPE) => Some("Different profile or session"),
            Some(0) => Some("Window busy"),
            Some(EXISTING) => Some("Switch to existing tab"),
            _ => None,
        }
    }
    pub(super) fn blocked(&self) -> bool {
        matches!(self.reply, Some(FULL | SCOPE))
    }
    pub(super) unsafe fn point(&mut self, mut point: POINT) {
        if ScreenToClient(self.hwnd, &mut point).as_bool() {
            self.latest = Some(pack_point(point));
        }
    }
    pub(super) unsafe fn flush(&mut self) {
        if matches!(self.reply, Some(1 | EXISTING)) && self.sent != self.latest {
            if let Some(p) = self.latest {
                let _ = PostMessageW(Some(self.hwnd), MOVE, WPARAM(self.ticket), p);
            }
            self.sent = self.latest;
        }
    }
    pub(super) unsafe fn released(&mut self) {
        self.flush();
        self.released = true;
    }
}
fn pack_point(p: POINT) -> LPARAM {
    LPARAM(((p.x as u16 as u32) | ((p.y as u16 as u32) << 16)) as isize)
}
impl Drop for Contact {
    fn drop(&mut self) {
        unsafe {
            if current_contact(self.owner, self.ticket) {
                let _ = RemovePropW(self.owner, w!("Silune.TabDrag.Contact"));
            }
            let _ = PostMessageW(
                Some(self.hwnd),
                if self.released { RELEASE } else { LEAVE },
                WPARAM(self.ticket),
                LPARAM(0),
            );
        }
    }
}
#[derive(Clone, Copy, PartialEq)]
enum Key {
    Row(Row),
    Add,
    Gap,
}
#[derive(Clone, Copy, Default, PartialEq)]
pub(super) struct Cell {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}
impl Cell {
    fn new(x: f32, y: f32, w: f32, h: f32) -> Self {
        Self { x, y, w, h }
    }
    fn mix(self, b: Self, t: f32) -> Self {
        let f = |a: f32, b: f32| a + (b - a) * t;
        Self::new(
            f(self.x, b.x),
            f(self.y, b.y),
            f(self.w, b.w),
            f(self.h, b.h),
        )
    }
    fn closed(mut self, horizontal: bool) -> Self {
        if horizontal {
            self.w = 0.
        } else {
            self.h = 0.
        }
        self
    }
}
#[derive(Default, Clone, PartialEq)]
struct Frame(Vec<(Key, Cell)>);
impl Frame {
    fn get(&self, k: Key) -> Option<Cell> {
        self.0.iter().find(|(key, _)| *key == k).map(|(_, c)| *c)
    }
}

pub(super) struct Preview {
    hint: Hint,
    before: Frame,
    after: Frame,
    since: Instant,
    horizontal: bool,
    index: Option<usize>,
    reused: Option<u64>,
    direction: i8,
    closing: bool,
    release: Option<Instant>,
    original_offset: usize,
    screen: Option<POINT>,
    settled: bool,
}
impl Preview {
    fn fraction(&self) -> f32 {
        1. - (1. - (self.since.elapsed().as_secs_f32() / TRAVEL.as_secs_f32()).min(1.)).powi(3)
    }
    fn sample(&self, key: Key) -> Option<Cell> {
        let a = self.before.get(key);
        let b = self.after.get(key);
        let anchor = b.or(a)?;
        Some(a.unwrap_or_else(|| anchor.closed(self.horizontal)).mix(
            b.unwrap_or_else(|| anchor.closed(self.horizontal)),
            self.fraction(),
        ))
    }
    fn animate(&mut self, next: Frame, index: Option<usize>, motion: bool) {
        let mut current = Frame::default();
        for (key, _) in self.before.0.iter().chain(&self.after.0) {
            if current.get(*key).is_none() {
                if let Some(c) = self.sample(*key) {
                    current.0.push((*key, c));
                }
            }
        }
        self.before = current;
        self.after = next;
        self.index = index;
        self.since = if motion {
            Instant::now()
        } else {
            Instant::now() - TRAVEL
        };
    }
}

impl App {
    // Use the same group order, widths, pin grid and scroll offset as the real insertion.
    // The incoming row exists only in these paint coordinates.
    fn drop_frame(&self, hint: &Hint, at: Option<usize>) -> Frame {
        let n = self.tabs.len();
        let virtual_row = Row::Tab(n);
        let mut rows = self.project_rows(at.map(|i| (i, hint.pinned, hint.group.as_deref())));
        let mut frame = Frame::default();
        let mut push = |row: Row, c: Cell| {
            frame.0.push((
                if row == virtual_row {
                    Key::Gap
                } else {
                    Key::Row(row)
                },
                c,
            ))
        };
        if self.preferences.horizontal {
            let layout = self.project_strip_layout(&rows, self.tab_offset, hint.pinned, hint.width);
            for slot in layout.slots {
                push(slot.row, Cell::new(slot.x, slot.y, slot.w, 28.));
            }
            frame
                .0
                .push((Key::Add, Cell::new(layout.add.0, layout.add.1, 32., 28.)));
            return frame;
        }
        let mut pins = self.pins();
        if let Some(index) = at.filter(|_| hint.pinned) {
            let i = pins.partition_point(|p| *p < index);
            pins.insert(i, n);
        }
        let (x, top, step, width, height) = if self.icon_column() {
            rows.splice(0..0, pins.into_iter().map(Row::Tab));
            (10., self.rail_tabs_top(), 36., 32., 32.)
        } else {
            let step = self.pin_size() + 4.;
            let cols = self.pin_columns();
            for (k, i) in pins.iter().enumerate() {
                push(
                    Row::Tab(*i),
                    Cell::new(
                        10. + (k % cols) as f32 * step,
                        self.pins_top() + (k / cols) as f32 * step,
                        self.pin_size(),
                        self.pin_size(),
                    ),
                );
            }
            (
                10.,
                self.pins_top() + pins.len().div_ceil(cols) as f32 * step,
                self.row_step(),
                self.side_width() - 20.,
                self.row_step() - 2.,
            )
        };
        let mut end = top;
        let cap = self.capacity();
        for row in rows.into_iter().skip(self.tab_offset).take(cap) {
            push(row, Cell::new(x, end, width, height));
            end += step;
        }
        frame.0.push((Key::Add, Cell::new(x, end, width, height)));
        frame
    }
    pub(super) fn preview_row(&self, row: Row) -> Option<Cell> {
        self.incoming.as_ref()?.sample(Key::Row(row))
    }
    pub(super) fn preview_add(&self) -> Option<Cell> {
        self.incoming.as_ref()?.sample(Key::Add)
    }
    pub(super) unsafe fn paint_incoming_gap(&self, ink: u32) {
        let Some(p) = self.incoming.as_ref() else {
            return;
        };
        let cell = p.sample(self.highlight_key(p.reused));
        let Some(c) = cell else {
            return;
        };
        if c.w < 4. || c.h < 4. {
            return;
        }
        let x = c.x
            + if self.preferences.horizontal {
                0.
            } else {
                self.column_origin()
            };
        let r = rect(x + 1., c.y + 1., x + c.w - 2., c.y + c.h - 1.);
        self.graphics.panel(r, components::SMALL_RADIUS, ink, 0.075);
        self.graphics.border(r, components::SMALL_RADIUS, ink, 0.34);
    }
    pub(super) unsafe fn begin_peer_preview(&mut self, hint: Hint) -> usize {
        if self.tab_drag_capturing()
            || !quit::is_peer(HWND(hint.owner as _))
            || !current_contact(HWND(hint.owner as _), hint.ticket)
        {
            return 0;
        }
        let reused = if self.private_folder.is_none() && hint.space == self.spaces.id {
            self.tabs
                .iter()
                .find(|t| {
                    hint.pin.is_some() && hint.pin == t.pin_id
                        || hint.twin.is_some() && hint.twin == t.twin.as_ref().map(|s| s.id)
                })
                .map(|t| t.id)
        } else {
            None
        };
        if self.tabs.len() >= 32 && reused.is_none() {
            return FULL;
        }
        self.clear_peer_preview();
        let original_offset = self.tab_offset;
        let key = self.highlight_key(reused);
        let mut frame = self.drop_frame(&hint, None);
        if reused.is_some() && frame.get(key).is_none() {
            if let Some(visible) = self.reveal_drop_cell(&hint, None, key) {
                frame = visible;
            }
        }
        self.incoming = Some(Preview {
            hint,
            before: frame.clone(),
            after: frame,
            since: Instant::now() - TRAVEL,
            horizontal: self.preferences.horizontal,
            index: None,
            reused,
            direction: 0,
            closing: false,
            release: None,
            original_offset,
            screen: None,
            settled: true,
        });
        SetTimer(Some(self.hwnd), TIMER, 200, None);
        if reused.is_some() {
            self.invalidate();
            EXISTING
        } else {
            1
        }
    }
    pub(super) unsafe fn clear_peer_preview(&mut self) {
        if let Some(preview) = self.incoming.take() {
            self.tab_offset = preview.original_offset;
            let _ = KillTimer(Some(self.hwnd), TIMER);
            self.invalidate();
        }
    }
    fn highlight_key(&self, reused: Option<u64>) -> Key {
        let Some(i) = reused.and_then(|id| self.tabs.iter().position(|t| t.id == id)) else {
            return Key::Gap;
        };
        let t = &self.tabs[i];
        if !t.pinned {
            if let Some(group) = t.group.as_ref().filter(|g| self.spaces.folded.contains(*g)) {
                if let Some(header) = self
                    .tabs
                    .iter()
                    .position(|t| !t.pinned && t.group.as_ref() == Some(group))
                {
                    return Key::Row(Row::Group(header));
                }
            }
        }
        Key::Row(Row::Tab(i))
    }
    fn reveal_drop_cell(&mut self, hint: &Hint, at: Option<usize>, key: Key) -> Option<Frame> {
        let old = self.tab_offset;
        let limit = self.column_rows().len() + 2;
        for distance in 1..=limit {
            for offset in [
                old.checked_add(distance).filter(|n| *n <= limit),
                old.checked_sub(distance),
            ]
            .into_iter()
            .flatten()
            {
                self.tab_offset = offset;
                let frame = self.drop_frame(hint, at);
                if frame.get(key).is_some() {
                    return Some(frame);
                }
            }
        }
        self.tab_offset = old;
        None
    }
    unsafe fn stable_drop_index(&self, preview: &Preview, pt: POINT) -> usize {
        let candidate = self.incoming_index(pt, preview.hint.pinned);
        let (Some(old), Some(origin)) = (preview.index, preview.screen) else {
            return candidate;
        };
        if origin == pt {
            return old;
        }
        let sign = (candidate as isize - old as isize).signum() as i8;
        if sign != 0 && sign == -preview.direction {
            let margin = (4. * self.scale).ceil() as i32;
            let shifted = POINT {
                x: pt.x - (pt.x - origin.x).signum() * margin,
                y: pt.y - (pt.y - origin.y).signum() * margin,
            };
            if self.incoming_index(shifted, preview.hint.pinned) == old {
                return old;
            }
        }
        candidate
    }
    pub(super) unsafe fn received_index(&mut self, point: POINT, pinned: bool) -> usize {
        let index = self
            .incoming
            .as_ref()
            .filter(|p| !p.closing && p.hint.pinned == pinned)
            .map(|p| self.stable_drop_index(p, point))
            .unwrap_or_else(|| self.incoming_index(point, pinned))
            .min(self.tabs.len());
        self.clear_peer_preview();
        index
    }
    pub(super) unsafe fn peer_preview_message(&mut self, msg: u32, ticket: usize, l: LPARAM) {
        let Some(mut preview) = self.incoming.take() else {
            return;
        };
        if preview.hint.ticket == ticket && !preview.closing {
            if self.preferences.horizontal {
                match msg {
                    MOVE => self.track_strip_hover(
                        l.0 as i16 as f32 / self.scale,
                        (l.0 >> 16) as i16 as f32 / self.scale,
                    ),
                    LEAVE => self.track_strip_hover(-1., -1.),
                    _ => {}
                }
            }
            if msg == RELEASE {
                preview.release = Some(Instant::now());
            } else if preview.reused.is_some() {
                if msg == LEAVE {
                    self.tab_offset = preview.original_offset;
                    self.invalidate();
                    let _ = KillTimer(Some(self.hwnd), TIMER);
                    return;
                }
                self.send_anchor(&preview);
            } else {
                let at = if msg == LEAVE {
                    None
                } else {
                    let mut pt = POINT {
                        x: l.0 as i16 as i32,
                        y: (l.0 >> 16) as i16 as i32,
                    };
                    let _ = ClientToScreen(self.hwnd, &mut pt);
                    let index = self.stable_drop_index(&preview, pt);
                    if let Some(old) = preview.index.filter(|old| *old != index) {
                        preview.direction = (index as isize - old as isize).signum() as i8;
                    }
                    preview.screen = Some(pt);
                    Some(index)
                };
                if at != preview.index || msg == LEAVE {
                    if at.is_none() {
                        self.tab_offset = preview.original_offset;
                    }
                    let mut frame = self.drop_frame(&preview.hint, at);
                    if at.is_some() && frame.get(Key::Gap).is_none() {
                        if let Some(visible) = self.reveal_drop_cell(&preview.hint, at, Key::Gap) {
                            frame = visible;
                        }
                    }
                    preview.animate(frame, at, self.chrome_motion());
                    preview.settled = false;
                    preview.closing = msg == LEAVE;
                    if !preview.closing {
                        self.send_anchor(&preview);
                    }
                    SetTimer(Some(self.hwnd), TIMER, 16, None);
                    self.invalidate();
                }
            }
        }
        self.incoming = Some(preview);
    }
    unsafe fn send_anchor(&self, preview: &Preview) {
        let key = self.highlight_key(preview.reused);
        if let Some(c) = preview.after.get(key) {
            let x = c.x
                + 0.5 * c.w
                + if self.preferences.horizontal {
                    0.
                } else {
                    self.column_origin()
                };
            let center = POINT {
                x: (x * self.scale).round() as i32,
                y: ((c.y + 0.5 * c.h
                    - if self.preferences.horizontal
                        && self.visual.on(visual_settings::Item::Compact)
                    {
                        8.
                    } else {
                        0.
                    })
                    * self.scale)
                    .round() as i32,
            };
            let _ = PostMessageW(
                Some(HWND(preview.hint.owner as _)),
                ANCHOR,
                WPARAM(preview.hint.ticket),
                pack_point(center),
            );
        }
    }
    pub(super) unsafe fn refresh_peer_strip(&mut self) {
        let Some(mut preview) = self.incoming.take() else {
            return;
        };
        let frame = self.drop_frame(&preview.hint, preview.index);
        if !preview.closing && frame != preview.after {
            let index = preview.index;
            preview.animate(frame, index, self.chrome_motion());
            preview.settled = false;
            self.send_anchor(&preview);
            SetTimer(Some(self.hwnd), TIMER, 16, None);
            self.invalidate();
        }
        self.incoming = Some(preview);
    }
    pub(super) unsafe fn peer_preview_tick(&mut self) {
        let Some(p) = &mut self.incoming else { return };
        let finished = p.since.elapsed() >= TRAVEL;
        let abandoned = p
            .release
            .is_some_and(|t| t.elapsed() > Duration::from_secs(1))
            || !IsWindow(Some(HWND(p.hint.owner as _))).as_bool();
        if abandoned || finished && p.closing {
            self.clear_peer_preview();
        } else if !p.settled {
            p.settled = finished;
            self.invalidate();
            if finished {
                SetTimer(Some(self.hwnd), TIMER, 200, None);
            }
        }
    }
}
