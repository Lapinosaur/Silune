use crate::*;
use rusqlite::{params, Connection};
use serde_json::Value;
use std::{fs, io::Read, os::windows::fs::MetadataExt, path::Path, sync::mpsc};

const EXTENSIONS: [&str; 2] = [
    "fkepacicchenbjecpbpbclokcabebhah",
    "lbfbbhdljlmhnpbcdcajkdanonpgbhlh",
];
const SETUP: &str = "https://support.apple.com/guide/icloud-windows/icw4a50de3c3/icloud";
const MAX_BYTES: u64 = 32 * 1024 * 1024;
pub const TIMER: usize = 88;

struct Source {
    label: String,
    directory: PathBuf,
}
fn regular(path: &Path, directory: bool) -> bool {
    fs::symlink_metadata(path).is_ok_and(|m| {
        m.file_attributes() & 0x400 == 0 && if directory { m.is_dir() } else { m.is_file() }
    })
}
fn extension_present(profile: &Path) -> bool {
    let extensions = profile.join("Extensions");
    if !regular(profile, true) || !regular(&extensions, true) {
        return false;
    }
    EXTENSIONS.iter().any(|id| {
        let root = extensions.join(id);
        regular(&root, true)
            && fs::read_dir(root).ok().is_some_and(|entries| {
                entries.flatten().any(|entry| {
                    regular(&entry.path(), true)
                        && regular(&entry.path().join("manifest.json"), false)
                })
            })
    })
}
fn sources(local: &Path) -> Vec<Source> {
    let mut found = Vec::new();
    for (browser, root) in [
        ("Chrome", "Google/Chrome/User Data"),
        ("Edge", "Microsoft/Edge/User Data"),
    ] {
        let Ok(entries) = fs::read_dir(local.join(root)) else {
            continue;
        };
        for entry in entries.flatten() {
            let name = entry.file_name().to_string_lossy().into_owned();
            if name != "Default"
                && !name
                    .strip_prefix("Profile ")
                    .is_some_and(|n| !n.is_empty() && n.bytes().all(|c| c.is_ascii_digit()))
            {
                continue;
            }
            let directory = entry.path();
            if extension_present(&directory) {
                found.push(Source {
                    label: format!("{browser} · {name}"),
                    directory,
                });
            }
        }
    }
    found.sort_by(|a, b| a.label.cmp(&b.label));
    found
}

#[derive(Default, Debug)]
struct Counts {
    added: usize,
    folders: usize,
    locations: usize,
}
fn import(
    db: &mut Connection,
    profile: i64,
    dir: &Path,
) -> std::result::Result<Counts, Box<dyn std::error::Error>> {
    if !extension_present(dir) {
        return Err("The selected profile does not contain the iCloud Bookmarks extension.".into());
    }
    let path = dir.join("Bookmarks");
    if !regular(&path, false) {
        return Err("This browser profile has no readable Bookmarks file yet.".into());
    }
    let mut data = Vec::new();
    fs::File::open(path)?
        .take(MAX_BYTES + 1)
        .read_to_end(&mut data)?;
    if data.len() as u64 > MAX_BYTES {
        return Err("The browser's Bookmarks file exceeds 32 MB.".into());
    }
    let tree: Value = serde_json::from_slice(&data)?;
    let roots = tree["roots"]
        .as_object()
        .ok_or("Invalid browser Bookmarks file.")?;
    let tx = db.transaction()?;
    let mut count = Counts::default();
    let kind = library::namespace(profile, library::BOOK);
    fn visit<'a>(
        node: &'a Value,
        path: &mut Vec<&'a str>,
        tx: &rusqlite::Transaction<'_>,
        profile: i64,
        kind: &str,
        count: &mut Counts,
    ) -> std::result::Result<(), Box<dyn std::error::Error>> {
        if path.len() > 128 {
            return Err("Bookmark folders exceed 128 levels.".into());
        }
        let name = node["name"].as_str().unwrap_or_default();
        match node["type"].as_str() {
            Some("folder") => {
                let children = node["children"]
                    .as_array()
                    .ok_or("Invalid bookmark folder.")?;
                path.push(name);
                if children.is_empty() {
                    count.folders+=tx.prepare_cached("INSERT OR IGNORE INTO bookmark_directories(profile,folder) VALUES(?,?)")?.execute(params![profile,serde_json::to_string(&path)?])?;
                }
                for child in children {
                    visit(child, path, tx, profile, kind, count)?;
                }
                path.pop();
            }
            Some("url") => {
                if let Some(url) = node["url"].as_str().filter(|u| {
                    (u.starts_with("http://") || u.starts_with("https://"))
                        && !u.chars().any(char::is_control)
                        && shield::host(u).is_some()
                }) {
                    count.added += tx
                        .prepare_cached(
                            "INSERT OR IGNORE INTO entries(kind,url,title) VALUES(?,?,?)",
                        )?
                        .execute(params![kind, url, if name.is_empty() { url } else { name }])?;
                    count.locations+=tx.prepare_cached("INSERT OR IGNORE INTO bookmark_locations(profile,url,folder) VALUES(?,?,?)")?.execute(params![profile,url,serde_json::to_string(&path)?])?;
                }
            }
            _ => {}
        }
        Ok(())
    }
    for (key, value) in roots {
        let Some(nodes) = value["children"].as_array() else {
            continue;
        };
        let fallback = match key.as_str() {
            "bookmark_bar" => "Bookmarks bar",
            "other" => "Other bookmarks",
            "synced" => "Mobile bookmarks",
            s => s,
        };
        let mut path = vec![value["name"]
            .as_str()
            .filter(|s| !s.is_empty())
            .unwrap_or(fallback)];
        for node in nodes {
            visit(node, &mut path, &tx, profile, &kind, &mut count)?;
        }
    }
    tx.commit()?;
    Ok(count)
}
pub struct Job {
    result: mpsc::Receiver<std::result::Result<Counts, String>>,
}
impl App {
    pub(crate) unsafe fn import_icloud_bookmarks(&mut self, x: f32, y: f32) -> Result<()> {
        if self.private_folder.is_some() || self.icloud_import.is_some() {
            return Ok(());
        }
        let base = std::env::var_os("LOCALAPPDATA")
            .map(PathBuf::from)
            .ok_or_else(|| Error::from(E_FAIL))?;
        let options = sources(&base);
        let choices = options.iter().map(|s| s.label.as_str()).chain([
            "Choose a browser profile folder…",
            "Set up iCloud Bookmarks…",
        ]);
        let Some(index) = self.choose(x, y, choices, "")? else {
            return Ok(());
        };
        if index == options.len() + 1 {
            return self.action(Action::New(SETUP.into()));
        }
        let directory = if let Some(option) = options.get(index) {
            option.directory.clone()
        } else {
            let Some(selected) = self.folder_picker(
                w!("Choose the Chrome or Edge profile with iCloud Bookmarks"),
                None,
            )?
            else {
                return Ok(());
            };
            PathBuf::from(selected)
        };
        if !extension_present(&directory) {
            MessageBoxW(Some(self.hwnd),w!("The iCloud Bookmarks extension was not found in this profile. In iCloud for Windows, set up Bookmarks for Chrome or Edge, then select its browser profile."),w!("Import iCloud bookmarks"),MB_OK|MB_ICONINFORMATION);
            return Ok(());
        }
        let text=wide(&format!("Copy the current bookmarks and folders from {} into the {} profile? This includes local bookmarks alongside any synced by iCloud.",directory.file_name().unwrap_or_default().to_string_lossy(),self.spaces.profile_name));
        if MessageBoxW(
            Some(self.hwnd),
            PCWSTR(text.as_ptr()),
            w!("Import iCloud bookmarks"),
            MB_OKCANCEL | MB_ICONQUESTION,
        ) != IDOK
        {
            return Ok(());
        }
        let path = PathBuf::from(self.library.path().ok_or_else(|| Error::from(E_FAIL))?);
        let profile = self.spaces.profile;
        let (tx, result) = mpsc::channel();
        std::thread::spawn(move || {
            let operation = (|| -> std::result::Result<Counts, Box<dyn std::error::Error>> {
                let mut db =
                    Connection::open_with_flags(path, rusqlite::OpenFlags::SQLITE_OPEN_READ_WRITE)?;
                db.busy_timeout(std::time::Duration::from_secs(5))?;
                import(&mut db, profile, &directory)
            })();
            let _ = tx.send(operation.map_err(|e| e.to_string()));
        });
        self.icloud_import = Some(Job { result });
        self.status = "Importing browser bookmarks…".into();
        SetTimer(Some(self.hwnd), TIMER, 120, None);
        self.invalidate();
        Ok(())
    }
    pub(crate) unsafe fn finish_icloud_import(&mut self) -> Result<()> {
        let Some(job) = &self.icloud_import else {
            return Ok(());
        };
        let result = match job.result.try_recv() {
            Ok(r) => r,
            Err(mpsc::TryRecvError::Empty) => return Ok(()),
            Err(_) => Err("The bookmark import stopped unexpectedly.".into()),
        };
        let _ = KillTimer(Some(self.hwnd), TIMER);
        self.icloud_import = None;
        let count = result.map_err(|e| Error::new(E_FAIL, e))?;
        self.load_chrome_bookmarks()?;
        self.status = if count.added + count.folders + count.locations == 0 {
            "No new bookmarks or folders to import.".into()
        } else {
            format!(
                "Imported {} new bookmarks, {} folder locations and {} empty folders.",
                count.added, count.locations, count.folders
            )
        };
        if self.current().is_some_and(|t| t.url == library::BOOK) {
            self.navigate_tab(self.current().unwrap().id)?;
        }
        self.layout();
        self.invalidate();
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn discovers_only_installed_apple_bookmarks_and_imports_into_the_selected_profile() {
        let base = std::env::temp_dir().join(format!(
            "Search-iCloud-bookmarks-{}",
            unsafe { CoCreateGuid().unwrap() }.to_u128()
        ));
        let source = base.join("Microsoft/Edge/User Data/Profile 4");
        let extension = source.join("Extensions").join(EXTENSIONS[1]).join("1.0_0");
        fs::create_dir_all(&extension).unwrap();
        fs::write(extension.join("manifest.json"), "{}").unwrap();
        fs::create_dir_all(
            base.join("Google/Chrome/User Data/Default/Extensions/unrelated-extension/1.0_0"),
        )
        .unwrap();
        let list = sources(&base);
        assert_eq!(list.len(), 1);
        assert_eq!(list[0].label, "Edge · Profile 4");
        let doc = |nodes: Vec<Value>| json!({"version":1,"roots":{"bookmark_bar":{"type":"folder","name":"Favorites bar","children":nodes}}});
        let a = json!({"type":"url","url":"https://fixture.test/a","name":"Browser title"});
        let b = json!({"type":"url","url":"https://fixture.test/b","name":"Second"});
        let folder = |name: &str, children: Vec<Value>| json!({"type":"folder","name":name,"children":children});
        let imported = doc(vec![
            a.clone(),
            a.clone(),
            folder(
                "Reading",
                vec![a.clone(), b.clone(), folder("Empty", vec![])],
            ),
            json!({"type":"url","url":"javascript:void(0)","name":"Unsupported"}),
        ]);
        let bookmark_file = source.join("Bookmarks");
        let original = serde_json::to_vec(&imported).unwrap();
        fs::write(&bookmark_file, &original).unwrap();
        let mut db = library::open(true).unwrap();
        library::save(
            &db,
            7,
            library::BOOK,
            "https://fixture.test/a",
            "Existing title",
        )
        .unwrap();
        let count = import(&mut db, 7, &source).unwrap();
        assert_eq!((count.added, count.locations, count.folders), (1, 3, 1));
        let again = import(&mut db, 7, &source).unwrap();
        assert_eq!((again.added, again.locations, again.folders), (0, 0, 0));
        assert_eq!(fs::read(&bookmark_file).unwrap(), original);
        let html = library::render(&db, 7, library::BOOK, "").unwrap();
        for needle in [
            "Favorites bar",
            "<summary>Reading</summary>",
            "<summary>Empty</summary>",
            "Existing title",
            "Second",
        ] {
            assert!(html.contains(needle), "{needle}");
        }
        assert!(!html.contains("javascript:void(0)") && !html.contains("Browser title"));
        assert!(!library::render(&db, 1, library::BOOK, "")
            .unwrap()
            .contains("fixture.test"));
        let bookmark_menu = bookmark_menu::load(&db, 7).unwrap();
        assert_eq!(bookmark_menu[0].label(), "Favorites bar");
        let bad = doc(vec![
            json!({"type":"url","name":"Rollback","url":"https://rollback.test/"}),
            json!({"type":"folder","name":"Broken","children":"wrong"}),
        ]);
        fs::write(&bookmark_file, serde_json::to_vec(&bad).unwrap()).unwrap();
        assert!(import(&mut db, 7, &source).is_err());
        assert!(!library::render(&db, 7, library::BOOK, "")
            .unwrap()
            .contains("rollback.test"));
        fs::remove_dir_all(&base).unwrap();
    }
}
