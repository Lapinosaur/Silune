//! Appearance settings whose values are shared by the native chrome and home renderer.
use crate::components::Value;
use crate::*;
use rusqlite::params;
use std::collections::BTreeMap;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Item {
    DoorsUp,
    AutoHide,
    Slides,
    DarkenPages,
    FadeScrollbars,
    TabLayout,
    FirmDetach,
    WrapRows,
    InspectorAppearance,
    Player,
    SystemPlayer,
    FloatFlick,
    HoldHistory,
    DownloadMotion,
    PowerSaver,
    FoldIcons,
    NarrowIcons,
    AddressShown,
    AddressWidth,
    AddressPlace,
    BookmarksBar,
    BookmarksSide,
    BookmarksIcons,
    BookmarksHome,
    SystemTheme,
    LoadingLine,
    ReadingProgress,
    ToolbarLeft,
    SidebarButton,
    Cards,
    FullscreenCard,
    Compact,
    Roomy,
    HighContrast,
    PinCounts,
    ReduceMotion,
    Back,
    Forward,
    Reload,
    Extensions,
    Bookmarks,
    Profile,
    Solid,
    GradientFrom,
    GradientTo,
    Angle,
    Intensity,
    ChooseImage,
}
impl Item {
    pub fn label(self) -> &'static str {
        match self {
            Self::DoorsUp => "Buttons at the top",
            Self::AutoHide => "Hide the column until the pointer reaches the edge",
            Self::Slides => "Slide the column in and out",
            Self::DarkenPages => "Darken pages that stay light",
            Self::FadeScrollbars => "Fade scroll bars when scrolling stops",
            Self::TabLayout => "Tab layout",
            Self::FirmDetach => "Tab detachment sensitivity",
            Self::WrapRows => "Wrap tabs into rows on hover or focus",
            Self::InspectorAppearance => "Web Inspector appearance",
            Self::Player => "Show media playing in other tabs",
            Self::SystemPlayer => "Floating video player",
            Self::FloatFlick => "Flick the floating video to a corner",
            Self::HoldHistory => "Hold Back or Forward to show history",
            Self::DownloadMotion => "Animate downloads",
            Self::PowerSaver => "Save power in Energy Saver",
            Self::FoldIcons => "Fold to icons",
            Self::NarrowIcons => "Narrow to icons",
            Self::AddressShown => "Always show the address bar",
            Self::AddressWidth => "Address bar width",
            Self::AddressPlace => "Address bar position",
            Self::BookmarksBar => "Show bookmarks bar",
            Self::BookmarksSide => "Bookmarks in the sidebar",
            Self::BookmarksIcons => "Bookmark icons only",
            Self::BookmarksHome => "Bookmarks on new tabs only",
            Self::SystemTheme => "Follow Windows appearance",
            Self::ReadingProgress => "Show reading progress in tabs",
            Self::LoadingLine => "Show loading progress at the top of the page",
            Self::ToolbarLeft => "Back, forward and reload on the left",
            Self::SidebarButton => "Sidebar button",
            Self::Cards => "The page as a card",
            Self::FullscreenCard => "Keep the card in full screen",
            Self::Compact => "Shorter tab bar",
            Self::Roomy => "Roomier tabs",
            Self::HighContrast => "High-contrast tab titles",
            Self::PinCounts => "Show counts on pins",
            Self::ReduceMotion => "Reduce animations",
            Self::Back => "Show Back button",
            Self::Forward => "Show Forward button",
            Self::Reload => "Show Reload button",
            Self::Extensions => "Show Extensions button",
            Self::Bookmarks => "Show Bookmarks button",
            Self::Profile => "Show Profile button",
            Self::Solid => "Use one background colour",
            Self::GradientFrom => "First colour in the blend",
            Self::GradientTo => "Second colour in the blend",
            Self::Angle => "Direction of the colour blend",
            Self::Intensity => "How strongly the background shows",
            Self::ChooseImage => "Home image",
        }
    }
    fn key(self) -> &'static str {
        match self {
            Self::DoorsUp => "sidebar.doorsUp",
            Self::AutoHide => "sidebar.hides",
            Self::Slides => "sidebar.slides",
            Self::DarkenPages => "pages.dusk",
            Self::FadeScrollbars => "scrollbars.fade",
            Self::TabLayout => "tabs.layout",
            Self::FirmDetach => "tabs.firmDetach",
            Self::WrapRows => "tabs.wrapRows",
            Self::InspectorAppearance => "inspector.colors",
            Self::Player => "sidebar.player",
            Self::SystemPlayer => "float.style",
            Self::FloatFlick => "float.flicks",
            Self::HoldHistory => "swipe.history",
            Self::DownloadMotion => "motion.downloads",
            Self::PowerSaver => "motion.light",
            Self::FoldIcons => "sidebar.foldIcons",
            Self::NarrowIcons => "sidebar.narrowIcons",
            Self::AddressShown => "address.shown",
            Self::AddressWidth => "address.width",
            Self::AddressPlace => "address.place",
            Self::BookmarksBar => "bookmarks.bar",
            Self::BookmarksSide => "bookmarks.side",
            Self::BookmarksIcons => "bookmarks.iconsOnly",
            Self::BookmarksHome => "bookmarks.newTabOnly",
            Self::SystemTheme => "look.system",
            Self::LoadingLine => "fold.loadingLine",
            Self::ReadingProgress => "tabs.readingProgress",
            Self::ToolbarLeft => "toolbar.left",
            Self::SidebarButton => "sidebar.foldButton",
            Self::Cards => "layout.cards",
            Self::FullscreenCard => "layout.cardsFullScreen",
            Self::Compact => "tabs.compact",
            Self::Roomy => "sidebar.roomy",
            Self::HighContrast => "tabs.highContrast",
            Self::PinCounts => "tabs.pinCounts",
            Self::ReduceMotion => "motion.instant",
            Self::Back => "show.back",
            Self::Forward => "show.forward",
            Self::Reload => "show.reload",
            Self::Extensions => "show.extensions",
            Self::Bookmarks => "show.bookmarks",
            Self::Profile => "show.profile",
            Self::Solid => "home.solid",
            Self::GradientFrom => "home.gradient.from",
            Self::GradientTo => "home.gradient.to",
            Self::Angle => "home.angle",
            Self::Intensity => "home.intensity",
            Self::ChooseImage => "home.image.choose",
        }
    }
    fn initial(self) -> i64 {
        match self {
            Self::FloatFlick
            | Self::HoldHistory
            | Self::Player
            | Self::Cards
            | Self::ReadingProgress
            | Self::SystemTheme
            | Self::WrapRows
            | Self::ToolbarLeft
            | Self::PinCounts
            | Self::Back
            | Self::Forward
            | Self::Reload
            | Self::Extensions
            | Self::Bookmarks
            | Self::Profile => 1,
            Self::Solid => 0xe8dfd0,
            Self::GradientFrom => 0xe9b8a0,
            Self::GradientTo => 0x8e86b8,
            Self::Angle => 150,
            Self::Intensity => 100,
            _ => 0,
        }
    }
    pub fn enabled(self, app: &App) -> bool {
        match self {
            Self::FloatFlick => !app.visual.on(Self::SystemPlayer),
            Self::InspectorAppearance => app.current().is_some_and(|t| t.web.is_some()),
            Self::DoorsUp | Self::AutoHide | Self::Slides | Self::FoldIcons | Self::NarrowIcons => {
                !app.preferences.horizontal
            }
            Self::WrapRows => app.preferences.horizontal,
            Self::AddressWidth => app.visual.on(Self::AddressShown) && app.preferences.horizontal,
            Self::AddressPlace => app.visual.on(Self::AddressShown) && !app.preferences.horizontal,
            Self::BookmarksSide => app.visual.on(Self::BookmarksBar) && !app.preferences.horizontal,
            Self::BookmarksIcons => app.visual.on(Self::BookmarksBar),
            Self::BookmarksHome => app.visual.on(Self::BookmarksBar) && !app.bookmarks_in_side(),
            _ => true,
        }
    }
    pub fn value(self, app: &App) -> Value {
        let v = app.visual.number(self);
        match self {
            Self::SystemPlayer => Value::Text(
                if v == 0 {
                    "Silune window"
                } else {
                    "System picture-in-picture"
                }
                .into(),
            ),
            Self::FirmDetach => Value::Detach {
                firm: v != 0,
                travel: app.detach_trial.map(|s| s.1),
            },
            Self::Cards if app.compact_window_choices() => Value::Preview(
                if v != 0 { "As a card" } else { "Edge to edge" }.into(),
                crate::option_preview::Sample::PageFrame(v != 0),
            ),
            Self::TabLayout => Value::Preview(
                ["Top", "Left", "Right", "Icons only"][app.tab_layout_index()].into(),
                crate::option_preview::Sample::Tabs(app.tab_layout_index()),
            ),
            Self::InspectorAppearance => Value::Text("DevTools preferences".into()),
            Self::AddressPlace => {
                Value::Text(if v == 0 { "Sidebar" } else { "Above the page" }.into())
            }
            Self::AddressWidth => Value::Text(if v == 0 { "Small" } else { "Medium" }.into()),
            Self::Solid => Value::Illustrated(
                "Fill the page with this colour.",
                format!("#{v:06X}"),
                Some(crate::option_preview::Sample::Colour(v as u32)),
            ),
            Self::GradientFrom | Self::GradientTo | Self::Angle => {
                let blend = app.current_gradient();
                let (help, value) = match self {
                    Self::GradientFrom => (
                        "Colour where the blend begins.",
                        format!("#{:06X}", blend.start),
                    ),
                    Self::GradientTo => (
                        "Colour where the blend ends.",
                        format!("#{:06X}", blend.end),
                    ),
                    _ => (
                        "Rotate the blend across the page.",
                        format!("{}°", blend.angle.round()),
                    ),
                };
                Value::Illustrated(
                    help,
                    value,
                    Some(match self {
                        Self::GradientFrom | Self::GradientTo => {
                            crate::option_preview::Sample::BlendStop(
                                blend,
                                self == Self::GradientFrom,
                            )
                        }
                        _ => crate::option_preview::Sample::BlendDirection(blend),
                    }),
                )
            }
            Self::Intensity => Value::Illustrated(
                "0% hides the background. 100% shows its full colour.",
                String::new(),
                app.background_sample(if app.preferences.background == 0 {
                    app.preferences.previous_background.max(1)
                } else {
                    app.preferences.background
                }),
            ),
            Self::ChooseImage => Value::Illustrated(
                "Use a photo from your computer.",
                if app.wallpaper.is_some() {
                    "Manage…"
                } else {
                    "Upload…"
                }
                .into(),
                app.background_sample(home::IMAGE),
            ),
            _ => Value::Toggle(v != 0),
        }
    }
    pub unsafe fn activate(self, app: &mut App, x: f32, y: f32) -> Result<()> {
        match self {
            Self::WrapRows => app.toggle_strip_wrap()?,
            Self::FirmDetach => {
                if let Some(i) = app.choose_samples(
                    x,
                    y,
                    ["Standard", "Firm"].into_iter().map(|label| (label, None)),
                    usize::from(app.visual.on(self)),
                )? {
                    app.store_visual(&[(self, i as i64)])?;
                }
            }
            Self::Cards if app.compact_window_choices() => {
                let current = usize::from(!app.visual.on(self));
                if let Some(i) = app.choose_samples(
                    x,
                    y,
                    ["As a card", "Edge to edge"]
                        .into_iter()
                        .enumerate()
                        .map(|(i, label)| {
                            (
                                label,
                                Some(crate::option_preview::Sample::PageFrame(i == 0)),
                            )
                        }),
                    current,
                )? {
                    app.store_visual(&[(self, i64::from(i == 0))])?;
                    app.apply_visual();
                }
            }
            Self::TabLayout => {
                let options = ["Top", "Left", "Right", "Icons only"];
                if let Some(i) = app.choose_samples(
                    x,
                    y,
                    options
                        .into_iter()
                        .enumerate()
                        .map(|(i, label)| (label, Some(crate::option_preview::Sample::Tabs(i)))),
                    app.tab_layout_index(),
                )? {
                    app.select_tab_layout(i)?;
                }
            }
            Self::InspectorAppearance => {
                if let Some((id, web)) = app.current().and_then(|t| Some((t.id, t.web.clone()?))) {
                    let reply=MessageBoxW(Some(app.hwnd),w!("In DevTools, press F1 and choose Preferences > Appearance > Theme. Choose Dark to keep the inspector dark independently of the browser, or select a Chromium editor theme."),w!("Web Inspector appearance"),MB_OKCANCEL | MB_ICONINFORMATION);
                    if reply == IDOK {
                        app.action(Action::Settings)?;
                        crate::page_activity::open_inspector(id, &web)?;
                    }
                }
            }
            Self::ChooseImage => {
                if app.wallpaper.is_some() {
                    match app.choose_symbols(
                        x,
                        y,
                        [
                            ("Replace image…", Some(include_str!("../assets/upload.svg"))),
                            ("Remove image", None),
                        ]
                        .into_iter(),
                        None,
                    )? {
                        Some(0) => {}
                        Some(1) => return app.remove_home_image(),
                        _ => return Ok(()),
                    }
                }
                if app.choose_wallpaper()? {
                    app.preferences.background = home::IMAGE;
                    app.refresh_home_theme()?;
                }
            }
            Self::Solid | Self::GradientFrom | Self::GradientTo => {
                let base = app.current_gradient();
                let initial = match self {
                    Self::Solid => app.visual.number(self) as u32,
                    Self::GradientFrom => base.start,
                    _ => base.end,
                };
                let preview = match self {
                    Self::GradientFrom => color_picker::Preview::Start(base),
                    Self::GradientTo => color_picker::Preview::End(base),
                    _ => color_picker::Preview::Solid,
                };
                let recent = app.visual.recent_colours();
                if let Some(rgb) =
                    color_picker::choose(app.hwnd, self.label(), initial, preview, &recent)?
                {
                    if self == Self::Solid {
                        app.write_visual(&[(self, i64::from(rgb))], Some(rgb))?;
                        app.preferences.background = 1;
                    } else {
                        let mut b = base;
                        if self == Self::GradientFrom {
                            b.start = rgb;
                        } else {
                            b.end = rgb;
                        }
                        app.set_gradient(b, Some(rgb))?;
                    }
                    app.refresh_home_theme()?;
                }
            }
            Self::Angle => {
                let mut gradient = app.current_gradient();
                if let Some(angle) = color_picker::direction::choose(app.hwnd, gradient)? {
                    gradient.angle = angle;
                    app.set_gradient(gradient, None)?;
                    app.refresh_home_theme()?;
                }
            }
            Self::Intensity => {}
            Self::SystemTheme => {
                app.save_appearance(!app.visual.on(self), app.preferences.dark)?;
            }
            _ => {
                app.store_visual(&[(self, i64::from(!app.visual.on(self)))])?;
                app.apply_visual();
                if matches!(self, Self::DarkenPages | Self::FadeScrollbars) {
                    for tab in app.pages() {
                        app.apply_page_appearance(tab)?;
                    }
                }
            }
        }
        app.invalidate();
        Ok(())
    }
}

#[derive(Default, Clone, Eq, PartialEq)]
pub struct Visual(BTreeMap<String, i64>);
const COLOUR_HISTORY: [&str; 6] = [
    "home.recent.0",
    "home.recent.1",
    "home.recent.2",
    "home.recent.3",
    "home.recent.4",
    "home.recent.5",
];
impl Visual {
    fn recent_colours(&self) -> Vec<u32> {
        COLOUR_HISTORY
            .iter()
            .filter_map(|k| self.0.get(*k).copied())
            .filter(|v| (0..=0xffffff).contains(v))
            .map(|v| v as u32)
            .collect()
    }
    pub fn load(db: &rusqlite::Connection) -> rusqlite::Result<Self> {
        let mut stmt = db.prepare("SELECT key,value FROM visual_preferences")?;
        let rows = stmt
            .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?
            .collect::<rusqlite::Result<_>>()?;
        Ok(Self(rows))
    }
    pub fn on(&self, item: Item) -> bool {
        self.number(item) != 0
    }
    pub fn number(&self, item: Item) -> i64 {
        self.0
            .get(item.key())
            .copied()
            .unwrap_or_else(|| item.initial())
    }
    pub fn background(&self, index: usize) -> home::Background {
        let mut b = home::BACKGROUNDS[index];
        if index == 1 {
            b.start = self.number(Item::Solid) as u32;
            b.end = b.start;
        }
        if index == home::CUSTOM {
            b.start = self.number(Item::GradientFrom) as u32;
            b.end = self.number(Item::GradientTo) as u32;
            b.angle = self.number(Item::Angle).clamp(0, 360) as f32;
        }
        b
    }
}
impl App {
    pub(crate) unsafe fn init_visual(&mut self) -> Result<()> {
        // Older releases kept the manual colour in the primary window's saved session.
        self.library.execute_batch(
            "CREATE TABLE IF NOT EXISTS visual_preferences(key TEXT PRIMARY KEY,value INTEGER NOT NULL);
             INSERT OR IGNORE INTO visual_preferences(key,value)
             SELECT 'look.system',0 FROM session WHERE id=1 AND json_type(CASE WHEN json_valid(state) THEN state END,'$.dark') IN ('true','false');
             INSERT OR IGNORE INTO visual_preferences(key,value) VALUES ('look.system',1);
             INSERT OR IGNORE INTO visual_preferences(key,value)
             SELECT 'look.manualDark',json_extract(state,'$.dark') FROM session WHERE id=1
             AND json_type(CASE WHEN json_valid(state) THEN state END,'$.dark') IN ('true','false');",
        ).map_err(spaces::database_error)?;
        self.visual = Visual::load(&self.library).map_err(spaces::database_error)?;
        self.sync_effects();
        self.follow_windows_appearance()
    }
    pub(crate) unsafe fn reload_visual(&mut self) -> Result<()> {
        let next = Visual::load(&self.library).map_err(spaces::database_error)?;
        if next != self.visual {
            self.visual = next;
            let previous_dark = self.preferences.dark;
            self.follow_windows_appearance()?;
            self.apply_visual();
            if self.preferences.dark == previous_dark {
                for tab in self.pages() {
                    self.apply_page_appearance(tab)?;
                }
                self.refresh_home_theme()?;
            }
        }
        Ok(())
    }
    pub(crate) fn store_visual(&mut self, changes: &[(Item, i64)]) -> Result<()> {
        self.write_visual(changes, None)
    }
    fn write_visual(&mut self, changes: &[(Item, i64)], recent: Option<u32>) -> Result<()> {
        let tx = self.library.transaction().map_err(spaces::database_error)?;
        for (item, value) in changes {
            tx.execute("INSERT INTO visual_preferences(key,value) VALUES(?,?) ON CONFLICT(key) DO UPDATE SET value=excluded.value",params![item.key(),value]).map_err(spaces::database_error)?;
        }
        // Merge the strip inside the same write transaction as the theme setting.
        let history = if let Some(rgb) = recent {
            let mut history = vec![i64::from(rgb)];
            let mut list=tx.prepare_cached("SELECT value FROM visual_preferences WHERE key GLOB 'home.recent.[0-5]' AND value BETWEEN 0 AND 16777215 ORDER BY key").map_err(spaces::database_error)?;
            let rows = list
                .query_map([], |r| r.get::<_, i64>(0))
                .map_err(spaces::database_error)?;
            for value in rows {
                let value = value.map_err(spaces::database_error)?;
                if !history.contains(&value) && history.len() < COLOUR_HISTORY.len() {
                    history.push(value);
                }
            }
            for (key, value) in COLOUR_HISTORY.iter().zip(&history) {
                tx.execute(
                    "INSERT OR REPLACE INTO visual_preferences(key,value) VALUES(?,?)",
                    params![key, value],
                )
                .map_err(spaces::database_error)?;
            }
            history
        } else {
            Vec::new()
        };
        tx.commit().map_err(spaces::database_error)?;
        for (key, value) in COLOUR_HISTORY.iter().zip(history) {
            self.visual.0.insert((*key).into(), value);
        }
        for (item, value) in changes {
            self.visual.0.insert(item.key().into(), *value);
        }
        Ok(())
    }
    pub(crate) unsafe fn refresh_home_theme(&mut self) -> Result<()> {
        if self.refresh_chrome_palette() {
            self.refresh_page_controls()?;
            if self.glance_visible() {
                self.refresh_glance()?;
            }
        }
        if self
            .pages()
            .any(|t| t.url == navigation::HOME && t.web.is_some())
        {
            let paint = home::background_paint(
                self.preferences.background,
                &self.visual,
                self.preferences.dark,
                self.wallpaper.as_ref().map(|w| w.encoded.as_str()),
            );
            let script = wide(&format!("if(location.href==='about:blank' && document.querySelector('.home-tiles'))document.documentElement.style.background={}", serde_json::json!(paint)));
            for web in self
                .pages()
                .filter(|t| t.url == navigation::HOME)
                .filter_map(|t| t.web.as_ref())
            {
                web.ExecuteScript(PCWSTR(script.as_ptr()), None)?;
            }
        }
        self.invalidate();
        Ok(())
    }
    unsafe fn remove_home_image(&mut self) -> Result<()> {
        self.library
            .execute("DELETE FROM wallpaper WHERE id=1", [])
            .map_err(spaces::database_error)?;
        self.wallpaper = None;
        if self.preferences.background == home::IMAGE {
            self.preferences.background = 0;
        }
        self.refresh_home_theme()
    }
    fn current_gradient(&self) -> home::Background {
        match self.preferences.background {
            i if (2..home::IMAGE).contains(&i) => self.visual.background(i),
            _ => self.visual.background(home::CUSTOM),
        }
    }
    fn set_gradient(&mut self, b: home::Background, recent: Option<u32>) -> Result<()> {
        self.write_visual(
            &[
                (Item::GradientFrom, b.start.into()),
                (Item::GradientTo, b.end.into()),
                (Item::Angle, b.angle.round() as i64),
            ],
            recent,
        )?;
        self.preferences.background = home::CUSTOM;
        Ok(())
    }
    pub(crate) fn intensity_value(&self) -> i64 {
        self.intensity_drag
            .map(|(_, _, v)| v)
            .unwrap_or_else(|| self.visual.number(Item::Intensity))
            .clamp(0, 100)
    }
    pub(crate) unsafe fn commit_intensity(&mut self, value: i64) -> Result<()> {
        if value != self.visual.number(Item::Intensity) {
            self.store_visual(&[(Item::Intensity, value)])?;
            self.refresh_home_theme()?;
        }
        self.invalidate();
        Ok(())
    }
    pub(crate) unsafe fn begin_intensity_drag(&mut self, l: LPARAM) -> bool {
        if !self.settings_open || self.settings_search.active() {
            return false;
        }
        let x = l.0 as i16 as f32 / self.scale;
        let y = (l.0 >> 16) as i16 as f32 / self.scale;
        let id = self.hit(x, y);
        if !(4000..5000).contains(&id) {
            return false;
        }
        let index = (id - 4000) as usize;
        if self.visible_settings().get(index)
            != Some(&setting_controls::Setting::Visual(Item::Intensity))
        {
            return false;
        }
        let r = self
            .settings_card()
            .intensity_track(index - self.settings_slice().start);
        let y = y + self.page_top() - 8.;
        if x < r.left - 8. || x > r.right + 8. || y < r.top || y > r.bottom {
            return false;
        }
        self.settings_focus = id;
        let _ = SetFocus(Some(self.hwnd));
        self.intensity_drag = Some((r.left, r.right, -1));
        SetCapture(self.hwnd);
        self.move_intensity_drag(l);
        true
    }
    pub(crate) unsafe fn move_intensity_drag(&mut self, l: LPARAM) {
        if let Some((left, right, v)) = self.intensity_drag {
            let x = l.0 as i16 as f32 / self.scale;
            let next = (((x - left) / (right - left)).clamp(0., 1.) * 100.).round() as i64;
            if next != v {
                self.intensity_drag = Some((left, right, next));
                self.invalidate();
            }
        }
    }
    unsafe fn apply_visual(&mut self) {
        if !self.visual.on(Item::Player) {
            self.release_player_pauses();
        }
        if let Some(p) = &self.floating_video {
            p.refresh(self);
        }
        self.sync_effects();
        if self.visual.on(Item::ReduceMotion) {
            self.effects.lens.clear();
        }
        self.reveal_active();
        self.layout();
        self.invalidate();
    }
    pub(crate) unsafe fn choose_appearance(&mut self, x: f32, y: f32) -> Result<()> {
        let options = ["Light", "Dark", "System"];
        let current = if self.visual.on(Item::SystemTheme) {
            2
        } else {
            usize::from(self.preferences.dark)
        };
        if let Some(index) = self.choose(x, y, options.into_iter(), options[current])? {
            self.save_appearance(index == 2, index == 1)?;
        }
        Ok(())
    }
    pub(crate) unsafe fn verify_visual_controls(&mut self) -> Result<bool> {
        // The beginning of the integration fixture runs with fresh window preferences.
        let mut before = RECT::default();
        GetClientRect(self.host, &mut before)?;
        let mut checks = !self.visual.on(Item::Roomy);
        Item::Roomy.activate(self, 0., 0.)?;
        checks &= self.pin_size() == 44. && self.row_step() == 38.;
        Item::Roomy.activate(self, 0., 0.)?;
        Item::Cards.activate(self, 0., 0.)?;
        let mut expanded = RECT::default();
        GetClientRect(self.host, &mut expanded)?;
        checks &= self.card_gap() == 0. && expanded.bottom > before.bottom;
        Item::Cards.activate(self, 0., 0.)?;
        Item::Back.activate(self, 0., 0.)?;
        checks &= self.nav_controls().all(|(id, _)| id != 20)
            && !Visual::load(&self.library)
                .map_err(spaces::database_error)?
                .on(Item::Back);
        Item::Back.activate(self, 0., 0.)?;
        Item::ReduceMotion.activate(self, 0., 0.)?;
        checks &= !self.chrome_motion();
        Item::ReduceMotion.activate(self, 0., 0.)?;
        self.action(Action::Fullscreen)?;
        let edge = self.bounds();
        Item::FullscreenCard.activate(self, 0., 0.)?;
        checks &= self.bounds().bottom < edge.bottom && self.card_gap() == 8.;
        Item::FullscreenCard.activate(self, 0., 0.)?;
        checks &= self.bounds().bottom == edge.bottom && self.card_gap() == 0.;
        self.action(Action::Fullscreen)?;
        Ok(checks)
    }
    unsafe fn save_appearance(&mut self, system: bool, dark: bool) -> Result<()> {
        self.library.execute(
            "INSERT INTO visual_preferences(key,value) VALUES ('look.system',?1),('look.manualDark',?2)
             ON CONFLICT(key) DO UPDATE SET value=excluded.value",
            params![system, dark],
        ).map_err(spaces::database_error)?;
        self.visual
            .0
            .insert(Item::SystemTheme.key().into(), i64::from(system));
        self.visual
            .0
            .insert("look.manualDark".into(), i64::from(dark));
        self.follow_windows_appearance()?;
        self.invalidate();
        Ok(())
    }
    pub(crate) unsafe fn follow_windows_appearance(&mut self) -> Result<()> {
        if !self.visual.on(Item::SystemTheme) {
            return self.set_dark_appearance(self.visual.0.get("look.manualDark") == Some(&1));
        }
        use windows::Win32::System::Registry::*;
        let mut light = 1u32;
        let mut len = 4;
        let status = RegGetValueW(
            HKEY_CURRENT_USER,
            w!("Software\\Microsoft\\Windows\\CurrentVersion\\Themes\\Personalize"),
            w!("AppsUseLightTheme"),
            RRF_RT_REG_DWORD,
            None,
            Some((&mut light as *mut u32).cast()),
            Some(&mut len),
        );
        self.set_dark_appearance(status.is_ok() && light == 0)
    }
    pub(crate) fn top_line(&self) -> f32 {
        if self.visual.on(Item::LoadingLine)
            && self.fullscreen_tab().is_none()
            && !self.settings_open
            && !self.field_open
        {
            2.
        } else {
            0.
        }
    }
    pub(crate) fn chrome_motion(&self) -> bool {
        self.motion
            && !self.visual.on(Item::ReduceMotion)
            && !(self.effects.power_saver && self.visual.on(Item::PowerSaver))
    }
    pub(crate) fn row_step(&self) -> f32 {
        if self.visual.on(Item::Roomy) {
            38.
        } else {
            30.
        }
    }
    pub(crate) fn pin_size(&self) -> f32 {
        if self.visual.on(Item::Roomy) {
            44.
        } else {
            34.
        }
    }
    pub(crate) fn card_gap(&self) -> f32 {
        if self.fullscreen_tab().is_some() {
            return 0.;
        }
        if self.visual.on(Item::Cards)
            && (self.presentation.is_none() || self.visual.on(Item::FullscreenCard))
        {
            8.
        } else {
            0.
        }
    }
    pub(crate) fn nav_controls(&self) -> impl Iterator<Item = (i32, graphics::Icon)> + '_ {
        [
            (Item::Back, 20, graphics::Icon::Back),
            (Item::Forward, 21, graphics::Icon::Forward),
            (Item::Reload, 22, graphics::Icon::Reload),
        ]
        .into_iter()
        .filter(|(i, _, _)| self.visual.on(*i))
        .map(|(_, id, icon)| (id, icon))
    }
    pub(crate) fn column_buttons(&self) -> impl Iterator<Item = (i32, graphics::Icon)> + '_ {
        use graphics::Icon;
        [
            (Item::Extensions, 24, Icon::Puzzle),
            (Item::Bookmarks, 3, Icon::Bookmark),
            (Item::Profile, 27, Icon::Profile),
        ]
        .into_iter()
        .filter(|(item, _, _)| {
            self.visual.on(*item)
                && (*item != Item::Profile || self.workspace.shelves.profile_count > 1)
        })
        .map(|(_, id, icon)| (id, icon))
        .chain(self.pinned_extension_buttons())
    }
    pub(crate) fn strip_buttons_start(&self) -> f32 {
        self.width - 40. - self.strip_space_width() - 26. * self.column_buttons().count() as f32
    }
    pub(crate) fn strip_buttons(&self) -> impl Iterator<Item = (i32, graphics::Icon, f32)> + '_ {
        let start = self.strip_buttons_start();
        self.column_buttons()
            .enumerate()
            .map(move |(n, (id, icon))| (id, icon, start + n as f32 * 26.))
    }
    pub(crate) fn footer_controls(&self) -> impl Iterator<Item = (i32, graphics::Icon)> + '_ {
        use graphics::Icon;
        [
            (2, Icon::Settings),
            (24, Icon::Puzzle),
            (3, Icon::Bookmark),
            (4, Icon::History),
            (5, Icon::Download),
            (6, Icon::Sidebar),
            (7, Icon::Spaces),
            (27, Icon::Profile),
        ]
        .into_iter()
        .filter(|(id, _)| match id {
            5 => self.download_shelf.show_button() && self.top_door(5).is_none(),
            24 => {
                self.visual.on(Item::Extensions)
                    && !self.page_toolbar()
                    && self.top_door(24).is_none()
            }
            3 => self.visual.on(Item::Bookmarks) && self.top_door(3).is_none(),
            7 => self.workspace.on(workspace_settings::Item::Spaces),
            27 => self.visual.on(Item::Profile) && self.workspace.shelves.profile_count > 1,
            _ => true,
        })
        .chain(self.pinned_extension_buttons())
    }
}

impl App {
    pub(crate) fn theme_swatches(
        &self,
    ) -> Vec<(i32, windows::Win32::Graphics::Direct2D::Common::D2D_RECT_F)> {
        if !self.settings_open
            || self.settings_page != Page::Themes
            || self.settings_search.active()
        {
            return Vec::new();
        }
        let row = self.settings_card().row(0);
        let width = ((row.right - row.left) / home::BACKGROUNDS.len() as f32).min(70.);
        if width < 16. {
            return Vec::new();
        }
        (0..home::BACKGROUNDS.len())
            .map(|i| {
                let x = row.left + i as f32 * width;
                (
                    9300 + i as i32,
                    rect(x, row.top - 49., x + width - 5., row.top - 8.),
                )
            })
            .collect()
    }
    pub(crate) unsafe fn paint_theme_swatches(&self, ink: u32, muted: u32) -> Result<()> {
        let g = &self.graphics;
        for (id, r) in self.theme_swatches() {
            let i = (id - 9300) as usize;
            let preview = rect(r.left + 2., r.top + 2., r.right - 2., r.bottom - 15.);
            if let Some(sample) = self.background_sample(i) {
                sample.paint(g, preview, muted);
            } else {
                g.icon(
                    graphics::Icon::Upload,
                    (r.left + r.right) * 0.5,
                    preview.top + 10.,
                    12.,
                    muted,
                );
            }
            if self.preferences.background == i || self.settings_focus == id || self.hover == id {
                g.border(r, 4., ink, 0.85);
            }
            g.centered(
                home::BACKGROUNDS[i].name,
                rect(r.left, r.bottom - 15., r.right, r.bottom),
                9.,
                ink,
            );
        }
        Ok(())
    }
    pub(crate) unsafe fn select_home_background(&mut self, index: usize) -> Result<()> {
        if index < home::BACKGROUNDS.len()
            && (index != home::IMAGE || self.wallpaper.is_some() || self.choose_wallpaper()?)
        {
            if index == 0 && self.preferences.background != 0 {
                self.preferences.previous_background = self.preferences.background;
            }
            self.preferences.background = index;
            self.refresh_home_theme()?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn custom_theme_survives_storage_and_matches_the_home_document() -> rusqlite::Result<()> {
        let db = rusqlite::Connection::open_in_memory()?;
        db.execute_batch("CREATE TABLE visual_preferences(key TEXT PRIMARY KEY,value INTEGER NOT NULL);
            INSERT INTO visual_preferences VALUES('home.gradient.from',1193046),('home.gradient.to',11259375),('home.angle',265),('home.intensity',75);")?;
        let visual = Visual::load(&db)?;
        let b = visual.background(home::CUSTOM);
        assert_eq!((b.start, b.end, b.angle as u16), (0x123456, 0xabcdef, 265));
        let html = home::document(home::CUSTOM, &visual, false, None, "", "");
        assert!(html.contains("265deg,#123456,#abcdef"));
        assert!(html.contains("rgba(255,255,255,0.25)"));
        Ok(())
    }
}
