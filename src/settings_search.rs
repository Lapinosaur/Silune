//! Native text input and ranked results for the settings rail.
use crate::components::{ControlState, Palette, Value};
use crate::*;

use windows::Win32::UI::Shell::{DefSubclassProc, SetWindowSubclass};

unsafe extern "system" fn field_proc(
    hwnd: HWND,
    msg: u32,
    w: WPARAM,
    l: LPARAM,
    _: usize,
    _: usize,
) -> LRESULT {
    if msg == WM_LBUTTONDOWN && GetWindowTextLengthW(hwnd) == 0 {
        if let Ok(parent) = GetParent(hwnd) {
            let _ = PostMessageW(
                Some(parent),
                WM_COMMAND,
                WPARAM(FIELD_ID | ((EN_SETFOCUS as usize) << 16)),
                LPARAM(hwnd.0 as isize),
            );
        }
    }
    let result = DefSubclassProc(hwnd, msg, w, l);
    if matches!(msg, WM_SETFOCUS | WM_KILLFOCUS) {
        if let Ok(parent) = GetParent(hwnd) {
            let _ = InvalidateRect(Some(parent), None, false);
        }
    }
    if msg == WM_PAINT && GetFocus() != hwnd && GetWindowTextLengthW(hwnd) == 0 {
        let dc = GetDC(Some(hwnd));
        if !dc.is_invalid() {
            let saved = SaveDC(dc);
            let mut r = RECT::default();
            let _ = GetClientRect(hwnd, &mut r);
            let brush = HBRUSH(native_bubbles::edit_color(dc).0 as _);
            FillRect(dc, &r, brush);
            SetTextColor(dc, native_bubbles::palette().secondary);
            SetBkMode(dc, TRANSPARENT);
            let font = SendMessageW(hwnd, WM_GETFONT, None, None);
            if font.0 != 0 {
                SelectObject(dc, HGDIOBJ(font.0 as _));
            }
            r.right -= (SendMessageW(hwnd, EM_GETMARGINS, None, None).0 >> 16) as i32;
            let mut cue: Vec<u16> = "Find a setting".encode_utf16().collect();
            DrawTextW(
                dc,
                &mut cue,
                &mut r,
                DT_SINGLELINE | DT_VCENTER | DT_NOPREFIX | DT_END_ELLIPSIS,
            );
            let _ = RestoreDC(dc, saved);
            ReleaseDC(Some(hwnd), dc);
        }
    }
    result
}
pub(crate) const REVEAL_TIMER: usize = 0x798;
pub(crate) const FIELD_ID: usize = 380;
#[derive(Clone, Copy, Eq, PartialEq)]
pub(crate) struct Hit {
    pub page: Page,
    pub row: usize,
    note: Option<&'static str>,
}
pub(crate) struct Search {
    pub edit: HWND,
    pub revealed: Option<Instant>,
    pub previewing: bool,
    font: Cell<HFONT>,
    dpi: Cell<u32>,
    pub query: String,
    pub hits: Vec<Hit>,
    pub selected: usize,
}
impl Search {
    pub(crate) unsafe fn new(owner: HWND) -> Result<Self> {
        let edit = CreateWindowExW(
            WS_EX_LAYERED,
            w!("EDIT"),
            w!(""),
            WS_CHILD | WS_TABSTOP | WINDOW_STYLE(ES_AUTOHSCROLL as u32),
            0,
            0,
            0,
            0,
            Some(owner),
            Some(HMENU(FIELD_ID as _)),
            None,
            None,
        )?;
        native_bubbles::attach(edit, native_bubbles::Role::Control);
        SetLayeredWindowAttributes(edit, COLORREF(0), 255, LWA_ALPHA)?;
        SendMessageW(edit, EM_SETLIMITTEXT, Some(WPARAM(160)), None);
        let cue = wide("Find a setting");
        SendMessageW(
            edit,
            EM_SETCUEBANNER,
            Some(WPARAM(1)),
            Some(LPARAM(cue.as_ptr() as isize)),
        );
        SetWindowSubclass(edit, Some(field_proc), 1, 0).ok()?;
        keycaps::FieldHint::Search.attach(edit)?;
        Ok(Self {
            edit,
            revealed: None,
            previewing: false,
            font: Cell::default(),
            dpi: Cell::default(),
            query: String::new(),
            hits: Vec::new(),
            selected: 0,
        })
    }
    pub(crate) unsafe fn layout(
        &self,
        visible: bool,
        x: f32,
        y: f32,
        width: f32,
        scale: f32,
        dark: bool,
    ) {
        if !visible {
            let _ = ShowWindow(self.edit, SW_HIDE);
            return;
        }
        if SetWindowLongPtrW(self.edit, GWLP_USERDATA, dark as isize) != dark as isize {
            let _ = InvalidateRect(Some(self.edit), None, true);
        }
        let dpi = (96. * scale).round() as u32;
        if self.dpi.get() != dpi {
            if let Ok(font) = dpi::control_font(12., scale) {
                dpi::assign_font(self.edit, font);
                if !self.font.get().is_invalid() {
                    let _ = DeleteObject(self.font.get().into());
                }
                self.font.set(font);
                self.dpi.set(dpi);
            }
        }
        let _ = SetWindowPos(
            self.edit,
            Some(HWND_TOP),
            (x * scale).round() as i32,
            (y * scale).round() as i32,
            (width * scale).round() as i32,
            (19. * scale).round() as i32,
            SWP_NOACTIVATE | SWP_SHOWWINDOW,
        );
    }
    pub(crate) fn matching(query: &str) -> Vec<Hit> {
        Self::localized(query, &language_packs::Pack::default())
    }
    fn localized(query: &str, pack: &language_packs::Pack) -> Vec<Hit> {
        let query = query.trim().to_lowercase();
        if query.is_empty() {
            return Vec::new();
        }
        let mut result = Vec::new();
        for &page in Page::RAIL {
            let section = format!("{} {}", page.title(), pack.text(page.title())).to_lowercase();
            for (row, setting) in page.controls().iter().enumerate() {
                let label = pack.text(setting.label()).to_lowercase();
                let original = setting.label().to_lowercase();
                let aliases = crate::setting_aliases::aliases(setting.label());
                if query.split_whitespace().all(|w| {
                    label.contains(w)
                        || original.contains(w)
                        || section.contains(w)
                        || aliases.contains(w)
                        || setting
                            .parent()
                            .is_some_and(|g| g.label().to_lowercase().contains(w))
                }) {
                    let rank = if label == query {
                        0
                    } else if label.starts_with(&query) {
                        1
                    } else if label.contains(&query) {
                        2
                    } else {
                        3
                    };
                    result.push((
                        rank,
                        Hit {
                            page,
                            row,
                            note: None,
                        },
                    ));
                }
            }
        }
        // Search-only notes take the user to the real, editable control.
        for (page, target, title, keywords) in [
            (
                Page::Spaces,
                setting_controls::Setting::SpaceColour,
                "A space's colour or gradient",
                "note.spaceGradient spaces.gradient color tint theme grain arc space menu",
            ),
            (
                Page::Browsing,
                setting_controls::Setting::Visual(visual_settings::Item::FloatFlick),
                "Flick the floating video to a corner",
                "note.flick float.flicks video player flick corner",
            ),
        ] {
            let label = pack.text(title).to_lowercase();
            let indexed = format!("{title} {label} {keywords}").to_lowercase();
            if query.split_whitespace().all(|w| indexed.contains(w)) {
                if let Some(row) = page.controls().iter().position(|s| *s == target) {
                    result.push((
                        if label == query { 0 } else { 2 },
                        Hit {
                            page,
                            row,
                            note: Some(title),
                        },
                    ));
                }
            }
        }
        result.sort_by_key(|(rank, _)| *rank);
        result.into_iter().map(|(_, item)| item).collect()
    }
    pub(crate) unsafe fn read(&mut self, pack: &language_packs::Pack) {
        let mut buffer = vec![0; GetWindowTextLengthW(self.edit).max(0) as usize + 1];
        let n = GetWindowTextW(self.edit, &mut buffer);
        let query = String::from_utf16_lossy(&buffer[..n.max(0) as usize])
            .trim()
            .to_string();
        if self.query != query {
            self.hits = if query.is_empty() {
                App::suggested_settings()
            } else {
                Self::localized(&query, pack)
            };
            self.query = query;
            self.selected = 0;
        }
    }
    pub(crate) unsafe fn clear(&mut self) {
        if GetWindowTextLengthW(self.edit) > 0 {
            let _ = SetWindowTextW(self.edit, w!(""));
        }
        self.revealed = None;
        self.query.clear();
        self.hits.clear();
        self.selected = 0;
    }
    pub(crate) fn active(&self) -> bool {
        !self.query.is_empty() || !self.hits.is_empty()
    }
    pub(crate) fn travel(&mut self, delta: isize) {
        self.selected = self
            .selected
            .saturating_add_signed(delta)
            .min(self.hits.len().saturating_sub(1));
    }
}
impl Drop for Search {
    fn drop(&mut self) {
        unsafe {
            if !self.font.get().is_invalid() {
                let _ = DeleteObject(self.font.get().into());
            }
        }
    }
}
impl App {
    fn suggested_settings() -> Vec<Hit> {
        use setting_controls::Setting::*;
        [
            (Page::Appearance, Theme),
            (Page::Tabs, Workspace(workspace_settings::Item::Sleep)),
            (
                Page::Downloads,
                Encoding(download_encoding::OptionKey::Image),
            ),
            (Page::Privacy, Shield),
        ]
        .into_iter()
        .filter_map(|(page, target)| {
            Some(Hit {
                page,
                row: page.controls().iter().position(|s| *s == target)?,
                note: None,
            })
        })
        .collect()
    }
    pub(crate) fn search_slice(&self) -> std::ops::Range<usize> {
        let card = self.settings_card();
        let r = card.row(0);
        let capacity = ((self.height - 20. - r.top) / (r.bottom - r.top))
            .floor()
            .max(1.) as usize;
        let count = self.settings_search.hits.len();
        let first = (self.settings_search.selected + 1).saturating_sub(capacity);
        first..(first + capacity).min(count)
    }
    pub(crate) fn search_switch_contains(&self, index: usize, x: f32, y: f32) -> bool {
        let slice = self.search_slice();
        if !slice.contains(&index) {
            return false;
        }
        let r = self.settings_card().row(index - slice.start);
        let cy = (r.top + r.bottom) * 0.5;
        (r.right - 52. ..=r.right - 8.).contains(&x) && (y - cy).abs() <= 14.
    }
    pub(crate) unsafe fn focus_settings_search(&mut self, select: bool) {
        let _ = SetFocus(Some(self.settings_search.edit));
        if self.settings_search.query.is_empty() {
            self.settings_search.hits = Self::suggested_settings();
            self.settings_search.selected = 0;
            self.invalidate();
        }
        if select {
            SendMessageW(
                self.settings_search.edit,
                EM_SETSEL,
                Some(WPARAM(0)),
                Some(LPARAM(-1)),
            );
        }
    }
    pub(crate) unsafe fn check_disclosures(&mut self) -> Result<()> {
        use crate::setting_controls::Setting::Group;
        let mut count = 0;
        for &page in Page::RAIL {
            for (row, &target) in page.controls().iter().enumerate() {
                let Some(group) = target.parent() else {
                    continue;
                };
                self.open_settings_page(page)?;
                if self.visible_settings().contains(&target) {
                    return Err(Error::new(E_FAIL, "Group child visible before expansion"));
                }
                self.settings_search.hits = vec![Hit {
                    page,
                    row,
                    note: None,
                }];
                self.choose_setting_hit(0)?;
                let visible = self.visible_settings();
                if visible.get((self.settings_focus - 4000) as usize) != Some(&target) {
                    return Err(Error::new(
                        E_FAIL,
                        "Settings search revealed the wrong child",
                    ));
                }
                let header = visible
                    .iter()
                    .position(|s| *s == Group(group))
                    .ok_or_else(|| Error::new(E_FAIL, "Missing group header"))?;
                self.settings_focus = 4000 + header as i32;
                self.reveal_setting();
                self.settings_key(0x0d, false)?;
                if self.visible_settings().contains(&target) {
                    return Err(Error::new(
                        E_FAIL,
                        "Keyboard did not collapse Settings group",
                    ));
                }
                count += 1;
            }
        }
        self.open_settings_page(Page::General)?;
        self.smoke_results["settings_disclosure_children"] = count.into();
        self.smoke_results["settings_disclosure_search_and_keyboard_pass"] = (count >= 20).into();
        Ok(())
    }
    pub(crate) unsafe fn choose_setting_hit(&mut self, index: usize) -> Result<()> {
        if let Some(hit) = self.settings_search.hits.get(index).copied() {
            self.reveal_settings_control(hit.page, hit.page.controls()[hit.row])?;
        }
        Ok(())
    }
    pub(crate) unsafe fn reveal_settings_control(
        &mut self,
        page: Page,
        target: setting_controls::Setting,
    ) -> Result<()> {
        self.open_settings_page(page)?;
        if let Some(group) = target.parent() {
            for ancestor in group.ancestors().collect::<Vec<_>>().into_iter().rev() {
                if !self.expanded_groups.contains(&ancestor) {
                    self.expanded_groups.push(ancestor);
                }
            }
        }
        if let Some(row) = self.visible_settings().iter().position(|s| *s == target) {
            self.settings_focus = 4000 + row as i32;
        }
        self.reveal_setting();
        if self.chrome_motion() {
            self.settings_search.revealed = Some(Instant::now());
            SetTimer(Some(self.hwnd), REVEAL_TIMER, 16, None);
        }
        let _ = SetFocus(Some(self.hwnd));
        self.invalidate();
        Ok(())
    }
    pub(crate) unsafe fn search_key(&mut self, key: u32) -> Result<bool> {
        match key {
            0x26 | 0x28 => self
                .settings_search
                .travel(if key == 0x26 { -1 } else { 1 }),
            0x20 if GetKeyState(VK_CONTROL.0 as i32) < 0 && self.settings_search.active() => {
                if let Some(hit) = self.settings_search.hits.get(self.settings_search.selected) {
                    let setting = hit.page.controls()[hit.row];
                    if matches!(setting.value(self), Value::Toggle(_)) {
                        setting.activate(self, 0., 0.)?;
                    }
                }
            }
            0x0d if self.settings_search.active() => {
                self.choose_setting_hit(self.settings_search.selected)?
            }
            0x1b if self.settings_search.active() => self.settings_search.clear(),
            0x1b => {
                let _ = SetFocus(Some(self.hwnd));
                self.settings_focus = 3000
                    + Page::RAIL
                        .iter()
                        .position(|p| *p == self.settings_page)
                        .unwrap() as i32;
            }
            0x09 if self.settings_search.active() && !self.settings_search.hits.is_empty() => {
                self.choose_setting_hit(self.settings_search.selected)?;
            }
            0x09 => {
                let _ = SetFocus(Some(self.hwnd));
                self.settings_focus = 3000
                    + Page::RAIL
                        .iter()
                        .position(|v| *v == self.settings_page)
                        .unwrap() as i32;
            }
            _ => return Ok(false),
        }
        self.invalidate();
        Ok(true)
    }
    pub(crate) unsafe fn paint_setting_hits(
        &self,
        g: &Graphics,
        palette: Palette,
        ink: u32,
        muted: u32,
    ) {
        let search = &self.settings_search;
        let card = self.settings_card();
        let r = card.row(0);
        g.text(
            &if search.query.is_empty() {
                "Suggested settings".to_string()
            } else {
                format!("Settings matching “{}”", search.query)
            },
            rect(r.left, r.top - 90., r.right, r.top - 40.),
            23.,
            ink,
        );
        if search.hits.is_empty() {
            g.text(self.language.text("No settings found"), r, 13., muted);
            return;
        }
        let slice = self.search_slice();
        card.paint(g, slice.len(), palette);
        for (row, index) in slice.enumerate() {
            let hit = search.hits[index];
            let state = ControlState {
                focused: index == search.selected,
                ..self.control_state(8000 + index as i32)
            };
            let target = hit.page.controls()[hit.row];
            let page = self.language.text(hit.page.title());
            let path = target.parent().map_or_else(
                || page.to_string(),
                |g| format!("{page} › {}", self.language.text(g.label())),
            );
            card.paint_row(
                g,
                row,
                self.language.text(
                    hit.note
                        .unwrap_or_else(|| hit.page.controls()[hit.row].label()),
                ),
                match hit.page.controls()[hit.row].value(self) {
                    Value::Toggle(on) => Value::SearchToggle {
                        on,
                        path,
                        enabled: target.enabled(self),
                    },
                    _ => Value::Text(format!("{path}  ›")),
                },
                state,
                palette,
            );
        }
    }
}

impl App {
    pub(crate) unsafe fn test_settings_search(&mut self) -> Result<()> {
        let edit = self.settings_search.edit;
        let expect = |yes: bool, why: &str| {
            if yes {
                Ok(())
            } else {
                Err(Error::new(E_FAIL, why))
            }
        };
        match self.smoke_step {
            240 => {
                self.action(Action::Settings)?;
                self.action(Action::Find(find::Command::Open))?;
                expect(
                    IsWindowVisible(edit).as_bool() && GetFocus() == edit,
                    "Settings search did not receive focus.",
                )?;
                self.focus_settings_search(true);
                let idx = self
                    .settings_search
                    .hits
                    .iter()
                    .position(|hit| {
                        hit.page.controls()[hit.row] == setting_controls::Setting::Shield
                    })
                    .ok_or_else(|| Error::new(E_FAIL, "Missing protection suggestion"))?;
                let before = self.shield.get();
                let r = self.settings_card().row(idx);
                self.click(r.right - 30., (r.top + r.bottom) * 0.5)?;
                expect(
                    self.shield.get() != before && self.settings_search.active(),
                    "Inline switch left search or failed to toggle",
                )?;
                self.click(r.right - 30., (r.top + r.bottom) * 0.5)?;
                self.verify_control_scales(&[(edit, 12., 19.), (self.edit, 15., 24.)])?;
                self.smoke_results["settings_search_and_omnibox_dpi_pass"] = true.into();
                SetWindowTextW(edit, w!("appearance grain"))?;
            }
            241 => {
                expect(
                    self.settings_search.hits.len() == 1
                        && self.settings_search.hits[0].page == Page::Appearance,
                    "Native search did not find the grain control.",
                )?;
                PostMessageW(
                    Some(edit),
                    WM_KEYDOWN,
                    WPARAM(VK_RETURN.0 as usize),
                    LPARAM(0),
                )?;
            }
            242 => {
                let index = self
                    .visible_settings()
                    .iter()
                    .position(|s| *s == setting_controls::Setting::Grain)
                    .unwrap();
                expect(
                    self.settings_page == Page::Appearance
                        && self.settings_focus == 4000 + index as i32
                        && self.settings_search.query.is_empty(),
                    "Search did not focus the matching setting.",
                )?;
                self.focus_settings_search(false);
                SetWindowTextW(edit, w!("no-example-could-match"))?;
            }
            243 => {
                expect(
                    !self.settings_search.query.is_empty() && self.settings_search.hits.is_empty(),
                    "Unexpected hits for the empty-results fixture.",
                )?;
                PostMessageW(
                    Some(edit),
                    WM_KEYDOWN,
                    WPARAM(VK_ESCAPE.0 as usize),
                    LPARAM(0),
                )?;
            }
            244 => {
                expect(
                    self.settings_open
                        && self.settings_search.query.is_empty()
                        && GetWindowTextLengthW(edit) == 0,
                    "Escape did not clear the search field.",
                )?;
                SetWindowTextW(edit, w!("same tabs in every window"))?;
            }
            245 => {
                let slice = self.search_slice();
                let r = self.settings_card().row(0);
                let hit = self.hit(r.left + 12., r.top + 6.);
                expect(
                    !slice.is_empty() && hit == 8000,
                    "Settings search result has no matching hit area.",
                )?;
                self.click(r.left + 12., r.top + 6.)?;
                expect(
                    self.settings_page == Page::Tabs && self.settings_search.query.is_empty(),
                    "Clicking a result did not open Tabs.",
                )?;
                self.settings_search.hits = Search::matching("middle click");
                let index = self
                    .settings_search
                    .hits
                    .iter()
                    .position(|h| {
                        h.page.controls()[h.row].label() == "Scroll with the middle button"
                    })
                    .ok_or_else(|| Error::new(E_FAIL, "Missing middle-click synonym"))?;
                self.choose_setting_hit(index)?;
                let i = (self.settings_focus - 4000) as usize;
                expect(
                    self.settings_page == Page::Keyboard && self.settings_slice().contains(&i),
                    "Search did not reveal the setting on its page",
                )?;
                let before = self.preferences.input.disable_middle.get();
                self.settings_key(0x20, false)?;
                expect(
                    before != self.preferences.input.disable_middle.get(),
                    "Middle-button setting did not change",
                )?;
                self.settings_key(0x20, false)?;
                self.settings_search.hits = Search::matching("pins.preview");
                let preview = self
                    .settings_search
                    .hits
                    .iter()
                    .position(|h| h.page.controls()[h.row] == setting_controls::Setting::Previews)
                    .ok_or_else(|| {
                        Error::new(E_FAIL, "The pin preview search destination is missing")
                    })?;
                self.choose_setting_hit(preview)?;
                let original = self.preferences.hide_pin_previews;
                self.settings_key(0x20, false)?;
                let changed = self.preferences.hide_pin_previews != original;
                self.settings_key(0x20, false)?;
                self.smoke_results["glance_settings_destination_pass"] = (self.settings_page
                    == Page::Spaces
                    && changed
                    && self.preferences.hide_pin_previews == original)
                    .into();
                self.smoke_results["advanced_synonym_reveal_and_toggle_pass"] = true.into();
                self.action(Action::Settings)?;
                self.smoke_results["settings_search_native_pass"] = true.into();
                self.smoke_step = 2;
                return Ok(());
            }
            _ => return Ok(()),
        }
        self.smoke_step += 1;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn setting_search_matches_labels_sections_and_multiple_words() {
        assert!(Search::matching("   ").is_empty());
        assert!(Search::matching("unfindable-example").is_empty());
        let hits = Search::matching("APPEARANCE grain");
        assert_eq!(hits.len(), 1);
        assert!(hits[0].page == Page::Appearance);
        assert_eq!(hits[0].page.controls()[hits[0].row].label(), "Grain");
        assert!(Search::matching("extensions").len() >= 5);
        assert!(Search::matching("middle click")
            .iter()
            .any(|hit| hit.page.controls()[hit.row].label() == "Scroll with the middle button"));
    }
}
