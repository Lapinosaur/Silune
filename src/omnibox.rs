use crate::*;

#[derive(Default)]
pub struct Switcher {
    pub query: String,
    pub selected: usize,
}
impl App {
    pub(crate) fn switcher_rows(&self) -> Vec<usize> {
        let Some(search) = &self.switcher else {
            return Vec::new();
        };
        let query = search.query.trim().to_lowercase();
        let mut rows: Vec<_> = self
            .tabs
            .iter()
            .enumerate()
            .filter_map(|(i, t)| {
                let title = t.title.to_lowercase();
                let url = t.url.to_lowercase();
                if !(title.contains(&query) || url.contains(&query)) {
                    return None;
                }
                Some((
                    !title.starts_with(&query),
                    !title.contains(&query),
                    (i + self.tabs.len() - self.active) % self.tabs.len(),
                    i,
                ))
            })
            .collect();
        rows.sort_unstable();
        rows.into_iter().map(|r| r.3).collect()
    }
    fn floating_tab_matches(&self, query: &str) -> Vec<usize> {
        let words: Vec<_> = query.split_whitespace().collect();
        if words.is_empty() {
            return vec![];
        }
        let mut ranked = Vec::new();
        for (index, tab) in self.tabs.iter().enumerate() {
            if index == self.active
                || tab.url == navigation::HOME
                || navigation::google_verification_home(&tab.url).is_some()
            {
                continue;
            }
            let address = tab
                .url
                .split_once("://")
                .map_or(tab.url.as_str(), |(_, rest)| rest);
            let score = tab_relevance(&tab.title, address, &words, query);
            if score > 0 {
                ranked.push((
                    tab.pinned,
                    std::cmp::Reverse(score),
                    std::cmp::Reverse(self.workspace.recency(tab.id)),
                    index,
                ));
            }
        }
        ranked.sort_unstable();
        let open = ranked.iter().filter(|t| !t.0).take(3);
        let pins = ranked.iter().filter(|t| t.0).take(2);
        open.chain(pins).map(|entry| entry.3).collect()
    }
    pub(crate) unsafe fn field_changed(&mut self, typed: bool, text: String) -> Result<()> {
        self.tile_focus = None;
        if !self.field_open || self.name_target.is_some() || text != field_text(self.edit) {
            return Ok(());
        }
        self.completed_address = None;
        if self.site_search.active.is_some() {
            self.suggestions.clear();
            self.switcher = None;
            return Ok(());
        }
        if self.workspace.floating && self.workspace.on(workspace_settings::Item::FindOpen) {
            let query = text.trim().to_lowercase();
            if commands(self.workspace.shelves.profile_count)
                .iter()
                .any(|(label, _)| label.eq_ignore_ascii_case(&query))
            {
                self.suggestions.clear();
                return Ok(());
            }
            let matches = self.floating_tab_matches(&query);
            if !matches.is_empty() {
                self.show_floating_tab_offers(&text, matches)?;
                return Ok(());
            }
        }
        if !text.is_empty() && self.switcher.is_none() {
            if let Some(site) = site_search::matching(
                &self.library,
                self.spaces.profile,
                self.private_folder.is_some(),
                &text,
            )
            .map_err(spaces::database_error)?
            {
                self.suggestions.offer_site(&text, site);
                self.show_suggestions();
                return Ok(());
            }
        }
        if (typed || self.editing_address_line())
            && (self.browser_options.get().top_suggestion || self.editing_address_line())
            && self.private_folder.is_none()
            && self.switcher.is_none()
            && text.trim() == text
            && (2..=200).contains(&text.chars().count())
            && !text.starts_with('>')
            && self.shortcut_url(&text)?.is_none()
            && self.show_matching_places(&text)?
        {
            if typed && !self.browser_options.get().top_suggestion {
                self.complete_typed_address(&text)?;
            }
            return Ok(());
        }
        if self.switcher.is_none() {
            let offers = self.command_offers(&text);
            if !offers.is_empty() {
                self.offer_address_commands(&text, offers);
                return Ok(());
            }
        }
        if text.is_empty() && self.recent_places_allowed() {
            self.show_recent_places()?;
        } else if typed
            && self.browser_options.get().suggest
            && self.private_folder.is_none()
            && self.shortcut_url(&text)?.is_none()
            && self.switcher.is_none()
        {
            self.suggestions.queue(self.hwnd, &text);
        } else {
            self.suggestions.clear();
        }
        if let Some(s) = &mut self.switcher {
            s.query = text;
            s.selected = 0;
            self.invalidate();
            return Ok(());
        }
        if typed {
            self.complete_typed_address(&text)?;
        }
        Ok(())
    }
    unsafe fn complete_typed_address(&mut self, text: &str) -> Result<()> {
        if !self.predict_history
            || text.trim() != text
            || text.is_empty()
            || self.private_folder.is_some()
            || field_text(self.edit) != text
            || text.contains(char::is_whitespace)
        {
            return Ok(());
        }
        let length = text.encode_utf16().count();
        let mut start = 0u32;
        let mut end = 0u32;
        SendMessageW(
            self.edit,
            EM_GETSEL,
            Some(WPARAM((&mut start as *mut u32) as usize)),
            Some(LPARAM((&mut end as *mut u32) as isize)),
        );
        if start as usize != length || end != start {
            return Ok(());
        }
        if let Some((completion, url)) =
            local_places::complete(&self.library, self.spaces.store, self.spaces.profile, text)
                .map_err(spaces::database_error)?
        {
            SetWindowTextW(self.edit, PCWSTR(wide(&completion).as_ptr()))?;
            SendMessageW(self.edit, EM_SETSEL, Some(WPARAM(length)), Some(LPARAM(-1)));
            self.completed_address = Some((completion, url));
        }
        Ok(())
    }
}
fn tab_relevance(title: &str, address: &str, words: &[&str], query: &str) -> u8 {
    let name = title.to_lowercase();
    let address = address.to_lowercase();
    if name.starts_with(query) || address.starts_with(query) {
        return 3;
    }
    let text = format!("{name} {address}");
    let parts = text
        .split(|c: char| !c.is_alphanumeric())
        .filter(|part| !part.is_empty());
    if words
        .iter()
        .all(|word| parts.clone().any(|part| part.starts_with(word)))
    {
        return 2;
    }
    u8::from(query.chars().count() >= 2 && words.iter().all(|word| text.contains(word)))
}

pub unsafe fn field_text(edit: HWND) -> String {
    let mut buffer = vec![0u16; GetWindowTextLengthW(edit).max(0) as usize + 1];
    let n = GetWindowTextW(edit, &mut buffer);
    String::from_utf16_lossy(&buffer[..n.max(0) as usize])
}

pub(crate) enum Destination {
    Browser(Action),
    NewSpace,
    Profile(spaces::ProfileChoice),
    Settings(Page),
    Setting(setting_controls::Setting),
}
fn commands(profile_count: usize) -> Vec<(&'static str, Destination)> {
    use setting_controls::Setting;
    use Destination::Browser;
    let mut commands = vec![
        ("Settings", Browser(Action::Settings)),
        (
            "Check for updates",
            Destination::Setting(Setting::AppUpdate(package_updates::Control::Check)),
        ),
        ("New tab", Browser(Action::New(navigation::HOME.into()))),
        ("Open file", Browser(Action::OpenLocalFile)),
        ("New window", Browser(Action::NewWindow)),
        ("New space", Destination::NewSpace),
        ("Toggle sidebar", Browser(Action::Fold)),
        ("Saved sign-ins", Destination::Setting(Setting::Vault)),
        ("Edit site style", Browser(Action::EditSiteStyle)),
        (
            "Site protection",
            Destination::Setting(Setting::SiteBlocking),
        ),
        ("Quit Silune", Browser(Action::Quit)),
        (
            "New private window",
            Destination::Setting(Setting::PrivateWindow),
        ),
        ("Reopen closed tab", Browser(Action::ReopenTab)),
        ("Switch tabs", Browser(Action::SwitchTabs)),
        ("Manage profiles", Destination::Setting(Setting::Profile)),
        ("Downloads", Destination::Setting(Setting::Downloads)),
        ("History", Browser(Action::New(library::HIST.into()))),
        ("Archived tabs", Destination::Setting(Setting::ArchivedTabs)),
        (
            "Clear browsing data",
            Destination::Setting(Setting::ClearData),
        ),
        ("Bookmarks", Browser(Action::New(library::BOOK.into()))),
        ("Find on page", Destination::Setting(Setting::Find)),
        (
            "Default assistant",
            Destination::Setting(Setting::DefaultAssistant),
        ),
        ("Send feedback", Browser(Action::Feedback)),
        ("Draft feedback by email", Browser(Action::EmailFeedback)),
        ("Split View", Destination::Setting(Setting::Split)),
        (
            "Website side panel",
            Destination::Setting(Setting::SidePanel),
        ),
        (
            "Translate page",
            Destination::Setting(Setting::Browser(crate::browser_settings::Item::Translate)),
        ),
        (
            "Capture page",
            Destination::Setting(Setting::Browser(crate::browser_settings::Item::Capture)),
        ),
        ("Capture visible page", Browser(Action::CapturePage(1))),
        ("Capture whole page", Browser(Action::CapturePage(2))),
        ("Capture area or element", Browser(Action::CapturePage(0))),
        ("Reader", Browser(Action::Reader)),
        ("Picture in picture", Browser(Action::PictureInPicture)),
        ("Play in Silune", Browser(Action::PlayInSilune)),
        ("Fullscreen", Browser(Action::Fullscreen)),
        ("Show or close side panel", Browser(Action::Panel)),
        ("Open page in side panel", Browser(Action::PageInPanel)),
        ("Extension actions", Browser(Action::ExtensionActions)),
    ];
    if profile_count > 1 {
        commands.extend([
            (
                "Next profile",
                Destination::Profile(spaces::ProfileChoice::Next),
            ),
            (
                "Previous profile",
                Destination::Profile(spaces::ProfileChoice::Previous),
            ),
        ]);
        commands.extend(
            [
                "Profile 1",
                "Profile 2",
                "Profile 3",
                "Profile 4",
                "Profile 5",
                "Profile 6",
                "Profile 7",
                "Profile 8",
                "Profile 9",
            ]
            .into_iter()
            .take(profile_count)
            .enumerate()
            .map(|(index, label)| {
                (
                    label,
                    Destination::Profile(spaces::ProfileChoice::Number(index)),
                )
            }),
        );
    }
    commands.extend(
        Page::RAIL
            .iter()
            .map(|&page| (page.title(), Destination::Settings(page))),
    );
    commands
}

fn matches_command(label: &str, query: &str) -> bool {
    let lower = label.to_ascii_lowercase();
    let mut letters = lower.chars();
    query
        .trim()
        .to_ascii_lowercase()
        .chars()
        .filter(|c| !c.is_whitespace())
        .all(|c| letters.any(|l| l == c))
}
fn command_aliases(label: &str) -> &'static [&'static str] {
    match label {
        "Settings" => &["preferences"],
        "Archived tabs" => &["recover tab"],
        "New private window" => &["new private tab", "private tab"],
        "Saved sign-ins" => &["passwords"],
        "Toggle sidebar" => &["sidebar"],
        _ => &[],
    }
}

impl App {
    fn available_commands(&self) -> Vec<(&'static str, Destination)> {
        let mut catalog = commands(self.workspace.shelves.profile_count);
        catalog.retain(|(_, target)| {
            !matches!(target, Destination::NewSpace)
                || self.workspace.on(workspace_settings::Item::Spaces)
        });
        catalog
    }

    pub(crate) fn command_offers(&self, text: &str) -> Vec<(String, Destination)> {
        let needle = text.trim().to_ascii_lowercase();
        if self.preferences.input.disable_commands.get()
            || !(3..=80).contains(&needle.len())
            || !needle
                .chars()
                .all(|c| c.is_alphanumeric() || c == ' ' || c == '-')
        {
            return vec![];
        }
        let mut offers = Vec::new();
        for (label, target) in self.available_commands() {
            if matches!(&target, Destination::Setting(setting) if !setting.enabled(self)) {
                continue;
            }
            let title = if matches!(target, Destination::Settings(_)) {
                format!("{label} Settings")
            } else {
                label.to_owned()
            };
            let name = title.to_ascii_lowercase();
            let rank = std::iter::once(name.as_str())
                .chain(command_aliases(label).iter().copied())
                .filter_map(|name| {
                    if name == needle {
                        Some(0)
                    } else if name.starts_with(&needle) {
                        Some(1)
                    } else if needle
                        .split_whitespace()
                        .all(|word| name.split_whitespace().any(|part| part.starts_with(word)))
                    {
                        Some(2)
                    } else if !needle.contains(' ')
                        && name.split_whitespace().any(|word| {
                            word.chars().next() == needle.chars().next()
                                && matches_command(word, &needle)
                        })
                    {
                        Some(3)
                    } else {
                        None
                    }
                })
                .min();
            if let Some(rank) = rank {
                offers.push((rank, title, target));
            }
        }
        offers.sort_by_key(|offer| offer.0);
        offers
            .into_iter()
            .take(4)
            .map(|(_, title, target)| (title, target))
            .collect()
    }

    pub(crate) unsafe fn address_command(&mut self, input: &str) -> Result<bool> {
        let input = input.trim();
        if self.preferences.input.disable_commands.get() && !input.starts_with('>') {
            return Ok(false);
        }
        let mut commands = self.available_commands();
        let destination = if let Some(query) = input.strip_prefix('>') {
            commands.retain(|(label, _)| {
                matches_command(label, query)
                    || command_aliases(label)
                        .iter()
                        .any(|alias| alias.eq_ignore_ascii_case(query.trim()))
            });
            commands.sort_by_key(|(label, _)| {
                !label
                    .to_ascii_lowercase()
                    .starts_with(&query.trim().to_ascii_lowercase())
            });
            if commands.is_empty() {
                self.status = "No matching commands".into();
                self.invalidate();
                return Ok(true);
            }
            let selected = if commands.len() == 1 {
                Some(0)
            } else {
                self.choose_items(
                    self.left() + 32.,
                    self.height * 0.35,
                    commands
                        .iter()
                        .map(|(label, destination)| components::MenuItem {
                            label,
                            enabled: match destination {
                                Destination::Setting(setting) => setting.enabled(self),
                                _ => true,
                            },
                            checked: false,
                        }),
                )?
            };
            let Some(selected) = selected else {
                return Ok(true);
            };
            commands.into_iter().nth(selected).map(|c| c.1)
        } else {
            commands
                .into_iter()
                .find(|(label, _)| {
                    label.eq_ignore_ascii_case(input)
                        || command_aliases(label)
                            .iter()
                            .any(|alias| alias.eq_ignore_ascii_case(input))
                })
                .map(|c| c.1)
        };
        let Some(destination) = destination else {
            return Ok(false);
        };
        self.run_address_destination(destination)?;
        Ok(true)
    }

    pub(crate) unsafe fn run_address_destination(
        &mut self,
        destination: Destination,
    ) -> Result<()> {
        self.action(Action::HideEdit)?;
        self.completed_address = None;
        match destination {
            Destination::NewSpace => self.ask_name(spaces::NameTarget::Space, "New space")?,
            Destination::Settings(page) => {
                self.open_settings_page(page)?;
            }
            Destination::Setting(setting) => {
                if matches!(setting, setting_controls::Setting::AppUpdate(_)) {
                    self.open_settings_page(Page::About)?;
                }
                if setting.enabled(self) {
                    setting.activate(self, self.left() + 32., self.height * 0.35)?;
                }
            }
            Destination::Browser(action) => self.action(action)?,
            Destination::Profile(choice) => self.choose_profile(choice)?,
        }
        Ok(())
    }
}
#[cfg(test)]
mod command_tests {
    use super::*;
    #[test]
    fn command_names_and_abbreviations_share_one_catalog() {
        let list = commands(1);
        assert!(list
            .iter()
            .any(|(label, _)| *label == "Downloads" && matches_command(label, "dwn")));
        for page in Page::RAIL {
            assert!(list.iter().any(|entry| entry.0 == page.title()));
        }
        assert!(!matches_command("New tab", "tablet"));
        assert!(!list.iter().any(|(name, _)| *name == "Next profile"));
        assert!(commands(2).iter().any(|(name, _)| *name == "Profile 2"));
        assert!(!commands(2).iter().any(|(name, _)| *name == "Profile 3"));
    }
}
