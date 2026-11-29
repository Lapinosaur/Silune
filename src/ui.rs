//! Layout translated from Search's Design.swift, Side.swift, TabBar.swift and Omnibox.swift.
//! Platform-specific fonts and material differ; the browser's spatial structure is retained.
use crate::graphics::Icon;
use crate::visual_settings::Item as Visual;
use crate::*;

impl App {
    fn settings_action_button(&self) -> components::Button {
        components::Button::new(
            self.content_right() - 141.,
            self.page_top() + 7.,
            85.,
            self.preferences.density,
        )
    }
    pub(crate) fn settings_card(&self) -> components::RowCard {
        components::RowCard::new(
            self.left() + 225.,
            self.page_top() + 134.,
            self.content_right() - 36.,
            self.preferences.density,
        )
    }
    pub(crate) fn visible_settings(&self) -> Vec<setting_controls::Setting> {
        let rows = self.settings_page.controls();
        if self.settings_page == Page::Extensions {
            return rows
                .iter()
                .copied()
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
        if !self.advanced_settings {
            if let Some(i) = rows
                .iter()
                .position(|s| *s == setting_controls::Setting::Advanced)
            {
                return rows[..=i].to_vec();
            }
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
            self.settings_offset = row.min(slice.start.max((row + 1).saturating_sub(slice.len())));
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
        self.settings_search.clear();
        self.expanded_groups.clear();
        self.settings_page = page;
        self.settings_offset = 0;
        self.advanced_settings = false;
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
        let ids = (0..Page::RAIL.len())
            .map(|i| 3000 + i as i32)
            .chain(
                rows.iter()
                    .enumerate()
                    .filter(|(_, s)| s.enabled(self))
                    .map(|(i, _)| 4000 + i as i32),
            )
            .chain(self.theme_swatches().into_iter().map(|(id, _)| id))
            .chain([25]);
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
                25 => self.settings_actions(self.content_right() - 100., self.page_top() + 45.)?,
                id @ 3000..=3011 => {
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
                            && matches!(setting, setting_controls::Setting::ExtensionRow(_))
                        {
                            r.right - 25.
                        } else {
                            r.left + components::PAD_INLINE
                        };
                        setting.activate(self, x, r.bottom)?;
                    }
                }
                _ => return Ok(false),
            },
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
            self.preferences.side_width.clamp(176., 440.)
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
    fn nav_width(&self) -> f32 {
        ((self.extension_button_x() - 80.) / 3.).clamp(18., 30.)
    }
    fn horizontal_nav_start(&self) -> f32 {
        if self.visual.on(Visual::ToolbarLeft) {
            100.
        } else {
            self.strip_buttons_start() - self.nav_controls().count() as f32 * 26.
        }
    }
    fn nav_start(&self) -> f32 {
        (self.extension_button_x() - 3. * self.nav_width() - 2.).min(90.)
    }
    pub(crate) fn on_side_edge(&self, x: f32) -> bool {
        !self.preferences.horizontal
            && !self.column_hidden()
            && self.fullscreen_tab().is_none()
            && (self.side_width() - 7. ..self.side_width())
                .contains(&self.distance_from_column_edge(x))
    }
    pub(crate) fn extension_button_x(&self) -> f32 {
        if self.preferences.horizontal || self.column_hidden() || self.icon_column() {
            self.width - 76.
        } else {
            (self.side_width() - 37.).min(182.)
        }
    }
    pub(crate) fn left(&self) -> f32 {
        if self.right_column() {
            self.card_gap()
        } else {
            self.animated_left()
        }
    }
    pub(crate) fn page_top(&self) -> f32 {
        self.base_page_top() + self.chrome_page_height()
    }
    pub(crate) fn base_page_top(&self) -> f32 {
        if self.edge_mode() {
            return self.card_gap();
        }
        if self.preferences.horizontal || self.column_hidden() || self.icon_column() {
            if self.preferences.horizontal && self.visual.on(Visual::Compact) {
                36.
            } else {
                52.
            }
        } else {
            self.card_gap()
        }
    }
    pub(crate) fn bounds(&self) -> RECT {
        if self.fullscreen_tab().is_some() {
            return RECT {
                left: 0,
                top: 0,
                right: (self.width * self.scale).round() as i32,
                bottom: (self.height * self.scale).round() as i32,
            };
        }
        RECT {
            left: (self.page_edges().0 * self.scale) as i32,
            top: ((self.page_top() + self.top_line()) * self.scale) as i32,
            right: (self.page_edges().1 * self.scale) as i32,
            bottom: ((self.height - self.card_gap()) * self.scale) as i32,
        }
    }
    pub(crate) fn lens_sample(&self) -> (f32, f32) {
        if !self.liquid_selection() || !self.chrome_motion() {
            return (0., 0.);
        }
        self.glide.map_or((0., 0.), |motion| {
            let (offset, speed) = motion.sample();
            (offset, (speed.abs() / 10_000.).min(0.12))
        })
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
    pub(crate) unsafe fn layout(&self) {
        self.settings_search.layout(
            self.settings_open,
            self.left() + 46.,
            self.page_top() + 62.,
            self.scale,
        );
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
            let visible = i == self.active || pair.is_some_and(|p| p.contains(&t.id));
            if visible {
                if let Err(e) = self.wake_tab(t) {
                    emit(self.hwnd, Event::Notice(e.to_string()));
                }
            }
            if let Some(c) = &t.controller {
                let mut bounds = RECT {
                    left: 0,
                    top: 0,
                    right: width,
                    bottom: height,
                };
                if let Some([left, right]) = pair {
                    if t.id == left {
                        bounds.right = (width as f32 * self.split_ratio) as i32 - 3;
                    }
                    if t.id == right {
                        bounds.left = (width as f32 * self.split_ratio) as i32 + 3;
                    }
                }
                let _ = c.SetBounds(bounds);
                let _ = c.SetIsVisible(visible);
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
    }
    fn pins(&self) -> Vec<usize> {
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
        // Each fixed pin keeps its square. Titled tabs share what is left,
        // narrowing to their site mark before the row needs to scroll.
        let nav = self.nav_controls().count() as f32 * 26.;
        let available =
            (self.strip_buttons_start() - 136. - nav - self.address_strip_width()).max(36.);
        let pinned = |row: &Row| matches!(*row,Row::Tab(i) if self.tabs[i].pinned);
        let mut pins = 0;
        let mut count = 0;
        let mut minimum = 0.;
        for row in rows.iter().skip(offset) {
            let width = if pinned(row) { 32. } else { 38. };
            if minimum + width > available {
                break;
            }
            minimum += width;
            count += 1;
            pins += usize::from(pinned(row));
        }
        let tab_width =
            ((available - 32. * pins as f32) / (count - pins).max(1) as f32).clamp(38., 188.);
        let mut x = 100.
            + self.address_strip_width()
            + if self.visual.on(Visual::ToolbarLeft) {
                nav
            } else {
                0.
            };
        rows.iter()
            .skip(offset)
            .take(count)
            .map(|row| {
                let width = if pinned(row) { 32. } else { tab_width };
                let left = x;
                x += width;
                (*row, left, width)
            })
            .collect()
    }
    pub(crate) fn capacity(&self) -> usize {
        if self.icon_column() {
            return ((self.height - 146. - self.space_stack_height()) / 36.)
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
            let cap = self.capacity();
            if index < self.tab_offset {
                self.tab_offset = index;
            }
            if index >= self.tab_offset + cap {
                self.tab_offset = index + 1 - cap;
            }
        }
    }
    pub(crate) fn hit(&self, x: f32, y: f32) -> i32 {
        if self.workspace.cycle.visible {
            return self
                .cycle_cards()
                .into_iter()
                .find(|(_, r)| x >= r.left && x < r.right && y >= r.top && y < r.bottom)
                .map_or(-1, |(i, _)| 19000 + i as i32);
        }
        if (35. ..self.side_width() - 9.).contains(&(x - self.column_origin())) {
            if let Some((i, _)) = self
                .folder_card_cells()
                .into_iter()
                .find(|(_, top)| y >= *top && y < *top + 26.)
            {
                return 18000 + i as i32;
            }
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
        if (12. ..=36.).contains(&lights_y) && (12. ..76.).contains(&lights_x) {
            return match ((lights_x - 12.) / 21.) as i32 {
                0 => 12,
                1 => 10,
                _ => 11,
            };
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
            if self
                .settings_action_button()
                .contains(x, y + self.page_top() - 8.)
            {
                return 25;
            }
            if x > self.content_right() - 48. && y < 48. {
                return 2;
            }
            if !self.settings_search.query.is_empty() {
                let slice = self.search_slice();
                return self
                    .settings_card()
                    .hit(x, y + self.page_top() - 8., slice.len())
                    .map_or(-1, |row| 8000 + (slice.start + row) as i32);
            }
            let card = self.settings_card();
            if let Some(row) = card.hit(x, y + self.page_top() - 8., self.settings_slice().len()) {
                return 4000 + (self.settings_slice().start + row) as i32;
            }
            return -1;
        }
        let screen_x = x;
        let x = x - self.column_origin();
        let y = if self.preferences.horizontal && self.visual.on(Visual::Compact) && y < 36. {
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
                && (self.nav_start()..self.nav_start() + 3. * self.nav_width()).contains(&x)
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
            if x > self.width - 40. && y < 44. {
                return 2;
            }
            if self.preferences.horizontal && y > 10. && y < 42. {
                let rows = self.sidebar_rows();
                let slots = self.strip_slots(&rows, self.tab_offset);
                for (row, left, width) in &slots {
                    if (*left..*left + *width).contains(&x) {
                        let i = match *row {
                            Row::Tab(i) => i,
                            Row::Group(i) => return 5000 + i as i32,
                            Row::KeepLine => return 64,
                            Row::Folder(i) => return 20000 + i as i32,
                        };
                        return if !self.tabs[i].pinned && *width >= 104. && x > *left + *width - 23.
                        {
                            2000 + i as i32
                        } else {
                            1000 + i as i32
                        };
                    }
                }
                let plus = slots.last().map_or_else(
                    || {
                        100. + self.address_strip_width()
                            + if self.visual.on(Visual::ToolbarLeft) {
                                self.nav_controls().count() as f32 * 26.
                            } else {
                                0.
                            }
                    },
                    |(_, x, w)| x + w,
                );
                if (plus..plus + 32.).contains(&x) {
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
    pub(crate) unsafe fn tab_actions(&mut self, index: usize, x: f32, y: f32) -> Result<()> {
        if self.tabs.get(index).is_none() {
            return Ok(());
        }
        self.action(Action::Select(index))?;
        let tab = &self.tabs[index];
        let global = tab
            .pin_id
            .map(|pin| pin_sharing::shared(&self.library, self.spaces.profile, pin))
            .transpose()
            .map_err(spaces::database_error)?
            .unwrap_or(false);
        let can_reopen = self.has_closed_tabs();
        let site = self.current_site_rule().is_some();
        let items = [
            (if tab.pinned { "Unpin tab" } else { "Pin tab" }, true),
            ("Close tab", true),
            ("Site Information…", site),
            ("Reopen closed tab\tCtrl+Shift+T", can_reopen),
            ("Recently closed…", can_reopen),
            ("Open in side panel", true),
            ("Add to new tabs", self.private_folder.is_none() && site),
            ("Tab group…", true),
            (
                "Move to space…",
                self.workspace.on(workspace_settings::Item::Spaces),
            ),
            (
                "Pinned row and folder…",
                self.workspace.on(workspace_settings::Item::PinRows),
            ),
            ("Back to pinned page", tab.pin_id.is_some()),
            (
                "Send this site to this space",
                site && self.workspace.on(workspace_settings::Item::Routes)
                    && self.private_folder.is_none(),
            ),
            (
                if global {
                    "Keep in this space only"
                } else {
                    "Keep in every space"
                },
                tab.pin_id.is_some() && self.private_folder.is_none(),
            ),
            (
                "Close other unpinned tabs",
                self.tabs.iter().any(|t| !t.pinned && t.id != tab.id),
            ),
            ("Close tab group", tab.group.is_some() && !tab.pinned),
            (
                "Move tab earlier",
                self.move_neighbor(index, false).is_some(),
            ),
            ("Move tab later", self.move_neighbor(index, true).is_some()),
        ];
        let choice = self.choose_items(
            x,
            y,
            items
                .into_iter()
                .map(|(label, enabled)| components::MenuItem {
                    label,
                    enabled,
                    checked: false,
                }),
        )?;
        match choice {
            Some(0) => self.action(Action::Pin),
            Some(1) => self.action(Action::Close),
            Some(2) => self.site_card(x, y),
            Some(3) => self.action(Action::ReopenTab),
            Some(4) => self.recently_closed_menu(x, y),
            Some(5) => self.action(Action::PageInPanel),
            Some(6) => {
                let (url, title) = (tab.url.clone(), tab.title.clone());
                self.save_tile(&url, &title)
            }
            Some(7) => self.group_menu(index, x, y),
            Some(8) => self.move_menu(index, x, y),
            Some(9) => self.arrange_pin(index, x, y),
            Some(10) => self.pin_home(index),
            Some(12) => {
                if let Some(id) = tab.pin_id {
                    pin_sharing::change(
                        &mut self.library,
                        self.spaces.profile,
                        id,
                        &tab.title,
                        !global,
                    )
                    .map_err(spaces::database_error)?;
                }
                self.workspace
                    .shelves
                    .load(&self.library)
                    .map_err(spaces::database_error)?;
                self.invalidate();
                Ok(())
            }
            Some(13) => self.close_batch(index, false),
            Some(14) => self.close_batch(index, true),
            Some(15) => self.move_tab_row(index, false),
            Some(16) => self.move_tab_row(index, true),
            Some(11) => {
                if let Some(host) = shield::host(&tab.url) {
                    self.library.execute("INSERT INTO space_routes(host,space) VALUES(?,?) ON CONFLICT(host) DO UPDATE SET space=excluded.space",rusqlite::params![host,self.spaces.id]).map_err(spaces::database_error)?;
                }
                Ok(())
            }
            _ => Ok(()),
        }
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
        let menu = CreatePopupMenu()?;
        let result = (|| -> Result<Option<usize>> {
            for (index, item) in items.enumerate() {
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
            }
            let mut point = POINT {
                x: (x * self.scale) as i32,
                y: (y * self.scale) as i32,
            };
            ClientToScreen(self.hwnd, &mut point).ok()?;
            let item = TrackPopupMenu(
                menu,
                TPM_RETURNCMD,
                point.x,
                point.y,
                Some(0),
                self.hwnd,
                None,
            )
            .0;
            Ok((item as usize).checked_sub(1))
        })();
        DestroyMenu(menu)?;
        result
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
        if self.workspace.cycle.visible {
            return self.click_cycle(x, y);
        }
        let action = match self.hit(x, y) {
            id @ 9300..=9308 => {
                self.select_home_background((id - 9300) as usize)?;
                None
            }
            media_chrome::PLAY => {
                self.player_action(false)?;
                None
            }
            media_chrome::VISIT => {
                self.player_action(true)?;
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
                self.choose_setting_hit((id - 8000) as usize)?;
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
            n @ 18000..18032 => {
                self.workspace.folder_card = None;
                Some(Action::Select((n - 18000) as usize))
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
            6 => Some(Action::Panel),
            20 => Some(Action::Back),
            21 => Some(Action::Forward),
            22 => Some(Action::Reload),
            23 => Some(Action::Address),
            row @ 3000..=3011 => {
                self.open_settings_page(Page::RAIL[(row - 3000) as usize])?;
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
                if self.workspace.on(workspace_settings::Item::PinOpensTab)
                    && GetKeyState(VK_CONTROL.0 as i32) < 0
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
                    Some(Action::HideEdit)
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
        let g = &self.graphics;
        let w = self.content_right();
        let h = self.height;
        let (frame, ground, ink, muted, wash, hairline) = if self.preferences.dark {
            (0x131313, 0x1c1c1c, 0xededed, 0x949494, 0x2d2d2d, 0x333333)
        } else {
            (0xf4f4f4, 0xffffff, 0x171717, 0x8c8c8c, 0xefefef, 0xe8e8e8)
        };
        let loading_line = |tab: &Tab, left: f32, right: f32, bottom: f32| {
            if let Some((width, opacity)) = tab.progress.line(self.chrome_motion()) {
                g.panel(
                    rect(left, bottom - 2., left + (right - left) * width, bottom),
                    1.,
                    if self.preferences.dark {
                        0x69afff
                    } else {
                        0x0067c0
                    },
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
            if let Some(url) = self.panel_site_url() {
                let host = shield::host(url).unwrap_or_default();
                let host = host.strip_prefix("www.").unwrap_or(&host);
                let label = if url.starts_with("http://") {
                    format!("{host} (not secure)")
                } else {
                    host.to_owned()
                };
                for (offset, icon) in [(13., Icon::Back), (37., Icon::Forward), (61., Icon::Reload)]
                {
                    g.icon(icon, left + offset, top + 16., 13., muted);
                }
                g.text(&label, rect(left + 77., top, w - 66., top + 32.), 12., ink);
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
        if self.preferences.horizontal {
            for (n, (id, icon)) in self.nav_controls().enumerate() {
                let x = self.horizontal_nav_start() + 26. * n as f32;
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
        } else if !self.expanded_column()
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
        for (n, c) in [0xff6058, 0xfebc2e, 0x28c840].iter().enumerate() {
            let x = 19. + n as f32 * 20.;
            g.panel(rect(x - 6., 20., x + 6., 32.), 6., *c, 0.95);
        }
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
            for (n, i) in self.pins().iter().enumerate() {
                let x = 10. + (n % self.pin_columns()) as f32 * (self.pin_size() + 4.);
                let y = self.pins_top() + (n / self.pin_columns()) as f32 * (self.pin_size() + 4.);
                let square = self.pin_size();
                let inset = (square - 16.) / 2.;
                let live = *i == self.active;
                let hot = self.hover == 1000 + *i as i32;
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
                loading_line(&self.tabs[*i], x + 4., x + square - 4., y + square - 1.);
                if let Some(number) = self.tab_number(*i) {
                    g.monogram(&number, rect(x, y, x + square, y + square), 13., ink);
                } else if let Some(icon) = self.tabs[*i]
                    .icon
                    .as_ref()
                    .filter(|_| !self.preferences.tab_letters)
                {
                    g.image(
                        icon,
                        rect(x + inset, y + inset, x + inset + 16., y + inset + 16.),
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
            }
            let top = self.rows_top();
            let loose = self.sidebar_rows();
            let lens = loose
                .iter()
                .skip(self.tab_offset)
                .take(self.capacity())
                .position(|i| *i == Row::Tab(self.active))
                .map(|row| {
                    let y = top + row as f32 * self.row_step();
                    let (offset, stretch) = self.lens_sample();
                    let height = self.row_step() - 2.;
                    let center = y + offset + height / 2.;
                    let half = height * (1. + stretch) / 2.;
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
                .filter(|(area, _)| area.bottom > area.top);
            if let Some((area, _)) = lens {
                g.tab_ground(area, self.preferences.dark, true, self.liquid_selection());
            }
            let mut shown = 0;
            for (row, i) in loose
                .iter()
                .skip(self.tab_offset)
                .take(self.capacity())
                .enumerate()
            {
                shown += 1;
                let y = top + row as f32 * self.row_step();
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
                let selected = *i == self.active;
                if self.hover == 1000 + *i as i32 || self.hover == 2000 + *i as i32 {
                    g.panel(
                        rect(10., y, self.side_width() - 10., y + self.row_step() - 2.),
                        9.,
                        if self.preferences.dark { 0xffffff } else { 0 },
                        if self.preferences.dark {
                            0.0595
                        } else {
                            0.0419
                        },
                    );
                }
                loading_line(t, 16., self.side_width() - 16., y + self.row_step() - 3.);
                let mark = t.monogram();
                if let Some(number) = self.tab_number(*i) {
                    g.monogram(
                        &number,
                        rect(21. + indent, icon_y + 7., 36. + indent, icon_y + 22.),
                        11.,
                        ink,
                    );
                } else if let Some(icon) = t.icon.as_ref().filter(|_| !self.preferences.tab_letters)
                {
                    g.image_opacity(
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
                            if self.preferences.dark {
                                0x747474
                            } else {
                                0xa0a0a0
                            }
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
                }
            }
            if let Some((area, stretch)) = lens.filter(|(_, s)| *s > 0.001) {
                g.refract(area, self.scale, stretch * 25.)?;
            }
            let y = top + shown as f32 * self.row_step() + 2.;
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
                self.paint_extension_or_icon(
                    id,
                    icon,
                    x + self.foot_width() / 2.,
                    h - 26.,
                    15.,
                    muted,
                );
            }
        } else {
            if self.preferences.horizontal {
                let rows = self.sidebar_rows();
                let slots = self.strip_slots(&rows, self.tab_offset);
                let plus = slots.last().map_or_else(
                    || {
                        100. + self.address_strip_width()
                            + if self.visual.on(Visual::ToolbarLeft) {
                                self.nav_controls().count() as f32 * 26.
                            } else {
                                0.
                            }
                    },
                    |(_, x, w)| x + w,
                );
                let (offset, stretch) = self.lens_sample();
                let top = 12. + 14. * stretch * 0.6;
                let bottom = 40. - 14. * stretch * 0.6;
                let strip_start = slots.first().map_or(100., |(_, x, _)| *x);
                let selected = slots.iter().find(|(r, _, _)| *r == Row::Tab(self.active));
                let (left, right) = selected.map_or((0., 0.), |(_, x, tw)| {
                    (
                        (x + offset - tw * stretch / 2.).max(strip_start),
                        (x + offset + tw - 2. + tw * stretch / 2.).min(plus),
                    )
                });
                if right > left {
                    g.tab_ground(
                        rect(left, top, right, bottom),
                        self.preferences.dark,
                        false,
                        self.liquid_selection(),
                    );
                }
                for (entry, x, tw) in slots {
                    let i = match entry {
                        Row::Tab(i) => i,
                        Row::KeepLine | Row::Folder(_) => continue,
                        Row::Group(i) => {
                            let name = self.tabs[i].group.as_deref().unwrap_or("");
                            let disclosure = if self.spaces.folded.contains(name) {
                                Icon::Forward
                            } else {
                                Icon::Disclosure
                            };
                            g.icon(disclosure, x + 10., 26., 10., muted);
                            g.text(name, rect(x + 21., 13., x + tw - 5., 39.), 12., ink);
                            continue;
                        }
                    };
                    let t = &self.tabs[i];
                    let icon_x = if tw < 104. {
                        x + (tw - 15.) / 2.
                    } else {
                        x + 11.
                    };
                    if let Some(number) = self.tab_number(i) {
                        g.monogram(&number, rect(icon_x, 18.5, icon_x + 15., 33.5), 11., ink);
                    } else if let Some(icon) =
                        t.icon.as_ref().filter(|_| !self.preferences.tab_letters)
                    {
                        g.image_opacity(
                            icon,
                            rect(icon_x, 18.5, icon_x + 15., 33.5),
                            if self.dim_tab(t) { 0.5 } else { 1. },
                        );
                    } else {
                        let letter = t.monogram();
                        g.monogram(&letter, rect(icon_x, 18.5, icon_x + 15., 33.5), 11., muted);
                    }
                    if tw >= 104. {
                        g.text(
                            &self.row_label(t),
                            rect(x + 32., 13., x + tw - 24., 39.),
                            12.5,
                            if i == self.active || self.visual.on(Visual::HighContrast) {
                                if self.dim_tab(t) {
                                    muted
                                } else {
                                    ink
                                }
                            } else {
                                if self.dim_tab(t) {
                                    if self.preferences.dark {
                                        0x747474
                                    } else {
                                        0xa0a0a0
                                    }
                                } else {
                                    muted
                                }
                            },
                        );
                    }
                    loading_line(t, x + 6., x + tw - 8., 39.);
                    if tw >= 104. {
                        g.icon(Icon::Close, x + tw - 13., 26., 11., muted);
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
                g.icon(Icon::Add, plus + 16., 26., 14., muted);
            }
            g.icon(Icon::Settings, w - 22., 26., 15., muted);
        }
        if compact || shift.is_some() || origin != 0. {
            g.context
                .SetTransform(&windows_numerics::Matrix3x2::identity());
        }
        self.paint_chrome_lines(ink, muted, wash);
        self.draw_folder_card(ink);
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
            g.panel(rect(x - 5., 65., x + 168., 93.), 7., ground, 1.);
            g.border(rect(x - 5., 65., x + 168., 93.), 7., hairline, 1.);
            g.icon(Icon::Search, x + 11., offset + 79., 12., muted);
            if self.settings_search.query.is_empty() {
                g.text("Ctrl+F", rect(x + 126., 65., x + 166., 93.), 10.5, muted);
            }
            g.icon(Icon::Close, w - 29., 15. + 14. + offset, 14., muted);
            let palette = components::Palette::new(self.preferences.dark);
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
            if !self.settings_search.query.is_empty() {
                self.paint_setting_hits(g, palette, ink, muted);
            } else {
                g.text(
                    self.language.text(self.settings_page.title()),
                    rect(content, 40., right, 85.),
                    25.,
                    ink,
                );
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
                        0.7,
                    );
                }
                for (i, index) in slice.clone().enumerate() {
                    let setting = controls[index];
                    let state = self.control_state(4000 + index as i32);
                    layout
                        .with_label_indent(setting.parent().map_or(0, |g| g.ancestors().count()))
                        .paint_row(
                            g,
                            i,
                            setting.display_label(self),
                            setting.value(self),
                            state,
                            palette,
                        );
                }
                if self.settings_page == Page::Keyboard {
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
            g.panel(
                r,
                14.,
                if self.preferences.dark {
                    0x2d2d2d
                } else {
                    0xffffff
                },
                1.,
            );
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
                                .and_then(|p| p.icon.as_ref())
                                .or_else(|| self.home_tile_icons.get(&(profile, t.url.clone())))
                        }) {
                            g.image(bitmap, icon)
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
        if self.current().is_none() {
            g.text(
                &self.status,
                rect(self.left() + 35., h / 2., w - 35., h / 2. + 40.),
                13.,
                muted,
            );
        }
        let update_notice = self.update_state.notice();
        // Errors remain visible without adding a permanent toolbar to Search.
        if self.status.starts_with("Error")
            || self.status.starts_with("Page could not load")
            || self.status.starts_with("Address blocked")
            || update_notice.is_some()
        {
            g.panel(
                rect(12., h - 78., self.side_width() - 12., h - 46.),
                7.,
                wash,
                0.95,
            );
            g.text(
                if self.status.starts_with("Error") {
                    &self.status
                } else {
                    update_notice.unwrap_or(&self.status)
                },
                rect(20., h - 76., self.side_width() - 20., h - 48.),
                10.,
                muted,
            );
        }
        g.end()
    }
}
