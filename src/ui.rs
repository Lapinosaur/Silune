//! Layout translated from Search's Design.swift, Side.swift, TabBar.swift and Omnibox.swift.
//! Platform-specific fonts and material differ; the browser's spatial structure is retained.
use crate::graphics::Icon;
use crate::visual_settings::Item as Visual;
use crate::*;
use windows::Win32::Graphics::Direct2D::{Common::D2D_RECT_F, D2D1_ANTIALIAS_MODE_ALIASED};

const WINDOW_BUTTONS: [(i32, f32, u32); 3] = [
    (12, 19., 0xff6058),
    (10, 39., 0xfebc2e),
    (11, 59., 0x28c840),
];

fn window_button_at(x: f32, y: f32) -> Option<i32> {
    if !(13. ..39.).contains(&y) {
        return None;
    }
    WINDOW_BUTTONS
        .iter()
        .find(|(_, center, _)| (center - 10. ..center + 10.).contains(&x))
        .map(|button| button.0)
}

impl App {
    unsafe fn paint_window_buttons(&self) {
        let g = &self.graphics;
        for (id, x, color) in WINDOW_BUTTONS {
            let (x, y) = if self.stacked_rail() {
                (26., x)
            } else {
                (x, 26.)
            };
            let hot = id == self.hover;
            let pressed = hot && self.pressed == id;
            if hot {
                let halo = if self.preferences.dark {
                    0xffffff
                } else {
                    0x181818
                };
                g.panel(rect(x - 9., y - 9., x + 9., y + 9.), 9., halo, 0.24);
            }
            let radius = if pressed {
                5.5
            } else if hot {
                7.
            } else {
                6.
            };
            g.panel(
                rect(x - radius, y - radius, x + radius, y + radius),
                radius,
                color,
                1.,
            );
            if hot {
                let icon = match id {
                    12 => Icon::Close,
                    10 => Icon::Minimize,
                    _ if IsZoomed(self.hwnd).as_bool() => Icon::Restore,
                    _ => Icon::Maximize,
                };
                g.icon(icon, x, y, 11., 0x202121);
            }
        }
    }

    pub(crate) unsafe fn begin_settings_preview(&mut self) {
        SetCapture(self.hwnd);
        self.settings_search.previewing = true;
        self.settings_open = false;
        self.layout();
        let _ = SetFocus(Some(self.hwnd));
        self.invalidate();
    }
    fn settings_preview_button(&self) -> components::Button {
        components::Button::new(
            self.content_right() - 268.,
            self.page_top() + 7.,
            122.,
            self.preferences.density,
        )
    }
    pub(super) fn settings_action_button(&self) -> components::Button {
        components::Button::new(
            self.content_right() - 141.,
            self.page_top() + 7.,
            85.,
            self.preferences.density,
        )
    }
    pub(crate) fn settings_card(&self) -> components::RowCard {
        let card = components::RowCard::new(
            self.left() + 225.,
            self.page_top() + 134.,
            self.content_right() - 36.,
            self.preferences.density,
        );
        if self.window_choices() {
            card.with_window_choices(self.settings_offset)
        } else if self.settings_page == Page::Themes
            && self.expanded_groups.last() == Some(&setting_controls::SettingsGroup::HomeBackground)
            && !self.settings_search.active()
        {
            card.with_example_space(self.settings_offset)
        } else {
            card
        }
    }
    pub(crate) fn visible_settings(&self) -> Vec<setting_controls::Setting> {
        let rows = self.settings_page.controls();
        if let Some(group) = self.expanded_groups.last() {
            return rows
                .iter()
                .copied()
                .filter(|s| {
                    *s == setting_controls::Setting::Group(*group) || s.parent() == Some(*group)
                })
                .collect();
        }
        if self.settings_page == Page::Extensions {
            return rows
                .iter()
                .copied()
                .filter(|s| s.parent().is_none())
                .flat_map(|setting| {
                    let count = if setting == setting_controls::Setting::Installed {
                        self.extensions.len()
                    } else {
                        0
                    };
                    std::iter::once(setting)
                        .chain((0..count).map(setting_controls::Setting::ExtensionRow))
                })
                .collect();
        }
        rows.iter()
            .copied()
            .filter(|s| {
                s.parent()
                    .into_iter()
                    .flat_map(|g| g.ancestors())
                    .all(|g| self.expanded_groups.contains(&g))
            })
            .collect()
    }
    pub(crate) fn settings_slice(&self) -> std::ops::Range<usize> {
        if self.window_choices()
            || (!self.settings_search.active()
                && self.expanded_groups.last()
                    == Some(&setting_controls::SettingsGroup::HomeBackground))
        {
            let card = self.settings_card();
            let count = self.visible_settings().len();
            let start = self.settings_offset.min(count.saturating_sub(1));
            let capacity = (0..count - start)
                .take_while(|i| card.row(*i).bottom <= self.height - 14.)
                .count()
                .max(1);
            return start..(start + capacity).min(count);
        }
        let row = self.settings_card().row(0);
        let capacity = ((self.height - 20. - row.top) / (row.bottom - row.top))
            .floor()
            .max(1.) as usize;
        let count = self.visible_settings().len();
        let start = self.settings_offset.min(count.saturating_sub(capacity));
        start..(start + capacity).min(count)
    }
    pub(crate) fn reveal_setting(&mut self) {
        if (4000..5000).contains(&self.settings_focus) {
            let row = (self.settings_focus - 4000) as usize;
            let slice = self.settings_slice();
            self.set_settings_offset(
                row.min(slice.start.max((row + 1).saturating_sub(slice.len()))),
            );
        }
    }
    pub(crate) fn control_state(&self, id: i32) -> components::ControlState {
        let disabled = if (4000..5000).contains(&id) {
            self.visible_settings()
                .get((id - 4000) as usize)
                .is_none_or(|s| !s.enabled(self))
        } else {
            false
        };
        components::ControlState {
            hot: self.hover == id,
            pressed: self.pressed == id && self.hover == id,
            focused: self.settings_open && self.settings_focus == id,
            disabled,
        }
    }
    pub(crate) unsafe fn open_settings_page(&mut self, page: Page) -> Result<()> {
        self.language = language_packs::Pack::current(&self.library);
        if page == Page::Extensions {
            self.refresh_extensions()?;
        }
        self.field_open = false;
        let _ = ShowWindow(self.edit, SW_HIDE);
        self.settings_search.clear();
        self.expanded_groups.clear();
        self.settings_page = page;
        self.settings_offset = 0;
        self.settings_open = true;
        self.settings_focus = -1;
        self.layout();
        self.invalidate();
        Ok(())
    }
    pub(crate) unsafe fn settings_key(&mut self, key: u32, reverse: bool) -> Result<bool> {
        if !self.settings_open || self.field_open {
            return Ok(false);
        }
        let rows = self.visible_settings();
        if rows.get(self.settings_focus.wrapping_sub(4000) as usize)
            == Some(&setting_controls::Setting::Visual(
                visual_settings::Item::Intensity,
            ))
        {
            let v = self.intensity_value();
            let next = match key {
                0x25 => Some(v - 1),
                0x27 => Some(v + 1),
                0x24 => Some(0),
                0x23 => Some(100),
                _ => None,
            };
            if let Some(next) = next {
                self.commit_intensity(next.clamp(0, 100))?;
                return Ok(true);
            }
        }
        let ids = (0..Page::RAIL.len())
            .map(|i| 3000 + i as i32)
            .chain(
                rows.iter()
                    .enumerate()
                    .filter(|(_, s)| s.enabled(self))
                    .map(|(i, _)| 4000 + i as i32),
            )
            .chain(self.theme_swatches().into_iter().map(|(id, _)| id))
            .chain((self.content_right() - self.left() > 500.).then_some(9821))
            .chain([25, 2]);
        match key {
            0x09 | 0x26 | 0x28 => {
                let controls: Vec<_> = ids.collect();
                let back = key == 0x26 || key == 0x09 && reverse;
                self.settings_focus = match controls.iter().position(|v| *v == self.settings_focus)
                {
                    Some(i) => {
                        controls[(i + if back { controls.len() - 1 } else { 1 }) % controls.len()]
                    }
                    None => {
                        if back {
                            *controls.last().unwrap()
                        } else {
                            3000 + Page::RAIL
                                .iter()
                                .position(|v| *v == self.settings_page)
                                .unwrap() as i32
                        }
                    }
                };
                self.invalidate();
            }
            0x25 | 0x27
                if self.window_choices() && (4000..=4001).contains(&self.settings_focus) =>
            {
                let row = (self.settings_focus - 4000) as usize;
                let (n, base) = if row == 0 {
                    (4, settings_choices::FIRST)
                } else {
                    (2, settings_choices::FIRST + 4)
                };
                let next =
                    (self.selected_window_choice(row) + if key == 0x25 { n - 1 } else { 1 }) % n;
                self.apply_window_choice(base + next as i32)?;
            }
            0x25 | 0x27 => {
                self.settings_focus = if key == 0x25 {
                    3000 + Page::RAIL
                        .iter()
                        .position(|p| *p == self.settings_page)
                        .unwrap() as i32
                } else {
                    rows.iter()
                        .position(|s| s.enabled(self))
                        .map_or(25, |i| 4000 + i as i32)
                };
                self.invalidate();
            }
            0x21..=0x24 if !rows.is_empty() => {
                let step = self.settings_slice().len().max(1);
                let current = self.settings_focus.saturating_sub(4000).max(0) as usize;
                let last = rows.len() - 1;
                let target = match key {
                    0x21 => current.saturating_sub(step),
                    0x22 => current.saturating_add(step).min(last),
                    0x23 => last,
                    _ => 0,
                };
                if let Some(i) = (target..rows.len())
                    .find(|i| rows[*i].enabled(self))
                    .or_else(|| (0..target).rev().find(|i| rows[*i].enabled(self)))
                {
                    self.settings_focus = 4000 + i as i32;
                    self.invalidate();
                }
            }
            0x0d | 0x20 => match self.settings_focus {
                id @ 9300..=9308 => self.select_home_background((id - 9300) as usize)?,
                2 => self.action(Action::Settings)?,
                9821 => self.begin_settings_preview(),
                25 => self.settings_actions(self.content_right() - 100., self.page_top() + 45.)?,
                id if (3000..3000 + Page::RAIL.len() as i32).contains(&id) => {
                    self.open_settings_page(Page::RAIL[(id - 3000) as usize])?;
                    self.settings_focus = id;
                }
                id @ 4000..5000 => {
                    let i = (id - 4000) as usize;
                    if let Some(setting) = rows.get(i) {
                        let r = self
                            .settings_card()
                            .row(i.saturating_sub(self.settings_slice().start));
                        let x = if key == 0x20
                            && matches!(
                                setting,
                                setting_controls::Setting::ExtensionRow(_)
                                    | setting_controls::Setting::Group(
                                        setting_controls::SettingsGroup::HomeBackground
                                    )
                            ) {
                            r.right - 25.
                        } else {
                            r.left + components::PAD_INLINE
                        };
                        setting.activate(self, x, r.bottom)?;
                    }
                }
                _ => return Ok(false),
            },
            0x1b if !self.expanded_groups.is_empty() => {
                if let Some(g) = self.expanded_groups.last().copied() {
                    setting_controls::Setting::Group(g).activate(self, 0., 0.)?;
                }
            }
            0x1b => self.action(Action::Settings)?,
            _ => return Ok(false),
        }
        self.reveal_setting();
        Ok(true)
    }
    unsafe fn settings_actions(&mut self, x: f32, y: f32) -> Result<()> {
        use setting_controls::Setting::*;
        let actions = [
            Find,
            Downloads,
            PrivateWindow,
            SidePanel,
            Split,
            SitePermissions,
            Installed,
            ClearData,
        ];
        let items = actions.iter().map(|s| components::MenuItem {
            label: self.language.text(s.label()),
            enabled: s.enabled(self),
            checked: false,
        });
        if let Some(i) = self.choose_items(x, y, items)? {
            if actions[i] == Downloads {
                self.open_downloads()?;
            } else {
                actions[i].activate(self, x, y)?;
            }
        }
        Ok(())
    }
    pub(crate) fn side_width(&self) -> f32 {
        if self.icon_column() {
            52.
        } else {
            self.preferences
                .side_width
                .clamp(crate::sidebar_resize::MIN_EXPANDED, 440.)
        }
    }
    pub(crate) fn pin_columns(&self) -> usize {
        ((self.side_width() - 16.) / (self.pin_size() + 4.))
            .floor()
            .max(1.) as usize
    }
    pub(crate) fn foot_width(&self) -> f32 {
        ((self.side_width() - 20.) / self.footer_controls().count() as f32).min(34.)
    }
    pub(crate) fn navigation_slots(&self) -> usize {
        self.nav_controls().count() + usize::from(self.shows_update_action())
    }
    fn nav_width(&self) -> f32 {
        ((self.side_width() - 80.) / self.navigation_slots().max(1) as f32).clamp(15., 30.)
    }
    fn horizontal_nav_start(&self) -> f32 {
        if self.visual.on(Visual::ToolbarLeft) {
            76.
        } else {
            self.strip_buttons_start() - self.navigation_slots() as f32 * 26.
        }
    }
    fn nav_start(&self) -> f32 {
        76.
    }
    pub(crate) fn update_action_rect(&self) -> D2D_RECT_F {
        let index = self.nav_controls().count() as f32;
        if self.stacked_rail() && !self.page_toolbar() {
            return self.rail_nav_rect(index);
        }
        let (start, width, top) = if self.compact_header() {
            (76., 26., 12.)
        } else if self.preferences.horizontal {
            (
                self.horizontal_nav_start(),
                26.,
                if self.visual.on(Visual::Compact) {
                    4.
                } else {
                    12.
                },
            )
        } else if self.page_toolbar() {
            (self.page_edges().0 + 4., 26., self.base_page_top())
        } else if self.expanded_column() {
            let shift = self.column_paint_shift().unwrap_or(0.);
            (
                self.column_origin()
                    + if self.right_column() { -shift } else { shift }
                    + self.nav_start(),
                self.nav_width(),
                12.,
            )
        } else {
            (76., 26., 12.)
        };
        let left = start + width * index;
        rect(left, top, left + width, top + 28.)
    }
    fn standalone_nav(&self) -> bool {
        !self.preferences.horizontal
            && !self.stacked_rail()
            && !self.expanded_column()
            && !self.page_toolbar()
            && !self.edge_mode()
            && !self.settings_open
            && !self.field_open
            && !self.workspace.cycle.visible
            && self.fullscreen_tab().is_none()
    }
    pub(crate) fn extension_button_x(&self) -> f32 {
        if self.preferences.horizontal || self.column_hidden() || self.icon_column() {
            self.width - 76.
        } else {
            self.nav_start() + self.navigation_slots() as f32 * self.nav_width() + 2.
        }
    }
    pub(crate) fn left(&self) -> f32 {
        if self.right_column() {
            self.card_gap()
        } else {
            self.page_column_width()
        }
    }
    pub(crate) fn page_top(&self) -> f32 {
        self.base_page_top() + self.chrome_page_height()
    }
    pub(crate) fn base_page_top(&self) -> f32 {
        if self.edge_mode() || self.stacked_rail() {
            return self.card_gap();
        }
        if self.preferences.horizontal || self.column_hidden() || self.icon_column() {
            let extra = if self.preferences.horizontal
                && !self.compact_header()
                && self.fullscreen_tab().is_none()
            {
                self.strip_wrap.extra
            } else {
                0.
            };
            if self.preferences.horizontal && self.visual.on(Visual::Compact) {
                36. + extra
            } else {
                52. + extra
            }
        } else {
            self.card_gap()
        }
    }
    pub(crate) fn page_pixel_edges(&self, client_width: f32) -> (i32, i32) {
        if self.fullscreen_tab().is_some() {
            return (0, (client_width * self.scale).round() as i32);
        }
        let (left, right) = if self.compact_header() {
            (6., client_width - 6.)
        } else {
            self.page_edges_at(client_width)
        };
        ((left * self.scale) as i32, (right * self.scale) as i32)
    }
    pub(crate) fn bounds(&self) -> RECT {
        let (left, right) = self.page_pixel_edges(self.width);
        if self.compact_header() {
            return RECT {
                left,
                top: (48. * self.scale) as i32,
                right,
                bottom: ((self.height - 6.) * self.scale) as i32,
            };
        }
        if self.fullscreen_tab().is_some() {
            return RECT {
                left,
                top: 0,
                right,
                bottom: (self.height * self.scale).round() as i32,
            };
        }
        RECT {
            left,
            top: ((self.page_top() + self.top_line()) * self.scale) as i32,
            right,
            bottom: ((self.height - self.card_gap()) * self.scale) as i32,
        }
    }
    pub(crate) fn field_rect(&self) -> windows::Win32::Graphics::Direct2D::Common::D2D_RECT_F {
        if self.editing_address_line() {
            if let Some(line) = self.address_line() {
                return line;
            }
        }
        if self.workspace.on(workspace_settings::Item::FieldCentered) {
            let width = (self.width - 48.).clamp(80., 560.);
            let left = (self.width - width) / 2.;
            let top = (self.height * 0.3 - 25.).max(self.page_top() + 8.);
            return rect(left, top, left + width, top + 50.);
        }
        let width = 560f32.min(self.content_right() - self.left() - 48.);
        let left = self.left() + (self.content_right() - 8. - self.left() - width) / 2.;
        let top = self.page_top() + (self.height - self.page_top() - 8.) / 2. - 55.;
        rect(left, top, left + width, top + 50.)
    }
    pub(crate) fn tile_rects(&self) -> Vec<windows::Win32::Graphics::Direct2D::Common::D2D_RECT_F> {
        let r = self.field_rect();
        if !self.show_home_tiles {
            let width = ((r.right - r.left) - 24.).max(4.) / 4.;
            return (0..self.home_tiles.len().min(16))
                .map(|i| {
                    let x = r.left + (i % 4) as f32 * (width + 8.);
                    let y = r.bottom + 8. + (i / 4) as f32 * 58.;
                    rect(x, y, x + width, y + 50.)
                })
                .collect();
        }
        let count = self.home_tiles.len().min(12);
        let add = count < 12 && self.private_folder.is_none();
        let mut x = r.left;
        let mut y = r.bottom + 8.;
        (0..count + usize::from(add))
            .map(|i| {
                let width = self
                    .home_tiles
                    .get(i)
                    .map_or(52., |t| {
                        40. + unsafe { self.graphics.label_width(&t.title, 12.) }.min(140.)
                    })
                    .min(r.right - r.left);
                if x > r.left && x + width > r.right {
                    x = r.left;
                    y += 34.;
                }
                let tile = rect(x, y, x + width, y + 28.);
                x += width + 6.;
                tile
            })
            .collect()
    }
    pub(crate) unsafe fn layout_settings_search(&self) {
        self.settings_search.layout(
            self.settings_open,
            self.left() + 46.,
            self.page_top() + 62.,
            133.,
            self.scale,
            self.preferences.dark,
        );
    }
    pub(crate) unsafe fn layout(&self) {
        self.layout_viewport(false);
    }
    pub(super) unsafe fn layout_viewport(&self, animating_rows: bool) {
        self.layout_compact_button();
        self.layout_settings_search();
        let b = self.bounds();
        let width = (b.right - b.left).max(1);
        let height = (b.bottom - b.top).max(1);
        let _ = SetWindowPos(
            self.host,
            None,
            b.left,
            b.top,
            width,
            height,
            SWP_NOZORDER | SWP_NOACTIVATE,
        );
        // The host owns the clipping region; Windows deletes it after SetWindowRgn succeeds.
        let rounded = self.card_gap() > 0.;
        let diameter = if rounded {
            (20. * self.scale).round() as i32
        } else {
            0
        };
        let region = CreateRoundRectRgn(0, 0, width + 1, height + 1, diameter, diameter);
        self.clip_edge_column(region, b);
        let live = self.live_omnibox();
        let field = self.field_rect();
        if live {
            omnibox_veil::exclude_field(region, b, field, self.scale);
            omnibox_veil::show(self.veil, region, b, self.preferences.dark);
        } else {
            let _ = ShowWindow(self.veil, SW_HIDE);
        }
        if SetWindowRgn(self.host, Some(region), true) == 0 {
            let _ = DeleteObject(region.into());
        }
        let _ = ShowWindow(
            self.host,
            if self.workspace.cycle.visible
                || (self.field_open && !live && !self.editing_address_line())
                || self.settings_open
            {
                SW_HIDE
            } else {
                SW_SHOWNA
            },
        );
        let extension_panel = self.active_extension_panel().map(|p| p.id);
        let panel_visible =
            self.fullscreen_tab().is_none() && !self.settings_open && !self.field_open;
        self.layout_panel_edit(panel_visible);
        let panel_bounds = RECT {
            left: (self.panel_line_left() * self.scale) as i32,
            top: b.top + (32. * self.scale) as i32,
            right: (self.panel_right() * self.scale) as i32,
            bottom: b.bottom,
        };
        if let Some(ctrl) = self.side_panel.as_ref().and_then(|p| p.controller.as_ref()) {
            let _ = ctrl.SetBounds(panel_bounds);
            let _ = ctrl.SetIsVisible(panel_visible && extension_panel.is_none());
        }
        for panel in &self.extension_panels {
            if let Some(ctrl) = &panel.controller {
                let visible = panel_visible && extension_panel == Some(panel.id);
                if visible {
                    let _ = ctrl.SetBounds(panel_bounds);
                }
                let _ = ctrl.SetIsVisible(visible);
            }
        }
        for (i, t) in self.tabs.iter().enumerate() {
            if self.detached.as_ref().is_some_and(|d| d.id == t.id)
                || self.floating_video.as_ref().is_some_and(|p| p.id == t.id)
            {
                continue;
            }
            let pair = self.split.filter(|pair| {
                self.fullscreen_tab().is_none()
                    && self
                        .current()
                        .is_some_and(|active| pair.contains(&active.id))
            });
            let visible =
                !self.pinned_start && (i == self.active || pair.is_some_and(|p| p.contains(&t.id)));
            if visible {
                if let Err(e) = self.wake_tab(t) {
                    emit(self.hwnd, Event::Notice(e.to_string()));
                }
                t.rest.last_viewed.set(Some(t.rest.touched()));
            }
            // Background controllers get their current bounds upon selection. A
            // header animation only needs to resize the visible views.
            if animating_rows && !visible {
                continue;
            }
            if let Some(c) = &t.controller {
                let (left, right) = resize_snap::pane_edges(width, self.split_ratio, pair, t.id);
                let bounds = RECT {
                    left,
                    top: 0,
                    right,
                    bottom: height,
                };
                let _ = c.SetBounds(bounds);
                if !animating_rows {
                    let _ = c.SetIsVisible(visible);
                }
            }
        }
        if let Some(p) = &self.find {
            p.layout(self);
        }
        self.store_offer.layout(self);
        if let Some(editor) = &self.tile_editor {
            editor.layout(self);
        }
        self.split_capsule.layout(self);
        self.layout_peek();
        self.layout_dev_bar();
        let r = field;
        let _ = SetWindowPos(
            self.edit,
            None,
            ((r.left + if self.editing_address_line() { 8. } else { 22. }) * self.scale) as i32,
            ((r.top + if self.editing_address_line() { 3. } else { 14. }) * self.scale) as i32,
            ((r.right
                - r.left
                - if self.editing_address_line() {
                    16.
                } else {
                    44.
                })
                * self.scale) as i32,
            (24. * self.scale) as i32,
            SWP_NOACTIVATE,
        );
        self.site_search.layout(self);
        self.show_suggestions();
        self.update_button.layout(self);
        self.layout_wrap_button();
    }
    pub(crate) fn pins(&self) -> Vec<usize> {
        self.tabs
            .iter()
            .enumerate()
            .filter(|(_, t)| t.pinned && !self.listed(t))
            .map(|(i, _)| i)
            .collect()
    }
    pub(crate) fn rows_top(&self) -> f32 {
        self.pins_top()
            + (self.pins().len().div_ceil(self.pin_columns()) as f32) * (self.pin_size() + 4.)
    }
    pub(crate) fn strip_slots(&self, rows: &[Row], offset: usize) -> Vec<(Row, f32, f32)> {
        self.project_strip_slots(rows, offset, false)
    }
    pub(super) fn project_strip_slots(
        &self,
        rows: &[Row],
        offset: usize,
        incoming_pinned: bool,
    ) -> Vec<(Row, f32, f32)> {
        self.strip_layout(rows, offset, incoming_pinned)
            .slots
            .into_iter()
            .map(|s| (s.row, s.x, s.w))
            .collect()
    }
    pub(crate) fn capacity(&self) -> usize {
        if self.icon_column() {
            return ((self.height - self.rail_tabs_top() - 64. - self.space_stack_height()) / 36.)
                .floor()
                .max(1.) as usize;
        }
        if self.preferences.horizontal {
            self.strip_slots(&self.sidebar_rows(), self.tab_offset)
                .len()
                .max(1)
        } else {
            ((self.height - self.rows_top() - 85. - self.player_height()) / self.row_step())
                .floor()
                .max(1.) as usize
        }
    }
    pub(crate) fn reveal_active(&mut self) {
        if let Some(id) = self.current().map(|t| t.id) {
            self.workspace.selected(id);
        }
        let index = self
            .column_rows()
            .iter()
            .position(|r| *r == Row::Tab(self.active));
        if let Some(index) = index {
            if self.preferences.horizontal {
                let rows = self.column_rows();
                let candidate = self.strip_layout(&rows, self.tab_offset, false);
                if !candidate.overflow {
                    self.tab_offset = 0;
                } else if !candidate
                    .slots
                    .iter()
                    .any(|slot| slot.row == Row::Tab(self.active))
                {
                    let mut offset = index;
                    if index >= self.tab_offset {
                        while offset > self.tab_offset {
                            let more = self.strip_layout(&rows, offset - 1, false);
                            if !more.slots.iter().any(|s| s.row == Row::Tab(self.active)) {
                                break;
                            }
                            offset -= 1;
                        }
                    }
                    self.tab_offset = offset;
                }
            } else {
                let cap = self.capacity();
                if index < self.tab_offset {
                    self.tab_offset = index;
                }
                if index >= self.tab_offset + cap {
                    self.tab_offset = index + 1 - cap;
                }
            }
        }
    }
    pub(crate) fn hit(&self, x: f32, y: f32) -> i32 {
        if self.shows_update_action() {
            let r = self.update_action_rect();
            if (r.left..r.right).contains(&x) && (r.top..r.bottom).contains(&y) {
                return update_button::HIT;
            }
        }
        if let Some(id) = self.rail_control_at(x, y) {
            return id;
        }
        if (self.compact_header() || self.standalone_nav()) && (12. ..40.).contains(&y) && x >= 76.
        {
            if let Some((id, _)) = self.nav_controls().nth(((x - 76.) / 26.) as usize) {
                return id;
            }
        }
        if self.compact_header() {
            return window_button_at(x, y).unwrap_or(-1);
        }
        if self.workspace.cycle.visible {
            return self
                .cycle_cards()
                .into_iter()
                .find(|(_, r)| x >= r.left && x < r.right && y >= r.top && y < r.bottom)
                .map_or(-1, |(i, _)| 19000 + i as i32);
        }
        if let Some(id) = self.player_hit(x, y) {
            return id;
        }
        if let Some((id, _)) = self
            .theme_swatches()
            .into_iter()
            .find(|(_, r)| x >= r.left && x < r.right && y >= r.top && y < r.bottom)
        {
            return id;
        }
        if let Some(id) = self.chrome_line_hit(x, y) {
            return id;
        }
        if self.home_grid_open() {
            if let Some((i, area)) = self
                .tile_rects()
                .into_iter()
                .enumerate()
                .find(|(_, r)| x >= r.left && x < r.right && y >= r.top && y < r.bottom)
            {
                if self.show_home_tiles
                    && self.private_folder.is_none()
                    && i < self.home_tiles.len()
                    && self.pressed < 0
                    && x >= area.right - 16.
                    && (self.hover == 7000 + i as i32 || self.hover == 7100 + i as i32)
                {
                    return 7100 + i as i32;
                }
                return 7000 + i as i32;
            }
        }
        if self.field_open {
            if let Some(s) = &self.switcher {
                let r = self.field_rect();
                if x >= r.left && x < r.right && y >= r.bottom + 4. {
                    let row = ((y - r.bottom - 4.) / 38.).floor() as usize;
                    if row < 5 {
                        if let Some(&i) =
                            self.switcher_rows().get(s.selected.saturating_sub(4) + row)
                        {
                            return 6000 + i as i32;
                        }
                    }
                }
            }
        }
        let lights_y = if self.preferences.horizontal && self.visual.on(Visual::Compact) {
            y + 8.
        } else {
            y
        };
        let lights_x = x - self.column_origin();
        if let Some(id) = (!self.stacked_rail())
            .then(|| window_button_at(lights_x, lights_y))
            .flatten()
        {
            return id;
        }
        if self.panel_title().is_some()
            && !self.field_open
            && !self.settings_open
            && x >= self.panel_line_left()
            && x < self.panel_right()
            && y >= self.page_top()
            && y < self.page_top() + 32.
        {
            if x > (self.panel_right() + 8.) - 38. {
                return 6;
            }
            if self.panel_site_url().is_some() {
                let left = self.panel_line_left();
                if x < left {
                    return 0;
                }
                if x < left + 25. {
                    return panel_line::BACK;
                }
                if x < left + 49. {
                    return panel_line::FORWARD;
                }
                if x < left + 73. {
                    return panel_line::RELOAD;
                }
                if x > (self.panel_right() + 8.) - 66. {
                    return panel_line::TO_TAB;
                }
                for (id, left) in self.panel_assistant_buttons() {
                    if (left..left + 24.).contains(&x) {
                        return id;
                    }
                }
                return panel_line::ADDRESS;
            }
        }
        if self.settings_open && x > self.left() && x < self.content_right() - self.card_gap() {
            let y = y - (self.page_top() - 8.);
            let start = self.left() + 20.;
            if (start - 5. ..start + 168.).contains(&x) && (65. ..93.).contains(&y) {
                return 26;
            }
            if x < start + 170. {
                if let Some(row) = (0..Page::RAIL.len())
                    .find(|i| (Page::row_y(*i)..Page::row_y(*i) + 30.).contains(&y))
                {
                    return 3000 + row as i32;
                }
            }
            if self.content_right() - self.left() > 500.
                && self
                    .settings_preview_button()
                    .contains(x, y + self.page_top() - 8.)
            {
                return 9821;
            }
            if self
                .settings_action_button()
                .contains(x, y + self.page_top() - 8.)
            {
                return 25;
            }
            if x > self.content_right() - 48. && y < 48. {
                return 2;
            }
            if self.settings_search.active() {
                let slice = self.search_slice();
                return self
                    .settings_card()
                    .hit(x, y + self.page_top() - 8., slice.len())
                    .map_or(-1, |row| 8000 + (slice.start + row) as i32);
            }
            let card = self.settings_card();
            if let Some(row) = card.hit(x, y + self.page_top() - 8., self.settings_slice().len()) {
                let start = self.settings_slice().start;
                return self
                    .choice_hit(&card, start, row, x, y + self.page_top() - 8.)
                    .unwrap_or(4000 + (start + row) as i32);
            }
            return -1;
        }
        let screen_x = x;
        let x = x - self.column_origin();
        let y = if self.preferences.horizontal
            && self.visual.on(Visual::Compact)
            && y < self.base_page_top()
        {
            y + 8.
        } else {
            y
        };
        if self.visual.on(Visual::SidebarButton)
            && !self.preferences.horizontal
            && (11. ..39.).contains(&y)
            && (self.extension_button_x() + 30. ..self.extension_button_x() + 54.).contains(&x)
        {
            return 28;
        }
        if self.preferences.horizontal
            && (12. ..40.).contains(&y)
            && x >= self.horizontal_nav_start()
        {
            if let Some((id, _)) = self
                .nav_controls()
                .nth(((x - self.horizontal_nav_start()) / 26.) as usize)
            {
                return id;
            }
        }
        if self.preferences.horizontal && (12. ..40.).contains(&y) {
            if let Some((id, _, _)) = self
                .strip_buttons()
                .find(|(_, _, left)| (*left..*left + 26.).contains(&x))
            {
                return id;
            }
        }
        if !self.preferences.horizontal
            && !self.stacked_rail()
            && !self.expanded_column()
            && !self.page_toolbar()
            && self.visual.on(Visual::Extensions)
            && (12. ..40.).contains(&y)
            && (self.extension_button_x()..self.extension_button_x() + 30.).contains(&x)
        {
            return 24;
        }
        if self.expanded_column() {
            if !self.page_toolbar()
                && (12. ..40.).contains(&y)
                && (self.nav_start()
                    ..self.nav_start() + self.nav_controls().count() as f32 * self.nav_width())
                    .contains(&x)
            {
                return self
                    .nav_controls()
                    .nth(((x - self.nav_start()) / self.nav_width()) as usize)
                    .map_or(-1, |(id, _)| id);
            }
            if (10. ..self.side_width() - 10.).contains(&x) {
                for (n, i) in self.pins().iter().enumerate() {
                    let left = 10. + (n % self.pin_columns()) as f32 * (self.pin_size() + 4.);
                    let top =
                        self.pins_top() + (n / self.pin_columns()) as f32 * (self.pin_size() + 4.);
                    if x >= left
                        && x < left + self.pin_size()
                        && y >= top
                        && y < top + self.pin_size()
                    {
                        return 1000 + *i as i32;
                    }
                }
                let top = self.rows_top();
                let loose = self.sidebar_rows();
                let shown = loose
                    .len()
                    .saturating_sub(self.tab_offset)
                    .min(self.capacity());
                if y >= top && y < top + shown as f32 * self.row_step() {
                    let row = ((y - top) / self.row_step()) as usize;
                    let i = match loose[self.tab_offset + row] {
                        Row::Tab(i) => i,
                        Row::Group(i) => return 5000 + i as i32,
                        Row::KeepLine => {
                            return if self.has_loose_pages() && x >= self.side_width() - 60. {
                                64
                            } else {
                                65
                            }
                        }
                        Row::Folder(i) => return 20000 + i as i32,
                    };
                    return if x > self.side_width() - 34. {
                        2000 + i as i32
                    } else {
                        1000 + i as i32
                    };
                }
                if y >= top + shown as f32 * self.row_step() + 2.
                    && y < top + shown as f32 * self.row_step() + 32.
                {
                    return 1;
                }
                if y > self.height - 44. {
                    let col = ((x - 10.) / self.foot_width()).floor() as usize;
                    return self.footer_controls().nth(col).map_or(-1, |(id, _)| id);
                }
            }
        } else {
            if !self.stacked_rail() && x > self.width - 40. && y < 44. {
                return 2;
            }
            if self.preferences.horizontal && y < 40. + self.strip_wrap.extra {
                let layout = self.strip_layout(&self.sidebar_rows(), self.tab_offset, false);
                if layout.overflow
                    && (layout.toggle_x..layout.toggle_x + 26.).contains(&x)
                    && (12. ..40.).contains(&y)
                {
                    return tab_strip::HIT;
                }
                for slot in &layout.slots {
                    if !(slot.x..slot.x + slot.w).contains(&x)
                        || !(slot.y..slot.y + 28.).contains(&y)
                    {
                        continue;
                    }
                    let i = match slot.row {
                        Row::Tab(i) => i,
                        Row::Group(i) => return 5000 + i as i32,
                        Row::KeepLine => return 64,
                        Row::Folder(i) => return 20000 + i as i32,
                    };
                    return if !self.tabs[i].pinned && slot.w >= 62. && x > slot.x + slot.w - 23. {
                        2000 + i as i32
                    } else {
                        1000 + i as i32
                    };
                }
                let (x0, y0) = layout.add;
                if (x0..x0 + 32.).contains(&x) && (y0..y0 + 28.).contains(&y) {
                    return 1;
                }
            }
        }
        if self.field_open {
            let r = self.field_rect();
            if screen_x >= r.left && screen_x < r.right && y >= r.top && y < r.bottom {
                return 23;
            }
        }
        -1
    }
    pub(crate) unsafe fn change_form_setting(&mut self, password: bool) -> Result<()> {
        if !password {
            return self.choose_contact_fill();
        }
        let next = !self.preferences.save_passwords;
        let settings = self
            .pages()
            .filter_map(|tab| tab.web.as_ref())
            .map(|web| web.Settings()?.cast::<ICoreWebView2Settings4>())
            .collect::<Result<Vec<_>>>()?;
        for view in settings {
            view.SetIsPasswordAutosaveEnabled(next)?;
        }
        self.preferences.save_passwords = next;
        self.invalidate();
        Ok(())
    }
    pub(crate) unsafe fn click(&mut self, x: f32, y: f32) -> Result<()> {
        self.click_with_modifiers(
            x,
            y,
            GetKeyState(VK_CONTROL.0 as i32) < 0,
            GetKeyState(VK_SHIFT.0 as i32) < 0,
        )
    }

    pub(crate) unsafe fn click_with_modifiers(
        &mut self,
        x: f32,
        y: f32,
        ctrl: bool,
        shift: bool,
    ) -> Result<()> {
        self.dismiss_footer();
        if self.workspace.cycle.visible {
            return self.click_cycle(x, y);
        }
        let action = match self.hit(x, y) {
            update_button::HIT => return update_button::activate(self, false),
            tab_strip::HIT => return self.toggle_strip_wrap(),
            id @ 9300..=9308 => {
                self.select_home_background((id - 9300) as usize)?;
                None
            }
            media_chrome::PLAY | media_chrome::VISIT | media_chrome::DISMISS => {
                if let Some((id, control)) = self.player_target(x, y) {
                    self.player_action(id, control)?;
                }
                None
            }
            id @ extensions::FIRST_PIN..=extensions::LAST_PIN => {
                self.open_extension_popup((id - extensions::FIRST_PIN) as usize)?;
                None
            }
            chrome_lines::ADDRESS => Some(Action::AddressLine),
            chrome_lines::SITE => {
                self.site_card(x, y)?;
                None
            }
            chrome_lines::MORE => self.chrome_bookmark_action(
                None,
                self.bookmark_cells()
                    .iter()
                    .filter(|(id, _)| *id >= chrome_lines::FIRST_MARK)
                    .count(),
                x,
                y,
            )?,
            id @ chrome_lines::FIRST_MARK..=9227 => self.chrome_bookmark_action(
                Some((id - chrome_lines::FIRST_MARK) as usize),
                0,
                x,
                y,
            )?,
            id @ 8000..9000 => {
                let index = (id - 8000) as usize;
                let Some(setting) = self.settings_search.hits.get(index).copied() else {
                    return Ok(());
                };
                let target = setting.page.controls()[setting.row];
                if self.search_switch_contains(index, x, y)
                    && matches!(target.value(self), components::Value::Toggle(_))
                {
                    target.activate(self, x, y)?;
                    self.invalidate();
                } else {
                    self.choose_setting_hit(index)?;
                }
                None
            }
            n @ 7100..7112 => {
                self.remove_home_tile((n - 7100) as usize)?;
                None
            }
            n @ 7000..7016 => {
                let i = (n - 7000) as usize;
                if let Some(tile) = self.home_tiles.get(i) {
                    Some(Action::Navigate(tile.url.clone()))
                } else {
                    self.open_tile_editor(None)?;
                    None
                }
            }
            n @ 6000..6032 => {
                self.switcher = None;
                Some(Action::Select((n - 6000) as usize))
            }
            26 => {
                self.focus_settings_search(false);
                None
            }
            25 => {
                self.settings_actions(x, y)?;
                None
            }
            28 => Some(Action::Fold),
            27 => {
                self.space_menu(x, y, true)?;
                None
            }
            64 => {
                self.clear_loose_pages()?;
                None
            }
            24 if self.expanded_column() && y > self.height - 44. => {
                self.open_settings_page(Page::Extensions)?;
                None
            }
            24 => Some(Action::ExtensionActions),
            1 => Some(Action::New(navigation::HOME.into())),
            2 => Some(Action::Settings),
            3 => Some(Action::New(library::BOOK.into())),
            4 => Some(Action::New(library::HIST.into())),
            5 => Some(Action::Downloads),
            10 => {
                let _ = ShowWindow(self.hwnd, SW_MINIMIZE);
                None
            }
            11 => {
                let _ = ShowWindow(
                    self.hwnd,
                    if IsZoomed(self.hwnd).as_bool() {
                        SW_RESTORE
                    } else {
                        SW_MAXIMIZE
                    },
                );
                None
            }
            12 => {
                let _ = PostMessageW(Some(self.hwnd), WM_CLOSE, WPARAM(0), LPARAM(0));
                None
            }
            7 => {
                self.space_menu(x, y, false)?;
                None
            }
            n @ 12000..18000 => {
                if let Some(button) = self.workspace.shelves.spaces.get((n - 12000) as usize) {
                    if button.id == self.spaces.id {
                        self.space_menu(x, y, false)?;
                    } else {
                        self.open_profile_space(button.id)?;
                    }
                }
                None
            }
            n if n >= 20000 => {
                self.fold_pin_folder((n - 20000) as usize);
                None
            }
            n @ 5000..6000 => {
                if let Some(name) = self.tabs[(n - 5000) as usize].group.as_ref() {
                    if !self.spaces.folded.remove(name) {
                        self.spaces.folded.insert(name.clone());
                    }
                }
                self.invalidate();
                None
            }
            panel_line::BACK..=panel_line::TO_TAB => {
                self.panel_line_command(self.hit(x, y))?;
                None
            }
            id @ footer_menu::FIRST..=footer_menu::LAST => {
                self.show_assistant(
                    side_panel::ASSISTANTS[(id - footer_menu::FIRST) as usize]
                        .url
                        .into(),
                )?;
                None
            }
            6 => Some(Action::Panel),
            20 => Some(Action::Back),
            21 => Some(Action::Forward),
            22 => Some(Action::Reload),
            23 if self.new_tab_draft() => {
                let _ = SetFocus(Some(self.edit));
                None
            }
            23 => Some(Action::Address),
            row if (3000..3000 + Page::RAIL.len() as i32).contains(&row) => {
                self.open_settings_page(Page::RAIL[(row - 3000) as usize])?;
                self.settings_focus = row;
                None
            }
            id @ settings_choices::FIRST..=settings_choices::LAST => {
                self.apply_window_choice(id)?;
                None
            }
            n @ 4000..5000 => {
                if let Some(setting) = self.visible_settings().get((n - 4000) as usize) {
                    setting.activate(self, x, y)?;
                }
                None
            }
            n if (2000..3000).contains(&n) => {
                if let Some(t) = self.tabs.get((n - 2000) as usize) {
                    self.close_tab(t.id)?;
                }
                None
            }
            n if (1000..2000).contains(&n) => {
                let index = (n - 1000) as usize;
                let pinned = self.tabs[index].pinned;
                if ctrl
                    && (!pinned
                        || self.workspace.on(workspace_settings::Item::PinRows)
                            && (!self.workspace.on(workspace_settings::Item::PinOpensTab) || shift))
                {
                    self.selected_tabs
                        .retain(|id| self.tabs.iter().any(|t| t.id == *id && t.pinned == pinned));
                    let id = self.tabs[index].id;
                    if self.selected_tabs.is_empty() {
                        if let Some(active) =
                            self.current().filter(|t| t.pinned == pinned && t.id != id)
                        {
                            self.selected_tabs.insert(active.id);
                        }
                    }
                    if !self.selected_tabs.remove(&id) {
                        self.selected_tabs.insert(id);
                    }
                    self.invalidate();
                    return Ok(());
                }
                self.selected_tabs.clear();
                if self.workspace.on(workspace_settings::Item::PinOpensTab)
                    && ctrl
                    && self.tabs.get(index).is_some_and(|t| t.pinned)
                {
                    return self.open_pin_copy(index);
                }
                if x < 40. && self.listed(&self.tabs[index]) && !self.preferences.horizontal {
                    self.action(Action::Select(index))?;
                    return self.pin_home(index);
                }
                if index == self.active
                    && !self.field_open
                    && !self.settings_open
                    && (self.workspace.on(workspace_settings::Item::KeepName)
                        || self.workspace.on(workspace_settings::Item::RenameTab))
                {
                    return Ok(());
                }
                if (n - 1000) as usize == self.active
                    && !self.settings_open
                    && !self.field_open
                    && self.current_site_rule().is_some()
                {
                    self.site_card(x, y)?;
                    return Ok(());
                }
                self.field_open = false;
                let _ = ShowWindow(self.edit, SW_HIDE);
                self.settings_open = false;
                Some(Action::Select((n - 1000) as usize))
            }
            _ => {
                if self.field_open {
                    Some(Action::BlurEdit)
                } else {
                    None
                }
            }
        };
        if let Some(action) = action {
            self.action(action)?;
        }
        Ok(())
    }
    pub(crate) unsafe fn paint(&self) -> Result<()> {
        self.begin_tab_paint();
        if !self.liquid_selection() {
            self.effects.lens.clear();
        }
        let g = &self.graphics;
        let w = self.content_right();
        let h = self.height;
        let colors = native_bubbles::palette();
        let rgb = native_bubbles::rgb;
        let ground = rgb(colors.background);
        let ink = rgb(colors.text);
        let muted = rgb(colors.secondary);
        let wash = rgb(colors.edit);
        let frame = if colors.high_contrast {
            ground
        } else {
            native_bubbles::blend(
                ground,
                if self.preferences.dark { 0 } else { 0xffffff },
                0.34,
            )
        };
        let hairline = if colors.high_contrast {
            ink
        } else {
            native_bubbles::blend(ground, rgb(colors.border), 0.32)
        };
        let loading_line = |tab: &Tab, left: f32, right: f32, bottom: f32| {
            if let Some((width, opacity)) = tab.progress.line(self.chrome_motion()) {
                g.panel(
                    rect(left, bottom - 2., left + (right - left) * width, bottom),
                    1.,
                    rgb(colors.accent().0),
                    opacity,
                );
            }
        };
        let glass =
            self.presentation.is_none() && self.preferences.material != 2 && self.glass_available;
        g.begin(self.scale, !glass);
        let room = rect(0., 0., self.width, h);
        if !glass {
            g.panel(room, 0., frame, 1.);
        }
        let intensity = if glass {
            0.31 * (1. - self.preferences.glass_clear as f32 / 4.)
        } else if self.preferences.dark {
            0.11
        } else {
            0.07
        };
        let space_colour = if self.workspace.on(workspace_settings::Item::Spaces) {
            self.spaces.colour
        } else {
            0
        };
        if let Some((_, tint)) = spaces::COLOURS.get(space_colour) {
            if glass || space_colour != 0 {
                g.panel(
                    room,
                    0.,
                    if space_colour == 0 { frame } else { *tint },
                    intensity,
                );
            }
        } else {
            let (_, stops) = &spaces::GRADIENTS[space_colour - spaces::COLOURS.len()];
            g.wash(room, stops, 135., intensity, 0.)?;
        }
        if glass {
            if self.preferences.glass_style == preferences::GlassStyle::Liquid {
                // The composed desktop supplies the blur. Light rolls off at the two boundaries of the pane.
                g.liquid_frame(room, self.scale, self.preferences.dark);
            }
            g.grain(room, self.preferences.glass_grain);
        }
        if self.compact_header() {
            self.paint_window_buttons();
            for (n, (id, icon)) in self.nav_controls().enumerate() {
                let x = 76. + 26. * n as f32;
                components::Palette::new(self.preferences.dark).surface(
                    g,
                    rect(x, 12., x + 26., 40.),
                    components::SMALL_RADIUS,
                    self.control_state(id),
                );
                g.icon(icon, x + 13., 26., 14., muted);
            }
            if let Some(tab) = self.current() {
                let site = shield::host(&tab.url).unwrap_or_default();
                g.text(
                    &site,
                    rect(
                        84. + self.navigation_slots() as f32 * 26.,
                        8.,
                        self.width - 138.,
                        43.,
                    ),
                    13.,
                    ink,
                );
                loading_line(tab, 6., self.width - 6., 48.);
            }
            self.update_button.paint(self);
            return g.end();
        }
        g.panel(
            rect(
                self.left(),
                self.page_top(),
                w - self.card_gap(),
                h - self.card_gap(),
            ),
            if self.card_gap() > 0. { 10. } else { 0. },
            ground,
            1.,
        );
        if self.top_line() > 0. {
            if let Some(t) = self.current() {
                loading_line(
                    t,
                    self.page_edges().0,
                    self.page_edges().1,
                    self.page_top() + 2.,
                );
            }
        }
        if self.field_open
            && self.current().is_some_and(|t| t.url == navigation::HOME)
            && self.preferences.background != 0
        {
            let area = rect(
                self.left(),
                self.page_top(),
                w - self.card_gap(),
                h - self.card_gap(),
            );
            if self.preferences.background == home::IMAGE {
                if let Some(picture) = &self.wallpaper {
                    g.cover(&picture.bitmap, area);
                }
            } else {
                g.gradient(area, self.visual.background(self.preferences.background))?;
            }
            let alpha = 1. - self.visual.number(Visual::Intensity).clamp(0, 100) as f32 / 100.;
            if alpha > 0. {
                g.panel(
                    area,
                    if self.card_gap() > 0. { 10. } else { 0. },
                    ground,
                    alpha,
                );
            }
        }
        if let Some(title) = self
            .panel_title()
            .filter(|_| !self.settings_open && !self.field_open)
        {
            let left = self.panel_line_left();
            let w = self.panel_right() + 8.;
            let top = self.page_top();
            g.panel(rect(left, top, w - 8., top + 32.), 6., wash, 1.);
            let panel_button = |id, x, end| {
                components::Palette::new(self.preferences.dark).surface(
                    g,
                    rect(x, top + 2., end, top + 30.),
                    6.,
                    self.control_state(id),
                )
            };
            panel_button(6, w - 38., w - 8.);
            if let Some(url) = self.panel_site_url() {
                let host = shield::host(url).unwrap_or_default();
                let host = host.strip_prefix("www.").unwrap_or(&host);
                let label = if url.starts_with("http://") {
                    format!("{host} (not secure)")
                } else {
                    host.to_owned()
                };
                let mut address_end = w - 66.;
                for (id, x) in self.panel_assistant_buttons() {
                    address_end = address_end.min(x);
                    panel_button(id, x, x + 24.);
                    g.provider_icon(
                        (id - footer_menu::FIRST) as usize,
                        x + 12.,
                        top + 16.,
                        16.,
                        ink,
                    );
                }
                panel_button(panel_line::ADDRESS, left + 73., address_end);
                panel_button(panel_line::TO_TAB, w - 66., w - 38.);
                for (offset, icon, id) in [
                    (13., Icon::Back, panel_line::BACK),
                    (37., Icon::Forward, panel_line::FORWARD),
                    (61., Icon::Reload, panel_line::RELOAD),
                ] {
                    panel_button(id, left + offset - 11., left + offset + 11.);
                    g.icon(icon, left + offset, top + 16., 13., muted);
                }
                g.text(
                    &label,
                    rect(left + 77., top, address_end, top + 32.),
                    12.,
                    ink,
                );
                g.text("↗", rect(w - 58., top, w - 38., top + 32.), 15., ink);
            } else {
                g.text(title, rect(left + 10., top, w - 45., top + 32.), 12., ink);
            }
            g.icon(Icon::Close, w - 23., top + 16., 12., muted);
        }
        let origin = self.column_origin();
        if origin != 0. {
            g.context
                .SetTransform(&windows_numerics::Matrix3x2::translation(origin, 0.));
        }
        let compact = self.preferences.horizontal && self.visual.on(Visual::Compact);
        if compact {
            g.context
                .SetTransform(&windows_numerics::Matrix3x2::translation(0., -8.));
        }
        let action_x = self.extension_button_x();
        let palette = components::Palette::new(self.preferences.dark);
        if self.preferences.horizontal || self.standalone_nav() {
            let start = if self.preferences.horizontal {
                self.horizontal_nav_start()
            } else {
                76.
            };
            for (n, (id, icon)) in self.nav_controls().enumerate() {
                let x = start + 26. * n as f32;
                palette.surface(
                    g,
                    rect(x, 12., x + 26., 40.),
                    components::SMALL_RADIUS,
                    self.control_state(id),
                );
                g.icon(icon, x + 13., 26., 14., muted);
            }
        }
        if self.visual.on(Visual::SidebarButton) && !self.preferences.horizontal {
            let x = action_x + 30.;
            palette.surface(
                g,
                rect(x, 11., x + 24., 39.),
                components::SMALL_RADIUS,
                self.control_state(28),
            );
            g.icon(Icon::Sidebar, x + 12., 25., 14., muted);
        }
        if self.preferences.horizontal {
            for (id, icon, x) in self.strip_buttons() {
                palette.surface(
                    g,
                    rect(x, 12., x + 26., 40.),
                    components::SMALL_RADIUS,
                    self.control_state(id),
                );
                self.paint_extension_or_icon(id, icon, x + 13., 26., 14., muted);
            }
        } else if !self.stacked_rail()
            && !self.expanded_column()
            && !self.page_toolbar()
            && self.visual.on(Visual::Extensions)
        {
            palette.surface(
                g,
                rect(action_x, 12., action_x + 29., 40.),
                components::SMALL_RADIUS,
                self.control_state(24),
            );
            g.icon(Icon::Puzzle, action_x + 14.5, 26., 15., muted);
        }
        self.paint_window_buttons();
        let shift = self.column_paint_shift();
        if let Some(x) = shift {
            g.context
                .SetTransform(&windows_numerics::Matrix3x2::translation(
                    if self.right_column() {
                        origin - x
                    } else {
                        origin + x
                    },
                    0.,
                ));
        }
        if self.expanded_column() || shift.is_some() {
            for (n, (id, icon)) in self.nav_controls().enumerate() {
                if self.page_toolbar() {
                    break;
                }
                let x = self.nav_start() + n as f32 * self.nav_width();
                palette.surface(
                    g,
                    rect(x, 12., x + self.nav_width(), 40.),
                    components::SMALL_RADIUS,
                    self.control_state(id),
                );
                g.icon(icon, x + self.nav_width() / 2., 26., 14., muted);
            }
            let pins = self.pins();
            let lifted_pin = self
                .lifted_tab()
                .and_then(|id| pins.iter().position(|i| self.tabs[*i].id == id));
            let ordered = pins
                .iter()
                .enumerate()
                .filter(|(n, _)| Some(*n) != lifted_pin)
                .chain(lifted_pin.map(|n| (n, &pins[n])));
            for (n, i) in ordered {
                if self.tab_in_drag_card(Row::Tab(*i)) {
                    continue;
                }
                let x = 10. + (n % self.pin_columns()) as f32 * (self.pin_size() + 4.);
                let y = self.pins_top() + (n / self.pin_columns()) as f32 * (self.pin_size() + 4.);
                let (x, y) = self.pin_drag_position(*i, n, x, y);
                let square = self.pin_size();
                let inset = (square - 16.) / 2.;
                let transform = if self.tab_drag.is_none() {
                    self.tab_paint_transform(self.tabs[*i].id, rect(x, y, x + square, y + square))
                } else {
                    None
                };
                let live = *i == self.active && !self.new_tab_draft() && !self.pinned_start;
                let hot = self.hover == 1000 + *i as i32;
                self.paint_drag_surface(
                    Row::Tab(*i),
                    rect(x, y, x + square, y + square),
                    9.,
                    wash,
                    muted,
                );
                let alpha = match (self.preferences.dark, live, hot) {
                    (true, true, _) => 0.1243,
                    (false, true, _) => 0.0995,
                    (true, false, true) => 0.0865,
                    (false, false, true) => 0.0628,
                    (true, false, false) => 0.0432,
                    (false, false, false) => 0.0314,
                };
                g.panel(
                    rect(x, y, x + square, y + square),
                    9.,
                    if self.preferences.dark { 0xffffff } else { 0 },
                    alpha,
                );
                palette.surface(
                    g,
                    rect(x, y, x + square, y + square),
                    9.,
                    self.control_state(1000 + *i as i32),
                );
                self.paint_reading_position(
                    &self.tabs[*i],
                    rect(x, y, x + square, y + square),
                    9.,
                    ink,
                );
                loading_line(&self.tabs[*i], x + 4., x + square - 4., y + square - 1.);
                if let Some(number) = self.tab_number(*i) {
                    g.monogram(&number, rect(x, y, x + square, y + square), 13., ink);
                } else if self.tabs[*i].progress.loading() {
                    g.loading_ring(
                        self.tabs[*i].id,
                        x + square / 2.,
                        y + square / 2.,
                        11.,
                        muted,
                        self.chrome_motion(),
                    );
                } else if let Some(icon) = self.tabs[*i]
                    .icon
                    .for_pixels(16. * self.scale)
                    .filter(|_| !self.preferences.tab_letters)
                {
                    g.favicon(
                        icon,
                        rect(x + inset, y + inset, x + inset + 16., y + inset + 16.),
                        1.,
                    );
                } else {
                    let mark = self.tabs[*i].monogram();
                    g.monogram(
                        &mark,
                        rect(x, y, x + square, y + square),
                        12.,
                        if *i == self.active { ink } else { muted },
                    );
                }
                if let Some(count) = self.tabs[*i]
                    .web
                    .as_ref()
                    .filter(|_| self.visual.on(Visual::PinCounts) && !self.tabs[*i].rest.asleep())
                    .and_then(|_| glance::leading_count(&self.tabs[*i].document_title))
                {
                    let width = (g.label_width(&count, 8.) + 5.).max(12.);
                    let cx = x + inset + 18.;
                    let cy = y + inset - 2.;
                    let badge = rect(cx - width / 2., cy - 6., cx + width / 2., cy + 6.);
                    g.panel(badge, 6., 0xed3d36, 1.);
                    g.monogram(&count, badge, 8., 0xffffff);
                }
                if let Some(prior) = transform {
                    g.context.SetTransform(&prior);
                }
            }
            let top = self.rows_top();
            let mut loose = self.sidebar_rows();
            self.preview_drag_rows(&mut loose);
            let lens = loose
                .iter()
                .skip(self.tab_offset)
                .take(self.capacity())
                .position(|i| *i == Row::Tab(self.active))
                .map(|row| {
                    let y = self
                        .drag_position(Row::Tab(self.active), top + row as f32 * self.row_step());
                    let height = self.row_step() - 2.;
                    let (offset, extent, stretch) =
                        if self.lifted_tab().is_some() || self.incoming.is_some() {
                            (0., 0., 0.)
                        } else {
                            self.lens_sample(y + height / 2., height)
                        };
                    let center = y + offset + height / 2.;
                    let half = (height + extent).max(0.) * (1. + stretch) / 2.;
                    let bottom = top + self.capacity() as f32 * self.row_step();
                    let inset = (self.side_width() - 20.) * stretch * 0.3;
                    (
                        rect(
                            10. + inset,
                            (center - half).max(top),
                            self.side_width() - 10. - inset,
                            (center + half).min(bottom),
                        ),
                        stretch,
                    )
                })
                .filter(|(area, _)| area.bottom > area.top && !self.new_tab_draft());
            if lens.is_none() {
                self.effects.lens.clear();
            }
            if let Some((area, _)) = lens {
                g.tab_ground(area, self.preferences.dark, true, self.liquid_selection());
            }
            let visible = loose
                .iter()
                .skip(self.tab_offset)
                .take(self.capacity())
                .enumerate();
            let shown = visible.len();
            let lifted = self.lifted_tab();
            if lifted.is_some() {
                g.context.PushAxisAlignedClip(
                    &rect(
                        0.,
                        top,
                        self.side_width(),
                        top + shown as f32 * self.row_step(),
                    ),
                    D2D1_ANTIALIAS_MODE_ALIASED,
                );
            }
            let is_lifted = |row: Row| lifted.is_some() && self.lifted_row(row);
            for (row, i) in visible
                .clone()
                .filter(|(_, r)| !is_lifted(**r))
                .chain(visible.filter(|(_, r)| is_lifted(**r)))
            {
                if self.tab_in_drag_card(*i) {
                    continue;
                }
                let y = self.drag_position(*i, top + row as f32 * self.row_step());
                let i = match i {
                    Row::KeepLine => {
                        let hovered = matches!(self.hover, 64 | 65) && self.has_loose_pages();
                        let cy = y + self.row_step() / 2.;
                        g.panel(
                            rect(
                                18.,
                                cy,
                                self.side_width() - if hovered { 60. } else { 18. },
                                cy + 1.,
                            ),
                            0.,
                            ink,
                            0.18,
                        );
                        if hovered {
                            g.trailing(
                                "Clear",
                                rect(
                                    self.side_width() - 57.,
                                    y,
                                    self.side_width() - 18.,
                                    y + self.row_step(),
                                ),
                                11.,
                                muted,
                            );
                        }
                        continue;
                    }
                    Row::Tab(i) => i,
                    Row::Folder(i) => {
                        palette.surface(
                            g,
                            rect(10., y, self.side_width() - 10., y + self.row_step() - 2.),
                            9.,
                            self.control_state(20000 + *i as i32),
                        );
                        let (label, folded) = self.folder_label(*i);
                        let indent = self.folder_indent(*i);
                        g.icon(
                            if folded {
                                Icon::Forward
                            } else {
                                Icon::Disclosure
                            },
                            26. + indent,
                            y + (self.row_step() - 2.) / 2.,
                            10.,
                            muted,
                        );
                        g.icon(
                            Icon::Folder,
                            43. + indent,
                            y + (self.row_step() - 2.) / 2.,
                            14.,
                            muted,
                        );
                        g.text(
                            label,
                            rect(
                                56. + indent,
                                y,
                                self.side_width() - 20.,
                                y + self.row_step() - 2.,
                            ),
                            12.5,
                            ink,
                        );
                        continue;
                    }
                    Row::Group(i) => {
                        palette.surface(
                            g,
                            rect(10., y, self.side_width() - 10., y + self.row_step() - 2.),
                            9.,
                            self.control_state(5000 + *i as i32),
                        );
                        let name = self.tabs[*i].group.as_deref().unwrap_or("");
                        let disclosure = if self.spaces.folded.contains(name) {
                            Icon::Forward
                        } else {
                            Icon::Disclosure
                        };
                        g.icon(disclosure, 26., y + (self.row_step() - 2.) / 2., 10., muted);
                        g.text(
                            name,
                            rect(39., y, self.side_width() - 20., y + self.row_step() - 2.),
                            if self.visual.on(Visual::Roomy) {
                                14.
                            } else {
                                12.5
                            },
                            ink,
                        );
                        continue;
                    }
                };
                let t = &self.tabs[*i];
                let indent = self.pin_indent(*i);
                let icon_y = y + (self.row_step() - 30.) / 2.;
                let prior_transform = self.tab_paint_transform(
                    t.id,
                    rect(10., y, self.side_width() - 10., y + self.row_step() - 2.),
                );
                let selected = *i == self.active && !self.new_tab_draft() && !self.pinned_start;
                let id = if self.hover == 2000 + *i as i32 {
                    2000
                } else {
                    1000
                } + *i as i32;
                palette.surface(
                    g,
                    rect(10., y, self.side_width() - 10., y + self.row_step() - 2.),
                    9.,
                    self.control_state(id),
                );
                self.paint_drag_surface(
                    Row::Tab(*i),
                    rect(10., y, self.side_width() - 10., y + self.row_step() - 2.),
                    9.,
                    wash,
                    muted,
                );
                self.paint_reading_position(
                    t,
                    rect(10., y, self.side_width() - 10., y + self.row_step() - 2.),
                    9.,
                    ink,
                );
                loading_line(t, 16., self.side_width() - 16., y + self.row_step() - 3.);
                let mark = t.monogram();
                if let Some(number) = self.tab_number(*i) {
                    g.monogram(
                        &number,
                        rect(21. + indent, icon_y + 7., 36. + indent, icon_y + 22.),
                        11.,
                        ink,
                    );
                } else if let Some(icon) = t
                    .icon
                    .for_pixels(15. * self.scale)
                    .filter(|_| !self.preferences.tab_letters)
                {
                    g.favicon(
                        icon,
                        rect(21. + indent, icon_y + 7., 36. + indent, icon_y + 22.),
                        if self.dim_tab(t) { 0.5 } else { 1. },
                    );
                } else {
                    g.panel(
                        rect(21. + indent, icon_y + 7., 36. + indent, icon_y + 22.),
                        3.,
                        wash,
                        0.8,
                    );
                    g.monogram(
                        &mark,
                        rect(21. + indent, icon_y + 7., 36. + indent, icon_y + 22.),
                        9.,
                        muted,
                    );
                }
                g.text(
                    &self.row_label(t),
                    rect(
                        42. + indent,
                        y + 1.,
                        self.side_width() - 35.,
                        y + self.row_step() - 3.,
                    ),
                    if self.visual.on(Visual::Roomy) {
                        14.
                    } else {
                        12.5
                    },
                    if selected || self.visual.on(Visual::HighContrast) {
                        if self.dim_tab(t) {
                            muted
                        } else {
                            ink
                        }
                    } else {
                        if self.dim_tab(t) {
                            native_bubbles::blend(muted, ground, 0.22)
                        } else {
                            muted
                        }
                    },
                );
                if self.hover == 1000 + *i as i32 || self.hover == 2000 + *i as i32 {
                    g.icon(
                        Icon::Close,
                        self.side_width() - 22.,
                        y + (self.row_step() - 2.) / 2.,
                        11.,
                        muted,
                    );
                } else if t.progress.loading() {
                    g.loading_ring(
                        t.id,
                        self.side_width() - 22.,
                        y + (self.row_step() - 2.) / 2.,
                        10.,
                        muted,
                        self.chrome_motion(),
                    );
                }
                if let Some(prior) = prior_transform {
                    g.context.SetTransform(&prior);
                }
            }
            if lifted.is_some() {
                g.context.PopAxisAlignedClip();
            }
            if let Some((area, stretch)) = lens.filter(|(_, s)| *s > 0.001) {
                g.refract(area, self.scale, stretch * 25.)?;
            }
            let y = self
                .preview_add()
                .map_or(top + shown as f32 * self.row_step(), |c| c.y)
                + 2.;
            let prior = self.tab_paint_transform(
                tab_motion::DRAFT,
                rect(10., y, self.side_width() - 10., y + self.row_step() - 2.),
            );
            if self.new_tab_draft() || self.pinned_start {
                g.panel(
                    rect(10., y, self.side_width() - 10., y + self.row_step() - 2.),
                    9.,
                    ink,
                    0.12,
                );
            }
            palette.surface(
                g,
                rect(10., y, self.side_width() - 10., y + self.row_step() - 2.),
                9.,
                self.control_state(1),
            );
            g.icon(Icon::Add, 27.5, y + (self.row_step() - 2.) / 2., 13., muted);
            g.text(
                if self.private_folder.is_some() {
                    "New private tab"
                } else {
                    "New tab"
                },
                rect(42., y, self.side_width() - 15., y + self.row_step() - 2.),
                12.5,
                muted,
            );
            if let Some(prior) = prior {
                g.context.SetTransform(&prior);
            }
            if self.space_cells().is_empty()
                && (self.spaces.id != 1
                    || self.spaces.name != "Home"
                    || self.spaces.profile_name != "Personal")
            {
                g.text(
                    &format!("{}  /  {}", self.spaces.profile_name, self.spaces.name),
                    rect(20., h - 69., self.side_width() - 16., h - 44.),
                    11.,
                    muted,
                );
            }
            // Foot controls stay unobtrusive as in Side.swift.
            for (n, (id, icon)) in self.footer_controls().enumerate() {
                let x = 10. + n as f32 * self.foot_width();
                palette.surface(
                    g,
                    rect(x, h - 44., x + self.foot_width(), h - 8.),
                    components::SMALL_RADIUS,
                    self.control_state(id),
                );
                let provider = if id == 6 {
                    self.default_provider()
                } else {
                    None
                };
                if !provider.is_some_and(|i| {
                    g.provider_icon(
                        i,
                        x + self.foot_width() / 2. - if id == 6 { 2. } else { 0. },
                        h - 26.,
                        (self.foot_width() - 4.).clamp(10., 15.),
                        ink,
                    )
                }) {
                    self.paint_extension_or_icon(
                        id,
                        icon,
                        x + self.foot_width() / 2. - if id == 6 { 2. } else { 0. },
                        h - 26.,
                        if id == 6 { 13. } else { 15. },
                        muted,
                    );
                }
                if id == 6 {
                    let cx = x + self.foot_width() / 2. + 7.;
                    g.icon(Icon::DropUp, cx, h - 25., 9., muted);
                }
            }
        } else {
            if self.preferences.horizontal {
                let mut rows = self.sidebar_rows();
                self.preview_drag_rows(&mut rows);
                let layout = self.strip_layout(&rows, self.tab_offset, false);
                let (plus, add_y) = self.preview_add().map_or(layout.add, |c| (c.x, c.y));
                self.sync_wrap_button(&layout);
                let mut slots = layout.slots;
                for s in &mut slots {
                    if let Some(c) = self.preview_row(s.row) {
                        (s.x, s.y, s.w) = (c.x, c.y, c.w);
                    }
                    if self.tab_drag.is_some() {
                        (s.x, s.y) = self.header_drag_position(s.row, s.x, s.y);
                    }
                }
                slots.sort_by_key(|s| self.lifted_row(s.row));
                let selected = slots
                    .iter()
                    .find(|s| !self.pinned_start && s.row == Row::Tab(self.active));
                if selected.is_none() {
                    self.effects.lens.clear();
                }
                let (left, right, selected_y, stretch) = selected.map_or((0., 0., 12., 0.), |s| {
                    let width = s.w - 2.;
                    let center = s.x + width / 2.;
                    let (offset, extent, stretch) = if self.lifted_tab().is_some()
                        || self.incoming.is_some()
                        || self.strip_wrap.extra > 0.
                    {
                        (0., 0., 0.)
                    } else {
                        self.lens_sample(center, width)
                    };
                    let half = (width + extent).max(0.) * (1. + stretch) / 2.;
                    let start = slots
                        .iter()
                        .filter(|c| c.y == s.y)
                        .map(|c| c.x)
                        .fold(f32::INFINITY, f32::min);
                    let end = slots
                        .iter()
                        .filter(|c| c.y == s.y)
                        .map(|c| c.x + c.w)
                        .fold(0., f32::max);
                    (
                        (center + offset - half).max(start),
                        (center + offset + half).min(end),
                        s.y,
                        stretch,
                    )
                });
                let top = selected_y + 14. * stretch * 0.6;
                let bottom = selected_y + 28. - 14. * stretch * 0.6;
                g.context.PushAxisAlignedClip(
                    &rect(0., 0., w, 40. + self.strip_wrap.extra),
                    D2D1_ANTIALIAS_MODE_ALIASED,
                );
                if right > left {
                    g.tab_ground(
                        rect(left, top, right, bottom),
                        self.preferences.dark,
                        false,
                        self.liquid_selection(),
                    );
                }
                for slot in slots {
                    let (entry, x, tw, dy) = (slot.row, slot.x, slot.w, slot.y - 12.);
                    if tw < 4. || self.tab_in_drag_card(entry) {
                        continue;
                    }
                    let i = match entry {
                        Row::Tab(i) => i,
                        Row::KeepLine | Row::Folder(_) => continue,
                        Row::Group(i) => {
                            palette.surface(
                                g,
                                rect(x, 12. + dy, x + tw - 2., 40. + dy),
                                8.,
                                self.control_state(5000 + i as i32),
                            );
                            let name = self.tabs[i].group.as_deref().unwrap_or("");
                            let disclosure = if self.spaces.folded.contains(name) {
                                Icon::Forward
                            } else {
                                Icon::Disclosure
                            };
                            g.icon(disclosure, x + 10., 26. + dy, 10., muted);
                            g.text(
                                name,
                                rect(x + 21., 13. + dy, x + tw - 5., 39. + dy),
                                12.,
                                ink,
                            );
                            continue;
                        }
                    };
                    let t = &self.tabs[i];
                    let prior_transform =
                        self.tab_paint_transform(t.id, rect(x, 12. + dy, x + tw - 2., 40. + dy));
                    let id = if self.hover == 2000 + i as i32 {
                        2000
                    } else {
                        1000
                    } + i as i32;
                    palette.surface(
                        g,
                        rect(x, 12. + dy, x + tw - 2., 40. + dy),
                        8.,
                        self.control_state(id),
                    );
                    self.paint_drag_surface(
                        entry,
                        rect(x, 12. + dy, x + tw - 2., 40. + dy),
                        8.,
                        wash,
                        muted,
                    );
                    self.paint_reading_position(
                        t,
                        rect(x, 12. + dy, x + tw - 2., 40. + dy),
                        8.,
                        ink,
                    );
                    let icon_x = if tw < 62. {
                        x + (tw - 15.) / 2.
                    } else {
                        x + 11.
                    };
                    if let Some(number) = self.tab_number(i) {
                        g.monogram(
                            &number,
                            rect(icon_x, 18.5 + dy, icon_x + 15., 33.5 + dy),
                            11.,
                            ink,
                        );
                    } else if tw < 62. && t.progress.loading() {
                        g.loading_ring(
                            t.id,
                            icon_x + 7.5,
                            26. + dy,
                            if t.pinned { 11. } else { 10. },
                            muted,
                            self.chrome_motion(),
                        );
                    } else if let Some(icon) = t
                        .icon
                        .for_pixels(15. * self.scale)
                        .filter(|_| !self.preferences.tab_letters)
                    {
                        g.favicon(
                            icon,
                            rect(icon_x, 18.5 + dy, icon_x + 15., 33.5 + dy),
                            if self.dim_tab(t) { 0.5 } else { 1. },
                        );
                    } else {
                        let letter = t.monogram();
                        g.monogram(
                            &letter,
                            rect(icon_x, 18.5 + dy, icon_x + 15., 33.5 + dy),
                            11.,
                            muted,
                        );
                    }
                    if !t.pinned && tw >= 62. {
                        g.text(
                            &self.row_label(t),
                            rect(x + 32., 13. + dy, x + tw - 24., 39. + dy),
                            12.5,
                            if i == self.active || self.visual.on(Visual::HighContrast) {
                                if self.dim_tab(t) {
                                    muted
                                } else {
                                    ink
                                }
                            } else {
                                if self.dim_tab(t) {
                                    native_bubbles::blend(muted, ground, 0.22)
                                } else {
                                    muted
                                }
                            },
                        );
                    }
                    loading_line(t, x + 6., x + tw - 8., 39. + dy);
                    if !t.pinned && tw >= 62. {
                        let hovered =
                            self.hover == 1000 + i as i32 || self.hover == 2000 + i as i32;
                        if hovered {
                            g.icon(Icon::Close, x + tw - 13., 26. + dy, 11., muted);
                        } else if t.progress.loading() {
                            g.loading_ring(
                                t.id,
                                x + tw - 13.,
                                26. + dy,
                                10.,
                                muted,
                                self.chrome_motion(),
                            );
                        }
                    }
                    if let Some(prior) = prior_transform {
                        g.context.SetTransform(&prior);
                    }
                }

                if right > left
                    && stretch > 0.001
                    && right - left > 24.
                    && self.liquid_selection()
                    && self.chrome_motion()
                {
                    g.refract(
                        rect(left + 1., top + 1., right - 1., bottom - 1.),
                        self.scale,
                        stretch * 25.,
                    )?;
                }
                let prior = self.tab_paint_transform(
                    tab_motion::DRAFT,
                    rect(plus, add_y, plus + 32., add_y + 28.),
                );
                g.icon(Icon::Add, plus + 16., add_y + 14., 14., muted);
                if let Some(prior) = prior {
                    g.context.SetTransform(&prior);
                }
                g.context.PopAxisAlignedClip();
                if self.wrap_button.visible() {
                    let x = layout.toggle_x;
                    self.wrap_button.paint_at(
                        self,
                        rect(x, 12., x + 26., 40.),
                        if self.visual.on(Visual::WrapRows) {
                            Icon::WrapRows
                        } else {
                            Icon::SingleRow
                        },
                    );
                }
            }
            if !self.stacked_rail() {
                g.icon(Icon::Settings, w - 22., 26., 15., muted);
            }
        }
        if compact || shift.is_some() || origin != 0. {
            g.context
                .SetTransform(&windows_numerics::Matrix3x2::identity());
        }
        self.paint_rail_controls(muted);
        self.paint_chrome_lines(ink, muted, wash);
        self.paint_departing_tabs(ink, wash);
        self.paint_incoming_gap(ink);
        self.paint_cycle(ink);
        self.paint_player(ink, wash);

        if self.settings_open {
            let offset = self.page_top() - 8.;
            let rect = |l, t, r, b| graphics::rect(l, t + offset, r, b + offset);
            let x = self.left() + 20.;
            let content = x + 205.;
            let right = w - 36.;
            // The settings pane has an opaque ground under every text run.
            g.text_surface(true);
            g.text(
                self.language.text("Settings"),
                rect(x, 30., x + 170., 65.),
                21.,
                ink,
            );
            g.panel(rect(x - 5., 65., x + 168., 93.), 7., wash, 1.);
            let field_edge = if GetFocus() == self.settings_search.edit {
                ink
            } else {
                hairline
            };
            g.border(rect(x - 5., 65., x + 168., 93.), 7., field_edge, 1.);
            g.icon(Icon::Search, x + 11., offset + 79., 12., muted);
            g.icon(Icon::Close, w - 29., 15. + 14. + offset, 14., muted);
            let palette = components::Palette::new(self.preferences.dark);
            if self.content_right() - self.left() > 500. {
                self.settings_preview_button().paint_label(
                    g,
                    "Hold to preview",
                    palette,
                    self.control_state(9821),
                );
            }
            self.settings_action_button().paint_menu(
                g,
                self.language.text("Actions"),
                palette,
                self.control_state(25),
            );
            for (n, &page) in Page::RAIL.iter().enumerate() {
                let y = Page::row_y(n);
                if page == self.settings_page && self.settings_search.query.is_empty() {
                    g.panel(rect(x - 6., y, x + 170., y + 29.), 7., wash, 1.);
                }
                palette.surface(
                    g,
                    rect(x - 6., y, x + 170., y + 29.),
                    components::SMALL_RADIUS,
                    self.control_state(3000 + n as i32),
                );
                let count = self
                    .settings_search
                    .hits
                    .iter()
                    .filter(|h| h.page == page)
                    .count();
                if count > 0 {
                    g.centered(
                        &count.to_string(),
                        rect(x + 145., y, x + 167., y + 29.),
                        11.,
                        muted,
                    );
                }
                g.text(
                    self.language.text(page.title()),
                    rect(x + 8., y, x + 168., y + 29.),
                    12.,
                    if page == self.settings_page {
                        ink
                    } else {
                        muted
                    },
                );
            }
            if self.settings_search.active() {
                self.paint_setting_hits(g, palette, ink, muted);
            } else {
                let page = self.settings_page;
                let mut path = vec![self.language.text(page.title())];
                path.extend(
                    self.expanded_groups
                        .iter()
                        .map(|group| self.language.text(group.label())),
                );
                let current = path.pop().unwrap();
                if !path.is_empty() {
                    g.text(
                        &path.join("  ›  "),
                        rect(content, 33., right, 54.),
                        13.,
                        muted,
                    );
                }
                g.icon(page.icon(), content + 11., 72., 20., ink);
                g.text(current, rect(content + 31., 52., right, 92.), 25., ink);
                self.paint_theme_swatches(ink, muted)?;
                let layout = self.settings_card();
                let controls = self.visible_settings();
                let slice = self.settings_slice();
                layout.paint(g, slice.len(), palette);
                if slice.len() < controls.len() {
                    let bounds = layout.row(0);
                    let height = layout.bottom(slice.len()) - bounds.top;
                    let unit = height / controls.len() as f32;
                    g.panel(
                        rect(
                            bounds.right + 5.,
                            bounds.top + unit * slice.start as f32,
                            bounds.right + 8.,
                            bounds.top + unit * slice.end as f32,
                        ),
                        1.5,
                        muted,
                        self.settings_scrollbar_opacity(),
                    );
                }
                for (i, index) in slice.clone().enumerate() {
                    let setting = controls[index];
                    let state = self.control_state(4000 + index as i32);
                    if self.settings_focus == 4000 + index as i32 {
                        if let Some(start) = self.settings_search.revealed {
                            let fade = (1. - start.elapsed().as_secs_f32() / 0.7).max(0.);
                            if fade > 0. {
                                g.panel(layout.row(i), components::SMALL_RADIUS, ink, fade * 0.22);
                            }
                        }
                    }
                    if self.window_choices() && index < 2 {
                        self.paint_window_choice(&layout, i, index);
                        continue;
                    }
                    layout
                        .with_icon(
                            if self
                                .expanded_groups
                                .last()
                                .copied()
                                .map(setting_controls::Setting::Group)
                                == Some(setting)
                            {
                                Some(Icon::Back)
                            } else {
                                setting.icon()
                            },
                        )
                        .paint_row(
                            g,
                            i,
                            &setting.display_label(self),
                            setting.value(self),
                            state,
                            palette,
                        );
                    if setting
                        == setting_controls::Setting::Visual(visual_settings::Item::Intensity)
                    {
                        let t = layout.intensity_track(i);
                        let cy = (t.top + t.bottom) * 0.5;
                        let v = self.intensity_value();
                        let cx = t.left + (t.right - t.left) * v as f32 / 100.;
                        g.panel(rect(t.left, cy - 2., t.right, cy + 2.), 2., muted, 0.35);
                        if cx > t.left {
                            g.panel(rect(t.left, cy - 2., cx, cy + 2.), 2., ink, 0.82);
                        }
                        g.panel(rect(cx - 6., cy - 6., cx + 6., cy + 6.), 6., ink, 1.);
                        g.trailing(
                            &format!("{v}%"),
                            rect(t.right + 7., t.top, t.right + 42., t.bottom),
                            12.,
                            muted,
                        );
                    }
                }
                if self.expanded_groups.last() == Some(&setting_controls::SettingsGroup::Mouse) {
                    let y = layout.bottom(controls.len()) + components::PAD_BLOCK;
                    g.text(
                        "Wheel changes take effect after restart.",
                        graphics::rect(content, y, right, y + 28.),
                        12.,
                        muted,
                    );
                }
                if self.settings_page == Page::About
                    && layout.bottom(slice.len()) + 75. < self.height
                {
                    g.text(
                        "Silune · Rust / Win32 / WebView2",
                        rect(
                            content,
                            layout.bottom(slice.len()) + 4.,
                            right,
                            layout.bottom(slice.len()) + 36.,
                        ),
                        13.,
                        ink,
                    );
                    g.text(
                        "Based on Search by Office Commun.",
                        rect(
                            content,
                            layout.bottom(slice.len()) + 36.,
                            right,
                            layout.bottom(slice.len()) + 68.,
                        ),
                        11.,
                        muted,
                    );
                }
            }
            g.text_surface(!glass);
        }
        if self.field_open && !self.editing_address_line() {
            let r = self.field_rect();
            g.panel(
                rect(r.left - 1., r.top + 2., r.right + 1., r.bottom + 3.),
                14.,
                0x000000,
                0.045,
            );
            g.panel(r, 14., wash, 1.);
            g.border(r, 14., hairline, 1.);
            if self.home_grid_open() {
                for (index, tile) in self.tile_rects().into_iter().enumerate() {
                    let site = self.home_tiles.get(index);
                    let label = site.map_or("Add site", |t| t.title.as_str());
                    let letter = site
                        .and_then(|t| t.title.chars().next())
                        .map_or_else(|| "+".into(), |c| c.to_uppercase().to_string());
                    let focused = self.tile_focus == Some(index)
                        || self.hover == 7000 + index as i32
                        || self.hover == 7100 + index as i32;
                    g.panel(
                        tile,
                        if self.show_home_tiles { 14. } else { 8. },
                        wash,
                        if focused { 1.0 } else { 0.86 },
                    );
                    if self.show_home_tiles {
                        let icon = rect(
                            tile.left + 10.,
                            tile.top + 7.,
                            tile.left + 24.,
                            tile.top + 21.,
                        );
                        let profile = self
                            .private_home
                            .as_ref()
                            .map_or(self.spaces.profile, |(_, id)| *id);
                        if let Some(bitmap) = site.and_then(|t| {
                            self.pages()
                                .find(|p| p.profile == profile && p.url == t.url)
                                .and_then(|p| {
                                    p.icon.for_pixels((icon.right - icon.left) * self.scale)
                                })
                                .or_else(|| self.home_tile_icons.get(&(profile, t.url.clone())))
                        }) {
                            g.favicon(bitmap, icon, 1.)
                        } else {
                            g.monogram(&letter, icon, 11., ink)
                        }
                        g.text(
                            if site.is_some() { label } else { "Add" },
                            rect(tile.left + 29., tile.top, tile.right - 6., tile.bottom),
                            12.,
                            ink,
                        );
                    } else {
                        g.centered(
                            label,
                            rect(tile.left + 4., tile.top, tile.right - 4., tile.bottom),
                            12.,
                            ink,
                        )
                    }
                    if self.show_home_tiles
                        && site.is_some()
                        && self.private_folder.is_none()
                        && (self.hover == 7000 + index as i32 || self.hover == 7100 + index as i32)
                    {
                        g.panel(
                            rect(
                                tile.right - 18.,
                                tile.top + 3.,
                                tile.right - 2.,
                                tile.bottom - 3.,
                            ),
                            8.,
                            wash,
                            1.,
                        );
                        g.icon(Icon::Close, tile.right - 10., tile.top + 14., 9., ink);
                    }
                    if focused {
                        g.border(tile, if self.show_home_tiles { 14. } else { 8. }, ink, 0.55);
                    }
                }
            }
            if let Some(s) = &self.switcher {
                let list = self.switcher_rows();
                let top = r.bottom + 4.;
                let count = list.len().clamp(1, 5);
                g.panel(
                    rect(r.left, top, r.right, top + 38. * count as f32),
                    10.,
                    ground,
                    1.,
                );
                g.border(
                    rect(r.left, top, r.right, top + 38. * count as f32),
                    10.,
                    hairline,
                    1.,
                );
                if list.is_empty() {
                    g.text(
                        "No matching tabs",
                        rect(r.left + 14., top + 9., r.right - 12., top + 34.),
                        13.,
                        muted,
                    );
                }
                let start = s.selected.saturating_sub(4);
                for (n, &i) in list.iter().skip(start).take(5).enumerate() {
                    let t = &self.tabs[i];
                    let y = top + n as f32 * 38.;
                    if n + start == s.selected {
                        g.panel(
                            rect(r.left + 3., y + 2., r.right - 3., y + 36.),
                            7.,
                            wash,
                            1.,
                        );
                    }
                    g.text(
                        &t.title,
                        rect(r.left + 13., y + 1., r.right - 13., y + 19.),
                        13.,
                        ink,
                    );
                    g.text(
                        &t.url,
                        rect(r.left + 13., y + 18., r.right - 13., y + 36.),
                        11.,
                        muted,
                    );
                }
            }
        }
        if self.current().is_none() && !self.pinned_start && !self.status.is_empty() {
            keycaps::label(
                g,
                &self.status,
                rect(self.left() + 35., h / 2., w - 35., h / 2. + 40.),
                13.,
                muted,
            );
        }
        // Errors remain visible without adding a permanent toolbar to Search.
        if self.status.starts_with("Error")
            || self.status.starts_with("Page could not load")
            || self.status.starts_with("Address blocked")
            || self.status.starts_with("Using the site player")
        {
            g.panel(
                rect(12., h - 78., self.side_width() - 12., h - 46.),
                7.,
                wash,
                0.95,
            );
            keycaps::label(
                g,
                &self.status,
                rect(20., h - 76., self.side_width() - 20., h - 48.),
                10.,
                muted,
            );
        }
        self.paint_side_handle(muted);
        self.update_button.paint(self);
        if self.column_fading_in() {
            // The compositor shows the column over this backdrop until its
            // fade finishes. The live page already has its final bounds.
            let x = self.column_origin();
            g.panel(
                rect(x, 0., x + self.side_width(), self.height),
                0.,
                frame,
                1.,
            );
        }
        g.end()
    }
}
