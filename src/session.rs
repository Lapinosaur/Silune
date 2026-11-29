use crate::{library, navigation, App};
use rusqlite::OptionalExtension;
use serde_json::{json, Value};
use windows::core::{Error, Result};
use windows::Win32::Foundation::E_FAIL;

fn valid(url: &str) -> bool {
    navigation::allowed(url)
        || library::panel(url)
        || matches!(url, navigation::HOME | navigation::DEMO_URL)
}
pub(super) fn safe_url(s: &str) -> &str {
    if valid(s) {
        s
    } else {
        navigation::HOME
    }
}
impl App {
    pub(crate) fn freshen_stored_sessions(&self) -> rusqlite::Result<()> {
        let tx = self.library.unchecked_transaction()?;
        for (table, column) in [
            ("session", "state"),
            ("spaces", "deck"),
            ("window_decks", "deck"),
        ] {
            let mut query = tx.prepare(&format!(
                "SELECT rowid,{column} FROM {table} WHERE {column} IS NOT NULL"
            ))?;
            let decks = query
                .query_map([], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?)))?
                .collect::<rusqlite::Result<Vec<_>>>()?;
            drop(query);
            let mut update = tx.prepare(&format!("UPDATE {table} SET {column}=? WHERE rowid=?"))?;
            for (id, text) in decks {
                if let Ok(mut deck) = serde_json::from_str::<Value>(&text) {
                    if deck["tabs"].is_array() {
                        crate::workspace_settings::fresh_deck(&mut deck);
                        update.execute(rusqlite::params![deck.to_string(), id])?;
                    }
                }
            }
        }
        tx.commit()
    }
    pub(crate) fn stored_scroll_disabled(&self) -> Result<bool> {
        self.library.query_row("SELECT COALESCE(json_extract(CASE WHEN json_valid(state) THEN state END,'$.smooth_wheel'),1) = 0 FROM session WHERE id=1",[],|row|row.get(0))
            .optional().map(|v|v.unwrap_or(false)).map_err(|e|Error::new(E_FAIL,e.to_string()))
    }
    pub(crate) fn save_session(&self) -> rusqlite::Result<()> {
        if self.tabs.is_empty() || self.quick_window {
            return Ok(());
        }
        let deck = crate::spaces::snapshot(
            &self.tabs,
            self.active,
            self.side_panel.as_ref(),
            self.split,
            self.split_ratio,
            &self.spaces.folded,
        );
        let tx = self.library.unchecked_transaction()?;
        let save = |space: i64, deck: Value| {
            if self.window_slot == 1 {
                tx.execute(
                    "UPDATE spaces SET deck=? WHERE id=?",
                    rusqlite::params![deck.to_string(), space],
                )
            } else {
                tx.execute(
                    "INSERT OR REPLACE INTO window_decks(window,space,deck) VALUES(?,?,?)",
                    rusqlite::params![self.window_slot, space, deck.to_string()],
                )
            }
        };
        for (id, deck) in &self.closed_window.decks {
            save(*id, deck.clone())?;
        }
        for (id, parked) in &self.spaces.parked {
            save(*id, parked.snapshot())?;
        }
        save(self.spaces.id, deck.clone())?;
        let mut state = json!({"space":self.spaces.id,"glass_clear":self.preferences.glass_clear,"liquid_tabs":!self.preferences.plain_tabs,"smooth_wheel":!self.preferences.disable_smooth_wheel,"save_passwords":self.preferences.save_passwords,"home_background":crate::home::BACKGROUNDS[self.preferences.background].name,"pin_previews":!self.preferences.hide_pin_previews,"engine":self.preferences.engine.name,"split_ratio":self.split_ratio,"shield":self.shield.get(),"dark":self.preferences.dark,"material":self.preferences.material,"horizontal":self.preferences.horizontal,"collapsed":self.preferences.collapsed});
        state["control_density"] = self.preferences.density.label().into();
        state["settings_page"] = self.settings_page.key().into();
        state["shift_custom_engine"] = self.preferences.shift_custom_engine.clone().into();
        state["suggest_template"] = self.preferences.suggest_template.clone().into();
        state["custom_engine"] = self.preferences.custom_engine.clone().into();
        state["shift_engine"] = self.preferences.shift_engine.map(|e| e.name).into();
        state["peek_link"] = self.preferences.input.peek.get().into();
        state["peek_stays"] = self.preferences.input.peek_stays.get().into();
        state["split_controls"] = self.preferences.input.split_controls.get().into();
        state["alt_split"] = self.preferences.input.alt_split.get().into();
        state["ask_download"] = self.preferences.input.ask_download.get().into();
        state["backspace_back"] = self.preferences.input.back.get().into();
        state["disable_middle_scroll"] = self.preferences.input.disable_middle.get().into();
        state["hide_link_status"] = self.preferences.input.hide_status.get().into();
        state["tab_letters"] = self.preferences.tab_letters.into();
        state["panel_site"] = serde_json::json!(&self.preferences.panel_site);
        state["panel_width"] = self.preferences.panel_width.into();
        state["side_width"] = self.preferences.side_width.clamp(176., 440.).into();
        state["glass_style"] = self.preferences.glass_style.material().into();
        state["glass_grain"] = self.preferences.glass_grain.into();
        state["home_tiles_enabled"] = self.show_home_tiles.into();
        state["predict_history"] = self.predict_history.into();
        state
            .as_object_mut()
            .unwrap()
            .extend(deck.as_object().unwrap().clone());
        tx.execute(
            "INSERT OR REPLACE INTO session(id,state) VALUES(?,?)",
            rusqlite::params![self.window_slot, state.to_string()],
        )?;
        tx.commit()
    }
    pub(crate) unsafe fn restore_session(&mut self) -> Result<bool> {
        let data: Option<String> = self
            .library
            .query_row(
                "SELECT state FROM session WHERE id=?",
                [self.window_slot],
                |r| r.get(0),
            )
            .optional()
            .map_err(|e| Error::new(E_FAIL, e.to_string()))?;
        let Some(state) = data.and_then(|d| serde_json::from_str::<Value>(&d).ok()) else {
            return Ok(false);
        };
        self.restore_session_state(state)
    }
    pub(crate) unsafe fn restore_session_state(&mut self, state: Value) -> Result<bool> {
        if state["tabs"].as_array().is_none_or(|t| t.is_empty()) {
            return Ok(false);
        };
        self.settings_page = crate::Page::restore(state["settings_page"].as_str());
        self.preferences.plain_tabs = state["liquid_tabs"] == false;
        self.show_home_tiles = state["home_tiles_enabled"] == true;
        self.predict_history = state["predict_history"] != false;
        self.preferences.glass_clear = state["glass_clear"].as_u64().unwrap_or(0).min(4) as u8;
        self.preferences.panel_site = state["panel_site"]
            .as_str()
            .filter(|url| crate::shield::host(url).is_some())
            .map(str::to_owned);
        self.preferences.panel_width = state["panel_width"]
            .as_f64()
            .unwrap_or(380.)
            .clamp(300., 640.) as f32;
        self.preferences.side_width = state["side_width"]
            .as_f64()
            .unwrap_or(f64::from(crate::SIDE))
            .clamp(176., 440.) as f32;
        self.preferences.density =
            crate::components::Density::restore(state["control_density"].as_str());
        self.preferences.shift_engine = crate::preferences::ENGINES
            .iter()
            .copied()
            .find(|e| Some(e.name) == state["shift_engine"].as_str());
        self.preferences
            .input
            .ask_download
            .set(state["ask_download"] == true);
        self.preferences.input.peek.set(state["peek_link"] == true);
        self.preferences
            .input
            .peek_stays
            .set(state["peek_stays"] == true);
        self.preferences
            .input
            .alt_split
            .set(state["alt_split"] == true);
        self.preferences
            .input
            .split_controls
            .set(state["split_controls"] == true);
        self.preferences
            .input
            .back
            .set(state["backspace_back"] == true);
        self.preferences
            .input
            .disable_middle
            .set(state["disable_middle_scroll"] == true);
        self.preferences
            .input
            .hide_status
            .set(state["hide_link_status"] == true);
        self.preferences.tab_letters = state["tab_letters"] == true;
        self.preferences.glass_grain = state["glass_grain"].as_u64().unwrap_or(20).min(100) as u8;
        self.preferences.disable_smooth_wheel = state["smooth_wheel"] == false;
        self.preferences.save_passwords = state["save_passwords"] == true;
        self.preferences.background = crate::home::BACKGROUNDS
            .iter()
            .position(|b| Some(b.name) == state["home_background"].as_str())
            .unwrap_or(0);
        if self.preferences.background == crate::home::IMAGE {
            self.restore_wallpaper()?;
        }
        self.preferences.hide_pin_previews = state["pin_previews"] == false;
        self.preferences.custom_engine = state["custom_engine"]
            .as_str()
            .and_then(crate::search_shortcuts::custom_template)
            .unwrap_or_default();
        self.preferences.shift_custom_engine = state["shift_custom_engine"]
            .as_str()
            .and_then(crate::search_shortcuts::custom_template)
            .unwrap_or_default();
        self.preferences.suggest_template = state["suggest_template"]
            .as_str()
            .and_then(crate::search_shortcuts::custom_template)
            .filter(|s| s.starts_with("https://"))
            .unwrap_or_default();
        self.preferences.engine = crate::preferences::Engine::restore(state["engine"].as_str());
        if state["dark"] == true {
            self.action(crate::Action::Theme)?;
        }
        self.preferences.restore_glass(
            state["material"].as_u64().or(Some(0)),
            state["glass_style"].as_u64(),
        );
        self.preferences.horizontal = state["horizontal"] == true;
        self.preferences.collapsed = state["collapsed"] == true;
        self.backdrop();
        let id = state["space"].as_i64().unwrap_or(1);
        let (profile,name,profile_name)=self.library.query_row("SELECT p.id,s.name,p.name FROM spaces s JOIN profiles p ON s.profile=p.id WHERE s.id=?",[id],|r|Ok((r.get(0)?,r.get(1)?,r.get(2)?))).map_err(crate::spaces::database_error)?;
        self.spaces.store = self.storage_key(id, profile)?;
        self.spaces.colour = self.space_colour(id)?;
        self.spaces.id = id;
        self.spaces.profile = profile;
        self.load_home_tiles()?;
        self.spaces.name = name;
        self.spaces.profile_name = profile_name;
        self.shield.set(state["shield"].as_bool().unwrap_or(true));
        self.restore_deck(&state)?;
        self.apply_spaces_mode()?;
        Ok(true)
    }
    pub(crate) unsafe fn restore_deck(&mut self, state: &Value) -> Result<()> {
        let Some(tabs) = state["tabs"].as_array().filter(|t| !t.is_empty()) else {
            return Ok(());
        };
        self.spaces.folded = state["folded"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|v| v.as_str().map(str::to_owned))
            .collect();
        for tab in tabs.iter().take(32) {
            let url = tab["url"]
                .as_str()
                .filter(|s| valid(s))
                .unwrap_or(navigation::HOME);
            self.append_tab(url.into())?;
            self.tabs.last_mut().unwrap().group = tab["group"].as_str().map(str::to_owned);
            let entry = self.tabs.last_mut().unwrap();
            entry.rest.restore_touch(tab["touched"].as_u64());
            entry.title = tab["title"]
                .as_str()
                .filter(|t| !t.is_empty())
                .unwrap_or(url)
                .to_string();
            entry.named = tab["named"] == true;
            entry.pinned = tab["pinned"] == true;
            entry.pin_id = tab["pin_id"].as_i64();
            if self.workspace.on(crate::workspace_settings::Item::PinHome) {
                if let Some(pin) = entry.pin_id {
                    if let Ok(home) =
                        self.library
                            .query_row("SELECT home FROM pins WHERE id=?", [pin], |r| {
                                r.get::<_, String>(0)
                            })
                    {
                        if valid(&home) {
                            entry.url = home;
                        }
                    }
                }
            }
            entry.twin = crate::twins::Twin::restore(&tab["twin"]);
            if entry.pinned && entry.pin_id.is_none() {
                self.set_pin(self.tabs.len() - 1, true)?;
            }
        }

        self.split_ratio = state["split_ratio"]
            .as_f64()
            .unwrap_or(0.5)
            .clamp(0.15, 0.85) as f32;
        self.split = state["split"].as_array().and_then(|p| {
            Some([
                self.tabs.get(p.first()?.as_u64()? as usize)?.id,
                self.tabs.get(p.get(1)?.as_u64()? as usize)?.id,
            ])
        });
        let active = state["active"]
            .as_u64()
            .unwrap_or(0)
            .min(self.tabs.len() as u64 - 1) as usize;
        self.active = active;
        if let Some(url) = state["side_panel"].as_str().filter(|s| valid(s)) {
            self.open_panel(url.to_owned())?;
        }
        self.action(crate::Action::Select(active))?;
        if self.tabs[active].url == navigation::HOME {
            self.action(crate::Action::Address)?;
        }
        Ok(())
    }
}
