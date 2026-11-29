use crate::*;
use rusqlite::params;
use std::collections::BTreeMap;
use std::io::Read;
use webview2_com::DOMContentLoadedEventHandler;
use windows::Win32::UI::Shell::{Common::COMDLG_FILTERSPEC, *};

type Styles = BTreeMap<(i64, String), String>;
pub type Rules = Rc<RefCell<Styles>>;

pub(super) fn host(url: &str) -> Option<String> {
    let value = shield::host(url)?;
    Some(value.strip_prefix("www.").unwrap_or(&value).to_owned())
}

unsafe fn apply(web: &ICoreWebView2, profile: i64, rules: &Rules) -> Result<()> {
    let Some(host) = shield::host(&browser::take_string(|p| web.Source(p))?) else {
        return Ok(());
    };
    let rules = rules.borrow();
    let css = rules
        .get(&(profile, host.clone()))
        .or_else(|| rules.get(&(profile, host.strip_prefix("www.")?.to_owned())))
        .map(String::as_str)
        .unwrap_or("");
    let js = format!(
        "(()=>{{const SILUNE_SITE_HOST={};const SILUNE_SITE_CSS={};\n{}\n}})()",
        serde_json::json!(host),
        serde_json::json!(css),
        include_str!("../target/web/site-style.js"),
    );
    web.ExecuteScript(PCWSTR(wide(&js).as_ptr()), None)
}
pub unsafe fn attach(web: &ICoreWebView2, profile: i64, rules: Rules) -> Result<()> {
    let mut token = 0;
    web.cast::<ICoreWebView2_2>()?.add_DOMContentLoaded(
        &DOMContentLoadedEventHandler::create(Box::new(move |web, _| {
            if let Some(web) = web {
                apply(&web, profile, &rules)?;
            }
            Ok(())
        })),
        &mut token,
    )
}
impl App {
    pub(super) fn style_target(&self) -> Result<Option<(i64, String)>> {
        let Some(tab) = self.current() else {
            return Ok(None);
        };
        let Some(original) = shield::host(&tab.url) else {
            return Ok(None);
        };
        let exists = self
            .library
            .query_row(
                "SELECT EXISTS(SELECT 1 FROM site_styles WHERE profile=? AND host=?)",
                params![tab.profile, original],
                |r| r.get::<_, bool>(0),
            )
            .map_err(spaces::database_error)?;
        Ok(Some((
            tab.profile,
            if exists {
                original
            } else {
                host(&tab.url).unwrap_or(original)
            },
        )))
    }
    pub(crate) unsafe fn sync_site_styles(&self) -> Result<()> {
        let (db, origin_profile) = self
            .private_home
            .as_ref()
            .map(|(db, id)| (db, Some(*id)))
            .unwrap_or((&self.library, None));
        let mut stmt = db
            .prepare("SELECT profile,host,css FROM site_styles WHERE enabled=1 AND (?1 IS NULL OR profile=?1)")
            .map_err(spaces::database_error)?;
        let next = stmt
            .query_map([origin_profile], |r| {
                Ok((
                    (
                        if origin_profile.is_some() {
                            self.spaces.profile
                        } else {
                            r.get(0)?
                        },
                        r.get(1)?,
                    ),
                    r.get(2)?,
                ))
            })
            .map_err(spaces::database_error)?
            .collect::<rusqlite::Result<Styles>>()
            .map_err(spaces::database_error)?;
        if *self.site_styles.borrow() != next {
            *self.site_styles.borrow_mut() = next;
            for t in self.pages() {
                if let Some(web) = &t.web {
                    apply(web, t.profile, &self.site_styles)?;
                }
            }
        }
        Ok(())
    }
    unsafe fn manage_saved_styles(&self, x: f32, y: f32) -> Result<()> {
        let profile = self.spaces.profile;
        let mut stmt = self
            .library
            .prepare("SELECT host FROM site_styles WHERE profile=? ORDER BY host COLLATE NOCASE")
            .map_err(spaces::database_error)?;
        let sites = stmt
            .query_map([profile], |row| row.get::<_, String>(0))
            .map_err(spaces::database_error)?
            .collect::<rusqlite::Result<Vec<_>>>()
            .map_err(spaces::database_error)?;
        if sites.is_empty() {
            let mut item = components::MenuItem::new("No saved site styles");
            item.enabled = false;
            self.choose_items(x, y, std::iter::once(item))?;
            return Ok(());
        }
        if let Some(i) = self.choose(x, y, sites.iter().map(String::as_str), "")? {
            if self
                .choose(x, y, std::iter::once("Remove style"), "")?
                .is_some()
            {
                self.library
                    .execute(
                        "DELETE FROM site_styles WHERE profile=? AND host=?",
                        params![profile, sites[i]],
                    )
                    .map_err(spaces::database_error)?;
                self.sync_site_styles()?;
            }
        }
        Ok(())
    }
    pub(crate) unsafe fn manage_site_style(&mut self, x: f32, y: f32) -> Result<()> {
        if self.private_folder.is_some() {
            return Ok(());
        }
        let Some((profile, host)) = self.style_target()? else {
            return self.manage_saved_styles(x, y);
        };
        let saved = self.library.query_row(
            "SELECT enabled FROM site_styles WHERE profile=? AND host=?",
            params![profile, host],
            |r| r.get::<_, bool>(0),
        );
        let enabled = match saved {
            Ok(v) => Some(v),
            Err(rusqlite::Error::QueryReturnedNoRows) => None,
            Err(e) => return Err(spaces::database_error(e)),
        };
        let items = [
            "Choose CSS file…",
            if enabled == Some(true) {
                "Disable style"
            } else {
                "Enable style"
            },
            "Remove style",
            "Edit site style…",
            "Saved sites…",
        ];
        let Some(i) = self.choose_items(
            x,
            y,
            items
                .iter()
                .enumerate()
                .map(|(i, label)| components::MenuItem {
                    label,
                    enabled: i == 0 || i >= 3 || enabled.is_some(),
                    checked: false,
                }),
        )?
        else {
            return Ok(());
        };
        match i {
            3 => return self.edit_site_style(),
            4 => return self.manage_saved_styles(x, y),
            0 => {
                let picker: IFileOpenDialog =
                    CoCreateInstance(&FileOpenDialog, None, CLSCTX_INPROC_SERVER)?;
                picker.SetTitle(PCWSTR(wide(&format!("Choose a style for {host}")).as_ptr()))?;
                picker
                    .SetOptions(picker.GetOptions()? | FOS_FORCEFILESYSTEM | FOS_FILEMUSTEXIST)?;
                picker.SetFileTypes(&[COMDLG_FILTERSPEC {
                    pszName: w!("CSS stylesheets"),
                    pszSpec: w!("*.css"),
                }])?;
                match picker.Show(Some(self.hwnd)) {
                    Err(e) if e.code() == HRESULT::from_win32(ERROR_CANCELLED.0) => return Ok(()),
                    result => result?,
                }
                let path = webview2_com::take_pwstr(
                    picker.GetResult()?.GetDisplayName(SIGDN_FILESYSPATH)?,
                );
                let mut css = String::new();
                std::fs::File::open(path)
                    .and_then(|f| f.take(256 * 1024 + 1).read_to_string(&mut css))
                    .map_err(|e| Error::new(E_FAIL, e.to_string()))?;
                if css.len() > 256 * 1024 {
                    return Err(Error::new(
                        E_FAIL,
                        "Choose a CSS file smaller than 256 KiB.",
                    ));
                }
                self.library.execute(
                    "INSERT OR REPLACE INTO site_styles VALUES(?,?,?,1)",
                    params![profile, host, css.trim_start_matches('\u{feff}')],
                )
            }
            1 => self.library.execute(
                "UPDATE site_styles SET enabled=NOT enabled WHERE profile=? AND host=?",
                params![profile, host],
            ),
            _ => self.library.execute(
                "DELETE FROM site_styles WHERE profile=? AND host=?",
                params![profile, host],
            ),
        }
        .map_err(spaces::database_error)?;
        self.sync_site_styles()?;
        self.invalidate();
        Ok(())
    }
}
