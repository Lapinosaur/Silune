//! Interchange with Search's version-one JSON Spaces files.
use crate::*;
use rusqlite::{params, Connection, OptionalExtension};
use serde_json::{json, Value};
use std::collections::BTreeMap;
use std::io::{Read, Write};
use std::path::Path;
use windows::Win32::UI::Shell::{Common::COMDLG_FILTERSPEC, *};

type Exchange<T> = std::result::Result<T, Box<dyn std::error::Error>>;
pub(crate) const SCHEMA: &str =
    "CREATE TABLE IF NOT EXISTS space_exchange(space INTEGER PRIMARY KEY, extras TEXT NOT NULL);
CREATE TABLE IF NOT EXISTS pin_exchange(pin INTEGER PRIMARY KEY, attributes TEXT NOT NULL);
CREATE TABLE IF NOT EXISTS space_positions(space INTEGER PRIMARY KEY, position INTEGER NOT NULL);
CREATE VIEW IF NOT EXISTS ordered_spaces AS
    SELECT s.*, COALESCE(p.position, 9223372036854775807) AS position
    FROM spaces s LEFT JOIN space_positions p ON p.space=s.id;
CREATE TRIGGER IF NOT EXISTS forget_space_position AFTER DELETE ON spaces BEGIN
    DELETE FROM space_positions WHERE space=OLD.id;
END;";
const MAX_BYTES: u64 = 16 * 1024 * 1024;

fn list<'a>(object: &'a Value, key: &str) -> Exchange<&'a [Value]> {
    object[key]
        .as_array()
        .map(Vec::as_slice)
        .ok_or_else(|| format!("Missing or invalid list: {key}.").into())
}
fn text<'a>(object: &'a Value, key: &str) -> Exchange<&'a str> {
    object[key]
        .as_str()
        .ok_or_else(|| format!("Missing or invalid text: {key}.").into())
}
fn web_url(item: &Value) -> Exchange<&str> {
    let url = text(item, "url")?;
    if !navigation::allowed(url) || url == "about:blank" {
        return Err("This file contains an address that the Windows browser cannot open.".into());
    }
    Ok(url)
}

fn import(db: &mut Connection, current: i64, data: &[u8], path: &Path) -> Exchange<(usize, bool)> {
    let mut bundle: Value = serde_json::from_slice(data)?;
    let arc = bundle.get("sidebar").is_some();
    let mut names = std::collections::HashMap::new();
    if arc {
        names = crate::arc_import::profile_names(path);
        bundle = crate::arc_import::convert(&bundle)
            .ok_or("The Arc sidebar contains no importable Spaces.")?;
    }
    if bundle["format"] != "search-spaces" || bundle["version"] != 1 {
        return Err("Choose a Search Spaces version 1 or Arc StorableSidebar JSON file.".into());
    }
    let profiles = list(&bundle, "profiles")?;
    let tx = db.transaction()?;
    tx.execute_batch(SCHEMA)?;
    let mut imported = 0;
    for (index, profile) in profiles.iter().enumerate() {
        let folder = text(profile, "name")?;
        let name = names.get(folder).map(String::as_str).unwrap_or(folder);
        let use_current = if arc { folder == "Default" } else { index == 0 };
        let pid = if use_current {
            current
        } else if let Some(id) = tx
            .query_row(
                "SELECT id FROM profiles WHERE name = ?1 COLLATE NOCASE AND id <> ?2 ORDER BY id LIMIT 1",
                params![name, current],
                |r| r.get(0),
            )
            .optional()?
        {
            id
        } else {
            tx.execute("INSERT INTO profiles(name) VALUES(?)", [name])?;
            tx.last_insert_rowid()
        };
        let shared = list(profile, "everySpace")?;
        let spaces = list(profile, "spaces")?;
        if !shared.is_empty() && spaces.is_empty() {
            return Err("A profile with shared pins needs a space to receive them.".into());
        }
        for space in spaces {
            let name = text(space, "name")?;
            let pins = list(space, "pins")?;
            let tabs = list(space, "tabs")?;
            if pins.len() + shared.len() + tabs.len() > 32 {
                return Err(format!(
                    "“{name}” has more than 32 tabs and pins. The import was cancelled."
                )
                .into());
            }
            let mut groups = BTreeMap::new();
            for group in list(space, "groups")? {
                groups.insert(text(group, "id")?, text(group, "name")?);
            }
            let colour = space["colour"].as_i64().unwrap_or(0);
            tx.execute(
                "INSERT INTO spaces(profile,name) VALUES(?,?)",
                params![pid, name],
            )?;
            let sid = tx.last_insert_rowid();
            tx.execute(
                "INSERT INTO space_colours(space,colour) VALUES(?,?)",
                [sid, colour],
            )?;
            let extras = json!({"icon":space["icon"],"gradient":space["gradient"],"folders":list(space,"folders")?,"colour":colour});
            tx.execute(
                "INSERT INTO space_exchange VALUES(?,?)",
                params![sid, extras.to_string()],
            )?;
            let mut deck = Vec::new();
            for (pin, is_shared) in shared
                .iter()
                .map(|p| (p, true))
                .chain(pins.iter().map(|p| (p, false)))
            {
                let url = web_url(pin)?;
                let title = text(pin, "title")?;
                let inherited:Option<i64>=tx.query_row("SELECT p.id FROM pins p JOIN pin_exchange e ON e.pin=p.id WHERE p.space=? AND p.home=? AND json_extract(e.attributes,'$.profileCopy')=1 LIMIT 1",params![sid,url],|r|r.get(0)).optional()?;
                let id = if let Some(pin) = inherited {
                    pin
                } else {
                    tx.execute(
                        "INSERT INTO pins(space,home) VALUES(?,?)",
                        params![sid, url],
                    )?;
                    tx.last_insert_rowid()
                };
                let attributes = json!({"listed":pin["listed"].as_bool().unwrap_or_default(),"folder":pin["folder"],"shared":is_shared||inherited.is_some(),"title":title});
                tx.execute(
                    "INSERT OR REPLACE INTO pin_exchange VALUES(?,?)",
                    params![id, attributes.to_string()],
                )?;
                deck.push(json!({"url":url,"title":title,"pinned":true,"pin_id":id}));
            }
            let active = if tabs.is_empty() { 0 } else { deck.len() };
            for tab in tabs {
                let group = tab["group"].as_str().and_then(|id| groups.get(id));
                deck.push(json!({"url":web_url(tab)?,"title":text(tab,"title")?,"group":group}));
            }
            tx.execute(
                "UPDATE spaces SET deck=? WHERE id=?",
                params![json!({"tabs":deck,"active":active}).to_string(), sid],
            )?;
            imported += 1;
        }
    }
    if imported == 0 {
        return Err("The file contains no spaces.".into());
    }
    tx.commit()?;
    Ok((imported, arc))
}

fn preset_gradient(colour: i64) -> Value {
    let preset = usize::try_from(colour)
        .ok()
        .and_then(|index| index.checked_sub(spaces::COLOURS.len()))
        .and_then(|index| spaces::GRADIENTS.get(index));
    let Some((name, samples)) = preset else {
        return Value::Null;
    };
    let mut colours = vec![format!("#{:06X}", samples[0])];
    if *name == "Dusk" {
        colours.push("#CE7CC8".into());
    }
    colours.push(format!("#{:06X}", samples[samples.len() - 1]));
    json!({"colours":colours,"angle":135,"grain":false})
}

fn export(db: &Connection, slot: i64) -> Exchange<Value> {
    let mut slots = closed_window::open_slots(db);
    slots.sort_unstable_by_key(|id| (*id != slot, *id));
    let tx = db.unchecked_transaction()?;
    tx.execute_batch(SCHEMA)?;
    let mut live = BTreeMap::new();
    for &id in &slots {
        let state: Option<String> = tx
            .query_row("SELECT state FROM session WHERE id=?", [id], |r| r.get(0))
            .optional()?;
        if let Some(state) = state {
            let state: Value = serde_json::from_str(&state)?;
            if let Some(space) = state["space"].as_i64().filter(|_| state["tabs"].is_array()) {
                live.entry(space).or_insert(state);
            }
        }
    }
    for id in slots {
        let mut stmt = tx.prepare("SELECT space,deck FROM window_decks WHERE window=?")?;
        let mut rows = stmt.query([id])?;
        while let Some(row) = rows.next()? {
            if let std::collections::btree_map::Entry::Vacant(entry) = live.entry(row.get(0)?) {
                entry.insert(serde_json::from_str(&row.get::<_, String>(1)?)?);
            }
        }
    }
    let exported: String =
        tx.query_row("SELECT strftime('%Y-%m-%dT%H:%M:%SZ','now')", [], |r| {
            r.get(0)
        })?;
    let mut profiles = Vec::new();
    {
        let mut ps = tx.prepare("SELECT id,name FROM ordered_profiles ORDER BY position,id")?;
        let mut profile_rows = ps.query([])?;
        while let Some(row) = profile_rows.next()? {
            let pid: i64 = row.get(0)?;
            let name: String = row.get(1)?;
            let mut spaces = Vec::new();
            let mut shared_candidates = Vec::new();
            let mut stmt=tx.prepare("SELECT s.id,s.name,COALESCE(w.deck,s.deck,'{}'),COALESCE(c.colour,0),COALESCE(e.extras,'{}')
                FROM ordered_spaces s LEFT JOIN window_decks w ON w.space=s.id AND w.window=? AND w.window<>1
                LEFT JOIN space_colours c ON c.space=s.id LEFT JOIN space_exchange e ON e.space=s.id WHERE s.profile=? ORDER BY s.position,s.id")?;
            let mut rows = stmt.query([slot, pid])?;
            while let Some(row) = rows.next()? {
                let sid: i64 = row.get(0)?;
                let deck: Value = match live.remove(&sid) {
                    Some(deck) => deck,
                    None => serde_json::from_str(&row.get::<_, String>(2)?)?,
                };
                let colour: i64 = row.get(3)?;
                let extras: Value = serde_json::from_str(&row.get::<_, String>(4)?)?;
                let entries = deck["tabs"]
                    .as_array()
                    .map(Vec::as_slice)
                    .unwrap_or_default();
                let mut pins = Vec::new();
                let mut shared = Vec::new();
                let mut def=tx.prepare("SELECT p.id,p.home,COALESCE(e.attributes,'{}') FROM pins p LEFT JOIN pin_exchange e ON e.pin=p.id WHERE p.space=? ORDER BY p.id")?;
                let mut pr = def.query([sid])?;
                while let Some(p) = pr.next()? {
                    let id: i64 = p.get(0)?;
                    let url: String = p.get(1)?;
                    if !navigation::allowed(&url) || url == "about:blank" {
                        continue;
                    }
                    let attr: Value = serde_json::from_str(&p.get::<_, String>(2)?)?;
                    let tab = entries.iter().find(|t| t["pin_id"] == id);
                    let title = tab
                        .filter(|t| t["named"] == true)
                        .and_then(|t| t["title"].as_str())
                        .or_else(|| attr["title"].as_str())
                        .or_else(|| tab.and_then(|t| t["title"].as_str()))
                        .unwrap_or(&url);
                    let pin = json!({"title":title,"url":url,"listed":attr["listed"].as_bool().unwrap_or(false),"folder":attr["folder"]});
                    if attr["shared"] == true {
                        shared.push(pin)
                    } else {
                        pins.push(pin)
                    }
                }
                let mut groups = Vec::new();
                let mut tabs = Vec::new();
                for t in entries {
                    let Some(url) = t["url"]
                        .as_str()
                        .filter(|u| navigation::allowed(u) && *u != "about:blank")
                    else {
                        continue;
                    };
                    if t["pinned"] == true {
                        continue;
                    }
                    let group = t["group"].as_str().map(|name| {
                        let existing = groups.iter().position(|g: &Value| g["name"] == name);
                        let n = existing.unwrap_or(groups.len());
                        let id = format!("00000000-0000-4000-8000-{n:012x}");
                        if existing.is_none() {
                            groups.push(json!({"id":id,"name":name}));
                        }
                        id
                    });
                    tabs.push(
                        json!({"title":t["title"].as_str().unwrap_or(url),"url":url,"group":group}),
                    );
                }
                let gradient = if extras["colour"] == colour && !extras["gradient"].is_null() {
                    extras["gradient"].clone()
                } else {
                    preset_gradient(colour)
                };
                spaces.push(json!({"name":row.get::<_,String>(1)?,"colour":colour,"icon":extras["icon"],"gradient":gradient,
                    "folders":extras["folders"].as_array().cloned().unwrap_or_default(),"pins":pins,"tabs":tabs,"groups":groups}));
                shared_candidates.push(shared);
            }
            if spaces.is_empty() {
                continue;
            }
            let common = shared_candidates
                .first()
                .cloned()
                .unwrap_or_default()
                .into_iter()
                .filter(|p| {
                    shared_candidates
                        .iter()
                        .all(|pins| pins.iter().any(|pin| pin["url"] == p["url"]))
                })
                .collect::<Vec<_>>();
            for (space, candidates) in spaces.iter_mut().zip(shared_candidates) {
                space["pins"].as_array_mut().unwrap().extend(
                    candidates
                        .into_iter()
                        .filter(|p| !common.iter().any(|pin| pin["url"] == p["url"])),
                );
            }
            profiles.push(json!({"name":name,"spaces":spaces,"everySpace":common}));
        }
    }
    tx.commit()?;
    Ok(json!({"format":"search-spaces","version":1,"exported":exported,"profiles":profiles}))
}

fn save(path: &Path, data: &[u8]) -> Exchange<()> {
    let time = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)?
        .as_nanos();
    let temp = path.with_file_name(format!(".aeris-spaces-{}-{time}.tmp", std::process::id()));
    let mut file = std::fs::OpenOptions::new()
        .create_new(true)
        .write(true)
        .open(&temp)?;
    let result = (|| -> std::io::Result<()> {
        file.write_all(data)?;
        file.sync_all()?;
        drop(file);
        std::fs::rename(&temp, path)
    })();
    if result.is_err() {
        let _ = std::fs::remove_file(&temp);
    }
    Ok(result?)
}

impl App {
    pub(crate) unsafe fn exchange_spaces(&mut self, saving: bool, html: bool) -> Result<()> {
        let dialog: IFileDialog = if saving {
            let d: IFileSaveDialog = CoCreateInstance(&FileSaveDialog, None, CLSCTX_INPROC_SERVER)?;
            d.SetFileName(if html {
                w!("Search Spaces.html")
            } else {
                w!("Search Spaces.json")
            })?;
            d.cast()?
        } else {
            let d: IFileOpenDialog = CoCreateInstance(&FileOpenDialog, None, CLSCTX_INPROC_SERVER)?;
            if !html {
                if let Some(file) = std::env::var_os("LOCALAPPDATA")
                    .and_then(|p| crate::arc_import::installed_sidebar(Path::new(&p)))
                {
                    if let Some(parent) = file.parent() {
                        if let Ok(folder) = SHCreateItemFromParsingName::<_, _, IShellItem>(
                            PCWSTR(wide(&parent.to_string_lossy()).as_ptr()),
                            None,
                        ) {
                            d.SetFolder(&folder)?;
                            d.SetFileName(w!("StorableSidebar.json"))?;
                        }
                    }
                }
            }
            d.cast()?
        };
        dialog.SetTitle(if saving {
            w!("Export spaces")
        } else if html {
            w!("Import bookmarks")
        } else {
            w!("Import Search spaces or Arc sidebar")
        })?;
        dialog.SetFileTypes(&[COMDLG_FILTERSPEC {
            pszName: if html {
                w!("Bookmarks HTML")
            } else {
                w!("Spaces JSON")
            },
            pszSpec: if html {
                w!("*.html;*.htm")
            } else {
                w!("*.json")
            },
        }])?;
        dialog.SetDefaultExtension(if html { w!("html") } else { w!("json") })?;
        match dialog.Show(Some(self.hwnd)) {
            Err(e) if e.code() == HRESULT::from_win32(ERROR_CANCELLED.0) => return Ok(()),
            other => other?,
        }
        let allocated = dialog.GetResult()?.GetDisplayName(SIGDN_FILESYSPATH)?;
        let path = allocated.to_string();
        CoTaskMemFree(Some(allocated.0.cast()));
        let path = PathBuf::from(path?);
        let result = (|| -> Exchange<String> {
            if saving {
                self.save_session()?;
                let bundle = export(&self.library, self.window_slot)?;
                let data = if html {
                    bookmarks_html::export(&self.library, self.spaces.profile, &bundle)?
                        .into_bytes()
                } else {
                    serde_json::to_vec_pretty(&bundle)?
                };
                save(&path, &data)?;
                Ok("Spaces exported.".into())
            } else {
                let mut data = Vec::new();
                std::fs::File::open(&path)?
                    .take(MAX_BYTES + 1)
                    .read_to_end(&mut data)?;
                if data.len() as u64 > MAX_BYTES {
                    return Err("The Spaces file exceeds 16 MB.".into());
                }
                if html {
                    let summary = wide(&bookmarks_html::preview(&data, &self.spaces.profile_name)?);
                    if MessageBoxW(
                        Some(self.hwnd),
                        PCWSTR(summary.as_ptr()),
                        w!("Import bookmarks"),
                        MB_YESNO | MB_DEFBUTTON2 | MB_ICONQUESTION,
                    ) != IDYES
                    {
                        return Ok("Import canceled.".to_owned());
                    }
                    let count =
                        bookmarks_html::import(&mut self.library, self.spaces.profile, &data)?;
                    self.load_chrome_bookmarks()?;
                    self.layout();
                    return Ok(format!("Imported {count} bookmarks."));
                }
                let (count, arc) = import(&mut self.library, self.spaces.profile, &data, &path)?;
                self.workspace.shelves.load(&self.library)?;
                if arc {
                    self.reveal_settings_control(
                        Page::Spaces,
                        setting_controls::Setting::Workspace(workspace_settings::Item::ArcSetup),
                    )?;
                }
                Ok(format!("Imported {count} spaces."))
            }
        })();
        self.status = result.map_err(|e| Error::new(E_FAIL, e.to_string()))?;
        self.invalidate();
        Ok(())
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn round_trip_keeps_profiles_shared_pins_nested_folders_groups_and_tab_order() {
        let mut db = library::open(true).unwrap();
        let pin = json!({"title":"Calendar","url":"https://calendar.example/","listed":false});
        let folders = json!([{"id":"f","name":"Research"},{"id":"f2","parent":"f","name":"Inner",
            "feed":"https://news.example/feed","items":[{"title":"News & more","url":"https://news.example/post"}]}]);
        let gradient = json!({"colours":["#101010","#ABCDEF"],"angle":45.,"grain":true});
        let first = json!({"name":"Lab","colour":2,"icon":"briefcase","gradient":gradient,"pins":[{"title":"Manual","url":"https://manual.example/","listed":true,"folder":"f2"}],"folders":folders,
            "tabs":[{"title":"One","url":"https://one.example/","group":"g"},{"title":"Two","url":"https://two.example/"}],
            "groups":[{"id":"g","name":"Reading"}]});
        let second =
            json!({"name":"Office","colour":0,"pins":[],"folders":[],"groups":[],"tabs":[]});
        let input = json!({"format":"search-spaces","version":1,"exported":"2026-01-01T00:00:00Z","profiles":[
            {"name":"Personal","everySpace":[],"spaces":[second.clone()]},
            {"name":"Club","everySpace":[pin],"spaces":[first,second]}]});
        assert_eq!(
            import(
                &mut db,
                1,
                &serde_json::to_vec(&input).unwrap(),
                Path::new("spaces.json")
            )
            .unwrap(),
            (3, false)
        );
        let bundle = export(&db, 1).unwrap();
        assert_eq!(bundle["format"], "search-spaces");
        assert!(bundle["exported"].as_str().unwrap().ends_with('Z'));
        let club = &bundle["profiles"][1];
        assert_eq!(club["name"], "Club");
        assert_eq!(club["everySpace"][0]["url"], pin["url"]);
        let s = &club["spaces"][0];
        assert_eq!(s["gradient"], gradient);
        assert_eq!(s["icon"], "briefcase");
        assert_eq!(s["folders"], folders);
        assert_eq!(s["pins"][0]["listed"], true);
        assert_eq!(s["pins"][0]["folder"], "f2");
        assert_eq!(s["tabs"][0]["group"], s["groups"][0]["id"]);
        assert_eq!(s["groups"][0]["name"], "Reading");
        assert_eq!(s["tabs"][1]["title"], "Two");
        let html = bookmarks_html::spaces(&bundle);
        let nested = html
            .split_once("<H3>Inner</H3>")
            .unwrap()
            .1
            .split_once("</DL>")
            .unwrap()
            .0;
        assert!(nested.contains("https://news.example/post\">News &amp; more</A>"));
        let mut again = library::open(true).unwrap();
        import(
            &mut again,
            1,
            &serde_json::to_vec(&bundle).unwrap(),
            Path::new("spaces.json"),
        )
        .unwrap();
    }

    #[test]
    fn export_uses_live_and_parked_decks_from_open_windows_and_serializes_preset_stops() {
        use std::os::windows::fs::OpenOptionsExt;
        let root = std::env::temp_dir().join(format!(
            "silune-export-{}-{}",
            std::process::id(),
            closed_window::stamp()
        ));
        let webview = root.join("WebView2");
        std::fs::create_dir_all(&webview).unwrap();
        let path = root.join("library.sqlite");
        let memory = library::open(true).unwrap();
        memory
            .execute("VACUUM INTO ?", [path.to_str().unwrap()])
            .unwrap();
        let db = Connection::open(&path).unwrap();
        let lock = std::fs::OpenOptions::new()
            .create_new(true)
            .write(true)
            .share_mode(0)
            .open(webview.join("window-2.lock"))
            .unwrap();
        let deck = |url: &str| json!({"tabs":[{"url":url}]}).to_string();
        db.execute(
            "UPDATE spaces SET deck=? WHERE id=1",
            [deck("https://stored.example/")],
        )
        .unwrap();
        db.execute("INSERT INTO spaces VALUES(2,1,'Work',NULL)", [])
            .unwrap();
        db.execute(
            "INSERT OR REPLACE INTO space_colours VALUES(2,?)",
            [spaces::COLOURS.len() as i64 + 3],
        )
        .unwrap();
        db.execute(
            "INSERT INTO window_decks VALUES(2,1,?)",
            [deck("https://parked.example/")],
        )
        .unwrap();
        let live = json!({"space":2,"tabs":[{"url":"https://live.example/"}]});
        db.execute(
            "INSERT OR REPLACE INTO session VALUES(2,?)",
            [live.to_string()],
        )
        .unwrap();
        let bundle = export(&db, 1).unwrap();
        let spaces = &bundle["profiles"][0]["spaces"];
        assert_eq!(spaces[0]["tabs"][0]["url"], "https://parked.example/");
        assert_eq!(spaces[1]["tabs"][0]["url"], "https://live.example/");
        assert_eq!(
            spaces[1]["gradient"],
            json!({"colours":["#8696F5","#CE7CC8","#E0843E"],"angle":135,"grain":false})
        );
        drop(lock);
        let closed = export(&db, 1).unwrap();
        assert_eq!(
            closed["profiles"][0]["spaces"][0]["tabs"][0]["url"],
            "https://stored.example/"
        );
        drop(db);
        std::fs::remove_file(path).unwrap();
        std::fs::remove_file(webview.join("window-2.lock")).unwrap();
        std::fs::remove_dir(webview).unwrap();
        std::fs::remove_dir(root).unwrap();
    }

    #[test]
    fn a_bad_address_or_oversized_space_rolls_back_the_whole_bundle() {
        let mut db = library::open(true).unwrap();
        let shape = json!({"name":"Valid","colour":0,"pins":[],"folders":[],"groups":[],"tabs":[]});
        for tabs in [
            json!([{"title":"Invalid","url":"javascript:void(0)"}]),
            json!(vec![
                json!({"title":"Tab","url":"https://example.org/"});
                33
            ]),
        ] {
            let mut bad = shape.clone();
            bad["tabs"] = tabs;
            let bundle = json!({"format":"search-spaces","version":1,"profiles":[{"name":"P","everySpace":[],"spaces":[shape,bad]}]});
            assert!(import(
                &mut db,
                1,
                &serde_json::to_vec(&bundle).unwrap(),
                Path::new("spaces.json")
            )
            .is_err());
            let count: i64 = db
                .query_row("SELECT COUNT(*) FROM spaces", [], |r| r.get(0))
                .unwrap();
            assert_eq!(count, 1);
        }
    }
}
