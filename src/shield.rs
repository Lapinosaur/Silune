use crate::browser::{take_string, wide};
use std::{
    cell::{Cell, RefCell},
    collections::BTreeSet,
    rc::Rc,
};
pub type Exceptions = Rc<RefCell<BTreeSet<(i64, String)>>>;
use webview2_com::{
    DOMContentLoadedEventHandler, Microsoft::Web::WebView2::Win32::*,
    WebResourceRequestedEventHandler,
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
fn blocked(target: &str, site: &str) -> bool {
    let (Some(target), Some(site)) = (host(target), host(site)) else {
        return false;
    };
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
    for domain in include_str!("shield-domains.txt").lines() {
        for pattern in [format!("*://{domain}/*"), format!("*://*.{domain}/*")] {
            let pattern = wide(&pattern);
            web.AddWebResourceRequestedFilter(
                PCWSTR(pattern.as_ptr()),
                COREWEBVIEW2_WEB_RESOURCE_CONTEXT_ALL,
            )?;
        }
    }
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
                if context != COREWEBVIEW2_WEB_RESOURCE_CONTEXT_DOCUMENT && {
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
