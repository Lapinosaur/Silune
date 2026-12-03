use crate::*;
pub(crate) struct Opener {
    pub id: u64,
    token: String,
}
impl Opener {
    pub(crate) unsafe fn new(id: u64) -> Result<Self> {
        Ok(Self {
            id,
            token: format!("aeris-back-swipe://{:032x}/", CoCreateGuid()?.to_u128()),
        })
    }
}
impl App {
    pub(crate) unsafe fn apply_back_swipe(&self, t: &Tab) -> Result<()> {
        let Some(web) = &t.web else { return Ok(()) };
        let Some(opener) = &t.opener else {
            return Ok(());
        };
        let mut back = BOOL(0);
        web.CanGoBack(&mut back)?;
        let token = if self.workspace.on(workspace_settings::Item::SwipeClose)
            && !back.as_bool()
            && !t.pinned
        {
            Some(&opener.token)
        } else {
            None
        };
        let literal =
            serde_json::to_string(&token).map_err(|e| Error::new(E_FAIL, e.to_string()))?;
        let script = crate::browser::with_hint_style(include_str!("../target/web/back-swipe.js"))
            .replace("SWIPE_TARGET", &literal);
        web.ExecuteScript(PCWSTR(wide(&script).as_ptr()), None)
    }
    pub(crate) unsafe fn finish_back_swipe(&mut self, id: u64, token: &str) -> Result<()> {
        if !self.workspace.on(workspace_settings::Item::SwipeClose) {
            return Ok(());
        }
        let Some(t) = self.current().filter(|t| t.id == id && !t.pinned) else {
            return Ok(());
        };
        let Some(opener) = t.opener.as_ref().filter(|o| o.token == token).map(|o| o.id) else {
            return Ok(());
        };
        let Some(web) = &t.web else { return Ok(()) };
        let mut back = BOOL(0);
        web.CanGoBack(&mut back)?;
        if back.as_bool() {
            web.GoBack()?;
            return Ok(());
        }
        let previous = self
            .split
            .filter(|pair| pair.contains(&id))
            .and_then(|pair| pair.into_iter().find(|partner| *partner != id))
            .or_else(|| {
                self.tabs
                    .iter()
                    .filter(|tab| tab.id != id)
                    .filter_map(|tab| self.workspace.recency(tab.id).map(|rank| (rank, tab.id)))
                    .max()
                    .map(|(_, id)| id)
            })
            .unwrap_or(opener);
        self.close_tab(id)?;
        if let Some(index) = self
            .tabs
            .iter()
            .position(|t| t.id == previous)
            .filter(|i| *i != self.active)
        {
            self.action(Action::Select(index))?;
            if self.just_remembered(id) {
                self.arm_close_undo()?;
            }
        }
        Ok(())
    }
}
