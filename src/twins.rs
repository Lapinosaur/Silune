use crate::*;
use rusqlite::params;

use std::collections::BTreeMap;

#[derive(Clone)]
pub struct Twin {
    pub id: i64,
    epoch: i64,
    pub(super) url: String,
    group: Option<String>,
}

impl Twin {
    pub fn snapshot(&self) -> serde_json::Value {
        serde_json::json!([self.id, self.epoch, self.url, self.group])
    }
    pub fn restore(value: &serde_json::Value) -> Option<Self> {
        let (id, epoch, url, group) = serde_json::from_value(value.clone()).ok()?;
        Some(Self {
            id,
            epoch,
            url,
            group,
        })
    }
}

impl App {
    pub(crate) fn toggle_twins(&mut self) -> Result<()> {
        let tx = self.library.transaction().map_err(spaces::database_error)?;
        tx.execute("DELETE FROM shared_tabs", [])
            .map_err(spaces::database_error)?;
        tx.execute(
            "UPDATE tab_sharing SET enabled=1-enabled,epoch=epoch+1 WHERE id=1",
            [],
        )
        .map_err(spaces::database_error)?;
        tx.commit().map_err(spaces::database_error)
    }

    pub(crate) fn forget_twin(&self, tab: &Tab) -> Result<()> {
        if let Some(twin) = &tab.twin {
            self.library
                .execute(
                    "DELETE FROM shared_tabs WHERE id=? AND epoch=?",
                    params![twin.id, twin.epoch],
                )
                .map_err(spaces::database_error)?;
        }
        Ok(())
    }

    pub(crate) unsafe fn sync_twins(&mut self) -> Result<()> {
        let (enabled, epoch): (bool, i64) = self
            .library
            .query_row(
                "SELECT enabled,epoch FROM tab_sharing WHERE id=1",
                [],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .map_err(spaces::database_error)?;
        let changed = enabled != self.share_tabs;
        self.share_tabs = enabled;
        if changed {
            self.invalidate();
        }
        if !enabled {
            if changed {
                for web in self.tabs.iter().filter_map(|t| t.web.as_ref()) {
                    let _ = web.ExecuteScript(
                        w!("window[Symbol.for('aeris.twinReading')]?.dispose()"),
                        None,
                    );
                }
            }
            return Ok(());
        }
        let space = self.spaces.id;
        let db_error = spaces::database_error;
        let tx = self
            .library
            .transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)
            .map_err(db_error)?;
        let mut shared: BTreeMap<i64, (String, Option<String>)> = {
            let mut query = tx.prepare("SELECT id,url,group_name FROM shared_tabs WHERE space=? AND epoch=? ORDER BY id").map_err(db_error)?;
            let rows = query
                .query_map([space, epoch], |r| Ok((r.get(0)?, (r.get(1)?, r.get(2)?))))
                .map_err(db_error)?;
            rows.collect::<rusqlite::Result<_>>().map_err(db_error)?
        };
        let mut updates = Vec::new();
        let mut seeds = Vec::new();
        let mut closed = Vec::new();
        for tab in &self.tabs {
            let prior = tab.twin.as_ref().filter(|t| t.epoch == epoch);
            if tab.pinned || !(tab.url.starts_with("https://") || tab.url.starts_with("http://")) {
                if let Some(t) = prior {
                    tx.execute("DELETE FROM shared_tabs WHERE id=?", [t.id])
                        .map_err(db_error)?;
                    shared.remove(&t.id);
                }
                if tab.twin.is_some() {
                    updates.push((tab.id, None));
                }
                continue;
            }
            let (id, url, group) = if let Some(prior) = prior {
                let Some((mut url, mut group)) = shared.remove(&prior.id) else {
                    if let Some(at) =
                        crate::twin_idle::archived_at(&tx, prior.id).map_err(db_error)?
                    {
                        if !tab.rest.retiring_twin.replace(true) {
                            tab.rest.retry_peer_check(0);
                        }
                        // A peer archived its copy. Keep this document until our own
                        // idle checks finish, or share it again after a new visit.
                        if tab.rest.touched() > at || tab.url != prior.url {
                            updates.push((tab.id, None));
                        }
                    } else {
                        closed.push(tab.id);
                    }
                    continue;
                };
                if tab.url != prior.url {
                    url = tab.url.clone();
                    twin_history::visit(&tx, prior.id, &url).map_err(db_error)?;
                    tx.execute(
                        "UPDATE shared_tabs SET url=? WHERE id=?",
                        params![url, prior.id],
                    )
                    .map_err(db_error)?;
                }
                if tab.group != prior.group {
                    group = tab.group.clone();
                    tx.execute(
                        "UPDATE shared_tabs SET group_name=? WHERE id=?",
                        params![group, prior.id],
                    )
                    .map_err(db_error)?;
                }
                if url == prior.url && group == prior.group {
                    continue;
                }
                (prior.id, url, group)
            } else {
                tx.execute(
                    "INSERT INTO shared_tabs(space,epoch,url,group_name) VALUES(?,?,?,?)",
                    params![space, epoch, tab.url, tab.group],
                )
                .map_err(db_error)?;
                let id = tx.last_insert_rowid();
                twin_rows::seed(&tx, &self.tabs, tab, id).map_err(db_error)?;
                twin_history::visit(&tx, id, &tab.url).map_err(db_error)?;
                seeds.push((tab.id, id));
                (id, tab.url.clone(), tab.group.clone())
            };
            updates.push((
                tab.id,
                Some(Twin {
                    id,
                    epoch,
                    url,
                    group,
                }),
            ));
        }
        tx.commit().map_err(db_error)?;
        for (local, twin) in seeds {
            self.seed_twin_history(local, twin)?;
        }
        let dirty = !closed.is_empty() || !updates.is_empty() || !shared.is_empty();
        for id in closed {
            if let Some(t) = self.tabs.iter_mut().find(|t| t.id == id) {
                t.twin = None;
            }
            self.remove_tab(id, false)?;
        }
        for (id, twin) in updates {
            let tab = self.tabs.iter_mut().find(|t| t.id == id).unwrap();
            let mut navigate = false;
            if let Some(twin) = &twin {
                if tab.url != twin.url {
                    tab.url = twin.url.clone();
                    navigate = true;
                }
                tab.group.clone_from(&twin.group);
            }
            tab.rest.retiring_twin.set(false);
            tab.twin = twin;
            if navigate {
                self.navigate_tab(id)?;
            }
        }
        for (id, (url, group)) in shared {
            if self.tabs.len() >= 32 {
                break;
            }
            self.append_tab(url.clone())?;
            let tab = self.tabs.last_mut().unwrap();
            tab.group = group.clone();
            tab.twin = Some(Twin {
                id,
                epoch,
                url,
                group,
            });
        }
        let row_changed = self.follow_twin_rows(epoch).map_err(db_error)?;
        if dirty || row_changed {
            self.reveal_active();
            self.layout();
            self.invalidate();
        }
        Ok(())
    }
}
