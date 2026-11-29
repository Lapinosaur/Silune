//! Appearance behaviours that depend on pointer position, system power or a live page.
use crate::visual_settings::Item;
use crate::*;
use std::time::{Duration, Instant};

/// The one-dimensional spring along the tab row, using Search's pull and damping.
#[derive(Clone, Copy)]
pub(crate) struct LensMotion {
    start: Instant,
    offset: f32,
    velocity: f32,
}
impl LensMotion {
    pub(crate) fn retarget(previous: Option<Self>, delta: f32) -> Self {
        let (offset, velocity) = previous.map_or((0., 0.), |m| m.sample());
        Self {
            start: Instant::now(),
            offset: delta + offset,
            velocity,
        }
    }
    pub(crate) fn sample(self) -> (f32, f32) {
        self.at(self.start.elapsed().as_secs_f32())
    }
    fn at(self, t: f32) -> (f32, f32) {
        let decay = 13.5_f32;
        let frequency = (320. - decay * decay).sqrt();
        let b = (self.velocity + decay * self.offset) / frequency;
        let (sin, cos) = (frequency * t).sin_cos();
        let envelope = (-decay * t).exp();
        let offset = self.offset * cos + b * sin;
        (
            envelope * offset,
            envelope * (frequency * (b * cos - self.offset * sin) - decay * offset),
        )
    }
    pub(crate) fn settled(self) -> bool {
        let (offset, velocity) = self.sample();
        offset.abs() <= 0.25 && velocity.abs() <= 4.
    }
}

const EDGE_TIMER: usize = 17;
const SLIDE_TIMER: usize = 18;

#[repr(C)]
#[derive(Default)]
struct PowerStatus {
    ac: u8,
    battery: u8,
    percent: u8,
    saver: u8,
    seconds: u32,
    full_seconds: u32,
}
#[link(name = "kernel32")]
unsafe extern "system" {
    fn GetSystemPowerStatus(status: *mut PowerStatus) -> i32;
}

#[derive(Default)]
pub(crate) struct Effects {
    pub(crate) edge_open: bool,
    slide: Option<(Instant, f32, f32)>,
    pub(crate) power_saver: bool,
}

impl App {
    pub(crate) unsafe fn select_glass_style(&mut self, style: preferences::GlassStyle) {
        self.preferences.glass_style = style;
        self.preferences.material = style.material();
        self.backdrop();
        self.invalidate();
    }
    pub(crate) fn liquid_selection(&self) -> bool {
        !self.preferences.plain_tabs
            && !self.icon_column()
            && self.current().is_some_and(|tab| {
                !self.split.is_some_and(|pair| pair.contains(&tab.id))
                    && (!tab.pinned || (!self.preferences.horizontal && self.listed(tab)))
            })
    }
    pub(crate) fn edge_mode(&self) -> bool {
        self.visual.on(Item::AutoHide)
            && !self.preferences.horizontal
            && !self.settings_open
            && self.fullscreen_tab().is_none()
    }
    pub(crate) fn column_hidden(&self) -> bool {
        self.preferences.collapsed || (self.edge_mode() && !self.effects.edge_open)
    }
    pub(crate) fn expanded_column(&self) -> bool {
        !self.preferences.horizontal && !self.column_hidden() && !self.icon_column()
    }
    pub(crate) fn target_left(&self) -> f32 {
        if self.preferences.horizontal || (self.column_hidden() && !self.icon_column()) {
            if self.edge_mode() {
                self.card_gap().max(3.)
            } else {
                self.card_gap()
            }
        } else {
            self.side_width()
        }
    }
    pub(crate) fn animated_left(&self) -> f32 {
        self.effects.slide.map_or_else(
            || self.target_left(),
            |(start, from, to)| {
                let t = (start.elapsed().as_secs_f32() / 0.16).clamp(0., 1.);
                from + (to - from) * (t * t * (3. - 2. * t))
            },
        )
    }
    pub(crate) fn column_paint_shift(&self) -> Option<f32> {
        let (_, from, to) = self.effects.slide?;
        (!self.preferences.horizontal && !self.icon_column() && from.max(to) > 52.)
            .then(|| self.animated_left() - self.side_width())
    }
    pub(crate) unsafe fn slide_column(&mut self, from: f32) {
        let target = self.target_left();
        self.effects.slide = None;
        if self.visual.on(Item::Slides) && self.chrome_motion() && (from - target).abs() > 1. {
            self.effects.slide = Some((Instant::now(), from, target));
            SetTimer(Some(self.hwnd), SLIDE_TIMER, 16, None);
        }
    }
    pub(crate) unsafe fn sync_effects(&mut self) {
        if self.visual.on(Item::AutoHide) {
            SetTimer(Some(self.hwnd), EDGE_TIMER, 75, None);
        } else {
            let _ = KillTimer(Some(self.hwnd), EDGE_TIMER);
            self.effects.edge_open = false;
        }
        if !self.visual.on(Item::Slides) || !self.chrome_motion() {
            self.effects.slide = None;
            let _ = KillTimer(Some(self.hwnd), SLIDE_TIMER);
        }
        self.refresh_power();
    }
    pub(crate) fn refresh_power(&mut self) {
        let mut status = PowerStatus::default();
        self.effects.power_saver =
            unsafe { GetSystemPowerStatus(&mut status) } != 0 && status.saver == 1;
    }
    pub(crate) unsafe fn handle_visual_timer(&mut self, timer: usize) -> bool {
        match timer {
            EDGE_TIMER => {
                if !self.edge_mode()
                    || self.preferences.collapsed
                    || self.dragging_side
                    || IsIconic(self.hwnd).as_bool()
                {
                    return true;
                }
                let mut p = POINT::default();
                if GetCursorPos(&mut p).is_err() {
                    return true;
                }
                if !ScreenToClient(self.hwnd, &mut p).as_bool() {
                    return true;
                }
                let x = self.distance_from_column_edge(p.x as f32 / self.scale);
                let y = p.y as f32 / self.scale;
                let next = y >= 0.
                    && y < self.height
                    && x >= 0.
                    && x < if self.effects.edge_open {
                        self.side_width() + 8.
                    } else {
                        6.
                    }
                    && GetForegroundWindow() == self.hwnd;
                if next != self.effects.edge_open {
                    let from = self.animated_left();
                    self.effects.edge_open = next;
                    self.slide_column(from);
                    self.layout();
                    self.invalidate();
                }
            }
            SLIDE_TIMER => {
                if self
                    .effects
                    .slide
                    .is_none_or(|(start, _, _)| start.elapsed() >= Duration::from_millis(160))
                {
                    self.effects.slide = None;
                    let _ = KillTimer(Some(self.hwnd), SLIDE_TIMER);
                }
                self.layout();
                self.invalidate();
            }
            _ => return false,
        }
        true
    }
    pub(crate) unsafe fn apply_page_appearance(&self, tab: &Tab) -> Result<()> {
        if !tab.url.starts_with("https://") && !tab.url.starts_with("http://") {
            return Ok(());
        }
        if let Some(web) = &tab.web {
            let dark = self.preferences.dark && self.visual.on(Item::DarkenPages);
            let fade = self.visual.on(Item::FadeScrollbars);
            let mut code = page_rules(dark, fade);
            if dark {
                if let Some(host) = crate::site_card::dusk_host(&tab.url) {
                    let choice = self.site_dusk_choice(tab.profile, &host)?;
                    let config = serde_json::json!({"on": true, "mode": "colours", "filter": host != "docs.google.com", "host": host, "choice": choice});
                    code.push_str(
                        include_str!("../target/web/dusk.js")
                            .trim_end()
                            .trim_end_matches(';'),
                    );
                    code.push_str(&format!("({config});"));
                }
            } else {
                code.push_str("window.__officeDusk?.update({on:false});");
            }
            web.ExecuteScript(PCWSTR(wide(&code).as_ptr()), None)?;
        }
        Ok(())
    }
}

fn page_rules(dark: bool, fade: bool) -> String {
    include_str!("../target/web/page-appearance.js")
        .replace("DARKEN", if dark { "true" } else { "false" })
        .replace("FADE", if fade { "true" } else { "false" })
}
impl App {
    pub(crate) unsafe fn probe_page_appearance(&self) -> Result<()> {
        let web = self
            .current()
            .and_then(|t| t.web.as_ref())
            .ok_or_else(|| Error::from(E_FAIL))?;
        let both = serde_json::to_string(&page_rules(true, true))
            .map_err(|e| Error::new(E_FAIL, e.to_string()))?;
        let clear = serde_json::to_string(&page_rules(false, false))
            .map_err(|e| Error::new(E_FAIL, e.to_string()))?;
        let script = format!(
            r#"(()=>{{const f=document.createElement('iframe');f.style.display='none';document.body.append(f);try{{
        const w=f.contentWindow,d=w.document;d.body.style.background='white';w.eval({both});
        const dark=w.getComputedStyle(d.documentElement).filter.includes('invert');
        d.dispatchEvent(new w.Event('scroll'));const scroll=d.documentElement.hasAttribute('data-aeris-scrolling');
        w.eval({clear});const removed=!d.getElementById('aeris-appearance-sheet')&&!d.documentElement.hasAttribute('data-aeris-scrolling');
        d.body.style.background='black';w.eval({both});return dark&&scroll&&removed&&w.getComputedStyle(d.documentElement).filter==='none';
        }}finally{{f.remove();}}}})()"#
        );
        let hwnd = self.hwnd;
        web.ExecuteScript(
            PCWSTR(wide(&script).as_ptr()),
            &ExecuteScriptCompletedHandler::create(Box::new(move |result, data| {
                emit(
                    hwnd,
                    Event::AppearanceProbe(result.is_ok() && data == "true"),
                );
                Ok(())
            })),
        )
    }
    unsafe fn verify_glass_controls(&mut self) -> Result<bool> {
        use preferences::GlassStyle;
        use setting_controls::Setting;
        let old = (self.preferences.material, self.preferences.glass_style);
        self.preferences.restore_glass(None, None);
        let style_disabled = !Setting::GlassStyle.enabled(self);
        Setting::Material.activate(self, 0., 0.)?;
        let frosted = self.preferences.material == GlassStyle::Frosted.material()
            && Setting::GlassStyle.enabled(self);
        self.select_glass_style(GlassStyle::Liquid);
        self.paint()?;
        Setting::Material.activate(self, 0., 0.)?;
        self.save_session().map_err(spaces::database_error)?;
        let (active, remembered): (u64, u64) = self.library.query_row(
            "SELECT json_extract(state,'$.material'),json_extract(state,'$.glass_style') FROM session WHERE id=?",
            [self.window_slot], |row| Ok((row.get(0)?,row.get(1)?))
        ).map_err(spaces::database_error)?;
        self.preferences
            .restore_glass(Some(active), Some(remembered));
        let disabled = self.preferences.material == 2
            && !Setting::Transparency.enabled(self)
            && !Setting::Grain.enabled(self);
        Setting::Material.activate(self, 0., 0.)?;
        let restored = self.preferences.material == GlassStyle::Liquid.material();
        self.preferences.restore_glass(Some(1), None);
        let legacy =
            self.preferences.glass_style == GlassStyle::Mica && self.preferences.material == 1;
        (self.preferences.material, self.preferences.glass_style) = old;
        self.backdrop();
        self.save_session().map_err(spaces::database_error)?;
        let pass = frosted && disabled && style_disabled && restored && legacy;
        self.smoke_results["glass_style_restore_and_legacy_pass"] = pass.into();
        Ok(pass)
    }
    unsafe fn verify_liquid_selection(&mut self) -> Result<bool> {
        let active = self.active;
        let id = self.tabs[active].id;
        let previous = (
            self.preferences.horizontal,
            self.preferences.plain_tabs,
            self.tabs[active].pinned,
            self.split,
            self.motion,
            self.glide,
        );
        self.preferences.horizontal = true;
        self.preferences.plain_tabs = false;
        self.tabs[active].pinned = false;
        self.split = None;
        self.motion = true;
        self.glide = Some(LensMotion::retarget(None, 60.));
        let titled = self.liquid_selection() && self.lens_sample().0.abs() > 1.;
        self.tabs[active].pinned = true;
        let pin = !self.liquid_selection() && self.lens_sample() == (0., 0.);
        self.tabs[active].pinned = false;
        self.split = Some([id, id.wrapping_add(1)]);
        let split = !self.liquid_selection() && self.lens_sample() == (0., 0.);
        self.split = None;
        self.motion = false;
        let still = self.liquid_selection() && self.lens_sample() == (0., 0.);
        (
            self.preferences.horizontal,
            self.preferences.plain_tabs,
            self.tabs[active].pinned,
            self.split,
            self.motion,
            self.glide,
        ) = previous;
        let pass = titled && pin && split && still;
        self.smoke_results["liquid_selection_scope_and_reduced_motion_pass"] = pass.into();
        Ok(pass)
    }
    pub(crate) unsafe fn verify_column_effects(&mut self) -> Result<bool> {
        let glass_controls = self.verify_glass_controls()?
            && self.verify_liquid_selection()?
            && self.verify_space_appearance()?;
        let settings = self.settings_open;
        let horizontal = self.preferences.horizontal;
        let width = self.preferences.side_width;
        let motion = self.motion;
        self.settings_open = false;
        self.preferences.horizontal = false;
        self.motion = true;
        Item::AutoHide.activate(self)?;
        let closed = self.left();
        self.effects.edge_open = true;
        let shown = self.left();
        let mut ok = shown > closed && self.expanded_column() && glass_controls;
        Item::Slides.activate(self)?;
        self.effects.edge_open = false;
        self.slide_column(shown);
        ok &= self.effects.slide.is_some() && self.left() > closed;
        Item::ReduceMotion.activate(self)?;
        self.slide_column(shown);
        ok &= self.effects.slide.is_none() && self.left() == closed;
        Item::ReduceMotion.activate(self)?;
        Item::Slides.activate(self)?;
        Item::AutoHide.activate(self)?;
        Item::DoorsUp.activate(self)?;
        self.preferences.side_width = 420.;
        let top = self.top_door(3);
        ok &= top.is_some_and(|r| self.hit(r.left + 4., r.top + 4.) == 3)
            && self.footer_controls().all(|(id, _)| id != 3);
        self.preferences.side_width = 176.;
        ok &= self.top_door(3).is_none() && self.footer_controls().any(|(id, _)| id == 3);
        Item::DoorsUp.activate(self)?;
        let several = self.workspace.shelves.several_profiles;
        self.workspace.shelves.several_profiles = false;
        let mut buttons_ok = self.footer_controls().any(|(id, _)| id == 24)
            && self.footer_controls().all(|(id, _)| id != 27);
        self.workspace.shelves.several_profiles = true;
        for (item, id) in [
            (Item::Extensions, 24),
            (Item::Bookmarks, 3),
            (Item::Profile, 27),
        ] {
            let foot = self.footer_controls().position(|(n, _)| n == id);
            buttons_ok &= foot.is_some_and(|n| {
                self.hit(
                    self.column_origin() + 10. + self.foot_width() * (n as f32 + 0.5),
                    self.height - 20.,
                ) == id
            });
            self.preferences.horizontal = true;
            buttons_ok &= self
                .strip_buttons()
                .find(|(n, _, _)| *n == id)
                .is_some_and(|(_, _, x)| self.hit(x + 13., 26.) == id);
            item.activate(self)?;
            buttons_ok &= self.strip_buttons().all(|(n, _, _)| n != id);
            self.preferences.horizontal = false;
            buttons_ok &= self.footer_controls().all(|(n, _)| n != id);
            item.activate(self)?;
        }
        self.smoke_results["configurable_chrome_button_targets_pass"] = buttons_ok.into();
        self.workspace.shelves.several_profiles = several;
        ok &= buttons_ok;
        Item::PowerSaver.activate(self)?;
        self.effects.power_saver = true;
        ok &= !self.chrome_motion();
        self.effects.power_saver = false;
        ok &= self.chrome_motion();
        Item::PowerSaver.activate(self)?;
        self.settings_open = settings;
        self.preferences.horizontal = horizontal;
        self.preferences.side_width = width;
        self.motion = motion;
        self.layout();
        self.invalidate();
        Ok(ok)
    }
}
impl App {
    pub(crate) fn right_column(&self) -> bool {
        !self.preferences.horizontal && self.visual.number(Item::TabLayout) == 1
    }
    pub(crate) fn content_right(&self) -> f32 {
        if self.right_column() {
            self.width - (self.animated_left() - self.card_gap()).max(0.)
        } else {
            self.width
        }
    }
    pub(crate) fn column_origin(&self) -> f32 {
        if self.right_column() && (self.expanded_column() || self.column_paint_shift().is_some()) {
            self.width - self.side_width()
        } else {
            0.
        }
    }
    pub(crate) fn distance_from_column_edge(&self, x: f32) -> f32 {
        if self.right_column() {
            self.width - x
        } else {
            x
        }
    }
    pub(crate) fn tab_layout_index(&self) -> usize {
        if self.preferences.horizontal {
            0
        } else {
            match self.visual.number(Item::TabLayout) {
                1 => 2,
                2 => 3,
                _ => 1,
            }
        }
    }
    pub(crate) unsafe fn select_tab_layout(&mut self, index: usize) -> Result<()> {
        let mode = match index {
            2 => 1,
            3 => 2,
            _ => 0,
        };
        self.store_visual(&[(Item::TabLayout, mode)])?;
        self.preferences.horizontal = index == 0;
        self.preferences.collapsed = false;
        self.effects.edge_open = false;
        self.effects.slide = None;
        self.tab_offset = 0;
        self.reveal_active();
        self.layout();
        self.invalidate();
        Ok(())
    }
}
impl App {
    pub(crate) unsafe fn verify_docked_columns(&mut self) -> Result<bool> {
        let overlay = self.settings_open;
        let before = self.tab_layout_index();
        self.settings_open = false;
        self.select_tab_layout(2)?;
        let b = self.bounds();
        let ox = self.column_origin();
        let mut ok = self.tab_layout_index() == 2
            && b.left == (self.card_gap() * self.scale) as i32
            && (b.right as f32 / self.scale - ox).abs() <= 1.
            && self.on_side_edge(ox + 2.);
        let mut actual = RECT::default();
        GetWindowRect(self.host, &mut actual)?;
        let mut corner = POINT {
            x: b.right,
            y: b.top,
        };
        ClientToScreen(self.hwnd, &mut corner).ok()?;
        ok &= (actual.right - corner.x).abs() <= 1
            && self.hit(ox + 18., 24.) == 12
            && self.hit(18., 24.) != 12
            && self.paint().is_ok();
        self.settings_open = true;
        ok &= self.settings_card().row(0).right <= ox && self.hit(ox + 18., 24.) == 12;
        self.settings_open = false;
        self.select_tab_layout(3)?;
        ok &= self.left() == 52. && self.icon_column() && self.paint().is_ok();
        self.select_tab_layout(0)?;
        ok &= self.preferences.horizontal && self.tab_layout_index() == 0;
        self.select_tab_layout(before)?;
        self.settings_open = overlay;
        self.layout();
        self.invalidate();
        Ok(ok)
    }
}

#[cfg(test)]
mod lens_tests {
    use super::*;
    #[test]
    fn tab_spring_starts_without_a_jump_overshoots_and_settles() {
        let spring = LensMotion::retarget(None, 140.);
        assert_eq!(spring.at(0.), (140., 0.));
        assert!(spring.at(0.26).0 < 0.);
        let (offset, speed) = spring.at(0.8);
        assert!(offset.abs() < 0.25 && speed.abs() < 4.);
        let interrupted = LensMotion {
            start: Instant::now(),
            offset: 17.,
            velocity: -190.,
        };
        let (offset, velocity) = interrupted.at(0.);
        assert_eq!(offset, 17.);
        assert!((velocity + 190.).abs() < 0.001);
    }
}
