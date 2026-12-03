use crate::*;
use rusqlite::{params, OptionalExtension};
use windows::Win32::System::{DataExchange::*, Memory::*};

const SITE_PRESETS: [i32; 13] = [40, 50, 67, 75, 80, 90, 100, 110, 125, 150, 175, 200, 300];

fn stepped_zoom(current: f64, direction: i8, default_percent: i32) -> f64 {
    let factor = match direction.cmp(&0) {
        std::cmp::Ordering::Less => current / 1.1,
        std::cmp::Ordering::Greater => current * 1.1,
        std::cmp::Ordering::Equal => return f64::from(default_percent) / 100.0,
    };
    factor.clamp(0.4, 3.0)
}

unsafe fn copy_address(owner: HWND, url: &str) -> Result<()> {
    let value = wide(url);
    let memory = GlobalAlloc(GMEM_MOVEABLE, value.len() * size_of::<u16>())?;
    let copy = (|| -> Result<()> {
        let dest = GlobalLock(memory);
        if dest.is_null() {
            return Err(Error::from_thread());
        }
        std::ptr::copy_nonoverlapping(value.as_ptr(), dest.cast(), value.len());
        let _ = GlobalUnlock(memory);
        OpenClipboard(Some(owner))?;
        let result = EmptyClipboard().and_then(|_| SetClipboardData(13, Some(HANDLE(memory.0))));
        let _ = CloseClipboard();
        result.map(|_| ())
    })();
    if copy.is_err() {
        let _ = GlobalFree(Some(memory));
    }
    copy
}

pub(super) fn dusk_host(url: &str) -> Option<String> {
    let host = shield::host(url)?;
    Some(host.strip_prefix("www.").unwrap_or(&host).to_owned())
}

impl App {
    pub(super) fn site_dusk_choice(&self, profile: i64, host: &str) -> Result<Option<bool>> {
        self.library
            .query_row(
                "SELECT darken FROM site_dusk WHERE profile=? AND host=?",
                params![profile, host],
                |row| row.get(0),
            )
            .optional()
            .map_err(spaces::database_error)
    }

    unsafe fn choose_site_dusk(&self, x: f32, y: f32) -> Result<()> {
        let Some(tab) = self.current() else {
            return Ok(());
        };
        let Some(host) = dusk_host(&tab.url) else {
            return Ok(());
        };
        let items = ["Automatic", "Darken this site", "Use site colours"];
        let current = self.site_dusk_choice(tab.profile, &host)?;
        let Some(index) = self.choose(
            x,
            y,
            items.into_iter(),
            items[match current {
                None => 0,
                Some(true) => 1,
                Some(false) => 2,
            }],
        )?
        else {
            return Ok(());
        };
        if index == 0 {
            self.library.execute(
                "DELETE FROM site_dusk WHERE profile=? AND host=?",
                params![tab.profile, host],
            )
        } else {
            self.library.execute(
                "INSERT OR REPLACE INTO site_dusk VALUES(?,?,?)",
                params![tab.profile, host, index == 1],
            )
        }
        .map_err(spaces::database_error)?;
        for page in self
            .pages()
            .filter(|p| p.profile == tab.profile && dusk_host(&p.url).as_ref() == Some(&host))
        {
            self.apply_page_appearance(page)?;
        }
        Ok(())
    }

    pub(crate) unsafe fn restore_zoom(&self, tab: &Tab) -> Result<()> {
        let Some(controller) = tab.controller.as_ref() else {
            return Ok(());
        };
        let percent = if let Some(host) = shield::host(&tab.url) {
            self.library
                .query_row(
                    "SELECT percent FROM site_zoom WHERE profile=? AND host=?",
                    params![tab.profile, host],
                    |r| r.get::<_, f64>(0),
                )
                .optional()
                .map_err(spaces::database_error)?
                .unwrap_or(f64::from(self.browser_options.get().zoom))
        } else {
            100.0
        };
        controller.SetZoomFactor(percent.clamp(25.0, 300.0) / 100.0)
    }
    unsafe fn site_zoom_factor(&self) -> Result<f64> {
        let mut zoom = 1.;
        if let Some(controller) = self.current().and_then(|t| t.controller.as_ref()) {
            controller.ZoomFactor(&mut zoom)?;
        }
        Ok(zoom)
    }
    unsafe fn set_site_zoom(&self, factor: f64) -> Result<()> {
        let Some(tab) = self.current() else {
            return Ok(());
        };
        if let Some(host) = shield::host(&tab.url) {
            let percent = factor * 100.0;
            let store = if (percent - f64::from(self.browser_options.get().zoom)).abs() < 0.01 {
                self.library.execute(
                    "DELETE FROM site_zoom WHERE profile=? AND host=?",
                    params![tab.profile, host],
                )
            } else {
                self.library.execute(
                    "INSERT OR REPLACE INTO site_zoom(profile,host,percent) VALUES(?,?,?)",
                    params![tab.profile, host, percent],
                )
            };
            store.map_err(spaces::database_error)?;
            for page in self.pages().filter(|p| {
                p.profile == tab.profile && shield::host(&p.url).as_deref() == Some(host.as_str())
            }) {
                if let Some(ctrl) = &page.controller {
                    ctrl.SetZoomFactor(factor)?;
                }
            }
        } else if let Some(ctrl) = &tab.controller {
            ctrl.SetZoomFactor(factor)?;
        }
        Ok(())
    }
    pub(crate) unsafe fn step_zoom(&self, direction: i8) -> Result<()> {
        self.set_site_zoom(stepped_zoom(
            self.site_zoom_factor()?,
            direction,
            self.browser_options.get().zoom,
        ))
    }
    pub(crate) unsafe fn site_card(&mut self, x: f32, y: f32) -> Result<()> {
        let Some((profile, host)) = self.current_site_rule() else {
            return Ok(());
        };
        let Some(tab) = self.current() else {
            return Ok(());
        };
        let url = tab.url.clone();
        let Some(web) = tab.web.clone() else {
            self.wake_tab(tab)?;
            return Ok(());
        };
        let audio = web.cast::<ICoreWebView2_8>()?;
        let mut muted = BOOL(0);
        audio.IsMuted(&mut muted)?;
        let percent = (self.site_zoom_factor()? * 100.0).round() as i32;
        let zoom = format!("Zoom\t{percent}%");
        let protection = format!("Site protection\t{}", self.protection_summary());
        let mute = if muted.as_bool() {
            "Unmute tab"
        } else {
            "Mute tab"
        };
        let keep_awake = self.site_keeps_awake(profile, &host)?;
        let row = |id, label, glyph, group, help| menu_appearance::Command {
            help,
            ..menu_appearance::Command::new(id, label, glyph, group)
        };
        let mut rows = vec![
            row(
                1,
                "Copy address",
                0xe8c8,
                "Page",
                format!("Copy the full address of this page on {host}."),
            ),
            row(
                2,
                "Print page…",
                0xe749,
                "Page",
                "Open the Windows print dialog.".into(),
            ),
            row(
                3,
                &zoom,
                0xe8a3,
                "Page",
                format!("This page is currently shown at {percent}%."),
            ),
            row(
                4,
                mute,
                if muted.as_bool() { 0xe767 } else { 0xe74f },
                "Page",
                if muted.as_bool() {
                    "Restore sound in this tab.".into()
                } else {
                    "Silence audio in this tab.".into()
                },
            ),
            row(
                5,
                &protection,
                0xea18,
                "Privacy",
                format!("Manage ads, trackers and pop-ups on {host}."),
            ),
            row(
                6,
                "Site permissions…",
                0xe72e,
                "Privacy",
                format!("Review access to the camera, microphone and other permissions on {host}."),
            ),
            row(
                7,
                if keep_awake {
                    "Sleep exceptions\u{2026}"
                } else {
                    "Keep tabs awake"
                },
                0xe945,
                "Site",
                format!("Change whether inactive tabs from {host} can sleep."),
            ),
            row(
                8,
                if self.developer_site() {
                    "Turn off developer tools"
                } else {
                    "Turn on developer tools"
                },
                0xe943,
                "Site",
                "Change developer controls for this site.".into(),
            ),
        ];
        rows[6].enabled = self.private_folder.is_none();
        if self.private_folder.is_none() && profile == self.spaces.store {
            let mut access = row(
                10,
                "Extensions on this site…",
                0xea86,
                "Privacy",
                format!("Review extension access settings for {host}."),
            );
            access.enabled = !self.extensions.is_empty();
            rows.insert(6, access);
        }
        if self.preferences.dark && self.visual.on(visual_settings::Item::DarkenPages) {
            rows.push(row(
                9,
                "Site appearance…",
                0xe790,
                "Site",
                "Choose automatic, dark or original site colours.".into(),
            ));
        }
        match self.show_commands(x, y, &rows)? {
            Some(0) => copy_address(self.hwnd, &url)?,
            Some(1) => web
                .cast::<ICoreWebView2_16>()?
                .ShowPrintUI(COREWEBVIEW2_PRINT_DIALOG_KIND_SYSTEM)?,
            Some(2) => {
                let default = self.browser_options.get().zoom;
                let mut labels = vec![
                    "Zoom out".to_owned(),
                    format!("Reset to {default}%"),
                    "Zoom in".to_owned(),
                ];
                labels.extend(SITE_PRESETS.map(|p| format!("{p}%")));
                if let Some(i) = self.choose(
                    x,
                    y,
                    labels.iter().map(String::as_str),
                    &format!("{percent}%"),
                )? {
                    match i {
                        0 => self.step_zoom(-1)?,
                        1 => self.step_zoom(0)?,
                        2 => self.step_zoom(1)?,
                        _ => self.set_site_zoom(f64::from(SITE_PRESETS[i - 3]) / 100.0)?,
                    }
                }
            }
            Some(3) => {
                if let Some(tab) = self.current() {
                    tab.set_muted(!muted.as_bool())?;
                }
            }
            Some(4) => self.protection_menu(x, y)?,
            Some(5) => self.site_permissions(x, y)?,
            Some(9) if self.current_site_rule() == Some((profile, host.clone())) => {
                self.show_extension_access(x, y, Some(&host))?;
            }
            Some(8) => self.choose_site_dusk(x, y)?,
            Some(7) => self.developer_action(developer_mode::Command::ToggleSite)?,
            Some(6) if self.private_folder.is_some() => {}
            Some(6) if keep_awake => self.manage_sleep_exceptions()?,
            Some(6) => self.choose_sleep_scope(profile, Some(&host))?,
            _ => {}
        }
        Ok(())
    }
}
