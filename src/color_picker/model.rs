use super::{Hsv, FIRST_HSL, FIRST_HSV, RED};

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Model {
    Rgb,
    Hsl,
    Hsv,
}

impl Model {
    pub(super) const ALL: [Self; 3] = [Self::Rgb, Self::Hsl, Self::Hsv];
    pub(super) fn first(self) -> i32 {
        match self {
            Self::Rgb => RED,
            Self::Hsl => FIRST_HSL,
            Self::Hsv => FIRST_HSV,
        }
    }
    pub(super) fn descriptions(self) -> [&'static str; 3] {
        match self {
            Self::Rgb => ["Red", "Green", "Blue"],
            Self::Hsl => ["Hue in degrees", "Saturation (%)", "Lightness (%)"],
            Self::Hsv => ["Hue in degrees", "Saturation (%)", "Brightness (%)"],
        }
    }
    pub(super) fn labels(self) -> [&'static str; 3] {
        match self {
            Self::Rgb => ["R", "G", "B"],
            Self::Hsl => ["H", "S", "L"],
            Self::Hsv => ["H", "S", "V"],
        }
    }
    pub(super) fn bounds(self) -> [u16; 3] {
        if self == Self::Rgb {
            [255; 3]
        } else {
            [360, 100, 100]
        }
    }
    pub(super) fn display(self, value: f32) -> String {
        if self == Self::Rgb {
            return (value.round() as u32).to_string();
        }
        let value = (value * 10.).round() / 10.;
        format!("{value}")
    }
    pub(super) fn parse(self, text: &str, index: usize) -> Option<f32> {
        let text = text.trim();
        if !text
            .bytes()
            .all(|c| c.is_ascii_digit() || self != Self::Rgb && c == b'.')
        {
            return None;
        }
        text.parse::<f32>()
            .ok()
            .filter(|n| n.is_finite() && *n >= 0. && *n <= self.bounds()[index] as f32)
    }
    pub(super) fn channels(self, color: Hsv) -> [f32; 3] {
        match self {
            Self::Rgb => {
                let rgb = color.rgb();
                [16, 8, 0].map(|shift| ((rgb >> shift) & 255u32) as f32)
            }
            Self::Hsl => {
                let [h, s, l] = color.hsl();
                [h, s * 100., l * 100.]
            }
            Self::Hsv => [color.h, color.s * 100., color.v * 100.],
        }
    }
    pub(super) fn color(self, values: [f32; 3], hue: f32) -> Hsv {
        let [a, b, c] = values;
        match self {
            Self::Rgb => Hsv::from_rgb(
                ((a.round() as u32) << 16) | ((b.round() as u32) << 8) | c.round() as u32,
                hue,
            ),
            Self::Hsl => Hsv::from_hsl(a, b / 100., c / 100.),
            Self::Hsv => Hsv {
                h: a,
                s: b / 100.,
                v: c / 100.,
            },
        }
    }
    pub(super) fn channel_preview(self, c: Hsv, i: usize, position: f32) -> u32 {
        if self == Self::Rgb {
            return [0xe86765, 0x4ba979, 0x629bd7][i];
        }
        let mut values = self.channels(c);
        values[i] = position * self.bounds()[i] as f32;
        if i == 0 {
            return Hsv {
                h: values[0],
                s: 1.,
                v: 1.,
            }
            .rgb();
        }
        self.color(values, c.h).rgb()
    }
}
