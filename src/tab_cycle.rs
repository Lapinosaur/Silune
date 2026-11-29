use crate::*;
use workspace_settings::Item;

#[derive(Default)]
pub(crate) struct Cycle {
    pub ids: Vec<u64>,
    started: Option<Instant>,
    selected: Option<u64>,
    pointer: Option<(f32, f32)>,
    pub visible: bool,
}

impl App {
    pub(crate) unsafe fn step_cycle(&mut self, delta: i32) {
        let active = self.tabs[self.active].id;
        let cycle = &mut self.workspace.cycle;
        if !cycle.ids.is_empty() {
            let pos = cycle
                .ids
                .iter()
                .position(|id| Some(*id) == cycle.selected)
                .unwrap_or(0);
            cycle.selected =
                Some(cycle.ids[(pos as i32 + delta).rem_euclid(cycle.ids.len() as i32) as usize]);
            self.reveal_cycle();
            return;
        }
        let home = self
            .split
            .filter(|pair| pair.contains(&active))
            .map_or(active, |pair| pair[0]);
        let ids = self.workspace.cycle_order(&self.tabs, home, self.split);
        if ids.len() < 2 {
            return;
        }
        let selected = Some(ids[delta.rem_euclid(ids.len() as i32) as usize]);
        self.workspace.cycle = Cycle {
            ids,
            selected,
            started: Some(Instant::now()),
            ..Default::default()
        };
        SetTimer(Some(self.hwnd), 73, 30, None);
        let _ = SetFocus(Some(self.hwnd));
    }
    unsafe fn reveal_cycle(&mut self) {
        if self.workspace.cycle.visible {
            self.invalidate();
            return;
        }
        self.workspace.cycle.visible = true;
        let mut start = POINT::default();
        if GetCursorPos(&mut start).is_ok() && ScreenToClient(self.hwnd, &mut start).as_bool() {
            self.workspace.cycle.pointer =
                Some((start.x as f32 / self.scale, start.y as f32 / self.scale));
        }
        if self.private_folder.is_none() {
            for tab in &mut self.tabs {
                if (self.workspace.cycle.ids.contains(&tab.id)
                    || self.split.is_some_and(|p| {
                        p[1] == tab.id && self.workspace.cycle.ids.contains(&p[0])
                    }))
                    && tab.progress.ready
                    && !tab.rest.asleep()
                    && !tab.capturing
                    && tab.picture.is_none()
                {
                    if let Some(web) = &tab.web {
                        tab.capturing =
                            glance::capture(web, self.hwnd, tab.id, tab.generation).is_ok();
                    }
                }
            }
        }
        self.layout();
        self.invalidate();
    }
    pub(crate) unsafe fn finish_cycle(&mut self, commit: bool) -> Result<()> {
        let cycle = std::mem::take(&mut self.workspace.cycle);
        let _ = KillTimer(Some(self.hwnd), 73);
        if cycle.ids.is_empty() {
            return Ok(());
        }
        let chosen = cycle.selected.filter(|_| commit).map(|card| {
            self.split
                .filter(|pair| {
                    pair[0] == card
                        && self.workspace.recency(pair[1]) > self.workspace.recency(card)
                })
                .map_or(card, |pair| pair[1])
        });
        self.layout();
        if let Some(index) = self.tabs.iter().position(|t| Some(t.id) == chosen) {
            return self.action(Action::Select(index));
        }
        self.focus_page();
        self.invalidate();
        Ok(())
    }
    pub(crate) unsafe fn tick_cycle(&mut self) -> Result<()> {
        if self.field_open || self.settings_open {
            return self.finish_cycle(false);
        }
        if GetAsyncKeyState(VK_CONTROL.0 as i32) >= 0 {
            return self.finish_cycle(true);
        }
        if !self.workspace.cycle.visible
            && self
                .workspace
                .cycle
                .started
                .is_some_and(|t| t.elapsed().as_millis() >= 150)
        {
            self.reveal_cycle();
        }
        Ok(())
    }
    pub(crate) unsafe fn hover_cycle(&mut self, x: f32, y: f32) {
        if let Some((start_x, start_y)) = self.workspace.cycle.pointer {
            if (x - start_x).abs() + (y - start_y).abs() <= 2. {
                return;
            }
            self.workspace.cycle.pointer = None;
        }
        let hit = self.hit(x, y);
        if (19000..19032).contains(&hit) {
            let id = self.tabs[(hit - 19000) as usize].id;
            if self.workspace.cycle.selected != Some(id) {
                self.workspace.cycle.selected = Some(id);
                self.invalidate();
            }
        }
    }
    pub(crate) unsafe fn click_cycle(&mut self, x: f32, y: f32) -> Result<()> {
        let hit = self.hit(x, y);
        if (19000..19032).contains(&hit) {
            self.workspace.cycle.selected = Some(self.tabs[(hit - 19000) as usize].id);
            return self.finish_cycle(true);
        }
        let cards = self.cycle_cards();
        if self
            .cycle_panel(&cards)
            .is_some_and(|r| x >= r.left && x < r.right && y >= r.top && y < r.bottom)
        {
            return Ok(());
        }
        self.finish_cycle(false)
    }
    pub(crate) unsafe fn grid_key(&mut self, key: u32) -> Result<bool> {
        if self.workspace.cycle.ids.is_empty() {
            return Ok(false);
        }
        match key {
            0x1b | 0x0d => {
                self.finish_cycle(key == 0x0d)?;
                return Ok(true);
            }
            0x25 | 0x27 => {
                self.step_cycle(if key == 0x25 { -1 } else { 1 });
                return Ok(true);
            }
            0x26 | 0x28 => {
                self.reveal_cycle();
                let cols = self.cycle_columns();
                let cycle = &mut self.workspace.cycle;
                if let Some(i) = cycle.ids.iter().position(|id| Some(*id) == cycle.selected) {
                    let next = if key == 0x26 {
                        i.checked_sub(cols)
                    } else if i + cols < cycle.ids.len() {
                        Some(i + cols)
                    } else if i < cols && cols < cycle.ids.len() {
                        Some(cycle.ids.len() - 1)
                    } else {
                        None
                    };
                    if let Some(n) = next {
                        cycle.selected = Some(cycle.ids[n]);
                    }
                }
                self.invalidate();
                return Ok(true);
            }
            _ => {}
        }
        if GetKeyState(VK_CONTROL.0 as i32) >= 0 || !matches!(key, 0x57 | 0x52 | 0x4d | 0x4f) {
            return Ok(false);
        }
        // While the grid owns the shortcuts they must never reach the underlying page.
        if !self.workspace.on(Item::CycleKeys)
            || GetKeyState(VK_SHIFT.0 as i32) < 0
            || GetKeyState(VK_MENU.0 as i32) < 0
        {
            return Ok(true);
        }
        self.act_on_cycle_card(key)?;
        Ok(true)
    }
    unsafe fn act_on_cycle_card(&mut self, key: u32) -> Result<()> {
        let Some(id) = self.workspace.cycle.selected else {
            return Ok(());
        };
        let partner = self.split.filter(|p| p[0] == id).map(|p| p[1]);
        for target in std::iter::once(id).chain(partner) {
            if key == 0x57 {
                self.close_tab(target)?;
            } else if let Some(web) = self
                .tabs
                .iter()
                .find(|t| t.id == target)
                .and_then(|t| t.web.as_ref())
            {
                match key {
                    0x52 => web.Reload()?,
                    0x4d => {
                        let audio = web.cast::<ICoreWebView2_8>()?;
                        let mut muted = BOOL(0);
                        audio.IsMuted(&mut muted)?;
                        audio.SetIsMuted(!muted.as_bool())?;
                    }
                    _ => {}
                }
            }
        }
        if key == 0x57 {
            let cycle = &mut self.workspace.cycle;
            let old = cycle.ids.iter().position(|n| *n == id).unwrap_or(0);
            let home = cycle.ids.first().copied();
            cycle.ids.retain(|n| self.tabs.iter().any(|t| t.id == *n));
            if cycle.ids.len() < 2 || cycle.ids.first().copied() != home {
                self.finish_cycle(false)?;
            } else if !cycle.ids.contains(&id) {
                cycle.selected = Some(cycle.ids[old % cycle.ids.len()]);
            }
        }
        self.invalidate();
        Ok(())
    }
    fn cycle_columns(&self) -> usize {
        self.workspace.cycle.ids.len().clamp(1, 5)
    }
    pub(crate) fn cycle_cards(
        &self,
    ) -> Vec<(
        usize,
        windows::Win32::Graphics::Direct2D::Common::D2D_RECT_F,
    )> {
        if !self.workspace.cycle.visible {
            return vec![];
        }
        let cards: Vec<_> = self
            .workspace
            .cycle
            .ids
            .iter()
            .filter_map(|id| self.tabs.iter().position(|t| t.id == *id))
            .collect();
        if cards.is_empty() {
            return vec![];
        }
        let cols = cards.len().min(5);
        let rows = cards.len().div_ceil(cols);
        let width = ((self.width - 64. - 8. * (cols - 1) as f32) / cols as f32).clamp(24., 176.);
        let height = ((width - 16.) * 0.62 + 39.).min(((self.height - 70.) / rows as f32).max(44.));
        let x0 = (self.width - width * cols as f32 - 8. * (cols - 1) as f32) / 2.;
        let legend = if self.workspace.on(Item::CycleKeys) {
            24.
        } else {
            0.
        };
        let y0 = (self.height - height * rows as f32 - 8. * (rows - 1) as f32 - legend) / 2.;
        cards
            .into_iter()
            .enumerate()
            .map(|(n, i)| {
                let x = x0 + (n % cols) as f32 * (width + 8.);
                let y = y0 + (n / cols) as f32 * (height + 8.);
                (i, rect(x, y, x + width, y + height))
            })
            .collect()
    }
    fn cycle_panel(
        &self,
        cards: &[(
            usize,
            windows::Win32::Graphics::Direct2D::Common::D2D_RECT_F,
        )],
    ) -> Option<windows::Win32::Graphics::Direct2D::Common::D2D_RECT_F> {
        let (_, first) = cards.first()?;
        let (_, last) = cards.last()?;
        let right = cards
            .iter()
            .map(|(_, r)| r.right)
            .fold(first.right, f32::max);
        let legend = if self.workspace.on(Item::CycleKeys) {
            24.
        } else {
            0.
        };
        Some(rect(
            first.left - 12.,
            first.top - 12.,
            right + 12.,
            last.bottom + 12. + legend,
        ))
    }
    pub(crate) unsafe fn paint_cycle(&self, ink: u32) {
        if !self.workspace.cycle.visible {
            return;
        }
        let g = &self.graphics;
        let cards = self.cycle_cards();
        let Some(panel) = self.cycle_panel(&cards) else {
            return;
        };
        g.panel(rect(0., 0., self.width, self.height), 0., 0x000000, 0.12);
        let ground = if self.preferences.dark {
            0x252528
        } else {
            0xfafafa
        };
        g.panel(panel, 12., ground, 1.);
        g.border(panel, 12., ink, 0.16);
        if self.workspace.on(Item::CycleKeys) {
            g.text(
                "Ctrl+W  Close     Ctrl+R  Reload     Ctrl+M  Mute",
                rect(
                    panel.left + 12.,
                    panel.bottom - 34.,
                    panel.right - 12.,
                    panel.bottom - 10.,
                ),
                10.5,
                ink,
            );
        }
        for (i, r) in cards {
            let tab = &self.tabs[i];
            if Some(tab.id) == self.workspace.cycle.selected {
                g.panel(r, 8., ink, 0.09);
            }
            let fg = ink;
            let frame = rect(r.left + 7., r.top + 5., r.right - 7., r.bottom - 24.);
            let draw = |tab: &Tab, frame| {
                let image = tab
                    .picture
                    .as_ref()
                    .filter(|_| self.private_folder.is_none())
                    .and_then(|wic| g.context.CreateBitmapFromWicBitmap(wic, None).ok());
                if let Some(image) = image {
                    g.image(&image, frame);
                } else {
                    g.monogram(&tab.monogram(), frame, 17., fg);
                }
            };
            if let Some(other) = self
                .split
                .filter(|pair| pair[0] == tab.id)
                .and_then(|pair| self.tabs.iter().find(|t| t.id == pair[1]))
            {
                let mid = (frame.left + frame.right) / 2.;
                draw(tab, rect(frame.left, frame.top, mid - 1., frame.bottom));
                draw(other, rect(mid + 1., frame.top, frame.right, frame.bottom));
            } else {
                draw(tab, frame);
            }
            g.text(
                &tab.title,
                rect(r.left + 7., r.bottom - 23., r.right - 7., r.bottom - 2.),
                11.,
                fg,
            );
        }
    }
}

impl App {
    pub(crate) unsafe fn verify_cycle_gesture(&mut self) -> Result<Option<bool>> {
        const PAGE: &str = "https://allowed.aeris.test/index.html";
        if self.smoke_step == 1 {
            let Some(home) = self.current().filter(|t| t.web.is_some()).map(|t| t.id) else {
                return Ok(None);
            };
            for setting in [Item::Lazy, Item::BehindFirst, Item::CycleKeys] {
                if !self.workspace.on(setting) {
                    setting.activate(self)?;
                }
            }
            let older = self.next_id;
            self.open_site_link(home, format!("{PAGE}?older"), true, false)?;
            let newest = self.next_id;
            self.open_site_link(home, format!("{PAGE}?newest"), true, false)?;
            self.action(Action::Cycle(1))?;
            let frozen = self.workspace.cycle.ids.clone();
            let priority = frozen.starts_with(&[home, newest, older])
                && self.workspace.cycle.selected == Some(newest);
            self.action(Action::Cycle(1))?;
            let deferred = self.workspace.cycle.selected == Some(older)
                && self.current().is_some_and(|t| t.id == home)
                && self
                    .tabs
                    .iter()
                    .filter(|t| t.id == older || t.id == newest)
                    .all(|t| t.web.is_none() && !t.requested.get());
            self.grid_key(VK_ESCAPE.0 as u32)?;
            self.action(Action::Cycle(-1))?;
            let cancelled =
                self.workspace.cycle.ids == frozen && self.current().is_some_and(|t| t.id == home);
            self.finish_cycle(false)?;
            self.action(Action::Cycle(1))?;
            self.reveal_cycle();
            let cards = self.cycle_cards();
            let r = cards
                .iter()
                .find(|(i, _)| self.tabs[*i].id == older)
                .ok_or_else(|| Error::from(E_FAIL))?
                .1;
            let center = ((r.left + r.right) / 2., (r.top + r.bottom) / 2.);
            self.workspace.cycle.pointer = Some(center);
            self.hover_cycle(center.0, center.1);
            let still = self.workspace.cycle.selected == Some(newest);
            self.hover_cycle(center.0 + 4., center.1);
            let hover = self.workspace.cycle.selected == Some(older);
            self.click_cycle(0., 0.)?;
            let outside =
                self.workspace.cycle.ids.is_empty() && self.current().is_some_and(|t| t.id == home);
            self.action(Action::Cycle(1))?;
            self.reveal_cycle();
            self.click_cycle(center.0, center.1)?;
            self.smoke_results["cycle_background_order_pass"] = priority.into();
            self.smoke_results["cycle_deferred_page_and_escape_pass"] =
                (deferred && cancelled).into();
            self.smoke_results["cycle_hover_click_and_outside_pass"] =
                (still && hover && outside && self.current().is_some_and(|t| t.id == older)).into();
            self.smoke_step = 2;
        } else if self.smoke_step == 2 && self.current().is_some_and(|t| t.progress.ready) {
            let chosen = self.current().unwrap().id;
            let home = self.tabs[0].id;
            self.action(Action::Select(0))?;
            self.action(Action::Cycle(1))?;
            self.reveal_cycle();
            let tab = self
                .tabs
                .iter()
                .find(|t| t.id == chosen)
                .ok_or_else(|| Error::from(E_FAIL))?;
            let web = tab
                .web
                .as_ref()
                .ok_or_else(|| Error::from(E_FAIL))?
                .cast::<ICoreWebView2_8>()?;
            let mut was = BOOL(0);
            web.IsMuted(&mut was)?;
            self.act_on_cycle_card(0x4d)?;
            let mut now = BOOL(0);
            web.IsMuted(&mut now)?;
            let selected = Some(chosen) == self.workspace.cycle.selected;
            self.act_on_cycle_card(0x57)?;
            let removed = self.tabs.iter().all(|t| t.id != chosen)
                && self.current().is_some_and(|t| t.id == home);
            self.finish_cycle(false)?;
            self.smoke_results["cycle_targeted_card_actions_pass"] =
                (selected && now.as_bool() != was.as_bool() && removed).into();
            let buddy = self
                .tabs
                .iter()
                .find(|t| t.id != home)
                .ok_or_else(|| Error::from(E_FAIL))?
                .id;
            self.split = Some([home, buddy]);
            self.append_tab(navigation::DEMO_URL.to_owned())?;
            let outside = self.tabs.len() - 1;
            let right = self.tabs.iter().position(|t| t.id == buddy).unwrap();
            self.action(Action::Select(right))?;
            self.action(Action::Select(outside))?;
            self.action(Action::Cycle(1))?;
            let one_pair = self.workspace.cycle.ids.contains(&home)
                && !self.workspace.cycle.ids.contains(&buddy);
            self.reveal_cycle();
            self.paint()?;
            self.finish_cycle(true)?;
            let restored = self.current().is_some_and(|t| t.id == buddy);
            self.split = None;
            self.smoke_results["cycle_split_pair_is_one_card_pass"] = (one_pair && restored).into();
            return Ok(Some(self.smoke_results.as_object().is_some_and(|m| {
                m.iter()
                    .filter(|(k, _)| k.starts_with("cycle_"))
                    .all(|(_, v)| v == true)
            })));
        }
        Ok(None)
    }
}
