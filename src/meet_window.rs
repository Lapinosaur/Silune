use crate::*;
use webview2_com::{ContentLoadingEventHandler, DOMContentLoadedEventHandler};

pub fn allowed(url: &str) -> bool {
    url == "https://meet.google.com"
        || url
            .strip_prefix("https://meet.google.com")
            .is_some_and(|rest| rest.starts_with(['/', '?', '#']))
}
pub unsafe fn apply(web: &ICoreWebView2, enabled: bool) -> Result<()> {
    let url = browser::take_string(|out| web.Source(out))?;
    if allowed(&url) {
        let js = include_str!("../target/web/meet-call-window.js")
            .replace("ENABLED", if enabled { "true" } else { "false" });
        web.ExecuteScript(PCWSTR(wide(&js).as_ptr()), None)?;
    }
    Ok(())
}
pub unsafe fn attach(
    web: &ICoreWebView2,
    policy: Rc<Cell<browser_settings::Policy>>,
) -> Result<()> {
    let early = policy.clone();
    let mut token = 0;
    web.add_ContentLoading(
        &ContentLoadingEventHandler::create(Box::new(move |web, _| {
            let flags = early.get();
            if flags.meet_window && flags.site_popups {
                if let Some(web) = web {
                    apply(&web, true)?;
                }
            }
            Ok(())
        })),
        &mut token,
    )?;
    web.cast::<ICoreWebView2_2>()?.add_DOMContentLoaded(
        &DOMContentLoadedEventHandler::create(Box::new(move |web, _| {
            let flags = policy.get();
            if flags.meet_window && flags.site_popups {
                if let Some(web) = web {
                    apply(&web, true)?;
                }
            }
            Ok(())
        })),
        &mut token,
    )
}
