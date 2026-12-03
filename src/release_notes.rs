use crate::*;
use rusqlite::OptionalExtension;
pub const PAGE: &str = "aeris://releases";
pub const BUILD: i64 = 21;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Highlight {
    Glass,
    SiteStyles,
    Address,
    LazyTabs,
}
impl Highlight {
    pub const CURRENT: [Self; 4] = [Self::Glass, Self::SiteStyles, Self::Address, Self::LazyTabs];
    fn content(
        self,
    ) -> (
        &'static str,
        &'static str,
        graphics::Icon,
        Page,
        setting_controls::Setting,
    ) {
        use graphics::Icon;
        use setting_controls::Setting;
        match self {
            Self::Glass => (
                "Window glass", "Switch glass on and off while keeping your preferred style.",
                Icon::Sidebar, Page::Appearance, Setting::Material,
            ),
            Self::SiteStyles => (
                "Live site styles", "Write CSS for a site and see the result as you type. Saved rules also apply in other windows.",
                Icon::Bookmark, Page::Browsing, Setting::Input(input_settings::Item::SiteStyle),
            ),
            Self::Address => (
                "Edit the address in place", "Open the address field with Ctrl+L to search or change the page address.",
                Icon::Search, Page::Appearance, Setting::Visual(visual_settings::Item::AddressShown),
            ),
            Self::LazyTabs => (
                "Load background tabs on demand", "Open links in the background and load them when you select their tab.",
                Icon::History, Page::Tabs, Setting::Workspace(workspace_settings::Item::Lazy),
            ),
        }
    }
    pub fn title(self) -> &'static str {
        self.content().0
    }
    pub fn description(self) -> &'static str {
        self.content().1
    }
    pub fn icon(self) -> graphics::Icon {
        self.content().2
    }
    pub unsafe fn open(self, app: &mut App) -> Result<()> {
        let (_, _, _, page, setting) = self.content();
        app.reveal_settings_control(page, setting)
    }
}

pub fn document(style: &str) -> String {
    let notes=[
        ("20","Glass, tabs and page controls","Choose a window glass style, keep a site zoom level, and find tabs and pins from the new-tab field."),
        ("19","Site search and tab switching","Use Tab to search a site, return to links opened in the background, and edit new-tab sites in place."),
        ("18","Browser chrome and custom search","Configure toolbar buttons, enter a custom search template and manage individual extensions from Settings."),
        ("17","Home, Split View and shared reading","Use bookmarks on Home, move split panes, navigate a website side panel and return to the same passage in another window."),
        ("16","Settings and side panels","Install optional compressed Settings language packs or switch back to built-in English."),
        ("15","Sign-ins and workspace tools","Save accounts by site and profile, share workspace data, and use floating media controls."),
        ("14","Workspace and browsing controls","Set up the browser, manage pinned rows, choose how external links open, and enable developer tools on local sites. Windows updates are manual until a signed release channel is available."),
        ("13","Desktop and browser settings","Register Silune with Windows for web or email links. Open the address field from another app, preview links with Shift-click, and open them side by side with Alt-click. Share Personal bookmarks through a folder."),
        ("12","Searchable preferences","Find settings by keyword, open Advanced controls, import and export Spaces files, choose download destinations, and manage permissions and styles by site."),
        ("11","Sharper native controls","Text fields follow display scaling. Control alignment and native Settings navigation received rendering fixes."),
        ("10","Appearance and navigation","The initial frame and selected tab use the solid appearance. Settings search, an address-field veil and native navigation symbols were added."),
        ("09","Browser commands","Find in page, Reader, fullscreen and picture-in-picture gained browser commands. Session restore and shared tabs gained additional checks."),
        ("08","On-click extension access","Managed extensions can receive a site grant from an explicit click and lose it when the context changes."),
        ("07","Profiles, groups and site access","Move and group tabs, isolate Spaces and profiles, and restrict managed extensions to selected sites."),
        ("06","Glance and glass","Hover over pins to preview pages. Customize the wallpaper and glass appearance, manage extensions, and open a website in the side panel."),
        ("05","Browser workspace","The Windows prototype continued developing its native workspace and browser controls."),
        ("04","Page filtering","The built-in blocker gained cosmetic filtering on loaded pages."),
        ("03","Split View and downloads","View two pages side by side and follow downloads in WebView2."),
        ("02","Native frame and scrolling","Windows material selection, tab navigation and smooth HTML scrolling became available."),
        ("01","First Windows prototype","The first lightweight Windows prototype paired a native frame with the shared WebView2 runtime."),
    ];
    let mut out=format!("<!doctype html><html lang=en><meta charset=utf-8><title>Release notes</title><style>{}</style><style id=aeris-control-style>{style}</style><body class=library><h1>Release notes</h1><main>",crate::components::INTERNAL_PAGE_CSS);
    out.push_str(&format!("<section><h2>Build {BUILD} · Highlights</h2><p>The Windows browser is now called Silune. Your existing profiles, bookmarks and saved settings carry over.</p>"));
    for item in Highlight::CURRENT {
        out.push_str(&format!(
            "<h3>{}</h3><p>{}</p>",
            library::escape(item.title()),
            library::escape(item.description()).replace("Ctrl+L",r#"<button data-silune-keys="Ctrl+L" data-tip="Press these keys to open the address field.">Ctrl+L</button>"#)
        ));
    }
    out.push_str("</section>");
    for (n, title, detail) in notes {
        out.push_str(&format!(
            "<section><h2>Build {n} · {title}</h2><p>{detail}</p></section>"
        ));
    }
    out.push_str("</main>");
    keycaps::install_html(&mut out);
    out.push_str("</body></html>");
    out
}
impl App {
    pub(crate) fn release_note_enabled(&self) -> bool {
        self.library
            .query_row(
                "SELECT value FROM desktop_settings WHERE key='release_note'",
                [],
                |r| r.get(0),
            )
            .unwrap_or(false)
    }
    pub(crate) unsafe fn toggle_release_note(&self) -> Result<()> {
        self.library
            .execute(
                "INSERT OR REPLACE INTO desktop_settings VALUES('release_note',?)",
                [!self.release_note_enabled()],
            )
            .map_err(spaces::database_error)?;
        self.invalidate();
        Ok(())
    }
    pub(crate) fn note_after_update(&self) -> Result<bool> {
        if self.private_folder.is_some() || self.smoke.is_some() {
            return Ok(false);
        }
        let previous: Option<i64> = self
            .library
            .query_row(
                "SELECT value FROM desktop_settings WHERE key='seen_build'",
                [],
                |r| r.get(0),
            )
            .optional()
            .map_err(spaces::database_error)?;
        if previous.is_some_and(|n| n >= BUILD) {
            return Ok(false);
        }
        let written=self.library.execute("INSERT INTO desktop_settings VALUES('seen_build',?) ON CONFLICT(key) DO UPDATE SET value=excluded.value WHERE value<excluded.value",[BUILD]).map_err(spaces::database_error)?;
        Ok(written > 0 && previous.is_some() && self.release_note_enabled())
    }
}
