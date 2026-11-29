//! Optional, data-only localization for the native Settings interface.
use crate::*;
use rusqlite::{params, Connection, OptionalExtension};
use serde::Deserialize;
use std::{
    collections::BTreeMap,
    io::{Cursor, Read},
};
use windows::Win32::UI::Shell::{Common::COMDLG_FILTERSPEC, *};

pub const SCHEMA: &str = "CREATE TABLE IF NOT EXISTS language_packs(locale TEXT PRIMARY KEY,name TEXT NOT NULL,revision INTEGER NOT NULL,archive BLOB NOT NULL);
CREATE TABLE IF NOT EXISTS interface_language(id INTEGER PRIMARY KEY CHECK(id=1),locale TEXT REFERENCES language_packs(locale));";
const LIMIT: u64 = 256 * 1024;

#[derive(Default, Deserialize)]
pub struct Pack {
    format: u32,
    locale: String,
    name: String,
    revision: u32,
    strings: BTreeMap<String, String>,
}
impl Pack {
    pub fn text<'a>(&'a self, english: &'a str) -> &'a str {
        self.strings.get(english).map_or(english, String::as_str)
    }
    pub fn name(&self) -> &str {
        if self.locale.is_empty() {
            "English (built in)"
        } else {
            &self.name
        }
    }
    pub fn current(db: &Connection) -> Self {
        let bytes = db.query_row("SELECT archive FROM language_packs JOIN interface_language USING(locale) WHERE id=1", [], |r| r.get::<_,Vec<u8>>(0)).optional();
        bytes
            .ok()
            .flatten()
            .and_then(|b| decode(&b).ok())
            .unwrap_or_default()
    }
}
fn plain(s: &str, max: usize) -> bool {
    !s.is_empty()
        && s.len() <= max
        && s.trim() == s
        && !s.chars().any(|c| {
            c.is_control() || matches!(c, '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}')
        })
}
fn decode(bytes: &[u8]) -> std::result::Result<Pack, &'static str> {
    if bytes.len() as u64 > LIMIT {
        return Err("The compressed pack exceeds 256 KiB.");
    }
    let mut zip = zip::ZipArchive::new(Cursor::new(bytes))
        .map_err(|_| "Choose a valid compressed language pack.")?;
    if zip.len() != 1 {
        return Err("The archive must contain one language.json file.");
    }
    let file = zip
        .by_name("language.json")
        .map_err(|_| "The archive is missing language.json.")?;
    if file.size() > LIMIT {
        return Err("The language catalog exceeds 256 KiB.");
    }
    let mut json = Vec::new();
    file.take(LIMIT + 1)
        .read_to_end(&mut json)
        .map_err(|_| "The language catalog could not be read.")?;
    if json.len() as u64 > LIMIT {
        return Err("The language catalog exceeds 256 KiB.");
    }
    let mut p: Pack = serde_json::from_slice(&json).map_err(|_| "Invalid language catalog.")?;
    p.locale.make_ascii_lowercase();
    let mut tag = p.locale.split('-');
    let primary = tag.next().unwrap_or("");
    if p.format != 1
        || p.revision == 0
        || !(2..=8).contains(&primary.len())
        || !primary.bytes().all(|b| b.is_ascii_alphabetic())
        || p.locale.len() > 48
        || !tag
            .all(|s| !s.is_empty() && s.len() <= 8 && s.bytes().all(|b| b.is_ascii_alphanumeric()))
        || !plain(&p.name, 80)
        || p.strings.is_empty()
        || p.strings.len() > 1500
        || !p
            .strings
            .iter()
            .all(|(k, v)| plain(k, 180) && plain(v, 300))
    {
        return Err("Unsupported catalog format or invalid interface text.");
    }
    Ok(p)
}
fn install(db: &mut Connection, bytes: &[u8]) -> std::result::Result<(), String> {
    let p = decode(bytes)?;
    let tx = db.transaction().map_err(|e| e.to_string())?;
    let written=tx.execute("INSERT INTO language_packs VALUES(?1,?2,?3,?4) ON CONFLICT(locale) DO UPDATE SET name=excluded.name, revision=excluded.revision, archive=excluded.archive WHERE excluded.revision>=language_packs.revision",params![p.locale,p.name,p.revision,bytes]).map_err(|e|e.to_string())?;
    if written == 0 {
        return Err("A newer version of this language pack is installed.".into());
    }
    tx.execute(
        "INSERT OR REPLACE INTO interface_language VALUES(1,?)",
        [p.locale],
    )
    .map_err(|e| e.to_string())?;
    tx.commit().map_err(|e| e.to_string())
}
impl App {
    pub(crate) unsafe fn verify_language_pack(&mut self) -> Result<()> {
        let Some(path) = std::env::var_os("AERIS_SMOKE_LANGUAGE_PACK") else {
            return Ok(());
        };
        let data = std::fs::read(path)?;
        install(&mut self.library, &data).map_err(|message| Error::new(E_FAIL, message))?;
        self.open_settings_page(Page::Spaces)?;
        let localized = self.language.text("Space colour") == "Space color";
        SetWindowTextW(self.settings_search.edit, w!("Space color"))?;
        self.settings_search.read(&self.language);
        let row =
            self.settings_search.hits.iter().position(|hit| {
                hit.page.controls()[hit.row] == setting_controls::Setting::SpaceColour
            });
        if let Some(i) = row {
            self.choose_setting_hit(i)?;
        }
        let hit = self
            .visible_settings()
            .get((self.settings_focus.saturating_sub(4000)) as usize)
            .copied();
        self.library
            .execute("DELETE FROM interface_language", [])
            .map_err(spaces::database_error)?;
        self.open_settings_page(Page::Spaces)?;
        let fallback = self.language.text("Space colour") == "Space colour";
        let passed = localized && fallback && hit == Some(setting_controls::Setting::SpaceColour);
        self.smoke_results["language_pack_import_search_select_fallback_pass"] = passed.into();
        if !passed {
            return Err(Error::new(
                E_FAIL,
                "Language pack search, focus or fallback failed",
            ));
        }
        Ok(())
    }

    pub(crate) unsafe fn choose_interface_language(&mut self, x: f32, y: f32) -> Result<()> {
        let packs = {
            let mut stmt = self
                .library
                .prepare("SELECT locale,name FROM language_packs ORDER BY name,locale")
                .map_err(spaces::database_error)?;
            let rows = stmt
                .query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))
                .map_err(spaces::database_error)?;
            rows.collect::<rusqlite::Result<Vec<_>>>()
                .map_err(spaces::database_error)?
        };
        let suffix = ["Install language pack…", "Remove current pack…"];
        let mut labels = vec!["English (built in)".to_string()];
        labels.extend(packs.iter().map(|(id, n)| format!("{n} ({id})")));
        let active = packs
            .iter()
            .position(|(id, _)| id == &self.language.locale)
            .map_or(0, |i| i + 1);
        labels.push(suffix[0].into());
        if active > 0 {
            labels.push(suffix[1].into());
        }
        let Some(i) = self.choose(x, y, labels.iter().map(String::as_str), &labels[active])? else {
            return Ok(());
        };
        if i == 0 {
            self.library
                .execute("DELETE FROM interface_language", [])
                .map_err(spaces::database_error)?;
        } else if i <= packs.len() {
            self.library
                .execute(
                    "INSERT OR REPLACE INTO interface_language VALUES(1,?)",
                    [&packs[i - 1].0],
                )
                .map_err(spaces::database_error)?;
        } else if i == packs.len() + 1 {
            let dialog: IFileOpenDialog =
                CoCreateInstance(&FileOpenDialog, None, CLSCTX_INPROC_SERVER)?;
            dialog.SetTitle(w!("Install Settings language pack"))?;
            dialog.SetFileTypes(&[COMDLG_FILTERSPEC {
                pszName: w!("Silune language pack"),
                pszSpec: w!("*.aerislang"),
            }])?;
            match dialog.Show(Some(self.hwnd)) {
                Err(e) if e.code() == HRESULT::from_win32(ERROR_CANCELLED.0) => return Ok(()),
                result => result?,
            }
            let ptr = dialog.GetResult()?.GetDisplayName(SIGDN_FILESYSPATH)?;
            let path = ptr.to_string();
            CoTaskMemFree(Some(ptr.0.cast()));
            let result = std::fs::File::open(path?)
                .and_then(|file| {
                    let mut data = Vec::new();
                    file.take(LIMIT + 1).read_to_end(&mut data)?;
                    Ok(data)
                })
                .map_err(|e| e.to_string())
                .and_then(|data| install(&mut self.library, &data));
            if let Err(message) = result {
                MessageBoxW(
                    Some(self.hwnd),
                    PCWSTR(wide(&message).as_ptr()),
                    w!("Language pack"),
                    MB_OK | MB_ICONINFORMATION,
                );
                return Ok(());
            }
        } else {
            let tx = self.library.transaction().map_err(spaces::database_error)?;
            tx.execute(
                "DELETE FROM interface_language WHERE locale=?",
                [&self.language.locale],
            )
            .map_err(spaces::database_error)?;
            tx.execute(
                "DELETE FROM language_packs WHERE locale=?",
                [&self.language.locale],
            )
            .map_err(spaces::database_error)?;
            tx.commit().map_err(spaces::database_error)?;
        }
        self.language = Pack::current(&self.library);
        self.settings_search.clear();
        self.invalidate();
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;
    fn archive(revision: u32, translation: &str) -> Vec<u8> {
        let mut zip = zip::ZipWriter::new(Cursor::new(Vec::new()));
        zip.start_file("language.json", zip::write::SimpleFileOptions::default())
            .unwrap();
        let catalog = serde_json::json!({"format":1,"locale":"en-US","name":"English (United States)","revision":revision,"strings":{"Space colour":translation}});
        zip.write_all(catalog.to_string().as_bytes()).unwrap();
        zip.finish().unwrap().into_inner()
    }
    #[test]
    fn imported_pack_persists_upgrades_and_falls_back() {
        let mut db = Connection::open_in_memory().unwrap();
        db.execute_batch(SCHEMA).unwrap();
        assert_eq!(Pack::current(&db).text("Space colour"), "Space colour");
        install(&mut db, &archive(1, "Space color")).unwrap();
        let selected = Pack::current(&db);
        assert_eq!(selected.text("Space colour"), "Space color");
        assert_eq!(selected.text("New setting"), "New setting");
        install(&mut db, &archive(2, "Space accent color")).unwrap();
        assert!(install(&mut db, &archive(1, "Space color")).is_err());
        assert!(install(&mut db, &archive(3, "Invalid\nlabel")).is_err());
        assert!(install(&mut db, &[0; 128]).is_err());
        assert_eq!(
            Pack::current(&db).text("Space colour"),
            "Space accent color"
        );
        db.execute("UPDATE language_packs SET archive=X'0102'", [])
            .unwrap();
        assert_eq!(Pack::current(&db).text("Space colour"), "Space colour");
    }
}
