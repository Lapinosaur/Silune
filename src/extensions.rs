use crate::site_access::Staged;
use crate::*;
use rusqlite::OptionalExtension;
use webview2_com::{
    BrowserExtensionEnableCompletedHandler, BrowserExtensionRemoveCompletedHandler,
    ProfileAddBrowserExtensionCompletedHandler, ProfileGetBrowserExtensionsCompletedHandler,
};

pub struct Extension {
    pub id: String,
    pub name: String,
    pub enabled: bool,
    pub pinned: bool,
    pub handle: ICoreWebView2BrowserExtension,
}

unsafe fn read_list(list: Option<ICoreWebView2BrowserExtensionList>) -> Result<Vec<Extension>> {
    let list = list.ok_or_else(|| Error::from(E_POINTER))?;
    let mut count = 0;
    list.Count(&mut count)?;
    let mut result = Vec::new();
    for i in 0..count {
        let handle = list.GetValueAtIndex(i)?;
        let id = browser::take_string(|p| handle.Id(p))?;
        // WebView2 enumerates its built-in clipboard and PDF components alongside user extensions.
        // Their protected IDs are stable and the runtime cannot toggle or remove these components.
        if matches!(
            id.as_str(),
            "dgiklkfkllikcanfonkcabmbdfmgleag" | "mhjfbmdgcfjbbpaeojofohoefgiehjai"
        ) {
            continue;
        }
        let name = browser::take_string(|p| handle.Name(p))?;
        let mut enabled = BOOL(0);
        handle.IsEnabled(&mut enabled)?;
        result.push(Extension {
            id,
            name,
            enabled: enabled.as_bool(),
            pinned: false,
            handle,
        });
    }
    result.sort_by_cached_key(|e| e.name.to_lowercase());
    Ok(result)
}
impl App {
    pub(crate) unsafe fn refresh_extensions(&self) -> Result<()> {
        if self.pinned_start && self.current().is_none() {
            return Ok(());
        }
        self.list_extensions(false)
    }
    pub(crate) unsafe fn list_extensions(&self, menu: bool) -> Result<()> {
        let hwnd = self.hwnd;
        let profile = self.spaces.store;
        self.profile()?
            .cast::<ICoreWebView2Profile7>()?
            .GetBrowserExtensions(&ProfileGetBrowserExtensionsCompletedHandler::create(
                Box::new(move |status, list| {
                    emit(
                        hwnd,
                        Event::Extensions(profile, status.and_then(|_| read_list(list)), menu),
                    );
                    Ok(())
                }),
            ))
    }
    pub(crate) unsafe fn extension_actions(&mut self) -> Result<()> {
        let (x, y) = self.extension_anchor();
        self.extension_actions_at(x, y)
    }
    pub(crate) unsafe fn extension_actions_at(&mut self, x: f32, y: f32) -> Result<()> {
        let enabled: Vec<_> = self
            .extensions
            .iter()
            .enumerate()
            .filter(|(_, ext)| ext.enabled)
            .collect();
        if !enabled.is_empty() {
            let action = |id, label, glyph, path, group, help: &str| menu_appearance::Command {
                path,
                help: help.to_owned(),
                ..menu_appearance::Command::new(id, label, glyph, group)
            };
            let mut rows: Vec<_> = enabled
                .iter()
                .enumerate()
                .map(|(i, (_, ext))| {
                    action(
                        i + 1,
                        ext.name.as_str(),
                        0xea86,
                        &[],
                        "Extensions",
                        "Open this extension for the current tab.",
                    )
                })
                .collect();
            let count = enabled.len();
            if self.private_folder.is_none() {
                for (i, (_, ext)) in enabled.iter().enumerate() {
                    let (label, path): (&str, &'static [&'static str]) = if count == 1 {
                        ("Open in side panel", &[])
                    } else {
                        (ext.name.as_str(), &["Open in side panel"])
                    };
                    rows.push(action(
                        count + i + 1,
                        label,
                        0xe89f,
                        path,
                        "Actions",
                        "Open the extension beside this tab.",
                    ));
                }
            }
            let manage_id = rows.len() + 1;
            rows.push(action(
                manage_id,
                "Manage extensions",
                0xe713,
                &[],
                "Actions",
                "Open extension settings.",
            ));
            let Some(choice) = self.show_commands(x, y, &rows)? else {
                return Ok(());
            };
            if let Some((index, _)) = enabled.get(choice) {
                return self.open_extension_popup(*index);
            }
            if choice + 1 != manage_id {
                if let Some((index, _)) = enabled.get(choice - count) {
                    return self.discover_extension_action(*index, true);
                }
                return Ok(());
            }
        }
        // With no enabled actions the toolbar button opens its only destination directly.
        if !self.settings_open {
            self.action(Action::Settings)?;
        }
        self.open_settings_page(Page::Extensions)
    }
    pub(crate) unsafe fn add_extension(&self, path: &str) -> Result<()> {
        let hwnd = self.hwnd;
        let profile = self.spaces.store;
        self.profile()?
            .cast::<ICoreWebView2Profile7>()?
            .AddBrowserExtension(
                PCWSTR(wide(path).as_ptr()),
                &ProfileAddBrowserExtensionCompletedHandler::create(Box::new(move |status, _| {
                    emit(hwnd, Event::ExtensionChanged(profile, status));
                    Ok(())
                })),
            )
    }
    pub(crate) unsafe fn enable_extension(&self, index: usize, enabled: bool) -> Result<()> {
        let hwnd = self.hwnd;
        let profile = self.spaces.store;
        self.extensions[index].handle.Enable(
            enabled,
            &BrowserExtensionEnableCompletedHandler::create(Box::new(move |status| {
                emit(hwnd, Event::ExtensionChanged(profile, status));
                Ok(())
            })),
        )
    }
    pub(crate) unsafe fn remove_extension(&self, index: usize) -> Result<()> {
        let hwnd = self.hwnd;
        let profile = self.spaces.store;
        let id = self.extensions[index].id.clone();
        self.extensions[index]
            .handle
            .Remove(&BrowserExtensionRemoveCompletedHandler::create(Box::new(
                move |status| {
                    emit(hwnd, Event::ExtensionRemoved(profile, id.clone(), status));
                    Ok(())
                },
            )))
    }
    pub(crate) unsafe fn extension_access_menu(&mut self, x: f32, y: f32) -> Result<()> {
        self.show_extension_access(x, y, None)
    }
    pub(crate) unsafe fn show_extension_access(
        &mut self,
        x: f32,
        y: f32,
        host: Option<&str>,
    ) -> Result<()> {
        let profile = self.spaces.store;
        if host.is_some() && self.private_folder.is_some() {
            return Ok(());
        }
        let mut scopes = Vec::with_capacity(self.extensions.len());
        for extension in &self.extensions {
            let sites: Option<String> = self
                .library
                .query_row(
                    "SELECT sites FROM extension_access WHERE profile=? AND id=?",
                    rusqlite::params![self.spaces.store, extension.id],
                    |r| r.get(0),
                )
                .optional()
                .map_err(spaces::database_error)?;
            let scope = match sites.as_deref() {
                Some("") => "On click",
                Some(site_access::ALL_REQUESTED) => "All requested sites",
                Some(list) => match host {
                    Some(host) => site_access::site_list_status(list, host),
                    None => list,
                },
                None => "As requested by its manifest",
            };
            let state = if extension.enabled { "" } else { "Off · " };
            scopes.push((
                format!("{} · {state}{scope}", extension.name),
                extension.id.clone(),
                sites,
            ));
        }
        let Some(index) = self.choose(x, y, scopes.iter().map(|s| s.0.as_str()), "")? else {
            return Ok(());
        };
        let (_, id, sites) = scopes.swap_remove(index);
        if self.spaces.store != profile || !self.extensions.iter().any(|ext| ext.id == id) {
            return Ok(());
        }
        self.choose_extension_scope(id, sites.as_deref(), x, y)
    }
    unsafe fn choose_extension_scope(
        &mut self,
        id: String,
        sites: Option<&str>,
        x: f32,
        y: f32,
    ) -> Result<()> {
        if let Some(sites) = sites {
            let mode = match sites {
                "" => "On click",
                site_access::ALL_REQUESTED => "All requested sites",
                _ => "Specific sites…",
            };
            match self.choose(
                x,
                y,
                ["On click", "Specific sites…", "All requested sites"].into_iter(),
                mode,
            )? {
                Some(0) if !sites.is_empty() => self.update_sites(&id, ""),
                Some(1) => {
                    let list = if sites.is_empty() || sites == site_access::ALL_REQUESTED {
                        self.library.query_row(
                            "SELECT remembered_sites FROM extension_access WHERE profile=? AND id=?",
                            rusqlite::params![self.spaces.store, id], |row| row.get::<_, String>(0)
                        ).map_err(spaces::database_error)?
                    } else {
                        sites.to_owned()
                    };
                    self.status =
                        "Enter hostnames, or use *.example.com to include subdomains".into();
                    self.ask_name(NameTarget::EditSites(id), &list)
                }
                Some(2) if sites != site_access::ALL_REQUESTED => {
                    self.update_sites(&id, site_access::ALL_REQUESTED)
                }
                _ => Ok(()),
            }
        } else {
            let mut hint = components::MenuItem::new("Load a scoped copy to change site access");
            hint.enabled = false;
            self.choose_items(x, y, std::iter::once(hint))?;
            Ok(())
        }
    }
    pub(crate) unsafe fn manage_extensions(&mut self, x: f32, y: f32) -> Result<()> {
        if self.extensions.is_empty() {
            return Ok(());
        }
        let names: Vec<_> = self
            .extensions
            .iter()
            .map(|e| format!("{} ({})", e.name, if e.enabled { "On" } else { "Off" }))
            .collect();
        let Some(index) = self.choose(x, y, names.iter().map(String::as_str), "")? else {
            return Ok(());
        };
        self.manage_extension(index, x, y)
    }
    pub(crate) unsafe fn manage_extension(&mut self, index: usize, x: f32, y: f32) -> Result<()> {
        let Some(extension) = self.extensions.get(index) else {
            return Ok(());
        };
        let action = if extension.enabled {
            "Turn off"
        } else {
            "Turn on"
        };
        let sites = self
            .library
            .query_row(
                "SELECT sites FROM extension_access WHERE profile=? AND id=?",
                rusqlite::params![self.spaces.store, extension.id],
                |r| r.get::<_, String>(0),
            )
            .optional()
            .map_err(spaces::database_error)?;
        use menu_appearance::Command;
        let mut commands = vec![
            Command::new(1, action, 0xe7e8, "Extension"),
            Command::new(
                2,
                if extension.pinned {
                    "Unpin from toolbar"
                } else {
                    "Pin to toolbar"
                },
                0xe718,
                "Extension",
            ),
        ];
        if extension.enabled {
            commands.push(Command::new(3, "Open extension popup", 0xe8a7, "Actions"));
            commands.push(Command::new(4, "Extension options", 0xe713, "Actions"));
            if sites.is_some() {
                commands.push(Command::new(5, "Site access", 0xe72e, "Actions"));
            }
        }
        commands.push(Command {
            destructive: true,
            ..Command::new(6, "Remove extension", 0xe74d, "")
        });
        match self.show_commands(x, y, &commands)? {
            Some(0) => self.enable_extension(index, !extension.enabled),
            Some(1) => self.set_extension_pin(index, !extension.pinned),
            Some(2) => self.open_extension_popup(index),
            Some(3) => self.show_extension_options(index),
            Some(4) => self.choose_extension_scope(extension.id.clone(), sites.as_deref(), x, y),
            Some(5)
                if MessageBoxW(
                    Some(self.hwnd),
                    PCWSTR(
                        wide(&format!(
                            "Remove {} from this browser profile?",
                            extension.name
                        ))
                        .as_ptr(),
                    ),
                    w!("Remove extension"),
                    MB_YESNO | MB_DEFBUTTON2,
                ) == IDYES =>
            {
                self.remove_extension(index)
            }
            _ => Ok(()),
        }
    }
}

impl App {
    pub(crate) unsafe fn scoped_extension(&self, folder: &str, sites: &str) -> Result<()> {
        let root = self.site_directory(self.spaces.store)?;
        let dest = crate::site_access::stage(std::path::Path::new(folder), &root, sites)?;
        self.install_staged(dest)
    }
    fn site_directory(&self, profile: i64) -> Result<PathBuf> {
        let root = if let Some(dir) = &self.private_folder {
            dir.join("Extensions")
        } else if self.smoke.is_some() {
            smoke_file().with_file_name("scoped")
        } else {
            PathBuf::from(std::env::var_os("LOCALAPPDATA").ok_or_else(|| Error::from(E_FAIL))?)
                .join("AerisPrototype")
                .join("Extensions")
        };
        Ok(root.join(profile.to_string()))
    }
    unsafe fn install_staged(&self, staged: Staged) -> Result<()> {
        let profile = self.spaces.store;
        let hwnd = self.hwnd;
        let path = wide(&staged.folder.to_string_lossy());
        self.profile()?
            .cast::<ICoreWebView2Profile7>()?
            .AddBrowserExtension(
                PCWSTR(path.as_ptr()),
                &ProfileAddBrowserExtensionCompletedHandler::create(Box::new(
                    move |result, handle| {
                        let id = result
                            .and_then(|_| handle.ok_or_else(|| Error::from(E_POINTER)))
                            .and_then(|ext| browser::take_string(|p| ext.Id(p)));
                        emit(
                            hwnd,
                            Event::SiteInstalled(
                                profile,
                                id,
                                staged.folder.clone(),
                                staged.template.to_string(),
                                staged.sites.clone(),
                            ),
                        );
                        Ok(())
                    },
                )),
            )
    }
    pub(crate) fn forget_extension(&self, profile: i64, id: &str) -> Result<()> {
        self.library
            .execute(
                "DELETE FROM extension_pins WHERE profile=? AND id=?",
                rusqlite::params![profile, id],
            )
            .map_err(spaces::database_error)?;
        let folder = self
            .library
            .query_row(
                "SELECT folder FROM extension_access WHERE profile=? AND id=?",
                rusqlite::params![profile, id],
                |r| r.get::<_, String>(0),
            )
            .optional()
            .map_err(spaces::database_error)?;
        if let Some(folder) = folder {
            if folder.len() != 32 || !folder.bytes().all(|b| b.is_ascii_hexdigit()) {
                return Err(Error::from(E_INVALIDARG));
            }
            let root = self.site_directory(profile)?;
            let path = root.join(folder);
            if path.exists() {
                let root = root
                    .canonicalize()
                    .map_err(|e| Error::new(E_FAIL, e.to_string()))?;
                let path = path
                    .canonicalize()
                    .map_err(|e| Error::new(E_FAIL, e.to_string()))?;
                if path.parent() != Some(root.as_path()) {
                    return Err(Error::from(E_INVALIDARG));
                }
                std::fs::remove_dir_all(path).map_err(|e| Error::new(E_FAIL, e.to_string()))?;
            }
            self.library
                .execute(
                    "DELETE FROM extension_access WHERE profile=? AND id=?",
                    rusqlite::params![profile, id],
                )
                .map_err(spaces::database_error)?;
        }
        Ok(())
    }
    pub(crate) unsafe fn update_sites(&self, id: &str, sites: &str) -> Result<()> {
        let (folder, template): (String, String) = self
            .library
            .query_row(
                "SELECT folder,template FROM extension_access WHERE profile=? AND id=?",
                rusqlite::params![self.spaces.store, id],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .map_err(spaces::database_error)?;
        if folder.len() != 32 || !folder.bytes().all(|b| b.is_ascii_hexdigit()) {
            return Err(Error::from(E_INVALIDARG));
        }
        let folder = self.site_directory(self.spaces.store)?.join(folder);
        let template = serde_json::from_str(&template).map_err(|_| Error::from(E_INVALIDARG))?;
        let (mut limited, sites) = site_access::policy_manifest(&template, sites)?;
        site_access::prepare_click_action(&folder, &template, &mut limited, sites.is_empty())?;
        let manifest = folder.join("manifest.json");
        let temporary = folder.join(format!("{:032x}.tmp", CoCreateGuid()?.to_u128()));
        std::fs::write(&temporary, limited.to_string())
            .and_then(|_| std::fs::rename(&temporary, &manifest))
            .map_err(|e| Error::new(E_FAIL, e.to_string()))?;
        self.install_staged(Staged {
            folder,
            template,
            sites,
        })
    }
}

pub(crate) const FIRST_PIN: i32 = 30000;
pub(crate) const LAST_PIN: i32 = 39699;

impl App {
    pub(crate) fn reload_extension_pins(&mut self) -> Result<()> {
        let mut query = self
            .library
            .prepare("SELECT id FROM extension_pins WHERE profile=?")
            .map_err(spaces::database_error)?;
        let pins = query
            .query_map([self.spaces.store], |r| r.get::<_, String>(0))
            .map_err(spaces::database_error)?
            .collect::<rusqlite::Result<std::collections::BTreeSet<_>>>()
            .map_err(spaces::database_error)?;
        for ext in &mut self.extensions {
            ext.pinned = pins.contains(&ext.id);
        }
        Ok(())
    }
    pub(crate) unsafe fn set_extension_pin(&mut self, index: usize, pin: bool) -> Result<()> {
        let ext = self
            .extensions
            .get_mut(index)
            .ok_or_else(|| Error::from(E_INVALIDARG))?;
        let sql = if pin {
            "INSERT OR IGNORE INTO extension_pins(profile,id) VALUES(?,?)"
        } else {
            "DELETE FROM extension_pins WHERE profile=? AND id=?"
        };
        self.library
            .execute(sql, rusqlite::params![self.spaces.store, ext.id])
            .map_err(spaces::database_error)?;
        ext.pinned = pin;
        self.layout();
        self.invalidate();
        Ok(())
    }
    pub(crate) fn pinned_extension_buttons(
        &self,
    ) -> impl Iterator<Item = (i32, graphics::Icon)> + '_ {
        // Leave the tab strip and footer enough room for navigation. Overflow stays in the puzzle menu.
        let capacity = if self.preferences.horizontal {
            ((self.width - 560.) / 26.).clamp(0., 8.) as usize
        } else {
            ((self.side_width() - 156.) / 24.).clamp(0., 5.) as usize
        };
        self.extensions
            .iter()
            .enumerate()
            .take((LAST_PIN - FIRST_PIN + 1) as usize)
            .filter(|(_, ext)| ext.enabled && ext.pinned)
            .take(capacity)
            .map(|(i, _)| (FIRST_PIN + i as i32, graphics::Icon::Puzzle))
    }
    pub(crate) fn pinned_extension_anchor(&self, index: usize) -> Option<(f32, f32)> {
        let wanted = FIRST_PIN + index as i32;
        if self.preferences.horizontal {
            self.strip_buttons()
                .find(|(id, _, _)| *id == wanted)
                .map(|(_, _, x)| (x, self.base_page_top()))
        } else if self.expanded_column() {
            self.footer_controls()
                .position(|(id, _)| id == wanted)
                .map(|n| {
                    (
                        self.column_origin() + 10. + self.foot_width() * n as f32,
                        self.height - 42.,
                    )
                })
        } else {
            None
        }
    }
    pub(crate) unsafe fn paint_extension_or_icon(
        &self,
        id: i32,
        icon: graphics::Icon,
        x: f32,
        y: f32,
        size: f32,
        ink: u32,
    ) {
        if let Some(ext) = id
            .checked_sub(FIRST_PIN)
            .and_then(|n| usize::try_from(n).ok())
            .and_then(|n| self.extensions.get(n))
        {
            let mark = ext
                .name
                .chars()
                .find(|c| c.is_alphanumeric())
                .unwrap_or('•')
                .to_uppercase()
                .to_string();
            self.graphics
                .panel(rect(x - 8., y - 8., x + 8., y + 8.), 4., ink, 0.12);
            self.graphics
                .monogram(&mark, rect(x - 8., y - 8., x + 8., y + 8.), 11., ink);
        } else {
            self.graphics.icon(icon, x, y, size, ink);
        }
    }
    pub(crate) unsafe fn open_extension_options_tab(
        &mut self,
        id: u64,
        path: Option<&str>,
    ) -> Result<()> {
        if !self.popup.as_ref().is_some_and(|p| {
            p.id == id
                && p.store == self.spaces.store
                && self.current().is_some_and(|t| t.id == p.owner_tab)
        }) {
            return Ok(());
        }
        let popup = self.popup.take().unwrap();
        if !self
            .extensions
            .iter()
            .any(|e| e.enabled && e.id == popup.extension)
        {
            return Ok(());
        }
        let Some(path) = path
            .map(str::trim)
            .map(|p| p.trim_start_matches('/'))
            .filter(|p| {
                !p.is_empty() && !p.contains(['\\', ':']) && !p.chars().any(char::is_control)
            })
        else {
            self.status = format!("{} has no options page.", popup.name);
            self.invalidate();
            return Ok(());
        };
        let origin = format!("chrome-extension://{}/", popup.extension);
        let url = format!("{origin}{path}");
        if let Some(i) = self
            .tabs
            .iter()
            .position(|t| t.extension_origin.as_ref() == Some(&origin) && t.url == url)
        {
            self.settings_open = false;
            return self.action(Action::Select(i));
        }
        let previous_count = self.tabs.len();
        self.add_tab(url)?;
        if self.tabs.len() > previous_count {
            self.tabs[self.active].extension_origin = Some(origin);
        }
        Ok(())
    }
}
