pub const HOME: &str = "aeris://start";
pub const DEMO_URL: &str = "aeris://scroll";

/// A Google verification URL belongs to one navigation. Its query can contain
/// a short-lived challenge token and the address of the user's original search.
pub(crate) fn google_verification_home(url: &str) -> Option<&str> {
    let (scheme, rest) = url.split_once("://")?;
    let (authority, path) = rest.split_once('/')?;
    if !scheme.eq_ignore_ascii_case("https")
        || !matches!(
            path.split(['?', '#']).next()?,
            "sorry" | "sorry/" | "sorry/index" | "sorry/index/"
        )
    {
        return None;
    }
    let host = authority
        .strip_suffix(":443")
        .unwrap_or(authority)
        .to_ascii_lowercase();
    let host = host.strip_prefix("www.").unwrap_or(&host);
    matches!(
        host,
        "google.com"
            | "google.fr"
            | "google.co.uk"
            | "google.de"
            | "google.es"
            | "google.it"
            | "google.ca"
            | "google.be"
            | "google.ch"
            | "google.com.au"
            | "google.co.jp"
    )
    .then(|| &url[..url.len() - path.len()])
}

pub fn allowed(url: &str) -> bool {
    let url = url.to_ascii_lowercase();
    url.starts_with("https://") || url.starts_with("http://") || url == "about:blank"
}

/// Omnibox conversion, never executed as JavaScript or passed to a shell.
pub fn resolve(input: &str, engine: crate::preferences::Engine, custom: &str) -> Option<String> {
    let input = input.trim();
    if input == DEMO_URL {
        return Some(DEMO_URL.into());
    }
    if input.is_empty() || input == HOME {
        return Some(HOME.into());
    }
    if input.chars().any(char::is_control) {
        return None;
    }
    if allowed(input) {
        return Some(input.to_owned());
    }
    let authority = input.split('/').next().unwrap_or("");
    let local = authority == "localhost"
        || authority.starts_with("localhost:")
        || authority.starts_with("127.0.0.1:");
    if local && !input.contains(char::is_whitespace) {
        return Some(format!("http://{input}"));
    }
    if let Some((scheme, _)) = input.split_once(':') {
        if !scheme.is_empty()
            && scheme
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || "+-.".contains(c))
            && !scheme.contains('.')
        {
            return None;
        }
    }
    if !input.contains(char::is_whitespace) && authority.contains('.') && !authority.contains('@') {
        return Some(format!("https://{input}"));
    }
    Some(search(input, engine, custom))
}
pub fn search(input: &str, engine: crate::preferences::Engine, custom: &str) -> String {
    let words = encode_query(input.trim());
    if engine == crate::preferences::Engine::CUSTOM {
        if custom.is_empty() {
            return format!("{}{}", crate::preferences::Engine::default().query, words);
        }
        return custom.replace("%s", &words);
    }
    format!("{}{}", engine.query, words)
}
pub(crate) fn encode_query(input: &str) -> String {
    input
        .as_bytes()
        .iter()
        .map(|&c| {
            if c.is_ascii_alphanumeric() || b"-_.~".contains(&c) {
                (c as char).to_string()
            } else {
                format!("%{c:02X}")
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::{allowed, HOME};
    fn resolve(input: &str) -> Option<String> {
        super::resolve(input, crate::preferences::ENGINES[1], "")
    }
    #[test]
    fn web_addresses_and_local_development() {
        assert_eq!(
            resolve(" example.com/path ").as_deref(),
            Some("https://example.com/path")
        );
        assert_eq!(
            resolve("HTTPS://example.com").as_deref(),
            Some("HTTPS://example.com")
        );
        assert_eq!(
            resolve("localhost:8000/a").as_deref(),
            Some("http://localhost:8000/a")
        );
        assert_eq!(resolve("").as_deref(), Some(HOME));
    }
    #[test]
    fn searches_escape_unicode_and_query_delimiters() {
        assert_eq!(
            resolve("été & mer").as_deref(),
            Some("https://duckduckgo.com/?q=%C3%A9t%C3%A9%20%26%20mer")
        );
    }
    #[test]
    fn rejects_active_and_local_schemes() {
        for value in [
            "javascript:alert(1)",
            "file:///C:/secret",
            "data:text/html,test",
            "ms-settings:privacy",
            "a\nb",
        ] {
            assert!(resolve(value).is_none(), "{value}");
            assert!(!allowed(value));
        }
    }

    #[test]
    fn only_dedicated_google_verification_pages_are_transient() {
        assert_eq!(
            super::google_verification_home(
                "https://www.google.fr/sorry/index?continue=https%3A&q=temporary"
            ),
            Some("https://www.google.fr/")
        );
        for url in [
            "https://google.com/search?q=sorry",
            "https://google.com/sorry-news",
            "https://google.com.example.org/sorry/index",
            "https://google.com@example.org/sorry",
            "https://accounts.google.com/sorry",
            "https://example.org/?next=google.com/sorry",
        ] {
            assert_eq!(super::google_verification_home(url), None);
        }
    }
}
