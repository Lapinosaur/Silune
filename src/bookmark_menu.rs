//! Share the imported bookmark hierarchy between the sidebar and horizontal line.
use crate::*;
use rusqlite::{params, Connection};

#[derive(Debug)]
pub(crate) struct Bookmark {
    title: String,
    target: Option<String>,
    children: Vec<Bookmark>,
}
impl Bookmark {
    fn folder(title: &str) -> Self {
        Self {
            title: title.into(),
            target: None,
            children: Vec::new(),
        }
    }
    pub(crate) fn write_html(&self, out: &mut String) {
        use std::fmt::Write;
        if let Some(url) = &self.target {
            if url.starts_with("https://") || url.starts_with("http://") {
                let _ = writeln!(
                    out,
                    "<DT><A HREF=\"{}\">{}</A>",
                    library::escape(url),
                    library::escape(&self.title)
                );
            }
        } else {
            let _ = writeln!(
                out,
                "<DT><H3>{}</H3>\n<DL><p>",
                library::escape(&self.title)
            );
            for child in &self.children {
                child.write_html(out);
            }
            out.push_str("</DL><p>\n");
        }
    }
    pub(crate) fn label(&self) -> &str {
        &self.title
    }
    pub(crate) fn url(&self) -> Option<&str> {
        self.target.as_deref()
    }
}
fn folder_children<'a>(mut list: &'a mut Vec<Bookmark>, path: &[String]) -> &'a mut Vec<Bookmark> {
    for name in path {
        let index = list
            .iter()
            .position(|b| b.target.is_none() && b.title == *name)
            .unwrap_or_else(|| {
                list.push(Bookmark::folder(name));
                list.len() - 1
            });
        list = &mut list[index].children;
    }
    list
}
pub(crate) fn load(db: &Connection, profile: i64) -> rusqlite::Result<Vec<Bookmark>> {
    let mut stmt=db.prepare("SELECT e.url,COALESCE(o.label,e.title),f.folder FROM entries e LEFT JOIN bookmark_locations f ON f.profile=? AND e.url=f.url LEFT JOIN home_bookmark_order o ON o.profile=f.profile AND o.url=f.url AND o.folder=f.folder WHERE e.kind=? ORDER BY o.position IS NULL,o.position,CASE WHEN f.folder IS NOT NULL THEN f.rowid ELSE -e.rowid END LIMIT 2000")?;
    let mut rows = stmt.query(params![profile, library::namespace(profile, library::BOOK)])?;
    let mut roots = Vec::new();
    while let Some(row) = rows.next()? {
        let path: Vec<String> = row
            .get::<_, Option<String>>(2)?
            .and_then(|p| serde_json::from_str(&p).ok())
            .unwrap_or_default();
        if path.len() <= 128 {
            let url: String = row.get(0)?;
            let title: String = row.get(1)?;
            folder_children(&mut roots, &path).push(Bookmark {
                title: if title.is_empty() { url.clone() } else { title },
                target: Some(url),
                children: Vec::new(),
            });
        }
    }
    let mut folders = db.prepare(
        "SELECT folder FROM bookmark_directories WHERE profile=? ORDER BY folder LIMIT 2000",
    )?;
    for row in folders.query_map([profile], |r| r.get::<_, String>(0))? {
        if let Ok(path) = serde_json::from_str::<Vec<String>>(&row?) {
            if path.len() <= 128 {
                folder_children(&mut roots, &path);
            }
        }
    }
    Ok(roots)
}
unsafe fn fill_menu<'a>(
    menu: HMENU,
    items: &'a [Bookmark],
    targets: &mut Vec<&'a str>,
) -> Result<()> {
    for entry in items {
        let label = wide(&entry.title.replace('&', "&&"));
        if let Some(url) = entry.url() {
            targets.push(url);
            AppendMenuW(menu, MF_STRING, targets.len(), PCWSTR(label.as_ptr()))?;
        } else {
            let child = CreatePopupMenu()?;
            let result = fill_menu(child, &entry.children, targets).and_then(|()| {
                AppendMenuW(menu, MF_POPUP, child.0 as usize, PCWSTR(label.as_ptr()))
            });
            if let Err(error) = result {
                let _ = DestroyMenu(child);
                return Err(error);
            }
        }
    }
    Ok(())
}
impl App {
    pub(crate) unsafe fn chrome_bookmark_action(
        &self,
        folder: Option<usize>,
        skip: usize,
        x: f32,
        y: f32,
    ) -> Result<Option<Action>> {
        let items = if let Some(index) = folder {
            let Some(entry) = self.chrome_bookmarks.get(index) else {
                return Ok(None);
            };
            if let Some(url) = entry.url() {
                return Ok(Some(Action::Navigate(url.into())));
            }
            &entry.children[..]
        } else {
            &self.chrome_bookmarks[skip.min(self.chrome_bookmarks.len())..]
        };
        if items.is_empty() {
            return Ok(Some(Action::New(library::BOOK.into())));
        }
        let menu = CreatePopupMenu()?;
        let out = (|| -> Result<_> {
            let mut targets = Vec::new();
            fill_menu(menu, items, &mut targets)?;
            if folder.is_none() {
                AppendMenuW(menu, MF_SEPARATOR, 0, PCWSTR::null())?;
                AppendMenuW(menu, MF_STRING, targets.len() + 1, w!("All bookmarks"))?;
            }
            let mut point = POINT {
                x: (x * self.scale) as i32,
                y: (y * self.scale) as i32,
            };
            ClientToScreen(self.hwnd, &mut point).ok()?;
            let selected = TrackPopupMenu(
                menu,
                TPM_RETURNCMD,
                point.x,
                point.y,
                Some(0),
                self.hwnd,
                None,
            )
            .0 as usize;
            Ok(if selected == 0 {
                None
            } else if let Some(url) = targets.get(selected - 1) {
                Some(Action::Navigate((*url).into()))
            } else {
                Some(Action::New(library::BOOK.into()))
            })
        })();
        let _ = DestroyMenu(menu);
        out
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn bookmark_toolbar_builds_nested_profile_scoped_menu() -> rusqlite::Result<()> {
        let db = library::open(true)?;
        db.execute_batch(bookmarks_html::SCHEMA)?;
        for (p, name) in [(1, "Two"), (2, "Private")] {
            library::save(&db, p, library::BOOK, "https://two.test", name)?;
            db.execute(
                "INSERT INTO bookmark_locations VALUES(?,?,?)",
                params![p, "https://two.test", r#"["Work","Reading"]"#],
            )?;
        }
        let root = load(&db, 1)?;
        assert_eq!(root.len(), 1);
        let work = &root[0];
        assert_eq!(work.label(), "Work");
        let read = &work.children[0];
        assert_eq!(read.label(), "Reading");
        assert_eq!(read.children[0].label(), "Two");
        unsafe {
            let menu = CreatePopupMenu().unwrap();
            let mut urls = Vec::new();
            fill_menu(menu, &root, &mut urls).unwrap();
            let first = GetSubMenu(menu, 0);
            let second = GetSubMenu(first, 0);
            assert_eq!(GetMenuItemID(second, 0), 1);
            assert_eq!(urls, ["https://two.test"]);
            DestroyMenu(menu).unwrap();
        }
        Ok(())
    }
}
