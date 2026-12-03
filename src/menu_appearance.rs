//! Shared appearance for Silune choices and command menus. Windows owns navigation and submenu lifetimes.
use crate::*;
use windows::Win32::UI::{
    Accessibility::{MSAAMENUINFO, MSAA_MENU_SIG},
    Shell::{DefSubclassProc, RemoveWindowSubclass, SetWindowSubclass},
};

pub(crate) struct Command<'a> {
    pub id: usize,
    pub label: &'a str,
    pub enabled: bool,
    pub glyph: u16,
    pub path: &'static [&'static str],
    pub checked: bool,
    pub destructive: bool,
    pub preview: Option<Placement>,
    pub help: String,
    pub group: &'static str,
}

impl<'a> Command<'a> {
    pub(crate) fn new(id: usize, label: &'a str, glyph: u16, group: &'static str) -> Self {
        Self {
            id,
            label,
            glyph,
            group,
            enabled: true,
            destructive: false,
            checked: false,
            path: &[],
            preview: None,
            help: String::new(),
        }
    }
}

/// Cap the complete menu row, including its icon and trailing actions.
pub(crate) fn content_width(measured: i32, scale: f32) -> i32 {
    measured.clamp(1, (360. * scale).round().max(1.) as i32)
}

#[repr(C)]
struct Entry {
    // Windows accessibility reads this header through MENUITEMINFO::dwItemData.
    accessible: MSAAMENUINFO,
    text: Vec<u16>,
    menu: HMENU,
    position: u32,
    id: usize,
    glyph: u16,
    destructive: bool,
    preview: Option<Placement>,
    help: String,
    kind: MENU_ITEM_TYPE,
    bitmap: HBITMAP,
    group_start: Option<&'static str>,
    submenu: bool,
    check_gutter: bool,
    sample_gutter: bool,
}

struct Skin {
    shortcut_state: Cell<u32>,
    entries: Vec<Entry>,
    font: HFONT,
    scale: f32,
    icon_font: HFONT,
    hint: Option<HWND>,
}

impl Drop for Skin {
    fn drop(&mut self) {
        unsafe {
            if let Some(hint) = self.hint {
                let _ = DestroyWindow(hint);
            }
            if !self.icon_font.is_invalid() {
                let _ = DeleteObject(self.icon_font.into());
            }
            let _ = DeleteObject(self.font.into());
        }
    }
}

impl Skin {
    fn px(&self, value: f32) -> i32 {
        (value * self.scale).round() as i32
    }

    unsafe fn read(&mut self, menu: HMENU, commands: &[Command]) -> Result<()> {
        let count = GetMenuItemCount(Some(menu));
        if count < 0 {
            return Err(Error::from_thread());
        }
        let mut check_gutter = false;
        let mut sample_gutter = false;
        for position in 0..count as u32 {
            let mut info = MENUITEMINFOW {
                cbSize: size_of::<MENUITEMINFOW>() as u32,
                fMask: MIIM_STATE | MIIM_BITMAP,
                ..Default::default()
            };
            GetMenuItemInfoW(menu, position, true, &mut info)?;
            check_gutter |= info.fState.contains(MFS_CHECKED);
            sample_gutter |= !info.hbmpItem.is_invalid();
            if check_gutter && sample_gutter {
                break;
            }
        }
        for position in 0..count as u32 {
            let mut info = MENUITEMINFOW {
                cbSize: size_of::<MENUITEMINFOW>() as u32,
                fMask: MIIM_ID | MIIM_FTYPE | MIIM_BITMAP | MIIM_SUBMENU | MIIM_STRING,
                ..Default::default()
            };
            GetMenuItemInfoW(menu, position, true, &mut info)?;
            let mut name = vec![0; info.cch as usize + 1];
            info.dwTypeData = PWSTR(name.as_mut_ptr());
            info.cch = name.len() as u32;
            GetMenuItemInfoW(menu, position, true, &mut info)?;
            let label = String::from_utf16_lossy(&name[..info.cch as usize]).replace("&&", "&");
            let mut text = wide(&label);
            let command = commands.iter().find(|c| c.id == info.wID as usize);
            let group_start = if info.fType.contains(MFT_SEPARATOR) && position + 1 < count as u32 {
                let next = GetMenuItemID(menu, (position + 1) as i32) as usize;
                commands
                    .iter()
                    .find(|cmd| cmd.id == next)
                    .map(|cmd| cmd.group)
                    .filter(|group| !group.is_empty())
            } else {
                None
            };
            self.entries.push(Entry {
                accessible: MSAAMENUINFO {
                    dwMSAASignature: MSAA_MENU_SIG as u32,
                    cchWText: (text.len() - 1) as u32,
                    pszWText: PWSTR(text.as_mut_ptr()),
                },
                text,
                menu,
                position,
                id: info.wID as usize,
                glyph: command.map_or(0, |c| c.glyph),
                destructive: command.is_some_and(|c| c.destructive),
                preview: command.and_then(|c| c.preview),
                help: command.map_or_else(String::new, |c| c.help.clone()),
                kind: info.fType,
                bitmap: info.hbmpItem,
                group_start,
                submenu: !info.hSubMenu.is_invalid(),
                check_gutter,
                sample_gutter,
            });
            if !info.hSubMenu.is_invalid() {
                self.read(info.hSubMenu, commands)?;
            }
        }
        Ok(())
    }

    unsafe fn draw(&self, row: &Entry, d: &DRAWITEMSTRUCT) {
        let p = native_bubbles::palette();
        let dc = d.hDC;
        let saved = SaveDC(dc);
        let r = d.rcItem;
        let brush = GetStockObject(DC_BRUSH);
        SetDCBrushColor(dc, p.background);
        FillRect(dc, &r, HBRUSH(brush.0));
        if row.kind.contains(MFT_SEPARATOR) {
            let y = (r.top + r.bottom) / 2;
            let mut line_start = r.left + self.px(15.);
            if let Some(name) = row.group_start {
                SelectObject(dc, self.font.into());
                SetTextColor(dc, p.secondary);
                SetBkMode(dc, TRANSPARENT);
                let mut text: Vec<_> = name.encode_utf16().collect();
                let mut heading = RECT {
                    left: line_start,
                    ..r
                };
                let mut size = SIZE::default();
                let _ = GetTextExtentPoint32W(dc, &text, &mut size);
                DrawTextW(
                    dc,
                    &mut text,
                    &mut heading,
                    DT_VCENTER | DT_SINGLELINE | DT_NOPREFIX,
                );
                line_start += size.cx + self.px(10.);
            }
            SetDCBrushColor(dc, if p.high_contrast { p.border } else { p.hover });
            FillRect(
                dc,
                &RECT {
                    left: line_start,
                    top: y,
                    right: r.right - self.px(9.),
                    bottom: y + 1,
                },
                HBRUSH(brush.0),
            );
        } else {
            let selected = d.itemState.0 & (ODS_SELECTED.0 | ODS_FOCUS.0) != 0;
            let disabled = d.itemState.0 & ODS_DISABLED.0 != 0 || d.itemState.0 & ODS_GRAYED.0 != 0;
            let disabled_ink = if p.high_contrast {
                COLORREF(GetSysColor(COLOR_GRAYTEXT))
            } else {
                p.secondary
            };
            let ink = if disabled {
                disabled_ink
            } else {
                p.command_ink(row.destructive, selected)
            };
            let hover = p.command_hover(row.destructive);
            if selected && !disabled {
                let mut bounds = r;
                let _ = InflateRect(&mut bounds, -self.px(5.), -self.px(1.));
                native_bubbles::rounded(dc, bounds, self.px(7.), Some(hover), None);
            }
            SelectObject(dc, self.font.into());
            SetBkMode(dc, TRANSPARENT);
            SetTextColor(dc, ink);
            let mut text_box = r;
            text_box.left += self.px(14.);
            let flags = DT_SINGLELINE | DT_VCENTER | DT_NOPREFIX;
            if d.itemState.0 & ODS_CHECKED.0 != 0 {
                let size = self.px(18.);
                choice_mark::glyph(
                    dc,
                    text_box.left - self.px(2.),
                    (r.top + r.bottom - size) / 2,
                    size,
                    1,
                    components::ControlState {
                        hot: selected,
                        disabled,
                        ..Default::default()
                    },
                    native_bubbles::rgb(if selected && !disabled {
                        hover
                    } else {
                        p.background
                    }),
                );
            }
            if row.check_gutter {
                text_box.left += self.px(21.);
            }
            if !row.bitmap.is_invalid() {
                native_bubbles::paint_menu_art(
                    dc,
                    row.bitmap,
                    text_box.left,
                    (r.top + r.bottom) / 2,
                );
            }
            if row.sample_gutter {
                text_box.left += self.px(32.);
            }
            text_box.right -= self.px(15.);
            if row.glyph != 0 {
                let old = SelectObject(dc, self.icon_font.into());
                let mut glyph_box = text_box;
                glyph_box.left = glyph_box.right - self.px(18.);
                DrawTextW(dc, &mut [row.glyph], &mut glyph_box, flags | DT_CENTER);
                SelectObject(dc, old);
                text_box.right -= self.px(30.);
            }
            let text = &row.text[..row.text.len() - 1];
            let mut parts = text.splitn(2, |c| *c == 9);
            let mut label = parts.next().unwrap_or_default().to_vec();
            if let Some(shortcut) = parts.next() {
                let width = if shortcut.contains(&(b'+' as u16)) {
                    keycaps::gdi(
                        dc,
                        &String::from_utf16_lossy(shortcut),
                        text_box,
                        self.scale,
                        false,
                    )
                } else {
                    let mut size = SIZE::default();
                    let _ = GetTextExtentPoint32W(dc, shortcut, &mut size);
                    let previous =
                        SetTextColor(dc, if selected { p.hover_text } else { p.secondary });
                    DrawTextW(dc, &mut shortcut.to_vec(), &mut text_box, flags | DT_RIGHT);
                    SetTextColor(dc, previous);
                    size.cx
                };
                text_box.right -= width + self.px(14.);
            }
            DrawTextW(dc, &mut label, &mut text_box, flags | DT_END_ELLIPSIS);
        }
        let _ = RestoreDC(dc, saved);
    }
}

fn hint_position(
    work: RECT,
    row: RECT,
    menus: &[RECT],
    width: i32,
    height: i32,
    gap: i32,
) -> Option<POINT> {
    if width <= 0
        || height <= 0
        || work.right - work.left < width
        || work.bottom - work.top < height
    {
        return None;
    }
    let x = row.left.clamp(work.left, work.right - width);
    let y = row.top.clamp(work.top, work.bottom - height);
    let left = menus.iter().map(|r| r.left).min().unwrap_or(row.left);
    let right = menus.iter().map(|r| r.right).max().unwrap_or(row.right);
    let top = menus.iter().map(|r| r.top).min().unwrap_or(row.top);
    let bottom = menus.iter().map(|r| r.bottom).max().unwrap_or(row.bottom);
    [
        (row.right + gap, y),
        (row.left - gap - width, y),
        (right + gap, y),
        (left - gap - width, y),
        (x, bottom + gap),
        (x, top - gap - height),
    ]
    .into_iter()
    .find(|&(x, y)| {
        x >= work.left
            && x + width <= work.right
            && y >= work.top
            && y + height <= work.bottom
            && menus.iter().all(|m| {
                x + width <= m.left || x >= m.right || y + height <= m.top || y >= m.bottom
            })
    })
    .map(|(x, y)| POINT { x, y })
}

unsafe extern "system" fn owner(
    hwnd: HWND,
    msg: u32,
    w: WPARAM,
    l: LPARAM,
    _: usize,
    data: usize,
) -> LRESULT {
    let skin = &*(data as *const Skin);
    if msg == WM_ENTERIDLE && w.0 == MSGF_MENU as usize && l.0 != 0 {
        let state = [VK_CONTROL.0, VK_SHIFT.0, VK_MENU.0, b'T' as u16]
            .iter()
            .enumerate()
            .fold(0, |state, (i, key)| {
                state | (u32::from(GetKeyState(*key as i32) < 0) << i)
            });
        if skin.shortcut_state.replace(state) != state {
            let _ = InvalidateRect(Some(HWND(l.0 as _)), None, false);
        }
    }
    if matches!(msg, WM_INITMENUPOPUP | WM_UNINITMENUPOPUP) {
        if let Some(hint) = skin.hint {
            let _ = ShowWindow(hint, SW_HIDE);
        }
    } else if msg == WM_MENUSELECT {
        if let Some(hint) = skin.hint {
            let id = w.0 & 0xffff;
            let menu = HMENU(l.0 as _);
            let selected = skin.entries.iter().find(|r| {
                (w.0 >> 16) & MF_POPUP.0 as usize == 0
                    && r.id == id
                    && r.menu == menu
                    && !r.help.is_empty()
            });
            if let Some(row) = selected {
                let mut anchor = RECT::default();
                if GetMenuItemRect(Some(hwnd), menu, row.position, &mut anchor).is_ok() {
                    let mut monitor = MONITORINFO {
                        cbSize: size_of::<MONITORINFO>() as u32,
                        ..Default::default()
                    };
                    if GetMonitorInfoW(
                        MonitorFromRect(&anchor, MONITOR_DEFAULTTONEAREST),
                        &mut monitor,
                    )
                    .as_bool()
                    {
                        let work = monitor.rcWork;
                        let dc = GetDC(Some(hwnd));
                        let old = SelectObject(dc, skin.font.into());
                        let mut size = SIZE::default();
                        let label = wide(&row.help);
                        let _ = GetTextExtentPoint32W(dc, &label[..label.len() - 1], &mut size);
                        SelectObject(dc, old);
                        ReleaseDC(Some(hwnd), dc);
                        let extra = if let Some(preview) = row.preview {
                            let _ = SetPropW(
                                hint,
                                w!("SilunePlacement"),
                                Some(HANDLE(preview as usize as _)),
                            );
                            44.
                        } else {
                            let _ = RemovePropW(hint, w!("SilunePlacement"));
                            0.
                        };
                        let width = (size.cx + skin.px(28. + extra)).min(work.right - work.left);
                        let height = skin.px(32.);
                        let gap = skin.px(8.);
                        let Some(point) = hint_position(
                            work,
                            anchor,
                            &native_bubbles::visible_menu_bounds(),
                            width,
                            height,
                            gap,
                        ) else {
                            let _ = ShowWindow(hint, SW_HIDE);
                            return DefSubclassProc(hwnd, msg, w, l);
                        };
                        let _ = SetWindowTextW(hint, PCWSTR(label.as_ptr()));
                        let _ = SetWindowPos(
                            hint,
                            Some(HWND_TOPMOST),
                            point.x,
                            point.y,
                            width,
                            height,
                            SWP_NOACTIVATE | SWP_SHOWWINDOW,
                        );
                    }
                }
            } else {
                let _ = ShowWindow(hint, SW_HIDE);
            }
        }
    } else if msg == WM_MENUCHAR {
        let menu = HMENU(l.0 as _);
        if let Some(key) = char::from_u32((w.0 & 0xffff) as u32) {
            let mut matches = skin.entries.iter().filter(|r| {
                r.menu == menu
                    && !r.kind.contains(MFT_SEPARATOR)
                    && GetMenuState(menu, r.position, MF_BYPOSITION) & (MF_DISABLED.0 | MF_GRAYED.0)
                        == 0
                    && String::from_utf16_lossy(&r.text)
                        .to_lowercase()
                        .starts_with(&key.to_lowercase().to_string())
            });
            if let Some(first) = matches.next() {
                let second = matches.next();
                let active = skin
                    .entries
                    .iter()
                    .find(|r| {
                        r.menu == menu
                            && GetMenuState(menu, r.position, MF_BYPOSITION) & MF_HILITE.0 != 0
                    })
                    .map(|r| r.position);
                let pick = std::iter::once(first)
                    .chain(second)
                    .chain(matches)
                    .find(|r| active.is_none_or(|i| r.position > i))
                    .unwrap_or(first);
                return LRESULT(
                    ((if second.is_some() {
                        MNC_SELECT
                    } else {
                        MNC_EXECUTE
                    }) as isize)
                        << 16
                        | pick.position as isize,
                );
            }
        }
    } else if l.0 != 0 && (msg == WM_DRAWITEM || msg == WM_MEASUREITEM) {
        let (kind, ptr) = if msg == WM_DRAWITEM {
            let d = &*(l.0 as *const DRAWITEMSTRUCT);
            (d.CtlType, d.itemData)
        } else {
            let d = &*(l.0 as *const MEASUREITEMSTRUCT);
            (d.CtlType, d.itemData)
        };
        if kind == ODT_MENU {
            if let Some(row) = skin
                .entries
                .iter()
                .find(|entry| std::ptr::eq(*entry, ptr as *const Entry))
            {
                if msg == WM_DRAWITEM {
                    skin.draw(row, &*(l.0 as *const DRAWITEMSTRUCT));
                } else {
                    let measure = &mut *(l.0 as *mut MEASUREITEMSTRUCT);
                    let dc = GetDC(Some(hwnd));
                    let old = SelectObject(dc, skin.font.into());
                    let mut size = SIZE::default();
                    let mut parts = row.text[..row.text.len() - 1].splitn(2, |k| *k == 9);
                    let _ = GetTextExtentPoint32W(dc, parts.next().unwrap_or_default(), &mut size);
                    if let Some(keys) = parts.next() {
                        size.cx +=
                            keycaps::gdi_width(dc, &String::from_utf16_lossy(keys), skin.scale)
                                + skin.px(14.);
                    }
                    SelectObject(dc, old);
                    ReleaseDC(Some(hwnd), dc);
                    measure.itemHeight = skin.px(if row.kind.contains(MFT_SEPARATOR) {
                        if row.group_start.is_some() {
                            24.
                        } else {
                            7.
                        }
                    } else {
                        32.
                    }) as u32;
                    let mut padding = 29.; // Text insets on both sides.
                    if row.check_gutter {
                        padding += 21.;
                    }
                    if row.sample_gutter {
                        padding += 32.;
                    }
                    if row.glyph != 0 {
                        padding += 30.;
                    }
                    measure.itemWidth =
                        content_width(size.cx + skin.px(padding), skin.scale) as u32;
                }
                return LRESULT(1);
            }
        }
    }
    DefSubclassProc(hwnd, msg, w, l)
}

pub(crate) unsafe fn track(
    menu: HMENU,
    flags: TRACK_POPUP_MENU_FLAGS,
    x: i32,
    y: i32,
    hwnd: HWND,
) -> Result<i32> {
    track_with_commands(menu, flags, x, y, hwnd, &[])
}

pub(super) struct Anchor {
    pub(super) point: POINT,
    flags: TRACK_POPUP_MENU_FLAGS,
}

impl Anchor {
    pub(super) fn popup_bounds(&self, work: RECT, width: i32, height: i32) -> RECT {
        let width = width.min(work.right - work.left);
        let available = if self.flags.contains(TPM_BOTTOMALIGN) {
            self.point.y.min(work.bottom) - work.top
        } else {
            work.bottom - work.top
        };
        let height = height.min(available.max(1));
        let x = if self.flags.contains(TPM_RIGHTALIGN) {
            self.point.x - width
        } else {
            self.point.x
        };
        let y = if self.flags.contains(TPM_BOTTOMALIGN) {
            self.point.y - height
        } else {
            self.point.y
        };
        let left = x.clamp(work.left, work.right - width);
        let top = y.clamp(work.top, work.bottom - height);
        RECT {
            left,
            top,
            right: left + width,
            bottom: top + height,
        }
    }
}
unsafe fn choose_commands(
    hwnd: HWND,
    anchor: Anchor,
    commands: &[Command],
) -> Result<Option<usize>> {
    let menu = CreatePopupMenu()?;
    let result = (|| {
        append_commands(
            menu,
            &commands.iter().collect::<Vec<_>>(),
            0,
            anchor.flags.contains(TPM_BOTTOMALIGN),
        )?;
        let picked = track_with_commands(
            menu,
            anchor.flags,
            anchor.point.x,
            anchor.point.y,
            hwnd,
            commands,
        )?;
        Ok((picked as usize).checked_sub(1))
    })();
    let _ = DestroyMenu(menu);
    result
}

// The native menu owns attached children and handles keyboard, hover and cancellation.
unsafe fn append_commands(
    menu: HMENU,
    commands: &[&Command],
    depth: usize,
    upward: bool,
) -> Result<()> {
    let mut branches = std::collections::BTreeSet::new();
    let mut previous = None;
    for i in 0..commands.len() {
        let command = commands[if upward { commands.len() - 1 - i } else { i }];
        let branch = command.path.get(depth);
        if branch.is_some_and(|name| !branches.insert(*name)) {
            continue;
        }
        if previous.is_some_and(|group| group != command.group) {
            AppendMenuW(menu, MF_SEPARATOR, 0, PCWSTR::null())?;
        }
        previous = Some(command.group);
        if let Some(name) = branch {
            let children: Vec<_> = commands
                .iter()
                .copied()
                .filter(|c| c.path.get(depth) == Some(name))
                .collect();
            let child = CreatePopupMenu()?;
            let flags = if children.iter().any(|c| c.enabled) {
                MF_POPUP
            } else {
                MF_POPUP | MF_GRAYED
            };
            if let Err(error) =
                AppendMenuW(menu, flags, child.0 as usize, PCWSTR(wide(name).as_ptr()))
            {
                let _ = DestroyMenu(child);
                return Err(error);
            }
            append_commands(child, &children, depth + 1, false)?;
        } else {
            let mut flags = MF_STRING;
            if !command.enabled {
                flags |= MF_GRAYED;
            }
            if command.checked {
                flags |= MF_CHECKED;
            }
            let label = command.label.replace('&', "&&");
            AppendMenuW(menu, flags, command.id, PCWSTR(wide(&label).as_ptr()))?;
        }
    }
    Ok(())
}

thread_local! {
    static DISCLOSURES: RefCell<std::collections::BTreeMap<usize, Vec<u32>>> = const { RefCell::new(std::collections::BTreeMap::new()) };
}

// Windows draws its submenu triangle after owner-drawn rows, using the system menu ink.
pub(super) unsafe fn paint_disclosures(hwnd: HWND, dc: HDC, window_coords: bool) {
    if dc.is_invalid() || DISCLOSURES.with(|all| all.borrow().is_empty()) {
        return;
    }
    let menu = HMENU(SendMessageW(hwnd, MN_GETHMENU, None, None).0 as _);
    if menu.is_invalid() {
        return;
    }
    let mut origin = POINT::default();
    if window_coords {
        let mut bounds = RECT::default();
        if GetWindowRect(hwnd, &mut bounds).is_err() {
            return;
        }
        origin.x = bounds.left;
        origin.y = bounds.top;
    } else if !ClientToScreen(hwnd, &mut origin).as_bool() {
        return;
    }
    let p = native_bubbles::palette();
    let scale = GetDpiForWindow(hwnd).max(96) as f32 / 96.;
    let px = |v: f32| (v * scale).round() as i32;
    let saved = SaveDC(dc);
    let brush = HBRUSH(GetStockObject(DC_BRUSH).0);
    SelectObject(dc, GetStockObject(DC_PEN));
    DISCLOSURES.with(|all| {
        let all = all.borrow();
        for &i in all.get(&(menu.0 as usize)).into_iter().flatten() {
            let mut item = RECT::default();
            if GetMenuItemRect(None, menu, i, &mut item).is_err() {
                continue;
            }
            let x = item.right - origin.x - px(10.);
            let y = (item.top + item.bottom) / 2 - origin.y;
            let state = GetMenuState(menu, i, MF_BYPOSITION);
            let selected = state & MF_HILITE.0 != 0;
            let disabled = state & (MF_DISABLED.0 | MF_GRAYED.0) != 0;
            SetDCBrushColor(
                dc,
                if selected && !disabled {
                    p.selection_surface()
                } else {
                    p.background
                },
            );
            FillRect(
                dc,
                &RECT {
                    left: x - px(6.),
                    top: y - px(7.),
                    right: x + px(5.),
                    bottom: y + px(7.),
                },
                brush,
            );
            SetDCPenColor(
                dc,
                if disabled {
                    p.secondary
                } else if selected {
                    p.hover_text
                } else {
                    p.text
                },
            );
            let points = [
                POINT {
                    x: x - px(2.),
                    y: y - px(4.),
                },
                POINT { x: x + px(2.), y },
                POINT {
                    x: x - px(2.),
                    y: y + px(4.),
                },
            ];
            let _ = Polyline(dc, &points);
        }
    });
    let _ = RestoreDC(dc, saved);
}

// Scope styling to the menu windows Windows creates for this popup on our own UI thread.
unsafe extern "system" fn menu_window(code: i32, w: WPARAM, l: LPARAM) -> LRESULT {
    if code >= 0 && l.0 != 0 {
        let call = &*(l.0 as *const CWPSTRUCT);
        if call.message == WM_CREATE {
            let mut class = [0; 16];
            let n = GetClassNameW(call.hwnd, &mut class);
            if n == 6 && &class[..6] == w!("#32768").as_wide() {
                native_bubbles::attach(call.hwnd, native_bubbles::Role::Menu);
            }
        }
    }
    CallNextHookEx(None, code, w, l)
}

unsafe fn track_with_commands(
    menu: HMENU,
    flags: TRACK_POPUP_MENU_FLAGS,
    x: i32,
    y: i32,
    hwnd: HWND,
    commands: &[Command],
) -> Result<i32> {
    let scale = GetDpiForWindow(hwnd).max(96) as f32 / 96.;
    let mut skin = Skin {
        shortcut_state: Cell::new(0),
        entries: Vec::new(),
        font: dpi::control_font(14., scale)?,
        scale,
        icon_font: HFONT::default(),
        hint: None,
    };
    if !commands.is_empty() {
        skin.icon_font = dpi::control_font_family(w!("Segoe MDL2 Assets"), 16., scale)?;
        let hint = CreateWindowExW(
            WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW | WS_EX_TRANSPARENT,
            w!("STATIC"),
            w!(""),
            WS_POPUP | WS_DISABLED,
            0,
            0,
            0,
            0,
            Some(hwnd),
            None,
            None,
            None,
        )?;
        native_bubbles::attach(hint, native_bubbles::Role::Hint);
        dpi::assign_font(hint, skin.font);
        skin.hint = Some(hint);
    }
    let mut monitor = MONITORINFO {
        cbSize: size_of::<MONITORINFO>() as u32,
        ..Default::default()
    };
    if GetMonitorInfoW(
        MonitorFromPoint(POINT { x, y }, MONITOR_DEFAULTTONEAREST),
        &mut monitor,
    )
    .as_bool()
    {
        // Windows adds its scroll arrows and frame outside cyMax.
        let bottom = if flags.contains(TPM_BOTTOMALIGN) {
            y.min(monitor.rcWork.bottom)
        } else {
            monitor.rcWork.bottom
        };
        let available = bottom - monitor.rcWork.top - skin.px(40.);
        let bounds = MENUINFO {
            cbSize: size_of::<MENUINFO>() as u32,
            fMask: MIM_MAXHEIGHT | MIM_APPLYTOSUBMENUS,
            cyMax: available.clamp(1, skin.px(640.)) as u32,
            ..Default::default()
        };
        SetMenuInfo(menu, &bounds)?;
    }
    skin.read(menu, commands)?;
    let id = (&raw const skin) as usize;
    SetWindowSubclass(hwnd, Some(owner), id, id).ok()?;
    let background = CreateSolidBrush(native_bubbles::palette().background);
    let background_info = |brush| MENUINFO {
        cbSize: size_of::<MENUINFO>() as u32,
        fMask: MIM_BACKGROUND | MIM_APPLYTOSUBMENUS,
        hbrBack: brush,
        ..Default::default()
    };
    if !background.is_invalid() {
        let _ = SetMenuInfo(menu, &background_info(background));
    }
    // The entries stay at stable addresses throughout the modal menu loop.
    let attach = |row: &Entry, active: bool| -> Result<()> {
        let info = MENUITEMINFOW {
            cbSize: size_of::<MENUITEMINFOW>() as u32,
            // Leaving a bitmap on an owner-drawn item lets Windows size the row to
            // that bitmap alone. The skin already paints it alongside the label.
            fMask: MIIM_FTYPE | MIIM_DATA | MIIM_BITMAP,
            hbmpItem: if active {
                HBITMAP::default()
            } else {
                row.bitmap
            },
            fType: if active {
                row.kind | MFT_OWNERDRAW
            } else {
                row.kind
            },
            dwItemData: if active {
                row as *const Entry as usize
            } else {
                0
            },
            ..Default::default()
        };
        SetMenuItemInfoW(row.menu, row.position, true, &info)
    };
    DISCLOSURES.with(|all| {
        let mut all = all.borrow_mut();
        for entry in skin.entries.iter().filter(|e| e.submenu) {
            all.entry(entry.menu.0 as usize)
                .or_default()
                .push(entry.position);
        }
    });
    let result = skin
        .entries
        .iter()
        .try_for_each(|row| attach(row, true))
        .map(|()| {
            let hook = SetWindowsHookExW(
                WH_CALLWNDPROC,
                Some(menu_window),
                None,
                windows::Win32::System::Threading::GetCurrentThreadId(),
            )
            .ok();
            // The Windows fade snapshots owner-drawn menus before their first complete paint.
            let result = TrackPopupMenu(
                menu,
                flags | TPM_WORKAREA | TPM_NOANIMATION,
                x,
                y,
                None,
                hwnd,
                None,
            )
            .0;
            if let Some(hook) = hook {
                let _ = UnhookWindowsHookEx(hook);
            }
            result
        });
    DISCLOSURES.with(|all| {
        let mut all = all.borrow_mut();
        for entry in skin.entries.iter().filter(|e| e.submenu) {
            all.remove(&(entry.menu.0 as usize));
        }
    });
    for row in &skin.entries {
        let _ = attach(row, false);
    }
    let _ = RemoveWindowSubclass(hwnd, Some(owner), id);
    if !background.is_invalid() {
        let _ = SetMenuInfo(menu, &background_info(GetSysColorBrush(COLOR_MENU)));
        let _ = DeleteObject(background.into());
    }
    result
}

impl App {
    pub(super) unsafe fn menu_anchor(&self, x: f32, y: f32) -> Result<Anchor> {
        let mut flags = TPM_RETURNCMD;
        let (mut x, mut y) = (x, y);
        if !self.preferences.horizontal
            && self.expanded_column()
            && (self.height - 44. ..self.height - 8.).contains(&y)
        {
            let left = self.column_origin() + 10.;
            let width = self.foot_width();
            let offset = x - left;
            if offset >= 0. && offset < width * self.footer_controls().count() as f32 {
                let slot = left + (offset / width).floor() * width;
                y = self.height - 44. - 6.;
                x = if self.right_column() {
                    flags |= TPM_RIGHTALIGN;
                    slot + width
                } else {
                    slot
                };
                flags |= TPM_BOTTOMALIGN;
            }
        }
        let mut point = POINT {
            x: (x * self.scale).round() as i32,
            y: (y * self.scale).round() as i32,
        };
        ClientToScreen(self.hwnd, &mut point).ok()?;
        Ok(Anchor { point, flags })
    }
    pub(crate) unsafe fn choose<'a>(
        &self,
        x: f32,
        y: f32,
        names: impl Iterator<Item = &'a str>,
        selected: &str,
    ) -> Result<Option<usize>> {
        self.choose_items(
            x,
            y,
            names.map(|name| {
                let mut item = components::MenuItem::new(name);
                item.checked = name == selected;
                item
            }),
        )
    }
    pub(crate) unsafe fn choose_items<'a>(
        &self,
        x: f32,
        y: f32,
        items: impl Iterator<Item = components::MenuItem<'a>>,
    ) -> Result<Option<usize>> {
        self.choose_items_with_previews(x, y, items, &[])
    }

    pub(crate) unsafe fn choose_samples<'a>(
        &self,
        x: f32,
        y: f32,
        options: impl Iterator<Item = (&'a str, Option<option_preview::Sample>)>,
        selected: usize,
    ) -> Result<Option<usize>> {
        self.choose_artwork(
            x,
            y,
            options.map(|(name, sample)| (name, sample.map(option_preview::MenuArt::Preview))),
            selected,
        )
    }
    pub(crate) unsafe fn choose_artwork<'a>(
        &self,
        x: f32,
        y: f32,
        options: impl Iterator<Item = (&'a str, Option<option_preview::MenuArt>)>,
        selected: usize,
    ) -> Result<Option<usize>> {
        let (labels, samples): (Vec<_>, Vec<_>) = options.unzip();
        self.choose_items_with_previews(
            x,
            y,
            labels.into_iter().enumerate().map(|(index, label)| {
                let mut item = components::MenuItem::new(label);
                item.checked = index == selected;
                item
            }),
            &samples,
        )
    }

    pub(crate) unsafe fn choose_symbols<'a>(
        &self,
        x: f32,
        y: f32,
        options: impl Iterator<Item = (&'a str, Option<&'static str>)>,
        selected: Option<usize>,
    ) -> Result<Option<usize>> {
        let (labels, artwork): (Vec<_>, Vec<_>) = options
            .map(|(label, symbol)| (label, symbol.map(option_preview::MenuArt::Symbol)))
            .unzip();
        self.choose_items_with_previews(
            x,
            y,
            labels.into_iter().enumerate().map(|(index, label)| {
                let mut item = components::MenuItem::new(label);
                item.checked = Some(index) == selected;
                item
            }),
            &artwork,
        )
    }
    unsafe fn choose_items_with_previews<'a>(
        &self,
        x: f32,
        y: f32,
        items: impl Iterator<Item = components::MenuItem<'a>>,
        samples: &[Option<option_preview::MenuArt>],
    ) -> Result<Option<usize>> {
        let menu = CreatePopupMenu()?;
        let mut bitmaps = Vec::new();
        let result = (|| -> Result<Option<usize>> {
            let anchor = self.menu_anchor(x, y)?;
            let mut ordered: Vec<_> = items.enumerate().collect();
            if anchor.flags.contains(TPM_BOTTOMALIGN) {
                ordered.reverse();
            }
            let mut previous_symbol = None;
            for (index, item) in ordered {
                let symbol = matches!(
                    samples.get(index),
                    Some(Some(option_preview::MenuArt::Symbol(_)))
                );
                if previous_symbol
                    .replace(symbol)
                    .is_some_and(|previous| previous != symbol)
                {
                    AppendMenuW(menu, MF_SEPARATOR, 0, None)?;
                }
                let position = GetMenuItemCount(Some(menu)) as usize;
                let checked = if item.checked {
                    MF_CHECKED
                } else {
                    MF_UNCHECKED
                };
                AppendMenuW(
                    menu,
                    MF_STRING | checked | if item.enabled { MF_ENABLED } else { MF_GRAYED },
                    index + 1,
                    PCWSTR(wide(&item.label.replace('&', "&&")).as_ptr()),
                )?;
                if let Some(Some(sample)) = samples.get(index) {
                    match option_preview::MenuBitmap::attach(
                        menu,
                        position,
                        sample,
                        &self.graphics,
                        self.scale,
                    ) {
                        Ok(bitmap) => bitmaps.push(bitmap),
                        // An unavailable SVG renderer must leave every provider selectable.
                        Err(_) if matches!(sample, option_preview::MenuArt::Symbol(_)) => {}
                        Err(error) => return Err(error),
                    }
                }
            }
            let item = track(
                menu,
                anchor.flags,
                anchor.point.x,
                anchor.point.y,
                self.hwnd,
            )?;
            Ok((item as usize).checked_sub(1))
        })();
        DestroyMenu(menu)?;
        result
    }

    pub(crate) unsafe fn show_commands(
        &self,
        x: f32,
        y: f32,
        commands: &[Command],
    ) -> Result<Option<usize>> {
        choose_commands(self.hwnd, self.menu_anchor(x, y)?, commands)
    }
}

#[derive(Clone, Copy)]
#[repr(usize)]
pub(crate) enum Placement {
    Panel = 1,
    Earlier = 2,
    Later = 3,
}

/// Draw a compact spatial preview before the description of a placement command.
pub(crate) unsafe fn paint_placement_hint(hwnd: HWND, dc: HDC, bounds: &mut RECT) {
    let style = GetPropW(hwnd, w!("SilunePlacement")).0 as usize;
    if style == 0 {
        return;
    }
    let scale = GetDpiForWindow(hwnd).max(96) as f32 / 96.;
    let px = |v: f32| (v * scale).round() as i32;
    let left = bounds.left + px(8.);
    let top = (bounds.top + bounds.bottom - px(18.)) / 2;
    let area = |x: f32, y: f32, w: f32, h: f32| RECT {
        left: left + px(x),
        top: top + px(y),
        right: left + px(x + w),
        bottom: top + px(y + h),
    };
    let p = native_bubbles::palette();
    let brush = HBRUSH(GetStockObject(DC_BRUSH).0);
    let frame = area(0., 0., 38., 18.);
    let shape = CreateRoundRectRgn(
        frame.left,
        frame.top,
        frame.right + 1,
        frame.bottom + 1,
        px(18.),
        px(18.),
    );
    let state = SaveDC(dc);
    ExtSelectClipRgn(dc, Some(shape), RGN_AND);
    if style == Placement::Panel as usize {
        SetDCBrushColor(dc, p.hover);
        FillRect(dc, &area(24., 1., 13., 16.), brush);
        SetDCBrushColor(dc, p.text);
        FillRect(dc, &area(24., 1., 1., 16.), brush);
    } else {
        for slot in 0..3 {
            let active = if style == Placement::Earlier as usize {
                0
            } else {
                2
            };
            SetDCBrushColor(dc, if slot == active { p.text } else { p.border });
            FillRect(dc, &area(3. + 11. * slot as f32, 3., 9., 4.), brush);
        }
    }
    SetDCBrushColor(dc, p.border);
    let _ = FrameRgn(dc, shape, brush, px(1.), px(1.));
    let _ = RestoreDC(dc, state);
    let _ = DeleteObject(shape.into());
    bounds.left += px(44.);
}
