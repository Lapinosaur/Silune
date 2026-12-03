use crate::*;
use rusqlite::{params, Connection, OptionalExtension, TransactionBehavior};
use std::collections::{BTreeMap, HashSet};

// Windows uses its public-suffix data for IUri's domain. An IP address,
// single label, or a suffix such as github.io is only related to itself.
pub(super) fn pin_site(url: &str) -> Option<String> {
    let host = shield::host(url)?;
    if !host.contains('.') || host.parse::<std::net::IpAddr>().is_ok() {
        return None;
    }
    fn domain(host: &str) -> Option<String> {
        unsafe {
            let uri = CreateUri(
                PCWSTR(wide(&format!("https://{host}/")).as_ptr()),
                Uri_CREATE_CANONICALIZE,
                None,
            )
            .ok()?;
            let domain = uri.GetDomain().ok()?.to_string();
            (!domain.is_empty()).then_some(domain)
        }
    }
    let site = domain(&host)?;
    if site == host && domain(&format!("pin.{host}"))? != site {
        return None;
    }
    Some(site)
}

#[derive(PartialEq)]
struct Placement {
    listed: bool,
    folder: Option<String>,
}

pub(crate) struct PinMove {
    space: i64,
    prior: Vec<(i64, Placement)>,
    created_folder: Option<String>,
    after: Placement,
    order: Option<(Vec<u64>, Vec<u64>)>,
}

struct OrderedSession {
    slot: i64,
    space: i64,
    window: serde_json::Value,
    deck: serde_json::Value,
}

impl OrderedSession {
    fn write(&self, tx: &rusqlite::Transaction<'_>) -> rusqlite::Result<()> {
        session::write_deck(tx, self.slot, self.space, &self.deck)?;
        session::write_window(tx, self.slot, self.window.clone(), &self.deck)
    }
}

impl Placement {
    fn read(db: &Connection, space: i64, pin: i64) -> rusqlite::Result<Option<Self>> {
        db.query_row(
            "SELECT coalesce(json_extract(e.attributes,'$.listed'),0),json_extract(e.attributes,'$.folder')
             FROM pins p LEFT JOIN pin_exchange e ON e.pin=p.id WHERE p.space=?1 AND p.id=?2",
            params![space, pin],
            |r| Ok(Self { listed: r.get(0)?, folder: r.get(1)? }),
        ).optional()
    }

    fn write(&self, db: &Connection, pin: i64) -> rusqlite::Result<()> {
        db.execute(
            "INSERT INTO pin_exchange(pin,attributes) VALUES(?1,json_object('listed',json(?2),'folder',?3))
             ON CONFLICT(pin) DO UPDATE SET attributes=json_set(attributes,'$.listed',json(?2),'$.folder',?3)",
            params![pin, if self.listed { "true" } else { "false" }, self.folder],
        )?;
        Ok(())
    }
}

fn insert_folder(db: &Connection, space: i64, data: &str) -> rusqlite::Result<()> {
    db.execute("INSERT INTO space_exchange(space,extras) VALUES(?1,json_object('folders',json_array(json(?2)))) ON CONFLICT(space) DO UPDATE SET extras=json_insert(json_set(extras,'$.folders',COALESCE(json_extract(extras,'$.folders'),json('[]'))),'$.folders[#]',json(?2))",params![space,data])?;
    Ok(())
}
impl PinMove {
    fn restore(
        &self,
        db: &mut Connection,
        session: Option<&OrderedSession>,
    ) -> rusqlite::Result<bool> {
        let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
        for (pin, before) in &self.prior {
            if Placement::read(&tx, self.space, *pin)?.as_ref() != Some(&self.after) {
                return Ok(false);
            }
            if let Some(folder) = &before.folder {
                let exists: bool = tx.query_row(
                    "SELECT EXISTS(SELECT 1 FROM space_exchange e,json_each(e.extras,'$.folders') f
                 WHERE e.space=?1 AND json_extract(f.value,'$.id')=?2)",
                    params![self.space, folder],
                    |r| r.get(0),
                )?;
                if !exists {
                    return Ok(false);
                }
            }
            before.write(&tx, *pin)?;
        }
        if let Some(original) = &self.created_folder {
            // Keep a folder that another window renamed, populated or nested folders in.
            tx.execute("UPDATE space_exchange SET extras=json_remove(extras,'$.folders[' || (
                SELECT key FROM json_each(extras,'$.folders') WHERE value=?2) || ']')
                WHERE space=?1 AND EXISTS(SELECT 1 FROM json_each(extras,'$.folders') WHERE value=?2)
                AND NOT EXISTS(SELECT 1 FROM json_each(extras,'$.folders') WHERE json_extract(value,'$.parent')=?3)
                AND NOT EXISTS(SELECT 1 FROM pin_exchange e JOIN pins p ON p.id=e.pin
                    WHERE p.space=?1 AND json_extract(e.attributes,'$.folder')=?3)",
                params![self.space, original, self.after.folder])?;
        }
        if let Some(session) = session {
            session.write(&tx)?;
        }
        tx.commit()?;
        Ok(true)
    }
}
#[derive(Default)]
pub(crate) struct Shelves {
    listed: BTreeMap<i64, Option<String>>,
    folders: Vec<Folder>,
    pub spaces: Vec<space_buttons::Button>,
    pub profile_count: usize,
    pub space_button_scroll: Option<(i64, usize)>,
}
struct Folder {
    space: i64,
    id: String,
    name: String,
    parent: Option<String>,
    live: bool,
}

impl Shelves {
    pub(super) fn folder_destinations(&self, space: i64) -> Vec<(String, String)> {
        self.folders
            .iter()
            .filter(|f| f.space == space && !f.live)
            .map(|f| (f.id.clone(), f.name.clone()))
            .collect()
    }

    fn sanitize_folders(&mut self) {
        let mut parents = BTreeMap::new();
        self.folders.retain(|f| {
            let key = (f.space, f.id.clone());
            if parents.contains_key(&key) {
                return false;
            }
            parents.insert(key, f.parent.clone());
            true
        });
        // Work in source order, as PinTree does when breaking a cycle.
        for f in &mut self.folders {
            let mut chain = Vec::new();
            let mut seen = HashSet::from([f.id.clone()]);
            let mut parent = f.parent.clone();
            while let Some(id) = parent {
                if !seen.insert(id.clone()) {
                    chain.clear();
                    break;
                }
                let Some(next) = parents.get(&(f.space, id.clone())) else {
                    break;
                };
                chain.push(id);
                parent = next.clone();
            }
            f.parent = chain.get(chain.len().saturating_sub(2)).cloned();
            parents.insert((f.space, f.id.clone()), f.parent.clone());
        }
    }
    pub fn load(&mut self, db: &Connection) -> rusqlite::Result<()> {
        db.execute_batch(spaces_exchange::SCHEMA)?;
        self.listed = db.prepare("SELECT pin,CASE WHEN json_extract(attributes,'$.shared')=1 THEN NULL ELSE json_extract(attributes,'$.folder') END FROM pin_exchange WHERE json_extract(attributes,'$.listed')=1")?.query_map([],|r|Ok((r.get(0)?,r.get(1)?)))?.collect::<rusqlite::Result<_>>()?;
        self.folders = db.prepare("SELECT e.space,json_extract(j.value,'$.id'),json_extract(j.value,'$.name'),json_extract(j.value,'$.parent'),json_type(j.value,'$.feed') IS 'text' FROM space_exchange e,json_each(e.extras,'$.folders') j WHERE json_type(j.value,'$.id')='text' AND json_type(j.value,'$.name')='text' ORDER BY e.space,j.key")?.query_map([],|r|Ok(Folder{space:r.get(0)?,id:r.get(1)?,name:r.get(2)?,parent:r.get(3)?,live:r.get(4)?}))?.collect::<rusqlite::Result<_>>()?;
        self.sanitize_folders();
        self.profile_count =
            db.query_row("SELECT count(DISTINCT profile) FROM spaces", [], |row| {
                row.get(0)
            })?;
        self.spaces = db
            .prepare("SELECT s.id,s.profile,s.name,json_extract(e.extras,'$.icon'),s.id=(SELECT min(h.id) FROM spaces h WHERE h.profile=s.profile) FROM ordered_spaces s JOIN ordered_profiles p ON p.id=s.profile LEFT JOIN space_exchange e ON e.space=s.id ORDER BY p.position,p.id,s.position,s.id")?
            .query_map([], space_buttons::Button::read)?
            .collect::<rusqlite::Result<_>>()?;
        Ok(())
    }
}

impl App {
    unsafe fn verify_clear_rows(&mut self) -> Result<()> {
        // Keep the existing two WebViews, as the rest of the smoke run uses them.
        let original: Vec<_> = self.tabs.iter().map(|tab| tab.id).collect();
        let protected_group = self.tabs[0].group.replace("Reading list".into());
        self.append_tab(navigation::DEMO_URL.into())?;
        self.append_tab(navigation::DEMO_URL.into())?;
        self.active = self.tabs.len() - 1;
        self.tabs[self.active].named = true;
        self.tabs[self.active].title = "Second loose page".into();
        self.reveal_active();
        let row = self
            .sidebar_rows()
            .iter()
            .position(|r| *r == Row::KeepLine)
            .ok_or(E_FAIL)?;
        let y = self.rows_top()
            + (row - self.tab_offset) as f32 * self.row_step()
            + self.row_step() / 2.;
        let x = self.column_origin() + self.side_width() - 33.;
        let hit = self.hit(x, y);
        self.click(x, y)?;
        let cleared = hit == 64
            && self.tabs.len() == original.len() + 1
            && self.current().is_some_and(|t| t.url == navigation::HOME)
            && self.tabs[0].group.as_deref() == Some("Reading list")
            && self.tabs[1].pinned;
        if !cleared {
            return Err(Error::new(
                E_FAIL,
                "Clear did not preserve the pinned and grouped pages.",
            ));
        }
        let placeholder = self.tabs[self.active].id;
        self.reopen_tab()?;
        let restored = self.tabs.len() == original.len() + 2
            && self
                .current()
                .is_some_and(|t| t.title == "Second loose page")
            && self.tabs[0].id == original[0]
            && self.tabs[1].id == original[1]
            && self.tabs.iter().all(|t| t.id != placeholder);
        self.action(Action::Select(0))?;
        for id in self
            .tabs
            .iter()
            .filter(|t| !original.contains(&t.id))
            .map(|t| t.id)
            .collect::<Vec<_>>()
        {
            self.remove_tab(id, false)?;
        }
        self.tabs[0].group = protected_group;
        if !restored {
            return Err(Error::new(
                E_FAIL,
                "Reopen did not restore the cleared batch and original focus.",
            ));
        }
        self.smoke_results["clear_loose_pages_and_reopen_pass"] = true.into();
        Ok(())
    }
    pub(crate) unsafe fn verify_pin_rows(&mut self) -> Result<()> {
        use workspace_settings::Item;
        let id = self.tabs[1].id;
        Item::PinRows.activate(self)?;
        self.create_pin_folder(id, "Research")?;
        self.create_pin_folder(id, "Papers")?;
        let shelf = self
            .workspace
            .shelves
            .folders
            .iter()
            .position(|f| f.space == self.spaces.id && f.name == "Research")
            .ok_or(E_FAIL)?;
        let source = self.sidebar_rows();
        let head = source
            .iter()
            .position(|r| *r == Row::Folder(shelf))
            .ok_or(E_FAIL)?;
        let mut ok = source.contains(&Row::Tab(1));
        self.action(Action::Select(0))?;
        self.tab_offset = 0;
        let y = self.rows_top() + head as f32 * self.row_step() + self.row_step() / 2.;
        ok &= self.hit(60., y) == 20000 + shelf as i32;
        self.click(60., y)?;
        ok &= !self.sidebar_rows().contains(&Row::Tab(1));
        self.click(60., y)?;
        ok &= self.sidebar_rows().contains(&Row::Tab(1));
        let inner = self
            .workspace
            .shelves
            .folders
            .iter()
            .position(|f| f.space == self.spaces.id && f.name == "Papers")
            .ok_or(E_FAIL)?;
        Item::FolderPeek.activate(self)?;
        self.fold_pin_folder(inner);
        let pages = self.folder_pages(inner);
        let chosen = *pages.first().ok_or(E_FAIL)?;
        self.action(Action::Select(chosen))?;
        let preview = chosen == 1
            && self.active == 1
            && self.folder_label(inner).1
            && self.folder_indent(inner) == 14.
            && self.pin_indent(1) == 28.
            && self.sidebar_rows().contains(&Row::Tab(1));
        self.smoke_results["folded_folder_preview_pass"] = preview.into();
        Item::FolderPeek.activate(self)?;
        self.action(Action::Select(0))?;
        self.verify_clear_rows()?;
        self.set_pin(1, false)?;
        self.library
            .execute("DELETE FROM space_exchange WHERE space=?", [self.spaces.id])
            .map_err(spaces::database_error)?;
        self.workspace
            .shelves
            .load(&self.library)
            .map_err(spaces::database_error)?;
        Item::PinRows.activate(self)?;
        self.action(Action::Cycle(1))?;
        self.workspace.cycle.visible = true;
        self.layout();
        self.paint()?;
        let r = self
            .cycle_cards()
            .into_iter()
            .find(|(i, _)| *i == 0)
            .ok_or(E_FAIL)?
            .1;
        let spot = ((r.left + r.right) / 2., (r.top + r.bottom) / 2.);
        let grid = self.hit(spot.0, spot.1) == 19000 && !IsWindowVisible(self.host).as_bool();
        self.click(spot.0, spot.1)?;
        self.smoke_results["held_switcher_grid_pass"] =
            (grid && self.active == 0 && !self.workspace.cycle.visible).into();
        let _ = KillTimer(Some(self.hwnd), 73);
        if !ok {
            return Err(Error::new(
                E_FAIL,
                "Pinned folder rows did not fold and reopen from their native hit targets.",
            ));
        }
        self.smoke_results["pin_folders_native_pass"] = true.into();
        let before = (
            self.tab_layout_index(),
            self.workspace.number(Item::Lifetime),
            self.preferences.input.peek.get(),
            self.browser_options.get().auto_float,
        );
        self.arc_preset()?;
        let applied = self.can_undo_arc()
            && self.workspace.on(Item::PinRows)
            && self.workspace.on(Item::Floating)
            && self.workspace.number(Item::Lifetime) == 1
            && self.preferences.input.peek.get()
            && self.browser_options.get().auto_float
            && self.tab_layout_index() == 1;
        self.arc_preset()?;
        let after = (
            self.tab_layout_index(),
            self.workspace.number(Item::Lifetime),
            self.preferences.input.peek.get(),
            self.browser_options.get().auto_float,
        );
        self.smoke_results["arc_preset_undo_pass"] =
            (applied && before == after && !self.can_undo_arc()).into();
        self.reveal_active();
        self.layout();
        self.invalidate();
        Ok(())
    }
    pub(crate) unsafe fn apply_pin_links(&self, tab: &Tab) -> Result<()> {
        self.apply_back_swipe(tab)?;
        self.apply_pin_link_policy(tab)
    }
    pub(crate) unsafe fn apply_pin_link_policy(&self, tab: &Tab) -> Result<()> {
        if let Some(web) = &tab.web {
            let keep = tab.pinned && self.workspace.on(workspace_settings::Item::PinHome);
            let mode = if !tab.pinned {
                0
            } else if self.workspace.on(workspace_settings::Item::PinNewLinks) {
                2
            } else if keep {
                1
            } else {
                0
            };
            let source = keep
                .then(|| browser::take_string(|p| web.Source(p)))
                .transpose()?;
            let site = source.as_deref().and_then(pin_site);
            let script = include_str!("../target/web/pin-links.js")
                .replace("PIN_MODE", &mode.to_string())
                .replace("PIN_KEEPS_SITE", if keep { "true" } else { "false" })
                .replace("PIN_SITE", &serde_json::json!(site).to_string());
            let document_site = site.or_else(|| source.as_deref().and_then(shield::host));
            pin_navigation::configure(tab, web, self.hwnd, keep, document_site)?;
            web.ExecuteScript(PCWSTR(wide(&script).as_ptr()), None)?;
        }
        Ok(())
    }
    pub(crate) unsafe fn refresh_pin_links(&self) -> Result<()> {
        for t in self.pages() {
            self.apply_pin_links(t)?;
        }
        Ok(())
    }
    pub(crate) fn folder_pages(&self, i: usize) -> Vec<usize> {
        if !self.workspace.on(workspace_settings::Item::FolderPeek)
            || self.settings_open
            || self.workspace.cycle.visible
            || self.field_open
            || !self.expanded_column()
        {
            return vec![];
        }
        let Some(folder) = self.workspace.shelves.folders.get(i) else {
            return vec![];
        };
        if folder.space != self.spaces.id || folder.live || !self.folder_label(i).1 {
            return vec![];
        }
        let mut indexes: Vec<_> = self
            .tabs
            .iter()
            .enumerate()
            .filter_map(|(i, t)| {
                (self.listed(t)
                    && self
                        .workspace
                        .shelves
                        .listed
                        .get(&t.pin_id?)
                        .and_then(|s| s.as_ref())
                        == Some(&folder.id))
                .then_some(i)
            })
            .collect();
        let showing = self
            .split
            .filter(|pair| self.current().is_some_and(|t| pair.contains(&t.id)));
        indexes.sort_by_key(|i| {
            let t = &self.tabs[*i];
            let visible = *i == self.active || showing.is_some_and(|pair| pair.contains(&t.id));
            std::cmp::Reverse((
                visible,
                if visible {
                    None
                } else {
                    self.workspace.recency(t.id)
                },
            ))
        });
        indexes
    }
    pub(crate) unsafe fn tab_number(&self, index: usize) -> Option<String> {
        (self.workspace.on(workspace_settings::Item::TabNumbers)
            && index < 9
            && GetAsyncKeyState(VK_CONTROL.0 as i32) < 0
            && (!self.workspace.on(workspace_settings::Item::SpaceNumbers)
                || GetAsyncKeyState(VK_MENU.0 as i32) < 0))
            .then(|| (index + 1).to_string())
    }
    pub(crate) fn same_drag_section(&self, a: &Tab, b: &Tab) -> bool {
        let shelf = |tab: &Tab| {
            tab.pin_id
                .and_then(|id| self.workspace.shelves.listed.get(&id))
        };
        a.pinned == b.pinned && a.group == b.group && (!a.pinned || shelf(a) == shelf(b))
    }
    pub(crate) fn listed(&self, t: &Tab) -> bool {
        self.workspace.on(workspace_settings::Item::PinRows)
            && t.pin_id
                .is_some_and(|id| self.workspace.shelves.listed.contains_key(&id))
    }
    pub(crate) fn folder_indent(&self, i: usize) -> f32 {
        let mut parent = self.workspace.shelves.folders[i].parent.as_deref();
        let mut depth = 0;
        while let Some(id) = parent {
            let Some(f) = self
                .workspace
                .shelves
                .folders
                .iter()
                .find(|f| f.space == self.spaces.id && f.id == id)
            else {
                break;
            };
            depth += 1;
            if depth >= 3 {
                break;
            }
            parent = f.parent.as_deref();
        }
        depth as f32 * 14.
    }
    pub(crate) fn pin_indent(&self, index: usize) -> f32 {
        let Some(folder) = self.tabs[index]
            .pin_id
            .and_then(|pin| self.workspace.shelves.listed.get(&pin))
            .and_then(Option::as_ref)
        else {
            return 0.;
        };
        self.workspace
            .shelves
            .folders
            .iter()
            .position(|f| f.space == self.spaces.id && &f.id == folder)
            .map_or(0., |at| self.folder_indent(at) + 14.)
    }
    pub(crate) fn drop_folder_id(&self, i: usize) -> Option<&String> {
        self.workspace
            .shelves
            .folders
            .get(i)
            .filter(|f| f.space == self.spaces.id && !f.live)
            .map(|f| &f.id)
    }
    pub(crate) fn pin_folder_target(&self, index: usize) -> Option<&String> {
        let pin = self.tabs.get(index)?.pin_id?;
        let folder = self.workspace.shelves.listed.get(&pin)?.as_ref()?;
        self.workspace
            .shelves
            .folders
            .iter()
            .find(|f| f.space == self.spaces.id && !f.live && &f.id == folder)
            .map(|f| &f.id)
    }

    fn ordered_pin_session(&self, order: &[u64]) -> Option<OrderedSession> {
        if self.quick_window {
            return None;
        }
        let tabs: BTreeMap<_, _> = self.tabs.iter().map(|t| (t.id, t)).collect();
        let active = self
            .current()
            .and_then(|t| order.iter().position(|id| *id == t.id))
            .unwrap_or(0);
        let deck = spaces::snapshot(
            order.iter().map(|id| tabs[id]),
            active,
            self.side_panel.as_ref(),
            &self.assistant_tabs,
            self.split,
            self.split_ratio,
            &self.spaces.folded,
        );
        Some(OrderedSession {
            slot: self.window_slot,
            space: self.spaces.id,
            window: self.window_preferences(),
            deck,
        })
    }

    fn apply_pin_order(&mut self, order: &[u64]) {
        let active = self.current().map(|t| t.id);
        let ranks: BTreeMap<_, _> = order.iter().enumerate().map(|(i, id)| (*id, i)).collect();
        self.tabs.sort_by_key(|t| ranks[&t.id]);
        self.active = self
            .tabs
            .iter()
            .position(|t| Some(t.id) == active)
            .unwrap_or(0);
    }

    fn folder_key(&self, i: usize) -> String {
        format!("pin-folder:{}", self.workspace.shelves.folders[i].id)
    }
    pub(crate) fn folder_label(&self, i: usize) -> (&str, bool) {
        let f = &self.workspace.shelves.folders[i];
        (&f.name, self.spaces.folded.contains(&self.folder_key(i)))
    }
    pub(crate) unsafe fn fold_pin_folder(&mut self, i: usize) {
        let key = self.folder_key(i);
        if !self.spaces.folded.remove(&key) {
            self.spaces.folded.insert(key);
        }
        self.invalidate();
    }
    pub(crate) fn pin_rows(&self) -> Vec<Row> {
        let mut rows = Vec::new();
        let mut visited = HashSet::new();
        self.gather_pin_rows(None, false, &mut visited, &mut rows);
        rows
    }
    fn gather_pin_rows(
        &self,
        parent: Option<&str>,
        folded: bool,
        visited: &mut HashSet<usize>,
        rows: &mut Vec<Row>,
    ) {
        let shelves = &self.workspace.shelves;
        for (i, f) in shelves
            .folders
            .iter()
            .enumerate()
            .filter(|(_, f)| f.space == self.spaces.id && f.parent.as_deref() == parent)
        {
            if !visited.insert(i) {
                continue;
            }
            if !folded {
                rows.push(Row::Folder(i));
            }
            self.gather_pin_rows(Some(&f.id), folded || self.folder_label(i).1, visited, rows);
        }
        for (i, tab) in self.tabs.iter().enumerate() {
            if self.listed(tab) {
                let folder = shelves.listed[&tab.pin_id.unwrap()]
                    .as_deref()
                    .filter(|id| {
                        shelves
                            .folders
                            .iter()
                            .any(|f| f.space == self.spaces.id && f.id == *id)
                    });
                if folder == parent && (!folded || self.active == i) {
                    rows.push(Row::Tab(i));
                }
            }
        }
    }
    pub(crate) unsafe fn write_pin_row(
        &mut self,
        index: usize,
        listed: bool,
        folder: Option<&str>,
    ) -> Result<()> {
        let already_pinned = self.tabs[index].pin_id.is_some();
        self.set_pin(index, true)?;
        let pin = self.tabs[index].pin_id.unwrap();
        let space = self.spaces.id;
        let after = Placement {
            listed,
            folder: folder.map(str::to_owned),
        };
        let tx = self
            .library
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(spaces::database_error)?;
        let before = Placement::read(&tx, space, pin).map_err(spaces::database_error)?;
        after.write(&tx, pin).map_err(spaces::database_error)?;
        tx.commit().map_err(spaces::database_error)?;
        if let Some(before) = before.filter(|prior| already_pinned && prior != &after) {
            self.arm_close_undo()?;
            if let Some(undo) = &mut self.workspace.undo {
                undo.pin_move = Some(PinMove {
                    space,
                    prior: vec![(pin, before)],
                    created_folder: None,
                    order: None,
                    after,
                });
            }
        }
        self.refresh_pin_placement()
    }
    pub(crate) unsafe fn move_selected_pins(
        &mut self,
        ids: &[u64],
        folder: Option<&String>,
        name: Option<&str>,
    ) -> Result<()> {
        self.place_selected_pins(ids, folder, name, None)
    }

    pub(crate) unsafe fn place_selected_pins(
        &mut self,
        ids: &[u64],
        folder: Option<&String>,
        name: Option<&str>,
        anchor: Option<(u64, bool)>,
    ) -> Result<()> {
        let mut order = None;
        let mut anchor_pin = None;
        if let Some((pivot, after)) = anchor {
            let Some(pin) = self
                .tabs
                .iter()
                .find(|t| t.id == pivot)
                .and_then(|t| t.pin_id)
            else {
                return Ok(());
            };
            anchor_pin = Some(pin);
            let before: Vec<_> = self.tabs.iter().map(|t| t.id).collect();
            let picked: HashSet<_> = ids.iter().copied().collect();
            let mut next: Vec<_> = before
                .iter()
                .copied()
                .filter(|id| !picked.contains(id))
                .collect();
            let Some(at) = next.iter().position(|id| *id == pivot) else {
                return Ok(());
            };
            let at = at + usize::from(after);
            next.splice(
                at..at,
                before.iter().copied().filter(|id| picked.contains(id)),
            );
            if before != next {
                order = Some((before, next));
            }
        }
        let session = order
            .as_ref()
            .and_then(|(_, next)| self.ordered_pin_session(next));
        let space = self.spaces.id;
        let tx = self
            .library
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(spaces::database_error)?;
        let mut created_folder = None;
        let destination = if let Some(name) = name {
            let id: String = tx
                .query_row("SELECT lower(hex(randomblob(16)))", [], |r| r.get(0))
                .map_err(spaces::database_error)?;
            let data = serde_json::json!({"id":id,"name":name,"parent":null}).to_string();
            insert_folder(&tx, space, &data).map_err(spaces::database_error)?;
            created_folder = Some(data);
            id
        } else if let Some(id) = folder {
            let exists: bool = tx.query_row("SELECT EXISTS(SELECT 1 FROM space_exchange e,json_each(e.extras,'$.folders') f WHERE e.space=? AND json_extract(f.value,'$.id')=? AND json_type(f.value,'$.feed') IS NOT 'text')", params![space,id],|r|r.get(0)).map_err(spaces::database_error)?;
            if !exists {
                return Ok(());
            }
            id.clone()
        } else {
            return Ok(());
        };
        let after = Placement {
            listed: true,
            folder: Some(destination),
        };
        if let Some(pin) = anchor_pin {
            if Placement::read(&tx, space, pin)
                .map_err(spaces::database_error)?
                .as_ref()
                != Some(&after)
            {
                return Ok(());
            }
        }
        let mut prior = Vec::new();
        let mut changed = false;
        for tab_id in ids {
            let Some(pin) = self
                .tabs
                .iter()
                .find(|t| t.id == *tab_id && t.pinned)
                .and_then(|t| t.pin_id)
            else {
                return Ok(());
            };
            if pin_sharing::shared(&tx, self.spaces.profile, pin).map_err(spaces::database_error)? {
                return Err(Error::new(
                    E_INVALIDARG,
                    "Pins kept in every Space cannot move into a Space folder.",
                ));
            }
            let Some(before) = Placement::read(&tx, space, pin).map_err(spaces::database_error)?
            else {
                return Ok(());
            };
            if before != after {
                after.write(&tx, pin).map_err(spaces::database_error)?;
                changed = true;
            }
            prior.push((pin, before));
        }
        if let Some(session) = &session {
            session.write(&tx).map_err(spaces::database_error)?;
        }
        tx.commit().map_err(spaces::database_error)?;
        self.selected_tabs.clear();
        if let Some((_, next)) = &order {
            self.apply_pin_order(next);
        }
        if changed || order.is_some() {
            self.arm_close_undo()?;
            if let Some(undo) = &mut self.workspace.undo {
                undo.pin_move = Some(PinMove {
                    space,
                    prior,
                    after,
                    created_folder,
                    order,
                });
            }
        }
        self.refresh_pin_placement()
    }
    pub(crate) unsafe fn undo_pin_move(&mut self, change: PinMove) -> Result<bool> {
        if let Some((_, after)) = &change.order {
            if self.tabs.iter().map(|t| t.id).ne(after.iter().copied()) {
                return Ok(false);
            }
        }
        let session = change
            .order
            .as_ref()
            .and_then(|(before, _)| self.ordered_pin_session(before));
        if self.spaces.id != change.space
            || !change
                .restore(&mut self.library, session.as_ref())
                .map_err(spaces::database_error)?
        {
            return Ok(false);
        }
        if let Some((before, _)) = &change.order {
            self.apply_pin_order(before);
        }
        self.refresh_pin_placement()?;
        Ok(true)
    }
    unsafe fn refresh_pin_placement(&mut self) -> Result<()> {
        self.workspace
            .shelves
            .load(&self.library)
            .map_err(spaces::database_error)?;
        self.reveal_active();
        self.invalidate();
        Ok(())
    }
    pub(crate) unsafe fn create_pin_folder(&mut self, tab: u64, name: &str) -> Result<()> {
        let Some(index) = self.tabs.iter().position(|t| t.id == tab) else {
            return Ok(());
        };
        let parent = self.tabs[index]
            .pin_id
            .and_then(|id| self.workspace.shelves.listed.get(&id))
            .cloned()
            .flatten();
        let parent = parent.and_then(|id| {
            let at = self
                .workspace
                .shelves
                .folders
                .iter()
                .position(|f| f.space == self.spaces.id && f.id == id)?;
            if self.folder_indent(at) >= 28. {
                self.workspace.shelves.folders[at].parent.clone()
            } else {
                Some(id)
            }
        });
        let id: String = self
            .library
            .query_row("SELECT lower(hex(randomblob(16)))", [], |r| r.get(0))
            .map_err(spaces::database_error)?;
        let folder = serde_json::json!({"id":id,"name":name,"parent":parent}).to_string();
        insert_folder(&self.library, self.spaces.id, &folder).map_err(spaces::database_error)?;
        self.write_pin_row(index, true, Some(&id))
    }
    pub(crate) unsafe fn pin_home(&mut self, index: usize) -> Result<()> {
        if let Some(pin) = self.tabs[index].pin_id {
            let home: String = self
                .library
                .query_row("SELECT home FROM pins WHERE id=?", [pin], |r| r.get(0))
                .map_err(spaces::database_error)?;
            if self.tabs[index].url != home {
                self.tabs[index].url = home;
                self.navigate_tab(self.tabs[index].id)?;
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn undo_pin_move_respects_later_moves_and_removed_source_folders() {
        let mut db = Connection::open_in_memory().unwrap();
        db.execute_batch(
            "CREATE TABLE pins(id INTEGER PRIMARY KEY,space INTEGER);
            INSERT INTO pins VALUES(10,2);
            CREATE TABLE pin_exchange(pin INTEGER PRIMARY KEY,attributes TEXT);
            CREATE TABLE space_exchange(space INTEGER PRIMARY KEY,extras TEXT);",
        )
        .unwrap();
        let placement = |f: &str| Placement {
            listed: true,
            folder: Some(f.into()),
        };
        let movement = PinMove {
            space: 2,
            prior: vec![(10, placement("source"))],
            created_folder: None,
            after: placement("target"),
            order: None,
        };
        placement("later").write(&db, 10).unwrap();
        assert!(!movement.restore(&mut db, None).unwrap());
        assert!(Placement::read(&db, 2, 10).unwrap() == Some(placement("later")));
        movement.after.write(&db, 10).unwrap();
        assert!(!movement.restore(&mut db, None).unwrap());
        db.execute(
            "INSERT INTO space_exchange VALUES(2,?1)",
            [r#"{"folders":[{"id":"source"}]}"#],
        )
        .unwrap();
        assert!(movement.restore(&mut db, None).unwrap());
        assert!(Placement::read(&db, 2, 10).unwrap() == Some(placement("source")));
    }
    #[test]
    fn registered_pin_sites_respect_multi_label_suffixes_tenants_and_addresses() {
        for (host, site) in [
            ("www.shop.example.co.uk", Some("example.co.uk")),
            ("example.com", Some("example.com")),
            ("a.github.io", Some("a.github.io")),
            ("github.io", None),
            ("127.0.0.1", None),
            ("[::1]", None),
            ("localhost", None),
        ] {
            assert_eq!(
                pin_site(&format!("https://{host}/")).as_deref(),
                site,
                "{host}"
            );
        }
    }
    #[test]
    fn folder_tree_sanitizes_cycles_missing_parents_depth_and_cross_space_ids() {
        let mut shelves = Shelves::default();
        for (space, id, parent) in [
            (1, "root", None),
            (1, "child", Some("root")),
            (1, "third", Some("child")),
            (1, "deep", Some("third")),
            (1, "lost", Some("missing")),
            (1, "loop", Some("other")),
            (1, "other", Some("loop")),
            (1, "root", Some("root")),
            (2, "root", Some("third")),
        ] {
            shelves.folders.push(Folder {
                live: false,
                space,
                id: id.into(),
                parent: parent.map(str::to_owned),
                name: id.into(),
            });
        }
        shelves.sanitize_folders();
        let parents: Vec<_> = shelves
            .folders
            .iter()
            .map(|f| f.parent.as_deref())
            .collect();
        assert_eq!(
            parents,
            [
                None,
                Some("root"),
                Some("child"),
                Some("child"),
                None,
                None,
                Some("loop"),
                None
            ]
        );
    }
}
