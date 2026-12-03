use crate::side_panel::ASSISTANTS;
use crate::*;
use windows::Win32::UI::Shell::{DefSubclassProc, SetWindowSubclass};

pub(super) const TIMER: usize = 0x79b;
pub(super) const COMMAND: u32 = WM_APP + 0x495;
pub(super) const FIRST: i32 = 24100;
pub(super) const LAST: i32 = FIRST + 3;

#[derive(Clone)]
enum Command {
    Page(Page),
    Tab(String),
    Provider(usize),
    Close(usize),
    Extension(String),
    ChooseDefault,
    Downloads,
    DownloadPreferences,
    History,
    ArchivedTabs,
    Bookmarks,
}

struct Item {
    label: String,
    action: Command,
    close: Option<usize>,
    icon: Option<usize>,
}
impl Item {
    fn new(label: impl Into<String>, action: Command) -> Self {
        Self {
            label: label.into(),
            action,
            close: None,
            icon: None,
        }
    }
}

#[derive(Default)]
pub(super) struct Flyout {
    window: HWND,
    anchor: Option<i32>,
    entered: Option<Instant>,
    outside: Option<Instant>,
    blocked: Option<i32>,
    actions: Vec<Command>,

    font: HFONT,
}
impl Flyout {
    unsafe fn hide(&mut self) {
        if !self.window.is_invalid() {
            let _ = DestroyWindow(self.window);
            self.window = HWND::default();
        }
        if !self.font.is_invalid() {
            let _ = DeleteObject(self.font.into());
            self.font = HFONT::default();
        }
        self.actions.clear();

        self.outside = None;
    }
}
impl Drop for Flyout {
    fn drop(&mut self) {
        unsafe { self.hide() }
    }
}

unsafe extern "system" fn popup(
    hwnd: HWND,
    msg: u32,
    w: WPARAM,
    l: LPARAM,
    _: usize,
    owner: usize,
) -> LRESULT {
    if msg == WM_COMMAND && w.0 >> 16 == 0 {
        let _ = PostMessageW(Some(HWND(owner as _)), COMMAND, w, LPARAM(hwnd.0 as isize));
        return LRESULT(0);
    }
    if msg == WM_PAINT {
        let mut ps = PAINTSTRUCT::default();
        let dc = BeginPaint(hwnd, &mut ps);
        SetDCBrushColor(dc, native_bubbles::palette().background);
        FillRect(dc, &ps.rcPaint, HBRUSH(GetStockObject(DC_BRUSH).0));
        let _ = EndPaint(hwnd, &ps);
        return LRESULT(0);
    }
    if msg == WM_MOUSEACTIVATE {
        return LRESULT(MA_NOACTIVATE as isize);
    }
    DefSubclassProc(hwnd, msg, w, l)
}

impl App {
    pub(super) fn panel_assistant_buttons(&self) -> impl Iterator<Item = (i32, f32)> + '_ {
        let end = self.panel_right() + 8. - 66.;
        self.open_assistants()
            .enumerate()
            .map(move |(n, i)| (FIRST + i as i32, end - 24. * (n + 1) as f32))
    }
    pub(super) fn open_assistants(&self) -> impl Iterator<Item = usize> + '_ {
        (0..4).filter(|i| {
            self.side_panel
                .iter()
                .chain(self.assistant_tabs.iter())
                .any(|t| t.assistant == Some(*i))
        })
    }
    fn footer_menu_anchor(&self, x: f32, y: f32) -> Option<i32> {
        if self.panel_site_url().is_some()
            && !self.settings_open
            && !self.field_open
            && (self.page_top()..self.page_top() + 32.).contains(&y)
        {
            if let Some((id, _)) = self
                .panel_assistant_buttons()
                .find(|(_, left)| (*left..*left + 24.).contains(&x))
            {
                return Some(id);
            }
        }
        if !self.expanded_column() || y < self.height - 44. || y > self.height - 5. {
            return None;
        }
        let id = self.hit(x, y);
        matches!(id,2..=6|24|FIRST..=LAST).then_some(id)
    }
    pub(super) unsafe fn track_footer(&mut self, x: f32, y: f32) {
        let anchor = self.footer_menu_anchor(x, y);
        if anchor.is_some() && self.footer_menu.anchor != anchor {
            self.footer_menu.hide();
            self.footer_menu.anchor = anchor;
            self.footer_menu.entered = Some(Instant::now());
            self.footer_menu.blocked = None;
            let _ = TrackMouseEvent(&mut TRACKMOUSEEVENT {
                cbSize: size_of::<TRACKMOUSEEVENT>() as u32,
                dwFlags: TME_HOVER | TME_LEAVE,
                hwndTrack: self.hwnd,
                dwHoverTime: 300,
            });
            SetTimer(Some(self.hwnd), TIMER, 80, None);
        }
    }
    pub(super) unsafe fn footer_hovered(&mut self, x: f32, y: f32) -> Result<()> {
        if let Some(id) = self.footer_menu_anchor(x, y) {
            if self.footer_menu.anchor == Some(id)
                && self.footer_menu.blocked != Some(id)
                && self.footer_menu.window.is_invalid()
            {
                self.show_footer_menu(id)?;
            }
        }
        Ok(())
    }
    pub(super) unsafe fn dismiss_footer(&mut self) {
        self.footer_menu.hide();
        self.footer_menu.blocked = self.footer_menu.anchor;
    }
    pub(super) unsafe fn footer_tick(&mut self) -> Result<()> {
        let mut screen = POINT::default();
        GetCursorPos(&mut screen)?;
        let mut client = screen;
        let _ = ScreenToClient(self.hwnd, &mut client);
        let x = client.x as f32 / self.scale;
        let y = client.y as f32 / self.scale;
        let hover = self.footer_menu_anchor(x, y);
        let win = self.footer_menu.window;
        let mut bounds = RECT::default();
        let in_popup = !win.is_invalid()
            && GetWindowRect(win, &mut bounds).is_ok()
            && screen.x >= bounds.left
            && screen.x < bounds.right
            && screen.y >= bounds.top
            && screen.y < bounds.bottom;
        if in_popup {
            self.footer_menu.outside = None;
            return Ok(());
        }
        let under_pointer = WindowFromPoint(screen);
        if hover.is_some()
            && (under_pointer == self.hwnd || IsChild(self.hwnd, under_pointer).as_bool())
        {
            self.track_footer(x, y);
            self.footer_menu.outside = None;
            if self.footer_menu.window.is_invalid()
                && self.footer_menu.blocked != hover
                && self
                    .footer_menu
                    .entered
                    .is_some_and(|t| t.elapsed().as_millis() >= 300)
            {
                if let Some(id) = hover {
                    self.show_footer_menu(id)?;
                }
            }
        } else if self
            .footer_menu
            .outside
            .get_or_insert_with(Instant::now)
            .elapsed()
            .as_millis()
            >= 220
        {
            self.footer_menu.hide();
            self.footer_menu.anchor = None;
            self.footer_menu.blocked = None;
            let _ = KillTimer(Some(self.hwnd), TIMER);
        }
        Ok(())
    }
    fn footer_items(&self, id: i32) -> Result<Vec<Item>> {
        use Command::*;
        let mut list = Vec::new();
        match id {
            6 | FIRST..=LAST => {
                let default = self.default_panel_url();
                let current = side_panel::assistant_for_url(&default);
                list.push(Item::new("Change default assistant…", ChooseDefault));
                for (index, a) in ASSISTANTS.iter().enumerate().rev() {
                    let name = if index == 4 { "Bookmarks" } else { a.name };
                    let opened = self.open_assistants().any(|i| i == index);
                    let label = if current == Some(index) {
                        format!("{name}   ·   Default")
                    } else {
                        name.into()
                    };
                    list.push(Item {
                        label,
                        action: Provider(index),
                        close: opened.then_some(index),
                        icon: Some(index),
                    });
                }
            }
            2 => {
                for &page in &[
                    crate::Page::Privacy,
                    crate::Page::Tabs,
                    crate::Page::Appearance,
                    crate::Page::General,
                ] {
                    list.push(Item::new(page.title(), Page(page)));
                }
            }
            24 => {
                list.push(Item::new(
                    "Manage extensions",
                    Page(crate::Page::Extensions),
                ));
                for ext in self.extensions.iter().filter(|e| e.enabled).take(6) {
                    list.push(Item::new(ext.name.clone(), Extension(ext.id.clone())));
                }
            }
            3 | 4 => {
                let bookmarks = id == 3;
                list.push(Item::new(
                    if bookmarks {
                        "All bookmarks"
                    } else {
                        "Full history"
                    },
                    if bookmarks { Bookmarks } else { History },
                ));
                if !bookmarks && self.private_folder.is_none() {
                    list.push(Item::new("Archived tabs", ArchivedTabs));
                }
                if bookmarks || self.private_folder.is_none() {
                    let ns = library::namespace(
                        if bookmarks {
                            self.spaces.profile
                        } else {
                            self.spaces.store
                        },
                        if bookmarks {
                            library::BOOK
                        } else {
                            library::HIST
                        },
                    );
                    let mut stmt=self.library.prepare("SELECT url,title FROM entries WHERE kind=? ORDER BY rowid DESC LIMIT 6").map_err(spaces::database_error)?;
                    let entries = stmt
                        .query_map([ns], |r| {
                            Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?))
                        })
                        .map_err(spaces::database_error)?;
                    for entry in entries {
                        let (url, title) = entry.map_err(spaces::database_error)?;
                        list.push(Item::new(
                            if title.is_empty() { url.clone() } else { title },
                            Tab(url),
                        ));
                    }
                }
            }
            5 => {
                list.push(Item::new("Download preferences", DownloadPreferences));
                list.push(Item::new("All downloads", Downloads));
            }
            _ => {}
        }
        Ok(list)
    }
    pub(super) unsafe fn show_footer_menu(&mut self, id: i32) -> Result<()> {
        self.footer_menu.hide();
        let header = (FIRST..=LAST).contains(&id);
        let anchor = if header {
            self.panel_assistant_buttons()
                .find(|(button, _)| *button == id)
                .map(|(_, x)| (x, self.page_top() + 32.))
        } else {
            self.footer_controls()
                .position(|(i, _)| i == id)
                .map(|index| {
                    (
                        self.column_origin() + 10. + index as f32 * self.foot_width(),
                        self.height - 44.,
                    )
                })
        };
        let Some((x, y)) = anchor else {
            return Ok(());
        };
        let rows = self.footer_items(id)?;
        let px = |d: f32| (d * self.scale).round() as i32;
        let mut p = POINT { x: px(x), y: px(y) };
        ClientToScreen(self.hwnd, &mut p).ok()?;
        let work = MonitorFromPoint(p, MONITOR_DEFAULTTONEAREST);
        let mut monitor = MONITORINFO {
            cbSize: size_of::<MONITORINFO>() as u32,
            ..Default::default()
        };
        GetMonitorInfoW(work, &mut monitor).ok()?;
        let font = dpi::control_font(13., self.scale)?;
        self.footer_menu.font = font;
        let dc = GetDC(Some(self.hwnd));
        let old = SelectObject(dc, font.into());
        let desired = rows
            .iter()
            .map(|item| {
                let mut measured = SIZE::default();
                let label: Vec<u16> = item.label.encode_utf16().collect();
                let _ = GetTextExtentPoint32W(dc, &label, &mut measured);
                // Outer padding, row insets, square icon and label gap.
                measured.cx + px(50.) + if item.close.is_some() { px(32.) } else { 0 }
            })
            .max()
            .unwrap_or(1);
        SelectObject(dc, old);
        ReleaseDC(Some(self.hwnd), dc);
        let width = menu_appearance::content_width(desired, self.scale)
            .min(monitor.rcWork.right - monitor.rcWork.left);
        let pad = px(5.);
        let row = px(32.);
        let height = row * rows.len() as i32 + 2 * pad;
        let x = p.x.clamp(
            monitor.rcWork.left,
            (monitor.rcWork.right - width).max(monitor.rcWork.left),
        );
        let y = (if header {
            p.y.min(monitor.rcWork.bottom - height)
        } else {
            p.y - height
        })
        .max(monitor.rcWork.top);
        let win = CreateWindowExW(
            WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW,
            w!("STATIC"),
            w!("Quick actions"),
            WS_POPUP | WS_CLIPCHILDREN,
            x,
            y,
            width,
            height,
            Some(self.hwnd),
            None,
            None,
            None,
        )?;
        self.footer_menu.window = win;
        SetWindowSubclass(win, Some(popup), 1, self.hwnd.0 as usize).ok()?;
        native_bubbles::attach(win, native_bubbles::Role::Panel);
        for (n, item) in rows.into_iter().enumerate() {
            let top = pad + n as i32 * row;
            let button = |parent: HWND, label: &str, x, y, width, cmd: usize| -> Result<HWND> {
                let h = CreateWindowExW(
                    WINDOW_EX_STYLE(0),
                    w!("BUTTON"),
                    PCWSTR(wide(label).as_ptr()),
                    WS_CHILD | WS_VISIBLE | WS_TABSTOP | WS_CLIPCHILDREN,
                    x,
                    y,
                    width,
                    row,
                    Some(parent),
                    Some(HMENU(cmd as _)),
                    None,
                    None,
                )?;
                dpi::assign_font(h, font);
                Ok(h)
            };
            let glyph = match &item.action {
                Command::Page(Page::Privacy) => 0xe72e,
                Command::Page(Page::Appearance) => 0xe790,
                Command::Page(Page::Tabs) => 0xe8a7,
                Command::Page(Page::Extensions) | Command::Extension(_) => 0xea86,
                Command::Page(_) | Command::ChooseDefault | Command::DownloadPreferences => 0xe713,
                Command::Bookmarks => 0xe734,
                Command::History | Command::ArchivedTabs => 0xe81c,
                Command::Downloads => 0xe896,
                Command::Tab(_) => 0xe774,
                Command::Provider(_) => 0xe77b,
                Command::Close(_) => 0xe711,
            };
            self.footer_menu.actions.push(item.action);
            let line = button(
                win,
                &item.label,
                pad,
                top,
                width - 2 * pad,
                self.footer_menu.actions.len(),
            )?;
            let icon = item.icon.and_then(|i| {
                option_preview::MenuBitmap::symbol(&self.graphics, ASSISTANTS[i].icon, self.scale)
                    .ok()
            });
            let fallback = icon.is_none().then_some(glyph);
            native_buttons::attach_menu(line, false, icon, fallback);
            if let Some(i) = item.close {
                self.footer_menu.actions.push(Command::Close(i));
                let close = button(
                    line,
                    &format!("Close {}", ASSISTANTS[i].name),
                    width - 2 * pad - row,
                    0,
                    row,
                    self.footer_menu.actions.len(),
                )?;
                native_buttons::attach_menu(close, true, None, None);
            }
        }
        let _ = ShowWindow(win, SW_SHOWNOACTIVATE);
        Ok(())
    }
    pub(super) unsafe fn footer_command(&mut self, window: HWND, index: usize) -> Result<()> {
        if self.footer_menu.window != window {
            return Ok(());
        }
        let Some(cmd) = index
            .checked_sub(1)
            .and_then(|i| self.footer_menu.actions.get(i))
            .cloned()
        else {
            return Ok(());
        };
        let anchor = self.footer_menu.anchor;
        self.dismiss_footer();
        match cmd {
            Command::Page(page) => self.open_settings_page(page)?,
            Command::Provider(i) => self.show_assistant(ASSISTANTS[i].url.into())?,
            Command::Close(i) => {
                self.assistant_tabs.retain(|t| t.assistant != Some(i));
                if self
                    .side_panel
                    .as_ref()
                    .is_some_and(|t| t.assistant == Some(i))
                {
                    self.side_panel = None;
                }
                self.layout();
                self.invalidate();
                if let Some(id) = anchor {
                    self.footer_menu.anchor =
                        Some(if self.footer_controls().any(|(n, _)| n == id) {
                            id
                        } else {
                            6
                        });
                    self.show_footer_menu(self.footer_menu.anchor.unwrap())?;
                }
            }
            Command::ChooseDefault => {
                self.choose_default_assistant(self.column_origin() + 36., self.height - 45.)?
            }
            Command::Tab(url) => self.action(Action::New(url))?,
            Command::Extension(id) => {
                if let Some(i) = self.extensions.iter().position(|e| e.id == id) {
                    self.open_extension_popup(i)?;
                }
            }
            Command::Downloads => self.open_downloads()?,
            Command::ArchivedTabs => self.open_archived_tabs()?,
            Command::History => self.action(Action::New(library::HIST.into()))?,
            Command::Bookmarks => self.action(Action::New(library::BOOK.into()))?,
            Command::DownloadPreferences => self.reveal_settings_control(
                Page::Downloads,
                setting_controls::Setting::Encoding(download_encoding::OptionKey::Image),
            )?,
        }
        Ok(())
    }
}
