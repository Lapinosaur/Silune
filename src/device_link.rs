use crate::folder_sync::{publish, read_limited, valid_id, valid_url, SyncResult};
use crate::*;
use rusqlite::{Connection, OptionalExtension};
use serde_json::{json, Value};
use std::{
    fs, io,
    path::Path,
    time::{SystemTime, UNIX_EPOCH},
};

const MARKER: &str = "aeris-sync-reset-v1.json";
const LINK: &str = "aeris-handoff-v1-";
const PREFIXES: &[&str] = &["aeris-bookmarks-v1-", "aeris-workspace-v1-", LINK];
fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |t| t.as_secs())
}
pub(crate) fn epoch(folder: &Path) -> SyncResult<String> {
    let marker = folder.join(MARKER);
    match fs::symlink_metadata(&marker) {
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(String::new()),
        Ok(m) if m.file_type().is_file() => {
            let item: Value = serde_json::from_slice(&read_limited(&marker)?)?;
            if item["format"] != "aeris-sync-reset" {
                return Err("Invalid sync reset marker.".into());
            }
            Ok(item["generation"]
                .as_str()
                .filter(|s| valid_id(s))
                .ok_or("Invalid sync generation.")?
                .to_owned())
        }
        Ok(_) => Err("Unexpected sync reset marker.".into()),
        Err(e) => Err(e.into()),
    }
}
pub(crate) fn path(folder: &Path, generation: &str) -> SyncResult<PathBuf> {
    if generation.is_empty() {
        return Ok(folder.to_owned());
    }
    if !valid_id(generation) {
        return Err("Invalid sync generation.".into());
    }
    let dir = folder.join(format!("aeris-sync-{generation}"));
    match fs::create_dir(&dir) {
        Ok(()) => {}
        Err(e) if e.kind() == io::ErrorKind::AlreadyExists => {}
        Err(e) => return Err(e.into()),
    }
    if !fs::symlink_metadata(&dir)?.file_type().is_dir() {
        return Err("Invalid sync directory.".into());
    }
    Ok(dir)
}
pub(crate) fn configure(db: &Connection, folder: &Path, device: &str) -> SyncResult<()> {
    let generation = epoch(folder)?;
    let tx = db.unchecked_transaction()?;
    tx.execute("INSERT INTO bookmark_sync_config VALUES(1,?,?) ON CONFLICT(id) DO UPDATE SET folder=excluded.folder",rusqlite::params![folder.to_string_lossy(),device])?;
    tx.execute(
        "INSERT OR REPLACE INTO sync_generation VALUES(1,?)",
        [generation],
    )?;
    tx.commit()?;
    Ok(())
}
pub(crate) fn active(db: &Connection, folder: &Path) -> SyncResult<Option<PathBuf>> {
    let saved: Option<String> = db
        .query_row(
            "SELECT generation FROM sync_generation WHERE id=1",
            [],
            |r| r.get(0),
        )
        .optional()?;
    let current = epoch(folder)?;
    if current != saved.unwrap_or_default() {
        db.execute(
            "DELETE FROM bookmark_sync_config WHERE id=1 AND folder=?",
            [folder.to_string_lossy().as_ref()],
        )?;
        return Ok(None);
    }
    Ok(Some(path(folder, &current)?))
}
pub(crate) fn clear_device(folder: &Path, device: &str) -> SyncResult<()> {
    if !valid_id(device) {
        return Err("Invalid sync device identifier.".into());
    }
    for prefix in PREFIXES {
        match fs::remove_file(folder.join(format!("{prefix}{device}.json"))) {
            Ok(()) => {}
            Err(e) if e.kind() == io::ErrorKind::NotFound => {}
            Err(e) => return Err(e.into()),
        }
    }
    Ok(())
}
fn clear_files(folder: &Path) -> SyncResult<()> {
    for file in fs::read_dir(folder)? {
        let file = file?;
        if !file.file_type()?.is_file() {
            continue;
        }
        let name = file.file_name();
        let name = name.to_string_lossy();
        if PREFIXES.iter().any(|p| {
            name.strip_prefix(p)
                .and_then(|s| s.strip_suffix(".json"))
                .is_some_and(valid_id)
        }) {
            fs::remove_file(file.path())?;
        }
    }
    Ok(())
}
pub(crate) fn erase(db: &Connection, folder: &Path) -> SyncResult<()> {
    let id = format!("{:032x}", unsafe { CoCreateGuid()? }.to_u128());
    publish(
        &folder.join(MARKER),
        &serde_json::to_vec(&json!({"format":"aeris-sync-reset","generation":id}))?,
    )?;
    db.execute(
        "DELETE FROM bookmark_sync_config WHERE folder=?",
        [folder.to_string_lossy().as_ref()],
    )?;
    clear_files(folder)?;
    for entry in fs::read_dir(folder)? {
        let entry = entry?;
        let name = entry.file_name();
        let name = name.to_string_lossy();
        if entry.file_type()?.is_dir() && name.strip_prefix("aeris-sync-").is_some_and(valid_id) {
            clear_files(&entry.path())?;
        }
    }
    Ok(())
}
fn link_url(url: &str) -> bool {
    valid_url(url)
        && !url.contains('\\')
        && !url.chars().any(char::is_whitespace)
        && url
            .split_once("://")
            .and_then(|(_, s)| s.split(['/', '?', '#']).next())
            .is_some_and(|h| !h.contains('@'))
}
fn short(s: &str, n: usize) -> String {
    s.chars().filter(|c| !c.is_control()).take(n).collect()
}
fn send(folder: &Path, device: &str, label: &str, url: &str, title: &str) -> SyncResult<()> {
    if !valid_id(device) || !link_url(url) {
        return Err("Choose an HTTP or HTTPS page without embedded credentials.".into());
    }
    let data = json!({"format":"aeris-handoff","device":device,"name":short(label,80),"url":url,"title":short(title,240),"sent":now()});
    publish(
        &folder.join(format!("{LINK}{device}.json")),
        &serde_json::to_vec(&data)?,
    )
}
fn received(folder: &Path, device: &str) -> SyncResult<Vec<(String, String)>> {
    let mut found = Vec::new();
    for entry in fs::read_dir(folder)? {
        let entry = entry?;
        let file_name = entry.file_name();
        let name = file_name.to_string_lossy();
        let Some(id) = name
            .strip_prefix(LINK)
            .and_then(|s| s.strip_suffix(".json"))
            .filter(|id| valid_id(id) && *id != device)
        else {
            continue;
        };
        if !entry.file_type()?.is_file() || entry.metadata()?.len() > 65536 {
            continue;
        }
        let Ok(data) = read_limited(&entry.path()) else {
            continue;
        };
        let Ok(v) = serde_json::from_slice::<Value>(&data) else {
            continue;
        };
        let Some(url) = v["url"].as_str().filter(|u| link_url(u)) else {
            continue;
        };
        let stamp = v["sent"].as_u64().unwrap_or(0);
        if v["format"] != "aeris-handoff" || v["device"] != id || now().abs_diff(stamp) > 86400 {
            continue;
        }
        let from = short(v["name"].as_str().unwrap_or("Device"), 80);
        let title = short(v["title"].as_str().unwrap_or(url), 240);
        found.push((stamp, format!("{from} — {title}"), url.to_owned()));
    }
    found.sort_by_key(|e| std::cmp::Reverse(e.0));
    Ok(found.into_iter().take(32).map(|(_, l, u)| (l, u)).collect())
}
fn fail(e: Box<dyn std::error::Error>) -> Error {
    Error::new(E_FAIL, e.to_string())
}
impl App {
    pub(crate) unsafe fn erase_folder_library(&mut self) -> Result<()> {
        let Some(folder) = self.folder_sync.path.clone() else {
            return Ok(());
        };
        if MessageBoxW(Some(self.hwnd),w!("Remove Silune sync files and shared pages from this folder for every device? Local bookmarks, spaces and pins will stay on each device. Other devices will disconnect when they receive the reset."),w!("Remove shared data"),MB_YESNO|MB_DEFBUTTON2|MB_ICONQUESTION)==IDYES{
            erase(&self.library,&folder).map_err(fail)?;
            self.sync_folder_config()?;
            self.invalidate();
        }
        Ok(())
    }
    pub(crate) unsafe fn device_pages(&mut self, x: f32, y: f32) -> Result<()> {
        if self.private_folder.is_some() || self.spaces.store < 0 {
            return Ok(());
        }
        let Some(folder) = self.folder_sync.path.clone() else {
            return self.configure_folder_sync(x, y);
        };
        let Some(active) = active(&self.library, &folder).map_err(fail)? else {
            self.sync_folder_config()?;
            return Ok(());
        };
        let id: String = self
            .library
            .query_row(
                "SELECT device FROM bookmark_sync_config WHERE id=1",
                [],
                |r| r.get(0),
            )
            .map_err(spaces::database_error)?;
        if !valid_id(&id) {
            return Err(Error::new(E_FAIL, "Invalid sync device identifier."));
        }
        let pages = received(&active, &id).map_err(fail)?;
        let outgoing = active.join(format!("{LINK}{id}.json"));
        let can_send = self.current().is_some_and(|t| link_url(&t.url));
        let labels = std::iter::once(("Share current page for 24 hours", can_send))
            .chain(std::iter::once((
                "Withdraw my shared page",
                outgoing.is_file(),
            )))
            .chain(pages.iter().map(|(label, _)| (label.as_str(), true)))
            .map(|(label, enabled)| components::MenuItem {
                label,
                enabled,
                checked: false,
            });
        match self.choose_items(x, y, labels)? {
            Some(0) => {
                if let Some(tab) = self.current() {
                    send(
                        &active,
                        &id,
                        &std::env::var("COMPUTERNAME").unwrap_or_else(|_| "Windows PC".into()),
                        &tab.url,
                        &tab.title,
                    )
                    .map_err(fail)?;
                    self.status = "Page shared with your devices for 24 hours.".into();
                    self.invalidate();
                }
            }
            Some(1) => match fs::remove_file(outgoing) {
                Ok(()) => {}
                Err(e) if e.kind() == io::ErrorKind::NotFound => {}
                Err(e) => return Err(Error::new(E_FAIL, e.to_string())),
            },
            Some(i) => self.add_tab(pages[i - 2].1.clone())?,
            None => {}
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn handoff_is_explicit_excludes_credentials_and_shared_reset_preserves_the_local_library() {
        let root = std::env::temp_dir().join(format!(
            "Aeris-peer-{:032x}",
            unsafe { CoCreateGuid().unwrap() }.to_u128()
        ));
        fs::create_dir(&root).unwrap();
        let db = library::open(true).unwrap();
        let peer = library::open(true).unwrap();
        let first = "a".repeat(32);
        let second = "b".repeat(32);
        configure(&db, &root, &first).unwrap();
        configure(&peer, &root, &second).unwrap();
        library::save(
            &db,
            1,
            library::BOOK,
            "https://local.example/",
            "Saved locally",
        )
        .unwrap();
        send(&root, &first, "Office", "https://example.org/read", "Read").unwrap();
        assert!(send(
            &root,
            &first,
            "Office",
            "https://user:secret@example.org/",
            "Bad"
        )
        .is_err());
        assert!(received(&root, &first).unwrap().is_empty());
        assert_eq!(
            received(&root, &second).unwrap()[0].1,
            "https://example.org/read"
        );
        let other = root.join("unrelated.txt");
        fs::write(&other, "preserve").unwrap();
        erase(&db, &root).unwrap();
        assert!(active(&peer, &root).unwrap().is_none());
        assert_eq!(
            db.query_row("SELECT count(*) FROM entries", [], |r| r.get::<_, i64>(0))
                .unwrap(),
            1
        );
        assert!(received(&root, &second).unwrap().is_empty());
        assert_eq!(fs::read_to_string(&other).unwrap(), "preserve");
        configure(&peer, &root, &second).unwrap();
        let dir = active(&peer, &root).unwrap().unwrap();
        assert_ne!(dir, root);
        fs::remove_dir(dir).unwrap();
        fs::remove_file(other).unwrap();
        fs::remove_file(root.join(MARKER)).unwrap();
        fs::remove_dir(root).unwrap();
    }
}
