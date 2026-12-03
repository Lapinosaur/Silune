//! Colors for the app's transient native windows. The UI thread owns all HWNDs.
use crate::*;
mod corners;
pub(crate) use corners::{paint_menu_art, rounded, Bitmap};
use windows::Win32::UI::{
    Accessibility::{HCF_HIGHCONTRASTON, HIGHCONTRASTW},
    Shell::{DefSubclassProc, RemoveWindowSubclass, SetWindowSubclass},
};

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) struct Palette {
    pub(crate) dark: bool,
    pub high_contrast: bool,
    pub background: COLORREF,
    pub edit: COLORREF,
    pub text: COLORREF,
    pub secondary: COLORREF,
    pub border: COLORREF,
    pub hover: COLORREF,
    pub hover_text: COLORREF,
    tint: Option<COLORREF>,
}

const LIGHT: Palette = Palette {
    dark: false,
    high_contrast: false,
    tint: None,
    background: COLORREF(0xfafafa),
    edit: COLORREF(0xffffff),
    text: COLORREF(0x181818),
    secondary: COLORREF(0x5a5a5a),
    border: COLORREF(0x808080),
    hover: COLORREF(0xe2e2e2),
    hover_text: COLORREF(0x181818),
};
const DARK: Palette = Palette {
    dark: true,
    high_contrast: false,
    tint: None,
    background: COLORREF(0x272727),
    edit: COLORREF(0x2d2d2d),
    text: COLORREF(0xf4f4f4),
    secondary: COLORREF(0xc4c4c4),
    border: COLORREF(0x888888),
    hover: COLORREF(0x494949),
    hover_text: COLORREF(0xffffff),
};

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Role {
    Tooltip,
    Menu,
    Panel,
    Frame,
    Hint,
    Control,
}

thread_local! {
    static CURRENT: Cell<Palette> = const { Cell::new(LIGHT) };
    static WINDOWS: RefCell<Vec<(HWND, Role)>> = const { RefCell::new(Vec::new()) };
}

pub(super) unsafe fn visible_menu_bounds() -> Vec<RECT> {
    WINDOWS.with(|windows| {
        windows
            .borrow()
            .iter()
            .filter_map(|&(hwnd, role)| {
                if role != Role::Menu || !IsWindowVisible(hwnd).as_bool() {
                    return None;
                }
                let mut bounds = RECT::default();
                GetWindowRect(hwnd, &mut bounds).ok().map(|()| bounds)
            })
            .collect()
    })
}

pub(crate) fn palette() -> Palette {
    CURRENT.with(Cell::get)
}

impl Palette {
    pub(crate) fn accent(self) -> (COLORREF, COLORREF) {
        if self.high_contrast {
            (self.hover, self.hover_text)
        } else if let Some(tint) = self.tint {
            if self.dark {
                (COLORREF(blend(tint.0, 0xffffff, 0.46)), COLORREF(0))
            } else {
                (COLORREF(blend(tint.0, 0, 0.56)), COLORREF(0xffffff))
            }
        } else if self.dark {
            (COLORREF(0xb6d7a0), COLORREF(0x253617))
        } else {
            (COLORREF(0x476328), COLORREF(0xffffff))
        }
    }

    // Match the destructive ink and hover surface of Silune's web controls.
    fn danger_ink(self) -> COLORREF {
        if self.dark {
            COLORREF(0xa6a6ff)
        } else {
            COLORREF(0x2c2b94)
        }
    }
    pub(crate) fn command_ink(self, destructive: bool, selected: bool) -> COLORREF {
        if destructive && !self.high_contrast {
            self.danger_ink()
        } else if selected {
            self.hover_text
        } else {
            self.text
        }
    }
    pub(crate) fn command_hover(self, destructive: bool) -> COLORREF {
        if !destructive || self.high_contrast {
            self.selection_surface()
        } else if self.dark {
            COLORREF(0x353453)
        } else {
            COLORREF(0xdfe3ff)
        }
    }

    fn menu_border(self) -> COLORREF {
        if self.high_contrast {
            self.border
        } else {
            self.hover
        }
    }

    pub(crate) fn selection_surface(self) -> COLORREF {
        if self.high_contrast {
            self.hover
        } else if self.tint.is_some() {
            COLORREF(blend(self.background.0, self.accent().0 .0, 0.25))
        } else if self.dark {
            COLORREF(0x37483a)
        } else {
            COLORREF(0xe6efe4)
        }
    }
}

pub(crate) fn blend(a: u32, b: u32, amount: f32) -> u32 {
    let amount = amount.clamp(0., 1.);
    let channel = |shift: u32| {
        let from = ((a >> shift) & 255) as f32;
        let to = ((b >> shift) & 255) as f32;
        ((from + (to - from) * amount).round() as u32) << shift
    };
    channel(16) | channel(8) | channel(0)
}

pub(crate) fn rgb(color: COLORREF) -> u32 {
    let value = color.0;
    (value & 255) << 16 | (value & 0xff00) | (value >> 16 & 255)
}

unsafe fn resolve(dark: bool) -> Palette {
    let mut contrast = HIGHCONTRASTW {
        cbSize: size_of::<HIGHCONTRASTW>() as u32,
        ..Default::default()
    };
    if SystemParametersInfoW(
        SPI_GETHIGHCONTRAST,
        contrast.cbSize,
        Some((&raw mut contrast).cast()),
        SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0),
    )
    .is_ok()
        && contrast.dwFlags.contains(HCF_HIGHCONTRASTON)
    {
        let system = |index| COLORREF(GetSysColor(index));
        return Palette {
            dark: false,
            high_contrast: true,
            tint: None,
            background: system(COLOR_WINDOW),
            edit: system(COLOR_WINDOW),
            text: system(COLOR_WINDOWTEXT),
            secondary: system(COLOR_WINDOWTEXT),
            border: system(COLOR_WINDOWTEXT),
            hover: system(COLOR_HIGHLIGHT),
            hover_text: system(COLOR_HIGHLIGHTTEXT),
        };
    }
    if dark {
        DARK
    } else {
        LIGHT
    }
}

fn tinted(mut palette: Palette, tint: Option<(u32, f32)>) -> Palette {
    if let Some((rgb_tint, strength)) = tint.filter(|(_, s)| *s > 0. && !palette.high_contrast) {
        let target = rgb(COLORREF(rgb_tint));
        let mix = |color: COLORREF, weight| COLORREF(blend(color.0, target, strength * weight));
        palette.background = mix(palette.background, 0.20);
        palette.edit = mix(palette.edit, 0.13);
        palette.hover = mix(palette.hover, 0.30);
        palette.border = mix(palette.border, 0.28);
        palette.tint = Some(mix(palette.accent().0, 1.0));
    }
    palette
}

impl App {
    pub(crate) unsafe fn refresh_chrome_palette(&self) -> bool {
        let index = self.preferences.background;
        let tint = (index > 0 && index < home::IMAGE).then(|| {
            let b = self.visual.background(index);
            (
                blend(b.start, b.end, 0.5),
                self.visual
                    .number(visual_settings::Item::Intensity)
                    .clamp(0, 100) as f32
                    / 100.,
            )
        });
        let next = tinted(resolve(self.preferences.dark), tint);
        install(next)
    }
}

fn install(next: Palette) -> bool {
    if CURRENT.with(|p| p.replace(next)) == next {
        return false;
    }
    for (hwnd, role) in WINDOWS.with(|handles| handles.borrow().clone()) {
        unsafe {
            apply(hwnd, role, next);
        }
    }
    true
}

unsafe fn apply(hwnd: HWND, role: Role, p: Palette) {
    if role == Role::Tooltip {
        SendMessageW(
            hwnd,
            TTM_SETTIPBKCOLOR,
            Some(WPARAM(p.background.0 as usize)),
            None,
        );
        SendMessageW(
            hwnd,
            TTM_SETTIPTEXTCOLOR,
            Some(WPARAM(p.text.0 as usize)),
            None,
        );
    }
    if GetWindowLongW(hwnd, GWL_STYLE) as u32 & WS_CHILD.0 == 0 {
        let dark = BOOL::from(p.dark);
        let _ = DwmSetWindowAttribute(
            hwnd,
            DWMWA_USE_IMMERSIVE_DARK_MODE,
            (&raw const dark).cast(),
            size_of::<BOOL>() as u32,
        );
        let border = if role == Role::Menu {
            p.menu_border()
        } else {
            p.border
        };
        let _ = DwmSetWindowAttribute(
            hwnd,
            DWMWA_BORDER_COLOR,
            (&raw const border).cast(),
            size_of::<COLORREF>() as u32,
        );
    }
    let _ = RedrawWindow(
        Some(hwnd),
        None,
        None,
        RDW_INVALIDATE | RDW_ERASE | RDW_FRAME | RDW_ALLCHILDREN,
    );
}

// An HRGN contains whole pixels. Let the desktop compositor blend independent popup
// corners on supported systems; child/layered HWNDs retain their explicit clip.
const COMPOSITED_CORNERS: usize = 1 << 8;

unsafe fn request_composited_corners(hwnd: HWND, role: Role) -> bool {
    let style = GetWindowLongW(hwnd, GWL_STYLE) as u32;
    if style & WS_CHILD.0 != 0
        || GetWindowLongW(hwnd, GWL_EXSTYLE) as u32 & WS_EX_LAYERED.0 != 0
        || !(matches!(role, Role::Menu | Role::Tooltip | Role::Hint)
            || role == Role::Panel && style & WS_CAPTION.0 == 0)
    {
        return false;
    }
    let preference = DWMWCP_ROUND;
    DwmSetWindowAttribute(
        hwnd,
        DWMWA_WINDOW_CORNER_PREFERENCE,
        (&raw const preference).cast(),
        size_of_val(&preference) as u32,
    )
    .is_ok()
}

pub(crate) unsafe fn attach(hwnd: HWND, role: Role) {
    let composed = request_composited_corners(hwnd, role);
    let data = role as usize | if composed { COMPOSITED_CORNERS } else { 0 };
    if SetWindowSubclass(hwnd, Some(subclass), 1, data).as_bool() {
        WINDOWS.with(|handles| handles.borrow_mut().push((hwnd, role)));
        if role == Role::Tooltip {
            // Comctl32 honors TTM_SETTIP*COLOR when visual styles are disabled on this HWND.
            let _ = SetWindowTheme(hwnd, w!(""), w!(""));
            let scale = GetDpiForWindow(hwnd).max(96) as f32 / 96.;
            let pad = (7. * scale).round() as i32;
            let margin = RECT {
                left: pad,
                right: pad,
                top: pad / 2,
                bottom: pad / 2,
            };
            SendMessageW(
                hwnd,
                TTM_SETMARGIN,
                None,
                Some(LPARAM((&raw const margin) as isize)),
            );
        }
        apply(hwnd, role, palette());
    }
}

pub(crate) unsafe fn control_color(dc: HDC) -> LRESULT {
    colors(dc, palette().background)
}

pub(crate) unsafe fn edit_color(dc: HDC) -> LRESULT {
    colors(dc, palette().edit)
}

unsafe fn colors(dc: HDC, background: COLORREF) -> LRESULT {
    let p = palette();
    SetBkColor(dc, background);
    SetTextColor(dc, p.text);
    SetDCBrushColor(dc, background);
    LRESULT(GetStockObject(DC_BRUSH).0 as isize)
}

unsafe fn paint_hint(hwnd: HWND, dc: HDC) {
    let p = palette();
    let mut bounds = RECT::default();
    let _ = GetClientRect(hwnd, &mut bounds);
    let brush = HBRUSH(control_color(dc).0 as _);
    FillRect(dc, &bounds, brush);
    SetDCBrushColor(dc, p.border);
    outline_bubble(hwnd, dc, &bounds, brush);
    crate::menu_appearance::paint_placement_hint(hwnd, dc, &mut bounds);
    let mut label = vec![0; GetWindowTextLengthW(hwnd) as usize + 1];
    let length = GetWindowTextW(hwnd, &mut label) as usize;
    let font = SendMessageW(hwnd, WM_GETFONT, None, None);
    let font = if font.0 == 0 {
        GetStockObject(DEFAULT_GUI_FONT)
    } else {
        HGDIOBJ(font.0 as _)
    };
    let old = SelectObject(dc, font);
    if String::from_utf16_lossy(&label[..length]) == "Press Esc again to leave full screen" {
        let scale = GetDpiForWindow(hwnd) as f32 / 96.;
        let key_width = keycaps::gdi_width(dc, "Esc", scale);
        let mut before: Vec<u16> = "Press ".encode_utf16().collect();
        let mut after: Vec<u16> = " again to leave full screen".encode_utf16().collect();
        let mut a = SIZE::default();
        let mut b = SIZE::default();
        let _ = GetTextExtentPoint32W(dc, &before, &mut a);
        let _ = GetTextExtentPoint32W(dc, &after, &mut b);
        let left = (bounds.right - a.cx - b.cx - key_width) / 2;
        let mut words = RECT { left, ..bounds };
        DrawTextW(
            dc,
            &mut before,
            &mut words,
            DT_SINGLELINE | DT_VCENTER | DT_NOPREFIX,
        );
        let key = RECT {
            left: left + a.cx,
            right: left + a.cx + key_width,
            ..bounds
        };
        keycaps::gdi(dc, "Esc", key, scale, false);
        words.left = key.right;
        DrawTextW(
            dc,
            &mut after,
            &mut words,
            DT_SINGLELINE | DT_VCENTER | DT_NOPREFIX,
        );
    } else {
        DrawTextW(
            dc,
            &mut label[..length],
            &mut bounds,
            DT_CENTER | DT_VCENTER | DT_SINGLELINE | DT_NOPREFIX,
        );
    }
    SelectObject(dc, old);
}

unsafe fn outline_bubble(hwnd: HWND, dc: HDC, bounds: &RECT, brush: HBRUSH) {
    let region = CreateRectRgn(0, 0, 0, 0);
    if !region.is_invalid() {
        if GetWindowRgn(hwnd, region).0 > 0 {
            let weight = (GetDpiForWindow(hwnd) as f32 / 96.).round().max(1.) as i32;
            let _ = FrameRgn(dc, region, brush, weight, weight);
        } else {
            FrameRect(dc, bounds, brush);
        }
        let _ = DeleteObject(region.into());
    }
}

unsafe extern "system" fn subclass(
    hwnd: HWND,
    msg: u32,
    w: WPARAM,
    l: LPARAM,
    id: usize,
    data: usize,
) -> LRESULT {
    let composed = data & COMPOSITED_CORNERS != 0;
    let data = data & !COMPOSITED_CORNERS;
    let sheet = data == Role::Panel as usize
        && GetWindowLongW(hwnd, GWL_STYLE) as u32 & (WS_CHILD | WS_CAPTION).0 == 0;
    if !composed
        && msg == WM_WINDOWPOSCHANGED
        && (sheet
            || data == Role::Tooltip as usize
            || data == Role::Hint as usize
            || data == Role::Menu as usize)
    {
        let pos = &*(l.0 as *const WINDOWPOS);
        if !pos.flags.contains(SWP_NOSIZE) && pos.cx > 0 && pos.cy > 0 {
            let diameter = if data == Role::Menu as usize {
                2. * components::CARD_RADIUS
            } else {
                16.
            };
            let curve = (diameter * GetDpiForWindow(hwnd) as f32 / 96.).round() as i32;
            let region = CreateRoundRectRgn(0, 0, pos.cx + 1, pos.cy + 1, curve, curve);
            if !region.is_invalid() && SetWindowRgn(hwnd, Some(region), true) == 0 {
                let _ = DeleteObject(region.into());
            }
        }
    }
    if data == Role::Menu as usize && matches!(msg, WM_NCPAINT | WM_PRINT) {
        let result = DefSubclassProc(hwnd, msg, w, l);
        if msg == WM_NCPAINT || l.0 as i32 & PRF_NONCLIENT != 0 {
            let dc = if msg == WM_PRINT {
                HDC(w.0 as _)
            } else {
                GetWindowDC(Some(hwnd))
            };
            if !dc.is_invalid() {
                let saved = SaveDC(dc);
                let mut outer = RECT::default();
                let mut client = RECT::default();
                let mut origin = POINT::default();
                if GetWindowRect(hwnd, &mut outer).is_ok()
                    && GetClientRect(hwnd, &mut client).is_ok()
                    && ClientToScreen(hwnd, &mut origin).as_bool()
                {
                    let x = origin.x - outer.left;
                    let y = origin.y - outer.top;
                    ExcludeClipRect(dc, x, y, x + client.right, y + client.bottom);
                    let width = outer.right - outer.left;
                    let height = outer.bottom - outer.top;
                    let rect = RECT {
                        left: 0,
                        top: 0,
                        right: width,
                        bottom: height,
                    };
                    let p = palette();
                    let brush = HBRUSH(GetStockObject(DC_BRUSH).0);
                    SetDCBrushColor(dc, p.background);
                    FillRect(dc, &rect, brush);
                    SetDCBrushColor(dc, p.menu_border());
                    outline_bubble(hwnd, dc, &rect, brush);
                }
                let _ = RestoreDC(dc, saved);
                if msg == WM_NCPAINT {
                    ReleaseDC(Some(hwnd), dc);
                }
            }
        }
        if msg == WM_PRINT {
            crate::menu_appearance::paint_disclosures(hwnd, HDC(w.0 as _), true);
        }
        return result;
    }
    if data == Role::Menu as usize
        && matches!(
            msg,
            WM_PAINT | WM_PRINTCLIENT | WM_MOUSEMOVE | WM_KEYDOWN | 0x01e5
        )
    {
        let result = DefSubclassProc(hwnd, msg, w, l);
        let dc = if msg == WM_PRINTCLIENT {
            HDC(w.0 as _)
        } else {
            GetDC(Some(hwnd))
        };
        if !dc.is_invalid() {
            crate::menu_appearance::paint_disclosures(hwnd, dc, false);
            if msg != WM_PRINTCLIENT {
                ReleaseDC(Some(hwnd), dc);
            }
        }
        return result;
    }
    if msg == WM_NCDESTROY {
        WINDOWS.with(|handles| handles.borrow_mut().retain(|entry| entry.0 != hwnd));
        let _ = RemoveWindowSubclass(hwnd, Some(subclass), id);
    } else if data == Role::Tooltip as usize && matches!(msg, WM_PAINT | WM_PRINTCLIENT) {
        let result = DefSubclassProc(hwnd, msg, w, l);
        let dc = if msg == WM_PAINT {
            GetDC(Some(hwnd))
        } else {
            HDC(w.0 as _)
        };
        if !dc.is_invalid() {
            let mut r = RECT::default();
            let _ = GetClientRect(hwnd, &mut r);
            let mut caption = vec![0; GetWindowTextLengthW(hwnd) as usize + 1];
            let length = GetWindowTextW(hwnd, &mut caption) as usize;
            let text = String::from_utf16_lossy(&caption[..length]);
            if let Some(title) = text.strip_suffix(" (F6)") {
                let scale = GetDpiForWindow(hwnd) as f32 / 96.;
                let saved = SaveDC(dc);
                let brush = HBRUSH(control_color(dc).0 as _);
                FillRect(dc, &r, brush);
                let font = SendMessageW(hwnd, WM_GETFONT, None, None);
                if font.0 != 0 {
                    SelectObject(dc, HGDIOBJ(font.0 as _));
                }
                SetBkMode(dc, TRANSPARENT);
                let mut inner = r;
                let _ = InflateRect(&mut inner, -(5. * scale) as i32, 0);
                inner.right -= keycaps::gdi(dc, "F6", inner, scale, false) + (4. * scale) as i32;
                DrawTextW(
                    dc,
                    &mut title.encode_utf16().collect::<Vec<_>>(),
                    &mut inner,
                    DT_VCENTER | DT_SINGLELINE | DT_NOPREFIX | DT_END_ELLIPSIS,
                );
                let _ = RestoreDC(dc, saved);
            }
            SetDCBrushColor(dc, palette().border);
            outline_bubble(hwnd, dc, &r, HBRUSH(GetStockObject(DC_BRUSH).0));
            if msg == WM_PAINT {
                ReleaseDC(Some(hwnd), dc);
            }
        }
        return result;
    } else if data == Role::Hint as usize && matches!(msg, WM_PAINT | WM_PRINTCLIENT) {
        if msg == WM_PAINT {
            let mut ps = PAINTSTRUCT::default();
            let dc = BeginPaint(hwnd, &mut ps);
            paint_hint(hwnd, dc);
            let _ = EndPaint(hwnd, &ps);
        } else {
            paint_hint(hwnd, HDC(w.0 as _));
        }
        return LRESULT(0);
    } else if data == Role::Panel as usize {
        let dc = HDC(w.0 as _);
        match msg {
            WM_CTLCOLORSTATIC | WM_CTLCOLOREDIT | WM_CTLCOLORLISTBOX | WM_CTLCOLORDLG => {
                return control_color(dc)
            }
            WM_ERASEBKGND => {
                let brush = HBRUSH(control_color(dc).0 as _);
                let mut bounds = RECT::default();
                let _ = GetClientRect(hwnd, &mut bounds);
                FillRect(dc, &bounds, brush);
                if sheet {
                    SetDCBrushColor(
                        dc,
                        if palette().high_contrast {
                            palette().border
                        } else {
                            palette().hover
                        },
                    );
                    outline_bubble(hwnd, dc, &bounds, brush);
                }
                return LRESULT(1);
            }
            _ => {}
        }
    }
    DefSubclassProc(hwnd, msg, w, l)
}

#[cfg(test)]
mod theme_tests {
    use super::*;

    #[test]
    fn intensity_and_system_contrast_control_tinting() {
        let sea = Some((0x5e8fa8, 1.));
        for base in [LIGHT, DARK] {
            assert!(tinted(base, None) == base);
            assert!(tinted(base, Some((0x5e8fa8, 0.))) == base);
            let custom = tinted(base, sea);
            assert_ne!(custom.accent(), base.accent());
            assert_ne!(custom.background, base.background);
            assert_ne!(custom.selection_surface(), base.selection_surface());
            let contrast = Palette {
                high_contrast: true,
                ..base
            };
            assert!(tinted(contrast, sea) == contrast);
        }
    }
}
