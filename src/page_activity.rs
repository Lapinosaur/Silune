use crate::*;
use std::collections::BTreeMap;
use std::time::Duration;
use webview2_com::{
    CallDevToolsProtocolMethodCompletedHandler, DevToolsProtocolEventReceivedEventHandler,
};

pub(super) struct Activity {
    pid: u32,
    dialog: Rc<Cell<bool>>,
}

impl Activity {
    pub(super) unsafe fn listen(tab: u64, web: &ICoreWebView2) -> Result<Self> {
        let mut pid = 0;
        web.BrowserProcessId(&mut pid)?;
        let dialog = Rc::new(Cell::new(false));
        for (event, open) in [
            (w!("Page.javascriptDialogOpening"), true),
            (w!("Page.javascriptDialogClosed"), false),
        ] {
            let pending = dialog.clone();
            web.GetDevToolsProtocolEventReceiver(event)?
                .add_DevToolsProtocolEventReceived(
                    &DevToolsProtocolEventReceivedEventHandler::create(Box::new(move |_, _| {
                        pending.set(open);
                        Ok(())
                    })),
                    &mut 0,
                )?;
        }
        web.CallDevToolsProtocolMethod(
            w!("Page.enable"),
            w!("{}"),
            &CallDevToolsProtocolMethodCompletedHandler::create(Box::new(|result, _| result)),
        )?;
        // Older runtimes can still protect candidate pages using the inspector title.
        let _ = listen_for_inspect(tab, web);
        Ok(Self { pid, dialog })
    }
}

struct Window {
    hwnd: HWND,
    title: String,
}

fn windows_for(pid: u32) -> Vec<Window> {
    let mut windows = Vec::new();
    unsafe {
        let mut previous = None;
        while let Ok(hwnd) = FindWindowExW(None, previous, w!("Chrome_WidgetWin_1"), None) {
            previous = Some(hwnd);
            let mut owner = 0;
            GetWindowThreadProcessId(hwnd, Some(&mut owner));
            if owner != pid || !IsWindowVisible(hwnd).as_bool() {
                continue;
            }
            let len = GetWindowTextLengthW(hwnd);
            let mut title = vec![0; len.max(0) as usize + 1];
            let read = GetWindowTextW(hwnd, &mut title);
            windows.push(Window {
                hwnd,
                title: String::from_utf16_lossy(&title[..read as usize]),
            });
        }
    }
    windows
}

fn display_address(url: &str) -> &str {
    url.strip_prefix("https://")
        .or_else(|| url.strip_prefix("http://"))
        .unwrap_or(url)
        .trim_end_matches('/')
}

#[derive(Clone)]
struct Request {
    tab: u64,
    pid: u32,
    url: String,
    before: Vec<HWND>,
    at: Instant,
}

#[derive(Default)]
struct Inspectors {
    pending: Vec<Request>,
    owners: BTreeMap<(u32, usize), u64>,
    sample: Option<(u32, Instant, Vec<Window>)>,
}

thread_local! {static INSPECTORS: RefCell<Inspectors> = RefCell::new(Inspectors::default());}

impl Request {
    fn matches(&self, window: &Window) -> bool {
        !self.before.contains(&window.hwnd)
            && window
                .title
                .strip_prefix("DevTools - ")
                .is_some_and(|address| display_address(address) == display_address(&self.url))
    }

    unsafe fn capture(tab: u64, web: &ICoreWebView2) -> Option<Self> {
        let mut pid = 0;
        web.BrowserProcessId(&mut pid).ok()?;
        let url = browser::take_string(|p| web.Source(p)).ok()?;
        resolve_inspector_requests();
        let before: Vec<_> = windows_for(pid).into_iter().map(|w| w.hwnd).collect();
        INSPECTORS.with_borrow_mut(|state| {
            state.owners.retain(|&(owner, handle), _| {
                owner != pid || before.iter().any(|hwnd| hwnd.0 as usize == handle)
            });
        });
        Some(Self {
            tab,
            pid,
            url,
            before,
            at: Instant::now(),
        })
    }

    fn selected(mut self) {
        self.at = Instant::now();
        INSPECTORS.with_borrow_mut(|state| {
            state.pending.retain(|other| other.tab != self.tab);
            state.pending.push(self);
            state.sample = None;
        });
    }
}

unsafe fn listen_for_inspect(tab: u64, web: &ICoreWebView2) -> Result<()> {
    let menu = Rc::new(RefCell::new(None::<Request>));
    let selected = menu.clone();
    web.GetDevToolsProtocolEventReceiver(w!("Overlay.inspectNodeRequested"))?
        .add_DevToolsProtocolEventReceived(
            &DevToolsProtocolEventReceivedEventHandler::create(Box::new(move |_, _| {
                if let Some(request) = selected.borrow_mut().take() {
                    request.selected();
                }
                Ok(())
            })),
            &mut 0,
        )?;
    let listening = Rc::new(Cell::new(false));
    web.cast::<ICoreWebView2_11>()?.add_ContextMenuRequested(
        &webview2_com::ContextMenuRequestedEventHandler::create(Box::new(move |sender, args| {
            // The native menu can stay open indefinitely. Start the binding timeout only
            // when the inspected document reports a node selection.
            if let (Some(web), Some(args)) = (sender, args) {
                *menu.borrow_mut() = Request::capture(tab, &web);
                if !listening.get() {
                    enable_inspect_events(&web, &args, listening.clone())?;
                }
            }
            Ok(())
        })),
        &mut 0,
    )
}

unsafe fn enable_inspect_events(
    web: &ICoreWebView2,
    args: &ICoreWebView2ContextMenuRequestedEventArgs,
    listening: Rc<Cell<bool>>,
) -> Result<()> {
    // The first Inspect command can be chosen with the keyboard as soon as the menu
    // opens. Subscribe before WebView2 presents it, including on the first right click.
    let deferral = args.GetDeferral()?;
    let after_dom = deferral.clone();
    let target = web.clone();
    let enable = web.CallDevToolsProtocolMethod(
        w!("DOM.enable"),
        w!("{}"),
        &CallDevToolsProtocolMethodCompletedHandler::create(Box::new(move |status, _| {
            if status.is_ok() {
                let done = after_dom.clone();
                let listening = listening.clone();
                let overlay = target.CallDevToolsProtocolMethod(
                    w!("Overlay.enable"),
                    w!("{}"),
                    &CallDevToolsProtocolMethodCompletedHandler::create(Box::new(
                        move |status, _| {
                            listening.set(status.is_ok());
                            done.Complete()
                        },
                    )),
                );
                if overlay.is_ok() {
                    return Ok(());
                }
            }
            after_dom.Complete()
        })),
    );
    if enable.is_err() {
        deferral.Complete()?;
    }
    Ok(())
}

pub(super) unsafe fn opening(tab: u64, web: &ICoreWebView2) {
    if let Some(request) = Request::capture(tab, web) {
        request.selected();
    }
}

pub(super) unsafe fn open_inspector(tab: u64, web: &ICoreWebView2) -> Result<()> {
    opening(tab, web);
    web.OpenDevToolsWindow()
}

pub(super) fn resolve_inspector_requests() {
    INSPECTORS.with_borrow_mut(|state| {
        let requests = std::mem::take(&mut state.pending);
        for request in &requests {
            if request.at.elapsed() >= Duration::from_secs(4) {
                continue;
            }
            let windows = windows_for(request.pid);
            let mut fresh = windows.iter().filter(|window| request.matches(window));
            if let Some(window) = fresh.next().filter(|_| fresh.next().is_none()) {
                let ambiguous = requests.iter().any(|other| {
                    other.tab != request.tab && other.pid == request.pid && other.matches(window)
                });
                if !ambiguous {
                    state
                        .owners
                        .entry((request.pid, window.hwnd.0 as usize))
                        .or_insert(request.tab);
                    continue;
                }
            }
            state.pending.push(request.clone());
        }
    });
}

impl App {
    pub(super) fn page_activity_blocks_idle(&self, tab: &Tab) -> bool {
        let activity = tab.page_activity.borrow();
        let Some(active) = activity.as_ref().filter(|_| tab.web.is_some()) else {
            return false;
        };
        if active.dialog.get() {
            return true;
        }
        INSPECTORS.with_borrow_mut(|state| {
            if state.pending.iter().any(|r| r.tab == tab.id) {
                return true;
            }
            let pid = active.pid;
            if !state.sample.as_ref().is_some_and(|(last, at, _)| {
                *last == pid && at.elapsed() < Duration::from_millis(150)
            }) {
                let windows = windows_for(pid);
                state.owners.retain(|&(owner, handle), _| {
                    owner != pid || windows.iter().any(|w| w.hwnd.0 as usize == handle)
                });
                state.sample = Some((pid, Instant::now(), windows));
            }
            state.sample.as_ref().unwrap().2.iter().any(|window| {
                if let Some(owner) = state.owners.get(&(pid, window.hwnd.0 as usize)) {
                    return *owner == tab.id;
                }
                // An unrecognized runtime or an externally opened inspector may only
                // expose its title. Keep plausible owners alive in that case.
                let Some(address) = window
                    .title
                    .strip_prefix("DevTools - ")
                    .map(display_address)
                else {
                    return true;
                };
                address == display_address(&tab.url)
                    || !self.pages().any(|p| {
                        display_address(&p.url) == address
                            && p.page_activity
                                .borrow()
                                .as_ref()
                                .is_some_and(|a| a.pid == pid)
                    })
            })
        })
    }
}
