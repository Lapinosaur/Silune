use crate::workspace_settings::Item;
use crate::*;
use rusqlite::{params, OptionalExtension};
use serde_json::{json, Value};

const PRESET: &[Item] = &[
    Item::Spaces,
    Item::PinRows,
    Item::Floating,
    Item::FindOpen,
    Item::SpaceNumbers,
    Item::SkipPinned,
    Item::PinOpensTab,
    Item::PinHome,
    Item::Lifetime,
    Item::FolderPeek,
    Item::SpaceButtons,
    Item::FrontBeside,
    Item::NumberBack,
    Item::SwipeClose,
];
impl App {
    pub(crate) fn can_undo_arc(&self) -> bool {
        self.library
            .query_row(
                "SELECT EXISTS(SELECT 1 FROM arc_preset WHERE window=?)",
                [self.window_slot],
                |r| r.get(0),
            )
            .unwrap_or(false)
    }
    pub(crate) unsafe fn arc_preset(&mut self) -> Result<()> {
        let undo: Option<String> = self
            .library
            .query_row(
                "SELECT state FROM arc_preset WHERE window=?",
                [self.window_slot],
                |r| r.get(0),
            )
            .optional()
            .map_err(spaces::database_error)?;
        let reverting = undo.is_some();
        let mut snapshot: Value = if let Some(s) = undo {
            serde_json::from_str(&s).map_err(|e| Error::new(E_FAIL, e.to_string()))?
        } else {
            json!({"values":{},"layout":self.tab_layout_index(),"float":self.browser_options.get().auto_float,"float_away":self.browser_options.get().auto_float_away,"peek":self.preferences.input.peek.get()})
        };
        let tx = self
            .library
            .transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)
            .map_err(spaces::database_error)?;
        for &item in PRESET {
            let key = item.key();
            let previous = self.workspace.number(item);
            if !reverting && previous == 0 {
                snapshot["values"][key] = previous.into();
                tx.execute(
                    "INSERT OR REPLACE INTO workspace_settings VALUES(?,1)",
                    [key],
                )
                .map_err(spaces::database_error)?;
            } else if reverting && previous == 1 {
                if let Some(before) = snapshot["values"][key].as_u64() {
                    tx.execute(
                        "UPDATE workspace_settings SET value=? WHERE key=? AND value=1",
                        params![before as i64, key],
                    )
                    .map_err(spaces::database_error)?;
                }
            }
        }
        let automatic = if reverting {
            if !snapshot["float"].as_bool().unwrap_or(false) {
                0
            } else if snapshot["float_away"].as_bool().unwrap_or(true) {
                1
            } else {
                2
            }
        } else {
            1
        };
        if !reverting || self.browser_options.get().auto_float {
            tx.execute(
                "INSERT OR REPLACE INTO browser_options(name,value) VALUES('auto_float',?)",
                [automatic],
            )
            .map_err(spaces::database_error)?;
        }
        if reverting {
            tx.execute("DELETE FROM arc_preset WHERE window=?", [self.window_slot])
        } else {
            tx.execute(
                "INSERT INTO arc_preset(window,state) VALUES(?,?)",
                params![self.window_slot, snapshot.to_string()],
            )
        }
        .map_err(spaces::database_error)?;
        tx.commit().map_err(spaces::database_error)?;
        self.workspace
            .reload(&self.library)
            .map_err(spaces::database_error)?;
        self.sync_browser_options()?;
        let peek = if reverting {
            snapshot["peek"].as_bool().unwrap_or(false)
        } else {
            true
        };
        if self.preferences.input.peek.get() != peek
            && (!reverting || self.preferences.input.peek.get())
        {
            input_settings::Item::PeekLink.activate(self, 0., 0.)?;
        }
        if !reverting || self.tab_layout_index() == 1 {
            self.select_tab_layout(if reverting {
                snapshot["layout"].as_u64().unwrap_or(1).min(3) as usize
            } else {
                1
            })?;
        }
        self.apply_spaces_mode()?;
        self.refresh_pin_links()?;
        self.save_session().map_err(spaces::database_error)?;
        self.layout();
        self.invalidate();
        Ok(())
    }
    pub(crate) unsafe fn open_profile_space(&mut self, id: i64) -> Result<()> {
        if self.workspace.on(Item::OneWindow) || self.private_folder.is_some() {
            return self.switch_space(id);
        }
        let target: i64 = self
            .library
            .query_row("SELECT profile FROM spaces WHERE id=?", [id], |r| r.get(0))
            .map_err(spaces::database_error)?;
        if target == self.spaces.profile {
            return self.switch_space(id);
        }
        let exe = std::env::current_exe().map_err(|e| Error::new(E_FAIL, e.to_string()))?;
        std::process::Command::new(exe)
            .args(["--profile-space", &id.to_string()])
            .spawn()
            .map_err(|e| Error::new(E_FAIL, e.to_string()))?;
        Ok(())
    }
}
