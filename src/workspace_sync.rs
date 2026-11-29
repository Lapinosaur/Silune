use super::folder_sync::{valid_url, SyncResult};
use crate::*;
use rusqlite::{params, Connection, OptionalExtension};
use serde_json::json;
use std::collections::BTreeMap;

type Records = BTreeMap<String, String>;
const PROFILE: &str = "CASE WHEN p.id=1 THEN '@' ELSE 'p:'||p.name END";
const SETTINGS: &[&str] = &[
    "sidebar.roomy",
    "tabs.highContrast",
    "bookmarks.bar",
    "bookmarks.iconsOnly",
    "bookmarks.side",
    "tabs.pinCounts",
    "sidebar.foldButton",
    "sidebar.slides",
    "sidebar.narrowIcons",
    "sidebar.doorsUp",
    "loading.line",
];

fn text_ok(v: &str, limit: usize) -> bool {
    !v.is_empty() && v.len() <= limit && !v.chars().any(char::is_control)
}
fn parse(key: &str) -> Option<Vec<String>> {
    serde_json::from_str(key).ok()
}
fn valid_home_path(path: &str) -> bool {
    serde_json::from_str::<Vec<String>>(path)
        .is_ok_and(|p| p.len() == 1 && p[0].trim().eq_ignore_ascii_case("home"))
}
fn home_order(value: &str) -> Option<(i64, Option<String>)> {
    let (n, label): (i64, Option<String>) = serde_json::from_str(value).ok()?;
    (n > 0 && label.as_ref().is_none_or(|s| s.len() <= 16384)).then_some((n, label))
}
pub(crate) fn valid(key: &str, value: Option<&str>) -> bool {
    let Some(k) = parse(key) else { return false };
    let safe = match k.iter().map(String::as_str).collect::<Vec<_>>().as_slice() {
        ["look", name] => SETTINGS.contains(name) && value.is_none_or(|v| matches!(v, "0" | "1")),
        [kind, p, rest @ ..]
            if *p == "@" || p.strip_prefix("p:").is_some_and(|s| text_ok(s, 320)) =>
        {
            match (*kind, rest) {
                ("book", [url]) => *p != "@" && valid_url(url),
                ("homeorder", [url, path]) => {
                    valid_url(url)
                        && valid_home_path(path)
                        && value.is_none_or(|s| home_order(s).is_some())
                }
                ("folder", [url, path]) => valid_url(url) && text_ok(path, 4000),
                ("pin", [space, url]) => text_ok(space, 320) && valid_url(url),
                ("space", [name]) => {
                    text_ok(name, 320)
                        && value.is_none_or(|v| {
                            v.parse::<usize>()
                                .is_ok_and(|c| c < spaces::COLOURS.len() + spaces::GRADIENTS.len())
                        })
                }
                _ => false,
            }
        }
        _ => false,
    };
    safe && value.is_none_or(|v| v.len() <= 16384)
}

pub(crate) fn snapshot(db: &Connection) -> SyncResult<Records> {
    db.execute_batch("CREATE TABLE IF NOT EXISTS visual_preferences(key TEXT PRIMARY KEY,value INTEGER NOT NULL)")?;
    let mut records = Records::new();
    let selects=[
        format!("SELECT json_array('book',{PROFILE},e.url),e.title FROM profiles p JOIN entries e ON e.kind=p.id||'/aeris://bookmarks' WHERE p.id<>1"),
        format!("SELECT json_array('folder',{PROFILE},f.url,f.folder),'1' FROM bookmark_locations f JOIN profiles p ON p.id=f.profile JOIN entries e ON e.url=f.url AND e.kind=CASE WHEN p.id=1 THEN 'aeris://bookmarks' ELSE p.id||'/aeris://bookmarks' END"),
        format!("SELECT json_array('homeorder',{PROFILE},o.url,o.folder),json_array(o.position,o.label) FROM home_bookmark_order o JOIN profiles p ON p.id=o.profile"),
        format!("SELECT json_array('space',{PROFILE},s.name),CAST(COALESCE(c.colour,0) AS TEXT) FROM spaces s JOIN profiles p ON p.id=s.profile LEFT JOIN space_colours c ON c.space=s.id WHERE s.id NOT IN (SELECT space FROM isolated_spaces)"),
        format!("SELECT json_array('pin',{PROFILE},s.name,b.home),COALESCE(json_extract(e.attributes,'$.title'),b.home) FROM pins b JOIN spaces s ON s.id=b.space JOIN profiles p ON p.id=s.profile LEFT JOIN pin_exchange e ON e.pin=b.id WHERE s.id NOT IN (SELECT space FROM isolated_spaces)"),
        "SELECT json_array('look',key),CAST(value AS TEXT) FROM visual_preferences".into()
    ];
    for sql in selects {
        let mut stmt = db.prepare(&sql)?;
        for row in stmt.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))? {
            let (k, v) = row?;
            if valid(&k, Some(&v)) {
                records.insert(k, v);
            }
        }
    }
    Ok(records)
}
fn profile(db: &Connection, key: &str, create: bool) -> SyncResult<Option<i64>> {
    if key == "@" {
        return Ok(Some(1));
    }
    let name = key.strip_prefix("p:").ok_or("Invalid profile key")?;
    let existing = db
        .query_row(
            "SELECT id FROM profiles WHERE name=? AND id<>1 ORDER BY id LIMIT 1",
            [name],
            |r| r.get(0),
        )
        .optional()?;
    if existing.is_some() || !create {
        return Ok(existing);
    }
    db.execute("INSERT INTO profiles(name) VALUES(?)", [name])?;
    Ok(Some(db.last_insert_rowid()))
}
fn space(db: &Connection, profile: i64, name: &str, create: bool) -> SyncResult<Option<i64>> {
    let existing=db.query_row("SELECT id FROM spaces WHERE profile=? AND name=? AND id NOT IN (SELECT space FROM isolated_spaces) ORDER BY id LIMIT 1",params![profile,name],|r|r.get(0)).optional()?;
    if existing.is_some() || !create {
        return Ok(existing);
    }
    db.execute(
        "INSERT INTO spaces(profile,name) VALUES(?,?)",
        params![profile, name],
    )?;
    Ok(Some(db.last_insert_rowid()))
}
pub(crate) fn apply(db: &Connection, key: &str, value: Option<&str>) -> SyncResult<()> {
    let k = parse(key).ok_or("Invalid sync record")?;
    if !valid(key, value) {
        return Err("Invalid shared workspace record.".into());
    }
    if k[0] == "look" {
        if let Some(v) = value {
            db.execute(
                "INSERT OR REPLACE INTO visual_preferences VALUES(?,?)",
                params![k[1], v.parse::<u8>()?],
            )?;
        } else {
            db.execute("DELETE FROM visual_preferences WHERE key=?", [&k[1]])?;
        }
        return Ok(());
    }
    let Some(pid) = profile(db, &k[1], value.is_some())? else {
        return Ok(());
    };
    let url = &k[2];
    match k[0].as_str() {
        "book" => {
            if let Some(title) = value {
                library::save(db, pid, library::BOOK, url, title)?;
            } else {
                db.execute(
                    "DELETE FROM entries WHERE kind=? AND url=?",
                    params![library::namespace(pid, library::BOOK), url],
                )?;
            }
        }
        "homeorder" => {
            if let Some((rank, label)) = value.and_then(home_order) {
                db.execute("INSERT INTO home_bookmark_order(profile,folder,url,position,label) VALUES(?,?,?,?,?) ON CONFLICT(profile,folder,url) DO UPDATE SET position=excluded.position,label=excluded.label",params![pid,k[3],url,rank,label])?;
            } else {
                db.execute(
                    "DELETE FROM home_bookmark_order WHERE profile=? AND folder=? AND url=?",
                    params![pid, k[3], url],
                )?;
            }
        }
        "folder" => {
            if value.is_some() {
                db.execute(
                    "INSERT OR IGNORE INTO bookmark_locations VALUES(?,?,?)",
                    params![pid, url, k[3]],
                )?;
            } else {
                db.execute(
                    "DELETE FROM bookmark_locations WHERE profile=? AND url=? AND folder=?",
                    params![pid, url, k[3]],
                )?;
            }
        }
        "space" => {
            if let Some(c) = value {
                if let Some(sid) = space(db, pid, url, true)? {
                    db.execute(
                        "INSERT OR REPLACE INTO space_colours VALUES(?,?)",
                        params![sid, c.parse::<usize>()?],
                    )?;
                }
            }
        }
        "pin" => {
            let Some(sid) = space(db, pid, url, value.is_some())? else {
                return Ok(());
            };
            let home = &k[3];
            if let Some(title) = value {
                let existing: Option<i64> = db
                    .query_row(
                        "SELECT id FROM pins WHERE space=? AND home=? ORDER BY id LIMIT 1",
                        params![sid, home],
                        |r| r.get(0),
                    )
                    .optional()?;
                let pin = if let Some(id) = existing {
                    id
                } else {
                    db.execute(
                        "INSERT INTO pins(space,home) VALUES(?,?)",
                        params![sid, home],
                    )?;
                    db.last_insert_rowid()
                };
                db.execute("INSERT INTO pin_exchange VALUES(?,?) ON CONFLICT(pin) DO UPDATE SET attributes=json_set(attributes,'$.title',?3)",params![pin,json!({"title":title}).to_string(),title])?;
            } else {
                db.execute("DELETE FROM pin_exchange WHERE pin IN (SELECT id FROM pins WHERE space=? AND home=?)",params![sid,home])?;
                db.execute(
                    "DELETE FROM pins WHERE space=? AND home=?",
                    params![sid, home],
                )?;
            }
        }
        _ => unreachable!(),
    }
    Ok(())
}
