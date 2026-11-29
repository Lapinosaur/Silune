use crate::*;
use windows::Win32::UI::Shell::{DefSubclassProc, SetWindowSubclass};

const ROWS: i32 = 101;
const ALWAYS: i32 = 102;

pub(super) struct Picker<'a> {
    pub url: &'a str,
    pub rows: &'a [(i64, String)],
    pub marked: usize,
    pub offers_rule: bool,
}

#[repr(C, align(4))]
struct Dialog {
    header: DLGTEMPLATE,
    menu: u16,
    class: u16,
    title: u16,
    points: u16,
    font: [u16; 9],
}

impl Picker<'_> {
    pub unsafe fn show(&self, owner: HWND) -> Result<Option<(usize, bool)>> {
        if self.rows.is_empty() {
            return Ok(None);
        }
        let template = Dialog {
            header: DLGTEMPLATE {
                style: (WS_POPUP | WS_CAPTION | WS_SYSMENU).0
                    | (DS_MODALFRAME | DS_SETFONT | DS_CENTER) as u32,
                cx: 246,
                cy: self.height() as i16,
                ..Default::default()
            },
            menu: 0,
            class: 0,
            title: 0,
            points: 9,
            font: [83, 101, 103, 111, 101, 32, 85, 73, 0],
        };
        let result = DialogBoxIndirectParamW(
            None,
            &template.header,
            Some(owner),
            Some(dialog_proc),
            LPARAM(self as *const _ as isize),
        );
        if result < 0 {
            return Err(Error::from_thread());
        }
        Ok((result > 0).then(|| (((result - 1) / 2) as usize, (result - 1) % 2 == 1)))
    }
    fn list_height(&self) -> i32 {
        (self.rows.len().min(10) as i32 * 14 + 4).max(36)
    }
    fn height(&self) -> i32 {
        51 + self.list_height() + if self.offers_rule { 17 } else { 0 }
    }
    unsafe fn populate(&self, dlg: HWND) -> Result<()> {
        SetWindowTextW(dlg, w!("Open a link"))?;
        let child =
            |class: PCWSTR, label: &str, id: i32, flags: u32, mut bounds: RECT| -> Result<HWND> {
                MapDialogRect(dlg, &mut bounds)?;
                let ctrl = CreateWindowExW(
                    WINDOW_EX_STYLE(0),
                    class,
                    PCWSTR(wide(label).as_ptr()),
                    WS_CHILD | WS_VISIBLE | WINDOW_STYLE(flags),
                    bounds.left,
                    bounds.top,
                    bounds.right - bounds.left,
                    bounds.bottom - bounds.top,
                    Some(dlg),
                    Some(HMENU(id as usize as _)),
                    None,
                    None,
                )?;
                let font = SendMessageW(dlg, WM_GETFONT, None, None);
                SendMessageW(
                    ctrl,
                    WM_SETFONT,
                    Some(WPARAM(font.0 as usize)),
                    Some(LPARAM(1)),
                );
                Ok(ctrl)
            };
        let r = |left, top, right, bottom| RECT {
            left,
            top,
            right,
            bottom,
        };
        child(
            w!("STATIC"),
            self.url,
            103,
            0x8000 | 0x0080, // SS_PATHELLIPSIS | SS_NOPREFIX
            r(8, 7, 238, 21),
        )?;
        let end = 23 + self.list_height();
        let list = child(
            w!("LISTBOX"),
            "",
            ROWS,
            (WS_VSCROLL | WS_BORDER | WS_TABSTOP).0
                | (LBS_NOTIFY | LBS_NOINTEGRALHEIGHT | LBS_WANTKEYBOARDINPUT) as u32,
            r(8, 22, 238, end),
        )?;
        SetWindowSubclass(list, Some(list_proc), 1, 0).ok()?;
        for (i, (_, name)) in self.rows.iter().enumerate() {
            let label = if i < 10 {
                format!("{}    {name}", (i + 1) % 10)
            } else {
                format!("       {name}")
            };
            SendMessageW(
                list,
                LB_ADDSTRING,
                None,
                Some(LPARAM(wide(&label).as_ptr() as isize)),
            );
        }
        SendMessageW(list, LB_SETCURSEL, Some(WPARAM(self.marked)), None);
        if self.offers_rule {
            child(
                w!("BUTTON"),
                "Always open this site's links in the selected space",
                ALWAYS,
                WS_TABSTOP.0 | BS_AUTOCHECKBOX as u32,
                r(8, end + 3, 238, end + 17),
            )?;
        }
        let y = self.height() - 22;
        child(
            w!("BUTTON"),
            "Open",
            IDOK.0,
            WS_TABSTOP.0 | BS_DEFPUSHBUTTON as u32,
            r(132, y, 181, y + 15),
        )?;
        child(
            w!("BUTTON"),
            "Cancel",
            IDCANCEL.0,
            WS_TABSTOP.0,
            r(187, y, 238, y + 15),
        )?;
        SendMessageW(dlg, DM_SETDEFID, Some(WPARAM(IDOK.0 as usize)), None);
        let _ = SetFocus(Some(list));
        Ok(())
    }
}

unsafe extern "system" fn list_proc(
    hwnd: HWND,
    msg: u32,
    w: WPARAM,
    l: LPARAM,
    _: usize,
    _: usize,
) -> LRESULT {
    let result = DefSubclassProc(hwnd, msg, w, l);
    if msg == WM_LBUTTONUP {
        let row = SendMessageW(hwnd, LB_ITEMFROMPOINT, None, Some(l)).0;
        let index = row & 0xffff;
        let mut bounds = RECT::default();
        let point = POINT {
            x: l.0 as i16 as i32,
            y: (l.0 >> 16) as i16 as i32,
        };
        if row >> 16 == 0
            && SendMessageW(
                hwnd,
                LB_GETITEMRECT,
                Some(WPARAM(index as usize)),
                Some(LPARAM(&mut bounds as *mut _ as isize)),
            )
            .0 != LB_ERR as isize
            && PtInRect(&bounds, point).as_bool()
        {
            if let Ok(dlg) = GetParent(hwnd) {
                choose(dlg, index);
            }
        }
    }
    result
}

unsafe fn choose(dlg: HWND, index: isize) {
    if index < 0 {
        return;
    }
    let checked = GetDlgItem(Some(dlg), ALWAYS)
        .is_ok_and(|button| SendMessageW(button, BM_GETCHECK, None, None).0 == 1);
    let _ = EndDialog(dlg, 1 + index * 2 + isize::from(checked));
}
unsafe extern "system" fn dialog_proc(dlg: HWND, msg: u32, w: WPARAM, l: LPARAM) -> isize {
    match msg {
        WM_INITDIALOG => {
            let picker = &*(l.0 as *const Picker<'_>);
            if picker.populate(dlg).is_err() {
                let _ = EndDialog(dlg, -1);
            }
            0
        }
        WM_VKEYTOITEM => {
            let key = (w.0 & 0xffff) as u32;
            let digit = match key {
                0x30..=0x39 => key - 0x30,
                0x60..=0x69 => key - 0x60,
                0x20 => {
                    if let Ok(button) = GetDlgItem(Some(dlg), ALWAYS) {
                        SendMessageW(button, BM_CLICK, None, None);
                    }
                    return -2;
                }
                _ => return -1,
            };
            let index = (digit + 9) % 10;
            if (index as isize) < SendMessageW(HWND(l.0 as _), LB_GETCOUNT, None, None).0 {
                choose(dlg, index as isize);
            }
            -2
        }
        WM_COMMAND => {
            let id = (w.0 & 0xffff) as i32;
            if id == IDCANCEL.0 {
                let _ = EndDialog(dlg, 0);
                return 1;
            }
            if id == IDOK.0 || (id == ROWS && w.0 >> 16 == LBN_DBLCLK as usize) {
                if let Ok(list) = GetDlgItem(Some(dlg), ROWS) {
                    choose(dlg, SendMessageW(list, LB_GETCURSEL, None, None).0);
                }
                return 1;
            }
            0
        }
        WM_CLOSE => {
            let _ = EndDialog(dlg, 0);
            1
        }
        _ => 0,
    }
}
