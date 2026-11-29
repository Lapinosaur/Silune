use crate::*;
use rusqlite::params;
use std::collections::BTreeMap;
use webview2_com::{CallDevToolsProtocolMethodCompletedHandler, DOMContentLoadedEventHandler};

pub type Rules = Rc<RefCell<BTreeMap<(i64, String), Vec<String>>>>;
unsafe fn apply(web: &ICoreWebView2, rules: &Rules, profile: i64) -> Result<()> {
    let Some(site) = shield::host(&browser::take_string(|p| web.Source(p))?) else {
        return Ok(());
    };
    let items = rules.borrow();
    let selectors = items
        .get(&(profile, site.clone()))
        .map_or(&[][..], Vec::as_slice);
    let js = format!(
        "(()=>{{const SILUNE_SITE_HOST={};const SILUNE_HIDDEN_SELECTORS={};\n{}\n}})()",
        serde_json::json!(site),
        serde_json::json!(selectors),
        include_str!("../target/web/hide-items.js"),
    );
    web.ExecuteScript(PCWSTR(wide(&js).as_ptr()), None)
}
pub unsafe fn attach(web: &ICoreWebView2, rules: Rules, profile: i64) -> Result<()> {
    let mut token = 0;
    web.cast::<ICoreWebView2_2>()?.add_DOMContentLoaded(
        &DOMContentLoadedEventHandler::create(Box::new(move |web, _| {
            if let Some(web) = web {
                apply(&web, &rules, profile)?;
            }
            Ok(())
        })),
        &mut token,
    )
}
pub(crate) fn read_rules(
    db: &rusqlite::Connection,
) -> Result<BTreeMap<(i64, String), Vec<String>>> {
    let mut stmt = db
        .prepare("SELECT profile,host,selector FROM hidden_items ORDER BY rowid")
        .map_err(spaces::database_error)?;
    let mut rows = stmt.query([]).map_err(spaces::database_error)?;
    let mut next = BTreeMap::<(i64, String), Vec<String>>::new();
    while let Some(r) = rows.next().map_err(spaces::database_error)? {
        next.entry((
            r.get(0).map_err(spaces::database_error)?,
            r.get(1).map_err(spaces::database_error)?,
        ))
        .or_default()
        .push(r.get(2).map_err(spaces::database_error)?);
    }
    Ok(next)
}
impl App {
    pub(crate) fn load_hidden_items(&self) -> Result<bool> {
        let next = read_rules(&self.library)?;
        let mut saved = self.hidden_items.borrow_mut();
        if *saved == next {
            return Ok(false);
        }
        *saved = next;
        Ok(true)
    }
    pub(crate) unsafe fn refresh_hidden_items(&self) -> Result<()> {
        for tab in self.pages() {
            if let Some(web) = &tab.web {
                apply(web, &self.hidden_items, tab.profile)?;
            }
        }
        Ok(())
    }
    pub(crate) unsafe fn pick_element(&self) -> Result<()> {
        let Some(tab) = self.current() else {
            return Ok(());
        };
        let Some(web) = &tab.web else { return Ok(()) };
        if shield::host(&tab.url).is_none() {
            return Ok(());
        }
        let hwnd = self.hwnd;
        let id = tab.id;
        let host = shield::host(&tab.url).unwrap_or_default();
        let undo = element_shapes::can_undo(&self.library, tab.profile, &host)
            .map_err(spaces::database_error)?;
        let args = serde_json::json!({"expression":include_str!("../target/web/pick-element.js").replace("CAN_UNDO", if undo {"true"}else{"false"}).replace("ALLOW_SHAPES",if self.workspace.on(workspace_settings::Item::Shapes){"true"}else{"false"}),"awaitPromise":true,"returnByValue":true});
        web.CallDevToolsProtocolMethod(
            w!("Runtime.evaluate"),
            PCWSTR(wide(&args.to_string()).as_ptr()),
            &CallDevToolsProtocolMethodCompletedHandler::create(Box::new(move |status, data| {
                if status.is_ok() {
                    emit(hwnd, Event::PickedElement(id, data));
                }
                Ok(())
            })),
        )
    }
    pub(crate) unsafe fn picked_element(&self, id: u64, payload: &str) -> Result<()> {
        let response: serde_json::Value = serde_json::from_str(payload).unwrap_or_default();
        let value = &response["result"]["value"];
        let selector = value["selector"]
            .as_str()
            .filter(|s| !s.is_empty() && s.len() <= 2048 && !s.contains(['{', '}', ';']));
        let Some(tab) = self.current().filter(|t| t.id == id) else {
            return Ok(());
        };
        let Some(web) = &tab.web else { return Ok(()) };
        let source = browser::take_string(|p| web.Source(p))?;
        if value["href"].as_str() != Some(&source) {
            return Ok(());
        }
        let Some(site) = shield::host(&source) else {
            return Ok(());
        };
        if value["undo"] == true && self.workspace.on(workspace_settings::Item::Shapes) {
            return self.undo_shape(tab.profile, &site);
        }
        let Some(selector) = selector else {
            return Ok(());
        };
        if !value["shape"].is_null() && self.workspace.on(workspace_settings::Item::Shapes) {
            return self.save_shape(tab.profile, &site, selector, &value["shape"]);
        }
        self.library
            .execute(
                "INSERT OR IGNORE INTO hidden_items(profile,host,selector) VALUES(?,?,?)",
                params![tab.profile, site, selector],
            )
            .map_err(spaces::database_error)?;
        self.load_hidden_items()?;
        self.refresh_hidden_items()
    }
    pub(crate) unsafe fn manage_hidden_items(&self) -> Result<()> {
        let Some((profile, site)) = self.current_site_rule() else {
            return Ok(());
        };
        let items = self
            .hidden_items
            .borrow()
            .get(&(profile, site.clone()))
            .cloned()
            .unwrap_or_default();
        let shaped = self
            .shapes
            .borrow()
            .get(&(profile, site.clone()))
            .cloned()
            .unwrap_or_default();
        if items.is_empty() && shaped.is_empty() {
            MessageBoxW(
                Some(self.hwnd),
                w!("No items are hidden on this site."),
                w!("Hidden items"),
                MB_OK,
            );
            return Ok(());
        }
        let undo = element_shapes::can_undo(&self.library, profile, &site)
            .map_err(spaces::database_error)?;
        let mut names: Vec<_> = items
            .iter()
            .map(|s| format!("Show {s}"))
            .chain(
                shaped
                    .iter()
                    .map(|(s, _)| format!("Restore position and size of {s}")),
            )
            .collect();
        if undo {
            names.push("Undo last move or resize".to_owned());
        }
        if let Some(n) =
            self.choose(self.left() + 12., 48., names.iter().map(String::as_str), "")?
        {
            if undo && n + 1 == names.len() {
                self.undo_shape(profile, &site)?;
            } else if let Some(selector) = items.get(n) {
                self.show_hidden_item(profile, &site, selector)?;
            } else if let Some((selector, _)) = shaped.get(n - items.len()) {
                self.library
                    .execute(
                        "DELETE FROM element_shapes WHERE profile=? AND host=? AND selector=?",
                        params![profile, site, selector],
                    )
                    .map_err(spaces::database_error)?;
                self.sync_shapes()?;
            }
        }
        Ok(())
    }
    pub(crate) unsafe fn show_hidden_item(
        &self,
        profile: i64,
        site: &str,
        selector: &str,
    ) -> Result<()> {
        self.library
            .execute(
                "DELETE FROM hidden_items WHERE profile=? AND host=? AND selector=?",
                params![profile, site, selector],
            )
            .map_err(spaces::database_error)?;
        self.load_hidden_items()?;
        self.refresh_hidden_items()
    }
}
