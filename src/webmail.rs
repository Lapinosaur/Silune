use crate::{desktop_settings::valid_mailto, navigation::encode_query};
fn decode(value: &str) -> Option<String> {
    let mut bytes = Vec::new();
    let mut it = value.bytes();
    while let Some(b) = it.next() {
        bytes.push(if b == b'%' {
            let a = (it.next()? as char).to_digit(16)?;
            let b = (it.next()? as char).to_digit(16)?;
            (a * 16 + b) as u8
        } else {
            b
        });
    }
    String::from_utf8(bytes).ok()
}
#[derive(Default)]
struct Draft {
    recipients: [Vec<String>; 3],
    subject: String,
    body: String,
}
impl Draft {
    fn parse(uri: &str) -> Option<Self> {
        if !valid_mailto(uri) {
            return None;
        }
        let rest = uri[7..].split('#').next()?;
        let (path, query) = rest.split_once('?').unwrap_or((rest, ""));
        let mut draft = Self::default();
        let mut subject = false;
        let mut body = false;
        for (key, value) in std::iter::once(("to", path)).chain(
            query
                .split('&')
                .map(|part| part.split_once('=').unwrap_or((part, ""))),
        ) {
            let key = decode(key)
                .unwrap_or_else(|| key.to_owned())
                .to_ascii_lowercase();
            let value = decode(value).unwrap_or_else(|| value.to_owned());
            match key.as_str() {
                "to" | "cc" | "bcc" => {
                    let list = &mut draft.recipients[match key.as_str() {
                        "to" => 0,
                        "cc" => 1,
                        _ => 2,
                    }];
                    let room = 50usize.saturating_sub(list.len());
                    list.extend(
                        value
                            .split(',')
                            .map(str::trim)
                            .filter(|address| {
                                !address.is_empty() && !address.chars().any(char::is_control)
                            })
                            .take(room)
                            .map(str::to_owned),
                    );
                }
                "subject" if !subject => {
                    subject = true;
                    draft.subject = value
                        .replace("\r\n", " ")
                        .replace(['\r', '\n'], " ")
                        .chars()
                        .filter(|c| !c.is_control())
                        .take(500)
                        .collect();
                }
                "body" if !body => {
                    body = true;
                    draft.body = value.replace("\r\n", "\n").replace('\r', "\n");
                }
                _ => {}
            }
        }
        Some(draft)
    }
    fn url(&self, provider: usize, body: &str) -> Option<String> {
        let [to, cc, bcc] = &self.recipients;
        let to = to.join(",");
        let cc = cc.join(",");
        let bcc = bcc.join(",");
        let proton = provider == 4;
        let mut base = match provider {
            1 => "https://mail.google.com/mail/?view=cm&fs=1".into(),
            2 => "https://outlook.live.com/mail/0/deeplink/compose".into(),
            3 => "https://app.fastmail.com/mail/compose".into(),
            4 => format!("mailto:{}", mail_addresses(&to)),
            _ => return None,
        };
        for (key, value) in [
            ("to", to.as_str()),
            ("cc", &cc),
            ("bcc", &bcc),
            (if provider == 1 { "su" } else { "subject" }, &self.subject),
            ("body", body),
        ] {
            if value.is_empty() || proton && key == "to" {
                continue;
            }
            base.push(if base.contains('?') { '&' } else { '?' });
            base.push_str(key);
            base.push('=');
            let encoded = if proton && matches!(key, "cc" | "bcc") {
                mail_addresses(value)
            } else {
                encode_query(value)
            };
            base.push_str(&encoded);
        }
        Some(if proton {
            format!(
                "https://mail.proton.me/inbox#mailto={}",
                encode_query(&base)
            )
        } else {
            base
        })
    }
}
fn mail_addresses(value: &str) -> String {
    encode_query(value)
        .replace("%40", "@")
        .replace("%2B", "+")
        .replace("%2C", ",")
}
pub(super) fn compose(uri: &str, provider: usize) -> Option<String> {
    let draft = Draft::parse(uri)?;
    let full = draft.url(provider, &draft.body)?;
    if full.len() <= 8000 {
        return Some(full);
    }
    let mut best = draft.url(provider, "")?;
    let boundaries: Vec<_> = draft.body.char_indices().map(|(i, _)| i).collect();
    let (mut first, mut end) = (0, boundaries.len());
    while first < end {
        let mid = first + (end - first) / 2;
        let trial = draft.url(provider, &draft.body[..boundaries[mid]])?;
        if trial.len() <= 8000 {
            best = trial;
            first = mid + 1;
        } else {
            end = mid;
        }
    }
    Some(best)
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn preserves_only_draft_fields_across_providers() {
        let uri="mailto:a+tag@example.test?Bcc=b@example.test&subject=First&subject=Later&body=a%0D%0Ab&unexpected=ignore#discard";
        for provider in 1..=4 {
            let url = compose(uri, provider).unwrap();
            assert!(!url.contains("ignore"));
            assert!(!url.contains("Later"));
            assert!(!url.contains("discard"));
            assert!(url.contains("First"));
        }
        let normalized =
            decode(compose(uri, 4).unwrap().split_once("#mailto=").unwrap().1).unwrap();
        assert_eq!(
            normalized,
            "mailto:a+tag@example.test?bcc=b@example.test&subject=First&body=a%0Ab"
        );
    }
    #[test]
    fn fits_unicode_drafts_to_webmail_url_limit() {
        let input = format!("mailto:a@example.test?body={}", "🧭".repeat(1500));
        for p in 1..=4 {
            let output = compose(&input, p).unwrap();
            assert!(output.len() <= 8000 && output.len() > 7900);
        }
    }
}
