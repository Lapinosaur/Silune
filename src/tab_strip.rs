//! Content-sized horizontal tab rows and their reversible reveal.
use crate::visual_settings::Item;
use crate::*;
use std::time::{Duration, Instant};
use windows::Win32::Graphics::Direct2D::Common::D2D_RECT_F;

pub(super) const ID: usize = 0x774;
pub(super) const HIT: i32 = 9471;
pub(super) const TIMER: usize = 0x775;
pub(super) const INPUT_CHANGED: u32 = WM_APP + 103;
const STEP: f32 = 32.;
const GRACE: Duration = Duration::from_millis(240);
const TRAVEL: f32 = 0.155;

#[derive(Clone, Copy)]
pub(super) struct Slot {
    pub row: Row,
    pub x: f32,
    pub y: f32,
    pub w: f32,
}

pub(super) struct Layout {
    pub slots: Vec<Slot>,
    pub add: (f32, f32),
    pub overflow: bool,
    pub toggle_x: f32,
    extra: f32,
    first_bounds: (f32, f32),
    second_right: f32,
}

impl Layout {
    pub(super) fn bounds(&self, y: f32) -> (f32, f32) {
        if y < 28. {
            self.first_bounds
        } else {
            (8., self.second_right)
        }
    }
}

#[derive(Default)]
pub(super) struct Wrap {
    pub extra: f32,
    pointer: bool,
    reconcile: Cell<bool>,
    from: f32,
    target: f32,
    since: Option<Instant>,
    leave: Option<Instant>,
}

impl App {
    fn strip_available(&self) -> bool {
        self.preferences.horizontal && !self.compact_header() && self.fullscreen_tab().is_none()
    }

    pub(super) fn strip_row_width(&self, row: Row, incoming_pinned: bool) -> f32 {
        let measure = |label: &str, size| {
            // Bound shaping work on untrusted document titles. The clipped width is capped below.
            let end = label
                .char_indices()
                .nth(160)
                .map_or(label.len(), |(i, _)| i);
            unsafe { self.graphics.label_width(&label[..end], size).ceil() }
        };
        match row {
            Row::Tab(i) => match self.tabs.get(i) {
                Some(tab) if tab.pinned => 32.,
                Some(tab) => (58. + measure(&self.row_label(tab), 12.5)).clamp(64., 212.),
                None if incoming_pinned => 32.,
                None => 116.,
            },
            Row::Group(i) => (29.
                + measure(
                    self.tabs
                        .get(i)
                        .and_then(|t| t.group.as_deref())
                        .unwrap_or(""),
                    12.,
                ))
            .clamp(48., 168.),
            Row::Folder(_) | Row::KeepLine => 32.,
        }
    }

    pub(super) fn strip_layout(
        &self,
        rows: &[Row],
        offset: usize,
        incoming_pinned: bool,
    ) -> Layout {
        self.project_strip_layout(rows, offset, incoming_pinned, None)
    }

    pub(super) fn project_strip_layout(
        &self,
        rows: &[Row],
        offset: usize,
        incoming_pinned: bool,
        incoming_width: Option<f32>,
    ) -> Layout {
        let nav = self.navigation_slots() as f32 * 26.;
        let nav_left = self.visual.on(Item::ToolbarLeft);
        let start = 76. + self.address_strip_width() + if nav_left { nav } else { 0. };
        let right = self.strip_buttons_start() - if nav_left { 0. } else { nav };
        let widths: Vec<f32> = rows
            .iter()
            .map(|&row| {
                if row == Row::Tab(self.tabs.len()) {
                    if let Some(w) = incoming_width {
                        return w.clamp(32., 212.);
                    }
                }
                self.strip_row_width(row, incoming_pinned)
            })
            .collect();
        let overflow = !rows.is_empty() && widths.iter().sum::<f32>() > right - start - 32.;
        let toggle_x = right - 26.;
        let end = if overflow { toggle_x } else { right };
        let mut slots = Vec::with_capacity(rows.len());
        let wrap = self.visual.on(Item::WrapRows);
        let limit = ((self.height - 140.).max(0.) / STEP).floor() * STEP;
        let (mut x, mut y, mut row_end) = (start, 12., end - 32.);
        let mut last_visible_end = (start.min(end - 32.), 12.);
        for (&row, &natural) in rows.iter().zip(&widths).skip(offset) {
            let row_start = if y == 12. { start } else { 8. };
            if x + natural > row_end && (x > row_start || row_end - x < 32.) {
                if !wrap || y + STEP - 12. > limit {
                    break;
                }
                y += STEP;
                x = 8.;
                row_end = self.width - 40.;
            }
            let w = natural.min((row_end - x).max(0.));
            if w < 4. {
                break;
            }
            if self.strip_row_visible(y) {
                slots.push(Slot { row, x, y, w });
                last_visible_end = (x + w, y);
            }
            x += w;
        }
        Layout {
            slots,
            add: last_visible_end,
            overflow,
            toggle_x,
            extra: y - 12.,
            first_bounds: (start, end - 32.),
            second_right: self.width - 40.,
        }
    }

    pub(super) fn strip_row_visible(&self, y: f32) -> bool {
        y == 12. || y < 40. + self.strip_wrap.extra
    }

    pub(super) fn strip_rect(&self, layout: &Layout) -> D2D_RECT_F {
        let y = if self.visual.on(Item::Compact) {
            4.
        } else {
            12.
        };
        rect(layout.toggle_x, y, layout.toggle_x + 26., y + 28.)
    }

    pub(super) unsafe fn layout_wrap_button(&self) {
        if self.strip_available()
            && !self.settings_open
            && !self.field_open
            && !self.workspace.cycle.visible
        {
            let layout = self.strip_layout(&self.sidebar_rows(), self.tab_offset, false);
            self.sync_wrap_button(&layout);
        } else {
            self.wrap_button.hide(self);
            self.schedule_wrap_layout(0.);
        }
    }

    pub(super) unsafe fn sync_wrap_button(&self, layout: &Layout) {
        let show = layout.overflow
            && !self.settings_open
            && !self.field_open
            && !self.workspace.cycle.visible;
        let on = self.visual.on(Item::WrapRows);
        if show {
            let label = if on {
                "Turn off tab wrapping (Shift+F6)"
            } else {
                "Turn on tab wrapping (Shift+F6)"
            };
            self.wrap_button
                .show_at(self, self.strip_rect(layout), label);
        } else {
            self.wrap_button.hide(self);
        }
        if !show || !on {
            self.schedule_wrap_layout(0.);
        } else if self.strip_wrap.pointer || GetFocus() == self.wrap_button.hwnd {
            self.schedule_wrap_layout(layout.extra);
        }
    }

    unsafe fn schedule_wrap_layout(&self, target: f32) {
        if self.strip_wrap.target != target && !self.strip_wrap.reconcile.replace(true) {
            let _ = PostMessageW(Some(self.hwnd), INPUT_CHANGED, WPARAM(0), LPARAM(0));
        }
    }

    pub(super) unsafe fn toggle_strip_wrap(&mut self) -> Result<()> {
        let on = !self.visual.on(Item::WrapRows);
        self.store_visual(&[(Item::WrapRows, i64::from(on))])?;
        self.update_strip_target();
        self.layout();
        self.invalidate();
        Ok(())
    }

    pub(super) unsafe fn track_strip_hover(&mut self, x: f32, y: f32) {
        let inside = self.strip_available()
            && (0. ..self.width).contains(&x)
            && (0. ..self.base_page_top()).contains(&y)
            && !self.settings_open
            && !self.field_open
            && !self.workspace.cycle.visible;
        if inside == self.strip_wrap.pointer {
            return;
        }
        self.strip_wrap.pointer = inside;
        self.update_strip_target();
    }

    pub(super) unsafe fn wrap_control_input(&mut self, msg: u32) {
        if msg == 0 {
            self.strip_wrap.reconcile.set(false);
        }
        if msg == WM_MOUSEMOVE {
            if self.strip_wrap.pointer {
                return;
            }
            self.strip_wrap.pointer = true;
        }
        if msg == WM_MOUSELEAVE {
            self.strip_wrap.pointer = false;
        }
        self.update_strip_target();
    }

    unsafe fn update_strip_target(&mut self) {
        let enabled = self.strip_available()
            && self.visual.on(Item::WrapRows)
            && !self.settings_open
            && !self.field_open
            && !self.workspace.cycle.visible;
        let want = enabled && (self.strip_wrap.pointer || GetFocus() == self.wrap_button.hwnd);
        let target = if want {
            self.strip_wrap.leave = None;
            let rows = self.sidebar_rows();
            let layout = self.strip_layout(&rows, self.tab_offset, false);
            if !layout.overflow {
                self.tab_offset = 0;
                0.
            } else {
                if self.strip_wrap.target == 0.
                    && self.strip_wrap.extra == 0.
                    && self.tab_offset > 0
                    && !self.tab_drag_capturing()
                {
                    self.tab_offset = 0;
                    self.strip_layout(&rows, 0, false).extra
                } else {
                    layout.extra
                }
            }
        } else if enabled && self.strip_wrap.target > 0. {
            let until = *self
                .strip_wrap
                .leave
                .get_or_insert_with(|| Instant::now() + GRACE);
            if Instant::now() < until {
                SetTimer(
                    Some(self.hwnd),
                    TIMER,
                    if self.strip_wrap.since.is_some() {
                        16
                    } else {
                        240
                    },
                    None,
                );
                return;
            }
            self.strip_wrap.leave = None;
            0.
        } else {
            self.strip_wrap.leave = None;
            0.
        };
        if self.strip_wrap.target == target {
            return;
        }
        let s = &mut self.strip_wrap;
        s.from = s.extra;
        s.target = target;
        s.since = Some(Instant::now());
        SetTimer(Some(self.hwnd), TIMER, 16, None);
        self.tick_strip_animation();
    }

    pub(super) unsafe fn tick_strip_wrap(&mut self) {
        if self.strip_wrap.leave.is_some_and(|at| Instant::now() >= at) {
            self.update_strip_target();
        }
        self.tick_strip_animation();
    }

    unsafe fn tick_strip_animation(&mut self) {
        if let Some(since) = self.strip_wrap.since {
            let t = if self.chrome_motion() {
                (since.elapsed().as_secs_f32() / TRAVEL).min(1.)
            } else {
                1.
            };
            let s = &mut self.strip_wrap;
            let was = s.extra;
            s.extra = s.from + (s.target - s.from) * (1. - (1. - t).powi(3));
            if t >= 1. {
                s.extra = s.target;
                s.since = None;
            }
            if (was - s.extra).abs() > 0.01 || t >= 1. {
                if t >= 1. && s.target == 0. {
                    self.reveal_active();
                }
                self.refresh_peer_strip();
                self.layout_viewport(true);
                self.invalidate();
            }
        }
        if self.strip_wrap.since.is_none() && self.strip_wrap.leave.is_none() {
            let _ = KillTimer(Some(self.hwnd), TIMER);
        }
    }
}

pub(super) fn available() -> bool {
    APP.with(|c| {
        c.try_borrow()
            .ok()
            .is_some_and(|a| a.as_ref().is_some_and(|app| app.wrap_button.visible()))
    })
}

pub(super) unsafe fn handle_key(msg: &MSG) -> bool {
    APP.with(|c| {
        let Ok(mut state) = c.try_borrow_mut() else {
            return false;
        };
        let Some(app) = state.as_mut() else {
            return false;
        };
        if msg.hwnd != app.wrap_button.hwnd || !app.wrap_button.visible() {
            return false;
        }
        match VIRTUAL_KEY(msg.wParam.0 as u16) {
            VK_RETURN => emit(app.hwnd, Event::Action(Action::ToggleTabWrap)),
            VK_LEFT | VK_RIGHT => {
                if !app.tabs.is_empty() {
                    let direction = if msg.wParam.0 == VK_RIGHT.0 as usize {
                        1
                    } else {
                        -1
                    };
                    let next = (app.active as isize + direction).rem_euclid(app.tabs.len() as isize)
                        as usize;
                    let _ = app.action(Action::Select(next));
                    app.wrap_button.focus();
                }
            }
            VK_ESCAPE | VK_F6 | VK_TAB => {
                let _ = SetFocus(Some(app.hwnd));
                app.focus_page();
            }
            _ => return false,
        }
        true
    })
}
