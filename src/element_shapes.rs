use crate::*;
use rusqlite::{params, Connection, OptionalExtension, Transaction, TransactionBehavior};
use std::collections::BTreeMap;
use webview2_com::DOMContentLoadedEventHandler;
type Site = (i64, String);
type Shapes = BTreeMap<Site, Vec<(String, [i32; 4])>>;
pub type Rules = Rc<RefCell<Shapes>>;
pub const SCHEMA:&str="CREATE TABLE IF NOT EXISTS element_shapes(profile INTEGER,host TEXT,selector TEXT,x INTEGER,y INTEGER,w INTEGER,h INTEGER,PRIMARY KEY(profile,host,selector));
CREATE TABLE IF NOT EXISTS shape_undo(profile INTEGER NOT NULL,host TEXT NOT NULL,selector TEXT NOT NULL,x INTEGER,y INTEGER,w INTEGER,h INTEGER,PRIMARY KEY(profile,host));
CREATE TRIGGER IF NOT EXISTS forget_removed_shape AFTER DELETE ON element_shapes BEGIN
DELETE FROM shape_undo WHERE profile=OLD.profile AND host=OLD.host AND selector=OLD.selector; END";
unsafe fn apply(web: &ICoreWebView2, rules: &Rules, profile: i64) -> Result<()> {
    let Some(host) = shield::host(&browser::take_string(|p| web.Source(p))?) else {
        return Ok(());
    };
    let data = rules.borrow();
    let values = data
        .get(&(profile, host.clone()))
        .map(Vec::as_slice)
        .unwrap_or_default();
    let js = format!(
        "(()=>{{const SILUNE_SITE_HOST={};const SILUNE_ELEMENT_SHAPES={};\n{}\n}})()",
        serde_json::json!(host),
        serde_json::json!(values),
        include_str!("../target/web/element-shapes.js"),
    );
    web.ExecuteScript(PCWSTR(wide(&js).as_ptr()), None)
}
pub unsafe fn attach(web: &ICoreWebView2, rules: Rules, profile: i64) -> Result<()> {
    web.cast::<ICoreWebView2_2>()?.add_DOMContentLoaded(
        &DOMContentLoadedEventHandler::create(Box::new(move |web, _| {
            if let Some(web) = web {
                apply(&web, &rules, profile)?
            }
            Ok(())
        })),
        &mut 0,
    )
}
impl App {
    pub(crate) unsafe fn arm_shape_undo(&self, tab: &Tab) -> Result<()> {
        let Some(web) = &tab.web else { return Ok(()) };
        let Some(host) = shield::host(&browser::take_string(|p| web.Source(p))?) else {
            return Ok(());
        };
        let available = self.workspace.on(workspace_settings::Item::Shapes)
            && can_undo(&self.library, tab.profile, &host).map_err(spaces::database_error)?;
        if !available {
            return web.ExecuteScript(w!("document[Symbol.for('aeris.shapeUndo')]?.()"), None);
        }
        let expression = include_str!("../target/web/shape-undo.js").replace("AVAILABLE", "true");
        let args =
            serde_json::json!({"expression":expression,"awaitPromise":true,"returnByValue":true});
        let id = tab.id;
        let hwnd = self.hwnd;
        web.CallDevToolsProtocolMethod(
            w!("Runtime.evaluate"),
            PCWSTR(wide(&args.to_string()).as_ptr()),
            &webview2_com::CallDevToolsProtocolMethodCompletedHandler::create(Box::new(
                move |status, data| {
                    if status.is_ok() && data.contains("\"undo\"") {
                        emit(hwnd, Event::PickedElement(id, data));
                    }
                    Ok(())
                },
            )),
        )
    }
    pub(crate) unsafe fn sync_shapes(&self) -> Result<()> {
        let mut stmt = self
            .library
            .prepare("SELECT profile,host,selector,x,y,w,h FROM element_shapes ORDER BY rowid")
            .map_err(spaces::database_error)?;
        let mut shapes = Shapes::new();
        let rows = stmt
            .query_map([], |r| {
                Ok((
                    (r.get(0)?, r.get(1)?),
                    (r.get(2)?, [r.get(3)?, r.get(4)?, r.get(5)?, r.get(6)?]),
                ))
            })
            .map_err(spaces::database_error)?;
        for row in rows {
            let (key, data) = row.map_err(spaces::database_error)?;
            shapes.entry(key).or_default().push(data);
        }
        if shapes != *self.shapes.borrow() {
            self.shapes.replace(shapes);
            for tab in self.pages() {
                if let Some(web) = &tab.web {
                    apply(web, &self.shapes, tab.profile)?;
                    self.arm_shape_undo(tab)?
                }
            }
        }
        Ok(())
    }
    pub(crate) unsafe fn save_shape(
        &self,
        profile: i64,
        host: &str,
        selector: &str,
        value: &serde_json::Value,
    ) -> Result<()> {
        let Ok(delta) = serde_json::from_value::<[i32; 4]>(value.clone()) else {
            return Ok(());
        };
        record_change(&self.library, profile, host, selector, delta)
            .map_err(spaces::database_error)?;
        self.sync_shapes()
    }
    pub(crate) unsafe fn undo_shape(&self, profile: i64, host: &str) -> Result<()> {
        undo_last_change(&self.library, profile, host).map_err(spaces::database_error)?;
        self.sync_shapes()
    }
}
fn record_change(
    db: &Connection,
    profile: i64,
    host: &str,
    selector: &str,
    mut delta: [i32; 4],
) -> rusqlite::Result<()> {
    let tx = Transaction::new_unchecked(db, TransactionBehavior::Immediate)?;
    let previous = tx
        .query_row(
            "SELECT x,y,w,h FROM element_shapes WHERE profile=? AND host=? AND selector=?",
            params![profile, host, selector],
            |r| Ok([r.get::<_, i32>(0)?, r.get(1)?, r.get(2)?, r.get(3)?]),
        )
        .optional()?;
    let [ox, oy, ow, oh] = previous.unwrap_or_default();
    delta[0] = ox.saturating_add(delta[0]).clamp(-16384, 16384);
    delta[1] = oy.saturating_add(delta[1]).clamp(-16384, 16384);
    delta[2] = if delta[2] == 0 {
        ow
    } else {
        delta[2].clamp(1, 16384)
    };
    delta[3] = if delta[3] == 0 {
        oh
    } else {
        delta[3].clamp(1, 16384)
    };
    if delta == previous.unwrap_or_default() {
        return Ok(());
    }
    tx.execute("INSERT INTO element_shapes VALUES(?,?,?,?,?,?,?) ON CONFLICT(profile,host,selector) DO UPDATE SET x=excluded.x,y=excluded.y,w=excluded.w,h=excluded.h",params![profile,host,selector,delta[0],delta[1],delta[2],delta[3]])?;
    let [x, y, w, h] = previous.map(|a| a.map(Some)).unwrap_or_default();
    tx.execute(
        "INSERT OR REPLACE INTO shape_undo VALUES(?,?,?,?,?,?,?)",
        params![profile, host, selector, x, y, w, h],
    )?;
    tx.commit()
}
pub(crate) fn can_undo(db: &Connection, profile: i64, host: &str) -> rusqlite::Result<bool> {
    db.query_row(
        "SELECT EXISTS(SELECT 1 FROM shape_undo WHERE profile=? AND host=?)",
        params![profile, host],
        |r| r.get(0),
    )
}
fn undo_last_change(db: &Connection, profile: i64, host: &str) -> rusqlite::Result<()> {
    let tx = Transaction::new_unchecked(db, TransactionBehavior::Immediate)?;
    let args = params![profile, host];
    let change = tx
        .query_row(
            "SELECT selector,x,y,w,h FROM shape_undo WHERE profile=? AND host=?",
            args,
            |r| {
                Ok((
                    r.get::<_, String>(0)?,
                    r.get::<_, Option<i32>>(1)?,
                    r.get::<_, Option<i32>>(2)?,
                    r.get::<_, Option<i32>>(3)?,
                    r.get::<_, Option<i32>>(4)?,
                ))
            },
        )
        .optional()?;
    if let Some((selector, x, y, w, h)) = change {
        if x.is_some() {
            tx.execute("UPDATE element_shapes SET x=?,y=?,w=?,h=? WHERE profile=? AND host=? AND selector=?",params![x,y,w,h,profile,host,selector])?;
        } else {
            tx.execute(
                "DELETE FROM element_shapes WHERE profile=? AND host=? AND selector=?",
                params![profile, host, selector],
            )?;
        }
        tx.execute("DELETE FROM shape_undo WHERE profile=? AND host=?", args)?;
    }
    tx.commit()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn undo_restores_previous_geometry_and_isolates_profiles_and_sites() -> rusqlite::Result<()> {
        let db = Connection::open_in_memory()?;
        db.execute_batch(SCHEMA)?;
        for (p, h) in [(1, "a.test"), (2, "a.test"), (1, "b.test")] {
            record_change(&db, p, h, "#card", [20, 30, 0, 0])?;
        }
        record_change(&db, 1, "a.test", "#card", [0, 0, 140, 180])?;
        undo_last_change(&db, 1, "a.test")?;
        let after = db.query_row(
            "SELECT x,y,w,h FROM element_shapes WHERE profile=1 AND host='a.test'",
            [],
            |r| Ok([r.get::<_, i32>(0)?, r.get(1)?, r.get(2)?, r.get(3)?]),
        )?;
        assert_eq!(after, [20, 30, 0, 0]);
        assert!(!can_undo(&db, 1, "a.test")?);
        assert!(can_undo(&db, 2, "a.test")? && can_undo(&db, 1, "b.test")?);
        undo_last_change(&db, 2, "a.test")?;
        assert_eq!(
            db.query_row("SELECT count(*) FROM element_shapes", [], |r| r
                .get::<_, i64>(0))?,
            2
        );
        db.execute("DELETE FROM element_shapes WHERE host='b.test'", [])?;
        assert!(!can_undo(&db, 1, "b.test")?);
        Ok(())
    }
}
