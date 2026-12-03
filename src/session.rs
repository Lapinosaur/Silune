use crate::{favicon, library, navigation, App};
use rusqlite::OptionalExtension;
use serde_json::{json, Value};
use windows::core::{Error, Result};
use windows::Win32::Foundation::E_FAIL;

pub(crate) fn write_deck(
    tx: &rusqlite::Transaction<'_>,
    window: i64,
    space: i64,
    deck: &Value,
) -> rusqlite::Result<usize> {
    if window == 1 {
        tx.execute(
            "UPDATE spaces SET deck=? WHERE id=?",
            rusqlite::params![deck.to_string(), space],
        )
    } else {
        tx.execute(
            "INSERT OR REPLACE INTO window_decks(window,space,deck) VALUES(?,?,?)",
            rusqlite::params![window, space, deck.to_string()],
        )
    }
}

pub(crate) fn write_window(
    tx: &rusqlite::Transaction<'_>,
    slot: i64,
    mut state: Value,
    deck: &Value,
) -> rusqlite::Result<()> {
    state
        .as_object_mut()
        .unwrap()
        .extend(deck.as_object().unwrap().clone());
    tx.execute(
        "INSERT OR REPLACE INTO session(id,state) VALUES(?,?)",
        rusqlite::params![slot, state.to_string()],
    )?;
    Ok(())
}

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
pub(super) fn restored_url(url: &str) -> &str {
    navigation::google_verification_home(url).unwrap_or_else(|| safe_url(url))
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
    pub(crate) fn current_deck_snapshot(&self) -> Value {
        crate::spaces::snapshot(
            self.tabs.iter(),
            self.active,
            self.side_panel.as_ref(),
            &self.assistant_tabs,
            self.split,
            self.split_ratio,
            &self.spaces.folded,
        )
    }
    pub(crate) fn save_session(&self) -> rusqlite::Result<()> {
        if (self.tabs.is_empty() && !self.close_after_departure) || self.quick_window {
            return Ok(());
        }
        let deck = self.current_deck_snapshot();
        let tx = self.library.unchecked_transaction()?;
        if self.share_tabs {
            for tab in self.pages().filter(|t| t.twin.is_some()) {
                let touched = if self.visible_in_deck(tab.id) {
                    crate::tab_sleep::unix_seconds()
                } else {
                    tab.rest.touched()
                };
                crate::twin_idle::save_touch(&tx, tab, touched)?;
            }
        }
        let save = |space, deck: &Value| write_deck(&tx, self.window_slot, space, deck);
        for (id, deck) in &self.closed_window.decks {
            save(*id, deck)?;
        }
        for (id, parked) in &self.spaces.parked {
            save(*id, &parked.snapshot())?;
        }
        save(self.spaces.id, &deck)?;
        write_window(&tx, self.window_slot, self.window_preferences(), &deck)?;
        tx.commit()
    }
    pub(crate) fn window_preferences(&self) -> Value {
        let mut state = json!({"space":self.spaces.id,"glass_clear":self.preferences.glass_clear,"liquid_tabs":!self.preferences.plain_tabs,"smooth_wheel":!self.preferences.disable_smooth_wheel,"save_passwords":self.preferences.save_passwords,"previous_background":crate::home::BACKGROUNDS[self.preferences.previous_background].name,"home_background":crate::home::BACKGROUNDS[self.preferences.background].name,"pin_previews":!self.preferences.hide_pin_previews,"engine":self.preferences.engine.name,"split_ratio":self.split_ratio,"shield":self.shield.get(),"dark":self.preferences.dark,"material":self.preferences.material,"horizontal":self.preferences.horizontal,"collapsed":self.preferences.collapsed});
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
        state["address_commands"] = (!self.preferences.input.disable_commands.get()).into();
        state["hide_link_status"] = self.preferences.input.hide_status.get().into();
        state["tab_letters"] = self.preferences.tab_letters.into();
        state["panel_site"] = serde_json::json!(&self.preferences.panel_site);
        state["panel_width"] = self.preferences.panel_width.into();
        state["side_width"] = self.preferences.side_width.clamp(52., 440.).into();
        state["glass_style"] = self.preferences.glass_style.material().into();
        state["glass_grain"] = self.preferences.glass_grain.into();
        state["home_tiles_enabled"] = self.show_home_tiles.into();
        state["predict_history"] = self.predict_history.into();
        state
    }
    pub(crate) unsafe fn restore_session(&mut self) -> Result<bool> {
        let Some(state) = self.saved_window_state()? else {
            return Ok(false);
        };
        let deck = StoredTabs::read(&state);
        self.pinned_start =
            !deck.entries.is_empty() && deck.entries.iter().all(|entry| entry["pinned"] == true);
        self.restore_session_state(state)
    }
    pub(crate) fn saved_window_state(&self) -> Result<Option<Value>> {
        let data: Option<String> = self
            .library
            .query_row(
                "SELECT state FROM session WHERE id=?",
                [self.window_slot],
                |r| r.get(0),
            )
            .optional()
            .map_err(|e| Error::new(E_FAIL, e.to_string()))?;
        Ok(data.and_then(|d| serde_json::from_str::<Value>(&d).ok()))
    }
    pub(crate) unsafe fn restore_session_state(&mut self, state: Value) -> Result<bool> {
        if state["tabs"].as_array().is_none_or(|t| t.is_empty()) {
            return Ok(false);
        };
        self.restore_window_context(&state)?;
        self.restore_deck(&state)?;
        self.apply_spaces_mode()?;
        Ok(true)
    }
    pub(crate) unsafe fn restore_window_context(&mut self, state: &Value) -> Result<()> {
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
            .clamp(52., 440.) as f32;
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
        self.preferences
            .input
            .disable_commands
            .set(state["address_commands"] == false);
        self.preferences.tab_letters = state["tab_letters"] == true;
        self.preferences.glass_grain = state["glass_grain"].as_u64().unwrap_or(20).min(100) as u8;
        self.preferences.disable_smooth_wheel = state["smooth_wheel"] == false;
        self.preferences.save_passwords = state["save_passwords"] == true;
        self.preferences.background = crate::home::BACKGROUNDS
            .iter()
            .position(|b| Some(b.name) == state["home_background"].as_str())
            .unwrap_or(0);
        self.preferences.previous_background = crate::home::BACKGROUNDS
            .iter()
            .position(|b| Some(b.name) == state["previous_background"].as_str())
            .filter(|index| *index != 0)
            .unwrap_or(1);
        self.restore_wallpaper()?;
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
        Ok(())
    }
    pub(crate) unsafe fn restore_deck(&mut self, state: &Value) -> Result<()> {
        let saved = StoredTabs::read(state);
        if saved.entries.is_empty() {
            return Ok(());
        }
        self.restore_tab_entries(state, &saved)?;
        let active = saved.active;
        self.active = active;
        if let Some(url) = state["side_panel"].as_str().filter(|s| valid(s)) {
            self.open_panel(restored_url(url).to_owned())?;
        }
        for url in state["assistant_tabs"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(Value::as_str)
            .take(4)
        {
            let Some(i) = crate::side_panel::assistant_for_url(url).filter(|i| *i < 4) else {
                continue;
            };
            if self.open_assistants().any(|open| open == i) {
                continue;
            }
            let mut tab = crate::Tab::new(self.next_id, url.into(), self.spaces.profile);
            self.next_id += 1;
            tab.assistant = Some(i);
            self.assistant_tabs.push(tab);
        }
        if self.pinned_start {
            return self.request_tab(navigation::HOME.into());
        }
        self.action(crate::Action::Select(active))?;
        if self.tabs[active].url == navigation::HOME {
            self.action(crate::Action::Address)?;
        }
        Ok(())
    }
    pub(crate) unsafe fn restore_tab_entries(
        &mut self,
        state: &Value,
        saved: &StoredTabs<'_>,
    ) -> Result<()> {
        if saved.entries.is_empty() {
            return Ok(());
        }
        self.spaces.folded = state["folded"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|v| v.as_str().map(str::to_owned))
            .collect();
        for &tab in &saved.entries {
            let url = tab["url"].as_str().unwrap_or(navigation::HOME);
            let selected_file =
                tab["local_file"] == true && crate::local_document::path(url).is_some();
            let destination = if selected_file {
                url
            } else {
                restored_url(url)
            };
            self.append_tab(destination.into())?;
            let entry = self.tabs.last_mut().unwrap();
            if selected_file {
                entry.local_file = Some(url.to_owned());
            }
            entry.group = tab["group"].as_str().map(str::to_owned);
            entry.rest.restore_touch(tab["touched"].as_u64());
            entry
                .rest
                .last_viewed
                .set(tab.get("last_viewed").unwrap_or(&tab["touched"]).as_u64());
            entry.title = tab["title"]
                .as_str()
                .filter(|_| destination == url || tab["named"] == true)
                .filter(|t| !t.is_empty())
                .unwrap_or(destination)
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
                            if home != entry.url {
                                entry.icon = favicon::cached(
                                    &self.library,
                                    &self.graphics,
                                    self.spaces.store,
                                    &home,
                                    self.preferences.dark,
                                );
                            }
                            entry.url = restored_url(&home).to_owned();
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
        self.split = saved
            .split
            .map(|[left, right]| [self.tabs[left].id, self.tabs[right].id]);
        Ok(())
    }
}

pub(crate) struct StoredTabs<'a> {
    pub(crate) entries: Vec<&'a Value>,
    pub(crate) active: usize,
    split: Option<[usize; 2]>,
}

impl<'a> StoredTabs<'a> {
    pub(crate) fn read(state: &'a Value) -> Self {
        let tabs = state["tabs"]
            .as_array()
            .map(Vec::as_slice)
            .unwrap_or_default();
        let count = tabs.len().min(32);
        let active = (state["active"].as_u64().unwrap_or(0) as usize).min(count.saturating_sub(1));
        let split = state["split"].as_array().and_then(|pair| {
            let left = pair.first()?.as_u64()? as usize;
            let right = pair.get(1)?.as_u64()? as usize;
            (left < count && right < count).then_some([left, right])
        });
        let mut entries = Vec::with_capacity(count);
        let mut positions = [0; 32];
        for (index, tab) in tabs.iter().take(count).enumerate() {
            let empty = matches!(tab["url"].as_str(), Some(navigation::HOME | "about:blank"))
                && matches!(
                    tab["title"].as_str(),
                    None | Some("" | "New tab" | navigation::HOME | "about:blank")
                )
                && tab["pinned"] != true
                && tab["named"] != true
                && tab["detached"] != true
                && tab["group"].is_null()
                && tab["pin_id"].is_null()
                && tab["twin"].is_null();
            if empty && index != active && !split.is_some_and(|pair| pair.contains(&index)) {
                continue;
            }
            positions[index] = entries.len();
            entries.push(tab);
        }
        Self {
            entries,
            active: positions[active],
            split: split.map(|[a, b]| [positions[a], positions[b]]),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn empty_start_session_keeps_the_active_tab_and_customized_blanks() {
        let start = navigation::HOME;
        let state = json!({"active":2, "tabs":[
            {"url":start}, {"url":start, "pinned":true}, {"url":start},
            {"url":"about:blank", "title":"Print preview"}, {"url":start, "detached":true},
            {"url":start, "twin":[1,1,start,null]}, {"url":"about:blank"}
        ]});
        let restored = StoredTabs::read(&state);
        assert_eq!(restored.entries.len(), 5);
        assert_eq!(restored.active, 1);
        assert_eq!(restored.entries[restored.active], &state["tabs"][2]);
        assert_eq!(restored.entries[0], &state["tabs"][1]);
        assert_eq!(restored.entries[2], &state["tabs"][3]);
    }
}
