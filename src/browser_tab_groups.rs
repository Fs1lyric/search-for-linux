//! Port of Browser.swift's tab groups and picked tabs (Browser.addTabGroup …
//! Browser.extendTabSelection, Browser.pickedTabs, Browser.carried): named
//! sections of ordinary tabs in one space's row, and the tabs picked with
//! Ctrl- or Shift-click. The row stays flat; each tab's group id says where
//! it is shown, and arrange_grouped_tabs keeps the row in the order shown.
//!
//! Owed: Move Group to Space (Browser.move(group:toSpace:)) and Close
//! Group's one-step reopen (closedGroups, reopen(batch:)).

use crate::browser::{Browser, Event};
use crate::tab::TabRef;
use crate::tab_group::TabGroup;
use crate::tab_groups::GroupDropTarget;
use std::collections::{HashMap, HashSet};

/// Settings' "Named, collapsible sections in the sidebar": always on since
/// upstream's Settings rework (Prefs.usesTabGroups is never written).
pub fn uses_tab_groups() -> bool {
    true
}

/// Ctrl, Shift as held on a click.
#[derive(Clone, Copy, Default, Debug)]
pub struct Held {
    pub command: bool,
    pub shift: bool,
}

impl Browser {
    // MARK: - the row as shown

    /// The split a tab is in, if any.
    pub fn split_for(&self, id: &str) -> Option<crate::split::TabSplit> {
        self.splits
            .borrow()
            .iter()
            .find(|s| s.contains(id))
            .cloned()
    }

    /// The splits' later pages, which stand in no place of their own.
    fn paired_off(&self) -> HashSet<String> {
        let mut ids = HashSet::new();
        for pair in self.splits.borrow().iter() {
            for id in pair.tabs.iter().skip(1) {
                ids.insert(id.clone());
            }
        }
        ids
    }

    pub fn displayed_tabs(&self) -> Vec<TabRef> {
        let off = self.paired_off();
        self.tabs
            .borrow()
            .iter()
            .filter(|t| !off.contains(&t.id))
            .cloned()
            .collect()
    }

    /// Whether a tab has a place of its own in the row.
    #[allow(dead_code)] // for TabDrag and the space menu's Fold All, next to port
    pub fn stands_in_row(&self, tab: &TabRef) -> bool {
        self.split_for(&tab.id)
            .map(|s| s.tabs.first() == Some(&tab.id))
            .unwrap_or(true)
    }

    /// The loose tabs among `row`, by the group each is shown in.
    fn grouping(&self, row: &[TabRef]) -> HashMap<Option<String>, Vec<TabRef>> {
        let known: HashSet<String> = self
            .tab_groups
            .borrow()
            .iter()
            .map(|g| g.id.clone())
            .collect();
        let mut buckets: HashMap<Option<String>, Vec<TabRef>> = HashMap::new();
        for tab in row.iter().filter(|t| t.pin.borrow().is_none()) {
            let id = tab.group_id.borrow().clone().filter(|g| known.contains(g));
            buckets.entry(id).or_default().push(tab.clone());
        }
        buckets
    }

    /// The group a tab is shown in: none for a pin, or for a group this
    /// space doesn't have, which is shown with the loose tabs.
    pub fn group_of(&self, tab: &TabRef) -> Option<String> {
        if tab.pin.borrow().is_some() {
            return None;
        }
        let id = tab.group_id.borrow().clone()?;
        self.tab_groups
            .borrow()
            .iter()
            .any(|g| g.id == id)
            .then_some(id)
    }

    pub fn tabs_in(&self, group: Option<&str>) -> Vec<TabRef> {
        let row = self.tabs.borrow().clone();
        self.grouping(&row)
            .remove(&group.map(str::to_string))
            .unwrap_or_default()
    }

    fn visible(&self, group: &TabGroup, members: &[TabRef], off: &HashSet<String>) -> Vec<TabRef> {
        let shown: Vec<TabRef> = members
            .iter()
            .filter(|t| !off.contains(&t.id))
            .cloned()
            .collect();
        if !group.collapsed {
            return shown;
        }
        let front = self
            .active_split()
            .and_then(|s| s.tabs.first().cloned())
            .or_else(|| self.active().map(|t| t.id.clone()));
        shown
            .into_iter()
            .filter(|t| Some(&t.id) == front.as_ref())
            .collect()
    }

    /// A folded group shows its name alone, and the tab in front if it is in there.
    pub fn visible_tabs_in(&self, group: &TabGroup) -> Vec<TabRef> {
        let members = self.tabs_in(Some(&group.id));
        self.visible(group, &members, &self.paired_off())
    }

    /// The tabs as they are on screen: the ones folded away in a group are
    /// not among them.
    pub fn shown_tabs(&self) -> Vec<TabRef> {
        if !uses_tab_groups() {
            return self.displayed_tabs();
        }
        let off = self.paired_off();
        let row = self.tabs.borrow().clone();
        let mut buckets = self.grouping(&row);
        let mut out: Vec<TabRef> = row
            .iter()
            .filter(|t| t.pin.borrow().is_some() && !off.contains(&t.id))
            .cloned()
            .collect();
        for g in self.tab_groups.borrow().clone() {
            let members = buckets.remove(&Some(g.id.clone())).unwrap_or_default();
            out.extend(self.visible(&g, &members, &off));
        }
        out.extend(
            buckets
                .remove(&None)
                .unwrap_or_default()
                .into_iter()
                .filter(|t| !off.contains(&t.id)),
        );
        out
    }

    /// The row in the order it is shown: the pins, each group's tabs in the
    /// groups' order, then the tabs in none. Run after every change to a
    /// group and to the row's membership.
    pub fn arrange_grouped_tabs(&self) {
        if !uses_tab_groups() {
            return;
        }
        let representatives = self.displayed_tabs();
        let pins: Vec<TabRef> = representatives
            .iter()
            .filter(|t| t.pin.borrow().is_some())
            .cloned()
            .collect();
        let mut buckets = self.grouping(&representatives);
        let mut lead: Vec<TabRef> = pins;
        for g in self.tab_groups.borrow().iter() {
            lead.extend(buckets.remove(&Some(g.id.clone())).unwrap_or_default());
        }
        lead.extend(buckets.remove(&None).unwrap_or_default());
        let by_id: HashMap<String, TabRef> = self
            .tabs
            .borrow()
            .iter()
            .map(|t| (t.id.clone(), t.clone()))
            .collect();
        let pairs: HashMap<String, Vec<String>> = self
            .splits
            .borrow()
            .iter()
            .filter_map(|s| Some((s.tabs.first()?.clone(), s.tabs.clone())))
            .collect();
        let order: Vec<TabRef> = lead
            .iter()
            .flat_map(|t| match pairs.get(&t.id) {
                Some(ids) => ids.iter().filter_map(|i| by_id.get(i).cloned()).collect(),
                None => vec![t.clone()],
            })
            .collect();
        let same = {
            let tabs = self.tabs.borrow();
            order.len() == tabs.len() && order.iter().zip(tabs.iter()).all(|(a, b)| a.id == b.id)
        };
        if !same && order.len() == self.tabs.borrow().len() {
            *self.tabs.borrow_mut() = order;
        }
    }

    /// A group lasts as long as its tabs.
    pub(crate) fn remove_empty_group(&self, id: Option<&str>) {
        let Some(id) = id else { return };
        if self
            .tabs
            .borrow()
            .iter()
            .any(|t| t.group_id.borrow().as_deref() == Some(id))
        {
            return;
        }
        self.tab_groups.borrow_mut().retain(|g| g.id != id);
        if self.editing_group.borrow().as_deref() == Some(id) {
            *self.editing_group.borrow_mut() = None;
        }
    }

    fn groups_changed(&self) {
        self.tell(Event::Tabs);
        self.save_soon();
    }

    // MARK: - groups

    /// A section can be made empty, then filled from a tab's menu.
    pub fn add_tab_group(&self, tab: &TabRef) -> String {
        let id = crate::ids::uuid();
        let n = self.tab_groups.borrow().len() + 1;
        self.tab_groups.borrow_mut().push(TabGroup {
            id: id.clone(),
            name: format!("Group {n}"),
            collapsed: false,
            colour: None,
        });
        *self.editing_group.borrow_mut() = Some(id.clone());
        self.move_to_group(tab, Some(&id));
        // A tab that can't be in a group (a pin, a private one) leaves none behind.
        self.remove_empty_group(Some(&id));
        self.groups_changed();
        id
    }

    pub fn rename_tab_group(&self, id: &str, name: &str) {
        let trimmed = name.trim();
        if trimmed.is_empty() {
            return;
        }
        let mut groups = self.tab_groups.borrow_mut();
        let Some(g) = groups.iter_mut().find(|g| g.id == id) else {
            return;
        };
        g.name = trimmed.to_string();
        drop(groups);
        self.groups_changed();
    }

    pub fn toggle_tab_group(&self, id: &str) {
        let mut groups = self.tab_groups.borrow_mut();
        let Some(g) = groups.iter_mut().find(|g| g.id == id) else {
            return;
        };
        g.collapsed = !g.collapsed;
        drop(groups);
        self.groups_changed();
    }

    pub fn set_tab_group_colour(&self, id: &str, colour: usize) {
        if colour >= crate::spaces::COLOURS.len() {
            return;
        }
        let choice = (colour != 0).then_some(colour as i64);
        let mut groups = self.tab_groups.borrow_mut();
        let Some(g) = groups.iter_mut().find(|g| g.id == id) else {
            return;
        };
        if g.colour == choice {
            return;
        }
        g.colour = choice;
        drop(groups);
        self.groups_changed();
    }

    /// Fold All Groups / Unfold All Groups.
    pub fn fold_all_groups(&self, fold: bool) {
        if !self.tab_groups.borrow().iter().any(|g| g.collapsed != fold) {
            return;
        }
        for g in self.tab_groups.borrow_mut().iter_mut() {
            g.collapsed = fold;
        }
        self.groups_changed();
    }

    #[allow(dead_code)] // for TabDrag and the space menu's Fold All, next to port
    pub fn can_fold_all_groups(&self) -> bool {
        uses_tab_groups() && self.tab_groups.borrow().iter().any(|g| !g.collapsed)
    }

    #[allow(dead_code)] // for TabDrag and the space menu's Fold All, next to port
    pub fn can_unfold_all_groups(&self) -> bool {
        uses_tab_groups() && self.tab_groups.borrow().iter().any(|g| g.collapsed)
    }

    /// Ungroup Tabs.
    pub fn remove_tab_group(&self, id: &str) {
        if !self.tab_groups.borrow().iter().any(|g| g.id == id) {
            return;
        }
        for tab in self.tabs.borrow().iter() {
            if tab.group_id.borrow().as_deref() == Some(id) {
                *tab.group_id.borrow_mut() = None;
            }
        }
        self.tab_groups.borrow_mut().retain(|g| g.id != id);
        self.arrange_grouped_tabs();
        if self.editing_group.borrow().as_deref() == Some(id) {
            *self.editing_group.borrow_mut() = None;
        }
        self.groups_changed();
    }

    /// Close Group: the group and every tab in it, the page on screen last.
    pub fn close_tab_group(&self, id: &str) {
        if !self.tab_groups.borrow().iter().any(|g| g.id == id) {
            return;
        }
        let going: Vec<TabRef> = self
            .tabs
            .borrow()
            .iter()
            .filter(|t| t.group_id.borrow().as_deref() == Some(id))
            .cloned()
            .collect();
        let visible: HashSet<String> = match self.active_split() {
            Some(s) => s.tabs.into_iter().collect(),
            None => self.active().map(|t| t.id.clone()).into_iter().collect(),
        };
        for t in going.iter().filter(|t| !visible.contains(&t.id)) {
            self.close(&t.id);
        }
        for t in going.iter().filter(|t| visible.contains(&t.id)) {
            self.close(&t.id);
        }
        if self.tab_groups.borrow().iter().any(|g| g.id == id) {
            self.remove_tab_group(id);
        }
        self.groups_changed();
    }

    /// Into a group (None: out of its group). A split is one place in the
    /// row: both halves go, and stay a split.
    pub fn move_to_group(&self, tab: &TabRef, id: Option<&str>) {
        let known = id.is_none_or(|g| self.tab_groups.borrow().iter().any(|x| x.id == g));
        if self.index(&tab.id).is_none() || tab.pin.borrow().is_some() || tab.shy || !known {
            eprintln!(
                "DBG move_to_group bail: index={:?} pin={} shy={} known={}",
                self.index(&tab.id),
                tab.pin.borrow().is_some(),
                tab.shy,
                known
            );
            return;
        }
        let previous = tab.group_id.borrow().clone();
        if previous.as_deref() == id {
            return;
        }
        let partners: Vec<TabRef> = self
            .split_for(&tab.id)
            .map(|s| {
                s.tabs
                    .iter()
                    .filter(|i| **i != tab.id)
                    .filter_map(|i| self.tab(i))
                    .collect()
            })
            .unwrap_or_default();
        *tab.group_id.borrow_mut() = id.map(str::to_string);
        for p in &partners {
            *p.group_id.borrow_mut() = id.map(str::to_string);
        }
        self.remove_empty_group(previous.as_deref());
        self.arrange_grouped_tabs();
        if let Some(id) = id
            && let Some(g) = self.tab_groups.borrow_mut().iter_mut().find(|g| g.id == id)
        {
            g.collapsed = false;
        }
        self.groups_changed();
    }

    /// Dropped on a group's heading or beside one of its tabs. One step for
    /// undo, the tabs picked with it and all (MovePicked.undoable_move).
    pub fn move_to_target(&self, tab: &TabRef, target: &GroupDropTarget, detaching: bool) {
        self.undoable_move(|| self.carry_to_group(tab, target, detaching));
    }

    fn carry_to_group(&self, tab: &TabRef, target: &GroupDropTarget, detaching: bool) {
        if self.index(&tab.id).is_none()
            || !self
                .tab_groups
                .borrow()
                .iter()
                .any(|g| g.id == target.group)
        {
            return;
        }
        let moving = if detaching {
            vec![tab.clone()]
        } else {
            self.carried(tab)
        };
        if moving.iter().any(|t| t.pin.borrow().is_some() || t.shy) {
            return;
        }
        let ids: HashSet<String> = moving.iter().map(|t| t.id.clone()).collect();
        let mut anchor: Option<TabRef> = None;
        if let Some(member) = &target.member {
            let Some(found) = self.tab(member) else {
                return;
            };
            if found.group_id.borrow().as_deref() != Some(target.group.as_str())
                || found.pin.borrow().is_some()
                || found.shy
                || ids.contains(member)
            {
                return;
            }
            let pair = self
                .split_for(&found.id)
                .filter(|p| !(detaching && p.contains(&tab.id)));
            let anchor_id = pair.and_then(|p| {
                if target.after {
                    p.tabs.last().cloned()
                } else {
                    p.tabs.first().cloned()
                }
            });
            anchor = anchor_id.and_then(|i| self.tab(&i)).or(Some(found));
        }
        let mut row: Vec<TabRef> = self
            .tabs
            .borrow()
            .iter()
            .filter(|t| !ids.contains(&t.id))
            .cloned()
            .collect();
        let insertion = match anchor.and_then(|a| row.iter().position(|t| t.id == a.id)) {
            Some(i) => i + usize::from(target.after),
            None => row
                .iter()
                .rposition(|t| t.group_id.borrow().as_deref() == Some(target.group.as_str()))
                .map(|i| i + 1)
                .or_else(|| row.iter().position(|t| t.pin.borrow().is_none()))
                .unwrap_or(row.len()),
        };
        let previous: HashSet<String> = moving
            .iter()
            .filter_map(|t| t.group_id.borrow().clone())
            .collect();
        if detaching {
            self.drop_from_splits(&tab.id);
        }
        for m in &moving {
            *m.group_id.borrow_mut() = Some(target.group.clone());
        }
        for (k, m) in moving.into_iter().enumerate() {
            row.insert(insertion + k, m);
        }
        if let Some(g) = self
            .tab_groups
            .borrow_mut()
            .iter_mut()
            .find(|g| g.id == target.group)
        {
            g.collapsed = false;
        }
        *self.tabs.borrow_mut() = row;
        for id in previous.iter().filter(|i| **i != target.group) {
            self.remove_empty_group(Some(id));
        }
        self.arrange_grouped_tabs();
        self.groups_changed();
    }

    /// Carried out of its group and let go among the tabs in none: in front
    /// of `loose`, or after the last of them.
    pub fn move_out_of_group(&self, tab: &TabRef, loose: Option<&str>) {
        self.undoable_move(|| self.carry_out_of_group(tab, loose));
    }

    fn carry_out_of_group(&self, tab: &TabRef, loose: Option<&str>) {
        if !uses_tab_groups() || self.index(&tab.id).is_none() {
            return;
        }
        let moving = self.carried(tab);
        if moving.iter().any(|t| t.pin.borrow().is_some() || t.shy)
            || !moving.iter().any(|t| self.group_of(t).is_some())
        {
            return;
        }
        let ids: HashSet<String> = moving.iter().map(|t| t.id.clone()).collect();
        let mut row: Vec<TabRef> = self
            .tabs
            .borrow()
            .iter()
            .filter(|t| !ids.contains(&t.id))
            .cloned()
            .collect();
        let insertion = loose
            .and_then(|id| {
                row.iter().position(|t| {
                    t.id == id && t.pin.borrow().is_none() && self.group_of(t).is_none()
                })
            })
            .unwrap_or(row.len());
        let previous: HashSet<String> = moving
            .iter()
            .filter_map(|t| t.group_id.borrow().clone())
            .collect();
        for m in &moving {
            *m.group_id.borrow_mut() = None;
        }
        for (k, m) in moving.into_iter().enumerate() {
            row.insert(insertion + k, m);
        }
        *self.tabs.borrow_mut() = row;
        for id in &previous {
            self.remove_empty_group(Some(id));
        }
        self.arrange_grouped_tabs();
        self.groups_changed();
    }

    /// A group's heading dragged to another group's place.
    pub fn move_tab_group(&self, id: &str, index: usize) {
        let mut groups = self.tab_groups.borrow_mut();
        let Some(from) = groups.iter().position(|g| g.id == id) else {
            return;
        };
        if index >= groups.len() || from == index {
            return;
        }
        let g = groups.remove(from);
        groups.insert(index, g);
        drop(groups);
        self.arrange_grouped_tabs();
        self.groups_changed();
    }

    /// New Tab in Group: a new tab at the group's end, in front.
    pub fn new_tab_in_group(&self, id: &str) {
        if !uses_tab_groups() {
            return;
        }
        let mut groups = self.tab_groups.borrow_mut();
        let Some(g) = groups.iter_mut().find(|g| g.id == id) else {
            return;
        };
        g.collapsed = false;
        drop(groups);
        let tab = crate::tab::Tab::new(false, &self.space.borrow());
        self.adopt_tab(&tab);
        *tab.group_id.borrow_mut() = Some(id.to_string());
        let at = self.end_of_group(id);
        self.tabs.borrow_mut().insert(at, tab.clone());
        self.editing.set(false);
        self.typed.borrow_mut().clear();
        self.tell(Event::Tabs);
        self.select(&tab.id);
        self.save_soon();
    }

    /// Just after a group's last tab, a split's later page included.
    fn end_of_group(&self, id: &str) -> usize {
        let tabs = self.tabs.borrow();
        let Some(last) = tabs
            .iter()
            .rposition(|t| t.group_id.borrow().as_deref() == Some(id))
        else {
            return tabs
                .iter()
                .position(|t| t.pin.borrow().is_none())
                .unwrap_or(tabs.len());
        };
        let pair_end = self
            .split_for(&tabs[last].id)
            .and_then(|s| s.tabs.last().cloned())
            .and_then(|i| tabs.iter().position(|t| t.id == i))
            .unwrap_or(last);
        last.max(pair_end) + 1
    }

    // MARK: - picked tabs

    pub fn clear_tab_selection(&self) {
        self.selected.borrow_mut().clear();
        *self.selection_anchor.borrow_mut() = None;
    }

    /// Ctrl toggles one tab; Shift picks the visible run from the last
    /// clicked tab (or the tab in front when a selection begins). With
    /// Settings' "Ctrl-click on a pin opens a new tab" on, a pin clicked with
    /// Ctrl alone opens a tab from it instead (owed: commandClickPin).
    pub fn extend_tab_selection(&self, tab: &TabRef, held: Held) {
        let shown: Vec<String> = self
            .selectable_tabs()
            .iter()
            .map(|t| t.id.clone())
            .collect();
        let Some(end) = shown.iter().position(|i| *i == tab.id) else {
            return;
        };
        let active = self.active().map(|t| t.id.clone());
        if held.shift {
            let start_id = self
                .selection_anchor
                .borrow()
                .clone()
                .or(active)
                .unwrap_or(tab.id.clone());
            let start = shown.iter().position(|i| *i == start_id).unwrap_or(end);
            let range: HashSet<String> = shown[start.min(end)..=start.max(end)]
                .iter()
                .cloned()
                .collect();
            let mut sel = self.selected.borrow_mut();
            if held.command {
                sel.extend(range);
            } else {
                *sel = range;
            }
            *self.selection_anchor.borrow_mut() = Some(shown[start].clone());
        } else if held.command {
            let mut sel = self.selected.borrow_mut();
            if sel.is_empty()
                && let Some(a) = active.filter(|a| shown.contains(a))
            {
                sel.insert(a);
            }
            if !sel.insert(tab.id.clone()) {
                sel.remove(&tab.id);
            }
            *self.selection_anchor.borrow_mut() = Some(tab.id.clone());
        }
    }

    fn selectable_tabs(&self) -> Vec<TabRef> {
        self.shown_tabs()
            .into_iter()
            .flat_map(|t| match self.split_for(&t.id) {
                Some(s) => s.tabs.iter().filter_map(|i| self.tab(i)).collect(),
                None => vec![t],
            })
            .collect()
    }

    pub fn visible_selected_tab_count(&self) -> usize {
        let sel = self.selected.borrow();
        self.selectable_tabs()
            .iter()
            .filter(|t| sel.contains(&t.id))
            .count()
    }

    pub fn selected_tab_links(&self) -> Vec<String> {
        let sel = self.selected.borrow().clone();
        self.selectable_tabs()
            .iter()
            .filter(|t| sel.contains(&t.id))
            .filter_map(|t| t.address())
            .collect()
    }

    /// The tabs picked in the column that are shown, in the column's order.
    pub fn picked_tabs(&self) -> Vec<TabRef> {
        let sel = self.selected.borrow().clone();
        self.selectable_tabs()
            .into_iter()
            .filter(|t| sel.contains(&t.id))
            .collect()
    }

    /// One of several picked: a click on it doesn't drop the others.
    pub fn is_picked_among_others(&self, tab: &TabRef) -> bool {
        self.selected.borrow().contains(&tab.id) && self.visible_selected_tab_count() > 1
    }

    /// What a drag carries: the tab and its split, or, when it is one of
    /// several picked, every picked tab of its kind with their splits, in
    /// the row's order.
    pub fn carried(&self, tab: &TabRef) -> Vec<TabRef> {
        let picked = self.picked_tabs();
        if picked.len() <= 1 || !picked.iter().any(|t| t.id == tab.id) {
            return match self.split_for(&tab.id) {
                Some(s) => self
                    .tabs
                    .borrow()
                    .iter()
                    .filter(|t| s.contains(&t.id))
                    .cloned()
                    .collect(),
                None => vec![tab.clone()],
            };
        }
        let pinned = tab.pin.borrow().is_some();
        let ids: HashSet<String> = picked
            .iter()
            .filter(|p| {
                if p.pin.borrow().is_none() {
                    !pinned
                } else {
                    pinned && p.listed.get() == tab.listed.get()
                }
            })
            .flat_map(|p| match self.split_for(&p.id) {
                Some(s) => s.tabs,
                None => vec![p.id.clone()],
            })
            .collect();
        self.tabs
            .borrow()
            .iter()
            .filter(|t| ids.contains(&t.id))
            .cloned()
            .collect()
    }

    /// The selection, pruned to the tabs still in the row.
    pub fn prune_selection(&self) {
        let alive: HashSet<String> = self.tabs.borrow().iter().map(|t| t.id.clone()).collect();
        self.selected.borrow_mut().retain(|i| alive.contains(i));
        let gone = self
            .selection_anchor
            .borrow()
            .as_ref()
            .is_some_and(|a| !alive.contains(a));
        if gone {
            *self.selection_anchor.borrow_mut() = None;
        }
    }

    // MARK: - saved with the session

    pub fn group_records(&self) -> Option<Vec<crate::session::TabGroupRecord>> {
        let groups = self.tab_groups.borrow();
        if groups.is_empty() {
            return None;
        }
        Some(
            groups
                .iter()
                .filter_map(|g| serde_json::from_value(serde_json::to_value(g).ok()?).ok())
                .collect(),
        )
    }

    pub fn restore_groups(&self, records: &[crate::session::TabGroupRecord]) {
        let groups: Vec<TabGroup> = records
            .iter()
            .filter_map(|r| serde_json::from_value(serde_json::to_value(r).ok()?).ok())
            .collect();
        *self.tab_groups.borrow_mut() = groups;
        let ids: Vec<String> = self
            .tab_groups
            .borrow()
            .iter()
            .map(|g| g.id.clone())
            .collect();
        for id in ids {
            self.remove_empty_group(Some(&id));
        }
        self.arrange_grouped_tabs();
    }
}

// MARK: - Move Group to Space (Browser.swift's move(group:toSpace:))

impl Browser {
    /// Group menu › Move Group to Space: every tab of a group, in its
    /// order, into another space, where it is the same group — its name,
    /// folded or not — after that space's own groups.
    ///
    /// Port difference: upstream asks first when a page in the group has
    /// unsaved form entries and the space it goes to has other sign-ins
    /// (Tab.unsaved, through a WKWebView's own form state). The port has
    /// no such question yet — forms.rs knows what a page holds, but
    /// nothing asks it — so the move is made and the tab reopens with
    /// that space's sign-ins, which is what upstream does once the
    /// question is answered. Owed with Ask.sure.
    pub fn move_group_to_space(&self, group_id: &str, target: &str) {
        if !crate::prefs::with(|p| p.uses_spaces()) || target == *self.space.borrow() {
            eprintln!(
                "DBG bail: spaces/target same (space={:?} target={})",
                self.space.borrow(),
                target
            );
            return;
        }
        let Some(destination) = self.spaces().into_iter().find(|s| s.id == target) else {
            eprintln!(
                "DBG bail: no destination; spaces={:?}",
                self.spaces()
                    .iter()
                    .map(|s| s.id.clone())
                    .collect::<Vec<_>>()
            );
            return;
        };
        let Some(group) = self
            .tab_groups
            .borrow()
            .iter()
            .find(|g| g.id == group_id)
            .cloned()
        else {
            eprintln!(
                "DBG bail: no group {group_id}; have={:?}",
                self.tab_groups
                    .borrow()
                    .iter()
                    .map(|g| g.id.clone())
                    .collect::<Vec<_>>()
            );
            return;
        };
        let members: Vec<TabRef> = self
            .tabs
            .borrow()
            .iter()
            .filter(|t| {
                t.group_id.borrow().as_deref() == Some(group_id) && t.pin.borrow().is_none()
            })
            .cloned()
            .collect();
        if members.is_empty() {
            eprintln!(
                "DBG bail: no members; tabs={:?}",
                self.tabs
                    .borrow()
                    .iter()
                    .map(|t| (
                        t.id.clone(),
                        t.group_id.borrow().clone(),
                        t.pin.borrow().is_some()
                    ))
                    .collect::<Vec<_>>()
            );
            return;
        }
        // The tab on screen goes with the group: the one after the group
        // comes to the front instead, or the one before it, not each of
        // the group's tabs in turn on the way out.
        let going: HashSet<String> = members.iter().map(|t| t.id.clone()).collect();
        let active = self.active_id.borrow().clone();
        if let Some(active) = active.filter(|a| going.contains(a)) {
            let tabs = self.tabs.borrow().clone();
            let at = tabs.iter().position(|t| t.id == active).unwrap_or(0);
            let after = tabs[at..].iter().find(|t| !going.contains(&t.id));
            let before = tabs[..at].iter().rev().find(|t| !going.contains(&t.id));
            if let Some(next) = after.or(before).map(|t| t.id.clone()) {
                self.select(&next);
            }
        }
        for tab in &members {
            self.finish_move(tab, &destination.id, Some(&group));
        }
        self.save_now();
        // The space it went to is written down too, parked here or not
        // (upstream writes its row after the move).
        self.write_parked_row(&destination.id, Some(&group));
        self.tell(crate::browser::Event::Tabs);
        self.groups_changed();
        if let Some(me) = self.me.borrow().upgrade() {
            me.announce(&format!("Moved {} to {}", group.name, destination.name));
        }
    }

    /// A space parked in this window written down as it now stands, with
    /// `group` among its groups: the row a moved tab landed in.
    fn write_parked_row(&self, space: &str, group: Option<&crate::tab_group::TabGroup>) {
        let parked = self.parked.borrow();
        let Some((tabs, active)) = parked.get(space) else {
            return;
        };
        let entries: Vec<crate::session::Entry> = tabs.iter().map(|t| t.entry()).collect();
        let at = active
            .as_ref()
            .and_then(|a| tabs.iter().position(|t| &t.id == a))
            .map(|i| i as i64)
            .unwrap_or(-1);
        let mut groups: Vec<crate::session::TabGroupRecord> = vec![];
        if let Some(group) = group
            && let Ok(record) = serde_json::from_value(
                serde_json::to_value(group).unwrap_or(serde_json::Value::Null),
            )
        {
            groups.push(record);
        }
        let shape = crate::session::Shape {
            tabs: entries,
            active: at,
            groups: (!groups.is_empty()).then_some(groups),
            splits: vec![],
        };
        drop(parked);
        crate::session::write(true, space, &shape);
    }

    /// One tab into another space, as part of a move: it leaves this row
    /// and lands in that space's, its page made again with that space's
    /// sign-ins (Tab.rehome). `group`: the group it keeps, because the
    /// whole group is going; without one its group stays behind, as the
    /// space it goes to has groups of its own.
    fn finish_move(&self, tab: &TabRef, space: &str, group: Option<&crate::tab_group::TabGroup>) {
        let Some(index) = self.tabs.borrow().iter().position(|t| t.id == tab.id) else {
            return;
        };
        self.leave_split(&tab.id);
        let in_front = self.active_id.borrow().as_deref() == Some(tab.id.as_str());
        if in_front {
            let tabs = self.tabs.borrow().clone();
            let next = if tabs.len() > 1 {
                Some(
                    tabs[if index == tabs.len() - 1 {
                        index - 1
                    } else {
                        index + 1
                    }]
                    .id
                    .clone(),
                )
            } else {
                None
            };
            match next {
                Some(id) => self.select(&id),
                None => self.clear_active(),
            }
        }
        self.tabs.borrow_mut().remove(index);
        // Its group here is empty now, if it was the last of it.
        let had = tab.group_id.borrow().clone();
        self.remove_empty_group(had.as_deref());
        tab.rehome(space);
        *tab.group_id.borrow_mut() = group.map(|g| g.id.clone());
        // Into the space's row: the one parked in this window, or the one
        // written down, which is written again with it.
        let mut parked = self.parked.borrow_mut();
        if let Some((tabs, active)) = parked.get_mut(space) {
            tabs.push(tab.clone());
            if active.is_none() {
                *active = Some(tab.id.clone());
            }
            return;
        }
        drop(parked);
        let mut shape = crate::session::read(space);
        let mut entry = tab.entry();
        entry.group_id = group.map(|g| g.id.clone());
        shape.tabs.push(entry);
        if shape.active < 0 {
            shape.active = shape.tabs.len() as i64 - 1;
        }
        if let Some(group) = group {
            let mut groups = shape.groups.unwrap_or_default();
            if !groups.iter().any(|g| g.id == group.id)
                && let Ok(record) = serde_json::from_value(
                    serde_json::to_value(group).unwrap_or(serde_json::Value::Null),
                )
            {
                groups.push(record);
            }
            shape.groups = Some(groups);
        }
        crate::session::write(true, space, &shape);
    }
}

#[cfg(test)]
mod move_tests {
    use crate::browser::Browser;

    /// The group's menu holds Move Group to Space, with every space but
    /// the one it is in, and nothing while there is only one space.
    #[test]
    fn the_menu_offers_the_other_spaces() {
        crate::move_picked::tests::on_webkit(|| {
            use gtk::prelude::*;
            let was = crate::prefs::with(|p| p.uses_spaces());
            crate::prefs::with(|p| p.set_uses_spaces(true));
            let home = crate::spaces::read()[0].id.clone();
            let b = Browser::new(&home);
            let menu = crate::tab_groups::group_menu(&b, "a-group", false);
            let names: Vec<String> = (0..menu.n_items())
                .filter_map(|i| {
                    menu.item_attribute_value(i, "label", None)
                        .map(|v| v.str().unwrap_or_default().to_string())
                })
                .collect();
            let sections: Vec<gtk::gio::MenuModel> = (0..menu.n_items())
                .filter_map(|i| menu.item_link(i, gtk::gio::MENU_LINK_SECTION))
                .collect();
            let holds = |m: &gtk::gio::MenuModel, what: &str| {
                (0..m.n_items()).any(|i| {
                    m.item_attribute_value(i, "label", None)
                        .map(|v| v.str().unwrap_or_default() == what)
                        .unwrap_or(false)
                })
            };
            let offered = sections.iter().any(|m| holds(m, "Move Group to Space"));
            if b.spaces().len() > 1 {
                assert!(offered, "with other spaces, it is offered");
                let spaces = sections
                    .iter()
                    .find_map(|m| {
                        (0..m.n_items()).find_map(|i| {
                            (m.item_attribute_value(i, "label", None)
                                .map(|v| v.str().unwrap_or_default() == "Move Group to Space")
                                .unwrap_or(false))
                            .then(|| m.item_link(i, gtk::gio::MENU_LINK_SUBMENU))
                            .flatten()
                        })
                    })
                    .expect("its spaces");
                assert_eq!(
                    spaces.n_items() as usize,
                    b.spaces().len() - 1,
                    "every space but the one it is in"
                );
            } else {
                assert!(!offered, "one space, nothing to move it to");
            }
            assert!(names.iter().any(|n| n == "New Tab in Group"));
            crate::prefs::with(|p| p.set_uses_spaces(was));
        });
    }

    /// Move Group to Space: every tab of the group leaves this row and
    /// lands in that space's, still one group there, and the tab on
    /// screen is one that stayed.
    #[test]
    fn a_group_moved_to_another_space_goes_whole() {
        crate::move_picked::tests::on_webkit(|| {
            let was = crate::prefs::with(|p| p.uses_spaces());
            crate::prefs::with(|p| p.set_uses_spaces(true));
            // A real space of the test world: a move needs two of them.
            let home = crate::spaces::read()[0].id.clone();
            let b = Browser::new(&home);
            let there = b.add_space("Group move", true);
            // Making a space goes to it: back to the one the group is in.
            b.switch_space(&home);
            // Whatever the checks say, the space goes again: the test
            // world is shared.
            struct Tidy(crate::browser::BrowserRef, String, bool);
            impl Drop for Tidy {
                fn drop(&mut self) {
                    self.0.delete_space(&self.1);
                    crate::prefs::with(|p| p.set_uses_spaces(self.2));
                }
            }
            let _tidy = Tidy(b.clone(), there.id.clone(), was);
            for word in ["one", "two", "three"] {
                let t = crate::tab::Tab::new(false, &home);
                t.restore(&format!("about:blank#{word}"), word, None);
                b.tabs.borrow_mut().push(t);
            }
            let tabs: Vec<String> = b.tabs.borrow().iter().map(|t| t.id.clone()).collect();
            let first = b.tabs.borrow()[0].clone();
            let group = b.add_tab_group(&first);
            let second = b.tabs.borrow()[1].clone();
            *second.group_id.borrow_mut() = Some(group.clone());
            b.select(&tabs[0]);

            b.move_group_to_space(&group, &there.id);

            let left: Vec<String> = b.tabs.borrow().iter().map(|t| t.id.clone()).collect();
            assert!(
                !left.contains(&tabs[0]) && !left.contains(&tabs[1]),
                "both gone"
            );
            assert!(left.contains(&tabs[2]), "the one outside the group stays");
            assert_eq!(
                b.active_id.borrow().as_deref(),
                Some(tabs[2].as_str()),
                "the tab on screen is one that stayed"
            );
            assert!(
                !b.tab_groups.borrow().iter().any(|g| g.id == group),
                "the group is not this space's any more"
            );
            let shape = crate::session::read(&there.id);
            assert_eq!(shape.tabs.len(), 2, "both in the space it went to");
            assert!(
                shape
                    .tabs
                    .iter()
                    .all(|t| t.group_id.as_deref() == Some(group.as_str())),
                "still the same group there"
            );
            assert!(
                shape
                    .groups
                    .unwrap_or_default()
                    .iter()
                    .any(|g| g.id == group),
                "its group written down with it"
            );
        });
    }
}
