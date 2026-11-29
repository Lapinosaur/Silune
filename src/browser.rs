use windows::core::{Error, Result};
// All WebView callbacks queue messages; they never borrow the app during a COM call.
use crate::{emit, navigation, Action, Event};
use webview2_com::{Microsoft::Web::WebView2::Win32::*, *};
use windows::{
    core::*,
    Win32::{Foundation::*, UI::Input::KeyboardAndMouse::*},
};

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
pub unsafe fn configure(
    hwnd: HWND,
    tab: &crate::Tab,
    ctrl: &ICoreWebView2Controller,
    test_download: Option<std::path::PathBuf>,
    preferences: &crate::preferences::Preferences,
    preview: Option<std::rc::Rc<std::cell::Cell<bool>>>,
) -> Result<ICoreWebView2> {
    let id = tab.id;
    let trusted_document_pending = tab.trusted_document_pending.clone();
    let mut extension_origin = tab.extension_origin.clone();
    let web = ctrl.CoreWebView2()?;
    let settings = web.Settings()?;
    crate::favicon::listen(&web, hwnd, id)?;
    preferences.input.attach(&web)?;
    settings.SetIsWebMessageEnabled(false)?;
    if let Ok(settings) = settings.cast::<ICoreWebView2Settings4>() {
        settings.SetIsPasswordAutosaveEnabled(preferences.save_passwords)?;
    }
    if let Ok(ctrl2) = ctrl.cast::<ICoreWebView2Controller2>() {
        ctrl2.SetDefaultBackgroundColor(COREWEBVIEW2_COLOR {
            A: 255,
            R: 18,
            G: 28,
            B: 36,
        })?;
    }
    let mut token = 0;
    if !preferences.disable_smooth_wheel {
        web.cast::<ICoreWebView2_2>()?.add_DOMContentLoaded(
            &DOMContentLoadedEventHandler::create(Box::new(|web, _| {
                if let Some(web) = web {
                    web.ExecuteScript(
                        PCWSTR(wide(include_str!("../target/web/default-scroll.js")).as_ptr()),
                        None,
                    )?;
                }
                Ok(())
            })),
            &mut token,
        )?;
    }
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
    web.add_NavigationStarting(
        &NavigationStartingEventHandler::create(Box::new(move |_, args| {
            if let Some(args) = args {
                let url = take_string(|p| args.Uri(p))?;
                // Some runtime versions expose NavigateToString as a data: URL.
                // Only the pending navigation of our own embedded document may use it.
                let trusted =
                    trusted_document_pending.replace(false) && url.starts_with("data:text/html");
                if !trusted && !crate::test_session::permit_navigation(&url) {
                    args.SetCancel(true)?;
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
                    emit(hwnd, Event::Loading(id, navigation));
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
        &NewWindowRequestedEventHandler::create(Box::new(move |_, args| {
            if let Some(args) = args {
                args.SetHandled(true)?;
                if crate::test_session::running() {
                    return Ok(());
                }
                let url = take_string(|p| args.Uri(p))?;
                let mut user = BOOL(0);
                args.IsUserInitiated(&mut user)?;
                if user.as_bool() && navigation::allowed(&url) {
                    if let Ok(named) = args.cast::<ICoreWebView2NewWindowRequestedEventArgs2>() {
                        let name = take_string(|p| named.Name(p))?;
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
                            if let Some(action) = name.strip_prefix("aeris-download-") {
                                emit(hwnd, Event::DownloadAction(id, action.to_owned()));
                                return Ok(());
                            }
                            if name.starts_with("aeris-undo-tab-") {
                                emit(hwnd, Event::UndoClose(id, name));
                                return Ok(());
                            }
                            if let Some(key) = crate::welcome::command(&name) {
                                emit(hwnd, Event::Welcome(id, key.into()));
                                return Ok(());
                            }
                        }
                        if name == "aeris-pinned-link" {
                            emit(hwnd, Event::PinnedLink(id, url));
                            return Ok(());
                        }
                        if matches!(name.as_str(), "aeris-link-front" | "aeris-link-behind") {
                            emit(
                                hwnd,
                                Event::PageAction(
                                    id,
                                    Action::SiteLink(id, url, name == "aeris-link-behind", false),
                                ),
                            );
                            return Ok(());
                        }
                        if matches!(name.as_str(), "aeris-link-peek" | "aeris-link-split") {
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
        &AcceleratorKeyPressedEventHandler::create(Box::new(move |_, args| {
            if let Some(args) = args {
                let mut kind = COREWEBVIEW2_KEY_EVENT_KIND_KEY_DOWN;
                args.KeyEventKind(&mut kind)?;
                if kind == COREWEBVIEW2_KEY_EVENT_KIND_KEY_DOWN
                    || kind == COREWEBVIEW2_KEY_EVENT_KIND_SYSTEM_KEY_DOWN
                {
                    let mut key = 0;
                    args.VirtualKey(&mut key)?;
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
                    if preview.as_ref().is_some_and(|p| p.get()) && key == VK_ESCAPE.0 as u32 {
                        args.SetHandled(true)?;
                        emit(hwnd, Event::PeekControl(id, false));
                        return Ok(());
                    }
                    if let Some(action) = shortcut(key) {
                        args.SetHandled(true)?;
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
pub unsafe fn theme(
    web: &ICoreWebView2,
    controller: &ICoreWebView2Controller,
    dark: bool,
) -> Result<()> {
    if let Ok(web13) = web.cast::<ICoreWebView2_13>() {
        web13.Profile()?.SetPreferredColorScheme(if dark {
            COREWEBVIEW2_PREFERRED_COLOR_SCHEME_DARK
        } else {
            COREWEBVIEW2_PREFERRED_COLOR_SCHEME_LIGHT
        })?;
    }
    if let Ok(ctrl2) = controller.cast::<ICoreWebView2Controller2>() {
        let c = if dark { 28 } else { 255 };
        ctrl2.SetDefaultBackgroundColor(COREWEBVIEW2_COLOR {
            A: 255,
            R: c,
            G: c,
            B: c,
        })?;
    }
    Ok(())
}
pub unsafe fn shortcut(key: u32) -> Option<Action> {
    let ctrl = GetKeyState(VK_CONTROL.0 as i32) < 0;
    let shift = GetKeyState(VK_SHIFT.0 as i32) < 0;
    let alt = GetKeyState(VK_MENU.0 as i32) < 0;
    match (ctrl, alt, key) {
        (true, true, 0x46) if shift => Some(Action::FillVault),
        (true, false, 0x4f) if crate::COMPACT_WINDOW.get() => Some(Action::KeepCompact),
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
        (true, false, 0x4b) => Some(Action::SwitchTabs),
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
        (true, _, 0x42) if shift => Some(Action::Bookmark),
        (true, _, 0x42) => Some(Action::New(crate::library::BOOK.into())),
        (true, false, 0x50) if shift => Some(Action::PictureInPicture),
        (true, true, 0x50) => Some(Action::Panel),
        (true, true, 0x4e) => Some(Action::Split),
        (true, false, 0x4e) if shift => Some(Action::NewPrivateWindow),
        (true, false, 0x4e) => Some(Action::NewWindow),
        (true, _, 0x4a) => Some(Action::Downloads),
        (true, _, 0x59) => Some(Action::New(crate::library::HIST.into())),
        (true, _, 0x47) => Some(Action::Material),
        (true, _, 0xbc) => Some(Action::Settings),
        (true, _, 0x53) => Some(if shift {
            Action::Orientation
        } else {
            Action::Fold
        }),
        _ => None,
    }
}
