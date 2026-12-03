use crate::{browser::take_string, emit, test_session, Event};
use webview2_com::{LaunchingExternalUriSchemeEventHandler, Microsoft::Web::WebView2::Win32::*};
use windows::{core::*, Win32::Foundation::*};

fn steam_site(url: &str) -> bool {
    let Some(rest) = url.strip_prefix("https://") else {
        return false;
    };
    let authority = rest.split(['/', '?', '#']).next().unwrap_or_default();
    let host = authority.strip_suffix(":443").unwrap_or(authority);
    [
        "store.steampowered.com",
        "steamcommunity.com",
        "www.steamcommunity.com",
        "help.steampowered.com",
    ]
    .iter()
    .any(|name| host.eq_ignore_ascii_case(name))
}

pub(crate) fn page_link(uri: &str) -> bool {
    uri.strip_prefix("steam://openurl/").is_some_and(steam_site)
        && uri.len() <= 8192
        && !uri
            .chars()
            .any(|c| c.is_control() || c.is_whitespace() || matches!(c, '"' | '\\' | '<' | '>'))
}

pub(crate) fn clicked_page(source: &str, target: &str, clicked: bool) -> bool {
    clicked && steam_site(source) && page_link(target)
}

// The store's desktop button assigns window.location inside its click handler.
// Let WebView2 identify the initiating frame and the user gesture before dispatch.
pub(crate) unsafe fn attach(web: &ICoreWebView2, hwnd: HWND, tab: u64) -> Result<bool> {
    let Ok(external) = web.cast::<ICoreWebView2_18>() else {
        return Ok(false);
    };
    external.add_LaunchingExternalUriScheme(
        &LaunchingExternalUriSchemeEventHandler::create(Box::new(move |_, args| {
            if let Some(args) = args {
                let uri = take_string(|out| args.Uri(out))?;
                if uri
                    .get(..6)
                    .is_some_and(|prefix| prefix.eq_ignore_ascii_case("steam:"))
                {
                    args.SetCancel(true)?;
                    let source = take_string(|out| args.InitiatingOrigin(out))?;
                    let mut clicked = BOOL(0);
                    args.IsUserInitiated(&mut clicked)?;
                    if !test_session::running() && clicked_page(&source, &uri, clicked.as_bool()) {
                        emit(hwnd, Event::OpenSteam(tab, uri));
                    }
                }
            }
            Ok(())
        })),
        &mut 0,
    )?;
    Ok(true)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn desktop_button_opens_only_steam_web_pages_after_a_click() {
        let store = "https://store.steampowered.com";
        let link = "steam://openurl/https://store.steampowered.com/app/620/Portal_2/?l=english";
        assert!(clicked_page(store, link, true));
        assert!(clicked_page(
            store,
            "steam://openurl/https://steamcommunity.com/id/person",
            true
        ));
        assert!(!clicked_page(store, link, false));
        assert!(!clicked_page(
            "https://store.steampowered.com.example.org",
            link,
            true
        ));
        for other in [
            "steam://install/620",
            "steam://run/620",
            "steam://openurl/file:///page",
            "steam://openurl/https://store.steampowered.com@other.org/",
            "steam://openurl/https://other.org/",
            "steam://openurl/https://store.steampowered.com/\" --option",
        ] {
            assert!(!clicked_page(store, other, true), "{other}");
        }
    }
}
