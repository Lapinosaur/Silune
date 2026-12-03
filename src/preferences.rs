/// User preferences shared by the window, omnibox and session store.
pub struct Preferences {
    pub density: crate::components::Density,
    pub input: std::rc::Rc<crate::input_settings::Input>,
    pub tab_letters: bool,
    pub disable_smooth_wheel: bool,
    pub save_passwords: bool,
    pub plain_tabs: bool,
    pub glass_clear: u8,
    pub glass_grain: u8,
    pub side_width: f32,
    pub panel_width: f32,
    pub panel_site: Option<String>,
    pub background: usize,
    pub previous_background: usize,
    pub hide_pin_previews: bool,
    pub dark: bool,
    pub material: u8,
    pub glass_style: GlassStyle,
    pub horizontal: bool,
    pub collapsed: bool,
    pub shift_engine: Option<Engine>,
    pub engine: Engine,
    pub custom_engine: String,
    pub shift_custom_engine: String,
    pub suggest_template: String,
}

impl Default for Preferences {
    fn default() -> Self {
        // Search starts with an opaque frame and a plain selected tab.
        Self {
            density: Default::default(),
            input: Default::default(),
            tab_letters: false,
            disable_smooth_wheel: false,
            save_passwords: false,
            plain_tabs: true,
            glass_clear: 2,
            glass_grain: 20,
            side_width: crate::SIDE,
            panel_width: 380.,
            panel_site: None,
            background: 0,
            previous_background: 1,
            hide_pin_previews: false,
            dark: false,
            material: 2,
            glass_style: GlassStyle::Frosted,
            horizontal: false,
            collapsed: false,
            shift_engine: None,
            engine: Engine::default(),
            custom_engine: String::new(),
            shift_custom_engine: String::new(),
            suggest_template: String::new(),
        }
    }
}

/// Material identifiers 0, 1 and 2 are present in existing saved sessions.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum GlassStyle {
    Frosted,
    Liquid,
    Mica,
}
impl GlassStyle {
    pub const ALL: [Self; 3] = [Self::Frosted, Self::Liquid, Self::Mica];
    pub const fn label(self) -> &'static str {
        match self {
            Self::Frosted => "Frosted",
            Self::Liquid => "Liquid",
            Self::Mica => "Mica",
        }
    }
    pub const fn material(self) -> u8 {
        match self {
            Self::Frosted => 0,
            Self::Mica => 1,
            Self::Liquid => 3,
        }
    }
    pub fn from_material(id: u64) -> Option<Self> {
        Self::ALL
            .into_iter()
            .find(|style| u64::from(style.material()) == id)
    }
}
impl Preferences {
    pub fn restore_glass(&mut self, active: Option<u64>, remembered: Option<u64>) {
        let active = active.and_then(GlassStyle::from_material);
        self.glass_style = active
            .or_else(|| remembered.and_then(GlassStyle::from_material))
            .unwrap_or(GlassStyle::Frosted);
        self.material = active.map_or(2, GlassStyle::material);
    }
    pub fn toggle_glass(&mut self) {
        self.material = if self.material == 2 {
            self.glass_style.material()
        } else {
            2
        };
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Engine {
    pub name: &'static str,
    pub query: &'static str,
}
impl Default for Engine {
    fn default() -> Self {
        ENGINES[0]
    }
}
impl Engine {
    pub const CUSTOM: Self = Self {
        name: "Custom",
        query: "",
    };
    pub fn restore(saved: Option<&str>) -> Self {
        // Existing Windows profiles used DuckDuckGo before the picker was added.
        match saved {
            None => ENGINES[1],
            Some(name) => ENGINES
                .iter()
                .find(|e| e.name == name)
                .copied()
                .unwrap_or_default(),
        }
    }
}
pub const ENGINES: &[Engine] = &[
    Engine {
        name: "Google",
        query: "https://www.google.com/search?q=",
    },
    Engine {
        name: "DuckDuckGo",
        query: "https://duckduckgo.com/?q=",
    },
    Engine {
        name: "Bing",
        query: "https://www.bing.com/search?q=",
    },
    Engine {
        name: "Ecosia",
        query: "https://www.ecosia.org/search?q=",
    },
    Engine {
        name: "Startpage",
        query: "https://www.startpage.com/sp/search?query=",
    },
    Engine {
        name: "Kagi",
        query: "https://kagi.com/search?q=",
    },
    Engine {
        name: "Brave Search",
        query: "https://search.brave.com/search?q=",
    },
    Engine {
        name: "Qwant",
        query: "https://www.qwant.com/?q=",
    },
    Engine::CUSTOM,
];

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn restores_old_and_new_profiles() {
        assert_eq!(Engine::restore(None).name, "DuckDuckGo");
        assert_eq!(Engine::default().name, "Google");
        for &engine in ENGINES {
            assert!(Engine::restore(Some(engine.name)) == engine);
        }
    }
}
