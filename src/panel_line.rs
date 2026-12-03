use crate::*;

pub(crate) const EDIT_ID: usize = 9460;
pub(crate) const BACK: i32 = 9461;
pub(crate) const FORWARD: i32 = 9462;
pub(crate) const RELOAD: i32 = 9463;
pub(crate) const ADDRESS: i32 = 9464;
pub(crate) const TO_TAB: i32 = 9465;

pub(crate) unsafe fn create(owner: HWND) -> Result<HWND> {
    let field = CreateWindowExW(
        WINDOW_EX_STYLE(0),
        w!("EDIT"),
        w!(""),
        WS_CHILD | WS_TABSTOP | WINDOW_STYLE(ES_AUTOHSCROLL as u32),
        0,
        0,
        0,
        0,
        Some(owner),
        Some(HMENU(EDIT_ID as _)),
        None,
        None,
    )?;
    SendMessageW(field, EM_SETLIMITTEXT, Some(WPARAM(8192)), None);
    keycaps::FieldHint::Submit.attach(field)?;
    Ok(field)
}

impl App {
    pub(crate) fn panel_site_url(&self) -> Option<&str> {
        if self.active_extension_panel().is_some() {
            return None;
        }
        self.side_panel
            .as_ref()
            .map(|p| p.url.as_str())
            .filter(|url| shield::host(url).is_some())
    }
    pub(crate) fn panel_line_left(&self) -> f32 {
        if self.right_column() {
            self.left()
        } else {
            self.page_edges().1 + 6.
        }
    }
    pub(crate) unsafe fn layout_panel_edit(&self, show: bool) {
        if !show || self.panel_site_url().is_none() {
            let _ = ShowWindow(self.panel_edit, SW_HIDE);
            return;
        }
        let left = self.panel_line_left() + 77.;
        let width = (self.panel_right() - 64. - left).max(2.);
        let s = self.scale;
        let _ = SetWindowPos(
            self.panel_edit,
            Some(HWND_TOP),
            (left * s) as i32,
            ((self.page_top() + 5.) * s) as i32,
            (width * s) as i32,
            (23. * s) as i32,
            SWP_NOACTIVATE,
        );
    }
    pub(crate) unsafe fn panel_line_command(&mut self, id: i32) -> Result<()> {
        let Some(url) = self.panel_site_url().map(str::to_owned) else {
            return Ok(());
        };
        let Some(page) = self.side_panel.as_ref().and_then(|p| p.web.as_ref()) else {
            return Ok(());
        };
        let mut available = BOOL(0);
        match id {
            BACK => {
                page.CanGoBack(&mut available)?;
                if available.as_bool() {
                    page.GoBack()?;
                }
            }
            FORWARD => {
                page.CanGoForward(&mut available)?;
                if available.as_bool() {
                    page.GoForward()?;
                }
            }
            RELOAD => page.Reload()?,
            ADDRESS => {
                SetWindowTextW(self.panel_edit, PCWSTR(wide(&url).as_ptr()))?;
                let font = SendMessageW(self.edit, WM_GETFONT, None, None);
                SendMessageW(
                    self.panel_edit,
                    WM_SETFONT,
                    Some(WPARAM(font.0 as usize)),
                    Some(LPARAM(1)),
                );
                self.layout_panel_edit(true);
                let _ = ShowWindow(self.panel_edit, SW_SHOW);
                let _ = SetFocus(Some(self.panel_edit));
                SendMessageW(
                    self.panel_edit,
                    EM_SETSEL,
                    Some(WPARAM(0)),
                    Some(LPARAM(-1)),
                );
            }
            TO_TAB => {
                self.add_tab(url)?;
                self.close_panel();
            }
            _ => {}
        }
        Ok(())
    }
    pub(crate) unsafe fn panel_edit_key(&mut self, key: u32) -> Result<bool> {
        if key != u32::from(VK_ESCAPE.0) && key != u32::from(VK_RETURN.0) {
            return Ok(false);
        }
        if key == u32::from(VK_RETURN.0) {
            let text = omnibox::field_text(self.panel_edit);
            let Some(url) = navigation::resolve(
                &text,
                self.preferences.engine,
                &self.preferences.custom_engine,
            )
            .filter(|u| shield::host(u).is_some()) else {
                self.status = "Enter a web address.".into();
                self.invalidate();
                return Ok(true);
            };
            if self.panel_site_url().is_some() {
                self.open_panel(url)?;
            }
        }
        let _ = ShowWindow(self.panel_edit, SW_HIDE);
        if let Some(ctrl) = self.side_panel.as_ref().and_then(|p| p.controller.as_ref()) {
            let _ = ctrl.MoveFocus(COREWEBVIEW2_MOVE_FOCUS_REASON_PROGRAMMATIC);
        }
        Ok(true)
    }
}
