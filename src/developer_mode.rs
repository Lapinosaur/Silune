use crate::*;
use rusqlite::OptionalExtension;
use std::collections::BTreeMap;
use webview2_com::{CallDevToolsProtocolMethodCompletedHandler, NavigationStartingEventHandler};

#[derive(Default)]
pub struct Rules {
    local: bool,
    sites: BTreeMap<(i64, String), bool>,
}
impl Rules {
    fn on(&self, profile: i64, url: &str) -> bool {
        let Some(host) = shield::host(url) else {
            return false;
        };
        self.sites
            .get(&(profile, host.clone()))
            .copied()
            .unwrap_or_else(|| {
                self.local
                    && (matches!(host.as_str(), "localhost" | "[::1]")
                        || host.ends_with(".localhost")
                        || host.ends_with(".test")
                        || host
                            .parse::<std::net::Ipv4Addr>()
                            .is_ok_and(|a| a.is_loopback()))
            })
    }
}
fn call(web: &ICoreWebView2, method: PCWSTR, parameters: PCWSTR) -> Result<()> {
    unsafe {
        web.CallDevToolsProtocolMethod(
            method,
            parameters,
            &CallDevToolsProtocolMethodCompletedHandler::create(Box::new(|_, _| Ok(()))),
        )
    }
}
fn cache(web: &ICoreWebView2, disabled: bool) -> Result<()> {
    call(
        web,
        w!("Network.setCacheDisabled"),
        if disabled {
            w!("{\"cacheDisabled\":true}")
        } else {
            w!("{\"cacheDisabled\":false}")
        },
    )
}
pub unsafe fn attach(web: &ICoreWebView2, profile: i64, rules: Rc<RefCell<Rules>>) -> Result<()> {
    web.add_NavigationStarting(
        &NavigationStartingEventHandler::create(Box::new(move |web, args| {
            if let (Some(web), Some(args)) = (web, args) {
                let url = browser::take_string(|p| args.Uri(p))?;
                let disabled = rules.borrow().on(profile, &url);
                cache(&web, disabled)?;
            }
            Ok(())
        })),
        &mut 0,
    )
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Command {
    Inspector,
    Reload,
    ToggleSite,
    Local,
}
unsafe extern "system" fn bar_proc(hwnd: HWND, msg: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    if msg == WM_COMMAND && matches!(w.0 & 0xffff, 1 | 2) {
        if let Ok(parent) = GetParent(hwnd) {
            let what = if w.0 & 0xffff == 1 {
                Command::Inspector
            } else {
                Command::Reload
            };
            emit(parent, Event::Action(Action::Developer(what)));
        }
        return LRESULT(0);
    }
    DefWindowProcW(hwnd, msg, w, l)
}
pub struct Bar {
    host: HWND,
    address: HWND,
    tools: HWND,
    reload: HWND,
    last: RefCell<String>,
}
impl Drop for Bar {
    fn drop(&mut self) {
        unsafe {
            let _ = DestroyWindow(self.host);
        }
    }
}
impl Bar {
    pub unsafe fn new(parent: HWND) -> Result<Self> {
        let class = w!("AerisLocalDeveloperBar");
        let instance = HINSTANCE(GetModuleHandleW(None)?.0);
        RegisterClassW(&WNDCLASSW {
            hInstance: instance,
            lpszClassName: class,
            lpfnWndProc: Some(bar_proc),
            hbrBackground: GetSysColorBrush(COLOR_BTNFACE),
            hCursor: LoadCursorW(None, IDC_ARROW)?,
            ..Default::default()
        });
        let host = CreateWindowExW(
            WS_EX_CONTROLPARENT,
            class,
            w!("Developer tools"),
            WS_CHILD | WS_CLIPCHILDREN | WS_BORDER,
            0,
            0,
            1,
            1,
            Some(parent),
            None,
            Some(instance),
            None,
        )?;
        native_bubbles::attach(host, native_bubbles::Role::Panel);
        let mut bar = Self {
            host,
            address: HWND::default(),
            tools: HWND::default(),
            reload: HWND::default(),
            last: Default::default(),
        };
        for (id, name, label, style, slot) in [
            (
                0,
                w!("EDIT"),
                w!("Page address"),
                WINDOW_STYLE((ES_READONLY | ES_AUTOHSCROLL) as u32),
                &mut bar.address,
            ),
            (
                1,
                w!("BUTTON"),
                w!("Inspect"),
                WINDOW_STYLE(0),
                &mut bar.tools,
            ),
            (
                2,
                w!("BUTTON"),
                w!("Hard reload"),
                WINDOW_STYLE(0),
                &mut bar.reload,
            ),
        ] {
            *slot = CreateWindowExW(
                WINDOW_EX_STYLE(0),
                name,
                label,
                WS_CHILD | WS_VISIBLE | WS_TABSTOP | style,
                0,
                0,
                1,
                1,
                Some(host),
                Some(HMENU(id as *mut _)),
                Some(instance),
                None,
            )?;
            native_buttons::attach(*slot, false);
            SendMessageW(
                *slot,
                WM_SETFONT,
                Some(WPARAM(GetStockObject(DEFAULT_GUI_FONT).0 as usize)),
                Some(LPARAM(0)),
            );
        }
        Ok(bar)
    }
}
impl App {
    pub(crate) fn local_dev_enabled(&self) -> bool {
        self.dev_rules.borrow().local
    }
    pub(crate) unsafe fn sync_dev_rules(&self) -> Result<()> {
        let local = self
            .library
            .query_row(
                "SELECT value FROM desktop_settings WHERE key='developer_local'",
                [],
                |r| r.get::<_, bool>(0),
            )
            .optional()
            .map_err(spaces::database_error)?
            .unwrap_or(false);
        let mut stmt = self
            .library
            .prepare("SELECT profile,host,enabled FROM developer_sites")
            .map_err(spaces::database_error)?;
        let sites = stmt
            .query_map([], |r| Ok(((r.get(0)?, r.get(1)?), r.get(2)?)))
            .map_err(spaces::database_error)?
            .collect::<rusqlite::Result<BTreeMap<_, _>>>()
            .map_err(spaces::database_error)?;
        let next = Rules { local, sites };
        let mut rules = self.dev_rules.borrow_mut();
        if next.local == rules.local && next.sites == rules.sites {
            return Ok(());
        }
        for t in self.pages() {
            if next.on(t.profile, &t.url) != rules.on(t.profile, &t.url) {
                if let Some(web) = &t.web {
                    cache(web, next.on(t.profile, &t.url))?;
                }
            }
        }
        *rules = next;
        drop(rules);
        self.layout();
        self.invalidate();
        Ok(())
    }
    pub(crate) fn developer_site(&self) -> bool {
        self.current()
            .is_some_and(|t| self.dev_rules.borrow().on(t.profile, &t.url))
    }
    pub(crate) unsafe fn developer_action(&mut self, cmd: Command) -> Result<()> {
        match cmd {
            Command::Local => {
                self.library
                    .execute(
                        "INSERT OR REPLACE INTO desktop_settings VALUES('developer_local',?)",
                        [!self.local_dev_enabled()],
                    )
                    .map_err(spaces::database_error)?;
            }
            Command::ToggleSite => {
                if let Some((p, h)) = self.current_site_rule() {
                    self.library
                        .execute(
                            "INSERT OR REPLACE INTO developer_sites VALUES(?,?,?)",
                            rusqlite::params![p, h, !self.developer_site()],
                        )
                        .map_err(spaces::database_error)?;
                } else {
                    return Ok(());
                }
            }
            Command::Inspector | Command::Reload => {
                let Some((id, web)) = self
                    .current()
                    .and_then(|t| t.web.as_ref().map(|web| (t.id, web)))
                else {
                    return Ok(());
                };
                return if cmd == Command::Inspector {
                    crate::page_activity::open_inspector(id, web)
                } else {
                    call(web, w!("Page.reload"), w!("{\"ignoreCache\":true}"))
                };
            }
        }
        self.sync_dev_rules()
    }
    pub(crate) unsafe fn layout_dev_bar(&self) {
        let bar = &self.dev_bar;
        if !self.developer_site()
            || self.field_open
            || self.settings_open
            || self.presentation.is_some()
            || self.peek.is_some()
        {
            let _ = ShowWindow(bar.host, SW_HIDE);
            return;
        }
        let frame = self.bounds();
        let px = |dip: f32| (dip * self.scale).round() as i32;
        let width = (frame.right - frame.left - px(20.)).min(px(580.)).max(1);
        let height = px(32.);
        let _ = SetWindowPos(
            bar.host,
            Some(HWND_TOP),
            frame.left + px(8.),
            frame.bottom - height - px(8.),
            width,
            height,
            SWP_NOACTIVATE | SWP_SHOWWINDOW,
        );
        let addr = (width - px(154.)).max(1);
        for (control, x, w) in [
            (bar.address, px(4.), addr),
            (bar.tools, addr + px(6.), px(57.)),
            (bar.reload, addr + px(65.), px(83.)),
        ] {
            let _ = SetWindowPos(
                control,
                None,
                x,
                px(3.),
                w,
                px(24.),
                SWP_NOZORDER | SWP_NOACTIVATE,
            );
        }
        if let Some(t) = self.current() {
            if *bar.last.borrow() != t.url {
                let _ = SetWindowTextW(bar.address, PCWSTR(wide(&t.url).as_ptr()));
                bar.last.replace(t.url.clone());
            }
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn local_mode_checks_the_parsed_host_and_profile() {
        let mut rules = Rules {
            local: true,
            ..Default::default()
        };
        for url in [
            "http://localhost:8080",
            "https://a.test/f",
            "http://127.12.0.2",
            "http://[::1]/",
        ] {
            assert!(rules.on(1, url))
        }
        for url in [
            "https://localhost.example.com",
            "https://a.test@external.example/",
            "aeris://start",
        ] {
            assert!(!rules.on(1, url))
        }
        rules.sites.insert((2, "localhost".into()), false);
        assert!(!rules.on(2, "http://localhost/"));
    }
}
