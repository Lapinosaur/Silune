use crate::*;
use rusqlite::OptionalExtension;
use windows::Foundation::Uri;

pub struct Tile {
    pub id: i64,
    pub title: String,
    pub url: String,
}
fn invalid(msg: &str) -> Error {
    Error::new(E_INVALIDARG, msg)
}
pub(crate) fn address(text: &str) -> Result<(String, String)> {
    let text = text.trim();
    if text.is_empty()
        || text.len() > 2048
        || text.contains(char::is_whitespace)
        || text.contains('\\')
    {
        return Err(invalid(
            "Enter a website address of up to 2,048 characters.",
        ));
    }
    let full = if text.contains("://") {
        text.to_owned()
    } else {
        if text.contains(':')
            && !text.starts_with('[')
            && !text
                .split_once(':')
                .is_some_and(|(_, p)| p.chars().next().is_some_and(|c| c.is_ascii_digit()))
        {
            return Err(invalid("Only HTTP and HTTPS addresses can be saved."));
        }
        let scheme = if text.starts_with("localhost") || text.starts_with("127.") {
            "http"
        } else {
            "https"
        };
        format!("{scheme}://{text}")
    };
    let uri = Uri::CreateUri(&HSTRING::from(full))?;
    if !matches!(uri.SchemeName()?.to_string().as_str(), "http" | "https")
        || !uri.UserName()?.is_empty()
        || !uri.Password()?.is_empty()
        || uri.Host()?.is_empty()
    {
        return Err(invalid("Choose a website without embedded credentials."));
    }
    Ok((uri.AbsoluteUri()?.to_string(), uri.Host()?.to_string()))
}
pub fn clean_title(text: &str) -> String {
    text.chars().filter(|c|!c.is_control() && !matches!(*c,'\u{200e}'|'\u{200f}'|'\u{202a}'..='\u{202e}'|'\u{2066}'..='\u{2069}')).take(80).collect::<String>().trim().to_owned()
}
impl App {
    pub(crate) fn home_page_links(&self, p: i64) -> rusqlite::Result<String> {
        let (db, profile) = self
            .private_home
            .as_ref()
            .map_or((&self.library, p), |(db, id)| (db, *id));
        library::tile_links(db, profile)
    }
    pub(crate) fn load_home_tiles(&mut self) -> Result<()> {
        self.load_chrome_bookmarks()?;
        let (db, profile) = self
            .private_home
            .as_ref()
            .map_or((&self.library, self.spaces.profile), |(db, id)| (db, *id));
        let flag = |key: &str| {
            db.query_row(
                "SELECT value FROM desktop_settings WHERE key=?",
                [key],
                |r| r.get::<_, bool>(0),
            )
            .optional()
            .map_err(spaces::database_error)
        };
        self.show_home_grid = flag("home.grid")?.unwrap_or(true);
        self.show_home_tiles = flag("home.tiles")?.unwrap_or(self.show_home_tiles);
        self.home_tiles = home_folder::tiles(db, profile).map_err(spaces::database_error)?;
        self.home_tile_icons
            .retain(|(p, url), _| *p == profile && self.home_tiles.iter().any(|t| t.url == *url));
        for t in &self.home_tiles {
            let key = (profile, t.url.clone());
            if self.home_tile_icons.contains_key(&key) {
                continue;
            }
            let bytes = db
                .query_row(
                    "SELECT icon FROM home_favicons WHERE profile=? AND url=?",
                    rusqlite::params![profile, t.url],
                    |r| r.get::<_, Vec<u8>>(0),
                )
                .optional()
                .map_err(spaces::database_error)?;
            if let Some(bytes) = bytes {
                if let Some(bitmap) = unsafe {
                    windows::Win32::UI::Shell::SHCreateMemStream(Some(&bytes))
                        .and_then(|s| favicon::decode(&self.graphics, &s).ok())
                } {
                    self.home_tile_icons.insert(key, bitmap);
                }
            }
        }
        Ok(())
    }
    pub(crate) fn save_tile(&mut self, text: &str, title: &str) -> Result<()> {
        if self.private_folder.is_some() {
            return Ok(());
        }
        let (url, host) = address(text)?;
        let mut title = clean_title(title);
        if title.is_empty() {
            title = host;
        }
        let profile = self.spaces.profile;
        if !home_folder::add(&self.library, profile, &url, &title)
            .map_err(spaces::database_error)?
        {
            return Err(invalid(
                "This site is already saved or all 12 tiles are in use.",
            ));
        }
        self.library
            .execute(
                "INSERT OR REPLACE INTO desktop_settings VALUES('home.tiles',1)",
                [],
            )
            .map_err(spaces::database_error)?;
        self.show_home_tiles = true;
        self.load_home_tiles()?;
        if let Some(tab) = self.pages().find(|p| p.profile == profile && p.url == url) {
            unsafe {
                self.request_icon(tab.id)?;
            }
        }
        Ok(())
    }
    pub(crate) fn home_grid_open(&self) -> bool {
        (self.show_home_tiles || (self.show_home_grid && !self.home_tiles.is_empty()))
            && self.field_open
            && !self.editing_address_line()
            && self.site_search.active.is_none()
            && self.switcher.is_none()
            && self.name_target.is_none()
            && (self.new_tab_draft() || self.current().is_some_and(|t| t.url == navigation::HOME))
            && unsafe { GetWindowTextLengthW(self.edit) == 0 }
    }
    pub(crate) unsafe fn tile_menu(&mut self, i: usize, x: f32, y: f32) -> Result<()> {
        if !self.show_home_tiles || self.private_folder.is_some() {
            return Ok(());
        }
        let Some(t) = self.home_tiles.get(i) else {
            return Ok(());
        };
        let id = t.id;
        let Some(choice) = self.choose(
            x,
            y,
            [
                "Open in New Tab",
                "Edit…",
                "Move earlier",
                "Move later",
                "Remove from new tabs",
            ]
            .into_iter(),
            "",
        )?
        else {
            return Ok(());
        };
        match choice {
            0 => self.action(Action::New(t.url.clone()))?,
            1 => self.open_tile_editor(Some(i))?,
            2 | 3 => {
                let next = if choice == 2 {
                    i.checked_sub(1)
                } else {
                    Some(i + 1)
                };
                if let Some(other) = next.and_then(|n| self.home_tiles.get(n)) {
                    home_folder::reorder(&self.library, self.spaces.profile, id, other.id)
                        .map_err(spaces::database_error)?;
                    self.load_home_tiles()?;
                }
            }
            4 => {
                home_folder::edit(&self.library, self.spaces.profile, id, None, None)
                    .map_err(spaces::database_error)?;
                self.load_home_tiles()?;
            }
            _ => {}
        }
        self.invalidate();
        Ok(())
    }
    pub(crate) fn edit_tile(&mut self, id: i64, title: bool, text: &str) -> Result<()> {
        if self.private_folder.is_some() {
            return Ok(());
        }
        let success = if title {
            let text = clean_title(text);
            if text.is_empty() {
                return Err(invalid("Enter a site name."));
            }
            home_folder::edit(&self.library, self.spaces.profile, id, Some(&text), None)
        } else {
            let (url, _) = address(text)?;
            home_folder::edit(&self.library, self.spaces.profile, id, None, Some(&url))
        }
        .map_err(spaces::database_error)?;
        if !success {
            return Err(invalid(
                "This tile is no longer available or the address already exists.",
            ));
        }
        self.load_home_tiles()
    }
}
impl App {
    pub(crate) fn move_home_tile(&mut self, from: usize, to: usize) -> Result<()> {
        if !self.show_home_tiles || self.private_folder.is_some() || from >= 12 || to >= 12 {
            return Ok(());
        }
        if let (Some(a), Some(b)) = (self.home_tiles.get(from), self.home_tiles.get(to)) {
            home_folder::reorder(&self.library, self.spaces.profile, a.id, b.id)
                .map_err(spaces::database_error)?;
            self.tile_focus = Some(to);
            self.load_home_tiles()?;
        }
        Ok(())
    }
}
impl App {
    pub(crate) unsafe fn remove_home_tile(&mut self, i: usize) -> Result<()> {
        if self.show_home_tiles && self.private_folder.is_none() {
            if let Some(t) = self.home_tiles.get(i) {
                home_folder::edit(&self.library, self.spaces.profile, t.id, None, None)
                    .map_err(spaces::database_error)?;
            }
            self.tile_focus = None;
            self.load_home_tiles()?;
            self.invalidate();
        }
        Ok(())
    }
    pub(crate) unsafe fn home_tile_key(&mut self, key: u32) -> Result<bool> {
        if !self.home_grid_open() {
            self.tile_focus = None;
            return Ok(false);
        }
        let count = if self.show_home_tiles {
            self.home_tiles.len().min(12)
                + usize::from(self.home_tiles.len() < 12 && self.private_folder.is_none())
        } else {
            self.home_tiles.len().min(16)
        };
        if count == 0 {
            return Ok(false);
        }
        let ctrl = GetKeyState(VK_CONTROL.0 as i32) < 0;
        let shift = GetKeyState(VK_SHIFT.0 as i32) < 0;
        let Some(i) = self.tile_focus.filter(|&i| i < count) else {
            if key != VK_TAB.0 as u32 && key != VK_DOWN.0 as u32 {
                return Ok(false);
            }
            self.tile_focus = Some(if shift { count - 1 } else { 0 });
            self.invalidate();
            return Ok(true);
        };
        match key {
            9 if shift && i == 0 => self.tile_focus = None,
            9 if !shift && i + 1 == count => self.tile_focus = None,
            9 => self.tile_focus = Some(if shift { i - 1 } else { i + 1 }),
            37..=40 => {
                let step = match key {
                    37 => -1,
                    39 => 1,
                    38 if !self.show_home_tiles => -4,
                    40 if !self.show_home_tiles => 4,
                    38 => -1,
                    _ => 1,
                };
                let next = (i as isize + step).clamp(0, count as isize - 1) as usize;
                if ctrl {
                    self.move_home_tile(i, next)?
                } else {
                    self.tile_focus = Some(next)
                }
            }
            13 | 32 => {
                self.tile_focus = None;
                if let Some(t) = self.home_tiles.get(i) {
                    self.action(Action::Navigate(t.url.clone()))?
                } else {
                    self.open_tile_editor(None)?;
                }
            }
            46 if self.show_home_tiles => self.remove_home_tile(i)?,
            27 => self.tile_focus = None,
            _ => return Ok(false),
        }
        self.invalidate();
        Ok(true)
    }
}
impl App {
    pub(crate) unsafe fn check_home_grid(&mut self) -> Result<Option<bool>> {
        match self.smoke_step {
            1 => {
                let mut html = String::from("<DL><p><DT><H3>Home</H3><DL><p>\n");
                for i in 0..17 {
                    html.push_str(&format!(
                        "<DT><A HREF=\"https://site{i}.example/\">Tile {i}</A>\n"
                    ));
                }
                html.push_str("</DL><p></DL><p>");
                bookmarks_html::import(&mut self.library, 1, html.as_bytes())
                    .map_err(|e| Error::new(E_FAIL, e.to_string()))?;
                self.load_home_tiles()?;
                self.add_tab(navigation::HOME.into())?;
                self.smoke_step = 2;
            }
            2 => {
                if !self
                    .current()
                    .is_some_and(|t| t.url == navigation::HOME && t.progress.ready)
                {
                    return Ok(None);
                }
                self.action(Action::Address)?;
                let _ = SetWindowTextW(self.edit, w!(""));
                let rects = self.tile_rects();
                let good = rects.len() == 16
                    && self.home_grid_open()
                    && rects[0].top == rects[3].top
                    && rects[4].top > rects[0].bottom
                    && (rects[0].bottom - rects[0].top - 50.).abs() < 0.01;
                self.smoke_results["home_folder_four_columns_pass"] = good.into();
                self.library
                    .execute(
                        "INSERT OR REPLACE INTO desktop_settings VALUES('home.tiles',1)",
                        [],
                    )
                    .map_err(spaces::database_error)?;
                self.load_home_tiles()?;
                let chips = self.tile_rects();
                self.smoke_results["home_editable_twelve_chips_pass"] = (chips.len() == 12
                    && (chips[0].bottom - chips[0].top - 28.).abs() < 0.01)
                    .into();
                let position = |rect: &windows::Win32::Graphics::Direct2D::Common::D2D_RECT_F| {
                    let x = ((rect.left + 8.) * self.scale) as u16;
                    let y = ((rect.top + 12.) * self.scale) as u16;
                    LPARAM((u32::from(x) | (u32::from(y) << 16)) as isize)
                };
                PostMessageW(
                    Some(self.hwnd),
                    WM_LBUTTONDOWN,
                    WPARAM(1),
                    position(&chips[0]),
                )?;
                PostMessageW(
                    Some(self.hwnd),
                    WM_LBUTTONUP,
                    WPARAM(0),
                    position(&chips[2]),
                )?;
                self.smoke_step = 3;
            }
            3 => {
                self.smoke_results["home_native_drag_order_pass"] =
                    (self.home_tiles[2].title == "Tile 0").into();
                self.tile_focus = None;
                PostMessageW(
                    Some(self.edit),
                    WM_KEYDOWN,
                    WPARAM(VK_TAB.0 as usize),
                    LPARAM(0),
                )?;
                self.smoke_step = 4;
            }
            4 => {
                self.smoke_results["home_keyboard_focus_pass"] =
                    (self.tile_focus == Some(0)).into();
                self.open_tile_editor(Some(0))?;
                let h = self.tile_editor.as_ref().unwrap().hwnd;
                SetWindowTextW(GetDlgItem(Some(h), 101)?, w!("Reordered & renamed"))?;
                SetWindowTextW(GetDlgItem(Some(h), 102)?, w!("site-edited.example/new"))?;
                SendMessageW(GetDlgItem(Some(h), 105)?, BM_CLICK, None, None);
                self.smoke_step = 5;
            }
            5 if self.tile_editor.is_none() => {
                let url = "https://site-edited.example/new";
                self.smoke_results["home_inline_edit_title_and_address_pass"] =
                    (self.home_tiles[0].url == url
                        && self.home_tiles[0].title == "Reordered & renamed")
                        .into();
                let exported = bookmarks_html::export(&self.library, 1, &serde_json::json!({}))
                    .map_err(spaces::database_error)?;
                let mut isolated = library::open(true).map_err(spaces::database_error)?;
                bookmarks_html::import(&mut isolated, 2, exported.as_bytes())
                    .map_err(|e| Error::new(E_FAIL, e.to_string()))?;
                let roundtrip = home_folder::tiles(&isolated, 2).map_err(spaces::database_error)?;
                self.smoke_results["home_folder_export_import_pass"] = (roundtrip.len() == 16
                    && roundtrip[0].title == "Reordered & renamed"
                    && roundtrip[0].url == url
                    && home_folder::tiles(&isolated, 1)
                        .map_err(spaces::database_error)?
                        .is_empty())
                .into();
                return Ok(Some(
                    [
                        "home_folder_four_columns_pass",
                        "home_editable_twelve_chips_pass",
                        "home_inline_edit_title_and_address_pass",
                        "home_native_drag_order_pass",
                        "home_keyboard_focus_pass",
                        "home_folder_export_import_pass",
                    ]
                    .iter()
                    .all(|k| self.smoke_results[*k] == true),
                ));
            }
            _ => {}
        }
        Ok(None)
    }
}
