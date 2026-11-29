use crate::*;

const NAME: u16 = 101;
const ADDRESS: u16 = 102;
const REMOVE: u16 = 103;
const CANCEL: u16 = 104;
const SAVE: u16 = 105;

unsafe extern "system" fn proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    if msg == WM_COMMAND {
        let id = wp.0 as u16;
        if id == ADDRESS && (wp.0 >> 16) as u32 == EN_CHANGE {
            if let (Ok(field), Ok(save)) = (
                GetDlgItem(Some(hwnd), i32::from(ADDRESS)),
                GetDlgItem(Some(hwnd), i32::from(SAVE)),
            ) {
                let _ = EnableWindow(save, !omnibox::field_text(field).trim().is_empty());
            }
        } else if wp.0 >> 16 == 0 && matches!(id, REMOVE | CANCEL | SAVE) {
            if let Ok(owner) = GetParent(hwnd) {
                emit(owner, Event::TileEditor(hwnd, id));
            }
        }
        return LRESULT(0);
    }
    if matches!(msg, WM_CTLCOLOREDIT | WM_CTLCOLORSTATIC | WM_ERASEBKGND) {
        let dark = GetWindowLongPtrW(hwnd, GWLP_USERDATA) != 0;
        let dc = HDC(wp.0 as _);
        let bg = COLORREF(if dark { 0x282828 } else { 0xfafafa });
        SetTextColor(dc, COLORREF(if dark { 0xeeeeee } else { 0x181818 }));
        SetDCBrushColor(dc, bg);
        SetBkColor(dc, bg);
        let brush = GetStockObject(DC_BRUSH);
        if msg == WM_ERASEBKGND {
            let mut r = RECT::default();
            let _ = GetClientRect(hwnd, &mut r);
            FillRect(dc, &r, HBRUSH(brush.0));
            return LRESULT(1);
        }
        return LRESULT(brush.0 as isize);
    }
    DefWindowProcW(hwnd, msg, wp, lp)
}
pub(super) unsafe fn owns_control(hwnd: HWND) -> bool {
    let Ok(parent) = GetParent(hwnd) else {
        return false;
    };
    let mut name = [0u16; 32];
    let len = GetClassNameW(parent, &mut name);
    len > 0
        && name[..len as usize]
            .iter()
            .copied()
            .eq("AerisHomeSiteEditor".encode_utf16())
}
pub struct Editor {
    pub hwnd: HWND,
    id: Option<i64>,
    fields: Vec<HWND>,
}
impl Drop for Editor {
    fn drop(&mut self) {
        unsafe {
            let _ = DestroyWindow(self.hwnd);
        }
    }
}
impl Editor {
    unsafe fn new(app: &App, tile: Option<&home_tiles::Tile>) -> Result<Self> {
        let instance = HINSTANCE(GetModuleHandleW(None)?.0);
        let class = w!("AerisHomeSiteEditor");
        RegisterClassW(&WNDCLASSW {
            hInstance: instance,
            lpszClassName: class,
            lpfnWndProc: Some(proc),
            hCursor: LoadCursorW(None, IDC_ARROW)?,
            ..Default::default()
        });
        let title = if tile.is_some() {
            "Edit site"
        } else {
            "Add a site"
        };
        let hwnd = CreateWindowExW(
            WS_EX_CONTROLPARENT,
            class,
            PCWSTR(wide(title).as_ptr()),
            WS_CHILD | WS_CLIPCHILDREN | WS_BORDER,
            0,
            0,
            1,
            1,
            Some(app.hwnd),
            None,
            Some(instance),
            None,
        )?;
        let mut editor = Self {
            hwnd,
            id: tile.map(|t| t.id),
            fields: Vec::new(),
        };
        let edit = WS_TABSTOP | WS_BORDER | WINDOW_STYLE(ES_AUTOHSCROLL as u32);
        for (class, label, style, id) in [
            (w!("STATIC"), title, WINDOW_STYLE(0), 0),
            (w!("STATIC"), "&Name", WINDOW_STYLE(0), 0),
            (w!("EDIT"), tile.map_or("", |t| &t.title), edit, NAME),
            (w!("STATIC"), "&Address", WINDOW_STYLE(0), 0),
            (w!("EDIT"), tile.map_or("", |t| &t.url), edit, ADDRESS),
            (w!("STATIC"), "", WINDOW_STYLE(0), 0),
            (w!("BUTTON"), "Remove", WS_TABSTOP, REMOVE),
            (w!("BUTTON"), "Cancel", WS_TABSTOP, CANCEL),
            (
                w!("BUTTON"),
                if tile.is_some() { "Save" } else { "Add" },
                WS_TABSTOP,
                SAVE,
            ),
        ] {
            let control = CreateWindowExW(
                WINDOW_EX_STYLE(0),
                class,
                PCWSTR(wide(label).as_ptr()),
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
            editor.fields.push(control);
        }
        let _ = ShowWindow(
            editor.fields[6],
            if tile.is_some() { SW_SHOWNA } else { SW_HIDE },
        );
        let _ = EnableWindow(editor.fields[8], tile.is_some());
        SendMessageW(editor.fields[2], EM_SETLIMITTEXT, Some(WPARAM(80)), None);
        SendMessageW(editor.fields[4], EM_SETLIMITTEXT, Some(WPARAM(2048)), None);
        editor.layout(app);
        let _ = SetFocus(Some(editor.fields[2]));
        SendMessageW(
            editor.fields[2],
            EM_SETSEL,
            Some(WPARAM(0)),
            Some(LPARAM(-1)),
        );
        Ok(editor)
    }
    pub unsafe fn layout(&self, app: &App) {
        let b = app.bounds();
        let px = |v: f32| (v * app.scale).round() as i32;
        let width = ((b.right - b.left) as f32 / app.scale - 16.).clamp(230., 340.);
        let top = app.field_rect().bottom + 8.;
        let _ = SetWindowPos(
            self.hwnd,
            Some(HWND_TOP),
            b.left + (b.right - b.left - px(width)) / 2,
            px(top).min(b.bottom - px(228.)).max(b.top),
            px(width),
            px(226.),
            SWP_NOACTIVATE | SWP_SHOWWINDOW,
        );
        SetWindowLongPtrW(self.hwnd, GWLP_USERDATA, isize::from(app.preferences.dark));
        for (&h, (x, y, w, height)) in self.fields.iter().zip([
            (14., 10., width - 28., 22.),
            (14., 37., width - 28., 18.),
            (14., 56., width - 28., 26.),
            (14., 88., width - 28., 18.),
            (14., 107., width - 28., 26.),
            (14., 139., width - 28., 40.),
            (14., 183., 68., 28.),
            (width - 158., 183., 68., 28.),
            (width - 82., 183., 68., 28.),
        ]) {
            dpi::assign_font(h, app.font);
            let _ = SetWindowPos(
                h,
                None,
                px(x),
                px(y),
                px(w),
                px(height),
                SWP_NOACTIVATE | SWP_NOZORDER,
            );
        }
    }
    pub unsafe fn key(&self, msg: &MSG) -> bool {
        if !IsChild(self.hwnd, msg.hwnd).as_bool() {
            return false;
        }
        match msg.wParam.0 as u16 {
            k if k == VK_TAB.0 => {
                if let Ok(n) = GetNextDlgTabItem(
                    self.hwnd,
                    Some(msg.hwnd),
                    GetKeyState(VK_SHIFT.0 as i32) < 0,
                ) {
                    let _ = SetFocus(Some(n));
                }
            }
            k if k == VK_ESCAPE.0 => {
                SendMessageW(self.hwnd, WM_COMMAND, Some(WPARAM(CANCEL as usize)), None);
            }
            k if k == VK_RETURN.0 && msg.hwnd == self.fields[2] => {
                let _ = SetFocus(Some(self.fields[4]));
            }
            k if k == VK_RETURN.0 => {
                let id = if msg.hwnd == self.fields[6] {
                    REMOVE
                } else if msg.hwnd == self.fields[7] {
                    CANCEL
                } else {
                    SAVE
                };
                if let Ok(h) = GetDlgItem(Some(self.hwnd), i32::from(id)) {
                    SendMessageW(h, BM_CLICK, None, None);
                }
            }
            _ => return false,
        }
        true
    }
}
impl App {
    pub(crate) unsafe fn open_tile_editor(&mut self, index: Option<usize>) -> Result<()> {
        if self.private_folder.is_some() {
            return Ok(());
        }
        let tile = index.and_then(|i| self.home_tiles.get(i));
        self.tile_editor = Some(Editor::new(self, tile)?);
        Ok(())
    }
    pub(crate) unsafe fn finish_tile_editor(&mut self, hwnd: HWND, cmd: u16) -> Result<()> {
        let Some(e) = self.tile_editor.as_ref().filter(|e| e.hwnd == hwnd) else {
            return Ok(());
        };
        let id = e.id;
        let status = e.fields[5];
        let result = match cmd {
            CANCEL => Ok(()),
            REMOVE => {
                if let Some(i) = self.home_tiles.iter().position(|t| Some(t.id) == id) {
                    self.remove_home_tile(i)?;
                }
                Ok(())
            }
            SAVE => {
                let title = omnibox::field_text(e.fields[2]);
                let url = omnibox::field_text(e.fields[4]);
                if let Some(id) = id {
                    self.update_tile(id, &title, &url)
                } else {
                    self.save_tile(&url, &title)
                }
            }
            _ => return Ok(()),
        };
        if let Err(error) = result {
            SetWindowTextW(status, PCWSTR(wide(&error.message().to_string()).as_ptr()))?;
            return Ok(());
        }
        self.tile_editor = None;
        let _ = SetFocus(Some(self.edit));
        self.invalidate();
        Ok(())
    }
    fn update_tile(&mut self, id: i64, name: &str, text: &str) -> Result<()> {
        let (url, host) = home_tiles::address(text)?;
        let label = home_tiles::clean_title(name);
        if !home_folder::edit(
            &self.library,
            self.spaces.profile,
            id,
            Some(if label.is_empty() { &host } else { &label }),
            Some(&url),
        )
        .map_err(spaces::database_error)?
        {
            return Err(Error::new(
                E_INVALIDARG,
                "This site is no longer available or its address is already saved.",
            ));
        }
        self.load_home_tiles()
    }
}
