use crate::*;
use std::{
    fs::{File, OpenOptions},
    os::windows::fs::OpenOptionsExt,
    path::Path,
};

pub fn claim_slot(folder: &Path) -> Result<(i64, File)> {
    for id in 1.. {
        let file = OpenOptions::new()
            .create(true)
            .truncate(false)
            .write(true)
            .share_mode(0)
            .open(folder.join(format!("window-{id}.lock")));
        match file {
            Ok(file) => return Ok((id, file)),
            Err(e) if e.raw_os_error() == Some(32) => continue,
            Err(e) => return Err(Error::new(E_FAIL, e.to_string())),
        }
    }
    unreachable!()
}

pub(crate) fn create_pin(db: &rusqlite::Connection, space: i64, url: &str) -> Result<i64> {
    db.execute(
        "INSERT INTO pins(space,home) VALUES(?,?)",
        rusqlite::params![space, session::safe_url(url)],
    )
    .map_err(spaces::database_error)?;
    Ok(db.last_insert_rowid())
}

impl App {
    pub(crate) fn set_pin(&mut self, index: usize, enabled: bool) -> Result<()> {
        let tab = &mut self.tabs[index];
        if enabled && tab.pin_id.is_none() {
            tab.pin_id = Some(create_pin(&self.library, self.spaces.id, &tab.url)?);
        } else if !enabled {
            if let Some(id) = tab.pin_id {
                if pin_sharing::shared(&self.library, self.spaces.profile, id)
                    .map_err(spaces::database_error)?
                {
                    pin_sharing::change(
                        &mut self.library,
                        self.spaces.profile,
                        id,
                        &tab.title,
                        false,
                    )
                    .map_err(spaces::database_error)?;
                }
                self.library
                    .execute(
                        "DELETE FROM pins WHERE id=? AND space=?",
                        [id, self.spaces.id],
                    )
                    .map_err(spaces::database_error)?;
                tab.pin_id = None;
            }
        }
        if tab.pinned && !enabled {
            tab.rest.touch();
        }
        tab.pinned = enabled;
        unsafe {
            self.apply_pin_links(&self.tabs[index])?;
        }
        Ok(())
    }
    unsafe fn sync_pins(&mut self) -> Result<()> {
        let pins: Vec<(i64, String)> = {
            let mut query = self
                .library
                .prepare("SELECT id,home FROM pins WHERE space=? ORDER BY id")
                .map_err(spaces::database_error)?;
            let rows = query
                .query_map([self.spaces.id], |r| Ok((r.get(0)?, r.get(1)?)))
                .map_err(spaces::database_error)?;
            rows.collect::<rusqlite::Result<_>>()
                .map_err(spaces::database_error)?
        };
        for tab in &mut self.tabs {
            if tab.pin_id.is_some_and(|id| !pins.iter().any(|p| p.0 == id)) {
                tab.pin_id = None;
                tab.pinned = false;
                tab.rest.touch();
            }
        }
        for (id, url) in pins {
            if self.tabs.len() < 32 && !self.tabs.iter().any(|t| t.pin_id == Some(id)) {
                self.append_tab(session::safe_url(&url).to_owned())?;
                let tab = self.tabs.last_mut().unwrap();
                tab.pin_id = Some(id);
                tab.pinned = true;
            }
        }
        Ok(())
    }
    pub(crate) unsafe fn sync_window(&mut self) -> Result<()> {
        if self.tabs.is_empty() {
            return Ok(());
        }
        if let Some((db, _)) = &self.private_home {
            let seen = db
                .query_row("PRAGMA data_version", [], |r| r.get(0))
                .map_err(spaces::database_error)?;
            if self.private_home_version != seen {
                self.private_home_version = seen;
                self.load_home_tiles()?;
                self.sync_site_styles()?;
                self.invalidate();
            }
        }
        self.sync_twins()?;
        self.manage_idle_tabs()?;
        if !self.share_tabs {
            self.capture_tab_position()?;
        }
        self.sync_reading()?;
        let version = self
            .library
            .query_row("PRAGMA data_version", [], |r| r.get(0))
            .map_err(spaces::database_error)?;
        if version == self.data_version || self.tabs.is_empty() {
            return Ok(());
        }
        self.reload_extension_pins()?;
        self.sync_contact_fill()?;
        self.sync_browser_options()?;
        self.sync_desktop()?;
        self.sync_dev_rules()?;
        self.sync_download_shelf()?;
        self.sync_folder_config()?;
        self.sync_site_styles()?;
        self.reload_visual()?;
        let spaces_were_on = self.workspace.on(workspace_settings::Item::Spaces);
        self.workspace
            .reload(&self.library)
            .map_err(spaces::database_error)?;
        if spaces_were_on && !self.workspace.on(workspace_settings::Item::Spaces) {
            self.apply_spaces_mode()?;
            self.layout();
        }
        if !self.quick_window {
            self.sync_pins()?;
            self.refresh_pin_links()?;
        }
        self.load_home_tiles()?;
        self.sync_shapes()?;
        if self.load_hidden_items()? {
            self.refresh_hidden_items()?;
        }
        if self.load_site_blocking()? {
            self.refresh_site_blocking()?;
        }
        let (name, profile) = self
            .library
            .query_row(
                "SELECT s.name,p.name FROM spaces s JOIN profiles p ON s.profile=p.id WHERE s.id=?",
                [self.spaces.id],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .map_err(spaces::database_error)?;
        self.spaces.name = name;
        self.spaces.profile_name = profile;
        self.spaces.colour = self.space_colour(self.spaces.id)?;
        let revision = self
            .library
            .query_row(
                "SELECT revision FROM library_revision WHERE id=1",
                [],
                |r| r.get(0),
            )
            .map_err(spaces::database_error)?;
        if revision != self.library_revision {
            let panels: Vec<_> = self
                .pages()
                .filter(|t| library::panel(&t.url) && t.url != welcome::PAGE)
                .map(|t| t.id)
                .collect();
            for id in panels {
                if self.pages().any(|t| t.id == id && t.url == library::HIST) {
                    self.refresh_history(id)?;
                } else {
                    self.navigate_tab(id)?;
                }
            }
            self.library_revision = revision;
        }
        if self.settings_open && self.settings_page == Page::Extensions {
            self.refresh_extensions()?;
        }
        self.default_provider_cache.set(None);
        self.data_version = version;
        self.invalidate();
        Ok(())
    }
}
