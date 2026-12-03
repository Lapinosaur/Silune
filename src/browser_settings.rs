use crate::*;
use rusqlite::Connection;
use webview2_com::{
    ClearBrowsingDataCompletedHandler, GetNonDefaultPermissionSettingsCompletedHandler,
    PermissionRequestedEventHandler, SetPermissionStateCompletedHandler,
};

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Item {
    HttpsFirst,
    EngineSuggest,
    TopSuggestion,
    Passkeys,
    Gpc,
    ClickIds,
    BrowserBookmarks,
    ICloudBookmarks,
    MeetWindow,
    SitePopups,
    AutoFloat,
    EscapeTwice,
    SeparateFullscreen,
    MediaClick,
    VideoKeys,
    CopyOnly,
    Tracking,
    Notifications,
    SavedPermissions,
    ResetPermissions,
    ClearHistory,
    ClearCookies,
    ClearCache,
    ReaderTheme,
    AlwaysTranslate,
    Language,
    Translate,
    ExtensionSites,
    SiteShortcuts,
    Capture,
    DefaultZoom,
    ClearPasswords,
    ExtensionActions,
    Store,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Policy {
    pub https_first: bool,
    pub suggest: bool,
    pub top_suggestion: bool,
    pub passkeys: bool,
    pub gpc: bool,
    pub click_ids: bool,
    pub meet_window: bool,
    pub site_popups: bool,
    pub auto_float: bool,
    pub auto_float_away: bool,
    pub escape_twice: bool,
    pub separate_fullscreen: bool,
    pub wait_video: bool,
    pub video_keys: bool,
    pub copy_only: bool,
    pub tracking: bool,
    pub notifications: bool,
    pub reader_theme: bool,
    pub translate_mask: i32,
    pub language: usize,
    pub zoom: i32,
}
impl Default for Policy {
    fn default() -> Self {
        Self {
            https_first: false,
            suggest: false,
            top_suggestion: false,
            passkeys: true,
            gpc: true,
            click_ids: true,
            meet_window: false,
            site_popups: true,
            auto_float: false,
            auto_float_away: false,
            escape_twice: false,
            separate_fullscreen: false,
            wait_video: false,
            video_keys: true,
            copy_only: false,
            tracking: true,
            notifications: true,
            reader_theme: true,
            translate_mask: 0,
            language: 0,
            zoom: 100,
        }
    }
}
pub fn private_passkey_preference() -> bool {
    let Some(base) = std::env::var_os("LOCALAPPDATA") else {
        return true;
    };
    let path = std::path::PathBuf::from(base)
        .join("AerisPrototype")
        .join("library.sqlite");
    Connection::open_with_flags(path, rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY)
        .and_then(|db| {
            db.query_row(
                "SELECT value FROM browser_options WHERE name='passkeys'",
                [],
                |row| row.get::<_, bool>(0),
            )
        })
        .unwrap_or(true)
}

impl Policy {
    pub fn load(db: &Connection) -> rusqlite::Result<Self> {
        let mut policy = Self::default();
        let mut statement = db.prepare("SELECT name,value FROM browser_options")?;
        let mut rows = statement.query([])?;
        while let Some(row) = rows.next()? {
            let key: String = row.get(0)?;
            let value: i32 = row.get(1)?;
            match key.as_str() {
                "https_first" => policy.https_first = value != 0,
                "suggest" => policy.suggest = value != 0,
                "top_suggestion" => policy.top_suggestion = value != 0,
                "passkeys" => policy.passkeys = value != 0,
                "gpc" => policy.gpc = value != 0,
                "click_ids" => policy.click_ids = value != 0,
                "escape_twice" => policy.escape_twice = value != 0,
                "separate_fullscreen" => policy.separate_fullscreen = value != 0,
                "meet_window" => policy.meet_window = value != 0,
                "site_popups" => policy.site_popups = value != 0,
                "auto_float" => {
                    policy.auto_float = value != 0;
                    policy.auto_float_away = value == 1;
                }
                "wait_video" => policy.wait_video = value != 0,
                "video_keys" => policy.video_keys = value != 0,
                "copy_only" => policy.copy_only = value != 0,
                "tracking" => policy.tracking = value != 0,
                "notifications" => policy.notifications = value != 0,
                "reader_theme" => policy.reader_theme = value != 0,
                "translate_mask" => policy.translate_mask = value,
                "language" => {
                    policy.language = usize::try_from(value)
                        .unwrap_or(0)
                        .min(crate::translation::LANGUAGES.len() - 1)
                }
                "zoom" => policy.zoom = value.clamp(25, 300),
                _ => {}
            }
        }
        Ok(policy)
    }
}

// Keep the original escaping, parameter order, campaign tags and fragment. Re-encoding a
// whole query can change what the server receives, even for a parameter we did not remove.
fn without_click_ids(url: &str) -> Option<String> {
    let (base, fragment) = url
        .split_once('#')
        .map_or((url, None), |(a, b)| (a, Some(b)));
    let (root, query) = base.split_once('?')?;
    let mut changed = false;
    let keep: Vec<_> = query
        .split('&')
        .filter(|part| {
            let key = part.split('=').next().unwrap_or("");
            let remove = [
                "gclid", "dclid", "fbclid", "msclkid", "twclid", "ttclid", "gbraid", "wbraid",
            ]
            .iter()
            .any(|id| key.eq_ignore_ascii_case(id));
            changed |= remove;
            !remove
        })
        .collect();
    if !changed {
        return None;
    }
    let mut result = root.to_owned();
    if !keep.is_empty() {
        result.push('?');
        result.push_str(&keep.join("&"));
    }
    if let Some(f) = fragment {
        result.push('#');
        result.push_str(f);
    }
    Some(result)
}
unsafe fn attach_privacy(
    web: &ICoreWebView2,
    env: &ICoreWebView2Environment,
    policy: Rc<Cell<Policy>>,
    private: bool,
) -> Result<()> {
    for filter in [w!("http://*"), w!("https://*")] {
        web.cast::<ICoreWebView2_22>()?
            .AddWebResourceRequestedFilterWithRequestSourceKinds(
                filter,
                COREWEBVIEW2_WEB_RESOURCE_CONTEXT_ALL,
                COREWEBVIEW2_WEB_RESOURCE_REQUEST_SOURCE_KINDS_ALL,
            )?;
    }
    let attempts = crate::https_first::Attempts::listen(web)?;
    let env = env.clone();
    web.add_WebResourceRequested(
        &webview2_com::WebResourceRequestedEventHandler::create(Box::new(move |sender, args| {
            let Some(args) = args else { return Ok(()) };
            let p = policy.get();
            if !private && !p.gpc && !p.click_ids && !p.https_first {
                return Ok(());
            }
            let request = args.Request()?;
            if private || p.gpc {
                request.Headers()?.SetHeader(w!("Sec-GPC"), w!("1"))?;
            }
            if private || p.click_ids || p.https_first {
                let mut context = COREWEBVIEW2_WEB_RESOURCE_CONTEXT_ALL;
                args.ResourceContext(&mut context)?;
                if context == COREWEBVIEW2_WEB_RESOURCE_CONTEXT_DOCUMENT
                    && browser::take_string(|out| request.Method(out))? == "GET"
                {
                    let url = browser::take_string(|out| request.Uri(out))?;
                    let clean = (private || p.click_ids)
                        .then(|| without_click_ids(&url))
                        .flatten();
                    let target = clean.or_else(|| {
                        p.https_first
                            .then(|| {
                                sender
                                    .as_ref()
                                    .and_then(|web| attempts.borrow_mut().redirect(&url, web))
                            })
                            .flatten()
                    });
                    if let Some(clean) = target {
                        let headers =
                            wide(&format!("Location: {clean}\r\nCache-Control: no-store"));
                        args.SetResponse(&env.CreateWebResourceResponse(
                            None,
                            307,
                            w!("Temporary Redirect"),
                            PCWSTR(headers.as_ptr()),
                        )?)?;
                    }
                }
            }
            Ok(())
        })),
        &mut 0,
    )
}

#[derive(Default)]
pub struct MediaRegistration {
    token: Rc<RefCell<Option<String>>>,
    generation: Rc<Cell<u64>>,
}
impl MediaRegistration {
    pub unsafe fn apply(&self, web: &ICoreWebView2, policy: Policy) -> Result<()> {
        let source = include_str!("../target/web/media-settings.js")
            .replace(
                "WAIT_FOR_CLICK",
                if policy.wait_video { "true" } else { "false" },
            )
            .replace(
                "VIDEO_KEYS",
                if policy.video_keys { "true" } else { "false" },
            );
        let source = wide(&source);
        let next = self.generation.get().wrapping_add(1);
        self.generation.set(next);
        let generation = self.generation.clone();
        let current = self.token.clone();
        let target = web.clone();
        web.AddScriptToExecuteOnDocumentCreated(
            PCWSTR(source.as_ptr()),
            &webview2_com::AddScriptToExecuteOnDocumentCreatedCompletedHandler::create(Box::new(
                move |status, id| {
                    status?;
                    if generation.get() != next {
                        target
                            .RemoveScriptToExecuteOnDocumentCreated(PCWSTR(wide(&id).as_ptr()))?;
                    } else if let Some(previous) = current.replace(Some(id)) {
                        target.RemoveScriptToExecuteOnDocumentCreated(PCWSTR(
                            wide(&previous).as_ptr(),
                        ))?;
                    }
                    Ok(())
                },
            )),
        )?;
        web.ExecuteScript(PCWSTR(source.as_ptr()), None)
    }
}

unsafe fn set_tracking(web: &ICoreWebView2, enabled: bool) -> Result<()> {
    web.cast::<ICoreWebView2_13>()?
        .Profile()?
        .cast::<ICoreWebView2Profile3>()?
        .SetPreferredTrackingPreventionLevel(if enabled {
            COREWEBVIEW2_TRACKING_PREVENTION_LEVEL_BALANCED
        } else {
            COREWEBVIEW2_TRACKING_PREVENTION_LEVEL_NONE
        })
}

pub unsafe fn attach(
    web: &ICoreWebView2,
    env: &ICoreWebView2Environment,
    policy: Rc<Cell<Policy>>,
    private: bool,
) -> Result<()> {
    attach_privacy(web, env, policy.clone(), private)?;
    set_tracking(web, private || policy.get().tracking)?;
    let mut token = 0;
    web.add_PermissionRequested(
        &PermissionRequestedEventHandler::create(Box::new(move |_, args| {
            if let Some(args) = args {
                let mut kind = COREWEBVIEW2_PERMISSION_KIND_UNKNOWN_PERMISSION;
                args.PermissionKind(&mut kind)?;
                if !policy.get().notifications && kind == COREWEBVIEW2_PERMISSION_KIND_NOTIFICATIONS
                {
                    args.cast::<ICoreWebView2PermissionRequestedEventArgs3>()?
                        .SetSavesInProfile(false)?;
                    args.SetState(COREWEBVIEW2_PERMISSION_STATE_DENY)?;
                }
            }
            Ok(())
        })),
        &mut token,
    )
}
impl App {
    pub(crate) unsafe fn sync_browser_options(&self) -> Result<()> {
        let policy = Policy::load(&self.library).map_err(spaces::database_error)?;
        let previous = self.browser_options.get();
        if previous == policy {
            return Ok(());
        }
        self.browser_options.set(policy);
        let result = (|| -> Result<()> {
            for tab in self.pages() {
                let Some(web) = &tab.web else { continue };
                if previous.wait_video != policy.wait_video
                    || previous.video_keys != policy.video_keys
                {
                    tab.media_registration.apply(web, policy)?;
                }
                if previous.meet_window != policy.meet_window
                    || previous.site_popups != policy.site_popups
                {
                    meet_window::apply(web, policy.meet_window && policy.site_popups)?;
                }
                if previous.tracking != policy.tracking {
                    set_tracking(web, policy.tracking || self.private_folder.is_some())?;
                }
                if previous.zoom != policy.zoom {
                    self.restore_zoom(tab)?;
                }
                if previous.reader_theme != policy.reader_theme {
                    let update = if policy.reader_theme {
                        w!("document.querySelector('dialog[data-aeris-reader] > div')?.removeAttribute('data-office-look')")
                    } else {
                        w!("document.querySelector('dialog[data-aeris-reader] > div')?.setAttribute('data-office-look','light')")
                    };
                    web.ExecuteScript(update, None)?;
                }
            }
            Ok(())
        })();
        if let Err(error) = result {
            self.browser_options.set(previous);
            return Err(error);
        }
        self.invalidate();
        Ok(())
    }

    unsafe fn persist_browser_option(&self, key: &str, value: i32) -> Result<()> {
        self.library.execute("INSERT INTO browser_options(name,value) VALUES(?,?) ON CONFLICT(name) DO UPDATE SET value=excluded.value",rusqlite::params![key,value]).map_err(spaces::database_error)?;
        self.sync_browser_options()
    }

    unsafe fn forget_permissions(&self) -> Result<()> {
        let profile = self.profile()?.cast::<ICoreWebView2Profile4>()?;
        let owned = profile.clone();
        let hwnd = self.hwnd;
        profile.GetNonDefaultPermissionSettings(
            &GetNonDefaultPermissionSettingsCompletedHandler::create(Box::new(
                move |status, list| {
                    let result = (|| -> Result<()> {
                        status?;
                        let list = list.ok_or_else(|| Error::from(E_POINTER))?;
                        let mut count = 0;
                        list.Count(&mut count)?;
                        for index in 0..count {
                            let item = list.GetValueAtIndex(index)?;
                            let site = browser::take_string(|p| item.PermissionOrigin(p))?;
                            let mut kind = COREWEBVIEW2_PERMISSION_KIND_UNKNOWN_PERMISSION;
                            item.PermissionKind(&mut kind)?;
                            owned.SetPermissionState(
                                kind,
                                PCWSTR(wide(&site).as_ptr()),
                                COREWEBVIEW2_PERMISSION_STATE_DEFAULT,
                                &SetPermissionStateCompletedHandler::create(Box::new(
                                    move |status| {
                                        if let Err(error) = status {
                                            emit(
                                                hwnd,
                                                Event::Notice(format!(
                                                    "Could not reset a site permission: {error}"
                                                )),
                                            );
                                        }
                                        Ok(())
                                    },
                                )),
                            )?;
                        }
                        Ok(())
                    })();
                    if let Err(error) = result {
                        emit(
                            hwnd,
                            Event::Notice(format!("Could not reset site permissions: {error}")),
                        );
                    }
                    Ok(())
                },
            )),
        )
    }
}

impl Item {
    pub fn label(self) -> &'static str {
        match self {
            Self::HttpsFirst => "Try HTTPS first",
            Self::EngineSuggest => "Suggestions from your search engine",
            Self::TopSuggestion => "Return takes the top suggestion",
            Self::Passkeys => "Offer passkeys after browser restart",
            Self::Gpc => "Tell sites not to sell or share your data",
            Self::ClickIds => "Remove click trackers from links",
            Self::EscapeTwice => "Press Esc twice to leave full screen",
            Self::SeparateFullscreen => "Keep the browser available during full screen",
            Self::BrowserBookmarks => "Import Chrome or Edge bookmarks",
            Self::ICloudBookmarks => "Import iCloud bookmarks from a browser",
            Self::MeetWindow => "Use a floating window for Google Meet call controls",
            Self::SitePopups => "Open sized pop-ups in small windows",
            Self::AutoFloat => "Float the video on its own",
            Self::MediaClick => "Videos wait for a click",
            Self::VideoKeys => "Space and arrow keys control videos",
            Self::CopyOnly => "Copy captures only",
            Self::Tracking => "Stop trackers following you between sites",
            Self::Notifications => "Let sites ask to send notifications",
            Self::SavedPermissions => "Saved site permissions",
            Self::ResetPermissions => "Reset saved site permissions",
            Self::ClearHistory => "Browsing history",
            Self::ClearCookies => "Cookies and site data",
            Self::ClearCache => "Cached files",
            Self::ReaderTheme => "Reading mode follows light and dark",
            Self::AlwaysTranslate => "Always translate these languages",
            Self::Language => "Translation language",
            Self::Translate => "Translate page or restore original",
            Self::ExtensionSites => "Where an extension runs",
            Self::SiteShortcuts => "Site shortcuts",
            Self::Capture => "Capture pages",
            Self::DefaultZoom => "Default page zoom",
            Self::ClearPasswords => "Clear saved passwords",
            Self::ExtensionActions => "Open an extension action",
            Self::Store => "Install from the Chrome Web Store",
        }
    }
    pub fn value(self, app: &App) -> components::Value {
        use components::Value::*;
        let p = app.browser_options.get();
        match self {
            Self::HttpsFirst => Toggle(p.https_first),
            Self::EngineSuggest => Toggle(p.suggest && app.private_folder.is_none()),
            Self::TopSuggestion => Toggle(p.top_suggestion && app.private_folder.is_none()),
            Self::Passkeys => Toggle(if app.private_folder.is_some() {
                app.runtime_passkeys
            } else {
                p.passkeys
            }),
            Self::Gpc => Toggle(p.gpc || app.private_folder.is_some()),
            Self::ClickIds => Toggle(p.click_ids || app.private_folder.is_some()),
            Self::EscapeTwice => Toggle(p.escape_twice),
            Self::SeparateFullscreen => Toggle(p.separate_fullscreen),
            Self::BrowserBookmarks | Self::ICloudBookmarks => Text("Import…".into()),
            Self::MeetWindow => Toggle(p.meet_window),
            Self::SitePopups => Toggle(p.site_popups),
            Self::AutoFloat => Text(
                if !p.auto_float {
                    "Never"
                } else if p.auto_float_away {
                    "Tabs or apps"
                } else {
                    "Switching tabs"
                }
                .into(),
            ),
            Self::MediaClick => Toggle(p.wait_video),
            Self::VideoKeys => Toggle(p.video_keys),
            Self::CopyOnly => Toggle(p.copy_only),
            Self::Tracking => Toggle(p.tracking || app.private_folder.is_some()),
            Self::Notifications => Toggle(p.notifications),
            Self::ReaderTheme => Toggle(p.reader_theme),
            Self::AlwaysTranslate => Text(format!("{} selected", p.translate_mask.count_ones())),
            Self::Language => Text(crate::translation::LANGUAGES[p.language].0.into()),
            Self::Translate => Text("Translate →".into()),
            Self::ExtensionSites => Text("Manage…".into()),
            Self::SiteShortcuts => Text("Manage…".into()),
            Self::Capture => Text("Capture…".into()),
            Self::DefaultZoom => Text(format!("{}%", p.zoom)),
            Self::ClearHistory | Self::ClearCookies | Self::ClearCache | Self::ClearPasswords => {
                Text("Clear…".into())
            }
            Self::SavedPermissions => Text("Manage…".into()),
            Self::ResetPermissions => Text("Reset…".into()),
            Self::ExtensionActions => Text("Choose…".into()),
            Self::Store => Text("Install…".into()),
        }
    }
    pub fn enabled(self, app: &App) -> bool {
        match self {
            Self::MeetWindow => app.browser_options.get().site_popups,
            Self::BrowserBookmarks | Self::ICloudBookmarks => {
                app.private_folder.is_none() && app.bookmark_import.is_none()
            }
            Self::Passkeys
            | Self::EngineSuggest
            | Self::TopSuggestion
            | Self::Tracking
            | Self::ClickIds
            | Self::Gpc => app.private_folder.is_none(),
            Self::ExtensionSites => !app.extensions.is_empty(),
            Self::ExtensionActions => app.extensions.iter().any(|e| e.enabled),
            Self::Store => !app.package_busy() && app.current().is_some_and(|t| t.web.is_some()),
            Self::Translate
            | Self::Capture
            | Self::SavedPermissions
            | Self::ResetPermissions
            | Self::ClearPasswords
            | Self::ClearHistory
            | Self::ClearCookies
            | Self::ClearCache => app.current().is_some_and(|t| t.web.is_some()),
            _ => true,
        }
    }
    pub unsafe fn activate(self, app: &mut App, x: f32, y: f32) -> Result<()> {
        if !self.enabled(app) {
            return Ok(());
        }
        let p = app.browser_options.get();
        match self {
            Self::HttpsFirst => {
                app.persist_browser_option("https_first", i32::from(!p.https_first))
            }
            Self::EngineSuggest => app.persist_browser_option("suggest", i32::from(!p.suggest)),
            Self::TopSuggestion => {
                app.persist_browser_option("top_suggestion", i32::from(!p.top_suggestion))
            }
            Self::Passkeys => app.persist_browser_option("passkeys", i32::from(!p.passkeys)),
            Self::Gpc => app.persist_browser_option("gpc", i32::from(!p.gpc)),
            Self::ClickIds => app.persist_browser_option("click_ids", i32::from(!p.click_ids)),
            Self::EscapeTwice => {
                app.persist_browser_option("escape_twice", i32::from(!p.escape_twice))
            }
            Self::SeparateFullscreen => {
                app.persist_browser_option("separate_fullscreen", i32::from(!p.separate_fullscreen))
            }
            Self::BrowserBookmarks => {
                app.import_browser_bookmarks(x, y, browser_bookmarks::SourceKind::Browser)
            }
            Self::ICloudBookmarks => {
                app.import_browser_bookmarks(x, y, browser_bookmarks::SourceKind::ICloud)
            }
            Self::MeetWindow => {
                app.persist_browser_option("meet_window", i32::from(!p.meet_window))
            }
            Self::SitePopups => {
                app.persist_browser_option("site_popups", i32::from(!p.site_popups))
            }
            Self::AutoFloat => {
                let options = ["Never", "Switching tabs", "Tabs or apps"];
                let current = if !p.auto_float {
                    0
                } else if p.auto_float_away {
                    2
                } else {
                    1
                };
                if let Some(i) = app.choose(x, y, options.into_iter(), options[current])? {
                    app.persist_browser_option("auto_float", [0, 2, 1][i])?;
                }
                Ok(())
            }
            Self::MediaClick => app.persist_browser_option("wait_video", i32::from(!p.wait_video)),
            Self::VideoKeys => app.persist_browser_option("video_keys", i32::from(!p.video_keys)),
            Self::CopyOnly => app.persist_browser_option("copy_only", i32::from(!p.copy_only)),
            Self::Tracking => app.persist_browser_option("tracking", i32::from(!p.tracking)),
            Self::Notifications => {
                app.persist_browser_option("notifications", i32::from(!p.notifications))
            }
            Self::ReaderTheme => {
                app.persist_browser_option("reader_theme", i32::from(!p.reader_theme))
            }
            Self::Translate => app.translate_page(),
            Self::AlwaysTranslate => app.translation_rules(x, y),
            Self::Language => {
                let langs = crate::translation::LANGUAGES;
                if let Some(which) =
                    app.choose(x, y, langs.iter().map(|l| l.0), langs[p.language].0)?
                {
                    app.persist_browser_option("language", which as i32)?;
                }
                Ok(())
            }
            Self::ExtensionSites => app.extension_access_menu(x, y),
            Self::SiteShortcuts => app.keyword_menu(x, y),
            Self::Capture => app.capture_page(x, y),
            Self::DefaultZoom => {
                let levels: Vec<_> = (50..=300).step_by(5).collect();
                let names: Vec<_> = levels.iter().map(|v| format!("{v}%")).collect();
                if let Some(index) = app.choose(
                    x,
                    y,
                    names.iter().map(String::as_str),
                    &format!("{}%", p.zoom),
                )? {
                    app.persist_browser_option("zoom", levels[index])?;
                }
                Ok(())
            }
            Self::SavedPermissions => app.saved_permissions(x, y),
            Self::Store => app.ask_name(
                NameTarget::StoreExtension,
                "Paste a Chrome Web Store link or extension ID",
            ),
            Self::ExtensionActions => app.extension_actions_at(x, y),
            Self::ClearHistory => app.confirm_clear_profile_data(0),
            Self::ClearCookies => app.confirm_clear_profile_data(1),
            Self::ClearCache => app.confirm_clear_profile_data(2),
            Self::ClearPasswords | Self::ResetPermissions => {
                let prompt = if self == Self::ClearPasswords {
                    "Delete all saved passwords for these browser sign-ins?"
                } else {
                    "Reset all saved site permission decisions for these browser sign-ins? Sites can ask again."
                };
                if MessageBoxW(
                    Some(app.hwnd),
                    PCWSTR(wide(prompt).as_ptr()),
                    PCWSTR(wide(self.label()).as_ptr()),
                    MB_YESNO | MB_DEFBUTTON2,
                ) != IDYES
                {
                    return Ok(());
                }
                if self == Self::ResetPermissions {
                    return app.forget_permissions();
                }
                let hwnd = app.hwnd;
                app.profile()?
                    .cast::<ICoreWebView2Profile2>()?
                    .ClearBrowsingData(
                        COREWEBVIEW2_BROWSING_DATA_KINDS_PASSWORD_AUTOSAVE,
                        &ClearBrowsingDataCompletedHandler::create(Box::new(move |status| {
                            emit(
                                hwnd,
                                Event::Notice(match status {
                                    Ok(()) => "Saved passwords cleared.".into(),
                                    Err(error) => {
                                        format!("Could not clear saved passwords: {error}")
                                    }
                                }),
                            );
                            Ok(())
                        })),
                    )
            }
        }
    }
}
