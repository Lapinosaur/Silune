//! Match only user-requested browser pages in the active Space and profile.
use crate::history_panel::View;
use crate::*;

pub(crate) fn title(url: &str) -> Option<&'static str> {
    Some(match url {
        navigation::DEMO_URL => "Scroll test",
        library::HIST => "History",
        library::BOOK => "Bookmarks",
        download_panel::PAGE => "Downloads",
        welcome::PAGE => "Welcome",
        release_notes::PAGE => "Release notes",
        _ => return None,
    })
}
enum Existing {
    Local(usize),
    Peer(HWND),
}
impl App {
    pub(crate) fn new_tab_draft(&self) -> bool {
        self.field_open && self.workspace.floating
    }

    fn available_start_tab(&self, tab: &Tab) -> bool {
        tab.url == navigation::HOME
            && !tab.pinned
            && !tab.named
            && tab.group.is_none()
            && tab.twin.is_none()
            && tab.opener.is_none()
            && !self.split.is_some_and(|pair| pair.contains(&tab.id))
            && self
                .detached
                .as_ref()
                .is_none_or(|window| window.id != tab.id)
    }

    pub(crate) unsafe fn can_reuse_start_tab(&self) -> bool {
        self.name_target.is_none()
            && (!self.field_open || GetWindowTextLengthW(self.edit) == 0)
            && self
                .current()
                .is_some_and(|tab| self.available_start_tab(tab))
    }

    pub(crate) unsafe fn open_foreground_destination(&mut self, url: String) -> Result<()> {
        self.open_destination_with_view(url, View::Visits)
    }

    unsafe fn open_destination_with_view(&mut self, url: String, view: View) -> Result<()> {
        if self.can_reuse_start_tab() {
            self.hide_glance();
            self.field_open = false;
            self.settings_open = false;
            let _ = ShowWindow(self.edit, SW_HIDE);
            let tab = &mut self.tabs[self.active];
            tab.url = url;
            tab.pending_history_view.set(Some(view));
            let id = tab.id;
            self.navigate_tab(id)?;
            self.layout();
            self.focus_page();
            self.invalidate();
            return Ok(());
        }
        let id = self.next_id;
        self.add_tab(url)?;
        if let Some(tab) = self
            .current()
            .filter(|t| t.id == id && t.url == library::HIST)
        {
            tab.pending_history_view.set(Some(view));
        }
        Ok(())
    }

    pub(crate) unsafe fn request_tab(&mut self, url: String) -> Result<()> {
        self.request_page(url, View::Visits)
    }

    pub(crate) unsafe fn open_archived_tabs(&mut self) -> Result<()> {
        if self.private_folder.is_some() {
            return Ok(());
        }
        self.request_page(library::HIST.into(), View::Archived)
    }

    pub(crate) unsafe fn select_internal_page(&mut self, index: usize, view: View) -> Result<()> {
        self.action(Action::Select(index))?;
        let tab = &self.tabs[index];
        if tab.url == library::HIST && self.private_folder.is_none() {
            if tab.pending_history_view.get().is_some() || tab.web.is_none() {
                tab.pending_history_view.set(Some(view));
            } else {
                view.show(tab)?;
            }
        }
        Ok(())
    }

    unsafe fn request_page(&mut self, url: String, view: View) -> Result<()> {
        if url == navigation::HOME {
            if !self.new_tab_draft() {
                self.action(Action::Address)?;
                self.workspace.floating = true;
                self.animate_new_tab(tab_motion::DRAFT);
                SetWindowTextW(self.edit, w!(""))?;
                if self.recent_places_allowed() {
                    self.show_recent_places()?;
                }
                self.layout();
                self.invalidate();
            }
            let _ = SetFocus(Some(self.edit));
            return Ok(());
        }
        let Some(page) = title(&url) else {
            return self.open_foreground_destination(url);
        };
        // Another window may have saved a choice since the last preferences refresh.
        use rusqlite::OptionalExtension;
        let mode = self
            .library
            .query_row(
                "SELECT value FROM workspace_settings WHERE key=?1",
                [workspace_settings::Item::InternalTabs.key()],
                |r| r.get::<_, i64>(0),
            )
            .optional()
            .map_err(spaces::database_error)?
            .unwrap_or(0);
        if mode == 2 {
            return self.open_destination_with_view(url, view);
        }
        let matches = |t: &Tab| {
            t.url == url && t.profile == self.spaces.profile && view.matches(t, self.spaces.store)
        };
        let existing = self
            .current()
            .filter(|t| matches(t))
            .map(|_| self.active)
            .or_else(|| self.tabs.iter().rposition(matches))
            .map(Existing::Local)
            .or_else(|| {
                if self.private_folder.is_some() {
                    return None;
                }
                quit::peer_windows(self.hwnd)
                    .into_iter()
                    .find(|peer| {
                        external_links::internal_peer(self, *peer, view.peer_key(&url), false)
                    })
                    .map(Existing::Peer)
            });
        let Some(existing) = existing else {
            return self.open_destination_with_view(url, view);
        };
        let join = if mode == 1 {
            true
        } else {
            let Some((join, remember)) = internal_tab_prompt::choose(self, page) else {
                return Ok(());
            };
            if remember {
                self.workspace
                    .set_internal_tabs(&self.library, if join { 1 } else { 2 })
                    .map_err(spaces::database_error)?;
            }
            join
        };
        if join {
            match existing {
                Existing::Local(index) => return self.select_internal_page(index, view),
                Existing::Peer(window)
                    if external_links::internal_peer(self, window, view.peer_key(&url), true) =>
                {
                    if IsIconic(window).as_bool() {
                        let _ = ShowWindow(window, SW_RESTORE);
                    }
                    let _ = SetForegroundWindow(window);
                    return Ok(());
                }
                // The other window can close or leave this Space while the question is open.
                Existing::Peer(_) => {}
            }
        }
        self.open_destination_with_view(url, view)
    }
}
