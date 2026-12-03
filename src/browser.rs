use windows::core::{Error, Result};
// All WebView callbacks queue messages; they never borrow the app during a COM call.
use crate::{emit, navigation, Action, Event};
use webview2_com::{Microsoft::Web::WebView2::Win32::*, *};
use windows::{
    core::*,
    Win32::{Foundation::*, UI::Input::KeyboardAndMouse::*},
};

pub(crate) fn with_hint_style(script: &str) -> String {
    let css =
        serde_json::to_string(include_str!("design_system/page-hint.css")).expect("CSS string");
    let mut script = script.replace("BROWSER_HINT_STYLE", &css);
    if script.contains("BROWSER_SELECTION_STYLE") {
        script = script.replace(
            "BROWSER_SELECTION_STYLE",
            &serde_json::json!(include_str!("design_system/element-selection.css")).to_string(),
        );
    }
    if script.contains("BROWSER_KEYCAP_WIDGET") {
        script = script
            .replace("BROWSER_KEYCAP_WIDGET", &crate::keycaps::widget())
            .replace(
                "BROWSER_KEYCAP_STYLE",
                &serde_json::to_string(concat!(
                    include_str!("design_system/keycaps.css"),
                    "\n",
                    include_str!("design_system/tooltip.css")
                ))
                .expect("CSS string"),
            );
    }
    script
}

pub fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(Some(0)).collect()
}
pub unsafe fn take_string(f: impl FnOnce(*mut PWSTR) -> Result<()>) -> Result<String> {
    let mut value = PWSTR::null();
    f(&mut value)?;
    Ok(take_pwstr(value))
}

/// WebView2 requires compatible arguments in every window sharing its data folder.
pub unsafe fn runtime_passkeys(
    folder: &std::path::Path,
    requested: bool,
) -> Result<(bool, std::os::windows::io::OwnedHandle)> {
    use std::{
        hash::{DefaultHasher, Hash, Hasher},
        os::windows::io::FromRawHandle,
    };
    use windows::Win32::System::Threading::{CreateEventW, WaitForSingleObject};
    let mut hash = DefaultHasher::new();
    folder.hash(&mut hash);
    let name = wide(&format!("Local\\Aeris-WebAuthn-{:016x}", hash.finish()));
    let event = CreateEventW(None, true, requested, PCWSTR(name.as_ptr()))?;
    let active = WaitForSingleObject(event, 0) == WAIT_OBJECT_0;
    Ok((
        active,
        std::os::windows::io::OwnedHandle::from_raw_handle(event.0),
    ))
}
pub unsafe fn suppress_passkey_requests(web: &ICoreWebView2) -> Result<()> {
    web.AddScriptToExecuteOnDocumentCreated(
        PCWSTR(wide(include_str!("../target/web/passkey-preference.js")).as_ptr()),
        &AddScriptToExecuteOnDocumentCreatedCompletedHandler::create(Box::new(|status, _| status)),
    )
}
pub unsafe fn environment(hwnd: HWND, folder: &str, motion: bool, passkeys: bool) -> Result<()> {
    let options: ICoreWebView2EnvironmentOptions = CoreWebView2EnvironmentOptions::default().into();
    let mut arguments = String::from(if motion {
        "--enable-smooth-scrolling"
    } else {
        "--disable-smooth-scrolling"
    });
    if std::env::args_os().any(|arg| arg == "--force-prefers-reduced-motion") {
        arguments.push_str(" --force-prefers-reduced-motion");
    }
    if !passkeys {
        arguments.push_str(" --disable-blink-features=WebAuth");
    }
    options.SetAdditionalBrowserArguments(PCWSTR(wide(&arguments).as_ptr()))?;
    options
        .cast::<ICoreWebView2EnvironmentOptions6>()?
        .SetAreBrowserExtensionsEnabled(true)?;
    options.SetLanguage(w!("en-US"))?;
    let folder = wide(folder);
    CreateCoreWebView2EnvironmentWithOptions(
        PCWSTR::null(),
        PCWSTR(folder.as_ptr()),
        &options,
        &CreateCoreWebView2EnvironmentCompletedHandler::create(Box::new(move |result, env| {
            emit(
                hwnd,
                Event::Environment(result.and_then(|_| env.ok_or_else(|| Error::from(E_POINTER)))),
            );
            Ok(())
        })),
    )
}
pub unsafe fn controller(
    hwnd: HWND,
    host: HWND,
    id: u64,
    env: &ICoreWebView2Environment,
    profile: i64,
    private: bool,
) -> Result<()> {
    let name = storage_name(profile, private);
    controller_for_profile(hwnd, host, id, env, name.as_deref(), private)
}

pub(super) fn storage_name(profile: i64, private: bool) -> Option<String> {
    if profile == 1 && !private {
        None
    } else if profile < 0 {
        Some(format!("Space-{}", profile.unsigned_abs()))
    } else {
        Some(format!("Aeris-{profile}"))
    }
}

pub unsafe fn controller_for_profile(
    hwnd: HWND,
    host: HWND,
    id: u64,
    env: &ICoreWebView2Environment,
    profile: Option<&str>,
    private: bool,
) -> Result<()> {
    let handler =
        CreateCoreWebView2ControllerCompletedHandler::create(Box::new(move |result, ctrl| {
            emit(
                hwnd,
                Event::Controller(
                    id,
                    result.and_then(|_| ctrl.ok_or_else(|| Error::from(E_POINTER))),
                ),
            );
            Ok(())
        }));
    create_profile_controller(host, env, profile, private, &handler)
}

pub(super) unsafe fn create_profile_controller(
    host: HWND,
    env: &ICoreWebView2Environment,
    profile: Option<&str>,
    private: bool,
    handler: &ICoreWebView2CreateCoreWebView2ControllerCompletedHandler,
) -> Result<()> {
    let Some(name) = profile else {
        return env.CreateCoreWebView2Controller(host, handler);
    };
    let env = env.cast::<ICoreWebView2Environment10>()?;
    let options = env.CreateCoreWebView2ControllerOptions()?;
    options.SetIsInPrivateModeEnabled(private)?;
    options.SetProfileName(PCWSTR(wide(name).as_ptr()))?;
    env.CreateCoreWebView2ControllerWithOptions(host, &options, handler)
}
pub(crate) struct Protection {
    pub rules: crate::site_protection::Rules,
    pub enabled: std::rc::Rc<std::cell::Cell<bool>>,
}
pub unsafe fn configure(
    hwnd: HWND,
    tab: &crate::Tab,
    ctrl: &ICoreWebView2Controller,
    test_download: Option<std::path::PathBuf>,
    preferences: &crate::preferences::Preferences,
    protection: Protection,
    preview: Option<std::rc::Rc<std::cell::Cell<bool>>>,
) -> Result<ICoreWebView2> {
    let id = tab.id;
    let selected_file = tab.local_file.clone();
    let trusted_document_pending = tab.trusted_document_pending.clone();
    let mut extension_origin = tab.extension_origin.clone();
    let web = ctrl.CoreWebView2()?;
    tab.pin_navigation.take();
    let settings = web.Settings()?;
    tab.page_activity
        .replace(Some(crate::page_activity::Activity::listen(id, &web)?));
    crate::favicon::listen(&web, hwnd, id)?;
    crate::reading_progress::attach(&web, hwnd, id)?;
    web.AddScriptToExecuteOnDocumentCreated(
        PCWSTR(
            wide(&include_str!("../target/web/pip-site.js").replace(
                "SILUNE_FRAME_CSS",
                &serde_json::json!(include_str!("design_system/pip-frame.css")).to_string(),
            ))
            .as_ptr(),
        ),
        &AddScriptToExecuteOnDocumentCreatedCompletedHandler::create(Box::new(|status, _| status)),
    )?;
    web.AddScriptToExecuteOnDocumentCreated(
        PCWSTR(
            wide(
                &crate::spoiler::with_widget(include_str!("../target/web/search-verification.js"))
                    .replace(
                        "SILUNE_VERIFICATION_CSS",
                        &serde_json::json!(include_str!("design_system/verification-card.css"))
                            .to_string(),
                    ),
            )
            .as_ptr(),
        ),
        &AddScriptToExecuteOnDocumentCreatedCompletedHandler::create(Box::new(|status, _| status)),
    )?;
    let intent = crate::popup_intent::Intent::attach(&web)?;
    let profile = tab.profile;
    preferences.input.attach(&web)?;
    settings.SetIsWebMessageEnabled(false)?;
    if let Ok(settings) = settings.cast::<ICoreWebView2Settings4>() {
        settings.SetIsPasswordAutosaveEnabled(preferences.save_passwords)?;
    }
    let mut token = 0;
    let smooth = !preferences.disable_smooth_wheel;
    web.cast::<ICoreWebView2_2>()?.add_DOMContentLoaded(
        &DOMContentLoadedEventHandler::create(Box::new(move |web, _| {
            emit(hwnd, Event::PinDocumentReady(id));
            if let Some(web) = web {
                crate::reading_progress::watch_document(&web)?;
                if smooth {
                    web.ExecuteScript(
                        PCWSTR(wide(include_str!("../target/web/default-scroll.js")).as_ptr()),
                        None,
                    )?;
                }
            }
            Ok(())
        })),
        &mut token,
    )?;
    if crate::test_session::running() {
        web.cast::<ICoreWebView2_4>()?.add_DownloadStarting(
            &DownloadStartingEventHandler::create(Box::new(|_, args| {
                if let Some(args) = args {
                    args.SetCancel(true)?;
                    args.SetHandled(true)?;
                }
                Ok(())
            })),
            &mut token,
        )?;
    }
    let handles_steam = crate::steam_links::attach(&web, hwnd, id)?;
    let last_site_pip = std::cell::Cell::new(None::<std::time::Instant>);
    web.add_NavigationStarting(
        &NavigationStartingEventHandler::create(Box::new(move |sender, args| {
            if let Some(args) = args {
                let url = take_string(|p| args.Uri(p))?;
                // This reserved URL is a signal from an embedded video. Always cancel it
                // before navigation begins; only a verified native PiP may open our player.
                if url == "https://silune.invalid/.well-known/video-window" {
                    args.SetCancel(true)?;
                    if last_site_pip
                        .get()
                        .is_none_or(|when| when.elapsed() >= std::time::Duration::from_millis(200))
                    {
                        last_site_pip.set(Some(std::time::Instant::now()));
                        emit(hwnd, Event::SitePictureInPicture(id));
                    }
                    return Ok(());
                }
                // Some runtime versions expose NavigateToString as a data: URL.
                // Only the pending navigation of our own embedded document may use it.
                let trusted =
                    trusted_document_pending.replace(false) && url.starts_with("data:text/html");
                if !trusted && !crate::test_session::permit_navigation(&url) {
                    args.SetCancel(true)?;
                    return Ok(());
                }
                if crate::steam_links::page_link(&url) {
                    if !handles_steam {
                        args.SetCancel(true)?;
                        let source = sender
                            .as_ref()
                            .and_then(|web| take_string(|p| web.Source(p)).ok())
                            .unwrap_or_default();
                        let mut clicked = BOOL(0);
                        args.IsUserInitiated(&mut clicked)?;
                        if crate::steam_links::clicked_page(&source, &url, clicked.as_bool()) {
                            emit(hwnd, Event::OpenSteam(id, url));
                        }
                    }
                    return Ok(());
                }
                if url.starts_with("aeris-back-swipe://") {
                    args.SetCancel(true)?;
                    emit(hwnd, Event::BackSwipe(id, url));
                } else if crate::desktop_settings::valid_mailto(&url) {
                    let mut initiated = BOOL(0);
                    args.IsUserInitiated(&mut initiated)?;
                    args.SetCancel(true)?;
                    emit(hwnd, Event::Mail(id, url, initiated.as_bool()));
                } else if !trusted
                    && !navigation::allowed(&url)
                    && !selected_file
                        .as_deref()
                        .is_some_and(|file| crate::local_document::matches_file(file, &url))
                    && !extension_origin
                        .as_ref()
                        .is_some_and(|origin| url.starts_with(origin))
                {
                    args.SetCancel(true)?;
                    emit(hwnd, Event::Notice("This link type is unsupported.".into()));
                } else {
                    if url.starts_with("http://") || url.starts_with("https://") {
                        extension_origin = None;
                    }
                    let mut navigation = 0;
                    args.NavigationId(&mut navigation)?;
                    emit(hwnd, Event::Loading(id, navigation, url));
                }
            }
            Ok(())
        })),
        &mut token,
    )?;
    web.add_ContentLoading(
        &ContentLoadingEventHandler::create(Box::new(move |_, args| {
            if let Some(args) = args {
                let mut navigation = 0;
                args.NavigationId(&mut navigation)?;
                emit(hwnd, Event::Content(id, navigation));
            }
            Ok(())
        })),
        &mut token,
    )?;
    web.add_ContainsFullScreenElementChanged(
        &ContainsFullScreenElementChangedEventHandler::create(Box::new(move |web, _| {
            if let Some(web) = web {
                let mut shown = BOOL(0);
                web.ContainsFullScreenElement(&mut shown)?;
                emit(hwnd, Event::FullscreenPage(id, shown.as_bool()));
            }
            Ok(())
        })),
        &mut token,
    )?;
    web.add_HistoryChanged(
        &HistoryChangedEventHandler::create(Box::new(move |_, _| {
            emit(hwnd, Event::BackHistoryChanged(id));
            Ok(())
        })),
        &mut token,
    )?;
    web.add_SourceChanged(
        &SourceChangedEventHandler::create(Box::new(move |web, _| {
            if let Some(web) = web {
                emit(hwnd, Event::Source(id, take_string(|p| web.Source(p))?));
            }
            Ok(())
        })),
        &mut token,
    )?;
    web.add_DocumentTitleChanged(
        &DocumentTitleChangedEventHandler::create(Box::new(move |web, _| {
            if let Some(web) = web {
                emit(
                    hwnd,
                    Event::Title(id, take_string(|p| web.DocumentTitle(p))?),
                );
            }
            Ok(())
        })),
        &mut token,
    )?;
    web.add_NavigationCompleted(
        &NavigationCompletedEventHandler::create(Box::new(move |_, args| {
            if let Some(args) = args {
                let mut success = BOOL(0);
                args.IsSuccess(&mut success)?;
                let mut error = COREWEBVIEW2_WEB_ERROR_STATUS_UNKNOWN;
                args.WebErrorStatus(&mut error)?;
                let mut navigation = 0;
                args.NavigationId(&mut navigation)?;
                emit(
                    hwnd,
                    Event::Loaded(id, navigation, success.as_bool(), error.0),
                );
            }
            Ok(())
        })),
        &mut token,
    )?;
    web.add_NewWindowRequested(
        &NewWindowRequestedEventHandler::create(Box::new(move |sender, args| {
            if let Some(args) = args {
                args.SetHandled(true)?;
                if crate::test_session::running() {
                    return Ok(());
                }
                let url = take_string(|p| args.Uri(p))?;
                let mut user = BOOL(0);
                args.IsUserInitiated(&mut user)?;
                let source = sender
                    .as_ref()
                    .and_then(|w| take_string(|v| w.Source(v)).ok())
                    .unwrap_or_default();
                let original_name = args
                    .cast::<ICoreWebView2NewWindowRequestedEventArgs2>()
                    .and_then(|n| take_string(|p| n.Name(p)))
                    .unwrap_or_default();
                if crate::steam_links::page_link(&url) {
                    let frame_url = args
                        .cast::<ICoreWebView2NewWindowRequestedEventArgs3>()
                        .and_then(|event| event.OriginalSourceFrameInfo())
                        .and_then(|frame| take_string(|out| frame.Source(out)))
                        .unwrap_or(source);
                    if crate::steam_links::clicked_page(&frame_url, &url, user.as_bool()) {
                        emit(hwnd, Event::OpenSteam(id, url));
                    }
                    return Ok(());
                }
                let signed = intent.consume(&original_name);
                let name = signed.unwrap_or(&original_name);
                let trusted_link = signed.is_some();
                if user.as_bool() && url == "about:blank" {
                    let command = match signed {
                        Some("sidebar") => Some(Action::Fold),
                        Some("bookmark") => Some(Action::Bookmark),
                        _ => None,
                    };
                    if let Some(command) = command {
                        emit(hwnd, Event::PageAction(id, command));
                        return Ok(());
                    }
                }
                // This browser command never opens a window. The receiver checks the
                // active tab's one-use nonce before restoring the preceding close.
                if user.as_bool() && url == "about:blank" && name.starts_with("aeris-undo-tab-") {
                    emit(hwnd, Event::UndoClose(id, name.to_owned()));
                    return Ok(());
                }
                if protection.enabled.get()
                    && crate::shield::blocked(&url, &source)
                    && !protection.rules.is_allowed(
                        crate::site_protection::Kind::Ads,
                        profile,
                        id,
                        &source,
                    )
                {
                    return Ok(());
                }
                let internal = source == "about:blank" && url == "about:blank"
                    || url == "about:blank"
                        && name == "aeris-store-add"
                        && crate::crx::store_id(&source).is_some()
                    || url == "about:blank"
                        && name == "aeris-meet-call-controls"
                        && crate::meet_window::allowed(&source);
                if protection.enabled.get()
                    && !internal
                    && !trusted_link
                    && crate::shield::host(&source).is_some()
                    && (!user.as_bool() || !protection.rules.allow_popup(profile, id, &source))
                {
                    return Ok(());
                }
                if user.as_bool() && navigation::allowed(&url) {
                    {
                        if url == "about:blank" && name == "aeris-store-add" {
                            if let Ok(frame) = args
                                .cast::<ICoreWebView2NewWindowRequestedEventArgs3>()
                                .and_then(|a| a.OriginalSourceFrameInfo())
                            {
                                let source = take_string(|p| frame.Source(p))?;
                                if source.starts_with("https://")
                                    && crate::crx::store_id(&source).is_some()
                                {
                                    emit(hwnd, Event::StoreAdd(id, source));
                                }
                            }
                            return Ok(());
                        }
                        if url == "about:blank" {
                            if let Some(key) = name.strip_prefix("silune-archive-restore-") {
                                emit(hwnd, Event::ArchiveRestore(id, key.to_owned()));
                                return Ok(());
                            }
                            if let Some(token) = name.strip_prefix("silune-history-remove-") {
                                emit(hwnd, Event::HistoryAction(id, token.to_owned()));
                                return Ok(());
                            }
                            if let Some(action) = name.strip_prefix("aeris-download-") {
                                emit(hwnd, Event::DownloadAction(id, action.to_owned()));
                                return Ok(());
                            }
                            if let Some(key) = crate::welcome::command(name) {
                                emit(hwnd, Event::Welcome(id, key.into()));
                                return Ok(());
                            }
                        }
                        if matches!(name, "aeris-pinned-link" | "aeris-pinned-peek") {
                            emit(
                                hwnd,
                                Event::PinnedLink(id, url, name == "aeris-pinned-peek"),
                            );
                            return Ok(());
                        }
                        if matches!(name, "aeris-link-front" | "aeris-link-behind") {
                            emit(
                                hwnd,
                                Event::PageAction(
                                    id,
                                    Action::SiteLink(id, url, name == "aeris-link-behind", false),
                                ),
                            );
                            return Ok(());
                        }
                        if matches!(name, "aeris-link-peek" | "aeris-link-split") {
                            emit(hwnd, Event::PeekLink(id, url, name == "aeris-link-split"));
                            return Ok(());
                        }
                    }
                }
                if crate::desktop_settings::valid_mailto(&url) {
                    emit(hwnd, Event::Mail(id, url, user.as_bool()));
                    return Ok(());
                }
                if user.as_bool() && navigation::allowed(&url) {
                    let mut sized = BOOL(0);
                    if let Ok(features) = args.WindowFeatures() {
                        let _ = features.HasSize(&mut sized);
                    }
                    if sized.as_bool() {
                        let request = crate::site_popup::Request::new(args)?;
                        emit(hwnd, Event::OpenSitePopup(id, url, request));
                        return Ok(());
                    }
                    let behind = GetKeyState(VK_SHIFT.0 as i32) >= 0
                        && (GetKeyState(VK_CONTROL.0 as i32) < 0
                            || GetKeyState(VK_MBUTTON.0 as i32) < 0);
                    emit(
                        hwnd,
                        Event::PageAction(id, Action::SiteLink(id, url, behind, sized.as_bool())),
                    );
                }
            }
            Ok(())
        })),
        &mut token,
    )?;
    // WebView2 owns the permission prompt and applies the active profile’s origin rules.
    web.add_WindowCloseRequested(
        &WindowCloseRequestedEventHandler::create(Box::new(move |_, _| {
            emit(hwnd, Event::CloseTab(id));
            Ok(())
        })),
        &mut token,
    )?;
    web.add_ProcessFailed(
        &ProcessFailedEventHandler::create(Box::new(move |_, _| {
            emit(
                hwnd,
                Event::Notice(
                    "The browser engine stopped. Close this tab and open a new one.".into(),
                ),
            );
            Ok(())
        })),
        &mut token,
    )?;
    // Production downloads use the shared profile's normal destination and UI.
    // Only the local integration fixture supplies a temporary destination.
    let test_destination_missing = test_download.is_none();
    if let Some(destination) = test_download {
        let web4 = web.cast::<ICoreWebView2_4>()?;
        web4.add_DownloadStarting(
            &DownloadStartingEventHandler::create(Box::new(move |_, args| {
                if let Some(args) = args {
                    let path = wide(&destination.to_string_lossy());
                    args.SetResultFilePath(PCWSTR(path.as_ptr()))?;
                    args.SetHandled(true)?;
                }
                Ok(())
            })),
            &mut token,
        )?;
    }
    if test_destination_missing {
        let input = preferences.input.clone();
        web.cast::<ICoreWebView2_4>()?.add_DownloadStarting(
            &DownloadStartingEventHandler::create(Box::new(move |_, args| {
                if let Some(args) = args.filter(|_| input.ask_download.get()) {
                    let deferral = args.GetDeferral()?;
                    emit(hwnd, Event::PickDownload(args, deferral));
                }
                Ok(())
            })),
            &mut token,
        )?;
    }
    ctrl.add_GotFocus(
        &FocusChangedEventHandler::create(Box::new(move |_, _| {
            emit(hwnd, Event::Focused(id));
            Ok(())
        })),
        &mut token,
    )?;
    ctrl.add_AcceleratorKeyPressed(
        &AcceleratorKeyPressedEventHandler::create(Box::new(move |controller, args| {
            if let Some(args) = args {
                let mut kind = COREWEBVIEW2_KEY_EVENT_KIND_KEY_DOWN;
                args.KeyEventKind(&mut kind)?;
                if kind == COREWEBVIEW2_KEY_EVENT_KIND_KEY_DOWN
                    || kind == COREWEBVIEW2_KEY_EVENT_KIND_SYSTEM_KEY_DOWN
                {
                    let mut key = 0;
                    args.VirtualKey(&mut key)?;
                    if key == VK_F12.0 as u32
                        || (matches!(key, 0x43 | 0x49 | 0x4a)
                            && GetKeyState(VK_CONTROL.0 as i32) < 0
                            && GetKeyState(VK_SHIFT.0 as i32) < 0)
                    {
                        if let Some(web) = controller.and_then(|c| c.CoreWebView2().ok()) {
                            crate::page_activity::opening(id, &web);
                        }
                    }
                    if key == u32::from(b'B') {
                        // When the host leaves B to the document, Chromium must not consume
                        // the chord as its own bookmarks-bar shortcut before DOM keydown.
                        if let Ok(event) =
                            args.cast::<ICoreWebView2AcceleratorKeyPressedEventArgs2>()
                        {
                            event.SetIsBrowserAcceleratorKeyEnabled(false)?;
                        }
                    }
                    if key == VK_ESCAPE.0 as u32
                        && crate::APP.with(|cell| {
                            cell.try_borrow()
                                .ok()
                                .is_some_and(|b| b.as_ref().is_some_and(|app| app.escape_target()))
                        })
                    {
                        args.SetHandled(true)?;
                        let mut status = COREWEBVIEW2_PHYSICAL_KEY_STATUS::default();
                        args.PhysicalKeyStatus(&mut status)?;
                        if !status.WasKeyDown.as_bool() {
                            emit(hwnd, Event::EscapeFullscreen);
                        }
                        return Ok(());
                    }
                    if key == u32::from(b'O')
                        && preview.as_ref().is_some_and(|p| p.get())
                        && GetKeyState(VK_CONTROL.0 as i32) < 0
                        && GetKeyState(VK_MENU.0 as i32) >= 0
                        && GetKeyState(VK_SHIFT.0 as i32) >= 0
                    {
                        args.SetHandled(true)?;
                        emit(hwnd, Event::PeekControl(id, crate::peek::Command::OpenTab));
                        return Ok(());
                    }
                    if preview.as_ref().is_some_and(|p| p.get()) && key == VK_ESCAPE.0 as u32 {
                        args.SetHandled(true)?;
                        emit(hwnd, Event::PeekControl(id, crate::peek::Command::Close));
                        return Ok(());
                    }
                    if let Some(action) = shortcut(key) {
                        // The focused document decides whether Ctrl+B belongs to its editor.
                        let bookmark_hint = matches!(action, Action::Bookmark)
                            && crate::APP.with(|cell| {
                                cell.try_borrow().ok().is_some_and(|state| {
                                    state.as_ref().is_some_and(|app| {
                                        app.pages()
                                            .any(|t| t.id == id && t.url == crate::library::BOOK)
                                    })
                                })
                            });
                        if matches!(action, Action::Fold) || bookmark_hint {
                            return Ok(());
                        }
                        args.SetHandled(true)?;
                        if matches!(action, Action::Bookmark) {
                            let mut status = COREWEBVIEW2_PHYSICAL_KEY_STATUS::default();
                            args.PhysicalKeyStatus(&mut status)?;
                            if status.WasKeyDown.as_bool() {
                                return Ok(());
                            }
                        }
                        emit(hwnd, Event::PageAction(id, action));
                    }
                }
            }
            Ok(())
        })),
        &mut token,
    )?;
    Ok(web)
}
// Leave WebView2's document canvas at its browser default. Transparent light
// pages rely on it for contrast even when the surrounding chrome is dark.
pub unsafe fn theme(web: &ICoreWebView2, dark: bool) -> Result<()> {
    if let Ok(web13) = web.cast::<ICoreWebView2_13>() {
        web13.Profile()?.SetPreferredColorScheme(if dark {
            COREWEBVIEW2_PREFERRED_COLOR_SCHEME_DARK
        } else {
            COREWEBVIEW2_PREFERRED_COLOR_SCHEME_LIGHT
        })?;
    }
    Ok(())
}
pub unsafe fn shortcut(key: u32) -> Option<Action> {
    let ctrl = GetKeyState(VK_CONTROL.0 as i32) < 0;
    let shift = GetKeyState(VK_SHIFT.0 as i32) < 0;
    let alt = GetKeyState(VK_MENU.0 as i32) < 0;
    match (ctrl, alt, key) {
        (false, false, 0x75) if !shift && crate::update_button::available() => {
            Some(Action::FocusUpdate)
        }
        (false, false, 0x75) if crate::tab_strip::available() => Some(Action::FocusTabStrip),
        (true, true, 0x46) if shift => Some(Action::FillVault),
        (true, false, 0x46) if shift => Some(Action::Feedback),
        (true, false, 0x4f) if !shift && crate::COMPACT_WINDOW.get() => Some(Action::KeepCompact),
        (true, false, 0x4f) if !shift => Some(Action::OpenLocalFile),
        (true, true, 0x49) if shift => Some(Action::Developer(
            crate::developer_mode::Command::ToggleSite,
        )),
        (true, false, 0xbb | 0x6b) => Some(Action::Zoom(1)),
        (true, false, 0xbd | 0x6d) => Some(Action::Zoom(-1)),
        (true, false, 0x30 | 0x60) => Some(Action::Zoom(0)),
        (true, false, 0x48) if shift => Some(Action::HideElement),
        (true, false, 0x55) if shift => Some(Action::ManageHidden),
        (false, false, 0x7a) => Some(Action::Fullscreen),
        (true, false, 0x51) if !shift => Some(Action::Quit),
        (true, false, 0x4b) if shift => Some(Action::SwitchTabs),
        (true, false, 0x4b) => Some(Action::Search),
        (true, false, 0x45) if shift => Some(Action::ExtensionActions),
        (true, false, 0x46) => Some(Action::Find(crate::find::Command::Open)),
        (false, false, 0x72) => Some(Action::Find(if shift {
            crate::find::Command::Previous
        } else {
            crate::find::Command::Next
        })),
        (true, _, 0x4c) => Some(Action::AddressLine),
        (true, false, 0x54) if shift => Some(Action::ReopenTab),
        (true, _, 0x54) => Some(Action::New(navigation::HOME.into())),
        (true, _, 0x57) if shift => Some(Action::CloseWindow),
        (true, _, 0x57) => Some(Action::Close),
        (true, false, 0x52) if shift => Some(Action::Reader),
        (true, _, 0x52) | (_, _, 0x74) => Some(Action::Reload),
        (true, _, 9) => Some(Action::Cycle(if shift { -1 } else { 1 })),
        (true, true, 0x31..=0x39) => Some(Action::NumberedSpace((key - 0x31) as usize)),
        (true, _, 0x31..=0x39) => Some(Action::NumberedTab((key - 0x31) as usize)),
        (_, true, 0x25) => Some(Action::Back),
        (_, true, 0x27) => Some(Action::Forward),
        (true, false, 0x42) if shift => Some(Action::Bookmark),
        (true, false, 0x42) => Some(Action::Fold),
        (true, false, 0x4f) if shift => Some(Action::New(crate::library::BOOK.into())),
        (true, false, 0x50) if shift => Some(Action::PictureInPicture),
        (true, true, 0x50) => Some(Action::Panel),
        (true, true, 0x4e) => Some(Action::Split),
        (true, false, 0x4e) if shift => Some(Action::NewPrivateWindow),
        (true, false, 0x4e) => Some(Action::NewWindow),
        (true, _, 0x4a) => Some(Action::Downloads),
        (true, _, 0x59) => Some(Action::New(crate::library::HIST.into())),
        (true, _, 0x47) => Some(Action::Material),
        (true, _, 0xbc) => Some(Action::Settings),
        (true, false, 0x53) if shift => Some(Action::Orientation),
        _ => None,
    }
}
