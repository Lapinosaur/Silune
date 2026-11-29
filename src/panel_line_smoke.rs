use crate::*;

impl App {
    pub(crate) unsafe fn test_panel_line(&mut self, base: &str) -> Result<Option<bool>> {
        let url = |path: &str| format!("{base}/{path}");
        let title = self
            .side_panel
            .as_ref()
            .and_then(|p| p.web.as_ref())
            .and_then(|web| browser::take_string(|v| web.DocumentTitle(v)).ok())
            .unwrap_or_default();
        let left = self.panel_line_left();
        let right = self.panel_right() + 8.;
        let y = self.page_top() + 16.;
        match self.smoke_step {
            1 => {
                self.open_panel(url("start"))?;
                self.smoke_step = 11;
            }
            11 if title == "start" => {
                let web = self.side_panel.as_ref().unwrap().web.as_ref().unwrap();
                for kind in ["mousePressed", "mouseReleased"] {
                    let params = serde_json::json!({"type":kind,"x":20,"y":15,"button":"left","clickCount":1});
                    web.CallDevToolsProtocolMethod(
                        w!("Input.dispatchMouseEvent"),
                        PCWSTR(wide(&params.to_string()).as_ptr()),
                        &webview2_com::CallDevToolsProtocolMethodCompletedHandler::create(
                            Box::new(|_, _| Ok(())),
                        ),
                    )?;
                }
                self.smoke_step = 12;
            }
            12 if self.current().is_some_and(|p| p.url == url("child")) => {
                self.smoke_results["sized_user_link_opens_tab"] =
                    self.site_popups.is_empty().into();
                self.smoke_step = 2;
            }
            2 if title == "start" => {
                self.click(left + 96., y)?;
                self.smoke_results["edit_prefills_arrived_url"] =
                    (IsWindowVisible(self.panel_edit).as_bool()
                        && omnibox::field_text(self.panel_edit) == url("start"))
                    .into();
                SetWindowTextW(self.panel_edit, PCWSTR(wide(&url("redirect")).as_ptr()))?;
                PostMessageW(
                    Some(self.panel_edit),
                    WM_KEYDOWN,
                    WPARAM(VK_RETURN.0 as usize),
                    LPARAM(0),
                )?;
                self.smoke_step += 1;
            }
            3 if title == "arrived" => {
                self.smoke_results["follows_http_redirect"] =
                    (self.panel_site_url() == Some(url("arrived").as_str())).into();
                self.click(left + 13., y)?;
                self.smoke_step += 1;
            }
            4 if title == "start" => {
                self.smoke_results["back"] = true.into();
                self.click(left + 37., y)?;
                self.smoke_step += 1;
            }
            5 if title == "arrived" => {
                self.smoke_results["forward"] = true.into();
                self.click(left + 61., y)?;
                self.smoke_step += 1;
            }
            6 if title == "reloaded" => {
                self.smoke_results["reload"] = true.into();
                self.click(left + 96., y)?;
                SetWindowTextW(self.panel_edit, w!("javascript:void(0)"))?;
                PostMessageW(
                    Some(self.panel_edit),
                    WM_KEYDOWN,
                    WPARAM(VK_RETURN.0 as usize),
                    LPARAM(0),
                )?;
                self.smoke_step += 1;
            }
            7 if self.status == "Enter a web address." => {
                self.smoke_results["rejects_non_web_scheme"] =
                    (self.panel_site_url() == Some(url("arrived").as_str())).into();
                PostMessageW(
                    Some(self.panel_edit),
                    WM_KEYDOWN,
                    WPARAM(VK_ESCAPE.0 as usize),
                    LPARAM(0),
                )?;
                self.smoke_step += 1;
            }
            8 if !IsWindowVisible(self.panel_edit).as_bool() => {
                self.smoke_results["escape_discards_edit"] = true.into();
                self.preferences.horizontal = false;
                self.store_visual(&[(visual_settings::Item::TabLayout, 1)])?;
                self.layout();
                let ctrl = self
                    .side_panel
                    .as_ref()
                    .unwrap()
                    .controller
                    .as_ref()
                    .unwrap();
                let mut bounds = RECT::default();
                ctrl.Bounds(&mut bounds)?;
                self.smoke_results["mirrored_beside_right_column"] = (self.right_column()
                    && bounds.right <= self.bounds().left
                    && bounds.left < bounds.right)
                    .into();
                self.preferences.panel_width = 425.;
                self.layout();
                let edge = self.page_edges().0 - 3.;
                let position = LPARAM(
                    (((y * self.scale) as isize) << 16) | ((edge * self.scale) as u16 as isize),
                );
                PostMessageW(Some(self.hwnd), WM_LBUTTONDBLCLK, WPARAM(1), position)?;
                self.smoke_step += 1;
            }
            9 if self.preferences.panel_width == 380. => {
                self.smoke_results["double_click_restores_default_width"] = true.into();
                self.click(right - 51., y)?;
                self.smoke_step += 1;
            }
            10 if self
                .current()
                .is_some_and(|t| t.url == url("arrived") && t.web.is_some()) =>
            {
                self.smoke_results["moves_final_url_to_tab"] = self.side_panel.is_none().into();
                let checks = [
                    "edit_prefills_arrived_url",
                    "sized_user_link_opens_tab",
                    "follows_http_redirect",
                    "back",
                    "forward",
                    "reload",
                    "rejects_non_web_scheme",
                    "escape_discards_edit",
                    "moves_final_url_to_tab",
                    "mirrored_beside_right_column",
                    "double_click_restores_default_width",
                ];
                return Ok(Some(
                    checks
                        .iter()
                        .all(|check| self.smoke_results[*check] == true),
                ));
            }
            _ => {}
        }
        Ok(None)
    }
}
