use crate::*;
use base64::{engine::general_purpose::STANDARD, Engine};
use rusqlite::{params, Connection};
use serde_json::{json, Value};
use std::collections::BTreeMap;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum View {
    Visits,
    Archived,
}

impl View {
    pub(crate) fn matches(self, tab: &Tab, store: i64) -> bool {
        if tab.url == library::HIST {
            tab.history_store.get() == store
        } else {
            self == Self::Visits && internal_tabs::title(&tab.url).is_some()
        }
    }

    pub(crate) fn peer_key(self, url: &str) -> &str {
        if self == Self::Archived {
            "aeris://history#archived"
        } else {
            url
        }
    }

    pub(crate) unsafe fn show(self, tab: &Tab) -> Result<()> {
        let Some(web) = &tab.web else { return Ok(()) };
        let token = tab.history_document.get();
        if token == 0 {
            return Ok(());
        }
        let archive = self == Self::Archived;
        let code = format!("if(location.href==='about:blank' && document.body?.dataset.token==='{token:032x}') window.siluneHistory?.show({archive})");
        web.ExecuteScript(PCWSTR(wide(&code).as_ptr()), None)
    }
}

pub fn migrate(db: &Connection) -> rusqlite::Result<()> {
    if db.query_row("SELECT EXISTS(SELECT 1 FROM sqlite_master WHERE type='trigger' AND name='recorded_repeat_visit')",
                    [], |row| row.get::<_,bool>(0))? { return Ok(()); }
    let transaction = db.unchecked_transaction()?;
    transaction.execute_batch("
        CREATE TABLE IF NOT EXISTS history_untracked(kind TEXT NOT NULL,url TEXT NOT NULL,PRIMARY KEY(kind,url));
        INSERT OR IGNORE INTO history_untracked SELECT e.kind,e.url FROM entries e
        LEFT JOIN visit_counts v ON e.kind=v.kind AND e.url=v.url
        WHERE (e.kind='aeris://history' OR e.kind GLOB '*/aeris://history') AND v.count IS NULL;
        DROP TRIGGER IF EXISTS repeat_page_visit;
        CREATE TRIGGER IF NOT EXISTS recorded_repeat_visit AFTER UPDATE OF rowid ON entries
        WHEN NEW.kind='aeris://history' OR NEW.kind GLOB '*/aeris://history' BEGIN
          INSERT INTO visit_counts(kind,url,count,last) VALUES(NEW.kind,NEW.url,1,unixepoch())
          ON CONFLICT(kind,url) DO UPDATE SET count=count+1,last=excluded.last;
          UPDATE library_revision SET revision=revision+1 WHERE id=1;
        END;
        CREATE TRIGGER IF NOT EXISTS erase_untracked_history AFTER DELETE ON entries BEGIN
          DELETE FROM history_untracked WHERE kind=OLD.kind AND url=OLD.url;
        END;")?;
    transaction.commit()
}

pub fn document(styles: &str, token: u128, private: bool) -> String {
    let mut html = format!(
        r#"<!doctype html><html lang="en"><meta charset="utf-8"><meta name="viewport" content="width=device-width,initial-scale=1"><meta http-equiv="Content-Security-Policy" content="default-src 'none'; script-src 'unsafe-inline'; style-src 'unsafe-inline'; img-src data:"><title>History</title><style>{}{}{}</style><style id="aeris-control-style">{styles}</style><body class="library collection history" data-token="{token:032x}"><header class="collection-heading"><h1>History</h1>"#,
        crate::components::INTERNAL_PAGE_CSS,
        concat!(
            include_str!("design_system/history-components.css"),
            "\n",
            include_str!("history.css")
        ),
        crate::components::ACTION_CSS
    );
    if private {
        html.push_str("</header><p>History is not saved in private windows.</p></body></html>");
        return html;
    }
    html.push_str(&crate::keycaps::search_field(
        "history-search",
        "Search history",
    ));
    html.push_str("</header>");
    html.push_str(include_str!("history-body.html"));
    html.push_str("<script>");
    html.push_str(&crate::tooltip::install(include_str!(
        "../target/web/history-page.js"
    )));
    html.push_str("</script></body></html>");
    html
}

fn snapshot(db: &Connection, store: i64, dark: bool) -> rusqlite::Result<(Vec<Value>, Value)> {
    let kind = library::namespace(store, library::HIST);
    let mut select = db.prepare("SELECT e.rowid,e.url,e.title,v.count,h.url IS NOT NULL
        FROM entries e LEFT JOIN visit_counts v USING(kind,url) LEFT JOIN history_untracked h USING(kind,url)
        WHERE e.kind=? ORDER BY e.rowid DESC")?;
    let rows = select
        .query_map([kind], |r| {
            Ok(json!([
                r.get::<_, i64>(0)?.to_string(),
                r.get::<_, String>(1)?,
                r.get::<_, Option<String>>(2)?.unwrap_or_default(),
                r.get::<_, Option<i64>>(3)?,
                r.get::<_, bool>(4)?
            ]))
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    let mut icons = db.prepare(
        "SELECT t.origin,t.path,hex(coalesce(d.fingerprint,t.fingerprint)),coalesce(d.icon,t.icon) FROM tab_icons t LEFT JOIN tab_icon_details d ON d.parent=t.rowid WHERE t.store=?
        ORDER BY (t.dark=?) DESC,t.rowid DESC",
    )?;
    let mut data = BTreeMap::new();
    let mut paths = BTreeMap::new();
    let mut entries = icons.query(params![store, dark])?;
    while let Some(row) = entries.next()? {
        let path = format!("{}{}", row.get::<_, String>(0)?, row.get::<_, String>(1)?);
        let hash = row.get::<_, String>(2)?;
        if paths.contains_key(&path) {
            continue;
        }
        paths.insert(path, hash.clone());
        if let std::collections::btree_map::Entry::Vacant(slot) = data.entry(hash) {
            slot.insert(format!(
                "data:image/png;base64,{}",
                STANDARD.encode(row.get::<_, Vec<u8>>(3)?)
            ));
        }
    }
    Ok((rows, json!({"data":data,"paths":paths})))
}

impl App {
    pub(crate) unsafe fn finish_history_view(&self, id: u64) -> Result<()> {
        if let Some(tab) = self.pages().find(|t| t.id == id && t.url == library::HIST) {
            if let Some(view) = tab.pending_history_view.take() {
                view.show(tab)?;
            }
        }
        Ok(())
    }

    pub(crate) unsafe fn refresh_history(&self, id: u64) -> Result<()> {
        let Some(tab) = self.pages().find(|t| t.id == id && t.url == library::HIST) else {
            return Ok(());
        };
        let Some(web) = &tab.web else { return Ok(()) };
        if self.private_folder.is_some()
            || tab.history_document.get() == 0
            || browser::take_string(|p| web.Source(p))? != "about:blank"
        {
            return Ok(());
        }
        let (rows, icons) = snapshot(
            &self.library,
            tab.history_store.get(),
            self.preferences.dark,
        )
        .map_err(spaces::database_error)?;
        let token = format!("{:032x}", tab.history_document.get());
        let send = |mode: &str, payload: &Value| -> Result<()> {
            let code = format!("if(location.href==='about:blank' && document.body?.dataset.token==='{token}') window.siluneHistory?.receive('{token}','{mode}',{payload})");
            web.ExecuteScript(PCWSTR(wide(&code).as_ptr()), None)
        };
        send("start", &icons["paths"])?;
        if let Some(images) = icons["data"].as_object() {
            for (hash, image) in images {
                send("icon", &json!([hash, image]))?;
            }
        }
        for chunk in rows.chunks(128) {
            send("rows", &json!(chunk))?;
        }
        let archive = tab_archive::rows(&self.library, tab.history_store.get())
            .map_err(spaces::database_error)?;
        send("archive", &json!(archive))?;
        send("end", &Value::Null)
    }

    pub(crate) fn history_source(&self, id: u64, token: u128) -> Option<&Tab> {
        self.current().filter(|tab| {
            self.private_folder.is_none()
                && tab.id == id
                && tab.url == library::HIST
                && token != 0
                && tab.history_document.get() == token
        })
    }

    pub(crate) unsafe fn request_history_removal(&self, id: u64, key: &str) -> Result<()> {
        let Ok(token) = u128::from_str_radix(key, 16) else {
            return Ok(());
        };
        let Some(web) = self.history_source(id, token).and_then(|t| t.web.as_ref()) else {
            return Ok(());
        };
        if browser::take_string(|p| web.Source(p))? != "about:blank" {
            return Ok(());
        }
        let owner = self.hwnd;
        web.ExecuteScript(
            PCWSTR(wide(&format!("location.href==='about:blank' && document.body?.dataset.token==='{token:032x}' && window.siluneHistory?.take('{token:032x}')")).as_ptr()),
            &ExecuteScriptCompletedHandler::create(Box::new(move |status, result| {
                if status.is_ok() {
                    if let Ok(rows) = serde_json::from_str::<Vec<(String, String)>>(&result) {
                        emit(owner, Event::HistoryRemoval(id, token, rows));
                    }
                }
                Ok(())
            })),
        )
    }

    pub(crate) unsafe fn remove_history_rows(
        &self,
        id: u64,
        token: u128,
        rows: &[(String, String)],
    ) -> Result<()> {
        let Some(tab) = self.history_source(id, token) else {
            return Ok(());
        };
        let Some(web) = &tab.web else { return Ok(()) };
        if browser::take_string(|p| web.Source(p))? != "about:blank" {
            return Ok(());
        }
        let kind = library::namespace(tab.history_store.get(), library::HIST);
        let tx = self
            .library
            .unchecked_transaction()
            .map_err(spaces::database_error)?;
        let mut removed = 0;
        {
            let mut query = tx
                .prepare("DELETE FROM entries WHERE kind=? AND rowid=? AND url=?")
                .map_err(spaces::database_error)?;
            let mut archive = tx
                .prepare("DELETE FROM archived_tabs WHERE store=? AND id=? AND url=?")
                .map_err(spaces::database_error)?;
            for (id, url) in rows {
                if let Some(key) = id
                    .strip_prefix("archive:")
                    .and_then(|value| value.parse::<i64>().ok())
                {
                    removed += archive
                        .execute(params![tab.history_store.get(), key, url])
                        .map_err(spaces::database_error)?;
                } else if let Ok(id) = id.parse::<i64>() {
                    removed += query
                        .execute(params![kind, id, url])
                        .map_err(spaces::database_error)?;
                }
            }
        }
        tx.commit().map_err(spaces::database_error)?;
        self.refresh_history(id)?;
        web.ExecuteScript(
            PCWSTR(
                wide(&format!(
                    "if(location.href==='about:blank' && document.body?.dataset.token==='{token:032x}') window.siluneHistory?.removed('{token:032x}',{removed})"
                ))
                .as_ptr(),
            ),
            None,
        )
    }
}
