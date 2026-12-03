use crate::*;
use components::Value;
use rusqlite::Connection;

#[derive(Clone, Copy, Eq, PartialEq)]
#[repr(usize)]
pub enum Item {
    Shapes,
    FieldCentered,
    RecentPlaces,
    ConfirmQuit,
    NewTabPosition,
    KeepWindow,
    CloseGoesBack,
    SkipPinned,
    SpaceNumbers,
    PinOpensTab,
    Routes,
    AskSpace,
    Floating,
    Lazy,
    BehindFirst,
    NewAfterLast,
    ShowAddress,
    KeepName,
    RenameTab,
    FreshStart,
    FindOpen,
    Sleep,
    Pace,
    SleepPressure,
    SleepBattery,
    DimSleep,
    Lifetime,
    PinHome,
    PinNewLinks,
    FolderPeek,
    PinRows,
    FrontBeside,
    NumberBack,
    SpaceButtons,
    TabNumbers,
    CycleKeys,
    UndoClose,
    SwipeClose,
    OneWindow,
    Spaces,
    InternalTabs,
    ArcSetup,
    ImportHtml,
    ExportHtml,
    EditRoutes,
    SleepExceptions,
    ExportSpaces,
    ImportSpaces,
}

const ITEMS: &[Item] = &[
    Item::Shapes,
    Item::FieldCentered,
    Item::RecentPlaces,
    Item::ConfirmQuit,
    Item::NewTabPosition,
    Item::KeepWindow,
    Item::CloseGoesBack,
    Item::SkipPinned,
    Item::SpaceNumbers,
    Item::PinOpensTab,
    Item::Routes,
    Item::AskSpace,
    Item::Floating,
    Item::Lazy,
    Item::BehindFirst,
    Item::NewAfterLast,
    Item::ShowAddress,
    Item::KeepName,
    Item::RenameTab,
    Item::FreshStart,
    Item::FindOpen,
    Item::Sleep,
    Item::Pace,
    Item::SleepPressure,
    Item::SleepBattery,
    Item::DimSleep,
    Item::Lifetime,
    Item::PinHome,
    Item::PinNewLinks,
    Item::FolderPeek,
    Item::PinRows,
    Item::FrontBeside,
    Item::NumberBack,
    Item::SpaceButtons,
    Item::TabNumbers,
    Item::CycleKeys,
    Item::UndoClose,
    Item::SwipeClose,
    Item::OneWindow,
    Item::Spaces,
    Item::InternalTabs,
];
pub(crate) const INTERNAL_TAB_CHOICES: [&str; 3] = [
    "Ask each time",
    "Switch to the open tab",
    "Open another tab",
];
// Keep the first three slots compatible with existing profiles.
pub(crate) const SLEEP_DELAYS: [(u64, &str); 6] = [
    (30, "30 minutes"),
    (10, "10 minutes"),
    (120, "2 hours"),
    (1, "1 minute"),
    (5, "5 minutes"),
    (60, "1 hour"),
];
const PLACES: [&str; 3] = ["Beside this tab", "At the beginning", "At the end"];
pub const SCHEMA: &str =
    "CREATE TABLE IF NOT EXISTS arc_preset(window INTEGER PRIMARY KEY,state TEXT NOT NULL); CREATE TABLE IF NOT EXISTS workspace_settings(key TEXT PRIMARY KEY, value INTEGER NOT NULL); CREATE TABLE IF NOT EXISTS awake_sites(profile INTEGER NOT NULL,host TEXT NOT NULL,PRIMARY KEY(profile,host)); CREATE TABLE IF NOT EXISTS space_routes(host TEXT PRIMARY KEY,space INTEGER NOT NULL)";
pub struct State {
    pub undo: Option<undo_tab::Undo>,
    pub cycle: tab_cycle::Cycle,
    pub folder_card: Option<crate::folder_peek::Panel>,
    pub shelves: pin_rows::Shelves,
    values: [u8; ITEMS.len()],
    recent: Vec<u64>,
    pub(crate) link_run: link_placement::Run,
    pub floating: bool,
    used: Vec<u64>,
}

impl Default for State {
    fn default() -> Self {
        Self {
            undo: None,
            cycle: Default::default(),
            folder_card: None,
            shelves: Default::default(),
            values: [0; ITEMS.len()],
            recent: Vec::new(),
            link_run: Default::default(),
            floating: false,
            used: Vec::new(),
        }
    }
}
impl Item {
    fn default_value(self) -> u8 {
        u8::from(matches!(
            self,
            Self::Sleep
                | Self::SleepPressure
                | Self::SleepBattery
                | Self::SwipeClose
                | Self::FrontBeside
                | Self::OneWindow
                | Self::CycleKeys
                | Self::UndoClose
        ))
    }
    pub(crate) fn key(self) -> &'static str {
        match self {
            Self::Shapes => "hiding.shapes",
            Self::FieldCentered => "field.window",
            Self::RecentPlaces => "newtab.recent",
            Self::ShowAddress => "tabs.address",
            Self::KeepName => "tabs.clickKeepsName",
            Self::RenameTab => "tabs.clickRenames",
            Self::FreshStart => "start.fresh",
            Self::FindOpen => "newtab.arc",
            Self::PinHome => "pins.keep",
            Self::PinNewLinks => "pins.linksNewTab",
            Self::FolderPeek => "pins.folderPeek",
            Self::PinRows => "pins.list",
            Self::FrontBeside => "tabs.frontBeside",
            Self::NumberBack => "pins.numberBack",
            Self::SpaceButtons => "spaces.buttons",
            Self::ArcSetup => "arc.setup",
            Self::OneWindow => "profiles.oneWindow",
            Self::Spaces => "spaces",
            Self::UndoClose => "tabs.undoReopens",
            Self::SwipeClose => "tabs.swipeBackCloses",
            Self::CycleKeys => "switcher.keys",
            Self::TabNumbers => "tabs.shortcuts",
            Self::Sleep => "tabs.sleep",
            Self::Pace => "tabs.sleep.pace",
            Self::SleepPressure => "tabs.sleep.memory",
            Self::SleepBattery => "tabs.sleep.battery",
            Self::SleepExceptions => "tabs.sleep.exceptions",
            Self::DimSleep => "tabs.sleep.dim",
            Self::Lifetime => "tabs.close.after",
            Self::Routes => "spaces.links",
            Self::AskSpace => "links.ask",
            Self::Floating => "newtab.floating",
            Self::Lazy => "tabs.lazy",
            Self::BehindFirst => "tabs.switcherBehindFirst",
            Self::NewAfterLast => "tabs.newAfterLast",
            Self::EditRoutes => "spaces.links",
            Self::ImportHtml => "general.import",
            Self::ExportHtml => "general.exportSpaces",
            Self::ImportSpaces => "general.import",
            Self::ExportSpaces => "general.exportSpaces",
            Self::ConfirmQuit => "quit.confirm",
            Self::InternalTabs => "tabs.internalPage",
            Self::NewTabPosition => "tabs.newPlace",
            Self::KeepWindow => "tabs.keepWindow",
            Self::CloseGoesBack => "tabs.closeGoesBack",
            Self::SkipPinned => "tabs.switcherLeavesOutPins",
            Self::SpaceNumbers => "spaces.commandNumbers",
            Self::PinOpensTab => "pins.commandNewTab",
        }
    }
    fn count(self) -> u8 {
        match self {
            Self::NewTabPosition | Self::InternalTabs => 3,
            Self::Pace => SLEEP_DELAYS.len() as u8,
            Self::Lifetime => 5,
            _ => 2,
        }
    }
    pub fn label(self) -> &'static str {
        match self {
            Self::Shapes => "Move and resize with Hide Elements",
            Self::FieldCentered => "Center the address field on the window",
            Self::RecentPlaces => "Recent places in the new tab",
            Self::ShowAddress => "Show the address on the active tab",
            Self::KeepName => "Keep the active tab name on click",
            Self::RenameTab => "Double-click the active tab to rename it",
            Self::FreshStart => "Start with a fresh window",
            Self::FindOpen => "Find open tabs from a new tab",
            Self::PinHome => "Pins keep their site",
            Self::PinNewLinks => "Open links from pins in a new tab",
            Self::FolderPeek => "Peek into folded pin folders",
            Self::PinRows => "Pinned rows and folders",
            Self::FrontBeside => "Open foreground links beside their page",
            Self::NumberBack => "Press a pin’s number again to go back",
            Self::SpaceButtons => "One button per space",
            Self::ArcSetup => "Set up like Arc",
            Self::OneWindow => "Profiles in one window",
            Self::Spaces => "Spaces",
            Self::UndoClose => "Ctrl+Z reopens the last closed tab",
            Self::SwipeClose => "Swipe back closes a tab opened by a link",
            Self::CycleKeys => "Keys in the tab switcher",
            Self::TabNumbers => "Show tab numbers while Ctrl is held",
            Self::Sleep => "Sleep tabs you are not using",
            Self::Pace => "Sleep inactive tabs after",
            Self::SleepPressure => "Sleep sooner when memory is low",
            Self::SleepBattery => "Sleep sooner with energy saver",
            Self::SleepExceptions => "Sites to keep awake",
            Self::DimSleep => "Dim sleeping tabs",
            Self::Lifetime => "Close tabs left alone",
            Self::Routes => "Send links to a space",
            Self::AskSpace => "Ask which space for external links",
            Self::Floating => "Show the current page behind the new tab field",
            Self::Lazy => "Load background tabs when selected",
            Self::BehindFirst => "Ctrl+Tab goes to a link opened behind",
            Self::NewAfterLast => "Leave a new tab when the last tab closes",
            Self::EditRoutes => "Site routing rules",
            Self::ImportHtml => "Import bookmarks from HTML",
            Self::ExportHtml => "Export spaces as bookmarks (HTML)",
            Self::ImportSpaces => "Import Search spaces or Arc sidebar",
            Self::ExportSpaces => "Export spaces",
            Self::ConfirmQuit => "Confirm before quitting",
            Self::InternalTabs => internal_tab_prompt::SETTING_LABEL,
            Self::NewTabPosition => "New tab position",
            Self::KeepWindow => "Keep the window when its last tab closes",
            Self::CloseGoesBack => "Closing a tab goes back to the one before",
            Self::SkipPinned => "Ctrl+Tab leaves out pinned tabs",
            Self::SpaceNumbers => "Ctrl+1–9 switch spaces",
            Self::PinOpensTab => "Ctrl-click on a pin opens a new tab",
        }
    }
    pub fn value(self, app: &App) -> Value {
        if self == Self::InternalTabs {
            return Value::Text(INTERNAL_TAB_CHOICES[app.workspace.number(self)].into());
        }
        if self == Self::ArcSetup {
            return Value::Text(app.arc_button().into());
        }
        if self == Self::Pace {
            return Value::Text(SLEEP_DELAYS[app.workspace.number(self)].1.into());
        }
        if self == Self::Lifetime {
            return Value::Text(
                ["Never", "12 hours", "One day", "One week", "One month"]
                    [app.workspace.number(self)]
                .into(),
            );
        }
        if matches!(self, Self::EditRoutes | Self::SleepExceptions) {
            return Value::Text("Manage…".into());
        }
        if matches!(
            self,
            Self::ImportSpaces | Self::ExportSpaces | Self::ImportHtml | Self::ExportHtml
        ) {
            Value::Text("Choose file…".into())
        } else if self == Self::NewTabPosition {
            Value::Text(PLACES[usize::from(app.workspace.values[self as usize])].into())
        } else {
            Value::Toggle(app.workspace.on(self))
        }
    }
    pub fn enabled(self, app: &App) -> bool {
        if matches!(self, Self::SleepPressure | Self::SleepBattery | Self::Pace) {
            return app.workspace.on(Self::Sleep);
        }
        if self == Self::SleepExceptions {
            return app.private_folder.is_none();
        }
        if self == Self::ArcSetup {
            return app.arc_button() != "Set up";
        }
        if matches!(
            self,
            Self::SpaceButtons
                | Self::SpaceNumbers
                | Self::AskSpace
                | Self::Routes
                | Self::EditRoutes
        ) && !app.workspace.on(Self::Spaces)
        {
            return false;
        }
        if self == Self::FindOpen {
            return app.workspace.on(Self::Floating);
        }
        if self == Self::FrontBeside {
            return app.workspace.number(Self::NewTabPosition) == 0;
        }
        if self == Self::FolderPeek {
            return app.workspace.on(Self::PinRows);
        }
        if matches!(self, Self::EditRoutes | Self::AskSpace | Self::Routes)
            && app.private_folder.is_some()
        {
            return false;
        }
        !matches!(
            self,
            Self::ImportSpaces | Self::ExportSpaces | Self::ImportHtml | Self::ExportHtml
        ) || app.private_folder.is_none()
    }
    pub unsafe fn activate(self, app: &mut App) -> Result<()> {
        if self == Self::ArcSetup {
            return app.arc_preset();
        }
        if self == Self::SleepExceptions {
            return app.manage_sleep_exceptions();
        }
        if self == Self::EditRoutes {
            return app.manage_routes();
        }
        if matches!(
            self,
            Self::ImportSpaces | Self::ExportSpaces | Self::ImportHtml | Self::ExportHtml
        ) {
            if self.enabled(app) {
                app.exchange_spaces(
                    matches!(self, Self::ExportSpaces | Self::ExportHtml),
                    matches!(self, Self::ExportHtml | Self::ImportHtml),
                )?;
            }
            return Ok(());
        }
        app.workspace
            .advance(self, &app.library)
            .map_err(spaces::database_error)?;
        if self == Self::Spaces {
            app.apply_spaces_mode()?;
            app.layout();
        }
        if self == Self::Shapes {
            for tab in app.pages() {
                app.arm_shape_undo(tab)?;
            }
        }
        if matches!(self, Self::PinHome | Self::PinNewLinks | Self::SwipeClose) {
            app.refresh_pin_links()?;
        }
        app.invalidate();
        Ok(())
    }
}

impl State {
    pub(crate) fn number(&self, item: Item) -> usize {
        self.values[item as usize] as usize
    }
    pub fn on(&self, item: Item) -> bool {
        let depends_on_spaces = matches!(
            item,
            Item::SpaceButtons | Item::SpaceNumbers | Item::AskSpace | Item::Routes
        );
        (!depends_on_spaces || self.values[Item::Spaces as usize] != 0)
            && self.values[item as usize] != 0
    }
    pub fn reload(&mut self, db: &Connection) -> rusqlite::Result<()> {
        let mut values = std::array::from_fn(|i| ITEMS[i].default_value());
        let mut statement = db.prepare_cached("SELECT key,value FROM workspace_settings")?;
        let mut rows = statement.query([])?;
        while let Some(row) = rows.next()? {
            let key: String = row.get(0)?;
            if let Some(&item) = ITEMS.iter().find(|item| item.key() == key) {
                let raw: i64 = row.get(1)?;
                if (0..i64::from(item.count())).contains(&raw) {
                    values[item as usize] = raw as u8;
                }
            }
        }
        self.shelves.load(db)?;
        self.values = values;
        Ok(())
    }
    fn advance(&mut self, item: Item, db: &Connection) -> rusqlite::Result<()> {
        self.values[item as usize] = db.query_row(
            "INSERT INTO workspace_settings(key,value) VALUES(?1,?3)
             ON CONFLICT(key) DO UPDATE SET value=(workspace_settings.value+1)%?2 RETURNING value",
            rusqlite::params![
                item.key(),
                item.count(),
                (item.default_value() + 1) % item.count()
            ],
            |r| r.get(0),
        )?;
        Ok(())
    }
    pub(crate) fn set_internal_tabs(
        &mut self,
        db: &Connection,
        choice: usize,
    ) -> rusqlite::Result<()> {
        self.set_choice(db, Item::InternalTabs, choice)
    }
    pub(crate) fn set_choice(
        &mut self,
        db: &Connection,
        item: Item,
        choice: usize,
    ) -> rusqlite::Result<()> {
        debug_assert!(choice < item.count() as usize);
        db.execute("INSERT INTO workspace_settings(key,value) VALUES(?1,?2) ON CONFLICT(key) DO UPDATE SET value=excluded.value",
            rusqlite::params![item.key(),choice])?;
        self.values[item as usize] = choice as u8;
        Ok(())
    }
    pub fn insertion(&self, active: usize, len: usize) -> usize {
        match self.values[Item::NewTabPosition as usize] {
            1 => 0,
            2 => len,
            _ => active.saturating_add(1).min(len),
        }
    }
    pub fn selected(&mut self, id: u64) {
        if self.recent.last() == Some(&id) {
            return;
        }
        if let Some(previous) = self.recent.last().copied() {
            self.remember_used(previous);
        }
        self.link_run
            .selected(self.recent.last().copied(), id, self.front_beside());
        self.recent.retain(|previous| *previous != id);
        if self.recent.len() >= 128 {
            self.recent.remove(0);
        }
        self.recent.push(id);
    }
    pub fn recency(&self, id: u64) -> Option<usize> {
        self.recent.iter().rposition(|recent| *recent == id)
    }
    pub fn previous(&self, tabs: &[Tab]) -> Option<usize> {
        self.recent
            .iter()
            .rev()
            .find_map(|id| tabs.iter().position(|t| t.id == *id))
    }
    pub(crate) fn remember_used(&mut self, id: u64) {
        self.used.retain(|other| *other != id);
        self.used.push(id);
    }
    pub(crate) fn forget_tab(&mut self, id: u64) {
        self.used.retain(|other| *other != id);
        self.recent.retain(|other| *other != id);
    }
    pub(crate) fn cycle_order(
        &self,
        tabs: &[Tab],
        current: u64,
        split: Option<[u64; 2]>,
    ) -> Vec<u64> {
        let eligible = |tab: &Tab| {
            tab.id == current
                || (split.is_none_or(|pair| pair[1] != tab.id)
                    && !(self.on(Item::SkipPinned) && tab.pinned)
                    && !(tab.preview_asleep() && (tab.pinned || tab.group.is_some())))
        };
        let row: Vec<_> = tabs.iter().filter(|t| eligible(t)).map(|t| t.id).collect();
        let card = |id| split.filter(|p| p[1] == id).map_or(id, |p| p[0]);
        let previous = self
            .recent
            .iter()
            .rev()
            .copied()
            .map(card)
            .find(|id| *id != current && row.contains(id));
        let mut ordered = Vec::with_capacity(row.len().min(10));
        for id in std::iter::once(current)
            .chain(previous.filter(|_| !self.on(Item::BehindFirst)))
            .chain(self.used.iter().rev().copied().map(card))
            .chain(row.iter().copied())
        {
            if row.contains(&id) && !ordered.contains(&id) {
                ordered.push(id);
            }
            if ordered.len() == 10 {
                break;
            }
        }
        ordered
    }
}

impl App {
    pub(crate) unsafe fn numbered_destination(
        &mut self,
        index: usize,
        space_modifier: bool,
    ) -> Result<()> {
        if space_modifier && !self.workspace.on(Item::Spaces) {
            return Ok(());
        }
        if self.workspace.on(Item::Spaces)
            && space_modifier != self.workspace.on(Item::SpaceNumbers)
        {
            self.numbered_space(index)
        } else {
            if self.workspace.on(Item::NumberBack)
                && index == self.active
                && self.current().is_some_and(|t| t.pinned)
            {
                if let Some(other) = self.workspace.recent.iter().rev().find_map(|id| {
                    self.tabs
                        .iter()
                        .position(|t| t.id == *id && t.id != self.tabs[index].id)
                }) {
                    return self.action(Action::Select(other));
                }
            }
            self.action(Action::Select(index))
        }
    }

    pub(crate) unsafe fn open_pin_copy(&mut self, index: usize) -> Result<()> {
        let Some(pin) = self.tabs.get(index).and_then(|t| t.pin_id) else {
            return Ok(());
        };
        let home: String = self
            .library
            .query_row("SELECT home FROM pins WHERE id=?", [pin], |r| r.get(0))
            .map_err(spaces::database_error)?;
        if self.tabs[index].url == home {
            return self.add_tab(home);
        }
        if self.tabs.len() >= 32 {
            self.status = "This space already has 32 tabs.".into();
            self.invalidate();
            return Ok(());
        }
        // Keep the live page, its history and its scroll position in the loose tab.
        self.append_tab(home)?;
        let mut replacement = self.tabs.pop().unwrap();
        replacement.pin_id = Some(pin);
        replacement.pinned = true;
        let mut wandered = std::mem::replace(&mut self.tabs[index], replacement);
        wandered.pinned = false;
        wandered.pin_id = None;
        let destination = self.workspace.insertion(index, self.tabs.len());
        self.tabs.insert(destination, wandered);
        self.action(Action::Select(destination))
    }
}

impl App {
    pub(crate) fn row_label<'a>(&self, t: &'a Tab) -> std::borrow::Cow<'a, str> {
        if !t.named
            && self.workspace.on(Item::ShowAddress)
            && self.current().is_some_and(|a| a.id == t.id)
            && self.hover != 1000 + self.active as i32
            && self.hover != 2000 + self.active as i32
        {
            if let Some(host) = shield::host(&t.url) {
                return host.into();
            }
        }
        t.title.as_str().into()
    }
}

pub(crate) fn fresh_deck(deck: &mut serde_json::Value) {
    let Some(tabs) = deck["tabs"].as_array() else {
        return;
    };
    let mut kept = Vec::new();
    let mut remap = Vec::new();
    for t in tabs {
        if t["pinned"] == true || t["named"] == true || t["group"].is_string() {
            remap.push(Some(kept.len()));
            kept.push(t.clone());
        } else {
            remap.push(None);
        }
    }
    let index = |n: &serde_json::Value| {
        n.as_u64()
            .and_then(|i| remap.get(i as usize).copied().flatten())
    };
    let split = deck["split"]
        .as_array()
        .filter(|s| s.len() == 2)
        .and_then(|s| Some([index(&s[0])?, index(&s[1])?]));
    // Preserve every kept tab even when a full row has no room for Home.
    let active = if !kept.is_empty() && kept.iter().all(|tab| tab["pinned"] == true) {
        index(&deck["active"]).unwrap_or(0)
    } else if kept.len() < 32 {
        kept.push(serde_json::json!({"url": navigation::HOME}));
        kept.len() - 1
    } else {
        0
    };
    if let Some(folded) = deck["folded"].as_array_mut() {
        folded.retain(|group| {
            kept.iter()
                .any(|t| t["group"].as_str().is_some() && &t["group"] == group)
        });
    }
    deck["active"] = active.into();
    deck["split"] = serde_json::json!(split);
    deck["side_panel"] = serde_json::Value::Null;
    deck["tabs"] = serde_json::json!(kept);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn spaces_switch_retains_subordinate_preferences() {
        let db = library::open(true).unwrap();
        let mut state = State::default();
        state.reload(&db).unwrap();
        assert!(!state.on(Item::Spaces));
        for item in [
            Item::Spaces,
            Item::Routes,
            Item::AskSpace,
            Item::SpaceNumbers,
            Item::SpaceButtons,
        ] {
            state.advance(item, &db).unwrap();
            assert!(state.on(item));
        }
        state.advance(Item::Spaces, &db).unwrap();
        let mut other = State::default();
        other.reload(&db).unwrap();
        for item in [
            Item::Routes,
            Item::AskSpace,
            Item::SpaceNumbers,
            Item::SpaceButtons,
        ] {
            assert!(!other.on(item));
            assert_eq!(other.number(item), 1);
        }
        other.advance(Item::Spaces, &db).unwrap();
        assert!(other.on(Item::SpaceButtons) && other.on(Item::Routes));
    }
    #[test]
    fn frozen_order_limits_to_ten_and_prioritizes_all_unvisited_background_links() {
        let db = library::open(true).unwrap();
        let mut state = State::default();
        let mut tabs: Vec<_> = (0..16)
            .map(|id| Tab::new(id, format!("https://example.com/{id}"), 1))
            .collect();
        state.selected(0);
        state.selected(1);
        state.selected(2);
        for id in 3..16 {
            state.remember_used(id);
        }
        assert_eq!(
            state.cycle_order(&tabs, 2, None),
            [2, 1, 15, 14, 13, 12, 11, 10, 9, 8]
        );
        state.advance(Item::BehindFirst, &db).unwrap();
        assert_eq!(
            state.cycle_order(&tabs, 2, None),
            [2, 15, 14, 13, 12, 11, 10, 9, 8, 7]
        );
        state.selected(3);
        tabs[15].pinned = true;
        tabs[14].group = Some("Stored".into());
        assert_eq!(
            state.cycle_order(&tabs, 3, Some([3, 13])),
            [3, 2, 12, 11, 10, 9, 8, 7, 6, 5]
        );
        tabs[15].requested.set(true);
        assert!(state.cycle_order(&tabs, 3, None).contains(&15));
        state.advance(Item::SkipPinned, &db).unwrap();
        assert!(!state.cycle_order(&tabs, 3, None).contains(&15));
        assert_eq!(state.cycle_order(&tabs, 15, None)[0], 15);
        assert_eq!(state.previous(&tabs), Some(3));
    }
    #[test]
    fn tab_switching_new_positions_and_recency_follow_persistent_preferences() {
        let db = library::open(true).unwrap();
        let mut first = State::default();
        let mut second = State::default();
        let mut tabs: Vec<_> = (0..4)
            .map(|id| Tab::new(id, format!("https://example.com/{id}"), 1))
            .collect();
        tabs[2].pinned = true;
        tabs[2].requested.set(true);
        assert_eq!(first.insertion(1, 4), 2);
        assert_eq!(first.cycle_order(&tabs, 1, None), [1, 0, 2, 3]);
        first.advance(Item::SkipPinned, &db).unwrap();
        first.advance(Item::NewTabPosition, &db).unwrap();
        second.reload(&db).unwrap();
        assert_eq!(second.cycle_order(&tabs, 1, None), [1, 0, 3]);
        second.selected(1);
        assert_eq!(second.cycle_order(&tabs, 3, None), [3, 1, 0]);
        assert_eq!(second.insertion(1, 4), 0);
        second.advance(Item::NewTabPosition, &db).unwrap();
        first.reload(&db).unwrap();
        assert_eq!(first.insertion(1, 4), 4);
        for id in [1, 0, 3, 1] {
            first.selected(id);
        }
        assert_eq!(first.previous(&tabs), Some(1));
        tabs.remove(1);
        assert_eq!(tabs[first.previous(&tabs).unwrap()].id, 3);
        for item in [
            Item::Spaces,
            Item::ConfirmQuit,
            Item::KeepWindow,
            Item::CloseGoesBack,
            Item::SpaceNumbers,
            Item::PinOpensTab,
        ] {
            assert!(!first.on(item));
            first.advance(item, &db).unwrap();
            second.reload(&db).unwrap();
            assert!(second.on(item));
        }
    }
}
