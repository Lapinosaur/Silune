use crate::library::{namespace, BOOK, HIST};
use rusqlite::{params, Connection};
use std::collections::HashMap;

pub(crate) const SCHEMA: &str = "
CREATE TABLE IF NOT EXISTS visit_counts(kind TEXT NOT NULL,url TEXT NOT NULL,count INTEGER NOT NULL,last INTEGER NOT NULL,PRIMARY KEY(kind,url));
CREATE TRIGGER IF NOT EXISTS first_page_visit AFTER INSERT ON entries
WHEN NEW.kind='aeris://history' OR NEW.kind GLOB '*/aeris://history' BEGIN
    INSERT OR REPLACE INTO visit_counts(kind,url,count,last) VALUES(NEW.kind,NEW.url,1,unixepoch());
END;
CREATE TRIGGER IF NOT EXISTS erase_visit_count AFTER DELETE ON entries BEGIN
    DELETE FROM visit_counts WHERE kind=OLD.kind AND url=OLD.url;
END;";

struct Place {
    url: String,
    address: String,
    key: String,
    fit: f64,
    visited: bool,
    order: i64,
    bookmark_prefix: bool,
}

fn searchable(s: &str) -> String {
    let lower = s.to_lowercase();
    let bare = lower
        .strip_prefix("https://")
        .or_else(|| lower.strip_prefix("http://"))
        .unwrap_or(&lower);
    bare.strip_prefix("www.").unwrap_or(bare).to_string()
}

fn word_prefix(haystack: &str, needle: &str) -> bool {
    haystack
        .split(|ch: char| !ch.is_alphanumeric())
        .any(|word| word.starts_with(needle))
}

fn ranked(
    db: &Connection,
    store: i64,
    profile: i64,
    typed: &str,
    literal_phrase: bool,
) -> rusqlite::Result<Vec<Place>> {
    let needle = searchable(typed.trim());
    if needle.is_empty() {
        return Ok(Vec::new());
    }
    let words: Vec<_> = needle.split_whitespace().collect();
    let history = namespace(store, HIST);
    let mut stmt = db.prepare_cached("SELECT e.url,e.title,e.kind,e.rowid,COALESCE(v.count,1),MAX(0,unixepoch()-COALESCE(v.last,unixepoch())) FROM entries e LEFT JOIN visit_counts v ON v.kind=e.kind AND v.url=e.url WHERE e.kind IN (?1,?2)")?;
    let mut rows = stmt.query(params![history, namespace(profile, BOOK)])?;
    let mut weights = HashMap::<String, f64>::new();
    let mut offers = HashMap::<String, Place>::new();
    while let Some(row) = rows.next()? {
        let mut url: String = row.get(0)?;
        if crate::navigation::google_verification_home(&url).is_some() {
            continue;
        }
        let visited = row.get::<_, String>(2)? == history;
        if visited {
            if let Some(fragment) = url.find('#') {
                url.truncate(fragment);
            }
        }
        let Some((_, address)) = url.split_once("://") else {
            continue;
        };
        let address = if address.ends_with('/') && address.matches('/').count() == 1 {
            &address[..address.len() - 1]
        } else {
            address
        };
        let key = searchable(address);
        let order = row.get(3)?;
        if visited {
            let count: i64 = row.get(4)?;
            let age: i64 = row.get(5)?;
            let weight = (count as f64) * (-(age as f64) / (30.0 * 86400.0)).exp();
            let page = key.trim_end_matches('/');
            let path = page.split('?').next().unwrap_or(page);
            for (i, _) in path.match_indices('/') {
                *weights.entry(page[..i].to_owned()).or_default() += weight;
            }
            if path != page {
                *weights.entry(path.to_owned()).or_default() += weight;
            }
            *weights.entry(page.to_owned()).or_default() += weight;
        }
        let title = row.get::<_, String>(1)?.to_lowercase();
        let text = format!("{title} {key}");
        if (literal_phrase && !text.contains(&needle))
            || !words.iter().all(|word| text.contains(word))
        {
            continue;
        }
        let host = key.split(['/', '?']).next().unwrap_or(&key);
        let fit = if key.starts_with(&needle) {
            4.0
        } else if word_prefix(host, &needle) {
            3.0
        } else if needle.chars().count() < 3 {
            continue;
        } else if words.iter().all(|w| word_prefix(&text, w)) {
            2.0
        } else {
            1.0
        };
        let address = address.to_owned();
        let place = offers.entry(url.clone()).or_insert_with(|| Place {
            url,
            address,
            key,
            fit,
            visited,
            order,
            bookmark_prefix: !visited && title.starts_with(&needle),
        });
        place.fit = place.fit.max(fit);
        place.visited |= visited;
        place.bookmark_prefix |= !visited && title.starts_with(&needle);
        place.order = place.order.max(order);
    }
    let mut results: Vec<_> = offers.into_values().collect();
    let score = |p: &Place| {
        p.fit
            * (2.0
                + weights
                    .get(p.key.trim_end_matches('/'))
                    .copied()
                    .unwrap_or_default())
            .ln()
    };
    results.sort_by(|a, b| {
        score(b)
            .total_cmp(&score(a))
            .then(b.bookmark_prefix.cmp(&a.bookmark_prefix))
            .then(a.key.len().cmp(&b.key.len()))
            .then(b.order.cmp(&a.order))
            .then(a.url.cmp(&b.url))
    });
    results.truncate(5);
    Ok(results)
}

pub fn matches(
    db: &Connection,
    store: i64,
    profile: i64,
    typed: &str,
) -> rusqlite::Result<Vec<String>> {
    Ok(ranked(db, store, profile, typed, false)?
        .into_iter()
        .map(|p| p.url)
        .collect())
}

// The floating tab picker reserves its first rows for open tabs. Its supplementary
// library results match the entered phrase, so an unrelated visit cannot displace them.
pub fn tab_picker_matches(
    db: &Connection,
    store: i64,
    profile: i64,
    text: &str,
) -> rusqlite::Result<Vec<String>> {
    Ok(ranked(db, store, profile, text, true)?
        .into_iter()
        .map(|p| p.url)
        .collect())
}

pub fn complete(
    db: &Connection,
    store: i64,
    profile: i64,
    text: &str,
) -> rusqlite::Result<Option<(String, String)>> {
    let mut options = ranked(db, store, profile, text, false)?;
    let single = text.chars().count() == 1;
    if single {
        options.truncate(1);
    }
    // A bookmark may share its address with a visit. Prefer the visited options for inline completion.
    options.sort_by_key(|p| !p.visited);
    for place in options {
        if single && (!place.visited || place.address.contains(['/', '?', '#'])) {
            continue;
        }
        let bare = place.address.strip_prefix("www.").unwrap_or(&place.address);
        let full = text.contains("://").then_some(place.url.as_str());
        for candidate in full.into_iter().chain([place.address.as_str(), bare]) {
            if candidate.len() <= text.len() {
                continue;
            }
            // Hostnames are case-insensitive. A typed path must still identify the stored page.
            let authority_start = candidate.find("://").map_or(0, |index| index + 3);
            let authority_end = candidate[authority_start..]
                .find(['/', '?', '#'])
                .map(|index| index + authority_start)
                .unwrap_or(candidate.len());
            if text.len() > authority_end
                && candidate.get(authority_end..text.len()) != text.get(authority_end..)
            {
                continue;
            }
            if candidate
                .get(..text.len())
                .is_some_and(|prefix| prefix.to_lowercase() == text.to_lowercase())
            {
                return Ok(Some((
                    format!("{text}{}", &candidate[text.len()..]),
                    place.url.clone(),
                )));
            }
        }
    }
    Ok(None)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::library;

    #[test]
    fn past_google_challenges_do_not_win_address_bar_matches() {
        let db = library::open(true).unwrap();
        let stale = "https://www.google.com/sorry/index?continue=orchids&q=old";
        let results = "https://www.google.com/search?q=orchids";
        library::save(&db, 1, HIST, results, "Orchids").unwrap();
        library::save(&db, 1, HIST, stale, "Orchids").unwrap();
        assert_eq!(matches(&db, 1, 1, "orchids").unwrap(), [results]);
        assert_eq!(tab_picker_matches(&db, 1, 1, "orchids").unwrap(), [results]);
        assert!(complete(&db, 1, 1, "google.com/sorry").unwrap().is_none());
    }

    #[test]
    fn visit_counts_decay_breadcrumbs_and_erasure() {
        let db = library::open(true).unwrap();
        let front = "https://www.field.test/";
        let detail = "https://www.field.test/Journal";
        let stale = "https://field-old.test/";
        let competitor = "https://field-new.test/";
        for (url, n) in [(front, 1), (detail, 8), (stale, 14), (competitor, 3)] {
            for _ in 0..n {
                library::save(&db, 1, HIST, url, "Field notes").unwrap();
            }
        }
        db.execute(
            "UPDATE visit_counts SET last=unixepoch()-86400*365 WHERE url=?",
            [stale],
        )
        .unwrap();
        library::save(&db, 2, HIST, "https://field-other.test/", "Field").unwrap();
        assert_eq!(matches(&db, 1, 1, "fi").unwrap()[0], front);
        assert_eq!(
            complete(&db, 1, 1, "f").unwrap(),
            Some(("field.test".into(), front.into()))
        );
        assert!(complete(&db, 1, 1, "field.test/j").unwrap().is_none());
        assert_eq!(
            complete(&db, 1, 1, "field.test/J").unwrap().unwrap().1,
            detail
        );
        assert_eq!(
            matches(&db, 2, 2, "fi").unwrap(),
            ["https://field-other.test/"]
        );
        library::clear_history(&db, 1).unwrap();
        assert!(matches(&db, 1, 1, "field").unwrap().is_empty());
        let count: i64 = db
            .query_row("SELECT count(*) FROM visit_counts", [], |row| row.get(0))
            .unwrap();
        assert_eq!(count, 1);
    }

    #[test]
    fn legacy_rows_and_bookmarks_remain_available_without_stats() {
        let db = library::open(true).unwrap();
        db.execute(
            "INSERT INTO entries VALUES(?,'https://archive.test/','Archive')",
            [HIST],
        )
        .unwrap();
        db.execute("DELETE FROM visit_counts", []).unwrap();
        for n in 0..300 {
            library::save(&db, 1, HIST, &format!("https://noise.test/{n}"), "Other").unwrap();
        }
        library::save(&db, 1, BOOK, "https://bookmark.test/", "Marker").unwrap();
        assert_eq!(
            complete(&db, 1, 1, "ar").unwrap().unwrap().1,
            "https://archive.test/"
        );
        assert!(complete(&db, 1, 1, "b").unwrap().is_none());
        let section = "https://manual.test/docs#options";
        library::save(&db, 1, BOOK, section, "Archived section").unwrap();
        assert_eq!(matches(&db, 1, 1, "archived section").unwrap(), [section]);
        assert_eq!(
            complete(&db, 1, 1, "manual.test/docs#").unwrap().unwrap().1,
            section
        );
        assert_eq!(
            complete(&db, -2, 1, "bo").unwrap().unwrap().1,
            "https://bookmark.test/"
        );
    }
}
