use crate::*;
use windows::Win32::Graphics::Imaging::IWICBitmap;

#[derive(Clone, Copy)]
enum Side {
    Below,
    Right,
    Left,
}

struct Placement {
    // Screen-space viewport, excluding browser chrome and all rows of tabs.
    page: RECT,
    anchor: POINT,
    side: Side,
}

impl Placement {
    fn origin(&self, width: i32, height: i32) -> POINT {
        let page = self.page;
        POINT {
            x: match self.side {
                Side::Right => page.left,
                Side::Left => page.right - width,
                Side::Below => self.anchor.x.clamp(page.left, page.right - width),
            },
            y: match self.side {
                Side::Below => page.top,
                _ => self.anchor.y.clamp(page.top, page.bottom - height),
            },
        }
    }
}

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
            w!("Tab preview"),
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
        native_bubbles::attach(hwnd, native_bubbles::Role::Frame);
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
        placement: Placement,
        scale: f32,
        motion: bool,
        tab: &Tab,
        visible: bool,
        private: bool,
    ) -> Result<()> {
        let picture = if private {
            None
        } else {
            tab.insights.artwork.as_ref().or(tab.picture.as_ref())
        };
        let page = placement.page;
        let width = ((page.right - page.left) as f32 / scale).min(260.);
        let available = (page.bottom - page.top) as f32 / scale;
        if width < 88. || available < 64. {
            let _ = ShowWindow(self.hwnd, SW_HIDE);
            return Ok(());
        }
        let site = glance::site(&tab.url);
        let title = if !private && !tab.insights.title.is_empty() {
            tab.insights.title.as_str()
        } else if tab.preview_title().is_empty() {
            site.as_str()
        } else {
            tab.preview_title()
        };
        let recency = tab_insights::recency(tab.rest.inactive_seconds(), visible);
        let activity = if tab.rest.asleep() {
            format!("Sleeping \u{00b7} {recency}")
        } else if tab.preview_asleep() {
            format!("Tab not loaded \u{00b7} {recency}")
        } else {
            recency
        };
        let memory = tab
            .insights
            .memory
            .as_ref()
            .map(|m| {
                if tab.rest.asleep() && tab.insights.renderer.is_none() {
                    format!("{} (last sample)", m.label())
                } else {
                    m.label()
                }
            })
            .unwrap_or_else(|| {
                if tab.web.is_none() {
                    "No renderer allocated"
                } else {
                    "Renderer RAM unavailable"
                }
                .into()
            });
        let description = if private {
            ""
        } else {
            tab.insights.description.as_str()
        };
        let caption = wide(
            &[
                title,
                site.as_str(),
                description,
                activity.as_str(),
                memory.as_str(),
            ]
            .into_iter()
            .filter(|s| !s.is_empty())
            .collect::<Vec<_>>()
            .join("\n"),
        );
        SetWindowTextW(self.hwnd, PCWSTR(caption.as_ptr()))?;
        let (title, title_height) = self.graphics.card_title(title, width - 22.)?;
        let summary = 9. + title_height + 3. + 15. + 9.;
        if available < summary {
            let _ = ShowWindow(self.hwnd, SW_HIDE);
            return Ok(());
        }
        let footer = if available >= summary + 40. { 40. } else { 0. };
        let description = if !description.is_empty() && available >= summary + footer + 36. {
            Some(self.graphics.card_title(description, width - 22.)?)
        } else {
            None
        };
        let header = summary + description.as_ref().map_or(0., |(_, h)| h + 4.);
        let photo = if picture.is_some() {
            (available - header - footer).clamp(0., width * 0.62)
        } else {
            0.
        };
        let photo = if photo >= width * 0.32 { photo } else { 0. };
        let height = header + photo + footer;
        let (w, h) = (
            (width * scale).round() as i32,
            (height * scale).round() as i32,
        );
        let origin = placement.origin(w, h);
        self.graphics.resize(w as u32, h as u32)?;
        let g = &self.graphics;
        let bitmap = picture
            .filter(|_| photo > 0.)
            .map(|p: &IWICBitmap| g.context.CreateBitmapFromWicBitmap(p, None))
            .transpose()?;
        g.begin(scale, false);
        let p = native_bubbles::palette();
        let [ground, ink, muted, border] =
            [p.background, p.text, p.secondary, p.border].map(native_bubbles::rgb);
        g.panel(rect(0., 0., width, height), 10., ground, 1.);
        g.draw_layout(&title, 11., 9., ink);
        let subtitle_y = 12. + title_height;
        let domain = tab
            .preview_unread()
            .map_or(site.clone(), |n| format!("{site}  \u{00b7}  {n} unread"));
        g.text(
            &domain,
            rect(11., subtitle_y, width - 11., summary - 5.),
            11.,
            muted,
        );
        if let Some((description, _)) = &description {
            g.draw_layout(description, 11., summary - 3., muted);
        }
        if let Some(bitmap) = bitmap.filter(|_| photo > 0.) {
            let frame = rect(1., header, width - 1., header + photo - 1.);
            g.image(&bitmap, frame);
        }
        if footer > 0. {
            let y = height - footer;
            g.text(&activity, rect(11., y + 3., width - 11., y + 21.), 11., ink);
            g.text(
                &memory,
                rect(11., y + 20., width - 11., height - 2.),
                11.,
                muted,
            );
        }
        g.border(rect(0.5, 0.5, width - 0.5, height - 0.5), 10., border, 1.);
        g.end()?;
        if motion && !IsWindowVisible(self.hwnd).as_bool() {
            g.fade_in()?;
        }
        SetWindowPos(
            self.hwnd,
            Some(HWND_TOP),
            origin.x,
            origin.y,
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
    unsafe fn another_window_is_foreground(&self) -> bool {
        let foreground = GetForegroundWindow();
        !foreground.is_invalid() && foreground != self.hwnd
    }
    pub(crate) unsafe fn glance_visible(&self) -> bool {
        self.card
            .as_ref()
            .is_some_and(|card| IsWindowVisible(card.hwnd).as_bool())
    }
    pub(crate) unsafe fn hide_glance(&mut self) {
        let _ = KillTimer(Some(self.hwnd), 3);
        self.glance = None;
        self.glance_hover = None;
        self.glance_wait = None;
        if let Some(card) = self
            .card
            .as_ref()
            .filter(|c| IsWindowVisible(c.hwnd).as_bool())
        {
            let _ = ShowWindow(card.hwnd, SW_HIDE);
        }
    }
    pub(super) unsafe fn track_glance(&mut self, hit: i32, x: f32, y: f32) {
        let target = (1000..2000)
            .contains(&hit)
            .then(|| self.tabs.get((hit - 1000) as usize))
            .flatten()
            .filter(|_| {
                !self.preferences.hide_pin_previews && !self.settings_open && !self.field_open
            })
            .map(|t| t.id);
        let previous = self.glance_hover.map(|p| p.0);
        if target != previous {
            let delay = if self.glance_visible() { 80 } else { 500 };
            self.hide_glance();
            if target.is_some() {
                SetTimer(Some(self.hwnd), 3, delay, None);
            }
        }
        self.glance_hover = target.map(|id| (id, x, y));
    }
    pub(super) unsafe fn glance_tick(&mut self) -> Result<()> {
        let _ = KillTimer(Some(self.hwnd), 3);
        let Some((id, x, y)) = self.glance_hover else {
            return Ok(());
        };
        let hit = self.hit(x, y);
        if !(1000..2000).contains(&hit)
            || self
                .tabs
                .get((hit - 1000) as usize)
                .is_none_or(|t| t.id != id)
        {
            self.hide_glance();
            return Ok(());
        }
        if self.smoke.is_none() && self.another_window_is_foreground() {
            self.hide_glance();
            return Ok(());
        }
        if self.glance != Some(id) {
            self.glance = Some(id);
            self.read_preview_memory(id);
            self.read_preview_metadata(id, true);
            if self.tabs.iter().any(|t| {
                t.id == id
                    && (t.picture.is_none() || self.current().is_some_and(|active| active.id == id))
            }) {
                self.request_picture(id);
            }
            if self
                .tabs
                .iter()
                .any(|t| t.id == id && t.capturing && t.picture.is_none())
            {
                self.glance_wait = Some(Instant::now());
                SetTimer(Some(self.hwnd), 3, 360, None);
            }
        }
        self.refresh_glance()
    }
    unsafe fn glance_placement(&self, index: usize) -> Option<Placement> {
        let side = if self.preferences.horizontal {
            Side::Below
        } else if self.right_column() {
            Side::Left
        } else {
            Side::Right
        };
        let (x, y) = if self.preferences.horizontal {
            let slot = self
                .strip_layout(&self.column_rows(), self.tab_offset, false)
                .slots
                .into_iter()
                .find(|s| s.row == Row::Tab(index))?;
            (slot.x, self.page_top())
        } else {
            if self.column_hidden() {
                return None;
            }
            let y = if self.expanded_column()
                && self.tabs[index].pinned
                && !self.listed(&self.tabs[index])
            {
                let n = self.pins().iter().position(|i| *i == index)?;
                self.pins_top() + (n / self.pin_columns()) as f32 * (self.pin_size() + 4.)
            } else {
                let n = self
                    .column_rows()
                    .into_iter()
                    .skip(self.tab_offset)
                    .take(self.capacity())
                    .position(|r| r == Row::Tab(index))?;
                if self.icon_column() {
                    self.rail_tabs_top() + n as f32 * 36.
                } else {
                    self.rows_top() + n as f32 * self.row_step()
                }
            };
            (
                if self.right_column() {
                    self.page_edges().1
                } else {
                    self.page_edges().0
                },
                y,
            )
        };
        let mut origin = POINT::default();
        ClientToScreen(self.hwnd, &mut origin).ok().ok()?;
        let anchor = POINT {
            x: origin.x + (x * self.scale).round() as i32,
            y: origin.y + (y * self.scale).round() as i32,
        };
        let mut monitor = MONITORINFO {
            cbSize: size_of::<MONITORINFO>() as u32,
            ..Default::default()
        };
        GetMonitorInfoW(
            MonitorFromPoint(anchor, MONITOR_DEFAULTTONEAREST),
            &mut monitor,
        )
        .ok()
        .ok()?;
        let b = self.bounds();
        let margin = (6. * self.scale).round() as i32;
        let page = RECT {
            left: (origin.x + b.left).max(monitor.rcWork.left) + margin,
            top: (origin.y + b.top).max(monitor.rcWork.top) + margin,
            right: (origin.x + b.right).min(monitor.rcWork.right) - margin,
            bottom: (origin.y + b.bottom).min(monitor.rcWork.bottom) - margin,
        };
        (page.left < page.right && page.top < page.bottom).then_some(Placement {
            page,
            anchor,
            side,
        })
    }
    pub(crate) unsafe fn refresh_glance(&mut self) -> Result<()> {
        let Some(id) = self.glance else {
            self.hide_glance();
            return Ok(());
        };
        if self.preferences.hide_pin_previews
            || self.compact_header()
            || self.fullscreen_tab().is_some()
            || self.workspace.cycle.visible
            || self.tab_drag_capturing()
            || (self.smoke.is_none()
                && (self.another_window_is_foreground()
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
        let Some(index) = self.tabs.iter().position(|t| t.id == id) else {
            self.hide_glance();
            return Ok(());
        };
        let Some(placement) = self.glance_placement(index) else {
            self.hide_glance();
            return Ok(());
        };
        let tab = &self.tabs[index];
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
        let motion = self.chrome_motion();
        let visible = self.visible_in_deck(id);
        self.card.as_mut().unwrap().show(
            placement,
            self.scale,
            motion,
            tab,
            visible,
            self.private_folder.is_some(),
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

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn cards_follow_the_viewport_on_negative_monitor_coordinates() {
        let page = RECT {
            left: -1360,
            top: 95,
            right: -600,
            bottom: 695,
        };
        let placement = |side| {
            Placement {
                page,
                anchor: POINT { x: -625, y: 670 },
                side,
            }
            .origin(260, 220)
        };
        let header = placement(Side::Below);
        assert_eq!((header.x, header.y), (-860, 95));
        let left = placement(Side::Right);
        assert_eq!((left.x, left.y), (-1360, 475));
        let right = placement(Side::Left);
        assert_eq!((right.x, right.y), (-860, 475));
    }
}
