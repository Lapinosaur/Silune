use crate::*;
use webview2_com::CallDevToolsProtocolMethodCompletedHandler;

pub(crate) const SCROLL_POSITION: PCWSTR =
    w!("[location.href,Math.round(scrollX),Math.round(scrollY)]");

#[derive(Clone, Default, serde::Serialize, serde::Deserialize)]
pub struct Keepsake {
    pages: Vec<String>,
    index: usize,
    pub(super) position: Option<(String, i64, i64)>,
    reopened: bool,
    restore_position: bool,
}

impl Keepsake {
    pub(crate) fn resume(&mut self, url: &str) {
        self.reopened = self.pages.get(self.index).is_some_and(|at| at == url);
        self.restore_position = true;
    }

    pub(crate) fn reopened_history(&self) -> Option<(Vec<String>, usize)> {
        self.reopened.then(|| (self.pages.clone(), self.index))
    }
}

pub struct Closed {
    selected_file: bool,
    at: i64,
    isolated: bool,
    batch: Option<u64>,
    batch_title: String,
    front: bool,
    replacement: Option<u64>,
    previous_id: u64,
    space: i64,
    profile: i64,
    index: usize,
    url: String,
    title: String,
    named: bool,
    pinned: bool,
    group: Option<String>,
    split: Option<([u64; 2], f32)>,
    memory: Keepsake,
}

impl Closed {
    fn visible(&self, spaces: &spaces::Spaces) -> bool {
        self.profile == spaces.profile
            && (self.space == spaces.id || !self.isolated && spaces.store >= 0)
    }
}

impl App {
    pub(crate) unsafe fn wake_tab(&self, tab: &Tab) -> Result<()> {
        tab.rest.wake(tab)?;
        if tab.controller.is_some() || tab.requested.get() {
            return Ok(());
        }
        if let Some(env) = &self.env {
            browser::controller(
                self.hwnd,
                self.host,
                tab.id,
                env,
                self.spaces.store,
                self.private_folder.is_some(),
            )?;
            tab.requested.set(true);
        }
        Ok(())
    }

    pub(crate) fn closed_record(&self, index: usize) -> Result<Option<Closed>> {
        let tab = &self.tabs[index];
        if self.private_folder.is_some() || tab.url == navigation::HOME || tab.url == "about:blank"
        {
            return Ok(None);
        }
        let mut memory = tab.keepsake.clone();
        if self.share_tabs {
            if let Some(twin) = &tab.twin {
                let mut query=self.library.prepare(
                    "SELECT v.url,v.step=c.step,v.x,v.y FROM shared_visits v JOIN shared_cursor c ON c.twin=v.twin
                     WHERE v.twin=? ORDER BY v.step"
                ).map_err(spaces::database_error)?;
                let mut rows = query.query([twin.id]).map_err(spaces::database_error)?;
                let mut pages = Vec::new();
                let mut current = None;
                while let Some(row) = rows.next().map_err(spaces::database_error)? {
                    let url: String = row.get(0).map_err(spaces::database_error)?;
                    if row.get::<_, bool>(1).map_err(spaces::database_error)? && url == tab.url {
                        current = Some(pages.len());
                        let x: Option<i64> = row.get(2).map_err(spaces::database_error)?;
                        let y: Option<i64> = row.get(3).map_err(spaces::database_error)?;
                        if let Some((x, y)) = x.zip(y) {
                            memory.position = Some((url.clone(), x, y));
                        }
                    }
                    pages.push(url);
                }
                if let Some(index) = current {
                    memory.pages = pages;
                    memory.index = index;
                }
            }
        }
        Ok(Some(Closed {
            selected_file: tab.selected_file(),
            at: closed_window::stamp(),
            isolated: self.spaces.store < 0,
            batch: None,
            batch_title: String::new(),
            front: self.active == index,
            replacement: (self.tabs.len() == 1).then_some(self.next_id),
            previous_id: tab.id,
            space: self.spaces.id,
            profile: self.spaces.profile,
            index,
            url: tab.url.clone(),
            title: tab.title.clone(),
            named: tab.named,
            pinned: tab.pinned,
            group: tab.group.clone(),
            split: self
                .split
                .filter(|pair| pair.contains(&tab.id))
                .map(|pair| (pair, self.split_ratio)),
            memory,
        }))
    }

    pub(crate) fn just_remembered(&self, id: u64) -> bool {
        self.recently_closed
            .back()
            .is_some_and(|r| r.previous_id == id)
    }
    pub(crate) unsafe fn undo_tab_or_group(&mut self) -> Result<bool> {
        let Some(index) = self
            .recently_closed
            .iter()
            .rposition(|c| c.visible(&self.spaces))
        else {
            return Ok(false);
        };
        let tab_at = self.recently_closed[index].at;
        if self
            .archived_windows()
            .map_err(spaces::database_error)?
            .first()
            .is_some_and(|window| window.at > tab_at)
        {
            return Ok(false);
        }
        self.reopen_at(index)?;
        Ok(true)
    }
    pub(crate) unsafe fn reopen_tab(&mut self) -> Result<()> {
        if let Some(window) = self
            .archived_windows()
            .map_err(spaces::database_error)?
            .first()
        {
            if self
                .recently_closed
                .iter()
                .rev()
                .find(|c| c.visible(&self.spaces))
                .is_none_or(|tab| window.at > tab.at)
            {
                return self.open_archived_window(window.id);
            }
        }
        let Some(index) = self
            .recently_closed
            .iter()
            .rposition(|c| c.visible(&self.spaces))
        else {
            self.status = "No recently closed tabs.".into();
            self.invalidate();
            return Ok(());
        };
        self.reopen_at(index)
    }

    pub(crate) fn has_closed_tabs(&self) -> bool {
        self.recently_closed.iter().any(|c| c.visible(&self.spaces))
            || self.archived_windows().is_ok_and(|v| !v.is_empty())
    }

    pub(crate) unsafe fn recently_closed_menu(&mut self, x: f32, y: f32) -> Result<()> {
        let mut seen = std::collections::BTreeSet::new();
        let mut options = Vec::new();
        for (i, record) in self
            .recently_closed
            .iter()
            .enumerate()
            .rev()
            .filter(|(_, r)| r.visible(&self.spaces))
        {
            if record.batch.is_some_and(|batch| !seen.insert(batch)) {
                continue;
            }
            let label = if record.batch.is_some() {
                record.batch_title.clone()
            } else if record.title.is_empty() {
                record.url.clone()
            } else {
                record.title.clone()
            };
            options.push((record.at, Some(i), 0, label));
        }
        for w in self.archived_windows().map_err(spaces::database_error)? {
            options.push((w.at, None, w.id, w.title));
        }
        options.sort_by_key(|e| std::cmp::Reverse(e.0));
        if let Some(i) = self.choose(x, y, options.iter().map(|e| e.3.as_str()), "")? {
            if let Some(index) = options[i].1 {
                self.reopen_at(index)?;
            } else {
                self.open_archived_window(options[i].2)?;
            }
        }
        Ok(())
    }

    unsafe fn reopen_at(&mut self, index: usize) -> Result<()> {
        self.switch_space(self.recently_closed[index].space)?;
        let batch = self.recently_closed[index].batch;
        let count = batch.map_or(1, |id| {
            self.recently_closed
                .iter()
                .filter(|r| r.batch == Some(id))
                .count()
        });
        let blank = self.recently_closed[index]
            .replacement
            .is_some_and(|id| self.untouched_replacement(id));
        if self.tabs.len() + count > 32 + usize::from(blank) {
            self.status = "There is not enough room in this space to reopen these tabs.".into();
            self.invalidate();
            return Ok(());
        }
        let was_active = self.current().map(|t| t.id);
        let mut focus = None;
        let mut last = None;
        for _ in 0..count {
            let at = if let Some(id) = batch {
                self.recently_closed
                    .iter()
                    .enumerate()
                    .filter(|(_, r)| r.batch == Some(id))
                    .min_by_key(|(_, r)| r.index)
                    .map(|(i, _)| i)
                    .unwrap()
            } else {
                index
            };
            let front = self.recently_closed[at].front || batch.is_none();
            let id = self.restore_one(at)?;
            if front {
                focus = Some(id);
            }
            last = Some(id);
        }
        let focus = focus
            .or(was_active.filter(|id| self.tabs.iter().any(|t| t.id == *id)))
            .or(last);
        if let Some(i) = self.tabs.iter().position(|t| Some(t.id) == focus) {
            self.action(Action::Select(i))?;
        }
        Ok(())
    }
    unsafe fn untouched_replacement(&self, id: u64) -> bool {
        self.current().is_some_and(|tab| tab.id == id) && self.can_reuse_start_tab()
    }
    unsafe fn restore_one(&mut self, index: usize) -> Result<u64> {
        let record = &self.recently_closed[index];
        if library::panel(&record.url) {
            if let Some(existing) = self.tabs.iter().find(|t| t.url == record.url).map(|t| t.id) {
                self.recently_closed.remove(index);
                return Ok(existing);
            }
        }
        let pin = if record.pinned {
            Some(windows_sync::create_pin(
                &self.library,
                self.spaces.id,
                &record.url,
            )?)
        } else {
            None
        };
        let closed = self.recently_closed.remove(index).unwrap();
        if closed
            .replacement
            .is_some_and(|id| self.untouched_replacement(id))
        {
            self.tabs.remove(self.active);
            self.active = self.active.min(self.tabs.len().saturating_sub(1));
        }
        let id = self.next_id;
        self.next_id += 1;
        let mut tab = self.tab_with_icon(id, closed.url);
        if closed.selected_file {
            tab.local_file = Some(tab.url.clone());
        }
        tab.pin_id = pin;
        tab.pinned = pin.is_some();
        tab.title = closed.title;
        tab.named = closed.named;
        tab.group = closed.group;
        if let Some(group) = &tab.group {
            self.spaces.folded.remove(group);
        }
        tab.keepsake = closed.memory;
        tab.keepsake.resume(&tab.url);
        let index = closed.index.min(self.tabs.len());
        self.tabs.insert(index, tab);
        self.animate_new_tab(id);
        if let Some((mut pair, ratio)) = closed.split {
            if self.split.is_none() {
                for member in &mut pair {
                    if *member == closed.previous_id {
                        *member = id;
                    }
                }
                if pair
                    .iter()
                    .all(|member| self.tabs.iter().any(|t| t.id == *member))
                {
                    self.split = Some(pair);
                    self.split_ratio = ratio;
                }
            }
        }
        for old in &mut self.recently_closed {
            if let Some((pair, _)) = &mut old.split {
                for member in pair {
                    if *member == closed.previous_id {
                        *member = id;
                    }
                }
            }
        }
        Ok(id)
    }

    pub(crate) fn remember_tab(&mut self, closed: Closed) {
        self.recently_closed.push_back(closed);
        // Limit whole operations, so a large group never loses its earliest members.
        let mut operations = std::collections::BTreeSet::new();
        let cutoff = self
            .recently_closed
            .iter()
            .enumerate()
            .rev()
            .find_map(|(i, r)| {
                operations.insert(r.batch.unwrap_or(r.previous_id));
                (operations.len() > 12).then_some(i + 1)
            });
        if let Some(end) = cutoff {
            self.recently_closed.drain(..end);
        }
    }
    pub(crate) unsafe fn close_batch(&mut self, index: usize, group_only: bool) -> Result<()> {
        let Some(reference) = self.tabs.get(index) else {
            return Ok(());
        };
        let group = reference.group.clone();
        if group_only && group.is_none() {
            return Ok(());
        }
        let ids: Vec<_> = self
            .tabs
            .iter()
            .enumerate()
            .filter(|(_, t)| {
                !t.pinned
                    && if group_only {
                        t.group == group
                    } else {
                        t.id != reference.id
                    }
            })
            .map(|(i, t)| (i, t.id))
            .collect();
        let title = if group_only {
            format!("Closed group · {}", group.as_deref().unwrap_or(""))
        } else {
            format!("{} closed tabs", ids.len())
        };
        self.close_batch_ids(ids, title, false)
    }

    pub(crate) fn has_loose_pages(&self) -> bool {
        self.tabs
            .iter()
            .any(|t| !t.pinned && t.group.is_none() && t.url != navigation::HOME)
    }

    pub(crate) unsafe fn clear_loose_pages(&mut self) -> Result<()> {
        if !self.has_loose_pages() {
            return Ok(());
        }
        let ids: Vec<_> = self
            .tabs
            .iter()
            .enumerate()
            .filter(|(i, t)| {
                !t.pinned && t.group.is_none() && (*i != self.active || t.url != navigation::HOME)
            })
            .map(|(i, t)| (i, t.id))
            .collect();
        let replace = ids.iter().any(|(i, _)| *i == self.active);
        self.close_batch_ids(ids, "Cleared tabs".to_owned(), replace)
    }

    unsafe fn close_batch_ids(
        &mut self,
        mut ids: Vec<(usize, u64)>,
        title: String,
        blank: bool,
    ) -> Result<()> {
        let Some(&(_, batch)) = ids.first() else {
            return Ok(());
        };
        let mut records = Vec::new();
        for &(index, id) in &ids {
            if let Some(mut r) = self.closed_record(index)? {
                r.batch = Some(batch);
                r.batch_title = title.clone();
                records.push((id, r));
            }
        }
        self.animate_closed_tabs(&ids);
        let initial_ids: Vec<_> = self.tabs.iter().map(|t| t.id).collect();
        if blank {
            ids.sort_by_key(|(i, _)| *i != self.active);
        }
        for &(_, id) in ids.iter().rev() {
            self.site_popups.retain(|p| p.call_opener != Some(id));
            self.remove_tab(id, false)?;
            if let Some(i) = records.iter().position(|(key, _)| *key == id) {
                self.remember_tab(records.remove(i).1);
            }
        }
        if blank
            && self
                .current()
                .is_some_and(|t| t.url != navigation::HOME || t.pinned)
        {
            self.add_tab(navigation::HOME.into())?;
        }
        if let Some(replacement) = self
            .current()
            .filter(|t| t.url == navigation::HOME && !initial_ids.contains(&t.id))
            .map(|t| t.id)
        {
            for entry in self
                .recently_closed
                .iter_mut()
                .filter(|r| r.batch == Some(batch))
            {
                entry.replacement = Some(replacement);
            }
        }
        if self.has_closed_tabs() {
            self.arm_close_undo()?;
        }
        Ok(())
    }

    pub(crate) unsafe fn capture_tab_history(&self, id: u64, url: &str) -> Result<()> {
        if self.private_folder.is_some()
            || !(url.starts_with("https://") || url.starts_with("http://"))
        {
            return Ok(());
        }
        let Some(tab) = self
            .tabs
            .iter()
            .find(|t| t.id == id && !t.keepsake.reopened)
        else {
            return Ok(());
        };
        let Some(web) = &tab.web else {
            return Ok(());
        };
        let url = url.to_owned();
        let hwnd = self.hwnd;
        web.CallDevToolsProtocolMethod(
            w!("Page.getNavigationHistory"),
            w!("{}"),
            &CallDevToolsProtocolMethodCompletedHandler::create(Box::new(move |r, data| {
                if r.is_ok() {
                    emit(hwnd, Event::SavedHistory(id, url.clone(), data));
                }
                Ok(())
            })),
        )
    }

    fn memory_for(&mut self, id: u64, url: &str) -> Option<&mut Keepsake> {
        self.tabs
            .iter_mut()
            .chain(
                self.spaces
                    .parked
                    .values_mut()
                    .flat_map(|deck| deck.pages_mut()),
            )
            .find(|t| t.id == id && t.url == url)
            .map(|t| &mut t.keepsake)
            .or_else(|| {
                self.recently_closed
                    .iter_mut()
                    .find(|c| c.previous_id == id && c.url == url)
                    .map(|c| &mut c.memory)
            })
    }
    pub(crate) fn save_tab_history(&mut self, id: u64, url: String, data: &str) {
        if let Some((pages, index)) = crate::twin_history::pages(data) {
            if pages.get(index) == Some(&url) {
                if let Some(memory) = self.memory_for(id, &url) {
                    memory.pages = pages;
                    memory.index = index;
                }
            }
        }
    }
    pub(crate) unsafe fn capture_tab_position(&self) -> Result<()> {
        if self.private_folder.is_some() {
            return Ok(());
        }
        let Some(tab) = self.current().filter(|t| {
            t.progress.ready
                && !t.keepsake.restore_position
                && (t.url.starts_with("https://") || t.url.starts_with("http://"))
        }) else {
            return Ok(());
        };
        let Some(web) = &tab.web else {
            return Ok(());
        };
        let id = tab.id;
        let hwnd = self.hwnd;
        web.ExecuteScript(
            SCROLL_POSITION,
            &ExecuteScriptCompletedHandler::create(Box::new(move |r, data| {
                if r.is_ok() {
                    emit(hwnd, Event::SavedPosition(id, data));
                }
                Ok(())
            })),
        )
    }
    pub(crate) fn save_tab_position(&mut self, id: u64, data: &str) {
        if let Ok((url, x, y)) = serde_json::from_str::<(String, i64, i64)>(data) {
            if let Some(memory) = self.memory_for(id, &url) {
                memory.position = Some((url, x, y));
            }
        }
    }
    pub(crate) unsafe fn restore_tab_position(&mut self, id: u64) -> Result<()> {
        if let Some(tab) = self
            .tabs
            .iter_mut()
            .find(|t| t.id == id && t.keepsake.restore_position)
        {
            tab.keepsake.restore_position = false;
            if let (Some(web), Some((url, x, y))) = (&tab.web, &tab.keepsake.position) {
                if *url == tab.url {
                    let script = format!(
                        "if(location.href==={}) scrollTo({{left:{x},top:{y},behavior:'instant'}})",
                        serde_json::json!(url)
                    );
                    web.ExecuteScript(PCWSTR(wide(&script).as_ptr()), None)?;
                }
            }
        }
        Ok(())
    }
    pub(crate) fn update_reopened(&mut self, id: u64, url: &str) {
        if !(url.starts_with("https://") || url.starts_with("http://")) {
            return;
        }
        if let Some(tab) = self
            .tabs
            .iter_mut()
            .find(|t| t.id == id && t.keepsake.reopened)
        {
            let memory = &mut tab.keepsake;
            if memory.pages.get(memory.index).is_some_and(|p| p != url) {
                memory.pages.truncate(memory.index + 1);
                memory.pages.push(url.to_owned());
                if memory.pages.len() > 256 {
                    memory.pages.remove(0);
                }
                memory.index = memory.pages.len() - 1;
            }
        }
    }
    pub(crate) unsafe fn step_reopened(&mut self, delta: isize) -> Result<bool> {
        let Some(tab) = self
            .tabs
            .get_mut(self.active)
            .filter(|t| t.keepsake.reopened)
        else {
            return Ok(false);
        };
        let Some(index) = tab.keepsake.index.checked_add_signed(delta) else {
            return Ok(true);
        };
        let Some(url) = tab.keepsake.pages.get(index).cloned() else {
            return Ok(true);
        };
        if url != session::safe_url(&url) {
            return Ok(true);
        }
        if let Some(web) = &tab.web {
            web.Navigate(PCWSTR(wide(&url).as_ptr()))?;
            tab.keepsake.index = index;
            tab.url = url;
        }
        Ok(true)
    }
}
