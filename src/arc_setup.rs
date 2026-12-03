use crate::workspace_settings::Item;
use crate::*;
use rusqlite::params;
use serde_json::{json, Value};

const PRESET: &[(Item, &str)] = &[
    (Item::Spaces, "Spaces"),
    (Item::PinRows, "pinned rows"),
    (Item::PinHome, "pins keep their site"),
    (Item::Floating, "the floating new tab"),
    (Item::Lifetime, "tabs close after 12 hours"),
    (Item::SwipeClose, "swipe back closes a link's tab"),
];

// Stored as Never (0), Tabs or apps (1), or Switching tabs (2).
fn video_mode(enabled: bool, away: bool) -> i64 {
    if !enabled {
        0
    } else if away {
        1
    } else {
        2
    }
}

impl App {
    fn looks_like_arc(&self) -> bool {
        self.tab_layout_index() == 1
            && !self.preferences.collapsed
            && PRESET.iter().all(|(item, _)| self.workspace.on(*item))
            && self.browser_options.get().auto_float
            && self.preferences.input.peek.get()
    }

    pub(crate) fn can_undo_arc(&self) -> bool {
        self.looks_like_arc()
            && self
                .library
                .query_row(
                    "SELECT EXISTS(SELECT 1 FROM arc_preset WHERE window=?)",
                    [self.window_slot],
                    |r| r.get(0),
                )
                .unwrap_or(false)
    }

    pub(crate) fn arc_button(&self) -> &'static str {
        if self.can_undo_arc() {
            "Undo"
        } else if self.looks_like_arc() {
            "Set up"
        } else {
            "Apply"
        }
    }

    pub(crate) unsafe fn arc_preset(&mut self) -> Result<()> {
        let undo = self.can_undo_arc();
        if !undo && self.looks_like_arc() {
            self.status = "Already set up like Arc".into();
            return Ok(());
        }
        let before_layout = self.tab_layout_index();
        let before_peek = self.preferences.input.peek.get();
        let auto = self.browser_options.get();
        let mut snapshot: Value = if undo {
            let state: String = self
                .library
                .query_row(
                    "SELECT state FROM arc_preset WHERE window=?",
                    [self.window_slot],
                    |r| r.get(0),
                )
                .map_err(spaces::database_error)?;
            serde_json::from_str(&state).map_err(|e| Error::new(E_FAIL, e.to_string()))?
        } else {
            json!({"values":{}, "layout": before_layout,
                "side_mode": self.visual.number(visual_settings::Item::TabLayout),
                "collapsed": self.preferences.collapsed, "float": auto.auto_float,
                "float_away": auto.auto_float_away, "peek": before_peek})
        };
        let mut changes = Vec::new();
        let layout_change = before_layout != 1 || self.preferences.collapsed;
        if layout_change {
            changes.push("tabs on the left");
        }
        let tx = self
            .library
            .transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)
            .map_err(spaces::database_error)?;
        if undo {
            // Old versions also recorded additional workspace settings in their snapshots.
            if let Some(values) = snapshot["values"].as_object() {
                for (key, value) in values {
                    if let Some(before) = value.as_i64() {
                        tx.execute(
                            "UPDATE workspace_settings SET value=? WHERE key=?",
                            params![before, key],
                        )
                        .map_err(spaces::database_error)?;
                    }
                }
            }
        } else {
            for &(item, label) in PRESET {
                if !self.workspace.on(item) {
                    snapshot["values"][item.key()] = self.workspace.number(item).into();
                    tx.execute(
                        "INSERT OR REPLACE INTO workspace_settings VALUES(?,1)",
                        [item.key()],
                    )
                    .map_err(spaces::database_error)?;
                    changes.push(label);
                } else if item == Item::Lifetime {
                    // Undo restores the original duration, including a preselected longer lifetime.
                    snapshot["values"][item.key()] = self.workspace.number(item).into();
                }
            }
        }
        let current_mode = video_mode(auto.auto_float, auto.auto_float_away);
        let float_mode = if undo {
            video_mode(
                snapshot["float"].as_bool().unwrap_or(false),
                snapshot["float_away"].as_bool().unwrap_or(true),
            )
        } else if current_mode == 0 {
            changes.push("the video floats on switching tabs");
            2
        } else {
            current_mode
        };
        if current_mode != float_mode {
            tx.execute(
                "INSERT OR REPLACE INTO browser_options(name,value) VALUES('auto_float',?)",
                [float_mode],
            )
            .map_err(spaces::database_error)?;
        }
        if undo {
            tx.execute("DELETE FROM arc_preset WHERE window=?", [self.window_slot])
        } else {
            tx.execute(
                "INSERT OR REPLACE INTO arc_preset(window,state) VALUES(?,?)",
                params![self.window_slot, snapshot.to_string()],
            )
        }
        .map_err(spaces::database_error)?;
        tx.commit().map_err(spaces::database_error)?;
        self.workspace
            .reload(&self.library)
            .map_err(spaces::database_error)?;
        self.sync_browser_options()?;
        let peek = !undo || snapshot["peek"].as_bool().unwrap_or(false);
        if before_peek != peek {
            input_settings::Item::PeekLink.activate(self, 0., 0.)?;
            changes.push("Shift-click peeks at a link");
        }
        if undo {
            let layout = snapshot["layout"].as_u64().unwrap_or(1).min(3) as usize;
            if layout != before_layout {
                self.select_tab_layout(layout)?;
            }
            if let Some(mode) = snapshot["side_mode"]
                .as_i64()
                .filter(|mode| *mode != self.visual.number(visual_settings::Item::TabLayout))
            {
                self.store_visual(&[(visual_settings::Item::TabLayout, mode)])?;
            }
            self.preferences.collapsed = snapshot["collapsed"].as_bool().unwrap_or(false);
        } else if layout_change {
            self.select_tab_layout(1)?;
        }
        self.apply_spaces_mode()?;
        self.refresh_pin_links()?;
        self.save_session().map_err(spaces::database_error)?;
        self.status = if undo {
            "Previous settings restored.".into()
        } else {
            format!("Turned on: {}", changes.join(", "))
        };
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
