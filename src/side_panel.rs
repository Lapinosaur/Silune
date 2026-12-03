use crate::*;
use rusqlite::OptionalExtension;

pub(crate) struct Assistant {
    pub name: &'static str,
    pub url: &'static str,
    pub icon: &'static str,
}

pub(crate) const ASSISTANTS: [Assistant; 5] = [
    Assistant {
        name: "ChatGPT",
        url: "https://chatgpt.com/",
        icon: include_str!("../assets/assistants/openai.svg"),
    },
    Assistant {
        name: "Claude",
        url: "https://claude.ai/new",
        icon: include_str!("../assets/assistants/claude.svg"),
    },
    Assistant {
        name: "Gemini",
        url: "https://gemini.google.com/app",
        icon: include_str!("../assets/assistants/gemini.svg"),
    },
    Assistant {
        name: "Perplexity",
        url: "https://www.perplexity.ai/",
        icon: include_str!("../assets/assistants/perplexity.svg"),
    },
    Assistant {
        name: "No assistant",
        url: library::BOOK,
        icon: include_str!("../assets/assistants/bookmark.svg"),
    },
];

pub(crate) fn assistant_for_url(url: &str) -> Option<usize> {
    if url == library::BOOK {
        return Some(ASSISTANTS.len() - 1);
    }
    let host = shield::host(url)?;
    let host = host.strip_prefix("www.").unwrap_or(&host);
    ASSISTANTS.iter().position(|assistant| {
        shield::host(assistant.url)
            .is_some_and(|domain| domain.strip_prefix("www.").unwrap_or(&domain) == host)
    })
}

pub(crate) fn assistant_options(current: usize) -> String {
    ASSISTANTS.iter().enumerate().map(|(index, assistant)| {
        let checked = if current == index { " checked" } else { "" };
        format!(r#"<label class="assistant-card"><input class="choice-mark" type="radio" name="assistant" value="{index}"{checked}>{}<span>{}</span></label>"#, assistant.icon, assistant.name)
    }).collect()
}

impl App {
    fn saved_assistant(&self) -> Option<usize> {
        self.library
            .query_row(
                "SELECT value FROM desktop_settings WHERE key='panel.assistant'",
                [],
                |row| row.get::<_, usize>(0),
            )
            .optional()
            .ok()
            .flatten()
            .filter(|index| *index < ASSISTANTS.len())
    }

    pub(crate) fn assistant_index(&self) -> usize {
        self.saved_assistant()
            .or_else(|| {
                ASSISTANTS.iter().position(|assistant| {
                    Some(assistant.url) == self.preferences.panel_site.as_deref()
                })
            })
            .unwrap_or(0)
    }

    pub(crate) fn default_provider(&self) -> Option<usize> {
        if let Some(value) = self.default_provider_cache.get() {
            return value;
        }
        let value = assistant_for_url(&self.default_panel_url());
        self.default_provider_cache.set(Some(value));
        value
    }
    pub(crate) fn assistant_label(&self) -> String {
        let url = self.default_panel_url();
        assistant_for_url(&url).map_or_else(
            || glance::site(&url),
            |index| ASSISTANTS[index].name.to_owned(),
        )
    }

    pub(crate) fn default_panel_url(&self) -> String {
        self.saved_assistant()
            .map(|index| ASSISTANTS[index].url.to_owned())
            .or_else(|| self.preferences.panel_site.clone())
            .unwrap_or_else(|| ASSISTANTS[0].url.to_owned())
    }

    pub(crate) unsafe fn save_assistant(&mut self, index: usize) -> Result<()> {
        if ASSISTANTS.get(index).is_some() {
            self.library.execute("INSERT OR REPLACE INTO desktop_settings(key,value) VALUES('panel.assistant',?)",[index as i64])
                .map_err(spaces::database_error)?;
            self.default_provider_cache.set(None);
            self.invalidate();
        }
        Ok(())
    }

    pub(crate) unsafe fn choose_default_assistant(&mut self, x: f32, y: f32) -> Result<()> {
        if let Some(index) = self.choose_symbols(
            x,
            y,
            ASSISTANTS.iter().map(|a| (a.name, Some(a.icon))),
            assistant_for_url(&self.default_panel_url()),
        )? {
            self.save_assistant(index)?;
        }
        Ok(())
    }
}

impl App {
    pub(crate) fn pages(&self) -> impl Iterator<Item = &Tab> {
        self.tabs
            .iter()
            .chain(self.side_panel.iter())
            .chain(self.assistant_tabs.iter())
            .chain(self.site_popups.iter().map(|p| &p.page))
            .chain(self.peek.iter().map(|p| &p.page))
            .chain(self.spaces.parked.values().flat_map(|d| d.pages()))
    }
    fn panel_width_in(&self, room: f32) -> f32 {
        if self.panel_title().is_none() {
            return 0.;
        }
        self.preferences
            .panel_width
            .clamp(300., 640.)
            .min((room - 240.).max(room * 0.4))
    }
    pub(crate) fn page_edges(&self) -> (f32, f32) {
        self.page_edges_at(self.width)
    }
    pub(crate) fn page_edges_at(&self, client_width: f32) -> (f32, f32) {
        let left = self.left();
        let right = self.content_right_at(client_width);
        let panel = self.panel_width_in((right - left).max(0.));
        if self.right_column() {
            (left + panel, right - self.card_gap())
        } else {
            (left, right - self.card_gap() - panel)
        }
    }
    pub(crate) fn panel_right(&self) -> f32 {
        if self.right_column() {
            self.page_edges().0 - 6.
        } else {
            self.content_right() - 8.
        }
    }
    pub(crate) fn on_panel_divider(&self, x: f32, y: f32) -> bool {
        if self.panel_title().is_none()
            || self.field_open
            || self.settings_open
            || self.fullscreen_tab().is_some()
            || y < self.page_top()
        {
            return false;
        }
        let (l, r) = self.page_edges();
        let edge = if self.right_column() { l - 6. } else { r };
        (edge..edge + 6.).contains(&x)
    }
    pub(crate) unsafe fn choose_panel_site(&mut self, x: f32, y: f32) -> Result<()> {
        let open_url = self
            .side_panel
            .as_ref()
            .filter(|_| self.active_extension_panel().is_none())
            .map(|tab| tab.url.as_str());
        let active = open_url.and_then(assistant_for_url);
        let default_url = self.default_panel_url();
        let default = assistant_for_url(&default_url);
        let mut rows: Vec<_> = ASSISTANTS
            .iter()
            .enumerate()
            .map(|(index, a)| {
                let name = if a.url == library::BOOK {
                    "Bookmarks"
                } else {
                    a.name
                };
                let label = if default == Some(index) {
                    format!("{name}\t\u{2605} Default")
                } else {
                    name.into()
                };
                (label, Some(a.icon))
            })
            .collect();
        let current = self
            .current()
            .filter(|t| shield::host(&t.url).is_some())
            .map(|t| t.url.clone());
        let current_row = current.as_ref().map(|url| {
            let i = rows.len();
            let label = if *url == default_url && default.is_none() {
                "Current page\t\u{2605} Default"
            } else {
                "Current page"
            };
            rows.push((label.into(), None));
            i
        });
        let default_row = if default.is_none() && current.as_deref() != Some(&default_url) {
            let i = rows.len();
            rows.push((
                format!("{}\t\u{2605} Default", glance::site(&default_url)),
                None,
            ));
            Some(i)
        } else {
            None
        };
        let checked = active.or_else(|| {
            if open_url.is_some() && open_url == current.as_deref() {
                current_row
            } else if open_url == Some(default_url.as_str()) {
                default_row
            } else {
                None
            }
        });
        let change = rows.len();
        rows.push(("Change default assistant\u{2026}\t\u{2699}".into(), None));
        let close = rows.len();
        if self.panel_title().is_some() {
            rows.push(("Close side panel\t\u{00d7}".into(), None));
        }
        let picked = self.choose_symbols(
            x,
            y,
            rows.iter().map(|(label, icon)| (label.as_str(), *icon)),
            checked,
        )?;
        let Some(i) = picked else { return Ok(()) };
        if Some(i) == checked {
            return Ok(());
        }
        if let Some(site) = ASSISTANTS.get(i) {
            return self.show_assistant(site.url.into());
        }
        if Some(i) == current_row {
            if let Some(url) = current {
                return self.open_panel(url);
            }
        }
        if Some(i) == default_row {
            return self.open_panel(default_url);
        }
        if i == change {
            return self.choose_default_assistant(x, y);
        }
        if i == close {
            self.close_panel();
        }
        Ok(())
    }
    pub(crate) unsafe fn open_panel(&mut self, url: String) -> Result<()> {
        self.select_panel(url, false)
    }
    pub(crate) unsafe fn show_assistant(&mut self, url: String) -> Result<()> {
        self.select_panel(url, true)
    }
    unsafe fn select_panel(&mut self, url: String, resume: bool) -> Result<()> {
        let provider = assistant_for_url(&url).filter(|i| *i < 4);
        let active = self.side_panel.as_ref().and_then(|t| t.assistant);
        let same = self.side_panel.is_some() && active == provider;
        if same {
            let tab = self.side_panel.as_mut().unwrap();
            let id = tab.id;
            if !(resume && provider.is_some()) && tab.url != url {
                tab.url = url;
                self.navigate_tab(id)?;
            }
        } else {
            let index = provider.and_then(|p| {
                self.assistant_tabs
                    .iter()
                    .position(|t| t.assistant == Some(p))
            });
            let next = if let Some(index) = index {
                self.wake_tab(&self.assistant_tabs[index])?;
                self.assistant_tabs.remove(index)
            } else {
                let mut tab = Tab::new(self.next_id, url.clone(), self.spaces.profile);
                self.next_id += 1;
                tab.assistant = provider;
                self.wake_tab(&tab)?;
                tab
            };
            if let Some(old) = self.side_panel.replace(next) {
                if old.assistant.is_some() {
                    if let Some(c) = &old.controller {
                        let _ = c.SetIsVisible(false);
                    }
                    old.rest.touch();
                    self.assistant_tabs.push(old);
                }
            }
            if !resume {
                let tab = self.side_panel.as_mut().unwrap();
                if tab.url != url {
                    tab.url = url;
                    let id = tab.id;
                    self.navigate_tab(id)?;
                }
            }
        }
        if let Some(id) = self.current().map(|t| t.id) {
            self.extension_panels.retain(|p| p.owner_tab != id);
        }
        self.settings_open = false;
        self.field_open = false;
        let _ = ShowWindow(self.edit, SW_HIDE);
        self.layout();
        self.invalidate();
        Ok(())
    }
    pub(crate) unsafe fn close_panel(&mut self) {
        if let Some(id) = self.active_extension_panel().map(|p| p.id) {
            self.extension_panels.retain(|p| p.id != id);
        } else {
            self.side_panel = None;
        }
        self.layout();
        self.invalidate();
    }
}
