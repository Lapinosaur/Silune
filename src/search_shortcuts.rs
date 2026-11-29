use crate::*;
use rusqlite::{params, OptionalExtension};
fn template_ok(template: &str) -> bool {
    if template.len() > 4096
        || template
            .chars()
            .any(|c| c.is_whitespace() || c.is_control())
        || template.matches("%s").count() != 1
    {
        return false;
    }
    let Some((scheme, rest)) = template.split_once("://") else {
        return false;
    };
    let authority = rest.split(['/', '?', '#']).next().unwrap_or_default();
    if authority.is_empty() || authority.contains(['%', '@', '\\']) {
        return false;
    }
    scheme == "https"
        || (scheme == "http"
            && (authority.split(':').next() == Some("127.0.0.1")
                || authority.split(':').next() == Some("localhost")))
}
pub(crate) fn custom_template(text: &str) -> Option<String> {
    let value = text.trim().replace("{searchTerms}", "%s");
    let url = if value.contains("://") {
        value
    } else {
        format!("https://{value}")
    };
    let validated = url
        .strip_prefix("http://")
        .map(|rest| format!("https://{rest}"));
    template_ok(validated.as_deref().unwrap_or(&url)).then_some(url)
}
impl App {
    pub(crate) unsafe fn verify_custom_engine(&mut self) -> Result<()> {
        let original = (
            self.preferences.engine,
            self.preferences.shift_engine,
            self.preferences.custom_engine.clone(),
            self.preferences.suggest_template.clone(),
        );
        self.choose_custom_engine(false)?;
        self.action(Action::Navigate(
            "catalog.example/find/{searchTerms}?sort=title".into(),
        ))?;
        let engine = self.preferences.engine;
        let template = &self.preferences.custom_engine;
        let url = navigation::resolve("rust & glass", engine, template);
        let selected = engine == preferences::Engine::CUSTOM
            && url.as_deref() == Some("https://catalog.example/find/rust%20%26%20glass?sort=title");
        let persisted: String = self
            .library
            .query_row(
                "SELECT json_extract(state,'$.custom_engine') FROM session WHERE id=?",
                [self.window_slot],
                |r| r.get(0),
            )
            .map_err(spaces::database_error)?;
        let rejected = custom_template("https://%s.example/path").is_none();
        let saved = persisted == *template;
        self.choose_custom_engine(true)?;
        self.action(Action::HideEdit)?;
        let cancelled = self.preferences.shift_engine == original.1;
        self.apply_name(
            NameTarget::CustomSuggestions,
            "https://catalog.example/suggest?q=%s",
        )?;
        let suggestions = crate::engine_suggestions::request_url(
            "Custom",
            &self.preferences.suggest_template,
            "two words",
        )
        .as_deref()
            == Some("https://catalog.example/suggest?q=two%20words");
        self.apply_name(NameTarget::CustomSuggestions, "")?;
        let cleared = self.preferences.suggest_template.is_empty();
        (
            self.preferences.engine,
            self.preferences.shift_engine,
            self.preferences.custom_engine,
            self.preferences.suggest_template,
        ) = original;
        self.save_session().map_err(spaces::database_error)?;
        self.smoke_results["custom_search_engine_template_and_cancel_pass"] =
            (selected && saved && rejected && cancelled && suggestions && cleared).into();
        Ok(())
    }
    pub(crate) unsafe fn choose_custom_engine(&mut self, alternate: bool) -> Result<()> {
        let saved = if alternate {
            &self.preferences.shift_custom_engine
        } else {
            &self.preferences.custom_engine
        };
        let template = if saved.is_empty() {
            "https://example.com/search?q=%s".to_owned()
        } else {
            saved.clone()
        };
        self.ask_name(NameTarget::CustomEngine(alternate), &template)
    }
    pub(crate) fn save_custom_engine(&mut self, text: &str, alternate: bool) -> Result<()> {
        let template = custom_template(text).ok_or_else(|| {
            Error::new(
                E_INVALIDARG,
                "Enter a web search URL with %s or {searchTerms} in its path or query.",
            )
        })?;
        if alternate {
            self.preferences.shift_engine = Some(preferences::Engine::CUSTOM);
            self.preferences.shift_custom_engine = template;
        } else {
            if self.preferences.custom_engine != template {
                self.preferences.suggest_template.clear();
            }
            self.preferences.engine = preferences::Engine::CUSTOM;
            self.preferences.custom_engine = template;
        }
        self.save_session().map_err(spaces::database_error)?;
        unsafe {
            self.invalidate();
        }
        Ok(())
    }
    pub(crate) fn shortcut_url(&self, input: &str) -> Result<Option<String>> {
        let Some((key, query)) = input.trim().split_once(char::is_whitespace) else {
            return Ok(None);
        };
        let query = query.trim();
        if query.is_empty() {
            return Ok(None);
        }
        let template: Option<String> = self
            .library
            .query_row(
                "SELECT template FROM search_shortcuts WHERE profile=? AND keyword=?",
                params![self.spaces.profile, key.to_lowercase()],
                |r| r.get(0),
            )
            .optional()
            .map_err(spaces::database_error)?;
        Ok(template
            .filter(|s| template_ok(s))
            .map(|s| s.replace("%s", &navigation::encode_query(query))))
    }
    pub(crate) unsafe fn keyword_menu(&mut self, x: f32, y: f32) -> Result<()> {
        let entries = {
            let mut stmt=self.library.prepare("SELECT keyword,template FROM search_shortcuts WHERE profile=? ORDER BY keyword").map_err(spaces::database_error)?;
            let rows = stmt
                .query_map([self.spaces.profile], |r| {
                    Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?))
                })
                .map_err(spaces::database_error)?
                .collect::<rusqlite::Result<Vec<_>>>()
                .map_err(spaces::database_error)?;
            rows
        };
        let selection = self.choose(
            x,
            y,
            std::iter::once("Add shortcut…").chain(entries.iter().map(|e| e.0.as_str())),
            "",
        )?;
        match selection {
            Some(0) => self.ask_name(NameTarget::SearchKeyword, "Enter a keyword, for example yt"),
            Some(index) => {
                let (keyword, url) = &entries[index - 1];
                match self.choose(
                    x,
                    y,
                    ["Edit search URL…", "Remove shortcut"].into_iter(),
                    "",
                )? {
                    Some(0) => self.ask_name(NameTarget::SearchTemplate(keyword.clone()), url),
                    Some(1) => {
                        self.library
                            .execute(
                                "DELETE FROM search_shortcuts WHERE profile=? AND keyword=?",
                                params![self.spaces.profile, keyword],
                            )
                            .map_err(spaces::database_error)?;
                        Ok(())
                    }
                    _ => Ok(()),
                }
            }
            None => Ok(()),
        }
    }
    pub(crate) unsafe fn edit_keyword(&mut self, text: &str) -> Result<()> {
        let key = text.trim().to_lowercase();
        if key.is_empty()
            || key.chars().count() > 40
            || !key
                .chars()
                .all(|c| c.is_alphanumeric() || c == '-' || c == '_')
        {
            return Err(Error::new(
                E_INVALIDARG,
                "Enter one keyword using letters, numbers, hyphens or underscores.",
            ));
        }
        let existing: Option<String> = self
            .library
            .query_row(
                "SELECT template FROM search_shortcuts WHERE profile=? AND keyword=?",
                params![self.spaces.profile, key],
                |r| r.get(0),
            )
            .optional()
            .map_err(spaces::database_error)?;
        self.ask_name(
            NameTarget::SearchTemplate(key),
            existing
                .as_deref()
                .unwrap_or("https://www.youtube.com/results?search_query=%s"),
        )
    }
    pub(crate) unsafe fn save_keyword(&mut self, key: &str, text: &str) -> Result<()> {
        let template = text.trim();
        if !template_ok(template) {
            return Err(Error::new(
                E_INVALIDARG,
                "Enter an HTTPS URL containing %s in the path or query.",
            ));
        }
        self.library.execute("INSERT INTO search_shortcuts(profile,keyword,template) VALUES(?,?,?) ON CONFLICT(profile,keyword) DO UPDATE SET template=excluded.template",params![self.spaces.profile,key,template]).map_err(spaces::database_error)?;
        self.status = format!("Saved site shortcut: {key}");
        self.invalidate();
        Ok(())
    }
}
