use crate::*;
use webview2_com::{
    CallDevToolsProtocolMethodCompletedHandler, ContextMenuRequestedEventHandler,
    ExecuteScriptCompletedHandler,
};

unsafe fn command(items: ICoreWebView2ContextMenuItemCollection) -> Result<Option<i32>> {
    let mut count = 0;
    items.Count(&mut count)?;
    for i in 0..count {
        let item = items.GetValueAtIndex(i)?;
        let label = browser::take_string(|p| item.Label(p))?;
        if label.contains("Aeris click fixture") {
            let mut id = 0;
            item.CommandId(&mut id)?;
            return Ok(Some(id));
        }
        if let Ok(children) = item.Children() {
            if let Some(id) = command(children)? {
                return Ok(Some(id));
            }
        }
    }
    Ok(None)
}

impl App {
    pub(crate) unsafe fn click_popup_fixture(&mut self) -> Result<()> {
        let popup = self.popup.as_ref().ok_or_else(|| {
            Error::new(
                E_FAIL,
                "Extension popup closed before its action completed.",
            )
        })?;
        if !IsWindowVisible(popup.hwnd).as_bool() {
            return Ok(());
        }
        let web = popup
            .controller
            .as_ref()
            .ok_or_else(|| Error::from(E_POINTER))?
            .CoreWebView2()?;
        for kind in ["mousePressed", "mouseReleased"] {
            let params =
                serde_json::json!({"type":kind,"button":"left","x":20,"y":16,"clickCount":1});
            web.CallDevToolsProtocolMethod(
                w!("Input.dispatchMouseEvent"),
                PCWSTR(wide(&params.to_string()).as_ptr()),
                &CallDevToolsProtocolMethodCompletedHandler::create(Box::new(|_, _| Ok(()))),
            )?;
        }
        self.smoke_step += 1;
        Ok(())
    }
    pub(crate) unsafe fn read_popup_fixture(&self) -> Result<()> {
        let step = self.smoke_step;
        let expected = if step == 71 { "stored" } else { "denied" };
        let hwnd = self.hwnd;
        let popup = self.popup.as_ref().ok_or_else(|| {
            Error::new(
                E_FAIL,
                "Extension popup closed during the permission check.",
            )
        })?;
        let web = popup
            .controller
            .as_ref()
            .ok_or_else(|| Error::from(E_POINTER))?
            .CoreWebView2()?;
        let script=wide(&format!("location.pathname==='/popup.html' && chrome.runtime.id==='{}' && document.body.dataset.result==='{expected}'",popup.extension));
        web.ExecuteScript(
            PCWSTR(script.as_ptr()),
            &ExecuteScriptCompletedHandler::create(Box::new(move |r, json| {
                emit(hwnd, Event::ClickProbe(step, r.is_ok() && json == "true"));
                Ok(())
            })),
        )
    }
    pub(crate) unsafe fn test_click_access(&mut self) -> Result<()> {
        let step = self.smoke_step;
        let hwnd = self.hwnd;
        match step {
            56 => {
                let dir = smoke_file().with_file_name("click-extension");
                std::fs::create_dir_all(&dir).and_then(|_| std::fs::write(dir.join("manifest.json"),r#"{"manifest_version":3,"version":"1","name":"Click test","action":{"default_title":"Aeris click fixture"},"permissions":["activeTab","scripting"],"background":{"service_worker":"worker.js"}}"#))
                    .and_then(|_|std::fs::write(dir.join("worker.js"),r#"
const mark = (id,key)=>chrome.scripting.executeScript({target:{tabId:id},func:k=>document.documentElement.dataset[k]='yes',args:[key]});
chrome.action.onClicked.addListener(tab=>mark(tab.id,'clicked'));
chrome.tabs.onUpdated.addListener((id,change)=>{if(change.status==='complete') mark(id,'access').catch(()=>{});});
"#)).map_err(|e|Error::new(E_FAIL,e.to_string()))?;
                self.scoped_extension(&dir.to_string_lossy(), "")?;
                self.smoke_step = 57;
            }
            57 if self.extensions.iter().any(|e| e.name == "Click test") => {
                self.add_tab("https://allowed.aeris.test/index.html".into())?;
                self.smoke_step = 58;
            }
            58 | 61 | 63 | 65 if self.current().is_some_and(|t| t.progress.ready) => {
                let web = self.current().unwrap().web.as_ref().unwrap();
                let condition = match step {
                    58=>"location.hostname==='allowed.aeris.test' && !document.documentElement.dataset.access",
                    61=>"document.documentElement.dataset.clicked==='yes'",
                    63=>"location.hostname==='allowed.aeris.test' && location.search==='?next' && document.documentElement.dataset.access==='yes'",
                    _=>"location.hostname==='denied.aeris.test' && !document.documentElement.dataset.access"
                };
                web.ExecuteScript(
                    PCWSTR(wide(condition).as_ptr()),
                    &ExecuteScriptCompletedHandler::create(Box::new(move |r, data| {
                        emit(hwnd, Event::ClickProbe(step, r.is_ok() && data == "true"));
                        Ok(())
                    })),
                )?;
            }
            59 => {
                let web = self.current().unwrap().web.as_ref().unwrap();
                let mut token = 0;
                web.cast::<ICoreWebView2_11>()?.add_ContextMenuRequested(
                    &ContextMenuRequestedEventHandler::create(Box::new(move |_, args| {
                        if let Some(args) = args {
                            args.SetHandled(true)?;
                            if let Some(id) = command(args.MenuItems()?)? {
                                args.SetSelectedCommandId(id)?;
                                emit(hwnd, Event::ClickProbe(60, true));
                            }
                        }
                        Ok(())
                    })),
                    &mut token,
                )?;
                for kind in ["mousePressed", "mouseReleased"] {
                    let params = serde_json::json!({"type":kind,"x":20,"y":100,"button":"right","clickCount":1});
                    web.CallDevToolsProtocolMethod(
                        w!("Input.dispatchMouseEvent"),
                        PCWSTR(wide(&params.to_string()).as_ptr()),
                        &CallDevToolsProtocolMethodCompletedHandler::create(Box::new(
                            |_, _| Ok(()),
                        )),
                    )?;
                }
                self.smoke_step = 60;
            }
            62 | 64 => {
                let web = self.current().unwrap().web.as_ref().unwrap();
                web.Navigate(if step == 62 {
                    w!("https://allowed.aeris.test/index.html?next")
                } else {
                    w!("https://denied.aeris.test/index.html")
                })?;
                self.smoke_step += 1;
            }
            _ => {}
        }
        Ok(())
    }
}
