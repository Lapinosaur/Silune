use crate::browser::{take_string, wide};
use std::{
    cell::{Cell, RefCell},
    collections::BTreeSet,
    rc::Rc,
};
pub type Exceptions = Rc<RefCell<BTreeSet<(i64, String)>>>;
use webview2_com::{
    DOMContentLoadedEventHandler, Microsoft::Web::WebView2::Win32::*,
    NavigationStartingEventHandler, WebResourceRequestedEventHandler,
};
use windows::core::*;
pub fn host(url: &str) -> Option<String> {
    let (scheme, rest) = url.split_once("://")?;
    if !matches!(scheme, "http" | "https") {
        return None;
    }
    let authority = rest.split(['/', '?', '#']).next()?;
    let name = authority.rsplit('@').next()?;
    let name = if name.starts_with('[') {
        name.split_inclusive(']').next()?
    } else {
        name.split(':').next()?
    };
    let name = name.trim_end_matches('.').to_ascii_lowercase();
    (!name.is_empty()).then_some(name)
}
fn excludes(rules: &Exceptions, profile: i64, url: &str) -> bool {
    host(url).is_some_and(|h| rules.borrow().contains(&(profile, h)))
}
fn within(host: &str, domain: &str) -> bool {
    host == domain
        || host
            .strip_suffix(domain)
            .is_some_and(|prefix| prefix.ends_with('.'))
}
const YOUTUBE_AD_PATHS: &[&str] = &[
    "/api/stats/ads",
    "/pagead/",
    "/ptracking",
    "/get_midroll_info",
    "/youtubei/v1/player/ad_break",
    "/pcs/activeview",
];

fn blocked(url: &str, page: &str) -> bool {
    let (Some(target), Some(site)) = (host(url), host(page)) else {
        return false;
    };
    let rest = url.split_once("://").map_or("", |(_, rest)| rest);
    let path = rest
        .find(['/', '?', '#'])
        .map_or("/", |offset| &rest[offset..]);
    let youtube_page = within(&site, "youtube.com") || within(&site, "youtube-nocookie.com");
    if youtube_page {
        if target == "static.doubleclick.net" && path.starts_with("/instream/ad_status.js") {
            return false;
        }
        if (within(&target, "google.com") && path.starts_with("/pagead/"))
            || target == "imasdk.googleapis.com"
        {
            return true;
        }
    }
    if within(&target, "youtube.com")
        && (YOUTUBE_AD_PATHS
            .iter()
            .any(|prefix| path.starts_with(prefix))
            || path
                .strip_prefix("/api/stats/qoe?")
                .is_some_and(|query| query.split('#').next().unwrap_or("").contains("adformat=")))
    {
        return true;
    }
    include_str!("shield-domains.txt")
        .lines()
        .any(|domain| within(&target, domain) && !within(&site, domain))
}

pub unsafe fn apply_cosmetic(web: &ICoreWebView2, enabled: bool) -> Result<()> {
    let script = wide(&format!(
        "{}({enabled})",
        include_str!("../target/web/shield-cosmetic.js")
            .trim_end()
            .trim_end_matches(';')
    ));
    web.ExecuteScript(PCWSTR(script.as_ptr()), None)
}

pub unsafe fn attach(
    web: &ICoreWebView2,
    env: &ICoreWebView2Environment,
    enabled: Rc<Cell<bool>>,
    exceptions: Exceptions,
    profile: i64,
) -> Result<()> {
    // Chromium includes an explicit port in filter matching. Keep those variants
    // alongside default-port URLs; the callback checks the actual host and path.
    let scoped_filters = web.cast::<ICoreWebView2_22>().ok();
    let filter = |domain: &str, suffix: &str| -> Result<()> {
        for pattern in [
            format!("*://{domain}*{suffix}"),
            format!("*://*.{domain}*{suffix}"),
        ] {
            let pattern = wide(&pattern);
            if let Some(scope) = &scoped_filters {
                scope.AddWebResourceRequestedFilterWithRequestSourceKinds(
                    PCWSTR(pattern.as_ptr()),
                    COREWEBVIEW2_WEB_RESOURCE_CONTEXT_ALL,
                    COREWEBVIEW2_WEB_RESOURCE_REQUEST_SOURCE_KINDS_DOCUMENT,
                )?;
            } else {
                web.AddWebResourceRequestedFilter(
                    PCWSTR(pattern.as_ptr()),
                    COREWEBVIEW2_WEB_RESOURCE_CONTEXT_ALL,
                )?;
            }
        }
        Ok(())
    };
    for domain in include_str!("shield-domains.txt").lines() {
        filter(domain, "/*")?;
    }
    for path in YOUTUBE_AD_PATHS.iter().copied().chain(["/api/stats/qoe"]) {
        filter("youtube.com", &format!("{path}*"))?;
    }
    filter("google.com", "/pagead/*")?;
    filter("imasdk.googleapis.com", "/*")?;
    let env = env.clone();
    let mut token = 0;
    let preference = enabled.clone();
    let rules = exceptions.clone();
    web.cast::<ICoreWebView2_2>()?.add_DOMContentLoaded(
        &DOMContentLoadedEventHandler::create(Box::new(move |web, _| {
            if let Some(web) = web {
                if preference.get() && !excludes(&rules, profile, &take_string(|p| web.Source(p))?)
                {
                    apply_cosmetic(&web, true)?;
                }
            }
            Ok(())
        })),
        &mut token,
    )?;
    // WebView2 gives frames and top-level navigations the same Document context.
    // Record the address requested by the top-level view, including redirects.
    let top_document = Rc::new(RefCell::new(String::new()));
    let navigating = top_document.clone();
    web.add_NavigationStarting(
        &NavigationStartingEventHandler::create(Box::new(move |_, args| {
            if let Some(args) = args {
                *navigating.borrow_mut() = take_string(|p| args.Uri(p))?;
            }
            Ok(())
        })),
        &mut token,
    )?;
    web.add_WebResourceRequested(
        &WebResourceRequestedEventHandler::create(Box::new(move |sender, args| {
            if !enabled.get() {
                return Ok(());
            }
            if let (Some(web), Some(args)) = (sender, args) {
                let request = args.Request()?;
                let uri = take_string(|p| request.Uri(p))?;
                let mut context = COREWEBVIEW2_WEB_RESOURCE_CONTEXT_ALL;
                args.ResourceContext(&mut context)?;
                let top_navigation = context == COREWEBVIEW2_WEB_RESOURCE_CONTEXT_DOCUMENT
                    && (top_document.borrow().as_str() == uri || top_document.borrow().is_empty());
                if !top_navigation && {
                    let site = take_string(|p| web.Source(p))?;
                    !excludes(&exceptions, profile, &site) && blocked(&uri, &site)
                } {
                    let response = env.CreateWebResourceResponse(
                        None,
                        403,
                        w!("Blocked"),
                        w!("Cache-Control: no-store"),
                    )?;
                    args.SetResponse(&response)?;
                }
            }
            Ok(())
        })),
        &mut token,
    )
}
impl crate::App {
    pub(crate) fn load_site_blocking(&self) -> Result<bool> {
        let mut query = self
            .library
            .prepare("SELECT profile,host FROM blocking_exceptions")
            .map_err(crate::spaces::database_error)?;
        let rows = query
            .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))
            .map_err(crate::spaces::database_error)?;
        let next = rows
            .collect::<rusqlite::Result<BTreeSet<_>>>()
            .map_err(crate::spaces::database_error)?;
        let mut rules = self.shield_exceptions.borrow_mut();
        if *rules == next {
            return Ok(false);
        }
        *rules = next;
        Ok(true)
    }
    pub(crate) fn current_site_rule(&self) -> Option<(i64, String)> {
        let tab = self.current()?;
        Some((tab.profile, host(&tab.url)?))
    }
    pub(crate) unsafe fn toggle_site_blocking(&self) -> Result<()> {
        let Some((profile, host)) = self.current_site_rule() else {
            return Ok(());
        };
        let tx = self
            .library
            .unchecked_transaction()
            .map_err(crate::spaces::database_error)?;
        let params = rusqlite::params![profile, host];
        if tx
            .execute(
                "DELETE FROM blocking_exceptions WHERE profile=? AND host=?",
                params,
            )
            .map_err(crate::spaces::database_error)?
            == 0
        {
            tx.execute(
                "INSERT INTO blocking_exceptions(profile,host) VALUES(?,?)",
                params,
            )
            .map_err(crate::spaces::database_error)?;
        }
        tx.commit().map_err(crate::spaces::database_error)?;
        self.load_site_blocking()?;
        self.refresh_site_blocking()
    }
    pub(crate) unsafe fn refresh_site_blocking(&self) -> Result<()> {
        for tab in self.pages() {
            if let Some(web) = &tab.web {
                apply_cosmetic(
                    web,
                    self.shield.get() && !excludes(&self.shield_exceptions, tab.profile, &tab.url),
                )?;
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn video_reporting_and_sdk_rules_keep_normal_media_available() {
        for path in YOUTUBE_AD_PATHS {
            assert!(blocked(
                &format!("https://m.youtube.com:8111{path}"),
                "https://news.test"
            ));
            assert!(!blocked(
                &format!("https://notyoutube.com{path}"),
                "https://news.test"
            ));
        }
        assert!(blocked(
            "https://youtube.com/api/stats/qoe?a=1&adformat=video",
            "https://youtube.com"
        ));
        assert!(!blocked(
            "https://youtube.com/api/stats/qoe?a=1",
            "https://youtube.com"
        ));
        assert!(!blocked(
            "https://youtube.com/watch?v=example",
            "https://youtube.com"
        ));
        assert!(blocked(
            "https://www.google.com/pagead/view",
            "https://www.youtube-nocookie.com"
        ));
        assert!(!blocked(
            "https://www.google.com/pagead/view",
            "https://other.test"
        ));
        assert!(blocked(
            "https://imasdk.googleapis.com/sdk.js",
            "https://m.youtube.com"
        ));
        assert!(!blocked(
            "https://imasdk.googleapis.com/sdk.js",
            "https://other.test"
        ));
        assert!(!blocked(
            "https://static.doubleclick.net/instream/ad_status.js",
            "https://youtube.com"
        ));
        assert!(blocked(
            "https://static.doubleclick.net/instream/ad_status.js",
            "https://other.test"
        ));
    }
    #[test]
    fn third_party_domains() {
        assert!(blocked(
            "https://ads.doubleclick.net/x",
            "https://example.com"
        ));
        assert!(!blocked(
            "https://doubleclick.net/x",
            "https://ads.doubleclick.net"
        ));
        assert!(!blocked(
            "https://notdoubleclick.net/x",
            "https://example.com"
        ));
    }
}
