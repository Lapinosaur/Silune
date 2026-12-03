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

#[derive(Clone, Copy, PartialEq)]
struct LensTarget {
    tab: u64,
    space: i64,
    horizontal: bool,
    center: f32,
    extent: f32,
}

#[derive(Default)]
pub(crate) struct Lens {
    target: Cell<Option<LensTarget>>,
    travel: Cell<Option<LensMotion>>,
    resize: Cell<Option<LensMotion>>,
}

impl Lens {
    pub(crate) fn clear(&self) {
        self.target.set(None);
        self.travel.set(None);
        self.resize.set(None);
    }

    fn aim(&self, target: LensTarget, animate: bool) -> bool {
        let Some(old) = self.target.replace(Some(target)) else {
            return false;
        };
        if !animate || old.space != target.space || old.horizontal != target.horizontal {
            self.travel.set(None);
            self.resize.set(None);
            return false;
        }
        if old == target || (old.tab == target.tab && self.travel.get().is_none()) {
            return false;
        }
        if old.center == target.center && old.extent == target.extent {
            return false;
        }
        self.travel.set(Some(LensMotion::retarget(
            self.travel.get(),
            old.center - target.center,
        )));
        self.resize.set(Some(LensMotion::retarget(
            self.resize.get(),
            old.extent - target.extent,
        )));
        true
    }

    pub(crate) fn settle(&self) -> bool {
        if self.travel.get().is_none_or(LensMotion::settled)
            && self.resize.get().is_none_or(LensMotion::settled)
        {
            self.travel.set(None);
            self.resize.set(None);
            return true;
        }
        false
    }

    fn sample(&self) -> (f32, f32, f32) {
        let (offset, speed) = self.travel.get().map_or((0., 0.), LensMotion::sample);
        let extent = self.resize.get().map_or(0., |s| s.sample().0);
        (offset, extent, (speed.abs() / 10_000.).min(0.12))
    }
}

pub(crate) unsafe fn windows_motion() -> Option<bool> {
    // Honor the same explicit accessibility override as the embedded engine.
    if std::env::args_os().any(|arg| arg == "--force-prefers-reduced-motion") {
        return Some(false);
    }
    let mut enabled = BOOL(1);
    SystemParametersInfoW(
        SPI_GETCLIENTAREAANIMATION,
        0,
        Some((&mut enabled as *mut BOOL).cast()),
        SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0),
    )
    .ok()
    .map(|()| enabled.as_bool())
}

const EDGE_TIMER: usize = 17;
const SLIDE_TIMER: usize = 18;
const SCROLLBAR_TIMER: usize = 19;
const SCROLLBAR_HOLD: Duration = Duration::from_millis(700);
const SCROLLBAR_FADE: Duration = Duration::from_millis(160);

#[derive(Clone, Copy)]
struct ColumnSlide {
    start: Instant,
    from: f32,
    to: f32,
    eased: bool,
}

struct ColumnFade {
    start: Instant,
    from: f32,
    to: f32,
}
impl ColumnFade {
    fn opacity(&self) -> f32 {
        let t = (self.start.elapsed().as_secs_f32() / 0.2).min(1.);
        self.from + (self.to - self.from) * t * t * (3. - 2. * t)
    }
}

impl ColumnSlide {
    fn duration(self) -> Duration {
        if !self.eased {
            return Duration::from_millis(200);
        }
        Duration::from_millis(if self.to > self.from { 260 } else { 220 })
    }

    fn at(self, elapsed: Duration) -> f32 {
        let t = elapsed.as_secs_f32() / self.duration().as_secs_f32();
        if t >= 1. {
            return self.to;
        }
        if t <= 0. {
            return self.from;
        }
        let opening = self.to > self.from;
        if !self.eased {
            // Search uses a short, damped spring for the ordinary fold.
            let frequency = std::f32::consts::TAU / if opening { 0.14 } else { 0.13 };
            let phase = frequency * elapsed.as_secs_f32();
            let remaining = if opening {
                let damping = 0.86_f32;
                let damped = (1. - damping * damping).sqrt();
                let (sin, cos) = (phase * damped).sin_cos();
                (-damping * phase).exp() * (cos + damping / damped * sin)
            } else {
                (-phase).exp() * (1. + phase)
            };
            return self.to + (self.from - self.to) * remaining.clamp(0., 1.);
        }
        // The ease-out timing curve is ease-in played backwards. Solve the
        // time axis of cubic-bezier(.42, 0, 1, 1) before reading its progress.
        let time = if opening { 1. - t } else { t };
        let (mut low, mut high) = (0., 1.);
        for _ in 0..14 {
            let u = (low + high) * 0.5;
            let v = 1. - u;
            let x = 3. * v * v * u * 0.42 + 3. * v * u * u + u * u * u;
            if x < time {
                low = u;
            } else {
                high = u;
            }
        }
        let u = (low + high) * 0.5;
        let eased = u * u * (3. - 2. * u);
        let progress = if opening { 1. - eased } else { eased };
        self.from + (self.to - self.from) * progress
    }
}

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

struct EdgeProbe {
    tab: u64,
    point: (i32, i32),
    started: Instant,
    interactive: Rc<Cell<Option<bool>>>,
}

#[derive(Default)]
pub(crate) struct Effects {
    pub(crate) lens: Lens,
    pub(crate) edge_open: bool,
    pub(crate) edge_pinned: bool,
    slide: Option<ColumnSlide>,
    fade: Option<ColumnFade>,
    edge_wait: Option<Instant>,
    edge_probe: Option<EdgeProbe>,
    settings_scroll: Option<Instant>,
    pub(crate) power_saver: bool,
}

impl App {
    pub(crate) fn set_settings_offset(&mut self, next: usize) {
        if self.settings_offset == next {
            return;
        }
        self.settings_offset = next;
        if self.visual.on(Item::FadeScrollbars) {
            self.effects.settings_scroll = Some(Instant::now());
            unsafe {
                SetTimer(
                    Some(self.hwnd),
                    SCROLLBAR_TIMER,
                    SCROLLBAR_HOLD.as_millis() as u32,
                    None,
                )
            };
        }
    }

    pub(crate) fn settings_scrollbar_opacity(&self) -> f32 {
        if !self.visual.on(Item::FadeScrollbars) {
            return 0.7;
        }
        self.effects.settings_scroll.map_or(0., |start| {
            let age = start.elapsed();
            if age <= SCROLLBAR_HOLD {
                0.7
            } else if self.chrome_motion() {
                0.7 * (1. - (age - SCROLLBAR_HOLD).as_secs_f32() / SCROLLBAR_FADE.as_secs_f32())
                    .max(0.)
            } else {
                0.
            }
        })
    }
    pub(crate) unsafe fn select_glass_style(&mut self, style: preferences::GlassStyle) {
        self.preferences.glass_style = style;
        self.preferences.material = style.material();
        self.backdrop();
        self.invalidate();
    }
    pub(crate) unsafe fn lens_sample(&self, center: f32, extent: f32) -> (f32, f32, f32) {
        if !self.liquid_selection() {
            self.effects.lens.clear();
            return (0., 0., 0.);
        }
        let target = LensTarget {
            tab: self.tabs[self.active].id,
            space: self.spaces.id,
            horizontal: self.preferences.horizontal,
            center,
            extent,
        };
        if self.effects.lens.aim(target, self.chrome_motion()) {
            // Present is already synchronized. Request the next paint early enough
            // to avoid skipping a refresh when the Windows timer is rounded up.
            SetTimer(Some(self.hwnd), 2, USER_TIMER_MINIMUM, None);
        }
        self.effects.lens.sample()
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
        if self.edge_mode() {
            !self.effects.edge_open
        } else {
            self.preferences.collapsed
        }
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
            |slide| slide.at(slide.start.elapsed()),
        )
    }
    /// Hovering a folded column covers the page without changing its viewport.
    pub(crate) fn page_column_width(&self) -> f32 {
        if self.edge_mode() && !self.effects.edge_pinned {
            self.card_gap().max(3.)
        } else {
            self.animated_left()
        }
    }

    pub(crate) unsafe fn clip_edge_column(&self, region: HRGN, bounds: RECT) {
        if !self.edge_mode() || self.effects.edge_pinned || self.effects.fade.is_some() {
            return;
        }
        let width = (self.animated_left() * self.scale).round() as i32;
        let (left, right) = if self.right_column() {
            let edge = (self.width * self.scale).round() as i32 - width;
            (0, edge - bounds.left)
        } else {
            (width - bounds.left, bounds.right - bounds.left)
        };
        let exposed = CreateRectRgn(
            left.max(0),
            0,
            right.max(0) + 1,
            bounds.bottom - bounds.top + 1,
        );
        CombineRgn(Some(region), Some(region), Some(exposed), RGN_AND);
        let _ = DeleteObject(exposed.into());
    }

    unsafe fn edge_allows_reveal(&mut self, point: POINT) -> bool {
        let bounds = self.bounds();
        if !PtInRect(&bounds, point).as_bool() {
            return true;
        }
        let local = POINT {
            x: point.x - bounds.left,
            y: point.y - bounds.top,
        };
        for tab in &self.tabs {
            let (Some(ctrl), Some(web)) = (&tab.controller, &tab.web) else {
                continue;
            };
            let mut visible = BOOL(0);
            let mut area = RECT::default();
            let mut parent = HWND::default();
            if ctrl.IsVisible(&mut visible).is_err()
                || !visible.as_bool()
                || ctrl.ParentWindow(&mut parent).is_err()
                || parent != self.host
                || ctrl.Bounds(&mut area).is_err()
                || !PtInRect(&area, local).as_bool()
            {
                continue;
            }
            if let Some(query) = &self.effects.edge_probe {
                if query.tab == tab.id
                    && query.point == (point.x, point.y)
                    && query.started.elapsed() < Duration::from_millis(250)
                {
                    return query.interactive.get() == Some(false);
                }
            }
            // Normalized coordinates follow page zoom as well as per-monitor DPI.
            let x = (local.x - area.left) as f64 / (area.right - area.left).max(1) as f64;
            let y = (local.y - area.top) as f64 / (area.bottom - area.top).max(1) as f64;
            let source = include_str!("../target/web/sidebar-hit-target.js")
                .replace("SILUNE_EDGE_X", &x.to_string())
                .replace("SILUNE_EDGE_Y", &y.to_string());
            let answer = Rc::new(Cell::new(None));
            self.effects.edge_probe = Some(EdgeProbe {
                tab: tab.id,
                point: (point.x, point.y),
                started: Instant::now(),
                interactive: answer.clone(),
            });
            let _ = web.ExecuteScript(
                PCWSTR(wide(&source).as_ptr()),
                &ExecuteScriptCompletedHandler::create(Box::new(move |status, data| {
                    answer.set(if status.is_ok() {
                        data.parse::<bool>().ok()
                    } else {
                        None
                    });
                    Ok(())
                })),
            );
            return false;
        }
        // A controller that is still being created keeps its part of the page.
        false
    }

    pub(crate) fn column_paint_shift(&self) -> Option<f32> {
        let slide = self.effects.slide?;
        (!self.preferences.horizontal && !self.icon_column() && slide.from.max(slide.to) > 52.)
            .then(|| self.animated_left() - self.side_width())
    }
    pub(crate) fn column_fading_in(&self) -> bool {
        self.effects.fade.as_ref().is_some_and(|f| f.to == 1.)
    }
    unsafe fn begin_column_fade(&mut self, from: f32, to: f32) -> Result<()> {
        // Compose the expanded column into the back buffer without presenting
        // it. Only this narrow region is copied, entirely on the GPU.
        let collapsed = self.preferences.collapsed;
        let edge_open = self.effects.edge_open;
        self.preferences.collapsed = false;
        self.effects.edge_open = true;
        let left = (self.column_origin() * self.scale).round() as u32;
        let right = ((self.column_origin() + self.side_width()).min(self.width) * self.scale)
            .round() as u32;
        let bottom = (self.height * self.scale).round() as u32;
        self.graphics.drawing_column.set(true);
        let painted = self.paint();
        self.graphics.drawing_column.set(false);
        self.preferences.collapsed = collapsed;
        self.effects.edge_open = edge_open;
        painted?;
        let area = windows::Win32::Graphics::Direct3D11::D3D11_BOX {
            left,
            top: 0,
            right,
            bottom,
            front: 0,
            back: 1,
        };
        self.graphics.fade_column(self.hwnd, area, from, to)?;
        self.effects.fade = Some(ColumnFade {
            start: Instant::now(),
            from,
            to,
        });
        // The 200 ms curve runs on the compositor clock. Allow the final
        // presentation before removing its visual, as the reference does.
        SetTimer(Some(self.hwnd), SLIDE_TIMER, 250, None);
        Ok(())
    }
    pub(crate) unsafe fn slide_column(&mut self, from: f32) {
        let target = self.target_left();
        self.effects.slide = None;
        let old_fade = self.effects.fade.take();
        let animate_column = !self.preferences.horizontal
            && !self.visual.on(Item::ReduceMotion)
            && (from - target).abs() > 1.;
        if !self.motion && self.visual.on(Item::Slides) && animate_column {
            let to = if target > from { 1. } else { 0. };
            let alpha = old_fade.as_ref().map_or(1. - to, ColumnFade::opacity);
            if self.begin_column_fade(alpha, to).is_ok() {
                return;
            }
        }
        if old_fade.is_some() {
            self.graphics.end_column_fade();
        }
        if self.motion && animate_column {
            self.effects.slide = Some(ColumnSlide {
                start: Instant::now(),
                from,
                to: target,
                eased: self.visual.on(Item::Slides),
            });
            SetTimer(Some(self.hwnd), SLIDE_TIMER, USER_TIMER_MINIMUM, None);
        } else {
            let _ = KillTimer(Some(self.hwnd), SLIDE_TIMER);
        }
    }
    pub(crate) unsafe fn sync_effects(&mut self) {
        if self.visual.on(Item::AutoHide) {
            SetTimer(Some(self.hwnd), EDGE_TIMER, 25, None);
        } else {
            let _ = KillTimer(Some(self.hwnd), EDGE_TIMER);
            self.effects.edge_open = false;
            self.effects.edge_pinned = false;
            self.effects.edge_wait = None;
            self.effects.edge_probe = None;
        }
        if !self.motion
            || self.visual.on(Item::ReduceMotion)
            || self
                .effects
                .slide
                .is_some_and(|s| s.eased != self.visual.on(Item::Slides))
        {
            self.effects.slide = None;
            if self.effects.fade.take().is_some() {
                self.graphics.end_column_fade();
            }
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
            SCROLLBAR_TIMER => {
                if !self.settings_open
                    || !self.visual.on(Item::FadeScrollbars)
                    || self.settings_scrollbar_opacity() <= 0.
                {
                    self.effects.settings_scroll = None;
                    let _ = KillTimer(Some(self.hwnd), SCROLLBAR_TIMER);
                } else {
                    SetTimer(Some(self.hwnd), SCROLLBAR_TIMER, 16, None);
                }
                self.invalidate();
            }
            EDGE_TIMER => {
                if !self.edge_mode()
                    || self.effects.edge_pinned
                    || self.dragging_side.is_some()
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
                let active = GetForegroundWindow() == self.hwnd;
                let over = y >= 0. && y < self.height && x >= 0.;
                let next = if self.effects.edge_open {
                    self.popup.is_some()
                        || self.workspace.folder_card.is_some()
                        || active && (self.field_open || over && x < self.side_width() + 8.)
                } else {
                    active
                        && over
                        && x < 28.
                        && GetAsyncKeyState(VK_LBUTTON.0 as i32) >= 0
                        && (x < 4. || self.edge_allows_reveal(p))
                };
                if next == self.effects.edge_open {
                    self.effects.edge_wait = None;
                } else if self
                    .effects
                    .edge_wait
                    .get_or_insert_with(Instant::now)
                    .elapsed()
                    >= Duration::from_millis(if next { 50 } else { 65 })
                {
                    self.effects.edge_wait = None;
                    self.effects.edge_probe = None;
                    let from = self.animated_left();
                    self.effects.edge_open = next;
                    self.slide_column(from);
                    self.layout();
                    self.invalidate();
                }
            }
            SLIDE_TIMER => {
                if self.effects.fade.take().is_some() {
                    self.graphics.end_column_fade();
                }
                if self
                    .effects
                    .slide
                    .is_none_or(|slide| slide.start.elapsed() >= slide.duration())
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
        let website = tab.url.starts_with("https://") || tab.url.starts_with("http://");
        if !website && !tab.url.starts_with("aeris://") {
            return Ok(());
        }
        if let Some(web) = &tab.web {
            let dark = website && self.preferences.dark && self.visual.on(Item::DarkenPages);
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
        );
        self.preferences.horizontal = true;
        self.preferences.plain_tabs = false;
        self.tabs[active].pinned = false;
        self.split = None;
        self.motion = true;
        self.effects.lens.clear();
        self.lens_sample(0., 50.);
        self.effects.lens.target.set(Some(LensTarget {
            tab: id.wrapping_add(1),
            space: self.spaces.id,
            horizontal: true,
            center: 60.,
            extent: 50.,
        }));
        let titled = self.liquid_selection() && self.lens_sample(0., 50.).0.abs() > 1.;
        self.tabs[active].pinned = true;
        let pin = !self.liquid_selection() && self.lens_sample(0., 50.) == (0., 0., 0.);
        self.tabs[active].pinned = false;
        self.split = Some([id, id.wrapping_add(1)]);
        let split = !self.liquid_selection() && self.lens_sample(0., 50.) == (0., 0., 0.);
        self.split = None;
        self.motion = false;
        let still = self.liquid_selection() && self.lens_sample(0., 50.) == (0., 0., 0.);
        (
            self.preferences.horizontal,
            self.preferences.plain_tabs,
            self.tabs[active].pinned,
            self.split,
            self.motion,
        ) = previous;
        self.effects.lens.clear();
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
        Item::AutoHide.activate(self, 0., 0.)?;
        let closed = self.animated_left();
        let viewport = self.bounds();
        self.effects.edge_open = true;
        let shown = self.animated_left();
        let mut ok =
            shown > closed && self.expanded_column() && glass_controls && self.bounds() == viewport;
        Item::Slides.activate(self, 0., 0.)?;
        self.effects.edge_open = false;
        self.slide_column(shown);
        ok &= self.effects.slide.is_some()
            && self.animated_left() > closed
            && self.bounds() == viewport;
        Item::ReduceMotion.activate(self, 0., 0.)?;
        self.slide_column(shown);
        ok &= self.effects.slide.is_none() && self.animated_left() == closed;
        Item::ReduceMotion.activate(self, 0., 0.)?;
        Item::Slides.activate(self, 0., 0.)?;
        Item::AutoHide.activate(self, 0., 0.)?;
        Item::DoorsUp.activate(self, 0., 0.)?;
        self.preferences.side_width = 420.;
        let top = self.top_door(3);
        ok &= top.is_some_and(|r| self.hit(r.left + 4., r.top + 4.) == 3)
            && self.footer_controls().all(|(id, _)| id != 3);
        self.preferences.side_width = 176.;
        ok &= self.top_door(3).is_none() && self.footer_controls().any(|(id, _)| id == 3);
        Item::DoorsUp.activate(self, 0., 0.)?;
        let profile_count = self.workspace.shelves.profile_count;
        self.workspace.shelves.profile_count = 1;
        let mut buttons_ok = self.footer_controls().any(|(id, _)| id == 24)
            && self.footer_controls().all(|(id, _)| id != 27);
        self.workspace.shelves.profile_count = 2;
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
            item.activate(self, 0., 0.)?;
            buttons_ok &= self.strip_buttons().all(|(n, _, _)| n != id);
            self.preferences.horizontal = false;
            buttons_ok &= self.footer_controls().all(|(n, _)| n != id);
            item.activate(self, 0., 0.)?;
        }
        self.smoke_results["configurable_chrome_button_targets_pass"] = buttons_ok.into();
        self.workspace.shelves.profile_count = profile_count;
        ok &= buttons_ok;
        Item::PowerSaver.activate(self, 0., 0.)?;
        self.effects.power_saver = true;
        ok &= !self.chrome_motion();
        self.effects.power_saver = false;
        ok &= self.chrome_motion();
        Item::PowerSaver.activate(self, 0., 0.)?;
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
        self.content_right_at(self.width)
    }
    pub(crate) fn content_right_at(&self, width: f32) -> f32 {
        if self.right_column() {
            width - (self.page_column_width() - self.card_gap()).max(0.)
        } else {
            width
        }
    }
    pub(crate) fn column_origin(&self) -> f32 {
        if self.right_column()
            && (self.expanded_column()
                || self.stacked_rail()
                || self.column_paint_shift().is_some())
        {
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
        self.effects.edge_pinned = false;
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
            && self.on_side_edge(ox + 2., self.height / 2.);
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
    fn column_opens_with_ease_out_and_reverses_from_its_visible_position() {
        let open = ColumnSlide {
            start: Instant::now(),
            from: 0.,
            to: 100.,
            eased: true,
        };
        assert_eq!(open.at(Duration::ZERO), 0.);
        assert_eq!(open.at(Duration::from_millis(260)), 100.);
        let mid = open.at(Duration::from_millis(130));
        assert!((mid - 68.46).abs() < 0.05);
        let reverse = ColumnSlide {
            from: mid,
            to: 0.,
            ..open
        };
        assert_eq!(reverse.at(Duration::ZERO), mid);
        assert!((reverse.at(Duration::from_millis(110)) / mid - 0.6846).abs() < 0.001);
        assert_eq!(reverse.at(Duration::from_millis(220)), 0.);
    }
    #[test]
    fn selection_uses_visible_centres_and_sizes_in_one_space_and_axis() {
        let lens = Lens::default();
        let start = LensTarget {
            tab: 2,
            space: 3,
            horizontal: true,
            center: 90.,
            extent: 78.,
        };
        let end = LensTarget {
            tab: 5,
            center: 247.,
            extent: 64.,
            ..start
        };
        assert!(!lens.aim(start, true));
        assert!(lens.aim(end, true));
        assert_eq!(lens.travel.get().unwrap().at(0.).0, -157.);
        assert_eq!(lens.resize.get().unwrap().at(0.).0, 14.);
        assert!(lens.aim(
            LensTarget {
                center: 204.,
                ..end
            },
            true
        ));
        assert!(!lens.aim(LensTarget { space: 4, ..start }, true));
        assert_eq!(lens.sample(), (0., 0., 0.));
        assert!(!lens.aim(start, true));
        assert!(!lens.aim(
            LensTarget {
                center: 30.,
                ..start
            },
            true
        ));
        assert!(!lens.aim(
            LensTarget {
                horizontal: false,
                ..end
            },
            true
        ));
        assert!(!lens.aim(end, false));
        assert_eq!(lens.sample(), (0., 0., 0.));
    }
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
