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
        let script = include_str!("../target/web/back-swipe.js").replace("SWIPE_TARGET", &literal);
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
            .tabs
            .iter()
            .filter(|t| t.id != id)
            .max_by_key(|t| self.workspace.recency(t.id))
            .filter(|t| self.workspace.recency(t.id).is_some())
            .map_or(opener, |t| t.id);
        self.close_tab(id)?;
        if let Some(index) = self.tabs.iter().position(|t| t.id == previous) {
            self.action(Action::Select(index))?;
        }
        Ok(())
    }
}
