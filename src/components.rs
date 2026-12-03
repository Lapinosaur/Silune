pub(crate) const ACTION_CSS: &str = concat!(
    include_str!("design_system/button.css"),
    "\n",
    include_str!("design_system/tooltip.css")
);
use crate::graphics::{rect, Graphics};
pub(crate) const INTERNAL_PAGE_CSS: &str = concat!(
    include_str!("design_system/page-controls.css"),
    "\n",
    include_str!("design_system/keycaps.css"),
    include_str!("design_system/internal-pages.css")
);

use windows::Win32::Graphics::Direct2D::Common::D2D_RECT_F;

// Logical pixels shared by hit geometry, focus rings and content padding.
pub const PAD_INLINE: f32 = 12.;
pub const PAD_BLOCK: f32 = 8.;
pub const INSET: f32 = 2.;
pub const SMALL_RADIUS: f32 = 7.;
pub const CARD_RADIUS: f32 = 10.;
#[derive(Clone, Copy)]
pub struct MenuItem<'a> {
    pub label: &'a str,
    pub enabled: bool,
    pub checked: bool,
}
impl<'a> MenuItem<'a> {
    pub fn new(label: &'a str) -> Self {
        Self {
            label,
            enabled: true,
            checked: false,
        }
    }
}
#[derive(Default, Clone, Copy, PartialEq, Eq)]
pub enum Density {
    Compact,
    #[default]
    Standard,
    Spacious,
}
impl Density {
    pub const ALL: [Self; 3] = [Self::Compact, Self::Standard, Self::Spacious];
    pub fn label(self) -> &'static str {
        match self {
            Self::Compact => "Compact",
            Self::Standard => "Standard",
            Self::Spacious => "Spacious",
        }
    }
    pub fn restore(label: Option<&str>) -> Self {
        Self::ALL
            .into_iter()
            .find(|v| Some(v.label()) == label)
            .unwrap_or_default()
    }
    pub fn padding(self) -> (f32, f32) {
        match self {
            Self::Compact => (PAD_INLINE - INSET, PAD_BLOCK - INSET),
            Self::Standard => (PAD_INLINE, PAD_BLOCK),
            Self::Spacious => (PAD_INLINE + INSET, PAD_BLOCK + INSET),
        }
    }
    fn height(self) -> f32 {
        match self {
            Self::Compact => 40.,
            Self::Standard => 48.,
            Self::Spacious => 56.,
        }
    }
}
pub enum Value {
    Detach {
        firm: bool,
        travel: Option<f32>,
    },
    Detail(crate::graphics::Icon, &'static str),
    ActionDetail {
        detail: String,
        action: &'static str,
    },
    Text(String),
    Keys(String),
    Preview(String, crate::option_preview::Sample),
    Toggle(bool),
    SearchToggle {
        on: bool,
        path: String,
        enabled: bool,
    },
    Illustrated(&'static str, String, Option<crate::option_preview::Sample>),
    TogglePage(bool),
    ToggleMenu {
        on: bool,
        detail: String,
    },
}
#[derive(Clone, Copy, Default)]
pub struct ControlState {
    pub hot: bool,
    pub pressed: bool,
    pub focused: bool,
    pub disabled: bool,
}
#[derive(Clone, Copy)]
pub struct Palette {
    ink: u32,
    muted: u32,
    surface: u32,
    edge: u32,
    pub(crate) accent: u32,
}
impl Palette {
    pub fn text_colours(&self) -> (u32, u32) {
        (self.ink, self.muted)
    }
    pub fn new(dark: bool) -> Self {
        let system = crate::native_bubbles::palette();
        if system.high_contrast {
            let rgb = crate::native_bubbles::rgb;
            return Self {
                ink: rgb(system.text),
                muted: rgb(system.secondary),
                surface: rgb(system.background),
                edge: rgb(system.border),
                accent: rgb(system.hover),
            };
        }
        let rgb = crate::native_bubbles::rgb;
        Self {
            ink: rgb(system.text),
            muted: rgb(system.secondary),
            surface: rgb(system.edit),
            edge: if dark { 0xffffff } else { 0x141418 },
            accent: rgb(system.accent().0),
        }
    }
    pub unsafe fn surface(self, g: &Graphics, r: D2D_RECT_F, radius: f32, state: ControlState) {
        if !state.disabled {
            if state.pressed || state.hot {
                g.panel(
                    r,
                    radius,
                    self.edge,
                    if state.pressed { 0.22 } else { 0.115 },
                );
                let contrast = crate::native_bubbles::palette().high_contrast;
                g.border(
                    r,
                    radius,
                    self.edge,
                    if contrast {
                        1.
                    } else if state.pressed {
                        0.48
                    } else {
                        0.25
                    },
                );
            }
            if state.focused {
                g.border(r, radius, self.accent, 1.);
            }
        }
    }
}
pub struct Button {
    pub(super) bounds: D2D_RECT_F,
    inline: f32,
}
impl Button {
    pub fn new(left: f32, top: f32, width: f32, density: Density) -> Self {
        let (inline, block) = density.padding();
        Self {
            bounds: rect(left, top, left + width, top + 14. + 2. * block),
            inline,
        }
    }
    pub fn contains(&self, x: f32, y: f32) -> bool {
        x >= self.bounds.left
            && x < self.bounds.right
            && y >= self.bounds.top
            && y < self.bounds.bottom
    }
    pub unsafe fn paint_label(&self, g: &Graphics, label: &str, p: Palette, state: ControlState) {
        p.surface(g, self.bounds, SMALL_RADIUS, state);
        g.centered(label, self.bounds, 12., p.ink);
    }
    pub unsafe fn paint_menu(&self, g: &Graphics, label: &str, p: Palette, state: ControlState) {
        p.surface(g, self.bounds, SMALL_RADIUS, state);
        let icon_size = 8.;
        let gap = 5.;
        let available =
            (self.bounds.right - self.bounds.left - 2. * self.inline - gap - icon_size).max(0.);
        let label_width = g.label_width(label, 12.).ceil().min(available);
        let start = (self.bounds.left + self.bounds.right - label_width - gap - icon_size) * 0.5;
        g.centered(
            label,
            rect(
                start,
                self.bounds.top,
                start + label_width,
                self.bounds.bottom,
            ),
            12.,
            if state.disabled { p.muted } else { p.ink },
        );
        g.icon(
            crate::graphics::Icon::Disclosure,
            start + label_width + gap + icon_size * 0.5,
            (self.bounds.top + self.bounds.bottom) * 0.5,
            icon_size,
            p.muted,
        );
    }
}
#[derive(Clone, Copy)]
pub struct RowCard {
    window_choices: Option<usize>,
    example_start: Option<usize>,
    icon: Option<crate::graphics::Icon>,
    left: f32,
    top: f32,
    right: f32,
    height: f32,
    inline: f32,
}
impl RowCard {
    pub fn new(left: f32, top: f32, right: f32, density: Density) -> Self {
        Self {
            left,
            top,
            right,
            icon: None,
            window_choices: None,
            example_start: None,
            height: density.height(),
            inline: density.padding().0,
        }
    }
    pub fn with_icon(mut self, icon: Option<crate::graphics::Icon>) -> Self {
        self.icon = icon;
        self
    }
    pub fn with_example_space(mut self, start: usize) -> Self {
        self.example_start = Some(start);
        self
    }
    pub fn with_window_choices(mut self, start: usize) -> Self {
        self.window_choices = Some(start);
        self
    }
    fn section(index: usize) -> Option<&'static str> {
        match index {
            0 => Some("Window"),
            2 => Some("Style and controls"),
            _ => None,
        }
    }
    fn leading(&self, index: usize) -> f32 {
        if self.window_choices.is_some() && Self::section(index).is_some() {
            31.
        } else {
            0.
        }
    }
    fn row_height(&self, index: usize) -> f32 {
        if self.window_choices.is_some() && index < 2 {
            let columns = self.choice_columns(index);
            let count: usize = if index == 0 { 4 } else { 2 };
            56. + 72. * count.div_ceil(columns) as f32
        } else if self.example_start.is_some() && (2..8).contains(&index) {
            self.height.max(120.)
        } else {
            self.height
        }
    }
    fn choice_columns(&self, index: usize) -> usize {
        (((self.right - self.left - 2. * self.inline + 8.) / 80.).floor() as usize)
            .clamp(1, if index == 0 { 4 } else { 2 })
    }
    pub fn intensity_track(&self, row: usize) -> D2D_RECT_F {
        let r = self.row(row);
        let left = r.left + self.inline + 8.;
        let right = (r.right - self.inline - 42.)
            .min(left + 176.)
            .max(left + 1.);
        rect(left, r.bottom - 26., right, r.bottom - 4.)
    }
    pub fn choice_rect(&self, row: usize, option: usize) -> D2D_RECT_F {
        let r = self.row(row);
        let columns = self.choice_columns(self.window_choices.unwrap_or(0) + row);
        let width = ((r.right - r.left - 2. * self.inline - 8. * (columns - 1) as f32)
            / columns as f32)
            .clamp(1., 112.);
        let x = r.left + self.inline + (option % columns) as f32 * (width + 8.);
        let y = r.top + 49. + (option / columns) as f32 * 72.;
        rect(x, y, x + width, y + 68.)
    }
    pub fn bottom(&self, count: usize) -> f32 {
        if let Some(start) = self.example_start {
            let examples = (start + count).min(8).saturating_sub(start.max(2));
            return self.top
                + self.height * count as f32
                + (self.height.max(120.) - self.height) * examples as f32;
        }
        let Some(start) = self.window_choices else {
            return self.top + self.height * count as f32;
        };
        let special = (start + count).min(3);
        self.top
            + (start..special)
                .map(|i| self.leading(i) + self.row_height(i))
                .sum::<f32>()
            + (start + count).saturating_sub(special.max(start)) as f32 * self.height
    }
    pub fn row(&self, i: usize) -> D2D_RECT_F {
        let absolute = self.window_choices.or(self.example_start).unwrap_or(0) + i;
        let top = self.bottom(i) + self.leading(absolute);
        rect(self.left, top, self.right, top + self.row_height(absolute))
    }
    pub fn hit(&self, x: f32, y: f32, count: usize) -> Option<usize> {
        if x < self.left || x >= self.right || y < self.top || y >= self.bottom(count) {
            return None;
        }
        if self.window_choices.is_none() && self.example_start.is_none() {
            return Some(((y - self.top) / self.height) as usize);
        }
        (0..count).find(|i| {
            let r = self.row(*i);
            y >= r.top && y < r.bottom
        })
    }
    pub unsafe fn paint(&self, g: &Graphics, count: usize, p: Palette) {
        let mut first = 0;
        while first < count {
            let start = self.window_choices.unwrap_or(0);
            let end = if self.window_choices.is_some() && start + first < 2 {
                count.min(2 - start)
            } else {
                count
            };
            let mut r = self.row(first);
            if self.window_choices.is_some() {
                if let Some(title) = Self::section(start + first) {
                    g.text(
                        title,
                        rect(r.left + 2., r.top - 29., r.right, r.top - 3.),
                        12.,
                        p.muted,
                    );
                }
            }
            r.bottom = self.row(end - 1).bottom;
            g.panel(r, CARD_RADIUS, p.surface, 0.82);
            g.border(r, CARD_RADIUS, p.edge, 0.12);
            first = end;
        }
    }
    pub unsafe fn paint_row(
        &self,
        g: &Graphics,
        i: usize,
        label: &str,
        value: Value,
        state: ControlState,
        p: Palette,
    ) {
        let r = self.row(i);
        if i > 0 {
            g.panel(
                rect(
                    r.left + self.inline,
                    r.top,
                    r.right - self.inline,
                    r.top + 1.,
                ),
                0.,
                p.edge,
                0.09,
            );
        }
        p.surface(
            g,
            rect(
                r.left + INSET,
                r.top + INSET,
                r.right - INSET,
                r.bottom - INSET,
            ),
            SMALL_RADIUS,
            state,
        );
        let mut label_left = r.left + self.inline;
        if let Some(icon) = self.icon.filter(|_| !matches!(value, Value::Detail(..))) {
            g.icon(
                icon,
                label_left + 8.,
                if matches!(value, Value::Illustrated(..)) {
                    r.top + 16.
                } else {
                    (r.top + r.bottom) * 0.5
                },
                16.,
                p.muted,
            );
            label_left += 25.;
        }
        let value_x = (r.left + (r.right - r.left) * 0.55).max(r.left + 16.);
        if !matches!(
            value,
            Value::Detail(..)
                | Value::Illustrated(..)
                | Value::SearchToggle { .. }
                | Value::ActionDetail { .. }
                | Value::ToggleMenu { .. }
                | Value::Detach { .. }
        ) {
            crate::keycaps::label(
                g,
                label,
                rect(label_left + INSET, r.top, value_x - 6., r.bottom),
                13.,
                if state.disabled { p.muted } else { p.ink },
            );
        }
        match value {
            Value::Detach { firm, travel } => {
                let left = label_left;
                let mid = (r.top + r.bottom) * 0.5;
                g.text(
                    label,
                    rect(left, r.top, r.right - 90., mid + 2.),
                    13.,
                    p.ink,
                );
                let limit = crate::tab_drag::snap_distance(firm);
                let distance = travel.unwrap_or(0.);
                let snapped = distance.abs() >= limit;
                let shift = if snapped {
                    distance
                } else {
                    crate::tab_drag::resisted(distance)
                };
                let track = rect(left, mid, r.right - 90., r.bottom - 3.);
                let shift = shift.clamp(0., (track.right - track.left - 80.).max(0.));
                let chip = rect(left + shift, track.top, left + shift + 76., track.bottom);
                g.border(
                    rect(left, track.top, left + 76., track.bottom),
                    6.,
                    p.edge,
                    0.30,
                );
                g.panel(
                    chip,
                    6.,
                    if snapped { p.accent } else { p.edge },
                    if snapped { 0.32 } else { 0.10 },
                );
                g.centered(
                    if snapped { "Detached" } else { "Drag to try" },
                    chip,
                    10.,
                    p.ink,
                );
                g.trailing(
                    if firm { "Firm" } else { "Standard" },
                    rect(r.right - 88., r.top, r.right - self.inline - 15., r.bottom),
                    12.,
                    p.ink,
                );
                g.icon(
                    crate::graphics::Icon::Disclosure,
                    r.right - self.inline - 6.,
                    mid,
                    9.,
                    p.muted,
                );
            }
            Value::Detail(icon, description) => {
                let left = label_left;
                let middle = (r.top + r.bottom) * 0.5;
                g.icon(icon, left + 8., middle, 16., p.ink);
                g.text(
                    label,
                    rect(left + 28., r.top, r.right - self.inline, middle + 2.),
                    13.,
                    p.ink,
                );
                g.text(
                    description,
                    rect(left + 28., middle - 2., r.right - self.inline, r.bottom),
                    11.,
                    p.muted,
                );
            }

            Value::ActionDetail { detail, action } => {
                let left = label_left + INSET;
                let middle = (r.top + r.bottom) * 0.5;
                let right = r.right - self.inline;
                let button = rect(right - 64., middle - 12., right, middle + 12.);
                g.text(
                    label,
                    rect(left, r.top, button.left - 8., middle + 2.),
                    13.,
                    p.ink,
                );
                g.text(
                    &detail,
                    rect(left, middle - 2., button.left - 8., r.bottom),
                    11.,
                    p.muted,
                );
                g.panel(button, 9., p.edge, if state.disabled { 0.05 } else { 0.10 });
                g.centered(
                    action,
                    button,
                    12.,
                    if state.disabled { p.muted } else { p.ink },
                );
            }
            Value::Illustrated(help, value, sample) => {
                let right = r.right - self.inline;
                let ink = if state.disabled { p.muted } else { p.ink };
                let left = r.left + self.inline;
                g.text(
                    label,
                    rect(label_left, r.top + 5., right, r.top + 26.),
                    14.,
                    ink,
                );
                g.text(
                    help,
                    rect(left, r.top + 24., right, r.top + 45.),
                    12.,
                    p.muted,
                );
                let example = rect(
                    left + 2.,
                    r.top + 49.,
                    (left + 110.).min(right),
                    r.top + 94.,
                );
                if example.bottom + 18. > r.bottom {
                    return;
                }
                g.centered(
                    &value,
                    rect(
                        example.left,
                        example.bottom,
                        example.right,
                        example.bottom + 19.,
                    ),
                    12.,
                    p.muted,
                );
                if example.bottom <= example.top || example.right <= example.left {
                    return;
                }
                if let Some(sample) = sample {
                    sample.paint_example(g, example, p.muted);
                } else {
                    g.border(example, 5., p.edge, 0.45);
                    g.icon(
                        crate::graphics::Icon::Upload,
                        (example.left + example.right) / 2.,
                        (example.top + example.bottom) / 2.,
                        20.,
                        p.muted,
                    );
                }
            }
            Value::Preview(label, sample) => {
                let right = r.right - self.inline;
                let mid = (r.top + r.bottom) * 0.5;
                sample.paint(g, rect(right - 27., mid - 8., right, mid + 8.), p.ink);
                g.trailing(
                    &label,
                    rect(value_x, r.top, right - 34., r.bottom),
                    12.,
                    p.muted,
                );
            }
            Value::Keys(chord) => {
                crate::keycaps::d2d(
                    g,
                    &chord,
                    rect(value_x, r.top, r.right - self.inline, r.bottom),
                    true,
                    state.pressed,
                );
            }
            Value::Text(s) => g.trailing(
                &s,
                rect(value_x, r.top, r.right - self.inline, r.bottom),
                12.,
                p.muted,
            ),
            Value::SearchToggle { on, path, enabled } => {
                let mid = (r.top + r.bottom) * 0.5;
                g.text(
                    label,
                    rect(label_left, r.top, r.right - 58., mid + 2.),
                    13.,
                    p.ink,
                );
                g.text(
                    &path,
                    rect(label_left, mid - 2., r.right - 58., r.bottom),
                    11.,
                    p.muted,
                );
                self.paint_switch(
                    g,
                    r,
                    on,
                    ControlState {
                        disabled: !enabled,
                        ..state
                    },
                );
            }
            Value::TogglePage(on) => {
                g.icon(
                    crate::graphics::Icon::Forward,
                    r.right - 65.,
                    (r.top + r.bottom) * 0.5,
                    11.,
                    p.muted,
                );
                self.paint_switch(g, r, on, state);
            }
            Value::Toggle(on) => self.paint_switch(g, r, on, state),
            Value::ToggleMenu { on, detail } => {
                let left = label_left;
                let middle = (r.top + r.bottom) * 0.5;
                let menu = rect(r.right - 84., middle - 14., r.right - 54., middle + 14.);
                g.text(
                    label,
                    rect(left, r.top, menu.left - 8., middle + 2.),
                    13.,
                    p.ink,
                );
                g.text(
                    &detail,
                    rect(left, middle - 2., menu.left - 8., r.bottom),
                    11.,
                    p.muted,
                );
                g.centered("…", menu, 15., p.muted);
                self.paint_switch(g, r, on, state);
            }
        }
    }
    pub fn switch_hit(&self, x: f32) -> bool {
        x >= self.right - 51. && x < self.right
    }
    unsafe fn paint_switch(&self, g: &Graphics, r: D2D_RECT_F, on: bool, state: ControlState) {
        let x = r.right - 47.;
        let y = (r.top + r.bottom) * 0.5 - 9.;
        let colors = crate::choice_mark::colors(on, state);
        let track = rect(x, y, x + 34., y + 18.);
        g.panel(track, 9., colors.fill, 1.);
        g.border(track, 9., colors.edge, 1.);
        if state.focused && !state.disabled {
            g.border(
                rect(x - 2., y - 2., x + 36., y + 20.),
                11.,
                colors.focus,
                1.,
            );
        }
        let thumb_width = if state.pressed && !state.disabled {
            16.
        } else {
            12.
        };
        let thumb = if on { x + 31. - thumb_width } else { x + 3. };
        g.panel(
            rect(thumb, y + 3., thumb + thumb_width, y + 15.),
            6.,
            colors.mark,
            1.,
        );
        if on {
            g.icon(
                crate::graphics::Icon::Check,
                x + 9.,
                y + 9.,
                11.,
                colors.mark,
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn window_previews_wrap_inside_rows_and_section_gaps_do_not_activate() {
        for width in [150., 270., 750.] {
            for start in 0..4 {
                let card =
                    RowCard::new(0., 10., width, Density::Standard).with_window_choices(start);
                for local in 0..4 {
                    let index = start + local;
                    let r = card.row(local);
                    assert_eq!(card.hit(15., r.top + 1., 4), Some(local));
                    if index == 0 || index == 2 {
                        assert_eq!(card.hit(15., r.top - 8., 4), None);
                    }
                    if index < 2 {
                        for option in 0..if index == 0 { 4 } else { 2 } {
                            let tile = card.choice_rect(local, option);
                            assert!(
                                tile.left >= r.left
                                    && tile.right <= r.right
                                    && tile.top >= r.top
                                    && tile.bottom <= r.bottom
                            );
                        }
                    }
                }
            }
        }
    }
    #[test]
    fn painted_rows_and_hit_targets_share_bounds_at_every_density() {
        for density in Density::ALL {
            let card = RowCard::new(10., 16., 160., density);
            for i in 0..4 {
                let r = card.row(i);
                assert_eq!(card.hit(20., r.top, 4), Some(i));
                assert_eq!(card.hit(20., r.bottom - 0.1, 4), Some(i));
            }
            assert_eq!(card.hit(10., card.bottom(4), 4), None);
            assert_eq!(
                Density::restore(Some(density.label())).height(),
                density.height()
            );
        }
        assert_eq!(Density::restore(None).height(), 48.);
    }
}
