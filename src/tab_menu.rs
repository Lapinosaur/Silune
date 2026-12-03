use crate::*;

enum Target<'a> {
    Group(usize),
    Space(Option<i64>),
    Row(bool),
    Folder(Option<&'a str>),
}

impl App {
    pub(crate) unsafe fn tab_actions(&mut self, index: usize, x: f32, y: f32) -> Result<()> {
        if self.tabs.get(index).is_none() {
            return Ok(());
        }
        self.selected_tabs.retain(|id| {
            self.tabs
                .iter()
                .any(|t| t.id == *id && t.pinned == self.tabs[index].pinned)
        });
        if self.selected_tabs.len() > 1 && self.selected_tabs.contains(&self.tabs[index].id) {
            let ids: Vec<_> = self.selected_tabs.iter().copied().collect();
            if self.tabs[index].pinned {
                let folders = self.workspace.shelves.folder_destinations(self.spaces.id);
                let mut labels: Vec<_> = folders
                    .iter()
                    .map(|(_, name)| format!("Move to {name}"))
                    .collect();
                labels.push(format!("New folder from {} pins…", ids.len()));
                if let Some(n) = self.choose(x, y, labels.iter().map(String::as_str), "")? {
                    if let Some((folder, _)) = folders.get(n) {
                        self.move_selected_pins(&ids, Some(folder), None)?;
                    } else {
                        self.ask_name(NameTarget::PinSelection(self.spaces.id, ids), "New folder")?;
                    }
                }
                return Ok(());
            }
            let groups: std::collections::BTreeSet<_> =
                self.tabs.iter().filter_map(|t| t.group.clone()).collect();
            let label = format!("New group from {} tabs…", ids.len());
            let mut choices: Vec<_> = groups.iter().map(|g| format!("Move to {g}")).collect();
            choices.push(label);
            if let Some(n) = self.choose(x, y, choices.iter().map(String::as_str), "")? {
                if let Some(group) = groups.iter().nth(n) {
                    self.group_selected_tabs(&ids, group)?;
                } else {
                    self.ask_name(NameTarget::GroupSelection(self.spaces.id, ids), "New group")?;
                }
            }
            return Ok(());
        }
        self.selected_tabs.clear();
        self.action(Action::Select(index))?;
        let tab = &self.tabs[index];
        let global = tab
            .pin_id
            .map(|pin| pin_sharing::shared(&self.library, self.spaces.profile, pin))
            .transpose()
            .map_err(spaces::database_error)?
            .unwrap_or(false);
        let can_reopen = self.has_closed_tabs();
        let site = self.current_site_rule().is_some();
        let site_name = shield::host(&tab.url).unwrap_or_else(|| "this page".into());
        let other_count = self
            .tabs
            .iter()
            .filter(|t| !t.pinned && t.id != tab.id)
            .count();
        let group_count = self
            .tabs
            .iter()
            .filter(|t| !t.pinned && t.group == tab.group)
            .count();
        let describe_move = |forward| {
            self.move_neighbor(index, forward)
                .map(|i| {
                    let title = self.tabs[i].title.chars().take(35).collect::<String>();
                    format!("Move {} {title}", if forward { "after" } else { "before" })
                })
                .unwrap_or_else(|| "This tab is already at the end of its range.".into())
        };
        use menu_appearance::Placement;
        let row = |id, label, enabled, glyph, group, help| menu_appearance::Command {
            preview: match id {
                6 => Some(Placement::Panel),
                16 => Some(Placement::Earlier),
                17 => Some(Placement::Later),
                _ => None,
            },
            id,
            label,
            enabled,
            checked: false,
            destructive: matches!(id, 2 | 14 | 15),
            path: match id {
                16 | 17 => &["Move to"],
                14 | 15 => &["Close tabs"],
                _ => &[],
            },
            glyph,
            group,
            help,
        };
        let mut items = vec![
            row(
                1,
                if tab.pinned { "Unpin tab" } else { "Pin tab" },
                true,
                0xe718,
                "Page",
                if tab.pinned {
                    "Move this page into the regular tab list.".into()
                } else {
                    format!("Keep this page pinned in {}.", self.spaces.name)
                },
            ),
            row(
                3,
                "Site information…",
                site,
                0xe946,
                "Page",
                format!("View permissions and connection details for {site_name}."),
            ),
            row(
                6,
                "Open in side panel",
                true,
                0xe89f,
                "Page",
                "Keep this page beside the main browsing area.".into(),
            ),
            row(
                7,
                "Add to new tab page",
                self.private_folder.is_none() && site,
                0xe734,
                "Page",
                "Add a shortcut to this page on the new tab screen.".into(),
            ),
            row(
                11,
                "Back to pinned page",
                tab.pin_id.is_some(),
                0xe72b,
                "Organization",
                "Return this pin to its saved address.".into(),
            ),
            row(
                12,
                "Always open this site in this space",
                site && self.workspace.on(workspace_settings::Item::Routes)
                    && self.private_folder.is_none(),
                0xe8ad,
                "Organization",
                format!(
                    "Open future links from {site_name} in {}.",
                    self.spaces.name
                ),
            ),
            row(
                13,
                if global {
                    "Keep in this space only"
                } else {
                    "Keep in every space"
                },
                tab.pin_id.is_some() && self.private_folder.is_none(),
                0xe8a7,
                "Organization",
                if global {
                    format!("Limit this pin to {}.", self.spaces.name)
                } else {
                    "Make this pin available in every Space in this profile.".into()
                },
            ),
            row(
                16,
                if self.preferences.horizontal {
                    "Move left"
                } else {
                    "Move up"
                },
                self.move_neighbor(index, false).is_some(),
                if self.preferences.horizontal {
                    0xe72b
                } else {
                    0xe74a
                },
                "Position",
                describe_move(false),
            ),
            row(
                17,
                if self.preferences.horizontal {
                    "Move right"
                } else {
                    "Move down"
                },
                self.move_neighbor(index, true).is_some(),
                if self.preferences.horizontal {
                    0xe72a
                } else {
                    0xe74b
                },
                "Position",
                describe_move(true),
            ),
            row(
                4,
                "Reopen closed tab\tCtrl+Shift+T",
                can_reopen,
                0xe7a7,
                "History",
                "Restore the most recently closed tab.".into(),
            ),
            row(
                5,
                "Recently closed…",
                can_reopen,
                0xe81c,
                "History",
                "Choose a recently closed tab or group to restore.".into(),
            ),
            row(
                2,
                "Close tab",
                true,
                0xe8bb,
                "Close",
                format!(
                    "Close the current tab · {}.",
                    tab.title.chars().take(40).collect::<String>()
                ),
            ),
            row(
                14,
                "Close other unpinned tabs",
                other_count > 0,
                0xe8b1,
                "Close",
                format!(
                    "Close {other_count} other unpinned {}. Keep this tab and all pins.",
                    if other_count == 1 { "tab" } else { "tabs" }
                ),
            ),
            row(
                15,
                "Close tab group",
                tab.group.is_some() && !tab.pinned,
                0xe8f1,
                "Close",
                tab.group
                    .as_ref()
                    .map(|name| {
                        format!(
                            "Close {group_count} unpinned {} in {name}.",
                            if group_count == 1 { "tab" } else { "tabs" }
                        )
                    })
                    .unwrap_or_else(|| "This tab has no group.".into()),
            ),
        ];
        let groups = self
            .tabs
            .iter()
            .filter_map(|t| t.group.clone())
            .collect::<std::collections::BTreeSet<_>>();
        let spaces = if self.workspace.on(workspace_settings::Item::Spaces) {
            self.tab_space_destinations()?
        } else {
            Vec::new()
        };
        let names: Vec<_> = self.workspace.shelves.folder_destinations(self.spaces.id);
        let mut destinations = Vec::new();
        for (i, name) in groups.iter().enumerate() {
            destinations.push((
                name.as_str(),
                Target::Group(i),
                tab.group.as_ref() == Some(name),
            ));
        }
        destinations.push(("New group…", Target::Group(groups.len()), false));
        if tab.group.is_some() {
            for (n, label) in [
                "Rename group…",
                "Remove from group",
                "Ungroup all tabs",
                "Close group",
            ]
            .iter()
            .enumerate()
            {
                destinations.push((*label, Target::Group(groups.len() + 1 + n), false));
            }
        }
        if self.workspace.on(workspace_settings::Item::Spaces) {
            for (id, name) in &spaces {
                if self.storage_key(*id, self.spaces.profile)? == self.spaces.store {
                    destinations.push((name.as_str(), Target::Space(Some(*id)), false));
                }
            }
            destinations.push(("New space…", Target::Space(None), false));
        }
        if self.workspace.on(workspace_settings::Item::PinRows) {
            destinations.push(("Pin as a row", Target::Row(true), false));
            destinations.push(("Pin as a square", Target::Row(false), false));
            for (id, name) in &names {
                destinations.push((name.as_str(), Target::Folder(Some(id)), false));
            }
            destinations.push(("New folder…", Target::Folder(None), false));
        }
        let insertion = items.iter().position(|c| c.id == 11).unwrap_or(0);
        items.splice(
            insertion..insertion,
            destinations
                .iter()
                .enumerate()
                .map(|(n, (label, target, checked))| {
                    let path: &'static [&'static str] = match target {
                        Target::Group(_) => &["Move to", "Group"],
                        Target::Space(_) => &["Move to", "Space"],
                        Target::Row(_) | Target::Folder(_) => &["Move to", "Pinned tabs"],
                    };
                    menu_appearance::Command {
                        id: 100 + n,
                        label,
                        enabled: true,
                        checked: *checked,
                        destructive: matches!(target,Target::Group(i) if *i == groups.len()+4),
                        glyph: 0,
                        path,
                        group: "Organization",
                        help: String::new(),
                        preview: None,
                    }
                }),
        );
        items.retain(|c| !matches!(c.id, 11 | 13) || tab.pin_id.is_some());
        let choice = self.show_commands(x, y, &items)?;
        if let Some((_, target, _)) = choice
            .and_then(|v| v.checked_sub(99))
            .and_then(|n| destinations.get(n))
        {
            return match *target {
                Target::Group(i) => self.apply_group_choice(index, &groups, i),
                Target::Space(Some(id)) => self.move_tab_to_space(tab.id, id),
                Target::Space(None) => {
                    self.ask_name(NameTarget::MoveToNewSpace(tab.id), "New space")
                }
                Target::Row(listed) => self.write_pin_row(index, listed, None),
                Target::Folder(Some(folder)) => self.write_pin_row(index, true, Some(folder)),
                Target::Folder(None) => self.ask_name(NameTarget::PinFolder(tab.id), "New folder"),
            };
        }
        match choice {
            Some(0) => self.action(Action::Pin),
            Some(1) => self.action(Action::Close),
            Some(2) => self.site_card(x, y),
            Some(3) => self.action(Action::ReopenTab),
            Some(4) => self.recently_closed_menu(x, y),
            Some(5) => self.action(Action::PageInPanel),
            Some(6) => {
                let (url, title) = (tab.url.clone(), tab.title.clone());
                self.save_tile(&url, &title)
            }
            Some(10) => self.pin_home(index),
            Some(12) => {
                if let Some(id) = tab.pin_id {
                    pin_sharing::change(
                        &mut self.library,
                        self.spaces.profile,
                        id,
                        &tab.title,
                        !global,
                    )
                    .map_err(spaces::database_error)?;
                }
                self.workspace
                    .shelves
                    .load(&self.library)
                    .map_err(spaces::database_error)?;
                self.invalidate();
                Ok(())
            }
            Some(13) => self.close_batch(index, false),
            Some(14) => self.close_batch(index, true),
            Some(15) => self.move_tab_row(index, false),
            Some(16) => self.move_tab_row(index, true),
            Some(11) => {
                if let Some(host) = shield::host(&tab.url) {
                    self.library.execute("INSERT INTO space_routes(host,space) VALUES(?,?) ON CONFLICT(host) DO UPDATE SET space=excluded.space",rusqlite::params![host,self.spaces.id]).map_err(spaces::database_error)?;
                }
                Ok(())
            }
            _ => Ok(()),
        }
    }
}
