use crate::*;
use rusqlite::{params, OptionalExtension};
use std::{
    fs::{self, OpenOptions},
    os::windows::fs::OpenOptionsExt,
    path::Path,
    time::{SystemTime, UNIX_EPOCH},
};
pub(crate) const SCHEMA:&str="CREATE TABLE IF NOT EXISTS recently_closed_windows(id INTEGER PRIMARY KEY,slot INTEGER NOT NULL,profile INTEGER NOT NULL,space INTEGER NOT NULL,closed INTEGER NOT NULL,state TEXT NOT NULL,claimed INTEGER NOT NULL DEFAULT 0)";
pub(crate) fn stamp() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |t| t.as_micros() as i64)
}
pub(crate) fn open_slots(db: &rusqlite::Connection) -> Vec<i64> {
    let Some(dir) = db
        .path()
        .and_then(|p| Path::new(p).parent())
        .map(|p| p.join("WebView2"))
    else {
        return Vec::new();
    };
    let Ok(items) = fs::read_dir(dir) else {
        return Vec::new();
    };
    items
        .flatten()
        .filter_map(|entry| {
            let name = entry.file_name();
            let name = name.to_string_lossy();
            let id = name
                .strip_prefix("window-")
                .and_then(|s| s.strip_suffix(".lock"))
                .and_then(|s| s.parse::<i64>().ok());
            let id = id?;
            OpenOptions::new()
                .write(true)
                .share_mode(0)
                .open(entry.path())
                .is_err_and(|e| e.raw_os_error() == Some(32))
                .then_some(id)
        })
        .collect()
}
fn other_window(db: &rusqlite::Connection, slot: i64) -> bool {
    open_slots(db).into_iter().any(|id| id != slot)
}
#[derive(Default)]
pub(crate) struct State {
    pub decks: std::collections::BTreeMap<i64, serde_json::Value>,
    frame: Option<[i32; 5]>,
}
pub(crate) struct Record {
    pub id: i64,
    pub at: i64,
    pub title: String,
}
impl App {
    pub(crate) unsafe fn remember_window_position(&mut self) {
        let mut placement = WINDOWPLACEMENT {
            length: size_of::<WINDOWPLACEMENT>() as u32,
            ..Default::default()
        };
        if GetWindowPlacement(self.hwnd, &mut placement).is_ok() && self.presentation.is_none() {
            let r = placement.rcNormalPosition;
            self.closed_window.frame = Some([
                r.left,
                r.top,
                r.right,
                r.bottom,
                i32::from(placement.showCmd == SW_SHOWMAXIMIZED.0 as u32),
            ]);
        }
    }
    pub(crate) fn start_window_history(&self) -> rusqlite::Result<()> {
        if self.private_folder.is_none()
            && !self.quick_window
            && self.smoke.is_none()
            && !other_window(&self.library, self.window_slot)
        {
            if self.workspace.on(workspace_settings::Item::FreshStart) {
                self.freshen_stored_sessions()?;
            }
            // Only sweep retirement markers when no open window can still be
            // waiting to validate a live document or preserve an unsaved draft.
            self.library.execute(
                "DELETE FROM automatically_closed_twins WHERE closed < unixepoch()-2592000",
                [],
            )?;
            self.library
                .execute("DELETE FROM recently_closed_windows", [])?;
        }
        Ok(())
    }
    pub(crate) fn archive_window(&self) -> rusqlite::Result<()> {
        if self.private_folder.is_some()
            || self.quick_window
            || self.smoke.is_some()
            || self.tabs.is_empty()
        {
            return Ok(());
        }
        let peers: Vec<_> = open_slots(&self.library)
            .into_iter()
            .filter(|slot| *slot != self.window_slot)
            .collect();
        // A drained primary may still hold its slot lock while WebView2 shuts down.
        let primary_closing = peers.as_slice() == [1] && self.library.query_row(
            "SELECT EXISTS(SELECT 1 FROM session WHERE id=1 AND json_array_length(state,'$.tabs')=0)",
            [], |row| row.get::<_,bool>(0))?;
        if peers.is_empty() || primary_closing {
            // When the primary window moved its last tab away, restore the surviving
            // window on next launch. Keep ordinary multi-window session slots intact.
            if self.window_slot != 1 {
                let tx = self.library.unchecked_transaction()?;
                let promoted = tx.execute(
                    "UPDATE session SET state=(SELECT state FROM session WHERE id=?1)
                     WHERE id=1 AND json_array_length(state,'$.tabs')=0
                     AND EXISTS(SELECT 1 FROM session WHERE id=?1)",
                    [self.window_slot],
                )?;
                if promoted != 0 {
                    tx.execute("UPDATE spaces SET deck=(SELECT d.deck FROM window_decks d WHERE d.window=?1 AND d.space=spaces.id)
                                WHERE id IN (SELECT space FROM window_decks WHERE window=?1)", [self.window_slot])?;
                    tx.execute(
                        "DELETE FROM window_decks WHERE window=?1",
                        [self.window_slot],
                    )?;
                    tx.execute("DELETE FROM session WHERE id=?1", [self.window_slot])?;
                }
                tx.commit()?;
            }
            // Only sweep retirement markers when no open window can still be
            // waiting to validate a live document or preserve an unsaved draft.
            self.library.execute(
                "DELETE FROM automatically_closed_twins WHERE closed < unixepoch()-2592000",
                [],
            )?;
            self.library
                .execute("DELETE FROM recently_closed_windows", [])?;
            return Ok(());
        }
        if self.spaces.store < 0 || self.tabs.iter().all(|t| t.url == navigation::HOME) {
            return Ok(());
        }
        let tx = self.library.unchecked_transaction()?;
        let raw: String = tx.query_row(
            "SELECT state FROM session WHERE id=?",
            [self.window_slot],
            |r| r.get(0),
        )?;
        let mut state: serde_json::Value = serde_json::from_str(&raw)
            .map_err(|e| rusqlite::Error::ToSqlConversionFailure(Box::new(e)))?;
        let mut decks = self.closed_window.decks.clone();
        for (id, deck) in &self.spaces.parked {
            let regular:bool=tx.query_row("SELECT EXISTS(SELECT 1 FROM spaces s WHERE s.profile=?1 AND s.id=?2 AND s.id NOT IN(SELECT space FROM isolated_spaces))",params![self.spaces.profile,id],|r|r.get(0))?;
            if regular && !deck.tabs.is_empty() {
                decks.insert(*id, deck.snapshot());
            }
        }
        state["parked"] = serde_json::json!(decks);
        state["frame"] = serde_json::json!(self.closed_window.frame);
        tx.execute("INSERT INTO recently_closed_windows(slot,profile,space,closed,state) VALUES(?,?,?,?,?)",params![self.window_slot,self.spaces.profile,self.spaces.id,stamp(),state.to_string()])?;
        tx.execute("DELETE FROM recently_closed_windows WHERE id NOT IN(SELECT id FROM recently_closed_windows ORDER BY id DESC LIMIT 10)",[])?;
        tx.commit()
    }
    pub(crate) fn archived_windows(&self) -> rusqlite::Result<Vec<Record>> {
        if self.private_folder.is_some()
            || self.quick_window
            || self.smoke.is_some()
            || self.spaces.store < 0
        {
            return Ok(Vec::new());
        }
        let mut q=self.library.prepare_cached("SELECT w.id,w.closed,s.name,json_array_length(w.state,'$.tabs') FROM recently_closed_windows w JOIN spaces s ON s.id=w.space AND s.profile=w.profile WHERE w.profile=?1 AND w.space NOT IN(SELECT space FROM isolated_spaces) AND (w.claimed=0 OR w.claimed<?2) ORDER BY w.closed DESC LIMIT 10")?;
        let rows = q.query_map(params![self.spaces.profile, stamp() - 60_000_000], |r| {
            let space: String = r.get(2)?;
            let n: usize = r.get(3)?;
            Ok(Record {
                id: r.get(0)?,
                at: r.get(1)?,
                title: format!(
                    "Closed window · {space} · {n} {}",
                    if n == 1 { "tab" } else { "tabs" }
                ),
            })
        })?;
        rows.collect()
    }
    pub(crate) fn open_archived_window(&self, id: i64) -> Result<()> {
        let now = stamp();
        let claimed=self.library.execute("UPDATE recently_closed_windows SET claimed=?1 WHERE id=?2 AND profile=?3 AND (claimed=0 OR claimed<?4)",params![now,id,self.spaces.profile,now-60_000_000]).map_err(spaces::database_error)?;
        if claimed == 0 {
            return Ok(());
        }
        let launched = std::env::current_exe().and_then(|exe| {
            std::process::Command::new(exe)
                .args(["--reopen-window", &id.to_string(), &now.to_string()])
                .spawn()
        });
        if let Err(e) = launched {
            self.library
                .execute(
                    "UPDATE recently_closed_windows SET claimed=0 WHERE id=? AND claimed=?",
                    params![id, now],
                )
                .map_err(spaces::database_error)?;
            return Err(Error::new(E_FAIL, e.to_string()));
        }
        Ok(())
    }
    pub(crate) unsafe fn consume_archived_window(&mut self, id: i64, claim: i64) -> Result<bool> {
        if self.private_folder.is_some() || claim <= 0 {
            return Ok(false);
        }
        let record:Option<String>=self.library.query_row("SELECT state FROM recently_closed_windows w JOIN spaces s ON s.id=w.space AND s.profile=w.profile WHERE w.id=? AND w.claimed=? AND s.id NOT IN(SELECT space FROM isolated_spaces)",params![id,claim],|r|r.get(0)).optional().map_err(spaces::database_error)?;
        let Some(state) = record else {
            return Ok(false);
        };
        let state: serde_json::Value =
            serde_json::from_str(&state).map_err(|e| Error::new(E_FAIL, e.to_string()))?;
        let frame: Option<[i32; 5]> = serde_json::from_value(state["frame"].clone()).ok();
        let parked = state["parked"].as_object().cloned().unwrap_or_default();
        let restored = self.restore_session_state(state)?;
        if restored {
            for (key, deck) in parked {
                if let Ok(space) = key.parse::<i64>() {
                    let regular:bool=self.library.query_row("SELECT EXISTS(SELECT 1 FROM spaces s WHERE s.profile=?1 AND s.id=?2 AND s.id NOT IN(SELECT space FROM isolated_spaces))",params![self.spaces.profile,space],|r|r.get(0)).map_err(spaces::database_error)?;
                    if regular && space != self.spaces.id {
                        self.closed_window.decks.insert(space, deck);
                    }
                }
            }
            if let Some([left, top, right, bottom, maximized]) = frame {
                use windows::Win32::Graphics::Gdi::{MonitorFromRect, MONITOR_DEFAULTTONULL};
                let rect = RECT {
                    left,
                    top,
                    right,
                    bottom,
                };
                if right > left
                    && bottom > top
                    && !MonitorFromRect(&rect, MONITOR_DEFAULTTONULL).is_invalid()
                {
                    let placement = WINDOWPLACEMENT {
                        length: size_of::<WINDOWPLACEMENT>() as u32,
                        rcNormalPosition: rect,
                        showCmd: if maximized != 0 {
                            SW_SHOWMAXIMIZED.0 as u32
                        } else {
                            SW_SHOWNORMAL.0 as u32
                        },
                        ..Default::default()
                    };
                    let _ = SetWindowPlacement(self.hwnd, &placement);
                }
            }
        }
        if restored {
            self.library
                .execute(
                    "DELETE FROM recently_closed_windows WHERE id=? AND claimed=?",
                    params![id, claim],
                )
                .map_err(spaces::database_error)?;
        }
        Ok(restored)
    }
    pub(crate) fn forget_auto_restored_window(&self) -> rusqlite::Result<()> {
        self.library.execute(
            "DELETE FROM recently_closed_windows WHERE slot=? AND claimed=0",
            [self.window_slot],
        )?;
        Ok(())
    }
}
