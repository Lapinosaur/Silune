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

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum SourceKind {
    Browser,
    ICloud,
}

impl SourceKind {
    fn matches(self, profile: &Path) -> bool {
        match self {
            Self::Browser => regular(profile, true) && regular(&profile.join("Bookmarks"), false),
            Self::ICloud => extension_present(profile),
        }
    }
    fn title(self) -> PCWSTR {
        match self {
            Self::Browser => w!("Import browser bookmarks"),
            Self::ICloud => w!("Import iCloud bookmarks"),
        }
    }
}
fn sources(local: &Path, kind: SourceKind) -> Vec<Source> {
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
            if kind.matches(&directory) {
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

type ImportResult<T> = std::result::Result<T, Box<dyn std::error::Error>>;

fn read_profile(dir: &Path, kind: SourceKind) -> ImportResult<Value> {
    if !kind.matches(dir) {
        return Err(match kind {
            SourceKind::Browser => {
                "Choose a Chrome or Edge profile folder containing a Bookmarks file."
            }
            SourceKind::ICloud => "This profile does not contain the iCloud Bookmarks extension.",
        }
        .into());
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
    Ok(serde_json::from_slice(&data)?)
}

enum Item<'a> {
    Bookmark { url: &'a str, title: &'a str },
    EmptyFolder,
}

fn walk(
    tree: &Value,
    mut visit: impl FnMut(&[&str], Item<'_>) -> ImportResult<()>,
) -> ImportResult<()> {
    fn folder<'a>(
        nodes: &'a [Value],
        path: &mut Vec<&'a str>,
        visit: &mut impl FnMut(&[&str], Item<'_>) -> ImportResult<()>,
    ) -> ImportResult<()> {
        if path.len() > 128 {
            return Err("Bookmark folders exceed 128 levels.".into());
        }
        for node in nodes {
            let name = node["name"].as_str().unwrap_or_default();
            match node["type"].as_str() {
                Some("folder") => {
                    let children = node["children"]
                        .as_array()
                        .ok_or("Invalid bookmark folder.")?;
                    path.push(name);
                    if children.is_empty() {
                        visit(path, Item::EmptyFolder)?;
                    } else {
                        folder(children, path, visit)?;
                    }
                    path.pop();
                }
                Some("url") => {
                    if let Some(url) = node["url"].as_str().filter(|u| {
                        (u.starts_with("https://") || u.starts_with("http://"))
                            && !u.chars().any(char::is_control)
                            && shield::host(u).is_some()
                    }) {
                        visit(
                            path,
                            Item::Bookmark {
                                url,
                                title: if name.is_empty() { url } else { name },
                            },
                        )?;
                    }
                }
                _ => {}
            }
        }
        Ok(())
    }
    let roots = tree["roots"]
        .as_object()
        .ok_or("Invalid browser Bookmarks file.")?;
    for (key, root) in roots {
        let nodes = root["children"]
            .as_array()
            .ok_or("Invalid bookmark root.")?;
        let fallback = match key.as_str() {
            "bookmark_bar" => "Bookmarks bar",
            "other" => "Other bookmarks",
            "synced" => "Mobile bookmarks",
            other => other,
        };
        let name = root["name"]
            .as_str()
            .filter(|name| !name.is_empty())
            .unwrap_or(fallback);
        folder(nodes, &mut vec![name], &mut visit)?;
    }
    Ok(())
}

fn describe(tree: &Value, source: &str, destination: &str) -> ImportResult<String> {
    let mut bookmarks = 0;
    let mut empty = 0;
    let mut samples = Vec::new();
    walk(tree, |path, item| {
        match item {
            Item::Bookmark { title, .. } => {
                bookmarks += 1;
                if samples.len() < 3 {
                    let sample = path
                        .iter()
                        .copied()
                        .chain(std::iter::once(title))
                        .collect::<Vec<_>>()
                        .join(" / ");
                    samples.push(
                        sample
                            .split_whitespace()
                            .collect::<Vec<_>>()
                            .join(" ")
                            .chars()
                            .take(100)
                            .collect::<String>(),
                    );
                }
            }
            Item::EmptyFolder => empty += 1,
        }
        Ok(())
    })?;
    let entries = if bookmarks == 1 {
        "bookmark entry"
    } else {
        "bookmark entries"
    };
    let folders = if empty == 1 {
        "empty folder"
    } else {
        "empty folders"
    };
    let mut label =
        format!("Copy {bookmarks} {entries} and {empty} {folders} from {source} to {destination}?");
    if !samples.is_empty() {
        label.push_str("\n\n");
        label.push_str(&samples.join("\n"));
    }
    if bookmarks > samples.len() {
        label.push_str(&format!("\n+ {} more", bookmarks - samples.len()));
    }
    label.push_str("\n\nExisting bookmarks keep their titles.");
    Ok(label)
}

fn save(db: &mut Connection, profile: i64, tree: &Value) -> ImportResult<Counts> {
    let tx = db.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
    if !tx.query_row(
        "SELECT EXISTS(SELECT 1 FROM profiles WHERE id=?)",
        [profile],
        |row| row.get::<_, bool>(0),
    )? {
        return Err("The destination profile was removed before import.".into());
    }
    let kind = library::namespace(profile, library::BOOK);
    let mut counts = Counts::default();
    walk(tree, |path, item| {
        let folder = serde_json::to_string(path)?;
        match item {
            Item::EmptyFolder => {
                counts.folders += tx
                    .prepare_cached(
                        "INSERT OR IGNORE INTO bookmark_directories(profile,folder) VALUES(?,?)",
                    )?
                    .execute(params![profile, folder])?
            }
            Item::Bookmark { url, title } => {
                counts.added += tx
                    .prepare_cached("INSERT OR IGNORE INTO entries(kind,url,title) VALUES(?,?,?)")?
                    .execute(params![kind, url, title])?;
                counts.locations += tx.prepare_cached("INSERT OR IGNORE INTO bookmark_locations(profile,url,folder) VALUES(?,?,?)")?.execute(params![profile,url,folder])?;
            }
        }
        Ok(())
    })?;
    tx.commit()?;
    Ok(counts)
}

struct Preview {
    tree: Value,
    summary: String,
    database: PathBuf,
    profile: i64,
    kind: SourceKind,
}
enum Outcome {
    Preview(Preview),
    Saved(Counts),
}
pub struct Job {
    result: mpsc::Receiver<std::result::Result<Outcome, String>>,
}

impl App {
    unsafe fn start_bookmark_job(
        &mut self,
        status: &str,
        job: impl FnOnce() -> ImportResult<Outcome> + Send + 'static,
    ) {
        let (send, result) = mpsc::channel();
        std::thread::spawn(move || {
            let _ = send.send(job().map_err(|e| e.to_string()));
        });
        self.bookmark_import = Some(Job { result });
        self.status = status.into();
        SetTimer(Some(self.hwnd), TIMER, 120, None);
        self.invalidate();
    }

    pub(crate) unsafe fn import_browser_bookmarks(
        &mut self,
        x: f32,
        y: f32,
        kind: SourceKind,
    ) -> Result<()> {
        if self.private_folder.is_some() || self.bookmark_import.is_some() {
            return Ok(());
        }
        let base = std::env::var_os("LOCALAPPDATA")
            .map(PathBuf::from)
            .ok_or_else(|| Error::from(E_FAIL))?;
        let options = sources(&base, kind);
        let mut choices: Vec<_> = options.iter().map(|s| s.label.as_str()).collect();
        choices.push("Choose a browser profile folder…");
        if kind == SourceKind::ICloud {
            choices.push("Set up iCloud Bookmarks…");
        }
        let Some(index) = self.choose(x, y, choices.into_iter(), "")? else {
            return Ok(());
        };
        if kind == SourceKind::ICloud && index == options.len() + 1 {
            return self.action(Action::New(SETUP.into()));
        }
        let (directory, source) = if let Some(option) = options.get(index) {
            (option.directory.clone(), option.label.clone())
        } else {
            let Some(folder) =
                self.folder_picker(w!("Choose a Chrome or Edge profile folder"), None)?
            else {
                return Ok(());
            };
            let directory = PathBuf::from(folder);
            let source = directory
                .file_name()
                .unwrap_or_default()
                .to_string_lossy()
                .into_owned();
            (directory, source)
        };
        let database = PathBuf::from(self.library.path().ok_or_else(|| Error::from(E_FAIL))?);
        let profile = self.spaces.profile;
        let destination = self.spaces.profile_name.clone();
        self.start_bookmark_job("Reading browser bookmarks…", move || {
            let tree = read_profile(&directory, kind)?;
            let mut summary = describe(&tree, &source, &destination)?;
            if kind == SourceKind::ICloud {
                summary.push_str(" Local bookmarks are included alongside those synced by iCloud.");
            }
            Ok(Outcome::Preview(Preview {
                tree,
                summary,
                database,
                profile,
                kind,
            }))
        });
        Ok(())
    }

    pub(crate) unsafe fn finish_bookmark_import(&mut self) -> Result<()> {
        let Some(job) = &self.bookmark_import else {
            return Ok(());
        };
        let result = match job.result.try_recv() {
            Ok(r) => r,
            Err(mpsc::TryRecvError::Empty) => return Ok(()),
            Err(_) => Err("The bookmark import stopped unexpectedly.".into()),
        };
        let _ = KillTimer(Some(self.hwnd), TIMER);
        self.bookmark_import = None;
        match result.map_err(|e| Error::new(E_FAIL, e))? {
            Outcome::Preview(preview) => {
                let label = wide(&preview.summary);
                if MessageBoxW(
                    Some(self.hwnd),
                    PCWSTR(label.as_ptr()),
                    preview.kind.title(),
                    MB_OKCANCEL | MB_DEFBUTTON2 | MB_ICONQUESTION,
                ) != IDOK
                {
                    self.status = "Import canceled.".into();
                    self.invalidate();
                    return Ok(());
                }
                self.start_bookmark_job("Importing browser bookmarks…", move || {
                    let mut db = Connection::open_with_flags(
                        preview.database,
                        rusqlite::OpenFlags::SQLITE_OPEN_READ_WRITE,
                    )?;
                    db.busy_timeout(std::time::Duration::from_secs(5))?;
                    Ok(Outcome::Saved(save(
                        &mut db,
                        preview.profile,
                        &preview.tree,
                    )?))
                });
            }
            Outcome::Saved(count) => {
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
            }
        }
        Ok(())
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    fn import(db: &mut Connection, profile: i64, directory: &Path) -> ImportResult<Counts> {
        save(db, profile, &read_profile(directory, SourceKind::ICloud)?)
    }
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
        let list = sources(&base, SourceKind::ICloud);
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
        db.execute("INSERT INTO profiles(id,name) VALUES(7,'Fixture')", [])
            .unwrap();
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
