use crate::{workspace_settings::Item, Tab};

#[derive(Default)]
pub(crate) struct Run {
    parent: Option<u64>,
    children: Vec<u64>,
}

pub(crate) fn first_loose(tabs: &[Tab]) -> usize {
    tabs.iter().position(|t| !t.pinned).unwrap_or(tabs.len())
}
impl Run {
    pub(crate) fn navigated(&mut self, id: u64) {
        if self.parent == Some(id) {
            *self = Self::default();
        }
    }
    pub(crate) fn selected(&mut self, old: Option<u64>, new: u64, front_beside: bool) {
        let member = |id| self.parent == Some(id) || self.children.contains(&id);
        if !front_beside || !old.is_some_and(member) || !member(new) {
            *self = Self::default();
        }
    }
    pub(crate) fn record(&mut self, tabs: &[Tab], parent: u64, child: u64) {
        if self.parent != Some(parent) {
            self.children.clear();
        }
        self.children.retain(|id| tabs.iter().any(|t| t.id == *id));
        self.parent = Some(parent);
        self.children.push(child);
    }
    fn beside(
        &self,
        tabs: &[Tab],
        source: usize,
        split: Option<[u64; 2]>,
        front_beside: bool,
    ) -> usize {
        let tab = &tabs[source];
        let last = (self.parent == Some(tab.id))
            .then(|| {
                if front_beside {
                    tabs.iter().rposition(|t| self.children.contains(&t.id))
                } else {
                    self.children
                        .last()
                        .and_then(|id| tabs.iter().position(|t| t.id == *id))
                }
            })
            .flatten()
            .filter(|&i| {
                !tabs[i].pinned && tabs[i].group == tab.group && (tab.pinned || i > source)
            });
        let anchor = last.unwrap_or(source);
        let right = split
            .filter(|pair| pair.contains(&tabs[anchor].id))
            .and_then(|pair| tabs.iter().position(|t| t.id == pair[1]));
        if tabs[anchor].pinned && right.is_none() {
            return first_loose(tabs);
        }
        right
            .unwrap_or(anchor)
            .saturating_add(1)
            .max(first_loose(tabs))
            .min(tabs.len())
    }
}
impl crate::workspace_settings::State {
    pub(crate) fn front_beside(&self) -> bool {
        self.number(Item::NewTabPosition) == 0 && self.on(Item::FrontBeside)
    }
    pub(crate) fn link_position(
        &self,
        tabs: &[Tab],
        source: usize,
        split: Option<[u64; 2]>,
        background: bool,
    ) -> usize {
        if !tabs.is_empty() && (background || self.front_beside()) {
            self.link_run
                .beside(tabs, source, split, self.front_beside())
        } else if self.number(Item::NewTabPosition) == 1 {
            first_loose(tabs)
        } else {
            tabs.len()
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    use crate::{library, workspace_settings::State};
    fn tab(id: u64) -> Tab {
        Tab::new(id, "about:blank".into(), 1)
    }
    #[test]
    fn child_runs_follow_click_order_groups_pins_splits_and_selection() {
        let db = library::open(true).unwrap();
        let mut state = State::default();
        state.reload(&db).unwrap();
        assert!(state.front_beside());
        let mut tabs: Vec<_> = (1..=5).map(tab).collect();
        tabs[0].pinned = true;
        tabs[1].pinned = true;
        tabs[2].group = Some("Work".into());
        tabs[3].group = Some("Work".into());
        state.selected(3);
        assert_eq!(state.link_position(&tabs, 2, Some([3, 4]), true), 4);
        assert_eq!(state.link_position(&tabs, 0, None, false), 2);
        for id in [10, 11, 12] {
            let place = state.link_position(&tabs, 2, None, false);
            state.link_run.record(&tabs, 3, id);
            let mut child = tab(id);
            child.group = Some("Work".into());
            tabs.insert(place, child);
            state.selected(id);
            state.selected(3);
        }
        assert_eq!(
            tabs.iter().map(|t| t.id).collect::<Vec<_>>(),
            [1, 2, 3, 10, 11, 12, 4, 5]
        );
        tabs.retain(|t| t.id != 12);
        assert_eq!(state.link_position(&tabs, 2, None, false), 5);
        tabs[4].group = Some("Other".into());
        assert_eq!(state.link_position(&tabs, 2, None, false), 3);
        tabs[4].group = Some("Work".into());
        state.selected(5);
        state.selected(3);
        assert_eq!(state.link_position(&tabs, 2, None, false), 3);
        for (position, front) in [(1, 2), (2, tabs.len())] {
            db.execute(
                "INSERT OR REPLACE INTO workspace_settings VALUES('tabs.newPlace',?)",
                [position],
            )
            .unwrap();
            state.reload(&db).unwrap();
            assert_eq!(state.link_position(&tabs, 2, None, false), front);
            assert_eq!(state.link_position(&tabs, 2, None, true), 3);
            state.link_run.record(&tabs, 3, 11);
            assert_eq!(state.link_position(&tabs, 2, None, true), 5);
            state.link_run.navigated(3);
            assert_eq!(state.link_position(&tabs, 2, None, true), 3);
        }
    }
}
