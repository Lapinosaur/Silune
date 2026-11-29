use crate::graphics::{rect, Graphics};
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
    Detail(crate::graphics::Icon, &'static str),
    ActionDetail {
        detail: String,
        action: &'static str,
    },
    Text(String),
    Toggle(bool),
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
    accent: u32,
}
impl Palette {
    pub fn new(dark: bool) -> Self {
        if dark {
            Self {
                ink: 0xf3f3f3,
                muted: 0xb2b2b4,
                surface: 0x303033,
                edge: 0xffffff,
                accent: 0x79b6ff,
            }
        } else {
            Self {
                ink: 0x202023,
                muted: 0x606065,
                surface: 0xffffff,
                edge: 0x141418,
                accent: 0x2567b4,
            }
        }
    }
    pub unsafe fn surface(self, g: &Graphics, r: D2D_RECT_F, radius: f32, state: ControlState) {
        if !state.disabled {
            if state.pressed || state.hot {
                g.panel(
                    r,
                    radius,
                    self.edge,
                    if state.pressed { 0.14 } else { 0.065 },
                );
            }
            if state.focused {
                g.border(r, radius, self.accent, 1.);
            }
        }
    }
}
pub struct Button {
    bounds: D2D_RECT_F,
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
    label_indent: f32,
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
            label_indent: 0.,
            height: density.height(),
            inline: density.padding().0,
        }
    }
    pub fn with_label_indent(mut self, depth: usize) -> Self {
        self.label_indent = self.inline * depth as f32;
        self
    }
    pub fn bottom(&self, count: usize) -> f32 {
        self.top + self.height * count as f32
    }
    pub fn row(&self, i: usize) -> D2D_RECT_F {
        let top = self.bottom(i);
        rect(self.left, top, self.right, top + self.height)
    }
    pub fn hit(&self, x: f32, y: f32, count: usize) -> Option<usize> {
        (x >= self.left && x < self.right && y >= self.top && y < self.bottom(count))
            .then(|| ((y - self.top) / self.height) as usize)
    }
    pub unsafe fn paint(&self, g: &Graphics, count: usize, p: Palette) {
        let bounds = rect(self.left, self.top, self.right, self.bottom(count));
        g.panel(bounds, CARD_RADIUS, p.surface, 0.82);
        g.border(bounds, CARD_RADIUS, p.edge, 0.12);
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
        let value_x = (r.left + (r.right - r.left) * 0.55).max(r.left + 16.);
        if !matches!(
            value,
            Value::Detail(..) | Value::ActionDetail { .. } | Value::ToggleMenu { .. }
        ) {
            g.text(
                label,
                rect(
                    r.left + self.inline + self.label_indent + INSET,
                    r.top,
                    value_x - 6.,
                    r.bottom,
                ),
                13.,
                if state.disabled { p.muted } else { p.ink },
            );
        }
        match value {
            Value::Detail(icon, description) => {
                let left = r.left + self.inline;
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
                let left = r.left + self.inline + self.label_indent + INSET;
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
            Value::Text(s) => g.trailing(
                &s,
                rect(value_x, r.top, r.right - self.inline, r.bottom),
                12.,
                p.muted,
            ),
            Value::Toggle(on) => self.paint_switch(g, r, on, state, p),
            Value::ToggleMenu { on, detail } => {
                let left = r.left + self.inline;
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
                self.paint_switch(g, r, on, state, p);
            }
        }
    }
    pub fn switch_hit(&self, x: f32) -> bool {
        x >= self.right - 51. && x < self.right
    }
    unsafe fn paint_switch(
        &self,
        g: &Graphics,
        r: D2D_RECT_F,
        on: bool,
        state: ControlState,
        p: Palette,
    ) {
        let x = r.right - 47.;
        let y = (r.top + r.bottom) * 0.5 - 9.;
        g.panel(
            rect(x, y, x + 33., y + 18.),
            9.,
            if on { p.accent } else { p.muted },
            if state.disabled {
                0.35
            } else if on {
                0.95
            } else {
                0.52
            },
        );
        let thumb = x + if on { 17. } else { 2. };
        g.panel(
            rect(thumb, y + INSET, thumb + 14., y + 18. - INSET),
            7.,
            0xffffff,
            0.98,
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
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
