use crate::*;

// Keep the preview's controller in its own child window above the original page.
pub struct Peek {
    pub page: Tab,
    pub(crate) owner: u64,
    host: HWND,
    keep: HWND,
    close: HWND,
    visible: Cell<bool>,
    pub preview_keys: Rc<Cell<bool>>,
}
impl Drop for Peek {
    fn drop(&mut self) {
        unsafe {
            if let Some(controller) = self.page.controller.take() {
                let _ = controller.Close();
            }
            let _ = DestroyWindow(self.host);
        }
    }
}
unsafe extern "system" fn proc(hwnd: HWND, msg: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    if msg == WM_COMMAND && matches!(w.0 & 0xffff, 1 | 2) {
        if let Ok(parent) = GetParent(hwnd) {
            emit(
                parent,
                Event::PeekControl(
                    GetWindowLongPtrW(hwnd, GWLP_USERDATA) as u64,
                    w.0 & 0xffff == 1,
                ),
            );
        }
        return LRESULT(0);
    }
    DefWindowProcW(hwnd, msg, w, l)
}
impl App {
    pub(crate) unsafe fn peek_link(&mut self, owner: u64, url: String, split: bool) -> Result<()> {
        if self.current().is_none_or(|t| t.id != owner) || !navigation::allowed(&url) {
            return Ok(());
        }
        if split {
            if !self.preferences.input.alt_split.get() {
                return Ok(());
            }
            self.add_tab(url)?;
            if let Some(other) = self.current().map(|t| t.id).filter(|id| *id != owner) {
                self.split = Some([owner, other]);
                self.layout();
            }
            return Ok(());
        }
        if !self.preferences.input.peek.get() {
            return Ok(());
        }
        self.show_peek(owner, url)
    }
    pub(crate) unsafe fn show_peek(&mut self, owner: u64, url: String) -> Result<()> {
        let env = self.env.as_ref().ok_or_else(|| Error::from(E_POINTER))?;
        self.peek.take();
        let instance = HINSTANCE(GetModuleHandleW(None)?.0);
        let class = w!("AerisLinkPeek");
        RegisterClassW(&WNDCLASSW {
            hInstance: instance,
            lpszClassName: class,
            lpfnWndProc: Some(proc),
            hCursor: LoadCursorW(None, IDC_ARROW)?,
            hbrBackground: GetSysColorBrush(COLOR_WINDOW),
            ..Default::default()
        });
        let host = CreateWindowExW(
            WS_EX_CONTROLPARENT,
            class,
            w!("Link preview"),
            WS_CHILD | WS_BORDER | WS_CLIPCHILDREN,
            0,
            0,
            10,
            10,
            Some(self.hwnd),
            None,
            Some(instance),
            None,
        )?;
        let id = self.next_id;
        self.next_id += 1;
        let mut peek = Peek {
            page: Tab::new(id, url, self.spaces.profile),
            owner,
            host,
            keep: HWND::default(),
            close: HWND::default(),
            visible: Cell::new(false),
            preview_keys: Rc::new(Cell::new(true)),
        };
        SetWindowLongPtrW(host, GWLP_USERDATA, id as isize);
        for (cmd, title, slot) in [
            (1, w!("Open as tab"), &mut peek.keep),
            (2, w!("Close"), &mut peek.close),
        ] {
            *slot = CreateWindowExW(
                WINDOW_EX_STYLE::default(),
                w!("BUTTON"),
                title,
                WS_CHILD | WS_VISIBLE | WS_TABSTOP,
                0,
                0,
                1,
                1,
                Some(host),
                Some(HMENU(cmd as *mut _)),
                Some(instance),
                None,
            )?;
            SendMessageW(
                *slot,
                WM_SETFONT,
                Some(WPARAM(GetStockObject(DEFAULT_GUI_FONT).0 as usize)),
                Some(LPARAM(0)),
            );
        }
        browser::controller(
            self.hwnd,
            host,
            id,
            env,
            self.spaces.store,
            self.private_folder.is_some(),
        )?;
        self.peek = Some(peek);
        self.layout();
        Ok(())
    }
    pub(crate) unsafe fn layout_peek(&self) {
        let Some(peek) = &self.peek else { return };
        let owner = self.current().is_some_and(|t| t.id == peek.owner);
        let visible =
            owner && !self.settings_open && !self.field_open && self.presentation.is_none();
        if !owner
            && (!self.preferences.input.peek_stays.get()
                || !self.tabs.iter().any(|t| t.id == peek.owner))
        {
            emit(self.hwnd, Event::PeekControl(peek.page.id, false));
        }
        if peek.visible.replace(visible) != visible {
            if let Some(web) = &peek.page.web {
                if let Ok(audio) = web.cast::<ICoreWebView2_8>() {
                    let _ = audio.SetIsMuted(!visible);
                }
                if !visible {
                    let _=web.ExecuteScript(w!("document.querySelectorAll('video,audio').forEach(media=>media.pause())"),None);
                }
            }
        }
        if !visible {
            let _ = ShowWindow(peek.host, SW_HIDE);
            return;
        }
        let horizontal = (self.content_right() - self.left()).max(1.);
        let vertical = (self.height - self.page_top()).max(1.);
        let width = (horizontal - 48.).clamp(1., 860.);
        let height = (vertical - 48.).clamp(1., 640.);
        let px = |dip: f32| (dip * self.scale).round() as i32;
        let _ = SetWindowPos(
            peek.host,
            Some(HWND_TOP),
            px(self.left() + (horizontal - width) / 2.),
            px(self.page_top() + (vertical - height) / 2.),
            px(width),
            px(height),
            SWP_NOACTIVATE | SWP_SHOWWINDOW,
        );
        let _ = SetWindowPos(
            peek.keep,
            None,
            px(8.),
            px(4.),
            px(104.),
            px(26.),
            SWP_NOZORDER | SWP_NOACTIVATE,
        );
        let _ = SetWindowPos(
            peek.close,
            None,
            px((width - 78.).max(115.)),
            px(4.),
            px(70.),
            px(26.),
            SWP_NOZORDER | SWP_NOACTIVATE,
        );
        if let Some(ctrl) = &peek.page.controller {
            let _ = ctrl.SetBounds(RECT {
                left: 0,
                top: px(34.),
                right: px(width) - 2,
                bottom: px(height) - 2,
            });
            let _ = ctrl.SetIsVisible(true);
        }
    }
    pub(crate) unsafe fn finish_peek(&mut self, id: u64, keep: bool) -> Result<()> {
        if self.peek.as_ref().is_some_and(|p| p.page.id == id) {
            if keep && self.tabs.len() >= 32 {
                self.status = "This space has reached its tab limit.".into();
                return Ok(());
            }
            if keep {
                let preview = self.peek.as_ref().unwrap();
                let Some(controller) = preview.page.controller.as_ref() else {
                    return Ok(());
                };
                controller.SetParentWindow(self.hwnd)?;
                let mut preview = self.peek.take().unwrap();
                preview.preview_keys.set(false);
                let profile = preview.page.profile;
                let page =
                    std::mem::replace(&mut preview.page, Tab::new(0, String::new(), profile));
                self.tabs.insert(self.active + 1, page);
                self.active += 1;
                self.reveal_active();
            } else {
                self.peek.take();
            }
            self.layout();
            self.focus_page();
            self.invalidate();
        }
        Ok(())
    }
}
