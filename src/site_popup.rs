use crate::*;

pub struct Request {
    args: ICoreWebView2NewWindowRequestedEventArgs,
    deferral: Option<ICoreWebView2Deferral>,
}

impl Request {
    pub unsafe fn new(args: ICoreWebView2NewWindowRequestedEventArgs) -> Result<Self> {
        let deferral = args.GetDeferral()?;
        Ok(Self {
            args,
            deferral: Some(deferral),
        })
    }
    unsafe fn assign(mut self, web: &ICoreWebView2) -> Result<()> {
        self.args.SetNewWindow(web)?;
        self.deferral.take().unwrap().Complete()
    }
}
impl Drop for Request {
    fn drop(&mut self) {
        if let Some(guard) = self.deferral.take() {
            unsafe {
                let _ = guard.Complete();
            }
        }
    }
}

pub struct Popup {
    pub hwnd: HWND,
    pub page: Tab,
    pub space: i64,
    pub call_opener: Option<u64>,
    request: Option<Request>,
}
impl Drop for Popup {
    fn drop(&mut self) {
        unsafe {
            if let Some(controller) = self.page.controller.take() {
                let _ = controller.Close();
            }
            if IsWindow(Some(self.hwnd)).as_bool() {
                let _ = DestroyWindow(self.hwnd);
            }
        }
    }
}
unsafe extern "system" fn window_proc(hwnd: HWND, msg: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    let owner = HWND(GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut _);
    if !owner.is_invalid() {
        match msg {
            WM_CLOSE => {
                emit(owner, Event::CloseSitePopup(hwnd));
                return LRESULT(0);
            }
            WM_SIZE | WM_MOVE | WM_DPICHANGED => emit(owner, Event::ResizeSitePopup(hwnd)),
            _ => {}
        }
    }
    DefWindowProcW(hwnd, msg, w, l)
}
fn caption(url: &str) -> String {
    let origin = url.split_once("://").and_then(|(scheme, rest)| {
        let authority = rest.split(['/', '?', '#']).next()?.rsplit('@').next()?;
        Some(format!("{scheme}://{authority}"))
    });
    origin.map_or_else(
        || "Search website window".into(),
        |origin| format!("{origin} — Search"),
    )
}
impl Popup {
    pub unsafe fn location(&mut self, url: String) -> Result<()> {
        if self.call_opener.is_some() && url != "about:blank" && !meet_window::allowed(&url) {
            SetWindowPos(
                self.hwnd,
                Some(HWND_NOTOPMOST),
                0,
                0,
                0,
                0,
                SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
            )?;
            self.call_opener = None;
        }
        if url != "about:blank" {
            SetWindowTextW(self.hwnd, PCWSTR(wide(&caption(&url)).as_ptr()))?;
        }
        self.page.url = url;
        Ok(())
    }
    pub unsafe fn resize(&self) -> Result<()> {
        if let Some(controller) = &self.page.controller {
            let mut client = RECT::default();
            GetClientRect(self.hwnd, &mut client)?;
            controller.SetBounds(client)?;
            controller.NotifyParentWindowPositionChanged()?;
        }
        Ok(())
    }
    pub unsafe fn attach(
        &mut self,
        controller: ICoreWebView2Controller,
        web: ICoreWebView2,
    ) -> Result<()> {
        self.page.controller = Some(controller.clone());
        self.page.web = Some(web.clone());
        self.resize()?;
        self.request
            .take()
            .ok_or_else(|| Error::from(E_UNEXPECTED))?
            .assign(&web)?;
        controller.SetIsVisible(true)?;
        if self.call_opener.is_some() {
            SetWindowPos(
                self.hwnd,
                Some(HWND_TOPMOST),
                0,
                0,
                0,
                0,
                SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
            )?;
        }
        let _ = ShowWindow(self.hwnd, SW_SHOW);
        let _ = controller.MoveFocus(COREWEBVIEW2_MOVE_FOCUS_REASON_PROGRAMMATIC);
        Ok(())
    }
}

impl App {
    pub(crate) unsafe fn open_site_popup(
        &mut self,
        opener: u64,
        url: String,
        request: Request,
    ) -> Result<()> {
        // A website beside the page opens user-initiated windows as ordinary tabs.
        if self
            .side_panel
            .as_ref()
            .is_some_and(|page| page.id == opener)
        {
            if shield::host(&url).is_some() {
                self.add_tab(url)?;
            }
            return Ok(());
        }
        let Some(source) = self.pages().find(|t| t.id == opener) else {
            return Ok(());
        };
        let profile = source.profile;
        let opener_web = source.web.as_ref().ok_or_else(|| Error::from(E_POINTER))?;
        let original = browser::take_string(|out| opener_web.Source(out))?;
        let call = self.browser_options.get().meet_window
            && url == "about:blank"
            && meet_window::allowed(&original)
            && request
                .args
                .cast::<ICoreWebView2NewWindowRequestedEventArgs2>()
                .is_ok_and(|a| {
                    browser::take_string(|v| a.Name(v))
                        .is_ok_and(|v| v == "aeris-meet-call-controls")
                });
        let store = opener_web.cast::<ICoreWebView2_13>()?.Profile()?;
        let name = browser::take_string(|p| store.ProfileName(p))?;
        let mut private = BOOL(0);
        store.IsInPrivateModeEnabled(&mut private)?;
        let space = self
            .site_popups
            .iter()
            .find(|p| p.page.id == opener)
            .map(|p| p.space)
            .or_else(|| {
                self.spaces
                    .parked
                    .iter()
                    .find(|(_, deck)| deck.pages().any(|t| t.id == opener))
                    .map(|(id, _)| *id)
            })
            .unwrap_or(self.spaces.id);
        if !self.browser_options.get().site_popups {
            drop(request);
            self.switch_space(space)?;
            self.open_site_link(opener, url, false, true)?;
            return Ok(());
        }
        let env = self.env.as_ref().ok_or_else(|| Error::from(E_POINTER))?;
        let features = request.args.WindowFeatures()?;
        let (mut width, mut height, mut x, mut y) = (0, 0, 0, 0);
        let mut placed = BOOL(0);
        features.Width(&mut width)?;
        features.Height(&mut height)?;
        if call {
            width = width.clamp(160, 900);
            height = height.clamp(100, 720);
        }
        features.HasPosition(&mut placed)?;
        if placed.as_bool() {
            features.Left(&mut x)?;
            features.Top(&mut y)?;
        }
        let owner = self
            .site_popups
            .iter()
            .find(|p| p.page.id == opener)
            .map_or(self.hwnd, |p| p.hwnd);
        let mut info = MONITORINFO {
            cbSize: size_of::<MONITORINFO>() as u32,
            ..Default::default()
        };
        GetMonitorInfoW(
            MonitorFromWindow(owner, MONITOR_DEFAULTTONEAREST),
            &mut info,
        )
        .ok()?;
        let work = info.rcWork;
        let dpi = GetDpiForWindow(owner);
        let pixels = |n: u32| ((n.min(32000) as u64 * u64::from(dpi) + 48) / 96) as i32;
        let style = WS_OVERLAPPEDWINDOW | WS_CLIPCHILDREN;
        let mut bounds = RECT {
            left: 0,
            top: 0,
            right: pixels(width.max(100)),
            bottom: pixels(height.max(100)),
        };
        AdjustWindowRectExForDpi(&mut bounds, style, false, WS_EX_APPWINDOW, dpi)?;
        let w = (bounds.right - bounds.left).min(work.right - work.left);
        let h = (bounds.bottom - bounds.top).min(work.bottom - work.top);
        let x = if placed.as_bool() {
            x as i32
        } else {
            work.left + (work.right - work.left - w) / 2
        };
        let y = if placed.as_bool() {
            y as i32
        } else {
            work.top + (work.bottom - work.top - h) / 2
        };
        let instance = HINSTANCE(GetModuleHandleW(None)?.0);
        let class = w!("AerisSitePopup");
        let _ = RegisterClassW(&WNDCLASSW {
            lpfnWndProc: Some(window_proc),
            hInstance: instance,
            hCursor: LoadCursorW(None, IDC_ARROW)?,
            lpszClassName: class,
            ..Default::default()
        });
        let hwnd = CreateWindowExW(
            WS_EX_APPWINDOW,
            class,
            PCWSTR(wide(&caption(&original)).as_ptr()),
            style,
            x.clamp(work.left, work.right - w),
            y.clamp(work.top, work.bottom - h),
            w,
            h,
            Some(owner),
            None,
            Some(instance),
            None,
        )?;
        native_bubbles::attach(hwnd, native_bubbles::Role::Frame);
        SetWindowLongPtrW(hwnd, GWLP_USERDATA, self.hwnd.0 as isize);
        let id = self.next_id;
        self.next_id += 1;
        let popup = Popup {
            hwnd,
            page: Tab::new(id, url, profile),
            space,
            call_opener: call.then_some(opener),
            request: Some(request),
        };
        browser::controller_for_profile(self.hwnd, hwnd, id, env, Some(&name), private.as_bool())?;
        self.site_popups.push(popup);
        Ok(())
    }
}
