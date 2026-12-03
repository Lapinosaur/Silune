use crate::graphics::Icon;
use crate::visual_settings::Item;
use crate::*;
use std::time::{Duration, Instant};
use windows::Win32::Graphics::Direct2D::Common::D2D_RECT_F;

pub(crate) const PLAY: i32 = 9420;
pub(crate) const VISIT: i32 = 9421;
pub(crate) const DISMISS: i32 = 9422;
pub(crate) const FLIGHT_TIMER: usize = 31;

#[derive(Default)]
pub(crate) struct State {
    overlay: Option<HWND>,
    pending_check: bool,
    audible: Vec<u64>,
    paused: std::collections::BTreeSet<u64>,
    flight: Option<(Instant, (f32, f32), bool)>,
}
pub(crate) unsafe fn attach_player(web: &ICoreWebView2, hwnd: HWND, id: u64) -> Result<()> {
    let v = web.cast::<ICoreWebView2_8>()?;

    v.add_IsDocumentPlayingAudioChanged(
        &webview2_com::IsDocumentPlayingAudioChangedEventHandler::create(Box::new(
            move |sender, _| {
                let Some(sender) = sender else { return Ok(()) };
                let owner = sender.cast::<ICoreWebView2_8>()?;
                let mut active = BOOL(0);
                owner.IsDocumentPlayingAudio(&mut active)?;
                emit(hwnd, Event::MediaSound(id, active.as_bool()));
                Ok(())
            },
        )),
        &mut 0,
    )
}
impl State {
    pub(crate) fn forget(&mut self, id: u64) {
        self.paused.remove(&id);
        self.audible.retain(|tab| *tab != id);
    }
}
impl App {
    pub(crate) unsafe fn update_sound(&mut self, id: u64, active: bool) {
        if active {
            self.forget_player_pause(id);
            self.media_chrome.forget(id);
            self.media_chrome.audible.push(id);
        } else if !self.media_chrome.paused.contains(&id) {
            self.media_chrome.audible.retain(|tab| *tab != id);
        }
    }
    pub(crate) unsafe fn release_player_pauses(&mut self) {
        let paused: Vec<_> = self.media_chrome.paused.iter().copied().collect();
        for id in paused {
            self.forget_player_pause(id);
        }
    }
    pub(crate) unsafe fn forget_player_pause(&mut self, id: u64) {
        if self.media_chrome.paused.remove(&id) {
            self.media_chrome.forget(id);
            if let Some(tab) = self.pages().find(|t| t.id == id) {
                if let Some(web) = &tab.web {
                    let _ = tab.player_documents.apply(web, "forget");
                }
            }
        }
    }
    fn player_rows(&self) -> Vec<&Tab> {
        if !self.visual.on(Item::Player)
            || !self.expanded_column()
            || self.settings_open
            || self.media_chrome.audible.is_empty()
        {
            return vec![];
        }
        self.media_chrome
            .audible
            .iter()
            .rev()
            .filter(|id| {
                !self.visible_in_deck(**id)
                    && self.system_float != Some(**id)
                    && self.floating_video.as_ref().is_none_or(|p| p.id != **id)
            })
            .filter_map(|id| {
                self.tabs
                    .iter()
                    .chain(self.spaces.parked.values().flat_map(|d| &d.tabs))
                    .find(|t| t.id == *id && t.web.is_some() && !t.rest.asleep())
            })
            .take(((self.height - self.rows_top() - 100.) / 34.).max(0.) as usize)
            .collect()
    }
    fn player_bounds(&self, index: usize, count: usize) -> D2D_RECT_F {
        let top = self.height - 102. - 34. * (count - index - 1) as f32;
        rect(
            self.column_origin() + 10.,
            top,
            self.column_origin() + self.side_width() - 10.,
            top + 30.,
        )
    }
    pub(crate) fn player_height(&self) -> f32 {
        self.player_rows().len() as f32 * 34.
    }
    pub(crate) fn player_target(&self, x: f32, y: f32) -> Option<(u64, i32)> {
        let rows = self.player_rows();
        for (index, tab) in rows.iter().enumerate() {
            let r = self.player_bounds(index, rows.len());
            if x < r.left || x >= r.right || y < r.top || y >= r.bottom {
                continue;
            }
            let action = if x >= r.right - 28. {
                PLAY
            } else if x >= r.right - 52. && self.media_chrome.paused.contains(&tab.id) {
                DISMISS
            } else {
                VISIT
            };
            return Some((tab.id, action));
        }
        None
    }
    pub(crate) fn player_hit(&self, x: f32, y: f32) -> Option<i32> {
        self.player_target(x, y).map(|(_, action)| action)
    }
    pub(crate) unsafe fn player_action(&mut self, id: u64, action: i32) -> Result<()> {
        match action {
            VISIT => {
                self.forget_player_pause(id);
                let parked = self
                    .spaces
                    .parked
                    .iter()
                    .find(|(_, deck)| deck.tabs.iter().any(|t| t.id == id))
                    .map(|(space, _)| *space);
                if let Some(space) = parked {
                    self.switch_space(space)?;
                }
                if let Some(index) = self.tabs.iter().position(|tab| tab.id == id) {
                    self.action(Action::Select(index))?;
                }
            }
            DISMISS => self.forget_player_pause(id),
            PLAY => {
                let pause = !self.media_chrome.paused.contains(&id);
                if let Some(tab) = self.pages().find(|t| t.id == id) {
                    if let Some(web) = &tab.web {
                        tab.player_documents
                            .apply(web, if pause { "pause" } else { "resume" })?;
                    }
                }
                if pause {
                    self.media_chrome.paused.insert(id);
                }
            }
            _ => {}
        }
        self.invalidate();
        Ok(())
    }
    pub(crate) unsafe fn paint_player(&self, ink: u32, wash: u32) {
        let rows = self.player_rows();
        for (index, tab) in rows.iter().enumerate() {
            let g = &self.graphics;
            let r = self.player_bounds(index, rows.len());
            let cy = r.top + 15.;
            let x = r.right - 14.;
            g.panel(r, 8., wash, 0.96);
            let icon = rect(r.left + 8., cy - 7.5, r.left + 23., cy + 7.5);
            if let Some(bitmap) = tab
                .icon
                .for_pixels(15. * self.scale)
                .filter(|_| !self.preferences.tab_letters)
            {
                g.favicon(bitmap, icon, 1.);
            } else {
                g.monogram(&tab.monogram(), icon, 10., ink);
            }
            let paused = self.media_chrome.paused.contains(&tab.id);
            if paused {
                g.icon(Icon::Close, x - 24., cy, 10., ink);
                g.icon(Icon::Forward, x, cy, 13., ink);
            } else {
                for dx in [-3., 2.] {
                    g.panel(rect(x + dx, cy - 5., x + dx + 2., cy + 5.), 1., ink, 1.);
                }
            }
            g.text(
                &tab.title,
                rect(
                    r.left + 29.,
                    r.top,
                    r.right - if paused { 52. } else { 28. },
                    r.bottom,
                ),
                12.,
                ink,
            );
        }
    }
    fn download_target(&self) -> (f32, f32) {
        if let Some(r) = self.top_door(5) {
            return ((r.left + r.right) * 0.5, (r.top + r.bottom) * 0.5);
        }
        if self.expanded_column() {
            if let Some(i) = self.footer_controls().position(|(id, _)| id == 5) {
                return (
                    self.column_origin() + 10. + (i as f32 + 0.5) * self.foot_width(),
                    self.height - 26.,
                );
            }
        }
        (self.width - 25., 25.)
    }
    pub(crate) unsafe fn download_motion(&mut self, done: bool) {
        if !self.visual.on(Item::DownloadMotion) || !self.chrome_motion() {
            self.media_chrome.flight = None;
            return;
        }
        if done
            && self
                .media_chrome
                .flight
                .is_some_and(|(_, _, was_done)| !was_done)
        {
            self.media_chrome.pending_check = true;
            return;
        }
        if self.media_chrome.overlay.is_none() {
            self.media_chrome.overlay = create_badge(self.hwnd).ok();
        }
        let mut p = POINT::default();
        if GetCursorPos(&mut p).is_err() || !ScreenToClient(self.hwnd, &mut p).as_bool() {
            // Keyboard, touch and inactive desktops may have no pointer position.
            p.x = ((self.left() + self.content_right()) * 0.5 * self.scale) as i32;
            p.y = ((self.page_top() + 32.) * self.scale) as i32;
        }
        let xy = (
            (p.x as f32 / self.scale).clamp(0., self.width),
            (p.y as f32 / self.scale).clamp(0., self.height),
        );
        self.media_chrome.flight = Some((Instant::now(), xy, done));
        self.position_badge();
        SetTimer(Some(self.hwnd), FLIGHT_TIMER, 16, None);
        self.invalidate();
    }
    pub(crate) unsafe fn tick_download_motion(&mut self) {
        if self
            .media_chrome
            .flight
            .is_none_or(|(start, _, _)| start.elapsed() >= Duration::from_millis(710))
            || !self.chrome_motion()
            || !self.visual.on(Item::DownloadMotion)
        {
            self.media_chrome.flight = None;
            if std::mem::take(&mut self.media_chrome.pending_check)
                && self.chrome_motion()
                && self.visual.on(Item::DownloadMotion)
            {
                self.download_motion(true);
                return;
            }
            if let Some(badge) = self.media_chrome.overlay {
                let _ = ShowWindow(badge, SW_HIDE);
            }
            let _ = KillTimer(Some(self.hwnd), FLIGHT_TIMER);
        } else {
            self.position_badge();
        }
    }
    unsafe fn position_badge(&self) {
        let Some((start, origin, done)) = self.media_chrome.flight else {
            return;
        };
        let Some(badge) = self.media_chrome.overlay else {
            return;
        };
        let t = (start.elapsed().as_secs_f32() / 0.65).min(1.);
        let end = self.download_target();
        let (x, y) = if done {
            end
        } else {
            (
                origin.0 + (end.0 - origin.0) * t,
                origin.1 + (end.1 - origin.1) * t - 180. * t * (1. - t),
            )
        };
        let size = (22. * self.scale).round() as i32;
        SetWindowLongPtrW(badge, GWLP_USERDATA, isize::from(done));
        let _ = SetWindowPos(
            badge,
            Some(HWND_TOP),
            (x * self.scale).round() as i32 - size / 2,
            (y * self.scale).round() as i32 - size / 2,
            size,
            size,
            SWP_NOACTIVATE | SWP_SHOWWINDOW,
        );
        let _ = InvalidateRect(Some(badge), None, false);
    }
}
unsafe fn create_badge(parent: HWND) -> Result<HWND> {
    let instance = HINSTANCE(GetModuleHandleW(None)?.0);
    let class = WNDCLASSW {
        lpfnWndProc: Some(badge_proc),
        hInstance: instance,
        lpszClassName: w!("AerisDownloadFlight"),
        ..Default::default()
    };
    RegisterClassW(&class);
    let b = CreateWindowExW(
        WS_EX_NOACTIVATE | WS_EX_TRANSPARENT | WS_EX_LAYERED,
        class.lpszClassName,
        w!(""),
        WS_CHILD,
        0,
        0,
        1,
        1,
        Some(parent),
        None,
        Some(instance),
        None,
    )?;
    SetLayeredWindowAttributes(b, COLORREF(0xff00ff), 255, LWA_COLORKEY)?;
    Ok(b)
}
unsafe extern "system" fn badge_proc(hwnd: HWND, msg: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    match msg {
        WM_NCHITTEST => LRESULT(HTTRANSPARENT as isize),
        WM_PAINT => {
            let mut paint = PAINTSTRUCT::default();
            let dc = BeginPaint(hwnd, &mut paint);
            let mut r = RECT::default();
            let _ = GetClientRect(hwnd, &mut r);
            let clear = CreateSolidBrush(COLORREF(0xff00ff));
            FillRect(dc, &r, clear);
            let _ = DeleteObject(clear.into());
            let (accent, on_accent) = native_bubbles::palette().accent();
            let fill = CreateSolidBrush(accent);
            let old = SelectObject(dc, fill.into());
            let _ = Ellipse(dc, 0, 0, r.right, r.bottom);
            SelectObject(dc, old);
            let _ = DeleteObject(fill.into());
            let pen = CreatePen(PS_SOLID, (r.right / 9).max(1), on_accent);
            let old = SelectObject(dc, pen.into());
            let s = |v: i32| v * r.right / 22;
            if GetWindowLongPtrW(hwnd, GWLP_USERDATA) != 0 {
                let _ = MoveToEx(dc, s(5), s(11), None);
                let _ = LineTo(dc, s(9), s(15));
                let _ = LineTo(dc, s(17), s(7));
            } else {
                let _ = MoveToEx(dc, s(11), s(4), None);
                let _ = LineTo(dc, s(11), s(15));
                let _ = MoveToEx(dc, s(6), s(10), None);
                let _ = LineTo(dc, s(11), s(15));
                let _ = LineTo(dc, s(16), s(10));
            }
            SelectObject(dc, old);
            let _ = DeleteObject(pen.into());
            let _ = EndPaint(hwnd, &paint);
            LRESULT(0)
        }
        _ => DefWindowProcW(hwnd, msg, w, l),
    }
}
impl App {
    pub(crate) unsafe fn verify_media_chrome(&mut self) -> Result<bool> {
        let original = self.active;
        let other = (original + 1) % self.tabs.len();
        let id = self.tabs[other].id;
        self.update_sound(id, true);
        let r = self.player_bounds(0, 1);
        let mut ok = self.player_hit(r.right - 12., r.top + 10.) == Some(PLAY)
            && self.player_hit(r.left + 44., r.top + 10.) == Some(VISIT);
        self.player_action(id, PLAY)?;
        self.update_sound(id, false);
        ok &=
            self.player_rows().iter().any(|t| t.id == id) && self.media_chrome.paused.contains(&id);
        self.player_action(id, PLAY)?;
        self.player_action(id, VISIT)?;
        ok &= self.active == other && self.player_rows().is_empty();
        self.action(Action::Select(original))?;
        self.media_chrome.forget(id);
        self.smoke_results["sidebar_player_controls_pass"] = ok.into();
        let original_motion = self.motion;
        self.motion = true;
        Item::DownloadMotion.activate(self, 0., 0.)?;
        self.download_motion(false);
        let active = self
            .media_chrome
            .overlay
            .is_some_and(|b| IsWindowVisible(b).as_bool() && GetParent(b).ok() == Some(self.hwnd));
        self.download_motion(true);
        if let Some((s, _, _)) = self.media_chrome.flight.as_mut() {
            *s -= Duration::from_secs(1);
        }
        self.tick_download_motion();
        let checked = self
            .media_chrome
            .overlay
            .is_some_and(|b| GetWindowLongPtrW(b, GWLP_USERDATA) == 1);
        if let Some((s, _, _)) = self.media_chrome.flight.as_mut() {
            *s -= Duration::from_secs(1);
        }
        self.tick_download_motion();
        let hidden = self
            .media_chrome
            .overlay
            .is_some_and(|b| !IsWindowVisible(b).as_bool());
        Item::DownloadMotion.activate(self, 0., 0.)?;
        self.motion = original_motion;
        self.smoke_results["download_animation_stages"] = serde_json::json!({"active":active,"checked":checked,"hidden":hidden,"created":self.media_chrome.overlay.is_some()});
        self.smoke_results["download_animation_overlay_pass"] =
            (active && checked && hidden).into();
        Ok(ok && active && checked && hidden)
    }
}
