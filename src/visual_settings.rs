//! Appearance settings whose values are shared by the native chrome and home renderer.
use crate::components::Value;
use crate::*;
use rusqlite::params;
use std::collections::BTreeMap;
use windows::Win32::UI::Controls::Dialogs::{ChooseColorW, CC_FULLOPEN, CC_RGBINIT, CHOOSECOLORW};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Item {
    DoorsUp,
    AutoHide,
    Slides,
    DarkenPages,
    FadeScrollbars,
    TabLayout,
    InspectorAppearance,
    Player,
    SystemPlayer,
    FloatMinimize,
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
    RemoveImage,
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
            Self::InspectorAppearance => "Web Inspector appearance",
            Self::Player => "What’s playing in other tabs",
            Self::SystemPlayer => "The floating video",
            Self::FloatMinimize => "Minimize the floating video",
            Self::FloatFlick => "Flick the floating video to a corner",
            Self::HoldHistory => "Hold Back or Forward to pick from history",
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
            Self::LoadingLine => "Loading line along the page’s top",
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
            Self::Solid => "Solid colour",
            Self::GradientFrom => "Gradient start colour",
            Self::GradientTo => "Gradient end colour",
            Self::Angle => "Gradient angle",
            Self::Intensity => "Background intensity",
            Self::RemoveImage => "Remove home image",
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
            Self::InspectorAppearance => "inspector.colors",
            Self::Player => "sidebar.player",
            Self::SystemPlayer => "float.style",
            Self::FloatMinimize => "float.minimize",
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
            Self::RemoveImage => "home.remove",
        }
    }
    fn initial(self) -> i64 {
        match self {
            Self::FloatMinimize
            | Self::FloatFlick
            | Self::HoldHistory
            | Self::Player
            | Self::Cards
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
            Self::FloatMinimize | Self::FloatFlick => !app.visual.on(Self::SystemPlayer),
            Self::InspectorAppearance => app.current().is_some_and(|t| t.web.is_some()),
            Self::DoorsUp | Self::AutoHide | Self::Slides | Self::FoldIcons | Self::NarrowIcons => {
                !app.preferences.horizontal
            }
            Self::RemoveImage => app.wallpaper.is_some(),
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
                    "Search window"
                } else {
                    "System picture in picture"
                }
                .into(),
            ),
            Self::TabLayout => {
                Value::Text(["Top", "Left", "Right", "Icons only"][app.tab_layout_index()].into())
            }
            Self::InspectorAppearance => Value::Text("DevTools preferences".into()),
            Self::AddressPlace => {
                Value::Text(if v == 0 { "Sidebar" } else { "Above the page" }.into())
            }
            Self::AddressWidth => Value::Text(if v == 0 { "Small" } else { "Medium" }.into()),
            Self::Solid => Value::Text(format!("#{v:06X}")),
            Self::GradientFrom | Self::GradientTo | Self::Angle => {
                let b = app.current_gradient();
                Value::Text(match self {
                    Self::GradientFrom => format!("#{:06X}", b.start),
                    Self::GradientTo => format!("#{:06X}", b.end),
                    _ => format!("{}°", b.angle.round()),
                })
            }
            Self::Intensity => Value::Text(format!("{v}%")),
            Self::RemoveImage => Value::Text(
                if app.wallpaper.is_some() {
                    "Remove"
                } else {
                    "No image"
                }
                .into(),
            ),
            _ => Value::Toggle(v != 0),
        }
    }
    pub unsafe fn activate(self, app: &mut App) -> Result<()> {
        match self {
            Self::TabLayout => {
                let options = ["Top", "Left", "Right", "Icons only"];
                let mut cursor = POINT::default();
                GetCursorPos(&mut cursor)?;
                ScreenToClient(app.hwnd, &mut cursor).ok()?;
                if let Some(i) = app.choose(
                    cursor.x as f32 / app.scale,
                    cursor.y as f32 / app.scale,
                    options.into_iter(),
                    options[app.tab_layout_index()],
                )? {
                    app.select_tab_layout(i)?;
                }
            }
            Self::InspectorAppearance => {
                if let Some(web) = app.current().and_then(|t| t.web.clone()) {
                    let reply=MessageBoxW(Some(app.hwnd),w!("In DevTools, press F1 and choose Preferences > Appearance > Theme. Choose Dark to keep the inspector dark independently of the browser, or select a Chromium editor theme."),w!("Web Inspector appearance"),MB_OKCANCEL | MB_ICONINFORMATION);
                    if reply == IDOK {
                        app.action(Action::Settings)?;
                        web.OpenDevToolsWindow()?;
                    }
                }
            }
            Self::RemoveImage => {
                app.library
                    .execute("DELETE FROM wallpaper WHERE id=1", [])
                    .map_err(spaces::database_error)?;
                app.wallpaper = None;
                if app.preferences.background == home::IMAGE {
                    app.preferences.background = 0;
                }
                app.refresh_home_theme()?;
            }
            Self::Solid | Self::GradientFrom | Self::GradientTo => {
                let base = app.current_gradient();
                let initial = match self {
                    Self::Solid => app.visual.number(self) as u32,
                    Self::GradientFrom => base.start,
                    _ => base.end,
                };
                if let Some(rgb) = pick_colour(app.hwnd, initial) {
                    if self == Self::Solid {
                        app.store_visual(&[(self, i64::from(rgb))])?;
                        app.preferences.background = 1;
                    } else {
                        let mut b = base;
                        if self == Self::GradientFrom {
                            b.start = rgb;
                        } else {
                            b.end = rgb;
                        }
                        app.set_gradient(b)?;
                    }
                    app.refresh_home_theme()?;
                }
            }
            Self::Angle | Self::Intensity => {
                let v = if self == Self::Angle {
                    app.current_gradient().angle as i64
                } else {
                    app.visual.number(self)
                };
                app.ask_name(NameTarget::ThemeNumber(self), &v.to_string())?;
            }
            _ => {
                app.store_visual(&[(self, i64::from(!app.visual.on(self)))])?;
                app.apply_visual();
                if matches!(self, Self::DarkenPages | Self::FadeScrollbars) {
                    for tab in app.pages() {
                        app.apply_page_appearance(tab)?;
                    }
                }
                if self == Self::SystemTheme {
                    app.follow_windows_appearance()?;
                }
            }
        }
        app.invalidate();
        Ok(())
    }
}

fn swap_rgb(rgb: u32) -> u32 {
    ((rgb & 255) << 16) | (rgb & 0xff00) | ((rgb >> 16) & 255)
}
unsafe fn pick_colour(owner: HWND, rgb: u32) -> Option<u32> {
    let mut custom = [COLORREF(0xffffff); 16];
    let mut dlg = CHOOSECOLORW {
        lStructSize: size_of::<CHOOSECOLORW>() as u32,
        hwndOwner: owner,
        rgbResult: COLORREF(swap_rgb(rgb)),
        lpCustColors: custom.as_mut_ptr(),
        Flags: CC_FULLOPEN | CC_RGBINIT,
        ..Default::default()
    };
    ChooseColorW(&mut dlg)
        .as_bool()
        .then(|| swap_rgb(dlg.rgbResult.0))
}

#[derive(Default, Clone, Eq, PartialEq)]
pub struct Visual(BTreeMap<String, i64>);
impl Visual {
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
        self.library.execute_batch("CREATE TABLE IF NOT EXISTS visual_preferences(key TEXT PRIMARY KEY,value INTEGER NOT NULL)").map_err(spaces::database_error)?;
        self.visual = Visual::load(&self.library).map_err(spaces::database_error)?;
        self.sync_effects();
        Ok(())
    }
    pub(crate) unsafe fn reload_visual(&mut self) -> Result<()> {
        let next = Visual::load(&self.library).map_err(spaces::database_error)?;
        if next != self.visual {
            self.visual = next;
            for tab in self.pages() {
                self.apply_page_appearance(tab)?;
            }
            self.apply_visual();
            self.follow_windows_appearance()?;
            self.refresh_home_theme()?;
        }
        Ok(())
    }
    pub(crate) fn store_visual(&mut self, changes: &[(Item, i64)]) -> Result<()> {
        let tx = self.library.transaction().map_err(spaces::database_error)?;
        for (item, value) in changes {
            tx.execute("INSERT INTO visual_preferences(key,value) VALUES(?,?) ON CONFLICT(key) DO UPDATE SET value=excluded.value",params![item.key(),value]).map_err(spaces::database_error)?;
        }
        tx.commit().map_err(spaces::database_error)?;
        for (item, value) in changes {
            self.visual.0.insert(item.key().into(), *value);
        }
        Ok(())
    }
    pub(crate) unsafe fn refresh_home_theme(&mut self) -> Result<()> {
        let ids: Vec<_> = self
            .pages()
            .filter(|t| t.url == navigation::HOME && t.web.is_some())
            .map(|t| t.id)
            .collect();
        for id in ids {
            self.navigate_tab(id)?;
        }
        self.invalidate();
        Ok(())
    }
    fn current_gradient(&self) -> home::Background {
        match self.preferences.background {
            i if (2..home::IMAGE).contains(&i) => self.visual.background(i),
            _ => self.visual.background(home::CUSTOM),
        }
    }
    fn set_gradient(&mut self, b: home::Background) -> Result<()> {
        self.store_visual(&[
            (Item::GradientFrom, b.start.into()),
            (Item::GradientTo, b.end.into()),
            (Item::Angle, b.angle.round() as i64),
        ])?;
        self.preferences.background = home::CUSTOM;
        Ok(())
    }
    pub(crate) unsafe fn set_theme_number(&mut self, item: Item, text: &str) -> Result<()> {
        let max = if item == Item::Angle { 360 } else { 100 };
        let Some(n) = text
            .trim()
            .parse::<i64>()
            .ok()
            .filter(|v| (0..=max).contains(v))
        else {
            self.open_settings_page(Page::Themes)?;
            return Err(Error::new(
                E_INVALIDARG,
                format!("Enter a whole number from 0 to {max}."),
            ));
        };
        if item == Item::Angle {
            let mut b = self.current_gradient();
            b.angle = n as f32;
            self.set_gradient(b)?;
        } else {
            self.store_visual(&[(Item::Intensity, n)])?;
        }
        self.refresh_home_theme()?;
        self.open_settings_page(Page::Themes)
    }
    unsafe fn apply_visual(&mut self) {
        if let Some(p) = &self.floating_video {
            p.refresh(self);
        }
        self.sync_effects();
        if self.visual.on(Item::ReduceMotion) {
            self.glide = None;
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
            self.store_visual(&[(Item::SystemTheme, i64::from(index == 2))])?;
            if index == 2 {
                self.follow_windows_appearance()?;
            } else if self.preferences.dark != (index == 1) {
                self.action(Action::Theme)?;
            }
            self.invalidate();
        }
        Ok(())
    }
    pub(crate) unsafe fn verify_visual_controls(&mut self) -> Result<bool> {
        // The beginning of the integration fixture runs with fresh window preferences.
        let mut before = RECT::default();
        GetClientRect(self.host, &mut before)?;
        let mut checks = !self.visual.on(Item::Roomy);
        Item::Roomy.activate(self)?;
        checks &= self.pin_size() == 44. && self.row_step() == 38.;
        Item::Roomy.activate(self)?;
        Item::Cards.activate(self)?;
        let mut expanded = RECT::default();
        GetClientRect(self.host, &mut expanded)?;
        checks &= self.card_gap() == 0. && expanded.bottom > before.bottom;
        Item::Cards.activate(self)?;
        Item::Back.activate(self)?;
        checks &= self.nav_controls().all(|(id, _)| id != 20)
            && !Visual::load(&self.library)
                .map_err(spaces::database_error)?
                .on(Item::Back);
        Item::Back.activate(self)?;
        Item::ReduceMotion.activate(self)?;
        checks &= !self.chrome_motion();
        Item::ReduceMotion.activate(self)?;
        self.action(Action::Fullscreen)?;
        let edge = self.bounds();
        Item::FullscreenCard.activate(self)?;
        checks &= self.bounds().bottom < edge.bottom && self.card_gap() == 8.;
        Item::FullscreenCard.activate(self)?;
        checks &= self.bounds().bottom == edge.bottom && self.card_gap() == 0.;
        self.action(Action::Fullscreen)?;
        Ok(checks)
    }
    pub(crate) unsafe fn follow_windows_appearance(&mut self) -> Result<()> {
        if !self.visual.on(Item::SystemTheme) {
            return Ok(());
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
        if status.is_ok() && self.preferences.dark != (light == 0) {
            self.action(Action::Theme)?;
        }
        Ok(())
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
                && (*item != Item::Profile || self.workspace.shelves.several_profiles)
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
            27 => self.visual.on(Item::Profile) && self.workspace.shelves.several_profiles,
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
            || !self.settings_search.query.is_empty()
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
            if i == 0 {
                g.border(preview, 2., muted, 0.65);
            } else if i == home::IMAGE {
                if let Some(image) = &self.wallpaper {
                    g.cover(&image.bitmap, preview);
                } else {
                    g.icon(
                        graphics::Icon::Add,
                        (r.left + r.right) * 0.5,
                        preview.top + 10.,
                        12.,
                        muted,
                    );
                }
            } else {
                g.gradient(preview, self.visual.background(i))?;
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
        if index < home::BACKGROUNDS.len() && (index != home::IMAGE || self.choose_wallpaper()?) {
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
        assert_eq!(swap_rgb(swap_rgb(b.start)), b.start);
        Ok(())
    }
}
