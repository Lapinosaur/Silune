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
        self.project_rows(None)
    }
    pub(super) fn project_rows<'a>(
        &'a self,
        incoming: Option<(usize, bool, Option<&'a str>)>,
    ) -> Vec<Row> {
        let n = self.tabs.len();
        let entries = || {
            (0..n + usize::from(incoming.is_some())).map(move |pos| {
                if let Some((at, pinned, group)) = incoming {
                    if pos == at {
                        return (n, pinned, group);
                    }
                }
                let i = pos - usize::from(incoming.is_some_and(|(at, _, _)| pos > at));
                (i, self.tabs[i].pinned, self.tabs[i].group.as_deref())
            })
        };
        let mut seen = BTreeSet::new();
        let mut rows = if self.preferences.horizontal {
            entries()
                .filter(|(_, p, _)| *p)
                .map(|(i, _, _)| Row::Tab(i))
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
        for (i, _, group) in entries().filter(|(_, p, _)| !p) {
            if let Some(group) = group {
                if seen.insert(group) {
                    rows.push(Row::Group(i));
                    if !self.spaces.folded.contains(group) {
                        rows.extend(
                            entries()
                                .filter(|(_, p, g)| !p && *g == Some(group))
                                .map(|(i, _, _)| Row::Tab(i)),
                        );
                    } else if incoming.is_some_and(|(_, pin, g)| !pin && g == Some(group)) {
                        rows.push(Row::Tab(n));
                    }
                }
            } else if separate {
                loose.push(Row::Tab(i));
            } else {
                rows.push(Row::Tab(i));
            }
        }
        if separate
            && entries().any(|(_, p, g)| p || g.is_some())
            && (incoming.is_some_and(|(_, p, g)| !p && g.is_none())
                || self.tabs.iter().any(|t| {
                    self.listed(t) || !t.pinned && t.group.is_none() && t.url != navigation::HOME
                }))
        {
            rows.push(Row::KeepLine);
        }
        rows.extend(loose);
        rows
    }
    pub(crate) unsafe fn group_selected_tabs(&mut self, ids: &[u64], name: &str) -> Result<()> {
        if !ids
            .iter()
            .all(|id| self.tabs.iter().any(|t| t.id == *id && !t.pinned))
        {
            return Ok(());
        }
        let before = self.group_state();
        for tab in self.tabs.iter_mut().filter(|t| ids.contains(&t.id)) {
            tab.group = Some(name.to_owned());
        }
        self.spaces.folded.remove(name);
        self.selected_tabs.clear();
        self.remember_group_move(before)?;
        self.reveal_active();
        self.invalidate();
        Ok(())
    }
    pub(crate) unsafe fn group_menu(&mut self, index: usize, x: f32, y: f32) -> Result<()> {
        let tab = &self.tabs[index];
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
        self.apply_group_choice(index, &groups, choice)
    }
    pub(crate) unsafe fn apply_group_choice(
        &mut self,
        index: usize,
        groups: &BTreeSet<String>,
        choice: usize,
    ) -> Result<()> {
        let id = self.tabs[index].id;
        let current = self.tabs[index].group.clone();
        let before = self.group_state();
        if let Some(group) = groups.iter().nth(choice) {
            self.set_pin(index, false)?;
            self.tabs[index].group = Some(group.clone());
            self.spaces.folded.remove(group);
        } else {
            match choice - groups.len() {
                0 => return self.ask_name(NameTarget::Group(id), "New group"),
                1 => {
                    return self.ask_name(
                        NameTarget::RenameGroup(id),
                        current.as_deref().unwrap_or(""),
                    )
                }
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
        self.remember_group_move(before)?;
        self.reveal_active();
        self.invalidate();
        Ok(())
    }
}
