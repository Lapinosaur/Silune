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
    Advanced,
    DownloadFolder,
    Downloads,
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
    ScrollTest,
    Density,
}
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum SettingsGroup {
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
    pub fn ancestors(self) -> impl Iterator<Item = SettingsGroup> {
        std::iter::successors(Some(self), |g| match g {
            Self::NavigationButtons | Self::ColumnButtons => Some(Self::Buttons),
            _ => None,
        })
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Buttons => "Buttons",
            Self::NavigationButtons => "Back, forward and reload",
            Self::ColumnButtons => "Buttons under the column",
            Self::PeekSplit => "Peek and Split View",
            Self::DownloadExtras => "Downloads button and screenshots",
            Self::Motion => "Motion",
            Self::BookmarkBar => "Bookmarks bar options",
            Self::TopBar => "Tabs across the top",
            Self::Column => "The column",
            Self::Switcher => "The Ctrl+Tab switcher",
            Self::Field => "The Ctrl+T field",
            Self::SpaceExtras => "More for Spaces",
            Self::PinClicks => "Clicks on pins",
            Self::Capture => "Capture and Hide Elements",
            Self::Mouse => "Mouse and key habits",
        }
    }
}
impl Page {
    pub fn controls(self) -> &'static [Setting] {
        use browser_settings::Item as B;
        use desktop_settings::Item as D;
        use input_settings::Item as I;
        use workspace_settings::Item as W;
        use Setting::*;
        match self {
            Page::General => &[
                DownloadFolder,
                PrivateWindow,
                Workspace(W::ImportSpaces),
                Workspace(W::ExportSpaces),
                Workspace(W::ImportHtml),
                Workspace(W::ExportHtml),
                Browser(B::ICloudBookmarks),
                LanguagePack,
                Advanced,
                Input(I::AskDownload),
                Downloads,
                Group(SettingsGroup::DownloadExtras),
                Shelf(download_shelf::Item::Always),
                Shelf(download_shelf::Item::Screenshots),
                Workspace(W::ConfirmQuit),
                FolderSync,
                PeerPages,
                EraseSync,
                Desktop(D::DefaultBrowser),
                Desktop(D::Provider),
                Desktop(D::DefaultMail),
            ],
            Page::Passwords => &[
                Vault,
                VaultAuth,
                ApplePasswords,
                SavePasswords,
                Autofill,
                Browser(B::Passkeys),
                Browser(B::ClearPasswords),
            ],
            Page::Appearance => &[
                Theme,
                Material,
                GlassStyle,
                LiquidTabs,
                Transparency,
                Grain,
                Density,
                Advanced,
                Visual(visual_settings::Item::TabLayout),
                TabSymbols,
                Visual(visual_settings::Item::SystemTheme),
                Visual(visual_settings::Item::LoadingLine),
                Group(SettingsGroup::TopBar),
                Visual(visual_settings::Item::ToolbarLeft),
                Visual(visual_settings::Item::Compact),
                Group(SettingsGroup::Column),
                Visual(visual_settings::Item::Slides),
                Visual(visual_settings::Item::FoldIcons),
                Visual(visual_settings::Item::FullscreenCard),
                Visual(visual_settings::Item::DoorsUp),
                Visual(visual_settings::Item::SidebarButton),
                Visual(visual_settings::Item::Cards),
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
                Background,
                Visual(visual_settings::Item::Solid),
                Visual(visual_settings::Item::GradientFrom),
                Visual(visual_settings::Item::GradientTo),
                Visual(visual_settings::Item::Angle),
                Visual(visual_settings::Item::Intensity),
                Visual(visual_settings::Item::RemoveImage),
            ],
            Page::Tabs => &[
                HomeGrid,
                HomeTiles,
                Orientation,
                Pin,
                Fold,
                TabSymbols,
                Input(I::Groups),
                Advanced,
                Mirror,
                Workspace(W::NewTabPosition),
                Workspace(W::KeepWindow),
                Workspace(W::CloseGoesBack),
                Group(SettingsGroup::Switcher),
                Workspace(W::BehindFirst),
                Workspace(W::SkipPinned),
                Workspace(W::Lazy),
                Browser(B::SitePopups),
                Workspace(W::NewAfterLast),
                Workspace(W::Sleep),
                Workspace(W::Pace),
                Workspace(W::DimSleep),
                Workspace(W::Lifetime),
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
                Advanced,
                Group(SettingsGroup::SpaceExtras),
                Workspace(W::SpaceNumbers),
                Workspace(W::SpaceButtons),
                Workspace(W::AskSpace),
                Group(SettingsGroup::PinClicks),
                Workspace(W::PinOpensTab),
                Workspace(W::PinNewLinks),
                Workspace(W::Routes),
                Workspace(W::EditRoutes),
                Workspace(W::Floating),
                Workspace(W::RecentPlaces),
                Group(SettingsGroup::Field),
                Workspace(W::FieldCentered),
                Workspace(W::FindOpen),
                Workspace(W::FreshStart),
                Workspace(W::PinRows),
                Workspace(W::FolderPeek),
                Workspace(W::PinHome),
                Workspace(W::NumberBack),
                Workspace(W::OneWindow),
                Workspace(W::ArcSetup),
                Workspace(W::ImportSpaces),
            ],
            Page::Privacy => &[
                Shield,
                SiteBlocking,
                SitePermissions,
                ClearData,
                Browser(B::Tracking),
                Browser(B::Notifications),
                Browser(B::Gpc),
                Browser(B::HttpsFirst),
                Browser(B::ClickIds),
                Advanced,
                Browser(B::SavedPermissions),
                Browser(B::ResetPermissions),
                Browser(B::ClearHistory),
                Browser(B::ClearCookies),
                Browser(B::ClearCache),
            ],
            Page::Browsing => &[
                Desktop(D::RefreshRate),
                Desktop(D::Autocorrect),
                Desktop(D::Predictions),
                Split,
                Engine,
                SidePanel,
                Find,
                Input(I::Commands),
                Input(I::LinkStatus),
                External(external_links::Item::Compact),
                External(external_links::Item::Reuse),
                Advanced,
                Input(I::ShiftEngine),
                Browser(B::ReaderTheme),
                Browser(B::DefaultZoom),
                Browser(B::SiteShortcuts),
                Browser(B::EngineSuggest),
                Browser(B::TopSuggestion),
                Browser(B::MediaClick),
                Visual(visual_settings::Item::SystemPlayer),
                Browser(B::AutoFloat),
                Browser(B::MeetWindow),
                Visual(visual_settings::Item::FloatMinimize),
                Visual(visual_settings::Item::FloatFlick),
                Browser(B::EscapeTwice),
                Browser(B::SeparateFullscreen),
                Browser(B::VideoKeys),
                Group(SettingsGroup::Capture),
                Browser(B::CopyOnly),
                Workspace(W::Shapes),
                Browser(B::Capture),
                Browser(B::Language),
                Browser(B::Translate),
                Browser(B::AlwaysTranslate),
                Input(I::SiteStyle),
            ],
            Page::Extensions => &[
                Browser(B::Store),
                OpenStore,
                Unpacked,
                Installed,
                SiteAccess,
                OnClick,
                SignedPackage,
                Browser(B::ExtensionSites),
                Browser(B::ExtensionActions),
            ],
            Page::Keyboard => &[
                Predictions,
                Advanced,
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
                LocalSession(test_session::Mode::Script),
                LocalSession(test_session::Mode::Agent),
                LocalDeveloper,
                ScrollTest,
                Input(I::Notes),
                Input(I::Inspector),
                Desktop(D::Feedback),
                Subscribe(opt_in::List::News),
                Subscribe(opt_in::List::Beta),
                AppUpdate(package_updates::Control::Policy),
                AppUpdate(package_updates::Control::Notice),
                AppUpdate(package_updates::Control::Check),
            ],
        }
    }
}
impl Setting {
    pub fn display_label(self, app: &App) -> &str {
        if let Self::ExtensionRow(i) = self {
            return app.extensions.get(i).map_or("", |e| e.name.as_str());
        }
        app.language.text(self.label())
    }
    pub fn parent(self) -> Option<SettingsGroup> {
        use browser_settings::Item as B;
        use input_settings::Item as I;
        use workspace_settings::Item as W;
        use Setting::*;
        match self {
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
            Workspace(W::FieldCentered) | Workspace(W::FindOpen) => Some(SettingsGroup::Field),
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
            Self::Advanced => "Advanced",
            Self::Group(g) => g.label(),
            Self::Browser(i) => i.label(),
            Self::Workspace(i) => i.label(),
            Self::Desktop(i) => i.label(),
            Self::Shelf(i) => i.label(),
            Self::LanguagePack => "Settings language",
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
            Self::DownloadFolder => "Save to",
            Self::Downloads => "Open downloads",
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
            Self::Previews => "Preview pins on hover",
            Self::Space => "Manage spaces",
            Self::Profile => "Profile",
            Self::SpaceColour => "Space colour",
            Self::Shield => "Block ads and trackers",
            Self::SiteBlocking => "Block on this site",
            Self::SitePermissions => "Site permissions",
            Self::ClearData => "Clear browsing data",
            Self::Split => "Split current page",
            Self::Engine => "Search with",
            Self::SidePanel => "Website side panel",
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
            Self::ScrollTest => "Scroll test",
            Self::Density => "Control spacing",
        }
    }
    pub unsafe fn value(self, app: &App) -> components::Value {
        use components::Value;
        match self {
            Self::Visual(v) => v.value(app),
            Self::Group(g) => Value::Text(
                if app.expanded_groups.contains(&g) {
                    "Hide ↑"
                } else {
                    "Show ↓"
                }
                .into(),
            ),
            Self::Advanced => Value::Text(
                if app.advanced_settings {
                    "Hide ↑"
                } else {
                    "Show ↓"
                }
                .into(),
            ),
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
            Self::DownloadFolder => Value::ActionDetail {
                detail: app.download_folder().unwrap_or_else(|_| "Downloads".into()),
                action: "Change…",
            },
            Self::Downloads => Value::Text(app.download_destination().label().into()),
            Self::PrivateWindow => Value::Text("Open →".into()),
            Self::Vault => app.vault_summary(),
            Self::VaultAuth => Value::Toggle(app.vault_hello()),
            Self::ApplePasswords => Value::Text("Open app…".into()),
            Self::LocalSession(m) => Value::Toggle(m.enabled(&app.library)),
            Self::SavePasswords => Value::Toggle(app.preferences.save_passwords),
            Self::Autofill => Value::Toggle(app.contact_fill_allowed(app.spaces.profile)),
            Self::Theme => Value::Text(if app.visual.on(visual_settings::Item::SystemTheme) {
                "System".into()
            } else if app.preferences.dark {
                "Dark".into()
            } else {
                "Light".into()
            }),
            Self::Material => Value::Toggle(app.preferences.material != 2),
            Self::GlassStyle => Value::Text(app.preferences.glass_style.label().into()),
            Self::LiquidTabs => Value::Toggle(!app.preferences.plain_tabs),
            Self::Transparency => Value::Text(format!("{}%", app.preferences.glass_clear * 25)),
            Self::Grain => Value::Text(format!("{}%", app.preferences.glass_grain)),
            Self::Background => {
                Value::Text(home::BACKGROUNDS[app.preferences.background].name.into())
            }
            Self::HomeGrid => Value::Toggle(app.show_home_grid),
            Self::HomeTiles => Value::Toggle(app.show_home_tiles),
            Self::Orientation => Value::Text(if app.preferences.horizontal {
                "Across the top".into()
            } else {
                "Down the side".into()
            }),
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
            Self::SiteBlocking => Value::Text(app.current_site_rule().map_or_else(
                || "Open a website".into(),
                |rule| {
                    if app.shield_exceptions.borrow().contains(&rule) {
                        "Off".into()
                    } else {
                        "On".into()
                    }
                },
            )),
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
            Self::SidePanel => Value::Text("Choose…".into()),
            Self::Find => Value::Text("Ctrl+F".into()),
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
            Self::ScrollTest => Value::Text("Open →".into()),
            Self::Density => Value::Text(app.preferences.density.label().into()),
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
            Self::HomeGrid | Self::HomeTiles | Self::LocalSession(_) => {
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
                v.activate(app)?;
                None
            }
            Self::Group(g) => {
                if app.expanded_groups.contains(&g) {
                    app.expanded_groups.retain(|open| *open != g);
                } else {
                    app.expanded_groups.push(g);
                }
                app.reveal_setting();
                app.invalidate();
                None
            }
            Self::Advanced => {
                app.advanced_settings = !app.advanced_settings;
                app.invalidate();
                None
            }
            Self::Browser(i) => return i.activate(app, x, y),
            Self::Workspace(i) => return i.activate(app),
            Self::Desktop(i) => return i.activate(app, x, y),
            Self::Shelf(i) => return i.activate(app),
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
                if let Some(index) = app.choose(
                    x,
                    y,
                    home::BACKGROUNDS.iter().map(|b| b.name),
                    home::BACKGROUNDS[app.preferences.background].name,
                )? {
                    app.select_home_background(index)?;
                }
                None
            }
            Self::Previews => {
                app.preferences.hide_pin_previews = !app.preferences.hide_pin_previews;
                if app.preferences.hide_pin_previews {
                    for tab in &mut app.tabs {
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
            Self::ScrollTest => {
                app.settings_open = false;
                Some(Action::New(navigation::DEMO_URL.into()))
            }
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
                app.toggle_site_blocking()?;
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
                if let Some(i) = app.choose(
                    x,
                    y,
                    levels.into_iter(),
                    levels[app.preferences.glass_clear as usize],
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
                if let Some(i) = app.choose(
                    x,
                    y,
                    levels.into_iter(),
                    levels[usize::from(app.preferences.glass_grain / 20)],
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
            Self::SidePanel => return app.choose_panel_site(x, y),
            Self::PrivateWindow => Some(Action::NewPrivateWindow),
            Self::SitePermissions => {
                app.site_permissions(x, y)?;
                None
            }
            Self::LiquidTabs => {
                app.preferences.plain_tabs = !app.preferences.plain_tabs;
                app.glide = None;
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
                if let Some(i) = app.choose(
                    x,
                    y,
                    components::Density::ALL.iter().map(|d| d.label()),
                    app.preferences.density.label(),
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
