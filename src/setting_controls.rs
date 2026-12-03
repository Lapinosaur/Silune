use crate::*;
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Setting {
    LocalSession(test_session::Mode),
    LocalDeveloper,
    External(external_links::Item),
    Subscribe(opt_in::List),
    ReleaseNote,
    Highlight(release_notes::Highlight),
    Group(SettingsGroup),
    LanguagePack,
    FolderSync,
    PeerPages,
    EraseSync,
    AppUpdate(package_updates::Control),
    Shelf(download_shelf::Item),
    Desktop(desktop_settings::Item),
    Browser(browser_settings::Item),
    Workspace(workspace_settings::Item),
    Visual(visual_settings::Item),
    Input(input_settings::Item),
    Encoding(download_encoding::OptionKey),
    DownloadFolder,
    Downloads,
    ArchivedTabs,
    PrivateWindow,
    Vault,
    VaultAuth,
    ApplePasswords,
    SavePasswords,
    Autofill,
    Theme,
    Material,
    GlassStyle,
    LiquidTabs,
    Transparency,
    Grain,
    Background,
    HomeTiles,
    HomeGrid,
    Orientation,
    Pin,
    Fold,
    Mirror,
    TabSymbols,
    Previews,
    Space,
    Profile,
    SpaceColour,
    Shield,
    SiteBlocking,
    SitePermissions,
    ClearData,
    Split,
    Engine,
    SidePanel,
    DefaultAssistant,
    Find,
    Unpacked,
    Installed,
    ExtensionRow(usize),
    OpenStore,
    SiteAccess,
    OnClick,
    SignedPackage,
    SmoothWheel,
    Predictions,
    ShowSpaces,
    ShowAppearance,
    ShowThemes,
    Density,
}
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum SettingsGroup {
    SearchSuggestions,
    TabClosing,
    AddressBar,
    Migration,
    DeveloperTools,
    ExtensionAccess,
    HomeBackground,
    Credentials,
    Updates,
    Playback,
    Cleanup,
    Protection,
    Sleep,
    Glass,
    Defaults,
    Backup,
    Transfers,
    Buttons,
    NavigationButtons,
    ColumnButtons,
    PeekSplit,
    DownloadExtras,
    Motion,
    BookmarkBar,
    TopBar,
    Column,
    Switcher,
    Field,
    SpaceExtras,
    PinClicks,
    Capture,
    Mouse,
}
impl SettingsGroup {
    pub fn summary(self) -> Option<Setting> {
        use Setting::*;
        match self {
            Self::Transfers => Some(Encoding(download_encoding::OptionKey::Image)),
            Self::Glass => Some(GlassStyle),
            Self::Sleep => Some(Workspace(workspace_settings::Item::Sleep)),
            Self::Protection => Some(Browser(browser_settings::Item::Tracking)),
            Self::Updates => Some(AppUpdate(package_updates::Control::Schedule)),
            Self::Credentials => Some(SavePasswords),
            Self::HomeBackground => Some(Background),
            _ => None,
        }
    }
    pub fn ancestors(self) -> impl Iterator<Item = SettingsGroup> {
        std::iter::successors(Some(self), |g| match g {
            Self::NavigationButtons | Self::ColumnButtons => Some(Self::Buttons),
            _ => None,
        })
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::SearchSuggestions => "Search suggestions and shortcuts",
            Self::TabClosing => "Closing and reopening tabs",
            Self::AddressBar => "Address bar",
            Self::Migration => "Import or export bookmarks and spaces",
            Self::DeveloperTools => "Developer tools",
            Self::Transfers => "Compress downloaded files",
            Self::Backup => "Backup and sync",
            Self::Defaults => "Open email links",
            Self::Glass => "Window glass",
            Self::Sleep => "Tab inactivity",
            Self::Protection => "Tracking protection",
            Self::Cleanup => "Clear browsing data",
            Self::Playback => "Video playback",
            Self::Updates => "Software updates",
            Self::Credentials => "Passwords and autofill",
            Self::HomeBackground => "Home background",
            Self::ExtensionAccess => "Extension access",
            Self::Buttons => "Buttons",
            Self::NavigationButtons => "Back, forward and reload",
            Self::ColumnButtons => "Buttons under the column",
            Self::PeekSplit => "Peek and Split View",
            Self::DownloadExtras => "Downloads button and screenshots",
            Self::Motion => "Motion",
            Self::BookmarkBar => "Bookmarks bar options",
            Self::TopBar => "Tabs across the top",
            Self::Column => "Tab sidebar",
            Self::Switcher => "The Ctrl+Tab switcher",
            Self::Field => "New tab options",
            Self::SpaceExtras => "Space navigation",
            Self::PinClicks => "Clicks on pins",
            Self::Capture => "Capture and Hide Elements",
            Self::Mouse => "Mouse and scrolling",
        }
    }
}
impl Page {
    pub(crate) fn icon(self) -> crate::graphics::Icon {
        use crate::graphics::Icon;
        match self {
            Self::General | Self::Keyboard => Icon::Settings,
            Self::Appearance => Icon::Sidebar,
            Self::Themes => Icon::Image,
            Self::Tabs => Icon::Restore,
            Self::Browsing | Self::Languages => Icon::Search,
            Self::Downloads => Icon::Download,
            Self::Spaces => Icon::Spaces,
            Self::Passwords | Self::Privacy => Icon::Profile,
            Self::Extensions => Icon::Puzzle,
            Self::About | Self::WhatsNew => Icon::History,
        }
    }
    pub fn controls(self) -> &'static [Setting] {
        use browser_settings::Item as B;
        use desktop_settings::Item as D;
        use input_settings::Item as I;
        use workspace_settings::Item as W;
        use Setting::*;
        match self {
            Page::General => &[
                Desktop(D::DefaultBrowser),
                Engine,
                DefaultAssistant,
                Workspace(W::FreshStart),
                Workspace(W::ConfirmQuit),
                Group(SettingsGroup::Defaults),
                Desktop(D::Provider),
                Desktop(D::DefaultMail),
            ],
            Page::Languages => &[
                LanguagePack,
                Browser(B::Language),
                Browser(B::Translate),
                Browser(B::AlwaysTranslate),
            ],
            Page::Downloads => &[
                DownloadFolder,
                Input(I::AskDownload),
                Downloads,
                Group(SettingsGroup::Transfers),
                Encoding(download_encoding::OptionKey::Video),
                Encoding(download_encoding::OptionKey::Image),
                Encoding(download_encoding::OptionKey::Quality),
                Group(SettingsGroup::DownloadExtras),
                Shelf(download_shelf::Item::Always),
                Shelf(download_shelf::Item::Screenshots),
                Shelf(download_shelf::Item::Folder),
            ],
            Page::Passwords => &[
                Vault,
                VaultAuth,
                ApplePasswords,
                Group(SettingsGroup::Credentials),
                SavePasswords,
                Autofill,
                Browser(B::Passkeys),
                Browser(B::ClearPasswords),
            ],
            Page::Appearance => &[
                Visual(visual_settings::Item::TabLayout),
                Visual(visual_settings::Item::Cards),
                Theme,
                Group(SettingsGroup::Glass),
                Material,
                GlassStyle,
                LiquidTabs,
                Transparency,
                Grain,
                Density,
                TabSymbols,
                Visual(visual_settings::Item::SystemTheme),
                Visual(visual_settings::Item::LoadingLine),
                Visual(visual_settings::Item::ReadingProgress),
                Group(SettingsGroup::TopBar),
                Visual(visual_settings::Item::ToolbarLeft),
                Visual(visual_settings::Item::Compact),
                Group(SettingsGroup::Column),
                Visual(visual_settings::Item::Slides),
                Visual(visual_settings::Item::FoldIcons),
                Visual(visual_settings::Item::FullscreenCard),
                Visual(visual_settings::Item::DoorsUp),
                Visual(visual_settings::Item::SidebarButton),
                Visual(visual_settings::Item::Roomy),
                Visual(visual_settings::Item::AutoHide),
                Visual(visual_settings::Item::DarkenPages),
                Visual(visual_settings::Item::FadeScrollbars),
                Visual(visual_settings::Item::PowerSaver),
                Visual(visual_settings::Item::InspectorAppearance),
                Visual(visual_settings::Item::Player),
                Group(SettingsGroup::Motion),
                Visual(visual_settings::Item::DownloadMotion),
                Visual(visual_settings::Item::ReduceMotion),
                Visual(visual_settings::Item::NarrowIcons),
                Group(SettingsGroup::AddressBar),
                Visual(visual_settings::Item::AddressShown),
                Visual(visual_settings::Item::AddressWidth),
                Visual(visual_settings::Item::AddressPlace),
                Visual(visual_settings::Item::BookmarksBar),
                Visual(visual_settings::Item::BookmarksSide),
                Group(SettingsGroup::BookmarkBar),
                Visual(visual_settings::Item::BookmarksIcons),
                Visual(visual_settings::Item::BookmarksHome),
                Visual(visual_settings::Item::HighContrast),
                Visual(visual_settings::Item::PinCounts),
                Group(SettingsGroup::Buttons),
                Group(SettingsGroup::NavigationButtons),
                Visual(visual_settings::Item::Back),
                Visual(visual_settings::Item::Forward),
                Visual(visual_settings::Item::Reload),
                Group(SettingsGroup::ColumnButtons),
                Visual(visual_settings::Item::Extensions),
                Visual(visual_settings::Item::Bookmarks),
                Visual(visual_settings::Item::Profile),
            ],
            Page::Themes => &[
                Group(SettingsGroup::HomeBackground),
                Background,
                Visual(visual_settings::Item::Solid),
                Visual(visual_settings::Item::GradientFrom),
                Visual(visual_settings::Item::GradientTo),
                Visual(visual_settings::Item::Angle),
                Visual(visual_settings::Item::Intensity),
                Visual(visual_settings::Item::ChooseImage),
            ],
            Page::Tabs => &[
                Visual(visual_settings::Item::FirmDetach),
                Visual(visual_settings::Item::WrapRows),
                Group(SettingsGroup::Field),
                Workspace(W::Floating),
                Workspace(W::RecentPlaces),
                Workspace(W::FieldCentered),
                Workspace(W::FindOpen),
                HomeGrid,
                HomeTiles,
                Orientation,
                Pin,
                Fold,
                TabSymbols,
                Input(I::Groups),
                Workspace(W::InternalTabs),
                Group(SettingsGroup::Sleep),
                Workspace(W::Sleep),
                Workspace(W::Pace),
                Workspace(W::SleepPressure),
                Workspace(W::SleepBattery),
                Workspace(W::SleepExceptions),
                Workspace(W::DimSleep),
                Mirror,
                Workspace(W::NewTabPosition),
                Group(SettingsGroup::TabClosing),
                Workspace(W::KeepWindow),
                Workspace(W::CloseGoesBack),
                Group(SettingsGroup::Switcher),
                Workspace(W::BehindFirst),
                Workspace(W::SkipPinned),
                Workspace(W::Lazy),
                Browser(B::SitePopups),
                Workspace(W::NewAfterLast),
                Workspace(W::Lifetime),
                ArchivedTabs,
                Workspace(W::ShowAddress),
                Workspace(W::KeepName),
                Workspace(W::RenameTab),
                Workspace(W::FrontBeside),
                Workspace(W::TabNumbers),
                Workspace(W::CycleKeys),
                Workspace(W::UndoClose),
                Workspace(W::SwipeClose),
            ],
            Page::Spaces => &[
                Previews,
                Workspace(W::Spaces),
                Space,
                Profile,
                SpaceColour,
                Group(SettingsGroup::SpaceExtras),
                Workspace(W::SpaceNumbers),
                Workspace(W::SpaceButtons),
                Workspace(W::AskSpace),
                Group(SettingsGroup::PinClicks),
                Workspace(W::PinOpensTab),
                Workspace(W::PinNewLinks),
                Workspace(W::Routes),
                Workspace(W::EditRoutes),
                Workspace(W::PinRows),
                Workspace(W::FolderPeek),
                Workspace(W::PinHome),
                Workspace(W::NumberBack),
                Workspace(W::OneWindow),
                Workspace(W::ArcSetup),
                Group(SettingsGroup::Migration),
                Workspace(W::ImportSpaces),
                Workspace(W::ExportSpaces),
                Workspace(W::ImportHtml),
                Workspace(W::ExportHtml),
                Browser(B::BrowserBookmarks),
                Browser(B::ICloudBookmarks),
                Group(SettingsGroup::Backup),
                FolderSync,
                PeerPages,
                EraseSync,
            ],
            Page::Privacy => &[
                Shield,
                PrivateWindow,
                SiteBlocking,
                SitePermissions,
                ClearData,
                Group(SettingsGroup::Protection),
                Browser(B::Tracking),
                Browser(B::Notifications),
                Browser(B::Gpc),
                Browser(B::HttpsFirst),
                Browser(B::ClickIds),
                Browser(B::SavedPermissions),
                Browser(B::ResetPermissions),
                Group(SettingsGroup::Cleanup),
                Browser(B::ClearHistory),
                Browser(B::ClearCookies),
                Browser(B::ClearCache),
            ],
            Page::Browsing => &[
                Desktop(D::RefreshRate),
                Split,
                SidePanel,
                Find,
                Input(I::Commands),
                Input(I::LinkStatus),
                External(external_links::Item::Compact),
                External(external_links::Item::Reuse),
                Group(SettingsGroup::SearchSuggestions),
                Input(I::ShiftEngine),
                Browser(B::ReaderTheme),
                Browser(B::DefaultZoom),
                Browser(B::SiteShortcuts),
                Browser(B::EngineSuggest),
                Browser(B::TopSuggestion),
                Group(SettingsGroup::Playback),
                Browser(B::MediaClick),
                Visual(visual_settings::Item::SystemPlayer),
                Browser(B::AutoFloat),
                Browser(B::MeetWindow),
                Visual(visual_settings::Item::FloatFlick),
                Browser(B::EscapeTwice),
                Browser(B::SeparateFullscreen),
                Browser(B::VideoKeys),
                Group(SettingsGroup::Capture),
                Browser(B::CopyOnly),
                Workspace(W::Shapes),
                Browser(B::Capture),
                Input(I::SiteStyle),
            ],
            Page::Extensions => &[
                Browser(B::Store),
                OpenStore,
                Unpacked,
                Installed,
                Group(SettingsGroup::ExtensionAccess),
                SiteAccess,
                OnClick,
                SignedPackage,
                Browser(B::ExtensionSites),
                Browser(B::ExtensionActions),
            ],
            Page::Keyboard => &[
                Desktop(D::Autocorrect),
                Desktop(D::Predictions),
                Predictions,
                Visual(visual_settings::Item::HoldHistory),
                Group(SettingsGroup::Mouse),
                Input(I::Backspace),
                Input(I::MiddleScroll),
                SmoothWheel,
                Input(I::PeekLink),
                Group(SettingsGroup::PeekSplit),
                Input(I::PeekStays),
                Input(I::AltSplit),
                Input(I::SplitControls),
                Desktop(D::Launcher),
                Desktop(D::Key),
                Desktop(D::Small),
            ],
            Page::WhatsNew => &[
                Highlight(release_notes::Highlight::Glass),
                Highlight(release_notes::Highlight::SiteStyles),
                Highlight(release_notes::Highlight::Address),
                Highlight(release_notes::Highlight::LazyTabs),
                ShowSpaces,
                ShowAppearance,
                ShowThemes,
                Input(I::Notes),
                ReleaseNote,
            ],
            Page::About => &[
                Desktop(D::Welcome),
                Desktop(D::Version),
                Group(SettingsGroup::DeveloperTools),
                LocalSession(test_session::Mode::Script),
                LocalSession(test_session::Mode::Agent),
                LocalDeveloper,
                Input(I::Notes),
                Input(I::Inspector),
                Desktop(D::Feedback),
                Subscribe(opt_in::List::News),
                Subscribe(opt_in::List::Beta),
                Group(SettingsGroup::Updates),
                AppUpdate(package_updates::Control::Schedule),
                AppUpdate(package_updates::Control::Policy),
                AppUpdate(package_updates::Control::Notice),
                AppUpdate(package_updates::Control::Check),
            ],
        }
    }
}
impl Setting {
    pub(crate) fn icon(self) -> Option<crate::graphics::Icon> {
        use crate::graphics::Icon;
        use SettingsGroup::*;
        Some(match self {
            Self::Group(Transfers | DownloadExtras) | Self::Encoding(_) | Self::Downloads => {
                Icon::Download
            }
            Self::Group(Backup) | Self::DownloadFolder => Icon::Folder,
            Self::Group(Updates) | Self::AppUpdate(_) => Icon::Reload,
            Self::Group(BookmarkBar | PinClicks) => Icon::Bookmark,
            Self::Group(Glass | Column | ColumnButtons) | Self::Material => Icon::Sidebar,
            Self::Group(TopBar) | Self::Density => Icon::SingleRow,
            Self::Group(Sleep | Cleanup) | Self::ArchivedTabs | Self::Predictions => Icon::History,
            Self::Group(SpaceExtras | Switcher) => Icon::Spaces,
            Self::Group(Field) | Self::Find => Icon::Search,
            Self::Group(PeekSplit) => Icon::Restore,
            Self::Group(Buttons | Mouse | NavigationButtons) => Icon::Settings,
            Self::Group(ExtensionAccess) => Icon::Puzzle,
            Self::Theme | Self::Visual(visual_settings::Item::Solid) => Icon::Swatch,
            Self::Background | Self::Group(HomeBackground) => Icon::Image,
            Self::Visual(visual_settings::Item::ChooseImage) => Icon::Upload,
            Self::Visual(
                visual_settings::Item::GradientFrom | visual_settings::Item::GradientTo,
            ) => Icon::Swatch,
            Self::Visual(visual_settings::Item::Angle) => Icon::Angle,
            Self::Visual(visual_settings::Item::Intensity) => Icon::Intensity,
            _ => return None,
        })
    }
    pub fn display_label(self, app: &App) -> std::borrow::Cow<'_, str> {
        match self {
            Self::Group(group) if app.expanded_groups.last() == Some(&group) => {
                let parent = group
                    .ancestors()
                    .nth(1)
                    .map_or(app.settings_page.title(), |g| g.label());
                format!("Back to {}", app.language.text(parent)).into()
            }
            Self::ExtensionRow(i) => app.extensions.get(i).map_or("", |e| e.name.as_str()).into(),
            Self::AppUpdate(package_updates::Control::Check)
                if app.update_state.has_portable_channel() =>
            {
                app.update_state.about_title().into()
            }
            _ => app.language.text(self.label()).into(),
        }
    }
    pub fn parent(self) -> Option<SettingsGroup> {
        use browser_settings::Item as B;
        use input_settings::Item as I;
        use workspace_settings::Item as W;
        use Setting::*;
        match self {
            LocalSession(_) | LocalDeveloper | Input(I::Inspector) => {
                Some(SettingsGroup::DeveloperTools)
            }
            Encoding(_) => Some(SettingsGroup::Transfers),
            FolderSync | PeerPages | EraseSync => Some(SettingsGroup::Backup),
            Desktop(desktop_settings::Item::Provider)
            | Desktop(desktop_settings::Item::DefaultMail) => Some(SettingsGroup::Defaults),
            Material | GlassStyle | LiquidTabs | Transparency | Grain => Some(SettingsGroup::Glass),
            Workspace(W::Sleep)
            | Workspace(W::Pace)
            | Workspace(W::SleepPressure)
            | Workspace(W::SleepBattery)
            | Workspace(W::SleepExceptions)
            | Workspace(W::DimSleep) => Some(SettingsGroup::Sleep),
            Browser(B::Tracking)
            | Browser(B::Notifications)
            | Browser(B::Gpc)
            | Browser(B::HttpsFirst)
            | Browser(B::ClickIds) => Some(SettingsGroup::Protection),
            Browser(B::ClearHistory) | Browser(B::ClearCookies) | Browser(B::ClearCache) => {
                Some(SettingsGroup::Cleanup)
            }
            Browser(B::MediaClick)
            | Visual(visual_settings::Item::SystemPlayer)
            | Browser(B::AutoFloat)
            | Browser(B::MeetWindow)
            | Visual(visual_settings::Item::FloatFlick)
            | Browser(B::VideoKeys) => Some(SettingsGroup::Playback),
            Workspace(W::ImportSpaces | W::ExportSpaces | W::ImportHtml | W::ExportHtml)
            | Browser(B::BrowserBookmarks | B::ICloudBookmarks) => Some(SettingsGroup::Migration),
            AppUpdate(_) => Some(SettingsGroup::Updates),
            SavePasswords | Autofill | Browser(B::Passkeys) | Browser(B::ClearPasswords) => {
                Some(SettingsGroup::Credentials)
            }
            Background
            | Visual(visual_settings::Item::Solid)
            | Visual(visual_settings::Item::GradientFrom)
            | Visual(visual_settings::Item::GradientTo)
            | Visual(visual_settings::Item::Angle)
            | Visual(visual_settings::Item::Intensity)
            | Visual(visual_settings::Item::ChooseImage) => Some(SettingsGroup::HomeBackground),
            SiteAccess
            | OnClick
            | SignedPackage
            | Browser(B::ExtensionSites)
            | Browser(B::ExtensionActions) => Some(SettingsGroup::ExtensionAccess),
            Group(group) => group.ancestors().nth(1),
            Visual(
                visual_settings::Item::Back
                | visual_settings::Item::Forward
                | visual_settings::Item::Reload,
            ) => Some(SettingsGroup::NavigationButtons),
            Visual(
                visual_settings::Item::Extensions
                | visual_settings::Item::Bookmarks
                | visual_settings::Item::Profile,
            ) => Some(SettingsGroup::ColumnButtons),
            Input(I::PeekStays) | Input(I::AltSplit) | Input(I::SplitControls) => {
                Some(SettingsGroup::PeekSplit)
            }
            Shelf(_) => Some(SettingsGroup::DownloadExtras),
            Visual(visual_settings::Item::DownloadMotion)
            | Visual(visual_settings::Item::ReduceMotion) => Some(SettingsGroup::Motion),
            Visual(visual_settings::Item::BookmarksIcons)
            | Visual(visual_settings::Item::BookmarksHome) => Some(SettingsGroup::BookmarkBar),
            Visual(visual_settings::Item::ToolbarLeft) | Visual(visual_settings::Item::Compact) => {
                Some(SettingsGroup::TopBar)
            }
            Visual(visual_settings::Item::Slides)
            | Visual(visual_settings::Item::FoldIcons)
            | Visual(visual_settings::Item::FullscreenCard)
            | Visual(visual_settings::Item::DoorsUp)
            | Visual(visual_settings::Item::SidebarButton) => Some(SettingsGroup::Column),
            Workspace(W::BehindFirst) | Workspace(W::SkipPinned) => Some(SettingsGroup::Switcher),
            Workspace(W::FieldCentered | W::FindOpen | W::RecentPlaces | W::Floating)
            | HomeGrid
            | HomeTiles => Some(SettingsGroup::Field),
            Workspace(
                W::KeepWindow
                | W::CloseGoesBack
                | W::NewAfterLast
                | W::UndoClose
                | W::SwipeClose
                | W::Lifetime,
            )
            | ArchivedTabs => Some(SettingsGroup::TabClosing),
            Visual(
                visual_settings::Item::AddressShown
                | visual_settings::Item::AddressWidth
                | visual_settings::Item::AddressPlace,
            ) => Some(SettingsGroup::AddressBar),
            Browser(B::EngineSuggest | B::TopSuggestion | B::SiteShortcuts)
            | Input(I::ShiftEngine) => Some(SettingsGroup::SearchSuggestions),
            Workspace(W::SpaceNumbers) | Workspace(W::SpaceButtons) | Workspace(W::AskSpace) => {
                Some(SettingsGroup::SpaceExtras)
            }
            Workspace(W::PinOpensTab) | Workspace(W::PinNewLinks) => Some(SettingsGroup::PinClicks),
            Browser(B::CopyOnly) | Workspace(W::Shapes) => Some(SettingsGroup::Capture),
            Input(I::Backspace) | Input(I::MiddleScroll) | SmoothWheel => {
                Some(SettingsGroup::Mouse)
            }
            _ => None,
        }
    }
    pub fn label(self) -> &'static str {
        match self {
            Self::Visual(v) => v.label(),
            Self::Group(g) => g.label(),
            Self::Browser(i) => i.label(),
            Self::Workspace(i) => i.label(),
            Self::Desktop(i) => i.label(),
            Self::Shelf(i) => i.label(),
            Self::LanguagePack => "Settings display language",
            Self::FolderSync => "Sync bookmarks, spaces and pins through a folder",
            Self::PeerPages => "Pages from your other devices",
            Self::EraseSync => "Remove Silune data from the shared folder",
            Self::AppUpdate(control) => control.label(),
            Self::Highlight(h) => h.title(),
            Self::ReleaseNote => "Show a note after updates",
            Self::Subscribe(list) => list.label(),
            Self::LocalDeveloper => "Developer Mode on local sites",
            Self::External(i) => i.label(),
            Self::Input(i) => i.label(),
            Self::Encoding(key) => key.label(),
            Self::DownloadFolder => "Save to",
            Self::Downloads => "Open downloads",
            Self::ArchivedTabs => "Archived tabs",
            Self::PrivateWindow => "Private window",
            Self::Vault => "Saved sign-ins",
            Self::VaultAuth => "Require Windows Hello for vault fills",
            Self::ApplePasswords => "Open iCloud Passwords",
            Self::LocalSession(m) => m.label(),
            Self::SavePasswords => "Offer to save passwords",
            Self::Autofill => "Fill in your contact details",
            Self::Theme => "Appearance",
            Self::Material => "Glass",
            Self::GlassStyle => "Glass style",
            Self::LiquidTabs => "Liquid Glass tab",
            Self::Transparency => "Transparency",
            Self::Grain => "Grain",
            Self::Background => "Home background",
            Self::HomeGrid => "Show the Home bookmarks on a new tab",
            Self::HomeTiles => "Your sites on a new tab",
            Self::Orientation => "Tabs",
            Self::Pin => "Pin current tab",
            Self::Fold => "Hide sidebar",
            Self::Mirror => "Same tabs in every window",
            Self::TabSymbols => "Tab symbols",
            Self::Previews => "Preview tabs on hover",
            Self::Space => "Manage spaces",
            Self::Profile => "Profile",
            Self::SpaceColour => "Space colour",
            Self::Shield => "Block ads and trackers",
            Self::SiteBlocking => "Block on this site",
            Self::SitePermissions => "Site permissions",
            Self::ClearData => "Clear browsing data",
            Self::Split => "Split current page",
            Self::Engine => "Default search engine",
            Self::SidePanel => "Website side panel",
            Self::DefaultAssistant => "Default assistant",
            Self::Find => "Find on page",
            Self::Unpacked => "Load unpacked extension",
            Self::Installed => "Installed extensions",
            Self::ExtensionRow(_) => "Extension",
            Self::OpenStore => "Open the Chrome Web Store",
            Self::SiteAccess => "Load for specific sites",
            Self::OnClick => "Load for on-click access",
            Self::SignedPackage => "Install signed extension",
            Self::SmoothWheel => "Smooth mouse wheel scrolling",
            Self::Predictions => "Complete addresses from history",
            Self::ShowSpaces => "Glance previews",
            Self::ShowAppearance => "Liquid Glass tab",
            Self::ShowThemes => "Home backgrounds",
            Self::Density => "Control spacing",
        }
    }
    pub unsafe fn value(self, app: &App) -> components::Value {
        use components::Value;
        match self {
            Self::Visual(v) => v.value(app),
            Self::Group(SettingsGroup::HomeBackground)
                if !app.expanded_groups.contains(&SettingsGroup::HomeBackground) =>
            {
                Value::TogglePage(app.preferences.background != 0)
            }
            Self::Group(g) => {
                if app.expanded_groups.contains(&g) {
                    Value::Text(String::new())
                } else {
                    let summary = g.summary().map(|s| s.value(app));
                    let label = match summary {
                        Some(Value::Text(v) | Value::Preview(v, _)) => v,
                        Some(Value::Toggle(on)) => if on { "On" } else { "Off" }.into(),
                        _ => String::new(),
                    };
                    Value::Text(format!("{label}  ›"))
                }
            }
            Self::Browser(i) => i.value(app),
            Self::Workspace(i) => i.value(app),
            Self::Desktop(i) => i.value(app),
            Self::Shelf(i) => i.value(app),
            Self::LanguagePack => Value::Text(app.language.name().to_owned()),
            Self::FolderSync => {
                components::Value::Text(app.folder_sync.path.as_ref().map_or("Off".into(), |p| {
                    p.file_name()
                        .unwrap_or_default()
                        .to_string_lossy()
                        .into_owned()
                }))
            }
            Self::PeerPages => Value::Text("Open…".into()),
            Self::EraseSync => Value::Text("Remove…".into()),
            Self::AppUpdate(control) => control.value(app),
            Self::Highlight(h) => Value::Detail(h.icon(), h.description()),
            Self::ReleaseNote => components::Value::Toggle(app.release_note_enabled()),
            Self::Subscribe(list) => list.value(app),
            Self::LocalDeveloper => components::Value::Toggle(app.local_dev_enabled()),
            Self::External(i) => i.value(app),
            Self::Input(i) => i.value(app),
            Self::Encoding(key) => Value::Text(key.display(&app.library)),
            Self::DownloadFolder => Value::ActionDetail {
                detail: app.download_folder().unwrap_or_else(|_| "Downloads".into()),
                action: "Change…",
            },
            Self::Downloads => Value::Text(app.download_destination().label().into()),
            Self::PrivateWindow | Self::ArchivedTabs => Value::Text("Open →".into()),
            Self::Vault => app.vault_summary(),
            Self::VaultAuth => Value::Toggle(app.vault_hello()),
            Self::ApplePasswords => Value::Text("Open app…".into()),
            Self::LocalSession(m) => Value::Toggle(m.enabled(&app.library)),
            Self::SavePasswords => Value::Toggle(app.preferences.save_passwords),
            Self::Autofill => Value::Toggle(app.contact_fill_allowed(app.spaces.profile)),
            Self::Theme => Value::Preview(
                if app.visual.on(visual_settings::Item::SystemTheme) {
                    "System".into()
                } else if app.preferences.dark {
                    "Dark".into()
                } else {
                    "Light".into()
                },
                option_preview::Sample::Colour(home::plain_colour(app.preferences.dark)),
            ),
            Self::Material => Value::Toggle(app.preferences.material != 2),
            Self::GlassStyle => Value::Text(app.preferences.glass_style.label().into()),
            Self::LiquidTabs => Value::Toggle(!app.preferences.plain_tabs),
            Self::Transparency => Value::Preview(
                format!("{}%", app.preferences.glass_clear * 25),
                option_preview::Sample::Glass {
                    clear: app.preferences.glass_clear as f32 / 4.,
                    grain: app.preferences.glass_grain,
                    dark: app.preferences.dark,
                },
            ),
            Self::Grain => Value::Preview(
                format!("{}%", app.preferences.glass_grain),
                option_preview::Sample::Glass {
                    clear: app.preferences.glass_clear as f32 / 4.,
                    grain: app.preferences.glass_grain,
                    dark: app.preferences.dark,
                },
            ),
            Self::Background => {
                let index = app.preferences.background;
                let label = home::BACKGROUNDS[index].name.to_owned();
                match app.background_sample(index) {
                    Some(sample) => Value::Preview(label, sample),
                    None => Value::Text(label),
                }
            }
            Self::HomeGrid => Value::Toggle(app.show_home_grid),
            Self::HomeTiles => Value::Toggle(app.show_home_tiles),
            Self::Orientation => Value::Preview(
                if app.preferences.horizontal {
                    "Across the top".into()
                } else {
                    "Down the side".into()
                },
                option_preview::Sample::Tabs(app.tab_layout_index()),
            ),
            Self::Pin => Value::Toggle(app.current().is_some_and(|t| t.pinned)),
            Self::Fold => Value::Toggle(app.preferences.collapsed),
            Self::Mirror => Value::Toggle(app.share_tabs),
            Self::TabSymbols => Value::Text(
                if app.preferences.tab_letters {
                    "Letters"
                } else {
                    "Site icons"
                }
                .into(),
            ),
            Self::Previews => Value::Toggle(!app.preferences.hide_pin_previews),
            Self::Space => Value::Text(app.spaces.name.clone()),
            Self::Profile => Value::Text(app.spaces.profile_name.clone()),
            Self::SpaceColour => Value::Text(spaces::look_name(app.spaces.colour).into()),
            Self::Shield => Value::Toggle(app.shield.get()),
            Self::SiteBlocking => Value::Text(app.protection_summary().into()),
            Self::SitePermissions => Value::Text(if app.current_site_rule().is_some() {
                "Manage…".into()
            } else {
                "Open a website".into()
            }),
            Self::ClearData => Value::Text("Choose…".into()),
            Self::Split => Value::Text(if app.split.is_some() {
                "Separate".into()
            } else {
                "Split".into()
            }),
            Self::Engine => Value::Text(if app.preferences.engine == preferences::Engine::CUSTOM {
                shield::host(&app.preferences.custom_engine)
                    .map(|h| h.trim_start_matches("www.").to_owned())
                    .unwrap_or_else(|| "Custom".into())
            } else {
                app.preferences.engine.name.into()
            }),
            Self::DefaultAssistant => Value::Text(app.assistant_label()),
            Self::SidePanel => Value::Text("Choose…".into()),
            Self::Find => Value::Keys("Ctrl+F".into()),
            Self::Unpacked => Value::Text("Choose folder…".into()),
            Self::Installed => Value::Text(if app.extensions.is_empty() {
                "No extensions yet".into()
            } else {
                format!("{} installed", app.extensions.len())
            }),
            Self::OpenStore => Value::Text("Open ↗".into()),
            Self::ExtensionRow(i) => {
                let ext = &app.extensions[i];
                Value::ToggleMenu {
                    on: ext.enabled,
                    detail: ext.id.clone(),
                }
            }
            Self::SiteAccess => Value::Text("Choose folder…".into()),
            Self::OnClick => Value::Text("Choose folder…".into()),
            Self::SignedPackage => Value::Text(
                if app.package_busy() {
                    "Checking package…"
                } else {
                    "CRX or Web Store…"
                }
                .into(),
            ),
            Self::SmoothWheel => Value::Toggle(!app.preferences.disable_smooth_wheel),
            Self::Predictions => Value::Toggle(app.predict_history),
            Self::ShowSpaces => Value::Text("Spaces & Pins →".into()),
            Self::ShowAppearance => Value::Text("Appearance →".into()),
            Self::ShowThemes => Value::Text("Themes →".into()),
            Self::Density => Value::Preview(
                app.preferences.density.label().into(),
                option_preview::Sample::Density(app.preferences.density),
            ),
        }
    }
    pub fn enabled(self, app: &App) -> bool {
        match self {
            Self::GlassStyle | Self::Transparency | Self::Grain => app.preferences.material != 2,
            Self::LiquidTabs => !app.icon_column(),
            Self::Space | Self::SpaceColour => app.workspace.on(workspace_settings::Item::Spaces),
            Self::Vault | Self::VaultAuth => {
                app.private_folder.is_none() && app.vault_pending.is_none()
            }
            Self::ArchivedTabs | Self::HomeGrid | Self::HomeTiles | Self::LocalSession(_) => {
                app.private_folder.is_none()
            }
            Self::Visual(v) => v.enabled(app),
            Self::Browser(i) => i.enabled(app),
            Self::Workspace(i) => i.enabled(app),
            Self::Desktop(i) => i.enabled(app),
            Self::Shelf(_) => app.private_folder.is_none(),
            Self::LanguagePack | Self::FolderSync => app.private_folder.is_none(),
            Self::PeerPages => app.private_folder.is_none() && app.spaces.store >= 0,
            Self::EraseSync => app.private_folder.is_none() && app.folder_sync.path.is_some(),
            Self::AppUpdate(control) => control.enabled(app),
            Self::Subscribe(_) => app.private_folder.is_none() && app.opt_in.is_none(),
            Self::External(_) => app.private_folder.is_none(),
            Self::Input(i) => i.enabled(app),
            Self::SitePermissions | Self::SiteBlocking => app.current_site_rule().is_some(),
            Self::SignedPackage => {
                !app.package_busy() && app.current().is_some_and(|t| t.web.is_some())
            }
            Self::Installed => !app.extensions.is_empty(),
            Self::ExtensionRow(i) => i < app.extensions.len(),
            Self::Autofill => app.private_folder.is_none(),
            Self::Pin | Self::Split => app.current().is_some(),
            Self::Find
            | Self::DownloadFolder
            | Self::Downloads
            | Self::ClearData
            | Self::Unpacked
            | Self::SiteAccess
            | Self::OnClick => app.current().is_some_and(|t| t.web.is_some()),
            _ => true,
        }
    }
    pub unsafe fn activate(self, app: &mut App, x: f32, y: f32) -> Result<()> {
        if !self.enabled(app) {
            return Ok(());
        }
        let action = match self {
            Self::Visual(v) => {
                v.activate(app, x, y)?;
                None
            }
            Self::Group(SettingsGroup::HomeBackground)
                if !app.expanded_groups.contains(&SettingsGroup::HomeBackground)
                    && app.settings_card().switch_hit(x) =>
            {
                let next = if app.preferences.background == 0 {
                    app.preferences.previous_background
                } else {
                    0
                };
                app.select_home_background(next)?;
                None
            }
            Self::Group(g) => {
                if app.expanded_groups.contains(&g) {
                    app.expanded_groups.retain(|open| *open != g);
                } else {
                    app.expanded_groups.push(g);
                }
                {
                    app.settings_offset = 0;
                    app.settings_focus = app
                        .visible_settings()
                        .iter()
                        .position(|s| *s == self)
                        .map_or(-1, |i| 4000 + i as i32);
                }
                app.reveal_setting();
                app.invalidate();
                None
            }
            Self::Browser(i) => return i.activate(app, x, y),
            Self::Workspace(workspace_settings::Item::InternalTabs) => {
                let options = workspace_settings::INTERNAL_TAB_CHOICES;
                let selected = app.workspace.number(workspace_settings::Item::InternalTabs);
                if let Some(i) = app.choose(x, y, options.into_iter(), options[selected])? {
                    app.workspace
                        .set_internal_tabs(&app.library, i)
                        .map_err(spaces::database_error)?;
                    app.invalidate();
                }
                return Ok(());
            }
            Self::Workspace(item @ workspace_settings::Item::Pace) => {
                let delays = workspace_settings::SLEEP_DELAYS;
                let order = [3, 4, 1, 0, 5, 2];
                let current = delays[app.workspace.number(item)].1;
                if let Some(i) = app.choose(x, y, order.iter().map(|&n| delays[n].1), current)? {
                    app.workspace
                        .set_choice(&app.library, item, order[i])
                        .map_err(spaces::database_error)?;
                    app.invalidate();
                }
                return Ok(());
            }
            Self::Workspace(i) => return i.activate(app),
            Self::Desktop(i) => return i.activate(app, x, y),
            Self::Shelf(i) => return i.activate(app, x, y),
            Self::LanguagePack => return app.choose_interface_language(x, y),
            Self::FolderSync => return app.configure_folder_sync(x, y),
            Self::PeerPages => return app.device_pages(x, y),
            Self::EraseSync => return app.erase_folder_library(),
            Self::AppUpdate(control) => return control.activate(app),
            Self::Highlight(h) => return h.open(app),
            Self::ReleaseNote => return app.toggle_release_note(),
            Self::Subscribe(list) => return app.ask_name(NameTarget::Subscription(list), ""),
            Self::LocalDeveloper => return app.developer_action(developer_mode::Command::Local),
            Self::External(i) => return i.activate(app),
            Self::Input(i) => return i.activate(app, x, y),
            Self::Unpacked => {
                if let Some(path) = app.folder_picker(w!("Load unpacked extension"), None)? {
                    app.add_extension(&path)?;
                }
                None
            }
            Self::SmoothWheel => {
                app.preferences.disable_smooth_wheel = !app.preferences.disable_smooth_wheel;
                app.invalidate();
                None
            }
            Self::Encoding(key) => return key.choose(app, x, y),
            Self::DownloadFolder => {
                app.choose_download_folder()?;
                None
            }
            Self::Vault => return app.open_vault(x, y),
            Self::ApplePasswords => return app.open_apple_passwords(),
            Self::VaultAuth => return app.vault_policy(),
            Self::LocalSession(m) => return m.toggle(app),
            Self::SavePasswords => {
                app.change_form_setting(true)?;
                None
            }
            Self::Theme => {
                app.choose_appearance(x, y)?;
                None
            }
            Self::Background => {
                if let Some(index) = app.choose_artwork(
                    x,
                    y,
                    home::BACKGROUNDS.iter().enumerate().map(|(index, b)| {
                        let art = if index == home::IMAGE {
                            Some(option_preview::MenuArt::Symbol(include_str!(
                                "../assets/upload.svg"
                            )))
                        } else {
                            app.background_sample(index)
                                .map(option_preview::MenuArt::Preview)
                        };
                        (b.name, art)
                    }),
                    app.preferences.background,
                )? {
                    app.select_home_background(index)?;
                }
                None
            }
            Self::Previews => {
                app.preferences.hide_pin_previews = !app.preferences.hide_pin_previews;
                if app.preferences.hide_pin_previews {
                    app.hide_glance();
                    for tab in app.tabs.iter_mut().chain(
                        app.spaces
                            .parked
                            .values_mut()
                            .flat_map(|d| d.tabs.iter_mut()),
                    ) {
                        tab.insights = Default::default();
                        tab.picture = None;
                        tab.generation += 1;
                        tab.capturing = false;
                    }
                }
                app.invalidate();
                None
            }
            Self::Shield => Some(Action::Shield),
            Self::Split => Some(Action::Split),
            Self::Orientation => Some(Action::Orientation),
            Self::HomeGrid | Self::HomeTiles => {
                let (key, current) = if self == Self::HomeGrid {
                    ("home.grid", app.show_home_grid)
                } else {
                    ("home.tiles", app.show_home_tiles)
                };
                app.library
                    .execute(
                        "INSERT OR REPLACE INTO desktop_settings VALUES(?,?)",
                        rusqlite::params![key, !current],
                    )
                    .map_err(spaces::database_error)?;
                app.load_home_tiles()?;
                app.invalidate();
                None
            }
            Self::Predictions => {
                app.predict_history = !app.predict_history;
                app.invalidate();
                None
            }
            Self::SiteBlocking => {
                app.protection_menu(x, y)?;
                app.invalidate();
                None
            }
            Self::Space => {
                app.space_menu(x, y, false)?;
                None
            }
            Self::OpenStore => {
                app.settings_open = false;
                app.add_tab("https://chromewebstore.google.com/category/extensions".into())?;
                None
            }
            Self::ExtensionRow(i) => {
                if app.settings_card().switch_hit(x) {
                    app.enable_extension(i, !app.extensions[i].enabled)?;
                } else {
                    app.manage_extension(i, x, y)?;
                }
                None
            }
            Self::Installed => {
                app.manage_extensions(x, y)?;
                None
            }
            Self::ArchivedTabs => return app.open_archived_tabs(),
            Self::Downloads => return app.choose_download_destination(x, y),
            Self::Autofill => {
                app.change_form_setting(false)?;
                None
            }
            Self::Engine => {
                if let Some(i) = app.choose(
                    x,
                    y,
                    preferences::ENGINES.iter().map(|e| e.name).chain(
                        (app.preferences.engine == preferences::Engine::CUSTOM)
                            .then_some("Suggestions URL…"),
                    ),
                    app.preferences.engine.name,
                )? {
                    if i == preferences::ENGINES.len() {
                        app.ask_name(
                            NameTarget::CustomSuggestions,
                            &app.preferences.suggest_template.clone(),
                        )?;
                    } else if preferences::ENGINES[i] == preferences::Engine::CUSTOM {
                        app.choose_custom_engine(false)?;
                    } else {
                        app.preferences.engine = preferences::ENGINES[i];
                    }
                    app.invalidate();
                }
                None
            }
            Self::Material => {
                app.preferences.toggle_glass();
                app.backdrop();
                app.invalidate();
                None
            }
            Self::GlassStyle => {
                let styles = preferences::GlassStyle::ALL;
                if let Some(i) = app.choose(
                    x,
                    y,
                    styles.into_iter().map(|style| style.label()),
                    app.preferences.glass_style.label(),
                )? {
                    app.select_glass_style(styles[i]);
                }
                None
            }
            Self::Pin => Some(Action::Pin),
            Self::SpaceColour => {
                app.pick_colour(x, y)?;
                None
            }
            Self::Transparency => {
                let levels = ["0%", "25%", "50%", "75%", "100%"];
                if let Some(i) = app.choose_samples(
                    x,
                    y,
                    levels.into_iter().enumerate().map(|(i, l)| {
                        (
                            l,
                            Some(option_preview::Sample::Glass {
                                clear: i as f32 / 4.,
                                grain: app.preferences.glass_grain,
                                dark: app.preferences.dark,
                            }),
                        )
                    }),
                    app.preferences.glass_clear as usize,
                )? {
                    app.preferences.glass_clear = i as u8;
                    app.invalidate();
                }
                None
            }
            Self::TabSymbols => {
                app.preferences.tab_letters = !app.preferences.tab_letters;
                app.invalidate();
                None
            }
            Self::SignedPackage => {
                app.package_menu(x, y)?;
                None
            }
            Self::Grain => {
                let levels = ["0%", "20%", "40%", "60%", "80%", "100%"];
                if let Some(i) = app.choose_samples(
                    x,
                    y,
                    levels.into_iter().enumerate().map(|(i, l)| {
                        (
                            l,
                            Some(option_preview::Sample::Glass {
                                clear: app.preferences.glass_clear as f32 / 4.,
                                grain: (i * 20) as u8,
                                dark: app.preferences.dark,
                            }),
                        )
                    }),
                    usize::from(app.preferences.glass_grain / 20),
                )? {
                    app.preferences.glass_grain = (i * 20) as u8;
                    app.invalidate();
                }
                None
            }
            Self::Find => Some(Action::Find(find::Command::Open)),
            Self::ClearData => {
                app.clear_data_menu(x, y)?;
                None
            }
            Self::Mirror => {
                app.toggle_twins()?;
                app.sync_twins()?;
                None
            }
            Self::OnClick => {
                if let Some(folder) = app.folder_picker(w!("Choose an on-click extension"), None)? {
                    app.scoped_extension(&folder, "")?;
                }
                None
            }
            Self::SiteAccess => {
                if let Some(folder) =
                    app.folder_picker(w!("Choose a site-limited extension"), None)?
                {
                    app.ask_name(NameTarget::SiteAccess(folder), "example.com")?;
                }
                None
            }
            Self::Profile => {
                app.space_menu(x, y, true)?;
                None
            }
            Self::DefaultAssistant => return app.choose_default_assistant(x, y),
            Self::SidePanel => return app.choose_panel_site(x, y),
            Self::PrivateWindow => Some(Action::NewPrivateWindow),
            Self::SitePermissions => {
                app.site_permissions(x, y)?;
                None
            }
            Self::LiquidTabs => {
                app.preferences.plain_tabs = !app.preferences.plain_tabs;
                app.effects.lens.clear();
                app.invalidate();
                None
            }
            Self::Fold => Some(Action::Fold),
            Self::ShowSpaces => {
                app.open_settings_page(Page::Spaces)?;
                None
            }
            Self::ShowAppearance => {
                app.open_settings_page(Page::Appearance)?;
                None
            }
            Self::ShowThemes => {
                app.open_settings_page(Page::Themes)?;
                None
            }
            Self::Density => {
                if let Some(i) = app.choose_samples(
                    x,
                    y,
                    components::Density::ALL
                        .into_iter()
                        .map(|d| (d.label(), Some(option_preview::Sample::Density(d)))),
                    components::Density::ALL
                        .iter()
                        .position(|d| *d == app.preferences.density)
                        .unwrap_or(1),
                )? {
                    app.preferences.density = components::Density::ALL[i];
                    app.refresh_page_controls()?;
                    app.invalidate();
                }
                None
            }
        };
        if let Some(action) = action {
            app.action(action)?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod catalog_tests {
    use super::*;
    #[test]
    fn every_setting_has_a_reachable_family() {
        for &page in Page::RAIL {
            let rows = page.controls();
            for setting in rows {
                if let Some(group) = setting.parent() {
                    for ancestor in group.ancestors() {
                        assert!(
                            rows.contains(&Setting::Group(ancestor)),
                            "{}",
                            setting.label()
                        );
                    }
                }
                println!(
                    "CATALOG\t{}\t{}\t{}",
                    page.title(),
                    setting.parent().map_or("", |g| g.label()),
                    setting.label()
                );
            }
        }
    }
}
