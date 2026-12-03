use crate::*;
use rusqlite::params;
use std::collections::BTreeMap;
use webview2_com::CallDevToolsProtocolMethodCompletedHandler;

#[derive(Clone, PartialEq, Eq, serde::Serialize)]
#[serde(untagged)]
pub enum Rule {
    Selector(String),
    Content { family: String, identity: String },
}

type SiteRules = BTreeMap<(i64, String), Vec<Rule>>;
pub type Rules = Rc<RefCell<SiteRules>>;

fn with_identity(script: &str) -> String {
    let identity =
        include_str!("../target/web/element-identity.js").trim_end_matches([';', '\r', '\n']);
    script.replace("SILUNE_ELEMENT_IDENTITY", identity)
}

#[derive(Default)]
pub struct Registration {
    generation: Rc<Cell<u64>>,
    script_id: Rc<RefCell<Option<String>>>,
}

impl Registration {
    pub unsafe fn update(&self, web: &ICoreWebView2, rules: &Rules, profile: i64) -> Result<()> {
        let all = rules.borrow();
        let mut routes = String::new();
        for ((id, host), selectors) in all.iter() {
            if *id == profile {
                let host = serde_json::json!(host);
                let selectors = serde_json::json!(selectors);
                routes.push_str(&format!(
                    "case {host}: case {host} + '.': return {selectors};\n"
                ));
            }
        }
        if routes.is_empty() && self.generation.get() == 0 {
            return Ok(());
        }
        let apply = with_identity(include_str!("../target/web/hide-items.js"));
        // Branch on the browser-owned hostname before constructing any selectors.
        let source = format!("(()=>{{if (window !== window.top) return; const SILUNE_HIDDEN_SELECTORS = (()=>{{switch(location.hostname){{{routes}default:return [];}}}})();\n{apply}\n}})()");
        let next = self.generation.get().wrapping_add(1);
        self.generation.set(next);
        let generation = self.generation.clone();
        let current = self.script_id.clone();
        let target = web.clone();
        web.AddScriptToExecuteOnDocumentCreated(
            PCWSTR(wide(&source).as_ptr()),
            &webview2_com::AddScriptToExecuteOnDocumentCreatedCompletedHandler::create(Box::new(
                move |status, id| {
                    status?;
                    let retired = if generation.get() == next {
                        current.replace(Some(id))
                    } else {
                        Some(id)
                    };
                    if let Some(id) = retired {
                        target
                            .RemoveScriptToExecuteOnDocumentCreated(PCWSTR(wide(&id).as_ptr()))?;
                    }
                    Ok(())
                },
            )),
        )?;
        let Some(host) = shield::host(&browser::take_string(|p| web.Source(p))?) else {
            return Ok(());
        };
        let selectors = all
            .get(&(profile, host.clone()))
            .map_or(&[][..], Vec::as_slice);
        let live = format!("(()=>{{const host={}; if(location.hostname!==host && location.hostname!==host+'.')return; const SILUNE_HIDDEN_SELECTORS={};\n{apply}\n}})()",serde_json::json!(host),serde_json::json!(selectors));
        web.ExecuteScript(PCWSTR(wide(&live).as_ptr()), None)
    }
}
pub(crate) fn read_rules(db: &rusqlite::Connection) -> Result<SiteRules> {
    let mut stmt = db
        .prepare("SELECT profile,host,selector FROM hidden_items ORDER BY rowid")
        .map_err(spaces::database_error)?;
    let mut rows = stmt.query([]).map_err(spaces::database_error)?;
    let mut next = SiteRules::new();
    while let Some(r) = rows.next().map_err(spaces::database_error)? {
        next.entry((
            r.get(0).map_err(spaces::database_error)?,
            r.get(1).map_err(spaces::database_error)?,
        ))
        .or_default()
        .push(Rule::Selector(r.get(2).map_err(spaces::database_error)?));
    }
    let mut fingerprints = db
        .prepare("SELECT profile,host,family,identity FROM hidden_content ORDER BY rowid")
        .map_err(spaces::database_error)?;
    let mut rows = fingerprints.query([]).map_err(spaces::database_error)?;
    while let Some(row) = rows.next().map_err(spaces::database_error)? {
        next.entry((
            row.get(0).map_err(spaces::database_error)?,
            row.get(1).map_err(spaces::database_error)?,
        ))
        .or_default()
        .push(Rule::Content {
            family: row.get(2).map_err(spaces::database_error)?,
            identity: row.get(3).map_err(spaces::database_error)?,
        });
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
                tab.hidden_registration
                    .update(web, &self.hidden_items, tab.profile)?;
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
        let script = with_identity(include_str!("../target/web/pick-element.js"));
        let args = serde_json::json!({"expression":crate::browser::with_hint_style(&script).replace("CAN_UNDO", if undo {"true"}else{"false"}).replace("ALLOW_SHAPES",if self.workspace.on(workspace_settings::Item::Shapes){"true"}else{"false"}),"awaitPromise":true,"returnByValue":true});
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
        if let Some(identity) = value["identity"].as_str() {
            if identity.trim().is_empty() || identity.len() > 1024 { return Ok(()); }
            self.library.execute("INSERT OR IGNORE INTO hidden_content(profile,host,family,identity) VALUES(?,?,?,?)",
                params![tab.profile, site, selector, identity])
        } else {
            self.library.execute(
                "INSERT OR IGNORE INTO hidden_items(profile,host,selector) VALUES(?,?,?)",
                params![tab.profile, site, selector],
            )
        }.map_err(spaces::database_error)?;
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
            .map(|rule| match rule {
                Rule::Selector(s) => format!("Show {s}"),
                Rule::Content { identity, .. } => format!(
                    "Show {}",
                    identity
                        .split_once(':')
                        .map_or(identity.as_str(), |(_, label)| label)
                ),
            })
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
            } else if let Some(rule) = items.get(n) {
                match rule {
                    Rule::Selector(selector) => self.show_hidden_item(profile, &site, selector)?,
                    Rule::Content { family, identity } => {
                        self.library.execute("DELETE FROM hidden_content WHERE profile=? AND host=? AND family=? AND identity=?",
                            params![profile,site,family,identity]).map_err(spaces::database_error)?;
                        self.load_hidden_items()?;
                        self.refresh_hidden_items()?;
                    }
                }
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
