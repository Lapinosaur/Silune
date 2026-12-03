//! A folded folder's page list is an owned, nonactivating window on the page side of the column.
use crate::*;
use std::time::Duration;
use windows::Win32::UI::Input::*;
use windows::Win32::UI::Shell::{DefSubclassProc, SetWindowSubclass};

pub(crate) const OPEN: usize = 72;
pub(crate) const WATCH: usize = 175;
const TITLE: i32 = 1;
const LIST: i32 = 2;

pub(crate) struct Panel {
    hwnd: HWND,
    folder: usize,
    heading: RECT,
    title: String,
    pages: Vec<u64>,
    icons: Vec<HICON>,
    font: HFONT,
    devices: Vec<RAWINPUTDEVICE>,
    away: Option<Instant>,
}

impl Drop for Panel {
    fn drop(&mut self) {
        unsafe {
            for d in &mut self.devices {
                d.dwFlags = RIDEV_REMOVE;
                d.hwndTarget = HWND::default();
            }
            if !self.devices.is_empty() {
                let _ = RegisterRawInputDevices(&self.devices, size_of::<RAWINPUTDEVICE>() as u32);
            }
            let _ = DestroyWindow(self.hwnd);
            if !self.font.is_invalid() {
                let _ = DeleteObject(self.font.into());
            }
            for icon in self.icons.drain(..) {
                let _ = DestroyIcon(icon);
            }
        }
    }
}

unsafe extern "system" fn row_input(
    hwnd: HWND,
    msg: u32,
    w: WPARAM,
    l: LPARAM,
    _: usize,
    _: usize,
) -> LRESULT {
    match msg {
        WM_MOUSEACTIVATE => return LRESULT(MA_NOACTIVATE as isize),
        WM_MOUSEMOVE | WM_MOUSELEAVE => {
            let over = if msg == WM_MOUSEMOVE {
                let _ = TrackMouseEvent(&mut TRACKMOUSEEVENT {
                    cbSize: size_of::<TRACKMOUSEEVENT>() as u32,
                    dwFlags: TME_LEAVE,
                    hwndTrack: hwnd,
                    ..Default::default()
                });
                item_at(hwnd, l).map_or(0, |i| i as isize + 1)
            } else {
                0
            };
            if SetWindowLongPtrW(hwnd, GWLP_USERDATA, over) != over {
                let _ = InvalidateRect(Some(hwnd), None, false);
            }
        }
        // A standard listbox would focus itself on button-down. Keep the page's keyboard target.
        WM_LBUTTONDOWN | WM_LBUTTONDBLCLK => {
            if let Some(i) = item_at(hwnd, l) {
                SendMessageW(hwnd, LB_SETCURSEL, Some(WPARAM(i)), None);
                SetCapture(hwnd);
            }
            return LRESULT(0);
        }
        WM_LBUTTONUP => {
            if GetCapture() == hwnd {
                let _ = ReleaseCapture();
                let selected = SendMessageW(hwnd, LB_GETCURSEL, None, None).0;
                if item_at(hwnd, l).is_some_and(|i| i as isize == selected) {
                    if let Ok(panel) = GetParent(hwnd) {
                        if let Ok(owner) = GetWindow(panel, GW_OWNER) {
                            emit(owner, Event::FolderPage(panel, selected as usize));
                        }
                    }
                }
            }
            return LRESULT(0);
        }
        _ => {}
    }
    DefSubclassProc(hwnd, msg, w, l)
}

unsafe fn item_at(list: HWND, point: LPARAM) -> Option<usize> {
    let hit = SendMessageW(list, LB_ITEMFROMPOINT, None, Some(point)).0;
    (hit >> 16 == 0).then_some((hit & 0xffff) as usize)
}

unsafe fn draw_row(item: &DRAWITEMSTRUCT) {
    if item.itemID == u32::MAX {
        return;
    }
    let list = item.hwndItem;
    let dc = item.hDC;
    let save = SaveDC(dc);
    let p = native_bubbles::palette();
    let brush = HBRUSH(native_bubbles::control_color(dc).0 as _);
    let r = item.rcItem;
    FillRect(dc, &r, brush);
    let px = |v: f32| (v * GetDpiForWindow(list) as f32 / 96.).round() as i32;
    if GetWindowLongPtrW(list, GWLP_USERDATA) == item.itemID as isize + 1 {
        native_bubbles::rounded(dc, r, px(6.), Some(p.hover), None);
        SetTextColor(dc, p.hover_text);
    } else {
        SetTextColor(dc, p.text);
    }
    SetBkMode(dc, TRANSPARENT);
    let font = SendMessageW(list, WM_GETFONT, None, None);
    SelectObject(dc, HGDIOBJ(font.0 as _));
    let index = Some(WPARAM(item.itemID as usize));
    let count = SendMessageW(list, LB_GETTEXTLEN, index, None).0;
    if (0..=65535).contains(&count) {
        let mut title = vec![0; count as usize + 1];
        SendMessageW(
            list,
            LB_GETTEXT,
            index,
            Some(LPARAM(title.as_mut_ptr() as isize)),
        );
        title.truncate(count as usize);
        let icon = SendMessageW(list, LB_GETITEMDATA, index, None).0;
        let mark = RECT {
            left: r.left + px(8.),
            right: r.left + px(23.),
            ..r
        };
        if icon > 0 {
            let size = px(15.);
            let _ = DrawIconEx(
                dc,
                mark.left,
                (r.top + r.bottom - size) / 2,
                HICON(icon as _),
                size,
                size,
                0,
                None,
                DI_NORMAL,
            );
        } else {
            let mut letter: Vec<u16> = String::from_utf16_lossy(&title)
                .chars()
                .next()
                .unwrap_or('•')
                .to_uppercase()
                .to_string()
                .encode_utf16()
                .collect();
            let mut mark = mark;
            DrawTextW(
                dc,
                &mut letter,
                &mut mark,
                DT_SINGLELINE | DT_VCENTER | DT_CENTER | DT_NOPREFIX,
            );
        }
        let mut body = RECT {
            left: mark.right + px(8.),
            right: r.right - px(8.),
            ..r
        };
        DrawTextW(
            dc,
            &mut title,
            &mut body,
            DT_SINGLELINE | DT_VCENTER | DT_END_ELLIPSIS | DT_NOPREFIX,
        );
    }
    let _ = RestoreDC(dc, save);
}

// A focused WebView receives its normal input in a different process. Subscribe only
// while this panel is visible, for foreground input, without intercepting delivery.
unsafe fn watch_input(panel: HWND) -> Vec<RAWINPUTDEVICE> {
    let mut count = 0;
    let size = size_of::<RAWINPUTDEVICE>() as u32;
    if GetRegisteredRawInputDevices(None, &mut count, size) == u32::MAX {
        return vec![];
    }
    let mut active = vec![RAWINPUTDEVICE::default(); count as usize];
    if count > 0
        && GetRegisteredRawInputDevices(Some(active.as_mut_ptr()), &mut count, size) == u32::MAX
    {
        return vec![];
    }
    let devices: Vec<_> = [2, 6]
        .into_iter()
        .filter(|usage| {
            !active
                .iter()
                .any(|d| d.usUsagePage == 1 && d.usUsage == *usage)
        })
        .map(|usage| RAWINPUTDEVICE {
            usUsagePage: 1,
            usUsage: usage,
            hwndTarget: panel,
            ..Default::default()
        })
        .collect();
    if !devices.is_empty() && RegisterRawInputDevices(&devices, size).is_ok() {
        devices
    } else {
        vec![]
    }
}

unsafe fn outside_input(panel: HWND, packet: LPARAM) -> bool {
    let mut raw = RAWINPUT::default();
    let mut size = size_of::<RAWINPUT>() as u32;
    if GetRawInputData(
        HRAWINPUT(packet.0 as _),
        RID_INPUT,
        Some((&raw mut raw).cast()),
        &mut size,
        size_of::<RAWINPUTHEADER>() as u32,
    ) == u32::MAX
    {
        return false;
    }
    if raw.header.dwType == RIM_TYPEKEYBOARD.0 {
        return matches!(raw.data.keyboard.Message, WM_KEYDOWN | WM_SYSKEYDOWN);
    }
    if raw.header.dwType != RIM_TYPEMOUSE.0 {
        return false;
    }
    let flags = u32::from(raw.data.mouse.Anonymous.Anonymous.usButtonFlags);
    if flags
        & (RI_MOUSE_BUTTON_1_DOWN
            | RI_MOUSE_BUTTON_2_DOWN
            | RI_MOUSE_BUTTON_3_DOWN
            | RI_MOUSE_BUTTON_4_DOWN
            | RI_MOUSE_BUTTON_5_DOWN
            | RI_MOUSE_WHEEL
            | RI_MOUSE_HWHEEL)
        == 0
    {
        return false;
    }
    let mut p = POINT::default();
    if GetCursorPos(&mut p).is_err() {
        return false;
    }
    let target = WindowFromPoint(p);
    target != panel && !IsChild(panel, target).as_bool()
}

unsafe extern "system" fn proc(hwnd: HWND, msg: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    match msg {
        WM_MOUSEACTIVATE => LRESULT(MA_NOACTIVATE as isize),
        WM_INPUT => {
            if outside_input(hwnd, l) {
                if let Ok(owner) = GetWindow(hwnd, GW_OWNER) {
                    emit(owner, Event::DismissFolderPeek(hwnd));
                }
            }
            DefWindowProcW(hwnd, msg, w, l)
        }
        WM_DRAWITEM if l.0 != 0 => {
            draw_row(&*(l.0 as *const DRAWITEMSTRUCT));
            LRESULT(1)
        }
        WM_ERASEBKGND => {
            let dc = HDC(w.0 as _);
            let mut bounds = RECT::default();
            let _ = GetClientRect(hwnd, &mut bounds);
            FillRect(
                dc,
                &bounds,
                HBRUSH(native_bubbles::control_color(dc).0 as _),
            );
            LRESULT(1)
        }
        WM_CTLCOLORSTATIC | WM_CTLCOLORLISTBOX => {
            let dc = HDC(w.0 as _);
            let brush = native_bubbles::control_color(dc);
            if msg == WM_CTLCOLORSTATIC {
                SetTextColor(dc, native_bubbles::palette().secondary);
            }
            brush
        }
        _ => DefWindowProcW(hwnd, msg, w, l),
    }
}

impl Panel {
    unsafe fn new(app: &App, folder: usize, heading: RECT, indexes: &[usize]) -> Result<Self> {
        let module: HINSTANCE = GetModuleHandleW(None)?.into();
        let class = w!("SiluneFolderPeek");
        let _ = RegisterClassW(&WNDCLASSW {
            style: CS_DROPSHADOW,
            lpszClassName: class,
            hInstance: module,
            lpfnWndProc: Some(proc),
            ..Default::default()
        });
        let scale = app.scale;
        let px = |v: f32| (v * scale).round() as i32;
        let mut mi = MONITORINFO {
            cbSize: size_of::<MONITORINFO>() as u32,
            ..Default::default()
        };
        GetMonitorInfoW(MonitorFromRect(&heading, MONITOR_DEFAULTTONEAREST), &mut mi).ok()?;
        let area = mi.rcWork;
        let width = px(240.).min(area.right - area.left - px(8.)).max(1);
        let rows = indexes
            .len()
            .min(12)
            .min(((area.bottom - area.top - px(38.)) / px(26.)).max(1) as usize);
        let height = px(32.) + rows as i32 * px(26.);
        let x = if app.right_column() {
            heading.left - px(6.) - width
        } else {
            heading.right + px(6.)
        };
        let x = x.clamp(
            area.left + px(4.),
            (area.right - width - px(4.)).max(area.left + px(4.)),
        );
        let y = (heading.top - px(6.)).clamp(
            area.top + px(4.),
            (area.bottom - height - px(4.)).max(area.top + px(4.)),
        );
        let title = app.folder_label(folder).0.to_owned();
        let hwnd = CreateWindowExW(
            WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW,
            class,
            PCWSTR(wide(&title).as_ptr()),
            WS_POPUP | WS_CLIPCHILDREN,
            x,
            y,
            width,
            height,
            Some(app.hwnd),
            None,
            Some(module),
            None,
        )?;
        let mut panel = Self {
            hwnd,
            folder,
            heading,
            title,
            pages: indexes.iter().map(|i| app.tabs[*i].id).collect(),
            icons: vec![],
            font: HFONT::default(),
            devices: vec![],
            away: None,
        };
        native_bubbles::attach(hwnd, native_bubbles::Role::Frame);
        let header = CreateWindowExW(
            WINDOW_EX_STYLE(0),
            w!("STATIC"),
            PCWSTR(wide(&panel.title).as_ptr()),
            WS_CHILD
                | WS_VISIBLE
                | WINDOW_STYLE(0x0080 | 0x4000 /* SS_NOPREFIX | SS_ENDELLIPSIS */),
            px(14.),
            px(6.),
            width - px(28.),
            px(18.),
            Some(hwnd),
            Some(HMENU(TITLE as _)),
            Some(module),
            None,
        )?;
        panel.font = dpi::control_font(12., scale)?;
        dpi::assign_font(header, panel.font);
        let list = CreateWindowExW(
            WS_EX_NOACTIVATE,
            w!("LISTBOX"),
            PCWSTR(wide(&panel.title).as_ptr()),
            WS_CHILD
                | WS_VISIBLE
                | WS_VSCROLL
                | WINDOW_STYLE(
                    LBS_OWNERDRAWFIXED as u32 | LBS_HASSTRINGS as u32 | LBS_NOINTEGRALHEIGHT as u32,
                ),
            px(6.),
            px(26.),
            width - px(12.),
            height - px(32.),
            Some(hwnd),
            Some(HMENU(LIST as _)),
            Some(module),
            None,
        )?;
        dpi::assign_font(list, panel.font);
        SetWindowSubclass(list, Some(row_input), 1, 0).ok()?;
        native_bubbles::attach(list, native_bubbles::Role::Control);
        SendMessageW(
            list,
            LB_SETITEMHEIGHT,
            Some(WPARAM(0)),
            Some(LPARAM(px(26.) as isize)),
        );
        for &i in indexes {
            let t = &app.tabs[i];
            let at = SendMessageW(
                list,
                LB_ADDSTRING,
                None,
                Some(LPARAM(wide(&t.title).as_ptr() as isize)),
            )
            .0;
            if at < 0 {
                return Err(Error::from(E_OUTOFMEMORY));
            }
            if app.private_folder.is_none() && !app.preferences.tab_letters {
                if let Some(icon) = favicon::list_icon(
                    &app.library,
                    t.history_store.get(),
                    &t.url,
                    app.preferences.dark,
                    px(15.),
                ) {
                    panel.icons.push(icon);
                    SendMessageW(
                        list,
                        LB_SETITEMDATA,
                        Some(WPARAM(at as usize)),
                        Some(LPARAM(icon.0 as isize)),
                    );
                }
            }
        }
        SetWindowPos(
            hwnd,
            Some(HWND_TOP),
            x,
            y,
            width,
            height,
            SWP_SHOWWINDOW | SWP_NOACTIVATE,
        )?;
        panel.devices = watch_input(hwnd);
        Ok(panel)
    }
}

impl App {
    fn folder_heading(&self, folder: usize) -> Option<RECT> {
        if !self.expanded_column() {
            return None;
        }
        let row = self
            .sidebar_rows()
            .into_iter()
            .skip(self.tab_offset)
            .take(self.capacity())
            .position(|r| r == Row::Folder(folder))?;
        let y = self.rows_top() + row as f32 * self.row_step();
        let px = |dip: f32| (dip * self.scale).round() as i32;
        let mut top = POINT {
            x: px(self.column_origin() + 10.),
            y: px(y),
        };
        let mut end = POINT {
            x: px(self.column_origin() + self.side_width() - 10.),
            y: px(y + self.row_step() - 2.),
        };
        unsafe {
            ClientToScreen(self.hwnd, &mut top).ok().ok()?;
            ClientToScreen(self.hwnd, &mut end).ok().ok()?;
        }
        Some(RECT {
            left: top.x,
            top: top.y,
            right: end.x,
            bottom: end.y,
        })
    }
    pub(crate) unsafe fn schedule_folder_peek(&self, hit: i32) {
        let _ = KillTimer(Some(self.hwnd), OPEN);
        if hit < 20000 {
            return;
        }
        let folder = (hit - 20000) as usize;
        if !self.folder_pages(folder).is_empty()
            && self
                .workspace
                .folder_card
                .as_ref()
                .is_none_or(|p| p.folder != folder)
        {
            SetTimer(Some(self.hwnd), OPEN, 500, None);
        }
    }
    pub(crate) unsafe fn hide_folder_peek(&mut self) {
        let _ = KillTimer(Some(self.hwnd), OPEN);
        let _ = KillTimer(Some(self.hwnd), WATCH);
        self.workspace.folder_card = None;
    }
    pub(crate) unsafe fn folder_raw_input(&mut self, msg: &MSG) {
        if self
            .workspace
            .folder_card
            .as_ref()
            .is_some_and(|p| p.hwnd != msg.hwnd && outside_input(p.hwnd, msg.lParam))
        {
            self.hide_folder_peek();
        }
    }
    pub(crate) unsafe fn folder_input(&mut self, target: HWND) {
        if self.workspace.folder_card.is_none() && self.hover < 20000 {
            return;
        }
        if self
            .workspace
            .folder_card
            .as_ref()
            .is_none_or(|p| target != p.hwnd && !IsChild(p.hwnd, target).as_bool())
        {
            self.hide_folder_peek();
        }
    }
    pub(crate) unsafe fn dismiss_folder(&mut self, panel: HWND) {
        if self
            .workspace
            .folder_card
            .as_ref()
            .is_some_and(|p| p.hwnd == panel)
        {
            self.hide_folder_peek();
        }
    }
    pub(crate) unsafe fn open_folder_page(&mut self, panel: HWND, row: usize) -> Result<()> {
        let Some(p) = self
            .workspace
            .folder_card
            .as_ref()
            .filter(|p| p.hwnd == panel)
        else {
            return Ok(());
        };
        let id = p.pages.get(row).copied();
        let folder = p.folder;
        self.hide_folder_peek();
        if let Some(index) = self
            .folder_pages(folder)
            .into_iter()
            .find(|i| Some(self.tabs[*i].id) == id)
        {
            self.action(Action::Select(index))?;
        }
        Ok(())
    }
    pub(crate) unsafe fn tick_folder_peek(&mut self, timer: usize) -> Result<()> {
        let mut point = POINT::default();
        if GetForegroundWindow() != self.hwnd || GetCursorPos(&mut point).is_err() {
            self.hide_folder_peek();
            return Ok(());
        }
        if timer == OPEN {
            let _ = KillTimer(Some(self.hwnd), OPEN);
            if self.hover < 20000
                || [VK_LBUTTON, VK_RBUTTON, VK_MBUTTON, VK_XBUTTON1, VK_XBUTTON2]
                    .iter()
                    .any(|v| GetAsyncKeyState(v.0 as i32) < 0)
            {
                return Ok(());
            }
            let folder = (self.hover - 20000) as usize;
            let Some(head) = self.folder_heading(folder) else {
                return Ok(());
            };
            let indexes = self.folder_pages(folder);
            if indexes.is_empty() || !PtInRect(&head, point).as_bool() {
                return Ok(());
            }
            self.hide_folder_peek();
            self.workspace.folder_card = Some(Panel::new(self, folder, head, &indexes)?);
            SetTimer(Some(self.hwnd), WATCH, 80, None);
        } else if let Some(panel) = &self.workspace.folder_card {
            let mut head = panel.heading;
            let mut bounds = RECT::default();
            GetWindowRect(panel.hwnd, &mut bounds)?;
            if self.folder_heading(panel.folder) != Some(head)
                || self
                    .folder_pages(panel.folder)
                    .iter()
                    .map(|i| self.tabs[*i].id)
                    .ne(panel.pages.iter().copied())
                || self.folder_label(panel.folder).0 != panel.title
            {
                self.hide_folder_peek();
                return Ok(());
            }
            let gap = (4. * self.scale).round() as i32;
            let _ = InflateRect(&mut head, gap, gap / 2);
            let _ = InflateRect(&mut bounds, gap, gap);
            let over = PtInRect(&head, point).as_bool() || PtInRect(&bounds, point).as_bool();
            let p = self.workspace.folder_card.as_mut().unwrap();
            if over {
                p.away = None;
            } else if p.away.get_or_insert_with(Instant::now).elapsed()
                >= Duration::from_millis(300)
            {
                self.hide_folder_peek();
            }
        }
        Ok(())
    }
}
