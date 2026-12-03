use rusqlite::{params, Connection};
pub const BOOK: &str = "aeris://bookmarks";
pub const HIST: &str = "aeris://history";
pub fn panel(url: &str) -> bool {
    matches!(
        url,
        BOOK | HIST
            | crate::download_panel::PAGE
            | crate::welcome::PAGE
            | crate::release_notes::PAGE
    )
}
pub fn open(test: bool) -> rusqlite::Result<Connection> {
    let db = if test {
        Connection::open_in_memory()?
    } else {
        let dir = std::path::PathBuf::from(
            std::env::var_os("LOCALAPPDATA")
                .ok_or(rusqlite::Error::InvalidPath("LOCALAPPDATA".into()))?,
        )
        .join("AerisPrototype");
        std::fs::create_dir_all(&dir).map_err(|_| rusqlite::Error::InvalidPath(dir.clone()))?;
        Connection::open(dir.join("library.sqlite"))?
    };
    // Versions before the master switch always exposed Spaces. Keep their existing setting.
    let previously_had_spaces: bool = db.query_row(
        "SELECT EXISTS(SELECT 1 FROM sqlite_master WHERE type='table' AND name='spaces')",
        [],
        |row| row.get(0),
    )?;
    db.execute_batch("CREATE TABLE IF NOT EXISTS sync_generation(id INTEGER PRIMARY KEY,generation TEXT NOT NULL); CREATE TABLE IF NOT EXISTS bookmark_sync_config(id INTEGER PRIMARY KEY,folder TEXT NOT NULL,device TEXT NOT NULL); CREATE TABLE IF NOT EXISTS bookmark_sync_cache(folder TEXT PRIMARY KEY,ledger TEXT NOT NULL)")?;
    db.execute_batch(
        "CREATE TABLE IF NOT EXISTS desktop_settings(key TEXT PRIMARY KEY,value INTEGER NOT NULL)",
    )?;
    // Record the first-run choice before creating the schema used to recognize older installs.
    db.execute_batch(
        "INSERT OR IGNORE INTO desktop_settings(key,value)
         SELECT 'external_compact', NOT (
             EXISTS(SELECT 1 FROM sqlite_master WHERE type='table' AND name IN ('spaces','session'))
             OR EXISTS(SELECT 1 FROM desktop_settings WHERE key='welcome_complete')
         )",
    )?;
    db.execute_batch("CREATE TABLE IF NOT EXISTS developer_sites(profile INTEGER,host TEXT,enabled INTEGER NOT NULL,PRIMARY KEY(profile,host))")?;
    db.execute_batch("CREATE TABLE IF NOT EXISTS external_link_scope(id INTEGER PRIMARY KEY,salt BLOB NOT NULL);INSERT OR IGNORE INTO external_link_scope VALUES(1,randomblob(32));")?;
    db.execute_batch("CREATE TABLE IF NOT EXISTS site_styles(profile INTEGER NOT NULL,host TEXT NOT NULL,css TEXT NOT NULL,enabled INTEGER NOT NULL,PRIMARY KEY(profile,host))")?;
    db.execute_batch(
        "UPDATE OR IGNORE site_styles SET host=substr(host,5) WHERE host GLOB 'www.*'",
    )?;
    db.execute_batch("CREATE TABLE IF NOT EXISTS site_dusk(profile INTEGER NOT NULL,host TEXT NOT NULL,darken INTEGER NOT NULL,PRIMARY KEY(profile,host))")?;
    db.execute_batch("CREATE TABLE IF NOT EXISTS site_zoom(profile INTEGER NOT NULL,host TEXT NOT NULL,percent INTEGER NOT NULL,PRIMARY KEY(profile,host))")?;
    db.execute_batch("CREATE TABLE IF NOT EXISTS home_tiles(id INTEGER PRIMARY KEY,profile INTEGER NOT NULL,url TEXT NOT NULL,title TEXT NOT NULL,position INTEGER NOT NULL,UNIQUE(profile,url))")?;
    db.execute_batch("CREATE TABLE IF NOT EXISTS hidden_items(profile INTEGER NOT NULL,host TEXT NOT NULL,selector TEXT NOT NULL,PRIMARY KEY(profile,host,selector))")?;
    db.execute_batch("CREATE TABLE IF NOT EXISTS hidden_content(profile INTEGER NOT NULL,host TEXT NOT NULL,family TEXT NOT NULL,identity TEXT NOT NULL,PRIMARY KEY(profile,host,family,identity))")?;
    db.execute_batch(
        "CREATE TABLE IF NOT EXISTS browser_options(name TEXT PRIMARY KEY,value INTEGER NOT NULL)",
    )?;
    db.execute_batch("CREATE TABLE IF NOT EXISTS search_shortcuts(profile INTEGER NOT NULL,keyword TEXT NOT NULL,template TEXT NOT NULL,PRIMARY KEY(profile,keyword))")?;
    db.busy_timeout(std::time::Duration::from_secs(3))?;
    db.execute_batch("CREATE TABLE IF NOT EXISTS blocking_exceptions(profile INTEGER NOT NULL,host TEXT NOT NULL,PRIMARY KEY(profile,host)); CREATE TABLE IF NOT EXISTS popup_exceptions(profile INTEGER NOT NULL,host TEXT NOT NULL,PRIMARY KEY(profile,host))")?;
    db.execute_batch(
        "CREATE TABLE IF NOT EXISTS tab_sharing(id INTEGER PRIMARY KEY,enabled INTEGER NOT NULL,epoch INTEGER NOT NULL); INSERT OR IGNORE INTO tab_sharing VALUES(1,0,0); CREATE TABLE IF NOT EXISTS shared_tabs(id INTEGER PRIMARY KEY AUTOINCREMENT,space INTEGER NOT NULL,epoch INTEGER NOT NULL,url TEXT NOT NULL,group_name TEXT); CREATE TABLE IF NOT EXISTS pins(id INTEGER PRIMARY KEY AUTOINCREMENT,space INTEGER NOT NULL,home TEXT NOT NULL); CREATE TABLE IF NOT EXISTS window_decks(window INTEGER NOT NULL,space INTEGER NOT NULL,deck TEXT NOT NULL,PRIMARY KEY(window,space)); CREATE TABLE IF NOT EXISTS extension_access(profile INTEGER NOT NULL,id TEXT NOT NULL,folder TEXT NOT NULL,template TEXT NOT NULL,sites TEXT NOT NULL,PRIMARY KEY(profile,id)); CREATE TABLE IF NOT EXISTS recent_space(profile INTEGER PRIMARY KEY,space INTEGER NOT NULL); CREATE TABLE IF NOT EXISTS isolated_spaces(space INTEGER PRIMARY KEY); CREATE TABLE IF NOT EXISTS space_colours(space INTEGER PRIMARY KEY,colour INTEGER NOT NULL); CREATE TABLE IF NOT EXISTS profiles(id INTEGER PRIMARY KEY,name TEXT NOT NULL); INSERT OR IGNORE INTO profiles VALUES(1,'Personal'); CREATE TABLE IF NOT EXISTS spaces(id INTEGER PRIMARY KEY,profile INTEGER NOT NULL,name TEXT NOT NULL,deck TEXT); INSERT OR IGNORE INTO spaces VALUES(1,1,'Home',NULL); CREATE TABLE IF NOT EXISTS wallpaper(id INTEGER PRIMARY KEY,jpeg BLOB NOT NULL); CREATE TABLE IF NOT EXISTS session(id INTEGER PRIMARY KEY,state TEXT NOT NULL); CREATE TABLE IF NOT EXISTS entries(kind TEXT,url TEXT,title TEXT,PRIMARY KEY(kind,url));",
    )?;
    db.execute_batch("CREATE TABLE IF NOT EXISTS extension_pins(profile INTEGER NOT NULL,id TEXT NOT NULL,PRIMARY KEY(profile,id))")?;
    db.execute_batch("CREATE TABLE IF NOT EXISTS learned_search_sites(host TEXT PRIMARY KEY,template TEXT NOT NULL)")?;
    db.execute_batch(crate::language_packs::SCHEMA)?;
    db.execute_batch(crate::closed_window::SCHEMA)?;
    db.execute_batch(crate::password_vault::SCHEMA)?;
    db.execute_batch(crate::element_shapes::SCHEMA)?;
    db.execute_batch(crate::download_panel::SCHEMA)?;
    db.execute_batch(crate::download_encoding::SCHEMA)?;
    db.execute_batch(crate::twin_history::SCHEMA)?;
    db.execute_batch(crate::twin_rows::SCHEMA)?;
    db.execute_batch(crate::twin_idle::SCHEMA)?;
    db.execute_batch(crate::workspace_settings::SCHEMA)?;
    db.execute(
        "INSERT OR IGNORE INTO workspace_settings(key,value) VALUES('spaces',?)",
        [previously_had_spaces],
    )?;
    db.execute_batch("CREATE TABLE IF NOT EXISTS link_choices(site TEXT UNIQUE NOT NULL, space INTEGER NOT NULL);
        CREATE TRIGGER IF NOT EXISTS forget_link_space AFTER DELETE ON spaces BEGIN
        DELETE FROM link_choices WHERE space=OLD.id; DELETE FROM space_routes WHERE space=OLD.id; END")?;
    db.execute_batch(crate::spaces_exchange::SCHEMA)?;
    db.execute_batch(crate::spaces::PROFILE_SCHEMA)?;
    db.execute_batch(crate::package_updates::SCHEMA)?;
    db.execute_batch(crate::pin_sharing::SCHEMA)?;
    db.execute_batch(crate::bookmarks_html::SCHEMA)?;
    db.execute_batch("CREATE TABLE IF NOT EXISTS library_revision(id INTEGER PRIMARY KEY,revision INTEGER NOT NULL);
        INSERT OR IGNORE INTO library_revision VALUES(1,0);
        CREATE TRIGGER IF NOT EXISTS new_library_entry AFTER INSERT ON entries BEGIN UPDATE library_revision SET revision=revision+1 WHERE id=1; END;
        CREATE TRIGGER IF NOT EXISTS removed_library_entry AFTER DELETE ON entries BEGIN UPDATE library_revision SET revision=revision+1 WHERE id=1; END;")?;
    crate::site_access::migrate(&db)?;
    crate::home_folder::migrate(&db)?;
    db.execute_batch(crate::local_places::SCHEMA)?;
    db.execute_batch(crate::tab_archive::SCHEMA)?;
    crate::tab_archive::prune(&db)?;
    crate::history_panel::migrate(&db)?;
    db.execute_batch(crate::favicon::SCHEMA)?;
    Ok(db)
}
pub fn save(
    db: &Connection,
    profile: i64,
    kind: &str,
    url: &str,
    title: &str,
) -> rusqlite::Result<()> {
    if !(url.starts_with("https://") || url.starts_with("http://")) {
        return Ok(());
    }
    if kind == HIST {
        // Keep recent-history ordering, including when this page already has a visit counter.
        db.execute(
            "INSERT INTO entries(kind,url,title) VALUES(?1,?2,?3) ON CONFLICT(kind,url)
             DO UPDATE SET title=excluded.title,rowid=excluded.rowid",
            params![namespace(profile, kind), url, title],
        )?;
        return Ok(());
    }
    db.execute(
        "INSERT OR REPLACE INTO entries VALUES(?1,?2,?3)",
        params![namespace(profile, kind), url, title],
    )?;
    Ok(())
}
pub(crate) fn namespace(profile: i64, kind: &str) -> String {
    if profile == 1 {
        kind.into()
    } else {
        format!("{profile}/{kind}")
    }
}
#[cfg(test)]
pub fn clear_history(db: &Connection, profile: i64) -> rusqlite::Result<()> {
    clear_histories(db, &[profile])
}
pub fn clear_histories(db: &Connection, stores: &[i64]) -> rusqlite::Result<()> {
    let tx = db.unchecked_transaction()?;
    if stores.contains(&1) {
        tx.execute("DELETE FROM learned_search_sites", [])?;
    }
    for store in stores {
        tx.execute("DELETE FROM archived_tabs WHERE store=?", [store])?;
        tx.execute("DELETE FROM tab_icons WHERE store=?", [store])?;
        tx.execute("DELETE FROM link_choices WHERE space IN (SELECT s.id FROM spaces s WHERE CASE WHEN EXISTS(SELECT 1 FROM isolated_spaces i WHERE i.space=s.id) THEN -s.id ELSE s.profile END=?1)", [store])?;
        tx.execute(
            "DELETE FROM entries WHERE kind=?",
            [namespace(*store, HIST)],
        )?;
    }
    tx.commit()
}
pub fn complete(
    db: &Connection,
    profile: i64,
    text: &str,
) -> rusqlite::Result<Option<(String, String)>> {
    crate::local_places::complete(db, profile, profile, text)
}
pub(crate) fn escape(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}
pub fn tile_links(db: &Connection, profile: i64) -> rusqlite::Result<String> {
    let mut html = String::new();
    for tile in crate::home_folder::tiles(db, profile)?.into_iter().take(12) {
        html.push_str(&format!(
            "<a href=\"{}\">{}</a>",
            escape(&tile.url),
            escape(&tile.title)
        ));
    }
    Ok(html)
}
pub fn render(
    db: &Connection,
    profile: i64,
    kind: &str,
    control_style: &str,
) -> rusqlite::Result<String> {
    if kind == crate::welcome::PAGE {
        return Ok(crate::welcome::document("Apply", false, 0, control_style));
    }
    if kind == crate::release_notes::PAGE {
        return Ok(crate::release_notes::document(control_style));
    }
    let title = if kind == BOOK { "Bookmarks" } else { "History" };
    let stylesheet = crate::components::INTERNAL_PAGE_CSS;
    let search = crate::keycaps::search_field("library-search", &format!("Search {title}"));
    let mut html = format!(
        r#"<!doctype html><html lang=en><meta charset=utf-8><title>{title}</title><style>{stylesheet}</style><style id=aeris-control-style>{control_style}</style><body class=library><h1>{title}</h1>{search}<main>"#
    );
    let mut query =
        db.prepare("SELECT title,url FROM entries e WHERE kind=?1 AND (?2=0 OR NOT EXISTS(SELECT 1 FROM bookmark_locations f WHERE f.profile=?3 AND f.url=e.url)) ORDER BY rowid DESC LIMIT 2000")?;
    let mut rows = query.query(params![namespace(profile, kind), kind == BOOK, profile])?;
    let mut count = 0;
    if kind == BOOK {
        count += crate::bookmarks_html::render_folders(
            db,
            profile,
            &namespace(profile, kind),
            &mut html,
        )?;
    }
    while let Some(row) = rows.next()? {
        let url: String = row.get(1)?;
        if !url.starts_with("https://") && !url.starts_with("http://") {
            continue;
        }
        let title: String = row.get(0)?;
        let url = escape(&url);
        html.push_str(&format!(
            "<a href=\"{url}\">{}<small>{url}</small></a>",
            escape(&title)
        ));
        count += 1;
    }
    if count == 0 {
        html.push_str(if kind == BOOK {
            "<p>No bookmarks yet. Save a page with <button data-silune-keys=\"Ctrl+Shift+B\" data-tip=\"Use this shortcut on the page you want to bookmark.\">Ctrl+Shift+B</button>.</p>"
        } else {
            "<p>No history yet.</p>"
        });
    }
    html.push_str("</main><script>");
    html.push_str(include_str!("../target/web/library-filter.js"));
    html.push_str("</script>");
    if count == 0 && kind == BOOK {
        crate::keycaps::install_html(&mut html);
    }
    Ok(html)
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn panel_escapes_titles_and_separates_collections() {
        let db = open(true).unwrap();
        save(&db, 1, BOOK, "https://example.com", "<script>").unwrap();
        assert!(render(&db, 1, BOOK, "").unwrap().contains("&lt;script&gt;"));
        assert!(!render(&db, 1, HIST, "").unwrap().contains("example.com"));
    }
}
