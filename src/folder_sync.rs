use crate::*;
use rusqlite::{params, Connection, OptionalExtension};
use serde_json::{json, Value};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    io::{self, Read, Write},
    os::windows::fs::OpenOptionsExt,
    path::Path,
    sync::mpsc::{self, Receiver, TryRecvError},
    time::{Duration, Instant},
};

pub(super) type SyncResult<T> = std::result::Result<T, Box<dyn std::error::Error>>;
type Change = (u64, String, Option<String>);
type Ledger = BTreeMap<String, Change>;
const LIMIT: u64 = 8 * 1024 * 1024;
const PREFIX: &str = "aeris-bookmarks-v1-";

pub struct FolderSync {
    pub path: Option<PathBuf>,
    job: Option<Receiver<std::result::Result<(), String>>>,
    next: Instant,
}
impl Default for FolderSync {
    fn default() -> Self {
        Self {
            path: None,
            job: None,
            next: Instant::now(),
        }
    }
}
pub(super) fn read_limited(path: &Path) -> SyncResult<Vec<u8>> {
    let mut bytes = Vec::new();
    fs::File::open(path)?
        .take(LIMIT + 1)
        .read_to_end(&mut bytes)?;
    if bytes.len() as u64 > LIMIT {
        return Err("Bookmark sync file exceeds 8 MiB.".into());
    }
    Ok(bytes)
}
pub(super) fn valid_id(s: &str) -> bool {
    s.len() == 32 && s.bytes().all(|b| b.is_ascii_hexdigit())
}
pub(super) fn valid_url(s: &str) -> bool {
    s.len() <= 16384
        && !s.chars().any(|c| c.is_control() || c.is_whitespace())
        && !s.contains('\\')
        && shield::host(s).is_some()
        && s.split_once("://")
            .and_then(|(_, rest)| rest.split(['/', '?', '#']).next())
            .is_some_and(|authority| !authority.contains('@'))
}
#[derive(Clone, Copy, PartialEq)]
enum Collection {
    Bookmarks,
    Workspace,
}
impl Collection {
    fn prefix(self) -> &'static str {
        match self {
            Self::Bookmarks => PREFIX,
            Self::Workspace => "aeris-workspace-v1-",
        }
    }
    fn format(self) -> &'static str {
        match self {
            Self::Bookmarks => "aeris-bookmarks",
            Self::Workspace => "aeris-workspace",
        }
    }
    fn valid(self, key: &str, value: Option<&str>) -> bool {
        match self {
            Self::Bookmarks => valid_url(key) && value.is_none_or(|v| v.len() <= 16384),
            Self::Workspace => workspace_sync::valid(key, value),
        }
    }
}
fn relatives(folder: &Path, collection: Collection) -> SyncResult<Ledger> {
    let mut all = Ledger::new();
    for entry in fs::read_dir(folder)? {
        let entry = entry?;
        let name = entry.file_name();
        let name = name.to_string_lossy();
        let Some(id) = name
            .strip_prefix(collection.prefix())
            .and_then(|s| s.strip_suffix(".json"))
            .filter(|s| valid_id(s))
        else {
            continue;
        };
        if !entry.file_type()?.is_file() {
            continue;
        }
        let file: Value = serde_json::from_slice(&read_limited(&entry.path())?)?;
        if file["format"] != collection.format() || file["version"] != 1 || file["device"] != id {
            return Err("Unrecognized bookmark sync file.".into());
        }
        let incoming: Ledger = serde_json::from_value(file["changes"].clone())?;
        for (url, change) in incoming {
            if !collection.valid(&url, change.2.as_deref())
                || change.0 > i64::MAX as u64 - 1
                || !valid_id(&change.1)
                || change.2.as_ref().is_some_and(|s| s.len() > 16384)
            {
                return Err("Invalid bookmark sync record.".into());
            }
            if all.get(&url).is_none_or(|existing| existing < &change) {
                all.insert(url, change);
            }
        }
        if all.len() > 50000 {
            return Err("The shared folder exceeds 50,000 bookmark records.".into());
        }
    }
    Ok(all)
}
fn sync(db: &mut Connection, folder: &Path, device: &str) -> SyncResult<()> {
    sync_collection(db, folder, device, Collection::Bookmarks)?;
    sync_collection(db, folder, device, Collection::Workspace)
}
fn sync_collection(
    db: &mut Connection,
    folder: &Path,
    device: &str,
    collection: Collection,
) -> SyncResult<()> {
    // Read the remote documents before locking SQLite. A missing share never implies deletions.
    let remote = relatives(folder, collection)?;
    let tx = db.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
    let mut key = folder.to_string_lossy().to_string();
    if collection == Collection::Workspace {
        key.push_str("|workspace-v1");
    }
    let last: Option<String> = tx
        .query_row(
            "SELECT ledger FROM bookmark_sync_cache WHERE folder=?",
            [&key],
            |r| r.get(0),
        )
        .optional()?;
    let old: Ledger = if let Some(raw) = &last {
        serde_json::from_str(raw)?
    } else {
        Default::default()
    };
    let local: BTreeMap<String, String> = if collection == Collection::Workspace {
        workspace_sync::snapshot(&tx)?
    } else {
        let mut stmt = tx.prepare("SELECT url,title FROM entries WHERE kind=?")?;
        let values = stmt
            .query_map([library::BOOK], |r| Ok((r.get(0)?, r.get(1)?)))?
            .collect::<rusqlite::Result<_>>()?;
        values
    };
    let stamp = 1 + old
        .values()
        .chain(remote.values())
        .map(|c| c.0)
        .max()
        .unwrap_or(0);
    let mut merged = old.clone();
    for (url, c) in remote {
        if merged.get(&url).is_none_or(|prior| prior < &c) {
            merged.insert(url, c);
        }
    }
    let keys: BTreeSet<_> = old.keys().chain(local.keys()).cloned().collect();
    for url in keys {
        let value = local.get(&url).cloned();
        if !collection.valid(&url, value.as_deref()) {
            continue;
        }
        if old.get(&url).and_then(|v| v.2.as_ref()) != value.as_ref() {
            merged.insert(url, (stamp, device.to_owned(), value));
        }
    }
    let encoded = serde_json::to_vec(
        &json!({"format":collection.format(),"version":1,"device":device,"changes":merged}),
    )?;
    if encoded.len() as u64 > LIMIT {
        return Err("Bookmark data exceeds the sync file limit.".into());
    }
    for (url, change) in &merged {
        if local.get(url) == change.2.as_ref() {
            continue;
        }
        if collection == Collection::Workspace {
            workspace_sync::apply(&tx, url, change.2.as_deref())?;
        } else if let Some(title) = &change.2 {
            library::save(&tx, 1, library::BOOK, url, title)?;
        } else {
            tx.execute(
                "DELETE FROM entries WHERE kind=? AND url=?",
                params![library::BOOK, url],
            )?;
        }
    }
    let state = serde_json::to_string(&merged)?;
    if last.as_deref() != Some(&state) {
        tx.execute(
            "INSERT OR REPLACE INTO bookmark_sync_cache VALUES(?,?)",
            params![key, state],
        )?;
    }
    tx.commit()?;
    let destination = folder.join(format!("{}{device}.json", collection.prefix()));
    publish(&destination, &encoded)
}
pub(super) fn publish(destination: &Path, encoded: &[u8]) -> SyncResult<()> {
    let folder = destination.parent().ok_or("Invalid sync destination.")?;
    if destination.is_file() && read_limited(destination)? == encoded {
        return Ok(());
    }
    let temp = folder.join(format!(
        ".aeris-{:032x}.tmp",
        unsafe { CoCreateGuid()? }.to_u128()
    ));
    let publish = || -> io::Result<()> {
        let mut out = fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&temp)?;
        out.write_all(encoded)?;
        out.sync_all()?;
        drop(out);
        fs::rename(&temp, destination)
    };
    let result = publish();
    if result.is_err() {
        let _ = fs::remove_file(&temp);
    }
    result?;
    Ok(())
}
fn worker(dbpath: &Path, folder: &Path) -> SyncResult<()> {
    let lock = fs::OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .share_mode(0)
        .open(dbpath.with_extension("bookmark-sync.lock"));
    let _lock = match lock {
        Ok(lock) => lock,
        Err(e) if e.raw_os_error() == Some(32) => return Ok(()),
        Err(e) => return Err(e.into()),
    };
    let mut db = Connection::open(dbpath)?;
    db.busy_timeout(Duration::from_secs(2))?;
    let row: Option<(String, String)> = db
        .query_row(
            "SELECT folder,device FROM bookmark_sync_config WHERE id=1",
            [],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .optional()?;
    if let Some((configured, device)) = row.filter(|(p, id)| Path::new(p) == folder && valid_id(id))
    {
        let root = Path::new(&configured);
        if let Some(active) = device_link::active(&db, root)? {
            sync(&mut db, &active, &device)?;
            if device_link::active(&db, root)?.is_none() {
                device_link::clear_device(&active, &device)?;
            }
        }
    }
    Ok(())
}
impl App {
    pub(crate) fn sync_folder_config(&mut self) -> Result<()> {
        let value: Option<String> = self
            .library
            .query_row(
                "SELECT folder FROM bookmark_sync_config WHERE id=1",
                [],
                |r| r.get(0),
            )
            .optional()
            .map_err(spaces::database_error)?;
        let next = value.map(PathBuf::from);
        if self.folder_sync.path != next {
            self.folder_sync.path = next;
            self.folder_sync.next = Instant::now();
        }
        Ok(())
    }
    pub(crate) fn tick_bookmark_sync(&mut self) {
        if self.private_folder.is_some() || self.smoke.is_some() {
            return;
        }
        let state = &mut self.folder_sync;
        if let Some(job) = &state.job {
            match job.try_recv() {
                Ok(Err(e)) => self.status = format!("Bookmark sync: {e}"),
                Err(TryRecvError::Empty) => return,
                _ => {}
            }
            state.job = None;
        }
        if Instant::now() < state.next {
            return;
        }
        let (Some(folder), Some(db)) = (state.path.clone(), self.library.path().map(PathBuf::from))
        else {
            return;
        };
        state.next = Instant::now() + Duration::from_secs(10);
        let (send, recv) = mpsc::channel();
        state.job = Some(recv);
        std::thread::spawn(move || {
            let _ = send.send(worker(&db, &folder).map_err(|e| e.to_string()));
        });
    }
    pub(crate) unsafe fn configure_folder_sync(&mut self, x: f32, y: f32) -> Result<()> {
        let enabled = self.folder_sync.path.is_some();
        let options = if enabled {
            &["Sync now", "Choose another folder…", "Stop syncing"][..]
        } else {
            &["Choose shared folder…"][..]
        };
        let Some(i) = self.choose(x, y, options.iter().copied(), "")? else {
            return Ok(());
        };
        if enabled && i == 0 {
            self.folder_sync.next = Instant::now();
            self.tick_bookmark_sync();
            return Ok(());
        }
        if enabled && i == 2 {
            self.library
                .execute("DELETE FROM bookmark_sync_config WHERE id=1", [])
                .map_err(spaces::database_error)?;
        } else {
            let Some(folder) = self.folder_picker(w!("Choose a shared Silune folder"), None)?
            else {
                return Ok(());
            };
            let device = format!("{:032x}", CoCreateGuid()?.to_u128());
            device_link::configure(&self.library, Path::new(&folder), &device)
                .map_err(|e| Error::new(E_FAIL, e.to_string()))?;
        }
        self.sync_folder_config()?;
        self.tick_bookmark_sync();
        self.invalidate();
        Ok(())
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn profiles_pin_colors_and_bookmark_folders_merge_without_copying_local_history() {
        let folder = std::env::temp_dir().join(format!(
            "Aeris-WorkspaceSync-{:032x}",
            unsafe { CoCreateGuid().unwrap() }.to_u128()
        ));
        fs::create_dir(&folder).unwrap();
        let mut one = library::open(true).unwrap();
        let mut two = library::open(true).unwrap();
        let a = "a".repeat(32);
        let b = "b".repeat(32);
        one.execute_batch("INSERT INTO profiles VALUES(2,'Studio');INSERT INTO spaces VALUES(2,2,'Research',NULL),(3,2,'Isolated',NULL);INSERT INTO isolated_spaces VALUES(3);INSERT INTO space_colours VALUES(2,4);INSERT INTO pins VALUES(1,2,'https://work.test/'),(2,3,'https://internal.test/');INSERT INTO bookmark_locations VALUES(2,'https://read.test/','Work');").unwrap();
        library::save(&one, 2, library::BOOK, "https://read.test/", "Read").unwrap();
        library::save(&one, 2, library::HIST, "https://private.test/", "History").unwrap();
        sync(&mut one, &folder, &a).unwrap();
        sync(&mut two, &folder, &b).unwrap();
        let count =
            |db: &Connection, sql: &str| db.query_row(sql, [], |r| r.get::<_, usize>(0)).unwrap();
        assert_eq!(count(&two,"SELECT count(*) FROM spaces s JOIN profiles p ON p.id=s.profile JOIN space_colours c ON c.space=s.id WHERE p.name='Studio' AND s.name='Research' AND c.colour=4"),1);
        assert_eq!(
            count(
                &two,
                "SELECT count(*) FROM pins WHERE home='https://work.test/'"
            ),
            1
        );
        assert_eq!(
            count(
                &two,
                "SELECT count(*) FROM bookmark_locations WHERE folder='Work'"
            ),
            1
        );
        assert_eq!(
            count(
                &two,
                "SELECT count(*) FROM entries WHERE url='https://private.test/'"
            ),
            0
        );
        assert_eq!(
            count(
                &two,
                "SELECT count(*) FROM pins WHERE home='https://internal.test/'"
            ),
            0
        );
        two.execute("DELETE FROM pins WHERE home='https://work.test/'", [])
            .unwrap();
        sync(&mut two, &folder, &b).unwrap();
        sync(&mut one, &folder, &a).unwrap();
        assert_eq!(
            count(
                &one,
                "SELECT count(*) FROM pins WHERE home='https://work.test/'"
            ),
            0
        );
        for id in [a, b] {
            for p in [PREFIX, "aeris-workspace-v1-"] {
                fs::remove_file(folder.join(format!("{p}{id}.json"))).unwrap();
            }
        }
        fs::remove_dir(folder).unwrap();
    }
    #[test]
    fn two_devices_merge_additions_and_removals() {
        let folder = std::env::temp_dir().join(format!(
            "Aeris-sync-{:032x}",
            unsafe { CoCreateGuid().unwrap() }.to_u128()
        ));
        fs::create_dir(&folder).unwrap();
        let a = "a".repeat(32);
        let b = "b".repeat(32);
        let mut one = library::open(true).unwrap();
        let mut two = library::open(true).unwrap();
        for (db, url) in [(&one, "https://one.test"), (&two, "https://two.test")] {
            library::save(db, 1, library::BOOK, url, url).unwrap();
        }
        sync(&mut one, &folder, &a).unwrap();
        sync(&mut two, &folder, &b).unwrap();
        sync(&mut one, &folder, &a).unwrap();
        one.execute("DELETE FROM entries WHERE url='https://two.test'", [])
            .unwrap();
        sync(&mut one, &folder, &a).unwrap();
        sync(&mut two, &folder, &b).unwrap();
        assert_eq!(
            two.query_row("SELECT count(*) FROM entries", [], |r| r.get::<_, usize>(0))
                .unwrap(),
            1
        );
        for id in [a, b] {
            fs::remove_file(folder.join(format!("{PREFIX}{id}.json"))).unwrap();
            fs::remove_file(folder.join(format!("aeris-workspace-v1-{id}.json"))).unwrap();
        }
        fs::remove_dir(folder).unwrap();
    }
}
