use crate::*;
impl App {
    unsafe fn check_settings(&mut self) -> Result<bool> {
        let original = self.current().map(|tab| tab.id);
        let count = self.tabs.len();
        for cancel in [
            Action::HideEdit,
            Action::Close,
            Action::Navigate(String::new()),
        ] {
            self.request_tab(navigation::HOME.into())?;
            self.request_tab(navigation::HOME.into())?;
            if !self.new_tab_draft() || self.tabs.len() != count {
                return Err(Error::new(
                    E_FAIL,
                    "New tab created a page before submission",
                ));
            }
            self.action(cancel)?;
            if self.field_open
                || self.tabs.len() != count
                || self.current().map(|tab| tab.id) != original
            {
                return Err(Error::new(
                    E_FAIL,
                    "Cancelling a new tab changed the workspace",
                ));
            }
        }
        self.smoke_results["new_tab_draft_cancel_pass"] = true.into();
        self.verify_launcher_recording()?;
        self.verify_custom_engine()?;
        self.verify_language_pack()?;
        self.check_disclosures()?;
        for item in release_notes::Highlight::CURRENT {
            self.open_settings_page(Page::WhatsNew)?;
            let row = self
                .visible_settings()
                .iter()
                .position(|s| *s == setting_controls::Setting::Highlight(item))
                .ok_or_else(|| Error::from(E_FAIL))?;
            self.settings_focus = 4000 + row as i32;
            self.settings_key(0x0d, false)?;
            if self.settings_page == Page::WhatsNew || self.settings_focus < 4000 {
                return Err(Error::new(E_FAIL, "Highlight destination was not focused"));
            }
        }
        self.smoke_results["release_highlights_keyboard_destinations_pass"] = true.into();
        self.open_settings_page(Page::General)?;
        let side = self.verify_docked_columns()?;
        self.smoke_results["right_column_and_layout_pass"] = side.into();
        self.probe_page_appearance()?;
        let effects = self.verify_column_effects()?;
        self.smoke_results["column_effects_runtime_pass"] = effects.into();
        let lines = self.verify_chrome_lines()? && effects;
        self.smoke_results["bookmark_address_layout_pass"] = lines.into();
        let visual = self.verify_visual_controls()?;
        self.smoke_results["visual_settings_runtime_pass"] = visual.into();
        self.save_tile("https://home-fixture.aeris.test/path", "Test site")?;
        let tile = self
            .home_tiles
            .iter()
            .find(|t| t.title == "Test site")
            .unwrap()
            .id;
        self.edit_tile(tile, true, "Reading list")?;
        let home = library::tile_links(&self.library, self.spaces.profile)
            .map_err(spaces::database_error)?;
        self.smoke_results["home_tiles_pass"] = (home.contains("Reading list")
            && home.contains("home-fixture.aeris.test/path")
            && self.save_tile("javascript:alert(1)", "Invalid").is_err())
        .into();
        let x = self.left() + 240.;
        let y = 166.;
        let folder = self.download_folder()?;
        self.reveal_settings_control(Page::Passwords, setting_controls::Setting::SavePasswords)?;
        let row = self
            .visible_settings()
            .iter()
            .position(|s| *s == setting_controls::Setting::SavePasswords)
            .ok_or_else(|| Error::new(E_FAIL, "Missing password save control"))?;
        let bounds = self.settings_card().row(row);
        let password_y = (bounds.top + bounds.bottom) * 0.5;
        self.click(x, password_y)?;
        self.set_contact_fill(self.spaces.profile, true)?;
        let settings = self
            .current()
            .unwrap()
            .web
            .as_ref()
            .unwrap()
            .Settings()?
            .cast::<ICoreWebView2Settings4>()?;
        let (mut save, mut forms) = (BOOL(0), BOOL(0));
        settings.IsPasswordAutosaveEnabled(&mut save)?;
        settings.IsGeneralAutofillEnabled(&mut forms)?;
        self.click(x, password_y)?;
        self.set_contact_fill(self.spaces.profile, false)?;
        self.open_settings_page(Page::Spaces)?;
        let previews = self
            .visible_settings()
            .iter()
            .position(|setting| *setting == setting_controls::Setting::Previews)
            .ok_or_else(|| Error::new(E_FAIL, "Missing tab preview control"))?;
        self.settings_focus = 4000 + previews as i32;
        self.reveal_setting();
        let preview_row = self
            .settings_card()
            .row(previews - self.settings_slice().start);
        let preview_y = (preview_row.top + preview_row.bottom) * 0.5;
        let original_previews = self.preferences.hide_pin_previews;
        self.click(x, preview_y)?;
        let toggled = self.preferences.hide_pin_previews != original_previews;
        self.click(x, preview_y)?;
        let disabled = toggled && self.preferences.hide_pin_previews == original_previews;
        self.settings_page = Page::Keyboard;
        self.expanded_groups
            .push(setting_controls::SettingsGroup::Mouse);
        let pos = self
            .visible_settings()
            .iter()
            .position(|s| *s == setting_controls::Setting::SmoothWheel)
            .unwrap();
        self.settings_focus = 4000 + pos as i32;
        self.reveal_setting();
        let row = self.settings_card().row(pos - self.settings_slice().start);
        let wheel_y = (row.top + row.bottom) / 2.;
        self.click(x, wheel_y)?;
        self.save_session()
            .map_err(|e| Error::new(E_FAIL, e.to_string()))?;
        let scroll = self.stored_scroll_disabled()?;
        self.click(x, wheel_y)?;
        self.settings_offset = 0;
        self.reveal_settings_control(Page::Appearance, setting_controls::Setting::LiquidTabs)?;
        let original_plain = self.preferences.plain_tabs;
        let lens_row = self
            .visible_settings()
            .iter()
            .position(|setting| *setting == setting_controls::Setting::LiquidTabs)
            .ok_or_else(|| Error::new(E_FAIL, "Missing Liquid Glass tab control"))?;
        let bounds = self.settings_card().row(lens_row);
        let center = (bounds.top + bounds.bottom) * 0.5;
        self.click(x, center)?;
        let glass = self.preferences.plain_tabs != original_plain;
        self.click(x, center)?;
        let original_colour = self.spaces.colour;
        let original_grain = self.preferences.glass_grain;
        self.preferences.glass_grain = 80;
        for i in 0..spaces::GRADIENTS.len() {
            self.spaces.colour = spaces::COLOURS.len() + i;
            self.paint()?;
        }
        self.spaces.colour = original_colour;
        self.save_session().map_err(spaces::database_error)?;
        let persisted: u8 = self
            .library
            .query_row(
                "SELECT json_extract(state,'$.glass_grain') FROM session WHERE id=?",
                [self.window_slot],
                |r| r.get(0),
            )
            .map_err(spaces::database_error)?;
        self.preferences.glass_grain = original_grain;
        let glass_ground = self.hit(x, y + 4. * 48.) == 4004 && persisted == 80;
        self.smoke_results["space_gradient_and_grain_pass"] = glass_ground.into();
        let default_density = self.preferences.density;
        let mut density_ok = true;
        for density in components::Density::ALL {
            self.preferences.density = density;
            let card = self.settings_card();
            for i in 0..self.visible_settings().len() {
                self.settings_focus = 4000 + i as i32;
                self.reveal_setting();
                let r = card.row(i - self.settings_slice().start);
                density_ok &= self.hit(r.left + 2., r.bottom - 1.) == 4000 + i as i32;
            }
            self.save_session().map_err(spaces::database_error)?;
            let persisted: String = self
                .library
                .query_row(
                    "SELECT json_extract(state,'$.control_density') FROM session WHERE id=?",
                    [self.window_slot],
                    |row| row.get(0),
                )
                .map_err(spaces::database_error)?;
            density_ok &= persisted == density.label();
        }
        self.preferences.density = default_density;
        self.open_settings_page(Page::Keyboard)?;
        self.settings_key(0x27, false)?;
        let entered_settings = self.settings_focus == 4000;
        self.reveal_settings_control(Page::Keyboard, setting_controls::Setting::Predictions)?;
        let prediction_focus = self.settings_focus;
        let before = self.predict_history;
        self.settings_key(0x20, false)?;
        let keyboard_toggled = self.predict_history != before;
        self.settings_key(0x0d, false)?;
        self.settings_key(0x09, false)?;
        let forward = self.settings_focus == prediction_focus + 1;
        self.settings_key(0x09, true)?;
        let back = self.settings_focus == prediction_focus;
        self.open_settings_page(Page::Extensions)?;
        let extensions = self.visible_settings();
        let installed = extensions
            .iter()
            .position(|s| *s == setting_controls::Setting::Installed)
            .ok_or_else(|| Error::new(E_FAIL, "Missing installed extensions control"))?;
        let before_disabled = extensions[..installed]
            .iter()
            .rposition(|s| s.enabled(self))
            .ok_or_else(|| {
                Error::new(
                    E_FAIL,
                    "Missing enabled control before installed extensions",
                )
            })?;
        let after_disabled = extensions
            .iter()
            .enumerate()
            .skip(installed + 1)
            .find(|(_, s)| s.enabled(self))
            .map(|(i, _)| i)
            .ok_or_else(|| {
                Error::new(E_FAIL, "Missing enabled control after installed extensions")
            })?;
        let unavailable = self.control_state(4000 + installed as i32).disabled;
        self.settings_focus = 4000 + before_disabled as i32;
        self.settings_key(0x28, false)?;
        let skipped = self.settings_focus == 4000 + after_disabled as i32;
        self.open_settings_page(Page::Appearance)?;
        let controls_ok = entered_settings
            && density_ok
            && keyboard_toggled
            && self.predict_history == before
            && forward
            && back
            && unavailable
            && skipped;
        self.smoke_results["settings_keyboard_and_density_pass"] = controls_ok.into();
        let mut before = RECT::default();
        GetWindowRect(self.hwnd, &mut before)?;
        self.action(Action::Fullscreen)?;
        let mut monitor = MONITORINFO {
            cbSize: size_of::<MONITORINFO>() as u32,
            ..Default::default()
        };
        GetMonitorInfoW(
            MonitorFromWindow(self.hwnd, MONITOR_DEFAULTTONEAREST),
            &mut monitor,
        )
        .ok()?;
        let mut actual = RECT::default();
        GetWindowRect(self.hwnd, &mut actual)?;
        let covers = actual == monitor.rcMonitor;
        self.action(Action::Fullscreen)?;
        GetWindowRect(self.hwnd, &mut actual)?;
        let fullscreen_ok = covers && actual == before && self.presentation.is_none();
        self.smoke_results["fullscreen_window_restore_pass"] = fullscreen_ok.into();
        // A tiny local BMP exercises the same WIC import and storage path as the file picker.
        let mut bmp = vec![0u8; 58];
        bmp[0..2].copy_from_slice(b"BM");
        bmp[2] = 58;
        bmp[10] = 54;
        bmp[14] = 40;
        bmp[18] = 1;
        bmp[22] = 1;
        bmp[26] = 1;
        bmp[28] = 24;
        bmp[54] = 255;
        let file = smoke_file().with_file_name("wallpaper.bmp");
        std::fs::write(&file, bmp).map_err(|e| Error::new(E_FAIL, e.to_string()))?;
        self.import_wallpaper(PCWSTR(wide(&file.to_string_lossy()).as_ptr()))?;
        self.wallpaper = None;
        self.restore_wallpaper()?;
        let picture = self.wallpaper.is_some();
        Ok(lines
            && visual
            && !folder.is_empty()
            && save.as_bool()
            && forms.as_bool()
            && disabled
            && scroll
            && glass
            && controls_ok
            && glass_ground
            && fullscreen_ok
            && picture)
    }
    unsafe fn cookie_probe(&self, expected: bool) -> Result<()> {
        let manager = self
            .current()
            .unwrap()
            .web
            .as_ref()
            .unwrap()
            .cast::<ICoreWebView2_2>()?
            .CookieManager()?;
        let hwnd = self.hwnd;
        manager.GetCookies(
            w!("https://cookie.aeris.test/"),
            &webview2_com::GetCookiesCompletedHandler::create(Box::new(move |status, list| {
                let found = (|| -> Result<bool> {
                    status?;
                    let list = list.ok_or_else(|| Error::from(E_FAIL))?;
                    let mut count = 0;
                    list.Count(&mut count)?;
                    for i in 0..count {
                        let c = list.GetValueAtIndex(i)?;
                        if browser::take_string(|p| c.Name(p))? == "space-fixture"
                            && browser::take_string(|p| c.Value(p))? == "personal"
                        {
                            return Ok(true);
                        }
                    }
                    Ok(false)
                })();
                emit(hwnd, Event::CookieProbe(found.is_ok_and(|v| v == expected)));
                Ok(())
            })),
        )
    }
    pub(crate) unsafe fn smoke_hosts(web: &ICoreWebView2) -> Result<()> {
        let dir = smoke_file().with_file_name("fixture-sites");
        std::fs::create_dir_all(&dir).and_then(|_|std::fs::write(dir.join("index.html"),"<!doctype html><html lang=en><title>Extension access fixture</title><link rel=icon href=/mark.svg><p id=site-copy>Site access test</p><button id=hide-sample style='position:fixed;left:24px;top:48px;width:140px;height:32px'>Sponsor card</button>")).and_then(|_|std::fs::write(dir.join("mark.svg"),r##"<svg xmlns="http://www.w3.org/2000/svg" width="32" height="32"><rect width="32" height="32" fill="#176f52"/></svg>"##)).map_err(|e|Error::new(E_FAIL,e.to_string()))?;
        let dir = wide(&dir.to_string_lossy());
        for host in [w!("allowed.aeris.test"), w!("denied.aeris.test")] {
            web.cast::<ICoreWebView2_3>()?
                .SetVirtualHostNameToFolderMapping(
                    host,
                    PCWSTR(dir.as_ptr()),
                    COREWEBVIEW2_HOST_RESOURCE_ACCESS_KIND_DENY,
                )?;
        }
        Ok(())
    }
    fn write_site_fixture() -> Result<()> {
        let folder = smoke_file().with_file_name("site-extension");
        let manifest = serde_json::json!({
            "manifest_version":3,"name":"Site fixture","version":"1",
            "background":{"service_worker":"worker.js"},
            "host_permissions":["https://*.aeris.test/*"],
            "optional_host_permissions":["http://*.aeris.test/*"],
            "optional_permissions":["storage"],
            "action":{"default_popup":"popup.html"},
            "content_scripts":[{"matches":["https://*.aeris.test/*"],"js":["mark.js"],"run_at":"document_end"}],
        });
        let worker = r#"
chrome.runtime.onMessage.addListener((origin,sender,reply)=>{
    const peer = origin.includes('//allowed.') ? 'https://denied.aeris.test' : 'https://allowed.aeris.test';
    const optional = origin.replace('https:', 'http:') + '/*';
    const declared = chrome.runtime.getManifest().optional_host_permissions;
    Promise.all([
        chrome.permissions.contains({origins:[origin+'/*']}),
        chrome.permissions.contains({origins:[peer+'/*']}),
        chrome.permissions.contains({origins:[optional]}),
        chrome.permissions.contains({permissions:['storage']})
    ]).then(([site,otherSite,optionalGranted,storage])=>reply({
        site, otherSite, optionalGranted, storage, declared,
        pass:site && !optionalGranted && !storage && declared.length === 1 &&
        (declared[0] === 'http://*.aeris.test/*' ? otherSite : !otherSite && declared[0] === optional)
    }));
    return true;
});
"#;
        std::fs::create_dir_all(&folder)
                    .and_then(|_|std::fs::write(folder.join("manifest.json"),manifest.to_string()))
                    .and_then(|_|std::fs::write(folder.join("popup.html"),"<!doctype html><button>Check site access</button><script src='popup.js'></script>"))
                    .and_then(|_|std::fs::write(folder.join("popup.js"),"document.querySelector('button').onclick=async()=>{try{document.body.dataset.result=await chrome.permissions.request({origins:['http://denied.aeris.test/*']})?'granted':'denied'}catch{document.body.dataset.result='denied'}}"))
                    .and_then(|_|std::fs::write(folder.join("mark.js"),"chrome.runtime.sendMessage(location.origin).then(report => { document.documentElement.dataset.worker=JSON.stringify(report); if(report.pass) document.documentElement.dataset.fixture='yes'; })"))
                    .and_then(|_|std::fs::write(folder.join("worker.js"),worker))
                    .map_err(|e|Error::new(E_FAIL,e.to_string()))?;
        Ok(())
    }
    unsafe fn check_site(&self, allowed: bool, expected: bool) -> Result<()> {
        let host = if allowed {
            "allowed.aeris.test"
        } else {
            "denied.aeris.test"
        };
        let code = wide(&format!("location.hostname === '{host}' && document.title === 'Extension access fixture' && ({expected} && document.documentElement.dataset.worker === undefined ? null : (document.documentElement.dataset.fixture === 'yes') === {expected})"));
        let hwnd = self.hwnd;
        self.current().unwrap().web.as_ref().unwrap().ExecuteScript(
            PCWSTR(code.as_ptr()),
            &ExecuteScriptCompletedHandler::create(Box::new(move |r, data| {
                let observed = if r.is_ok() && data == "null" {
                    None
                } else {
                    Some(r.is_ok() && data == "true")
                };
                emit(hwnd, Event::SiteProbe(observed));
                Ok(())
            })),
        )
    }
    pub(crate) unsafe fn smoke_tick(&mut self) {
        if self.smoke.is_none() {
            return;
        }
        if self.started.elapsed().as_secs()
            > if std::env::var_os("AERIS_SMOKE_WEB_STORE").is_some() {
                120
            } else {
                55
            }
        {
            self.finish_smoke(
                false,
                &format!("Timeout at step {}: {}", self.smoke_step, self.status),
            );
            return;
        }
        if std::mem::take(&mut self.smoke_site_pending) {
            if self.check_site(self.smoke_step == 41, true).is_err() {
                self.finish_smoke(false, "Could not read the site's extension worker result");
            }
            return;
        }
        if std::env::var_os("AERIS_SMOKE_TAB_CYCLE").is_some() {
            match self.verify_cycle_gesture() {
                Ok(Some(pass)) => self.finish_smoke(pass, "Tab switcher gestures and card targets"),
                Err(error) => self.finish_smoke(false, &error.to_string()),
                Ok(None) => {}
            }
            return;
        }
        if let Ok(base) = std::env::var("AERIS_SMOKE_PANEL_LINE") {
            match self.test_panel_line(&base) {
                Ok(Some(pass)) => self.finish_smoke(pass, "Website panel navigation"),
                Err(e) => self.finish_smoke(false, &e.to_string()),
                Ok(None) => {}
            }
            return;
        }
        if std::env::var_os("AERIS_SMOKE_CHROME_BUTTONS").is_some() {
            if self.current().is_some_and(|tab| tab.web.is_some()) {
                match self
                    .check_disclosures()
                    .and_then(|()| self.verify_column_effects())
                {
                    Ok(done) => {
                        self.finish_smoke(done, "Settings groups and chrome button placement")
                    }
                    Err(error) => self.finish_smoke(false, &error.to_string()),
                }
            }
            return;
        }
        if std::env::var_os("AERIS_SMOKE_HOME_GRID").is_some() {
            match self.check_home_grid() {
                Ok(Some(done)) => self.finish_smoke(done, "Home bookmarks and site tiles"),
                Ok(None) => {}
                Err(error) => self.finish_smoke(false, &error.to_string()),
            }
            return;
        }
        if std::env::var_os("AERIS_SMOKE_DOWNLOAD_PANEL").is_some() {
            match self.test_download_panel() {
                Ok(Some(pass)) => self.finish_smoke(pass, "Download destinations"),
                Err(e) => self.finish_smoke(false, &e.to_string()),
                Ok(None) => {}
            }
            return;
        }
        if std::env::var_os("AERIS_SMOKE_EXTENSION_PANEL").is_some() {
            match self.test_extension_panel() {
                Ok(Some(pass)) => self.finish_smoke(pass, "Tab-bound extension panel"),
                Err(error) => self.finish_smoke(false, &error.to_string()),
                Ok(None) => {}
            }
            return;
        }
        if std::env::var_os("AERIS_SMOKE_EXTENSION_SITES").is_some() {
            if self.smoke_step == 1 {
                if let Err(e) = Self::write_site_fixture() {
                    self.finish_smoke(false, &e.to_string());
                    return;
                }
                self.smoke_step = 36;
            }
            if self.smoke_step == 37 {
                if let Some(id) = self
                    .extensions
                    .iter()
                    .find(|e| e.name == "Site fixture (allowed.aeris.test)")
                    .map(|e| e.id.clone())
                {
                    if let Err(e) = self.update_sites(&id, site_access::ALL_REQUESTED) {
                        self.finish_smoke(false, &e.to_string());
                        return;
                    }
                    self.smoke_step = 230;
                }
                return;
            }
            if self.smoke_step == 234 {
                if self
                    .extensions
                    .iter()
                    .any(|e| e.name == "Site fixture (*.aeris.test)")
                {
                    if let Err(error) = self.add_tab("https://allowed.aeris.test/index.html".into())
                    {
                        self.finish_smoke(false, &error.to_string());
                        return;
                    }
                    self.smoke_step = 231;
                }
                return;
            }
            if self.smoke_step == 233
                && self
                    .smoke_results
                    .get("wildcard_extension_sites_pass")
                    .is_none()
            {
                let Some(id) = self
                    .extensions
                    .iter()
                    .find(|e| e.name == "Site fixture")
                    .map(|e| e.id.clone())
                else {
                    return;
                };
                let previous = self.library.query_row(
                    "SELECT remembered_sites FROM extension_access WHERE profile=? AND id=?",
                    rusqlite::params![self.spaces.store, id],
                    |r| r.get::<_, String>(0),
                );
                let remembered = previous.as_deref() == Ok("allowed.aeris.test");
                self.smoke_results["previous_extension_sites_remembered_pass"] = remembered.into();
                if let Err(error) = self.update_sites(&id, "https://*.aeris.test:443/example") {
                    self.finish_smoke(false, &error.to_string());
                    return;
                }
                self.smoke_step = 234;
                return;
            }
            if self.smoke_step == 233 {
                let pass = self.smoke_results["all_requested_extension_sites_pass"] == true
                    && self.smoke_results["wildcard_extension_sites_pass"] == true
                    && self.smoke_results["previous_extension_sites_remembered_pass"] == true;
                self.finish_smoke(
                    pass,
                    if pass {
                        "Service worker confirmed requested and optional site access"
                    } else {
                        "Service worker permission check failed"
                    },
                );
                return;
            }
        }
        if self.smoke_step == 1 {
            if let Some(web) = self.current().and_then(|t| t.web.as_ref()) {
                let hwnd = self.hwnd;
                let _ = web.ExecuteScript(
                    w!("JSON.parse(JSON.stringify(window.__aerisProbe || {}))"),
                    &ExecuteScriptCompletedHandler::create(Box::new(move |result, json| {
                        result?;
                        emit(hwnd, Event::Probe(json));
                        Ok(())
                    })),
                );
            }
        } else if (250..=255).contains(&self.smoke_step) {
            if let Err(e) = self.verify_navigation_menu() {
                self.finish_smoke(false, &e.to_string());
            }
        } else if (246..=249).contains(&self.smoke_step) || (174..=180).contains(&self.smoke_step) {
            if let Err(e) = self.verify_native_sleep() {
                self.finish_smoke(false, &e.to_string());
            }
        } else if (240..=245).contains(&self.smoke_step) {
            if let Err(e) = self.test_settings_search() {
                self.finish_smoke(false, &e.to_string());
            }
        } else if (220..=228).contains(&self.smoke_step) {
            if let Err(e) = self.test_find_panel() {
                self.finish_smoke(false, &e.to_string());
            }
        } else if self.smoke_step == 2
            && self.tabs.len() == 2
            && self
                .tabs
                .iter()
                .all(|t| t.web.is_some() && t.progress.ready)
        {
            let _ = self.action(Action::Select(0));
            if self.smoke_results["pin_folders_native_pass"] != true {
                if let Err(e) = self.verify_pin_rows() {
                    self.finish_smoke(false, &e.to_string());
                }
                return;
            }
            if self.smoke_results["native_history_entry_picker_pass"] != true {
                self.smoke_step = 250;
                return;
            }
            if self.smoke_results["idle_webview_suspends_and_resumes_pass"] != true {
                self.smoke_step = 246;
                return;
            }
            if self.smoke_results["find_panel_pass"] != true {
                self.smoke_step = 220;
                return;
            }
            if self.smoke_results["settings_search_native_pass"] != true {
                self.smoke_step = 240;
                return;
            }
            let fields = (|| -> Result<(bool, bool)> {
                library::save(
                    &self.library,
                    self.spaces.profile,
                    library::HIST,
                    "http://local-completion.test/original",
                    "Local",
                )
                .map_err(spaces::database_error)?;
                self.action(Action::Address)?;
                SetWindowTextW(self.edit, w!("local-comp"))?;
                SendMessageW(self.edit, EM_SETSEL, Some(WPARAM(10)), Some(LPARAM(10)));
                self.field_changed(true, "local-comp".into())?;
                let completion = omnibox::field_text(self.edit) == "local-completion.test/original"
                    && self
                        .completed_address
                        .as_ref()
                        .is_some_and(|(_, url)| url.starts_with("http://"));
                self.action(Action::SwitchTabs)?;
                SetWindowTextW(self.edit, w!("Scroll test"))?;
                self.field_changed(false, "Scroll test".into())?;
                let filtered = self.switcher_rows() == [0];
                self.action(Action::Navigate("Scroll test".into()))?;
                Ok((completion, filtered && self.active == 0 && !self.field_open))
            })()
            .unwrap_or_default();
            self.smoke_results["history_completion_pass"] = fields.0.into();
            self.smoke_results["switcher_search_pass"] = fields.1.into();
            let mut sleeping = Tab::new(0, "https://www.apple.com/mac-studio".into(), 1);
            sleeping.title = "Mac Studio".into();
            self.smoke_results["sleeping_tab_monogram_pass"] =
                (sleeping.monogram() == "A" && sleeping.controller.is_none()).into();
            self.smoke_results["appearance_defaults_pass"] = (self.preferences.material == 2
                && self.preferences.plain_tabs
                && self.preferences.glass_clear == 2
                && self.preferences.glass_grain == 20)
                .into();
            let original_plain = self.preferences.plain_tabs;
            self.preferences.plain_tabs = false;
            let lens_ok = self.paint().is_ok();
            self.preferences.plain_tabs = original_plain;
            self.smoke_results["glass_lens_draw_pass"] = lens_ok.into();
            self.effects.lens.clear();
            let mut first = BOOL(0);
            let mut second = BOOL(1);
            if let Some(c) = &self.tabs[0].controller {
                let _ = c.IsVisible(&mut first);
            }
            if let Some(c) = &self.tabs[1].controller {
                let _ = c.IsVisible(&mut second);
            }
            let visibility = first.as_bool() && !second.as_bool();
            let _ = self.action(Action::Split);
            let mut left = RECT::default();
            let mut right = RECT::default();
            let mut visible = BOOL(0);
            let split_ok = self.tabs[0]
                .controller
                .as_ref()
                .is_some_and(|c| c.Bounds(&mut left).is_ok())
                && self.tabs[1].controller.as_ref().is_some_and(|c| {
                    c.Bounds(&mut right).is_ok() && c.IsVisible(&mut visible).is_ok()
                })
                && visible.as_bool()
                && right.left > left.right
                && right.right > right.left
                && left.right > 0;
            self.smoke_results["cosmetic_pass"] = self.smoke_results["scroll"]["ad_hidden"].clone();
            self.smoke_results["split_pane_controls_pass"] =
                self.probe_pane_controls().unwrap_or(false).into();
            self.smoke_results["split_pass"] = split_ok.into();
            let _ = self.action(Action::Split);
            let _ = self.verify_media_chrome();
            let id = self.tabs[1].id;
            let _ = self.close_tab(id);
            self.smoke_results["tabs_pass"] = serde_json::json!(visibility && self.tabs.len() == 1);
            let original_material = self.preferences.material;
            let _ = self.action(Action::Material);
            let _ = self.action(Action::Material);
            let _ = self.action(Action::Material);
            self.smoke_results["materials_cycle_pass"] =
                serde_json::json!(self.preferences.material == original_material);
            let _ = self.action(Action::Settings);
            let settings_ok = self.check_settings().unwrap_or_else(|e| {
                self.smoke_results["settings_error"] = e.to_string().into();
                false
            });
            self.smoke_results["settings_controls_pass"] = settings_ok.into();
            let settings_hides_page = !IsWindowVisible(self.host).as_bool();
            let _ = self.action(Action::Settings);
            let previous_theme = self.preferences.dark;
            let _ = self.set_dark_appearance(!self.preferences.dark);
            let theme_changed = self.preferences.dark != previous_theme;
            let _ = self.set_dark_appearance(!self.preferences.dark);
            let _ = self.action(Action::Orientation);
            let horizontal =
                self.preferences.horizontal && self.bounds().top == (52. * self.scale) as i32;
            let _ = self.action(Action::Orientation);
            let _ = self.action(Action::Pin);
            let pin = self.current().is_some_and(|t| t.pinned);
            self.smoke_results["ui_pass"] =
                serde_json::json!(settings_hides_page && theme_changed && horizontal && pin);
            let download_ok =
                std::fs::read(smoke_file()).is_ok_and(|bytes| bytes == b"Aeris download fixture");
            self.smoke_results["download_file_pass"] = download_ok.into();
            if self.toggle_floating_downloads().is_err() {
                self.finish_smoke(false, "download dialog failed to open");
                return;
            }
            self.smoke_step = 3;
        } else if self.smoke_step == 3 {
            let dialog_ok = self
                .current()
                .and_then(|t| t.web.as_ref())
                .and_then(|web| web.cast::<ICoreWebView2_9>().ok())
                .is_some_and(|view| {
                    let mut open = BOOL(0);
                    view.IsDefaultDownloadDialogOpen(&mut open).is_ok() && open.as_bool()
                });
            if !dialog_ok || self.current().is_none_or(|t| t.picture.is_none()) {
                return;
            }
            self.smoke_results["download_dialog_pass"] = true.into();
            let pin = self.current().unwrap();
            let id = pin.id;
            let picture_ok = (|| -> Result<bool> {
                let bitmap = pin.picture.as_ref().unwrap();
                let (mut w, mut h) = (0, 0);
                bitmap.GetSize(&mut w, &mut h)?;
                let mut pixels = vec![0; (w * h * 4) as usize];
                bitmap.CopyPixels(std::ptr::null(), 4 * w, &mut pixels)?;
                Ok(w <= 520 && h <= 322 && pixels.chunks_exact(4).any(|p| p[..3] != pixels[..3]))
            })()
            .unwrap_or(false);
            self.smoke_results["glance_thumbnail_pass"] = picture_ok.into();
            self.preferences.background = home::IMAGE;
            if self.add_tab(navigation::HOME.into()).is_err() {
                self.finish_smoke(false, "Could not open preview test tab");
                return;
            }
            self.smoke_results["preview_pin"] = id.into();
            self.smoke_step = 4;
        } else if self.smoke_step == 4 && self.current().is_some_and(|t| t.progress.ready) {
            self.glance = self.smoke_results["preview_pin"].as_u64();
            let focus = GetFocus();
            let card_ok =
                self.refresh_glance().is_ok() && self.glance_visible() && GetFocus() == focus;
            if card_ok {
                if let Err(e) = self.check_glance_privacy_and_sleep() {
                    self.finish_smoke(false, &e.to_string());
                    return;
                }
            }
            self.hide_glance();
            self.smoke_results["glance_card_draw_pass"] =
                (card_ok && !self.glance_visible()).into();
            let web = self.current().unwrap().web.as_ref().unwrap();
            let hwnd = self.hwnd;
            let probe=web.ExecuteScript(w!("getComputedStyle(document.documentElement).backgroundImage.startsWith('url(\"data:image/jpeg;base64,')"),&ExecuteScriptCompletedHandler::create(Box::new(move |result,value|{
                emit(hwnd,Event::WallpaperProbe(result.is_ok() && value=="true"));
                Ok(())
            })));
            if probe.is_err() {
                self.finish_smoke(false, "Home image probe failed");
                return;
            }
            self.smoke_step = 5;
        } else if self.smoke_step == 6 {
            let folder = smoke_file().with_file_name("fixture-extension");
            let installed = (|| -> Result<()> {
                std::fs::create_dir_all(&folder)
                    .and_then(|_| std::fs::write(folder.join("manifest.json"),r#"{"manifest_version":3,"version":"1.0","name":"Aeris smoke fixture","optional_permissions":["storage"],"action":{"default_popup":"popup.html"}}"#))
                    .and_then(|_|std::fs::write(folder.join("popup.html"),"<!doctype html><title>Extension popup fixture</title><button>Save</button><script src='popup.js'></script>"))
                    .and_then(|_|std::fs::write(folder.join("popup.js"),"document.querySelector('button').onclick=async()=>{if(!await chrome.permissions.request({permissions:['storage']}))return;await chrome.storage.local.set({sample:'stored'});document.body.dataset.result=(await chrome.storage.local.get('sample')).sample}"))
                    .map_err(|e|Error::new(E_FAIL,e.to_string()))?;
                self.add_extension(&folder.to_string_lossy())
            })();
            if installed.is_err() {
                self.finish_smoke(false, "Extension fixture could not start");
                return;
            }
            self.smoke_step = 7;
        } else if self.smoke_step == 7
            && self
                .extensions
                .iter()
                .any(|e| e.name == "Aeris smoke fixture" && e.enabled)
        {
            let index = self
                .extensions
                .iter()
                .position(|e| e.name == "Aeris smoke fixture")
                .unwrap();
            if let Err(e) = self.open_extension_popup(index) {
                self.finish_smoke(false, &e.to_string());
                return;
            }
            self.smoke_step = 70;
        } else if self.smoke_step == 70 || self.smoke_step == 74 {
            if let Err(e) = self.click_popup_fixture() {
                self.finish_smoke(false, &e.to_string());
            }
        } else if self.smoke_step == 71 || self.smoke_step == 75 {
            if let Err(e) = self.read_popup_fixture() {
                self.finish_smoke(false, &e.to_string());
            }
        } else if self.smoke_step == 72 {
            let popup_hwnd = self.popup.as_ref().unwrap().hwnd;
            let visible = IsWindowVisible(popup_hwnd).as_bool();
            self.popup.take();
            self.smoke_results["extension_popup_pass"] =
                (visible && !IsWindow(Some(popup_hwnd)).as_bool()).into();
            let index = self
                .extensions
                .iter()
                .position(|e| e.name == "Aeris smoke fixture")
                .unwrap();
            if self.enable_extension(index, false).is_err() {
                self.finish_smoke(false, "Extension toggle failed");
                return;
            }
            self.smoke_step = 8;
        } else if self.smoke_step == 8
            && self
                .extensions
                .iter()
                .any(|e| e.name == "Aeris smoke fixture" && !e.enabled)
        {
            let index = self
                .extensions
                .iter()
                .position(|e| e.name == "Aeris smoke fixture")
                .unwrap();
            if self.remove_extension(index).is_err() {
                self.finish_smoke(false, "Extension removal failed");
                return;
            }
            self.smoke_step = 9;
        } else if self.smoke_step == 9
            && self
                .extensions
                .iter()
                .all(|e| e.name != "Aeris smoke fixture")
        {
            self.smoke_results["extension_lifecycle_pass"] = true.into();
            let path = smoke_file().with_file_name("signed.crx");
            if std::fs::write(&path, include_bytes!("fixtures/signed.crx")).is_err()
                || self
                    .start_package(crate::package_install::Source::Local(path))
                    .is_err()
            {
                self.finish_smoke(false, "Could not start signed package verification.");
                return;
            }
            self.smoke_step = 110;
        } else if self.smoke_step == 110
            && self
                .extensions
                .iter()
                .any(|e| e.name == "Signed package fixture")
        {
            let i = self
                .extensions
                .iter()
                .position(|e| e.name == "Signed package fixture")
                .unwrap();
            let id = &self.extensions[i].id;
            self.smoke_results["signed_package_identity_pass"] =
                (id == "bhjbjhdgbimjbehinljifoimfjlahmpp" && self.extensions[i].enabled).into();
            if self.remove_extension(i).is_err() {
                self.finish_smoke(false, "Could not remove signed package.");
                return;
            }
            self.smoke_step = 111;
        } else if self.smoke_step == 111
            && self
                .extensions
                .iter()
                .all(|e| e.name != "Signed package fixture")
        {
            self.smoke_results["signed_package_cleanup_pass"] = (!smoke_file()
                .with_file_name("Packages")
                .join(self.spaces.store.to_string())
                .join("bhjbjhdgbimjbehinljifoimfjlahmpp")
                .exists())
            .into();
            if std::env::var_os("AERIS_SMOKE_WEB_STORE").is_some() {
                if let Err(e) = self.store_package("ddkjiahejlhfcafbddmgiahcphecmpfh") {
                    self.finish_smoke(false, &e.to_string());
                    return;
                }
                self.smoke_step = 112;
            } else {
                self.smoke_step = 114;
            }
        } else if self.smoke_step == 112 {
            if let Some(i) = self
                .extensions
                .iter()
                .position(|e| e.id == "ddkjiahejlhfcafbddmgiahcphecmpfh" && e.enabled)
            {
                if let Err(e) = self.remove_extension(i) {
                    self.finish_smoke(false, &e.to_string());
                    return;
                }
                self.smoke_step = 113;
            }
        } else if self.smoke_step == 113
            && self
                .extensions
                .iter()
                .all(|e| e.id != "ddkjiahejlhfcafbddmgiahcphecmpfh")
        {
            if smoke_file()
                .with_file_name("Packages")
                .join(self.spaces.store.to_string())
                .join("ddkjiahejlhfcafbddmgiahcphecmpfh")
                .exists()
            {
                self.finish_smoke(false, "Store package files remained after removal.");
                return;
            }
            self.smoke_results["store_package_lifecycle_pass"] = true.into();
            self.smoke_step = 114;
        } else if self.smoke_step == 114 {
            if self.open_panel(library::BOOK.into()).is_err() {
                self.finish_smoke(false, "Could not open side panel");
                return;
            }
            self.smoke_step = 10;
        } else if self.smoke_step == 10
            && self.side_panel.as_ref().is_some_and(|p| p.progress.ready)
        {
            let _ = self.action(Action::Select(0));
            let ctrl = self
                .side_panel
                .as_ref()
                .unwrap()
                .controller
                .clone()
                .unwrap();
            let mut area = RECT::default();
            let mut visible = BOOL(0);
            let side = ctrl.Bounds(&mut area).is_ok()
                && ctrl.IsVisible(&mut visible).is_ok()
                && visible.as_bool()
                && area.left > self.bounds().right
                && area.right > area.left;
            let _ = self.action(Action::Settings);
            let hides = ctrl.IsVisible(&mut visible).is_ok() && !visible.as_bool();
            let _ = self.action(Action::Settings);
            self.close_panel();
            self.smoke_results["website_side_panel_pass"] =
                (side && hides && self.bounds().right > area.left).into();
            let result = (|| -> Result<()> {
                let id = self.current().unwrap().id;
                self.apply_name(NameTarget::Group(id), "Work")?;
                let group = self.sidebar_rows().contains(&Row::Group(self.active));
                self.spaces.folded.insert("Work".into());
                let folded = !self.sidebar_rows().contains(&Row::Tab(self.active));
                self.spaces.folded.clear();
                let manager = self
                    .current()
                    .unwrap()
                    .web
                    .as_ref()
                    .unwrap()
                    .cast::<ICoreWebView2_2>()?
                    .CookieManager()?;
                let cookie = manager.CreateCookie(
                    w!("space-fixture"),
                    w!("personal"),
                    w!("cookie.aeris.test"),
                    w!("/"),
                )?;
                manager.AddOrUpdateCookie(&cookie)?;
                library::save(
                    &self.library,
                    1,
                    library::BOOK,
                    "https://personal.aeris.test",
                    "Personal",
                )
                .map_err(spaces::database_error)?;
                self.apply_name(NameTarget::Space, "Study")?;
                self.smoke_results["tab_group_pass"] = (group && folded).into();
                Ok(())
            })();
            if let Err(e) = result {
                self.finish_smoke(false, &e.to_string());
                return;
            }
            self.smoke_step = 30;
        } else if self.smoke_step == 30 && self.current().is_some_and(|t| t.progress.ready) {
            if self.set_contact_fill(1, true).is_err() {
                self.finish_smoke(false, "Could not enable fixture autofill");
                return;
            }
            if self.cookie_probe(true).is_err() {
                self.finish_smoke(false, "Could not read space cookies");
                return;
            }
            self.smoke_step = 31;
        } else if self.smoke_step == 32 {
            if self
                .apply_name(NameTarget::Profile, "Separate profile")
                .is_err()
            {
                self.finish_smoke(false, "Could not create profile");
                return;
            }
            self.smoke_step = 33;
        } else if self.smoke_step == 33 && self.current().is_some_and(|t| t.progress.ready) {
            self.smoke_results["contact_fill_profile_isolation_pass"] = self
                .check_contact_profile_isolation()
                .unwrap_or(false)
                .into();
            if self.cookie_probe(false).is_err() {
                self.finish_smoke(false, "Could not read separate profile cookies");
                return;
            }
            self.smoke_step = 34;
        } else if self.smoke_step == 35 {
            let result = (|| -> Result<()> {
                let id = self.spaces.profile;
                let library_ok = !library::render(&self.library, id, library::BOOK, "")
                    .map_err(spaces::database_error)?
                    .contains("personal.aeris.test");
                let current = self.spaces.id;
                self.switch_space(1)?;
                let live = self
                    .current()
                    .is_some_and(|t| t.group.as_deref() == Some("Work") && t.progress.ready);
                self.save_session().map_err(spaces::database_error)?;
                self.switch_space(current)?;
                self.spaces.parked.remove(&1);
                self.switch_space(1)?;
                self.smoke_results["space_restore_pass"] = (live
                    && library_ok
                    && self
                        .current()
                        .is_some_and(|t| t.group.as_deref() == Some("Work")))
                .into();
                Self::write_site_fixture()?;
                Ok(())
            })();
            if let Err(e) = result {
                self.finish_smoke(false, &e.to_string());
                return;
            }
            self.smoke_step = 36;
        } else if self.smoke_step == 36 && self.current().is_some_and(|t| t.progress.ready) {
            let path = smoke_file().with_file_name("site-extension");
            if let Err(e) = self.scoped_extension(&path.to_string_lossy(), "allowed.aeris.test") {
                self.finish_smoke(false, &e.to_string());
                return;
            }
            self.smoke_step = 37;
        } else if self.smoke_step == 37
            && self
                .extensions
                .iter()
                .any(|e| e.name == "Site fixture (allowed.aeris.test)")
        {
            let index = self
                .extensions
                .iter()
                .position(|e| e.name == "Site fixture (allowed.aeris.test)")
                .unwrap();
            if let Err(e) = self.open_extension_popup(index) {
                self.finish_smoke(false, &e.to_string());
                return;
            }
            self.smoke_step = 74;
        } else if self.smoke_step == 76 {
            self.popup.take();
            self.smoke_results["optional_site_request_denied_pass"] = true.into();
            let _ = self.add_tab("https://allowed.aeris.test/index.html".into());
            self.smoke_step = 40;
        } else if self.smoke_step == 40 && self.current().is_some_and(|t| t.progress.ready) {
            let blocking = (|| -> Result<()> {
                let web = self.current().unwrap().web.as_ref().unwrap().clone();
                web.ExecuteScript(w!("document.body.insertAdjacentHTML('beforeend','<div class=ad-slot id=blocktest></div>');window.testShield = getComputedStyle(document.getElementById('blocktest')).display === 'none'"),None)?;
                self.toggle_site_blocking()?;
                web.ExecuteScript(w!("testShield &&= getComputedStyle(document.getElementById('blocktest')).display !== 'none'"),None)?;
                self.toggle_site_blocking()?;
                let hwnd = self.hwnd;
                web.ExecuteScript(w!("testShield && getComputedStyle(document.getElementById('blocktest')).display === 'none'"), &ExecuteScriptCompletedHandler::create(Box::new(move|r,data|{emit(hwnd,Event::ShieldProbe(r.is_ok() && data=="true"));Ok(())})))?;
                Ok(())
            })();
            if blocking.is_err() || self.check_site(true, true).is_err() {
                self.finish_smoke(false, "Site probe failed");
                return;
            }
            self.smoke_step = 41;
        } else if self.smoke_step == 42 || (125..=141).contains(&self.smoke_step) {
            if let Err(e) = self.check_hidden_items() {
                self.finish_smoke(false, &e.to_string());
            }
        } else if self.smoke_step == 43 && self.current().is_some_and(|t| t.progress.ready) {
            if self.check_site(false, false).is_err() {
                self.finish_smoke(false, "Site probe failed");
                return;
            }
            self.smoke_step = 44;
        } else if self.smoke_step == 45 {
            let id = self
                .extensions
                .iter()
                .find(|e| e.name == "Site fixture (allowed.aeris.test)")
                .unwrap()
                .id
                .clone();
            if let Err(e) = self.update_sites(&id, "denied.aeris.test") {
                self.finish_smoke(false, &e.to_string());
                return;
            }
            self.smoke_step = 46;
        } else if self.smoke_step == 46
            && self
                .extensions
                .iter()
                .any(|e| e.name == "Site fixture (denied.aeris.test)")
        {
            let _ = self.add_tab("https://allowed.aeris.test/index.html".into());
            self.smoke_step = 47;
        } else if self.smoke_step == 47 && self.current().is_some_and(|t| t.progress.ready) {
            let _ = self.check_site(true, false);
            self.smoke_step = 48;
        } else if self.smoke_step == 49 {
            let _ = self.add_tab("https://denied.aeris.test/index.html".into());
            self.smoke_step = 50;
        } else if self.smoke_step == 50
            && self
                .current()
                .is_some_and(|t| t.progress.ready && t.icon.compact.is_some())
        {
            self.smoke_results["site_icon_pass"] = true.into();
            let checked = (|| -> Result<bool> {
                self.action(Action::Zoom(1))?;
                let tab = self.current().ok_or_else(|| Error::from(E_FAIL))?;
                let ctrl = tab.controller.as_ref().ok_or_else(|| Error::from(E_FAIL))?;
                ctrl.SetZoomFactor(1.)?;
                self.restore_zoom(tab)?;
                let mut restored = 0.;
                ctrl.ZoomFactor(&mut restored)?;
                self.action(Action::Zoom(0))?;
                Ok((restored - 1.1).abs() < 0.001)
            })();
            if !matches!(checked, Ok(true)) {
                self.finish_smoke(false, "Site zoom did not restore");
                return;
            }
            self.smoke_results["site_zoom_pass"] = true.into();

            let _ = self.check_site(false, true);
            self.smoke_step = 51;
        } else if self.smoke_step == 52 {
            let Some(id) = self
                .extensions
                .iter()
                .find(|e| e.name == "Site fixture (denied.aeris.test)")
                .map(|e| e.id.clone())
            else {
                return;
            };
            if let Err(e) = self.update_sites(&id, site_access::ALL_REQUESTED) {
                self.finish_smoke(false, &e.to_string());
                return;
            }
            self.smoke_step = 230;
        } else if self.smoke_step == 230 && self.extensions.iter().any(|e| e.name == "Site fixture")
        {
            if let Err(e) = self.add_tab("https://allowed.aeris.test/index.html".into()) {
                self.finish_smoke(false, &e.to_string());
                return;
            }
            self.smoke_step = 231;
        } else if self.smoke_step == 231 && self.current().is_some_and(|t| t.progress.ready) {
            let hwnd = self.hwnd;
            let web = self.current().unwrap().web.as_ref().unwrap();
            if let Err(e) = web.ExecuteScript(w!("JSON.stringify({worker:document.documentElement.dataset.worker,origin:location.origin,title:document.title})"), &ExecuteScriptCompletedHandler::create(Box::new(move |_, data| { emit(hwnd,Event::ManagedAccessReport(data)); Ok(()) }))) {
                self.finish_smoke(false,&e.to_string()); return;
            }
            self.smoke_step = 232;
        } else if self.smoke_step == 233 {
            let result = (|| -> Result<()> {
                let i = self
                    .extensions
                    .iter()
                    .position(|e| e.name == "Site fixture")
                    .ok_or_else(|| Error::from(E_FAIL))?;
                self.remove_extension(i)?;
                Ok(())
            })();
            if let Err(e) = result {
                self.finish_smoke(false, &e.to_string());
                return;
            }
            self.smoke_step = 53;
        } else if self.smoke_step == 53
            && self
                .extensions
                .iter()
                .all(|e| !e.name.starts_with("Site fixture"))
        {
            let count: i64 = self
                .library
                .query_row("SELECT COUNT(*) FROM extension_access", [], |r| r.get(0))
                .unwrap_or(-1);
            self.smoke_results["removed_site_rules_pass"] = (count == 0).into();
            let tab = self.current().unwrap().id;
            let result = (|| -> Result<()> {
                self.apply_name(NameTarget::MoveToNewSpace(tab), "Reading")?;
                let live = self
                    .current()
                    .is_some_and(|t| t.id == tab && t.web.is_some());
                self.ask_name(NameTarget::Group(tab), "New group")?;
                self.action(Action::Navigate("Reference".into()))?;
                self.preferences.horizontal = true;
                let horizontal = self.sidebar_rows().contains(&Row::Group(self.active));
                self.preferences.horizontal = false;
                self.action(Action::NumberedSpace(0))?;
                self.smoke_results["move_and_group_pass"] = (live
                    && horizontal
                    && self.spaces.id == 1
                    && self.tabs.iter().all(|t| t.id != tab))
                .into();
                self.apply_name(NameTarget::IsolatedSpace, "Separate sign-ins")?;
                Ok(())
            })();
            if let Err(e) = result {
                self.finish_smoke(false, &e.to_string());
                return;
            }
            self.smoke_step = 54;
        } else if self.smoke_step == 54 && self.current().is_some_and(|t| t.progress.ready) {
            if let Err(e) = self.cookie_probe(false) {
                self.finish_smoke(false, &e.to_string());
                return;
            }
            self.smoke_step = 55;
        } else if (56..=65).contains(&self.smoke_step) {
            if let Err(e) = self.test_click_access() {
                self.finish_smoke(false, &e.to_string());
            }
        } else if self.smoke_step == 66 {
            self.smoke_results["on_click_access_and_revocation_pass"] = true.into();
            let site = "https://history-clear.aeris.test";
            let profile = self.spaces.profile;
            let result = library::save(
                &self.library,
                profile,
                library::BOOK,
                site,
                "Keep this bookmark",
            )
            .and_then(|_| {
                library::save(
                    &self.library,
                    profile,
                    library::HIST,
                    site,
                    "Clear this visit",
                )
            })
            .map_err(spaces::database_error)
            .and_then(|_| self.clear_profile_data(0));
            if let Err(e) = result {
                self.finish_smoke(false, &e.to_string());
                return;
            }
            self.smoke_step = 202;
        } else if matches!(self.smoke_step, 203 | 205 | 207 | 209 | 211) {
            if let Err(error) = self.verify_site_permission() {
                self.finish_smoke(false, &error.to_string());
            }
        } else if (213..=216).contains(&self.smoke_step) {
            if let Err(error) = self.verify_internal_controls() {
                self.finish_smoke(false, &error.to_string());
            }
        } else if self.smoke_step == 217 {
            self.smoke_results["internal_page_density_pass"] = true.into();
            self.smoke_results["site_permission_origin_and_reset_pass"] = true.into();
            self.finish_smoke(
                [
                    "floating_video_native_window_pass",
                    "floating_video_corner_placement_pass",
                    "floating_video_gesture_channel_pass",
                    "floating_video_playback_controls_pass",
                    "floating_video_return_to_tab_pass",
                    "contact_fill_profile_isolation_pass",
                    "native_history_entry_picker_pass",
                    "right_column_and_layout_pass",
                    "sidebar_player_controls_pass",
                    "download_animation_overlay_pass",
                    "clear_history_pass",
                    "home_tiles_pass",
                    "fullscreen_window_restore_pass",
                    "space_gradient_and_grain_pass",
                    "find_panel_pass",
                    "find_reverse_no_matches_and_blank_pass",
                    "find_query_follows_selected_tab_pass",
                    "pin_folders_native_pass",
                    "arc_preset_undo_pass",
                    "held_switcher_grid_pass",
                    "folded_folder_preview_pass",
                    "idle_webview_suspends_and_resumes_pass",
                    "parked_notification_pin_stays_awake_pass",
                    "parked_pin_suspend_and_resume_pass",
                    "idle_site_exception_pass",
                    "find_native_dpi_pass",
                    "settings_search_and_omnibox_dpi_pass",
                    "removed_site_rules_pass",
                    "site_blocking_toggle_pass",
                    "element_picker_trusted_click_pass",
                    "element_picker_escape_pass",
                    "hidden_rule_disk_restore_and_scope_pass",
                    "hidden_rule_removal_pass",
                    "switcher_search_pass",
                    "history_completion_pass",
                    "picture_in_picture_pass",
                    "reader_toggle_pass",
                    "move_and_group_pass",
                    "isolated_space_cookie_pass",
                    "revoked_site_pass",
                    "granted_site_pass",
                    "all_requested_extension_sites_pass",
                    "allowed_extension_site_pass",
                    "blocked_extension_site_pass",
                    "shared_space_cookie_pass",
                    "isolated_profile_cookie_pass",
                    "space_restore_pass",
                    "tab_group_pass",
                    "website_side_panel_pass",
                    "extension_lifecycle_pass",
                    "extension_popup_pass",
                    "signed_package_identity_pass",
                    "signed_package_cleanup_pass",
                    "optional_site_request_denied_pass",
                    "wallpaper_page_pass",
                    "settings_controls_pass",
                    "settings_search_native_pass",
                    "glass_lens_draw_pass",
                    "glance_card_draw_pass",
                    "glance_private_picture_suppressed_pass",
                    "glance_asleep_without_wake_pass",
                    "glance_thumbnail_pass",
                    "cosmetic_pass",
                    "download_file_pass",
                    "scroll_pass",
                    "tabs_pass",
                    "split_pass",
                    "split_pane_controls_pass",
                    "ui_pass",
                    "materials_cycle_pass",
                ]
                .iter()
                .all(|k| self.smoke_results[*k] == true),
                "completed",
            );
        }
    }
    unsafe fn check_hidden_items(&mut self) -> Result<()> {
        let step = self.smoke_step;
        let tab = self.current().ok_or_else(|| Error::from(E_POINTER))?;
        let Some(web) = tab.web.clone() else {
            return Ok(());
        };
        let profile = tab.profile;
        let hwnd = self.hwnd;
        let probe = |condition: &str| -> Result<()> {
            web.ExecuteScript(
                PCWSTR(wide(condition).as_ptr()),
                &ExecuteScriptCompletedHandler::create(Box::new(move |r, json| {
                    emit(hwnd, Event::ClickProbe(step, r.is_ok() && json == "true"));
                    Ok(())
                })),
            )
        };
        const PICKER: &str = "document[Symbol.for('aeris.elementPicker')]";
        const HIDDEN: &str = "document.getElementById('hide-sample')
            && getComputedStyle(document.getElementById('hide-sample')).display === 'none'
            && getComputedStyle(document.getElementById('site-copy')).display !== 'none'";
        const VISIBLE: &str = "document.getElementById('hide-sample')
            && getComputedStyle(document.getElementById('hide-sample')).display !== 'none'";
        let dispatch = |method: PCWSTR, args: serde_json::Value| {
            web.CallDevToolsProtocolMethod(
                method,
                PCWSTR(wide(&args.to_string()).as_ptr()),
                &webview2_com::CallDevToolsProtocolMethodCompletedHandler::create(Box::new(
                    |_, _| Ok(()),
                )),
            )
        };
        match step {
            42 => {
                self.action(Action::HideElement)?;
                self.smoke_step = 125;
            }
            125 => probe(&format!("Boolean({PICKER})"))?,
            126 => {
                for kind in ["keyDown", "keyUp"] {
                    let args = serde_json::json!({
                        "type": kind, "key": "Escape", "code": "Escape",
                        "windowsVirtualKeyCode": 27,
                    });
                    dispatch(w!("Input.dispatchKeyEvent"), args)?;
                }
                self.smoke_step = 127;
            }
            127 => probe(&format!("!{PICKER} && {VISIBLE}"))?,
            128 => {
                if !hidden_items::read_rules(&self.library)?.is_empty() {
                    return Err(Error::new(E_FAIL, "Cancelling the picker created a rule."));
                }
                self.smoke_results["element_picker_escape_pass"] = true.into();
                self.action(Action::HideElement)?;
                self.smoke_step = 130;
            }
            130 => probe(
                "(() => {
                const picker = document[Symbol.for('aeris.elementPicker')];
                if (!picker) return false;
                document.getElementById('hide-sample').click();
                return document[Symbol.for('aeris.elementPicker')] === picker;
            })()",
            )?,
            131 => {
                for kind in ["mouseMoved", "mousePressed", "mouseReleased"] {
                    let button = if kind == "mouseMoved" { "none" } else { "left" };
                    let args = serde_json::json!({
                        "type": kind, "x": 60, "y": 64, "button": button, "clickCount": 1
                    });
                    dispatch(w!("Input.dispatchMouseEvent"), args)?;
                }
                self.smoke_step = 132;
            }
            132 => probe(&format!("!{PICKER} && {HIDDEN}"))?,
            133 => {
                self.smoke_results["element_picker_trusted_click_pass"] = true.into();
                // Reopen the smoke database from disk using the production rule loader.
                let file = format!("rules-{:032x}.sqlite", CoCreateGuid()?.to_u128());
                let path = smoke_file().with_file_name(file);
                self.library
                    .execute("VACUUM INTO ?", [path.to_string_lossy().as_ref()])
                    .map_err(spaces::database_error)?;
                let disk = rusqlite::Connection::open_with_flags(
                    path,
                    rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY,
                )
                .map_err(spaces::database_error)?;
                let restored = hidden_items::read_rules(&disk)?;
                let key = (profile, "allowed.aeris.test".to_owned());
                if restored
                    .get(&key)
                    .is_none_or(|items| !matches!(items.as_slice(), [hidden_items::Rule::Selector(s)] if s == "#hide-sample"))
                {
                    return Err(Error::new(
                        E_FAIL,
                        "Picked selector did not survive reopening SQLite.",
                    ));
                }
                *self.hidden_items.borrow_mut() = restored;
                web.Navigate(w!("https://allowed.aeris.test/index.html?hidden-check=1"))?;
                self.smoke_step = 134;
            }
            134 => probe(&format!(
                "location.search === '?hidden-check=1' && {HIDDEN}"
            ))?,
            135 => {
                self.add_tab("https://denied.aeris.test/index.html".into())?;
                self.smoke_step = 136;
            }
            136 => probe(&format!(
                "location.hostname === 'denied.aeris.test' && {VISIBLE}"
            ))?,
            137 => {
                self.smoke_results["hidden_rule_disk_restore_and_scope_pass"] = true.into();
                let url = "https://allowed.aeris.test/index.html?hidden-check=1";
                let i = self
                    .tabs
                    .iter()
                    .position(|t| t.url == url)
                    .ok_or_else(|| Error::from(E_FAIL))?;
                self.action(Action::Select(i))?;
                let (profile, host) = self
                    .current_site_rule()
                    .ok_or_else(|| Error::from(E_FAIL))?;
                self.show_hidden_item(profile, &host, "#hide-sample")?;
                self.smoke_step = 138;
            }
            138 => probe(VISIBLE)?,
            139 => {
                if !hidden_items::read_rules(&self.library)?.is_empty() {
                    return Err(Error::new(
                        E_FAIL,
                        "Unhidden selector remained in the rule store.",
                    ));
                }
                web.Navigate(w!("https://allowed.aeris.test/index.html?hidden-check=2"))?;
                self.smoke_step = 140;
            }
            140 => probe(&format!(
                "location.search === '?hidden-check=2' && {VISIBLE}"
            ))?,
            141 => {
                self.smoke_results["hidden_rule_removal_pass"] = true.into();
                let url = "https://denied.aeris.test/index.html";
                let i = self
                    .tabs
                    .iter()
                    .rposition(|t| t.url == url)
                    .ok_or_else(|| Error::from(E_FAIL))?;
                self.action(Action::Select(i))?;
                self.smoke_step = 43;
            }
            _ => {}
        }
        Ok(())
    }
    pub(crate) unsafe fn finish_smoke(&mut self, pass: bool, reason: &str) {
        if let Some(path) = self.smoke.take() {
            self.smoke_results["passed"] = serde_json::json!(pass);
            self.smoke_results["reason"] = serde_json::json!(reason);
            let written = std::fs::write(
                path,
                serde_json::to_vec_pretty(&self.smoke_results).unwrap_or_default(),
            )
            .is_ok();
            PostQuitMessage(if pass && written { 0 } else { 1 });
        }
    }
}
