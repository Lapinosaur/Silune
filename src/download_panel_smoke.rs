use crate::*;

impl App {
    pub(crate) unsafe fn test_download_panel(&mut self) -> Result<Option<bool>> {
        use download_panel::PAGE;
        match self.smoke_step {
            1 => {
                self.update_downloads()?;
                let complete = self
                    .library
                    .query_row(
                        "SELECT count(*) FROM completed_downloads WHERE profile=?",
                        [self.spaces.profile],
                        |r| r.get::<_, usize>(0),
                    )
                    .map_err(spaces::database_error)?;
                if complete == 0 {
                    return Ok(None);
                }
                self.smoke_results["download_fixture_file_pass"] = (std::fs::read(smoke_file())
                    .is_ok_and(|b| b == b"Aeris download fixture"))
                .into();
                self.library.execute("INSERT INTO completed_downloads(profile,path,bytes) VALUES(-1,'private-fixture.bin',42)",[]).map_err(spaces::database_error)?;
                self.library
                    .execute(
                        "INSERT OR REPLACE INTO desktop_settings VALUES('downloads.open',2)",
                        [],
                    )
                    .map_err(spaces::database_error)?;
                self.action(Action::Downloads)?;
                self.smoke_step = 2;
            }
            2 => {
                let Some(panel) = &self.side_panel else {
                    return Ok(None);
                };
                let Some(web) = &panel.web else {
                    return Ok(None);
                };
                if browser::take_string(|p| web.DocumentTitle(p))? != "Downloads" {
                    return Ok(None);
                }
                self.update_downloads()?;
                let panel = self.side_panel.as_ref().unwrap();
                let (web, ctrl, main) = (
                    panel.web.as_ref().unwrap(),
                    panel.controller.as_ref().unwrap(),
                    self.current().unwrap().controller.as_ref().unwrap(),
                );
                let mut page_rect = RECT::default();
                let mut panel_rect = RECT::default();
                let mut showing = BOOL(0);
                ctrl.Bounds(&mut panel_rect)?;
                main.Bounds(&mut page_rect)?;
                ctrl.IsVisible(&mut showing)?;
                self.smoke_results["downloads_beside_page_pass"] = (showing.as_bool()
                    && panel.url == PAGE
                    && page_rect.right <= panel_rect.left
                    && panel_rect.right > panel_rect.left
                    && self.current().is_some_and(|t| t.url != PAGE))
                .into();
                let script = r#"(()=>{const row=document.querySelector('article');if(!row)return;const search=document.querySelector('input');const matches=row.textContent.includes('Completed') && !document.body.textContent.includes('private-fixture.bin');search.value='no-match-at-all';search.dispatchEvent(new Event('input'));const filtered=document.querySelector('p').textContent==='No matching downloads.' && !document.querySelector('article');search.value='';search.dispatchEvent(new Event('input'));if(!matches||!filtered){document.title='Failure';return}const button=document.querySelector('button[data-action^=remove]');Object.assign(button.style,{position:'fixed',left:'0',top:'0',width:'100px',height:'36px'});document.title='Fixture ready';})()"#;
                web.ExecuteScript(PCWSTR(wide(script).as_ptr()), None)?;
                self.smoke_step = 3;
            }
            3 => {
                let web = self.side_panel.as_ref().unwrap().web.as_ref().unwrap();
                let title = browser::take_string(|p| web.DocumentTitle(p))?;
                if title == "Failure" {
                    return Ok(Some(false));
                }
                if title != "Fixture ready" {
                    self.smoke_step = 2;
                    return Ok(None);
                }
                self.smoke_results["download_search_and_profile_scope_pass"] = true.into();
                for kind in ["mousePressed", "mouseReleased"] {
                    let args = serde_json::json!({"type":kind,"x":18,"y":16,"button":"left","clickCount":1});
                    web.CallDevToolsProtocolMethod(
                        w!("Input.dispatchMouseEvent"),
                        PCWSTR(wide(&args.to_string()).as_ptr()),
                        &webview2_com::CallDevToolsProtocolMethodCompletedHandler::create(
                            Box::new(|_, _| Ok(())),
                        ),
                    )?;
                }
                self.smoke_step = 4;
            }
            4 => {
                let count = self
                    .library
                    .query_row(
                        "SELECT count(*) FROM completed_downloads WHERE profile=?",
                        [self.spaces.profile],
                        |r| r.get::<_, usize>(0),
                    )
                    .map_err(spaces::database_error)?;
                if count != 0 {
                    return Ok(None);
                }
                self.smoke_results["remove_download_without_deleting_file_pass"] =
                    smoke_file().exists().into();
                self.action(Action::Downloads)?;
                self.smoke_results["downloads_panel_toggle_pass"] =
                    self.side_panel.is_none().into();
                self.library
                    .execute(
                        "UPDATE desktop_settings SET value=0 WHERE key='downloads.open'",
                        [],
                    )
                    .map_err(spaces::database_error)?;
                self.action(Action::Downloads)?;
                self.smoke_step = 5;
            }
            5 => {
                let Some(tab) = self.current() else {
                    return Ok(None);
                };
                let Some(web) = &tab.web else { return Ok(None) };
                if tab.url != PAGE || browser::take_string(|p| web.DocumentTitle(p))? != "Downloads"
                {
                    return Ok(None);
                }
                let n = self.tabs.len();
                self.action(Action::Downloads)?;
                self.smoke_results["downloads_tab_reuse_pass"] =
                    (n == self.tabs.len() && self.current().unwrap().url == PAGE).into();
                self.library
                    .execute(
                        "UPDATE desktop_settings SET value=1 WHERE key='downloads.open'",
                        [],
                    )
                    .map_err(spaces::database_error)?;
                self.action(Action::Downloads)?;
                self.smoke_step = 6;
            }
            6 => {
                let web = self
                    .current()
                    .unwrap()
                    .web
                    .as_ref()
                    .unwrap()
                    .cast::<ICoreWebView2_9>()?;
                let mut opened = BOOL(0);
                web.IsDefaultDownloadDialogOpen(&mut opened)?;
                if !opened.as_bool() {
                    return Ok(None);
                }
                self.smoke_results["downloads_floating_dialog_pass"] = true.into();
                web.CloseDefaultDownloadDialog()?;
                return Ok(Some(
                    [
                        "download_fixture_file_pass",
                        "downloads_beside_page_pass",
                        "download_search_and_profile_scope_pass",
                        "remove_download_without_deleting_file_pass",
                        "downloads_panel_toggle_pass",
                        "downloads_tab_reuse_pass",
                        "downloads_floating_dialog_pass",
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
