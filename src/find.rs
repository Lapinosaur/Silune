use crate::*;
use webview2_com::{
    FindActiveMatchIndexChangedEventHandler, FindMatchCountChangedEventHandler,
    FindStartCompletedHandler,
};

const FIELD: u16 = 1;
const PREVIOUS: u16 = 3;
const NEXT: u16 = 4;
const OPTIONS: u16 = 5;
const CLOSE: u16 = 6;

#[derive(Clone, Copy)]
pub enum Command {
    Open,
    Search,
    Next,
    Previous,
    Options,
    Close,
    Status,
}

unsafe extern "system" fn pane_proc(hwnd: HWND, message: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    if message == WM_COMMAND {
        let notification = (wp.0 >> 16) as u16;
        let action = match (wp.0 as u16, notification) {
            (FIELD, code) if u32::from(code) == EN_CHANGE => Some(Command::Search),
            (PREVIOUS, 0) => Some(Command::Previous),
            (NEXT, 0) => Some(Command::Next),
            (OPTIONS, 0) => Some(Command::Options),
            (CLOSE, 0) => Some(Command::Close),
            _ => None,
        };
        if let (Some(action), Ok(owner)) = (action, GetParent(hwnd)) {
            emit(owner, Event::Action(Action::Find(action)));
        }
        return LRESULT(0);
    }
    if message == WM_DRAWITEM && lp.0 != 0 {
        let draw = &*(lp.0 as *const DRAWITEMSTRUCT);
        let icon = match draw.CtlID as u16 {
            PREVIOUS => "⌃",
            NEXT => "⌄",
            OPTIONS => "···",
            CLOSE => "×",
            _ => return LRESULT(0),
        };
        let dark = GetWindowLongPtrW(hwnd, GWLP_USERDATA) != 0;
        let pressed = draw.itemState.0 & (ODS_SELECTED.0 | ODS_HOTLIGHT.0) != 0;
        let bg = match (dark, pressed) {
            (true, true) => 0x454545,
            (true, false) => 0x282828,
            (false, true) => 0xe6e6e6,
            (false, false) => 0xfafafa,
        };
        SetDCBrushColor(draw.hDC, COLORREF(bg));
        FillRect(draw.hDC, &draw.rcItem, HBRUSH(GetStockObject(DC_BRUSH).0));
        SetBkMode(draw.hDC, TRANSPARENT);
        SetTextColor(draw.hDC, COLORREF(if dark { 0xe5e5e5 } else { 0x424242 }));
        let font = SendMessageW(draw.hwndItem, WM_GETFONT, None, None);
        let previous = SelectObject(draw.hDC, HGDIOBJ(font.0 as _));
        let mut bounds = draw.rcItem;
        DrawTextW(
            draw.hDC,
            &mut icon.encode_utf16().collect::<Vec<_>>(),
            &mut bounds,
            DT_CENTER | DT_VCENTER | DT_SINGLELINE | DT_NOPREFIX,
        );
        if !previous.is_invalid() {
            SelectObject(draw.hDC, previous);
        }
        if draw.itemState.0 & ODS_FOCUS.0 != 0 {
            let _ = DrawFocusRect(draw.hDC, &bounds);
        }
        return LRESULT(1);
    }
    if matches!(message, WM_ERASEBKGND | WM_CTLCOLORSTATIC | WM_CTLCOLOREDIT) {
        let dark = GetWindowLongPtrW(hwnd, GWLP_USERDATA) != 0;
        let bg = COLORREF(if dark { 0x282828 } else { 0xfafafa });
        let dc = HDC(wp.0 as _);
        SetDCBrushColor(dc, bg);
        let brush = GetStockObject(DC_BRUSH);
        if message == WM_ERASEBKGND {
            let mut bounds = RECT::default();
            let _ = GetClientRect(hwnd, &mut bounds);
            FillRect(dc, &bounds, HBRUSH(brush.0));
            return LRESULT(1);
        }
        SetBkColor(dc, bg);
        SetTextColor(dc, COLORREF(if dark { 0xffffff } else { 0x171717 }));
        return LRESULT(brush.0 as isize);
    }
    DefWindowProcW(hwnd, message, wp, lp)
}

pub struct Panel {
    owner: HWND,
    pub tab: u64,
    store: i64,
    hwnd: HWND,
    pub field: HWND,
    status: HWND,
    buttons: Vec<HWND>,
    pub engine: ICoreWebView2Find,
    pub options: ICoreWebView2FindOptions,
    tokens: Vec<i64>,
}
impl Drop for Panel {
    fn drop(&mut self) {
        unsafe {
            if let Some(t) = self.tokens.first() {
                let _ = self.engine.remove_MatchCountChanged(*t);
            }
            if let Some(t) = self.tokens.get(1) {
                let _ = self.engine.remove_ActiveMatchIndexChanged(*t);
            }
            let _ = self.engine.Stop();
            if IsWindow(Some(self.hwnd)).as_bool() {
                let _ = DestroyWindow(self.hwnd);
            }
        }
    }
}
impl Panel {
    unsafe fn open(app: &App) -> Result<Self> {
        let tab = app
            .current()
            .ok_or_else(|| Error::new(E_FAIL, "The page is still opening."))?;
        let engine = tab
            .web
            .as_ref()
            .ok_or_else(|| Error::new(E_FAIL, "The page is still opening."))?
            .cast::<ICoreWebView2_28>()?
            .Find()?;
        let options = app
            .env
            .as_ref()
            .ok_or_else(|| Error::new(E_FAIL, "The page is still opening."))?
            .cast::<ICoreWebView2Environment15>()?
            .CreateFindOptions()?;
        options.SetSuppressDefaultFindDialog(true)?;
        options.SetShouldHighlightAllMatches(true)?;
        let instance = HINSTANCE(GetModuleHandleW(None)?.0);
        let class = WNDCLASSW {
            lpfnWndProc: Some(pane_proc),
            hInstance: instance,
            lpszClassName: w!("AerisFindPanel"),
            hCursor: LoadCursorW(None, IDC_ARROW)?,
            ..Default::default()
        };
        RegisterClassW(&class);
        let owner = app.hwnd;
        let hwnd = CreateWindowExW(
            WS_EX_CONTROLPARENT,
            class.lpszClassName,
            w!("Find on Page"),
            WS_CHILD | WS_CLIPCHILDREN,
            0,
            0,
            1,
            1,
            Some(owner),
            None,
            Some(instance),
            None,
        )?;
        let mut panel = Self {
            owner,
            hwnd,
            tab: tab.id,
            store: app.spaces.store,
            engine,
            options,
            field: HWND::default(),
            status: HWND::default(),
            buttons: Vec::new(),
            tokens: Vec::new(),
        };
        let child = |class: PCWSTR, label: PCWSTR, style: WINDOW_STYLE, id: u16| -> Result<HWND> {
            let control = CreateWindowExW(
                WINDOW_EX_STYLE(0),
                class,
                label,
                WS_CHILD | WS_VISIBLE | style,
                0,
                0,
                1,
                1,
                Some(hwnd),
                Some(HMENU(id as usize as _)),
                Some(instance),
                None,
            )?;
            dpi::assign_font(control, app.font);
            Ok(control)
        };
        panel.field = child(
            w!("EDIT"),
            w!(""),
            WS_TABSTOP | WINDOW_STYLE(ES_AUTOHSCROLL as u32),
            FIELD,
        )?;
        SendMessageW(
            panel.field,
            EM_SETCUEBANNER,
            Some(WPARAM(1)),
            Some(LPARAM(w!("Find on page").0 as isize)),
        );
        panel.status = child(w!("STATIC"), w!(""), WINDOW_STYLE(0), 2)?;
        for (label, id) in [
            (w!("Previous match"), PREVIOUS),
            (w!("Next match"), NEXT),
            (w!("Search options"), OPTIONS),
            (w!("Close Find on Page"), CLOSE),
        ] {
            panel.buttons.push(child(
                w!("BUTTON"),
                label,
                WS_TABSTOP | WINDOW_STYLE(BS_OWNERDRAW as u32),
                id,
            )?);
        }
        let mut token = 0;
        panel.engine.add_MatchCountChanged(
            &FindMatchCountChangedEventHandler::create(Box::new(move |_, _| {
                emit(owner, Event::Action(Action::Find(Command::Status)));
                Ok(())
            })),
            &mut token,
        )?;
        panel.tokens.push(token);
        panel.engine.add_ActiveMatchIndexChanged(
            &FindActiveMatchIndexChangedEventHandler::create(Box::new(move |_, _| {
                emit(owner, Event::Action(Action::Find(Command::Status)));
                Ok(())
            })),
            &mut token,
        )?;
        panel.tokens.push(token);
        Ok(panel)
    }
    pub unsafe fn set_font(&self, font: HFONT) {
        for h in [self.field, self.status]
            .into_iter()
            .chain(self.buttons.iter().copied())
        {
            dpi::assign_font(h, font);
        }
    }

    pub unsafe fn layout(&self, app: &App) {
        if app.field_open || app.settings_open || app.current().is_none_or(|t| t.id != self.tab) {
            let _ = ShowWindow(self.hwnd, SW_HIDE);
            return;
        }
        let Some(controller) = app.current().and_then(|t| t.controller.as_ref()) else {
            return;
        };
        let mut page = RECT::default();
        if controller.Bounds(&mut page).is_err() {
            return;
        }
        let host = app.bounds();
        let px = |n: f32| (n * app.scale).round() as i32;
        let available = (page.right - page.left) as f32 / app.scale;
        let narrow = available < 290.;
        let leading = if narrow { 10. } else { 16. };
        let trailing = if narrow { 6. } else { 8. };
        let count = if narrow { 2 } else { 4 };
        let label = omnibox::field_text(self.status);
        let status = if label.is_empty() {
            0.
        } else {
            app.graphics.label_width(&label, 13.).ceil() + 4.
        };
        let controls = count as f32 * 30. - 6.;
        let fixed = leading + trailing + controls + 6. + if status > 0. { status + 6. } else { 0. };
        let field = (available - if narrow { 80. } else { 130. }).clamp(40., 160.);
        let width = (field + fixed).min((available - 14.).max(1.));
        SetWindowLongPtrW(self.hwnd, GWLP_USERDATA, app.preferences.dark as isize);
        let _ = SetWindowPos(
            self.hwnd,
            Some(HWND_TOP),
            host.left + page.right - px(width + 14.),
            host.top + page.top + px(12.),
            px(width),
            px(40.),
            SWP_NOACTIVATE | SWP_SHOWWINDOW,
        );
        let region = CreateRoundRectRgn(0, 0, px(width) + 1, px(40.) + 1, px(40.), px(40.));
        if SetWindowRgn(self.hwnd, Some(region), true) == 0 {
            let _ = DeleteObject(region.into());
        }
        let place = |h: HWND, x: f32, y: f32, w: f32, height: f32| {
            let _ = SetWindowPos(
                h,
                None,
                px(x),
                px(y),
                px(w),
                px(height),
                SWP_NOZORDER | SWP_NOACTIVATE,
            );
        };
        let right = width - trailing - controls;
        place(self.field, leading, 10., (width - fixed).max(1.), 21.);
        place(self.status, right - status - 6., 6., status, 28.);
        let mut x = right;
        for (i, button) in self.buttons.iter().enumerate() {
            let show = i >= 2 || !narrow;
            let _ = ShowWindow(*button, if show { SW_SHOWNA } else { SW_HIDE });
            if show {
                place(*button, x, 8., 24., 24.);
                x += 30.;
            }
        }
    }
    unsafe fn search(&self) -> Result<()> {
        let term = omnibox::field_text(self.field);
        if term.trim().is_empty() {
            self.engine.Stop()?;
            return SetWindowTextW(self.status, w!(""));
        }
        self.options.SetFindTerm(PCWSTR(wide(&term).as_ptr()))?;
        let owner = self.owner;
        self.engine.Start(
            &self.options,
            &FindStartCompletedHandler::create(Box::new(move |r| {
                if r.is_ok() {
                    emit(owner, Event::Action(Action::Find(Command::Status)));
                }
                Ok(())
            })),
        )
    }
    unsafe fn update_status(&self) -> Result<()> {
        let mut count = 0;
        let mut active = 0;
        self.engine.MatchCount(&mut count)?;
        self.engine.ActiveMatchIndex(&mut active)?;
        let label = if omnibox::field_text(self.field).trim().is_empty() {
            String::new()
        } else if count == 0 {
            "No matches".into()
        } else {
            format!("{} of {count}", active.max(1))
        };
        SetWindowTextW(self.status, PCWSTR(wide(&label).as_ptr()))
    }
    pub unsafe fn key(&self, msg: &MSG) -> bool {
        if !IsChild(self.hwnd, msg.hwnd).as_bool() {
            return false;
        }
        let shift = GetKeyState(VK_SHIFT.0 as i32) < 0;
        let cmd = match msg.wParam.0 as u16 {
            n if n == VK_TAB.0 && GetKeyState(VK_CONTROL.0 as i32) >= 0 => {
                if let Ok(next) = GetNextDlgTabItem(self.hwnd, Some(msg.hwnd), shift) {
                    let _ = SetFocus(Some(next));
                }
                return true;
            }
            n if n == VK_RETURN.0 && msg.hwnd == self.field => {
                if shift {
                    Command::Previous
                } else {
                    Command::Next
                }
            }
            n if n == VK_ESCAPE.0 => Command::Close,
            _ => return false,
        };
        emit(self.owner, Event::Action(Action::Find(cmd)));
        true
    }
}
impl App {
    // Exercise the same split frames and native hit targets that a pointer uses.
    unsafe fn verify_find_placement(&mut self) -> Result<()> {
        let current = self.current().ok_or_else(|| Error::from(E_FAIL))?.id;
        let other = self
            .tabs
            .iter()
            .find(|t| t.id != current)
            .ok_or_else(|| Error::from(E_FAIL))?
            .id;
        let prior = (self.split, self.split_ratio);
        let result = (|| -> Result<()> {
            for (pair, ratio) in [
                ([current, other], 0.5),
                ([other, current], 0.5),
                ([current, other], 0.18),
            ] {
                self.split = Some(pair);
                self.split_ratio = ratio;
                self.layout();
                let panel = self.find.as_ref().ok_or_else(|| Error::from(E_FAIL))?;
                let mut page = RECT::default();
                self.current()
                    .and_then(|t| t.controller.as_ref())
                    .ok_or_else(|| Error::from(E_FAIL))?
                    .Bounds(&mut page)?;
                let mut at = POINT::default();
                ClientToScreen(self.host, &mut at).ok()?;
                let mut bar = RECT::default();
                GetWindowRect(panel.hwnd, &mut bar)?;
                let scale = self.scale;
                let offset = |d: f32| (d * scale).round() as i32;
                if (bar.right - (at.x + page.right - offset(14.))).abs() > 1
                    || bar.top != at.y + page.top + offset(12.)
                    || bar.left < at.x + page.left
                {
                    return Err(Error::new(
                        E_FAIL,
                        "Find did not align with the focused page",
                    ));
                }
                let narrow = (page.right - page.left) as f32 / scale < 290.;
                if ratio < 0.2 && !narrow {
                    return Err(Error::new(E_FAIL, "Narrow Find fixture is too wide"));
                }
                for (index, button) in panel.buttons.iter().enumerate() {
                    if IsWindowVisible(*button).as_bool() != (index >= 2 || !narrow) {
                        return Err(Error::new(E_FAIL, "Unexpected Find control visibility"));
                    }
                    if !IsWindowVisible(*button).as_bool() {
                        continue;
                    }
                    let mut r = RECT::default();
                    GetWindowRect(*button, &mut r)?;
                    let mut pt = POINT {
                        x: (r.left + r.right) / 2,
                        y: (r.top + r.bottom) / 2,
                    };
                    ScreenToClient(panel.hwnd, &mut pt).ok()?;
                    if ChildWindowFromPointEx(panel.hwnd, pt, CWP_SKIPINVISIBLE) != *button {
                        return Err(Error::new(E_FAIL, "A Find button lost its pointer target"));
                    }
                }
                let mut margin = POINT {
                    x: bar.right + offset(4.),
                    y: bar.top + offset(20.),
                };
                ScreenToClient(self.hwnd, &mut margin).ok()?;
                if ChildWindowFromPointEx(self.hwnd, margin, CWP_SKIPINVISIBLE) != self.host {
                    return Err(Error::new(
                        E_FAIL,
                        "The Find margin intercepted a page click",
                    ));
                }
            }
            Ok(())
        })();
        (self.split, self.split_ratio) = prior;
        self.layout();
        result
    }
    pub(crate) unsafe fn test_find_panel(&mut self) -> Result<()> {
        let step = self.smoke_step;
        if step == 228 {
            if self.find.is_some() {
                return Ok(());
            }
            self.smoke_results["find_panel_pass"] = true.into();
            self.smoke_step = 2;
            return Ok(());
        }
        if step == 220 {
            let web = self
                .current()
                .and_then(|t| t.web.as_ref())
                .ok_or_else(|| Error::from(E_FAIL))?;
            web.ExecuteScript(w!("document.body.append(document.createTextNode(' AerisFindA AerisFindA AerisFindABC aerisfinda '))"),None)?;
            self.action(Action::Find(Command::Open))?;
            SetWindowTextW(self.find.as_ref().unwrap().field, w!("AerisFindA"))?;
            self.smoke_step = 221;
            return Ok(());
        }
        let panel = self.find.as_ref().ok_or_else(|| Error::from(E_FAIL))?;
        let mut count = 0;
        panel.engine.MatchCount(&mut count)?;
        match step {
            221 if count == 4 => {
                panel.options.SetIsCaseSensitive(true)?;
                panel.search()?;
                self.smoke_step = 222;
            }
            222 if count == 3 => {
                panel.options.SetShouldMatchWord(true)?;
                panel.search()?;
                self.smoke_step = 223;
            }
            223 if count == 2 => {
                PostMessageW(
                    Some(panel.field),
                    WM_KEYDOWN,
                    WPARAM(VK_RETURN.0 as usize),
                    LPARAM(1),
                )?;
                self.smoke_step = 224;
            }
            224 => {
                let mut active = 0;
                panel.engine.ActiveMatchIndex(&mut active)?;
                if active != 2 {
                    return Ok(());
                }
                let mut handles = vec![(panel.field, 15., 21.), (panel.status, 15., 28.)];
                handles.extend(panel.buttons.iter().map(|h| (*h, 15., 24.)));
                self.verify_control_scales(&handles)?;
                self.smoke_results["find_native_dpi_pass"] = true.into();
                self.verify_find_placement()?;
                self.smoke_results["find_pane_hit_targets_pass"] = true.into();
                self.action(Action::Find(Command::Previous))?;
                self.smoke_step = 225;
            }
            225 => {
                panel.update_status()?;
                if omnibox::field_text(panel.status) != "1 of 2" {
                    return Ok(());
                }
                SetWindowTextW(panel.field, w!("UnmatchedAerisFixture"))?;
                self.smoke_step = 226;
            }
            226 if count == 0 => {
                panel.update_status()?;
                if omnibox::field_text(panel.status) != "No matches" {
                    return Ok(());
                }
                SetWindowTextW(panel.field, w!("   "))?;
                self.smoke_step = 227;
            }
            227 => {
                panel.update_status()?;
                let blank = omnibox::field_text(panel.status).is_empty();
                self.smoke_results["find_reverse_no_matches_and_blank_pass"] = blank.into();
                SetWindowTextW(panel.field, w!("AerisFindA"))?;
                let before = self.active;
                self.action(Action::Select((before + 1) % self.tabs.len()))?;
                let next = self.find.as_ref().ok_or_else(|| Error::from(E_FAIL))?;
                let mut case = BOOL(0);
                let mut whole = BOOL(0);
                next.options.IsCaseSensitive(&mut case)?;
                next.options.ShouldMatchWord(&mut whole)?;
                self.smoke_results["find_query_follows_selected_tab_pass"] = (before
                    != self.active
                    && self.tabs[self.active].id == next.tab
                    && omnibox::field_text(next.field) == "AerisFindA"
                    && case.as_bool()
                    && whole.as_bool())
                .into();
                self.action(Action::Select(before))?;
                let field = self.find.as_ref().ok_or_else(|| Error::from(E_FAIL))?.field;
                PostMessageW(
                    Some(field),
                    WM_KEYDOWN,
                    WPARAM(VK_ESCAPE.0 as usize),
                    LPARAM(1),
                )?;
                self.smoke_step = 228;
            }
            _ => {}
        }
        Ok(())
    }
    pub(crate) unsafe fn follow_find_page(&mut self, reload: bool) -> Result<()> {
        let Some(old) = self.find.as_ref() else {
            return Ok(());
        };
        if old.store != self.spaces.store {
            self.find = None;
            return Ok(());
        }
        let Some(current) = self.current() else {
            self.find = None;
            return Ok(());
        };
        if current.id == old.tab {
            if reload {
                old.search()?;
            }
            return Ok(());
        }
        if current.web.is_none() {
            return Ok(());
        }
        let term = wide(&omnibox::field_text(old.field));
        let mut sensitive = BOOL(0);
        let mut words = BOOL(0);
        old.options.IsCaseSensitive(&mut sensitive)?;
        old.options.ShouldMatchWord(&mut words)?;
        let next = Panel::open(self)?;
        next.options.SetIsCaseSensitive(sensitive.as_bool())?;
        next.options.SetShouldMatchWord(words.as_bool())?;
        SetWindowTextW(next.field, PCWSTR(term.as_ptr()))?;
        next.layout(self);
        self.find = Some(next);
        Ok(())
    }
    pub(crate) unsafe fn find_command(&mut self, cmd: Command) -> Result<()> {
        if matches!(cmd, Command::Open) {
            self.field_open = false;
            self.settings_open = false;
            let _ = ShowWindow(self.edit, SW_HIDE);
            if self
                .find
                .as_ref()
                .is_none_or(|p| self.current().is_none_or(|t| t.id != p.tab))
            {
                self.find = Some(Panel::open(self)?);
            }
            self.layout();
            let field = self.find.as_ref().unwrap().field;
            let _ = SetFocus(Some(field));
            SendMessageW(field, EM_SETSEL, Some(WPARAM(0)), Some(LPARAM(-1)));
            self.invalidate();
            return Ok(());
        }
        let Some(panel) = self.find.as_ref() else {
            return Ok(());
        };
        match cmd {
            Command::Search => {
                panel.search()?;
                panel.layout(self);
            }
            Command::Next => panel.engine.FindNext()?,
            Command::Previous => panel.engine.FindPrevious()?,
            Command::Close => {
                self.find = None;
                self.focus_page();
            }
            Command::Status => {
                panel.update_status()?;
                panel.layout(self);
            }
            Command::Options => {
                let mut sensitive = BOOL(0);
                let mut words = BOOL(0);
                panel.options.IsCaseSensitive(&mut sensitive)?;
                panel.options.ShouldMatchWord(&mut words)?;
                let mut pos = RECT::default();
                GetWindowRect(panel.buttons[2], &mut pos)?;
                let menu = CreatePopupMenu()?;
                let picked = (|| -> Result<i32> {
                    for (id, label, checked) in [
                        (1, w!("Match case"), sensitive),
                        (2, w!("Whole words"), words),
                    ] {
                        AppendMenuW(
                            menu,
                            if checked.as_bool() {
                                MF_CHECKED
                            } else {
                                MF_UNCHECKED
                            },
                            id,
                            label,
                        )?;
                    }
                    Ok(TrackPopupMenu(
                        menu,
                        TPM_RETURNCMD | TPM_RIGHTALIGN,
                        pos.right,
                        pos.bottom,
                        None,
                        self.hwnd,
                        None,
                    )
                    .0)
                })();
                let _ = DestroyMenu(menu);
                match picked? {
                    1 => panel.options.SetIsCaseSensitive(!sensitive.as_bool())?,
                    2 => panel.options.SetShouldMatchWord(!words.as_bool())?,
                    _ => return Ok(()),
                }
                panel.search()?;
            }
            Command::Open => {}
        }
        Ok(())
    }
}
