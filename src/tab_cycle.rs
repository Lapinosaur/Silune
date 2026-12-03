use crate::*;
use workspace_settings::Item;

impl Tab {
    pub(super) unsafe fn set_muted(&self, muted: bool) -> Result<()> {
        if let Some(web) = &self.web {
            web.cast::<ICoreWebView2_8>()?.SetIsMuted(muted)?;
        }
        self.muted.set(muted);
        Ok(())
    }
}

// Local tab IDs count up from one. Remote IDs count down and stay fixed during a gesture.
const MAX_COMPACT: usize = 9;
const COMPACT_HIT: usize = 32;

struct CompactCard {
    hwnd: HWND,
    title: String,
}
impl CompactCard {
    unsafe fn discover(app: &App) -> Vec<Self> {
        if app.private_folder.is_some() {
            return Vec::new();
        }
        quit::peer_windows(app.hwnd)
            .into_iter()
            .filter(|hwnd| external_links::compact_peer(app, *hwnd, 0))
            .take(MAX_COMPACT)
            .map(|hwnd| {
                let mut caption = [0u16; 256];
                let used = GetWindowTextW(hwnd, &mut caption);
                let title = String::from_utf16_lossy(&caption[..used as usize]);
                let title = title.trim_end_matches(" — Silune");
                Self {
                    hwnd,
                    title: if title.is_empty() || title == "Silune" {
                        "Compact window".into()
                    } else {
                        title.into()
                    },
                }
            })
            .collect()
    }
}

#[derive(Default)]
pub(crate) struct Cycle {
    pub ids: Vec<u64>,
    started: Option<Instant>,
    selected: Option<u64>,
    compact: Vec<CompactCard>,
    consumed_key: Option<u32>,
    pointer: Option<(f32, f32)>,
    pub visible: bool,
}

impl Cycle {
    fn compact_index(&self, id: u64) -> Option<usize> {
        let i = usize::try_from(u64::MAX - id).ok()?;
        (i < self.compact.len()).then_some(i)
    }
}

impl App {
    fn cycle_hit_id(&self, hit: i32) -> Option<u64> {
        let i = usize::try_from(hit - 19000).ok()?;
        if i < COMPACT_HIT {
            return self.tabs.get(i).map(|tab| tab.id);
        }
        let i = i - COMPACT_HIT;
        self.workspace
            .cycle
            .compact
            .get(i)
            .map(|_| u64::MAX - i as u64)
    }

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
        let mut ids = self.workspace.cycle_order(&self.tabs, home, self.split);
        let compact = CompactCard::discover(self);
        ids.extend((0..compact.len()).map(|i| u64::MAX - i as u64));
        if ids.len() < 2 {
            return;
        }
        let selected = Some(ids[delta.rem_euclid(ids.len() as i32) as usize]);
        self.workspace.cycle = Cycle {
            ids,
            compact,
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
            let active = self.current().map(|tab| tab.id);
            for tab in &mut self.tabs {
                if (self.workspace.cycle.ids.contains(&tab.id)
                    || self.split.is_some_and(|p| {
                        p[1] == tab.id && self.workspace.cycle.ids.contains(&p[0])
                    }))
                    && tab.progress.ready
                    && !tab.rest.asleep()
                    && !tab.capturing
                    && (Some(tab.id) == active || tab.picture.is_none())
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
        // A final-card action can dismiss the panel before Windows sends the next key repeat.
        self.workspace.cycle.consumed_key = cycle.consumed_key;
        let _ = KillTimer(Some(self.hwnd), 73);
        if cycle.ids.is_empty() {
            return Ok(());
        }
        let peer = cycle
            .selected
            .filter(|_| commit)
            .and_then(|id| cycle.compact_index(id))
            .map(|i| cycle.compact[i].hwnd);
        let chosen = cycle.selected.filter(|_| commit).map(|card| {
            self.split
                .filter(|pair| {
                    pair[0] == card
                        && self.workspace.recency(pair[1]) > self.workspace.recency(card)
                })
                .map_or(card, |pair| pair[1])
        });
        self.layout();
        if let Some(peer) = peer.filter(|peer| external_links::compact_peer(self, *peer, 0)) {
            if IsIconic(peer).as_bool() {
                let _ = ShowWindow(peer, SW_RESTORE);
            }
            let _ = SetForegroundWindow(peer);
            self.invalidate();
            return Ok(());
        }
        if let Some(index) = self.tabs.iter().position(|t| Some(t.id) == chosen) {
            return self.action(Action::Select(index));
        }
        if GetActiveWindow() == self.hwnd {
            self.focus_page();
        }
        self.invalidate();
        Ok(())
    }
    pub(crate) unsafe fn tick_cycle(&mut self) -> Result<()> {
        if self.field_open || self.settings_open {
            return self.finish_cycle(false);
        }
        if GetKeyState(VK_CONTROL.0 as i32) >= 0 {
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
        if let Some(id) = self.cycle_hit_id(hit) {
            if self.workspace.cycle.selected != Some(id) {
                self.workspace.cycle.selected = Some(id);
                self.invalidate();
            }
        }
    }
    pub(crate) unsafe fn click_cycle(&mut self, x: f32, y: f32) -> Result<()> {
        let hit = self.hit(x, y);
        if let Some(id) = self.cycle_hit_id(hit) {
            self.workspace.cycle.selected = Some(id);
            return self.finish_cycle(true);
        }
        let cards = self.cycle_cards();
        if self.workspace.on(Item::CycleKeys) {
            if let Some(panel) = self.cycle_panel(&cards) {
                for (key, _, region) in self.cycle_actions(panel) {
                    if x >= region.left && x < region.right && y >= region.top && y < region.bottom
                    {
                        return self.act_on_cycle_card(key);
                    }
                }
            }
        }
        if self
            .cycle_panel(&cards)
            .is_some_and(|r| x >= r.left && x < r.right && y >= r.top && y < r.bottom)
        {
            return Ok(());
        }
        self.finish_cycle(false)
    }
    pub(crate) unsafe fn grid_key(&mut self, key: u32, repeated: bool) -> Result<bool> {
        if repeated && self.workspace.cycle.consumed_key == Some(key) {
            return Ok(true);
        }
        if !repeated && self.workspace.cycle.consumed_key == Some(key) {
            self.workspace.cycle.consumed_key = None;
        }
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
                let cards = self.cycle_cards();
                if let Some((_, current)) = cards.iter().find(|(hit, _)| {
                    self.cycle_hit_id(19000 + *hit as i32) == self.workspace.cycle.selected
                }) {
                    let next = cards
                        .iter()
                        .filter(|(_, r)| {
                            if key == 0x26 {
                                r.top < current.top
                            } else {
                                r.top > current.top
                            }
                        })
                        .min_by(|(_, a), (_, b)| {
                            (a.top - current.top)
                                .abs()
                                .total_cmp(&(b.top - current.top).abs())
                                .then_with(|| {
                                    (a.left - current.left)
                                        .abs()
                                        .total_cmp(&(b.left - current.left).abs())
                                })
                        });
                    if let Some((hit, _)) = next {
                        self.workspace.cycle.selected = self.cycle_hit_id(19000 + *hit as i32);
                    }
                }
                self.invalidate();
                return Ok(true);
            }
            _ => {}
        }
        // Tab continues the frozen ring. Modifier messages belong to the ongoing chord.
        if matches!(key, 0x09 | 0x10 | 0x11 | 0x12 | 0xa0..=0xa5) {
            return Ok(false);
        }
        let card_key = GetKeyState(VK_CONTROL.0 as i32) < 0
            && GetKeyState(VK_SHIFT.0 as i32) >= 0
            && GetKeyState(VK_MENU.0 as i32) >= 0
            && matches!(key, 0x57 | 0x52 | 0x4d | 0x4f);
        if card_key {
            self.workspace.cycle.consumed_key = Some(key);
        }
        if card_key && self.workspace.on(Item::CycleKeys) {
            if !repeated {
                self.act_on_cycle_card(key)?;
            }
            return Ok(true);
        }
        self.finish_cycle(false)?;
        // A disabled card action must not close or reload the underlying active tab.
        Ok(card_key)
    }
    unsafe fn act_on_cycle_card(&mut self, key: u32) -> Result<()> {
        let Some(id) = self.workspace.cycle.selected else {
            return Ok(());
        };
        if let Some(i) = self.workspace.cycle.compact_index(id) {
            let peer = self.workspace.cycle.compact[i].hwnd;
            let handled = external_links::compact_peer(self, peer, key as u8);
            if handled && key == 0x4f {
                self.finish_cycle(false)?;
                let _ = SetForegroundWindow(peer);
            } else if !handled || key == 0x57 {
                let cycle = &mut self.workspace.cycle;
                let pos = cycle.ids.iter().position(|n| *n == id).unwrap_or(0);
                cycle.ids.retain(|n| *n != id);
                if cycle.ids.len() < 2 {
                    self.finish_cycle(false)?;
                } else {
                    cycle.selected = Some(cycle.ids[pos % cycle.ids.len()]);
                }
            }
            self.invalidate();
            return Ok(());
        }
        if self.quick_window
            && self.current().is_some_and(|t| t.id == id)
            && matches!(key, 0x57 | 0x4f)
        {
            self.finish_cycle(false)?;
            return self.compact_card_action(key);
        }
        let partner = self.split.filter(|p| p[0] == id).map(|p| p[1]);
        for target in std::iter::once(id).chain(partner) {
            if key == 0x57 {
                self.close_tab(target)?;
            } else if let Some(tab) = self.tabs.iter().find(|t| t.id == target) {
                match key {
                    0x52 => {
                        self.wake_tab(tab)?;
                        if let Some(web) = &tab.web {
                            web.Reload()?;
                        }
                    }
                    0x4d => tab.set_muted(!tab.muted.get())?,
                    _ => {}
                }
            }
        }
        if key == 0x57 {
            let cycle = &mut self.workspace.cycle;
            let old = cycle.ids.iter().position(|n| *n == id).unwrap_or(0);
            let home = cycle.ids.first().copied();
            let peers = cycle.compact.len() as u64;
            cycle
                .ids
                .retain(|n| u64::MAX - *n < peers || self.tabs.iter().any(|t| t.id == *n));
            if cycle.ids.len() < 2 || cycle.ids.first().copied() != home {
                self.finish_cycle(false)?;
            } else if !cycle.ids.contains(&id) {
                cycle.selected = Some(cycle.ids[old % cycle.ids.len()]);
            }
        }
        self.invalidate();
        Ok(())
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
            .filter_map(|id| {
                self.workspace
                    .cycle
                    .compact_index(*id)
                    .map(|i| COMPACT_HIT + i)
                    .or_else(|| self.tabs.iter().position(|t| t.id == *id))
            })
            .collect();
        if cards.is_empty() {
            return vec![];
        }
        let local = cards.partition_point(|hit| *hit < COMPACT_HIT);
        let remote = cards.len() - local;
        let cols = local.max(remote).clamp(1, 5);
        let local_rows = local.div_ceil(cols);
        let rows = local_rows + remote.div_ceil(cols);
        let heading = if remote > 0 { 24. } else { 0. };
        let width = ((self.width - 64. - 8. * (cols - 1) as f32) / cols as f32).clamp(24., 176.);
        let height = ((width - 16.) * 0.62 + 39.)
            .min(((self.height - 70. - heading - 8. * (rows - 1) as f32) / rows as f32).max(44.));
        let x0 = (self.width - width * cols as f32 - 8. * (cols - 1) as f32) / 2.;
        let legend = if self.workspace.on(Item::CycleKeys) {
            24.
        } else {
            0.
        };
        let y0 =
            (self.height - height * rows as f32 - 8. * (rows - 1) as f32 - legend - heading) / 2.;
        cards
            .into_iter()
            .enumerate()
            .map(|(n, i)| {
                let (index, first_row, inset) = if n < local {
                    (n, 0, 0.)
                } else {
                    (n - local, local_rows, heading)
                };
                let x = x0 + (index % cols) as f32 * (width + 8.);
                let y = y0 + (first_row + index / cols) as f32 * (height + 8.) + inset;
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
    fn cycle_actions(
        &self,
        panel: windows::Win32::Graphics::Direct2D::Common::D2D_RECT_F,
    ) -> Vec<(
        u32,
        &'static str,
        windows::Win32::Graphics::Direct2D::Common::D2D_RECT_F,
    )> {
        let mut actions = vec![(0x57, "Close"), (0x52, "Reload"), (0x4d, "Mute")];
        if self.workspace.cycle.selected.is_some_and(|id| {
            self.workspace.cycle.compact_index(id).is_some()
                || (self.quick_window && self.current().is_some_and(|t| t.id == id))
        }) {
            actions.push((0x4f, "Keep"));
        }
        let width = ((panel.right - panel.left - 24.) / actions.len() as f32).min(100.);
        actions
            .into_iter()
            .enumerate()
            .map(|(i, (key, name))| {
                let x = panel.left + 12. + i as f32 * width;
                (
                    key,
                    name,
                    rect(x, panel.bottom - 34., x + width, panel.bottom - 8.),
                )
            })
            .collect()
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
        let ground = native_bubbles::rgb(native_bubbles::palette().background);
        g.panel(panel, 12., ground, 1.);
        g.border(panel, 12., ink, 0.16);
        if self.workspace.on(Item::CycleKeys) {
            for (key, label, region) in self.cycle_actions(panel) {
                let chord = match key {
                    0x57 => "Ctrl+W",
                    0x52 => "Ctrl+R",
                    0x4f => "Ctrl+O",
                    _ => "Ctrl+M",
                };
                let span = keycaps::d2d(g, chord, region, false, false);
                g.text(
                    label,
                    rect(
                        region.left + span + 4.,
                        region.top,
                        region.right,
                        region.bottom,
                    ),
                    10.5,
                    ink,
                );
            }
        }
        if let Some((_, first)) = cards.iter().find(|(hit, _)| *hit >= COMPACT_HIT) {
            g.text(
                "Compact windows",
                rect(
                    first.left + 8.,
                    first.top - 24.,
                    panel.right - 10.,
                    first.top,
                ),
                12.,
                ink,
            );
        }
        for (i, r) in cards {
            if let Some(index) = i.checked_sub(COMPACT_HIT) {
                let card = &self.workspace.cycle.compact[index];
                if self.workspace.cycle.selected == Some(u64::MAX - index as u64) {
                    g.panel(r, 8., ink, 0.09);
                }
                let frame = rect(r.left + 8., r.top + 8., r.right - 8., r.bottom - 31.);
                g.panel(frame, graphics::preview_radius(frame), ink, 0.04);
                g.icon(
                    graphics::Icon::Sidebar,
                    (frame.left + frame.right) * 0.5,
                    (frame.top + frame.bottom) * 0.5,
                    20.,
                    ink,
                );
                g.text(
                    &card.title,
                    rect(r.left + 8., r.bottom - 24., r.right - 8., r.bottom - 6.),
                    11.5,
                    ink,
                );
                continue;
            }
            let tab = &self.tabs[i];
            if Some(tab.id) == self.workspace.cycle.selected {
                g.panel(r, 8., ink, 0.09);
            }
            let frame = rect(r.left + 8., r.top + 8., r.right - 8., r.bottom - 31.);
            let mark =
                |tab: &Tab, frame: windows::Win32::Graphics::Direct2D::Common::D2D_RECT_F, size| {
                    if let Some(icon) = tab
                        .icon
                        .for_pixels((frame.right - frame.left) * self.scale)
                        .filter(|_| !self.preferences.tab_letters)
                    {
                        g.favicon(icon, frame, 1.);
                    } else {
                        g.monogram(&tab.monogram(), frame, size, ink);
                    }
                };
            let draw =
                |tab: &Tab, frame: windows::Win32::Graphics::Direct2D::Common::D2D_RECT_F| {
                    if frame.right <= frame.left || frame.bottom <= frame.top {
                        return;
                    }
                    let image = tab
                        .picture
                        .as_ref()
                        .filter(|_| self.private_folder.is_none())
                        .and_then(|wic| g.context.CreateBitmapFromWicBitmap(wic, None).ok());
                    if let Some(image) = image {
                        g.cover(&image, frame);
                    } else {
                        g.panel(frame, 0., ink, 0.04);
                        let x = (frame.left + frame.right) * 0.5;
                        let y = (frame.top + frame.bottom) * 0.5;
                        let half = 13f32
                            .min((frame.right - frame.left).min(frame.bottom - frame.top) * 0.5);
                        mark(tab, rect(x - half, y - half, x + half, y + half), 17.);
                    }
                };
            let other = self
                .split
                .filter(|pair| pair[0] == tab.id)
                .and_then(|pair| self.tabs.iter().find(|t| t.id == pair[1]));
            g.with_preview_clip(frame, || {
                if let Some(other) = other {
                    let mid = (frame.left + frame.right) / 2.;
                    draw(tab, rect(frame.left, frame.top, mid - 1., frame.bottom));
                    draw(other, rect(mid + 1., frame.top, frame.right, frame.bottom));
                } else {
                    draw(tab, frame);
                }
            });
            let mut label = rect(r.left + 8., r.bottom - 24., r.right - 8., r.bottom - 6.);
            let center = (label.top + label.bottom) * 0.5;
            if !self.preferences.tab_letters && tab.url != navigation::HOME {
                mark(
                    tab,
                    rect(label.left, center - 6.5, label.left + 13., center + 6.5),
                    10.,
                );
                label.left += 19.;
            }
            if tab.muted.get() || other.is_some_and(|t| t.muted.get()) {
                g.icon(graphics::Icon::Muted, label.right - 5., center, 10., ink);
                label.right -= 16.;
            }
            if label.right > label.left {
                let caption = other.map(|other| format!("{} · {}", tab.title, other.title));
                g.text(caption.as_deref().unwrap_or(&tab.title), label, 11.5, ink);
            }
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
            self.grid_key(VK_ESCAPE.0 as u32, false)?;
            self.action(Action::Cycle(-1))?;
            let cancelled =
                self.workspace.cycle.ids == frozen && self.current().is_some_and(|t| t.id == home);
            self.finish_cycle(false)?;
            self.action(Action::Cycle(1))?;
            self.reveal_cycle();
            let cards = self.cycle_cards();
            let r = cards
                .iter()
                .find(|(i, _)| self.tabs.get(*i).is_some_and(|t| t.id == older))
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
