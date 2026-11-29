use crate::*;
use rusqlite::{params, Connection, OptionalExtension};
use webview2_com::CallDevToolsProtocolMethodCompletedHandler;

// WebView2 navigation entry IDs are scoped to one controller. Share HTTP(S)
// URLs and scroll coordinates, and reuse a native entry only in its own view.

pub const SCHEMA: &str = "
CREATE TABLE IF NOT EXISTS shared_visits(
    twin INTEGER NOT NULL, step INTEGER NOT NULL, url TEXT NOT NULL,
    x INTEGER, y INTEGER, PRIMARY KEY(twin,step));
CREATE TABLE IF NOT EXISTS shared_reading_details(twin INTEGER NOT NULL,step INTEGER NOT NULL,state TEXT NOT NULL,PRIMARY KEY(twin,step));
CREATE TRIGGER IF NOT EXISTS forget_reading_detail AFTER DELETE ON shared_visits BEGIN
DELETE FROM shared_reading_details WHERE twin=OLD.twin AND step=OLD.step; END;
CREATE TABLE IF NOT EXISTS shared_cursor(twin INTEGER PRIMARY KEY, step INTEGER NOT NULL);
CREATE TRIGGER IF NOT EXISTS forget_shared_history AFTER DELETE ON shared_tabs BEGIN
    DELETE FROM shared_cursor WHERE twin=OLD.id;
    DELETE FROM shared_visits WHERE twin=OLD.id;
END;
INSERT OR IGNORE INTO shared_visits(twin,step,url)
    SELECT id,0,url FROM shared_tabs WHERE NOT EXISTS(SELECT 1 FROM shared_cursor WHERE twin=id);
INSERT OR IGNORE INTO shared_cursor(twin,step) SELECT id,0 FROM shared_tabs;";

pub fn visit(db: &Connection, twin: i64, url: &str) -> rusqlite::Result<()> {
    let current: Option<(i64, String)> = db
        .query_row(
            "SELECT step,url FROM shared_cursor JOIN shared_visits USING(twin,step) WHERE twin=?",
            [twin],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .optional()?;
    if current.as_ref().is_some_and(|(_, here)| here == url) {
        return Ok(());
    }
    let next = current.map_or(0, |(step, _)| step + 1);
    db.execute(
        "DELETE FROM shared_visits WHERE twin=? AND (step>=? OR step<?)",
        params![twin, next, next - 255],
    )?;
    db.execute(
        "INSERT INTO shared_visits(twin,step,url) VALUES(?,?,?)",
        params![twin, next, url],
    )?;
    db.execute(
        "INSERT OR REPLACE INTO shared_cursor VALUES(?,?)",
        [twin, next],
    )?;
    Ok(())
}

#[derive(Clone, Copy, PartialEq)]
pub struct View {
    local: u64,
    generation: u64,
    twin: i64,
    step: i64,
}

#[derive(Clone)]
pub struct Reading {
    view: View,
    sampled: Option<(i64, i64)>,
    detail: Option<String>,
}

pub enum Update {
    Seed(i64, String, Vec<String>, usize),
    Sample(Reading, String, String, bool),
    Traverse(Traversal, Option<i64>),
}

#[derive(Clone)]
pub struct Traversal {
    local: u64,
    twin: i64,
    from: String,
    to: String,
    step: i64,
    delta: i64,
}

pub(crate) fn pages(history: &str) -> Option<(Vec<String>, usize)> {
    let value: serde_json::Value = serde_json::from_str(history).ok()?;
    let entries = value["entries"].as_array()?;
    let index = value["currentIndex"].as_u64()? as usize;
    if index >= entries.len() {
        return None;
    }
    let is_page = |n: usize| {
        entries[n]["url"]
            .as_str()
            .is_some_and(|s| s.starts_with("http://") || s.starts_with("https://"))
    };
    if !is_page(index) {
        return None;
    }
    let mut start = index;
    while start > 0 && index - start < 128 && is_page(start - 1) {
        start -= 1;
    }
    let mut end = index + 1;
    while end < entries.len() && end - start < 256 && is_page(end) {
        end += 1;
    }
    Some((
        entries[start..end]
            .iter()
            .map(|v| v["url"].as_str().unwrap().into())
            .collect(),
        index - start,
    ))
}

impl App {
    pub(crate) fn twin_source_changed(&mut self, local: u64, url: &str) -> Result<()> {
        if !self.share_tabs || !(url.starts_with("https://") || url.starts_with("http://")) {
            return Ok(());
        }
        let Some(twin) = self
            .tabs
            .iter_mut()
            .find(|tab| tab.id == local && !tab.pinned)
            .and_then(|tab| tab.twin.as_mut())
            .filter(|twin| twin.url != url)
        else {
            return Ok(());
        };
        // SourceChanged also fires for same-document navigations. Record each
        // committed address even when several changes occur in one timer tick.
        let error = spaces::database_error;
        let tx = self
            .library
            .transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)
            .map_err(error)?;
        let changed = tx
            .execute(
                "UPDATE shared_tabs SET url=? WHERE id=? AND url=?
            AND epoch=(SELECT epoch FROM tab_sharing WHERE enabled=1 AND id=1)",
                params![url, twin.id, twin.url],
            )
            .map_err(error)?;
        if changed != 0 {
            visit(&tx, twin.id, url).map_err(error)?;
            tx.commit().map_err(error)?;
            twin.url = url.to_owned();
        }
        Ok(())
    }

    pub(crate) unsafe fn seed_twin_history(&self, local: u64, twin: i64) -> Result<()> {
        let Some(tab) = self.tabs.iter().find(|t| t.id == local) else {
            return Ok(());
        };
        if let Some((pages, index)) = tab.keepsake.reopened_history() {
            emit(
                self.hwnd,
                Event::TwinHistory(Update::Seed(twin, tab.url.clone(), pages, index)),
            );
            return Ok(());
        }
        let Some(web) = &tab.web else {
            return Ok(());
        };
        let hwnd = self.hwnd;
        let url = tab.url.clone();
        web.CallDevToolsProtocolMethod(
            w!("Page.getNavigationHistory"),
            w!("{}"),
            &CallDevToolsProtocolMethodCompletedHandler::create(Box::new(move |r, data| {
                if let Some((pages, index)) = r.ok().and_then(|_| pages(&data)) {
                    emit(
                        hwnd,
                        Event::TwinHistory(Update::Seed(twin, url.clone(), pages, index)),
                    );
                }
                Ok(())
            })),
        )
    }

    pub(crate) unsafe fn handle_twin_history(&mut self, event: Update) -> Result<()> {
        let error = spaces::database_error;
        match event {
            Update::Seed(twin, url, entries, index) => {
                if entries.len() < 2 || entries[index] != url {
                    return Ok(());
                }
                let tx = self
                    .library
                    .transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)
                    .map_err(error)?;
                let initial: bool = tx
                    .query_row(
                        "SELECT COALESCE(COUNT(*)=1 AND MIN(step)=0 AND MIN(url)=?,0)
                     FROM shared_visits WHERE twin=?",
                        params![url, twin],
                        |r| r.get(0),
                    )
                    .map_err(error)?;
                if initial {
                    for (i, url) in entries.iter().enumerate() {
                        let step = i as i64 - index as i64;
                        if step != 0 {
                            tx.execute(
                                "INSERT INTO shared_visits(twin,step,url) VALUES(?,?,?)",
                                params![twin, step, url],
                            )
                            .map_err(error)?;
                        }
                    }
                }
                tx.commit().map_err(error)?;
            }
            Update::Sample(observed, url, data, leaving) => {
                let view = observed.view;
                let active = self.reading.as_ref().is_some_and(|r| r.view == view);
                if !active && !leaving {
                    return Ok(());
                }
                let Some((source, x, y, detail)) = twin_reading::unpack(&data) else {
                    return Ok(());
                };
                if source != url {
                    return Ok(());
                }
                let point = (x, y);
                if observed.sampled == Some(point) && observed.detail.as_ref() == Some(&detail) {
                    return Ok(());
                }
                let previous_x = observed.sampled.map(|p| p.0);
                let previous_y = observed.sampled.map(|p| p.1);
                let tx = self
                    .library
                    .transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)
                    .map_err(error)?;
                let changed=tx.execute(
                    "UPDATE shared_visits SET x=?1,y=?2 WHERE twin=?3 AND step=?4 AND url=?5
                      AND EXISTS(SELECT 1 FROM shared_cursor WHERE twin=?3 AND step=?4)
                      AND (?6 OR (x IS ?7 AND y IS ?8 AND
                            (SELECT state FROM shared_reading_details WHERE twin=?3 AND step=?4) IS ?9))",
                    params![x,y,view.twin,view.step,url,!leaving,previous_x,previous_y,observed.detail]
                ).map_err(error)?;
                if changed != 0 {
                    tx.execute(
                        "INSERT OR REPLACE INTO shared_reading_details VALUES(?,?,?)",
                        params![view.twin, view.step, detail],
                    )
                    .map_err(error)?;
                }
                tx.commit().map_err(error)?;
                if active {
                    let current = self.reading.as_mut().unwrap();
                    current.sampled = Some(point);
                    current.detail = Some(detail);
                }
            }
            Update::Traverse(request, native) => self.finish_traversal(request, native)?,
        }
        Ok(())
    }

    pub(crate) unsafe fn sync_reading(&mut self) -> Result<()> {
        if !self.share_tabs || self.settings_open || self.field_open {
            self.reading = None;
            return Ok(());
        }
        let Some(tab) = self.current().filter(|t| t.progress.ready) else {
            return Ok(());
        };
        let (Some(twin), Some(web)) = (&tab.twin, &tab.web) else {
            self.reading = None;
            return Ok(());
        };
        let at = self
            .library
            .query_row(
                "SELECT step,x,y,state FROM shared_cursor JOIN shared_visits USING(twin,step) LEFT JOIN shared_reading_details USING(twin,step)
             WHERE twin=? AND url=?",
                params![twin.id, tab.url],
                |r| {
                    let x:Option<i64>=r.get(1)?;
                    let y:Option<i64>=r.get(2)?;
                    Ok((r.get::<_,i64>(0)?,x.zip(y),r.get::<_,Option<String>>(3)?))
                },
            )
            .optional()
            .map_err(spaces::database_error)?;
        let Some((step, saved, detail)) = at else {
            return Ok(());
        };
        let view = View {
            local: tab.id,
            generation: tab.generation,
            twin: twin.id,
            step,
        };
        let url = tab.url.clone();
        if self.reading.as_ref().is_none_or(|r| r.view != view) {
            let script = twin_reading::install(&url, saved, detail.as_deref());
            web.ExecuteScript(PCWSTR(wide(&script).as_ptr()), None)?;
            self.reading = Some(Reading {
                view,
                sampled: saved,
                detail,
            });
            return Ok(());
        }
        self.sample_reading(false)
    }

    pub(crate) unsafe fn sample_reading(&self, leaving: bool) -> Result<()> {
        let Some(reading) = self.reading.clone() else {
            return Ok(());
        };
        let Some(tab) = self
            .current()
            .filter(|t| t.id == reading.view.local && t.generation == reading.view.generation)
        else {
            return Ok(());
        };
        let Some(web) = &tab.web else {
            return Ok(());
        };
        let hwnd = self.hwnd;
        let url = tab.url.clone();
        web.ExecuteScript(
            w!("window[Symbol.for('aeris.twinReading')]?.sample() ?? null"),
            &ExecuteScriptCompletedHandler::create(Box::new(move |r, data| {
                if r.is_ok() {
                    emit(
                        hwnd,
                        Event::TwinHistory(Update::Sample(
                            reading.clone(),
                            url.clone(),
                            data,
                            leaving,
                        )),
                    );
                }
                Ok(())
            })),
        )
    }

    pub(crate) unsafe fn step_twin_history(&self, delta: i64) -> Result<bool> {
        let Some(tab) = self.current() else {
            return Ok(false);
        };
        let (Some(twin), Some(web)) = (&tab.twin, &tab.web) else {
            return Ok(false);
        };
        if !self.share_tabs {
            return Ok(false);
        }
        let (id, from) = (twin.id, tab.url.clone());
        let error = spaces::database_error;
        let dest: Option<(i64, Option<String>)> = self
            .library
            .query_row(
                "SELECT c.step,dest.url FROM shared_cursor c
             JOIN shared_visits here ON here.twin=c.twin AND here.step=c.step
             LEFT JOIN shared_visits dest ON dest.twin=c.twin AND dest.step=c.step+?
             WHERE c.twin=? AND here.url=?",
                params![delta, id, from],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()
            .map_err(error)?;
        let Some((step, to)) = dest else {
            return Ok(false);
        };
        let Some(to) = to else {
            return Ok(true);
        };
        if !(to.starts_with("https://") || to.starts_with("http://")) {
            return Ok(false);
        }
        let request = Traversal {
            local: tab.id,
            twin: id,
            from,
            to,
            step,
            delta,
        };
        let hwnd = self.hwnd;
        web.CallDevToolsProtocolMethod(
            w!("Page.getNavigationHistory"),
            w!("{}"),
            &CallDevToolsProtocolMethodCompletedHandler::create(Box::new(move |r, data| {
                let entry = r
                    .ok()
                    .and_then(|_| serde_json::from_str::<serde_json::Value>(&data).ok())
                    .and_then(|history| {
                        let i = history["currentIndex"].as_i64()?.checked_add(delta)?;
                        let entry = history["entries"].get(usize::try_from(i).ok()?)?;
                        (entry["url"].as_str() == Some(request.to.as_str()))
                            .then(|| entry["id"].as_i64())
                            .flatten()
                    });
                emit(
                    hwnd,
                    Event::TwinHistory(Update::Traverse(request.clone(), entry)),
                );
                Ok(())
            })),
        )?;
        Ok(true)
    }

    unsafe fn finish_traversal(&mut self, request: Traversal, native: Option<i64>) -> Result<()> {
        let Some(tab) = self.tabs.get_mut(self.active).filter(|t| {
            t.id == request.local
                && t.url == request.from
                && t.twin.as_ref().is_some_and(|twin| twin.id == request.twin)
        }) else {
            return Ok(());
        };
        let Some(web) = &tab.web else {
            return Ok(());
        };
        if browser::take_string(|p| web.Source(p))? != request.from {
            return Ok(());
        }
        let error = spaces::database_error;
        let tx = self
            .library
            .transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)
            .map_err(error)?;
        let next = request.step + request.delta;
        let moved = tx
            .execute(
                "UPDATE shared_cursor SET step=?1 WHERE twin=?2 AND step=?3
             AND EXISTS(SELECT 1 FROM shared_visits WHERE twin=?2 AND step=?1 AND url=?4)",
                params![next, request.twin, request.step, request.to],
            )
            .map_err(error)?;
        if moved == 0 {
            return Ok(());
        }
        if let Some(entry) = native {
            let args = wide(&serde_json::json!({"entryId":entry}).to_string());
            let web = web.clone();
            let fallback = request.to.clone();
            let from = request.from.clone();
            web.clone().CallDevToolsProtocolMethod(
                w!("Page.navigateToHistoryEntry"),
                PCWSTR(args.as_ptr()),
                &CallDevToolsProtocolMethodCompletedHandler::create(Box::new(move |r, _| {
                    if r.is_err() && browser::take_string(|p| web.Source(p))? == from {
                        web.Navigate(PCWSTR(wide(&fallback).as_ptr()))?;
                    }
                    Ok(())
                })),
            )?;
        } else {
            web.Navigate(PCWSTR(wide(&request.to).as_ptr()))?;
        }
        tx.execute(
            "UPDATE shared_tabs SET url=? WHERE id=?",
            params![request.to, request.twin],
        )
        .map_err(error)?;
        tx.commit().map_err(error)?;
        tab.url = request.to.clone();
        tab.twin.as_mut().unwrap().url = request.to;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn native_history_stops_at_internal_pages() {
        let history = serde_json::json!({"currentIndex":2,"entries":[{"url":"https://older.test/"},{"url":"about:blank"},{"url":"https://a.test/"},{"url":"https://b.test/"},{"url":"data:text/html,test"},{"url":"https://unrelated.test/"}]});
        let (urls, index) = pages(&history.to_string()).unwrap();
        assert_eq!(
            (urls, index),
            (
                vec!["https://a.test/".to_owned(), "https://b.test/".to_owned()],
                0
            )
        );
    }

    #[test]
    fn visits_bound_history_and_discard_the_forward_branch() {
        let db = library::open(true).unwrap();
        for page in 0..300 {
            visit(&db, 1, &format!("https://example.test/{page}")).unwrap();
        }
        assert_eq!(
            db.query_row("SELECT COUNT(*) FROM shared_visits", [], |r| r
                .get::<_, i64>(0))
                .unwrap(),
            256
        );
        db.execute("UPDATE shared_cursor SET step=297 WHERE twin=1", [])
            .unwrap();
        visit(&db, 1, "https://example.test/new").unwrap();
        assert_eq!(
            db.query_row("SELECT MAX(step) FROM shared_visits", [], |r| r
                .get::<_, i64>(0))
                .unwrap(),
            298
        );
        assert_eq!(
            db.query_row("SELECT url FROM shared_visits WHERE step=298", [], |r| {
                r.get::<_, String>(0)
            })
            .unwrap(),
            "https://example.test/new"
        );
    }
}
