use crate::{home_tiles::Tile, library};
use rusqlite::{params, Connection, OptionalExtension, Transaction, TransactionBehavior};

const DEFAULT_FOLDER: &str = r#"["Home"]"#;
fn folder(db: &Connection, p: i64) -> rusqlite::Result<String> {
    let mut st=db.prepare("SELECT folder FROM bookmark_directories WHERE profile=?1 UNION ALL SELECT folder FROM bookmark_locations WHERE profile=?1 ORDER BY folder")?;
    for row in st.query_map([p], |r| r.get::<_, String>(0))? {
        let raw = row?;
        if serde_json::from_str::<Vec<String>>(&raw)
            .is_ok_and(|path| path.len() == 1 && path[0].trim().eq_ignore_ascii_case("home"))
        {
            return Ok(raw);
        }
    }
    Ok(DEFAULT_FOLDER.to_owned())
}
pub fn tiles(db: &Connection, p: i64) -> rusqlite::Result<Vec<Tile>> {
    let mut q=db.prepare("SELECT f.rowid,COALESCE(NULLIF(o.label,''),NULLIF(e.title,''),e.url),e.url FROM bookmark_locations f JOIN entries e ON e.url=f.url AND e.kind=? LEFT JOIN home_bookmark_order o ON o.profile=f.profile AND o.folder=f.folder AND o.url=f.url WHERE f.profile=? AND f.folder=? ORDER BY o.position IS NULL,o.position,f.rowid")?;
    let mut list = Vec::new();
    for row in q.query_map(
        params![library::namespace(p, library::BOOK), p, folder(db, p)?],
        |r| {
            Ok(Tile {
                id: r.get(0)?,
                title: r.get(1)?,
                url: r.get(2)?,
            })
        },
    )? {
        let item = row?;
        if (item.url.starts_with("https://") || item.url.starts_with("http://"))
            && crate::home_tiles::address(&item.url).is_ok()
        {
            list.push(item);
            if list.len() == 16 {
                break;
            }
        }
    }
    Ok(list)
}
fn put(db: &Connection, p: i64, f: &str, url: &str, name: &str) -> rusqlite::Result<()> {
    let kind = library::namespace(p, library::BOOK);
    // A loose bookmark can coexist with a separate link in Home.
    db.execute("INSERT OR IGNORE INTO bookmark_locations SELECT ?1,?2,'[]' WHERE EXISTS(SELECT 1 FROM entries WHERE kind=?3 AND url=?2) AND NOT EXISTS(SELECT 1 FROM bookmark_locations WHERE profile=?1 AND url=?2)",params![p,url,kind])?;
    db.execute(
        "INSERT OR IGNORE INTO entries VALUES(?,?,?)",
        params![kind, url, name],
    )?;
    db.execute(
        "INSERT OR IGNORE INTO bookmark_directories VALUES(?,?)",
        params![p, f],
    )?;
    db.execute(
        "INSERT OR IGNORE INTO bookmark_locations VALUES(?,?,?)",
        params![p, url, f],
    )?;
    Ok(())
}
fn ranks(db: &Connection, p: i64, f: &str) -> rusqlite::Result<()> {
    // Initialize the sort position of ordinary imported bookmarks in their insertion order.
    db.execute("INSERT OR IGNORE INTO home_bookmark_order(profile,folder,url,position) SELECT ?1,?2,url,(SELECT COALESCE(MAX(position),0) FROM home_bookmark_order WHERE profile=?1 AND folder=?2)+row_number() OVER(ORDER BY rowid) FROM bookmark_locations WHERE profile=?1 AND folder=?2 AND url NOT IN (SELECT url FROM home_bookmark_order WHERE profile=?1 AND folder=?2)",params![p,f])?;
    Ok(())
}
pub fn migrate(db: &Connection) -> rusqlite::Result<()> {
    let tx = Transaction::new_unchecked(db, TransactionBehavior::Immediate)?;
    tx.execute_batch("CREATE TABLE IF NOT EXISTS home_bookmark_order(profile INTEGER NOT NULL,folder TEXT NOT NULL,url TEXT NOT NULL,position INTEGER NOT NULL,label TEXT,PRIMARY KEY(profile,folder,url));
    CREATE TABLE IF NOT EXISTS home_favicons(profile INTEGER NOT NULL,url TEXT NOT NULL,icon BLOB NOT NULL,PRIMARY KEY(profile,url));
    CREATE TRIGGER IF NOT EXISTS discard_home_icon AFTER DELETE ON bookmark_locations BEGIN DELETE FROM home_favicons WHERE profile=OLD.profile AND url=OLD.url AND NOT EXISTS(SELECT 1 FROM bookmark_locations WHERE profile=OLD.profile AND url=OLD.url);END;
    CREATE TABLE IF NOT EXISTS home_tile_migrations(version INTEGER PRIMARY KEY);
    CREATE TRIGGER IF NOT EXISTS remove_home_order AFTER DELETE ON bookmark_locations BEGIN DELETE FROM home_bookmark_order WHERE profile=OLD.profile AND folder=OLD.folder AND url=OLD.url;END;")?;
    if tx.query_row(
        "SELECT EXISTS(SELECT 1 FROM home_tile_migrations WHERE version=1)",
        [],
        |r| r.get::<_, bool>(0),
    )? {
        return tx.commit();
    }
    tx.execute("INSERT OR IGNORE INTO desktop_settings(key,value) SELECT 'home.tiles',json_extract(state,'$.home_tiles_enabled') FROM session WHERE id=1 AND json_valid(state) AND json_type(state,'$.home_tiles_enabled') IN ('true','false')",[])?;
    let mut q =
        tx.prepare("SELECT profile,url,title FROM home_tiles ORDER BY profile,position,id")?;
    let old = q
        .query_map([], |r| {
            Ok((
                r.get::<_, i64>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, String>(2)?,
            ))
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    drop(q);
    for (p, url, title) in old {
        let f = folder(&tx, p)?;
        put(&tx, p, &f, &url, &title)?;
        tx.execute("INSERT INTO home_bookmark_order(profile,folder,url,position,label) SELECT ?1,?2,?3,COALESCE(MAX(position),0)+1,?4 FROM home_bookmark_order WHERE profile=?1 AND folder=?2",params![p,f,url,title])?;
    }
    tx.execute("INSERT INTO home_tile_migrations VALUES(1)", [])?;
    tx.commit()
}
pub fn add(db: &Connection, p: i64, url: &str, title: &str) -> rusqlite::Result<bool> {
    let tx = Transaction::new_unchecked(db, TransactionBehavior::Immediate)?;
    let f = folder(&tx, p)?;
    let sites = tiles(&tx, p)?;
    if sites.len() >= 12 || sites.iter().any(|t| t.url == url) {
        return Ok(false);
    }
    put(&tx, p, &f, url, title)?;
    ranks(&tx, p, &f)?;
    tx.execute(
        "UPDATE home_bookmark_order SET label=? WHERE profile=? AND folder=? AND url=?",
        params![title, p, f, url],
    )?;
    tx.commit()?;
    Ok(true)
}
fn remove_location(tx: &Connection, p: i64, f: &str, url: &str) -> rusqlite::Result<()> {
    tx.execute(
        "DELETE FROM bookmark_locations WHERE profile=? AND folder=? AND url=?",
        params![p, f, url],
    )?;
    tx.execute("DELETE FROM entries WHERE kind=?1 AND url=?2 AND NOT EXISTS(SELECT 1 FROM bookmark_locations WHERE profile=?3 AND url=?2)",params![library::namespace(p,library::BOOK),url,p])?;
    Ok(())
}
pub fn edit(
    db: &Connection,
    p: i64,
    id: i64,
    title: Option<&str>,
    new_url: Option<&str>,
) -> rusqlite::Result<bool> {
    let tx = Transaction::new_unchecked(db, TransactionBehavior::Immediate)?;
    let f = folder(&tx, p)?;
    let Some(site) = tiles(&tx, p)?.into_iter().find(|t| t.id == id) else {
        return Ok(false);
    };
    ranks(&tx, p, &f)?;
    match (title, new_url) {
        (_, Some(new)) if new != site.url => {
            if tx
                .query_row(
                    "SELECT 1 FROM bookmark_locations WHERE profile=? AND folder=? AND url=?",
                    params![p, f, new],
                    |_| Ok(()),
                )
                .optional()?
                .is_some()
            {
                return Ok(false);
            }
            let rank: i64 = tx.query_row(
                "SELECT position FROM home_bookmark_order WHERE profile=? AND folder=? AND url=?",
                params![p, f, site.url],
                |r| r.get(0),
            )?;
            let label = title.unwrap_or(&site.title);
            put(&tx, p, &f, new, label)?;
            tx.execute(
                "INSERT INTO home_bookmark_order VALUES(?,?,?,?,?)",
                params![p, f, new, rank, label],
            )?;
            remove_location(&tx, p, &f, &site.url)?;
        }
        (Some(name), _) => {
            tx.execute("UPDATE entries SET title=?1 WHERE kind=?2 AND url=?3 AND NOT EXISTS(SELECT 1 FROM bookmark_locations WHERE profile=?4 AND url=?3 AND folder!=?5)",params![name,library::namespace(p,library::BOOK),site.url,p,f])?;
            tx.execute(
                "UPDATE home_bookmark_order SET label=? WHERE profile=? AND folder=? AND url=?",
                params![name, p, f, site.url],
            )?;
        }
        (None, None) => remove_location(&tx, p, &f, &site.url)?,
        _ => {}
    }
    tx.commit()?;
    Ok(true)
}
pub fn reorder(db: &Connection, p: i64, from: i64, to: i64) -> rusqlite::Result<()> {
    let tx = Transaction::new_unchecked(db, TransactionBehavior::Immediate)?;
    let f = folder(&tx, p)?;
    ranks(&tx, p, &f)?;
    let mut items = tiles(&tx, p)?;
    let (Some(a), Some(b)) = (
        items.iter().position(|t| t.id == from),
        items.iter().position(|t| t.id == to),
    ) else {
        return Ok(());
    };
    // Keep the positions of non-tile bookmarks intact.
    let mut positions = Vec::<i64>::new();
    for t in &items {
        positions.push(tx.query_row(
            "SELECT position FROM home_bookmark_order WHERE profile=? AND folder=? AND url=?",
            params![p, f, t.url],
            |r| r.get(0),
        )?);
    }
    let item = items.remove(a);
    items.insert(b, item);
    for (t, pos) in items.iter().zip(positions) {
        tx.execute(
            "UPDATE home_bookmark_order SET position=? WHERE profile=? AND folder=? AND url=?",
            params![pos, p, f, t.url],
        )?;
    }
    tx.commit()
}
pub fn open_private_source() -> Option<(Connection, i64)> {
    let path = std::path::PathBuf::from(std::env::var_os("LOCALAPPDATA")?)
        .join("AerisPrototype")
        .join("library.sqlite");
    let db = Connection::open_with_flags(path, rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY).ok()?;
    let profile = std::env::args()
        .skip_while(|a| a != "--home-profile")
        .nth(1)
        .and_then(|a| a.parse::<i64>().ok())
        .unwrap_or(1);
    // Older standalone private launches can precede migration of the regular profile.
    if !db
        .query_row(
            "SELECT EXISTS(SELECT 1 FROM sqlite_master WHERE name='home_bookmark_order')",
            [],
            |r| r.get::<_, bool>(0),
        )
        .ok()?
    {
        return None;
    }
    Some((db, profile))
}
pub(crate) unsafe fn icon_bytes(stream: &crate::IStream) -> Option<Vec<u8>> {
    use crate::{STREAM_SEEK_END, STREAM_SEEK_SET};
    let mut length = 0;
    stream.Seek(0, STREAM_SEEK_END, Some(&mut length)).ok()?;
    stream.Seek(0, STREAM_SEEK_SET, None).ok()?;
    if length == 0 || length > 128 * 1024 {
        return None;
    }
    let mut bytes = vec![0; length as usize];
    let mut read = 0;
    stream
        .Read(
            bytes.as_mut_ptr().cast(),
            bytes.len() as u32,
            Some(&mut read),
        )
        .ok()
        .ok()?;
    (u64::from(read) == length).then_some(bytes)
}
#[cfg(test)]
mod tests {
    use super::*;
    use crate::{bookmarks_html, workspace_sync};
    fn web(n: usize) -> String {
        format!("https://site{n}.example/")
    }
    #[test]
    fn legacy_migration_is_idempotent_and_keeps_existing_titles_and_profiles(
    ) -> rusqlite::Result<()> {
        let db = library::open(true)?;
        db.execute("DELETE FROM home_tile_migrations", [])?;
        db.execute(
            "INSERT INTO bookmark_directories VALUES(1,?)",
            [r#"[" hOme "]"#],
        )?;
        library::save(&db, 1, library::BOOK, &web(2), "Original")?;
        db.execute("INSERT INTO home_tiles VALUES(10,1,?,'Second',20),(11,1,?,'First',10),(12,2,?,'Work',1)",params![web(2),web(1),web(3)])?;
        migrate(&db)?;
        migrate(&db)?;
        assert_eq!(
            tiles(&db, 1)?.iter().map(|t| &t.title).collect::<Vec<_>>(),
            ["First", "Second"]
        );
        assert_eq!(tiles(&db, 2)?[0].title, "Work");
        assert_eq!(
            db.query_row(
                "SELECT title FROM entries WHERE url=? AND kind=? ",
                params![web(2), library::BOOK],
                |r| r.get::<_, String>(0)
            )?,
            "Original"
        );
        let id = tiles(&db, 1)?[1].id;
        assert!(edit(&db, 1, id, None, None)?);
        migrate(&db)?;
        assert_eq!(tiles(&db, 1)?.len(), 1);
        let html = library::render(&db, 1, library::BOOK, "")?;
        assert!(html.contains("Original") && html.contains("First"));
        assert_eq!(html.matches("<summary> hOme </summary>").count(), 1);
        Ok(())
    }
    #[test]
    fn bookmark_edits_export_and_import_order_round_trip() -> Result<(), Box<dyn std::error::Error>>
    {
        let db = library::open(true)?;
        for n in 0..3 {
            assert!(add(&db, 1, &web(n), &format!("Site {n}"))?);
        }
        let old = tiles(&db, 1)?;
        reorder(&db, 1, old[2].id, old[0].id)?;
        assert!(edit(&db, 1, old[0].id, Some("Changed & kept"), None)?);
        assert!(edit(&db, 1, old[1].id, None, Some(&web(5)))?);
        let bundle = serde_json::json!({});
        let exported = bookmarks_html::export(&db, 1, &bundle)?;
        let actual = tiles(&db, 1)?;
        assert_eq!(
            actual.iter().map(|t| t.url.clone()).collect::<Vec<_>>(),
            vec![web(2), web(0), web(5)]
        );
        assert!(exported.contains("<H3>Home</H3>") && exported.contains("Changed &amp; kept"));
        let mut again = library::open(true)?;
        bookmarks_html::import(&mut again, 2, exported.as_bytes())?;
        let imported = tiles(&again, 2)?;
        assert_eq!(
            actual
                .iter()
                .map(|t| (&t.title, &t.url))
                .collect::<Vec<_>>(),
            imported
                .iter()
                .map(|t| (&t.title, &t.url))
                .collect::<Vec<_>>()
        );
        assert!(tiles(&again, 1)?.is_empty());
        let records = workspace_sync::snapshot(&db)?;
        assert!(
            records
                .iter()
                .filter(|(k, _)| k.contains("homeorder"))
                .count()
                == 3
        );
        for (k, v) in records.iter().filter(|(k, _)| k.contains("homeorder")) {
            assert!(workspace_sync::valid(k, Some(v)));
        }
        Ok(())
    }
    #[test]
    fn read_only_private_view_keeps_only_its_profile_and_rejects_writes() -> rusqlite::Result<()> {
        let original = library::open(true)?;
        add(&original, 1, &web(1), "Personal")?;
        add(&original, 2, &web(2), "Work")?;
        let path = std::env::temp_dir().join(format!("Aeris-home-{:032x}.sqlite", unsafe {
            crate::CoCreateGuid().unwrap().to_u128()
        }));
        original.execute("VACUUM INTO ?", [path.to_string_lossy().as_ref()])?;
        let db = Connection::open_with_flags(&path, rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY)?;
        let visible = tiles(&db, 2)?;
        assert_eq!(visible.len(), 1);
        assert_eq!(visible[0].title, "Work");
        assert!(add(&db, 2, &web(3), "Leak").is_err());
        drop(db);
        std::fs::remove_file(path).unwrap();
        Ok(())
    }
    #[test]
    fn plain_grid_limits_direct_web_bookmarks_to_sixteen() -> rusqlite::Result<()> {
        let db = library::open(true)?;
        for n in 0..19 {
            put(&db, 1, DEFAULT_FOLDER, &web(n), &format!("Tile {n}"))?;
        }
        put(&db, 1, r#"["Home","Nested"]"#, &web(99), "Nested")?;
        assert!(!add(&db, 1, &web(25), "Too many")?);
        let set = tiles(&db, 1)?;
        assert_eq!(set.len(), 16);
        assert_eq!(set.last().unwrap().url, web(15));
        Ok(())
    }
}
