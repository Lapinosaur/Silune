//! Keyboard shortcut badges shared by native menus, suggestion rows and the Settings rail.
use crate::*;
use windows::Win32::Graphics::Direct2D::Common::D2D_RECT_F;

/// A field shows its focus shortcut while idle, or the key that commits its current input.
#[repr(usize)]
#[derive(Clone, Copy)]
pub(crate) enum FieldHint {
    Search,
    Submit,
}

impl FieldHint {
    pub(crate) unsafe fn attach(self, edit: HWND) -> Result<()> {
        windows::Win32::UI::Shell::SetWindowSubclass(edit, Some(field_proc), 1, self as usize).ok()
    }

    fn chord(self, focused: bool, actionable: bool) -> Option<&'static str> {
        match self {
            Self::Search if !focused => Some("Ctrl+K"),
            Self::Submit if focused && actionable => Some("Enter"),
            _ => None,
        }
    }
}

unsafe extern "system" fn field_proc(
    hwnd: HWND,
    msg: u32,
    w: WPARAM,
    l: LPARAM,
    _: usize,
    role: usize,
) -> LRESULT {
    let result = windows::Win32::UI::Shell::DefSubclassProc(hwnd, msg, w, l);
    if !matches!(
        msg,
        WM_PAINT
            | WM_SETFOCUS
            | WM_KILLFOCUS
            | WM_SETTEXT
            | WM_SETFONT
            | WM_SIZE
            | WM_CHAR
            | WM_KEYDOWN
            | WM_PASTE
            | WM_CUT
            | WM_CLEAR
            | WM_UNDO
            | WM_IME_ENDCOMPOSITION
            | EM_REPLACESEL
    ) {
        return result;
    }
    let role = if role == FieldHint::Search as usize {
        FieldHint::Search
    } else {
        FieldHint::Submit
    };
    let focused = msg != WM_KILLFOCUS && GetFocus() == hwnd;
    let current = (SendMessageW(hwnd, EM_GETMARGINS, None, None).0 >> 16) & 0xffff;
    let actionable = focused
        && matches!(role, FieldHint::Submit)
        && if msg == WM_PAINT {
            current != 0
        } else {
            let mut prefix = [0u16; 16];
            let read = GetWindowTextW(hwnd, &mut prefix).max(0) as usize;
            char::decode_utf16(prefix[..read].iter().copied())
                .any(|c| c.map_or(true, |c| !c.is_whitespace()))
                || read == prefix.len() - 1 && !omnibox::field_text(hwnd).trim().is_empty()
        };
    let mut bounds = RECT::default();
    let _ = GetClientRect(hwnd, &mut bounds);
    let scale = GetDpiForWindow(hwnd) as f32 / 96.;
    // On a very narrow edit the available space belongs to the user's text.
    let chord = role
        .chord(focused, actionable)
        .filter(|_| bounds.right >= (100. * scale) as i32);
    if (chord.is_none() && current == 0)
        || (chord.is_some()
            && current != 0
            && !matches!(msg, WM_PAINT | WM_SETFONT | WM_SIZE | WM_SETFOCUS))
    {
        return result;
    }
    let dc = GetDC(Some(hwnd));
    if dc.is_invalid() {
        return result;
    }
    let saved = SaveDC(dc);
    let font = SendMessageW(hwnd, WM_GETFONT, None, None);
    if font.0 != 0 {
        SelectObject(dc, HGDIOBJ(font.0 as _));
    }
    let gap = (6. * scale).round() as i32;
    let reserve = chord.map_or(0, |keys| gdi_width(dc, keys, scale) + gap + 1);
    if current != reserve as isize {
        SendMessageW(
            hwnd,
            EM_SETMARGINS,
            Some(WPARAM(2)),
            Some(LPARAM((reserve as isize) << 16)),
        );
        let _ = InvalidateRect(Some(hwnd), None, false);
    }
    if msg == WM_PAINT {
        if let Some(keys) = chord {
            bounds.right -= 1;
            gdi(dc, keys, bounds, scale, false);
        }
    }
    let _ = RestoreDC(dc, saved);
    ReleaseDC(Some(hwnd), dc);
    result
}

fn pressed(key: &str) -> bool {
    let vk = match key {
        "Ctrl" => VK_CONTROL.0,
        "Shift" => VK_SHIFT.0,
        "Alt" => VK_MENU.0,
        "Esc" => VK_ESCAPE.0,
        "Win" => {
            return unsafe {
                GetKeyState(VK_LWIN.0 as i32) < 0 || GetKeyState(VK_RWIN.0 as i32) < 0
            }
        }
        "Tab" => VK_TAB.0,
        "Enter" => VK_RETURN.0,
        "Space" => VK_SPACE.0,
        "1–9" => return unsafe { (0x31..=0x39).any(|n| GetKeyState(n) < 0) },
        _ if key.len() == 1 && key.as_bytes()[0].is_ascii_alphanumeric() => {
            key.as_bytes()[0].to_ascii_uppercase() as u16
        }
        _ if key.starts_with('F') => match key[1..].parse::<u16>() {
            Ok(n @ 1..=24) => VK_F1.0 + n - 1,
            _ => return false,
        },
        _ => return false,
    };
    unsafe { GetKeyState(vk as i32) < 0 }
}

unsafe fn key_width(g: &Graphics, key: &str) -> f32 {
    (g.label_width(key, 10.) + 8.).max(15.)
}

pub(crate) unsafe fn chord_width(g: &Graphics, keys: &str) -> f32 {
    keys.split('+').map(|key| key_width(g, key)).sum::<f32>()
        + keys.matches('+').count() as f32 * 7.
}

pub(crate) unsafe fn d2d(
    g: &Graphics,
    keys: &str,
    bounds: D2D_RECT_F,
    trailing: bool,
    down: bool,
) -> f32 {
    let p = native_bubbles::palette();
    let fonts = KEY_FONT_DIP;
    let width = chord_width(g, keys);
    let mut x = if trailing {
        bounds.right - width
    } else {
        bounds.left
    };
    let y = (bounds.top + bounds.bottom) / 2.;
    for (index, key) in keys.split('+').enumerate() {
        if index != 0 {
            g.centered(
                "+",
                rect(x, y - 7., x + 7., y + 7.),
                9.,
                native_bubbles::rgb(p.secondary),
            );
            x += 7.;
        }
        let w = key_width(g, key);
        let active = down || pressed(key);
        let area = rect(
            x,
            y - KEY_HEIGHT_DIP / 2. + if active { 1. } else { 0. },
            x + w,
            y + KEY_HEIGHT_DIP / 2.,
        );
        g.panel(
            area,
            3.,
            native_bubbles::rgb(if active { p.text } else { p.background }),
            1.,
        );
        g.border(area, 3., native_bubbles::rgb(p.border), 1.);
        g.centered(
            key,
            area,
            fonts,
            native_bubbles::rgb(if active { p.background } else { p.text }),
        );
        x += w;
    }
    width
}

pub(crate) unsafe fn label(g: &Graphics, text: &str, bounds: D2D_RECT_F, size: f32, color: u32) {
    let principal = [
        "Ctrl+Shift+B",
        "Ctrl+Shift+T",
        "Ctrl+Tab",
        "Ctrl+1–9",
        "Ctrl+Z",
        "Ctrl+T",
        "Ctrl+L",
        "Ctrl+G",
        "Esc",
    ];
    let Some((start, chord)) = principal
        .iter()
        .filter_map(|k| text.find(k).map(|i| (i, *k)))
        .min_by_key(|x| x.0)
    else {
        g.text(text, bounds, size, color);
        return;
    };
    let before = &text[..start];
    let left = bounds.left
        + g.label_width(before.trim_end(), size)
        + if before.is_empty() { 0. } else { 5. };
    g.text(
        before,
        rect(bounds.left, bounds.top, left, bounds.bottom),
        size,
        color,
    );
    let w = d2d(
        g,
        chord,
        rect(left, bounds.top, bounds.right, bounds.bottom),
        false,
        false,
    );
    let after = &text[start + chord.len()..];
    let next = left + w + if after.starts_with(' ') { 5. } else { 0. };
    if next < bounds.right {
        g.text(
            after.trim_start(),
            rect(next, bounds.top, bounds.right, bounds.bottom),
            size,
            color,
        );
    }
}

const KEY_FONT_DIP: f32 = 10.;
const KEY_HEIGHT_DIP: f32 = 16.;

#[derive(Default)]
struct BadgeFont(Option<(u32, HFONT)>);
impl Drop for BadgeFont {
    fn drop(&mut self) {
        if let Some((_, font)) = self.0.take() {
            unsafe {
                let _ = DeleteObject(font.into());
            }
        }
    }
}
thread_local! { static BADGE_FONT: std::cell::RefCell<BadgeFont> = Default::default(); }

unsafe fn with_badge_font<T>(dc: HDC, scale: f32, draw: impl FnOnce() -> T) -> T {
    BADGE_FONT.with(|cache| {
        let mut cache = cache.borrow_mut();
        let key = scale.to_bits();
        if cache.0.is_none_or(|(dpi, _)| dpi != key) {
            if let Ok(font) = dpi::control_font(KEY_FONT_DIP, scale) {
                *cache = BadgeFont(Some((key, font)));
            }
        }
        let old = cache.0.map(|(_, font)| SelectObject(dc, font.into()));
        let result = draw();
        if let Some(old) = old {
            SelectObject(dc, old);
        }
        result
    })
}

pub(crate) unsafe fn gdi_width(dc: HDC, chord: &str, scale: f32) -> i32 {
    with_badge_font(dc, scale, || badge_width(dc, chord, scale))
}

unsafe fn badge_width(dc: HDC, chord: &str, scale: f32) -> i32 {
    let px = |dip: f32| (dip * scale).round() as i32;
    chord
        .split('+')
        .map(|key| {
            let mut size = SIZE::default();
            let wide: Vec<_> = key.encode_utf16().collect();
            let _ = GetTextExtentPoint32W(dc, &wide, &mut size);
            (size.cx + px(8.)).max(px(15.))
        })
        .sum::<i32>()
        + chord.matches('+').count() as i32 * px(9.)
}

pub(crate) unsafe fn gdi(dc: HDC, chord: &str, bounds: RECT, scale: f32, down: bool) -> i32 {
    with_badge_font(dc, scale, || paint_badges(dc, chord, bounds, scale, down))
}
unsafe fn paint_badges(dc: HDC, chord: &str, bounds: RECT, scale: f32, down: bool) -> i32 {
    let width = badge_width(dc, chord, scale);
    let mut x = bounds.right - width;
    let px = |dip: f32| (dip * scale).round() as i32;
    let p = native_bubbles::palette();
    let saved = SaveDC(dc);
    SelectObject(dc, GetStockObject(DC_BRUSH));
    SelectObject(dc, GetStockObject(DC_PEN));
    SetBkMode(dc, TRANSPARENT);
    let y = (bounds.top + bounds.bottom) / 2;
    let flags = DT_CENTER | DT_VCENTER | DT_SINGLELINE | DT_NOPREFIX;
    for (index, key) in chord.split('+').enumerate() {
        if index != 0 {
            let mut r = RECT {
                left: x,
                right: x + px(9.),
                top: bounds.top,
                bottom: bounds.bottom,
            };
            SetTextColor(dc, p.secondary);
            DrawTextW(dc, &mut [43], &mut r, flags);
            x = r.right;
        }
        let w = badge_width(dc, key, scale);
        let active = down || pressed(key);
        let mut r = RECT {
            left: x,
            right: x + w,
            top: y - px(KEY_HEIGHT_DIP / 2.) + i32::from(active),
            bottom: y + px(KEY_HEIGHT_DIP / 2.),
        };
        native_bubbles::rounded(
            dc,
            r,
            px(3.),
            Some(if active { p.text } else { p.background }),
            Some(p.border),
        );
        SetTextColor(dc, if active { p.background } else { p.text });
        DrawTextW(
            dc,
            &mut key.encode_utf16().collect::<Vec<_>>(),
            &mut r,
            flags,
        );
        x += w;
    }
    let _ = RestoreDC(dc, saved);
    width
}

pub(crate) fn search_field(id: &str, label: &str) -> String {
    format!(
        r#"<label class="shortcut-field"><input id="{id}" type="search" placeholder="{label}" aria-label="{label}" aria-keyshortcuts="Control+K"><span class="silune-keys field-shortcut" aria-hidden="true"><kbd>Ctrl</kbd><span class="plus">+</span><kbd>K</kbd></span></label>"#
    )
}

pub(crate) fn widget() -> String {
    crate::tooltip::install(
        include_str!("../target/web/keycaps.js")
            .trim()
            .trim_end_matches(';'),
    )
}

pub(crate) fn install_html(page: &mut String) {
    page.push_str("<style>");
    page.push_str(crate::tooltip::CSS);
    page.push_str("</style><script>");
    page.push_str(&widget());
    page.push_str("(document);");
    page.push_str("</script>");
}
