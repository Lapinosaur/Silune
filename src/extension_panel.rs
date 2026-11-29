use crate::*;
impl App {
    pub(crate) fn retire_closed_panels(&mut self) {
        let tabs = &self.tabs;
        let parked = &self.spaces.parked;
        self.extension_panels.retain(|p| {
            tabs.iter().any(|t| t.id == p.owner_tab)
                || parked
                    .values()
                    .any(|deck| deck.tabs.iter().any(|t| t.id == p.owner_tab))
        });
    }
    pub(crate) fn active_extension_panel(&self) -> Option<&extension_popup::Popup> {
        let id = self.current()?.id;
        self.extension_panels.iter().find(|p| {
            p.owner_tab == id && p.store == self.spaces.store && self.private_folder.is_none()
        })
    }
    pub(crate) fn panel_title(&self) -> Option<&str> {
        self.active_extension_panel()
            .map(|p| p.name.as_str())
            .or_else(|| self.side_panel.as_ref().map(|t| t.title.as_str()))
    }
    pub(crate) unsafe fn bind_extension_panel(&mut self, discovery: u64, path: &str) -> Result<()> {
        if self.popup.as_ref().is_none_or(|p| p.id != discovery) {
            return Ok(());
        }
        let panel = self.popup.take().unwrap();
        if self.private_folder.is_some()
            || panel.store != self.spaces.store
            || self.current().is_none_or(|t| t.id != panel.owner_tab)
            || !self
                .extensions
                .iter()
                .any(|e| e.id == panel.extension && e.enabled)
        {
            return Ok(());
        }
        let controller = panel
            .controller
            .as_ref()
            .ok_or_else(|| Error::from(E_POINTER))?;
        controller.SetIsVisible(false)?;
        controller.SetParentWindow(self.hwnd)?;
        controller.NotifyParentWindowPositionChanged()?;
        panel.bound.set(true);
        panel.navigate(path)?;
        self.extension_panels
            .retain(|p| p.owner_tab != panel.owner_tab);
        self.side_panel = None;
        self.extension_panels.push(panel);
        self.settings_open = false;
        self.field_open = false;
        let _ = ShowWindow(self.edit, SW_HIDE);
        self.layout();
        self.invalidate();
        Ok(())
    }
}
impl App {
    pub(crate) unsafe fn test_extension_panel(&mut self) -> Result<Option<bool>> {
        match self.smoke_step {
            1 => {
                let dir = smoke_file().with_file_name("panel-extension");
                std::fs::create_dir_all(&dir).and_then(|_|std::fs::write(dir.join("manifest.json"),r#"{"manifest_version":3,"version":"1","name":"Bound panel fixture","permissions":["sidePanel","storage"],"background":{"service_worker":"worker.js"},"side_panel":{"default_path":"panel.html"},"options_ui":{"page":"options.html","open_in_tab":true},"action":{}}"#))
                    .and_then(|_|std::fs::write(dir.join("options.html"),r#"<!doctype html><title>Extension preferences</title><script src="options.js"></script>"#))
                    .and_then(|_|std::fs::write(dir.join("options.js"),r#"chrome.storage.local.get("panel").then(({panel}) => {document.title = panel ? "Profile options ready" : "Wrong options profile"});"#))
                    .and_then(|_|std::fs::write(dir.join("panel.html"),r#"<!doctype html><title>Extension panel fixture</title><button>Mark</button><script src="panel.js"></script>"#))
                    .and_then(|_|std::fs::write(dir.join("panel.js"),r#"chrome.runtime.sendMessage("panel").then(v=>{document.body.dataset.api=JSON.stringify(v);document.title="Worker connected"});document.querySelector("button").onclick=()=>document.body.dataset.mark="retained";"#))
                    .and_then(|_|std::fs::write(dir.join("worker.js"),r#"chrome.runtime.onMessage.addListener((v,_,send)=>{if(v!=="panel")return false;(async()=>{await chrome.storage.local.set({panel:true});const api={hasSidePanel:!!chrome.sidePanel,hasOpen:typeof chrome.sidePanel?.open==="function"};try{api.tabCount=(await chrome.tabs.query({active:true,currentWindow:true})).length}catch{}try{api.options=await chrome.sidePanel.getOptions({})}catch{}send(api)})();return true});"#))
                    .map_err(|e|Error::new(E_FAIL,e.to_string()))?;
                self.add_extension(&dir.to_string_lossy())?;
                self.smoke_step = 2;
            }
            2 => {
                if let Some(i) = self
                    .extensions
                    .iter()
                    .position(|e| e.name == "Bound panel fixture")
                {
                    self.set_extension_pin(i, true)?;
                    self.reload_extension_pins()?;
                    let anchor = self
                        .pinned_extension_anchor(i)
                        .ok_or_else(|| Error::new(E_FAIL, "Missing pinned toolbar action"))?;
                    let profile = self.spaces.store;
                    self.spaces.store = profile + 1;
                    self.reload_extension_pins()?;
                    let isolated = self.pinned_extension_anchor(i).is_none();
                    self.spaces.store = profile;
                    self.reload_extension_pins()?;
                    self.smoke_results["pin_state_scoped_to_profile"] =
                        (isolated && self.pinned_extension_anchor(i).is_some()).into();
                    let px = anchor.0 + self.foot_width() / 2.;
                    let py = self.height - 26.;
                    let hit = self.hit(px, py);
                    self.smoke_results["pinned_toolbar_action_hit"] =
                        (hit == extensions::FIRST_PIN + i as i32).into();
                    self.click(px, py)?;
                    self.smoke_step = 3;
                }
            }
            3 => {
                let Some(panel) = self.active_extension_panel() else {
                    return Ok(None);
                };
                let ctrl = panel.controller.as_ref().unwrap();
                let web = ctrl.CoreWebView2()?;
                if browser::take_string(|v| web.DocumentTitle(v))? != "Worker connected" {
                    return Ok(None);
                }
                let mut shown = BOOL(0);
                ctrl.IsVisible(&mut shown)?;
                let mut bounds = RECT::default();
                ctrl.Bounds(&mut bounds)?;
                let area = self.bounds();
                self.smoke_results["extension_worker_and_own_page"] = (shown.as_bool()
                    && bounds.left > area.right
                    && browser::take_string(|v| web.Source(v))?.ends_with("/panel.html"))
                .into();
                web.ExecuteScript(w!("document.querySelector('button').click()"), None)?;
                self.add_tab(navigation::DEMO_URL.into())?;
                self.smoke_step = 4;
            }
            4 => {
                let Some(panel) = self.extension_panels.first() else {
                    return Ok(Some(false));
                };
                let ctrl = panel.controller.as_ref().unwrap();
                let mut shown = BOOL(0);
                ctrl.IsVisible(&mut shown)?;
                self.smoke_results["hidden_on_other_tab"] =
                    (!shown.as_bool() && self.active_extension_panel().is_none()).into();
                let owner = panel.owner_tab;
                let idx = self.tabs.iter().position(|t| t.id == owner).unwrap();
                self.action(Action::Select(idx))?;
                let ctrl = self
                    .active_extension_panel()
                    .unwrap()
                    .controller
                    .as_ref()
                    .unwrap()
                    .clone();
                ctrl.IsVisible(&mut shown)?;
                self.smoke_results["restored_on_owner"] = shown.as_bool().into();
                let code = w!("document.title='Mark '+document.body.dataset.mark+'|'+document.body.dataset.api");
                ctrl.CoreWebView2()?.ExecuteScript(code, None)?;
                self.smoke_step = 5;
            }
            5 => {
                let ctrl = self
                    .active_extension_panel()
                    .unwrap()
                    .controller
                    .as_ref()
                    .unwrap()
                    .clone();
                let title = browser::take_string(|v| ctrl.CoreWebView2()?.DocumentTitle(v))?;
                let Some(runtime) = title.strip_prefix("Mark retained|") else {
                    return Ok(None);
                };
                self.smoke_results["native_extension_api"] =
                    serde_json::from_str(runtime).unwrap_or_default();
                self.smoke_results["live_panel_state_preserved"] = true.into();
                let mut old = RECT::default();
                ctrl.Bounds(&mut old)?;
                let edge = self.bounds().right + 2;
                let y = ((self.page_top() + 60.) * self.scale) as i32;
                let point = |x: i32| LPARAM(((y as isize) << 16) | (x as u16 as isize));
                PostMessageW(Some(self.hwnd), WM_LBUTTONDOWN, WPARAM(1), point(edge))?;
                PostMessageW(Some(self.hwnd), WM_MOUSEMOVE, WPARAM(1), point(edge - 60))?;
                PostMessageW(Some(self.hwnd), WM_LBUTTONUP, WPARAM(0), point(edge - 60))?;
                self.smoke_results["original_panel_left"] = old.left.into();
                self.smoke_step = 6;
            }
            6 => {
                let ctrl = self
                    .active_extension_panel()
                    .unwrap()
                    .controller
                    .as_ref()
                    .unwrap()
                    .clone();
                let mut b = RECT::default();
                ctrl.Bounds(&mut b)?;
                self.smoke_results["native_divider_resizes_panel"] = (i64::from(b.left)
                    < self.smoke_results["original_panel_left"].as_i64().unwrap() - 20)
                    .into();
                self.save_session().map_err(spaces::database_error)?;
                let stored: f64 = self
                    .library
                    .query_row(
                        "SELECT json_extract(state,'$.panel_width') FROM session WHERE id=?",
                        [self.window_slot],
                        |r| r.get(0),
                    )
                    .map_err(spaces::database_error)?;
                self.smoke_results["panel_width_saved"] =
                    (stored == f64::from(self.preferences.panel_width) && stored > 380.).into();
                let i = self
                    .extensions
                    .iter()
                    .position(|e| e.name == "Bound panel fixture")
                    .unwrap();
                self.open_extension_popup(i)?;
                self.smoke_results["second_action_closes_panel"] =
                    self.active_extension_panel().is_none().into();
                self.open_extension_popup(i)?;
                self.smoke_step = 8;
            }
            8 if self.active_extension_panel().is_some() => {
                self.smoke_results["third_action_reopens_panel"] = true.into();
                let i = self
                    .extensions
                    .iter()
                    .position(|e| e.name == "Bound panel fixture")
                    .unwrap();
                self.show_extension_options(i)?;
                self.smoke_step = 9;
            }
            9 if self
                .current()
                .is_some_and(|t| t.title == "Profile options ready") =>
            {
                let i = self
                    .extensions
                    .iter()
                    .position(|e| e.name == "Bound panel fixture")
                    .unwrap();
                let tab = &self.tabs[self.active];
                self.smoke_results["options_tab_has_profile_storage_and_own_origin"] = (tab.url
                    == format!("chrome-extension://{}/options.html", self.extensions[i].id))
                .into();
                self.smoke_results["options_tab_id"] = tab.id.into();
                self.show_extension_options(i)?;
                self.smoke_step = 10;
            }
            10 if self.popup.is_none() => {
                self.smoke_results["options_reuses_its_foreground_tab"] =
                    (self.current().map(|t| t.id) == self.smoke_results["options_tab_id"].as_u64()
                        && self
                            .tabs
                            .iter()
                            .filter(|t| t.extension_origin.is_some())
                            .count()
                            == 1)
                        .into();
                let i = self
                    .extensions
                    .iter()
                    .position(|e| e.name == "Bound panel fixture")
                    .unwrap();
                self.enable_extension(i, false)?;
                self.smoke_step = 7;
            }
            7 => {
                if !self.extension_panels.is_empty() {
                    return Ok(None);
                }
                self.smoke_results["disabled_extension_retires_panel"] = true.into();
                return Ok(Some(
                    [
                        "pin_state_scoped_to_profile",
                        "pinned_toolbar_action_hit",
                        "options_tab_has_profile_storage_and_own_origin",
                        "options_reuses_its_foreground_tab",
                        "extension_worker_and_own_page",
                        "hidden_on_other_tab",
                        "restored_on_owner",
                        "live_panel_state_preserved",
                        "native_divider_resizes_panel",
                        "disabled_extension_retires_panel",
                        "panel_width_saved",
                        "second_action_closes_panel",
                        "third_action_reopens_panel",
                    ]
                    .iter()
                    .all(|k| self.smoke_results[*k] == true),
                ));
            }
            _ => {}
        }
        Ok(None)
    }
}
