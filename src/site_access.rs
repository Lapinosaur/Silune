use crate::*;
use serde_json::{json, Value};
use std::{collections::BTreeSet, fs, path::Path};

fn invalid(message: &str) -> Error {
    Error::new(E_INVALIDARG, message)
}
fn io(e: std::io::Error) -> Error {
    Error::new(E_FAIL, e.to_string())
}

pub(crate) fn hosts(input: &str) -> Result<BTreeSet<String>> {
    input
        .split(',')
        .map(|part| {
            let host = part.trim().to_ascii_lowercase();
            if host.is_empty()
                || host.len() > 253
                || !host.split('.').all(|l| {
                    !l.is_empty()
                        && l.len() <= 63
                        && !l.starts_with('-')
                        && !l.ends_with('-')
                        && l.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'-')
                })
            {
                Err(invalid(
                    "Enter exact hostnames separated by commas (for example, example.com).",
                ))
            } else {
                Ok(host)
            }
        })
        .collect()
}

fn intersect(pattern: &str, site: &str) -> Option<String> {
    let pattern = if pattern == "<all_urls>" {
        "*://*/*"
    } else {
        pattern
    };
    let (scheme, tail) = pattern.split_once("://")?;
    if !matches!(scheme, "*" | "http" | "https") {
        return None;
    }
    let (host, path) = tail.split_once('/')?;
    let host = host.to_ascii_lowercase();
    if host == "*"
        || host == site
        || host.strip_prefix("*.").is_some_and(|base| {
            site == base
                || site
                    .strip_suffix(base)
                    .is_some_and(|prefix| prefix.ends_with('.'))
        })
    {
        Some(format!("{scheme}://{site}/{path}"))
    } else {
        None
    }
}

fn scoped_matches(patterns: &Value, allowed: &BTreeSet<String>) -> Result<BTreeSet<String>> {
    let mut result = BTreeSet::new();
    for pattern in patterns
        .as_array()
        .ok_or_else(|| invalid("Expected a list of extension match patterns."))?
    {
        let pattern = pattern
            .as_str()
            .ok_or_else(|| invalid("Invalid extension match pattern."))?;
        result.extend(allowed.iter().filter_map(|site| intersect(pattern, site)));
    }
    Ok(result)
}

fn validate(manifest: &Value) -> Result<&serde_json::Map<String, Value>> {
    let source = manifest
        .as_object()
        .ok_or_else(|| invalid("Invalid extension manifest."))?;
    let metadata = [
        "manifest_version",
        "name",
        "version",
        "description",
        "version_name",
        "icons",
        "author",
        "homepage_url",
        "content_scripts",
        "permissions",
        "options_page",
        "options_ui",
        "optional_permissions",
        "background",
        "host_permissions",
        "optional_host_permissions",
        "action",
    ];
    if manifest["manifest_version"] != 3
        || source.keys().any(|key| !metadata.contains(&key.as_str()))
        || ["permissions", "optional_permissions"]
            .iter()
            .filter_map(|key| source.get(*key))
            .any(|p| {
                !p.as_array().is_some_and(|v| {
                    v.iter().all(|p| {
                        matches!(
                            p.as_str(),
                            Some("storage" | "scripting" | "contextMenus" | "activeTab")
                        )
                    })
                })
            })
    {
        return Err(invalid("This Manifest V3 extension requests capabilities outside the supported site access controls."));
    }
    Ok(source)
}
pub(crate) const ALL_REQUESTED: &str = "<all_requested>";

pub(crate) fn policy_manifest(template: &Value, sites: &str) -> Result<(Value, String)> {
    if sites == ALL_REQUESTED {
        validate(template)?;
        return Ok((template.clone(), sites.to_owned()));
    }
    let allowed = if sites.is_empty() {
        BTreeSet::new()
    } else {
        hosts(sites)?
    };
    Ok((
        restrict(template, &allowed)?,
        allowed.into_iter().collect::<Vec<_>>().join(", "),
    ))
}
pub(crate) fn restrict(manifest: &Value, allowed: &BTreeSet<String>) -> Result<Value> {
    let source = validate(manifest)?;
    let mut result = manifest.clone();
    result.as_object_mut().unwrap().remove("icons");
    let on_click = allowed.is_empty();
    if !on_click {
        for key in ["permissions", "optional_permissions"] {
            if let Some(permissions) = result.get_mut(key).and_then(Value::as_array_mut) {
                permissions.retain(|p| p != "activeTab");
            }
        }
    }
    if on_click {
        let permissions = manifest["permissions"].as_array();
        if !permissions.is_some_and(|p| p.contains(&json!("activeTab")))
            || manifest["background"]["service_worker"].as_str().is_none()
        {
            return Err(invalid(
                "On-click mode requires an activeTab extension with a service worker.",
            ));
        }
        if !permissions.unwrap().contains(&json!("contextMenus")) {
            if !manifest["action"].is_object()
                || manifest["action"]["default_popup"]
                    .as_str()
                    .is_some_and(|s| !s.is_empty())
            {
                return Err(invalid(
                    "Choose an extension with a page menu or a click action without a popup.",
                ));
            }
            result["permissions"]
                .as_array_mut()
                .unwrap()
                .push(json!("contextMenus"));
        }
        result.as_object_mut().unwrap().remove("host_permissions");
        result
            .as_object_mut()
            .unwrap()
            .remove("optional_host_permissions");
        result.as_object_mut().unwrap().remove("content_scripts");
        return Ok(result);
    }
    let mut declared_site = false;
    for key in ["host_permissions", "optional_host_permissions"] {
        if let Some(patterns) = source.get(key) {
            let scoped = scoped_matches(patterns, allowed)?;
            declared_site |= !scoped.is_empty();
            result[key] = json!(scoped);
        }
    }
    let mut scripts = Vec::new();
    for item in manifest["content_scripts"].as_array().into_iter().flatten() {
        let mut script = item.clone();
        let matches = scoped_matches(&item["matches"], allowed)?;
        if !matches.is_empty() {
            script["matches"] = json!(matches);
            script["match_origin_as_fallback"] = false.into();
            script["match_about_blank"] = false.into();
            scripts.push(script);
        }
    }
    if scripts.is_empty() && !declared_site {
        return Err(invalid(
            "None of these sites match the extension's requested sites.",
        ));
    }
    if scripts.is_empty() {
        result.as_object_mut().unwrap().remove("content_scripts");
    } else {
        result["content_scripts"] = scripts.into();
    }
    let name = manifest["name"]
        .as_str()
        .ok_or_else(|| invalid("Missing extension name."))?;
    result["name"] = format!(
        "{name} ({})",
        allowed.iter().cloned().collect::<Vec<_>>().join(", ")
    )
    .into();
    Ok(result)
}

pub struct Staged {
    pub folder: PathBuf,
    pub template: Value,
    pub sites: String,
}
fn copy_assets(source: &Path, dest: &Path) -> Result<()> {
    use std::os::windows::fs::MetadataExt;
    for entry in fs::read_dir(source).map_err(io)? {
        let entry = entry.map_err(io)?;
        let path = entry.path();
        let name = entry.file_name();
        if name.to_string_lossy().starts_with('.')
            || name.eq_ignore_ascii_case("manifest.json")
            || name == "_metadata"
        {
            continue;
        }
        let meta = fs::symlink_metadata(&path).map_err(io)?;
        if meta.file_attributes() & 0x400 != 0 {
            return Err(invalid("Linked extension assets are unsupported."));
        }
        let target = dest.join(name);
        if meta.is_dir() {
            fs::create_dir(&target).map_err(io)?;
            copy_assets(&path, &target)?;
        } else if meta.is_file() {
            fs::copy(path, target).map_err(io)?;
        }
    }
    Ok(())
}
pub fn stage(source: &Path, root: &Path, sites: &str) -> Result<Staged> {
    let source = source.canonicalize().map_err(io)?;
    let manifest: Value =
        serde_json::from_slice(&fs::read(source.join("manifest.json")).map_err(io)?)
            .map_err(|e| invalid(&e.to_string()))?;
    let (mut limited, sites) = policy_manifest(&manifest, sites)?;
    fs::create_dir_all(root).map_err(io)?;
    let dest = root.join(format!("{:032x}", unsafe { CoCreateGuid()? }.to_u128()));
    if root.canonicalize().map_err(io)?.starts_with(&source) {
        return Err(invalid("Choose the extension folder itself."));
    }
    fs::create_dir(&dest).map_err(io)?;
    let install = (|| {
        copy_assets(&source, &dest)?;
        prepare_click_action(&dest, &manifest, &mut limited, sites.is_empty())?;
        fs::write(dest.join("manifest.json"), limited.to_string()).map_err(io)
    })();
    if let Err(e) = install {
        let _ = fs::remove_dir_all(&dest);
        return Err(e);
    }
    Ok(Staged {
        folder: dest,
        template: manifest,
        sites,
    })
}

pub(crate) fn prepare_click_action(
    dest: &Path,
    template: &Value,
    limited: &mut Value,
    on_click: bool,
) -> Result<()> {
    if on_click
        && !template["permissions"]
            .as_array()
            .is_some_and(|p| p.contains(&json!("contextMenus")))
    {
        install_click_action(dest, limited)?;
    }
    Ok(())
}
fn install_click_action(dest: &Path, manifest: &mut Value) -> Result<()> {
    let name = manifest["background"]["service_worker"].as_str().unwrap();
    let path = Path::new(name);
    if name.contains([':', '\\', '?', '#'])
        || !path
            .components()
            .all(|c| matches!(c, std::path::Component::Normal(_)))
    {
        return Err(invalid("Invalid service worker filename."));
    }
    let dir = path.parent().unwrap();
    let file = path
        .file_name()
        .and_then(|s| s.to_str())
        .ok_or_else(|| invalid("Missing worker filename."))?;
    if !dest.join(path).is_file() {
        return Err(invalid("Service worker file is missing."));
    }
    let nonce = unsafe { CoCreateGuid()? }.to_u128();
    let shim = format!("aeris-action-{nonce:x}.js");
    let worker = format!("aeris-worker-{nonce:x}.js");
    fs::write(
        dest.join(dir).join(&shim),
        include_str!("../target/web/extension-action.js"),
    )
    .map_err(io)?;
    let script = json!(format!("./{file}"));
    let adapter = json!(format!("./{shim}"));
    let body = if manifest["background"]["type"] == "module" {
        format!("import {adapter};\nimport {script};")
    } else {
        format!("importScripts({adapter}, {script});")
    };
    fs::write(dest.join(dir).join(&worker), body).map_err(io)?;
    manifest["background"]["service_worker"] =
        dir.join(worker).to_string_lossy().replace('\\', "/").into();
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn narrows_requested_hosts_and_keeps_paths() {
        assert_eq!(
            intersect("https://*.example.com/app/*", "work.example.com").as_deref(),
            Some("https://work.example.com/app/*")
        );
        assert!(intersect("https://example.com/*", "work.example.com").is_none());
        assert!(intersect("https://*.example.com/*", "notexample.com").is_none());
        assert!(hosts("https://example.com/").is_err());
    }
    #[test]
    fn click_mode_removes_persistent_access() {
        let manifest = json!({"manifest_version":3,"version":"1","name":"Menu","permissions":["activeTab","scripting","contextMenus"], "background":{"service_worker":"worker.js"}, "host_permissions":["<all_urls>"], "content_scripts":[{"matches":["<all_urls>"],"js":["main.js"]}]});
        let click = restrict(&manifest, &BTreeSet::new()).unwrap();
        assert!(click.get("host_permissions").is_none() && click.get("content_scripts").is_none());
        assert_eq!(click["permissions"], manifest["permissions"]);
        let scoped = restrict(&manifest, &hosts("example.com").unwrap()).unwrap();
        assert!(!scoped["permissions"]
            .as_array()
            .unwrap()
            .contains(&json!("activeTab")));
        assert_eq!(scoped["host_permissions"], json!(["*://example.com/*"]));
    }
    #[test]
    fn rejects_unrestricted_permissions() {
        let m = json!({"manifest_version":3,"name":"Example","permissions":["debugger"],"background":{"service_worker":"worker.js"},"content_scripts":[{"matches":["<all_urls>"]}]});
        assert!(restrict(&m, &hosts("example.com").unwrap()).is_err());
    }

    #[test]
    fn optional_origins_remain_optional_and_bounded() {
        let mut manifest = json!({"manifest_version":3,"version":"1","name":"Optional","background":{"service_worker":"worker.js"},"permissions":["activeTab","contextMenus"],"optional_permissions":["storage","activeTab"],"optional_host_permissions":["https://*.example.org/*","http://somewhere.test/*"]});
        let scoped = restrict(&manifest, &hosts("news.example.org").unwrap()).unwrap();
        assert_eq!(
            scoped["optional_host_permissions"],
            json!(["https://news.example.org/*"])
        );
        assert!(scoped.get("host_permissions").is_none());
        assert_eq!(scoped["optional_permissions"], json!(["storage"]));
        let click = restrict(&manifest, &BTreeSet::new()).unwrap();
        assert!(click.get("optional_host_permissions").is_none());
        manifest["optional_permissions"] = json!(["tabs"]);
        assert!(restrict(&manifest, &hosts("news.example.org").unwrap()).is_err());
    }
}
