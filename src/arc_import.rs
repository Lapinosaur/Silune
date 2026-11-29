use serde_json::{json, Value};
use std::collections::{BTreeSet, HashMap, HashSet};

use std::io::Read;
use std::path::{Path, PathBuf};

const SIDEBAR: &str = "StorableSidebar.json";

pub(crate) fn installed_sidebar(local: &Path) -> Option<PathBuf> {
    let unpackaged = local.join("Arc").join(SIDEBAR);
    if unpackaged.is_file() {
        return Some(unpackaged);
    }
    let mut packages: Vec<_> = std::fs::read_dir(local.join("Packages"))
        .ok()?
        .flatten()
        .filter(|e| {
            e.file_name()
                .to_string_lossy()
                .starts_with("TheBrowserCompany.Arc_")
        })
        .map(|e| {
            e.path()
                .join("LocalCache")
                .join("Local")
                .join("Arc")
                .join(SIDEBAR)
        })
        .filter(|file| file.is_file())
        .collect();
    packages.sort();
    packages.into_iter().next()
}

pub(crate) fn profile_names(sidebar: &Path) -> HashMap<String, String> {
    fn read(sidebar: &Path) -> Option<HashMap<String, String>> {
        let state = std::fs::File::open(sidebar.parent()?.join("User Data/Local State")).ok()?;
        const LIMIT: u64 = 16 * 1024 * 1024;
        let mut bytes = Vec::new();
        state.take(LIMIT + 1).read_to_end(&mut bytes).ok()?;
        if bytes.len() as u64 > LIMIT {
            return None;
        }
        let state: Value = serde_json::from_slice(&bytes).ok()?;
        Some(
            state
                .pointer("/profile/info_cache")?
                .as_object()?
                .iter()
                .filter_map(|(key, info)| {
                    let name = info["name"].as_str()?.trim();
                    (!name.is_empty()).then(|| (key.clone(), name.chars().take(60).collect()))
                })
                .collect(),
        )
    }
    read(sidebar).unwrap_or_default()
}

fn entries<'a>(node: &'a Value, key: &str) -> &'a [Value] {
    node[key].as_array().map_or(&[], Vec::as_slice)
}

fn profile(node: &Value) -> &str {
    node.pointer("/custom/_0/directoryBasename")
        .or_else(|| node.pointer("/custom/directoryBasename"))
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty())
        .unwrap_or("Default")
}

fn name<'a>(text: &'a Value, fallback: &'a str) -> String {
    text.as_str()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or(fallback)
        .chars()
        .take(300)
        .collect()
}

fn page(text: &Value) -> Option<String> {
    let raw = text.as_str()?;
    let (scheme, rest) = raw.split_once("://")?;
    if !(scheme.eq_ignore_ascii_case("http") || scheme.eq_ignore_ascii_case("https"))
        || raw.chars().any(char::is_control)
        || raw.contains('\\')
    {
        return None;
    }
    let end = rest.find(['/', '?', '#']).unwrap_or(rest.len());
    let host = rest[..end].rsplit('@').next()?;
    if host.is_empty() || host.contains(char::is_whitespace) {
        return None;
    }
    Some(format!(
        "{}://{}{}",
        scheme.to_ascii_lowercase(),
        host,
        &rest[end..]
    ))
}

struct Tree<'a> {
    items: HashMap<&'a str, &'a Value>,
    visited: HashSet<&'a str>,
}

impl<'a> Tree<'a> {
    fn collect(
        &mut self,
        id: &str,
        parent: Option<&str>,
        depth: usize,
        pins: &mut Vec<Value>,
        folders: &mut Vec<Value>,
        shared: bool,
    ) {
        if depth >= 64 {
            return;
        }
        let Some(item) = self.items.get(id).copied() else {
            return;
        };
        for child in entries(item, "childrenIds")
            .iter()
            .filter_map(Value::as_str)
        {
            if self.visited.len() >= 5000 || !self.visited.insert(child) {
                continue;
            }
            let Some(node) = self.items.get(child).copied() else {
                continue;
            };
            if let Some(url) = page(&node["data"]["tab"]["savedURL"]) {
                let fallback = name(&node["data"]["tab"]["savedTitle"], &url);
                pins.push(json!({"url":url,"title":name(&node["title"], &fallback),"listed":!shared,"folder":parent}));
            } else if !shared && node["data"].get("list").is_some() {
                let position = folders.len();
                let start = pins.len();
                folders
                    .push(json!({"id":child,"name":name(&node["title"],"Folder"),"parent":parent}));
                self.collect(child, Some(child), depth + 1, pins, folders, false);
                if start == pins.len() {
                    folders.truncate(position);
                }
            }
        }
    }
}

pub(crate) fn convert(top: &Value) -> Option<Value> {
    let main = entries(&top["sidebar"], "containers")
        .iter()
        .find(|c| c["spaces"].is_array())?;
    let mut tree = Tree {
        items: entries(main, "items")
            .iter()
            .filter_map(|i| Some((i["id"].as_str()?, i)))
            .collect(),
        visited: HashSet::new(),
    };
    let mut profiles = Vec::new();
    let mut order = BTreeSet::new();
    for s in entries(main, "spaces").iter().filter(|s| s.is_object()) {
        let key = profile(&s["profile"]);
        if order.insert(key) {
            profiles.push(json!({"name":key,"everySpace":[],"spaces":[]}));
        }
        let (mut pins, mut folders) = (Vec::new(), Vec::new());
        if let Some(id) = ["newContainerIDs", "containerIDs"].iter().find_map(|k| {
            entries(s, k).windows(2).find_map(|pair| {
                (pair[0] == "pinned" || pair[0].get("pinned").is_some())
                    .then(|| pair[1].as_str())
                    .flatten()
            })
        }) {
            tree.collect(id, None, 0, &mut pins, &mut folders, false);
        }
        let dest = profiles.iter_mut().find(|p| p["name"] == key)?;
        dest["spaces"].as_array_mut()?.push(json!({"name":name(&s["title"],"Space"),"icon":s.pointer("/customInfo/iconType/icon"),"pins":pins,"folders":folders,"tabs":[],"groups":[]}));
    }
    for pair in entries(main, "topAppsContainerIDs").windows(2) {
        if !pair[0].is_object() {
            continue;
        }
        if let (Some(p), Some(id)) = (
            profiles.iter_mut().find(|p| p["name"] == profile(&pair[0])),
            pair[1].as_str(),
        ) {
            tree.collect(
                id,
                None,
                0,
                p["everySpace"].as_array_mut()?,
                &mut Vec::new(),
                true,
            );
        }
    }
    (!profiles.is_empty())
        .then(|| json!({"format":"search-spaces","version":1,"profiles":profiles}))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn arc_recovers_folders_and_favorites_without_reading_today_or_credentials() {
        let input = json!({"sidebar":{"containers":[{"spaces":["space",{"title":"Lab","newContainerIDs":[{"pinned":{}},"pins","unpinned","today"]}],"topAppsContainerIDs":[{"default":{}},"favorites"],"items":[
            {"id":"pins","childrenIds":["folder"]},{"id":"folder","data":{"list":{}},"childrenIds":["folder","valid","invalid"]},
            {"id":"valid","data":{"tab":{"savedURL":"https://name:password@site.test/doc"}}},{"id":"invalid","data":{"tab":{"savedURL":"file:///test"}}},
            {"id":"favorites","childrenIds":["shared"]},{"id":"shared","data":{"tab":{"savedURL":"https://example.org/"}}},
            {"id":"today","childrenIds":["untaken"]},{"id":"untaken","data":{"tab":{"savedURL":"https://today.test/"}}}
        ]}]}});
        let output = convert(&input).unwrap();
        let p = &output["profiles"][0];
        assert_eq!(p["everySpace"][0]["url"], "https://example.org/");
        let s = &p["spaces"][0];
        assert_eq!(s["folders"].as_array().unwrap().len(), 1);
        assert_eq!(s["pins"].as_array().unwrap().len(), 1);
        assert_eq!(s["pins"][0]["url"], "https://site.test/doc");
        assert_eq!(s["pins"][0]["folder"], "folder");
    }
}
