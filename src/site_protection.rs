//! Per-profile site exceptions and temporary grants bound to a single tab and host.
use crate::*;
use std::collections::{BTreeMap, BTreeSet};

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum Kind {
    Ads,
    Popups,
}
#[derive(Clone, Copy, PartialEq, Eq, Default)]
enum Access {
    #[default]
    Block,
    Once,
    Visit,
    Always,
}
impl Access {
    fn label(self) -> &'static str {
        match self {
            Self::Block => "Blocked",
            Self::Once => "Next pop-up allowed",
            Self::Visit => "Allowed this visit",
            Self::Always => "Always allowed",
        }
    }
}

type Site = (Kind, i64, String);
type Visit = (Kind, i64, u64, String);

#[derive(Clone, Default)]
pub(crate) struct Rules {
    saved: Rc<RefCell<BTreeSet<Site>>>,
    visits: Rc<RefCell<BTreeMap<Visit, Access>>>,
}
impl Rules {
    fn access(&self, kind: Kind, profile: i64, tab: u64, host: &str) -> Access {
        if let Some(v) = self.visits.borrow().get(&(kind, profile, tab, host.into())) {
            *v
        } else if self.saved.borrow().contains(&(kind, profile, host.into())) {
            Access::Always
        } else {
            Access::Block
        }
    }
    pub(crate) fn is_allowed(&self, kind: Kind, profile: i64, tab: u64, site: &str) -> bool {
        shield::host(site).is_some_and(|h| self.access(kind, profile, tab, &h) != Access::Block)
    }
    pub(crate) fn allow_popup(&self, profile: i64, tab: u64, site: &str) -> bool {
        let Some(host) = shield::host(site) else {
            return false;
        };
        match self.access(Kind::Popups, profile, tab, &host) {
            Access::Once => {
                self.visits
                    .borrow_mut()
                    .remove(&(Kind::Popups, profile, tab, host));
                true
            }
            Access::Visit | Access::Always => true,
            Access::Block => false,
        }
    }
    pub(crate) fn enter(&self, profile: i64, tab: u64, url: &str) {
        let host = shield::host(url);
        self.visits.borrow_mut().retain(|(_, p, t, h), _| {
            *t != tab || (*p == profile && Some(h.as_str()) == host.as_deref())
        });
    }
    pub(crate) fn close(&self, tab: u64) {
        self.visits.borrow_mut().retain(|(_, _, t, _), _| *t != tab);
    }
    fn set(
        &self,
        db: &rusqlite::Connection,
        kinds: &[Kind],
        profile: i64,
        tab: u64,
        host: &str,
        access: Access,
    ) -> rusqlite::Result<()> {
        let tx = db.unchecked_transaction()?;
        for &kind in kinds {
            let (allow, block) = match kind {
                Kind::Ads => (
                    "INSERT OR IGNORE INTO blocking_exceptions VALUES(?,?)",
                    "DELETE FROM blocking_exceptions WHERE profile=? AND host=?",
                ),
                Kind::Popups => (
                    "INSERT OR IGNORE INTO popup_exceptions VALUES(?,?)",
                    "DELETE FROM popup_exceptions WHERE profile=? AND host=?",
                ),
            };
            tx.execute(
                if access == Access::Always {
                    allow
                } else {
                    block
                },
                rusqlite::params![profile, host],
            )?;
        }
        tx.commit()?;
        for &kind in kinds {
            let key = (kind, profile, host.to_owned());
            if access == Access::Always {
                self.saved.borrow_mut().insert(key);
            } else {
                self.saved.borrow_mut().remove(&key);
            }
            let visit = (kind, profile, tab, host.to_owned());
            if matches!(access, Access::Visit | Access::Once) {
                self.visits.borrow_mut().insert(visit, access);
            } else {
                self.visits.borrow_mut().remove(&visit);
            }
        }
        Ok(())
    }
    fn reload(&self, db: &rusqlite::Connection) -> rusqlite::Result<bool> {
        let mut next = BTreeSet::new();
        for (kind, sql) in [
            (Kind::Ads, "SELECT profile,host FROM blocking_exceptions"),
            (Kind::Popups, "SELECT profile,host FROM popup_exceptions"),
        ] {
            let mut q = db.prepare(sql)?;
            for item in q.query_map([], |r| Ok((kind, r.get(0)?, r.get(1)?)))? {
                next.insert(item?);
            }
        }
        let mut saved = self.saved.borrow_mut();
        if *saved == next {
            return Ok(false);
        }
        *saved = next;
        Ok(true)
    }
}
impl App {
    pub(crate) fn load_site_blocking(&self) -> Result<bool> {
        self.site_protection
            .reload(&self.library)
            .map_err(spaces::database_error)
    }
    pub(crate) fn protection_summary(&self) -> &'static str {
        if !self.shield.get() {
            return "Off";
        }
        let Some(t) = self.current() else {
            return "Open a website";
        };
        if shield::host(&t.url).is_none() {
            return "Open a website";
        }
        match (
            self.site_protection
                .is_allowed(Kind::Ads, t.profile, t.id, &t.url),
            self.site_protection
                .is_allowed(Kind::Popups, t.profile, t.id, &t.url),
        ) {
            (false, false) => "On",
            (true, true) => "Paused",
            _ => "Custom",
        }
    }
    pub(crate) unsafe fn protection_menu(&self, x: f32, y: f32) -> Result<()> {
        let Some(tab) = self.current() else {
            return Ok(());
        };
        let Some(host) = shield::host(&tab.url) else {
            return Ok(());
        };
        let current = |kind| {
            self.site_protection
                .access(kind, tab.profile, tab.id, &host)
        };
        let change = |kinds: &[Kind], access| {
            self.site_protection
                .set(&self.library, kinds, tab.profile, tab.id, &host, access)
                .map_err(spaces::database_error)
        };
        let ads = format!("Ads and trackers\t{}", current(Kind::Ads).label());
        let popups = format!("Pop-ups\t{}", current(Kind::Popups).label());
        let mut options = vec![
            ads.as_str(),
            popups.as_str(),
            "Pause both for this visit",
            "Reset site protection",
        ];
        if !self.shield.get() {
            options.push("Turn on the built-in blocker");
        }
        match self.choose(x, y, options.into_iter(), "")? {
            Some(index @ (0 | 1)) => {
                let kind = if index == 0 { Kind::Ads } else { Kind::Popups };
                let mut choices = vec![("Block", Access::Block)];
                if kind == Kind::Popups {
                    choices.push(("Allow next pop-up", Access::Once));
                }
                choices.push(("Allow this visit", Access::Visit));
                if self.private_folder.is_none() {
                    choices.push(("Always allow", Access::Always));
                }
                let selected = choices
                    .iter()
                    .find(|(_, scope)| *scope == current(kind))
                    .map_or("", |(s, _)| *s);
                if let Some(i) = self.choose(x, y, choices.iter().map(|c| c.0), selected)? {
                    change(&[kind], choices[i].1)?;
                }
            }
            Some(2) => {
                change(&[Kind::Ads, Kind::Popups], Access::Visit)?;
            }
            Some(3) => {
                change(&[Kind::Ads, Kind::Popups], Access::Block)?;
            }
            Some(4) => {
                self.shield.set(true);
                self.save_session().map_err(spaces::database_error)?;
            }
            _ => return Ok(()),
        }
        self.refresh_site_blocking()?;
        self.invalidate();
        Ok(())
    }
    pub(crate) unsafe fn toggle_site_blocking(&self) -> Result<()> {
        let Some(t) = self.current() else {
            return Ok(());
        };
        let Some(host) = shield::host(&t.url) else {
            return Ok(());
        };
        let next = if self
            .site_protection
            .is_allowed(Kind::Ads, t.profile, t.id, &t.url)
        {
            Access::Block
        } else {
            Access::Always
        };
        self.site_protection
            .set(&self.library, &[Kind::Ads], t.profile, t.id, &host, next)
            .map_err(spaces::database_error)?;
        self.refresh_site_blocking()
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn grants_follow_their_tab_profile_host_and_lifetime() -> rusqlite::Result<()> {
        let db = library::open(true)?;
        let rules = Rules::default();
        let h = "reader.test";
        let url = "https://reader.test/page";
        for (kind, access) in [(Kind::Ads, Access::Visit), (Kind::Popups, Access::Once)] {
            rules.set(&db, &[kind], 1, 7, h, access)?;
        }
        assert!(!rules.is_allowed(Kind::Ads, 2, 7, url));
        assert!(!rules.allow_popup(1, 8, url));
        assert!(rules.allow_popup(1, 7, url));
        assert!(!rules.allow_popup(1, 7, url));
        rules.enter(1, 7, url);
        assert!(rules.is_allowed(Kind::Ads, 1, 7, url));
        rules.enter(1, 7, "https://another.test/");
        assert!(!rules.is_allowed(Kind::Ads, 1, 7, url));
        rules.set(&db, &[Kind::Popups], 1, 7, h, Access::Always)?;
        let restored = Rules::default();
        restored.reload(&db)?;
        assert!(restored.allow_popup(1, 8, url));
        assert!(!restored.is_allowed(Kind::Ads, 1, 8, url));
        Ok(())
    }
}
