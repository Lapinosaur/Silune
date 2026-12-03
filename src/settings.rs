#[derive(Clone, Copy, Eq, PartialEq)]
pub enum Page {
    WhatsNew,
    General,
    Languages,
    Downloads,
    Appearance,
    Themes,
    Tabs,
    Browsing,
    Spaces,
    Passwords,
    Privacy,
    Extensions,
    Keyboard,
    About,
}

impl Page {
    // The release build of Search excludes the AI add-on.
    pub const RAIL: &'static [Self] = &[
        Self::General,
        Self::Appearance,
        Self::Tabs,
        Self::Browsing,
        Self::Privacy,
        Self::Downloads,
        Self::Languages,
        Self::Spaces,
        Self::Passwords,
        Self::Extensions,
        Self::Keyboard,
        Self::Themes,
        Self::WhatsNew,
        Self::About,
    ];
    pub fn key(self) -> &'static str {
        match self {
            Self::WhatsNew => "whatsNew",
            Self::General => "general",
            Self::Languages => "languages",
            Self::Downloads => "downloads",
            Self::Appearance => "appearance",
            Self::Themes => "themes",
            Self::Tabs => "tabs",
            Self::Browsing => "browsing",
            Self::Spaces => "spaces",
            Self::Passwords => "passwords",
            Self::Privacy => "privacy",
            Self::Extensions => "extensions",
            Self::Keyboard => "keyboard",
            Self::About => "about",
        }
    }
    pub fn restore(key: Option<&str>) -> Self {
        Self::RAIL
            .iter()
            .copied()
            .find(|p| Some(p.key()) == key)
            .unwrap_or(Self::General)
    }
    pub fn title(self) -> &'static str {
        match self {
            Self::WhatsNew => "What's New",
            Self::General => "Browser defaults",
            Self::Languages => "Languages",
            Self::Downloads => "Downloads",
            Self::Appearance => "Appearance",
            Self::Themes => "Themes",
            Self::Tabs => "Tabs",
            Self::Browsing => "Browsing",
            Self::Spaces => "Spaces & Pins",
            Self::Passwords => "Passwords",
            Self::Privacy => "Privacy",
            Self::Extensions => "Extensions",
            Self::Keyboard => "Keyboard & Mouse",
            Self::About => "About",
        }
    }
    pub fn row_y(index: usize) -> f32 {
        let gap = if index >= 11 {
            16.
        } else if index >= 7 {
            8.
        } else {
            0.
        };
        96. + index as f32 * 32. + gap
    }
}
