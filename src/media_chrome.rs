use crate::graphics::Icon;
use crate::visual_settings::Item;
use crate::*;
use std::time::{Duration, Instant};
use windows::Win32::Graphics::Direct2D::Common::D2D_RECT_F;

pub(crate) const PLAY: i32 = 9420;
pub(crate) const VISIT: i32 = 9421;
pub(crate) const FLIGHT_TIMER: usize = 31;

#[derive(Default)]
pub(crate) struct State {
    overlay: Option<HWND>,
    pending_check: bool,
    audible: Vec<u64>,
    paused: Option<u64>,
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
impl App {
    pub(crate) fn update_sound(&mut self, id: u64, active: bool) {
        self.media_chrome.audible.retain(|t| *t != id);
        if active {
            self.media_chrome.audible.push(id);
            if self.media_chrome.paused == Some(id) {
                self.media_chrome.paused = None;
            }
        }
    }
    fn player(&self) -> Option<(&Tab, bool)> {
        if !self.visual.on(Item::Player) || !self.expanded_column() || self.settings_open {
            return None;
        }
        let active = self.current()?.id;
        self.media_chrome
            .audible
            .iter()
            .rev()
            .map(|i| (*i, true))
            .chain(self.media_chrome.paused.map(|i| (i, false)))
            .filter(|(id, _)| *id != active)
            .find_map(|(id, playing)| {
                self.tabs
                    .iter()
                    .find(|t| t.id == id && t.web.is_some())
                    .map(|t| (t, playing))
            })
    }
    fn player_bounds(&self) -> D2D_RECT_F {
        rect(
            self.column_origin() + 10.,
            self.height - 102.,
            self.column_origin() + self.side_width() - 10.,
            self.height - 72.,
        )
    }
    pub(crate) fn player_height(&self) -> f32 {
        if self.player().is_some() {
            34.
        } else {
            0.
        }
    }
    pub(crate) fn player_hit(&self, x: f32, y: f32) -> Option<i32> {
        self.player()?;
        let r = self.player_bounds();
        (x >= r.left && x < r.right && y >= r.top && y < r.bottom).then_some(if x < r.left + 34. {
            PLAY
        } else {
            VISIT
        })
    }
    pub(crate) unsafe fn player_action(&mut self, visit: bool) -> Result<()> {
        let Some((t, playing)) = self.player() else {
            return Ok(());
        };
        let id = t.id;
        if visit {
            if let Some(index) = self.tabs.iter().position(|t| t.id == id) {
                self.action(Action::Select(index))?;
            }
        } else if let Some(web) = &t.web {
            let action = if playing {
                include_str!("../target/web/pause-playing-media.js")
            } else {
                include_str!("../target/web/resume-paused-media.js")
            };
            web.ExecuteScript(PCWSTR(wide(action).as_ptr()), None)?;
            if playing {
                self.media_chrome.paused = Some(id);
            }
        }
        self.invalidate();
        Ok(())
    }
    pub(crate) unsafe fn paint_player(&self, ink: u32, wash: u32) {
        if let Some((t, playing)) = self.player() {
            let g = &self.graphics;
            let r = self.player_bounds();
            let cy = r.top + 15.;
            let x = r.left + 16.;
            g.panel(r, 8., wash, 0.96);
            if playing {
                for dx in [-3., 2.] {
                    g.panel(rect(x + dx, cy - 5., x + dx + 2., cy + 5.), 1., ink, 1.);
                }
            } else {
                g.icon(Icon::Disclosure, x, cy, 13., ink);
            }
            g.text(
                &t.title,
                rect(r.left + 34., r.top, r.right - 8., r.bottom),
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
            let blue = CreateSolidBrush(COLORREF(0xb7651a));
            let old = SelectObject(dc, blue.into());
            let _ = Ellipse(dc, 0, 0, r.right, r.bottom);
            SelectObject(dc, old);
            let _ = DeleteObject(blue.into());
            let pen = CreatePen(PS_SOLID, (r.right / 9).max(1), COLORREF(0xffffff));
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
        let r = self.player_bounds();
        let mut ok = self.player_hit(r.left + 10., r.top + 10.) == Some(PLAY)
            && self.player_hit(r.left + 44., r.top + 10.) == Some(VISIT);
        self.player_action(false)?;
        self.update_sound(id, false);
        ok &= self
            .player()
            .is_some_and(|(tab, playing)| tab.id == id && !playing);
        self.player_action(false)?;
        self.player_action(true)?;
        ok &= self.active == other && self.player().is_none();
        self.action(Action::Select(original))?;
        self.media_chrome.audible.clear();
        self.media_chrome.paused = None;
        self.smoke_results["sidebar_player_controls_pass"] = ok.into();
        let original_motion = self.motion;
        self.motion = true;
        Item::DownloadMotion.activate(self)?;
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
        Item::DownloadMotion.activate(self)?;
        self.motion = original_motion;
        self.smoke_results["download_animation_stages"] = serde_json::json!({"active":active,"checked":checked,"hidden":hidden,"created":self.media_chrome.overlay.is_some()});
        self.smoke_results["download_animation_overlay_pass"] =
            (active && checked && hidden).into();
        Ok(ok && active && checked && hidden)
    }
}
