#![cfg_attr(not(test), windows_subsystem = "windows")]
mod arc_import;
mod arc_setup;
mod bookmark_menu;
mod bookmarks_html;
mod browser;
mod browser_settings;
mod choice_mark;
mod chrome_lines;
mod components;
mod contact_fill;
mod crx;
mod desktop_settings;
mod dev_reload;
mod download_encoding;
mod download_original;
mod download_panel;
mod download_panel_smoke;
mod download_shelf;
mod downloads;
mod drag_card;
mod drop_preview;
mod floating_video;
mod folder_peek;
mod footer_menu;
mod internal_tab_prompt;
mod internal_tabs;
mod link_placement;
mod local_document;
mod media_chrome;
mod media_encoder;
mod meet_window;
mod menu_appearance;
mod native_bubbles;
mod native_buttons;
mod native_dialog;
mod navigation_menu;
mod option_preview;
mod package_updates;
mod pin_rows;
mod pin_sharing;
mod portable_updates;
mod sidebar_playback;
mod sidebar_resize;
mod spoiler;
mod tab_cycle;
mod tab_drag;
mod tab_drop;
mod tab_menu;
mod tab_motion;
mod tab_strip;
mod tab_window;
mod undo_tab;
mod update_button;
mod video_decoder;
mod video_player;
mod webmail;
mod welcome;
thread_local! {static COMPACT_WINDOW: Cell<bool> = const { Cell::new(false) };}
mod apple_passwords;
mod back_swipe;
mod browser_bookmarks;
mod closed_window;
mod compact_window;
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
mod history_panel;
mod home;
mod home_folder;
mod home_tiles;
mod https_first;
mod keycaps;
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
mod page_activity;
mod page_capture;
mod page_tools;
mod password_vault;
mod peek;
mod pin_navigation;
mod preferences;
mod private_window;
mod progress;
mod quit;
mod reading_progress;
mod release_notes;
mod resize_snap;
mod search_shortcuts;
mod session;
mod setting_controls;
mod site_access;
mod site_card;
mod site_permissions;
mod site_protection;
mod site_search;
mod sleep_exceptions;
mod space_buttons;
mod space_routes;
mod spaces;
mod spaces_exchange;
mod split_controls;
mod store_offer;
mod suggestion_list;
mod tab_archive;
mod tab_insights;
mod tab_restore;
mod tab_sleep;
mod test_session;
mod tile_editor;
mod tooltip;
mod translation;
mod twin_history;
mod twin_idle;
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
mod settings_access;
mod settings_choices;
mod settings_search;
mod site_styles;
mod style_editor;
use settings::Page;
mod color_picker;
mod panel_line;
mod panel_line_smoke;
mod popup_intent;
mod shield;
mod side_panel;
mod site_popup;
mod smoke;
mod smoke_click;
mod steam_links;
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
    PlayInSilune,
    FocusUpdate,
    FocusTabStrip,
    ToggleTabWrap,
    Pane(u64, split_controls::Command),
    FillVault,
    Feedback,
    EmailFeedback,
    OpenLocalFile,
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
    Search,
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
    BlurEdit,
    HideEdit,
    Settings,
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
    WindowResized,
    PlayVideo(u64, String),
    HideSelection(u64),
    Video(u64, video_player::Signal),
    UpdateButton(bool),
    BackSwipe(u64, String),
    BackHistoryChanged(u64),
    VaultField(u64, password_vault::Account, String),
    VaultFilled(u64, bool),
    UndoClose(u64, String),
    Welcome(u64, String),
    SplitIdleProbe([(u64, u64); 2], usize, Instant),
    IdleProbe(u64, u64, bool, bool),
    CheckTwinIdle(u64, u64, Instant),
    TabMetadata(u64, u64, tab_insights::Metadata),
    TabMemory(u64, u64, Option<tab_insights::Memory>),
    TabHeapSample(u64, u64),
    TabRenderer(u64, u64, tab_insights::Renderer),
    ParkedPinChecked(u64, u64, Option<bool>),
    Suspended(u64, u64, bool),
    PickedElement(u64, String),
    IconChanged(u64),
    IconDetail(favicon::Detail, Vec<u8>),
    Icon(u64, u64, bool, String, Option<IStream>),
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
    SitePictureInPicture(u64),
    FloatControl(u64, floating_video::Command),
    FloatMounted(HWND, bool),
    SystemFloatStarted(u64, i64),
    FloatFlick(u64, i32, i32),
    PictureState(String),
    ShieldProbe(bool),
    FieldChanged(bool, String),
    UseSuggestion,
    LearnedSearchSite(u64, u64, String, String),
    FolderPage(HWND, usize),
    DismissFolderPeek(HWND),
    ReadingPosition(u64, u8),
    MediaSound(u64, bool),
    DownloadMotion(bool),
    TrackDownload(i64, ICoreWebView2DownloadOperation),
    DownloadAction(u64, String),
    HistoryAction(u64, String),
    ArchiveRestore(u64, String),
    HistoryRemoval(u64, u128, Vec<(String, String)>),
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
    Loading(u64, u64, String),
    Content(u64, u64),
    Loaded(u64, u64, bool, i32),
    CloseTab(u64),
    Focused(u64),
    Notice(String),
    TranslationIssue(u64, String),
    Mail(u64, String, bool),
    OpenSteam(u64, String),
    StyleRefresh,
    TileEditor(HWND, u16),
    SelectExternal(i64, u64),
    SelectInternal(i64, i64, u64, history_panel::View),
    CompactCard(i64, i64, u64, u32),
    ArriveInSpace(i64, String),
    PeekLink(u64, String, bool),
    PinDocumentReady(u64),
    PinnedLink(u64, String, bool),
    PeekControl(u64, peek::Command),
    Action(Action),
    PageAction(u64, Action),
    Probe(String),
    WallpaperProbe(bool),
    CookieProbe(bool),
    SiteProbe(Option<bool>),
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
    page_activity: RefCell<Option<page_activity::Activity>>,
    assistant: Option<usize>,
    pin_navigation: RefCell<Option<pin_navigation::Registration>>,
    muted: Cell<bool>,
    history_store: Cell<i64>,
    opener: Option<back_swipe::Opener>,
    rest: tab_sleep::Rest,
    named: bool,
    document_title: String,
    insights: tab_insights::Insights,
    extension_origin: Option<String>,
    local_file: Option<String>,
    icon: favicon::Artwork,
    requested: Cell<bool>,
    media_registration: browser_settings::MediaRegistration,
    player_documents: Rc<sidebar_playback::Documents>,
    hidden_registration: hidden_items::Registration,
    keepsake: tab_restore::Keepsake,
    id: u64,
    url: String,
    title: String,
    progress: progress::Progress,
    reading_percent: u8,
    controller: Option<ICoreWebView2Controller>,
    web: Option<ICoreWebView2>,
    trusted_document_pending: Rc<Cell<bool>>,
    download_document: Cell<u128>,
    history_document: Cell<u128>,
    pending_history_view: Cell<Option<history_panel::View>>,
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
            assistant: None,
            page_activity: Default::default(),
            pin_navigation: Default::default(),
            muted: Cell::new(false),
            history_store: Cell::new(profile),
            opener: None,
            named: false,
            document_title: String::new(),
            insights: Default::default(),
            extension_origin: None,
            local_file: None,
            rest: Default::default(),
            icon: Default::default(),
            requested: Cell::new(false),
            media_registration: Default::default(),
            player_documents: Default::default(),
            hidden_registration: Default::default(),
            keepsake: Default::default(),
            id,
            url,
            title: "New tab".into(),
            progress: Default::default(),
            reading_percent: 0,
            controller: None,
            web: None,
            trusted_document_pending: Rc::new(Cell::new(false)),
            download_document: Cell::new(0),
            history_document: Cell::new(0),
            pending_history_view: Cell::new(Some(history_panel::View::Visits)),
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
    resize_gesture: Option<resize_snap::Gesture>,
    detached: Option<fullscreen::Detached>,
    floating_video: Option<floating_video::Player>,
    video: Option<video_player::Session>,
    system_float: Option<u64>,
    fullscreen_reminder: Option<(HWND, Instant)>,
    memory_pressure: tab_sleep::MemoryPressure,
    effects: visual_effects::Effects,
    contact_profiles: std::collections::BTreeSet<i64>,
    history_request: u64,
    media_chrome: media_chrome::State,
    strip_wrap: tab_strip::Wrap,
    wrap_button: update_button::Button,
    tab_motion: tab_motion::Motion,
    tab_drag: Option<tab_drag::Gesture>,
    batch_drag: Option<tab_drag::BatchDrag>,
    incoming: Option<drop_preview::Preview>,
    intensity_drag: Option<(f32, f32, i64)>,
    detach_trial: Option<(f32, f32)>,
    departures: Vec<tab_window::Departure>,
    close_after_departure: bool,
    arrival: Option<tab_window::Arrival>,
    arrival_ack: Option<(u64, tab_drop::Receipt)>,
    dragging_side: Option<sidebar_resize::DragOrigin>,
    side_handle: sidebar_resize::Handle,
    dragging_panel: bool,
    private_folder: Option<PathBuf>,
    find: Option<find::Panel>,
    hwnd: HWND,
    edit: HWND,
    split_capsule: split_controls::Capsule,
    host: HWND,
    veil: HWND,
    font: HFONT,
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
    bookmark_import: Option<browser_bookmarks::Job>,
    split_ratio: f32,
    split: Option<[u64; 2]>,
    peek: Option<peek::Peek>,
    download_shelf: download_shelf::Shelf,
    transfers: download_panel::Transfers,
    language: language_packs::Pack,
    update_state: package_updates::State,
    update_button: update_button::Button,
    folder_sync: folder_sync::FolderSync,
    opt_in: Option<opt_in::Job>,
    desktop: desktop_settings::Desktop,
    dev_rules: Rc<RefCell<developer_mode::Rules>>,
    dev_bar: developer_mode::Bar,
    test_session: Option<test_session::Session>,
    vault_pending: Option<password_vault::Pending>,
    quick_window: bool,
    compact_saved: Option<serde_json::Value>,
    browser_options: Rc<Cell<browser_settings::Policy>>,
    runtime_passkeys: bool,
    preferences: Preferences,
    shield: Rc<Cell<bool>>,
    site_protection: site_protection::Rules,
    site_styles: site_styles::Rules,
    shapes: element_shapes::Rules,
    hidden_items: hidden_items::Rules,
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
    assistant_tabs: Vec<Tab>,
    default_provider_cache: Cell<Option<Option<usize>>>,
    footer_menu: footer_menu::Flyout,
    dev_reload: dev_reload::Reload,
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
    selected_tabs: std::collections::BTreeSet<u64>,
    pressed: i32,
    settings_focus: i32,
    settings_offset: usize,
    expanded_groups: Vec<setting_controls::SettingsGroup>,
    glance: Option<u64>,
    glance_wait: Option<Instant>,
    glance_hover: Option<(u64, f32, f32)>,
    card: Option<glance_card::Card>,
    tab_offset: usize,
    smoke: Option<PathBuf>,
    smoke_step: u8,
    smoke_site_pending: bool,
    started: Instant,
    smoke_results: serde_json::Value,
    pinned_start: bool,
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
        keycaps::FieldHint::Submit.attach(edit)?;
        let cue = wide("Search or enter address");
        SendMessageW(
            edit,
            EM_SETCUEBANNER,
            Some(WPARAM(1)),
            Some(LPARAM(cue.as_ptr() as isize)),
        );
        let font = dpi::control_font(15., scale)?;
        dpi::assign_font(edit, font);
        let motion = visual_effects::windows_motion().unwrap_or(true);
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
            resize_gesture: None,
            detached: None,
            floating_video: None,
            video: None,
            system_float: None,
            fullscreen_reminder: None,
            memory_pressure: tab_sleep::MemoryPressure::new(),
            effects: Default::default(),
            contact_profiles: Default::default(),
            history_request: 0,
            media_chrome: Default::default(),
            tab_motion: Default::default(),
            tab_drag: None,
            batch_drag: None,
            incoming: None,
            intensity_drag: None,
            detach_trial: None,
            departures: Vec::new(),
            close_after_departure: false,
            arrival: None,
            arrival_ack: None,
            dragging_side: None,
            side_handle: Default::default(),
            dragging_panel: false,
            find: None,
            hwnd,
            edit,
            split_capsule: split_controls::Capsule::new(hwnd)?,
            host,
            veil,
            font,
            graphics,
            wallpaper: None,
            extensions: vec![],
            popup: None,
            extension_panels: Vec::new(),
            site_popups: Vec::new(),
            package_committing: false,
            store_offer: store_offer::Offer::new(hwnd)?,
            package_job: None,
            bookmark_import: None,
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
            update_button: update_button::Button::new(hwnd)?,
            wrap_button: update_button::Button::new_action(hwnd, tab_strip::ID, "Wrap tab rows")?,
            strip_wrap: tab_strip::Wrap::default(),
            opt_in: None,
            desktop: Default::default(),
            dev_rules: Default::default(),
            dev_bar: developer_mode::Bar::new(hwnd)?,
            test_session: None,
            vault_pending: None,
            quick_window: std::env::args().nth(1).as_deref() == Some("--quick-window"),
            compact_saved: None,
            browser_options: Default::default(),
            runtime_passkeys: true,
            preferences: Preferences::default(),
            shield: Rc::new(Cell::new(true)),
            site_protection: Default::default(),
            site_styles: Default::default(),
            shapes: Default::default(),
            hidden_items: Default::default(),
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
            assistant_tabs: Vec::new(),
            default_provider_cache: Cell::new(None),
            footer_menu: Default::default(),
            dev_reload: Default::default(),
            panel_edit: panel_line::create(hwnd)?,
            active: 0,
            next_id: 1,
            width: r.right as f32 / scale,
            height: r.bottom as f32 / scale,
            scale,
            glass_available: false,
            motion,
            status: "Starting WebView2…".into(),
            hover: -1,
            selected_tabs: Default::default(),
            pressed: -1,
            settings_focus: -1,
            settings_offset: 0,
            expanded_groups: Vec::new(),
            glance: None,
            glance_wait: None,
            glance_hover: None,
            card: None,
            tab_offset: 0,
            smoke,
            smoke_step: 0,
            smoke_site_pending: false,
            started: Instant::now(),
            smoke_results: serde_json::json!({}),
            pinned_start: false,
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
        if self.refresh_chrome_palette() && self.glance_visible() {
            let _ = self.refresh_glance();
        }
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
        if self.pinned_start {
            None
        } else {
            self.tabs.get(self.active)
        }
    }
    unsafe fn append_tab(&mut self, url: String) -> Result<()> {
        let id = self.next_id;
        self.next_id += 1;
        self.tabs.push(self.tab_with_icon(id, url));
        Ok(())
    }
    unsafe fn add_tab(&mut self, url: String) -> Result<()> {
        self.add_tab_at(url, self.new_tab_position(), false)
    }
    unsafe fn add_selected_file(&mut self, url: String) -> Result<()> {
        self.add_tab_at(url, self.new_tab_position(), true)
    }
    fn new_tab_position(&self) -> usize {
        if self
            .workspace
            .number(workspace_settings::Item::NewTabPosition)
            == 1
        {
            link_placement::first_loose(&self.tabs)
        } else {
            self.tabs.len()
        }
    }
    unsafe fn add_tab_at(
        &mut self,
        url: String,
        destination: usize,
        selected_file: bool,
    ) -> Result<()> {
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
        if selected_file {
            let tab = self.tabs.last_mut().unwrap();
            tab.local_file = Some(tab.url.clone());
        }
        self.tabs[destination..].rotate_right(1);
        self.pinned_start = false;
        self.active = destination;
        self.animate_new_tab(self.tabs[destination].id);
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
                t.history_document.set(0);
                let content = wide(if t.url == download_panel::PAGE {
                    let token = CoCreateGuid()?.to_u128();
                    t.download_document.set(token);
                    panel =
                        download_panel::document(&home::control_style(&self.preferences), token);
                    &panel
                } else if t.url == library::HIST {
                    let token = CoCreateGuid()?.to_u128();
                    t.history_document.set(token);
                    if t.pending_history_view.get().is_none() {
                        t.pending_history_view
                            .set(Some(history_panel::View::Visits));
                    }
                    panel = history_panel::document(
                        &home::control_style(&self.preferences),
                        token,
                        self.private_folder.is_some(),
                    );
                    &panel
                } else if t.url == welcome::PAGE {
                    panel = welcome::document(
                        self.arc_button(),
                        self.preferences.horizontal,
                        self.assistant_index(),
                        &home::control_style(&self.preferences),
                    );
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
                    let mut page = DEMO
                        .replace(
                            "DEMO_STYLE",
                            concat!(
                                include_str!("design_system/scroll-demo.css"),
                                "\n",
                                include_str!("design_system/keycaps.css")
                            ),
                        )
                        .replace("PAGE_SCRIPT", include_str!("../target/web/scroll-page.js"));
                    keycaps::install_html(&mut page);
                    panel = page;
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
        self.media_chrome.forget(id);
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
        self.remove_tab_inner(id, remember, false)
    }
    unsafe fn remove_tab_inner(
        &mut self,
        id: u64,
        remember: bool,
        transferred: bool,
    ) -> Result<()> {
        if self.arrival_ack.as_ref().is_some_and(|(tab, _)| *tab == id) {
            if let Some((_, receipt)) = self.arrival_ack.take() {
                let _ = receipt.finish(false);
            }
        }
        self.site_protection.close(id);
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
            if !transferred {
                self.forget_twin(&self.tabs[index])?;
                self.set_pin(index, false)?;
            }
            if remember && !transferred {
                self.animate_closed_tabs(&[(index, id)]);
            }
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
            if closing_active
                && !transferred
                && self.workspace.on(workspace_settings::Item::CloseGoesBack)
            {
                if let Some(previous) = self.workspace.previous(&self.tabs) {
                    self.active = previous;
                }
            }
            if transferred
                && self.tabs.is_empty()
                && self.spaces.parked.values().all(|deck| deck.tabs.is_empty())
            {
                self.close_after_departure = true;
                return Ok(());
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
        if let Some(tab) = self
            .tabs
            .iter_mut()
            .find(|t| t.id == id && !t.rest.asleep() && !t.capturing && t.progress.ready)
        {
            if let Some(web) = &tab.web {
                tab.capturing =
                    unsafe { glance::capture(web, self.hwnd, id, tab.generation).is_ok() };
            }
        }
    }
    unsafe fn set_dark_appearance(&mut self, dark: bool) -> Result<()> {
        if self.preferences.dark == dark {
            return Ok(());
        }
        self.preferences.dark = dark;
        for tab in self.pages() {
            self.apply_page_appearance(tab)?;
        }
        self.backdrop();
        self.refresh_page_controls()?;
        for tab in self.pages() {
            if let Some(web) = &tab.web {
                browser::theme(web, self.preferences.dark)?;
                if tab.url == library::HIST {
                    self.refresh_history(tab.id)?;
                } else if !tab.rest.asleep() {
                    let _ = self.request_icon(tab.id);
                }
            }
        }
        self.refresh_home_theme()
    }
    unsafe fn action(&mut self, action: Action) -> Result<()> {
        // Hiding an edit after submission also posts a focus-loss notification.
        // The completed command owns undo once the field is closed.
        if matches!(action, Action::BlurEdit) && !self.field_open {
            return Ok(());
        }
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
            Action::OpenLocalFile => self.choose_local_file()?,
            Action::KeepCompact => self.keep_compact()?,
            Action::FillVault => self.fill_saved_sign_in()?,
            Action::Feedback => self.draft_feedback(false)?,
            Action::EmailFeedback => self.draft_feedback(true)?,
            Action::Developer(cmd) => self.developer_action(cmd)?,
            Action::Zoom(direction) => self.step_zoom(direction)?,
            Action::Fullscreen => {
                if self.presentation.is_some() {
                    self.leave_fullscreen()?;
                } else {
                    self.enter_fullscreen(true, None)?;
                }
            }
            Action::ExtensionActions if self.pinned_start => {
                self.open_settings_page(Page::Extensions)?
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
            Action::Search if self.settings_open => self.focus_settings_search(true),
            Action::Search => {
                if !self.focus_library_search(self.current().map(|tab| tab.id))? {
                    self.action(Action::Address)?;
                    SetWindowTextW(self.edit, w!(""))?;
                }
            }
            Action::SwitchRow(delta) => {
                let count = self.switcher_rows().len();
                if let Some(s) = &mut self.switcher {
                    if count > 0 {
                        s.selected = (s.selected as i32 + delta).rem_euclid(count as i32) as usize;
                    }
                }
            }
            Action::PlayInSilune => self.play_in_silune(None)?,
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
            Action::New(url) => self.request_tab(url)?,
            Action::Pane(id, command) => self.pane_command(id, command)?,
            Action::ReopenTab => self.reopen_tab()?,
            Action::Close if self.new_tab_draft() => self.action(Action::HideEdit)?,
            Action::Close => {
                if let Some(t) = self.current() {
                    self.close_tab(t.id)?;
                }
            }
            Action::NumberedSpace(n) => self.numbered_destination(n, true)?,
            Action::NumberedTab(n) => self.numbered_destination(n, false)?,
            Action::Select(i) => {
                if let Some(id) = self.tabs.get(i).map(|t| t.id) {
                    self.forget_player_pause(id);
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
                        if let Some(previous) = self.current() {
                            previous.rest.viewed();
                            self.request_picture(previous.id);
                        }
                        self.float_playing_video();
                        self.sample_reading(true)?;
                        self.reading = None;
                    }
                    self.field_open = false;
                    self.settings_open = false;
                    let _ = ShowWindow(self.edit, SW_HIDE);
                    self.pinned_start = false;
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
            Action::BlurEdit if self.new_tab_draft() => {}
            Action::BlurEdit => return self.action(Action::HideEdit),
            Action::HideEdit => {
                let restore_focus =
                    self.new_tab_draft() || self.live_omnibox() || self.editing_address_line();
                self.workspace.floating = false;
                self.name_target = None;
                self.field_open = false;
                let _ = ShowWindow(self.edit, SW_HIDE);
                self.layout();
                if restore_focus {
                    self.focus_page();
                }
            }
            Action::Navigate(input) => {
                let draft = self.new_tab_draft() || self.pinned_start;
                if draft && (input.trim().is_empty() || input.trim() == navigation::HOME) {
                    return self.action(Action::HideEdit);
                }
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
                            && !self.suggestions.only_commands()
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
                self.workspace.floating = false;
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
                    if draft {
                        self.request_tab(url)?;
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
                if self.settings_open && self.pinned_start {
                    self.settings_open = false;
                    self.field_open = true;
                    self.workspace.floating = true;
                    self.layout();
                    let _ = ShowWindow(self.edit, SW_SHOW);
                    let _ = SetFocus(Some(self.edit));
                    self.invalidate();
                    return Ok(());
                }
                self.settings_open = !self.settings_open;
                self.settings_focus = -1;
                self.settings_search.clear();
                self.field_open = false;
                let _ = ShowWindow(self.edit, SW_HIDE);
                self.layout();
                if self.settings_open {
                    let _ = SetFocus(Some(self.settings_search.edit));
                }
            }
            Action::FocusUpdate => self.update_button.focus(),
            Action::FocusTabStrip => self.wrap_button.focus(),
            Action::ToggleTabWrap => self.toggle_strip_wrap()?,
            Action::Orientation => {
                self.effects.lens.clear();
                self.preferences.horizontal = !self.preferences.horizontal;
                self.preferences.collapsed = false;
                self.tab_offset = 0;
                self.layout();
            }
            Action::Fold => {
                let from = self.animated_left();
                if self.edge_mode() {
                    self.effects.edge_pinned = !self.effects.edge_pinned;
                    self.effects.edge_open = self.effects.edge_pinned;
                } else {
                    self.preferences.collapsed = !self.preferences.collapsed;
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
            Action::Panel => self.show_assistant(self.default_panel_url())?,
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
                    self.bookmark_page(t.id)?;
                }
            }
            Action::Pin => {
                if let Some(pin) = self.current().map(|t| !t.pinned) {
                    self.set_pin(self.active, pin)?;
                    let t = &mut self.tabs[self.active];
                    let id = t.id;
                    if t.pinned {
                        self.request_picture(id);
                    }
                }
                self.reveal_active();
                self.layout();
            }
        }
        self.follow_find_page(false)?;
        self.invalidate();
        Ok(())
    }
    unsafe fn focus_library_search(&self, id: Option<u64>) -> Result<bool> {
        if self.field_open || self.settings_open {
            return Ok(false);
        }
        let Some(tab) = self.pages().find(|tab| {
            Some(tab.id) == id
                && matches!(
                    tab.url.as_str(),
                    library::HIST | library::BOOK | download_panel::PAGE
                )
        }) else {
            return Ok(false);
        };
        let (Some(controller), Some(web)) = (&tab.controller, &tab.web) else {
            return Ok(false);
        };
        controller.MoveFocus(COREWEBVIEW2_MOVE_FOCUS_REASON_PROGRAMMATIC)?;
        web.ExecuteScript(w!("(()=>{const field=document.querySelector('input[type=search]'); if(field){field.focus();field.select();}})()"), None)?;
        Ok(true)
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
            browser::Protection {
                rules: self.site_protection.clone(),
                enabled: self.shield.clone(),
            },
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
        if self.private_folder.is_none() {
            if let Some(env) = &self.env {
                let _ = video_player::attach(&web, env, self.hwnd, id);
            }
        }
        if let Some(env) = &self.env {
            let _ = spoiler::attach(&web, env, self.hwnd, id);
        }
        contact_fill::apply(&web, self.contact_fill_allowed(profile))?;
        let preview = self.peek.as_ref().filter(|p| p.page.id == id);
        if let Some(peek) = preview {
            peek.attach_playback(&web)?;
        }
        tab_sleep::watch_capture(&web, preview.is_some())?;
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
        let tab = self.pages().find(|t| t.id == id).unwrap();
        tab.media_registration
            .apply(&web, self.browser_options.get())?;
        site_styles::attach(&web, profile, self.site_styles.clone())?;
        element_shapes::attach(&web, self.shapes.clone(), profile)?;
        tab.hidden_registration
            .update(&web, &self.hidden_items, profile)?;
        let frame_ready = shield::attach(
            &web,
            self.env.as_ref().unwrap(),
            self.shield.clone(),
            self.site_protection.clone(),
            profile,
            id,
        )?;
        self.download_shelf.attach(&web, self.hwnd, profile, id)?;
        tab.player_documents.attach(&web, frame_ready)?;
        media_chrome::attach_player(&web, self.hwnd, id)?;
        browser::theme(&web, self.preferences.dark)?;
        Ok(web)
    }
    unsafe fn event(&mut self, event: Event) -> Result<()> {
        match event {
            Event::WindowResized => {
                if !IsIconic(self.hwnd).as_bool() {
                    self.resize();
                }
            }
            Event::IconDetail(site, bytes) => self.receive_icon_detail(site, &bytes)?,
            Event::IconChanged(id) => self.request_icon(id)?,
            Event::Icon(id, generation, dark, uri, image) => {
                if dark == self.preferences.dark {
                    self.receive_icon(id, generation, &uri, image)?;
                }
            }
            Event::LeaveDetached => self.close_detached()?,
            Event::EscapeFullscreen => self.escape_fullscreen()?,
            Event::FullscreenPage(id, shown) => self.fullscreen_page(id, shown)?,
            Event::Environment(result) => {
                self.env = Some(result?);
                self.status.clear();
                if let Some(arrival) = self.arrival.take() {
                    return arrival.open(self);
                }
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
                    if let Some(state) = self.saved_window_state()? {
                        self.restore_window_context(&state)?;
                        self.compact_saved = Some(state);
                    }
                    self.follow_windows_appearance()?;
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
                    if announce
                        && !self.pinned_start
                        && launch_url.is_none()
                        && std::env::args().len() == 1
                    {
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
                    .chain(self.assistant_tabs.iter_mut())
                    .chain(self.peek.iter_mut().map(|p| &mut p.page))
                    .chain(self.spaces.parked.values_mut().flat_map(|d| d.pages_mut()))
                    .find(|t| t.id == id)
                {
                    if t.muted.get() {
                        web.cast::<ICoreWebView2_8>()?.SetIsMuted(true)?;
                    }
                    t.controller = Some(ctrl);
                    t.web = Some(web);
                }
                self.layout();
                self.navigate_tab(id)?;
                self.acknowledge_tab(id)?;
                portable_updates::confirm_startup();
                if let Some(ctrl) = self
                    .peek
                    .as_ref()
                    .filter(|p| p.page.id == id && p.is_visible())
                    .and_then(|p| p.page.controller.as_ref())
                {
                    let _ = ctrl.MoveFocus(COREWEBVIEW2_MOVE_FOCUS_REASON_PROGRAMMATIC);
                }
            }
            Event::TabMetadata(id, generation, meta) => {
                if let Some(t) = self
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
                    t.insights.set_metadata(meta);
                    if self.glance == Some(id) {
                        self.refresh_glance()?;
                    }
                }
            }
            Event::TabRenderer(id, generation, renderer) => {
                if let Some(t) = self
                    .tabs
                    .iter_mut()
                    .find(|t| t.id == id && t.generation == generation)
                {
                    t.insights.memory = renderer.memory();
                    t.insights.renderer = Some(renderer);
                    if self.glance == Some(id) {
                        self.refresh_glance()?;
                    }
                }
            }
            Event::TabHeapSample(id, generation) => self.read_preview_heap(id, generation),
            Event::TabMemory(id, generation, ram) => {
                if let Some(t) = self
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
                    if t.insights.renderer.is_none() {
                        t.insights.memory = ram;
                    }
                    if self.glance == Some(id) {
                        self.refresh_glance()?;
                    }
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
                    .chain(self.assistant_tabs.iter_mut())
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
                if self.quick_window && self.current().is_some_and(|t| t.id == id) {
                    let caption = wide(&format!("{title} — Silune"));
                    let _ = SetWindowTextW(self.hwnd, PCWSTR(caption.as_ptr()));
                }
                if let Some(t) = self
                    .tabs
                    .iter_mut()
                    .chain(self.side_panel.iter_mut())
                    .chain(self.assistant_tabs.iter_mut())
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
            Event::Loading(id, navigation, address) => {
                if let Some(t) = self
                    .tabs
                    .iter_mut()
                    .chain(self.side_panel.iter_mut())
                    .chain(self.assistant_tabs.iter_mut())
                    .chain(self.peek.iter_mut().map(|p| &mut p.page))
                    .chain(self.spaces.parked.values_mut().flat_map(|d| d.pages_mut()))
                    .find(|t| t.id == id)
                {
                    if pin_navigation::diverted(t, navigation, false) {
                        return Ok(());
                    }
                    t.generation += 1;
                    t.document_title.clear();
                    t.insights = Default::default();
                    t.picture = None;
                    t.capturing = false;
                    t.progress.start(navigation);
                    t.icon = favicon::cached(
                        &self.library,
                        &self.graphics,
                        t.history_store.get(),
                        &address,
                        self.preferences.dark,
                    );
                }
                if self.glance == Some(id) {
                    self.refresh_glance()?;
                }
            }
            Event::Content(id, navigation) => {
                self.media_chrome.forget(id);
                self.workspace.link_run.navigated(id);
                let motion = self.chrome_motion();
                if let Some(t) = self
                    .tabs
                    .iter_mut()
                    .chain(self.side_panel.iter_mut())
                    .chain(self.assistant_tabs.iter_mut())
                    .chain(self.peek.iter_mut().map(|p| &mut p.page))
                    .chain(self.spaces.parked.values_mut().flat_map(|d| d.pages_mut()))
                    .find(|t| t.id == id)
                {
                    t.reading_percent = 0;
                    t.progress.content(navigation);
                    if motion {
                        SetTimer(Some(self.hwnd), 4, 16, None);
                    }
                }
            }
            Event::Loaded(id, navigation, success, error) => {
                let diverted;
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
                    .chain(self.assistant_tabs.iter_mut())
                    .chain(self.peek.iter_mut().map(|p| &mut p.page))
                    .chain(self.spaces.parked.values_mut().flat_map(|d| d.pages_mut()))
                    .find(|t| t.id == id)
                {
                    diverted = pin_navigation::diverted(t, navigation, true);
                    if !t.progress.finish(navigation) && !diverted {
                        return Ok(());
                    }
                    if motion {
                        SetTimer(Some(self.hwnd), 4, 16, None);
                    }
                    if success && !diverted && self.private_folder.is_none() {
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
                    self.refresh_history(id)?;
                    self.finish_history_view(id)?;
                }
                if diverted {
                    self.request_icon(id)?;
                    self.invalidate();
                    return Ok(());
                }
                if success {
                    let hovered = self.glance == Some(id);
                    self.read_preview_metadata(id, hovered);
                    if hovered {
                        self.read_preview_memory(id);
                    }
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
                    if self.glance == Some(id) || self.tabs.iter().any(|t| t.id == id && t.pinned) {
                        self.request_picture(id);
                    }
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
                self.finish_peek(id, peek::Command::Close)?
            }
            Event::CloseTab(id) if self.side_panel.as_ref().is_some_and(|p| p.id == id) => {
                self.close_panel()
            }
            Event::CloseTab(id) => {
                self.assistant_tabs.retain(|t| t.id != id);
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
                        let owner_url = self
                            .current()
                            .filter(|tab| tab.id == popup.owner_tab)
                            .and_then(|tab| tab.web.as_ref())
                            .and_then(|web| browser::take_string(|p| web.Source(p)).ok());
                        if let Err(e) = popup.navigate_action(&path, owner_url) {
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
            Event::UpdateButton(menu) => update_button::activate(self, menu)?,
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
            Event::BackHistoryChanged(id) => {
                if let Some(tab) = self
                    .pages()
                    .find(|tab| tab.id == id && tab.opener.is_some())
                {
                    self.apply_back_swipe(tab)?;
                }
            }
            Event::PinDocumentReady(id) => {
                if let Some(t) = self.pages().find(|t| t.id == id && t.pinned) {
                    self.apply_pin_link_policy(t)?;
                }
            }
            Event::PinnedLink(id, url, peek) => {
                if self.current().is_some_and(|t| t.id == id && t.pinned) {
                    if peek && self.workspace.on(workspace_settings::Item::PinHome) {
                        self.show_peek(id, url)?;
                    } else if !peek && self.workspace.on(workspace_settings::Item::PinNewLinks) {
                        self.open_site_link(id, url, false, false)?;
                    }
                }
            }
            Event::PeekLink(id, url, split) => self.peek_link(id, url, split)?,
            Event::PeekControl(id, keep) => self.finish_peek(id, keep)?,
            Event::ArriveInSpace(space, url) => {
                if self.spaces.id != space {
                    self.switch_space(space)?;
                }
                self.open_foreground_destination(url)?;
            }
            Event::CompactCard(space, profile, id, key) => {
                if self.quick_window
                    && self.private_folder.is_none()
                    && self.spaces.id == space
                    && self.spaces.profile == profile
                    && self
                        .current()
                        .is_some_and(|tab| tab.id == id && tab.profile == profile)
                {
                    self.compact_card_action(key)?;
                }
            }
            Event::SelectInternal(space, profile, id, view) => {
                if self.private_folder.is_none()
                    && self.spaces.id == space
                    && self.spaces.profile == profile
                {
                    if let Some(index) = self.tabs.iter().position(|t| {
                        t.id == id && t.profile == profile && view.matches(t, self.spaces.store)
                    }) {
                        self.select_internal_page(index, view)?;
                    }
                }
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
            Event::OpenSteam(id, uri) => {
                if self.pages().any(|tab| tab.id == id) {
                    self.status = match desktop_settings::open_uri(self.hwnd, &uri) {
                        Ok(()) => "Opened in Steam.".into(),
                        Err(_) => {
                            "Windows couldn't open Steam. Check that the Steam app is installed."
                                .into()
                        }
                    };
                }
            }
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
            Event::PlayVideo(id, url) => {
                if self.current().is_some_and(|t| t.id == id) {
                    self.play_in_silune(Some(url))?;
                }
            }
            Event::HideSelection(id) => {
                if let Some(page) = self.pages().find(|page| page.id == id) {
                    spoiler::hide_selection(page)?;
                }
            }
            Event::Video(token, signal) => {
                if self.video_event(token, signal).is_err() {
                    self.end_video(Some("Using the site player."));
                }
            }
            Event::Notice(text) => self.status = text,
            Event::PageAction(id, Action::Search) if self.focus_library_search(Some(id))? => {}
            Event::PageAction(id, Action::Bookmark) => self.bookmark_page(id)?,
            Event::PageAction(id, action) => {
                if self
                    .tabs
                    .iter()
                    .chain(self.side_panel.iter())
                    .chain(self.assistant_tabs.iter())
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
            Event::FloatFlick(id, dx, dy) => {
                if let Some(p) = self.floating_video.as_ref().filter(|p| p.id == id) {
                    p.flick(dx, dy)?;
                    if self.smoke.is_some() && self.smoke_step == 82 {
                        emit(self.hwnd, Event::PictureState("corner-message".into()));
                    }
                }
            }
            Event::SitePictureInPicture(id) => floating_video::site_request(self, id)?,
            Event::FloatCandidate(c) => self.accept_float(c)?,
            Event::FloatMounted(window, ready) => {
                if let Some(player) = self.floating_video.as_ref().filter(|p| p.window == window) {
                    if ready {
                        player.present();
                        emit(self.hwnd, Event::PictureState("open".into()));
                    } else {
                        self.float_command(floating_video::Command::Close)?;
                    }
                }
            }
            Event::FloatControl(id, c) => {
                if self.floating_video.as_ref().is_some_and(|p| p.id == id) {
                    self.float_command(c)?;
                }
            }
            Event::SystemFloatStarted(id, profile) => {
                self.system_float = Some(id);
                if self.spaces.profile != profile
                    || self.visible_in_deck(id)
                        && !self.leaving_visible_monitor(GetForegroundWindow())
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
            Event::DismissFolderPeek(panel) => self.dismiss_folder(panel),
            Event::FolderPage(panel, item) => self.open_folder_page(panel, item)?,
            Event::ReadingPosition(id, percent) => {
                if let Some(tab) = self.tabs.iter_mut().find(|tab| tab.id == id) {
                    if tab.reading_percent != percent {
                        tab.reading_percent = percent;
                        if self.visual.on(visual_settings::Item::ReadingProgress) {
                            self.invalidate();
                        }
                    }
                }
                return Ok(());
            }
            Event::MediaSound(id, active) => {
                self.update_sound(id, active);
                self.invalidate();
            }
            Event::TrackDownload(profile, op) => self.transfers.track(profile, op),
            Event::DownloadAction(id, cmd) => self.download_action(id, &cmd)?,
            Event::ArchiveRestore(id, key) => self.restore_archive_entry(id, &key)?,
            Event::HistoryAction(id, token) => self.request_history_removal(id, &token)?,
            Event::HistoryRemoval(id, token, rows) => self.remove_history_rows(id, token, &rows)?,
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
                self.layout_settings_search();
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
            Event::SiteProbe(None) => {
                // The granted content script is waiting for its extension worker to reply.
                self.smoke_site_pending = true;
            }
            Event::SiteProbe(Some(ok)) => {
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
            Event::SplitIdleProbe(pair, checked, started) => {
                self.check_split_retirement(pair, checked, started)?
            }
            Event::CheckTwinIdle(id, generation, stamp) => {
                self.check_twin_document(id, generation, stamp)?
            }
            Event::IdleProbe(id, generation, close, safe) => {
                self.apply_idle_probe(id, generation, close, safe)?
            }
            Event::ParkedPinChecked(id, generation, granted) => {
                self.parked_pin_checked(id, generation, granted)?
            }
            Event::Suspended(id, generation, ok) => {
                self.finish_suspension(id, generation, ok)?;
                if self.glance == Some(id) {
                    self.refresh_glance()?;
                }
            }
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
            if l.0 & (1 << 30) != 0 {
                return LRESULT(0);
            }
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
        emit(parent, Event::Action(Action::BlurEdit));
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
    if msg == settings_access::SYNC {
        settings_access::sync();
        return LRESULT(0);
    }
    if msg == twin_idle::QUERY {
        return APP.with(|a| {
            a.try_borrow()
                .ok()
                .and_then(|app| app.as_ref().map(|app| app.twin_idle_reply(w.0 as i64)))
                .unwrap_or(LRESULT(0))
        });
    }
    if msg == WM_COMMAND && w.0 == compact_window::BUTTON_ID && l.0 != 0 {
        emit(hwnd, Event::Action(Action::KeepCompact));
        return LRESULT(0);
    }
    if msg == WM_COMMAND
        && w.0 & 0xffff == panel_line::EDIT_ID
        && w.0 >> 16 == EN_KILLFOCUS as usize
    {
        let _ = ShowWindow(HWND(l.0 as _), SW_HIDE);
        return LRESULT(0);
    }
    if msg == WM_COMMAND && w.0 == tab_strip::ID && l.0 != 0 {
        emit(hwnd, Event::Action(Action::ToggleTabWrap));
        return LRESULT(0);
    }
    if msg == WM_COMMAND && w.0 == update_button::ID && l.0 != 0 {
        emit(hwnd, Event::UpdateButton(false));
        return LRESULT(0);
    }
    if msg == WM_CONTEXTMENU && w.0 != 0 && GetDlgCtrlID(HWND(w.0 as _)) == update_button::ID as i32
    {
        emit(hwnd, Event::UpdateButton(true));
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
        return tab_drop::receive(l).unwrap_or_else(|| external_links::receive(l));
    }
    if msg == WM_DRAWITEM && w.0 == engine_suggestions::LIST_ID && l.0 != 0 {
        suggestion_list::draw(&*(l.0 as *const DRAWITEMSTRUCT));
        return LRESULT(1);
    }
    if msg == WM_CTLCOLORLISTBOX {
        return native_bubbles::control_color(HDC(w.0 as _));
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
    if msg == WM_COMMAND
        && (w.0 & 0xffff) == settings_search::FIELD_ID
        && (w.0 >> 16) == EN_SETFOCUS as usize
    {
        APP.with(|cell| {
            if let Ok(mut state) = cell.try_borrow_mut() {
                if let Some(app) = state.as_mut() {
                    if app.settings_open && GetFocus() == app.settings_search.edit {
                        app.focus_settings_search(false);
                    }
                }
            }
        });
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
            x: (if COMPACT_WINDOW.get() {
                400.
            } else {
                resize_snap::MIN_WINDOW_DIP
            } * s) as i32,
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
                    let controller = match &event {
                        Event::Controller(id, _) => Some(*id),
                        _ => None,
                    };
                    if let Err(e) = app.event(event) {
                        if let Some(id) = controller {
                            app.reject_arrival(id);
                        }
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
    // ShowWindow and SetWindowPos send WM_SIZE synchronously. A toolbar
    // command already owns App at that point, so read the final client bounds
    // on the queue after the operation instead of losing the resize.
    let handled = APP.with(|cell| {
        let Ok(mut borrowed) = cell.try_borrow_mut() else {
            if msg == WM_SIZE && w.0 != SIZE_MINIMIZED as usize {
                let pending =
                    EVENTS.with(|q| q.borrow().iter().any(|e| matches!(e, Event::WindowResized)));
                if !pending {
                    emit(hwnd, Event::WindowResized);
                }
                return Some(LRESULT(0));
            }
            return None;
        };
        let app = borrowed.as_mut()?;
        if (app.tab_drag.is_some() || app.batch_drag.is_some())
            && (matches!(msg, WM_SIZE | WM_DPICHANGED | WM_MOUSEWHEEL)
                || msg == WM_ACTIVATE && w.0 & 0xffff == 0)
        {
            let capturing = app.tab_drag_capturing();
            app.cancel_drag_viewport();
            if capturing {
                app.pressed = -1;
                if GetCapture() == hwnd {
                    let _ = ReleaseCapture();
                }
            }
        }
        if msg == WM_LBUTTONDOWN && app.tile_editor.is_some() {
            app.tile_editor = None;
        }
        if app.desktop.recording
            && (msg == WM_LBUTTONDOWN || (msg == WM_ACTIVATE && w.0 & 0xffff == 0))
        {
            app.desktop.recording = false;
            app.invalidate();
        }
        if msg == WM_PARENTNOTIFY
            && matches!(
                (w.0 & 0xffff) as u32,
                WM_LBUTTONDOWN | WM_RBUTTONDOWN | WM_MBUTTONDOWN | WM_XBUTTONDOWN
            )
        {
            app.folder_input(hwnd);
        }
        if msg == WM_CLOSE {
            if !app.departures.is_empty() {
                app.close_after_departure = true;
                return Some(LRESULT(0));
            }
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
                    && app.peek.as_ref().is_some_and(|p| p.is_visible()) =>
            {
                if let Some(id) = app.peek.as_ref().map(|p| p.page.id) {
                    let _ = app.finish_peek(id, peek::Command::Close);
                }
                Some(LRESULT(0))
            }
            WM_HOTKEY if w.0 == app.desktop.hotkey_id() as usize => {
                if let Err(e) = app.show_launcher() {
                    app.status = e.to_string();
                }
                Some(LRESULT(0))
            }
            WM_SETTINGCHANGE | WM_THEMECHANGED | WM_SYSCOLORCHANGE => {
                if let Some(motion) = visual_effects::windows_motion() {
                    if app.motion != motion {
                        app.motion = motion;
                        app.sync_effects();
                        app.effects.lens.clear();
                        app.layout();
                        app.invalidate();
                    }
                }
                let _ = app.follow_windows_appearance();
                if app.refresh_chrome_palette() {
                    let _ = app.refresh_page_controls();
                    if app.glance_visible() {
                        let _ = app.refresh_glance();
                    }
                    app.invalidate();
                }
                None
            }
            WM_ENTERSIZEMOVE => {
                app.resize_gesture = resize_snap::Gesture::begin(app);
                None
            }
            WM_EXITSIZEMOVE => {
                app.resize_gesture = None;
                None
            }
            WM_SIZING if l.0 != 0 => {
                let proposed = &mut *(l.0 as *mut RECT);
                app.resize_gesture
                    .as_ref()
                    .is_some_and(|gesture| gesture.adjust(app, w.0 as u32, proposed))
                    .then_some(LRESULT(1))
            }
            WM_MOVE => {
                app.hide_glance();
                None
            }
            WM_SIZE => {
                app.hide_glance();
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
            settings_access::ACTION => {
                if let Err(e) = settings_access::handle_actions(app) {
                    app.status = e.to_string();
                }
                Some(LRESULT(0))
            }
            WM_PAINT => {
                settings_access::schedule(hwnd, app.settings_open);
                let mut ps = PAINTSTRUCT::default();
                BeginPaint(hwnd, &mut ps);
                if let Err(e) = app.paint() {
                    app.status = format!("GPU rendering error: {e}");
                }
                let _ = EndPaint(hwnd, &ps);
                Some(LRESULT(0))
            }
            WM_SETCURSOR if app.drag_blocked() => {
                let _ = SetCursor(LoadCursorW(None, IDC_NO).ok());
                Some(LRESULT(1))
            }
            WM_SETCURSOR if w.0 == hwnd.0 as usize && l.0 as u16 == HTCLIENT as u16 => {
                let mut p = POINT::default();
                if GetCursorPos(&mut p).is_ok() && ScreenToClient(hwnd, &mut p).as_bool() {
                    let x = p.x as f32 / app.scale;
                    let y = p.y as f32 / app.scale;
                    let hit = app.hit(x, y);
                    if matches!(app.dragging_side, Some(sidebar_resize::DragOrigin::Handle))
                        || (app.dragging_side.is_none()
                            && !app.dragging_panel
                            && app.on_side_handle(x, y))
                    {
                        SetCursor(sidebar_resize::hand_cursor(app.dragging_side.is_some()));
                        return Some(LRESULT(1));
                    }
                    let cursor = if app.dragging_side.is_some()
                        || app.dragging_panel
                        || app.on_side_edge(x, y)
                        || app.on_panel_divider(x, y)
                    {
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
                SetCursor(LoadCursorW(None, IDC_SIZEWE).ok());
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
            WM_LBUTTONDOWN
                if app.on_side_edge(
                    l.0 as i16 as f32 / app.scale,
                    (l.0 >> 16) as i16 as f32 / app.scale,
                ) =>
            {
                app.hide_glance();
                let x = l.0 as i16 as f32 / app.scale;
                let y = (l.0 >> 16) as i16 as f32 / app.scale;
                app.dragging_side = Some(if app.on_side_handle(x, y) {
                    SetCursor(sidebar_resize::hand_cursor(true));
                    sidebar_resize::DragOrigin::Handle
                } else {
                    SetCursor(LoadCursorW(None, IDC_SIZEWE).ok());
                    sidebar_resize::DragOrigin::Edge
                });
                SetCapture(hwnd);
                app.invalidate();
                Some(LRESULT(0))
            }
            WM_MOUSEMOVE if app.dragging_side.is_some() => {
                let width = app.distance_from_column_edge(l.0 as i16 as f32 / app.scale);
                let width =
                    sidebar_resize::drag_width(width, app.preferences.side_width, app.edge_mode());
                if width == app.preferences.side_width {
                    return Some(LRESULT(0));
                }
                app.preferences.side_width = width;
                app.reveal_active();
                app.layout();
                app.invalidate();
                Some(LRESULT(0))
            }
            WM_LBUTTONUP if app.dragging_side.is_some() => {
                app.dragging_side = None;
                let _ = ReleaseCapture();
                let mut p = POINT::default();
                if GetCursorPos(&mut p).is_ok() && WindowFromPoint(p) == hwnd {
                    let _ = PostMessageW(
                        Some(hwnd),
                        WM_SETCURSOR,
                        WPARAM(hwnd.0 as usize),
                        LPARAM(HTCLIENT as isize),
                    );
                }
                app.track_side_handle(
                    l.0 as i16 as f32 / app.scale,
                    (l.0 >> 16) as i16 as f32 / app.scale,
                );
                app.invalidate();
                Some(LRESULT(0))
            }
            WM_CAPTURECHANGED if app.dragging_side.is_some() => {
                app.dragging_side = None;
                app.track_side_handle(-1., -1.);
                app.invalidate();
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
            WM_LBUTTONDOWN
                if app.settings_open
                    && app.hit(
                        l.0 as i16 as f32 / app.scale,
                        (l.0 >> 16) as i16 as f32 / app.scale,
                    ) == 9821 =>
            {
                app.begin_settings_preview();
                Some(LRESULT(0))
            }
            WM_LBUTTONUP | WM_CAPTURECHANGED | WM_CANCELMODE | WM_KEYUP
                if app.settings_search.previewing =>
            {
                app.settings_search.previewing = false;
                app.settings_open = true;
                if GetCapture() == hwnd {
                    let _ = ReleaseCapture();
                }
                app.layout();
                app.invalidate();
                Some(LRESULT(0))
            }
            WM_LBUTTONDOWN if app.begin_intensity_drag(l) => Some(LRESULT(0)),
            WM_MOUSEMOVE if app.intensity_drag.is_some() => {
                app.move_intensity_drag(l);
                Some(LRESULT(0))
            }
            WM_LBUTTONUP if app.intensity_drag.is_some() => {
                app.move_intensity_drag(l);
                let (_, _, value) = app.intensity_drag.take().unwrap();
                let _ = ReleaseCapture();
                if let Err(e) = app.commit_intensity(value) {
                    app.invalidate();
                    app.status = format!("{e}");
                }
                Some(LRESULT(0))
            }
            WM_CAPTURECHANGED | WM_CANCELMODE | WM_KEYDOWN
                if app.intensity_drag.is_some()
                    && (msg != WM_KEYDOWN || w.0 == VK_ESCAPE.0 as usize) =>
            {
                app.intensity_drag = None;
                if GetCapture() == hwnd {
                    let _ = ReleaseCapture();
                }
                app.invalidate();
                Some(LRESULT(0))
            }
            WM_KEYDOWN
                if w.0 == VK_ESCAPE.0 as usize
                    && !app.tab_drag_capturing()
                    && !app.selected_tabs.is_empty()
                    && !app.field_open
                    && !app.settings_open =>
            {
                app.selected_tabs.clear();
                app.invalidate();
                Some(LRESULT(0))
            }
            WM_LBUTTONDOWN if app.begin_detach_trial(l) => Some(LRESULT(0)),
            WM_LBUTTONUP if app.detach_trial.take().is_some() => {
                let _ = ReleaseCapture();
                app.invalidate();
                Some(LRESULT(0))
            }
            WM_KEYDOWN if w.0 == VK_ESCAPE.0 as usize && app.detach_trial.is_some() => {
                app.detach_trial = None;
                let _ = ReleaseCapture();
                app.invalidate();
                Some(LRESULT(0))
            }
            WM_LBUTTONDOWN => {
                app.clear_close_undo();
                app.hide_glance();
                let hit = app.hit(
                    l.0 as i16 as f32 / app.scale,
                    (l.0 >> 16) as i16 as f32 / app.scale,
                );
                if app.settings_open && matches!(hit, 2 | 25 | 3000..=4999 | 9300..=9308 | settings_choices::FIRST..=settings_choices::LAST) {
                    let _ = SetFocus(Some(hwnd));
                    app.settings_focus = hit;
                } else {
                    app.settings_focus = -1;
                }
                if hit >= 0 && !app.control_state(hit).disabled {
                    app.pressed = hit;
                    app.arm_tab_drag(
                        hit,
                        l.0 as i16 as f32 / app.scale,
                        (l.0 >> 16) as i16 as f32 / app.scale,
                    );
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
            WM_KEYDOWN if w.0 == VK_ESCAPE.0 as usize && app.tab_drag_capturing() => {
                app.cancel_drag_viewport();
                app.pressed = -1;
                let _ = ReleaseCapture();
                app.invalidate();
                Some(LRESULT(0))
            }
            WM_CAPTURECHANGED | WM_CANCELMODE => {
                app.detach_trial = None;
                if app.tab_drag_capturing() {
                    app.cancel_drag_viewport();
                    if msg == WM_CANCELMODE && GetCapture() == hwnd {
                        let _ = ReleaseCapture();
                    }
                }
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
            WM_NCMOUSEMOVE if app.preferences.horizontal && w.0 == HTCAPTION as usize => {
                let mut point = POINT {
                    x: l.0 as i16 as i32,
                    y: (l.0 >> 16) as i16 as i32,
                };
                if ScreenToClient(hwnd, &mut point).as_bool() {
                    app.track_strip_hover(point.x as f32 / app.scale, point.y as f32 / app.scale);
                    let _ = TrackMouseEvent(&mut TRACKMOUSEEVENT {
                        cbSize: size_of::<TRACKMOUSEEVENT>() as u32,
                        dwFlags: TME_LEAVE | TME_NONCLIENT,
                        hwndTrack: hwnd,
                        ..Default::default()
                    });
                }
                None
            }
            WM_NCMOUSELEAVE => {
                app.track_strip_hover(-1., -1.);
                None
            }
            WM_MOUSELEAVE => {
                app.track_side_handle(-1., -1.);
                app.track_strip_hover(-1., -1.);
                let _ = KillTimer(Some(hwnd), folder_peek::OPEN);
                app.hover = -1;
                app.hide_glance();
                app.invalidate();
                Some(LRESULT(0))
            }
            WM_MOUSEMOVE if app.detach_trial.is_some() => {
                let x = l.0 as i16 as f32 / app.scale;
                if let Some((start, d)) = &mut app.detach_trial {
                    *d = x - *start;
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
                app.track_side_handle(x, y);
                app.track_footer(x, y);
                app.track_strip_hover(x, y);
                if app.track_tab_drag(x, y) {
                    return Some(LRESULT(0));
                }
                if app.workspace.cycle.visible {
                    app.hover_cycle(x, y);
                    return Some(LRESULT(0));
                }
                let hover = app.hit(x, y);
                app.track_glance(hover, x, y);
                if app.hover != hover {
                    app.schedule_folder_peek(hover);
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
                let dragged = app.finish_tab_drag(x, y).unwrap_or_else(|error| {
                    app.status = error.to_string();
                    true
                });
                let pressed = std::mem::replace(&mut app.pressed, -1);
                if GetCapture() == hwnd {
                    let _ = ReleaseCapture();
                }
                app.invalidate();
                if dragged {
                    app.hover = app.hit(x, y);
                    return Some(LRESULT(0));
                }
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
                if let Err(e) = app.click_with_modifiers(x, y, w.0 & 0x0008 != 0, w.0 & 0x0004 != 0)
                {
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
                if !app.workspace.cycle.ids.is_empty() {
                    let _ = app.finish_cycle(false);
                }
                if app.browser_options.get().auto_float_away {
                    SetTimer(Some(hwnd), floating_video::OCCLUSION_TIMER, 300, None);
                }
                let _ = app.sample_reading(true);
                app.hide_folder_peek();
                app.hide_glance();
                Some(LRESULT(0))
            }
            WM_ACTIVATE => {
                if w.0 & 0xffff != 0 {
                    app.update_state.refresh(&app.library);
                    app.layout();
                    app.invalidate();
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
                    && app.settings_search.active()
                    && point.x as f32 / app.scale > app.left()
                {
                    app.settings_search.travel(if delta < 0 { 1 } else { -1 });
                    app.invalidate();
                    return Some(LRESULT(0));
                }
                if app.settings_open && point.x as f32 / app.scale > app.left() {
                    let slice = app.settings_slice();
                    let end = app.visible_settings().len().saturating_sub(slice.len());
                    let next = slice
                        .start
                        .saturating_add_signed(if delta < 0 { 1 } else { -1 })
                        .min(end);
                    app.set_settings_offset(next);
                    app.invalidate();
                    return Some(LRESULT(0));
                }
                if (!app.preferences.horizontal
                    && app.distance_from_column_edge(point.x as f32 / app.scale) < app.side_width())
                    || (app.preferences.horizontal
                        && point.y as f32 / app.scale < app.base_page_top())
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
                } else if y < 42. && !app.on_side_edge(x, y) && app.hit(x, y) == -1 {
                    HTCAPTION
                } else {
                    HTCLIENT
                };
                Some(LRESULT(hit as isize))
            }
            WM_CTLCOLOREDIT => Some(native_bubbles::edit_color(HDC(w.0 as _))),
            WM_POWERBROADCAST => {
                app.refresh_power();
                None
            }
            WM_TIMER if w.0 == floating_video::OCCLUSION_TIMER => {
                let other = GetForegroundWindow();
                if other == hwnd || !app.browser_options.get().auto_float_away {
                    let _ = KillTimer(Some(hwnd), w.0);
                } else if app.leaving_visible_monitor(other) {
                    let _ = KillTimer(Some(hwnd), w.0);
                    app.float_playing_video();
                }
                Some(LRESULT(0))
            }
            WM_TIMER if w.0 == tab_motion::TIMER => {
                app.tick_tab_motion();
                Some(LRESULT(0))
            }
            WM_TIMER if w.0 == peek::FADE_TIMER => {
                app.tick_peek_backdrop();
                Some(LRESULT(0))
            }
            drop_preview::REPLY | drop_preview::ANCHOR => {
                app.contact_reply(msg, w.0, l);
                Some(LRESULT(0))
            }
            drop_preview::MOVE | drop_preview::LEAVE | drop_preview::RELEASE => {
                app.peer_preview_message(msg, w.0, l);
                Some(LRESULT(0))
            }
            tab_strip::INPUT_CHANGED => {
                app.wrap_control_input(w.0 as u32);
                Some(LRESULT(0))
            }
            WM_MOUSEHOVER => {
                let x = l.0 as i16 as f32 / app.scale;
                let y = (l.0 >> 16) as i16 as f32 / app.scale;
                if let Err(e) = app.footer_hovered(x, y) {
                    app.status = e.to_string();
                }
                Some(LRESULT(0))
            }
            dev_reload::QUERY => Some(LRESULT(app.dev_reload_ready() as isize)),
            footer_menu::COMMAND => {
                if let Err(e) = app.footer_command(HWND(l.0 as _), w.0 & 65535) {
                    app.status = e.to_string();
                }
                Some(LRESULT(0))
            }
            WM_TIMER if w.0 == sidebar_resize::TIMER => {
                app.tick_side_handle();
                Some(LRESULT(0))
            }
            WM_TIMER if w.0 == footer_menu::TIMER => {
                if let Err(e) = app.footer_tick() {
                    app.dismiss_footer();
                    app.status = e.to_string();
                }
                Some(LRESULT(0))
            }
            WM_TIMER if w.0 == settings_search::REVEAL_TIMER => {
                if app
                    .settings_search
                    .revealed
                    .is_none_or(|start| start.elapsed().as_millis() >= 700)
                {
                    app.settings_search.revealed = None;
                    let _ = KillTimer(Some(hwnd), settings_search::REVEAL_TIMER);
                }
                app.invalidate();
                Some(LRESULT(0))
            }
            WM_TIMER if w.0 == tab_strip::TIMER => {
                app.tick_strip_wrap();
                Some(LRESULT(0))
            }
            WM_TIMER if w.0 == drop_preview::TIMER => {
                app.peer_preview_tick();
                Some(LRESULT(0))
            }
            WM_TIMER if w.0 == tab_drag::TIMER => {
                app.tab_drag_tick();
                Some(LRESULT(0))
            }
            WM_TIMER if w.0 == tab_window::TIMER => {
                if let Err(e) = app.poll_departures() {
                    app.status = e.to_string();
                    app.invalidate();
                }
                Some(LRESULT(0))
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
                if w.0 == video_player::NOTICE_TIMER {
                    let _ = KillTimer(Some(hwnd), video_player::NOTICE_TIMER);
                    if app.status.starts_with("Using the site player") {
                        app.status.clear();
                        app.invalidate();
                    }
                    return Some(LRESULT(0));
                }
                if w.0 == video_player::TIMER {
                    if app.video_tick().is_err() {
                        app.end_video(Some("Using the site player."));
                    }
                    return Some(LRESULT(0));
                }
                if w.0 == browser_bookmarks::TIMER {
                    if let Err(e) = app.finish_bookmark_import() {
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
                if w.0 == folder_peek::OPEN || w.0 == folder_peek::WATCH {
                    if let Err(error) = app.tick_folder_peek(w.0) {
                        app.status = error.to_string();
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
                    if app.private_folder.is_none()
                        && app.smoke.is_none()
                        && app.update_state.poll(&app.library)
                    {
                        app.layout();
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
                    let _ = app.glance_tick();
                } else if w.0 == 2 {
                    if app.effects.lens.settle() {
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
                if hit == 6 {
                    if let Err(e) = app.choose_panel_site(x, y) {
                        app.status = e.to_string();
                    }
                    return Some(LRESULT(0));
                }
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
    let args: Vec<String> = std::env::args().collect();
    if let Some(code) = video_decoder::helper(&args) {
        return Ok(code);
    }
    if portable_updates::startup().map_err(|e| Error::new(E_FAIL, e.to_string()))? {
        return Ok(0);
    }
    CoInitializeEx(None, COINIT_APARTMENTTHREADED).ok()?;
    let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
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
    let arrival = if args.get(1).is_some_and(|s| s == "--take-tab") {
        Some(tab_window::Arrival::read()?)
    } else {
        None
    };
    let private = if let Some(name) = arrival.as_ref().and_then(|a| a.private_session.as_deref()) {
        Some(private_window::Directory::shared(name)?)
    } else if session_config.is_some() || smoke.is_none() && args.iter().any(|s| s == "--private") {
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
        hIcon: LoadIconW(Some(instance), PCWSTR(101 as *const u16))?,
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
    if let Some(packet) = &arrival {
        let [left, top, width, height] = packet.bounds;
        SetWindowPos(
            hwnd,
            None,
            left,
            top,
            width,
            height,
            SWP_NOACTIVATE | SWP_NOZORDER,
        )?;
    }
    let (slot, _window_lock) = windows_sync::claim_slot(&folder)?;
    let mut app = App::new(
        hwnd,
        smoke.clone(),
        private.as_ref().map(|dir| dir.path().to_owned()),
    )?;
    if slot == 1
        && args.len() == 1
        && quit::peer_windows(hwnd).is_empty()
        && app.update_state.apply_on_launch(&app.library)
    {
        drop(app);
        let _ = DestroyWindow(hwnd);
        CoUninitialize();
        return Ok(0);
    }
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
    if quick {
        compact_window::create_button(hwnd)?;
    }
    app.window_slot = slot;
    app.arrival = arrival;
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
        if matches!(
            msg.message,
            WM_KEYDOWN | WM_KEYUP | WM_SYSKEYDOWN | WM_SYSKEYUP | WM_KILLFOCUS
        ) {
            APP.with(|slot| {
                if let Ok(app) = slot.try_borrow() {
                    if let Some(app) = app.as_ref() {
                        if app.settings_open || app.workspace.cycle.visible {
                            app.invalidate();
                        }
                        if IsWindowVisible(app.suggestions.list).as_bool() {
                            let _ = InvalidateRect(Some(app.suggestions.list), None, false);
                        }
                    }
                }
            });
        }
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
                        app.folder_input(msg.hwnd);
                        app.hide_glance();
                    }
                }
            });
        }
        if msg.message == WM_INPUT {
            APP.with(|slot| {
                if let Ok(mut state) = slot.try_borrow_mut() {
                    if let Some(app) = state.as_mut() {
                        app.folder_raw_input(&msg);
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
        if video_player::handle_key(&msg) {
            continue;
        }
        if msg.message == WM_KEYDOWN
            && (tab_strip::handle_key(&msg) || update_button::handle_key(&msg))
        {
            continue;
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
                        app.as_mut().map(|app| {
                            app.grid_key(msg.wParam.0 as u32, (msg.lParam.0 & (1 << 30)) != 0)
                                .unwrap_or(false)
                        })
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
                        || (GetKeyState(VK_CONTROL.0 as i32) < 0
                            && msg.wParam.0 != VK_SPACE.0 as usize)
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
                if matches!(action, Action::Fold | Action::Bookmark)
                    && msg.lParam.0 & (1 << 30) != 0
                {
                    continue;
                }
                emit(hwnd, Event::Action(action));
                continue;
            }
        }
        let _ = TranslateMessage(&msg);
        DispatchMessageW(&msg);
    };
    let _ = KillTimer(Some(hwnd), 1);
    APP.with(|a| {
        if let Some(mut app) = a.borrow_mut().take() {
            if let Some((id, _)) = app.arrival_ack.as_ref() {
                app.reject_arrival(*id);
            }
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
