use crate::*;
use windows::Win32::Graphics::Imaging::IWICBitmap;

pub struct Card {
    hwnd: HWND,
    graphics: Graphics,
}

unsafe extern "system" fn proc(hwnd: HWND, msg: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    match msg {
        WM_NCHITTEST => LRESULT(HTTRANSPARENT as isize),
        WM_MOUSEACTIVATE => LRESULT(MA_NOACTIVATE as isize),
        _ => DefWindowProcW(hwnd, msg, w, l),
    }
}

impl Card {
    unsafe fn new(owner: HWND) -> Result<Self> {
        let module: HINSTANCE = GetModuleHandleW(None)?.into();
        let class = w!("AerisGlance");
        let _ = RegisterClassW(&WNDCLASSW {
            style: CS_DROPSHADOW,
            lpszClassName: class,
            hInstance: module,
            lpfnWndProc: Some(proc),
            ..Default::default()
        });
        let hwnd = CreateWindowExW(
            WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW | WS_EX_TRANSPARENT | WS_EX_NOREDIRECTIONBITMAP,
            class,
            w!("Pin preview"),
            WS_POPUP,
            0,
            0,
            1,
            1,
            Some(owner),
            None,
            Some(module),
            None,
        )?;
        match Graphics::new(hwnd, 1, 1) {
            Ok(graphics) => Ok(Self { hwnd, graphics }),
            Err(error) => {
                let _ = DestroyWindow(hwnd);
                Err(error)
            }
        }
    }

    unsafe fn show(
        &mut self,
        anchor: POINT,
        scale: f32,
        dark: bool,
        motion: bool,
        tab: &Tab,
        picture: Option<&IWICBitmap>,
    ) -> Result<()> {
        let width = 260.;
        let photo = if picture.is_some() { 161. } else { 0. };
        let site = glance::site(&tab.url);
        let title = if tab.preview_title().is_empty() {
            site.as_str()
        } else {
            tab.preview_title()
        };
        let (title, title_height) = self.graphics.card_title(title, width - 22.)?;
        let height = photo + 9. + title_height + 3. + 15. + 9.;
        let (w, h) = (
            (width * scale).round() as i32,
            (height * scale).round() as i32,
        );
        let mut monitor = MONITORINFO {
            cbSize: size_of::<MONITORINFO>() as u32,
            ..Default::default()
        };
        GetMonitorInfoW(
            MonitorFromPoint(anchor, MONITOR_DEFAULTTONEAREST),
            &mut monitor,
        )
        .ok()?;
        let work = monitor.rcWork;
        let margin = (4. * scale).round() as i32;
        let x = anchor.x.clamp(
            work.left + margin,
            (work.right - w - margin).max(work.left + margin),
        );
        let y = anchor.y.clamp(
            work.top + margin,
            (work.bottom - h - margin).max(work.top + margin),
        );
        self.graphics.resize(w as u32, h as u32)?;
        let g = &self.graphics;
        let bitmap = picture
            .map(|p: &IWICBitmap| g.context.CreateBitmapFromWicBitmap(p, None))
            .transpose()?;
        g.begin(scale, false);
        let (ground, ink, muted) = if dark {
            (0x242424, 0xeeeeee, 0xb7b7b7)
        } else {
            (0xfafafa, 0x181818, 0x656565)
        };
        g.panel(rect(0., 0., width, height), 10., ground, 1.);
        if let Some(bitmap) = bitmap {
            g.image(&bitmap, rect(1., 1., width - 1., photo));
        }
        let badge = if tab.preview_asleep() {
            Some(("Asleep".to_string(), muted))
        } else {
            tab.preview_unread().map(|n| (format!("{n} unread"), ink))
        };
        g.draw_layout(&title, 11., photo + 9., ink);
        let subtitle_y = photo + 12. + title_height;
        let end = width - 11.;
        let site_end = badge.as_ref().map_or(end, |(label, _)| {
            (11. + g.label_width(&site, 11.)).min(end - g.label_width(label, 11.) - 18.)
        });
        g.text(
            &site,
            rect(11., subtitle_y, site_end, height - 9.),
            11.,
            muted,
        );
        if let Some((label, colour)) = badge {
            g.text(
                "·",
                rect(site_end + 6., subtitle_y, site_end + 12., height - 9.),
                11.,
                muted,
            );
            g.text(
                &label,
                rect(site_end + 16., subtitle_y, end, height - 9.),
                11.,
                colour,
            );
        }
        g.border(rect(0.5, 0.5, width - 0.5, height - 0.5), 10., muted, 0.30);
        g.end()?;
        if motion && !IsWindowVisible(self.hwnd).as_bool() {
            g.fade_in()?;
        }
        SetWindowPos(
            self.hwnd,
            Some(HWND_TOP),
            x,
            y,
            w,
            h,
            SWP_NOACTIVATE | SWP_SHOWWINDOW,
        )?;
        let corner = DWM_WINDOW_CORNER_PREFERENCE(DWMWCP_ROUND.0);
        let _ = DwmSetWindowAttribute(
            self.hwnd,
            DWMWA_WINDOW_CORNER_PREFERENCE,
            &corner as *const _ as _,
            size_of_val(&corner) as u32,
        );
        Ok(())
    }
}

impl Drop for Card {
    fn drop(&mut self) {
        unsafe {
            if IsWindow(Some(self.hwnd)).as_bool() {
                let _ = DestroyWindow(self.hwnd);
            }
        }
    }
}

impl App {
    pub(crate) unsafe fn glance_visible(&self) -> bool {
        self.card
            .as_ref()
            .is_some_and(|card| IsWindowVisible(card.hwnd).as_bool())
    }
    pub(crate) unsafe fn hide_glance(&mut self) {
        let _ = KillTimer(Some(self.hwnd), 3);
        self.glance = None;
        self.glance_wait = None;
        if let Some(card) = self
            .card
            .as_ref()
            .filter(|c| IsWindowVisible(c.hwnd).as_bool())
        {
            let _ = ShowWindow(card.hwnd, SW_HIDE);
        }
    }
    pub(crate) unsafe fn refresh_glance(&mut self) -> Result<()> {
        let Some(id) = self.glance else {
            self.hide_glance();
            return Ok(());
        };
        if self.current().is_some_and(|t| t.id == id)
            || self.preferences.hide_pin_previews
            || self.preferences.horizontal
            || self.preferences.collapsed
            || self.icon_column()
            || self.column_hidden()
            || (self.smoke.is_none()
                && (GetForegroundWindow() != self.hwnd
                    || !IsWindowVisible(self.hwnd).as_bool()
                    || [VK_LBUTTON, VK_RBUTTON, VK_MBUTTON, VK_XBUTTON1, VK_XBUTTON2]
                        .iter()
                        .any(|key| GetAsyncKeyState(key.0 as i32) < 0)))
            || self.field_open
            || self.settings_open
        {
            self.hide_glance();
            return Ok(());
        }
        let mut pins = self
            .tabs
            .iter()
            .filter(|t| t.pinned && !self.listed(t))
            .enumerate();
        let Some((n, tab)) = pins.find(|(_, t)| t.id == id) else {
            self.hide_glance();
            return Ok(());
        };
        if self
            .glance_wait
            .is_some_and(|start| start.elapsed() < std::time::Duration::from_millis(350))
            && tab.capturing
            && tab.picture.is_none()
            && self.private_folder.is_none()
        {
            return Ok(());
        }
        self.glance_wait = None;
        if self.card.is_none() {
            self.card = Some(Card::new(self.hwnd)?);
        }
        let x =
            self.column_origin() + 10. + (n % self.pin_columns()) as f32 * (self.pin_size() + 4.);
        let mut anchor = POINT {
            x: ((if self.right_column() {
                x - 270.
            } else {
                x + self.pin_size() + 10.
            }) * self.scale)
                .round() as i32,
            y: ((self.pins_top() - 4. + (n / self.pin_columns()) as f32 * (self.pin_size() + 4.))
                * self.scale)
                .round() as i32,
        };
        ClientToScreen(self.hwnd, &mut anchor).ok()?;
        let motion = self.chrome_motion();
        self.card.as_mut().unwrap().show(
            anchor,
            self.scale,
            self.preferences.dark,
            motion,
            tab,
            if self.private_folder.is_some() {
                None
            } else {
                tab.picture.as_ref()
            },
        )
    }

    pub(crate) unsafe fn check_glance_privacy_and_sleep(&mut self) -> Result<()> {
        let id = self.glance.ok_or_else(|| Error::from(E_FAIL))?;
        let height = |app: &Self| -> Result<i32> {
            let mut rect = RECT::default();
            GetClientRect(app.card.as_ref().unwrap().hwnd, &mut rect)?;
            Ok(rect.bottom - rect.top)
        };
        let index = self
            .tabs
            .iter()
            .position(|t| t.id == id)
            .ok_or_else(|| Error::from(E_FAIL))?;
        let named = self.tabs[index].named;
        let old_title = self.tabs[index].title.clone();
        let old_document = self.tabs[index].document_title.clone();
        self.tabs[index].named = true;
        self.tabs[index].title = "My pinned page".into();
        self.event(Event::Title(id, "(4) Mailbox".into()))?;
        let pin = &self.tabs[index];
        self.smoke_results["glance_live_title_and_unread_pass"] = (pin.title == "My pinned page"
            && pin.preview_title() == "(4) Mailbox"
            && pin.preview_unread().as_deref() == Some("4")
            && self.glance_visible())
        .into();
        self.tabs[index].named = named;
        self.tabs[index].title = old_title;
        self.tabs[index].document_title = old_document;
        let kept = self.tabs[index].picture.take();
        let pending = self.tabs[index].capturing;
        self.tabs[index].capturing = true;
        let generation = self.tabs[index].generation;
        self.hide_glance();
        self.glance = Some(id);
        self.glance_wait = Some(Instant::now());
        self.refresh_glance()?;
        let waiting = !self.glance_visible();
        self.event(Event::Picture(id, generation.wrapping_sub(1), None))?;
        let stale = self.tabs[index].capturing && self.glance_wait.is_some();
        self.event(Event::Picture(id, generation, None))?;
        let fallback = self.glance_visible() && !self.tabs[index].capturing;
        self.tabs[index].picture = kept;
        self.tabs[index].capturing = pending;
        self.refresh_glance()?;
        self.smoke_results["glance_waits_for_current_capture_pass"] =
            (waiting && stale && fallback).into();
        let normal_height = height(self)?;
        let original = self.private_folder.replace(smoke_file());
        self.request_picture(id);
        let private = self.refresh_glance().and_then(|_| height(self));
        self.private_folder = original;
        let suppressed = self
            .tabs
            .iter()
            .find(|t| t.id == id)
            .is_some_and(|t| !t.capturing && t.picture.is_some());
        let private_height = private?;
        self.smoke_results["glance_private_picture_suppressed_pass"] =
            (suppressed && normal_height - private_height >= (150. * self.scale) as i32).into();

        self.append_tab("https://sleeping.aeris.test/".into())?;
        let tab = self.tabs.last_mut().unwrap();
        tab.pinned = true;
        tab.title = "Sleeping pin".into();
        let sleeping = tab.id;
        self.glance = Some(sleeping);
        let shown = self.refresh_glance();
        self.request_picture(sleeping);
        let tab = self.tabs.pop().unwrap();
        self.glance = Some(id);
        self.smoke_results["glance_asleep_without_wake_pass"] = (shown.is_ok()
            && self.glance_visible()
            && tab.web.is_none()
            && !tab.requested.get()
            && !tab.capturing)
            .into();
        shown
    }
}
