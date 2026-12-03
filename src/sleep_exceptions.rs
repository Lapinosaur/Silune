use crate::*;
use rusqlite::{params, Connection};

// Profile zero denotes all profiles. Existing rows remain exact-host, profile-local rules.
pub(super) fn matches(db: &Connection, profile: i64, host: &str) -> rusqlite::Result<bool> {
    db.query_row(
        "SELECT EXISTS(SELECT 1 FROM awake_sites WHERE profile IN (0,?1) AND
        (host=?2 OR (substr(host,1,2)='*.' AND
        (substr(host,3)=?2 OR substr(?2,-length(host)+1)=substr(host,2)))))",
        params![profile, host],
        |r| r.get(0),
    )
}

fn rule(text: &str, children: bool) -> Option<String> {
    let host = text.trim().trim_end_matches('.').to_ascii_lowercase();
    if host.parse::<std::net::Ipv4Addr>().is_ok()
        || host
            .strip_prefix('[')
            .and_then(|v| v.strip_suffix(']'))
            .is_some_and(|v| v.parse::<std::net::Ipv6Addr>().is_ok())
    {
        return Some(host);
    }
    if host.len() > 253
        || !host.split('.').all(|s| {
            !s.is_empty()
                && s.len() <= 63
                && !s.starts_with('-')
                && !s.ends_with('-')
                && s.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'-')
        })
    {
        return None;
    }
    Some(if children { format!("*.{host}") } else { host })
}

impl App {
    pub(super) fn add_sleep_exception(
        &self,
        profile: i64,
        children: bool,
        text: &str,
    ) -> Result<()> {
        let host = rule(text, children)
            .ok_or_else(|| Error::new(E_INVALIDARG, "Enter a domain such as example.com."))?;
        self.toggle_awake(profile, &host, false)
    }

    pub(super) unsafe fn choose_sleep_scope(
        &mut self,
        profile: i64,
        host: Option<&str>,
    ) -> Result<()> {
        let x = self.left() + 35.;
        let y = self.height * 0.34;
        let Some(scope) = self.choose(x, y, ["This profile", "All profiles"].into_iter(), "")?
        else {
            return Ok(());
        };
        let Some(range) = self.choose(
            x,
            y,
            ["Exact host", "Domain and subdomains"].into_iter(),
            "",
        )?
        else {
            return Ok(());
        };
        let profile = if scope == 0 { profile } else { 0 };
        if let Some(host) = host {
            self.add_sleep_exception(profile, range == 1, host)
        } else {
            let hint = self
                .current()
                .and_then(|t| shield::host(&t.url))
                .unwrap_or_default();
            self.ask_name(NameTarget::AwakeHost(profile, range == 1), &hint)
        }
    }

    pub(super) unsafe fn manage_sleep_exceptions(&mut self) -> Result<()> {
        if self.private_folder.is_some() {
            return Ok(());
        }
        let profile = self.current().map_or(self.spaces.profile, |t| t.profile);
        let rules = {
            let mut st=self.library.prepare("SELECT profile,host FROM awake_sites WHERE profile IN(0,?) ORDER BY host,profile").map_err(spaces::database_error)?;
            let rows = st
                .query_map([profile], |r| {
                    Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?))
                })
                .map_err(spaces::database_error)?;
            rows.collect::<rusqlite::Result<Vec<_>>>()
                .map_err(spaces::database_error)?
        };
        let mut labels = vec!["Add domain\u{2026}".to_owned()];
        labels.extend(rules.iter().map(|(p, h)| {
            format!(
                "{h}\t{}",
                if *p == 0 {
                    "All profiles"
                } else {
                    "This profile"
                }
            )
        }));
        let x = self.left() + 35.;
        let y = self.height * 0.34;
        match self.choose(x, y, labels.iter().map(String::as_str), "")? {
            Some(0) => self.choose_sleep_scope(profile, None)?,
            Some(i) => {
                let (scope, host) = &rules[i - 1];
                let remove = format!("Remove {host}");
                if self.choose(x, y, [remove.as_str(), "Cancel"].into_iter(), "")? == Some(0) {
                    self.toggle_awake(*scope, host, true)?;
                }
            }
            None => {}
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn wildcard_matches_label_boundaries_and_scope_is_independent() {
        let db = Connection::open_in_memory().unwrap();
        db.execute_batch(workspace_settings::SCHEMA).unwrap();
        db.execute_batch("INSERT INTO awake_sites VALUES(1,'work.test'),(0,'*.music.test')")
            .unwrap();
        assert!(matches(&db, 1, "work.test").unwrap());
        assert!(!matches(&db, 2, "work.test").unwrap());
        assert!(!matches(&db, 1, "sub.work.test").unwrap());
        for h in ["music.test", "one.two.music.test"] {
            assert!(matches(&db, 2, h).unwrap());
        }
        for h in ["badmusic.test", "music.test.fake"] {
            assert!(!matches(&db, 2, h).unwrap());
        }
        assert_eq!(
            rule(" ExAmPle.COM. ", true).as_deref(),
            Some("*.example.com")
        );
        assert!(rule("bad.com/path", false).is_none());
    }
}
