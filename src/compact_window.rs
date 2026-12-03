//! Keep an external link's existing WebView when expanding its compact window.
use crate::*;

pub(crate) const BUTTON_ID: usize = 0x764;

pub(crate) unsafe fn create_button(owner: HWND) -> Result<()> {
    let button = CreateWindowExW(
        WINDOW_EX_STYLE(0),
        w!("BUTTON"),
        w!("Open in Silune"),
        WS_CHILD | WS_TABSTOP | WINDOW_STYLE(BS_PUSHBUTTON as u32),
        0,
        0,
        0,
        0,
        Some(owner),
        Some(HMENU(BUTTON_ID as _)),
        None,
        None,
    )?;
    native_buttons::attach(button, false);
    SendMessageW(
        button,
        WM_SETFONT,
        Some(WPARAM(GetStockObject(DEFAULT_GUI_FONT).0 as usize)),
        None,
    );
    Ok(())
}

impl App {
    pub(crate) unsafe fn compact_card_action(&mut self, key: u32) -> Result<()> {
        match key {
            0x57 => PostMessageW(Some(self.hwnd), WM_CLOSE, WPARAM(0), LPARAM(0)),
            0x52 => self.action(Action::Reload),
            0x4d => {
                if let Some(tab) = self.current() {
                    tab.set_muted(!tab.muted.get())?;
                }
                self.invalidate();
                Ok(())
            }
            0x4f => self.keep_compact(),
            _ => Ok(()),
        }
    }

    pub(crate) fn compact_header(&self) -> bool {
        self.quick_window
            && !self.field_open
            && !self.settings_open
            && !self.workspace.cycle.visible
            && self.fullscreen_tab().is_none()
            && self
                .current()
                .is_some_and(|tab| shield::host(&tab.url).is_some())
    }

    pub(crate) unsafe fn layout_compact_button(&self) {
        if !self.quick_window {
            return;
        }
        let Ok(button) = GetDlgItem(Some(self.hwnd), BUTTON_ID as i32) else {
            return;
        };
        if self.compact_header() {
            let px = |v: f32| (v * self.scale).round() as i32;
            let _ = SetWindowPos(
                button,
                Some(HWND_TOP),
                px(self.width - 128.),
                px(9.),
                px(116.),
                px(31.),
                SWP_NOACTIVATE | SWP_SHOWWINDOW,
            );
        } else {
            let _ = ShowWindow(button, SW_HIDE);
        }
    }

    // Restore the claimed window slot only when keeping the preview or switching away
    // from its Space. Reinsert the live Tab objects without recreating their controllers.
    pub(crate) unsafe fn attach_compact_session(&mut self) -> Result<bool> {
        let Some(state) = self.compact_saved.take() else {
            return Ok(true);
        };
        let saved = crate::session::StoredTabs::read(&state);
        if saved.entries.len() + self.tabs.len() > 32 {
            self.compact_saved = Some(state);
            MessageBoxW(
                Some(self.hwnd),
                w!("Keeping this window would exceed the limit of 32 tabs in this Space."),
                w!("Open in Silune"),
                MB_OK | MB_ICONINFORMATION,
            );
            return Ok(false);
        }
        let live = std::mem::take(&mut self.tabs);
        let live_active = self.active;
        let live_split = self.split.take();
        let live_ratio = self.split_ratio;
        let folded = std::mem::take(&mut self.spaces.folded);
        if let Err(error) = self.restore_tab_entries(&state, &saved) {
            self.tabs = live;
            self.split = live_split;
            self.split_ratio = live_ratio;
            self.spaces.folded = folded;
            self.compact_saved = Some(state);
            return Err(error);
        }
        if !live.is_empty() {
            self.active = self.tabs.len() + live_active;
        } else if !self.tabs.is_empty() {
            self.active = saved.active;
        }
        self.tabs.extend(live);
        if live_split.is_some() {
            self.split = live_split;
            self.split_ratio = live_ratio;
        }
        self.spaces.folded.extend(folded);
        if self.side_panel.is_none() {
            if let Some(url) = state["side_panel"]
                .as_str()
                .filter(|url| navigation::allowed(url) || library::panel(url))
            {
                self.open_panel(crate::session::restored_url(url).to_owned())?;
            }
        }
        Ok(true)
    }

    pub(crate) unsafe fn keep_compact(&mut self) -> Result<()> {
        if !self.compact_header() || !self.attach_compact_session()? {
            return Ok(());
        }
        if let Ok(button) = GetDlgItem(Some(self.hwnd), BUTTON_ID as i32) {
            DestroyWindow(button)?;
        }
        self.quick_window = false;
        let _ = SetWindowTextW(self.hwnd, w!("Silune"));
        COMPACT_WINDOW.set(false);
        self.data_version = 0;
        if !IsZoomed(self.hwnd).as_bool() {
            let mut info = MONITORINFO {
                cbSize: size_of::<MONITORINFO>() as u32,
                ..Default::default()
            };
            GetMonitorInfoW(
                MonitorFromWindow(self.hwnd, MONITOR_DEFAULTTONEAREST),
                &mut info,
            )
            .ok()?;
            let mut rect = RECT::default();
            GetWindowRect(self.hwnd, &mut rect)?;
            let area = info.rcWork;
            let width = ((1200. * self.scale) as i32)
                .max(rect.right - rect.left)
                .min(area.right - area.left);
            let height = ((820. * self.scale) as i32)
                .max(rect.bottom - rect.top)
                .min(area.bottom - area.top);
            SetWindowPos(
                self.hwnd,
                None,
                rect.left.clamp(area.left, area.right - width),
                rect.top.clamp(area.top, area.bottom - height),
                width,
                height,
                SWP_NOZORDER | SWP_NOACTIVATE,
            )?;
        }
        self.resize_surface();
        self.reveal_active();
        self.focus_page();
        self.save_session().map_err(spaces::database_error)
    }
}
