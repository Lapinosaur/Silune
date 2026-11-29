use crate::*;
use rusqlite::Connection;
use std::sync::OnceLock;

#[derive(Clone)]
pub struct Site {
    name: String,
    template: String,
    keys: Vec<String>,
}
impl Site {
    fn new(name: &str, template: &str, aliases: &[&str]) -> Self {
        let mut keys = vec![name.to_lowercase()];
        if let Some(host) = shield::host(template) {
            keys.push(host.trim_start_matches("www.").into());
        }
        keys.extend(aliases.iter().map(|s| s.to_lowercase()));
        Self {
            name: name.into(),
            template: template.into(),
            keys,
        }
    }
    pub fn offer_label(&self) -> String {
        format!("Search {}    Tab", self.name)
    }
    pub fn url(&self, query: &str) -> Option<String> {
        let query = query.trim();
        (!query.is_empty()).then(|| {
            self.template
                .replace("%s", &navigation::encode_query(query))
        })
    }
}
fn catalog() -> &'static [Site] {
    static SITES: OnceLock<Vec<Site>> = OnceLock::new();
    SITES.get_or_init(|| {
        let mut buf=[0u16;85];
        let n=unsafe {windows::Win32::Globalization::GetUserDefaultLocaleName(&mut buf)};
        let locale=String::from_utf16_lossy(&buf[..n.saturating_sub(1).max(0) as usize]);
        let mut tags=locale.split('-');
        let lang=tags.next().filter(|s|(2..=3).contains(&s.len()) && s.bytes().all(|c|c.is_ascii_alphabetic())).unwrap_or("en");
        let region=tags.find(|part|part.len()==2).unwrap_or("");
        let shop=match region {"FR"=>"fr","AT"|"DE"=>"de","GB"|"IE"=>"co.uk","IT"=>"it","ES"=>"es","NL"=>"nl","BE"=>"com.be","JP"=>"co.jp","CA"=>"ca","AU"=>"com.au","IN"=>"in","BR"=>"com.br","MX"=>"com.mx",_=>"com"};
        vec![
        Site::new("Google","https://www.google.com/search?q=%s",&[]),
        Site::new("Reddit","https://www.reddit.com/search/?q=%s",&[]),
        Site::new("YouTube","https://www.youtube.com/results?search_query=%s",&["yt"]),
        Site::new("X","https://x.com/search?q=%s",&["twitter"]),
        Site::new("ChatGPT","https://chatgpt.com/?q=%s",&["gpt","openai"]),
        Site::new("Claude","https://claude.ai/new?q=%s",&[]),
        Site::new("Perplexity","https://www.perplexity.ai/search?q=%s",&[]),
        Site::new("Wikipedia",&format!("https://{lang}.wikipedia.org/w/index.php?search=%s"),&["wiki","wikipedia.org"]),
        Site::new("GitHub","https://github.com/search?q=%s",&["gh"]),
        Site::new("Stack Overflow","https://stackoverflow.com/search?q=%s",&["so"]),
        Site::new("MDN","https://developer.mozilla.org/search?q=%s",&[]),
        Site::new("Amazon",&format!("https://www.amazon.{shop}/s?k=%s"),&[]),
        Site::new("Google Maps","https://www.google.com/maps/search/%s",&["maps"]),
        Site::new("IMDb","https://www.imdb.com/find/?q=%s",&[]),
        Site::new("Spotify","https://open.spotify.com/search/%s",&[]),
        Site::new("Figma Community","https://www.figma.com/community/search?resource_type=mixed&sort_by=relevancy&query=%s",&[])]
    })
}
pub fn matching(
    db: &Connection,
    profile: i64,
    private: bool,
    text: &str,
) -> rusqlite::Result<Option<Site>> {
    let word = text
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .to_lowercase();
    if !(2..=80).contains(&word.chars().count()) || word.contains(['/', ':', '?', '@']) {
        return Ok(None);
    }
    let mut choices = Vec::new();
    let mut add = |site: &Site, priority: u8| {
        if let Some(length) = site
            .keys
            .iter()
            .filter(|k| k.starts_with(&word))
            .map(String::len)
            .min()
        {
            choices.push((
                (length != word.len(), priority == 2, length, priority),
                site.clone(),
            ));
        }
    };
    for site in catalog() {
        add(site, 1);
    }
    if !private {
        let mut q = db.prepare(
            "SELECT keyword,template FROM search_shortcuts WHERE profile=? ORDER BY keyword",
        )?;
        for entry in q.query_map([profile], |r| {
            Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?))
        })? {
            let (keyword, template) = entry?;
            if let Some(template) = search_shortcuts::custom_template(&template) {
                let name = glance::site(&template);
                add(&Site::new(&name, &template, &[&keyword]), 0);
            }
        }
        if profile == 1 {
            let mut q =
                db.prepare("SELECT host,template FROM learned_search_sites ORDER BY rowid DESC")?;
            for entry in
                q.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))?
            {
                let (host, template) = entry?;
                add(&Site::new(&host, &template, &[]), 2);
            }
        }
    }
    Ok(choices
        .into_iter()
        .min_by_key(|(rank, _)| *rank)
        .map(|(_, site)| site))
}
pub struct Field {
    chip: HWND,
    original_margin: usize,
    pub active: Option<Site>,
}
impl Field {
    pub unsafe fn new(edit: HWND) -> Result<Self> {
        let chip = CreateWindowExW(
            WINDOW_EX_STYLE(0),
            w!("STATIC"),
            w!(""),
            WS_CHILD | WS_BORDER | WINDOW_STYLE(0x201 /* SS_CENTER | SS_CENTERIMAGE */),
            0,
            0,
            1,
            1,
            Some(edit),
            None,
            None,
            None,
        )?;
        Ok(Self {
            chip,
            original_margin: SendMessageW(edit, EM_GETMARGINS, None, None).0 as usize & 0xffff,
            active: None,
        })
    }
    pub unsafe fn layout(&self, app: &App) {
        let Some(site) = &self.active else {
            return;
        };
        let mut r = RECT::default();
        if GetClientRect(app.edit, &mut r).is_err() {
            return;
        }
        let width = ((app.graphics.label_width(&site.name, 15.) + 16.) * app.scale).round() as i32;
        let width = width.min(r.right / 2).max(1);
        dpi::assign_font(self.chip, app.font);
        let _ = SetWindowPos(
            self.chip,
            Some(HWND_TOP),
            0,
            0,
            width,
            r.bottom,
            SWP_NOACTIVATE | SWP_SHOWWINDOW,
        );
        SendMessageW(
            app.edit,
            EM_SETMARGINS,
            Some(WPARAM(1)),
            Some(LPARAM((width + (6. * app.scale) as i32) as isize)),
        );
    }
    pub unsafe fn clear(&mut self, edit: HWND) {
        if self.active.take().is_some() {
            let _ = ShowWindow(self.chip, SW_HIDE);
            SendMessageW(
                edit,
                EM_SETMARGINS,
                Some(WPARAM(1)),
                Some(LPARAM(self.original_margin as isize)),
            );
        }
    }
}
impl App {
    pub(crate) unsafe fn select_search_site(&mut self) -> Result<()> {
        if !self.field_open
            || self.name_target.is_some()
            || self.suggestions.asked_text() != omnibox::field_text(self.edit)
        {
            return Ok(());
        }
        let Some(site) = self.suggestions.site.take() else {
            return Ok(());
        };
        SetWindowTextW(self.site_search.chip, PCWSTR(wide(&site.name).as_ptr()))?;
        self.site_search.active = Some(site);
        self.suggestions.clear();
        self.switcher = None;
        self.completed_address = None;
        SetWindowTextW(self.edit, w!(""))?;
        let _ = SetFocus(Some(self.edit));
        self.layout();
        Ok(())
    }
    pub(crate) unsafe fn search_site_key(&mut self, key: u32) -> Result<bool> {
        if !self.field_open
            || self.name_target.is_some()
            || GetKeyState(VK_CONTROL.0 as i32) < 0
            || GetKeyState(VK_SHIFT.0 as i32) < 0
        {
            return Ok(false);
        }
        if key == VK_TAB.0 as u32
            && self.suggestions.site.is_some()
            && IsWindowVisible(self.suggestions.list).as_bool()
        {
            self.select_search_site()?;
            return Ok(true);
        }
        if self.site_search.active.is_some()
            && (key == VK_ESCAPE.0 as u32
                || key == VK_BACK.0 as u32 && omnibox::field_text(self.edit).is_empty())
        {
            self.site_search.clear(self.edit);
            self.field_changed(false, omnibox::field_text(self.edit))?;
            return Ok(true);
        }
        Ok(false)
    }
    pub(crate) unsafe fn discover_search_site(&self, id: u64) -> Result<()> {
        if self.private_folder.is_some() || self.spaces.profile != 1 || self.spaces.store != 1 {
            return Ok(());
        }
        let Some(tab) = self.current().filter(|t| t.id == id) else {
            return Ok(());
        };
        let Some(host) = homepage_host(&tab.url) else {
            return Ok(());
        };
        if catalog().iter().any(|s| glance::site(&s.template) == host)
            || self
                .library
                .query_row(
                    "SELECT EXISTS(SELECT 1 FROM learned_search_sites WHERE host=?)",
                    [&host],
                    |r| r.get::<_, bool>(0),
                )
                .unwrap_or(true)
        {
            return Ok(());
        }
        let Some(web) = &tab.web else {
            return Ok(());
        };
        let url = tab.url.clone();
        let generation = tab.generation;
        let hwnd = self.hwnd;
        let args=serde_json::json!({"expression":include_str!("../target/web/site-search.js"),"awaitPromise":true,"returnByValue":true}).to_string();
        web.CallDevToolsProtocolMethod(
            w!("Runtime.evaluate"),
            PCWSTR(wide(&args).as_ptr()),
            &webview2_com::CallDevToolsProtocolMethodCompletedHandler::create(Box::new(
                move |status, data| {
                    if status.is_ok() {
                        if let Ok(doc) = serde_json::from_str::<serde_json::Value>(&data) {
                            if let Some(template) =
                                doc["result"]["value"].as_str().filter(|s| s.len() <= 4096)
                            {
                                emit(
                                    hwnd,
                                    Event::LearnedSearchSite(
                                        id,
                                        generation,
                                        url.clone(),
                                        template.to_owned(),
                                    ),
                                );
                            }
                        }
                    }
                    Ok(())
                },
            )),
        )
    }
    pub(crate) fn adopt_search_site(
        &self,
        id: u64,
        generation: u64,
        page: &str,
        template: &str,
    ) -> Result<()> {
        if self.private_folder.is_some()
            || self.spaces.profile != 1
            || self.spaces.store != 1
            || self
                .current()
                .is_none_or(|t| t.id != id || t.generation != generation || t.url != page)
        {
            return Ok(());
        }
        let Some(host) = homepage_host(page) else {
            return Ok(());
        };
        let Some(template) = search_shortcuts::custom_template(template) else {
            return Ok(());
        };
        if https_origin(&template) != https_origin(page) || template.contains(['{', '}']) {
            return Ok(());
        }
        let visited = self
            .library
            .query_row(
                "SELECT EXISTS(SELECT 1 FROM entries WHERE kind=? AND url=?)",
                rusqlite::params![library::HIST, page],
                |r| r.get::<_, bool>(0),
            )
            .map_err(spaces::database_error)?;
        if !visited {
            return Ok(());
        }
        let tx = self
            .library
            .unchecked_transaction()
            .map_err(spaces::database_error)?;
        tx.execute(
            "INSERT OR IGNORE INTO learned_search_sites(host,template) VALUES(?,?)",
            rusqlite::params![host, template],
        )
        .map_err(spaces::database_error)?;
        tx.execute("DELETE FROM learned_search_sites WHERE rowid NOT IN(SELECT rowid FROM learned_search_sites ORDER BY rowid DESC LIMIT 40)",[]).map_err(spaces::database_error)?;
        tx.commit().map_err(spaces::database_error)
    }
}
fn https_origin(url: &str) -> Option<&str> {
    let authority = url
        .strip_prefix("https://")?
        .split(['/', '?', '#'])
        .next()?;
    (!authority.is_empty() && !authority.contains(['@', '%', '\\'])).then_some(authority)
}
fn homepage_host(url: &str) -> Option<String> {
    let authority = https_origin(url)?;
    let rest = &url["https://".len() + authority.len()..];
    let path = rest.split(['?', '#']).next()?;
    if !matches!(path, "" | "/") {
        return None;
    }
    Some(glance::site(url))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn local_catalog_and_profile_boundaries() {
        assert_eq!(catalog().len(), 16);
        let db = library::open(true).unwrap();
        db.execute("INSERT INTO learned_search_sites VALUES('sample.example','https://sample.example/search?q=%s')",[]).unwrap();
        assert!(matching(&db, 1, false, "samp").unwrap().is_some());
        assert!(matching(&db, 2, false, "samp").unwrap().is_none());
        assert!(matching(&db, 1, true, "samp").unwrap().is_none());
        assert_eq!(
            matching(&db, 1, true, "google m").unwrap().unwrap().name,
            "Google Maps"
        );
        assert_eq!(
            matching(&db, 1, false, "goo").unwrap().unwrap().name,
            "Google"
        );
        library::clear_history(&db, 1).unwrap();
        assert!(matching(&db, 1, false, "samp").unwrap().is_none());
    }
}
