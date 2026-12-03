//! Netscape bookmark files are lists of H3 folder names and HTTP(S) links.
//! Read their data directly; no file content is executed or loaded in a WebView.
use crate::library::{self, escape};
use rusqlite::{params, Connection};
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write;

pub const SCHEMA:&str="CREATE TABLE IF NOT EXISTS bookmark_locations(profile INTEGER NOT NULL,url TEXT NOT NULL,folder TEXT NOT NULL,PRIMARY KEY(profile,url,folder)); CREATE TABLE IF NOT EXISTS bookmark_directories(profile INTEGER NOT NULL,folder TEXT NOT NULL,PRIMARY KEY(profile,folder));";
fn items<'a>(v: &'a Value, k: &str) -> &'a [Value] {
    v[k].as_array().map(Vec::as_slice).unwrap_or_default()
}
fn label<'a>(v: &'a Value, k: &str) -> &'a str {
    v[k].as_str().unwrap_or_default()
}
fn folder(out: &mut String, name: &str) {
    let _ = writeln!(out, "<DT><H3>{}</H3>\n<DL><p>", escape(name));
}
fn end(out: &mut String) {
    out.push_str("</DL><p>\n");
}
fn link(out: &mut String, v: &Value) {
    let url = label(v, "url");
    let title = label(v, "title");
    let _ = writeln!(
        out,
        "<DT><A HREF=\"{}\">{}</A>",
        escape(url),
        escape(if title.is_empty() { url } else { title })
    );
}

pub(crate) fn export(db: &Connection, profile: i64, bundle: &Value) -> rusqlite::Result<String> {
    let mut out = spaces(bundle);
    let end_tag = "</DL><p>\n";
    if out.ends_with(end_tag) {
        out.truncate(out.len() - end_tag.len());
    }
    for item in crate::bookmark_menu::load(db, profile)? {
        item.write_html(&mut out);
    }
    end(&mut out);
    Ok(out)
}
pub fn spaces(bundle: &Value) -> String {
    let mut out=String::from("<!DOCTYPE NETSCAPE-Bookmark-file-1>\n<META HTTP-EQUIV=\"Content-Type\" CONTENT=\"text/html; charset=UTF-8\">\n<TITLE>Bookmarks</TITLE>\n<H1>Spaces</H1>\n<DL><p>\n");
    let profiles = items(bundle, "profiles");
    for p in profiles
        .iter()
        .filter(|p| !items(p, "everySpace").is_empty())
    {
        if profiles.len() > 1 {
            folder(&mut out, &format!("Every Space ({})", label(p, "name")))
        } else {
            folder(&mut out, "Every Space")
        }
        for pin in items(p, "everySpace") {
            link(&mut out, pin);
        }
        end(&mut out);
    }
    for space in profiles.iter().flat_map(|p| items(p, "spaces")) {
        folder(&mut out, label(space, "name"));
        let pins = items(space, "pins");
        let folders = items(space, "folders");
        for pin in pins.iter().filter(|p| p["listed"] != true) {
            link(&mut out, pin);
        }
        let known: BTreeSet<_> = folders.iter().map(|f| label(f, "id")).collect();
        let mut children: BTreeMap<&str, Vec<&Value>> = BTreeMap::new();
        for f in folders {
            let parent = label(f, "parent");
            let id = label(f, "id");
            children
                .entry(if parent != id && known.contains(parent) {
                    parent
                } else {
                    ""
                })
                .or_default()
                .push(f);
        }
        let mut rows: BTreeMap<&str, Vec<&Value>> = BTreeMap::new();
        for p in pins.iter().filter(|p| p["listed"] == true) {
            let id = label(p, "folder");
            rows.entry(if known.contains(id) { id } else { "" })
                .or_default()
                .push(p);
        }
        let mut visited = BTreeSet::new();
        let mut stack = children
            .get("")
            .into_iter()
            .flatten()
            .rev()
            .map(|f| (false, *f))
            .collect::<Vec<_>>();
        while let Some((leaving, f)) = stack.pop() {
            let id = label(f, "id");
            if leaving {
                for p in rows.get(id).into_iter().flatten() {
                    link(&mut out, p);
                }
                for post in items(f, "items") {
                    let url = label(post, "url");
                    if crate::navigation::allowed(url) && url != "about:blank" {
                        link(&mut out, post);
                    }
                }
                end(&mut out);
            } else if visited.insert(id) {
                folder(&mut out, label(f, "name"));
                stack.push((true, f));
                stack.extend(
                    children
                        .get(id)
                        .into_iter()
                        .flatten()
                        .rev()
                        .map(|child| (false, *child)),
                );
            }
        }
        for (id, links) in &rows {
            if id.is_empty() || !visited.contains(id) {
                for p in links {
                    link(&mut out, p);
                }
            }
        }
        if !items(space, "tabs").is_empty() {
            folder(&mut out, "Open Tabs");
            for g in items(space, "groups") {
                folder(&mut out, label(g, "name"));
                for t in items(space, "tabs")
                    .iter()
                    .filter(|t| t["group"] == g["id"])
                {
                    link(&mut out, t);
                }
                end(&mut out);
            }
            for t in items(space, "tabs").iter().filter(|t| t["group"].is_null()) {
                link(&mut out, t);
            }
            end(&mut out);
        }
        end(&mut out);
    }
    end(&mut out);
    out
}

fn decode(s: &str) -> String {
    let mut out = String::new();
    let mut rest = s;
    while let Some(n) = rest.find('&') {
        out.push_str(&rest[..n]);
        rest = &rest[n + 1..];
        let len = rest.as_bytes().iter().take(15).position(|v| *v == b';');
        let Some(len) = len else {
            out.push('&');
            continue;
        };
        let entity = &rest[..len];
        let c = match entity {
            "amp" => Some('&'),
            "lt" => Some('<'),
            "gt" => Some('>'),
            "quot" => Some('"'),
            "apos" => Some('\''),
            "nbsp" => Some(' '),
            _ => entity
                .strip_prefix("#x")
                .or_else(|| entity.strip_prefix("#X"))
                .and_then(|v| u32::from_str_radix(v, 16).ok())
                .or_else(|| entity.strip_prefix('#').and_then(|v| v.parse().ok()))
                .and_then(char::from_u32),
        };
        if let Some(c) = c {
            out.push(c);
            rest = &rest[len + 1..];
        } else {
            out.push('&');
        }
    }
    out.push_str(rest);
    out
}

fn href(mut attrs: &str) -> Option<String> {
    while !attrs.trim_start().is_empty() {
        attrs = attrs.trim_start();
        let n = attrs
            .find(|c: char| c.is_ascii_whitespace() || c == '=')
            .unwrap_or(attrs.len());
        let key = &attrs[..n];
        attrs = attrs[n..].trim_start();
        if !attrs.starts_with('=') {
            continue;
        }
        attrs = attrs[1..].trim_start();
        let quote = attrs
            .as_bytes()
            .first()
            .copied()
            .filter(|q| matches!(q, b'\'' | b'"'));
        if quote.is_some() {
            attrs = &attrs[1..];
        }
        let n = attrs
            .find(|c: char| quote.map_or_else(|| c.is_ascii_whitespace(), |q| c == q as char))
            .unwrap_or(attrs.len());
        let value = &attrs[..n];
        attrs = &attrs[n..];
        if quote.is_some() && !attrs.is_empty() {
            attrs = &attrs[1..];
        }
        if key.eq_ignore_ascii_case("href") {
            return Some(decode(value));
        }
    }
    None
}

type ImportResult<T> = Result<T, Box<dyn std::error::Error>>;

fn visit_bookmarks(
    data: &[u8],
    mut visit: impl FnMut(&str, &str, &[Option<String>]) -> ImportResult<()>,
) -> ImportResult<usize> {
    let html = std::str::from_utf8(data)
        .map(str::to_owned)
        .unwrap_or_else(|_| data.iter().map(|b| *b as char).collect());
    let mut stack: Vec<Option<String>> = Vec::new();
    let mut pending = None;
    let mut remaining = html.as_str();
    let mut count = 0;
    let mut found_list = false;
    while let Some(i) = remaining.find('<') {
        remaining = &remaining[i + 1..];
        if remaining.starts_with("!--") {
            remaining = remaining.split_once("-->").map_or("", |(_, s)| s);
            continue;
        }
        let mut quote = 0;
        let Some(close) = remaining.as_bytes().iter().position(|&b| {
            if quote != 0 {
                if b == quote {
                    quote = 0;
                }
                false
            } else if b == b'"' || b == b'\'' {
                quote = b;
                false
            } else {
                b == b'>'
            }
        }) else {
            break;
        };
        let tag = remaining[..close].trim();
        remaining = &remaining[close + 1..];
        let split = tag.find(char::is_whitespace).unwrap_or(tag.len());
        let name = &tag[..split];
        let attrs = &tag[split..];
        if name.eq_ignore_ascii_case("dl") {
            found_list = true;
            stack.push(pending.take());
            if stack.len() > 128 {
                return Err("Bookmark folders exceed 128 levels.".into());
            }
        } else if name.eq_ignore_ascii_case("/dl") {
            stack.pop();
            pending = None;
        } else if name.eq_ignore_ascii_case("h3") {
            let n = remaining.find('<').unwrap_or(remaining.len());
            pending = Some(decode(remaining[..n].trim()));
        } else if name.eq_ignore_ascii_case("a") {
            let Some(url) =
                href(attrs).filter(|u| u.starts_with("https://") || u.starts_with("http://"))
            else {
                continue;
            };
            let n = remaining.find('<').unwrap_or(remaining.len());
            let title = decode(remaining[..n].trim());
            visit(&url, if title.is_empty() { &url } else { &title }, &stack)?;
            count += 1;
        }
    }
    if !found_list || count == 0 {
        return Err("The file contains no HTTP or HTTPS bookmarks.".into());
    }
    Ok(count)
}

pub fn preview(data: &[u8], profile: &str) -> ImportResult<String> {
    let mut examples = Vec::new();
    let count = visit_bookmarks(data, |_, title, path| {
        if examples.len() < 3 {
            let folder = path
                .iter()
                .flatten()
                .map(String::as_str)
                .collect::<Vec<_>>()
                .join(" / ");
            let sample = if folder.is_empty() {
                title.to_owned()
            } else {
                format!("{folder} / {title}")
            };
            examples.push(
                sample
                    .split_whitespace()
                    .collect::<Vec<_>>()
                    .join(" ")
                    .chars()
                    .take(100)
                    .collect::<String>(),
            );
        }
        Ok(())
    })?;
    let noun = if count == 1 { "bookmark" } else { "bookmarks" };
    let mut summary = format!(
        "Add {count} {noun} to {profile}?\n\n{}",
        examples.join("\n")
    );
    if count > examples.len() {
        summary.push_str(&format!("\n+ {} more", count - examples.len()));
    }
    Ok(summary)
}

pub fn import(db: &mut Connection, profile: i64, data: &[u8]) -> ImportResult<usize> {
    let tx = db.transaction()?;
    let count = visit_bookmarks(data, |url, title, stack| {
        library::save(&tx, profile, library::BOOK, url, title)?;
        let path = stack.iter().flatten().collect::<Vec<_>>();
        if !path.is_empty() {
            tx.execute(
                "INSERT OR IGNORE INTO bookmark_locations(profile,url,folder) VALUES(?,?,?)",
                params![profile, url, serde_json::to_string(&path)?],
            )?;
        }
        Ok(())
    })?;
    tx.commit()?;
    Ok(count)
}

pub fn render_folders(
    db: &Connection,
    profile: i64,
    kind: &str,
    out: &mut String,
) -> rusqlite::Result<usize> {
    let mut st=db.prepare("SELECT folder,title,url FROM (SELECT f.folder,COALESCE(o.label,e.title) AS title,e.url,COALESCE(o.position,1000000000+f.rowid) AS ord FROM bookmark_locations f JOIN entries e ON e.kind=?1 AND e.url=f.url LEFT JOIN home_bookmark_order o ON o.profile=f.profile AND o.url=f.url AND o.folder=f.folder WHERE f.profile=?2 UNION ALL SELECT folder,NULL,NULL,0 FROM bookmark_directories WHERE profile=?2) ORDER BY folder,ord LIMIT 2000")?;
    let mut r = st.query(params![kind, profile])?;
    let mut current = Vec::<String>::new();
    let mut count = 0;
    while let Some(row) = r.next()? {
        let raw: String = row.get(0)?;
        let path: Vec<String> = serde_json::from_str(&raw).unwrap_or_default();
        let common = current
            .iter()
            .zip(&path)
            .take_while(|(a, b)| a == b)
            .count();
        for _ in common..current.len() {
            out.push_str("</details>");
        }
        for name in &path[common..] {
            let _ = write!(out, "<details open><summary>{}</summary>", escape(name));
        }
        current = path;
        count += 1;
        let Some(url) = row.get::<_, Option<String>>(2)? else {
            continue;
        };
        let url = escape(&url);
        let _ = write!(
            out,
            "<a href=\"{url}\">{}<small>{url}</small></a>",
            escape(&row.get::<_, String>(1)?)
        );
    }
    for _ in current {
        out.push_str("</details>");
    }
    Ok(count)
}
#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    #[test]
    fn netscape_folders_entities_groups_and_odd_attributes_round_trip() {
        let pin = json!({"title":"Manual <A>","url":"https://example.com/p?a=1&b=2","listed":true,"folder":"child"});
        let bundle = json!({"profiles":[{"name":"P","everySpace":[],"spaces":[{"name":"Research & Development","pins":[pin],"folders":[{"id":"parent","name":"Outer"},{"id":"child","name":"Inner","parent":"parent"}],"groups":[{"id":"r","name":"Notes"}],"tabs":[{"title":"Doc","url":"https://example.com/doc","group":"r"}]}]}]});
        let html = spaces(&bundle);
        assert!(html.contains("Research &amp; Development"));
        assert!(html.contains("Manual &lt;A&gt;"));
        assert!(html.contains("a=1&amp;b=2"));
        let mut db = library::open(true).unwrap();
        assert_eq!(import(&mut db, 1, html.as_bytes()).unwrap(), 2);
        let path: String = db
            .query_row(
                "SELECT folder FROM bookmark_locations WHERE url LIKE '%/p?%'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(
            serde_json::from_str::<Vec<String>>(&path).unwrap(),
            ["Research & Development", "Outer", "Inner"]
        );
        let html = library::render(&db, 1, library::BOOK, "").unwrap();
        assert!(html.contains("<summary>Notes</summary>"));
        let foreign=b"<Dl><p><dT><H3>Files</H3><DL><DT><a ICON='>' HREF='https://x.example/a?x=1&amp;y=2'>Caf&#233;</a><DT><A HREF=javascript:alert(1)>Ignore</A></DL></DL>";
        assert_eq!(import(&mut db, 1, foreign).unwrap(), 1);
        assert!(library::render(&db, 1, library::BOOK, "")
            .unwrap()
            .contains("Café"));
    }
}
