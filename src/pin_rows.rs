use crate::*;
use rusqlite::{params, Connection};
use std::collections::{BTreeMap, HashSet};

#[derive(Default)]
pub(crate) struct Shelves {
    listed: BTreeMap<i64, Option<String>>,
    folders: Vec<Folder>,
    pub spaces: Vec<space_buttons::Button>,
    pub several_profiles: bool,
    pub space_button_scroll: Option<(i64, usize)>,
}
struct Folder {
    space: i64,
    id: String,
    name: String,
    parent: Option<String>,
}

impl Shelves {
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
        self.listed = db.prepare("SELECT pin,json_extract(attributes,'$.folder') FROM pin_exchange WHERE json_extract(attributes,'$.listed')=1")?.query_map([],|r|Ok((r.get(0)?,r.get(1)?)))?.collect::<rusqlite::Result<_>>()?;
        self.folders = db.prepare("SELECT e.space,json_extract(j.value,'$.id'),json_extract(j.value,'$.name'),json_extract(j.value,'$.parent') FROM space_exchange e,json_each(e.extras,'$.folders') j WHERE json_type(j.value,'$.id')='text' AND json_type(j.value,'$.name')='text' ORDER BY e.space,j.key")?.query_map([],|r|Ok(Folder{space:r.get(0)?,id:r.get(1)?,name:r.get(2)?,parent:r.get(3)?}))?.collect::<rusqlite::Result<_>>()?;
        self.sanitize_folders();
        self.several_profiles = db.query_row(
            "SELECT EXISTS(SELECT 1 FROM profiles LIMIT 1 OFFSET 1)",
            [],
            |row| row.get(0),
        )?;
        self.spaces = db
            .prepare("SELECT s.id,s.profile,s.name,json_extract(e.extras,'$.icon'),s.id=(SELECT min(h.id) FROM spaces h WHERE h.profile=s.profile) FROM ordered_spaces s LEFT JOIN space_exchange e ON e.space=s.id ORDER BY s.profile,s.position,s.id")?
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
        self.workspace.folder_card = Some((inner, y));
        let cells = self.folder_card_cells();
        let (_, top) = cells.first().ok_or(E_FAIL)?;
        let target = self.hit(62., *top + 13.);
        self.click(62., *top + 13.)?;
        let preview = target == 18001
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
        if let Some(web) = &tab.web {
            let mode = if !tab.pinned {
                0
            } else if self.workspace.on(workspace_settings::Item::PinNewLinks) {
                2
            } else if self.workspace.on(workspace_settings::Item::PinHome) {
                1
            } else {
                0
            };
            let script =
                include_str!("../target/web/pin-links.js").replace("PIN_MODE", &mode.to_string());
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
    pub(crate) fn folder_card_cells(&self) -> Vec<(usize, f32)> {
        let Some((i, anchor)) = self.workspace.folder_card else {
            return vec![];
        };
        if !self.workspace.on(workspace_settings::Item::FolderPeek)
            || self.settings_open
            || self.field_open
            || !self.expanded_column()
        {
            return vec![];
        }
        let Some(folder) = self.workspace.shelves.folders.get(i) else {
            return vec![];
        };
        if folder.space != self.spaces.id || !self.folder_label(i).1 {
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
            std::cmp::Reverse((
                *i == self.active || showing.is_some_and(|pair| pair.contains(&t.id)),
                self.workspace.recency(t.id),
            ))
        });
        indexes.truncate(((self.height - 95.) / 26.).clamp(1., 32.) as usize);
        let top = anchor
            .min(self.height - 47. - indexes.len() as f32 * 26.)
            .max(45.);
        indexes
            .into_iter()
            .enumerate()
            .map(|(n, i)| (i, top + n as f32 * 26.))
            .collect()
    }
    pub(crate) unsafe fn draw_folder_card(&self, ink: u32) {
        let cells = self.folder_card_cells();
        if let (Some((_, top)), Some((_, end))) = (cells.first(), cells.last()) {
            self.graphics.panel(
                rect(
                    self.column_origin() + 35.,
                    *top - 2.,
                    self.column_origin() + self.side_width() - 9.,
                    *end + 28.,
                ),
                6.,
                if self.preferences.dark {
                    0x323237
                } else {
                    0xf6f6fa
                },
                1.,
            );
            for (i, y) in cells {
                if self.hover == 18000 + i as i32 {
                    self.graphics.panel(
                        rect(
                            self.column_origin() + 38.,
                            y,
                            self.column_origin() + self.side_width() - 12.,
                            y + 26.,
                        ),
                        5.,
                        ink,
                        0.09,
                    );
                }
                self.graphics.text(
                    &self.tabs[i].title,
                    rect(
                        self.column_origin() + 45.,
                        y,
                        self.column_origin() + self.side_width() - 17.,
                        y + 26.,
                    ),
                    12.,
                    ink,
                );
            }
        }
    }
    pub(crate) unsafe fn tab_number(&self, index: usize) -> Option<String> {
        (self.workspace.on(workspace_settings::Item::TabNumbers)
            && index < 9
            && GetAsyncKeyState(VK_CONTROL.0 as i32) < 0
            && (!self.workspace.on(workspace_settings::Item::SpaceNumbers)
                || GetAsyncKeyState(VK_MENU.0 as i32) < 0))
            .then(|| (index + 1).to_string())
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
        self.set_pin(index, true)?;
        let id = self.tabs[index].pin_id.unwrap();
        self.library.execute("INSERT INTO pin_exchange(pin,attributes) VALUES(?1,json_object('listed',json(?2),'folder',?3)) ON CONFLICT(pin) DO UPDATE SET attributes=json_set(attributes,'$.listed',json(?2),'$.folder',?3)",params![id, if listed {"true"}else{"false"},folder]).map_err(spaces::database_error)?;
        self.workspace
            .shelves
            .load(&self.library)
            .map_err(spaces::database_error)?;
        self.reveal_active();
        self.invalidate();
        Ok(())
    }
    pub(crate) unsafe fn arrange_pin(&mut self, index: usize, x: f32, y: f32) -> Result<()> {
        let mut options = vec![
            "Pin as a row".to_owned(),
            "Pin as a square".to_owned(),
            "New folder…".to_owned(),
        ];
        let folders: Vec<_> = self
            .workspace
            .shelves
            .folders
            .iter()
            .filter(|f| f.space == self.spaces.id)
            .map(|f| (f.id.clone(), f.name.clone()))
            .collect();
        options.extend(folders.iter().map(|(_, name)| format!("Move to {name}")));
        match self.choose(x, y, options.iter().map(String::as_str), "")? {
            Some(0) => self.write_pin_row(index, true, None),
            Some(1) => self.write_pin_row(index, false, None),
            Some(2) => self.ask_name(NameTarget::PinFolder(self.tabs[index].id), "New folder"),
            Some(i) => self.write_pin_row(index, true, Some(&folders[i - 3].0)),
            None => Ok(()),
        }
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
        self.library.execute("INSERT INTO space_exchange(space,extras) VALUES(?1,json_object('folders',json_array(json(?2)))) ON CONFLICT(space) DO UPDATE SET extras=json_insert(json_set(extras,'$.folders',COALESCE(json_extract(extras,'$.folders'),json('[]'))),'$.folders[#]',json(?2))",params![self.spaces.id,folder]).map_err(spaces::database_error)?;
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
