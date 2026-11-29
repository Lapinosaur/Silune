use crate::*;
use std::collections::BTreeSet;

#[derive(Clone, Copy, PartialEq)]
pub enum Row {
    KeepLine,
    Group(usize),
    Folder(usize),
    Tab(usize),
}

impl App {
    pub(crate) fn sidebar_rows(&self) -> Vec<Row> {
        let mut seen = BTreeSet::new();
        let mut rows = if self.preferences.horizontal {
            self.tabs
                .iter()
                .enumerate()
                .filter(|(_, t)| t.pinned)
                .map(|(i, _)| Row::Tab(i))
                .collect()
        } else {
            if self.workspace.on(workspace_settings::Item::PinRows) {
                self.pin_rows()
            } else {
                Vec::new()
            }
        };
        let separate =
            !self.preferences.horizontal && self.workspace.on(workspace_settings::Item::PinRows);
        let mut loose = Vec::new();
        for (i, t) in self.tabs.iter().enumerate().filter(|(_, t)| !t.pinned) {
            if let Some(group) = t.group.as_deref() {
                if seen.insert(group) {
                    rows.push(Row::Group(i));
                    if !self.spaces.folded.contains(group) {
                        rows.extend(
                            self.tabs
                                .iter()
                                .enumerate()
                                .filter(|(_, tab)| {
                                    !tab.pinned && tab.group.as_deref() == Some(group)
                                })
                                .map(|(index, _)| Row::Tab(index)),
                        );
                    }
                }
            } else if separate {
                loose.push(Row::Tab(i));
            } else {
                rows.push(Row::Tab(i));
            }
        }
        if separate
            && self.tabs.iter().any(|t| t.pinned || t.group.is_some())
            && self.tabs.iter().any(|t| {
                self.listed(t) || !t.pinned && t.group.is_none() && t.url != navigation::HOME
            })
        {
            rows.push(Row::KeepLine);
        }
        rows.extend(loose);
        rows
    }
    pub(crate) unsafe fn group_menu(&mut self, index: usize, x: f32, y: f32) -> Result<()> {
        let tab = &self.tabs[index];
        let id = tab.id;
        let current = tab.group.clone();
        let groups: BTreeSet<_> = self.tabs.iter().filter_map(|t| t.group.clone()).collect();
        let mut options: Vec<_> = groups.iter().map(String::as_str).collect();
        options.push("New group…");
        if current.is_some() {
            options.extend([
                "Rename group…",
                "Remove from group",
                "Ungroup all tabs",
                "Close group",
            ]);
        }
        let Some(choice) =
            self.choose(x, y, options.into_iter(), current.as_deref().unwrap_or(""))?
        else {
            return Ok(());
        };
        if let Some(group) = groups.iter().nth(choice) {
            self.set_pin(index, false)?;
            self.tabs[index].group = Some(group.clone());
            self.spaces.folded.remove(group);
        } else {
            match choice - groups.len() {
                0 => self.ask_name(NameTarget::Group(id), "New group")?,
                1 => self.ask_name(
                    NameTarget::RenameGroup(id),
                    current.as_deref().unwrap_or(""),
                )?,
                2 => {
                    self.tabs[index].group = None;
                    self.tabs[index].rest.touch();
                }
                3 => {
                    for t in &mut self.tabs {
                        if t.group == current {
                            t.group = None;
                            t.rest.touch();
                        }
                    }
                    if let Some(name) = current {
                        self.spaces.folded.remove(&name);
                    }
                }
                4 => return self.close_batch(index, true),
                _ => {}
            }
        }
        self.reveal_active();
        self.invalidate();
        Ok(())
    }
}
