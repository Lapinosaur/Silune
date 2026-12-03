use crate::components::{ControlState, Palette, RowCard, SMALL_RADIUS};
use crate::graphics::{rect, Graphics};
use crate::visual_settings::Item;
use crate::*;
use windows::Win32::Graphics::Direct2D::Common::D2D_RECT_F;

pub(super) const FIRST: i32 = 9940;
pub(super) const LAST: i32 = FIRST + 5;
pub(super) const TABS: [&str; 4] = ["Top", "Left", "Right", "Icons only"];
pub(super) const PAGE: [&str; 2] = ["As a card", "Edge to edge"];

impl App {
    fn room_for_choices(&self) -> bool {
        let width = self.content_right() - self.left();
        if width < 411. {
            return false;
        }
        let columns = (((width - 277.) / 80.).floor() as usize).clamp(1, 4);
        let rows = 4usize.div_ceil(columns);
        self.height - self.page_top() >= 235. + 72. * rows as f32
    }
    pub(super) fn compact_window_choices(&self) -> bool {
        self.settings_open
            && self.settings_page == Page::Appearance
            && !self.settings_search.active()
            && !self.room_for_choices()
    }
    pub(super) fn window_choices(&self) -> bool {
        self.settings_page == Page::Appearance
            && !self.settings_search.active()
            && self.expanded_groups.is_empty()
            && self.room_for_choices()
    }
    pub(super) fn choice_hit(
        &self,
        card: &RowCard,
        offset: usize,
        local: usize,
        x: f32,
        y: f32,
    ) -> Option<i32> {
        let row = offset + local;
        if !self.window_choices() || row >= 2 {
            return None;
        }
        let (base, count) = if row == 0 { (FIRST, 4) } else { (FIRST + 4, 2) };
        (0..count)
            .find(|&i| {
                let tile = card.choice_rect(local, i);
                x >= tile.left && x < tile.right && y >= tile.top && y < tile.bottom
            })
            .map(|i| base + i as i32)
    }
    pub(super) unsafe fn apply_window_choice(&mut self, id: i32) -> Result<()> {
        let i = (id - FIRST) as usize;
        let row = usize::from(i >= 4);
        self.settings_focus = 4000 + row as i32;
        if i < 4 {
            self.select_tab_layout(i)?;
        } else if self.visual.on(Item::Cards) != (i == 4) {
            Item::Cards.activate(self, 0., 0.)?;
        }
        self.reveal_setting();
        self.invalidate();
        Ok(())
    }
    pub(super) fn selected_window_choice(&self, row: usize) -> usize {
        if row == 0 {
            self.tab_layout_index()
        } else {
            usize::from(!self.visual.on(Item::Cards))
        }
    }
    pub(super) unsafe fn paint_window_choice(&self, card: &RowCard, local: usize, row: usize) {
        let g = &self.graphics;
        let pal = Palette::new(self.preferences.dark);
        let (ink, muted) = pal.text_colours();
        let r = card.row(local);
        let (name, subtitle, labels, base) = if row == 0 {
            (
                "Tabs",
                "Choose where your tabs appear.",
                TABS.as_slice(),
                FIRST,
            )
        } else {
            (
                "Page frame",
                "Choose how the page fits the window.",
                PAGE.as_slice(),
                FIRST + 4,
            )
        };
        let x = r.left + components::PAD_INLINE;
        if row == 1 {
            g.panel(
                rect(x, r.top, r.right - components::PAD_INLINE, r.top + 1.),
                0.,
                muted,
                0.18,
            );
        }
        g.icon(
            if row == 0 {
                crate::graphics::Icon::Sidebar
            } else {
                crate::graphics::Icon::Maximize
            },
            x + 8.,
            r.top + 16.,
            16.,
            ink,
        );
        g.text(
            name,
            rect(x + 24., r.top + 5., r.right - 8., r.top + 26.),
            14.,
            ink,
        );
        g.text(
            subtitle,
            rect(x, r.top + 24., r.right - 8., r.top + 45.),
            12.,
            muted,
        );
        let selected = self.selected_window_choice(row);
        for (index, label) in labels.iter().enumerate() {
            let tile = card.choice_rect(local, index);
            let id = base + index as i32;
            let state = ControlState {
                hot: self.hover == id,
                pressed: self.pressed == id && self.hover == id,
                focused: self.settings_focus == 4000 + row as i32 && index == selected,
                disabled: false,
            };
            let frame = rect(
                tile.left + 2.,
                tile.top + 2.,
                tile.right - 2.,
                tile.bottom - 21.,
            );
            let chosen = index == selected;
            g.panel(
                frame,
                SMALL_RADIUS,
                muted,
                if state.hot { 0.19 } else { 0.09 },
            );
            miniature(
                g,
                frame,
                if row == 0 { index } else { 1 },
                row == 0 || index == 0,
                ink,
            );
            g.border(
                frame,
                SMALL_RADIUS,
                if chosen { ink } else { muted },
                if chosen { 1. } else { 0.29 },
            );
            if state.focused {
                pal.surface(g, tile, SMALL_RADIUS, state);
            }
            g.centered(
                label,
                rect(tile.left, tile.bottom - 20., tile.right, tile.bottom),
                12.,
                if chosen { ink } else { muted },
            );
        }
    }
}

/// Scaled chrome uses the current theme even in high-contrast mode.
pub(crate) unsafe fn miniature(
    g: &Graphics,
    r: D2D_RECT_F,
    layout: usize,
    card: bool,
    ink: u32,
) -> D2D_RECT_F {
    let box_at = |x: f32, y: f32, w: f32, h: f32| {
        rect(
            r.left + x * (r.right - r.left),
            r.top + y * (r.bottom - r.top),
            r.left + (x + w) * (r.right - r.left),
            r.top + (y + h) * (r.bottom - r.top),
        )
    };
    let (left, top, right) = match layout {
        0 => (0.04, 0.29, 0.96),
        2 => (0.04, 0.12, 0.68),
        3 => (0.2, 0.12, 0.96),
        _ => (0.32, 0.12, 0.96),
    };
    let inset = if card { 0.035 } else { 0. };
    let page = box_at(
        left + inset,
        top + inset,
        right - left - 2. * inset,
        1. - top - 2. * inset,
    );
    g.panel(page, if card { 3. } else { 0. }, ink, 0.16);
    for n in 0..3 {
        let spot = match layout {
            0 => box_at(0.13 + n as f32 * 0.25, 0.1, 0.20, 0.09),
            2 => box_at(0.74, 0.18 + n as f32 * 0.19, 0.18, 0.09),
            3 => box_at(0.06, 0.18 + n as f32 * 0.23, 0.075, 0.14),
            _ => box_at(0.05, 0.18 + n as f32 * 0.19, 0.21, 0.09),
        };
        g.panel(spot, 2., ink, if n == 0 { 0.76 } else { 0.32 });
    }
    page
}
