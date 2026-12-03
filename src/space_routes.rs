//! Site-to-Space routing applies to incoming links and page-opened tabs only.
use crate::workspace_settings::Item;
use crate::*;
use rusqlite::{params, Connection, OptionalExtension};

fn domain(value: &str) -> Option<String> {
    let value = value.trim().trim_start_matches("*.");
    let url = if value.contains("://") {
        value.to_string()
    } else {
        format!("https://{value}")
    };
    let host = shield::host(&url)?;
    let host = host.trim_matches(['[', ']']);
    let host = host
        .strip_prefix("www.")
        .filter(|s| s.contains('.'))
        .unwrap_or(host);
    if host.is_empty() || host.len() > 253 {
        return None;
    }
    if host.contains(':') {
        return host
            .parse::<std::net::Ipv6Addr>()
            .ok()
            .map(|a| a.to_string());
    }
    if host != "localhost" && !host.contains('.') {
        return None;
    }
    host.split('.')
        .all(|part| !part.is_empty() && part.chars().all(|c| c.is_alphanumeric() || c == '-'))
        .then(|| host.to_owned())
}

pub(super) fn destination(
    db: &Connection,
    url: &str,
    external: bool,
) -> rusqlite::Result<Option<i64>> {
    let Some(host) = shield::host(url).and_then(|h| domain(&h)) else {
        return Ok(None);
    };
    // Match on label boundaries; literal IPv6 addresses only match exactly.
    db.query_row("SELECT r.space FROM space_routes r JOIN spaces s ON s.id=r.space
       WHERE r.host=?1 OR (instr(?1,':')=0 AND r.host<>'' AND substr(?1,-length(r.host)-1)='.'||r.host)
          OR (?2 AND r.host='') ORDER BY length(r.host) DESC LIMIT 1",params![host,external],|r|r.get(0)).optional()
}

impl App {
    unsafe fn space_choices(&self) -> Result<Vec<(i64, String)>> {
        let mut st=self.library.prepare("SELECT s.id,p.name || ' / ' || s.name FROM ordered_spaces s JOIN profiles p ON p.id=s.profile ORDER BY p.id,s.position,s.id").map_err(spaces::database_error)?;
        let choices = st
            .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))
            .map_err(spaces::database_error)?
            .collect::<rusqlite::Result<Vec<_>>>()
            .map_err(spaces::database_error)?;
        Ok(choices)
    }
    pub(crate) unsafe fn edit_route(&mut self, raw: &str) -> Result<()> {
        let key = domain(raw)
            .ok_or_else(|| Error::new(E_INVALIDARG, "Enter a site, for example example.com."))?;
        self.pick_route_destination(&key)
    }
    unsafe fn pick_route_destination(&mut self, key: &str) -> Result<()> {
        let choices = self.space_choices()?;
        let mut labels = vec!["No rule".to_owned()];
        labels.extend(choices.iter().map(|(_, s)| s.clone()));
        let existing: Option<i64> = self
            .library
            .query_row("SELECT space FROM space_routes WHERE host=?", [key], |r| {
                r.get(0)
            })
            .optional()
            .map_err(spaces::database_error)?;
        let selected = choices
            .iter()
            .find(|(id, _)| Some(*id) == existing)
            .map(|(_, s)| s.as_str())
            .unwrap_or("No rule");
        match self.choose(
            self.left() + 35.,
            self.height * 0.34,
            labels.iter().map(String::as_str),
            selected,
        )? {
            None => {}
            Some(0) => {
                self.library
                    .execute("DELETE FROM space_routes WHERE host=?", [key])
                    .map_err(spaces::database_error)?;
            }
            Some(i) => {
                self.library
                    .execute(
                        "INSERT OR REPLACE INTO space_routes(host,space) VALUES(?,?)",
                        params![key, choices[i - 1].0],
                    )
                    .map_err(spaces::database_error)?;
            }
        }
        Ok(())
    }
    pub(crate) unsafe fn manage_routes(&mut self) -> Result<()> {
        let mut entries = vec![
            "Add site…".to_owned(),
            "Everything else from other apps…".to_owned(),
        ];
        let rules = {
            let mut st=self.library.prepare("SELECT r.host,p.name||' / '||s.name FROM space_routes r JOIN spaces s ON s.id=r.space JOIN profiles p ON p.id=s.profile WHERE r.host<>'' ORDER BY r.host").map_err(spaces::database_error)?;
            let v = st
                .query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))
                .map_err(spaces::database_error)?
                .collect::<rusqlite::Result<Vec<_>>>()
                .map_err(spaces::database_error)?;
            v
        };
        entries.extend(rules.iter().map(|(h, s)| format!("{h} → {s}")));
        match self.choose(
            self.left() + 35.,
            self.height * 0.34,
            entries.iter().map(String::as_str),
            "",
        )? {
            Some(0) => {
                let current = self
                    .current()
                    .and_then(|t| shield::host(&t.url))
                    .unwrap_or_default();
                self.ask_name(NameTarget::RouteHost, &current)?;
            }
            Some(1) => self.pick_route_destination("")?,
            Some(i) => self.pick_route_destination(&rules[i - 2].0)?,
            None => {}
        }
        Ok(())
    }
    pub(crate) unsafe fn open_external_link(&mut self, url: String) -> Result<()> {
        self.open_external_links(std::iter::once(url))
    }
    pub(crate) unsafe fn open_external_links(
        &mut self,
        urls: impl Iterator<Item = String>,
    ) -> Result<()> {
        let regular = self.private_folder.is_none();
        let mut opened = false;
        for url in urls {
            let routed = if regular && self.workspace.on(Item::Routes) {
                destination(&self.library, &url, !self.workspace.on(Item::AskSpace))
                    .map_err(spaces::database_error)?
            } else {
                None
            };
            let mut remember = None;
            let target = if routed.is_none() && regular && self.workspace.on(Item::AskSpace) {
                let spaces = self.space_choices()?;
                let host = shield::host(&url).and_then(|h| domain(&h));
                let previous: Option<i64> = self
                    .library
                    .query_row(
                        "SELECT space FROM link_choices WHERE site=?",
                        [&host],
                        |r| r.get(0),
                    )
                    .optional()
                    .map_err(spaces::database_error)?;
                let marked = previous
                    .and_then(|id| spaces.iter().position(|row| row.0 == id))
                    .or_else(|| spaces.iter().position(|row| row.0 == self.spaces.id))
                    .unwrap_or(0);
                let picker = link_chooser::Picker {
                    url: &url,
                    rows: &spaces,
                    marked,
                    offers_rule: host.is_some() && self.workspace.on(Item::Routes),
                };
                let Some((i, always)) = picker.show(self.hwnd)? else {
                    continue;
                };
                let id = spaces[i].0;
                if self
                    .library
                    .query_row(
                        "SELECT EXISTS(SELECT 1 FROM spaces WHERE id=?)",
                        [id],
                        |row| row.get::<_, bool>(0),
                    )
                    .map_err(spaces::database_error)?
                {
                    remember = host.map(|host| (host, id, always));
                    Some(id)
                } else {
                    self.status = "The selected space no longer exists.".into();
                    continue;
                }
            } else {
                routed
            };
            let delivered = target.is_some_and(|id| {
                id != self.spaces.id
                    && external_links::deliver_route(&self.library, Some(self.hwnd), id, &url)
            });
            if !delivered {
                if let Some(id) = target {
                    self.switch_space(id)?;
                }
            }
            if !opened || target.is_some() {
                if !delivered {
                    if self.tabs.len() >= 32 && !self.can_reuse_start_tab() {
                        self.status = "You can open up to 32 tabs in each space.".into();
                        continue;
                    }
                    self.open_foreground_destination(url)?;
                }
                if let Some((host, id, always)) = remember {
                    self.remember_link_choice(&host, id, always)?;
                }
                opened = true;
            } else if self.tabs.len() < 32 {
                self.append_tab(url)?;
                self.background_link(self.tabs.len() - 1)?;
            } else {
                self.status = "You can open up to 32 tabs in each space.".into();
                break;
            }
        }
        if self.tabs.is_empty() {
            self.add_tab(navigation::HOME.into())?;
        }
        self.layout();
        self.invalidate();
        Ok(())
    }
    fn remember_link_choice(&self, host: &str, id: i64, always: bool) -> Result<()> {
        let tx = self
            .library
            .unchecked_transaction()
            .map_err(spaces::database_error)?;
        tx.execute(
            "INSERT OR REPLACE INTO link_choices(site,space) VALUES(?,?)",
            params![host, id],
        )
        .map_err(spaces::database_error)?;
        tx.execute("DELETE FROM link_choices WHERE rowid IN (SELECT rowid FROM link_choices ORDER BY rowid DESC LIMIT -1 OFFSET 200)",[]).map_err(spaces::database_error)?;
        if always {
            tx.execute(
                "INSERT OR REPLACE INTO space_routes(host,space) VALUES(?,?)",
                params![host, id],
            )
            .map_err(spaces::database_error)?;
        }
        tx.commit().map_err(spaces::database_error)
    }
    unsafe fn background_link(&mut self, index: usize) -> Result<()> {
        let tab = &self.tabs[index];
        self.workspace.remember_used(tab.id);
        if !self.workspace.on(Item::Lazy) {
            self.wake_tab(tab)?;
        }
        Ok(())
    }
    pub(crate) unsafe fn open_site_link(
        &mut self,
        source_id: u64,
        url: String,
        background: bool,
        sized: bool,
    ) -> Result<()> {
        // Only the native popup path keeps the opener's WindowProxy. An unbound
        // about:blank destination could never receive the site's subsequent content.
        if url == "about:blank" {
            return Ok(());
        }
        if !sized && self.private_folder.is_none() && self.workspace.on(Item::Routes) {
            if let Some(id) =
                destination(&self.library, &url, false).map_err(spaces::database_error)?
            {
                if id != self.spaces.id {
                    if external_links::deliver_route(&self.library, Some(self.hwnd), id, &url) {
                        return Ok(());
                    }
                    self.switch_space(id)?;
                    return self.open_foreground_destination(url);
                }
            }
        }
        let source = self
            .tabs
            .iter()
            .position(|t| t.id == source_id)
            .unwrap_or(self.active);
        let opener = self
            .tabs
            .get(source)
            .filter(|t| !sized && !self.quick_window && t.id == source_id)
            .map(|t| back_swipe::Opener::new(t.id))
            .transpose()?;
        let group = self
            .tabs
            .get(source)
            .filter(|t| !t.pinned)
            .and_then(|t| t.group.clone());
        let insertion = self
            .workspace
            .link_position(&self.tabs, source, self.split, background);
        if self.tabs.len() < 32 && (background || self.workspace.front_beside()) {
            if let Some(parent) = self.tabs.get(source) {
                self.workspace
                    .link_run
                    .record(&self.tabs, parent.id, self.next_id);
            }
        }
        if !background || self.tabs.len() >= 32 {
            let old = self.tabs.len();
            self.add_tab_at(url, insertion, false)?;
            if self.tabs.len() > old {
                self.tabs[insertion].opener = opener;
                self.tabs[insertion].group = group;
                self.reveal_active();
                self.invalidate();
            }
            return Ok(());
        }
        self.append_tab(url)?;
        self.tabs[insertion..].rotate_right(1);
        if insertion <= self.active {
            self.active += 1;
        }
        self.tabs[insertion].opener = opener;
        self.tabs[insertion].group = group;
        self.background_link(insertion)?;
        self.animate_new_tab(self.tabs[insertion].id);
        self.reveal_active();
        self.layout();
        self.invalidate();
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn most_specific_route_matches_subdomains_and_external_fallback() {
        let db = library::open(true).unwrap();
        db.execute_batch("INSERT INTO spaces(profile,name) VALUES(1,'S2'),(1,'S3');INSERT INTO space_routes VALUES('example.org',2),('dev.example.org',3),('',1),('old.example.org',999)").unwrap();
        assert_eq!(domain("*.WWW.Example.org."), Some("example.org".into()));
        assert_eq!(
            destination(&db, "https://aa.dev.example.org/a", false).unwrap(),
            Some(3)
        );
        assert_eq!(
            destination(&db, "https://old.example.org", false).unwrap(),
            Some(2)
        );
        assert_eq!(
            destination(&db, "https://badexample.org", false).unwrap(),
            None
        );
        assert_eq!(
            destination(&db, "https://badexample.org", true).unwrap(),
            Some(1)
        );
        assert_eq!(destination(&db, "about:blank", true).unwrap(), None);
    }
}
