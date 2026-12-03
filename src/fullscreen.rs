use crate::*;

pub struct Presentation {
    placement: WINDOWPLACEMENT,
    style: isize,
    manual: bool,
    pub page: Option<u64>,
}

impl App {
    pub(crate) unsafe fn enter_fullscreen(
        &mut self,
        manual: bool,
        page: Option<u64>,
    ) -> Result<()> {
        if let Some(mode) = &mut self.presentation {
            mode.page = page;
            self.layout();
            return Ok(());
        }
        let mut placement = WINDOWPLACEMENT {
            length: size_of::<WINDOWPLACEMENT>() as u32,
            ..Default::default()
        };
        GetWindowPlacement(self.hwnd, &mut placement)?;
        let mut monitor = MONITORINFO {
            cbSize: size_of::<MONITORINFO>() as u32,
            ..Default::default()
        };
        GetMonitorInfoW(
            MonitorFromWindow(self.hwnd, MONITOR_DEFAULTTONEAREST),
            &mut monitor,
        )
        .ok()?;
        let area = monitor.rcMonitor;
        // The placement owns minimized/maximized state. Reapplying WS_MAXIMIZE
        // after SW_RESTORE would clamp the borderless client to the work area.
        let style =
            GetWindowLongPtrW(self.hwnd, GWL_STYLE) & !((WS_MAXIMIZE | WS_MINIMIZE).0 as isize);
        self.presentation = Some(Presentation {
            placement,
            style,
            manual,
            page,
        });
        if IsZoomed(self.hwnd).as_bool() {
            let _ = ShowWindow(self.hwnd, SW_RESTORE);
        }
        SetWindowLongPtrW(self.hwnd, GWL_STYLE, style & !(WS_THICKFRAME.0 as isize));
        let result = SetWindowPos(
            self.hwnd,
            Some(HWND_TOP),
            area.left,
            area.top,
            area.right - area.left,
            area.bottom - area.top,
            SWP_FRAMECHANGED | SWP_NOACTIVATE,
        );
        if let Err(error) = result {
            self.leave_fullscreen()?;
            return Err(error);
        }
        self.backdrop();
        self.resize();
        self.layout();
        self.invalidate();
        Ok(())
    }
    pub(crate) unsafe fn leave_fullscreen(&mut self) -> Result<()> {
        self.clear_fullscreen_reminder();
        let Some(mode) = self.presentation.take() else {
            return Ok(());
        };
        if let Some(web) = mode
            .page
            .and_then(|id| self.pages().find(|t| t.id == id))
            .and_then(|t| t.web.as_ref())
        {
            let _ = web.ExecuteScript(
                w!("if(document.fullscreenElement)document.exitFullscreen().catch(()=>{})"),
                None,
            );
        }
        SetWindowLongPtrW(self.hwnd, GWL_STYLE, mode.style);
        SetWindowPlacement(self.hwnd, &mode.placement)?;
        SetWindowPos(
            self.hwnd,
            None,
            0,
            0,
            0,
            0,
            SWP_NOACTIVATE | SWP_NOZORDER | SWP_NOMOVE | SWP_NOSIZE | SWP_FRAMECHANGED,
        )?;
        self.backdrop();
        self.resize();
        self.layout();
        self.invalidate();
        Ok(())
    }
    pub(crate) unsafe fn fullscreen_page(&mut self, id: u64, shown: bool) -> Result<()> {
        if self.floating_video.as_ref().is_some_and(|p| p.id == id) {
            return Ok(());
        }
        if self.detached.as_ref().is_some_and(|d| d.id == id) {
            if !shown {
                self.close_detached()?;
            }
            return Ok(());
        }
        if shown {
            if self.current().is_some_and(|t| t.id == id)
                && !self.field_open
                && !self.settings_open
                && GetForegroundWindow() == self.hwnd
            {
                self.find = None;
                if self.browser_options.get().separate_fullscreen
                    && self.presentation.is_none()
                    && self.detached.is_none()
                {
                    self.detach_fullscreen(id)?;
                } else {
                    self.enter_fullscreen(false, Some(id))?;
                }
            }
        } else if let Some(mode) = self
            .presentation
            .as_mut()
            .filter(|mode| mode.page == Some(id))
        {
            mode.page = None;
            if mode.manual {
                self.layout();
                self.invalidate();
            } else {
                self.leave_fullscreen()?;
            }
        }
        Ok(())
    }
    pub(crate) fn fullscreen_tab(&self) -> Option<u64> {
        self.presentation.as_ref().and_then(|mode| mode.page)
    }
}

pub struct Detached {
    pub id: u64,
    window: HWND,
    controller: ICoreWebView2Controller,
}
impl Detached {
    pub(crate) unsafe fn activate(&self) {
        let _ = SetForegroundWindow(self.window);
    }
    pub(crate) unsafe fn close_window(self) {
        let _ = DestroyWindow(self.window);
    }
}
unsafe extern "system" fn player_proc(hwnd: HWND, msg: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    if msg == WM_CLOSE {
        let owner = HWND(GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut _);
        if !owner.is_invalid() {
            emit(owner, Event::LeaveDetached);
            return LRESULT(0);
        }
    }
    DefWindowProcW(hwnd, msg, w, l)
}
impl App {
    pub(crate) unsafe fn escape_target(&self) -> bool {
        self.presentation.is_some()
            || self
                .detached
                .as_ref()
                .is_some_and(|d| GetForegroundWindow() == d.window)
    }
    pub(crate) unsafe fn clear_fullscreen_reminder(&mut self) {
        if let Some((hint, _)) = self.fullscreen_reminder.take() {
            let _ = DestroyWindow(hint);
        }
        let _ = KillTimer(Some(self.hwnd), 81);
    }
    pub(crate) unsafe fn escape_fullscreen(&mut self) -> Result<()> {
        if !self.escape_target() {
            return Ok(());
        }
        let second = self
            .fullscreen_reminder
            .is_some_and(|(_, since)| since.elapsed().as_millis() < 1800);
        self.clear_fullscreen_reminder();
        if self.browser_options.get().escape_twice && !second {
            let owner = self.detached.as_ref().map_or(self.hwnd, |d| d.window);
            let mut area = RECT::default();
            GetWindowRect(owner, &mut area)?;
            let width = (270. * self.scale) as i32;
            let hint = CreateWindowExW(
                WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE | WS_EX_TOPMOST,
                w!("STATIC"),
                w!("Press Esc again to leave full screen"),
                WS_POPUP | WS_BORDER | WINDOW_STYLE(0x201),
                (area.left + area.right - width) / 2,
                area.top + (28. * self.scale) as i32,
                width,
                (42. * self.scale) as i32,
                Some(owner),
                None,
                None,
                None,
            )?;
            native_bubbles::attach(hint, native_bubbles::Role::Hint);
            let _ = ShowWindow(hint, SW_SHOWNOACTIVATE);
            self.fullscreen_reminder = Some((hint, Instant::now()));
            SetTimer(Some(self.hwnd), 81, 1800, None);
            return Ok(());
        }
        if self.detached.is_some() {
            self.close_detached()
        } else {
            self.leave_fullscreen()
        }
    }
    unsafe fn detach_fullscreen(&mut self, id: u64) -> Result<()> {
        let Some(ctrl) = self
            .tabs
            .iter()
            .find(|t| t.id == id)
            .and_then(|t| t.controller.clone())
        else {
            return Ok(());
        };
        let instance = HINSTANCE(GetModuleHandleW(None)?.0);
        let class = w!("AerisFullscreenPlayer");
        let _ = RegisterClassW(&WNDCLASSW {
            lpfnWndProc: Some(player_proc),
            lpszClassName: class,
            hInstance: instance,
            hCursor: LoadCursorW(None, IDC_ARROW)?,
            ..Default::default()
        });
        let mut info = MONITORINFO {
            cbSize: size_of::<MONITORINFO>() as u32,
            ..Default::default()
        };
        GetMonitorInfoW(
            MonitorFromWindow(self.hwnd, MONITOR_DEFAULTTONEAREST),
            &mut info,
        )
        .ok()?;
        let area = info.rcMonitor;
        let width = area.right - area.left;
        let height = area.bottom - area.top;
        let hwnd = CreateWindowExW(
            WS_EX_APPWINDOW,
            class,
            w!("Full screen — Search"),
            WS_POPUP | WS_CLIPCHILDREN,
            area.left,
            area.top,
            width,
            height,
            None,
            None,
            Some(instance),
            None,
        )?;
        SetWindowLongPtrW(hwnd, GWLP_USERDATA, self.hwnd.0 as isize);
        let configured = (|| -> Result<()> {
            ctrl.SetParentWindow(hwnd)?;
            ctrl.NotifyParentWindowPositionChanged()?;
            ctrl.SetBounds(RECT {
                left: 0,
                top: 0,
                right: width,
                bottom: height,
            })?;
            ctrl.SetIsVisible(true)
        })();
        if let Err(error) = configured {
            let _ = ctrl.SetParentWindow(self.host);
            let _ = DestroyWindow(hwnd);
            self.layout();
            return Err(error);
        }
        self.detached = Some(Detached {
            id,
            window: hwnd,
            controller: ctrl,
        });
        if let Some(other) = self.tabs.iter().position(|t| t.id != id) {
            self.action(Action::Select(other))?;
        } else {
            self.add_tab(navigation::HOME.to_owned())?;
        }
        let _ = ShowWindow(hwnd, SW_SHOW);
        let _ = SetForegroundWindow(hwnd);
        Ok(())
    }
    pub(crate) unsafe fn close_detached(&mut self) -> Result<()> {
        let Some(detached) = self.detached.take() else {
            return Ok(());
        };
        self.clear_fullscreen_reminder();
        let _ = detached.controller.SetParentWindow(self.host);
        if let Ok(web) = detached.controller.CoreWebView2() {
            let _ = web.ExecuteScript(
                w!("if(document.fullscreenElement)document.exitFullscreen().catch(()=>{})"),
                None,
            );
        }
        let _ = DestroyWindow(detached.window);
        self.layout();
        Ok(())
    }
}
