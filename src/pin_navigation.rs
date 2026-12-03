use crate::*;
use std::time::{Duration, Instant};
use webview2_com::{
    CallDevToolsProtocolMethodCompletedHandler, DevToolsProtocolEventReceivedEventHandler,
    NavigationStartingEventHandler,
};

pub(super) type Registration = Rc<RefCell<Tracking>>;

#[derive(Default)]
pub(super) struct Tracking {
    enabled: bool,
    frame: String,
    document_site: Option<String>,
    request: Option<(String, String, Instant)>,
    started: Option<(u64, String, Instant)>,
    clicked: Option<u64>,
    peeked: Option<(String, Instant)>,
    diverted: std::collections::HashSet<u64>,
}

fn site(url: &str) -> Option<String> {
    pin_rows::pin_site(url).or_else(|| shield::host(url))
}

pub(super) fn remember_peek(tab: &Tab, url: &str) {
    if let Some(registration) = tab.pin_navigation.borrow().as_ref() {
        let mut state = registration.borrow_mut();
        if state.enabled {
            state.peeked = site(url).map(|site| (site, Instant::now()));
        }
    }
}

pub(super) fn diverted(tab: &Tab, navigation: u64, finished: bool) -> bool {
    tab.pin_navigation
        .borrow()
        .as_ref()
        .is_some_and(|registration| {
            let mut state = registration.borrow_mut();
            if finished {
                state.diverted.remove(&navigation)
            } else {
                state.diverted.contains(&navigation)
            }
        })
}

pub(super) unsafe fn configure(
    tab: &Tab,
    web: &ICoreWebView2,
    hwnd: HWND,
    enabled: bool,
    document_site: Option<String>,
) -> Result<()> {
    let mut registration = tab.pin_navigation.borrow_mut();
    if enabled && registration.is_none() {
        *registration = Some(attach(web, hwnd, tab.id)?);
    }
    if let Some(registration) = registration.as_ref() {
        let mut state = registration.borrow_mut();
        state.enabled = enabled;
        if enabled {
            state.document_site = document_site;
        } else {
            state.request = None;
            state.started = None;
            state.clicked = None;
            state.peeked = None;
        }
    }
    Ok(())
}

unsafe fn attach(web: &ICoreWebView2, hwnd: HWND, tab: u64) -> Result<Registration> {
    let tracking = Registration::default();
    let state = tracking.clone();
    web.GetDevToolsProtocolEventReceiver(w!("Page.frameRequestedNavigation"))?
        .add_DevToolsProtocolEventReceived(
            &DevToolsProtocolEventReceivedEventHandler::create(Box::new(move |_, args| {
                let Some(args) = args else { return Ok(()) };
                let mut state = state.borrow_mut();
                if !state.enabled {
                    return Ok(());
                }
                let json = browser::take_string(|p| args.ParameterObjectAsJson(p))?;
                let data: serde_json::Value = serde_json::from_str(&json).unwrap_or_default();
                if data["disposition"] != "currentTab"
                    || data["frameId"].as_str() != Some(state.frame.as_str())
                {
                    return Ok(());
                }
                let (Some(url), Some(reason)) = (data["url"].as_str(), data["reason"].as_str())
                else {
                    return Ok(());
                };
                // The renderer event and NavigationStarting arrive over different
                // interfaces. Bind either order to the same short-lived request.
                if reason == "anchorClick" {
                    if let Some((id, _, _)) = state.started.as_ref().filter(|(_, address, at)| {
                        address == url && at.elapsed() < Duration::from_secs(1)
                    }) {
                        state.clicked = Some(*id);
                    }
                }
                state.request = Some((url.into(), reason.into(), Instant::now()));
                Ok(())
            })),
            &mut 0,
        )?;
    web.CallDevToolsProtocolMethod(
        w!("Page.enable"),
        w!("{}"),
        &CallDevToolsProtocolMethodCompletedHandler::create(Box::new(|_, _| Ok(()))),
    )?;
    let state = tracking.clone();
    web.CallDevToolsProtocolMethod(
        w!("Page.getFrameTree"),
        w!("{}"),
        &CallDevToolsProtocolMethodCompletedHandler::create(Box::new(move |status, json| {
            status?;
            let data: serde_json::Value = serde_json::from_str(&json).unwrap_or_default();
            if let Some(frame) = data["frameTree"]["frame"]["id"].as_str() {
                state.borrow_mut().frame = frame.into();
            }
            Ok(())
        })),
    )?;
    let state = tracking.clone();
    web.add_NavigationStarting(
        &NavigationStartingEventHandler::create(Box::new(move |_, args| {
            let Some(args) = args else { return Ok(()) };
            let mut state = state.borrow_mut();
            if !state.enabled {
                return Ok(());
            }
            let url = browser::take_string(|p| args.Uri(p))?;
            let mut id = 0;
            let mut redirected = BOOL(0);
            args.NavigationId(&mut id)?;
            args.IsRedirected(&mut redirected)?;
            if redirected.as_bool() {
                if state.clicked == Some(id)
                    && site(&url).is_some_and(|dest| {
                        state
                            .document_site
                            .as_ref()
                            .is_some_and(|source| source != &dest)
                    })
                {
                    state.clicked = None;
                    args.SetCancel(true)?;
                    state.diverted.insert(id);
                    emit(hwnd, Event::PinnedLink(tab, url, true));
                }
            } else {
                let request = state.request.take().filter(|(address, _, at)| {
                    address == &url && at.elapsed() < Duration::from_secs(1)
                });
                let reason = request.as_ref().map(|(_, reason, _)| reason.as_str());
                state.clicked = (reason == Some("anchorClick")).then_some(id);
                state.started = Some((id, url.clone(), Instant::now()));
                if reason == Some("scriptInitiated")
                    && state.peeked.as_ref().is_some_and(|(peek, at)| {
                        at.elapsed() < Duration::from_secs(3) && site(&url).as_ref() == Some(peek)
                    })
                {
                    args.SetCancel(true)?;
                    state.diverted.insert(id);
                }
            }
            Ok(())
        })),
        &mut 0,
    )?;
    Ok(tracking)
}
