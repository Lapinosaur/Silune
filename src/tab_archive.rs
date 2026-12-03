use crate::*;
use rusqlite::{params, Connection, OptionalExtension};

pub(crate) const SCHEMA: &str = "
CREATE TABLE IF NOT EXISTS archived_tabs (
    id INTEGER PRIMARY KEY AUTOINCREMENT, store INTEGER NOT NULL, url TEXT NOT NULL,
    title TEXT NOT NULL, closed INTEGER NOT NULL, UNIQUE(store,url)
);
CREATE INDEX IF NOT EXISTS archived_tabs_recent ON archived_tabs(store,closed DESC,id DESC);
CREATE INDEX IF NOT EXISTS archived_tabs_expiry ON archived_tabs(closed);
CREATE TRIGGER IF NOT EXISTS archived_tab_added AFTER INSERT ON archived_tabs BEGIN
 UPDATE library_revision SET revision=revision+1 WHERE id=1;
END;
CREATE TRIGGER IF NOT EXISTS archived_tab_removed AFTER DELETE ON archived_tabs BEGIN
 UPDATE library_revision SET revision=revision+1 WHERE id=1;
END;
CREATE TRIGGER IF NOT EXISTS forget_profile_archive AFTER DELETE ON profiles BEGIN
 DELETE FROM archived_tabs WHERE store=OLD.id;
END;
CREATE TRIGGER IF NOT EXISTS forget_space_archive AFTER DELETE ON spaces BEGIN
 DELETE FROM archived_tabs WHERE store=-OLD.id;
END;";

const PRUNE: &str = "DELETE FROM archived_tabs WHERE closed < unixepoch()-2592000";

pub(crate) fn prune(db: &Connection) -> rusqlite::Result<()> {
    db.execute(PRUNE, [])?;
    Ok(())
}

fn address(raw: &str) -> Option<String> {
    if local_document::path(raw).is_some() {
        return Some(raw.to_owned());
    }
    crate::shield::host(raw)?;
    if raw.contains('\\') || raw.chars().any(char::is_control) {
        return None;
    }
    let (scheme, rest) = raw.split_once("://")?;
    let end = rest.find(['/', '?', '#']).unwrap_or(rest.len());
    let authority = rest[..end].rsplit('@').next()?;
    Some(format!("{scheme}://{authority}{}", &rest[end..]))
}

#[cfg(test)]
fn record(db: &Connection, store: i64, raw: &str, title: &str) -> rusqlite::Result<()> {
    let tx = db.unchecked_transaction()?;
    record_in(&tx, store, raw, title)?;
    tx.commit()
}

fn archive_copy(
    tx: &rusqlite::Transaction<'_>,
    store: i64,
    tab: &Tab,
    sharing: bool,
) -> rusqlite::Result<()> {
    if sharing {
        if let Some(twin) = &tab.twin {
            if !twin_idle::archive_once(tx, twin.id)? {
                return Ok(());
            }
        }
    }
    record_in(tx, store, &tab.url, tab.preview_title())
}

fn record_in(
    tx: &rusqlite::Transaction<'_>,
    store: i64,
    raw: &str,
    title: &str,
) -> rusqlite::Result<()> {
    let Some(url) = address(raw) else {
        return Ok(());
    };
    let title = if raw != url || title.trim().is_empty() {
        &url
    } else {
        title
    };
    prune(tx)?;
    tx.execute(
        "INSERT OR REPLACE INTO archived_tabs(store,url,title,closed) VALUES(?,?,?,unixepoch())",
        params![store, url, title],
    )?;
    tx.execute(
        "DELETE FROM archived_tabs WHERE id IN (
            SELECT id FROM archived_tabs WHERE store=? ORDER BY closed DESC,id DESC LIMIT -1 OFFSET 500)",
        [store],
    )?;
    Ok(())
}

pub(crate) fn rows(db: &Connection, store: i64) -> rusqlite::Result<Vec<serde_json::Value>> {
    prune(db)?;
    let mut q = db.prepare("SELECT id,url,title,closed FROM archived_tabs WHERE store=? ORDER BY closed DESC,id DESC LIMIT 500")?;
    let items = q.query_map([store], |r| {
        Ok(serde_json::json!([
            r.get::<_, i64>(0)?.to_string(),
            r.get::<_, String>(1)?,
            r.get::<_, String>(2)?,
            r.get::<_, i64>(3)?
        ]))
    })?;
    items.collect()
}

impl App {
    pub(crate) unsafe fn retire_split(&mut self, pair: [u64; 2]) -> Result<()> {
        let current = self.split == Some(pair);
        let (space, tabs, mut snapshot) = if current {
            (self.spaces.id, &self.tabs, self.current_deck_snapshot())
        } else if let Some((&space, deck)) = self
            .spaces
            .parked
            .iter()
            .find(|(_, deck)| deck.split == Some(pair))
        {
            (space, &deck.tabs, deck.snapshot())
        } else {
            return Ok(());
        };
        let mut positions: Vec<_> = tabs
            .iter()
            .enumerate()
            .filter(|(_, t)| pair.contains(&t.id))
            .map(|(i, t)| (i, t.id))
            .collect();
        if positions.len() != 2
            || positions
                .iter()
                .any(|&(i, _)| address(&tabs[i].url).is_none())
        {
            return Ok(());
        }
        for &(index, _) in &positions {
            if !self.twins_allow_retirement(&tabs[index])? {
                return Ok(());
            }
        }
        let mut records = Vec::new();
        if current {
            for &(index, _) in &positions {
                if let Some(record) = self.closed_record(index)? {
                    records.push(record);
                }
            }
        }
        let store = self.storage_key(space, tabs[positions[0].0].profile)?;
        positions.reverse();
        let mut active = snapshot["active"].as_u64().unwrap_or_default() as usize;
        let entries = snapshot["tabs"].as_array_mut().unwrap();
        for &(index, _) in &positions {
            entries.remove(index);
            if index < active {
                active -= 1;
            }
            active = active.min(entries.len().saturating_sub(1));
        }
        snapshot["active"] = active.into();
        snapshot["split"] = serde_json::Value::Null;
        let persist = || -> rusqlite::Result<()> {
            let tx = self.library.unchecked_transaction()?;
            for &(i, _) in &positions {
                archive_copy(&tx, store, &tabs[i], self.share_tabs)?;
            }
            if session::write_deck(&tx, self.window_slot, space, &snapshot)? == 0 {
                return Err(rusqlite::Error::QueryReturnedNoRows);
            }
            if current {
                session::write_window(&tx, self.window_slot, self.window_preferences(), &snapshot)?;
            }
            tx.commit()
        };
        persist().map_err(spaces::database_error)?;
        if current {
            self.animate_closed_tabs(&positions);
            for &(i, _) in &positions {
                self.tabs.remove(i);
            }
            self.active = active;
            self.split = None;
            for record in records {
                self.remember_tab(record);
            }
        } else if let Some(deck) = self.spaces.parked.get_mut(&space) {
            for &(_, id) in &positions {
                deck.remove_transferred(id);
            }
        }
        for id in pair {
            self.media_chrome.forget(id);
            self.extension_panels.retain(|panel| panel.owner_tab != id);
            self.workspace.forget_tab(id);
            self.site_protection.close(id);
        }
        if current {
            self.reveal_active();
            self.layout();
            self.invalidate();
        }
        if let Some(history) = self.current().filter(|t| t.url == library::HIST) {
            self.refresh_history(history.id)?;
        }
        Ok(())
    }

    pub(crate) unsafe fn retire_tab(&mut self, id: u64) -> Result<()> {
        if self.private_folder.is_some() {
            return Ok(());
        }
        if let Some(tab) = self.tabs.iter().find(|t| t.id == id) {
            if !self.twins_allow_retirement(tab)? {
                return Ok(());
            }
            let tx = self
                .library
                .unchecked_transaction()
                .map_err(spaces::database_error)?;
            archive_copy(&tx, tab.history_store.get(), tab, self.share_tabs)
                .map_err(spaces::database_error)?;
            tx.commit().map_err(spaces::database_error)?;
            self.close_tab(id)?;
        } else if let Some((space, index, profile)) =
            self.spaces.parked.iter().find_map(|(&space, deck)| {
                let index = deck.tabs.iter().position(|tab| tab.id == id)?;
                Some((space, index, deck.tabs[index].profile))
            })
        {
            let store = self.storage_key(space, profile)?;
            if !self.twins_allow_retirement(&self.spaces.parked[&space].tabs[index])? {
                return Ok(());
            }
            let deck = self.spaces.parked.get_mut(&space).unwrap();
            deck.retire(index, |tab, snapshot| {
                let tx = self.library.unchecked_transaction()?;
                archive_copy(&tx, store, tab, self.share_tabs)?;
                if session::write_deck(&tx, self.window_slot, space, snapshot)? == 0 {
                    return Err(rusqlite::Error::QueryReturnedNoRows);
                }
                tx.commit()
            })
            .map_err(spaces::database_error)?;
            self.site_protection.close(id);
            self.workspace.forget_tab(id);
        } else {
            return Ok(());
        }
        if let Some(history) = self.current().filter(|t| t.url == library::HIST) {
            self.refresh_history(history.id)?;
        }
        Ok(())
    }

    pub(crate) unsafe fn restore_archive_entry(&mut self, owner: u64, key: &str) -> Result<()> {
        let Some((token, id)) = key.split_once('-') else {
            return Ok(());
        };
        let (Ok(token), Ok(id)) = (u128::from_str_radix(token, 16), id.parse::<i64>()) else {
            return Ok(());
        };
        let Some(tab) = self.history_source(owner, token) else {
            return Ok(());
        };
        let Some(web) = &tab.web else { return Ok(()) };
        let store = tab.history_store.get();
        if store != self.spaces.store || browser::take_string(|p| web.Source(p))? != "about:blank" {
            return Ok(());
        }
        if self.tabs.len() >= 32 {
            return web.ExecuteScript(
                PCWSTR(wide("document.getElementById('history-notice')?.replaceChildren('This space is full. Close a tab and try again.')").as_ptr()),
                None,
            );
        }
        let candidate: Option<String> = self.library.query_row(
            "SELECT url FROM archived_tabs WHERE id=? AND store=? AND closed>=unixepoch()-2592000",
            params![id, store], |row| row.get(0),
        ).optional().map_err(spaces::database_error)?;
        if candidate
            .as_deref()
            .and_then(local_document::path)
            .is_some_and(|path| !path.is_file())
        {
            return web.ExecuteScript(w!("document.getElementById('history-notice')?.replaceChildren('File unavailable. Check its location and try again.')"), None);
        }
        let entry = self
            .library
            .query_row(
                "DELETE FROM archived_tabs WHERE id=? AND store=? AND closed>=unixepoch()-2592000
             RETURNING url,title,closed",
                params![id, store],
                |r| {
                    Ok((
                        r.get::<_, String>(0)?,
                        r.get::<_, String>(1)?,
                        r.get::<_, i64>(2)?,
                    ))
                },
            )
            .optional()
            .map_err(spaces::database_error)?;
        if let Some((url, title, closed)) = entry {
            if address(&url).as_deref() == Some(url.as_str()) {
                let reopened = if local_document::path(&url).is_some() {
                    self.add_selected_file(url.clone())
                } else {
                    self.add_tab(url.clone())
                };
                if let Err(error) = reopened {
                    self.library.execute(
                        "INSERT OR IGNORE INTO archived_tabs(id,store,url,title,closed) VALUES(?,?,?,?,?)",
                        params![id,store,url,title,closed],
                    ).map_err(spaces::database_error)?;
                    return Err(error);
                }
            }
        }
        self.refresh_history(owner)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn failed_parked_save_keeps_tab_and_rolls_back_archive() -> rusqlite::Result<()> {
        let db = library::open(true)?;
        let mut deck = spaces::Deck::default();
        deck.tabs
            .push(Tab::new(1, "https://parked.test/".into(), 1));
        let original = deck.snapshot();
        let result = deck.retire(0, |tab, snapshot| {
            let tx = db.unchecked_transaction()?;
            record_in(&tx, 1, &tab.url, "Parked")?;
            tx.execute_batch(
                "CREATE TEMP TRIGGER reject_deck BEFORE UPDATE OF deck ON spaces
                BEGIN SELECT RAISE(ABORT, 'disk write failed'); END;",
            )?;
            session::write_deck(&tx, 1, 1, snapshot)?;
            tx.commit()
        });
        assert!(result.is_err());
        assert_eq!(deck.snapshot(), original);
        assert!(rows(&db, 1)?.is_empty());
        Ok(())
    }

    #[test]
    fn archive_limit_deduplication_and_profile_cleanup() -> rusqlite::Result<()> {
        let db = library::open(true)?;
        record(&db, 2, "https://other.test/", "Other profile")?;
        for n in 0..501 {
            record(&db, 1, &format!("https://example.test/{n}"), "Example")?;
        }
        record(
            &db,
            1,
            "https://user:pass@example.test/1",
            "Sensitive original URL",
        )?;
        let entries = rows(&db, 1)?;
        assert_eq!(entries.len(), 500);
        assert_eq!(entries[0][1], "https://example.test/1");
        assert_eq!(entries[0][2], "https://example.test/1");
        assert!(!entries.iter().any(|r| r[1] == "https://example.test/0"));
        library::clear_histories(&db, &[1])?;
        assert!(rows(&db, 1)?.is_empty());
        assert_eq!(rows(&db, 2)?.len(), 1);
        Ok(())
    }
}
