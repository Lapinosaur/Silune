use crate::*;
use webview2_com::{
    AcceleratorKeyPressedEventHandler, NavigationCompletedEventHandler,
    NavigationStartingEventHandler, NewWindowRequestedEventHandler,
    PermissionRequestedEventHandler, WindowCloseRequestedEventHandler,
};

#[derive(Clone, Copy, PartialEq)]
enum Destination {
    Action,
    SidePanel,
    Options,
}

pub struct Popup {
    pub id: u64,
    pub extension: String,
    pub owner_tab: u64,
    pub store: i64,
    pub name: String,
    pub bound: Rc<Cell<bool>>,
    destination: Destination,
    pub hwnd: HWND,
    pub controller: Option<ICoreWebView2Controller>,
    anchor: POINT,
    scale: f32,
}

impl Drop for Popup {
    fn drop(&mut self) {
        unsafe {
            if let Some(controller) = self.controller.take() {
                let _ = controller.Close();
            }
            let _ = DestroyWindow(self.hwnd);
        }
    }
}

unsafe extern "system" fn window_proc(hwnd: HWND, msg: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    let id = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as u64;
    if id != 0 && (msg == WM_CLOSE || (msg == WM_ACTIVATE && w.0 & 0xffff == 0)) {
        if let Ok(owner) = GetWindow(hwnd, GW_OWNER) {
            emit(owner, Event::ClosePopup(id));
        }
        return LRESULT(0);
    }
    DefWindowProcW(hwnd, msg, w, l)
}

impl App {
    pub(crate) unsafe fn open_extension_popup(&mut self, index: usize) -> Result<()> {
        self.discover_extension_action(index, false)
    }
    pub(crate) unsafe fn discover_extension_action(
        &mut self,
        index: usize,
        panel_only: bool,
    ) -> Result<()> {
        self.discover_surface(
            index,
            if panel_only {
                Destination::SidePanel
            } else {
                Destination::Action
            },
        )
    }
    pub(crate) unsafe fn show_extension_options(&mut self, index: usize) -> Result<()> {
        self.discover_surface(index, Destination::Options)
    }
    unsafe fn discover_surface(&mut self, index: usize, destination: Destination) -> Result<()> {
        let owner_tab = self.current().ok_or_else(|| Error::from(E_POINTER))?.id;
        let extension = &self.extensions[index];
        if destination != Destination::Options
            && self
                .active_extension_panel()
                .is_some_and(|p| p.extension == extension.id)
        {
            self.close_panel();
            return Ok(());
        }
        if !extension.enabled {
            return Err(Error::new(E_FAIL, "Turn on this extension first."));
        }
        if extension.id.len() != 32 || !extension.id.bytes().all(|b| (b'a'..=b'p').contains(&b)) {
            return Err(Error::new(E_INVALIDARG, "Invalid extension identifier."));
        }
        let env = self.env.as_ref().ok_or_else(|| Error::from(E_POINTER))?;
        self.popup.take();
        let instance = HINSTANCE(GetModuleHandleW(None)?.0);
        let class = w!("AerisExtensionPopup");
        RegisterClassW(&WNDCLASSW {
            hInstance: instance,
            lpszClassName: class,
            lpfnWndProc: Some(window_proc),
            hCursor: LoadCursorW(None, IDC_ARROW)?,
            ..Default::default()
        });
        let (x, y) = self
            .pinned_extension_anchor(index)
            .unwrap_or_else(|| self.extension_anchor());
        let mut anchor = POINT {
            x: (x * self.scale) as i32,
            y: (y * self.scale) as i32,
        };
        ClientToScreen(self.hwnd, &mut anchor).ok()?;
        let width = (400. * self.scale) as i32;
        let height = (520. * self.scale) as i32;
        let hwnd = CreateWindowExW(
            WS_EX_TOOLWINDOW,
            class,
            PCWSTR(wide(&extension.name).as_ptr()),
            WS_POPUP | WS_BORDER | WS_CLIPCHILDREN,
            anchor.x,
            anchor.y,
            width,
            height,
            Some(self.hwnd),
            None,
            Some(instance),
            None,
        )?;
        let id = self.next_id;
        self.next_id += 1;
        let popup = Popup {
            id,
            extension: extension.id.clone(),
            owner_tab,
            store: self.spaces.store,
            name: extension.name.clone(),
            bound: Default::default(),
            destination,
            hwnd,
            controller: None,
            anchor,
            scale: self.scale,
        };
        SetWindowLongPtrW(hwnd, GWLP_USERDATA, id as isize);
        browser::controller(
            self.hwnd,
            hwnd,
            id,
            env,
            self.spaces.store,
            self.private_folder.is_some(),
        )?;
        self.popup = Some(popup);
        Ok(())
    }
}

impl Popup {
    pub unsafe fn attach(&mut self, owner: HWND, ctrl: ICoreWebView2Controller) -> Result<()> {
        self.controller = Some(ctrl.clone());
        let web = ctrl.CoreWebView2()?;
        let id = self.id;
        let origin = format!("chrome-extension://{}/", self.extension);
        let manifest = format!("{origin}manifest.json");
        let mut token = 0;
        web.Settings()?.SetIsWebMessageEnabled(false)?;
        web.Settings()?.SetIsStatusBarEnabled(false)?;
        web.add_NavigationStarting(
            &NavigationStartingEventHandler::create(Box::new(move |_, args| {
                if let Some(args) = args {
                    let url = browser::take_string(|p| args.Uri(p))?;
                    if !url.starts_with(&origin) {
                        args.SetCancel(true)?;
                    }
                }
                Ok(())
            })),
            &mut token,
        )?;
        web.add_NewWindowRequested(
            &NewWindowRequestedEventHandler::create(Box::new(move |_, args| {
                if let Some(args) = args {
                    args.SetHandled(true)?;
                    let url = browser::take_string(|p| args.Uri(p))?;
                    let mut user = BOOL(0);
                    args.IsUserInitiated(&mut user)?;
                    if user.as_bool() && navigation::allowed(&url) {
                        emit(owner, Event::PopupLink(id, url));
                    }
                }
                Ok(())
            })),
            &mut token,
        )?;
        web.add_WindowCloseRequested(
            &WindowCloseRequestedEventHandler::create(Box::new(move |_, _| {
                emit(owner, Event::ClosePopup(id));
                Ok(())
            })),
            &mut token,
        )?;
        web.add_PermissionRequested(
            &PermissionRequestedEventHandler::create(Box::new(|_, args| {
                if let Some(args) = args {
                    args.SetState(COREWEBVIEW2_PERMISSION_STATE_DENY)?;
                }
                Ok(())
            })),
            &mut token,
        )?;
        ctrl.add_AcceleratorKeyPressed(
            &AcceleratorKeyPressedEventHandler::create(Box::new(move |_, args| {
                if let Some(args) = args {
                    let mut key = 0;
                    args.VirtualKey(&mut key)?;
                    if key == u32::from(VK_ESCAPE.0) {
                        args.SetHandled(true)?;
                        emit(owner, Event::ClosePopup(id));
                    }
                }
                Ok(())
            })),
            &mut token,
        )?;
        let first = manifest.clone();
        let bound = self.bound.clone();
        let destination = self.destination;
        let panel_only = destination == Destination::SidePanel;
        let mut discovery = true;
        web.add_NavigationCompleted(&NavigationCompletedEventHandler::create(Box::new(move |web,args| {
            let Some(web)=web else { return Ok(()); };
            let mut success=BOOL(0);
            if let Some(args)=args { args.IsSuccess(&mut success)?; }
            if !success.as_bool() { emit(owner,Event::ClosePopup(id)); return Ok(()); }
            if bound.get() { return Ok(()); }
            if !discovery {
                return web.ExecuteScript(PCWSTR(wide(include_str!("../target/web/popup-size.js")).as_ptr()),
                    &ExecuteScriptCompletedHandler::create(Box::new(move|_,json|{
                        emit(owner,Event::PopupSize(id,serde_json::from_str(&json).unwrap_or([400.,520.])));
                        Ok(())
                    })));
            }
            if browser::take_string(|p|web.Source(p))? != first { return Ok(()); }
            discovery=false;
            let script=include_str!("../target/web/extension-surfaces.js");
            let query=serde_json::json!({"expression":script,"awaitPromise":true,"returnByValue":true});
            web.CallDevToolsProtocolMethod(w!("Runtime.evaluate"),PCWSTR(wide(&query.to_string()).as_ptr()),&webview2_com::CallDevToolsProtocolMethodCompletedHandler::create(Box::new(move|status,data|{
                let response:serde_json::Value=serde_json::from_str(&data).unwrap_or_default();
                let info=&response["result"]["value"];
                let popup=info["popup"].as_str().filter(|path|!path.is_empty());
                let panel=info["panel"].as_str().filter(|path|!path.is_empty());
                if destination == Destination::Options {
                    emit(owner,Event::ExtensionOptions(id,info["options"].as_str().filter(|_| status.is_ok()).map(str::to_owned)));
                }else if let Some(path)=panel.filter(|_|status.is_ok() && (panel_only || popup.is_none() || info["actionPanel"]==true)) {
                    emit(owner,Event::BindExtensionPanel(id,path.to_owned()));
                }else{
                    emit(owner,Event::PopupPath(id,popup.filter(|_|status.is_ok() && !panel_only).map(str::to_owned)));
                }
                Ok(())
            })))?;
            Ok(())
        })), &mut token)?;
        let mut bounds = RECT::default();
        GetClientRect(self.hwnd, &mut bounds)?;
        ctrl.SetBounds(bounds)?;
        web.Navigate(PCWSTR(wide(&manifest).as_ptr()))
    }

    pub unsafe fn navigate(&self, path: &str) -> Result<()> {
        let path = path.trim_start_matches('/');
        if path.is_empty() || path.bytes().any(|b| b == b'\\' || b < 32) {
            return Err(Error::new(E_INVALIDARG, "Invalid extension popup path."));
        }
        let ctrl = self
            .controller
            .as_ref()
            .ok_or_else(|| Error::from(E_POINTER))?;
        ctrl.CoreWebView2()?.Navigate(PCWSTR(
            wide(&format!("chrome-extension://{}/{path}", self.extension)).as_ptr(),
        ))
    }
    pub unsafe fn present(&self, size: [f32; 2]) -> Result<()> {
        let ctrl = self
            .controller
            .as_ref()
            .ok_or_else(|| Error::from(E_POINTER))?;
        let mut info = MONITORINFO {
            cbSize: size_of::<MONITORINFO>() as u32,
            ..Default::default()
        };
        GetMonitorInfoW(
            MonitorFromPoint(self.anchor, MONITOR_DEFAULTTONEAREST),
            &mut info,
        )
        .ok()?;
        let work = info.rcWork;
        let width =
            ((size[0].clamp(80., 800.) * self.scale).ceil() as i32 + 2).min(work.right - work.left);
        let height =
            ((size[1].clamp(40., 600.) * self.scale).ceil() as i32 + 2).min(work.bottom - work.top);
        let x = self.anchor.x.clamp(work.left, work.right - width);
        let y = self.anchor.y.clamp(work.top, work.bottom - height);
        SetWindowPos(
            self.hwnd,
            Some(HWND_TOP),
            x,
            y,
            width,
            height,
            SWP_SHOWWINDOW,
        )?;
        let mut bounds = RECT::default();
        GetClientRect(self.hwnd, &mut bounds)?;
        ctrl.SetBounds(bounds)?;
        ctrl.SetIsVisible(true)?;
        ctrl.MoveFocus(COREWEBVIEW2_MOVE_FOCUS_REASON_PROGRAMMATIC)
    }
}
