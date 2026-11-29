use crate::*;
use rusqlite::{params, Connection, OptionalExtension};

const CLASS: PCWSTR = w!("AerisSiteStyleEditor");
const FIELD: i32 = 101;
const DONE: i32 = 102;
const CLEAR: i32 = 103;
const LABEL: i32 = 104;
const STATUS: i32 = 105;
const DELAY: usize = 1;

struct Editor {
    owner: HWND,
    db: Connection,
    profile: i64,
    host: String,
    dirty: Cell<bool>,
    fonts: Cell<[HFONT; 2]>,
    dark: bool,
}

impl Editor {
    unsafe fn update_fonts(&self, hwnd: HWND) -> Result<()> {
        let scale = GetDpiForWindow(hwnd) as f32 / 96.;
        let ui = dpi::control_font(14., scale)?;
        let code = match dpi::control_font_family(w!("Consolas"), 14., scale) {
            Ok(font) => font,
            Err(error) => {
                let _ = DeleteObject(ui.into());
                return Err(error);
            }
        };
        for id in [FIELD, DONE, CLEAR, LABEL, STATUS] {
            if let Ok(child) = GetDlgItem(Some(hwnd), id) {
                dpi::assign_font(child, if id == FIELD { code } else { ui });
            }
        }
        for previous in self.fonts.replace([ui, code]) {
            if !previous.is_invalid() {
                let _ = DeleteObject(previous.into());
            }
        }
        Ok(())
    }
    unsafe fn flush(&self, hwnd: HWND) -> Result<()> {
        if !self.dirty.get() {
            return Ok(());
        }
        let text = omnibox::field_text(GetDlgItem(Some(hwnd), FIELD)?);
        if text.len() > 256 * 1024 {
            return Err(Error::new(E_INVALIDARG, "The style exceeds 256 KiB."));
        }
        if text.trim().is_empty() {
            self.db.execute(
                "DELETE FROM site_styles WHERE profile=? AND host=?",
                params![self.profile, self.host],
            )
        } else {
            self.db.execute(
                "INSERT OR REPLACE INTO site_styles VALUES(?,?,?,1)",
                params![self.profile, self.host, text],
            )
        }
        .map_err(spaces::database_error)?;
        self.dirty.set(false);
        emit(self.owner, Event::StyleRefresh);
        Ok(())
    }
}

impl Drop for Editor {
    fn drop(&mut self) {
        unsafe {
            for font in self.fonts.get() {
                if !font.is_invalid() {
                    let _ = DeleteObject(font.into());
                }
            }
        }
    }
}

unsafe fn save(hwnd: HWND, editor: &Editor) -> bool {
    let _ = KillTimer(Some(hwnd), DELAY);
    let result = editor.flush(hwnd);
    if let Ok(status) = GetDlgItem(Some(hwnd), STATUS) {
        let message = result
            .as_ref()
            .err()
            .map(|e| e.message())
            .unwrap_or_default();
        let _ = SetWindowTextW(status, PCWSTR(wide(&message).as_ptr()));
    }
    result.is_ok()
}

unsafe fn layout(hwnd: HWND) {
    let mut area = RECT::default();
    if GetClientRect(hwnd, &mut area).is_err() {
        return;
    }
    let scale = GetDpiForWindow(hwnd) as f32 / 96.;
    let px = |dip: f32| (dip * scale).round() as i32;
    let width = area.right;
    let height = area.bottom;
    for (id, x, y, w, h) in [
        (LABEL, px(12.), px(8.), width - px(24.), px(22.)),
        (FIELD, px(12.), px(32.), width - px(24.), height - px(92.)),
        (STATUS, px(12.), height - px(58.), width - px(24.), px(18.)),
        (DONE, px(12.), height - px(38.), px(72.), px(28.)),
        (CLEAR, px(90.), height - px(38.), px(72.), px(28.)),
    ] {
        if let Ok(control) = GetDlgItem(Some(hwnd), id) {
            let _ = SetWindowPos(
                control,
                None,
                x,
                y,
                w.max(1),
                h.max(1),
                SWP_NOACTIVATE | SWP_NOZORDER,
            );
        }
    }
}

unsafe extern "system" fn proc(hwnd: HWND, msg: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut Editor;
    if let Some(editor) = ptr.as_ref() {
        match msg {
            WM_COMMAND if w.0 as u16 == FIELD as u16 && (w.0 >> 16) as u32 == EN_CHANGE => {
                editor.dirty.set(true);
                SetTimer(Some(hwnd), DELAY, 250, None);
                return LRESULT(0);
            }
            WM_COMMAND if w.0 == CLEAR as usize => {
                if let Ok(field) = GetDlgItem(Some(hwnd), FIELD) {
                    let _ = SetWindowTextW(field, w!(""));
                    editor.dirty.set(true);
                    SetTimer(Some(hwnd), DELAY, 250, None);
                    let _ = SetFocus(Some(field));
                }
                return LRESULT(0);
            }
            WM_COMMAND if w.0 == DONE as usize || w.0 == IDCANCEL.0 as usize => {
                let _ = PostMessageW(Some(hwnd), WM_CLOSE, WPARAM(0), LPARAM(0));
                return LRESULT(0);
            }
            WM_TIMER if w.0 == DELAY => {
                save(hwnd, editor);
                return LRESULT(0);
            }
            WM_DPICHANGED => {
                let suggested = *(l.0 as *const RECT);
                let _ = editor.update_fonts(hwnd);
                let _ = SetWindowPos(
                    hwnd,
                    None,
                    suggested.left,
                    suggested.top,
                    suggested.right - suggested.left,
                    suggested.bottom - suggested.top,
                    SWP_NOACTIVATE | SWP_NOZORDER,
                );
                return LRESULT(0);
            }
            WM_CTLCOLOREDIT | WM_CTLCOLORSTATIC | WM_ERASEBKGND => {
                let dc = HDC(w.0 as _);
                let bg = COLORREF(if editor.dark { 0x252525 } else { 0xffffff });
                SetBkColor(dc, bg);
                SetDCBrushColor(dc, bg);
                SetTextColor(dc, COLORREF(if editor.dark { 0xf0f0f0 } else { 0x181818 }));
                let brush = GetStockObject(DC_BRUSH);
                if msg == WM_ERASEBKGND {
                    let mut rect = RECT::default();
                    let _ = GetClientRect(hwnd, &mut rect);
                    FillRect(dc, &rect, HBRUSH(brush.0));
                    return LRESULT(1);
                }
                return LRESULT(brush.0 as isize);
            }
            WM_SIZE => {
                layout(hwnd);
                return LRESULT(0);
            }
            WM_GETMINMAXINFO => {
                let scale = GetDpiForWindow(hwnd) as f32 / 96.;
                (*(l.0 as *mut MINMAXINFO)).ptMinTrackSize = POINT {
                    x: (280. * scale) as i32,
                    y: (200. * scale) as i32,
                };
                return LRESULT(0);
            }
            WM_CLOSE if !save(hwnd, editor) => return LRESULT(0),
            WM_DESTROY => {
                let _ = editor.flush(hwnd);
            }
            WM_NCDESTROY => {
                SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0);
                drop(Box::from_raw(ptr));
            }
            _ => {}
        }
    }
    DefWindowProcW(hwnd, msg, w, l)
}

pub(super) unsafe fn route(msg: &MSG) -> bool {
    if !matches!(
        msg.message,
        WM_KEYDOWN | WM_KEYUP | WM_CHAR | WM_SYSKEYDOWN | WM_SYSKEYUP
    ) {
        return false;
    }
    let root = GetAncestor(msg.hwnd, GA_ROOT);
    let mut name = [0u16; 40];
    let len = GetClassNameW(root, &mut name);
    if len == 0
        || !name[..len as usize]
            .iter()
            .copied()
            .eq("AerisSiteStyleEditor".encode_utf16())
    {
        return false;
    }
    if msg.message == WM_KEYDOWN && msg.wParam.0 == VK_ESCAPE.0 as usize {
        let _ = PostMessageW(Some(root), WM_CLOSE, WPARAM(0), LPARAM(0));
    } else if msg.message == WM_KEYDOWN && msg.wParam.0 == VK_TAB.0 as usize {
        let _ = IsDialogMessageW(root, msg);
    } else {
        let _ = TranslateMessage(msg);
        DispatchMessageW(msg);
    }
    true
}

impl App {
    pub(super) unsafe fn edit_site_style(&self) -> Result<()> {
        if self.private_folder.is_some() {
            return Ok(());
        }
        let Some((profile, host)) = self.style_target()? else {
            return Ok(());
        };
        let Some(path) = self.library.path() else {
            return Ok(());
        };
        let db = Connection::open(path).map_err(spaces::database_error)?;
        let css = db
            .query_row(
                "SELECT css FROM site_styles WHERE profile=? AND host=?",
                params![profile, host],
                |r| r.get::<_, String>(0),
            )
            .optional()
            .map_err(spaces::database_error)?
            .unwrap_or_default();
        let title = wide(&format!("Site style · {host}"));
        let mut after = None;
        while let Ok(existing) = FindWindowExW(None, after, CLASS, PCWSTR(title.as_ptr())) {
            after = Some(existing);
            if GetWindow(existing, GW_OWNER) == Ok(self.hwnd) {
                let old = GetWindowLongPtrW(existing, GWLP_USERDATA) as *const Editor;
                if old.as_ref().is_some_and(|e| e.profile == profile) {
                    let _ = SetForegroundWindow(existing);
                    return Ok(());
                }
            }
        }
        let instance = HINSTANCE(GetModuleHandleW(None)?.0);
        RegisterClassW(&WNDCLASSW {
            hInstance: instance,
            lpszClassName: CLASS,
            lpfnWndProc: Some(proc),
            hCursor: LoadCursorW(None, IDC_ARROW)?,
            hbrBackground: HBRUSH((COLOR_WINDOW.0 + 1) as usize as _),
            ..Default::default()
        });
        let mut bounds = RECT::default();
        GetWindowRect(self.hwnd, &mut bounds)?;
        let px = |x: f32| (x * self.scale).round() as i32;
        let hwnd = CreateWindowExW(
            WS_EX_TOOLWINDOW | WS_EX_CONTROLPARENT,
            CLASS,
            PCWSTR(title.as_ptr()),
            WS_OVERLAPPEDWINDOW | WS_CLIPCHILDREN,
            bounds.right - px(438.),
            bounds.top + px(72.),
            px(420.),
            px(330.),
            Some(self.hwnd),
            None,
            Some(instance),
            None,
        )?;
        let result = (|| -> Result<()> {
            for (id, class, text, style) in [
                (
                    LABEL,
                    w!("STATIC"),
                    "CSS for every page of this site",
                    WINDOW_STYLE(0),
                ),
                (
                    FIELD,
                    w!("EDIT"),
                    css.as_str(),
                    WS_BORDER
                        | WS_TABSTOP
                        | WS_VSCROLL
                        | WINDOW_STYLE((ES_MULTILINE | ES_AUTOVSCROLL | ES_WANTRETURN) as u32),
                ),
                (STATUS, w!("STATIC"), "", WINDOW_STYLE(0)),
                (DONE, w!("BUTTON"), "Done", WS_TABSTOP),
                (CLEAR, w!("BUTTON"), "Clear", WS_TABSTOP),
            ] {
                let control = CreateWindowExW(
                    WINDOW_EX_STYLE(0),
                    class,
                    PCWSTR(wide(text).as_ptr()),
                    WS_VISIBLE | WS_CHILD | style,
                    0,
                    0,
                    0,
                    0,
                    Some(hwnd),
                    Some(HMENU(id as usize as _)),
                    Some(instance),
                    None,
                )?;
                if id == FIELD {
                    SendMessageW(control, EM_SETLIMITTEXT, Some(WPARAM(256 * 1024)), None);
                }
            }
            Ok(())
        })();
        if let Err(e) = result {
            let _ = DestroyWindow(hwnd);
            return Err(e);
        }
        let state = Box::new(Editor {
            owner: self.hwnd,
            db,
            profile,
            host,
            dirty: Cell::new(false),
            fonts: Cell::new([HFONT::default(); 2]),
            dark: self.preferences.dark,
        });
        if let Err(e) = state.update_fonts(hwnd) {
            let _ = DestroyWindow(hwnd);
            return Err(e);
        }
        let dark = BOOL::from(self.preferences.dark);
        let _ = DwmSetWindowAttribute(
            hwnd,
            DWMWA_USE_IMMERSIVE_DARK_MODE,
            &dark as *const _ as _,
            size_of::<BOOL>() as u32,
        );
        SetWindowLongPtrW(hwnd, GWLP_USERDATA, Box::into_raw(state) as isize);
        layout(hwnd);
        let _ = ShowWindow(hwnd, SW_SHOW);
        let _ = SetFocus(Some(GetDlgItem(Some(hwnd), FIELD)?));
        Ok(())
    }
}
