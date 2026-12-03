use crate::package_install::internet;
use crate::*;
use std::{
    collections::BTreeSet,
    io,
    sync::mpsc::{self, Receiver},
    time::Duration,
};
use windows::Win32::Networking::WinInet::*;

pub const LIST_ID: usize = 445;
pub const TIMER: usize = 77;
fn endpoint(name: &str) -> Option<&'static str> {
    Some(match name {
        "Google" => "https://suggestqueries.google.com/complete/search?client=firefox&q=",
        "DuckDuckGo" => "https://duckduckgo.com/ac/?type=list&q=",
        "Bing" => "https://www.bing.com/osjson.aspx?query=",
        "Ecosia" => "https://ac.ecosia.org/autocomplete?type=list&q=",
        "Startpage" => "https://www.startpage.com/osuggestions?q=",
        "Kagi" => "https://kagi.com/api/autosuggest?q=",
        "Brave Search" => "https://search.brave.com/api/suggest?q=",
        "Qwant" => "https://api.qwant.com/api/suggest/?client=opensearch&q=",
        _ => return None,
    })
}
fn eligible(text: &str) -> bool {
    let n = text.chars().count();
    if !(2..=80).contains(&n)
        || text.trim() != text
        || text.chars().any(char::is_control)
        || text.contains(['@', '\\', '/', '?', ':'])
        || text.starts_with(['>', '~', '!'])
    {
        return false;
    }
    text.split_whitespace().all(|token| {
        let count = token.chars().count();
        let mixes_numbers = count >= 12
            && token.chars().any(char::is_alphabetic)
            && token.chars().any(char::is_numeric);
        let account_number = count >= 9 && token.chars().all(|c| c.is_ascii_digit() || c == '-');
        let encoded_key = count >= 24
            && token
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b"+=_-".contains(&b));
        !(token.contains('.')
            || mixes_numbers
            || account_number
            || encoded_key
            || token.eq_ignore_ascii_case("localhost"))
    })
}
fn parse(bytes: &[u8], asked: &str) -> Vec<String> {
    let data: serde_json::Value = serde_json::from_slice(bytes).unwrap_or_default();
    let mut seen = BTreeSet::from([asked.to_lowercase()]);
    data.get(1)
        .and_then(|v| v.as_array())
        .into_iter()
        .flatten()
        .filter_map(|v| v.as_str())
        .map(str::trim)
        .filter(|s| {
            !s.is_empty()
                && s.chars().count() <= 200
                && !s.chars().any(char::is_control)
                && seen.insert(s.to_lowercase())
        })
        .take(6)
        .map(str::to_owned)
        .collect()
}
pub(crate) fn request_url(engine: &str, custom: &str, query: &str) -> Option<String> {
    let words = navigation::encode_query(query);
    if engine == "Custom" {
        return (!custom.is_empty()).then(|| custom.replace("%s", &words));
    }
    endpoint(engine).map(|base| format!("{base}{words}"))
}
fn fetch(url: &str, query: &str) -> io::Result<Vec<String>> {
    unsafe {
        let session = internet(InternetOpenW(
            w!("Silune"),
            INTERNET_OPEN_TYPE_PRECONFIG.0,
            None,
            None,
            0,
        ))?;
        let limit = 800u32;
        for option in [
            INTERNET_OPTION_CONNECT_TIMEOUT,
            INTERNET_OPTION_SEND_TIMEOUT,
            INTERNET_OPTION_RECEIVE_TIMEOUT,
        ] {
            InternetSetOptionW(
                Some(session.0),
                option,
                Some((&limit as *const u32).cast()),
                4,
            )?;
        }
        let url = wide(url);
        let flags = INTERNET_FLAG_NO_AUTO_REDIRECT
            | INTERNET_FLAG_NO_AUTH
            | INTERNET_FLAG_NO_COOKIES
            | INTERNET_FLAG_NO_CACHE_WRITE
            | INTERNET_FLAG_RELOAD
            | INTERNET_FLAG_NO_UI;
        let resource = internet(InternetOpenUrlW(
            session.0,
            PCWSTR(url.as_ptr()),
            None,
            flags,
            None,
        ))?;
        let mut status = 0u32;
        let mut size = 4;
        HttpQueryInfoW(
            resource.0,
            HTTP_QUERY_STATUS_CODE | HTTP_QUERY_FLAG_NUMBER,
            Some((&mut status as *mut u32).cast()),
            &mut size,
            None,
        )?;
        if status != 200 {
            return Ok(vec![]);
        }
        let mut content = Vec::new();
        let mut buf = [0u8; 4096];
        loop {
            let mut count = 0;
            InternetReadFile(
                resource.0,
                buf.as_mut_ptr().cast(),
                buf.len() as u32,
                &mut count,
            )?;
            if count == 0 {
                break;
            }
            if content.len() + count as usize > 65536 {
                return Ok(vec![]);
            }
            content.extend_from_slice(&buf[..count as usize]);
        }
        Ok(parse(&content, query))
    }
}
struct Reply {
    text: String,
    engine: &'static str,
    rows: Vec<String>,
}
pub struct Suggestions {
    pub list: HWND,
    pub site: Option<site_search::Site>,
    pub typed_instead: bool,
    places: bool,
    commands: Vec<omnibox::Destination>,
    tab_ids: Vec<u64>,
    asked: String,
    due: Option<Instant>,
    active: Option<Receiver<Reply>>,
    pub rows: Vec<String>,
}
impl Suggestions {
    pub fn has_commands(&self) -> bool {
        !self.commands.is_empty()
    }
    pub fn only_commands(&self) -> bool {
        self.has_commands() && self.rows.len() == self.commands.len()
    }
    fn append_commands(&mut self, offers: Vec<(String, omnibox::Destination)>) {
        for (title, destination) in offers {
            self.rows.push(title);
            self.commands.push(destination);
        }
    }
    pub fn asked_text(&self) -> &str {
        &self.asked
    }
    pub unsafe fn new(hwnd: HWND) -> Result<Self> {
        let list = CreateWindowExW(
            WS_EX_NOACTIVATE | WS_EX_LAYERED,
            w!("LISTBOX"),
            w!("Search suggestions"),
            WS_CHILD
                | WINDOW_STYLE(
                    (LBS_NOTIFY | LBS_NOINTEGRALHEIGHT | LBS_HASSTRINGS | LBS_OWNERDRAWFIXED)
                        as u32,
                ),
            0,
            0,
            0,
            0,
            Some(hwnd),
            Some(HMENU(LIST_ID as _)),
            None,
            None,
        )?;
        suggestion_list::attach(list)?;
        Ok(Self {
            list,
            site: None,
            typed_instead: false,
            places: false,
            commands: vec![],
            tab_ids: vec![],
            asked: String::new(),
            due: None,
            active: None,
            rows: vec![],
        })
    }
    pub unsafe fn clear(&mut self) {
        self.site = None;
        self.typed_instead = false;
        self.places = false;
        self.tab_ids.clear();
        self.commands.clear();
        self.asked.clear();
        self.due = None;
        self.rows.clear();
        let _ = ShowWindow(self.list, SW_HIDE);
    }
    pub unsafe fn offer_site(&mut self, text: &str, site: site_search::Site) {
        self.clear();
        let label = site.offer_label();
        SendMessageW(self.list, LB_RESETCONTENT, None, None);
        SendMessageW(
            self.list,
            LB_ADDSTRING,
            None,
            Some(LPARAM(wide(&label).as_ptr() as isize)),
        );
        self.rows.push(label);
        self.asked = text.to_owned();
        self.site = Some(site);
    }
    pub unsafe fn queue(&mut self, hwnd: HWND, text: &str) {
        self.clear();
        if eligible(text) {
            self.asked = text.to_owned();
            self.due = Some(Instant::now() + Duration::from_millis(120));
            SetTimer(Some(hwnd), TIMER, 55, None);
        }
    }
    pub unsafe fn selection(&self) -> Option<&str> {
        let index = SendMessageW(self.list, LB_GETCURSEL, None, None).0;
        usize::try_from(index)
            .ok()
            .and_then(|n| self.rows.get(n))
            .map(String::as_str)
    }
    pub unsafe fn step(&mut self, down: bool) {
        let selected = SendMessageW(self.list, LB_GETCURSEL, None, None).0;
        let last = self.rows.len() as isize - 1;
        if last < 0 {
            return;
        }
        let next = if down {
            (selected + 1).min(last)
        } else {
            (selected - 1).max(-1)
        };
        self.typed_instead = !down && next < 0;
        SendMessageW(self.list, LB_SETCURSEL, Some(WPARAM(next as usize)), None);
    }
}
impl App {
    pub(crate) fn recent_places_allowed(&self) -> bool {
        self.workspace.on(workspace_settings::Item::RecentPlaces)
            && self.private_folder.is_none()
            && self.name_target.is_none()
            && (self.workspace.floating
                || self.current().is_some_and(|t| t.url == navigation::HOME))
            && self.switcher.is_none()
    }
    fn matching_place_urls(&self, text: &str) -> Result<Vec<String>> {
        local_places::matches(&self.library, self.spaces.store, self.spaces.profile, text)
            .map_err(spaces::database_error)
    }
    pub(crate) unsafe fn show_matching_places(&mut self, text: &str) -> Result<bool> {
        let rows = self.matching_place_urls(text)?;
        if rows.is_empty() {
            return Ok(false);
        }
        self.show_places(text, rows);
        Ok(true)
    }
    pub(crate) unsafe fn show_recent_places(&mut self) -> Result<()> {
        let rows = {
            let mut stmt = self
                .library
                .prepare("SELECT url FROM entries WHERE kind=? ORDER BY rowid DESC")
                .map_err(spaces::database_error)?;
            let found = stmt
                .query_map(
                    [library::namespace(self.spaces.store, library::HIST)],
                    |r| r.get::<_, String>(0),
                )
                .map_err(spaces::database_error)?;
            found
                .filter(|row| {
                    !row.as_ref()
                        .is_ok_and(|url| navigation::google_verification_home(url).is_some())
                })
                .take(3)
                .collect::<rusqlite::Result<Vec<String>>>()
                .map_err(spaces::database_error)?
        };
        self.show_places("", rows);
        Ok(())
    }
    unsafe fn show_places(&mut self, text: &str, rows: Vec<String>) {
        self.suggestions.clear();
        self.suggestions.asked = text.into();
        self.suggestions.places = true;
        self.suggestions.rows = rows;
        self.suggestions.append_commands(self.command_offers(text));
        self.fill_suggestion_list(self.browser_options.get().top_suggestion && !text.is_empty());
    }
    pub(crate) unsafe fn show_floating_tab_offers(
        &mut self,
        text: &str,
        matches: Vec<usize>,
    ) -> Result<()> {
        self.suggestions.clear();
        self.suggestions.asked = text.into();
        for index in matches {
            let tab = &self.tabs[index];
            self.suggestions.tab_ids.push(tab.id);
            let kind = if tab.pinned { "Pinned tab" } else { "Open tab" };
            self.suggestions
                .rows
                .push(format!("{} — {kind}", tab.title));
        }
        if self.private_folder.is_none() {
            let places = local_places::tab_picker_matches(
                &self.library,
                self.spaces.store,
                self.spaces.profile,
                text,
            )
            .map_err(spaces::database_error)?;
            self.suggestions.rows.extend(
                places
                    .into_iter()
                    .filter(|url| {
                        !self
                            .tabs
                            .iter()
                            .any(|t| self.suggestions.tab_ids.contains(&t.id) && t.url == *url)
                    })
                    .take(3),
            );
        }
        self.suggestions
            .rows
            .push(format!("Open or search for “{text}”"));
        self.fill_suggestion_list(true);
        Ok(())
    }
    pub(crate) unsafe fn offer_address_commands(
        &mut self,
        text: &str,
        offers: Vec<(String, omnibox::Destination)>,
    ) {
        self.suggestions.clear();
        self.suggestions.asked = text.into();
        if self.browser_options.get().suggest && self.private_folder.is_none() && eligible(text) {
            self.suggestions.queue(self.hwnd, text);
        }
        self.suggestions.append_commands(offers);
        self.fill_suggestion_list(false);
    }
    unsafe fn fill_suggestion_list(&mut self, select_first: bool) {
        SendMessageW(self.suggestions.list, LB_RESETCONTENT, None, None);
        for url in &self.suggestions.rows {
            SendMessageW(
                self.suggestions.list,
                LB_ADDSTRING,
                None,
                Some(LPARAM(wide(url).as_ptr() as isize)),
            );
        }
        if select_first && !self.suggestions.rows.is_empty() {
            self.suggestions.step(true);
        }
        self.show_suggestions();
    }
    pub(crate) fn suggestion_input_matches(&self, input: &str) -> bool {
        input == self.suggestions.asked
            || (self.suggestions.places
                && self
                    .completed_address
                    .as_ref()
                    .is_some_and(|(visible, _)| visible == input)
                && input.starts_with(&self.suggestions.asked))
    }
    pub(crate) unsafe fn show_suggestions(&self) {
        let state = &self.suggestions;
        if state.rows.is_empty()
            || !self.field_open
            || (self.private_folder.is_some()
                && !state.has_commands()
                && state.site.is_none()
                && state.tab_ids.is_empty())
            || self.name_target.is_some()
            || !(state.has_commands()
                || state.places
                || state.site.is_some()
                || !state.tab_ids.is_empty()
                || self.browser_options.get().suggest
                || (state.asked.is_empty() && self.recent_places_allowed()))
            || !self.suggestion_input_matches(&field_text(self.edit))
            || self.switcher.is_some()
        {
            let _ = ShowWindow(state.list, SW_HIDE);
            return;
        }
        let field = self.field_rect();
        let px = |n: f32| (n * self.scale).round() as i32;
        let row = px(32.).max(1);
        let gap = px(4.);
        let below = px(self.height - field.bottom) - gap;
        let above = px(field.top) - gap;
        let wanted = row * state.rows.len() as i32;
        let flip = wanted > below && above > below;
        let available = if flip { above } else { below };
        let height = wanted.min((available / row).max(1) * row);
        let y = if flip {
            px(field.top) - gap - height
        } else {
            px(field.bottom) + gap
        };
        SendMessageW(
            state.list,
            WM_SETFONT,
            Some(WPARAM(self.font.0 as usize)),
            Some(LPARAM(0)),
        );
        SendMessageW(
            state.list,
            LB_SETITEMHEIGHT,
            Some(WPARAM(0)),
            Some(LPARAM(row as isize)),
        );
        let _ = SetWindowPos(
            state.list,
            Some(HWND_TOP),
            px(field.left),
            y,
            px(field.right) - px(field.left),
            height,
            SWP_NOACTIVATE | SWP_SHOWWINDOW,
        );
    }
    pub(crate) unsafe fn tick_suggestions(&mut self) {
        if self.suggestions.site.is_some()
            || self.suggestions.places
            || !self.suggestions.tab_ids.is_empty()
        {
            let _ = KillTimer(Some(self.hwnd), TIMER);
            self.show_suggestions();
            return;
        }
        let eligible = self.browser_options.get().suggest
            && self.private_folder.is_none()
            && self.field_open
            && self.name_target.is_none()
            && field_text(self.edit) == self.suggestions.asked;
        if !(eligible
            || self.suggestions.has_commands()
            || self.suggestions.asked.is_empty() && self.recent_places_allowed())
        {
            self.suggestions.clear();
        }
        let s = &mut self.suggestions;
        if let Some(job) = &s.active {
            match job.try_recv() {
                Ok(reply) => {
                    s.active = None;
                    if eligible
                        && s.asked == reply.text
                        && self.preferences.engine.name == reply.engine
                    {
                        // A reply may arrive after the user has highlighted a local command.
                        let old_start = s.rows.len() - s.commands.len();
                        let selected = SendMessageW(s.list, LB_GETCURSEL, None, None).0;
                        let selected_command = usize::try_from(selected)
                            .ok()
                            .and_then(|n| n.checked_sub(old_start));
                        let command_titles = s.rows.split_off(old_start);
                        let search_count = reply.rows.len();
                        s.rows = reply.rows;
                        s.rows.extend(command_titles);
                        SendMessageW(s.list, LB_RESETCONTENT, None, None);
                        for row in &s.rows {
                            SendMessageW(
                                s.list,
                                LB_ADDSTRING,
                                None,
                                Some(LPARAM(wide(row).as_ptr() as isize)),
                            );
                        }
                        if let Some(i) = selected_command {
                            SendMessageW(
                                s.list,
                                LB_SETCURSEL,
                                Some(WPARAM(search_count + i)),
                                None,
                            );
                        } else if self.browser_options.get().top_suggestion
                            && !s.typed_instead
                            && search_count > 0
                        {
                            s.step(true);
                        }
                    }
                }
                Err(mpsc::TryRecvError::Disconnected) => s.active = None,
                Err(mpsc::TryRecvError::Empty) => {}
            }
        }
        if eligible && s.active.is_none() && s.due.is_some_and(|due| Instant::now() >= due) {
            s.due = None;
            let name = self.preferences.engine.name;
            if let Some(url) = request_url(name, &self.preferences.suggest_template, &s.asked) {
                let text = s.asked.clone();
                let (tx, rx) = mpsc::channel();
                s.active = Some(rx);
                std::thread::spawn(move || {
                    let rows = fetch(&url, &text).unwrap_or_default();
                    let _ = tx.send(Reply {
                        text,
                        engine: name,
                        rows,
                    });
                });
            }
        }
        if s.active.is_none() && s.due.is_none() {
            let _ = KillTimer(Some(self.hwnd), TIMER);
        }
        self.show_suggestions();
    }
    pub(crate) unsafe fn use_suggestion(&mut self) -> Result<()> {
        if self.suggestions.has_commands() {
            let selected = SendMessageW(self.suggestions.list, LB_GETCURSEL, None, None).0;
            let command_start = self.suggestions.rows.len() - self.suggestions.commands.len();
            if let Some(index) = usize::try_from(selected)
                .ok()
                .and_then(|n| n.checked_sub(command_start))
            {
                if self.field_open
                    && !self.preferences.input.disable_commands.get()
                    && self.suggestion_input_matches(&field_text(self.edit))
                {
                    if let Some(target) = std::mem::take(&mut self.suggestions.commands)
                        .into_iter()
                        .nth(index)
                    {
                        self.suggestions.clear();
                        self.run_address_destination(target)?;
                    }
                }
                return Ok(());
            }
        }
        if self.suggestions.site.is_some() {
            return self.select_search_site();
        }
        if !self.suggestions.tab_ids.is_empty() {
            if !self.workspace.floating
                || !self.field_open
                || field_text(self.edit) != self.suggestions.asked
            {
                return Ok(());
            }
            let selected = SendMessageW(self.suggestions.list, LB_GETCURSEL, None, None).0;
            let Ok(index) = usize::try_from(selected) else {
                return Ok(());
            };
            let id = self.suggestions.tab_ids.get(index).copied();
            let destination = if (self.suggestions.tab_ids.len()..self.suggestions.rows.len() - 1)
                .contains(&index)
            {
                self.suggestions.rows[index].clone()
            } else {
                std::mem::take(&mut self.suggestions.asked)
            };
            self.suggestions.clear();
            if let Some(id) = id {
                if let Some(index) = self.tabs.iter().position(|t| t.id == id) {
                    self.workspace.floating = false;
                    self.action(Action::Select(index))?;
                }
                return Ok(());
            }
            return self.action(Action::Navigate(destination));
        }
        let Some(text) = self.suggestions.selection().map(str::to_owned) else {
            return Ok(());
        };
        if self.field_open
            && self.private_folder.is_none()
            && (self.suggestions.places || self.browser_options.get().suggest)
            && self.suggestion_input_matches(&field_text(self.edit))
        {
            let recent = self.suggestions.places;
            self.suggestions.clear();
            self.switcher = None;
            if recent {
                return self.action(Action::Navigate(text));
            }
            return self.action(Action::Navigate(navigation::search(
                &text,
                self.preferences.engine,
                &self.preferences.custom_engine,
            )));
        }
        Ok(())
    }
}
use crate::omnibox::field_text;
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn filters_private_input_and_deduplicates() {
        for value in [
            "https://example.com",
            "foo@example.org",
            "C:\\Documents",
            "sk-ABCDEF12345678",
            "4111111111111111",
            "../file",
            "word\nnext",
            "localhost",
            "/tmp/test",
        ] {
            assert!(!eligible(value), "{value}")
        }
        assert!(eligible("garden birds"));
        assert_eq!(
            parse(br#"["bird",["bird","birds","BIRDS","bird song"]]"#, "bird"),
            vec!["birds", "bird song"]
        );
    }
}
