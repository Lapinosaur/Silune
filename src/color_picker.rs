//! Draft-only colour editing for solid and gradient settings.
mod channel;
pub(crate) mod direction;
mod layout;
mod model;
use crate::native_dialog::{bounds, child, Sheet};
use crate::*;
use model::Model;
use windows::Win32::UI::Shell::{DefSubclassProc, SetWindowSubclass};

const PREVIEW: i32 = 510;
const FIELD: i32 = 511;
const VALUE: i32 = 512;
const HEX: i32 = 513;
const HEX_FRAME: i32 = 514;
const HEX_ERROR: i32 = 515;
const CANCEL_BUTTON: i32 = 516;
const RED: i32 = 517;
const GREEN: i32 = 518;
const BLUE: i32 = 519;
const SWATCH: i32 = 520;
const RECENT: i32 = 550;
const RGB_FRAME: i32 = 560;
const BEFORE: i32 = 565;
const FORMAT: i32 = 580;
const HUE: i32 = 586;
const SATURATION: i32 = 587;
const PALETTE: i32 = 590;
const SCROLL: i32 = 591;
const FIRST_HSL: i32 = 601;
const FIRST_HSV: i32 = 611;
const FORMATS: [&str; 4] = ["HEX", "RGB", "HSL", "HSV"];

const COLORS: [(&str, u32); 24] = [
    ("Ink", 0x222428),
    ("Graphite", 0x48494f),
    ("Slate", 0x70737d),
    ("Stone", 0xa1a3a8),
    ("Fog", 0xd0d2d4),
    ("White", 0xffffff),
    ("Linen", 0xe8dfd0),
    ("Peach", 0xe9b8a0),
    ("Rose", 0xd991a0),
    ("Lavender", 0x8e86b8),
    ("Sky", 0x83acc9),
    ("Sage", 0xa0c0a3),
    ("Gold", 0xeab44d),
    ("Coral", 0xf07e63),
    ("Berry", 0xc95c91),
    ("Violet", 0x9263cc),
    ("Azure", 0x4c98cf),
    ("Jade", 0x409c85),
    ("Ochre", 0x98652e),
    ("Rust", 0x9c4841),
    ("Wine", 0x863d5c),
    ("Plum", 0x634575),
    ("Navy", 0x364d72),
    ("Pine", 0x345b4d),
];
const EDITS: [i32; 10] = [HEX, RED, GREEN, BLUE, 601, 602, 603, 611, 612, 613];
fn field_channel(id: i32) -> Option<(Model, usize)> {
    Model::ALL.into_iter().find_map(|model| {
        let i = id - model.first();
        (0..3).contains(&i).then_some((model, i as usize))
    })
}
fn frame_for(id: i32) -> i32 {
    match field_channel(id) {
        None => HEX_FRAME,
        Some((Model::Rgb, i)) => RGB_FRAME + i as i32,
        Some((_, _)) => id + 30,
    }
}
#[derive(Clone, Copy)]
pub(crate) enum Preview {
    Solid,
    Start(home::Background),
    End(home::Background),
}

#[derive(Clone, Copy)]
struct Hsv {
    h: f32,
    s: f32,
    v: f32,
}

impl Hsv {
    fn from_rgb(rgb: u32, old_hue: f32) -> Self {
        let [r, g, b] = [16, 8, 0].map(|shift| ((rgb >> shift) & 255u32) as f32 / 255.);
        let v = r.max(g).max(b);
        let c = v - r.min(g).min(b);
        let h = if c == 0. {
            old_hue
        } else if v == r {
            60. * ((g - b) / c).rem_euclid(6.)
        } else if v == g {
            60. * ((b - r) / c + 2.)
        } else {
            60. * ((r - g) / c + 4.)
        };
        Self {
            h,
            s: if v > 0. { c / v } else { 0. },
            v,
        }
    }
    fn from_hsl(h: f32, s: f32, l: f32) -> Self {
        let v = l + s * l.min(1. - l);
        Self {
            h,
            s: if v == 0. { 0. } else { 2. * (1. - l / v) },
            v,
        }
    }
    fn hsl(self) -> [f32; 3] {
        let l = self.v * (1. - self.s * 0.5);
        let scale = l.min(1. - l);
        [
            self.h,
            if scale > 0. { (self.v - l) / scale } else { 0. },
            l,
        ]
    }
    fn rgb(self) -> u32 {
        let sector = self.h.rem_euclid(360.) / 60.;
        let c = self.v * self.s;
        let x = c * (1. - (sector % 2. - 1.).abs());
        let channels = match sector as i32 {
            0 => [c, x, 0.],
            1 => [x, c, 0.],
            2 => [0., c, x],
            3 => [0., x, c],
            4 => [x, 0., c],
            _ => [c, 0., x],
        };
        channels.into_iter().fold(0, |rgb, v| {
            (rgb << 8) | ((v + self.v - c) * 255.).round().clamp(0., 255.) as u32
        })
    }
}

fn parse_hex(text: &str) -> Option<u32> {
    let s = text.trim().strip_prefix('#').unwrap_or(text.trim());
    if !s.bytes().all(|c| c.is_ascii_hexdigit()) {
        return None;
    }
    let v = u32::from_str_radix(s, 16).ok()?;
    match s.len() {
        6 => Some(v),
        3 => Some((((v >> 8) * 17) << 16) | ((((v >> 4) & 15) * 17) << 8) | ((v & 15) * 17)),
        _ => None,
    }
}

struct Draft<'a> {
    title: &'a str,
    initial: u32,
    recent: &'a [u32],
    preview: Preview,
    color: Cell<Hsv>,
    editing: Cell<bool>,
    valid: Cell<bool>,
    hot: Cell<i32>,
    field_pixels: RefCell<((f32, i32, i32), Vec<u32>)>,
    heading_font: Cell<HFONT>,
    body_font: Cell<HFONT>,
    dpi: Cell<u32>,
    formats: Cell<u8>,
    columns: Cell<i32>,
    palette_open: Cell<bool>,
    scroll: Cell<i32>,
    visible_rows: Cell<i32>,
}

pub(crate) unsafe fn choose(
    owner: HWND,
    title: &str,
    initial: u32,
    preview: Preview,
    recent: &[u32],
) -> Result<Option<u32>> {
    let draft = Draft {
        title,
        initial,
        recent,
        preview,
        color: Cell::new(Hsv::from_rgb(initial, 0.)),
        editing: Cell::new(false),
        valid: Cell::new(true),
        hot: Cell::new(0),
        field_pixels: RefCell::new(((-1., 0, 0), Vec::new())),
        heading_font: Cell::default(),
        body_font: Cell::default(),
        dpi: Cell::new(GetDpiForWindow(owner).max(96)),
        formats: Cell::new(3),
        columns: Cell::new(8),
        palette_open: Cell::new(false),
        scroll: Cell::new(0),
        visible_rows: Cell::new(4),
    };
    let code = native_dialog::show(
        owner,
        false,
        1,
        1,
        Some(dialog),
        LPARAM((&raw const draft) as isize),
    )?;
    if code < 0 {
        return Err(Error::from(E_FAIL));
    }
    Ok((code == IDOK.0 as isize).then(|| draft.color.get().rgb()))
}

unsafe fn invalidate(dlg: HWND, id: i32) {
    if let Ok(h) = GetDlgItem(Some(dlg), id) {
        let _ = InvalidateRect(Some(h), None, false);
    }
}

impl Draft<'_> {
    fn swatch(&self, id: i32) -> Option<u32> {
        if id >= RECENT {
            self.recent.get((id - RECENT) as usize).copied()
        } else {
            COLORS.get(id.checked_sub(SWATCH)? as usize).map(|c| c.1)
        }
    }
    unsafe fn update(&self, dlg: HWND, color: Hsv, source: i32) {
        let previous = self.color.replace(color);
        let rgb = color.rgb();
        self.editing.set(true);
        let source_model = field_channel(source).map(|v| v.0);
        for id in EDITS {
            if id == source {
                continue;
            }
            let text = if let Some((model, i)) = field_channel(id) {
                if model != Model::Rgb && Some(model) == source_model {
                    continue;
                }
                model.display(model.channels(color)[i])
            } else {
                format!("#{rgb:06X}")
            };
            let _ = SetDlgItemTextW(dlg, id, PCWSTR(wide(&text).as_ptr()));
        }
        self.editing.set(false);
        channel::sync(dlg, color);
        self.validate(dlg, None);
        for id in [PREVIEW, FIELD, SATURATION, HUE, VALUE] {
            invalidate(dlg, id);
        }
        for id in
            (SWATCH..SWATCH + COLORS.len() as i32).chain(RECENT..RECENT + self.recent.len() as i32)
        {
            if self
                .swatch(id)
                .is_some_and(|value| value == previous.rgb() || value == rgb)
            {
                invalidate(dlg, id);
            }
        }
    }
    unsafe fn validate(&self, dlg: HWND, invalid: Option<i32>) {
        let valid = invalid.is_none();
        self.valid.set(valid);
        if let Ok(apply) = GetDlgItem(Some(dlg), IDOK.0) {
            let _ = EnableWindow(apply, valid);
        }
        if let Ok(error) = GetDlgItem(Some(dlg), HEX_ERROR) {
            if let Some(id) = invalid {
                let hint = if id == HEX {
                    "3 or 6 hex digits"
                } else if field_channel(id).is_some_and(|(model, i)| model != Model::Rgb && i == 0)
                {
                    "Use 0 to 360"
                } else if field_channel(id).is_some_and(|(model, _)| model != Model::Rgb) {
                    "Use 0 to 100"
                } else {
                    "Use 0 to 255"
                };
                let _ = SetWindowTextW(error, PCWSTR(wide(hint).as_ptr()));
            }
            let _ = ShowWindow(error, if valid { SW_HIDE } else { SW_SHOWNA });
        }
        for id in EDITS {
            invalidate(dlg, frame_for(id));
        }
    }
    unsafe fn read_fields(&self, dlg: HWND, source: i32) {
        let read = |id| {
            let mut text = [0u16; 33];
            let n = GetDlgItemTextW(dlg, id, &mut text) as usize;
            String::from_utf16_lossy(&text[..n])
        };
        let color = self.color.get();
        if source == HEX {
            let Some(value) = parse_hex(&read(HEX)) else {
                self.validate(dlg, Some(HEX));
                return;
            };
            self.update(dlg, Hsv::from_rgb(value, color.h), source);
            return;
        }
        let Some((model, _)) = field_channel(source) else {
            return;
        };
        let mut values = model.channels(color);
        for (i, channel) in values.iter_mut().enumerate() {
            let id = model.first() + i as i32;
            let value = read(id);
            let Some(parsed) = model.parse(&value, i) else {
                self.validate(dlg, Some(id));
                return;
            };
            if source == id || Some(parsed) != model.parse(&model.display(*channel), i) {
                *channel = parsed;
            }
        }
        self.update(dlg, model.color(values, color.h), source);
    }
}

unsafe fn custom(dlg: HWND, id: i32, label: &str, area: RECT, button: bool) -> Result<HWND> {
    let slider = channel::slider(id);
    let class = if slider.is_some() {
        w!("msctls_trackbar32")
    } else if button {
        w!("BUTTON")
    } else {
        w!("STATIC")
    };
    let flags = if slider.is_some() {
        WS_TABSTOP.0 | TBS_NOTICKS
    } else if button {
        WS_TABSTOP.0 | BS_BITMAP as u32
    } else if matches!(id, FIELD | VALUE | SATURATION | HUE) {
        WS_TABSTOP.0 | 0x100 /* SS_NOTIFY */
    } else if EDITS.iter().any(|i| frame_for(*i) == id) {
        0x100
    } else {
        0
    };
    let ctrl = child(dlg, class, label, id, flags, area)?;
    SetWindowSubclass(ctrl, Some(surface_proc), 1, 0).ok()?;
    if let Some((model, i)) = slider {
        channel::attach(ctrl, model, i)?;
    }
    Ok(ctrl)
}

unsafe fn swatch_button(dlg: HWND, start: i32, index: usize, label: &str) -> Result<()> {
    let hwnd = custom(dlg, start + index as i32, label, RECT::default(), true)?;
    if index != 0 {
        SetWindowLongW(
            hwnd,
            GWL_STYLE,
            GetWindowLongW(hwnd, GWL_STYLE) & !(WS_TABSTOP.0 as i32),
        );
    }
    Ok(())
}

unsafe fn populate(dlg: HWND, draft: &Draft<'_>) -> Result<()> {
    InitCommonControlsEx(&INITCOMMONCONTROLSEX {
        dwSize: size_of::<INITCOMMONCONTROLSEX>() as _,
        dwICC: ICC_BAR_CLASSES,
    })
    .ok()?;
    SetWindowLongW(
        dlg,
        GWL_STYLE,
        GetWindowLongW(dlg, GWL_STYLE) | WS_CLIPCHILDREN.0 as i32,
    );
    native_bubbles::attach(dlg, native_bubbles::Role::Panel);
    SetWindowSubclass(dlg, Some(edit_colors), 3, 0).ok()?;
    SetWindowTextW(dlg, PCWSTR(wide(draft.title).as_ptr()))?;
    let empty = RECT::default();
    let label = |text: &str, id, align: u32| {
        child(dlg, w!("STATIC"), text, id, 0x80 | 0x200 | align, empty)
    };
    label(draft.title, 501, 0)?;
    label("Preset colours", 502, 0)?;
    native_dialog::icon_button(
        dlg,
        "Palette",
        PALETTE,
        WS_TABSTOP.0 | (BS_PUSHLIKE | BS_AUTOCHECKBOX) as u32,
        empty,
    )?;
    child(
        dlg,
        w!("SCROLLBAR"),
        "Colour value rows",
        SCROLL,
        WS_TABSTOP.0 | SBS_VERT as u32,
        empty,
    )?;
    label("Current", 504, 0)?;
    label("New", 505, 0)?;
    child(dlg, w!("BUTTON"), "Close", IDCANCEL.0, WS_TABSTOP.0, empty)?;
    for (i, (name, _)) in COLORS.iter().enumerate() {
        swatch_button(dlg, SWATCH, i, name)?;
    }
    if !draft.recent.is_empty() {
        label("Recently used", 503, 0)?;
        for (i, rgb) in draft.recent.iter().enumerate() {
            swatch_button(dlg, RECENT, i, &format!("Recent #{rgb:06X}"))?;
        }
    }
    for (id, name) in [
        (BEFORE, "Current background"),
        (PREVIEW, "New background"),
        (FIELD, "Saturation and brightness"),
        (HUE, "Hue"),
        (SATURATION, "Saturation"),
        (VALUE, "Brightness"),
    ] {
        custom(dlg, id, name, empty, false)?;
    }
    for (i, name) in FORMATS.into_iter().enumerate() {
        let toggle = child(
            dlg,
            w!("BUTTON"),
            name,
            FORMAT + i as i32,
            WS_TABSTOP.0 | (BS_AUTOCHECKBOX | BS_PUSHLIKE) as u32,
            empty,
        )?;
        SendMessageW(
            toggle,
            BM_SETCHECK,
            Some(WPARAM(((draft.formats.get() >> i) & 1) as usize)),
            None,
        );
    }
    for id in EDITS {
        let description =
            field_channel(id).map_or("Hex colour", |(model, i)| model.descriptions()[i]);
        let frame = custom(dlg, frame_for(id), description, empty, false)?;
        SetWindowLongW(
            frame,
            GWL_STYLE,
            GetWindowLongW(frame, GWL_STYLE) | WS_CLIPSIBLINGS.0 as i32,
        );
        let alignment = if id == HEX { 0 } else { ES_CENTER as u32 };
        let edit = child(
            dlg,
            w!("EDIT"),
            "",
            id,
            WS_TABSTOP.0 | ES_AUTOHSCROLL as u32 | alignment,
            empty,
        )?;
        if id != HEX {
            SetWindowSubclass(edit, Some(channel::keys), 1, 0).ok()?;
        }
        SendMessageW(
            edit,
            EM_SETLIMITTEXT,
            Some(WPARAM(if id == HEX { 32 } else { 8 })),
            None,
        );
        SendMessageW(
            edit,
            EM_SETMARGINS,
            Some(WPARAM((EC_LEFTMARGIN | EC_RIGHTMARGIN) as usize)),
            Some(LPARAM(0)),
        );
        SetWindowPos(
            frame,
            Some(HWND_BOTTOM),
            0,
            0,
            0,
            0,
            SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
        )?;
    }
    let error = label("", HEX_ERROR, 0)?;
    let _ = ShowWindow(error, SW_HIDE);
    child(
        dlg,
        w!("BUTTON"),
        "Cancel",
        CANCEL_BUTTON,
        WS_TABSTOP.0,
        empty,
    )?;
    child(
        dlg,
        w!("BUTTON"),
        "Apply",
        IDOK.0,
        WS_TABSTOP.0 | BS_DEFPUSHBUTTON as u32,
        empty,
    )?;
    let _ = SetDialogDpiChangeBehavior(dlg, DDC_DISABLE_ALL, DDC_DISABLE_ALL);
    layout::apply(dlg, draft, draft.dpi.get(), None)?;
    draft.update(dlg, draft.color.get(), 0);
    let edit = GetDlgItem(Some(dlg), HEX)?;
    SendMessageW(dlg, DM_SETDEFID, Some(WPARAM(IDOK.0 as usize)), None);
    let _ = SetFocus(Some(edit));
    SendMessageW(edit, EM_SETSEL, Some(WPARAM(7)), Some(LPARAM(7)));
    Ok(())
}

unsafe fn refresh_layout(dlg: HWND, draft: &Draft<'_>) {
    let mut r = RECT::default();
    let _ = GetWindowRect(dlg, &mut r);
    let _ = layout::apply(dlg, draft, draft.dpi.get(), Some((r.left, r.top)));
}
unsafe fn set_palette(dlg: HWND, draft: &Draft<'_>, open: bool) {
    draft.palette_open.set(open);
    if let Ok(button) = GetDlgItem(Some(dlg), PALETTE) {
        SendMessageW(button, BM_SETCHECK, Some(WPARAM(open as usize)), None);
        let _ = SetFocus(Some(button));
    }
    refresh_layout(dlg, draft);
    if open {
        let rgb = draft.color.get().rgb();
        let index = COLORS
            .iter()
            .position(|(_, value)| *value == rgb)
            .unwrap_or(0) as i32;
        if let Ok(swatch) = GetDlgItem(Some(dlg), SWATCH + index) {
            let _ = SetFocus(Some(swatch));
        }
    }
}
unsafe fn scroll_rows(dlg: HWND, draft: &Draft<'_>, offset: i32) {
    let max = draft.formats.get().count_ones() as i32 - draft.visible_rows.get();
    let next = offset.clamp(0, max.max(0));
    if next != draft.scroll.replace(next) {
        refresh_layout(dlg, draft);
    }
}
unsafe fn toggle_format(dlg: HWND, draft: &Draft<'_>, id: i32) {
    let bit = 1 << (id - FORMAT);
    let next = draft.formats.get() ^ bit;
    if next == 0 {
        if let Ok(button) = GetDlgItem(Some(dlg), id) {
            SendMessageW(button, BM_SETCHECK, Some(WPARAM(1)), None);
        }
        return;
    }
    draft.formats.set(next);
    draft.scroll.set(0);
    refresh_layout(dlg, draft);
    draft.update(dlg, draft.color.get(), 0);
}

unsafe extern "system" fn edit_colors(
    hwnd: HWND,
    msg: u32,
    w: WPARAM,
    l: LPARAM,
    _: usize,
    _: usize,
) -> LRESULT {
    if msg == WM_CTLCOLOREDIT {
        return native_bubbles::edit_color(HDC(w.0 as _));
    }
    if msg == WM_CTLCOLORSTATIC {
        let id = GetDlgCtrlID(HWND(l.0 as _));
        if id == HEX_ERROR || matches!(id, 503..=505 | 507 | 570..=576) {
            let dc = HDC(w.0 as _);
            let brush = native_bubbles::control_color(dc);
            let p = native_bubbles::palette();
            SetTextColor(
                dc,
                if id == HEX_ERROR {
                    p.command_ink(true, false)
                } else {
                    p.secondary
                },
            );
            return brush;
        }
    }
    DefSubclassProc(hwnd, msg, w, l)
}

unsafe extern "system" fn dialog(dlg: HWND, msg: u32, w: WPARAM, l: LPARAM) -> isize {
    if msg == WM_INITDIALOG {
        SetWindowLongPtrW(dlg, GWLP_USERDATA, l.0);
        let draft = &*(l.0 as *const Draft);
        if populate(dlg, draft).is_err() {
            let _ = EndDialog(dlg, -2);
        }
        return 0;
    }
    let Some(draft) = (GetWindowLongPtrW(dlg, GWLP_USERDATA) as *const Draft).as_ref() else {
        return 0;
    };
    match msg {
        WM_COMMAND => {
            let id = (w.0 & 65535) as i32;
            match id {
                PALETTE if w.0 >> 16 == 0 => set_palette(dlg, draft, !draft.palette_open.get()),
                x if (FORMAT..FORMAT + 4).contains(&x) && w.0 >> 16 == 0 => {
                    toggle_format(dlg, draft, x)
                }
                x if EDITS.contains(&x)
                    && matches!((w.0 >> 16) as u32, EN_SETFOCUS | EN_KILLFOCUS) =>
                {
                    invalidate(dlg, frame_for(x))
                }
                x if EDITS.contains(&x)
                    && (w.0 >> 16) as u32 == EN_CHANGE
                    && !draft.editing.get() =>
                {
                    draft.read_fields(dlg, x)
                }
                x if draft.swatch(x).is_some() && w.0 >> 16 == 0 => {
                    draft.update(
                        dlg,
                        Hsv::from_rgb(draft.swatch(x).unwrap(), draft.color.get().h),
                        0,
                    );
                    if draft.palette_open.get() {
                        set_palette(dlg, draft, false);
                    }
                }
                x if x == IDCANCEL.0 && l.0 == 0 && draft.palette_open.get() => {
                    set_palette(dlg, draft, false)
                }
                x if x == IDOK.0 && draft.valid.get() => {
                    let _ = EndDialog(dlg, IDOK.0 as isize);
                }
                x if x == IDCANCEL.0 || x == CANCEL_BUTTON => {
                    let _ = EndDialog(dlg, 0);
                }
                _ => return 0,
            }
            1
        }
        WM_VSCROLL if l.0 != 0 && GetDlgCtrlID(HWND(l.0 as _)) == SCROLL => {
            let current = draft.scroll.get();
            let next = match (w.0 & 65535) as i32 {
                0 => current - 1,
                1 => current + 1,
                2 => current - draft.visible_rows.get(),
                3 => current + draft.visible_rows.get(),
                4 | 5 => (w.0 >> 16) as i32,
                6 => 0,
                7 => 4,
                _ => current,
            };
            scroll_rows(dlg, draft, next);
            1
        }
        WM_MOUSEWHEEL if draft.visible_rows.get() < draft.formats.get().count_ones() as i32 => {
            scroll_rows(
                dlg,
                draft,
                draft.scroll.get() - ((w.0 >> 16) as i16).signum() as i32,
            );
            1
        }
        WM_DPICHANGED => {
            let mut current = RECT::default();
            let _ = GetWindowRect(dlg, &mut current);
            let position = (l.0 as *const RECT).as_ref().unwrap_or(&current);
            let _ = layout::apply(
                dlg,
                draft,
                (w.0 & 0xffff) as u32,
                Some((position.left, position.top)),
            );
            1
        }
        WM_CLOSE => {
            let _ = EndDialog(dlg, 0);
            1
        }
        WM_NCDESTROY => {
            SetWindowLongPtrW(dlg, GWLP_USERDATA, 0);
            let _ = DeleteObject(draft.heading_font.get().into());
            let _ = DeleteObject(draft.body_font.get().into());
            0
        }
        _ => 0,
    }
}

unsafe extern "system" fn surface_proc(
    hwnd: HWND,
    msg: u32,
    w: WPARAM,
    l: LPARAM,
    _: usize,
    _: usize,
) -> LRESULT {
    let Ok(dlg) = GetParent(hwnd) else {
        return DefSubclassProc(hwnd, msg, w, l);
    };
    let Some(draft) = (GetWindowLongPtrW(dlg, GWLP_USERDATA) as *const Draft).as_ref() else {
        return DefSubclassProc(hwnd, msg, w, l);
    };
    let id = GetDlgCtrlID(hwnd);
    let fine = matches!(id, FIELD | VALUE | SATURATION | HUE);
    let edit_id = EDITS.iter().copied().find(|i| frame_for(*i) == id);
    let swatch = draft.swatch(id).is_some();
    let mut r = RECT::default();
    let _ = GetClientRect(hwnd, &mut r);
    let channel_ix = edit_id.and_then(field_channel);
    let x = l.0 as i16 as i32;
    let y = (l.0 >> 16) as i16 as i32;
    if let Some((model, i)) = channel_ix {
        if msg == WM_LBUTTONDOWN && channel::hit(r, draft.dpi.get(), x, y) {
            let _ = SetFocus(GetDlgItem(Some(dlg), model.first() + i as i32).ok());
            SetCapture(hwnd);
            channel::drag(dlg, draft, r, model, i, x);
            return LRESULT(0);
        }
        if GetCapture() == hwnd && matches!(msg, WM_MOUSEMOVE | WM_LBUTTONUP) {
            channel::drag(dlg, draft, r, model, i, x);
            if msg == WM_LBUTTONUP {
                let _ = ReleaseCapture();
            }
            return LRESULT(0);
        }
    }
    if msg == WM_MOUSEMOVE && (fine || swatch || edit_id.is_some()) && draft.hot.replace(id) != id {
        let _ = TrackMouseEvent(&mut TRACKMOUSEEVENT {
            cbSize: size_of::<TRACKMOUSEEVENT>() as u32,
            dwFlags: TME_LEAVE,
            hwndTrack: hwnd,
            ..Default::default()
        });
        let _ = InvalidateRect(Some(hwnd), None, false);
    } else if msg == WM_MOUSELEAVE && draft.hot.get() == id {
        draft.hot.set(0);
        let _ = InvalidateRect(Some(hwnd), None, false);
    }
    match msg {
        WM_PAINT | WM_PRINTCLIENT => {
            let mut ps = PAINTSTRUCT::default();
            let dc = if msg == WM_PAINT {
                BeginPaint(hwnd, &mut ps)
            } else {
                HDC(w.0 as _)
            };
            if !dc.is_invalid() {
                paint(hwnd, dc, id, r, draft);
            }
            if msg == WM_PAINT {
                let _ = EndPaint(hwnd, &ps);
            }
            LRESULT(0)
        }
        WM_ERASEBKGND => LRESULT(1),
        WM_GETDLGCODE if swatch => {
            LRESULT(DefSubclassProc(hwnd, msg, w, l).0 | DLGC_WANTARROWS as isize)
        }
        WM_GETDLGCODE if fine => LRESULT(DLGC_WANTARROWS as isize),
        WM_LBUTTONDOWN if edit_id.is_some() => {
            if let Some(edit) = edit_id.and_then(|id| GetDlgItem(Some(dlg), id).ok()) {
                let _ = SetFocus(Some(edit));
                let mut point = [POINT {
                    x: l.0 as i16 as i32,
                    y: 0,
                }];
                MapWindowPoints(Some(hwnd), Some(edit), &mut point);
                let caret = SendMessageW(
                    edit,
                    EM_CHARFROMPOS,
                    None,
                    Some(LPARAM((point[0].x.max(0) & 65535) as isize)),
                )
                .0 as usize
                    & 65535;
                SendMessageW(
                    edit,
                    EM_SETSEL,
                    Some(WPARAM(caret)),
                    Some(LPARAM(caret as isize)),
                );
            }
            LRESULT(0)
        }
        WM_SETCURSOR if fine || swatch || edit_id.is_some() => {
            let mut pointer = POINT::default();
            let _ = GetCursorPos(&mut pointer);
            let _ = ScreenToClient(hwnd, &mut pointer);
            let on_track = channel_ix.is_some()
                && (GetCapture() == hwnd || channel::hit(r, draft.dpi.get(), pointer.x, pointer.y));
            let cursor = if on_track {
                IDC_HAND
            } else if fine {
                IDC_CROSS
            } else if swatch {
                IDC_HAND
            } else {
                IDC_IBEAM
            };
            if let Ok(c) = LoadCursorW(None, cursor) {
                SetCursor(Some(c));
            }
            LRESULT(1)
        }
        WM_LBUTTONDOWN | WM_MOUSEMOVE | WM_LBUTTONUP
            if fine && (msg == WM_LBUTTONDOWN || GetCapture() == hwnd) =>
        {
            if msg == WM_LBUTTONDOWN {
                let _ = SetFocus(Some(hwnd));
                SetCapture(hwnd);
            }
            let x = (l.0 as i16 as f32 / (r.right - 1).max(1) as f32).clamp(0., 1.);
            let y = ((l.0 >> 16) as i16 as f32 / (r.bottom - 1).max(1) as f32).clamp(0., 1.);
            let mut c = draft.color.get();
            match id {
                VALUE => c.v = 1. - y,
                HUE => c.h = x * 360.,
                SATURATION => c.s = x,
                _ => {
                    c.s = x;
                    c.v = 1. - y;
                }
            }
            draft.update(dlg, c, 0);
            if msg == WM_LBUTTONUP {
                let _ = ReleaseCapture();
            }
            LRESULT(0)
        }
        WM_KEYDOWN if swatch && (0x25..=0x28).contains(&w.0) => {
            let (start, count) = if id >= RECENT {
                (RECENT, draft.recent.len() as i32)
            } else {
                (SWATCH, COLORS.len() as i32)
            };
            let n = id - start;
            let delta = match w.0 {
                0x25 => -1,
                0x27 => 1,
                0x26 => -draft.columns.get(),
                _ => draft.columns.get(),
            };
            let next = start + (n + delta).clamp(0, count - 1);
            if let Ok(button) = GetDlgItem(Some(dlg), next) {
                let _ = SetFocus(Some(button));
            }
            LRESULT(0)
        }
        WM_KEYDOWN if fine && (0x25..=0x28).contains(&w.0) => {
            let step = if GetKeyState(VK_SHIFT.0 as i32) < 0 {
                10.
            } else {
                1.
            };
            let dx = match w.0 {
                0x25 => -step,
                0x27 => step,
                _ => 0.,
            };
            let dy = match w.0 {
                0x26 => step,
                0x28 => -step,
                _ => 0.,
            };
            let mut c = draft.color.get();
            match id {
                VALUE => c.v = (c.v + (dx + dy) * 0.01).clamp(0., 1.),
                HUE => c.h = (c.h + dx + dy).rem_euclid(360.),
                SATURATION => c.s = (c.s + (dx + dy) * 0.01).clamp(0., 1.),
                _ => {
                    c.s = (c.s + dx * 0.01).clamp(0., 1.);
                    c.v = (c.v + dy * 0.01).clamp(0., 1.);
                }
            }
            draft.update(dlg, c, 0);
            LRESULT(0)
        }
        WM_SETFOCUS | WM_KILLFOCUS => {
            if msg == WM_SETFOCUS && swatch {
                let (start, count) = if id >= RECENT {
                    (RECENT, draft.recent.len())
                } else {
                    (SWATCH, COLORS.len())
                };
                for index in start..start + count as i32 {
                    if let Ok(button) = GetDlgItem(Some(dlg), index) {
                        let style = GetWindowLongW(button, GWL_STYLE);
                        let tabstop = WS_TABSTOP.0 as i32;
                        let style = if index == id {
                            style | tabstop
                        } else {
                            style & !tabstop
                        };
                        SetWindowLongW(button, GWL_STYLE, style);
                    }
                }
            }
            let result = DefSubclassProc(hwnd, msg, w, l);
            let _ = InvalidateRect(Some(hwnd), None, false);
            result
        }
        _ => DefSubclassProc(hwnd, msg, w, l),
    }
}

use crate::native_bubbles::blend;

// Fixed-size colour samples bound painting cost at high display scales.
fn samples(cols: usize, rows: usize, sample: impl Fn(f32, f32) -> u32) -> Vec<u32> {
    let mut bits = Vec::with_capacity(cols * rows);
    for y in 0..rows {
        for x in 0..cols {
            bits.push(sample(
                x as f32 / (cols - 1).max(1) as f32,
                y as f32 / (rows - 1).max(1) as f32,
            ));
        }
    }
    bits
}

unsafe fn ramp(dc: HDC, area: RECT, cols: usize, rows: usize, bits: &[u32]) {
    let info = BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER {
            biSize: size_of::<BITMAPINFOHEADER>() as _,
            biWidth: cols as _,
            biHeight: -(rows as i32),
            biPlanes: 1,
            biBitCount: 32,
            ..Default::default()
        },
        ..Default::default()
    };
    SetStretchBltMode(dc, HALFTONE);
    let _ = StretchDIBits(
        dc,
        0,
        0,
        area.right,
        area.bottom,
        0,
        0,
        cols as _,
        rows as _,
        Some(bits.as_ptr().cast()),
        &info,
        DIB_RGB_COLORS,
        SRCCOPY,
    );
}

unsafe fn paint(hwnd: HWND, dc: HDC, id: i32, area: RECT, draft: &Draft<'_>) {
    let p = native_bubbles::palette();
    let c = draft.color.get();
    let scale = draft.dpi.get() as f32 / 96.;
    let px = |v: f32| (v * scale).round() as i32;
    let (width, height) = (area.right, area.bottom);
    let bg = HBRUSH(native_bubbles::control_color(dc).0 as _);
    FillRect(dc, &area, bg);
    let saved = SaveDC(dc);
    // WM_PRINTCLIENT may pass the parent surface when rendering child controls.
    // The joined band must still obey each child's client bounds.
    IntersectClipRect(dc, 0, 0, width, height);
    let field = EDITS.into_iter().find(|v| frame_for(*v) == id);
    let radius = if field.is_some() || matches!(id, PREVIEW | BEFORE | FIELD) {
        px(components::SMALL_RADIUS * 2.)
    } else {
        px(components::INSET * 2.)
    };
    let focused = GetFocus() == hwnd || field.is_some_and(|v| GetDlgCtrlID(GetFocus()) == v);
    let border = if field.is_some() && !draft.valid.get() && focused {
        p.command_ink(true, false)
    } else if focused || draft.hot.get() == id {
        p.accent().0
    } else {
        p.hover
    };
    let margin = if focused || draft.hot.get() == id {
        px(2.)
    } else {
        1
    };
    let inset = |rect: RECT, n: i32| RECT {
        left: rect.left + n,
        top: rect.top + n,
        right: rect.right - n,
        bottom: rect.bottom - n,
    };
    let rgb = c.rgb();
    if let Some(value) = draft.swatch(id) {
        let fill = COLORREF(native_bubbles::rgb(COLORREF(value)));
        native_bubbles::rounded(dc, area, radius / 2, Some(border), None);
        native_bubbles::rounded(
            dc,
            inset(area, margin),
            (radius / 2 - margin).max(1),
            Some(fill),
            None,
        );
        if value == rgb {
            let dot = px(3.);
            let ink =
                if 299 * (value >> 16) + 587 * (value >> 8 & 255) + 114 * (value & 255) > 145_000 {
                    COLORREF(0x242424)
                } else {
                    COLORREF(0xffffff)
                };
            native_bubbles::rounded(
                dc,
                bounds(
                    width / 2 - dot,
                    height / 2 - dot,
                    width / 2 + dot,
                    height / 2 + dot,
                ),
                dot,
                Some(ink),
                None,
            );
        }
        let _ = RestoreDC(dc, saved);
        return;
    }
    if let Some(id) = field {
        native_bubbles::rounded(dc, area, radius / 2, Some(border), None);
        native_bubbles::rounded(
            dc,
            inset(area, margin),
            (radius / 2 - margin).max(1),
            Some(p.edit),
            None,
        );
        let channel = field_channel(id);
        let label = channel.map_or("HEX", |(model, i)| model.labels()[i]);
        SelectObject(dc, draft.body_font.get().into());
        SetBkMode(dc, TRANSPARENT);
        SetTextColor(dc, p.secondary);
        let reserve = channel.map_or(0., |(model, _)| if model == Model::Rgb { 4. } else { 8. });
        let mut caption = bounds(px(Sheet::GAP as f32), 0, width, height - px(reserve));
        let mut text: Vec<u16> = label.encode_utf16().collect();
        DrawTextW(
            dc,
            &mut text,
            &mut caption,
            DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_NOPREFIX,
        );
        if let Some((_, i)) = channel.filter(|(model, _)| *model != Model::Rgb) {
            let mut unit = if i == 0 { [0x00b0] } else { [0x25] };
            caption.right = width - px(Sheet::GAP as f32);
            DrawTextW(
                dc,
                &mut unit,
                &mut caption,
                DT_RIGHT | DT_VCENTER | DT_SINGLELINE | DT_NOPREFIX,
            );
        }
        if let Some((model, i)) = channel {
            channel::paint(dc, draft, area, model, i);
        }
        let _ = RestoreDC(dc, saved);
        return;
    }
    // Each sample paints its own half of one surface. Extend the outside outline
    // through the joining edge so only the two outer ends have rounded corners.
    let mut surface = area;
    if id == BEFORE {
        surface.right += radius;
    }
    if id == PREVIEW {
        surface.left -= radius;
    }
    let band = matches!(id, BEFORE | PREVIEW);
    let outline = if band && p.high_contrast {
        p.text
    } else {
        border
    };
    native_bubbles::rounded(dc, surface, radius / 2, Some(outline), None);
    let clip = CreateRoundRectRgn(
        surface.left + margin,
        margin,
        surface.right - margin + 1,
        height - margin + 1,
        radius,
        radius,
    );
    ExtSelectClipRgn(dc, Some(clip), RGN_AND);
    let _ = DeleteObject(clip.into());
    match id {
        FIELD => {
            let mut cache = draft.field_pixels.borrow_mut();
            if cache.0 != (c.h, width, height) {
                *cache = (
                    (c.h, width, height),
                    samples(width.max(1) as usize, height.max(1) as usize, |s, y| {
                        Hsv {
                            h: c.h,
                            s,
                            v: 1. - y,
                        }
                        .rgb()
                    }),
                );
            }
            ramp(
                dc,
                area,
                width.max(1) as usize,
                height.max(1) as usize,
                &cache.1,
            );
        }
        HUE => ramp(
            dc,
            area,
            128,
            1,
            &samples(128, 1, |x, _| {
                Hsv {
                    h: x * 360.,
                    s: 1.,
                    v: 1.,
                }
                .rgb()
            }),
        ),
        SATURATION => ramp(
            dc,
            area,
            128,
            1,
            &samples(128, 1, |s, _| Hsv { h: c.h, s, v: c.v }.rgb()),
        ),
        VALUE => ramp(
            dc,
            area,
            1,
            144,
            &samples(1, 144, |_, y| {
                Hsv {
                    h: c.h,
                    s: c.s,
                    v: 1. - y,
                }
                .rgb()
            }),
        ),
        PREVIEW | BEFORE if matches!(draft.preview, Preview::Solid) => {
            let rgb = if id == BEFORE { draft.initial } else { rgb };
            SetDCBrushColor(dc, COLORREF(native_bubbles::rgb(COLORREF(rgb))));
            FillRect(dc, &area, bg);
        }
        PREVIEW | BEFORE => {
            let rgb = if id == BEFORE { draft.initial } else { rgb };
            let (a, b, angle) = match draft.preview {
                Preview::Solid => (rgb, rgb, 0.),
                Preview::Start(g) => (rgb, g.end, g.angle),
                Preview::End(g) => (g.start, rgb, g.angle),
            };
            let (dx, cos) = angle.to_radians().sin_cos();
            let dy = -cos;
            let span = (width as f32 * dx.abs() + height as f32 * dy.abs()).max(1.);
            ramp(
                dc,
                area,
                112,
                18,
                &samples(112, 18, |x, y| {
                    blend(
                        a,
                        b,
                        (0.5 + ((x - 0.5) * width as f32 * dx + (y - 0.5) * height as f32 * dy)
                            / span)
                            .clamp(0., 1.),
                    )
                }),
            );
        }
        _ => {}
    }
    if id == PREVIEW {
        let edge = if p.high_contrast { p.text } else { p.hover };
        SetDCBrushColor(dc, edge);
        FillRect(dc, &bounds(0, 0, 1, height), bg);
    }
    if matches!(id, FIELD | VALUE | SATURATION | HUE) {
        let r = px(5.).max(2);
        let x = match id {
            HUE => c.h / 360.,
            VALUE => 0.5,
            _ => c.s,
        };
        let y = if matches!(id, FIELD | VALUE) {
            1. - c.v
        } else {
            0.5
        };
        let x = (x * (width - 1) as f32).round() as i32;
        let y = (y * (height - 1) as f32).round() as i32;
        let x = x.clamp(r + 2, (width - r - 2).max(r + 2));
        let y = y.clamp(r + 2, (height - r - 2).max(r + 2));
        native_bubbles::rounded(
            dc,
            bounds(x - r - 1, y - r - 1, x + r + 2, y + r + 2),
            r + 1,
            None,
            Some(COLORREF(0x161616)),
        );
        native_bubbles::rounded(
            dc,
            bounds(x - r, y - r, x + r + 1, y + r + 1),
            r,
            None,
            Some(COLORREF(0xffffff)),
        );
    }
    let _ = RestoreDC(dc, saved);
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn hsl_and_hsv_preserve_rgb_channels() {
        for c in COLORS
            .iter()
            .map(|c| c.1)
            .chain([0, 0xffffff, 0x123456, 0x010102, 0xfefefd])
        {
            let [h, s, l] = Hsv::from_rgb(c, 210.).hsl();
            assert_eq!(Hsv::from_hsl(h, s, l).rgb(), c);
        }
        assert_eq!(Hsv::from_hsl(360., 1., 0.5).rgb(), 0xff0000);
    }

    #[test]
    fn hex_and_grayscale_round_trip() {
        assert_eq!(parse_hex(" #5aF "), Some(0x55aaff));
        assert_eq!(parse_hex("ab12CD"), Some(0xab12cd));
        for invalid in [
            "",
            "#",
            "12",
            "0xfeaa12",
            "#aabbcc77",
            "\u{ff11}\u{ff12}\u{ff13}",
        ] {
            assert_eq!(parse_hex(invalid), None);
        }
        for c in [
            0, 0xffffff, 0x808080, 0x010203, 0xff00fa, 0x15803d, 0xe8dfd0,
        ] {
            assert_eq!(Hsv::from_rgb(c, 211.).rgb(), c);
        }
        assert_eq!(Hsv::from_rgb(0x777777, 211.).h, 211.);
    }
}
