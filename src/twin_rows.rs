use crate::*;
use rusqlite::{params, Connection};
use std::collections::BTreeMap;

pub(crate) const SCHEMA: &str = "
CREATE TABLE IF NOT EXISTS twin_rows(twin INTEGER PRIMARY KEY,position INTEGER NOT NULL,title TEXT NOT NULL DEFAULT '',name TEXT);
CREATE TRIGGER IF NOT EXISTS add_twin_row AFTER INSERT ON shared_tabs BEGIN
INSERT INTO twin_rows(twin,position) VALUES(NEW.id,NEW.id); END;
CREATE TRIGGER IF NOT EXISTS remove_twin_row AFTER DELETE ON shared_tabs BEGIN
DELETE FROM twin_rows WHERE twin=OLD.id; END;
INSERT OR IGNORE INTO twin_rows(twin,position) SELECT id,id FROM shared_tabs;";
fn order(db: &Connection, id: i64) -> rusqlite::Result<Vec<i64>> {
    let mut q=db.prepare_cached("SELECT t.id FROM shared_tabs t JOIN shared_tabs source ON source.id=? AND t.space=source.space AND t.epoch=source.epoch JOIN twin_rows r ON r.twin=t.id ORDER BY r.position,t.id")?;
    let rows = q.query_map([id], |r| r.get(0))?;
    rows.collect()
}
fn place(db: &Connection, id: i64, pivot: i64, after: bool) -> rusqlite::Result<()> {
    let mut ids = order(db, id)?;
    let Some(old) = ids.iter().position(|n| *n == id) else {
        return Ok(());
    };
    ids.remove(old);
    let Some(at) = ids
        .iter()
        .position(|n| *n == pivot)
        .map(|i| i + usize::from(after))
    else {
        return Ok(());
    };
    if old == at {
        return Ok(());
    }
    ids.insert(at, id);
    let mut update =
        db.prepare_cached("UPDATE twin_rows SET position=? WHERE twin=? AND position<>?1")?;
    for (i, id) in ids.iter().enumerate() {
        update.execute(params![i, id])?;
    }
    Ok(())
}
pub(crate) fn seed(db: &Connection, tabs: &[Tab], tab: &Tab, id: i64) -> rusqlite::Result<()> {
    db.execute(
        "UPDATE twin_rows SET title=?,name=? WHERE twin=?",
        params![tab.title, tab.named.then_some(&tab.title), id],
    )?;
    let Some(slot) = tabs.iter().position(|t| t.id == tab.id) else {
        return Ok(());
    };
    if let Some(next) = tabs[slot + 1..].iter().find_map(|t| t.twin.as_ref()) {
        place(db, id, next.id, false)?;
    } else if let Some(previous) = tabs[..slot].iter().rev().find_map(|t| t.twin.as_ref()) {
        place(db, id, previous.id, true)?;
    }
    Ok(())
}
pub(crate) fn publish_name(db: &Connection, tab: &Tab) -> rusqlite::Result<()> {
    if let Some(twin) = &tab.twin {
        db.execute("UPDATE twin_rows SET name=?1,title=CASE WHEN ?1 IS NULL THEN ?2 ELSE title END WHERE twin=?3",params![tab.named.then_some(&tab.title),tab.title,twin.id])?;
    }
    Ok(())
}
pub(crate) fn document_title(db: &Connection, tab: &Tab, title: &str) -> rusqlite::Result<()> {
    if let Some(twin) = &tab.twin {
        db.execute("UPDATE twin_rows SET title=?1 WHERE twin=?2 AND title<>?1 AND EXISTS(SELECT 1 FROM shared_tabs WHERE id=?2 AND url=?3)",params![title,twin.id,tab.url])?;
    }
    Ok(())
}
impl App {
    pub(crate) fn move_neighbor(&self, index: usize, forward: bool) -> Option<usize> {
        let tab = self.tabs.get(index)?;
        if tab.pinned {
            return None;
        }
        let same = |t: &Tab| !t.pinned && t.group == tab.group;
        if forward {
            self.tabs[index + 1..]
                .iter()
                .position(same)
                .map(|i| index + 1 + i)
        } else {
            self.tabs[..index].iter().rposition(same)
        }
    }
    pub(crate) unsafe fn move_tab_row(&mut self, index: usize, forward: bool) -> Result<()> {
        let Some(other) = self.move_neighbor(index, forward) else {
            return Ok(());
        };
        self.move_tab_to_row(index, other)
    }
    pub(crate) unsafe fn move_tab_to_row(&mut self, index: usize, other: usize) -> Result<()> {
        let forward = index < other;
        let active = self.current().map(|t| t.id);
        if self.share_tabs {
            if let Some((id, pivot)) = self.tabs[index]
                .twin
                .as_ref()
                .zip(self.tabs[other].twin.as_ref())
            {
                let tx = self
                    .library
                    .transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)
                    .map_err(spaces::database_error)?;
                place(&tx, id.id, pivot.id, forward).map_err(spaces::database_error)?;
                tx.commit().map_err(spaces::database_error)?;
            }
        }
        if index < other {
            self.tabs[index..=other].rotate_left(1);
        } else {
            self.tabs[other..=index].rotate_right(1);
        }
        self.active = self
            .tabs
            .iter()
            .position(|t| Some(t.id) == active)
            .unwrap_or(0);
        self.reveal_active();
        self.layout();
        self.invalidate();
        Ok(())
    }
    pub(crate) fn follow_twin_rows(&mut self, epoch: i64) -> rusqlite::Result<bool> {
        let mut q=self.library.prepare_cached("SELECT twin,title,name FROM twin_rows r JOIN shared_tabs t ON t.id=r.twin WHERE t.space=? AND t.epoch=? ORDER BY r.position,t.id")?;
        let mut rows = q.query(params![self.spaces.id, epoch])?;
        let mut sequence = Vec::new();
        let mut changed = false;
        while let Some(row) = rows.next()? {
            let id: i64 = row.get(0)?;
            let Some(tab) = self
                .tabs
                .iter_mut()
                .find(|t| t.twin.as_ref().is_some_and(|t| t.id == id))
            else {
                continue;
            };
            let title: String = row.get(1)?;
            let name: Option<String> = row.get(2)?;
            let named = name.is_some();
            let label = name.as_deref().unwrap_or(&title);
            if tab.named != named || (!label.is_empty() && label != tab.title) {
                tab.named = named;
                if !label.is_empty() {
                    tab.title = label.into();
                }
                changed = true;
            }
            sequence.push((id, tab.id));
        }
        drop(rows);
        drop(q);
        // Local-only tabs stay behind their previous twin as its row moves.
        let mut local = BTreeMap::<Option<i64>, Vec<u64>>::new();
        let mut previous = None;
        for tab in &self.tabs {
            if let Some(twin) = tab
                .twin
                .as_ref()
                .filter(|t| sequence.iter().any(|(id, _)| *id == t.id))
            {
                previous = Some(twin.id);
            } else {
                local.entry(previous).or_default().push(tab.id);
            }
        }
        let mut wanted = local.remove(&None).unwrap_or_default();
        for (twin, id) in sequence {
            wanted.push(id);
            wanted.extend(local.remove(&Some(twin)).unwrap_or_default());
        }
        if wanted.iter().copied().ne(self.tabs.iter().map(|t| t.id)) {
            let active = self.current().map(|t| t.id);
            let previous = std::mem::take(&mut self.tabs);
            let mut by_id: BTreeMap<_, _> = previous.into_iter().map(|t| (t.id, t)).collect();
            self.tabs = wanted
                .into_iter()
                .filter_map(|id| by_id.remove(&id))
                .collect();
            self.active = self
                .tabs
                .iter()
                .position(|t| Some(t.id) == active)
                .unwrap_or(0);
            changed = true;
        }
        Ok(changed)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn simultaneous_move_and_rename_keep_both_committed_fields() {
        use std::sync::{Arc, Barrier};
        let path = std::env::temp_dir().join(format!(
            "Aeris-Order-{:032x}.sqlite",
            unsafe { CoCreateGuid().unwrap() }.to_u128()
        ));
        let db = Connection::open(&path).unwrap();
        db.execute_batch("CREATE TABLE shared_tabs(id INTEGER PRIMARY KEY,space INTEGER,epoch INTEGER,url TEXT);").unwrap();
        db.execute_batch(SCHEMA).unwrap();
        db.execute_batch(
            "INSERT INTO shared_tabs VALUES(1,1,1,'https://a.test'),(2,1,1,'https://b.test')",
        )
        .unwrap();
        let barrier = Arc::new(Barrier::new(2));
        std::thread::scope(|scope| {
            for moving in [true, false] {
                let path = &path;
                let barrier = Arc::clone(&barrier);
                scope.spawn(move || {
                    let mut peer = Connection::open(path).unwrap();
                    peer.busy_timeout(std::time::Duration::from_secs(3))
                        .unwrap();
                    barrier.wait();
                    let tx = peer
                        .transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)
                        .unwrap();
                    if moving {
                        place(&tx, 1, 2, true).unwrap();
                    } else {
                        let mut tab = Tab::new(1, "https://a.test".into(), 1);
                        tab.named = true;
                        tab.title = "Research".into();
                        tab.twin = twins::Twin::restore(&serde_json::json!([
                            1,
                            1,
                            "https://a.test",
                            null
                        ]));
                        publish_name(&tx, &tab).unwrap();
                    }
                    tx.commit().unwrap();
                });
            }
        });
        assert_eq!(order(&db, 1).unwrap(), [2, 1]);
        assert_eq!(
            db.query_row("SELECT name FROM twin_rows WHERE twin=1", [], |r| r
                .get::<_, String>(0))
                .unwrap(),
            "Research"
        );
        drop(db);
        std::fs::remove_file(path).unwrap();
    }
}
