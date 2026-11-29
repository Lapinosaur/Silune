use crate::*;
use webview2_com::{NavigationCompletedEventHandler, NavigationStartingEventHandler};

fn canonical(url: &str) -> &str {
    url.split('#').next().unwrap_or(url)
}
fn upgrade(url: &str) -> Option<String> {
    let rest = url.strip_prefix("http://")?;
    let authority = rest.split(['/', '?', '#']).next()?;
    if authority.contains(['@', '[', ']']) {
        return None;
    }
    let host = authority
        .split(':')
        .next()?
        .trim_end_matches('.')
        .to_ascii_lowercase();
    if !host.contains('.')
        || host.ends_with(".localhost")
        || host.ends_with(".test")
        || host.ends_with(".local")
        || host.ends_with(".lan")
        || host.ends_with(".home.arpa")
        || host.bytes().all(|c| c.is_ascii_digit() || c == b'.')
    {
        return None;
    }
    Some(format!("https://{rest}"))
}

#[derive(Default)]
pub struct Attempts {
    top: String,
    top_id: u64,
    active: Option<(String, String, u64)>,
    retry: Option<String>,
    network_id: String,
    protocol_error: bool,
    await_protocol: bool,
    network_enabled: bool,
}
impl Attempts {
    pub unsafe fn listen(web: &ICoreWebView2) -> Result<Rc<RefCell<Self>>> {
        let shared = Rc::new(RefCell::new(Self::default()));
        let tracking = shared.clone();
        let mut token = 0;
        for (method, is_failure) in [
            (w!("Network.requestWillBeSent"), false),
            (w!("Network.loadingFailed"), true),
        ] {
            let state = shared.clone();
            web.GetDevToolsProtocolEventReceiver(method)?
                .add_DevToolsProtocolEventReceived(
                    &webview2_com::DevToolsProtocolEventReceivedEventHandler::create(Box::new(
                        move |web, args| {
                            let (Some(web), Some(args)) = (web, args) else {
                                return Ok(());
                            };
                            if state.borrow().active.is_none() {
                                return Ok(());
                            }
                            let data = browser::take_string(|p| args.ParameterObjectAsJson(p))?;
                            let obj: serde_json::Value =
                                serde_json::from_str(&data).unwrap_or_default();
                            if obj["type"] != "Document" {
                                return Ok(());
                            }
                            let mut st = state.borrow_mut();
                            let req = obj["requestId"].as_str().unwrap_or("");
                            if !is_failure {
                                if st.active.as_ref().is_some_and(|(_, https, _)| {
                                    obj["request"]["url"].as_str() == Some(https)
                                }) {
                                    st.network_id = req.to_owned();
                                }
                            } else if !req.is_empty()
                                && req == st.network_id
                                && obj["errorText"] == "net::ERR_SSL_PROTOCOL_ERROR"
                            {
                                st.protocol_error = true;
                                if st.await_protocol {
                                    let plain = st.active.take().unwrap().0;
                                    st.retry = Some(plain.clone());
                                    drop(st);
                                    web.Navigate(PCWSTR(wide(&plain).as_ptr()))?;
                                }
                            }
                            Ok(())
                        },
                    )),
                    &mut token,
                )?;
        }
        web.add_NavigationStarting(
            &NavigationStartingEventHandler::create(Box::new(move |_, args| {
                let Some(args) = args else { return Ok(()) };
                let url = browser::take_string(|p| args.Uri(p))?;
                let mut id = 0;
                args.NavigationId(&mut id)?;
                let mut state = tracking.borrow_mut();
                state.top_id = id;
                state.top = canonical(&url).to_owned();
                let mut redirected = BOOL(0);
                args.IsRedirected(&mut redirected)?;
                match state.active.as_mut() {
                    Some((_, https, nav)) if canonical(&url) == https => *nav = id,
                    Some((http, _, _)) if canonical(&url) == http && redirected.as_bool() => {
                        state.retry = Some(canonical(&url).to_owned());
                        state.active = None;
                    }
                    Some(_) => state.active = None,
                    None => {}
                }
                if state.retry.as_deref().is_some_and(|u| u != canonical(&url)) {
                    state.retry = None;
                }
                Ok(())
            })),
            &mut token,
        )?;
        let tracking = shared.clone();
        web.add_NavigationCompleted(
            &NavigationCompletedEventHandler::create(Box::new(move |web, args| {
                let (Some(web), Some(args)) = (web, args) else {
                    return Ok(());
                };
                let mut id = 0;
                args.NavigationId(&mut id)?;
                let mut state = tracking.borrow_mut();
                if state.active.as_ref().is_none_or(|(_, _, nav)| id != *nav) {
                    return Ok(());
                }
                let original = state.active.as_ref().unwrap().0.clone();
                let mut ok = BOOL(0);
                args.IsSuccess(&mut ok)?;
                if ok.as_bool() {
                    state.active = None;
                    return Ok(());
                }
                let mut err = COREWEBVIEW2_WEB_ERROR_STATUS_UNKNOWN;
                args.WebErrorStatus(&mut err)?;
                if err == COREWEBVIEW2_WEB_ERROR_STATUS_UNKNOWN && !state.protocol_error {
                    state.await_protocol = true;
                    return Ok(());
                }
                let protocol = state.protocol_error;
                state.active = None;
                // Certificate errors and cancellations must never trigger a silent downgrade.
                if protocol
                    || matches!(
                        err,
                        COREWEBVIEW2_WEB_ERROR_STATUS_CANNOT_CONNECT
                            | COREWEBVIEW2_WEB_ERROR_STATUS_CONNECTION_ABORTED
                            | COREWEBVIEW2_WEB_ERROR_STATUS_CONNECTION_RESET
                            | COREWEBVIEW2_WEB_ERROR_STATUS_SERVER_UNREACHABLE
                            | COREWEBVIEW2_WEB_ERROR_STATUS_TIMEOUT
                            | COREWEBVIEW2_WEB_ERROR_STATUS_ERROR_HTTP_INVALID_SERVER_RESPONSE
                            | COREWEBVIEW2_WEB_ERROR_STATUS_UNEXPECTED_ERROR
                    )
                {
                    state.retry = Some(original.clone());
                    drop(state);
                    web.Navigate(PCWSTR(wide(&original).as_ptr()))?;
                }
                Ok(())
            })),
            &mut token,
        )?;
        Ok(shared)
    }

    pub unsafe fn redirect(&mut self, url: &str, web: &ICoreWebView2) -> Option<String> {
        let url = canonical(url);
        if self.top != url {
            return None;
        }
        if self.retry.as_deref() == Some(url) {
            self.retry = None;
            return None;
        }
        let secure = upgrade(url)?;
        if !self.network_enabled {
            self.network_enabled = web
                .CallDevToolsProtocolMethod(
                    w!("Network.enable"),
                    w!("{}"),
                    &webview2_com::CallDevToolsProtocolMethodCompletedHandler::create(Box::new(
                        |_, _| Ok(()),
                    )),
                )
                .is_ok();
        }
        self.network_id.clear();
        self.protocol_error = false;
        self.await_protocol = false;
        self.active = Some((url.to_owned(), secure.clone(), self.top_id));
        Some(secure)
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_public_http_names_upgrade() {
        for url in [
            "http://localhost/",
            "http://server/",
            "http://home.local/",
            "http://a.test/",
            "http://192.168.0.1/",
            "http://[::1]/",
            "http://user@public.example/",
            "https://site.example/",
        ] {
            assert!(upgrade(url).is_none(), "{url}");
        }
        assert_eq!(
            upgrade("http://example.org:8080/a?b=1").as_deref(),
            Some("https://example.org:8080/a?b=1")
        );
    }
}
