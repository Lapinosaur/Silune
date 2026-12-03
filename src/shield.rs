use crate::browser::{take_string, wide};
use crate::site_protection::{Kind, Rules};
use std::{
    cell::{Cell, RefCell},
    rc::Rc,
};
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

pub(crate) fn blocked(url: &str, page: &str) -> bool {
    blocked_resource(url, page, false)
}
fn blocked_resource(url: &str, page: &str, frame: bool) -> bool {
    let (Some(target), Some(site)) = (host(url), host(page)) else {
        return false;
    };
    // This redirect was observed on this streaming origin. Keep the exception site-specific.
    if within(&site, "kaa.lt") && within(&target, "splendid-garage.com") {
        return true;
    }
    let rest = url.split_once("://").map_or("", |(_, rest)| rest);
    let path = rest
        .find(['/', '?', '#'])
        .map_or("/", |offset| &rest[offset..]);
    let resource = path.split(['?', '#']).next().unwrap_or_default();
    if frame
        && within(&site, "kaa.lt")
        && ((within(&target, "kaa.lt") && matches!(resource, "/cat" | "/dog"))
            || (within(&target, "animeapp.org") && resource.starts_with("/iframe/")))
    {
        return true;
    }
    // The streaming site's first-party loader fetches a pop-under script from a rotating CDN.
    if within(&site, "kaa.lt") && within(&target, "kaa.lt") && resource == "/csc/nxtraw.js" {
        return true;
    }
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
    // Look up only the labels of this hostname; the list is sorted once in the source file.
    static DOMAINS: std::sync::OnceLock<Vec<&'static str>> = std::sync::OnceLock::new();
    let list = DOMAINS.get_or_init(|| include_str!("shield-domains.txt").lines().collect());
    let mut suffix = target.as_str();
    loop {
        if list.binary_search(&suffix).is_ok() && !within(&site, suffix) {
            return true;
        }
        let Some((_, rest)) = suffix.split_once('.') else {
            break;
        };
        suffix = rest;
    }
    let file = resource.rsplit('/').next().unwrap_or_default();
    let Some(script) = file.strip_suffix(".js") else {
        return false;
    };
    let stem = script.strip_suffix(".min").unwrap_or(script);
    ["popunder", "clickunder", "popads", "popcash"]
        .iter()
        .any(|name| {
            stem.strip_prefix(name)
                .is_some_and(|version| version.bytes().all(|b| b.is_ascii_digit()))
        })
}

unsafe fn navigating_site(top: &RefCell<String>, web: &ICoreWebView2) -> Result<String> {
    let pending = top.borrow();
    if host(&pending).is_some() {
        return Ok(pending.clone());
    }
    take_string(|p| web.Source(p))
}

fn cosmetic_script(enabled: bool) -> &'static [u16] {
    static SCRIPTS: std::sync::OnceLock<[Vec<u16>; 2]> = std::sync::OnceLock::new();
    &SCRIPTS.get_or_init(|| {
        let css = serde_json::to_string(include_str!("shield-kaa.css")).expect("CSS string");
        let script = include_str!("../target/web/shield-cosmetic.js")
            .trim_end()
            .trim_end_matches(';')
            .replace("SILUNE_KAA_CSS", &css);
        [false, true].map(|on| wide(&format!("{script}({on})")))
    })[usize::from(enabled)]
}

pub unsafe fn attach(
    web: &ICoreWebView2,
    env: &ICoreWebView2Environment,
    enabled: Rc<Cell<bool>>,
    exceptions: Rules,
    profile: i64,
    tab: u64,
) -> Result<crate::sidebar_playback::FrameReady> {
    // Two filters cover all HTTP ports and every frame and worker, independent of list size.
    let scoped = web.cast::<ICoreWebView2_22>().ok();
    for pattern in [w!("http://*"), w!("https://*")] {
        if let Some(scope) = &scoped {
            scope.AddWebResourceRequestedFilterWithRequestSourceKinds(
                pattern,
                COREWEBVIEW2_WEB_RESOURCE_CONTEXT_ALL,
                COREWEBVIEW2_WEB_RESOURCE_REQUEST_SOURCE_KINDS_ALL,
            )?;
        } else {
            web.AddWebResourceRequestedFilter(pattern, COREWEBVIEW2_WEB_RESOURCE_CONTEXT_ALL)?;
        }
    }
    let env = env.clone();
    let mut token = 0;
    let top_document = Rc::new(RefCell::new(String::new()));
    let preference = enabled.clone();
    let rules = exceptions.clone();
    let top = top_document.clone();
    let cosmetic_enabled = Rc::new(move || {
        preference.get() && !rules.is_allowed(Kind::Ads, profile, tab, &top.borrow())
    });
    let on_document = cosmetic_enabled.clone();
    web.cast::<ICoreWebView2_2>()?.add_DOMContentLoaded(
        &DOMContentLoadedEventHandler::create(Box::new(move |web, _| {
            if let Some(web) = web {
                if on_document() {
                    web.ExecuteScript(PCWSTR(cosmetic_script(true).as_ptr()), None)?;
                }
            }
            Ok(())
        })),
        &mut token,
    )?;
    // WebView2 gives frames and top-level navigations the same Document context.
    // Record the address requested by the top-level view, including redirects.
    let navigating = top_document.clone();
    let visit = exceptions.clone();
    web.add_NavigationStarting(
        &NavigationStartingEventHandler::create(Box::new(move |_, args| {
            if let Some(args) = args {
                let destination = take_string(|p| args.Uri(p))?;
                visit.enter(profile, tab, &destination);
                *navigating.borrow_mut() = destination;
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
                    let site = navigating_site(&top_document, &web)?;
                    !exceptions.is_allowed(Kind::Ads, profile, tab, &site)
                        && blocked_resource(
                            &uri,
                            &site,
                            context == COREWEBVIEW2_WEB_RESOURCE_CONTEXT_DOCUMENT,
                        )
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
    )?;
    Ok(Rc::new(move |frame| {
        if cosmetic_enabled() {
            frame.ExecuteScript(PCWSTR(cosmetic_script(true).as_ptr()), None)?;
        }
        Ok(())
    }))
}
impl crate::App {
    pub(crate) fn current_site_rule(&self) -> Option<(i64, String)> {
        let tab = self.current()?;
        Some((tab.profile, host(&tab.url)?))
    }
    pub(crate) unsafe fn refresh_site_blocking(&self) -> Result<()> {
        for tab in self.pages() {
            if let Some(web) = &tab.web {
                let enabled = self.shield.get()
                    && !self.site_protection.is_allowed(
                        crate::site_protection::Kind::Ads,
                        tab.profile,
                        tab.id,
                        &tab.url,
                    );
                let script = cosmetic_script(enabled);
                let source = PCWSTR(script.as_ptr());
                web.ExecuteScript(source, None)?;
                tab.player_documents.execute_in_frames(source);
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn kaa_banner_frames_leave_the_player_comments_and_navigations_available() {
        let page = "https://kaa.lt/watch/example";
        for url in [
            "https://kaa.lt/dog?ad=fixture",
            "https://kaa.lt/cat",
            "https://animeapp.org/iframe/example",
        ] {
            assert!(blocked_resource(url, page, true));
            assert!(!blocked_resource(url, page, false));
            assert!(!blocked_resource(url, "https://other.test/", true));
        }
        for url in [
            "https://krussdomi.com/cat-player/player",
            "https://disqus.kaa.lt/comments",
            "https://kaa.lt/catalog",
            "https://animeapp.org/show",
        ] {
            assert!(!blocked_resource(url, page, true));
        }
    }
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
    fn every_bundled_hostname_blocks_its_subdomains_without_blocking_lookalikes() {
        let all: Vec<_> = include_str!("shield-domains.txt").lines().collect();
        assert!(all.len() > 6000 && all.windows(2).all(|w| w[0] < w[1]));
        for domain in all {
            assert!(
                blocked(
                    &format!("https://{domain}/script.js"),
                    "https://ordinary.example"
                ),
                "{domain}"
            );
            assert!(
                blocked(
                    &format!("https://a.{domain}/image.gif"),
                    "https://ordinary.example"
                ),
                "{domain}"
            );
        }
        assert!(blocked(
            "https://cdn.example/popunder.min.js?version=1",
            "https://ordinary.example"
        ));
        assert!(!blocked(
            "https://ordinary.example/publication/popunder.html",
            "https://ordinary.example"
        ));
    }
    #[test]
    fn site_loader_and_versioned_popunder_leave_scripts_and_video_available() {
        assert!(blocked(
            "https://kaa.lt/csc/nxtraw.js?v=1",
            "https://kaa.lt/"
        ));
        assert!(blocked(
            "https://cdn.test/popunder1000.js",
            "https://site.test"
        ));
        assert!(blocked(
            "https://news.test/assets/clickunder.min.js?v=4",
            "https://news.test"
        ));
        assert!(blocked(
            "https://cdn.test/popunder1000.min.js",
            "https://site.test"
        ));
        assert!(!blocked(
            "https://news.test/assets/popunder-help.js",
            "https://news.test"
        ));
        assert!(blocked("https://splendid-garage.com/", "https://kaa.lt/"));
        assert!(!blocked(
            "https://splendid-garage.com/",
            "https://ordinary.example"
        ));
        assert!(!blocked(
            "https://ordinary.example/csc/nxtraw.js",
            "https://ordinary.example"
        ));
        assert!(!blocked("https://kaa.lt/_nuxt/app.js", "https://kaa.lt/"));
        assert!(!blocked("https://cdn.test/movie.m3u8", "https://kaa.lt/"));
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
