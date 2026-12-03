//! Install a signed package from the active official store listing.
use crate::*;

pub const BUTTON_ID: usize = 0x75a;
pub const TIMER: usize = 0x5a17;

pub struct Offer {
    button: HWND,
    target: RefCell<Option<(u64, String)>>,
    placed: Cell<bool>,
    pending: Cell<bool>,
}
impl Offer {
    pub unsafe fn new(owner: HWND) -> Result<Self> {
        let button = CreateWindowExW(
            WINDOW_EX_STYLE(0),
            w!("BUTTON"),
            w!("Add this extension to Silune"),
            WS_CHILD | WS_TABSTOP | WINDOW_STYLE(BS_PUSHBUTTON as u32),
            0,
            0,
            0,
            0,
            Some(owner),
            Some(HMENU(BUTTON_ID as _)),
            None,
            None,
        )?;
        native_buttons::attach(button, false);
        Ok(Self {
            button,
            target: RefCell::default(),
            placed: Cell::new(false),
            pending: Cell::new(false),
        })
    }
    fn target(app: &App) -> Option<(u64, &str)> {
        let tab = app.current()?;
        if app.private_folder.is_some()
            || app.settings_open
            || app.field_open
            || app.workspace.cycle.visible
            || app.fullscreen_tab().is_some()
            || app.detached.as_ref().is_some_and(|v| v.id == tab.id)
            || app.floating_video.as_ref().is_some_and(|v| v.id == tab.id)
            || app.peek.as_ref().is_some_and(|p| p.owner == tab.id)
            || tab.web.is_none()
        {
            return None;
        }
        let id = crx::store_id(&tab.url)?;
        tab.url.starts_with("https://").then_some((tab.id, id))
    }
    pub unsafe fn layout(&self, app: &App) {
        let target = Self::target(app);
        if self.target.borrow().as_ref().map(|(t, s)| (*t, s.as_str())) != target {
            *self.target.borrow_mut() = target.map(|(t, s)| (t, s.to_owned()));
            self.placed.set(false);
            self.pending.set(false);
            if target.is_some() {
                let _ = app.refresh_extensions();
                SetTimer(Some(app.hwnd), TIMER, 750, None);
            } else {
                let _ = KillTimer(Some(app.hwnd), TIMER);
            }
        }
        let Some((tab, id)) = target else {
            let _ = ShowWindow(self.button, SW_HIDE);
            return;
        };
        if self.placed.get() || app.extensions.iter().any(|e| e.id == id) {
            let _ = ShowWindow(self.button, SW_HIDE);
            return;
        }
        let busy = app.package_busy();
        let label = if busy {
            w!("Adding extension…")
        } else {
            w!("Add this extension to Silune")
        };
        let _ = SetWindowTextW(self.button, label);
        let _ = EnableWindow(self.button, !busy);
        dpi::assign_font(self.button, app.font);
        let mut b = app.bounds();
        if let Some(pair) = app.split.filter(|p| p.contains(&tab)) {
            let edge = b.left + ((b.right - b.left) as f32 * app.split_ratio) as i32;
            if pair[0] == tab {
                b.right = edge;
            } else {
                b.left = edge;
            }
        }
        let px = |v: f32| (v * app.scale).round() as i32;
        let width = px(210.).min((b.right - b.left - px(8.)).max(1));
        let height = px(34.);
        let _ = SetWindowPos(
            self.button,
            Some(HWND_TOP),
            b.left + (b.right - b.left - width) / 2,
            b.bottom - px(54.),
            width,
            height,
            SWP_NOACTIVATE | SWP_SHOWWINDOW,
        );
        let region = CreateRoundRectRgn(0, 0, width + 1, height + 1, height, height);
        if SetWindowRgn(self.button, Some(region), true) == 0 {
            let _ = DeleteObject(region.into());
        }
    }
    pub unsafe fn tick(&self, app: &App) -> Result<()> {
        let Some((tab, id)) = Self::target(app) else {
            self.layout(app);
            return Ok(());
        };
        if self.pending.replace(true) {
            return Ok(());
        }
        let installed = app.extensions.iter().any(|e| e.id == id);
        let busy = app.package_busy();
        let label = if installed {
            "Added to Silune"
        } else if busy {
            "Adding…"
        } else {
            "Add to Silune"
        };
        let script = format!(
            "{}({:?},{},{:?})",
            include_str!("../target/web/store_offer.js")
                .trim_end()
                .trim_end_matches(';'),
            label,
            busy || installed,
            id
        );
        let expected = id.to_owned();
        let hwnd = app.hwnd;
        let web = app.current().and_then(|t| t.web.as_ref()).unwrap();
        let result = web.ExecuteScript(
            PCWSTR(wide(&script).as_ptr()),
            &webview2_com::ExecuteScriptCompletedHandler::create(Box::new(move |status, json| {
                emit(
                    hwnd,
                    Event::StorePlacement(tab, expected.clone(), status.is_ok() && json == "true"),
                );
                Ok(())
            })),
        );
        if result.is_err() {
            self.pending.set(false);
        }
        result
    }
    pub unsafe fn placement(&self, app: &App, tab: u64, id: &str, placed: bool) {
        if Self::target(app) != Some((tab, id)) {
            return;
        }
        self.pending.set(false);
        if self.placed.replace(placed) != placed {
            self.layout(app);
        }
    }
}
impl App {
    pub(crate) unsafe fn install_store_offer(
        &mut self,
        requester: u64,
        requested_url: &str,
    ) -> Result<()> {
        let Some((tab, id)) = Offer::target(self) else {
            return Ok(());
        };
        if self.package_busy() || self.extensions.iter().any(|e| e.id == id) {
            return Ok(());
        }
        let web = self.current().and_then(|t| t.web.as_ref()).unwrap();
        let actual = browser::take_string(|p| web.Source(p))?;
        if crx::store_id(&actual) != Some(id) || requester != tab || requested_url != actual {
            return Ok(());
        }
        self.store_package(&actual)?;
        self.store_offer.layout(self);
        Ok(())
    }
}
