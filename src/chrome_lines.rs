//! Native address and bookmark lines share their geometry with pointer hit testing.
use crate::graphics::Icon;
use crate::visual_settings::Item;
use crate::*;
use windows::Win32::Graphics::Direct2D::Common::D2D_RECT_F;

pub(crate) const ADDRESS: i32 = 9000;
pub(crate) const SITE: i32 = 9001;
pub(crate) const MORE: i32 = 9002;
pub(crate) const FIRST_MARK: i32 = 9100;

impl App {
    pub(crate) unsafe fn bookmark_page(&mut self, id: u64) -> Result<()> {
        let Some(tab) = self.pages().find(|t| t.id == id) else {
            return Ok(());
        };
        let (url, title) = if let Some(web) = &tab.web {
            (
                browser::take_string(|p| web.Source(p))?,
                browser::take_string(|p| web.DocumentTitle(p))?,
            )
        } else {
            (tab.url.clone(), tab.title.clone())
        };
        if shield::host(&url).is_none() {
            return Ok(());
        }
        let profile = tab.profile;
        library::save(
            &self.library,
            profile,
            library::BOOK,
            &url,
            if title.is_empty() { &url } else { &title },
        )
        .map_err(spaces::database_error)?;
        self.load_chrome_bookmarks()?;
        let panels: Vec<_> = self
            .pages()
            .filter(|tab| tab.profile == profile && tab.url == library::BOOK && tab.web.is_some())
            .map(|tab| tab.id)
            .collect();
        for panel in panels {
            self.navigate_tab(panel)?;
        }
        self.layout();
        self.invalidate();
        Ok(())
    }

    pub(crate) fn load_chrome_bookmarks(&mut self) -> Result<()> {
        self.chrome_bookmarks = bookmark_menu::load(&self.library, self.spaces.profile)
            .map_err(spaces::database_error)?;
        Ok(())
    }
    fn lines_available(&self) -> bool {
        !self.settings_open && self.fullscreen_tab().is_none()
    }
    fn address_shown(&self) -> bool {
        self.lines_available() && self.visual.on(Item::AddressShown)
    }
    pub(crate) fn icon_column(&self) -> bool {
        !self.preferences.horizontal
            && !self.edge_mode()
            && if self.preferences.collapsed {
                self.visual.on(Item::FoldIcons)
            } else {
                self.visual.number(Item::TabLayout) == 2
                    || self.preferences.side_width <= crate::sidebar_resize::RAIL
                    || self.visual.on(Item::NarrowIcons) && self.preferences.side_width < 200.
            }
    }
    pub(crate) fn column_rows(&self) -> Vec<Row> {
        if self.icon_column() {
            self.tabs
                .iter()
                .enumerate()
                .filter(|(_, t)| t.pinned && !self.listed(t))
                .map(|(i, _)| Row::Tab(i))
                .chain(self.sidebar_rows())
                .collect()
        } else {
            self.sidebar_rows()
        }
    }
    fn side_expanded(&self) -> bool {
        self.expanded_column()
    }
    fn address_in_side(&self) -> bool {
        self.side_expanded() && !self.visual.on(Item::AddressPlace)
    }
    pub(crate) fn address_strip_width(&self) -> f32 {
        if !self.address_shown() || !self.preferences.horizontal {
            return 0.;
        }
        let wanted: f32 = if self.visual.on(Item::AddressWidth) {
            340.
        } else {
            220.
        };
        wanted.min((self.width - 332.).max(0.)) + 8.
    }
    pub(crate) fn address_line(&self) -> Option<D2D_RECT_F> {
        if !self.address_shown() {
            return None;
        }
        if self.preferences.horizontal {
            let space = self.address_strip_width();
            if space < 64. {
                return None;
            }
            let x = 76.
                + if self.visual.on(Item::ToolbarLeft) {
                    self.navigation_slots() as f32 * 26.
                } else {
                    0.
                };
            let y = if self.visual.on(Item::Compact) {
                4.
            } else {
                12.
            };
            Some(rect(x, y, x + space - 8., y + 28.))
        } else if self.address_in_side() {
            Some(rect(
                self.column_origin() + 10.,
                52.,
                self.column_origin() + self.side_width() - 10.,
                80.,
            ))
        } else {
            let y = self.base_page_top();
            Some(rect(
                self.page_edges().0 + 8. + self.navigation_slots() as f32 * 26.,
                y,
                self.page_edges().1
                    - if self.visual.on(Item::Extensions) {
                        34.
                    } else {
                        8.
                    },
                y + 28.,
            ))
        }
    }
    pub(crate) fn editing_address_line(&self) -> bool {
        self.field_open
            && self.name_target.is_none()
            && self.switcher.is_none()
            && !self.workspace.floating
            && (self.explicit_address_line
                || self.current().is_some_and(|t| t.url != navigation::HOME))
            && self.address_line().is_some()
    }
    pub(crate) fn bookmarks_in_side(&self) -> bool {
        self.side_expanded() && self.visual.on(Item::BookmarksSide)
    }
    fn bookmarks_shown(&self) -> bool {
        self.lines_available()
            && self.visual.on(Item::BookmarksBar)
            && (self.bookmarks_in_side()
                || !self.visual.on(Item::BookmarksHome)
                || self.current().is_some_and(|t| t.url == navigation::HOME))
    }
    pub(crate) fn page_toolbar(&self) -> bool {
        self.address_shown() && !self.preferences.horizontal && !self.address_in_side()
    }
    pub(crate) fn top_door(&self, id: i32) -> Option<D2D_RECT_F> {
        if !self.expanded_column() || !self.visual.on(Item::DoorsUp) || self.page_toolbar() {
            return None;
        }
        if id == 24 {
            let x = self.extension_button_x();
            return (self.visual.on(Item::Extensions) && x + 30. <= self.side_width() - 4.).then(
                || {
                    let x = self.column_origin() + x;
                    rect(x, 12., x + 30., 40.)
                },
            );
        }
        let bookmarks = self.visual.on(Item::Bookmarks);
        let slot = match id {
            3 if bookmarks => 0,
            5 if self.download_shelf.show_button() => usize::from(bookmarks),
            _ => return None,
        };
        let x = self.extension_button_x()
            + 30.
            + if self.visual.on(Item::SidebarButton) {
                24.
            } else {
                0.
            }
            + slot as f32 * 24.;
        (x + 24. <= self.side_width() - 4.).then(|| {
            rect(
                self.column_origin() + x,
                12.,
                self.column_origin() + x + 24.,
                40.,
            )
        })
    }
    pub(crate) fn extension_anchor(&self) -> (f32, f32) {
        if self.preferences.horizontal {
            if let Some((_, _, x)) = self.strip_buttons().find(|(id, _, _)| *id == 24) {
                return (x, self.base_page_top());
            }
        } else if self.page_toolbar() && self.visual.on(Item::Extensions) {
            return (self.page_edges().1 - 30., self.base_page_top() + 28.);
        } else if let Some(r) = self.top_door(24) {
            return (r.left, r.bottom);
        } else if self.expanded_column() {
            if let Some(index) = self.footer_controls().position(|(id, _)| id == 24) {
                return (
                    self.column_origin() + 10. + self.foot_width() * index as f32,
                    self.height - 42.,
                );
            }
        }
        (self.extension_button_x(), 42.)
    }
    fn page_toolbar_buttons(&self) -> Vec<(i32, Icon, D2D_RECT_F)> {
        if !self.page_toolbar() {
            return Vec::new();
        }
        let y = self.base_page_top();
        let mut buttons: Vec<_> = self
            .nav_controls()
            .enumerate()
            .map(|(n, (id, icon))| {
                let x = self.page_edges().0 + 4. + n as f32 * 26.;
                (id, icon, rect(x, y, x + 26., y + 28.))
            })
            .collect();
        if self.visual.on(Item::Extensions) {
            let x = self.page_edges().1 - 30.;
            buttons.push((24, Icon::Puzzle, rect(x, y, x + 26., y + 28.)));
        }
        buttons
    }
    fn page_address_height(&self) -> f32 {
        if self.address_shown() && !self.preferences.horizontal && !self.address_in_side() {
            32.
        } else {
            0.
        }
    }
    pub(crate) fn chrome_page_height(&self) -> f32 {
        self.page_address_height()
            + if self.bookmarks_shown() && !self.bookmarks_in_side() {
                30.
            } else {
                0.
            }
    }
    pub(crate) fn pins_top(&self) -> f32 {
        let a = if self.address_shown() && self.address_in_side() {
            32.
        } else {
            0.
        };
        52. + a
            + if self.bookmarks_shown() && self.bookmarks_in_side() {
                self.bookmark_cells()
                    .last()
                    .map_or(0., |(_, r)| r.bottom - 52. - a + 4.)
            } else {
                0.
            }
    }
    pub(crate) fn bookmark_cells(&self) -> Vec<(i32, D2D_RECT_F)> {
        if !self.bookmarks_shown() {
            return Vec::new();
        }
        let side = self.bookmarks_in_side();
        let icons = self.visual.on(Item::BookmarksIcons);
        let y = if side {
            52. + if self.address_shown() && self.address_in_side() {
                32.
            } else {
                0.
            }
        } else {
            self.base_page_top() + self.page_address_height()
        };
        let x = if side {
            self.column_origin() + 10.
        } else {
            self.page_edges().0 + 6.
        };
        let width = (if side {
            self.side_width() - 20.
        } else {
            self.page_edges().1 - x - 4.
        })
        .max(24.);
        let stacked = side && !icons;
        let cell = if icons {
            28.
        } else if stacked {
            width
        } else {
            124f32.min(width)
        };
        let cap = if stacked {
            4
        } else {
            (width / cell).floor().clamp(1., 128.) as usize
        };
        let count = self.chrome_bookmarks.len();
        let overflow = count > cap;
        let shown = count.min(cap - usize::from(overflow));
        let mut cells = Vec::with_capacity(shown + 1);
        for index in 0..shown + usize::from(overflow || count == 0) {
            let id = if index < shown {
                FIRST_MARK + index as i32
            } else {
                MORE
            };
            let left = x + if stacked { 0. } else { index as f32 * cell };
            let top = y + if stacked { index as f32 * 26. } else { 0. };
            cells.push((id, rect(left, top, left + cell - 2., top + 26.)));
        }
        cells
    }
    fn icon_column_cells(&self, preview: bool) -> Vec<(i32, D2D_RECT_F)> {
        if !self.icon_column() {
            return Vec::new();
        }
        let mut cells = Vec::new();
        let x = if self.right_column() {
            self.width - self.side_width()
        } else {
            0.
        };
        let mut rows = self.column_rows();
        if preview {
            self.preview_drag_rows(&mut rows);
        }
        for (n, row) in rows
            .iter()
            .skip(self.tab_offset)
            .take(self.capacity())
            .enumerate()
        {
            let y = self.rail_tabs_top() + 36. * n as f32;
            let id = match row {
                Row::Tab(i) => 1000 + *i as i32,
                Row::Group(i) => 5000 + *i as i32,
                Row::KeepLine => 64,
                Row::Folder(i) => 20000 + *i as i32,
            };
            let y = if preview {
                self.preview_row(*row).map_or(y, |c| c.y)
            } else {
                y
            };
            cells.push((id, rect(x + 10., y, x + 42., y + 32.)));
        }
        let y = self.rail_tabs_top() + 36. * cells.len() as f32;
        let y = if preview {
            self.preview_add().map_or(y, |c| c.y)
        } else {
            y
        };
        cells.push((1, rect(x + 10., y, x + 42., y + 32.)));
        cells
    }
    pub(crate) fn chrome_line_hit(&self, x: f32, y: f32) -> Option<i32> {
        let contains = |r: &D2D_RECT_F| x >= r.left && x < r.right && y >= r.top && y < r.bottom;
        if let Some((index, _)) = self.space_cells().into_iter().find(|(_, r)| contains(r)) {
            return Some(12000 + index as i32);
        }
        if let Some((id, _)) = self
            .icon_column_cells(false)
            .into_iter()
            .find(|(_, r)| contains(r))
        {
            return Some(id);
        }
        if let Some((id, _, _)) = self
            .page_toolbar_buttons()
            .into_iter()
            .find(|(_, _, r)| contains(r))
        {
            return Some(id);
        }
        if let Some(id) = [3, 5, 24]
            .into_iter()
            .find(|id| self.top_door(*id).is_some_and(|r| contains(&r)))
        {
            return Some(id);
        }
        if let Some(r) = self.address_line().filter(contains) {
            return Some(
                if x >= r.right - 26.
                    && !self.editing_address_line()
                    && self.current_site_rule().is_some()
                {
                    SITE
                } else {
                    ADDRESS
                },
            );
        }
        self.bookmark_cells()
            .into_iter()
            .find(|(_, r)| contains(r))
            .map(|(id, _)| id)
    }
    pub(crate) unsafe fn paint_chrome_lines(&self, ink: u32, muted: u32, wash: u32) {
        let g = &self.graphics;
        for (id, icon) in [(3, Icon::Bookmark), (5, Icon::Download), (24, Icon::Puzzle)] {
            if let Some(r) = self.top_door(id) {
                components::Palette::new(self.preferences.dark).surface(
                    g,
                    r,
                    components::SMALL_RADIUS,
                    self.control_state(id),
                );
                g.icon(icon, (r.left + r.right) * 0.5, 26., 14., muted);
            }
        }
        self.paint_space_buttons(ink, muted, wash);
        let mut cells = self.icon_column_cells(true);
        let add = cells.pop();
        let drag_clip = self.lifted_tab().is_some() && !cells.is_empty();
        if drag_clip {
            let first = cells.first().unwrap().1;
            let last = cells.last().unwrap().1;
            g.context.PushAxisAlignedClip(
                &rect(first.left, first.top, last.right, last.bottom),
                windows::Win32::Graphics::Direct2D::D2D1_ANTIALIAS_MODE_ALIASED,
            );
        }
        if self.tab_drag.is_some() {
            cells.sort_by_key(|(id, _)| {
                (1000..2000).contains(id) && self.lifted_row(Row::Tab((*id - 1000) as usize))
            });
        }
        for (id, mut r) in cells {
            if (1000..2000).contains(&id) {
                let row = Row::Tab((id - 1000) as usize);
                if self.tab_in_drag_card(row) {
                    continue;
                }
                let y = self.drag_position(row, r.top);
                r.bottom += y - r.top;
                r.top = y;
            }
            let cy = (r.top + r.bottom) * 0.5;
            let cx = (r.left + r.right) * 0.5;

            if id == 64 {
                if self.hover == 64 && self.has_loose_pages() {
                    g.monogram("Clear", r, 9., muted);
                } else {
                    g.panel(
                        rect(r.left + 4., cy, r.right - 4., cy + 1.),
                        0.,
                        muted,
                        0.35,
                    );
                }
                continue;
            }
            if id >= 20000 {
                let (name, folded) = self.folder_label((id - 20000) as usize);
                let mark = name
                    .chars()
                    .next()
                    .unwrap_or('•')
                    .to_uppercase()
                    .to_string();
                g.monogram(&mark, rect(r.left, r.top, cx + 2., r.bottom), 10., muted);
                g.icon(
                    if folded {
                        Icon::Forward
                    } else {
                        Icon::Disclosure
                    },
                    cx + 8.,
                    cy,
                    8.,
                    muted,
                );
                continue;
            }
            if id >= 5000 {
                g.icon(Icon::Disclosure, cx, cy, 14., muted);
                continue;
            }
            let i = (id - 1000) as usize;
            let tab = &self.tabs[i];
            let prior = self.tab_paint_transform(tab.id, r);
            if i == self.active || self.hover == id {
                g.panel(r, 7., wash, 1.);
            }
            self.paint_drag_surface(Row::Tab(i), r, 7., wash, muted);
            self.paint_reading_position(tab, r, 7., ink);
            let area = rect(cx - 8., cy - 8., cx + 8., cy + 8.);
            if let Some(number) = self.tab_number(i) {
                g.monogram(&number, area, 12., ink);
            } else if tab.progress.loading() {
                g.loading_ring(tab.id, cx, cy, 10., muted, self.chrome_motion());
            } else if let Some(icon) = tab
                .icon
                .for_pixels((area.right - area.left) * self.scale)
                .filter(|_| !self.preferences.tab_letters)
            {
                g.favicon(icon, area, if self.dim_tab(tab) { 0.5 } else { 1. });
            } else {
                g.monogram(&tab.monogram(), area, 12., ink);
            }
            if let Some(prior) = prior {
                g.context.SetTransform(&prior);
            }
        }
        if drag_clip {
            g.context.PopAxisAlignedClip();
        }
        if let Some((_, r)) = add {
            let prior = self.tab_paint_transform(tab_motion::DRAFT, r);
            g.icon(
                Icon::Add,
                (r.left + r.right) * 0.5,
                (r.top + r.bottom) * 0.5,
                14.,
                muted,
            );
            if let Some(prior) = prior {
                g.context.SetTransform(&prior);
            }
        }
        for (id, icon, r) in self.page_toolbar_buttons() {
            components::Palette::new(self.preferences.dark).surface(
                g,
                r,
                components::SMALL_RADIUS,
                self.control_state(id),
            );
            g.icon(
                icon,
                (r.left + r.right) * 0.5,
                (r.top + r.bottom) * 0.5,
                14.,
                muted,
            );
        }
        if let Some(r) = self.address_line() {
            g.panel(r, 9., wash, 0.85);
            if !self.editing_address_line() {
                let address = self.current().filter(|tab| tab.url != navigation::HOME);
                let trailing = if self.current_site_rule().is_some() {
                    32.
                } else {
                    10.
                };
                let label = rect(r.left + 10., r.top, r.right - trailing, r.bottom);
                if let Some(tab) = address {
                    g.address_text(&tab.url, label, muted);
                } else {
                    g.text("Search or enter address", label, 12., muted);
                }
            }
            if !self.editing_address_line() && self.current_site_rule().is_some() {
                g.icon(
                    Icon::Settings,
                    r.right - 13.,
                    (r.top + r.bottom) * 0.5,
                    13.,
                    muted,
                );
            }
        }
        let icons = self.visual.on(Item::BookmarksIcons);
        for (id, r) in self.bookmark_cells() {
            let mark = rect(r.left + 5., r.top + 5., r.left + 21., r.top + 21.);
            if id == MORE {
                g.icon(Icon::Bookmark, r.left + 13., r.top + 13., 14., muted);
                if !icons {
                    g.text(
                        "Bookmarks",
                        rect(r.left + 25., r.top, r.right, r.bottom),
                        12.,
                        ink,
                    );
                }
            } else {
                let entry = &self.chrome_bookmarks[(id - FIRST_MARK) as usize];
                let title = entry.label();
                let Some(url) = entry.url() else {
                    g.icon(Icon::Bookmark, r.left + 13., r.top + 13., 14., muted);
                    if !icons {
                        g.text(
                            title,
                            rect(r.left + 25., r.top, r.right, r.bottom),
                            12.,
                            ink,
                        );
                    }
                    continue;
                };
                if let Some(icon) = self
                    .pages()
                    .find(|t| t.url == url)
                    .and_then(|t| t.icon.for_pixels((mark.right - mark.left) * self.scale))
                {
                    g.favicon(icon, mark, 1.);
                } else {
                    let label = title
                        .chars()
                        .next()
                        .unwrap_or('•')
                        .to_uppercase()
                        .to_string();
                    g.panel(mark, 4., wash, 1.);
                    g.monogram(&label, mark, 10., ink);
                }
                if !icons {
                    g.text(
                        if title.is_empty() { url } else { title },
                        rect(r.left + 25., r.top, r.right, r.bottom),
                        12.,
                        ink,
                    );
                }
            }
        }
    }
}

impl App {
    pub(crate) unsafe fn verify_chrome_lines(&mut self) -> Result<bool> {
        let settings = self.settings_open;
        let horizontal = self.preferences.horizontal;
        let folded = self.preferences.collapsed;
        let width = self.preferences.side_width;
        self.settings_open = false;
        self.preferences.horizontal = false;
        self.preferences.collapsed = false;
        self.layout();
        let before = self.bounds();
        let fixture = "https://bookmark-line.aeris.test/";
        library::save(
            &self.library,
            self.spaces.profile,
            library::BOOK,
            fixture,
            "Bookmark fixture",
        )
        .map_err(spaces::database_error)?;
        self.load_chrome_bookmarks()?;
        Item::BookmarksBar.activate(self, 0., 0.)?;
        let first = self.bookmark_cells().first().copied();
        let mut checks = first
            .is_some_and(|(id, r)| id == FIRST_MARK && self.hit(r.left + 4., r.top + 4.) == id)
            && self.bounds().top > before.top;
        Item::BookmarksSide.activate(self, 0., 0.)?;
        checks &= self.bounds().top == before.top && self.pins_top() > 52.;
        let wide = self.bookmark_cells()[0].1;
        Item::BookmarksIcons.activate(self, 0., 0.)?;
        checks &= self.bookmark_cells()[0].1.right < wide.right;
        Item::BookmarksSide.activate(self, 0., 0.)?;
        Item::BookmarksHome.activate(self, 0., 0.)?;
        checks &=
            self.bookmarks_shown() == self.current().is_some_and(|t| t.url == navigation::HOME);
        for item in [
            Item::BookmarksHome,
            Item::BookmarksIcons,
            Item::BookmarksBar,
        ] {
            item.activate(self, 0., 0.)?;
        }
        Item::AddressShown.activate(self, 0., 0.)?;
        let side = self.address_line().unwrap();
        checks &= self.hit(side.left + 8., side.top + 5.) == ADDRESS && self.pins_top() == 84.;
        Item::AddressPlace.activate(self, 0., 0.)?;
        let line = self.address_line().unwrap();
        checks &= line.left >= self.left() && self.bounds().top > before.top;
        checks &= self
            .page_toolbar_buttons()
            .iter()
            .all(|(id, _, r)| self.hit(r.left + 4., r.top + 4.) == *id);
        self.click(line.left + 4., line.top + 4.)?;
        let mut edit = RECT::default();
        GetWindowRect(self.edit, &mut edit)?;
        let mut expected = POINT {
            x: (line.left * self.scale) as i32,
            y: (line.top * self.scale) as i32,
        };
        let _ = ClientToScreen(self.hwnd, &mut expected);
        checks &= self.editing_address_line()
            && IsWindowVisible(self.host).as_bool()
            && IsWindowVisible(self.edit).as_bool()
            && edit.left >= expected.x
            && edit.left < expected.x + (20. * self.scale) as i32
            && edit.top >= expected.y
            && edit.top < expected.y + (15. * self.scale) as i32;
        self.action(Action::HideEdit)?;
        self.preferences.horizontal = true;
        let small = self.address_line().unwrap();
        Item::AddressWidth.activate(self, 0., 0.)?;
        let medium = self.address_line().unwrap();
        checks &= (medium.right - medium.left) >= (small.right - small.left);
        Item::AddressWidth.activate(self, 0., 0.)?;
        Item::AddressPlace.activate(self, 0., 0.)?;
        Item::AddressShown.activate(self, 0., 0.)?;
        self.preferences.horizontal = false;
        Item::FoldIcons.activate(self, 0., 0.)?;
        // This synchronous geometry check samples the settled icon column.
        // The window-capture fixture measures the spring and eased transitions.
        let reduce = self.visual.number(Item::ReduceMotion);
        self.store_visual(&[(Item::ReduceMotion, 1)])?;
        let folded_geometry = (|| -> Result<bool> {
            self.action(Action::Fold)?;
            let matches = self.left() == 52.
                && self
                    .icon_column_cells(false)
                    .first()
                    .is_some_and(|(id, r)| self.hit(r.left + 4., r.top + 4.) == *id);
            self.action(Action::Fold)?;
            Ok(matches)
        })();
        self.store_visual(&[(Item::ReduceMotion, reduce)])?;
        checks &= folded_geometry?;
        Item::FoldIcons.activate(self, 0., 0.)?;
        Item::NarrowIcons.activate(self, 0., 0.)?;
        self.preferences.side_width = 199.;
        checks &= self.left() == 52.;
        self.preferences.side_width = 200.;
        checks &= self.left() == 200.;
        Item::NarrowIcons.activate(self, 0., 0.)?;
        self.preferences.side_width = width;
        self.preferences.horizontal = horizontal;
        self.preferences.collapsed = folded;
        self.settings_open = true;
        let page = self.settings_page;
        let background = self.preferences.background;
        self.settings_page = Page::Themes;
        self.preferences.background = 0;
        self.refresh_home_theme()?;
        let before_palette = native_bubbles::palette();
        let swatches = self.theme_swatches();
        if let Some((id, r)) = swatches.get(3) {
            checks &= self.hit(r.left + 3., r.top + 3.) == *id;
            self.click(r.left + 3., r.top + 3.)?;
            checks &= self.preferences.background == 3;
            let after_palette = native_bubbles::palette();
            let follows = if before_palette.high_contrast {
                after_palette == before_palette
            } else {
                after_palette.background != before_palette.background
                    && after_palette.accent() != before_palette.accent()
            };
            self.smoke_results["theme_chrome_surfaces_pass"] = follows.into();
            checks &= follows;
        } else {
            checks = false;
        }
        self.preferences.background = background;
        self.refresh_home_theme()?;
        self.settings_page = page;
        self.settings_open = settings;
        self.library
            .execute(
                "DELETE FROM entries WHERE kind=? AND url=?",
                rusqlite::params![
                    library::namespace(self.spaces.profile, library::BOOK),
                    fixture
                ],
            )
            .map_err(spaces::database_error)?;
        self.load_chrome_bookmarks()?;
        self.layout();
        self.invalidate();
        Ok(checks)
    }
}
