use crate::*;

impl App {
    pub(crate) fn pages(&self) -> impl Iterator<Item = &Tab> {
        self.tabs
            .iter()
            .chain(self.side_panel.iter())
            .chain(self.site_popups.iter().map(|p| &p.page))
            .chain(self.peek.iter().map(|p| &p.page))
            .chain(self.spaces.parked.values().flat_map(|d| d.pages()))
    }
    pub(crate) fn panel_width(&self) -> f32 {
        if self.panel_title().is_none() {
            return 0.;
        }
        let room = (self.content_right() - self.left()).max(0.);
        self.preferences
            .panel_width
            .clamp(300., 640.)
            .min((room - 240.).max(room * 0.4))
    }
    pub(crate) fn page_edges(&self) -> (f32, f32) {
        let width = self.panel_width();
        if self.right_column() {
            (self.left() + width, self.content_right() - self.card_gap())
        } else {
            (self.left(), self.content_right() - self.card_gap() - width)
        }
    }
    pub(crate) fn panel_right(&self) -> f32 {
        if self.right_column() {
            self.page_edges().0 - 6.
        } else {
            self.content_right() - 8.
        }
    }
    pub(crate) fn on_panel_divider(&self, x: f32, y: f32) -> bool {
        if self.panel_title().is_none()
            || self.field_open
            || self.settings_open
            || self.fullscreen_tab().is_some()
            || y < self.page_top()
        {
            return false;
        }
        let (l, r) = self.page_edges();
        let edge = if self.right_column() { l - 6. } else { r };
        (edge..edge + 6.).contains(&x)
    }
    pub(crate) unsafe fn choose_panel_site(&mut self, x: f32, y: f32) -> Result<()> {
        let sites = [
            ("Claude", "https://claude.ai/new"),
            ("ChatGPT", "https://chatgpt.com/"),
            ("Gemini", "https://gemini.google.com/app"),
            ("Perplexity", "https://www.perplexity.ai/"),
        ];
        let current = self
            .current()
            .and_then(|t| shield::host(&t.url).map(|_| t.url.clone()));
        let closing = self.panel_title().is_some();
        let options = sites
            .iter()
            .map(|(n, _)| *n)
            .chain(current.as_ref().map(|_| "Current page"))
            .chain(closing.then_some("Close side panel"));
        if let Some(i) = self.choose(x, y, options, "")? {
            if let Some((_, url)) = sites.get(i) {
                return self.toggle_panel_site((*url).into());
            }
            if i == sites.len() {
                if let Some(url) = current {
                    return self.toggle_panel_site(url);
                }
            }
            if closing {
                self.close_panel();
            }
        }
        Ok(())
    }
    pub(crate) unsafe fn toggle_panel_site(&mut self, url: String) -> Result<()> {
        if self
            .panel_site_url()
            .is_some_and(|current| shield::host(current) == shield::host(&url))
        {
            self.close_panel();
            return Ok(());
        }
        self.open_panel(url)
    }
    pub(crate) unsafe fn open_panel(&mut self, url: String) -> Result<()> {
        if shield::host(&url).is_some() {
            self.preferences.panel_site = Some(url.clone());
        }
        if let Some(id) = self.current().map(|t| t.id) {
            self.extension_panels.retain(|p| p.owner_tab != id);
        }
        if let Some(tab) = self.side_panel.as_mut() {
            tab.url = url;
            let id = tab.id;
            self.navigate_tab(id)?;
        } else {
            let env = self
                .env
                .as_ref()
                .ok_or_else(|| Error::new(E_FAIL, "The browser is starting."))?;
            let id = self.next_id;
            self.next_id += 1;
            browser::controller(
                self.hwnd,
                self.hwnd,
                id,
                env,
                self.spaces.store,
                self.private_folder.is_some(),
            )?;
            self.side_panel = Some(Tab::new(id, url, self.spaces.profile));
        }
        self.settings_open = false;
        self.field_open = false;
        let _ = ShowWindow(self.edit, SW_HIDE);
        self.layout();
        self.invalidate();
        Ok(())
    }
    pub(crate) unsafe fn close_panel(&mut self) {
        if let Some(id) = self.active_extension_panel().map(|p| p.id) {
            self.extension_panels.retain(|p| p.id != id);
        } else {
            self.side_panel = None;
        }
        self.layout();
        self.invalidate();
    }
}
