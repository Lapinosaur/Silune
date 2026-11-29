use crate::*;

pub(crate) struct Undo {
    owner: u64,
    name: String,
    waiting: bool,
}
impl App {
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
        self.clear_close_undo();
        self.undo_tab_or_group()
    }
}
