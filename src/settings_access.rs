use crate::*;
use accesskit::{
    Action as AxAction, ActionData, ActionHandler, ActionRequest, ActivationHandler, Node, NodeId,
    Rect, Role, Tree, TreeUpdate,
};
use accesskit_windows::Adapter;
use std::sync::{Arc, Mutex};
use windows::Win32::UI::Shell::{DefSubclassProc, SetWindowSubclass};
use windows_accesskit::Win32::Foundation as Bridge;

pub(super) const SYNC: u32 = WM_APP + 0x497;
pub(super) const ACTION: u32 = WM_APP + 0x498;
const ROOT: NodeId = NodeId(0);

#[derive(Clone, Copy, PartialEq)]
enum Target {
    Search,
    Page(Page),
    Row(Page, setting_controls::Setting),
    Radio(usize),
    Result(settings_search::Hit, bool),
    Chrome(i32),
}

#[derive(Default)]
struct Controls {
    next: u64,
    current: Vec<(Target, NodeId)>,
}

struct Handler {
    owner: isize,
    requests: Arc<Mutex<Vec<ActionRequest>>>,
}
impl ActionHandler for Handler {
    fn do_action(&mut self, request: ActionRequest) {
        if let Ok(mut pending) = self.requests.lock() {
            pending.push(request);
            unsafe {
                let _ = PostMessageW(Some(HWND(self.owner as _)), ACTION, WPARAM(0), LPARAM(0));
            }
        }
    }
}

struct Host {
    hwnd: HWND,
    adapter: Adapter,
    controls: Controls,
    requests: Arc<Mutex<Vec<ActionRequest>>>,
    size: (i32, i32),
    focused: bool,
}

thread_local! {
    static HOST: RefCell<Option<Host>> = const { RefCell::new(None) };
    static QUEUED: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

pub(super) unsafe fn schedule(hwnd: HWND, open: bool) {
    if (open || HOST.with(|h| h.try_borrow().is_ok_and(|h| h.is_some()))) && !QUEUED.replace(true) {
        let _ = PostMessageW(Some(hwnd), SYNC, WPARAM(0), LPARAM(0));
    }
}

struct Initial<'a>(&'a mut Controls);
impl ActivationHandler for Initial<'_> {
    fn request_initial_tree(&mut self) -> Option<TreeUpdate> {
        APP.with(|cell| {
            let app = cell.try_borrow().ok()?;
            let app = app.as_ref().filter(|a| a.settings_open)?;
            Some(unsafe { build(app, self.0) })
        })
    }
}

unsafe extern "system" fn host_proc(
    hwnd: HWND,
    msg: u32,
    w: WPARAM,
    l: LPARAM,
    _: usize,
    _: usize,
) -> LRESULT {
    if msg == WM_GETOBJECT {
        let result = HOST.with(|state| {
            let mut slot = state.try_borrow_mut().ok()?;
            let host = slot.as_mut().filter(|h| h.hwnd == hwnd)?;
            host.adapter
                .handle_wm_getobject(
                    Bridge::WPARAM(w.0),
                    Bridge::LPARAM(l.0),
                    &mut Initial(&mut host.controls),
                )
                .map(Into::<Bridge::LRESULT>::into)
        });
        if let Some(result) = result {
            return LRESULT(result.0);
        }
    }
    // UI Automation can place Win32 focus on the provider HWND after SetFocus.
    // Keep the normal Settings keyboard path for its virtual controls.
    if matches!(
        msg,
        WM_KEYDOWN | WM_KEYUP | WM_CHAR | WM_SYSKEYDOWN | WM_SYSKEYUP
    ) {
        if let Ok(parent) = GetParent(hwnd) {
            return SendMessageW(parent, msg, Some(w), Some(l));
        }
    }
    if matches!(msg, WM_SETFOCUS | WM_KILLFOCUS) {
        if let Ok(parent) = GetParent(hwnd) {
            let _ = InvalidateRect(Some(parent), None, false);
        }
    }
    if msg == WM_NCHITTEST {
        return LRESULT(HTTRANSPARENT as isize);
    }
    DefSubclassProc(hwnd, msg, w, l)
}

impl Host {
    unsafe fn new(owner: HWND) -> Result<Self> {
        // The semantic host is a sibling of the native edit and WebView2. It never takes pointer input or paints over the application.
        let hwnd = CreateWindowExW(
            WS_EX_LAYERED | WS_EX_TRANSPARENT | WS_EX_NOACTIVATE,
            w!("STATIC"),
            w!("Settings"),
            WS_CHILD,
            0,
            0,
            1,
            1,
            Some(owner),
            None,
            None,
            None,
        )?;
        SetLayeredWindowAttributes(hwnd, COLORREF(0), 0, LWA_ALPHA)?;
        SetWindowSubclass(hwnd, Some(host_proc), 1, 0).ok()?;
        let requests = Arc::new(Mutex::new(Vec::new()));
        let handler = Handler {
            owner: owner.0 as isize,
            requests: requests.clone(),
        };
        let adapter = Adapter::new(Bridge::HWND(hwnd.0), false, handler);
        Ok(Self {
            hwnd,
            adapter,
            requests,
            controls: Controls::default(),
            size: (0, 0),
            focused: false,
        })
    }
}

pub(super) unsafe fn sync() {
    QUEUED.set(false);
    let events = APP.with(|cell| {
        let Ok(borrow) = cell.try_borrow() else {
            return None;
        };
        let app = borrow.as_ref()?;
        if !app.settings_open {
            let old = HOST.with(|s| s.borrow_mut().take());
            if let Some(old) = old {
                let _ = DestroyWindow(old.hwnd);
            }
            return None;
        }
        if HOST.with(|s| s.borrow().is_none()) {
            let host = Host::new(app.hwnd).ok()?;
            HOST.with(|s| *s.borrow_mut() = Some(host));
        }
        let size = (
            (app.width * app.scale).round() as i32,
            (app.height * app.scale).round() as i32,
        );
        let bounds = HOST.with(|s| {
            let mut state = s.borrow_mut();
            let host = state.as_mut()?;
            if host.size == size {
                return None;
            }
            host.size = size;
            Some(host.hwnd)
        });
        if let Some(hwnd) = bounds {
            let _ = SetWindowPos(
                hwnd,
                Some(HWND_BOTTOM),
                0,
                0,
                size.0,
                size.1,
                SWP_NOACTIVATE | SWP_SHOWWINDOW,
            );
        }
        HOST.with(|s| {
            let mut state = s.borrow_mut();
            let host = state.as_mut()?;
            let focus = GetFocus();
            let focused =
                focus == host.hwnd || focus == app.hwnd || focus == app.settings_search.edit;
            let change = (focused != host.focused)
                .then(|| host.adapter.update_window_focus_state(focused))
                .flatten();
            host.focused = focused;
            let tree = host
                .adapter
                .update_if_active(|| build(app, &mut host.controls));
            Some((change, tree))
        })
    });
    if let Some((focus, tree)) = events {
        if let Some(events) = tree {
            events.raise();
        }
        if let Some(events) = focus {
            events.raise();
        }
    }
}

struct Builder<'a> {
    app: &'a App,
    previous: Vec<(Target, NodeId)>,
    controls: &'a mut Controls,
    nodes: Vec<(NodeId, Node)>,
    root: Node,
    focus: NodeId,
}
impl Builder<'_> {
    fn add(
        &mut self,
        target: Target,
        mut node: Node,
        bounds: windows::Win32::Graphics::Direct2D::Common::D2D_RECT_F,
        focused: bool,
        parent: Option<&mut Node>,
    ) -> NodeId {
        let id = self
            .previous
            .iter()
            .find(|(key, _)| *key == target)
            .map(|(_, id)| *id)
            .unwrap_or_else(|| {
                self.controls.next += 1;
                NodeId(self.controls.next)
            });
        self.controls.current.push((target, id));
        let s = self.app.scale as f64;
        node.set_bounds(Rect {
            x0: bounds.left as f64 * s,
            y0: bounds.top as f64 * s,
            x1: bounds.right as f64 * s,
            y1: bounds.bottom as f64 * s,
        });
        if focused {
            self.focus = id;
        }
        parent.unwrap_or(&mut self.root).push_child(id);
        self.nodes.push((id, node));
        id
    }
}

fn control(role: Role, label: &str) -> Node {
    let mut node = Node::new(role);
    node.set_label(label);
    node.add_action(AxAction::Focus);
    node.add_action(AxAction::Click);
    node
}

unsafe fn build(app: &App, controls: &mut Controls) -> TreeUpdate {
    use components::Value;
    let mut b = Builder {
        app,
        previous: std::mem::take(&mut controls.current),
        controls,
        nodes: Vec::new(),
        root: Node::new(Role::Group),
        focus: ROOT,
    };
    b.root.set_label(app.language.text("Settings"));
    let x = app.left() + 20.;
    let dy = app.page_top() - 8.;
    let mut search = control(Role::TextInput, app.language.text("Find a setting"));
    search.set_value(app.settings_search.query.as_str());
    search.add_action(AxAction::SetValue);
    let search_id = b.add(
        Target::Search,
        search,
        graphics::rect(x - 5., 65. + dy, x + 168., 93. + dy),
        GetFocus() == app.settings_search.edit,
        None,
    );
    for (i, page) in Page::RAIL.iter().copied().enumerate() {
        let y = Page::row_y(i) + dy;
        b.add(
            Target::Page(page),
            control(Role::Button, app.language.text(page.title())),
            graphics::rect(x - 6., y, x + 170., y + 29.),
            app.settings_focus == 3000 + i as i32,
            None,
        );
    }
    let card = app.settings_card();
    if app.settings_search.active() {
        for (n, i) in app.search_slice().enumerate() {
            let hit = app.settings_search.hits[i];
            let setting = hit.page.controls()[hit.row];
            let r = card.row(n);
            let mut link = control(Role::Button, &setting.display_label(app));
            link.set_description(app.language.text(hit.page.title()));
            b.add(Target::Result(hit, false), link, r, false, None);
            if let Value::Toggle(on) = setting.value(app) {
                let mut toggle = control(Role::CheckBox, &setting.display_label(app));
                toggle.set_toggled(on.into());
                if !setting.enabled(app) {
                    toggle.set_disabled();
                }
                b.add(
                    Target::Result(hit, true),
                    toggle,
                    graphics::rect(r.right - 52., r.top, r.right, r.bottom),
                    false,
                    None,
                );
            }
        }
    } else {
        let rows = app.visible_settings();
        for (local, i) in app.settings_slice().enumerate() {
            let setting = rows[i];
            let r = card.row(local);
            let focused = app.settings_focus == 4000 + i as i32;
            if app.window_choices() && i < 2 {
                let (base, labels) = if i == 0 {
                    (0, &settings_choices::TABS[..])
                } else {
                    (4, &settings_choices::PAGE[..])
                };
                let mut group = Node::new(Role::RadioGroup);
                group.set_label(
                    app.language
                        .text(if i == 0 { "Tabs" } else { "Page frame" }),
                );
                let selected = app.selected_window_choice(i);
                for (index, label) in labels.iter().enumerate() {
                    let mut radio = control(Role::RadioButton, app.language.text(label));
                    radio.set_toggled((index == selected).into());
                    b.add(
                        Target::Radio(base + index),
                        radio,
                        card.choice_rect(local, index),
                        focused && index == selected,
                        Some(&mut group),
                    );
                }
                b.add(
                    Target::Row(app.settings_page, setting),
                    group,
                    r,
                    false,
                    None,
                );
                continue;
            }
            let label = setting.display_label(app);
            let mut node = control(Role::Button, &label);
            match setting.value(app) {
                Value::Toggle(on) => {
                    node = control(Role::CheckBox, &label);
                    node.set_toggled(on.into());
                }
                Value::Text(v) | Value::Keys(v) | Value::Preview(v, _) => node.set_description(v),
                Value::Detail(_, v) => node.set_description(v),
                Value::ActionDetail { detail, .. } | Value::Illustrated(_, detail, _) => {
                    node.set_description(detail)
                }
                Value::TogglePage(on) | Value::ToggleMenu { on, .. } => {
                    node.set_description(if on { "On" } else { "Off" })
                }
                _ => {}
            }
            if setting == setting_controls::Setting::Visual(visual_settings::Item::Intensity) {
                node = Node::new(Role::Slider);
                node.set_label(label);
                node.set_numeric_value(app.intensity_value() as f64);
                node.set_min_numeric_value(0.);
                node.set_max_numeric_value(100.);
                node.set_numeric_value_step(1.);
                node.add_action(AxAction::Focus);
                node.add_action(AxAction::SetValue);
            }
            if !setting.enabled(app) {
                node.set_disabled();
            }
            b.add(
                Target::Row(app.settings_page, setting),
                node,
                r,
                focused,
                None,
            );
        }
    }
    for (id, bounds) in app.theme_swatches() {
        let index = (id - 9300) as usize;
        let mut swatch = control(
            Role::RadioButton,
            app.language.text(home::BACKGROUNDS[index].name),
        );
        swatch.set_toggled((app.preferences.background == index).into());
        b.add(
            Target::Chrome(id),
            swatch,
            bounds,
            app.settings_focus == id,
            None,
        );
    }
    b.add(
        Target::Chrome(25),
        control(Role::Button, app.language.text("Actions")),
        app.settings_action_button().bounds,
        app.settings_focus == 25,
        None,
    );
    b.add(
        Target::Chrome(2),
        control(Role::Button, "Close Settings"),
        graphics::rect(
            app.content_right() - 46.,
            dy + 10.,
            app.content_right() - 8.,
            dy + 46.,
        ),
        app.settings_focus == 2,
        None,
    );
    if GetFocus() == app.settings_search.edit {
        b.focus = search_id;
    }
    b.nodes.push((ROOT, b.root));
    TreeUpdate {
        nodes: b.nodes,
        tree: Some(Tree::new(ROOT)),
        focus: b.focus,
    }
}

pub(super) unsafe fn handle_actions(app: &mut App) -> Result<()> {
    if !app.settings_open {
        return Ok(());
    }
    let actions = HOST.with(|s| {
        let state = s.borrow();
        let Some(host) = state.as_ref() else {
            return Vec::new();
        };
        let Ok(mut queue) = host.requests.lock() else {
            return Vec::new();
        };
        queue
            .drain(..)
            .filter_map(|r| {
                host.controls
                    .current
                    .iter()
                    .find(|(_, id)| *id == r.target)
                    .map(|(k, _)| (*k, r))
            })
            .collect::<Vec<_>>()
    });
    for (target, request) in actions {
        let click = request.action == AxAction::Click;
        if !click && !matches!(request.action, AxAction::Focus | AxAction::SetValue) {
            continue;
        }
        match target {
            Target::Search => {
                app.focus_settings_search(false);
                if let Some(ActionData::Value(text)) = request.data {
                    SetWindowTextW(app.settings_search.edit, PCWSTR(wide(&text).as_ptr()))?;
                    app.settings_search.read(&app.language);
                }
            }
            Target::Page(page) => {
                let _ = SetFocus(Some(app.hwnd));
                if click {
                    app.open_settings_page(page)?;
                }
                if let Some(i) = Page::RAIL.iter().position(|p| *p == page) {
                    app.settings_focus = 3000 + i as i32;
                }
            }
            Target::Radio(index) if app.window_choices() => {
                let _ = SetFocus(Some(app.hwnd));
                app.settings_focus = 4000 + i32::from(index >= 4);
                if click {
                    app.apply_window_choice(settings_choices::FIRST + index as i32)?;
                }
                app.reveal_setting();
            }
            Target::Row(page, setting)
                if page == app.settings_page
                    && !app.settings_search.active()
                    && setting.enabled(app) =>
            {
                if let Some(i) = app.visible_settings().iter().position(|s| *s == setting) {
                    let _ = SetFocus(Some(app.hwnd));
                    app.settings_focus = 4000 + i as i32;
                    app.reveal_setting();
                    if setting
                        == setting_controls::Setting::Visual(visual_settings::Item::Intensity)
                    {
                        if let Some(ActionData::NumericValue(value)) = request.data {
                            if value.is_finite() {
                                app.commit_intensity(value.round().clamp(0., 100.) as i64)?;
                            }
                        }
                    } else if click {
                        app.settings_key(0x0d, false)?;
                    }
                }
            }
            Target::Result(hit, toggle) => {
                if let Some(i) = app.settings_search.hits.iter().position(|h| *h == hit) {
                    app.settings_search.selected = i;
                    if click && toggle {
                        let setting = hit.page.controls()[hit.row];
                        if setting.enabled(app)
                            && matches!(setting.value(app), components::Value::Toggle(_))
                        {
                            setting.activate(app, 0., 0.)?;
                        }
                    } else if click {
                        app.choose_setting_hit(i)?;
                    }
                }
            }
            Target::Chrome(id) => {
                if click && id == 2 {
                    app.action(Action::Settings)?;
                } else {
                    let _ = SetFocus(Some(app.hwnd));
                    app.settings_focus = id;
                    if click {
                        app.settings_key(0x0d, false)?;
                    }
                }
            }
            _ => {}
        }
        app.invalidate();
    }
    Ok(())
}
