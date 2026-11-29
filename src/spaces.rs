use crate::*;
use rusqlite::params;
use serde_json::{json, Value};
use std::collections::{BTreeMap, BTreeSet};

#[derive(Default)]
pub struct Deck {
    pub tabs: Vec<Tab>,
    pub panel: Option<Tab>,
    active: usize,
    split: Option<[u64; 2]>,
    ratio: f32,
    folded: BTreeSet<String>,
}
impl Deck {
    pub fn close(&mut self, id: u64) {
        if self.panel.as_ref().is_some_and(|p| p.id == id) {
            self.panel = None;
            return;
        }
        if let Some(i) = self.tabs.iter().position(|t| t.id == id) {
            self.tabs.remove(i);
            if self.split.is_some_and(|p| p.contains(&id)) {
                self.split = None;
            }
            if i < self.active {
                self.active -= 1;
            }
            self.active = self.active.min(self.tabs.len().saturating_sub(1));
        }
    }
    pub fn pages(&self) -> impl Iterator<Item = &Tab> {
        self.tabs.iter().chain(self.panel.iter())
    }
    pub fn pages_mut(&mut self) -> impl Iterator<Item = &mut Tab> {
        self.tabs.iter_mut().chain(self.panel.iter_mut())
    }
    pub fn snapshot(&self) -> Value {
        snapshot(
            &self.tabs,
            self.active,
            self.panel.as_ref(),
            self.split,
            self.ratio,
            &self.folded,
        )
    }
}
pub fn snapshot(
    tabs: &[Tab],
    active: usize,
    panel: Option<&Tab>,
    split: Option<[u64; 2]>,
    ratio: f32,
    folded: &BTreeSet<String>,
) -> Value {
    let tabs_json: Vec<_> = tabs
        .iter()
        .map(|t| json!({"url":session::safe_url(&t.url),"title":t.title,"named":t.named,"pinned":t.pinned,"pin_id":t.pin_id,"twin":t.twin.as_ref().map(crate::twins::Twin::snapshot),"group":t.group,"touched":t.rest.touched()}))
        .collect();
    let pair = split.and_then(|[a, b]| {
        Some([
            tabs.iter().position(|t| t.id == a)?,
            tabs.iter().position(|t| t.id == b)?,
        ])
    });
    json!({"tabs":tabs_json,"active":active,"side_panel":panel.map(|p|session::safe_url(&p.url)),"split":pair,"split_ratio":ratio,"folded":folded})
}

pub struct Spaces {
    pub id: i64,
    pub profile: i64,
    pub store: i64,
    pub colour: usize,
    pub name: String,
    pub profile_name: String,
    pub parked: BTreeMap<i64, Deck>,
    pub folded: BTreeSet<String>,
}
impl Default for Spaces {
    fn default() -> Self {
        Self {
            id: 1,
            profile: 1,
            store: 1,
            colour: 0,
            name: "Home".into(),
            profile_name: "Personal".into(),
            parked: Default::default(),
            folded: Default::default(),
        }
    }
}
fn move_space(
    db: &mut rusqlite::Connection,
    profile: i64,
    id: i64,
    right: bool,
) -> rusqlite::Result<()> {
    let tx = db.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
    let mut spaces = {
        let mut query =
            tx.prepare("SELECT id FROM ordered_spaces WHERE profile=? ORDER BY position,id")?;
        let rows = query.query_map([profile], |row| row.get::<_, i64>(0))?;
        rows.collect::<rusqlite::Result<Vec<_>>>()?
    };
    if let Some(index) = spaces.iter().position(|&space| space == id) {
        let next = if right {
            index.checked_add(1)
        } else {
            index.checked_sub(1)
        };
        if let Some(next) = next.filter(|n| *n < spaces.len()) {
            spaces.swap(index, next);
            let mut save =
                tx.prepare("INSERT OR REPLACE INTO space_positions(space,position) VALUES(?,?)")?;
            for (position, id) in spaces.into_iter().enumerate() {
                save.execute(params![id, position])?;
            }
        }
    }
    tx.commit()
}

pub fn database_error(e: rusqlite::Error) -> Error {
    Error::new(E_FAIL, e.to_string())
}
#[derive(Clone)]
pub enum NameTarget {
    VaultSite(i64),
    Subscription(opt_in::List),
    RenameTab(u64),
    RouteHost,
    PinFolder(u64),
    ThemeNumber(visual_settings::Item),
    Space,
    Profile,
    Group(u64),
    RenameSpace,
    RenameProfile,
    RenameGroup(u64),
    SearchKeyword,
    CustomEngine(bool),
    CustomSuggestions,
    SearchTemplate(String),
    StoreExtension,
    SiteAccess(String),
    EditSites(String),
    MoveToNewSpace(u64),
    IsolatedSpace,
}

impl App {
    pub(crate) unsafe fn ask_name(&mut self, target: NameTarget, hint: &str) -> Result<()> {
        self.action(Action::Address)?;
        self.name_target = Some(target);
        self.layout();
        SetWindowTextW(self.edit, PCWSTR(wide(hint).as_ptr()))?;
        SendMessageW(self.edit, EM_SETSEL, Some(WPARAM(0)), Some(LPARAM(-1)));
        Ok(())
    }
    pub(crate) unsafe fn apply_name(&mut self, target: NameTarget, text: &str) -> Result<()> {
        if let NameTarget::VaultSite(profile) = target {
            return self.add_vault_site(profile, text);
        }
        if let NameTarget::RenameTab(id) = target {
            if let Some(t) = self.tabs.iter_mut().find(|t| t.id == id) {
                let label = text.trim();
                if label.chars().count() > 160 || label.chars().any(char::is_control) {
                    return Err(Error::new(
                        E_INVALIDARG,
                        "Enter a name of up to 160 characters.",
                    ));
                }
                if t.named && label.is_empty() {
                    t.rest.touch();
                }
                t.named = !label.is_empty();
                t.title = if t.named {
                    label.to_string()
                } else {
                    t.web
                        .as_ref()
                        .and_then(|w| browser::take_string(|s| w.DocumentTitle(s)).ok())
                        .filter(|s| !s.is_empty())
                        .unwrap_or_else(|| t.url.clone())
                };
                if self.share_tabs {
                    twin_rows::publish_name(&self.library, t).map_err(database_error)?;
                }
                self.invalidate();
            }
            return Ok(());
        }
        if matches!(target, NameTarget::RouteHost) {
            return self.edit_route(text);
        }
        if matches!(target, NameTarget::CustomSuggestions) {
            self.preferences.suggest_template = if text.trim().is_empty() {
                String::new()
            } else {
                crate::search_shortcuts::custom_template(text)
                    .filter(|s| s.starts_with("https://"))
                    .ok_or_else(|| {
                        Error::new(
                            E_INVALIDARG,
                            "Enter an HTTPS suggestions URL with %s, or leave the field empty.",
                        )
                    })?
            };
            self.save_session().map_err(database_error)?;
            return Ok(());
        }
        if let NameTarget::CustomEngine(alternate) = target {
            return self.save_custom_engine(text, alternate);
        }
        if let NameTarget::SearchTemplate(key) = target {
            return self.save_keyword(&key, text);
        }
        if matches!(target, NameTarget::SearchKeyword) {
            return self.edit_keyword(text);
        }
        if let NameTarget::Subscription(list) = target {
            return self.confirm_subscription(list, text);
        }
        if let NameTarget::ThemeNumber(item) = target {
            return self.set_theme_number(item, text);
        }
        if matches!(target, NameTarget::StoreExtension) {
            return self.store_package(text);
        }
        match &target {
            NameTarget::SiteAccess(folder) | NameTarget::EditSites(folder) => {
                // Only the access-mode chooser may request all sites or on-click access.
                let list = site_access::hosts(text)?
                    .into_iter()
                    .collect::<Vec<_>>()
                    .join(", ");
                return if matches!(target, NameTarget::SiteAccess(_)) {
                    self.scoped_extension(folder, &list)
                } else {
                    self.update_sites(folder, &list)
                };
            }
            _ => {}
        }
        let name = text.trim();
        if name.is_empty() || name.chars().count() > 80 || name.chars().any(char::is_control) {
            return Err(Error::new(
                E_INVALIDARG,
                "Enter a name between 1 and 80 characters.",
            ));
        }
        match target {
            NameTarget::PinFolder(id) => return self.create_pin_folder(id, name),
            NameTarget::SearchKeyword
            | NameTarget::CustomSuggestions
            | NameTarget::CustomEngine(_)
            | NameTarget::SearchTemplate(_)
            | NameTarget::RenameTab(_)
            | NameTarget::RouteHost
            | NameTarget::VaultSite(_)
            | NameTarget::Subscription(_)
            | NameTarget::ThemeNumber(_)
            | NameTarget::StoreExtension
            | NameTarget::SiteAccess(_)
            | NameTarget::EditSites(_) => {
                unreachable!()
            }
            NameTarget::Space | NameTarget::Profile | NameTarget::IsolatedSpace => {
                let tx = self.library.transaction().map_err(database_error)?;
                let (profile, space_name) = if matches!(target, NameTarget::Profile) {
                    tx.execute("INSERT INTO profiles(name) VALUES(?)", [name])
                        .map_err(database_error)?;
                    (tx.last_insert_rowid(), "Home")
                } else {
                    (self.spaces.profile, name)
                };
                tx.execute(
                    "INSERT INTO spaces(profile,name) VALUES(?,?)",
                    params![profile, space_name],
                )
                .map_err(database_error)?;
                let id = tx.last_insert_rowid();
                if matches!(target, NameTarget::IsolatedSpace) {
                    tx.execute("INSERT INTO isolated_spaces(space) VALUES(?)", [id])
                        .map_err(database_error)?;
                }
                tx.commit().map_err(database_error)?;
                self.open_profile_space(id)?;
            }
            NameTarget::MoveToNewSpace(tab) => {
                self.library
                    .execute(
                        "INSERT INTO spaces(profile,name) VALUES(?,?)",
                        params![self.spaces.profile, name],
                    )
                    .map_err(database_error)?;
                self.move_tab_to_space(tab, self.library.last_insert_rowid())?;
            }
            NameTarget::RenameSpace => {
                self.library
                    .execute(
                        "UPDATE spaces SET name=? WHERE id=?",
                        params![name, self.spaces.id],
                    )
                    .map_err(database_error)?;
                self.spaces.name = name.into();
            }
            NameTarget::RenameProfile => {
                self.library
                    .execute(
                        "UPDATE profiles SET name=? WHERE id=?",
                        params![name, self.spaces.profile],
                    )
                    .map_err(database_error)?;
                self.spaces.profile_name = name.into();
            }
            NameTarget::Group(id) => {
                if let Some(i) = self.tabs.iter().position(|t| t.id == id) {
                    self.set_pin(i, false)?;
                    let t = &mut self.tabs[i];
                    t.group = Some(name.into());

                    self.spaces.folded.remove(name);
                }
            }
            NameTarget::RenameGroup(id) => {
                if let Some(old) = self
                    .tabs
                    .iter()
                    .find(|t| t.id == id)
                    .and_then(|t| t.group.clone())
                {
                    for t in &mut self.tabs {
                        if t.group.as_ref() == Some(&old) {
                            t.group = Some(name.into());
                        }
                    }
                    if self.spaces.folded.remove(&old) {
                        self.spaces.folded.insert(name.into());
                    }
                }
            }
        }
        self.invalidate();
        Ok(())
    }

    pub(crate) fn storage_key(&self, id: i64, profile: i64) -> Result<i64> {
        self.library.query_row("SELECT CASE WHEN EXISTS(SELECT 1 FROM isolated_spaces WHERE space=?1) THEN -?1 ELSE ?2 END",params![id,profile],|r|r.get(0)).map_err(database_error)
    }
    pub(crate) fn space_colour(&self, id: i64) -> Result<usize> {
        self.library
            .query_row(
                "SELECT COALESCE((SELECT colour FROM space_colours WHERE space=?),0)",
                [id],
                |r| r.get::<_, i64>(0),
            )
            .map(|n| {
                usize::try_from(n)
                    .ok()
                    .filter(|i| *i < COLOURS.len() + GRADIENTS.len())
                    .unwrap_or(0)
            })
            .map_err(database_error)
    }
    pub(crate) unsafe fn pick_colour(&mut self, x: f32, y: f32) -> Result<()> {
        if let Some(index) = self.choose(
            x,
            y,
            COLOURS
                .iter()
                .map(|c| c.0)
                .chain(GRADIENTS.iter().map(|g| g.0)),
            look_name(self.spaces.colour),
        )? {
            self.library
                .execute(
                    "INSERT OR REPLACE INTO space_colours VALUES(?,?)",
                    params![self.spaces.id, index],
                )
                .map_err(database_error)?;
            self.spaces.colour = index;
            self.invalidate();
        }
        Ok(())
    }
    pub(crate) unsafe fn numbered_space(&mut self, n: usize) -> Result<()> {
        use rusqlite::OptionalExtension;
        let id = self
            .library
            .query_row(
                "SELECT id FROM ordered_spaces WHERE profile=? ORDER BY position,id LIMIT 1 OFFSET ?",
                params![self.spaces.profile, n],
                |r| r.get(0),
            )
            .optional()
            .map_err(database_error)?;
        if let Some(id) = id {
            self.switch_space(id)?;
        }
        Ok(())
    }
    pub(crate) unsafe fn space_menu(&mut self, x: f32, y: f32, profiles: bool) -> Result<()> {
        if !profiles && !self.workspace.on(workspace_settings::Item::Spaces) {
            return Ok(());
        }
        let sql = if profiles {
            "SELECT COALESCE((SELECT s.id FROM spaces s JOIN recent_space r ON s.id=r.space AND s.profile=r.profile WHERE r.profile=p.id),(SELECT MIN(id) FROM spaces WHERE profile=p.id)),p.name FROM profiles p ORDER BY p.id"
        } else {
            "SELECT id,name FROM ordered_spaces WHERE profile=? ORDER BY position,id"
        };
        let mut query = self.library.prepare(sql).map_err(database_error)?;
        let mut rows = if profiles {
            query.query([])
        } else {
            query.query([self.spaces.profile])
        }
        .map_err(database_error)?;
        let mut items = Vec::new();
        while let Some(row) = rows.next().map_err(database_error)? {
            items.push((
                row.get::<_, i64>(0).map_err(database_error)?,
                row.get::<_, String>(1).map_err(database_error)?,
            ));
        }
        drop(rows);
        drop(query);
        let (create, rename, current) = if profiles {
            (
                "New profile…",
                "Rename profile…",
                self.spaces.profile_name.as_str(),
            )
        } else {
            ("New space…", "Rename space…", self.spaces.name.as_str())
        };
        use components::MenuItem;
        let mut commands = vec![MenuItem::new(create), MenuItem::new(rename)];
        if !profiles {
            commands.extend(
                ["New space with separate sign-ins…", "Colour…", "Icon…"].map(MenuItem::new),
            );
            if let Some(index) = items.iter().position(|(id, _)| *id == self.spaces.id) {
                if index > 0 {
                    commands.push(MenuItem::new("Move Left"));
                }
                if index + 1 < items.len() {
                    commands.push(MenuItem::new("Move Right"));
                }
            }
            let groups = self
                .tabs
                .iter()
                .filter(|tab| !tab.pinned)
                .filter_map(|tab| tab.group.as_ref());
            let mut fold = MenuItem::new("Fold All Groups");
            let mut unfold = MenuItem::new("Unfold All Groups");
            fold.enabled = groups
                .clone()
                .any(|name| !self.spaces.folded.contains(name));
            unfold.enabled = groups.clone().any(|name| self.spaces.folded.contains(name));
            if fold.enabled || unfold.enabled {
                commands.extend([fold, unfold]);
            }
        }
        let options = items
            .iter()
            .map(|(id, name)| {
                let mut item = MenuItem::new(name);
                item.checked = *id == self.spaces.id;
                item
            })
            .chain(commands.iter().copied());
        let Some(index) = self.choose_items(x, y, options)? else {
            return Ok(());
        };
        if let Some((id, _)) = items.get(index) {
            return self.open_profile_space(*id);
        }
        match commands[index - items.len()].label {
            cmd if cmd == create => self.ask_name(
                if profiles {
                    NameTarget::Profile
                } else {
                    NameTarget::Space
                },
                if profiles { "New profile" } else { "New space" },
            )?,
            cmd if cmd == rename => {
                let name = current.to_owned();
                self.ask_name(
                    if profiles {
                        NameTarget::RenameProfile
                    } else {
                        NameTarget::RenameSpace
                    },
                    &name,
                )?;
            }
            "New space with separate sign-ins…" => {
                self.ask_name(NameTarget::IsolatedSpace, "New space")?
            }
            "Colour…" => self.pick_colour(x, y)?,
            "Icon…" => self.pick_space_icon(x, y)?,
            cmd @ ("Move Left" | "Move Right") => {
                move_space(
                    &mut self.library,
                    self.spaces.profile,
                    self.spaces.id,
                    cmd == "Move Right",
                )
                .map_err(database_error)?;
                self.workspace
                    .shelves
                    .load(&self.library)
                    .map_err(database_error)?;
                self.workspace.shelves.space_button_scroll = None;
                self.invalidate();
            }
            cmd @ ("Fold All Groups" | "Unfold All Groups") => {
                if cmd == "Fold All Groups" {
                    self.spaces.folded.extend(
                        self.tabs
                            .iter()
                            .filter(|tab| !tab.pinned)
                            .filter_map(|tab| tab.group.clone()),
                    );
                } else {
                    self.spaces.folded.clear();
                }
                self.save_session().map_err(database_error)?;
                self.invalidate();
            }
            _ => unreachable!(),
        }
        Ok(())
    }

    pub(crate) unsafe fn move_menu(&mut self, index: usize, x: f32, y: f32) -> Result<()> {
        let options = {
            let mut q = self
                .library
                .prepare("SELECT id,name FROM ordered_spaces WHERE profile=? AND id<>? ORDER BY position,id")
                .map_err(database_error)?;
            let rows = q
                .query_map(params![self.spaces.profile, self.spaces.id], |r| {
                    Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?))
                })
                .map_err(database_error)?;
            rows.collect::<rusqlite::Result<Vec<_>>>()
                .map_err(database_error)?
        };
        let tab = self.tabs[index].id;
        let selected = self.choose(
            x,
            y,
            options
                .iter()
                .map(|(_, s)| s.as_str())
                .chain(["New space..."]),
            "",
        )?;
        if let Some(choice) = selected {
            if let Some((id, _)) = options.get(choice) {
                self.move_tab_to_space(tab, *id)?;
            } else {
                self.ask_name(NameTarget::MoveToNewSpace(tab), "New space")?;
            }
        }
        Ok(())
    }
    unsafe fn move_tab_to_space(&mut self, tab: u64, id: i64) -> Result<()> {
        let source = self.spaces.id;
        if source == id {
            return Ok(());
        }
        let profile: i64 = self
            .library
            .query_row("SELECT profile FROM spaces WHERE id=?", [id], |r| r.get(0))
            .map_err(database_error)?;
        if profile != self.spaces.profile || self.storage_key(id, profile)? != self.spaces.store {
            return Err(Error::new(
                E_INVALIDARG,
                "A live tab can only move between spaces that share sign-ins.",
            ));
        }
        self.switch_space(id)?;
        if self.tabs.len() >= 32 {
            self.switch_space(source)?;
            return Err(Error::new(
                E_FAIL,
                "The destination space already has 32 tabs.",
            ));
        }
        let deck = self
            .spaces
            .parked
            .get_mut(&source)
            .ok_or_else(|| Error::from(E_FAIL))?;
        let i = deck
            .tabs
            .iter()
            .position(|t| t.id == tab)
            .ok_or_else(|| Error::from(E_FAIL))?;
        if let Some(pin) = deck.tabs[i].pin_id {
            self.library
                .execute(
                    "UPDATE pins SET space=? WHERE id=? AND space=?",
                    params![id, pin, source],
                )
                .map_err(database_error)?;
        }
        if let Some(twin) = &deck.tabs[i].twin {
            self.library
                .execute(
                    "UPDATE shared_tabs SET space=?,group_name=NULL WHERE id=? AND space=?",
                    params![id, twin.id, source],
                )
                .map_err(database_error)?;
        }
        let mut moved = deck.tabs.remove(i);
        if deck.split.is_some_and(|p| p.contains(&tab)) {
            deck.split = None;
        }
        if i < deck.active {
            deck.active -= 1;
        }
        deck.active = deck.active.min(deck.tabs.len().saturating_sub(1));
        moved.group = None;
        self.tabs.push(moved);
        self.action(Action::Select(self.tabs.len() - 1))?;
        Ok(())
    }

    pub(crate) unsafe fn apply_spaces_mode(&mut self) -> Result<()> {
        if self.workspace.on(workspace_settings::Item::Spaces) || self.tabs.is_empty() {
            return Ok(());
        }
        let settings = self.settings_open.then_some(self.settings_page);
        self.switch_space(self.spaces.id)?;
        if let Some(page) = settings.filter(|_| !self.settings_open) {
            self.open_settings_page(page)?;
        }
        if !self.spaces.parked.is_empty() {
            self.save_session().map_err(database_error)?;
            self.spaces.parked.clear();
        }
        Ok(())
    }

    pub(crate) unsafe fn switch_space(&mut self, id: i64) -> Result<()> {
        let id = if self.workspace.on(workspace_settings::Item::Spaces) {
            id
        } else {
            self.library.query_row("SELECT MIN(id) FROM spaces WHERE profile=(SELECT profile FROM spaces WHERE id=?)", [id], |row|row.get(0)).map_err(database_error)?
        };
        if self.spaces.id == id {
            return Ok(());
        }
        if self.floating_video.is_some() {
            self.float_command(floating_video::Command::Close)?;
        }
        let (profile,name,profile_name,data):(i64,String,String,Option<String>)=self.library.query_row("SELECT p.id,s.name,p.name,CASE WHEN ?2=1 THEN s.deck ELSE (SELECT deck FROM window_decks WHERE window=?2 AND space=s.id) END FROM spaces s JOIN profiles p ON s.profile=p.id WHERE s.id=?1",[id,self.window_slot],|r|Ok((r.get(0)?,r.get(1)?,r.get(2)?,r.get(3)?))).map_err(database_error)?;
        let archived = self.closed_window.decks.remove(&id);
        let saved = archived.or(data
            .map(|s| serde_json::from_str::<Value>(&s))
            .transpose()
            .map_err(|e| Error::new(E_FAIL, e.to_string()))?);
        let store = self.storage_key(id, profile)?;
        let colour = self.space_colour(id)?;
        self.library
            .execute(
                "INSERT OR REPLACE INTO recent_space(profile,space) VALUES(?,?)",
                params![profile, id],
            )
            .map_err(database_error)?;
        self.hide_glance();
        let old = Deck {
            tabs: std::mem::take(&mut self.tabs),
            panel: self.side_panel.take(),
            active: self.active,
            split: self.split.take(),
            ratio: self.split_ratio,
            folded: std::mem::take(&mut self.spaces.folded),
        };
        for tab in old.pages() {
            if let Some(c) = &tab.controller {
                let _ = c.SetIsVisible(false);
            }
        }
        self.spaces.parked.insert(self.spaces.id, old);
        self.data_version = 0;
        self.spaces.store = store;
        self.spaces.colour = colour;
        self.spaces.id = id;
        self.spaces.profile = profile;
        self.load_home_tiles()?;
        self.spaces.name = name;
        self.spaces.profile_name = profile_name;
        self.extensions.clear();
        self.popup.take();
        self.extension_panels
            .retain(|p| p.store == self.spaces.store);
        self.glide = None;
        self.tab_offset = 0;
        self.hover = -1;
        self.field_open = false;
        self.settings_open = false;
        self.name_target = None;
        let _ = ShowWindow(self.edit, SW_HIDE);
        if let Some(deck) = self.spaces.parked.remove(&id) {
            self.tabs = deck.tabs;
            self.side_panel = deck.panel;
            self.active = deck.active;
            self.split = deck.split;
            self.split_ratio = deck.ratio;
            self.spaces.folded = deck.folded;
        } else {
            self.active = 0;
            self.split_ratio = 0.5;
            if let Some(data) = saved {
                self.restore_deck(&data)?;
            }
        }
        if self.tabs.is_empty() {
            self.add_tab(navigation::HOME.into())?;
        }
        self.workspace
            .shelves
            .load(&self.library)
            .map_err(database_error)?;
        self.reveal_active();
        self.layout();
        self.invalidate();
        Ok(())
    }
}

pub const COLOURS: &[(&str, u32)] = &[
    ("None", 0x747884),
    ("Blue", 0x4285f5),
    ("Green", 0x33a873),
    ("Orange", 0xf59e33),
    ("Red", 0xe65466),
    ("Violet", 0x9e66e6),
    ("Pink", 0xeb80ac),
    ("Teal", 0x40aaaa),
];

// Search's six SpaceGradient presets sampled at the same 24 stops along its
// gamut-mapped OKLab curve. No texture assets are needed for these washes.
pub const GRADIENTS: &[(&str, [u32; 24])] = &[
    (
        "Sunrise",
        [
            0xc69612, 0xc99414, 0xcc9318, 0xcf911c, 0xd28f21, 0xd58c27, 0xd98a2d, 0xdc8834,
            0xdf853b, 0xe18343, 0xe4814c, 0xe67e54, 0xe77c5c, 0xe87b65, 0xe9796d, 0xe97875,
            0xe8777c, 0xe87783, 0xe7778a, 0xe67690, 0xe57695, 0xe4779a, 0xe2779f, 0xe177a3,
        ],
    ),
    (
        "Lagoon",
        [
            0x00b7a8, 0x00b7ac, 0x00b6af, 0x00b6b3, 0x00b5b6, 0x00b4ba, 0x00b4be, 0x00b3c2,
            0x00b3c6, 0x00b2ca, 0x00b1ce, 0x00b0d2, 0x00b0d7, 0x00afdb, 0x0eaedf, 0x1dace2,
            0x27abe5, 0x30aae7, 0x38a9ea, 0x3ea8ec, 0x44a6ed, 0x4aa5ef, 0x4ea4f1, 0x53a3f2,
        ],
    ),
    (
        "Orchard",
        [
            0x8bad42, 0x87ae46, 0x84af4a, 0x80b04e, 0x7cb053, 0x77b157, 0x73b25c, 0x6eb360,
            0x69b465, 0x63b46a, 0x5eb56f, 0x58b673, 0x52b678, 0x4bb77d, 0x45b782, 0x3eb787,
            0x37b78c, 0x31b890, 0x29b895, 0x22b899, 0x1ab89d, 0x12b7a1, 0x09b7a5, 0x00b7a8,
        ],
    ),
    (
        "Dusk",
        [
            0x8696f5, 0x8d94f4, 0x9491f2, 0x9c8ff0, 0xa38ced, 0xaa89e9, 0xb187e5, 0xb884e0,
            0xbe82db, 0xc380d6, 0xc87ed0, 0xcc7dcb, 0xd07bc5, 0xd57abc, 0xda78b2, 0xdf77a7,
            0xe47699, 0xe7768a, 0xe8777b, 0xe9796c, 0xe77b5e, 0xe57e52, 0xe38147, 0xe0843e,
        ],
    ),
    (
        "Glacier",
        [
            0x00b1ce, 0x08b0d1, 0x12b0d4, 0x1aafd7, 0x21aeda, 0x29addc, 0x30acdf, 0x36abe2,
            0x3da9e4, 0x43a8e7, 0x4aa7e9, 0x50a6eb, 0x55a4ed, 0x5ba3ee, 0x60a1f0, 0x65a0f1,
            0x6a9ff2, 0x6f9df3, 0x739cf3, 0x779bf4, 0x7b99f4, 0x7f98f5, 0x8397f5, 0x8696f5,
        ],
    ),
    (
        "Ember",
        [
            0xe97871, 0xe9796d, 0xe97969, 0xe87a65, 0xe87b61, 0xe77c5d, 0xe77d58, 0xe67e54,
            0xe57f4f, 0xe4804a, 0xe28246, 0xe18341, 0xdf853c, 0xdd8637, 0xdb8832, 0xd98a2e,
            0xd78b29, 0xd58d25, 0xd28e20, 0xd0901d, 0xcd9219, 0xcb9316, 0xc89514, 0xc69612,
        ],
    ),
];
pub fn look_name(index: usize) -> &'static str {
    COLOURS
        .get(index)
        .map(|c| c.0)
        .unwrap_or_else(|| GRADIENTS[index - COLOURS.len()].0)
}

#[cfg(test)]
mod ordering_tests {
    use super::*;

    #[test]
    fn spaces_move_within_profile_and_new_spaces_append() {
        let mut db = rusqlite::Connection::open_in_memory().unwrap();
        db.execute_batch("CREATE TABLE spaces(id INTEGER PRIMARY KEY, profile INTEGER); INSERT INTO spaces VALUES(1,1),(2,2),(3,1),(4,1);").unwrap();
        db.execute_batch(crate::spaces_exchange::SCHEMA).unwrap();
        fn order(db: &rusqlite::Connection, profile: i64) -> Vec<i64> {
            db.prepare("SELECT id FROM ordered_spaces WHERE profile=? ORDER BY position,id")
                .unwrap()
                .query_map([profile], |row| row.get(0))
                .unwrap()
                .collect::<rusqlite::Result<_>>()
                .unwrap()
        }
        assert_eq!(order(&db, 1), [1, 3, 4]);
        move_space(&mut db, 1, 3, false).unwrap();
        move_space(&mut db, 1, 3, false).unwrap();
        assert_eq!(order(&db, 1), [3, 1, 4]);
        db.execute("INSERT INTO spaces VALUES(5,1)", []).unwrap();
        move_space(&mut db, 1, 1, true).unwrap();
        move_space(&mut db, 2, 4, false).unwrap();
        assert_eq!(order(&db, 1), [3, 4, 1, 5]);
        assert_eq!(order(&db, 2), [2]);
        db.execute("DELETE FROM spaces WHERE id=3", []).unwrap();
        db.execute("INSERT INTO spaces VALUES(3,1)", []).unwrap();
        assert_eq!(order(&db, 1), [4, 1, 5, 3]);
    }
}
