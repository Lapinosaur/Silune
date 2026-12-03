use crate::*;

pub(crate) struct Undo {
    owner: u64,
    name: String,
    waiting: bool,
    pub(crate) pin_move: Option<pin_rows::PinMove>,
    groups: Option<(Groups, Groups)>,
}
#[derive(PartialEq)]
pub(crate) struct Groups {
    space: i64,
    row: Vec<(u64, bool, Option<String>)>,
    folded: std::collections::BTreeSet<String>,
}
impl App {
    pub(crate) fn group_state(&self) -> Groups {
        Groups {
            space: self.spaces.id,
            row: self
                .tabs
                .iter()
                .map(|tab| (tab.id, tab.pinned, tab.group.clone()))
                .collect(),
            folded: self.spaces.folded.clone(),
        }
    }
    pub(crate) unsafe fn remember_group_move(&mut self, before: Groups) -> Result<()> {
        let after = self.group_state();
        if before == after
            || before
                .row
                .iter()
                .zip(&after.row)
                .any(|(a, b)| a.0 != b.0 || a.1 != b.1)
        {
            return Ok(());
        }
        self.arm_close_undo()?;
        if let Some(undo) = &mut self.workspace.undo {
            undo.groups = Some((before, after));
        }
        Ok(())
    }
    pub(crate) unsafe fn clear_close_undo(&mut self) {
        if let Some(undo) = self.workspace.undo.take() {
            if let Some(web) = self
                .pages()
                .find(|t| t.id == undo.owner)
                .and_then(|t| t.web.as_ref())
            {
                let _ =
                    web.ExecuteScript(w!("window[Symbol.for('aeris.lastTabUndo')]?.abort()"), None);
            }
        }
    }
    pub(crate) unsafe fn arm_close_undo(&mut self) -> Result<()> {
        self.clear_close_undo();
        if self.workspace.on(workspace_settings::Item::UndoClose) {
            if let Some(t) = self.current() {
                let id = t.id;
                self.workspace.undo = Some(Undo {
                    owner: id,
                    name: format!("aeris-undo-tab-{:032x}", CoCreateGuid()?.to_u128()),
                    waiting: true,
                    pin_move: None,
                    groups: None,
                });
                self.attach_close_undo(id)?;
            }
        }
        Ok(())
    }
    pub(crate) unsafe fn attach_close_undo(&mut self, id: u64) -> Result<()> {
        let Some(undo) = self
            .workspace
            .undo
            .as_ref()
            .filter(|u| u.owner == id && u.waiting)
        else {
            return Ok(());
        };
        if let Some(web) = self
            .current()
            .filter(|t| t.id == id && t.progress.ready)
            .and_then(|t| t.web.as_ref())
        {
            let script = include_str!("../target/web/undo-tab.js").replace("UNDO_NAME", &undo.name);
            web.ExecuteScript(PCWSTR(wide(&script).as_ptr()), None)?;
            self.workspace.undo.as_mut().unwrap().waiting = false;
        }
        Ok(())
    }
    pub(crate) unsafe fn try_close_undo(&mut self, request: Option<(u64, &str)>) -> Result<bool> {
        if !self.workspace.on(workspace_settings::Item::UndoClose)
            || self.field_open
            || self.settings_open
            || self.find.is_some()
        {
            return Ok(false);
        }
        let Some(undo) = &self.workspace.undo else {
            return Ok(false);
        };
        if self.current().is_none_or(|t| t.id != undo.owner)
            || request.is_some_and(|(id, name)| id != undo.owner || name != undo.name)
        {
            return Ok(false);
        }
        let groups = self
            .workspace
            .undo
            .as_mut()
            .and_then(|undo| undo.groups.take());
        let pin_move = self.workspace.undo.as_mut().and_then(|u| u.pin_move.take());
        self.clear_close_undo();
        if let Some(change) = pin_move {
            return self.undo_pin_move(change);
        }
        if let Some((before, after)) = groups {
            if self.group_state() != after {
                return Ok(false);
            }
            for (tab, (_, _, group)) in self.tabs.iter_mut().zip(before.row) {
                tab.group = group;
            }
            self.spaces.folded = before.folded;
            self.reveal_active();
            self.layout();
            self.invalidate();
            return Ok(true);
        }
        self.undo_tab_or_group()
    }
}
