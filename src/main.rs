#![cfg_attr(not(test), windows_subsystem = "windows")]
mod arc_import;
mod arc_setup;
mod bookmark_menu;
mod bookmarks_html;
mod browser;
mod browser_settings;
mod chrome_lines;
mod components;
mod contact_fill;
mod crx;
mod desktop_settings;
mod download_panel;
mod download_panel_smoke;
mod download_shelf;
mod downloads;
mod floating_video;
mod link_placement;
mod media_chrome;
mod meet_window;
mod navigation_menu;
mod package_updates;
mod pin_rows;
mod pin_sharing;
mod portable_updates;
mod tab_cycle;
mod undo_tab;
mod webmail;
mod welcome;
thread_local! {static COMPACT_WINDOW: Cell<bool> = const { Cell::new(false) };}
mod apple_passwords;
mod back_swipe;
mod closed_window;
mod developer_mode;
mod device_link;
mod dpi;
mod element_shapes;
mod engine_suggestions;
mod extension_panel;
mod extension_popup;
mod extensions;
mod external_links;
mod favicon;
mod find;
mod folder_sync;
mod fullscreen;
mod glance;
mod glance_card;
mod graphics;
mod groups;
mod hidden_items;
mod home;
mod home_folder;
mod home_tiles;
mod https_first;
mod icloud_bookmarks;
mod language_packs;
mod launcher_keys;
mod library;
mod link_chooser;
mod local_places;
mod navigation;
mod omnibox;
mod omnibox_veil;
mod opt_in;
mod package_install;
mod page_capture;
mod page_tools;
mod password_vault;
mod peek;
mod preferences;
mod private_window;
mod progress;
mod quit;
mod release_notes;
mod search_shortcuts;
mod session;
mod setting_controls;
mod site_access;
mod site_card;
mod site_permissions;
mod site_search;
mod space_buttons;
mod space_routes;
mod spaces;
mod spaces_exchange;
mod split_controls;
mod store_offer;
mod tab_restore;
mod tab_sleep;
mod test_session;
mod tile_editor;
mod translation;
mod twin_history;
mod twin_reading;
mod twin_rows;
mod twins;
mod visual_effects;
mod windows_sync;
mod workspace_settings;
mod workspace_sync;
use groups::Row;
use spaces::{NameTarget, Spaces};
mod input_settings;
mod setting_aliases;
mod settings;
mod settings_search;
mod site_styles;
mod style_editor;
use settings::Page;
mod panel_line;
mod panel_line_smoke;
mod shield;
mod side_panel;
mod site_popup;
mod smoke;
mod smoke_click;
mod ui;
mod visual_settings;
mod wallpaper;

use browser::wide;
use graphics::{rect, Graphics};
use preferences::Preferences;
use std::{
    cell::{Cell, RefCell},
    collections::VecDeque,
    mem::size_of,
    path::PathBuf,
    rc::Rc,
    time::Instant,
};
use webview2_com::{ExecuteScriptCompletedHandler, Microsoft::Web::WebView2::Win32::*};
use windows::{
    core::*,
    Win32::{
        Foundation::*,
        Graphics::{Dwm::*, Gdi::*},
        System::{Com::*, LibraryLoader::*},
        UI::{Controls::*, HiDpi::*, Input::KeyboardAndMouse::*, WindowsAndMessaging::*},
    },
};

const WAKE: u32 = WM_APP + 1;
const SIDE: f32 = 232.;
const DEMO: &str = include_str!("../assets/pages/scroll.html");
thread_local! {
    static APP:RefCell<Option<App>>=const {RefCell::new(None)};
    static DEFERRED_WAKE:Cell<bool>=const {Cell::new(false)};
    static EVENTS:RefCell<VecDeque<Event>>=const {RefCell::new(VecDeque::new())};
    static EDIT_COMPOSITION_START: RefCell<Option<String>> = const { RefCell::new(None) };
    static EDIT_PROC:RefCell<WNDPROC>=const {RefCell::new(None)};
}
enum Action {
    Pane(u64, split_controls::Command),
    FillVault,
    KeepCompact,
    Developer(developer_mode::Command),
    EditSiteStyle,
    CapturePage(usize),
    Zoom(i8),
    HideElement,
    ManageHidden,
    ReopenTab,
    Fullscreen,
    NewPrivateWindow,
    PictureInPicture,
    SwitchTabs,
    SwitchRow(i32),
    ExtensionActions,
    Find(find::Command),
    Reader,
    New(String),
    NewWindow,
    Close,
    Select(usize),
    NumberedSpace(usize),
    SiteLink(u64, String, bool, bool),
    CloseWindow,
    Quit,
    NumberedTab(usize),
    Cycle(i32),
    Address,
    AddressLine,
    Navigate(String),
    Back,
    Forward,
    Reload,
    Material,
    HideEdit,
    Settings,
    Theme,
    Orientation,
    Fold,
    Pin,
    Bookmark,
    Downloads,
    Split,
    Shield,
    Panel,
    PageInPanel,
}
enum Event {
    BackSwipe(u64, String),
    VaultField(u64, password_vault::Account, String),
    VaultFilled(u64, bool),
    UndoClose(u64, String),
    Welcome(u64, String),
    IdleProbe(u64, u64, bool, bool),
    Suspended(u64, u64, bool),
    PickedElement(u64, String),
    IconChanged(u64),
    Icon(u64, u64, String, Option<IStream>),
    SavedHistory(u64, String, String),
    SavedPosition(u64, String),
    SettingsQueryChanged,
    PickDownload(
        ICoreWebView2DownloadStartingEventArgs,
        ICoreWebView2Deferral,
    ),
    PermissionChoices(Result<site_permissions::Choices>),
    SavedPermissions(Result<site_permissions::SavedPermissions>),
    ClearedData(Vec<i64>, usize, Result<()>),
    FullscreenPage(u64, bool),
    LeaveDetached,
    EscapeFullscreen,
    FloatCandidate(floating_video::Candidate),
    FloatControl(u64, floating_video::Command),
    SystemFloatStarted(u64),
    FloatFlick(u64, i32, i32),
    FloatStatus(u64, bool, bool),
    PictureState(String),
    ShieldProbe(bool),
    FieldChanged(bool, String),
    UseSuggestion,
    LearnedSearchSite(u64, u64, String, String),
    MediaSound(u64, bool),
    DownloadMotion(bool),
    TrackDownload(i64, ICoreWebView2DownloadOperation),
    DownloadAction(u64, String),
    NavigationMenu(navigation_menu::Menu),
    AppearanceProbe(bool),
    ReaderState(String),
    Environment(Result<ICoreWebView2Environment>),
    Controller(u64, Result<ICoreWebView2Controller>),
    Source(u64, String),
    TwinHistory(twin_history::Update),
    Picture(u64, u64, Option<IStream>),
    PackageFinished(i64, Result<()>),
    StoreAdd(u64, String),
    StorePlacement(u64, String, bool),
    Extensions(i64, Result<Vec<extensions::Extension>>, bool),
    ExtensionChanged(i64, Result<()>),
    ExtensionRemoved(i64, String, Result<()>),
    ClosePopup(u64),
    OpenSitePopup(u64, String, site_popup::Request),
    ResizeSitePopup(HWND),
    CloseSitePopup(HWND),
    PopupPath(u64, Option<String>),
    ExtensionOptions(u64, Option<String>),
    BindExtensionPanel(u64, String),
    PopupLink(u64, String),
    PopupSize(u64, [f32; 2]),
    Title(u64, String),
    Loading(u64, u64),
    Content(u64, u64),
    Loaded(u64, u64, bool, i32),
    CloseTab(u64),
    Focused(u64),
    Notice(String),
    TranslationIssue(u64, String),
    Mail(u64, String, bool),
    StyleRefresh,
    TileEditor(HWND, u16),
    SelectExternal(i64, u64),
    ArriveInSpace(i64, String),
    PeekLink(u64, String, bool),
    PinnedLink(u64, String),
    PeekControl(u64, bool),
    Action(Action),
    PageAction(u64, Action),
    Probe(String),
    WallpaperProbe(bool),
    CookieProbe(bool),
    SiteProbe(bool),
    ManagedAccessReport(String),
    ClickProbe(u8, bool),
    SiteInstalled(i64, Result<String>, PathBuf, String, String),
}
fn emit(hwnd: HWND, event: Event) {
    EVENTS.with(|q| q.borrow_mut().push_back(event));
    unsafe {
        let _ = PostMessageW(Some(hwnd), WAKE, WPARAM(0), LPARAM(0));
    }
}
struct Tab {
    history_store: Cell<i64>,
    opener: Option<back_swipe::Opener>,
    rest: tab_sleep::Rest,
    named: bool,
    document_title: String,
    extension_origin: Option<String>,
    icon: Option<windows::Win32::Graphics::Direct2D::ID2D1Bitmap1>,
    requested: Cell<bool>,
    media_registration: browser_settings::MediaRegistration,
    keepsake: tab_restore::Keepsake,
    id: u64,
    url: String,
    title: String,
    progress: progress::Progress,
    controller: Option<ICoreWebView2Controller>,
    web: Option<ICoreWebView2>,
    trusted_document_pending: Rc<Cell<bool>>,
    download_document: Cell<u128>,
    picture: Option<windows::Win32::Graphics::Imaging::IWICBitmap>,
    profile: i64,
    group: Option<String>,
    generation: u64,
    capturing: bool,
    pinned: bool,
    pin_id: Option<i64>,
    twin: Option<twins::Twin>,
}
impl Tab {
    fn monogram(&self) -> String {
        if self.url == navigation::HOME {
            return String::new();
        }
        let site = shield::host(&self.url);
        let label = if self.pinned || site.is_none() {
            self.title.as_str()
        } else {
            let host = site.as_deref().unwrap_or_default();
            host.strip_prefix("www.").unwrap_or(host)
        };
        label
            .chars()
            .next()
            .map(|first| first.to_uppercase().collect())
            .unwrap_or_else(|| "•".into())
    }
    fn new(id: u64, url: String, profile: i64) -> Self {
        Self {
            history_store: Cell::new(profile),
            opener: None,
            named: false,
            document_title: String::new(),
            extension_origin: None,
            rest: Default::default(),
            icon: None,
            requested: Cell::new(false),
            media_registration: Default::default(),
            keepsake: Default::default(),
            id,
            url,
            title: "New tab".into(),
            progress: Default::default(),
            controller: None,
            web: None,
            trusted_document_pending: Rc::new(Cell::new(false)),
            download_document: Cell::new(0),
            picture: None,
            profile,
            group: None,
            generation: 0,
            capturing: false,
            pinned: false,
            pin_id: None,
            twin: None,
        }
    }
}
impl Drop for Tab {
    fn drop(&mut self) {
        if let Some(c) = &self.controller {
            unsafe {
                let _ = c.Close();
            }
        }
    }
}
struct App {
    visual: visual_settings::Visual,
    closed_window: closed_window::State,
    recently_closed: VecDeque<tab_restore::Closed>,
    presentation: Option<fullscreen::Presentation>,
    detached: Option<fullscreen::Detached>,
    floating_video: Option<floating_video::Player>,
    system_float: Option<u64>,
    fullscreen_reminder: Option<(HWND, Instant)>,
    memory_pressure: tab_sleep::MemoryPressure,
    effects: visual_effects::Effects,
    contact_profiles: std::collections::BTreeSet<i64>,
    history_request: u64,
    media_chrome: media_chrome::State,
    dragging_side: bool,
    dragging_panel: bool,
    private_folder: Option<PathBuf>,
    find: Option<find::Panel>,
    hwnd: HWND,
    edit: HWND,
    split_capsule: split_controls::Capsule,
    host: HWND,
    veil: HWND,
    font: HFONT,
    edit_brush: HBRUSH,
    graphics: Graphics,
    library: rusqlite::Connection,
    workspace: workspace_settings::State,
    wallpaper: Option<wallpaper::Wallpaper>,
    extensions: Vec<extensions::Extension>,
    popup: Option<extension_popup::Popup>,
    extension_panels: Vec<extension_popup::Popup>,
    site_popups: Vec<site_popup::Popup>,
    package_committing: bool,
    store_offer: store_offer::Offer,
    package_job: Option<package_install::Job>,
    icloud_import: Option<icloud_bookmarks::Job>,
    split_ratio: f32,
    split: Option<[u64; 2]>,
    peek: Option<peek::Peek>,
    download_shelf: download_shelf::Shelf,
    transfers: download_panel::Transfers,
    language: language_packs::Pack,
    update_state: package_updates::State,
    folder_sync: folder_sync::FolderSync,
    opt_in: Option<opt_in::Job>,
    desktop: desktop_settings::Desktop,
    dev_rules: Rc<RefCell<developer_mode::Rules>>,
    dev_bar: developer_mode::Bar,
    test_session: Option<test_session::Session>,
    vault_pending: Option<password_vault::Pending>,
    quick_window: bool,
    browser_options: Rc<Cell<browser_settings::Policy>>,
    runtime_passkeys: bool,
    preferences: Preferences,
    shield: Rc<Cell<bool>>,
    shield_exceptions: shield::Exceptions,
    site_styles: site_styles::Rules,
    shapes: element_shapes::Rules,
    hidden_items: hidden_items::Rules,
    glide: Option<visual_effects::LensMotion>,
    env: Option<ICoreWebView2Environment>,
    spaces: Spaces,
    window_slot: i64,
    data_version: i64,
    share_tabs: bool,
    reading: Option<twin_history::Reading>,
    library_revision: i64,
    name_target: Option<NameTarget>,
    tabs: Vec<Tab>,
    side_panel: Option<Tab>,
    panel_edit: HWND,
    active: usize,
    next_id: u64,
    width: f32,
    height: f32,
    scale: f32,
    glass_available: bool,
    motion: bool,
    status: String,
    hover: i32,
    pressed: i32,
    settings_focus: i32,
    settings_offset: usize,
    expanded_groups: Vec<setting_controls::SettingsGroup>,
    advanced_settings: bool,
    glance: Option<u64>,
    glance_wait: Option<Instant>,
    card: Option<glance_card::Card>,
    tab_offset: usize,
    smoke: Option<PathBuf>,
    smoke_step: u8,
    started: Instant,
    smoke_results: serde_json::Value,
    field_open: bool,
    explicit_address_line: bool,
    show_home_tiles: bool,
    show_home_grid: bool,
    private_home_version: i64,
    tile_focus: Option<usize>,
    tile_editor: Option<tile_editor::Editor>,
    private_home: Option<(rusqlite::Connection, i64)>,
    chrome_bookmarks: Vec<bookmark_menu::Bookmark>,
    home_tiles: Vec<home_tiles::Tile>,
    home_tile_icons:
        std::collections::BTreeMap<(i64, String), windows::Win32::Graphics::Direct2D::ID2D1Bitmap1>,
    switcher: Option<omnibox::Switcher>,
    predict_history: bool,
    site_search: site_search::Field,
    suggestions: engine_suggestions::Suggestions,
    completed_address: Option<(String, String)>,
    settings_search: settings_search::Search,
    settings_open: bool,
    settings_page: Page,
}
impl Drop for App {
    fn drop(&mut self) {
        unsafe {
            self.floating_video.take();
            if let Some(detached) = self.detached.take() {
                detached.close_window();
            }
            self.clear_fullscreen_reminder();
            let _ = DeleteObject(self.font.into());
            let _ = DeleteObject(self.edit_brush.into());
        }
    }
}

impl App {
    unsafe fn new(
        hwnd: HWND,
        smoke: Option<PathBuf>,
        private_folder: Option<PathBuf>,
    ) -> Result<Self> {
        let mut r = RECT::default();
        GetClientRect(hwnd, &mut r)?;
        let scale = GetDpiForWindow(hwnd) as f32 / 96.;
        let graphics = Graphics::new(hwnd, r.right as u32, r.bottom as u32)?;
        let host_class = WNDCLASSW {
            lpfnWndProc: Some(split_host_proc),
            hCursor: LoadCursorW(None, IDC_SIZEWE)?,
            lpszClassName: w!("AerisPageHost"),
            hInstance: HINSTANCE(GetModuleHandleW(None)?.0),
            ..Default::default()
        };
        RegisterClassW(&host_class);
        let host = CreateWindowExW(
            WINDOW_EX_STYLE(0),
            w!("AerisPageHost"),
            w!(""),
            WS_CHILD | WS_VISIBLE | WS_CLIPCHILDREN,
            0,
            0,
            100,
            100,
            Some(hwnd),
            None,
            None,
            None,
        )?;
        let veil = omnibox_veil::create(hwnd)?;
        let edit = CreateWindowExW(
            WS_EX_LAYERED,
            w!("EDIT"),
            w!(""),
            WS_CHILD | WS_TABSTOP | WINDOW_STYLE(ES_AUTOHSCROLL as u32),
            0,
            0,
            100,
            30,
            Some(hwnd),
            None,
            None,
            None,
        )?;
        SetLayeredWindowAttributes(edit, COLORREF(0), 255, LWA_ALPHA)?;
        let old = SetWindowLongPtrW(edit, GWLP_WNDPROC, edit_proc as *const () as isize);
        EDIT_PROC.with(|p| {
            *p.borrow_mut() = Some(std::mem::transmute::<
                isize,
                unsafe extern "system" fn(HWND, u32, WPARAM, LPARAM) -> LRESULT,
            >(old))
        });
        SendMessageW(edit, EM_SETLIMITTEXT, Some(WPARAM(8192)), Some(LPARAM(0)));
        let cue = wide("Search or enter address");
        SendMessageW(
            edit,
            EM_SETCUEBANNER,
            Some(WPARAM(1)),
            Some(LPARAM(cue.as_ptr() as isize)),
        );
        let font = dpi::control_font(15., scale)?;
        dpi::assign_font(edit, font);
        let mut motion = BOOL(1);
        let _ = SystemParametersInfoW(
            SPI_GETCLIENTAREAANIMATION,
            0,
            Some(&mut motion as *mut _ as _),
            SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0),
        );
        let private_home_source =
            if private_folder.is_some() && smoke.is_none() && !test_session::running() {
                home_folder::open_private_source()
            } else {
                None
            };
        let library = library::open(smoke.is_some() || private_folder.is_some())
            .map_err(spaces::database_error)?;
        if smoke.is_some() {
            // The native interaction suite exercises multi-Space layouts.
            library
                .execute(
                    "UPDATE workspace_settings SET value=1 WHERE key='spaces'",
                    [],
                )
                .map_err(spaces::database_error)?;
        }
        let mut workspace = workspace_settings::State::default();
        workspace.reload(&library).map_err(spaces::database_error)?;
        let update_state = package_updates::State::new(&library);
        let mut app = Self {
            language: language_packs::Pack::current(&library),
            visual: Default::default(),
            closed_window: Default::default(),
            recently_closed: VecDeque::new(),
            presentation: None,
            detached: None,
            floating_video: None,
            system_float: None,
            fullscreen_reminder: None,
            memory_pressure: tab_sleep::MemoryPressure::new(),
            effects: Default::default(),
            contact_profiles: Default::default(),
            history_request: 0,
            media_chrome: Default::default(),
            dragging_side: false,
            dragging_panel: false,
            find: None,
            hwnd,
            edit,
            split_capsule: split_controls::Capsule::new(hwnd)?,
            host,
            veil,
            font,
            edit_brush: CreateSolidBrush(COLORREF(0xffffff)),
            graphics,
            wallpaper: None,
            extensions: vec![],
            popup: None,
            extension_panels: Vec::new(),
            site_popups: Vec::new(),
            package_committing: false,
            store_offer: store_offer::Offer::new(hwnd)?,
            package_job: None,
            icloud_import: None,
            library,
            workspace,
            private_folder,
            split_ratio: 0.5,
            split: None,
            peek: None,
            download_shelf: Default::default(),
            transfers: Default::default(),
            folder_sync: Default::default(),
            update_state,
            opt_in: None,
            desktop: Default::default(),
            dev_rules: Default::default(),
            dev_bar: developer_mode::Bar::new(hwnd)?,
            test_session: None,
            vault_pending: None,
            quick_window: std::env::args().nth(1).as_deref() == Some("--quick-window"),
            browser_options: Default::default(),
            runtime_passkeys: true,
            preferences: Preferences::default(),
            shield: Rc::new(Cell::new(true)),
            shield_exceptions: Default::default(),
            site_styles: Default::default(),
            shapes: Default::default(),
            hidden_items: Default::default(),
            glide: None,
            env: None,
            spaces: Default::default(),
            window_slot: 1,
            data_version: 0,
            share_tabs: false,
            reading: None,
            library_revision: -1,
            name_target: None,
            tabs: vec![],
            side_panel: None,
            panel_edit: panel_line::create(hwnd)?,
            active: 0,
            next_id: 1,
            width: r.right as f32 / scale,
            height: r.bottom as f32 / scale,
            scale,
            glass_available: false,
            motion: motion.as_bool(),
            status: "Starting WebView2…".into(),
            hover: -1,
            pressed: -1,
            settings_focus: -1,
            settings_offset: 0,
            expanded_groups: Vec::new(),
            advanced_settings: false,
            glance: None,
            glance_wait: None,
            card: None,
            tab_offset: 0,
            smoke,
            smoke_step: 0,
            started: Instant::now(),
            smoke_results: serde_json::json!({}),
            field_open: false,
            explicit_address_line: false,
            show_home_tiles: false,
            show_home_grid: true,
            private_home_version: -1,
            tile_focus: None,
            tile_editor: None,
            private_home: private_home_source,
            chrome_bookmarks: Vec::new(),
            home_tiles: Vec::new(),
            home_tile_icons: Default::default(),
            switcher: None,
            predict_history: true,
            site_search: site_search::Field::new(edit)?,
            suggestions: engine_suggestions::Suggestions::new(hwnd)?,
            completed_address: None,
            settings_search: settings_search::Search::new(hwnd)?,
            settings_open: false,
            settings_page: Page::General,
        };
        app.contact_profiles =
            contact_fill::initialize(&mut app.library).map_err(spaces::database_error)?;
        app.init_visual()?;
        app.backdrop();
        app.load_hidden_items()?;
        app.sync_shapes()?;
        app.sync_site_styles()?;
        app.load_site_blocking()?;
        app.load_home_tiles()?;
        app.sync_browser_options()?;
        app.sync_desktop()?;
        app.sync_dev_rules()?;
        app.sync_download_shelf()?;
        app.sync_folder_config()?;
        Ok(app)
    }
    unsafe fn backdrop(&mut self) {
        let dark = BOOL(self.preferences.dark as i32);
        let _ = DwmSetWindowAttribute(
            self.hwnd,
            DWMWA_USE_IMMERSIVE_DARK_MODE,
            &dark as *const _ as _,
            size_of::<BOOL>() as u32,
        );
        let corner = if self.presentation.is_some() {
            DWMWCP_DONOTROUND
        } else {
            DWMWCP_ROUND
        };
        let _ = DwmSetWindowAttribute(
            self.hwnd,
            DWMWA_WINDOW_CORNER_PREFERENCE,
            &corner as *const _ as _,
            size_of::<DWM_WINDOW_CORNER_PREFERENCE>() as u32,
        );
        let backdrop = match if self.presentation.is_some() {
            2
        } else {
            self.preferences.material
        } {
            0 | 3 => DWMSBT_TRANSIENTWINDOW,
            1 => DWMSBT_MAINWINDOW,
            _ => DWMSBT_NONE,
        };
        self.glass_available = DwmSetWindowAttribute(
            self.hwnd,
            DWMWA_SYSTEMBACKDROP_TYPE,
            &backdrop as *const _ as _,
            size_of::<DWM_SYSTEMBACKDROP_TYPE>() as u32,
        )
        .is_ok();
        let _ = DwmExtendFrameIntoClientArea(
            self.hwnd,
            &MARGINS {
                cxLeftWidth: -1,
                cxRightWidth: -1,
                cyTopHeight: -1,
                cyBottomHeight: -1,
            },
        );
    }
    unsafe fn resize(&mut self) {
        // A synchronous placement change can deliver a nested DPI notification
        // while the application already holds its window state.
        self.update_control_scale(GetDpiForWindow(self.hwnd));
        self.resize_surface();
    }

    unsafe fn resize_surface(&mut self) {
        let mut r = RECT::default();
        if GetClientRect(self.hwnd, &mut r).is_err() {
            return;
        }
        self.width = r.right as f32 / self.scale;
        self.height = r.bottom as f32 / self.scale;
        if let Err(e) = self
            .graphics
            .resize(r.right.max(1) as u32, r.bottom.max(1) as u32)
        {
            self.status = format!("Rendering error: {e}");
        }
        self.layout();
        self.invalidate();
    }
    unsafe fn invalidate(&self) {
        let _ = InvalidateRect(Some(self.hwnd), None, false);
    }
    fn current(&self) -> Option<&Tab> {
        self.tabs.get(self.active)
    }
    unsafe fn append_tab(&mut self, url: String) -> Result<()> {
        let id = self.next_id;
        self.next_id += 1;
        self.tabs.push(Tab::new(id, url, self.spaces.profile));
        Ok(())
    }
    unsafe fn add_tab(&mut self, url: String) -> Result<()> {
        let insertion = if self
            .workspace
            .number(workspace_settings::Item::NewTabPosition)
            == 1
        {
            link_placement::first_loose(&self.tabs)
        } else {
            self.tabs.len()
        };
        self.add_tab_at(url, insertion)
    }
    unsafe fn add_tab_at(&mut self, url: String, destination: usize) -> Result<()> {
        if self.tabs.len() >= 32 {
            self.status = "You can open up to 32 tabs in each space.".into();
            return Ok(());
        }

        self.hide_glance();
        self.field_open = false;
        self.settings_open = false;
        let _ = ShowWindow(self.edit, SW_HIDE);
        self.float_playing_video();
        self.append_tab(url)?;
        self.tabs[destination..].rotate_right(1);
        self.active = destination;
        self.reveal_active();
        self.layout();
        self.invalidate();
        if self.current().is_some_and(|t| t.url == navigation::HOME) && self.smoke.is_none() {
            self.action(Action::Address)?;
        }
        Ok(())
    }
    unsafe fn navigate_tab(&mut self, id: u64) -> Result<()> {
        if let Some(t) = self.pages().find(|t| t.id == id) {
            if let Some(web) = &t.web {
                let panel;
                let content = wide(if t.url == download_panel::PAGE {
                    let token = CoCreateGuid()?.to_u128();
                    t.download_document.set(token);
                    panel =
                        download_panel::document(&home::control_style(&self.preferences), token);
                    &panel
                } else if library::panel(&t.url) {
                    panel = library::render(
                        &self.library,
                        if t.url == library::HIST {
                            t.history_store.get()
                        } else {
                            t.profile
                        },
                        &t.url,
                        &home::control_style(&self.preferences),
                    )
                    .map_err(|e| Error::new(E_FAIL, e.to_string()))?;
                    &panel
                } else if t.url == navigation::HOME {
                    panel = home::document(
                        self.preferences.background,
                        &self.visual,
                        self.preferences.dark,
                        self.wallpaper.as_ref().map(|w| w.encoded.as_str()),
                        &if self.show_home_tiles {
                            self.home_page_links(t.profile)
                                .map_err(spaces::database_error)?
                        } else {
                            String::new()
                        },
                        &home::control_style(&self.preferences),
                    );
                    &panel
                } else if t.url == navigation::DEMO_URL {
                    panel =
                        DEMO.replace("PAGE_SCRIPT", include_str!("../target/web/scroll-page.js"));
                    &panel
                } else {
                    &t.url
                });
                if t.url == navigation::HOME
                    || t.url == navigation::DEMO_URL
                    || library::panel(&t.url)
                {
                    t.trusted_document_pending.set(true);
                    web.NavigateToString(PCWSTR(content.as_ptr()))?;
                } else {
                    t.trusted_document_pending.set(false);
                    web.Navigate(PCWSTR(content.as_ptr()))?;
                }
            }
        }
        Ok(())
    }
    unsafe fn close_tab(&mut self, id: u64) -> Result<()> {
        self.extension_panels.retain(|p| p.owner_tab != id);
        self.site_popups.retain(|p| p.call_opener != Some(id));
        if self.workspace.on(workspace_settings::Item::PinHome) {
            if let Some(i) = self.tabs.iter().position(|t| t.id == id && t.pinned) {
                return self.pin_home(i);
            }
        }
        if self.tabs.len() == 1
            && self.tabs[0].id == id
            && self.tabs[0].url == navigation::HOME
            && !self.tabs[0].pinned
        {
            if !self.workspace.on(workspace_settings::Item::KeepWindow) {
                PostMessageW(Some(self.hwnd), WM_CLOSE, WPARAM(0), LPARAM(0))?;
            }
            return Ok(());
        }
        let was_active = self.current().is_some_and(|t| t.id == id);
        self.remove_tab(id, true)?;
        if was_active && self.just_remembered(id) {
            self.arm_close_undo()?;
        }
        Ok(())
    }
    unsafe fn remove_tab(&mut self, id: u64, remember: bool) -> Result<()> {
        if self.floating_video.as_ref().is_some_and(|p| p.id == id) {
            self.float_command(floating_video::Command::Close)?;
        }
        if let Some(index) = self.tabs.iter().position(|t| t.id == id) {
            let closed = if remember {
                self.closed_record(index)?
            } else {
                None
            };
            if self.split.is_some_and(|p| p.contains(&id)) {
                self.split = None;
            }
            self.forget_twin(&self.tabs[index])?;
            self.set_pin(index, false)?;
            let closing_active = index == self.active;
            self.tabs.remove(index);
            self.workspace.forget_tab(id);
            if let Some(closed) = closed {
                self.remember_tab(closed);
            }
            if index < self.active {
                self.active = self.active.saturating_sub(1);
            }
            self.active = self.active.min(self.tabs.len().saturating_sub(1));
            if closing_active && self.workspace.on(workspace_settings::Item::CloseGoesBack) {
                if let Some(previous) = self.workspace.previous(&self.tabs) {
                    self.active = previous;
                }
            }
            if self.tabs.is_empty()
                || (remember
                    && closing_active
                    && self.workspace.on(workspace_settings::Item::NewAfterLast)
                    && self.tabs.iter().all(|t| t.pinned))
            {
                self.add_tab(navigation::HOME.into())?;
            }
            self.reveal_active();
            self.layout();
            self.invalidate();
        }
        Ok(())
    }
    fn request_picture(&mut self, id: u64) {
        if self.preferences.hide_pin_previews || self.private_folder.is_some() {
            return;
        }
        if let Some(tab) = self.tabs.iter_mut().find(|t| {
            t.id == id && t.pinned && !t.rest.asleep() && !t.capturing && t.progress.ready
        }) {
            if let Some(web) = &tab.web {
                tab.capturing =
                    unsafe { glance::capture(web, self.hwnd, id, tab.generation).is_ok() };
            }
        }
    }
    unsafe fn action(&mut self, action: Action) -> Result<()> {
        if !matches!(action, Action::Navigate(_)) {
            self.site_search.clear(self.edit);
        }
        self.tile_editor = None;
        self.clear_close_undo();
        if let Some(id) = self.fullscreen_tab() {
            if !matches!(action, Action::Fullscreen) {
                if let Some(web) = self
                    .pages()
                    .find(|t| t.id == id)
                    .and_then(|t| t.web.as_ref())
                {
                    let _ = web.ExecuteScript(
                        w!("if(document.fullscreenElement)document.exitFullscreen().catch(()=>{})"),
                        None,
                    );
                }
                self.fullscreen_page(id, false)?;
            }
        }
        self.hide_glance();
        let previous = self.active;
        match action {
            Action::KeepCompact => {
                if self.quick_window {
                    if let Some(url) = self
                        .current()
                        .map(|t| t.url.clone())
                        .filter(|s| shield::host(s).is_some())
                    {
                        std::process::Command::new(
                            std::env::current_exe()
                                .map_err(|e| Error::new(E_FAIL, e.to_string()))?,
                        )
                        .args(["--open-full", &url])
                        .spawn()
                        .map_err(|e| Error::new(E_FAIL, e.to_string()))?;
                        PostMessageW(Some(self.hwnd), WM_CLOSE, WPARAM(0), LPARAM(0))?;
                    }
                }
            }
            Action::FillVault => self.fill_saved_sign_in()?,
            Action::Developer(cmd) => self.developer_action(cmd)?,
            Action::Zoom(direction) => self.step_zoom(direction)?,
            Action::Fullscreen => {
                if self.presentation.is_some() {
                    self.leave_fullscreen()?;
                } else {
                    self.enter_fullscreen(true, None)?;
                }
            }
            Action::ExtensionActions => self.list_extensions(true)?,
            Action::Find(find::Command::Open) if self.settings_open => {
                self.focus_settings_search(true);
            }
            Action::Find(cmd) => return self.find_command(cmd),
            Action::NewWindow | Action::NewPrivateWindow => {
                let exe = std::env::current_exe().map_err(|e| Error::new(E_FAIL, e.to_string()))?;
                let mut cmd = std::process::Command::new(exe);
                if self.private_folder.is_some() || matches!(action, Action::NewPrivateWindow) {
                    cmd.arg("--private").arg("--home-profile").arg(
                        self.private_home
                            .as_ref()
                            .map_or(self.spaces.profile, |(_, id)| *id)
                            .to_string(),
                    );
                } else {
                    cmd.args(["--space", &self.spaces.id.to_string()]);
                }
                cmd.spawn().map_err(|e| Error::new(E_FAIL, e.to_string()))?;
            }
            Action::SwitchTabs => {
                self.action(Action::Address)?;
                self.switcher = Some(Default::default());
                SetWindowTextW(self.edit, w!(""))?;
                self.layout();
            }
            Action::SwitchRow(delta) => {
                let count = self.switcher_rows().len();
                if let Some(s) = &mut self.switcher {
                    if count > 0 {
                        s.selected = (s.selected as i32 + delta).rem_euclid(count as i32) as usize;
                    }
                }
            }
            Action::PictureInPicture => self.picture_in_picture()?,
            Action::HideElement => self.pick_element()?,
            Action::ManageHidden => self.manage_hidden_items()?,
            Action::EditSiteStyle => self.edit_site_style()?,
            Action::Reader => self.reading_mode()?,
            Action::Quit => self.quit_browser()?,
            Action::CloseWindow => {
                PostMessageW(Some(self.hwnd), WM_CLOSE, WPARAM(0), LPARAM(0))?;
            }
            Action::SiteLink(source, url, background, sized) => {
                self.open_site_link(source, url, background, sized)?
            }
            Action::New(url)
                if url == navigation::HOME
                    && self.workspace.on(workspace_settings::Item::Floating)
                    && self.current().is_some_and(|t| t.url != navigation::HOME) =>
            {
                self.action(Action::Address)?;
                SetWindowTextW(self.edit, w!(""))?;
                self.workspace.floating = true;
                self.layout();
            }
            Action::New(url) => self.add_tab(url)?,
            Action::Pane(id, command) => self.pane_command(id, command)?,
            Action::ReopenTab => self.reopen_tab()?,
            Action::Close => {
                if let Some(t) = self.current() {
                    self.close_tab(t.id)?;
                }
            }
            Action::NumberedSpace(n) => self.numbered_destination(n, true)?,
            Action::NumberedTab(n) => self.numbered_destination(n, false)?,
            Action::Select(i) => {
                if let Some(id) = self.tabs.get(i).map(|t| t.id) {
                    self.restore_system_player(id);
                }
                if self
                    .floating_video
                    .as_ref()
                    .is_some_and(|p| p.automatic && self.tabs.get(i).is_some_and(|t| t.id == p.id))
                {
                    self.float_command(floating_video::Command::Close)?;
                }
                if let Some(player) = self
                    .detached
                    .as_ref()
                    .filter(|d| self.tabs.get(i).is_some_and(|t| t.id == d.id))
                {
                    player.activate();
                    return Ok(());
                }
                if i < self.tabs.len() {
                    if i != self.active {
                        self.float_playing_video();
                        self.sample_reading(true)?;
                        self.reading = None;
                    }
                    self.field_open = false;
                    self.settings_open = false;
                    let _ = ShowWindow(self.edit, SW_HIDE);
                    self.active = i;
                    self.reveal_active();
                    self.layout();
                    self.focus_page();
                }
            }
            Action::Cycle(delta) => {
                if !self.tabs.is_empty() {
                    self.field_open = false;
                    self.settings_open = false;
                    let _ = ShowWindow(self.edit, SW_HIDE);
                    self.step_cycle(delta);
                }
            }
            Action::Address | Action::AddressLine => {
                self.explicit_address_line = matches!(action, Action::AddressLine);
                self.workspace.floating = false;
                self.completed_address = None;
                self.switcher = None;
                self.name_target = None;
                self.field_open = true;
                self.settings_open = false;
                let value = wide(
                    self.current()
                        .map(|t| {
                            if t.url == navigation::HOME {
                                ""
                            } else {
                                &t.url
                            }
                        })
                        .unwrap_or(""),
                );
                SetWindowTextW(self.edit, PCWSTR(value.as_ptr()))?;
                if value.first() == Some(&0) && self.recent_places_allowed() {
                    self.show_recent_places()?;
                }
                self.layout();
                let _ = ShowWindow(self.edit, SW_SHOW);
                let _ = SetFocus(Some(self.edit));
                SendMessageW(self.edit, EM_SETSEL, Some(WPARAM(0)), Some(LPARAM(-1)));
            }
            Action::HideEdit => {
                self.workspace.floating = false;
                let restore_focus = self.live_omnibox() || self.editing_address_line();
                self.name_target = None;
                self.field_open = false;
                let _ = ShowWindow(self.edit, SW_HIDE);
                self.layout();
                if restore_focus {
                    self.focus_page();
                }
            }
            Action::Navigate(input) => {
                let mut input = if self.field_open
                    && self.name_target.is_none()
                    && self.site_search.active.is_some()
                {
                    let Some(url) = self.site_search.active.as_ref().and_then(|s| s.url(&input))
                    else {
                        return Ok(());
                    };
                    self.site_search.clear(self.edit);
                    url
                } else {
                    input
                };

                if self.field_open
                    && self.name_target.is_none()
                    && IsWindowVisible(self.suggestions.list).as_bool()
                    && self.suggestion_input_matches(&input)
                    && (self.suggestions.selection().is_some()
                        || (self.browser_options.get().top_suggestion
                            && !self.suggestions.typed_instead
                            && !input.is_empty()
                            && self.suggestions.site.is_none()))
                {
                    if self.suggestions.selection().is_none() {
                        self.suggestions.step(true);
                    }
                    return self.use_suggestion();
                }
                if self.field_open
                    && self.suggestions.typed_instead
                    && self.suggestion_input_matches(&input)
                {
                    input = self.suggestions.asked_text().to_owned();
                    self.switcher = None;
                    self.completed_address = None;
                    self.suggestions.clear();
                }
                if self.field_open && self.switcher.is_some() {
                    if let Some(s) = &mut self.switcher {
                        s.query.clone_from(&input);
                    }
                    let selected = self.switcher.as_ref().unwrap().selected;
                    if let Some(&index) = self.switcher_rows().get(selected) {
                        self.switcher = None;
                        self.action(Action::Select(index))?;
                    }
                    self.invalidate();
                    return Ok(());
                }
                if self.field_open && self.name_target.is_none() && self.address_command(&input)? {
                    return Ok(());
                }
                self.field_open = false;
                if let Some(target) = self.name_target.take() {
                    let _ = ShowWindow(self.edit, SW_HIDE);
                    self.layout();
                    self.apply_name(target, &input)?;
                    return Ok(());
                }
                let completed = self
                    .completed_address
                    .take()
                    .filter(|(visible, _)| *visible == input)
                    .map(|(_, url)| url);
                if let Some(url) = self.shortcut_url(&input)?.or(completed).or_else(|| {
                    navigation::resolve(
                        &input,
                        self.preferences.engine,
                        &self.preferences.custom_engine,
                    )
                }) {
                    if std::mem::take(&mut self.workspace.floating) {
                        self.add_tab(url)?;
                    } else if let Some(t) = self.tabs.get_mut(self.active) {
                        if url.starts_with("http://") || url.starts_with("https://") {
                            t.extension_origin = None;
                        }
                        t.url = url;
                        let id = t.id;
                        self.navigate_tab(id)?;
                    }
                    self.focus_page();
                } else {
                    self.status =
                        "Address blocked. Enter an HTTP or HTTPS address, or a search term.".into();
                }
                let _ = ShowWindow(self.edit, SW_HIDE);
                self.layout();
            }
            Action::Back => {
                if self.step_twin_history(-1)? {
                    return Ok(());
                }
                if self.step_reopened(-1)? {
                    return Ok(());
                }
                if let Some(w) = self.current().and_then(|t| t.web.as_ref()) {
                    let mut can = BOOL(0);
                    w.CanGoBack(&mut can)?;
                    if can.as_bool() {
                        w.GoBack()?;
                    }
                }
            }
            Action::Forward => {
                if self.step_twin_history(1)? {
                    return Ok(());
                }
                if self.step_reopened(1)? {
                    return Ok(());
                }
                if let Some(w) = self.current().and_then(|t| t.web.as_ref()) {
                    let mut can = BOOL(0);
                    w.CanGoForward(&mut can)?;
                    if can.as_bool() {
                        w.GoForward()?;
                    }
                }
            }
            Action::CapturePage(mode) => self.start_page_capture(mode)?,
            Action::Reload => {
                if let Some(w) = self.current().and_then(|t| t.web.as_ref()) {
                    w.Reload()?;
                }
            }
            Action::Material => {
                let next = match self.preferences.material {
                    2 => 0,
                    0 => 1,
                    _ => 2,
                };
                self.preferences.restore_glass(
                    Some(next),
                    Some(self.preferences.glass_style.material().into()),
                );
                self.backdrop();
                self.status = match self.preferences.material {
                    0 => "Frosted glass · Ctrl+G to change",
                    1 => "Mica · Ctrl+G to change",
                    _ => "Opaque background · Ctrl+G to change",
                }
                .into();
            }
            Action::Settings => {
                self.settings_open = !self.settings_open;
                self.settings_focus = -1;
                self.settings_search.clear();
                self.field_open = false;
                let _ = ShowWindow(self.edit, SW_HIDE);
                self.layout();
                if self.settings_open {
                    self.focus_settings_search(false);
                }
            }
            Action::Theme => {
                self.preferences.dark = !self.preferences.dark;
                for tab in self.pages() {
                    self.apply_page_appearance(tab)?;
                }
                self.refresh_page_controls()?;
                self.backdrop();
                for tab in self.pages() {
                    if let (Some(web), Some(ctrl)) = (&tab.web, &tab.controller) {
                        browser::theme(web, ctrl, self.preferences.dark)?;
                    }
                }
                let _ = DeleteObject(self.edit_brush.into());
                self.edit_brush = CreateSolidBrush(COLORREF(if self.preferences.dark {
                    0x2d2d2d
                } else {
                    0xffffff
                }));
                if self.current().is_some_and(|t| t.url == navigation::HOME) {
                    let id = self.current().unwrap().id;
                    self.navigate_tab(id)?;
                }
            }
            Action::Orientation => {
                self.glide = None;
                self.preferences.horizontal = !self.preferences.horizontal;
                self.preferences.collapsed = false;
                self.tab_offset = 0;
                self.layout();
            }
            Action::Fold => {
                let from = self.animated_left();
                self.preferences.collapsed = !self.preferences.collapsed;
                if self.edge_mode() {
                    self.effects.edge_open = !self.preferences.collapsed;
                }
                self.slide_column(from);
                self.layout();
            }
            Action::Split => {
                if self.split.take().is_none() {
                    if let Some(current) = self.current().map(|t| t.id) {
                        if self.tabs.len() == 1 {
                            self.add_tab(navigation::HOME.into())?;
                        }
                        if let Some(other) = self
                            .tabs
                            .iter()
                            .cycle()
                            .skip(previous + 1)
                            .take(self.tabs.len())
                            .find(|t| t.id != current)
                        {
                            self.split = Some([current, other.id]);
                        }
                    }
                }
                self.layout();
            }
            Action::Panel if self.panel_title().is_some() => self.close_panel(),
            Action::Panel => self.open_panel(
                self.preferences
                    .panel_site
                    .clone()
                    .unwrap_or_else(|| "https://claude.ai/new".into()),
            )?,
            Action::PageInPanel => {
                let url = self
                    .current()
                    .filter(|t| t.url != navigation::HOME)
                    .map_or_else(|| library::BOOK.to_owned(), |t| t.url.clone());
                self.open_panel(url)?;
            }
            Action::Shield => {
                let enabled = !self.shield.get();
                self.shield.set(enabled);
                self.refresh_site_blocking()?;
            }
            Action::Downloads => {
                self.open_downloads()?;
            }
            Action::Bookmark => {
                if let Some(t) = self.current() {
                    library::save(&self.library, t.profile, library::BOOK, &t.url, &t.title)
                        .map_err(|e| Error::new(E_FAIL, e.to_string()))?;
                    self.load_chrome_bookmarks()?;
                    self.layout();
                    self.invalidate();
                }
            }
            Action::Pin => {
                if let Some(pin) = self.current().map(|t| !t.pinned) {
                    self.set_pin(self.active, pin)?;
                    let t = &mut self.tabs[self.active];
                    let id = t.id;
                    if t.pinned {
                        self.request_picture(id);
                    } else {
                        t.picture = None;
                        t.generation += 1;
                        t.capturing = false;
                    }
                }
                self.reveal_active();
                self.layout();
            }
        }
        self.follow_find_page(false)?;
        if previous != self.active && self.chrome_motion() && self.liquid_selection() {
            let rows = self.sidebar_rows();
            if let (Some(a), Some(b)) = (
                rows.iter().position(|r| *r == Row::Tab(previous)),
                rows.iter().position(|r| *r == Row::Tab(self.active)),
            ) {
                let delta = if self.preferences.horizontal {
                    let slots = self.strip_slots(&rows, self.tab_offset);
                    let left = |index| {
                        slots
                            .iter()
                            .find(|(r, _, _)| *r == Row::Tab(index))
                            .map(|(_, x, _)| *x)
                    };
                    left(previous)
                        .zip(left(self.active))
                        .map_or(0., |(a, b)| a - b)
                } else {
                    (a as f32 - b as f32) * self.row_step()
                };
                self.glide = Some(visual_effects::LensMotion::retarget(self.glide, delta));
                SetTimer(Some(self.hwnd), 2, 16, None);
            }
        }
        self.invalidate();
        Ok(())
    }
    unsafe fn focus_page(&self) {
        if let Some(c) = self.current().and_then(|t| t.controller.as_ref()) {
            let _ = c.MoveFocus(COREWEBVIEW2_MOVE_FOCUS_REASON_PROGRAMMATIC);
        }
    }
    unsafe fn configure_page(
        &self,
        id: u64,
        ctrl: &ICoreWebView2Controller,
    ) -> Result<ICoreWebView2> {
        ctrl.SetIsVisible(false)?;
        let tab = self
            .pages()
            .find(|t| t.id == id)
            .ok_or_else(|| Error::from(E_POINTER))?;
        let web = browser::configure(
            self.hwnd,
            tab,
            ctrl,
            self.smoke.as_ref().map(|_| smoke_file()),
            &self.preferences,
            self.peek
                .as_ref()
                .filter(|p| p.page.id == id)
                .map(|p| p.preview_keys.clone()),
        )?;
        if self.smoke.is_some() {
            Self::smoke_hosts(&web)?;
        }
        let profile = tab.profile;
        let store = web.cast::<ICoreWebView2_13>()?.Profile()?;
        let name = browser::take_string(|p| store.ProfileName(p))?;
        tab.history_store.set(
            name.strip_prefix("Space-")
                .and_then(|id| id.parse::<i64>().ok())
                .filter(|id| *id > 0)
                .map_or(profile, |id| -id),
        );
        contact_fill::apply(&web, self.contact_fill_allowed(profile))?;
        if !self.runtime_passkeys {
            browser::suppress_passkey_requests(&web)?;
        }
        developer_mode::attach(&web, profile, self.dev_rules.clone())?;
        meet_window::attach(&web, self.browser_options.clone())?;
        translation::attach(&web, self.hwnd, id, self.browser_options.clone())?;
        browser_settings::attach(
            &web,
            self.env.as_ref().ok_or_else(|| Error::from(E_POINTER))?,
            self.browser_options.clone(),
            self.private_folder.is_some(),
        )?;
        self.pages()
            .find(|t| t.id == id)
            .unwrap()
            .media_registration
            .apply(&web, self.browser_options.get())?;
        site_styles::attach(&web, profile, self.site_styles.clone())?;
        element_shapes::attach(&web, self.shapes.clone(), profile)?;
        hidden_items::attach(&web, self.hidden_items.clone(), profile)?;
        shield::attach(
            &web,
            self.env.as_ref().unwrap(),
            self.shield.clone(),
            self.shield_exceptions.clone(),
            profile,
        )?;
        self.download_shelf.attach(&web, self.hwnd, profile)?;
        media_chrome::attach_player(&web, self.hwnd, id)?;
        browser::theme(&web, ctrl, self.preferences.dark)?;
        Ok(web)
    }
    unsafe fn event(&mut self, event: Event) -> Result<()> {
        match event {
            Event::IconChanged(id) => self.request_icon(id)?,
            Event::Icon(id, generation, uri, image) => {
                self.receive_icon(id, generation, &uri, image)?
            }
            Event::LeaveDetached => self.close_detached()?,
            Event::EscapeFullscreen => self.escape_fullscreen()?,
            Event::FullscreenPage(id, shown) => self.fullscreen_page(id, shown)?,
            Event::Environment(result) => {
                self.env = Some(result?);
                let args: Vec<_> = std::env::args().collect();
                if args.get(1).is_some_and(|s| s == "--reopen-window") {
                    if let Some((id, claim)) = args
                        .get(2)
                        .and_then(|s| s.parse().ok())
                        .zip(args.get(3).and_then(|s| s.parse().ok()))
                    {
                        if self.consume_archived_window(id, claim)? {
                            return Ok(());
                        }
                    }
                    return self.add_tab(navigation::HOME.into());
                }
                if std::env::args().nth(1).as_deref() == Some("--profile-space") {
                    if let Some(id) = std::env::args().nth(2).and_then(|s| s.parse::<i64>().ok()) {
                        self.switch_space(id)?;
                        if self.tabs.is_empty() {
                            self.add_tab(navigation::HOME.into())?;
                        }
                        return Ok(());
                    }
                }
                if self.quick_window {
                    if std::env::args().nth(1).as_deref() == Some("--open") {
                        if let Some(url) = std::env::args().nth(2) {
                            return self.open_external_link(url);
                        }
                    }
                    return self.add_tab(navigation::HOME.into());
                }
                if std::env::args().nth(1).as_deref() == Some("--compose") {
                    if !self.restore_session()? {
                        self.add_tab(navigation::HOME.into())?;
                    }
                    if let Some(uri) = std::env::args().nth(2) {
                        self.open_mail(&uri, true)?;
                    }
                    return Ok(());
                }
                let launch_url = std::env::args()
                    .skip_while(|a| a != "--open" && a != "--open-full")
                    .nth(1)
                    .filter(|url| url.starts_with("http://") || url.starts_with("https://"));
                let restored = self.smoke.is_none() && self.restore_session()?;
                self.follow_windows_appearance()?;
                let announce = self.note_after_update()?;
                if std::env::args().nth(1).as_deref() == Some("--open-links") {
                    if restored {
                        self.forget_auto_restored_window()
                            .map_err(spaces::database_error)?;
                    }
                    return self.open_external_links(std::env::args().skip(2));
                }
                if restored {
                    self.forget_auto_restored_window()
                        .map_err(spaces::database_error)?;
                    if announce && launch_url.is_none() && std::env::args().len() == 1 {
                        self.add_tab(release_notes::PAGE.into())?;
                    }
                    if let Some(url) = launch_url {
                        self.open_external_link(url)?;
                    }
                    return Ok(());
                }
                if self.smoke.is_none() {
                    if let Some(id) = std::env::args()
                        .skip_while(|a| a != "--space")
                        .nth(1)
                        .and_then(|a| a.parse().ok())
                        .filter(|id| *id != 1)
                    {
                        return self.switch_space(id);
                    }
                }
                if self.smoke.is_some() {
                    self.add_tab(navigation::DEMO_URL.into())?;
                } else if let Some(url) = launch_url {
                    self.open_external_link(url)?;
                } else if self.show_first_welcome()? {
                    self.add_tab(welcome::PAGE.into())?;
                } else {
                    self.add_tab(navigation::HOME.into())?;
                }
            }
            Event::OpenSitePopup(opener, url, request) => {
                self.open_site_popup(opener, url, request)?
            }
            Event::ResizeSitePopup(hwnd) => {
                if let Some(p) = self.site_popups.iter().find(|p| p.hwnd == hwnd) {
                    p.resize()?;
                }
            }
            Event::CloseSitePopup(hwnd) => self.site_popups.retain(|p| p.hwnd != hwnd),
            Event::CloseTab(id) if self.site_popups.iter().any(|p| p.page.id == id) => {
                self.site_popups.retain(|p| p.page.id != id)
            }
            Event::Controller(id, result) if self.site_popups.iter().any(|p| p.page.id == id) => {
                let outcome = result.and_then(|ctrl| {
                    let web = self.configure_page(id, &ctrl)?;
                    self.site_popups
                        .iter_mut()
                        .find(|p| p.page.id == id)
                        .unwrap()
                        .attach(ctrl, web)
                });
                if outcome.is_err() {
                    self.site_popups.retain(|p| p.page.id != id);
                }
                outcome?;
            }
            Event::Source(id, url) if self.site_popups.iter().any(|p| p.page.id == id) => {
                self.site_popups
                    .iter_mut()
                    .find(|p| p.page.id == id)
                    .unwrap()
                    .location(url)?;
            }
            Event::Controller(id, result) if self.popup.as_ref().is_some_and(|p| p.id == id) => {
                if let Err(e) =
                    result.and_then(|c| self.popup.as_mut().unwrap().attach(self.hwnd, c))
                {
                    self.popup.take();
                    return Err(e);
                }
            }
            Event::Controller(id, result) => {
                if result.is_err() {
                    if let Some(tab) = self.pages().find(|t| t.id == id) {
                        tab.requested.set(false);
                    }
                }
                let ctrl = result?;
                if !self.pages().any(|t| t.id == id) {
                    ctrl.Close()?;
                    return Ok(());
                }
                let web = self.configure_page(id, &ctrl)?;
                if let Some(t) = self
                    .tabs
                    .iter_mut()
                    .chain(self.side_panel.iter_mut())
                    .chain(self.peek.iter_mut().map(|p| &mut p.page))
                    .chain(self.spaces.parked.values_mut().flat_map(|d| d.pages_mut()))
                    .find(|t| t.id == id)
                {
                    t.controller = Some(ctrl);
                    t.web = Some(web);
                }
                self.layout();
                self.navigate_tab(id)?;
                portable_updates::confirm_startup();
                if let Some(ctrl) = self
                    .peek
                    .as_ref()
                    .filter(|p| p.page.id == id)
                    .and_then(|p| p.page.controller.as_ref())
                {
                    let _ = ctrl.MoveFocus(COREWEBVIEW2_MOVE_FOCUS_REASON_PROGRAMMATIC);
                }
            }
            Event::Picture(id, generation, stream) => {
                let matched = if let Some(tab) = self
                    .tabs
                    .iter_mut()
                    .chain(
                        self.spaces
                            .parked
                            .values_mut()
                            .flat_map(|d| d.tabs.iter_mut()),
                    )
                    .find(|t| t.id == id && t.generation == generation)
                {
                    tab.capturing = false;
                    if let Some(image) = stream.and_then(|s| glance::thumbnail(&s).ok()) {
                        tab.picture = Some(image);
                    }
                    true
                } else {
                    false
                };
                if matched {
                    if self.workspace.cycle.visible {
                        self.invalidate();
                    }
                    if self.glance == Some(id) {
                        self.glance_wait = None;
                        self.refresh_glance()?;
                    }
                }
            }
            Event::TwinHistory(event) => self.handle_twin_history(event)?,
            Event::SavedHistory(id, url, data) => self.save_tab_history(id, url, &data),
            Event::SavedPosition(id, data) => self.save_tab_position(id, &data),
            Event::Source(id, url) => {
                if !meet_window::allowed(&url) {
                    self.site_popups.retain(|p| p.call_opener != Some(id));
                }
                if self.floating_video.as_ref().is_some_and(|p| p.id == id)
                    && self
                        .pages()
                        .find(|t| t.id == id)
                        .is_some_and(|t| t.url != url)
                {
                    self.float_command(floating_video::Command::Close)?;
                }
                self.update_reopened(id, &url);
                let _ = self.capture_tab_history(id, &url);
                self.twin_source_changed(id, &url)?;
                if let Some(t) = self
                    .tabs
                    .iter_mut()
                    .chain(self.side_panel.iter_mut())
                    .chain(self.peek.iter_mut().map(|p| &mut p.page))
                    .chain(self.spaces.parked.values_mut().flat_map(|d| d.pages_mut()))
                    .find(|t| t.id == id)
                {
                    if !((url == "about:blank" || url.starts_with("data:text/html"))
                        && (t.url == navigation::HOME
                            || t.url == navigation::DEMO_URL
                            || library::panel(&t.url)))
                    {
                        t.url = url;
                    }
                }
                self.store_offer.layout(self);
                self.layout_dev_bar();
            }
            Event::UndoClose(id, name) => {
                self.try_close_undo(Some((id, &name)))?;
            }
            Event::VaultField(id, account, object) => {
                self.finish_vault_fill(id, account, object)?
            }
            Event::VaultFilled(id, filled) => {
                if self.current().is_some_and(|t| t.id == id) {
                    if filled {
                        self.settings_open = false;
                        self.layout();
                        self.focus_page();
                    } else {
                        self.status="Choose a sign-in page with one visible password field and a same-origin form.".into();
                    }
                    self.invalidate();
                }
            }
            Event::Welcome(id, key) => self.welcome_action(id, &key)?,
            Event::Title(id, title) => {
                if let Some(t) = self
                    .tabs
                    .iter_mut()
                    .chain(self.side_panel.iter_mut())
                    .chain(self.peek.iter_mut().map(|p| &mut p.page))
                    .chain(self.spaces.parked.values_mut().flat_map(|d| d.pages_mut()))
                    .find(|t| t.id == id)
                {
                    if self.share_tabs {
                        twin_rows::document_title(&self.library, t, &title)
                            .map_err(spaces::database_error)?;
                    }
                    t.document_title.clone_from(&title);
                    if !t.named {
                        t.title = title;
                    }
                }
                if self.glance == Some(id) {
                    self.refresh_glance()?;
                }
                self.invalidate();
            }
            Event::Loading(id, navigation) => {
                if let Some(t) = self
                    .tabs
                    .iter_mut()
                    .chain(self.side_panel.iter_mut())
                    .chain(self.peek.iter_mut().map(|p| &mut p.page))
                    .chain(self.spaces.parked.values_mut().flat_map(|d| d.pages_mut()))
                    .find(|t| t.id == id)
                {
                    t.generation += 1;
                    t.document_title.clear();
                    t.picture = None;
                    t.capturing = false;
                    t.progress.start(navigation);
                    t.icon = None;
                }
            }
            Event::Content(id, navigation) => {
                self.workspace.link_run.navigated(id);
                let motion = self.chrome_motion();
                if let Some(t) = self
                    .tabs
                    .iter_mut()
                    .chain(self.side_panel.iter_mut())
                    .chain(self.peek.iter_mut().map(|p| &mut p.page))
                    .chain(self.spaces.parked.values_mut().flat_map(|d| d.pages_mut()))
                    .find(|t| t.id == id)
                {
                    t.progress.content(navigation);
                    if motion {
                        SetTimer(Some(self.hwnd), 4, 16, None);
                    }
                }
            }
            Event::Loaded(id, navigation, success, error) => {
                if success && self.workspace.on(workspace_settings::Item::Shapes) {
                    if let Some(tab) = self.pages().find(|tab| tab.id == id) {
                        self.arm_shape_undo(tab)?;
                    }
                }
                let motion = self.chrome_motion();
                if let Some(t) = self
                    .tabs
                    .iter_mut()
                    .chain(self.side_panel.iter_mut())
                    .chain(self.peek.iter_mut().map(|p| &mut p.page))
                    .chain(self.spaces.parked.values_mut().flat_map(|d| d.pages_mut()))
                    .find(|t| t.id == id)
                {
                    if !t.progress.finish(navigation) {
                        return Ok(());
                    }
                    if motion {
                        SetTimer(Some(self.hwnd), 4, 16, None);
                    }
                    if success {
                        library::save(
                            &self.library,
                            t.history_store.get(),
                            library::HIST,
                            &t.url,
                            &t.title,
                        )
                        .map_err(|e| Error::new(E_FAIL, e.to_string()))?;
                    }
                } else {
                    return Ok(());
                }
                if success {
                    let _ = self.discover_search_site(id);
                    if self.current().is_some_and(|t| t.id == id) {
                        self.follow_find_page(true)?;
                    }
                    self.attach_close_undo(id)?;
                    self.restore_tab_position(id)?;
                    if let Some(t) = self.pages().find(|t| t.id == id) {
                        self.apply_pin_links(t)?;
                        self.restore_zoom(t)?;
                        self.apply_page_appearance(t)?;
                    }
                    let _ = self.request_icon(id);
                    self.request_picture(id);
                }
                if self.glance == Some(id) {
                    self.refresh_glance()?;
                }
                self.status = if success {
                    "Ready · Ctrl+L to enter an address".into()
                } else {
                    format!("Page could not load ({error}) · {}", self.status)
                };
                if self.smoke.is_some() && !success {
                    self.smoke_results["navigation_error"] =
                        serde_json::json!({"code":error,"status":self.status});
                }
                if self.smoke.is_some()
                    && self.smoke_step == 0
                    && success
                    && floating_video::focused_smoke()
                {
                    self.smoke_step = 73;
                    self.prepare_video_fixture()?;
                    return Ok(());
                }
                if self.smoke.is_some() && self.smoke_step == 0 && success {
                    self.smoke_step = 1;
                    let web = self
                        .tabs
                        .iter()
                        .find(|t| t.id == id)
                        .and_then(|t| t.web.as_ref())
                        .cloned();
                    if let Some(web) = web {
                        let js=wide("let ad=document.createElement('div');ad.className='ad-slot';document.body.append(ad);let a=document.createElement('a');a.href=URL.createObjectURL(new Blob(['Aeris download fixture']));a.download='fixture.txt';a.click();window.__aerisProbe={done:false,frames:0,positions:[]};let p=window.__aerisProbe;let start=performance.now();window.scrollTo(0,1200);function f(t){p.frames++;p.positions.push(scrollY);if(t-start<1600)requestAnimationFrame(f);else{p.done=true;p.css=getComputedStyle(document.documentElement).scrollBehavior;p.y=scrollY;p.title=document.title;p.document_language=document.documentElement.lang;p.browser_language=navigator.language;p.ad_hidden=getComputedStyle(ad).display==='none';p.reduced=matchMedia('(prefers-reduced-motion: reduce)').matches;}}requestAnimationFrame(f);");
                        web.ExecuteScript(PCWSTR(js.as_ptr()), None)?;
                    }
                }
            }
            Event::PickDownload(args, deferral) => self.pick_download(args, deferral)?,
            Event::Focused(id) => {
                self.hide_glance();
                if self.split.is_some_and(|pair| pair.contains(&id))
                    && self
                        .current()
                        .is_some_and(|t| self.split.unwrap().contains(&t.id))
                {
                    if let Some(index) = self.tabs.iter().position(|t| t.id == id) {
                        self.active = index;
                        self.reveal_active();
                    }
                }
            }
            Event::CloseTab(id) if self.peek.as_ref().is_some_and(|p| p.page.id == id) => {
                self.finish_peek(id, false)?
            }
            Event::CloseTab(id) if self.side_panel.as_ref().is_some_and(|p| p.id == id) => {
                self.close_panel()
            }
            Event::CloseTab(id) => {
                if self.tabs.iter().any(|t| t.id == id) {
                    self.close_tab(id)?;
                } else {
                    for deck in self.spaces.parked.values_mut() {
                        deck.close(id);
                    }
                }
            }
            Event::BindExtensionPanel(id, path) => self.bind_extension_panel(id, &path)?,
            Event::ClosePopup(id) if self.extension_panels.iter().any(|p| p.id == id) => {
                self.extension_panels.retain(|p| p.id != id);
                self.layout();
                self.invalidate();
            }
            Event::PopupLink(id, url)
                if self.active_extension_panel().is_some_and(|p| p.id == id) =>
            {
                self.add_tab(url)?
            }
            Event::ClosePopup(id) => {
                if self.popup.as_ref().is_some_and(|p| p.id == id) {
                    self.popup.take();
                }
            }
            Event::ExtensionOptions(id, path) => {
                self.open_extension_options_tab(id, path.as_deref())?
            }
            Event::PopupPath(id, path) => {
                if let Some(popup) = self.popup.as_ref().filter(|p| p.id == id) {
                    if let Some(path) = path {
                        if let Err(e) = popup.navigate(&path) {
                            self.popup.take();
                            return Err(e);
                        }
                    } else {
                        self.popup.take();
                        self.status =
                            "This extension has no available panel or action popup.".into();
                    }
                }
            }
            Event::PopupLink(id, url) => {
                if self.popup.as_ref().is_some_and(|p| p.id == id) {
                    self.popup.take();
                    self.add_tab(url)?;
                }
            }
            Event::PopupSize(id, size) => {
                if let Some(popup) = self.popup.as_ref().filter(|p| p.id == id) {
                    popup.present(size)?;
                }
            }
            Event::PackageFinished(profile, result) => {
                self.package_committing = false;
                self.store_offer.layout(self);
                emit(self.hwnd, Event::ExtensionChanged(profile, result));
            }
            Event::StoreAdd(tab, url) => self.install_store_offer(tab, &url)?,
            Event::StorePlacement(tab, id, placed) => {
                self.store_offer.placement(self, tab, &id, placed)
            }
            Event::Extensions(profile, _, _) if profile != self.spaces.store => {}
            Event::Extensions(_, result, menu) => {
                match result {
                    Ok(entries) => {
                        if self.popup.as_ref().is_some_and(|p| {
                            !entries.iter().any(|e| e.id == p.extension && e.enabled)
                        }) {
                            self.popup.take();
                        }
                        self.extension_panels.retain(|p| {
                            p.store != self.spaces.store
                                || entries.iter().any(|e| e.id == p.extension && e.enabled)
                        });
                        self.extensions = entries;
                        self.reload_extension_pins()?;
                        self.layout();
                        self.invalidate();
                        if menu {
                            self.extension_actions()?;
                        }
                    }
                    Err(e) => self.status = format!("Error loading extensions: {e}"),
                }
            }
            Event::ExtensionRemoved(profile, id, result) => {
                result?;
                self.forget_extension(profile, &id)?;
                self.forget_package(profile, &id)?;
                if profile == self.spaces.store {
                    self.refresh_extensions()?;
                }
            }
            Event::ExtensionChanged(profile, _) if profile != self.spaces.store => {}
            Event::ExtensionChanged(_, result) => match result {
                Ok(()) => self.refresh_extensions()?,
                Err(e) => self.status = format!("Error changing extension: {e}"),
            },
            Event::BackSwipe(id, token) => self.finish_back_swipe(id, &token)?,
            Event::PinnedLink(id, url) => {
                if self.current().is_some_and(|t| t.id == id && t.pinned) {
                    if self.workspace.on(workspace_settings::Item::PinNewLinks) {
                        self.open_site_link(id, url, false, false)?;
                    } else if self.workspace.on(workspace_settings::Item::PinHome) {
                        self.show_peek(id, url)?;
                    }
                }
            }
            Event::PeekLink(id, url, split) => self.peek_link(id, url, split)?,
            Event::PeekControl(id, keep) => self.finish_peek(id, keep)?,
            Event::ArriveInSpace(space, url) => {
                if self.spaces.id != space {
                    self.switch_space(space)?;
                }
                self.add_tab(url)?;
            }
            Event::SelectExternal(space, id) => {
                if self.spaces.id != space {
                    self.switch_space(space)?;
                }
                if let Some(i) = self.tabs.iter().position(|t| t.id == id) {
                    self.action(Action::Select(i))?;
                }
            }
            Event::StyleRefresh => self.sync_site_styles()?,
            Event::TileEditor(hwnd, cmd) => self.finish_tile_editor(hwnd, cmd)?,
            Event::Mail(source, uri, clicked) => {
                if clicked {
                    self.open_mail(&uri, false)?;
                } else if let Some(tab) = self.current().filter(|t| t.id == source) {
                    let site = shield::host(&tab.url).unwrap_or_else(|| "This page".into());
                    let prompt = wide(&format!("{site} wants to start an email. Open a draft?"));
                    if MessageBoxW(
                        Some(self.hwnd),
                        PCWSTR(prompt.as_ptr()),
                        w!("Compose email"),
                        MB_YESNO | MB_ICONQUESTION | MB_DEFBUTTON2,
                    ) == IDYES
                    {
                        self.open_mail(&uri, false)?;
                    }
                }
            }
            Event::TranslationIssue(id, text) => {
                if self.current().is_some_and(|tab| tab.id == id)
                    && GetForegroundWindow() == self.hwnd
                {
                    MessageBoxW(
                        Some(self.hwnd),
                        PCWSTR(wide(&text).as_ptr()),
                        w!("Page translation"),
                        MB_OK | MB_ICONINFORMATION,
                    );
                }
                self.status = format!("Error: {text}");
            }
            Event::Notice(text) => self.status = text,
            Event::PageAction(id, action) => {
                if self
                    .tabs
                    .iter()
                    .chain(self.side_panel.iter())
                    .chain(self.peek.iter().map(|p| &p.page))
                    .any(|t| t.id == id)
                {
                    self.action(action)?;
                }
            }
            Event::Action(action) => self.action(action)?,
            Event::SiteInstalled(profile, result, path, template, sites) => match result {
                Ok(id) => {
                    let folder = path
                        .file_name()
                        .and_then(|s| s.to_str())
                        .ok_or_else(|| Error::from(E_INVALIDARG))?;
                    site_access::remember_install(
                        &self.library,
                        profile,
                        &id,
                        folder,
                        &template,
                        &sites,
                    )
                    .map_err(spaces::database_error)?;
                    if profile == self.spaces.store {
                        self.refresh_extensions()?;
                    }
                }
                Err(e) => self.status = format!("Error applying extension site access: {e}"),
            },
            Event::ShieldProbe(ok) => self.smoke_results["site_blocking_toggle_pass"] = ok.into(),
            Event::FloatStatus(id, playing, muted) => {
                if let Some(p) = self.floating_video.as_ref().filter(|p| p.id == id) {
                    p.labels(playing, muted);
                }
            }
            Event::FloatFlick(id, dx, dy) => {
                if let Some(p) = self.floating_video.as_ref().filter(|p| p.id == id) {
                    p.flick(dx, dy)?;
                    if self.smoke.is_some() && self.smoke_step == 82 {
                        emit(self.hwnd, Event::PictureState("corner-message".into()));
                    }
                }
            }
            Event::FloatCandidate(c) => self.accept_float(c)?,
            Event::FloatControl(id, c) => {
                if self.floating_video.as_ref().is_some_and(|p| p.id == id) {
                    self.float_command(c)?;
                }
            }
            Event::SystemFloatStarted(id) => {
                self.system_float = Some(id);
                if GetForegroundWindow() == self.hwnd && self.current().is_some_and(|t| t.id == id)
                {
                    self.restore_system_player(id);
                }
            }
            Event::PictureState(state) => {
                if self.smoke.is_some() && matches!(self.smoke_step, 73 | 77..=82) {
                    self.test_float_state(&state)?;
                } else if state == "unavailable" {
                    self.status = "No video is available for picture-in-picture.".into();
                }
            }
            Event::MediaSound(id, active) => {
                self.update_sound(id, active);
                self.invalidate();
            }
            Event::TrackDownload(profile, op) => self.transfers.track(profile, op),
            Event::DownloadAction(id, cmd) => self.download_action(id, &cmd)?,
            Event::DownloadMotion(done) => self.download_motion(done),
            Event::NavigationMenu(menu) => self.navigation_menu(menu)?,
            Event::AppearanceProbe(ok) => {
                self.smoke_results["page_appearance_runtime_pass"] = ok.into();
            }
            Event::ReaderState(state) => {
                if self.smoke.is_some() && self.smoke_step == 67 && state == "read" {
                    self.smoke_step = 68;
                    self.action(Action::Reader)?;
                } else if self.smoke.is_some() && self.smoke_step == 68 && state == "closed" {
                    self.smoke_results["reader_toggle_pass"] = true.into();
                    self.smoke_step = 73;
                    self.prepare_video_fixture()?;
                } else if state == "none" {
                    self.status = "No article found on this page.".into();
                }
            }
            Event::PickedElement(id, payload) => self.picked_element(id, &payload)?,
            Event::LearnedSearchSite(id, generation, page, template) => {
                self.adopt_search_site(id, generation, &page, &template)?
            }
            Event::UseSuggestion => self.use_suggestion()?,
            Event::FieldChanged(typed, text) => self.field_changed(typed, text)?,
            Event::SettingsQueryChanged => {
                self.settings_search.read(&self.language);
                self.invalidate();
            }
            Event::SavedPermissions(list) => self.edit_saved_permissions(list?)?,
            Event::PermissionChoices(choices) => self.select_site_permission(choices?)?,
            Event::ClearedData(stores, index, result) => {
                result?;
                self.cleared_data(&stores, index)?;
            }
            Event::CookieProbe(ok) => {
                self.smoke_results[if self.smoke_step == 55 {
                    "isolated_space_cookie_pass"
                } else if self.smoke_step == 31 {
                    "shared_space_cookie_pass"
                } else {
                    "isolated_profile_cookie_pass"
                }] = ok.into();
                self.smoke_step += 1;
            }
            Event::ClickProbe(step, ok) => {
                if step == self.smoke_step && ok {
                    self.smoke_step += 1;
                }
            }
            Event::ManagedAccessReport(data) => {
                if self.smoke_step == 232 {
                    let report: serde_json::Value = serde_json::from_str::<String>(&data)
                        .ok()
                        .and_then(|s| serde_json::from_str(&s).ok())
                        .unwrap_or_default();
                    let worker: serde_json::Value = report["worker"]
                        .as_str()
                        .and_then(|s| serde_json::from_str(s).ok())
                        .unwrap_or_default();
                    self.smoke_results["all_requested_extension_worker"] = worker.clone();
                    self.smoke_results["all_requested_extension_page"] = report.clone();
                    if worker.is_null() {
                        self.smoke_step = 231;
                    } else {
                        let criterion = if self
                            .extensions
                            .iter()
                            .any(|e| e.name == "Site fixture (*.aeris.test)")
                        {
                            "wildcard_extension_sites_pass"
                        } else {
                            "all_requested_extension_sites_pass"
                        };
                        self.smoke_results[criterion] = (report["origin"]
                            == "https://allowed.aeris.test"
                            && worker["pass"] == true)
                            .into();
                        self.smoke_step = 233;
                    }
                }
            }
            Event::SiteProbe(ok) => {
                self.smoke_results[match self.smoke_step {
                    41 => "allowed_extension_site_pass",
                    44 => "blocked_extension_site_pass",
                    48 => "revoked_site_pass",
                    _ => "granted_site_pass",
                }] = ok.into();
                self.smoke_step += 1;
            }
            Event::WallpaperProbe(ok) => {
                self.smoke_results["wallpaper_page_pass"] = ok.into();
                self.smoke_step = 6;
            }
            Event::IdleProbe(id, generation, close, safe) => {
                self.apply_idle_probe(id, generation, close, safe)?
            }
            Event::Suspended(id, generation, ok) => self.finish_suspension(id, generation, ok)?,
            Event::Probe(json) => {
                let probe: serde_json::Value = serde_json::from_str(&json).unwrap_or_default();
                if probe["done"] == true && self.smoke_step == 1 {
                    let pass = probe["css"] == "smooth"
                        && probe["y"].as_f64().unwrap_or(0.) > 1000.
                        && probe["frames"].as_u64().unwrap_or(0) > 10;
                    self.smoke_results = serde_json::json!({"scroll":probe,"scroll_pass":pass,"backdrop_api_accepted":self.glass_available,"motion_enabled":self.motion});
                    self.smoke_step = 67;
                    self.action(Action::Reader)?;
                }
            }
        }
        self.invalidate();
        Ok(())
    }
}

unsafe extern "system" fn split_host_proc(hwnd: HWND, msg: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    match msg {
        WM_CONTEXTMENU => {
            APP.with(|cell| {
                if let Ok(mut state) = cell.try_borrow_mut() {
                    if let Some(app) = state.as_mut() {
                        let mut point = POINT {
                            x: l.0 as i16 as i32,
                            y: (l.0 >> 16) as i16 as i32,
                        };
                        if point.x == -1 && point.y == -1 {
                            let _ = GetCursorPos(&mut point);
                        }
                        if ScreenToClient(app.hwnd, &mut point).as_bool() {
                            let _ = app.divider_menu(point.x, point.y);
                        }
                    }
                }
            });
            LRESULT(0)
        }
        WM_LBUTTONDOWN => {
            SetCapture(hwnd);
            LRESULT(0)
        }
        WM_LBUTTONUP if GetCapture() == hwnd => {
            let _ = ReleaseCapture();
            LRESULT(0)
        }
        WM_MOUSEMOVE if GetCapture() == hwnd => {
            APP.with(|cell| {
                if let Ok(mut state) = cell.try_borrow_mut() {
                    if let Some(app) = state.as_mut() {
                        if app.split.is_some() {
                            let mut client = RECT::default();
                            if GetClientRect(hwnd, &mut client).is_ok() && client.right > 0 {
                                app.split_ratio =
                                    ((l.0 as i16) as f32 / client.right as f32).clamp(0.15, 0.85);
                                app.layout();
                            }
                        }
                    }
                }
            });
            LRESULT(0)
        }
        _ => DefWindowProcW(hwnd, msg, w, l),
    }
}
unsafe extern "system" fn edit_proc(hwnd: HWND, msg: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    let parent = GetParent(hwnd).unwrap_or_default();
    if msg == WM_KEYDOWN
        && (w.0 == VK_UP.0 as usize || w.0 == VK_DOWN.0 as usize)
        && APP.with(|a| {
            a.try_borrow_mut().is_ok_and(|mut b| {
                b.as_mut().is_some_and(|app| {
                    if IsWindowVisible(app.suggestions.list).as_bool() {
                        app.suggestions.step(w.0 == VK_DOWN.0 as usize);
                        true
                    } else {
                        false
                    }
                })
            })
        })
    {
        return LRESULT(0);
    }
    if msg == WM_KEYDOWN {
        if (w.0 == VK_UP.0 as usize || w.0 == VK_DOWN.0 as usize)
            && APP.with(|a| {
                a.try_borrow().is_ok_and(|app| {
                    app.as_ref()
                        .is_some_and(|app| app.switcher.is_some() && app.field_open)
                })
            })
        {
            emit(
                parent,
                Event::Action(Action::SwitchRow(if w.0 == VK_UP.0 as usize {
                    -1
                } else {
                    1
                })),
            );
            return LRESULT(0);
        }
        if w.0 == VK_RETURN.0 as usize {
            let length = GetWindowTextLengthW(hwnd).max(0) as usize;
            let mut buffer = vec![0u16; length + 1];
            let read = GetWindowTextW(hwnd, &mut buffer);
            let input = String::from_utf16_lossy(&buffer[..read as usize]);
            let alternate = APP.with(|cell| {
                cell.try_borrow().ok().and_then(|app| {
                    let app = app.as_ref()?;
                    (GetKeyState(VK_SHIFT.0 as i32) < 0
                        && app.switcher.is_none()
                        && app.site_search.active.is_none()
                        && app.name_target.is_none()
                        && !input.trim().is_empty())
                    .then_some(app.preferences.shift_engine)
                    .flatten()
                    .map(|engine| {
                        navigation::search(&input, engine, &app.preferences.shift_custom_engine)
                    })
                })
            });
            let address = alternate.unwrap_or(input);
            emit(parent, Event::Action(Action::Navigate(address)));
            return LRESULT(0);
        }
        if w.0 == VK_ESCAPE.0 as usize {
            emit(parent, Event::Action(Action::HideEdit));
            let _ = SetFocus(Some(parent));
            return LRESULT(0);
        }
    }
    if msg == WM_KILLFOCUS
        && !tile_editor::owns_control(HWND(w.0 as _))
        && !APP.with(|cell| {
            cell.try_borrow().ok().is_some_and(|b| {
                b.as_ref()
                    .is_some_and(|app| app.suggestions.list.0 as usize == w.0)
            })
        })
    {
        emit(parent, Event::Action(Action::HideEdit));
    }
    if msg == WM_IME_STARTCOMPOSITION {
        EDIT_COMPOSITION_START.with(|start| start.replace(Some(omnibox::field_text(hwnd))));
    }
    let result = EDIT_PROC.with(|p| CallWindowProcW(*p.borrow(), hwnd, msg, w, l));
    let committed = msg == WM_IME_ENDCOMPOSITION
        && EDIT_COMPOSITION_START.with(|start| {
            start
                .take()
                .is_some_and(|text| text != omnibox::field_text(hwnd))
        });
    if msg == WM_KILLFOCUS {
        EDIT_COMPOSITION_START.with(RefCell::take);
    }
    if EDIT_COMPOSITION_START.with(|state| state.borrow().is_none())
        && (committed
            || matches!(msg, WM_CHAR | WM_PASTE | WM_CUT | WM_CLEAR | WM_UNDO)
            || (msg == WM_KEYUP && w.0 == VK_DELETE.0 as usize))
    {
        emit(
            parent,
            Event::FieldChanged(
                committed || msg == WM_CHAR && w.0 >= 32,
                omnibox::field_text(hwnd),
            ),
        );
    }
    result
}
unsafe extern "system" fn window_proc(hwnd: HWND, msg: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    if msg == WM_COMMAND
        && w.0 & 0xffff == panel_line::EDIT_ID
        && w.0 >> 16 == EN_KILLFOCUS as usize
    {
        let _ = ShowWindow(HWND(l.0 as _), SW_HIDE);
        return LRESULT(0);
    }
    if msg == WM_COMMAND && w.0 == store_offer::BUTTON_ID && l.0 != 0 {
        APP.with(|cell| {
            if let Ok(app) = cell.try_borrow() {
                if let Some(tab) = app.as_ref().and_then(|a| a.current()) {
                    emit(hwnd, Event::StoreAdd(tab.id, tab.url.clone()));
                }
            }
        });
        return LRESULT(0);
    }
    if msg == WM_COPYDATA {
        return external_links::receive(l);
    }
    if msg == WM_COMMAND
        && w.0 & 0xffff == engine_suggestions::LIST_ID
        && (w.0 >> 16) & 0xffff == LBN_SELCHANGE as usize
    {
        emit(hwnd, Event::UseSuggestion);
        return LRESULT(0);
    }
    if msg == WM_COMMAND
        && (w.0 & 0xffff) == settings_search::FIELD_ID
        && (w.0 >> 16) == EN_CHANGE as usize
    {
        emit(hwnd, Event::SettingsQueryChanged);
        return LRESULT(0);
    }
    if msg == WM_NCCALCSIZE && w.0 != 0 {
        if IsZoomed(hwnd).as_bool() {
            let monitor = MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST);
            let mut info = MONITORINFO {
                cbSize: size_of::<MONITORINFO>() as u32,
                ..Default::default()
            };
            if GetMonitorInfoW(monitor, &mut info).as_bool() {
                (*(l.0 as *mut NCCALCSIZE_PARAMS)).rgrc[0] = info.rcWork;
            }
        }
        return LRESULT(0);
    }
    if msg == WM_GETMINMAXINFO {
        let p = &mut *(l.0 as *mut MINMAXINFO);
        let s = GetDpiForWindow(hwnd) as f32 / 96.;
        p.ptMinTrackSize = POINT {
            x: (if COMPACT_WINDOW.get() { 400. } else { 800. } * s) as i32,
            y: (if COMPACT_WINDOW.get() { 320. } else { 560. } * s) as i32,
        };
        return LRESULT(0);
    }
    if msg == WM_ERASEBKGND {
        return LRESULT(1);
    }
    if msg == WM_DESTROY {
        quit::unregister(hwnd);
        PostQuitMessage(0);
        return LRESULT(0);
    }
    if msg == WAKE {
        // A native menu or dialog may pump our queue while its command still borrows App.
        if APP.with(|a| a.try_borrow_mut().is_err()) {
            DEFERRED_WAKE.set(true);
            return LRESULT(0);
        }
        DEFERRED_WAKE.set(false);
        loop {
            let event = EVENTS.with(|q| q.borrow_mut().pop_front());
            let Some(event) = event else {
                break;
            };
            APP.with(|a| {
                if let Some(app) = a.borrow_mut().as_mut() {
                    if let Err(e) = app.event(event) {
                        app.status = format!("Error: {e}");
                        app.invalidate();
                    }
                    if app
                        .detached
                        .as_ref()
                        .is_some_and(|d| !app.tabs.iter().any(|t| t.id == d.id))
                    {
                        let _ = app.close_detached();
                    }
                    app.retire_closed_panels();
                    if let Some(id) = app
                        .fullscreen_tab()
                        .filter(|id| app.current().is_none_or(|t| t.id != *id))
                    {
                        let _ = app.fullscreen_page(id, false);
                    }
                    if app.find.as_ref().is_some_and(|p| {
                        app.current().is_none_or(|t| t.id != p.tab)
                            || app.settings_open
                            || app.field_open
                    }) {
                        app.find = None;
                    }
                }
            });
        }
        return LRESULT(0);
    }
    // Win32 can re-enter during SetFocus/SetWindowPos. Do not retain a second mutable borrow.
    let handled = APP.with(|cell| {
        let Ok(mut borrowed) = cell.try_borrow_mut() else {
            return None;
        };
        let app = borrowed.as_mut()?;
        if msg == WM_LBUTTONDOWN && app.tile_editor.is_some() {
            app.tile_editor = None;
        }
        if app.desktop.recording
            && (msg == WM_LBUTTONDOWN || (msg == WM_ACTIVATE && w.0 & 0xffff == 0))
        {
            app.desktop.recording = false;
            app.invalidate();
        }
        if msg == WM_CLOSE {
            app.remember_window_position();
        }
        match msg {
            WM_KEYDOWN
                if w.0 == 0x5a
                    && GetKeyState(VK_CONTROL.0 as i32) < 0
                    && GetKeyState(VK_SHIFT.0 as i32) >= 0
                    && GetKeyState(VK_MENU.0 as i32) >= 0 =>
            {
                app.try_close_undo(None)
                    .unwrap_or(false)
                    .then_some(LRESULT(0))
            }
            WM_KEYDOWN
                if w.0 == VK_ESCAPE.0 as usize
                    && app.peek.as_ref().is_some_and(|p| p.page.id != 0) =>
            {
                if let Some(id) = app.peek.as_ref().map(|p| p.page.id) {
                    let _ = app.finish_peek(id, false);
                }
                Some(LRESULT(0))
            }
            WM_HOTKEY if w.0 == app.desktop.hotkey_id() as usize => {
                if let Err(e) = app.show_launcher() {
                    app.status = e.to_string();
                }
                Some(LRESULT(0))
            }
            WM_SETTINGCHANGE => {
                let _ = app.follow_windows_appearance();
                None
            }
            WM_SIZE => {
                if w.0 != SIZE_MINIMIZED as usize {
                    app.resize();
                }
                Some(LRESULT(0))
            }
            WM_DPICHANGED => {
                if let Some(rect) = (l.0 as *const RECT).as_ref() {
                    app.apply_dpi((w.0 & 0xffff) as u32, rect);
                }
                Some(LRESULT(0))
            }
            WM_PAINT => {
                let mut ps = PAINTSTRUCT::default();
                BeginPaint(hwnd, &mut ps);
                if let Err(e) = app.paint() {
                    app.status = format!("GPU rendering error: {e}");
                }
                let _ = EndPaint(hwnd, &ps);
                Some(LRESULT(0))
            }
            WM_SETCURSOR if w.0 == hwnd.0 as usize && l.0 as u16 == HTCLIENT as u16 => {
                let mut p = POINT::default();
                if GetCursorPos(&mut p).is_ok() && ScreenToClient(hwnd, &mut p).as_bool() {
                    let x = p.x as f32 / app.scale;
                    let hit = app.hit(x, p.y as f32 / app.scale);
                    let cursor =
                        if app.on_side_edge(x) || app.on_panel_divider(x, p.y as f32 / app.scale) {
                            IDC_SIZEWE
                        } else if hit < 0 {
                            return None;
                        } else if app.control_state(hit).disabled {
                            IDC_NO
                        } else {
                            IDC_HAND
                        };
                    let _ = SetCursor(LoadCursorW(None, cursor).ok());
                    Some(LRESULT(1))
                } else {
                    None
                }
            }
            WM_LBUTTONDOWN
                if app.on_panel_divider(
                    l.0 as i16 as f32 / app.scale,
                    (l.0 >> 16) as i16 as f32 / app.scale,
                ) =>
            {
                app.dragging_panel = true;
                SetCapture(hwnd);
                Some(LRESULT(0))
            }
            WM_MOUSEMOVE if app.dragging_panel => {
                let x = l.0 as i16 as f32 / app.scale;
                app.preferences.panel_width = (if app.right_column() {
                    x - app.left() + 3.
                } else {
                    app.content_right() - app.card_gap() - x + 3.
                })
                .clamp(300., 640.);
                app.layout();
                app.invalidate();
                Some(LRESULT(0))
            }
            WM_LBUTTONUP if app.dragging_panel => {
                app.dragging_panel = false;
                let _ = ReleaseCapture();
                Some(LRESULT(0))
            }
            WM_CAPTURECHANGED if app.dragging_panel => {
                app.dragging_panel = false;
                Some(LRESULT(0))
            }
            WM_LBUTTONDOWN if app.on_side_edge(l.0 as i16 as f32 / app.scale) => {
                app.hide_glance();
                app.dragging_side = true;
                SetCapture(hwnd);
                Some(LRESULT(0))
            }
            WM_MOUSEMOVE if app.dragging_side => {
                app.preferences.side_width = app
                    .distance_from_column_edge(l.0 as i16 as f32 / app.scale)
                    .clamp(176., 440.);
                app.reveal_active();
                app.layout();
                app.invalidate();
                Some(LRESULT(0))
            }
            WM_LBUTTONUP if app.dragging_side => {
                app.dragging_side = false;
                let _ = ReleaseCapture();
                Some(LRESULT(0))
            }
            WM_CAPTURECHANGED if app.dragging_side => {
                app.dragging_side = false;
                Some(LRESULT(0))
            }
            WM_LBUTTONDBLCLK
                if app.on_panel_divider(
                    l.0 as i16 as f32 / app.scale,
                    (l.0 >> 16) as i16 as f32 / app.scale,
                ) =>
            {
                app.preferences.panel_width = 380.;
                app.layout();
                app.invalidate();
                Some(LRESULT(0))
            }
            WM_LBUTTONDBLCLK if app.workspace.on(workspace_settings::Item::RenameTab) => {
                let hit = app.hit(
                    l.0 as i16 as f32 / app.scale,
                    (l.0 >> 16) as i16 as f32 / app.scale,
                );
                if hit == 1000 + app.active as i32 {
                    if let Some((id, name)) = app.current().map(|t| (t.id, t.title.clone())) {
                        let _ = app.ask_name(NameTarget::RenameTab(id), &name);
                    }
                    Some(LRESULT(0))
                } else {
                    None
                }
            }
            WM_KEYUP if w.0 == VK_CONTROL.0 as usize && !app.workspace.cycle.ids.is_empty() => {
                let _ = app.finish_cycle(true);
                Some(LRESULT(0))
            }
            WM_LBUTTONDOWN if app.workspace.cycle.visible => {
                app.pressed = -2;
                let _ = app.click_cycle(
                    l.0 as i16 as f32 / app.scale,
                    (l.0 >> 16) as i16 as f32 / app.scale,
                );
                Some(LRESULT(0))
            }
            WM_LBUTTONDOWN => {
                app.clear_close_undo();
                let hit = app.hit(
                    l.0 as i16 as f32 / app.scale,
                    (l.0 >> 16) as i16 as f32 / app.scale,
                );
                app.settings_focus = -1;
                if hit >= 0 && !app.control_state(hit).disabled {
                    app.pressed = hit;
                    if navigation_menu::Direction::from_button(hit).is_some()
                        && app.visual.on(visual_settings::Item::HoldHistory)
                    {
                        SetTimer(Some(hwnd), navigation_menu::HOLD_TIMER, 450, None);
                    }
                    app.hover = hit;
                    SetCapture(hwnd);
                }
                app.invalidate();
                Some(LRESULT(0))
            }
            WM_CAPTURECHANGED => {
                let _ = KillTimer(Some(hwnd), navigation_menu::HOLD_TIMER);
                app.pressed = -1;
                app.invalidate();
                None
            }
            WM_KEYDOWN
                if GetKeyState(VK_CONTROL.0 as i32) >= 0
                    && GetKeyState(VK_MENU.0 as i32) >= 0
                    && app.settings_open =>
            {
                match app.settings_key(w.0 as u32, GetKeyState(VK_SHIFT.0 as i32) < 0) {
                    Ok(true) => Some(LRESULT(0)),
                    Err(e) => {
                        app.status = e.to_string();
                        app.invalidate();
                        Some(LRESULT(0))
                    }
                    _ => None,
                }
            }
            WM_MOUSELEAVE => {
                app.workspace.folder_card = None;
                let _ = KillTimer(Some(hwnd), 72);
                app.hover = -1;
                let _ = KillTimer(Some(hwnd), 3);
                if app.glance.is_some() {
                    SetTimer(Some(hwnd), 3, 120, None);
                }
                app.invalidate();
                Some(LRESULT(0))
            }
            WM_MOUSEMOVE => {
                let _ = TrackMouseEvent(&mut TRACKMOUSEEVENT {
                    cbSize: size_of::<TRACKMOUSEEVENT>() as u32,
                    dwFlags: TME_LEAVE,
                    hwndTrack: hwnd,
                    ..Default::default()
                });
                let x = (l.0 as i16) as f32 / app.scale;
                let y = ((l.0 >> 16) as i16) as f32 / app.scale;
                if app.workspace.cycle.visible {
                    app.hover_cycle(x, y);
                    return Some(LRESULT(0));
                }
                let hover = app.hit(x, y);
                if app.hover != hover {
                    let _ = KillTimer(Some(hwnd), 72);
                    if !(18000..18032).contains(&hover) {
                        app.workspace.folder_card = None;
                    }
                    if app.workspace.on(workspace_settings::Item::FolderPeek)
                        && hover >= 20000
                        && app.folder_label((hover - 20000) as usize).1
                    {
                        SetTimer(Some(hwnd), 72, 500, None);
                    }
                    let delay = if app.glance.is_some() { 80 } else { 600 };
                    let _ = KillTimer(Some(hwnd), 3);
                    if !app.preferences.hide_pin_previews
                        && !app.preferences.horizontal
                        && !app.settings_open
                        && !app.field_open
                        && (1000..2000).contains(&hover)
                        && app
                            .tabs
                            .get((hover - 1000) as usize)
                            .is_some_and(|t| t.pinned)
                    {
                        SetTimer(Some(hwnd), 3, delay, None);
                    } else if app.glance.is_some() {
                        SetTimer(Some(hwnd), 3, 120, None);
                    }
                    app.hover = hover;
                    app.invalidate();
                }
                Some(LRESULT(0))
            }
            WM_LBUTTONUP => {
                let x = (l.0 as i16) as f32 / app.scale;
                let y = ((l.0 >> 16) as i16) as f32 / app.scale;
                let hit = app.hit(x, y);
                let _ = KillTimer(Some(hwnd), navigation_menu::HOLD_TIMER);
                let pressed = std::mem::replace(&mut app.pressed, -1);
                if GetCapture() == hwnd {
                    let _ = ReleaseCapture();
                }
                app.invalidate();
                if pressed != hit
                    && (7000..7012).contains(&pressed)
                    && (7000..7012).contains(&hit)
                    && app.home_grid_open()
                {
                    if let Err(e) =
                        app.move_home_tile((pressed - 7000) as usize, (hit - 7000) as usize)
                    {
                        app.status = e.to_string()
                    }
                    return Some(LRESULT(0));
                }
                if (7100..7112).contains(&pressed) && hit == pressed - 100 {
                    if let Err(e) = app.remove_home_tile((pressed - 7100) as usize) {
                        app.status = e.to_string()
                    }
                    return Some(LRESULT(0));
                }
                if pressed != hit || app.control_state(hit).disabled {
                    return Some(LRESULT(0));
                }
                if let Err(e) = app.click(x, y) {
                    app.status = format!("Error: {e}");
                }
                Some(LRESULT(0))
            }
            WM_ACTIVATE
                if w.0 & 0xffff != 0
                    && app.floating_video.as_ref().is_some_and(|p| {
                        p.automatic && app.current().is_some_and(|t| t.id == p.id)
                    }) =>
            {
                let _ = app.float_command(floating_video::Command::Close);
                None
            }
            WM_ACTIVATE if w.0 & 0xffff != 0 && app.system_float.is_some() => {
                if let Some(id) = app.current().map(|t| t.id) {
                    app.restore_system_player(id);
                }
                None
            }
            WM_ACTIVATE if w.0 & 0xffff == 0 => {
                if app.browser_options.get().auto_float_away
                    && app.leaving_visible_monitor(HWND(l.0 as *mut _))
                {
                    app.float_playing_video();
                }
                let _ = app.sample_reading(true);
                app.hide_glance();
                Some(LRESULT(0))
            }
            WM_ACTIVATE => {
                if w.0 & 0xffff != 0 {
                    app.update_state.refresh(&app.library);
                }
                app.reading = None;
                None
            }
            WM_MOUSEWHEEL => {
                app.hide_glance();
                let delta = ((w.0 >> 16) as i16) as i32;
                let mut point = POINT {
                    x: (l.0 as i16) as i32,
                    y: ((l.0 >> 16) as i16) as i32,
                };
                let _ = ScreenToClient(hwnd, &mut point);
                if app.scroll_space_buttons(
                    point.x as f32 / app.scale,
                    point.y as f32 / app.scale,
                    delta,
                ) {
                    app.invalidate();
                    return Some(LRESULT(0));
                }
                if app.settings_open
                    && !app.settings_search.query.is_empty()
                    && point.x as f32 / app.scale > app.left()
                {
                    app.settings_search.travel(if delta < 0 { 1 } else { -1 });
                    app.invalidate();
                    return Some(LRESULT(0));
                }
                if app.settings_open && point.x as f32 / app.scale > app.left() {
                    let slice = app.settings_slice();
                    let end = app.visible_settings().len().saturating_sub(slice.len());
                    app.settings_offset = slice
                        .start
                        .saturating_add_signed(if delta < 0 { 1 } else { -1 })
                        .min(end);
                    app.invalidate();
                    return Some(LRESULT(0));
                }
                if (!app.preferences.horizontal
                    && app.distance_from_column_edge(point.x as f32 / app.scale) < app.side_width())
                    || (app.preferences.horizontal && point.y as f32 / app.scale < 46.)
                {
                    if delta < 0 {
                        app.tab_offset = (app.tab_offset + 1)
                            .min(app.column_rows().len().saturating_sub(app.capacity()));
                    } else {
                        app.tab_offset = app.tab_offset.saturating_sub(1);
                    }
                    app.invalidate();
                }
                Some(LRESULT(0))
            }
            WM_NCHITTEST => {
                if app.presentation.is_some() {
                    return Some(LRESULT(HTCLIENT as isize));
                }
                let mut p = POINT {
                    x: (l.0 as i16) as i32,
                    y: ((l.0 >> 16) as i16) as i32,
                };
                let _ = ScreenToClient(hwnd, &mut p);
                let x = p.x as f32 / app.scale;
                let y = p.y as f32 / app.scale;
                let hit = if !IsZoomed(hwnd).as_bool() && y < 6. {
                    if x < 8. {
                        HTTOPLEFT
                    } else if x > app.width - 8. {
                        HTTOPRIGHT
                    } else {
                        HTTOP
                    }
                } else if !IsZoomed(hwnd).as_bool() && y > app.height - 6. {
                    if x < 8. {
                        HTBOTTOMLEFT
                    } else if x > app.width - 8. {
                        HTBOTTOMRIGHT
                    } else {
                        HTBOTTOM
                    }
                } else if !IsZoomed(hwnd).as_bool() && x < 6. {
                    HTLEFT
                } else if !IsZoomed(hwnd).as_bool() && x > app.width - 6. {
                    HTRIGHT
                } else if y < 42. && app.hit(x, y) == -1 {
                    HTCAPTION
                } else {
                    HTCLIENT
                };
                Some(LRESULT(hit as isize))
            }
            WM_CTLCOLOREDIT => {
                let dc = HDC(w.0 as _);
                SetTextColor(
                    dc,
                    COLORREF(if app.preferences.dark {
                        0xededed
                    } else {
                        0x171717
                    }),
                );
                SetBkColor(
                    dc,
                    COLORREF(if app.preferences.dark {
                        0x2d2d2d
                    } else {
                        0xffffff
                    }),
                );
                Some(LRESULT(app.edit_brush.0 as isize))
            }
            WM_POWERBROADCAST => {
                app.refresh_power();
                None
            }
            WM_TIMER if w.0 == test_session::TIMER => {
                app.poll_session();
                Some(LRESULT(0))
            }
            WM_TIMER if w.0 == password_vault::TIMER => {
                if let Err(e) = app.finish_vault_auth() {
                    app.status = e.message().to_string();
                }
                Some(LRESULT(0))
            }
            WM_TIMER => {
                if w.0 == icloud_bookmarks::TIMER {
                    if let Err(e) = app.finish_icloud_import() {
                        app.status = e.message().to_string();
                        app.invalidate();
                    }
                    return Some(LRESULT(0));
                }
                if w.0 == store_offer::TIMER {
                    let _ = app.store_offer.tick(app);
                    return Some(LRESULT(0));
                }
                if w.0 == 81 {
                    app.clear_fullscreen_reminder();
                    return Some(LRESULT(0));
                }
                if w.0 == navigation_menu::HOLD_TIMER {
                    if let Err(e) = app.fire_history_hold() {
                        app.status = e.to_string();
                    }
                    return Some(LRESULT(0));
                }
                if w.0 == split_controls::TIMER {
                    app.split_capsule.tick(app);
                    return Some(LRESULT(0));
                }
                if w.0 == 73 {
                    if let Err(error) = app.tick_cycle() {
                        app.status = error.to_string();
                    }
                    return Some(LRESULT(0));
                }
                if w.0 == 72 {
                    let _ = KillTimer(Some(hwnd), 72);
                    let mut p = POINT::default();
                    let _ = GetCursorPos(&mut p);
                    let _ = ScreenToClient(hwnd, &mut p);
                    let y = p.y as f32 / app.scale;
                    let hit = app.hit(p.x as f32 / app.scale, y);
                    if hit == app.hover && hit >= 20000 {
                        app.workspace.folder_card = Some(((hit - 20000) as usize, y + 9.));
                        app.invalidate();
                    }
                    return Some(LRESULT(0));
                }
                if w.0 == engine_suggestions::TIMER {
                    app.tick_suggestions();
                    return Some(LRESULT(0));
                }
                if w.0 == media_chrome::FLIGHT_TIMER {
                    app.tick_download_motion();
                    return Some(LRESULT(0));
                }
                if app.handle_visual_timer(w.0) {
                    return Some(LRESULT(0));
                }
                if w.0 == 6 {
                    if let Err(e) = app.poll_package() {
                        app.status = format!("Error installing extension: {e}");
                        app.invalidate();
                    }
                } else if w.0 == 5 {
                    app.refresh_launcher();
                    app.download_shelf.tick();
                    if let Err(e) = app.update_downloads() {
                        app.status = e.to_string();
                    }
                    app.tick_bookmark_sync();
                    if app.private_folder.is_none() && app.update_state.poll() {
                        if let Some(reason) = app.update_state.issue() {
                            app.status = reason.to_owned();
                        }
                        app.invalidate();
                    }
                    if let Err(e) = app.poll_subscription() {
                        app.status = e.to_string();
                    }
                    if let Err(e) = app.sync_window() {
                        app.status = e.to_string();
                    }
                } else if w.0 == 4 {
                    if !app.tabs.iter().any(|t| t.progress.animating()) {
                        let _ = KillTimer(Some(hwnd), 4);
                    }
                    app.invalidate();
                } else if w.0 == 3 {
                    let _ = KillTimer(Some(hwnd), 3);
                    let mut pt = POINT::default();
                    let _ = GetCursorPos(&mut pt);
                    let _ = ScreenToClient(hwnd, &mut pt);
                    let h = app.hit(pt.x as f32 / app.scale, pt.y as f32 / app.scale);
                    let previous = app.glance;
                    app.glance = (1000..2000)
                        .contains(&h)
                        .then(|| app.tabs.get((h - 1000) as usize))
                        .flatten()
                        .filter(|t| {
                            t.pinned
                                && !app.preferences.hide_pin_previews
                                && app.current().is_none_or(|a| a.id != t.id)
                                && GetForegroundWindow() == hwnd
                                && [VK_LBUTTON, VK_RBUTTON, VK_MBUTTON]
                                    .iter()
                                    .all(|k| GetKeyState(k.0 as i32) >= 0)
                        })
                        .map(|t| t.id);
                    if app.glance != previous {
                        app.glance_wait = None;
                        if let Some(id) = app.glance {
                            app.request_picture(id);
                            if app
                                .tabs
                                .iter()
                                .any(|t| t.id == id && t.capturing && t.picture.is_none())
                            {
                                app.glance_wait = Some(Instant::now());
                            }
                        }
                        let _ = app.refresh_glance();
                        app.invalidate();
                    } else if app.glance_wait.is_some() {
                        let _ = app.refresh_glance();
                    }
                    if app.glance.is_some() {
                        SetTimer(Some(hwnd), 3, 120, None);
                    }
                } else if w.0 == 2 {
                    if app.glide.is_none_or(visual_effects::LensMotion::settled) {
                        app.glide = None;
                        let _ = KillTimer(Some(hwnd), 2);
                    }
                    app.invalidate();
                } else {
                    app.smoke_tick();
                }
                Some(LRESULT(0))
            }
            WM_LBUTTONDBLCLK => {
                let x = (l.0 as i16) as f32 / app.scale;
                let y = ((l.0 >> 16) as i16) as f32 / app.scale;
                if (1000..2000).contains(&app.hit(x, y)) {
                    emit(hwnd, Event::Action(Action::Address));
                }
                Some(LRESULT(0))
            }
            WM_RBUTTONUP => {
                let x = (l.0 as i16) as f32 / app.scale;
                let y = ((l.0 >> 16) as i16) as f32 / app.scale;
                let hit = app.hit(x, y);
                if (extensions::FIRST_PIN..=extensions::LAST_PIN).contains(&hit) {
                    if let Err(e) =
                        app.manage_extension((hit - extensions::FIRST_PIN) as usize, x, y)
                    {
                        app.status = e.to_string();
                    }
                    return Some(LRESULT(0));
                }
                if let Some(direction) = navigation_menu::Direction::from_button(hit) {
                    if let Err(e) = app.request_navigation_menu(direction, x, y) {
                        app.status = e.to_string();
                    }
                    return Some(LRESULT(0));
                }
                if (7000..7012).contains(&hit) && app.show_home_tiles {
                    if let Err(e) = app.tile_menu((hit - 7000) as usize, x, y) {
                        app.status = format!("Error: {e}");
                    }
                }
                if (5000..6000).contains(&hit) {
                    let _ = app.group_menu((hit - 5000) as usize, x, y);
                }
                if (1000..3000).contains(&hit) {
                    let index = if hit >= 2000 { hit - 2000 } else { hit - 1000 } as usize;
                    if let Err(error) = app.tab_actions(index, x, y) {
                        app.status = error.to_string();
                        app.invalidate();
                    }
                }
                Some(LRESULT(0))
            }
            _ => None,
        }
    });
    if DEFERRED_WAKE.get() && APP.with(|a| a.try_borrow().is_ok()) {
        DEFERRED_WAKE.set(false);
        let _ = PostMessageW(Some(hwnd), WAKE, WPARAM(0), LPARAM(0));
    }
    handled.unwrap_or_else(|| DefWindowProcW(hwnd, msg, w, l))
}

unsafe fn run() -> Result<i32> {
    if portable_updates::startup().map_err(|e| Error::new(E_FAIL, e.to_string()))? {
        return Ok(0);
    }
    CoInitializeEx(None, COINIT_APARTMENTTHREADED).ok()?;
    let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
    let args: Vec<String> = std::env::args().collect();
    if args.get(1).is_some_and(|arg| arg == "--open-links")
        && (args.len() < 3
            || args[2..]
                .iter()
                .any(|url| shield::host(url).is_none() || url.chars().any(char::is_control)))
    {
        return Err(Error::new(
            E_INVALIDARG,
            "A link batch requires HTTP or HTTPS addresses.",
        ));
    }
    if matches!(
        args.get(1).map(String::as_str),
        Some("--open" | "--open-full" | "--compose")
    ) && args.len() != 3
    {
        return Err(Error::new(E_INVALIDARG, "Expected exactly one link."));
    }
    let session_config = test_session::Config::parse(&args)?;
    if let Some(config) = &session_config {
        if !config.permitted()? {
            return Err(Error::new(
                E_ACCESSDENIED,
                "Enable the corresponding local test session in Settings > About first.",
            ));
        }
    }
    let startup = external_links::startup(&args)?;
    if matches!(startup, external_links::Startup::Handled) {
        return Ok(0);
    }
    let compact_external = matches!(startup, external_links::Startup::Compact);
    let quick = compact_external || args.get(1).is_some_and(|a| a == "--quick-window");
    COMPACT_WINDOW.set(quick);
    let smoke = args
        .windows(2)
        .find(|p| p[0] == "--smoke-test")
        .map(|p| PathBuf::from(&p[1]));
    let private =
        if session_config.is_some() || smoke.is_none() && args.iter().any(|s| s == "--private") {
            Some(private_window::Directory::create()?)
        } else {
            None
        };
    let folder = if let Some(dir) = &private {
        dir.path().join("WebView2")
    } else if smoke.is_some() {
        std::env::temp_dir().join(format!("Aeris-Smoke-{}", std::process::id()))
    } else {
        PathBuf::from(
            std::env::var_os("LOCALAPPDATA")
                .unwrap_or_else(|| std::env::temp_dir().into_os_string()),
        )
        .join("AerisPrototype")
        .join("WebView2")
    };
    std::fs::create_dir_all(&folder).map_err(|_| Error::from(E_FAIL))?;
    let instance = HINSTANCE(GetModuleHandleW(None)?.0);
    let class = WNDCLASSW {
        style: CS_DBLCLKS,
        hInstance: instance,
        lpfnWndProc: Some(window_proc),
        lpszClassName: w!("AerisPrototypeWindow"),
        hCursor: LoadCursorW(None, IDC_ARROW)?,
        ..Default::default()
    };
    if RegisterClassW(&class) == 0 {
        return Err(Error::from_thread());
    }
    let hwnd = CreateWindowExW(
        WS_EX_NOREDIRECTIONBITMAP,
        w!("AerisPrototypeWindow"),
        if private.is_some() {
            w!("Silune — Private window")
        } else {
            w!("Silune")
        },
        WS_POPUP | WS_THICKFRAME | WS_SYSMENU | WS_MINIMIZEBOX | WS_MAXIMIZEBOX | WS_CLIPCHILDREN,
        100,
        80,
        if quick {
            (680 * GetDpiForSystem() as i32 + 48) / 96
        } else {
            1200
        },
        if quick {
            (480 * GetDpiForSystem() as i32 + 48) / 96
        } else {
            820
        },
        None,
        None,
        Some(instance),
        None,
    )?;
    let (slot, _window_lock) = windows_sync::claim_slot(&folder)?;
    let mut app = App::new(
        hwnd,
        smoke.clone(),
        private.as_ref().map(|dir| dir.path().to_owned()),
    )?;
    if let Some(config) = session_config {
        let Some(session) = test_session::Session::start(config, hwnd)? else {
            return Ok(0);
        };
        app.test_session = Some(session);
    }
    if smoke.is_none() && app.test_session.is_none() {
        quit::register(hwnd)?;
    }
    app.quick_window = quick;
    app.window_slot = slot;
    app.start_window_history().map_err(spaces::database_error)?;
    let motion = app.motion && !app.stored_scroll_disabled()?;
    let (passkeys, _passkey_lifetime) = browser::runtime_passkeys(
        &folder,
        if private.is_some() {
            browser_settings::private_passkey_preference()
        } else {
            app.browser_options.get().passkeys
        },
    )?;
    app.runtime_passkeys = passkeys;
    APP.with(|a| *a.borrow_mut() = Some(app));
    SetWindowPos(
        hwnd,
        None,
        0,
        0,
        0,
        0,
        SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE | SWP_FRAMECHANGED,
    )?;
    let _ = ShowWindow(hwnd, SW_SHOW);
    if let Err(e) = browser::environment(hwnd, &folder.to_string_lossy(), motion, passkeys) {
        emit(
            hwnd,
            Event::Notice(format!(
                "WebView2 is unavailable ({e}). Install the Microsoft Edge WebView2 Evergreen Runtime."
            )),
        );
    }
    if smoke.is_none() {
        SetTimer(Some(hwnd), 5, 800, None);
    }
    if smoke.is_some() {
        SetTimer(Some(hwnd), 1, 300, None);
    }
    let mut msg = MSG::default();
    let code = loop {
        let state = GetMessageW(&mut msg, None, 0, 0);
        if state.0 <= 0 {
            break if state.0 < 0 { 1 } else { msg.wParam.0 as i32 };
        }
        if matches!(
            msg.message,
            WM_KEYDOWN
                | WM_SYSKEYDOWN
                | WM_LBUTTONDOWN
                | WM_RBUTTONDOWN
                | WM_MBUTTONDOWN
                | WM_XBUTTONDOWN
                | WM_MOUSEWHEEL
                | WM_MOUSEHWHEEL
        ) {
            APP.with(|slot| {
                if let Ok(mut app) = slot.try_borrow_mut() {
                    if let Some(app) = app.as_mut() {
                        app.hide_glance();
                    }
                }
            });
        }
        if style_editor::route(&msg) {
            continue;
        }
        if (msg.message == WM_KEYDOWN
            || msg.message == WM_KEYUP
            || msg.message == WM_SYSKEYDOWN
            || msg.message == WM_SYSKEYUP)
            && matches!(msg.wParam.0, 0x11 | 0x12 | 0xa2..=0xa5)
        {
            let _ = InvalidateRect(Some(hwnd), None, false);
        }
        if msg.message == WM_KEYDOWN || msg.message == WM_SYSKEYDOWN {
            if APP.with(|c| {
                c.try_borrow().ok().is_some_and(|a| {
                    a.as_ref()
                        .and_then(|app| app.tile_editor.as_ref())
                        .is_some_and(|e| e.key(&msg))
                })
            }) {
                continue;
            }
            let recording = APP.with(|cell| {
                let Ok(mut state) = cell.try_borrow_mut() else {
                    return false;
                };
                let Some(app) = state.as_mut() else {
                    return false;
                };
                if !app.desktop.recording || !app.settings_open || msg.hwnd != app.hwnd {
                    return false;
                }
                if let Err(e) =
                    app.record_launcher_key(msg.wParam.0 as u32, launcher_keys::modifiers())
                {
                    app.status = e.to_string();
                    app.desktop.recording = false;
                    app.invalidate();
                }
                true
            });
            if recording {
                continue;
            }
            if msg.wParam.0 == VK_ESCAPE.0 as usize
                && APP.with(|cell| {
                    cell.try_borrow()
                        .ok()
                        .is_some_and(|b| b.as_ref().is_some_and(|app| app.escape_target()))
                })
            {
                if msg.lParam.0 & (1 << 30) == 0 {
                    emit(hwnd, Event::EscapeFullscreen);
                }
                continue;
            }
            let site_key = APP.with(|cell| {
                cell.try_borrow_mut().ok().is_some_and(|mut b| {
                    b.as_mut().is_some_and(|app| {
                        msg.hwnd == app.edit
                            && app.search_site_key(msg.wParam.0 as u32).unwrap_or(false)
                    })
                })
            });
            if site_key {
                continue;
            }
            let home_key = APP.with(|a| {
                a.try_borrow_mut().ok().is_some_and(|mut b| {
                    b.as_mut().is_some_and(|app| {
                        msg.hwnd == app.edit
                            && app.home_tile_key(msg.wParam.0 as u32).unwrap_or(false)
                    })
                })
            });
            if home_key {
                continue;
            }
            let grid_used = APP.with(|cell| {
                cell.try_borrow_mut()
                    .ok()
                    .and_then(|mut app| {
                        app.as_mut()
                            .map(|app| app.grid_key(msg.wParam.0 as u32).unwrap_or(false))
                    })
                    .unwrap_or(false)
            });
            if grid_used {
                continue;
            }
            let consumed = APP.with(|a| {
                a.try_borrow().ok().is_some_and(|app| {
                    app.as_ref()
                        .and_then(|app| app.find.as_ref())
                        .is_some_and(|p| p.key(&msg))
                })
            });
            if consumed {
                continue;
            }
            let panel_key = APP.with(|a| {
                a.try_borrow_mut().ok().is_some_and(|mut v| {
                    v.as_mut().is_some_and(|app| {
                        msg.hwnd == app.panel_edit
                            && app.panel_edit_key(msg.wParam.0 as u32).unwrap_or(false)
                    })
                })
            });
            if panel_key {
                continue;
            }
            let editing_settings = APP.with(|a| {
                a.try_borrow_mut().ok().is_some_and(|mut value| {
                    let Some(app) = value.as_mut() else {
                        return false;
                    };
                    if !app.settings_open
                        || msg.hwnd != app.settings_search.edit
                        || GetKeyState(VK_CONTROL.0 as i32) < 0
                        || GetKeyState(VK_MENU.0 as i32) < 0
                    {
                        return false;
                    }
                    app.settings_search.read(&app.language);
                    app.search_key(msg.wParam.0 as u32).unwrap_or_else(|e| {
                        app.status = e.to_string();
                        true
                    })
                })
            });
            if editing_settings {
                continue;
            }
            if let Some(action) = browser::shortcut(msg.wParam.0 as u32) {
                emit(hwnd, Event::Action(action));
                continue;
            }
        }
        let _ = TranslateMessage(&msg);
        DispatchMessageW(&msg);
    };
    let _ = KillTimer(Some(hwnd), 1);
    APP.with(|a| {
        if let Some(app) = a.borrow_mut().take() {
            app.save_session()?;
            app.archive_window()?;
        }
        Ok::<(), rusqlite::Error>(())
    })
    .map_err(|e| Error::new(E_FAIL, e.to_string()))?;
    if IsWindow(Some(hwnd)).as_bool() {
        let _ = DestroyWindow(hwnd);
    }
    EVENTS.with(|q| q.borrow_mut().clear());
    CoUninitialize();
    Ok(code)
}
fn smoke_file() -> PathBuf {
    std::env::temp_dir()
        .join(format!("Aeris-Smoke-{}", std::process::id()))
        .join("download-test.txt")
}
fn main() {
    unsafe {
        match run() {
            Ok(code) => std::process::exit(code),
            Err(e) => {
                if matches!(
                    std::env::args().nth(1).as_deref(),
                    Some("--bench" | "--mcp" | "--smoke-test")
                ) {
                    eprintln!("Silune could not start: {e}");
                    std::process::exit(1);
                }
                let msg = wide(&format!("Silune could not start.\n{e}"));
                MessageBoxW(
                    None,
                    PCWSTR(msg.as_ptr()),
                    w!("Silune"),
                    MB_OK | MB_ICONERROR,
                );
                std::process::exit(1);
            }
        }
    }
}
