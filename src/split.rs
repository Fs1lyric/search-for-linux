//! Port of Split.swift and SplitView.swift: two to four pages side by side
//! (or one above the other) on one stage, kept with their space's session.

use crate::browser::{Browser, Event};
use crate::session;

pub const MOST: usize = 4;

#[derive(Clone, Debug, PartialEq)]
pub struct TabSplit {
    pub id: String,
    /// In the order they are shown.
    pub tabs: Vec<String>,
    /// "horizontal": side by side; "vertical": one above the other.
    pub axis: String,
    /// Each page's share of the stage, in order, adding up to 1.
    pub sizes: Vec<f64>,
    pub focused: Option<String>,
}

impl TabSplit {
    pub fn new(tabs: Vec<String>, focused: Option<String>) -> TabSplit {
        let n = tabs.len();
        TabSplit {
            id: crate::ids::uuid(),
            tabs,
            axis: "horizontal".into(),
            sizes: session::even(n),
            focused,
        }
    }
    pub fn contains(&self, id: &str) -> bool {
        self.tabs.iter().any(|t| t == id)
    }
    /// The page beside it in the pair: the next one, or the one before it
    /// at the end.
    pub fn partner(&self, tab: &str) -> Option<String> {
        let at = self.tabs.iter().position(|t| t == tab)?;
        if self.tabs.len() < 2 {
            return None;
        }
        Some(if at + 1 < self.tabs.len() {
            self.tabs[at + 1].clone()
        } else {
            self.tabs[at - 1].clone()
        })
    }

    pub fn is_full(&self) -> bool {
        self.tabs.len() >= MOST
    }
}

/// TabSplit.least: no page narrower than this share of the stage.
pub fn least(count: usize) -> f64 {
    if count <= 2 { 0.2 } else { 0.1 }
}

/// TabSplit.clamp: no page narrower than its least share; shares that add
/// up to 1.
pub fn clamp(sizes: &[f64]) -> Vec<f64> {
    if sizes.len() == 2 {
        let first = if sizes[0].is_finite() { sizes[0] } else { 0.5 }.clamp(0.2, 0.8);
        return vec![first, 1.0 - first];
    }
    let finite: Vec<f64> = sizes
        .iter()
        .map(|s| if s.is_finite() && *s > 0.0 { *s } else { 1.0 })
        .collect();
    let total: f64 = finite.iter().sum();
    if total <= 0.0 {
        return session::even(sizes.len());
    }
    let shares: Vec<f64> = finite.iter().map(|s| s / total).collect();
    if shares.len() <= 2 {
        return shares;
    }
    // Raise any page under its least share, taking the difference from the
    // pages above it in proportion to what they have over theirs.
    let least = least(shares.len());
    let short: f64 = shares.iter().map(|s| (least - s).max(0.0)).sum();
    if short <= 0.0 {
        return shares;
    }
    let spare: f64 = shares.iter().map(|s| (s - least).max(0.0)).sum();
    shares
        .iter()
        .map(|s| {
            if *s < least {
                least
            } else {
                s - (s - least) / spare * short
            }
        })
        .collect()
}

impl Browser {
    pub fn active_split(&self) -> Option<TabSplit> {
        let id = self.active()?.id.clone();
        self.splits
            .borrow()
            .iter()
            .find(|s| s.contains(&id))
            .cloned()
    }

    /// ⌥⌘N (Ctrl+Alt+N here): on one page, an empty page beside it, the field
    /// up for it; on a split, the split taken apart, both pages staying.
    pub fn split_key(&self) {
        // Two to four tabs picked in the column: those side by side
        // (Browser.startSplit).
        if self.picked_split().is_some() {
            return self.pair_picked_tabs(None);
        }
        if let Some(pair) = self.active_split() {
            self.detach_split(&pair.id);
            return;
        }
        let Some(current) = self.active() else { return };
        let right = crate::tab::Tab::new(current.shy, &self.space.borrow());
        self.adopt_tab(&right);
        let Some(index) = self.index(&current.id) else {
            return;
        };
        self.tabs.borrow_mut().insert(index + 1, right.clone());
        self.splits.borrow_mut().push(TabSplit::new(
            vec![current.id.clone(), right.id.clone()],
            Some(right.id.clone()),
        ));
        self.tell(Event::Tabs);
        self.select(&right.id);
        self.for_new_tab.set(false);
        self.editing.set(true);
        self.typed.borrow_mut().clear();
        self.tell(Event::Field);
    }

    /// Two to four tabs picked in the column that could be put side by side,
    /// in the column's order, or none (Browser.pickedSplit).
    pub fn picked_split(&self) -> Option<Vec<crate::tab::TabRef>> {
        let picked = self.picked_tabs();
        if !(2..=MOST).contains(&picked.len()) {
            return None;
        }
        // Already a pair: Open in Split View has nothing to do.
        if picked
            .iter()
            .any(|t| self.split_for(&t.id).is_some_and(|s| s.contains(&t.id)))
        {
            return None;
        }
        if !picked[1..]
            .iter()
            .all(|t| self.can_split(&t.id, &picked[0].id))
        {
            return None;
        }
        Some(picked)
    }

    /// Two to four tabs picked in the column, put side by side: a pin keeps
    /// the left, and the third and fourth come in beside the last page
    /// (Browser.pairPickedTabs).
    pub fn pair_picked_tabs(&self, focus: Option<&str>) {
        let Some(picked) = self.picked_split() else {
            return;
        };
        let (left, right) = (picked[0].clone(), picked[1].clone());
        self.clear_tab_selection();
        if left.pin.borrow().is_some() && right.pin.borrow().is_none() {
            self.pair(&left.id, &right.id, true);
        } else {
            self.pair(&right.id, &left.id, false);
        }
        for tab in picked.iter().skip(2) {
            let Some(made) = self
                .split_for(&right.id)
                .or_else(|| self.split_for(&left.id))
            else {
                break;
            };
            let Some(last) = made.tabs.last().cloned() else {
                break;
            };
            self.pair(&tab.id, &last, false);
        }
        if let Some(asked) = focus
            && let Some(made) = self.split_for(asked)
            && self.active_split().is_some_and(|a| a.id == made.id)
        {
            self.focus_pane(asked);
        }
    }

    /// Every picked tab closed as ⌘W closes it, and all of it remembered as
    /// one, so a single ⇧⌘T puts them all back. The pages on screen go last:
    /// closed first, a neighbour would wake only to be closed
    /// (Browser.closePickedTabs).
    pub fn close_picked_tabs(&self) {
        let going = self.picked_tabs();
        if going.is_empty() {
            return;
        }
        let on = self.on_screen();
        self.clear_tab_selection();
        self.closing_together(crate::browser::CloseKind::Tabs, || {
            for t in going.iter().filter(|t| !on.contains(&t.id)) {
                self.close(&t.id);
            }
            for t in going.iter().filter(|t| on.contains(&t.id)) {
                self.close(&t.id);
            }
        });
    }

    /// Tabs › Add Page to Split View: one more beside the one with the keys.
    pub fn add_pane(&self) {
        let Some(mut pair) = self.active_split() else {
            return self.split_key();
        };
        if pair.is_full() {
            return;
        }
        let Some(shown) = self.active() else { return };
        let right = crate::tab::Tab::new(shown.shy, &self.space.borrow());
        self.adopt_tab(&right);
        let at = self.index(&shown.id).map(|i| i + 1).unwrap_or(0);
        self.tabs.borrow_mut().insert(at, right.clone());
        let pos = pair
            .tabs
            .iter()
            .position(|t| *t == shown.id)
            .map(|i| i + 1)
            .unwrap_or(pair.tabs.len());
        pair.tabs.insert(pos, right.id.clone());
        pair.sizes = session::even(pair.tabs.len());
        pair.focused = Some(right.id.clone());
        self.replace_split(pair);
        self.select(&right.id);
        self.for_new_tab.set(false);
        self.editing.set(true);
        self.tell(Event::Field);
    }

    pub fn detach_split(&self, id: &str) {
        self.splits.borrow_mut().retain(|s| s.id != id);
        self.tell(Event::Tabs);
        self.tell(Event::Active);
    }

    /// Side by side, or one above the other.
    pub fn turn_split(&self) {
        let Some(mut pair) = self.active_split() else {
            return;
        };
        pair.axis = if pair.axis == "horizontal" {
            "vertical".into()
        } else {
            "horizontal".into()
        };
        self.replace_split(pair);
        self.tell(Event::Active);
    }

    pub fn replace_split(&self, pair: TabSplit) {
        let mut s = self.splits.borrow_mut();
        if let Some(x) = s.iter_mut().find(|x| x.id == pair.id) {
            *x = pair;
        }
        drop(s);
        self.save_soon();
    }

    /// Browser.setSplitSizes: each page's share, as the divider left them.
    pub fn set_split_sizes(&self, id: &str, sizes: &[f64]) {
        let Some(mut pair) = self.splits.borrow().iter().find(|s| s.id == id).cloned() else {
            return;
        };
        if sizes.len() != pair.tabs.len() || !sizes.iter().all(|s| s.is_finite()) {
            return;
        }
        let sizes = clamp(sizes);
        if pair.sizes == sizes {
            return;
        }
        pair.sizes = sizes;
        self.replace_split(pair);
    }

    /// The divider's menu › Swap Pages.
    pub fn swap_split(&self) {
        let Some(pair) = self.active_split() else {
            return;
        };
        let members: Vec<crate::tab::TabRef> =
            pair.tabs.iter().filter_map(|id| self.tab(id)).collect();
        if members.len() != pair.tabs.len() {
            return;
        }
        let Some(start) = pair.tabs.first().and_then(|f| self.index(f)) else {
            return;
        };
        let mut swapped = pair.clone();
        swapped.tabs.reverse();
        swapped.sizes.reverse();
        self.replace_split(swapped);
        let mut row: Vec<crate::tab::TabRef> = self
            .tabs
            .borrow()
            .iter()
            .filter(|t| !pair.contains(&t.id))
            .cloned()
            .collect();
        let at = start.min(row.len());
        for (i, t) in members.iter().rev().enumerate() {
            row.insert(at + i, t.clone());
        }
        *self.tabs.borrow_mut() = row;
        self.save_soon();
        self.tell(Event::Tabs);
    }

    /// The divider's menu › Even Out, or a double-click on it.
    pub fn even_split(&self) {
        let Some(pair) = self.active_split() else {
            return;
        };
        self.set_split_sizes(&pair.id, &session::even(pair.tabs.len()));
        self.tell(Event::Active);
    }

    /// The divider's menu › Close Both (Close All, of more than two).
    pub fn close_split(&self) {
        let Some(pair) = self.active_split() else {
            return;
        };
        let members = pair.tabs.clone();
        self.closing_together(crate::browser::CloseKind::Tabs, || {
            for id in members {
                self.close(&id);
            }
        });
    }

    /// Browser.focusPane: a half of the pair on screen takes the keys, and
    /// only the keys — the page beside it stays where it is. Anything else
    /// is chosen as a plain click chooses it.
    pub fn focus_pane(&self, id: &str) {
        if self.tab(id).is_none() {
            return;
        }
        let pair = self.split_for(id);
        let same = match (&pair, self.active_split()) {
            (Some(p), Some(a)) => p.id == a.id,
            _ => false,
        };
        if let Some(mut pair) = pair.filter(|_| same) {
            if self.active().is_some_and(|a| a.id == id) {
                return;
            }
            // Find stays open with what it was looking for, and looks in
            // this page instead.
            self.cancel_tab_edit();
            self.editing.set(false);
            self.typed.borrow_mut().clear();
            *self.active_id.borrow_mut() = Some(id.to_string());
            if let Some(t) = self.tab(id) {
                t.touched.set(session::now());
                if !t.is_blank() {
                    t.web();
                }
            }
            pair.focused = Some(id.to_string());
            self.replace_split(pair);
            self.save_soon();
            self.tell(Event::Active);
        } else {
            self.select(id);
        }
    }

    /// ⌃⌘← and ⌃⌘→: the page next to it on that side, none past the ends.
    pub fn focus_pane_on_left(&self, on_left: bool) {
        let Some(pair) = self.active_split() else {
            return;
        };
        let Some(id) = self.active().map(|t| t.id.clone()) else {
            return;
        };
        let Some(at) = pair.tabs.iter().position(|t| *t == id) else {
            return;
        };
        let step = if on_left { -1i64 } else { 1 };
        let next = (at as i64 + step).clamp(0, pair.tabs.len() as i64 - 1) as usize;
        let want = pair.tabs[next].clone();
        if self.tab(&want).is_some() {
            self.focus_pane(&want);
        }
    }

    /// Browser.openInSplit: that tab beside the page on screen.
    pub fn open_in_split(&self, id: &str) {
        let Some(current) = self.active() else { return };
        if id == current.id {
            return self.split_key();
        }
        if self.split_for(id).is_some_and(|p| p.contains(&current.id)) {
            return self.focus_pane(id);
        }
        if !self.can_join(id, &current.id) {
            return;
        }
        self.pair(id, &current.id, false);
    }

    /// Browser.optionClick: ⌥-click on a tab, in the column, across the top
    /// or on a pin (#939): that tab beside the page on screen, as its menu's
    /// Open in Split View does. On the page on screen alone, an empty page
    /// beside it, as ⌥⌘N. On a half of the pair on screen, that half out of
    /// the pair and the other page left on screen. A tab that can't go
    /// beside it is chosen as a plain click chooses it.
    pub fn option_click(&self, id: &str) {
        self.clear_tab_selection();
        let Some(current) = self.active() else {
            return self.select(id);
        };
        if self.tab(id).is_none() {
            return self.select(id);
        }
        if let Some(pair) = self.active_split().filter(|p| p.contains(id)) {
            let other = pair.partner(id);
            self.leave_split(id);
            if let Some(other) = other.filter(|o| self.tab(o).is_some()) {
                self.select(&other);
            }
            return;
        }
        if id != current.id && !self.can_join(id, &current.id) {
            return self.select(id);
        }
        self.open_in_split(id);
    }

    /// Browser.canSplit: a pin can be split with (its page goes into the pair
    /// as a tab of its own). Split View is always on here, as upstream's default.
    pub fn can_split(&self, first: &str, second: &str) -> bool {
        let (Some(a), Some(b)) = (self.tab(first), self.tab(second)) else {
            return false;
        };
        first != second && a.shy == b.shy
    }

    /// Browser.canJoin: into the split `target` is in, while it has room, or
    /// as a pair with it. Moving within its own split is always room enough.
    pub fn can_join(&self, tab: &str, target: &str) -> bool {
        if !self.can_split(tab, target) {
            return false;
        }
        match self.split_for(target) {
            None => true,
            Some(there) => there.contains(tab) || !there.is_full(),
        }
    }

    /// Browser.splittable: a pin never goes into a pair, its page does, as a
    /// new tab. `both_pins`: two pins paired stay pins.
    fn splittable(&self, tab: &crate::tab::TabRef, both_pins: bool) -> crate::tab::TabRef {
        if both_pins || tab.pin.borrow().is_none() {
            return tab.clone();
        }
        let Some(url) = tab.address().or_else(|| tab.home.borrow().clone()) else {
            return tab.clone();
        };
        let copy = crate::tab::Tab::new(false, &self.space.borrow());
        self.adopt_tab(&copy);
        self.tabs.borrow_mut().push(copy.clone());
        copy.go(&url);
        copy
    }

    /// SplitView's OpenTabs: the open tabs an empty page of a pair can
    /// take, looked at last first, six at most. None for a page that isn't
    /// an empty half.
    pub fn open_tabs_for(&self, blank: &str) -> Vec<crate::tab::TabRef> {
        let (Some(empty), Some(pair)) = (self.tab(blank), self.split_for(blank)) else {
            return vec![];
        };
        if !empty.is_blank() {
            return vec![];
        }
        let mut list: Vec<_> = self
            .tabs
            .borrow()
            .iter()
            .filter(|t| {
                t.id != blank && !pair.contains(&t.id) && !t.is_blank() && t.shy == empty.shy
            })
            .cloned()
            .collect();
        list.sort_by(|a, b| b.touched.get().total_cmp(&a.touched.get()));
        list.truncate(6);
        list
    }

    /// Whether taking tab `id` from the field brings it into the pair: the
    /// page in front is an empty half and `id` isn't already beside it
    /// (Browser.take / submit's empty-page-of-a-pair case).
    pub fn fills_pair(&self, id: &str) -> bool {
        let Some(blank) = self.active() else {
            return false;
        };
        let Some(tab) = self.tab(id) else {
            return false;
        };
        let Some(pair) = self.split_for(&blank.id) else {
            return false;
        };
        blank.is_blank() && tab.shy == blank.shy && !pair.contains(id)
    }

    /// Browser.fill: the empty page of a pair gives its place to `with`,
    /// which leaves wherever it was and comes in beside the rest; the empty
    /// page goes, and the one brought in has the keys.
    pub fn fill(&self, blank: &str, with: &str) {
        let (Some(empty), Some(tab)) = (self.tab(blank), self.tab(with)) else {
            return;
        };
        let Some(pair) = self.split_for(blank) else {
            return;
        };
        if !empty.is_blank() || with == blank || pair.contains(with) || tab.shy != empty.shy {
            return;
        }
        let tab = self.splittable(&tab, false);
        self.leave_split(&tab.id);
        let old_group = tab.group_id.borrow().clone();
        *tab.group_id.borrow_mut() = empty.group_id.borrow().clone();
        let mut row: Vec<_> = self
            .tabs
            .borrow()
            .iter()
            .filter(|t| t.id != tab.id)
            .cloned()
            .collect();
        let Some(place) = row.iter().position(|t| t.id == blank) else {
            return;
        };
        row[place] = tab.clone();
        {
            let mut splits = self.splits.borrow_mut();
            if let Some(s) = splits.iter_mut().find(|s| s.contains(blank)) {
                for t in s.tabs.iter_mut().filter(|t| *t == blank) {
                    *t = tab.id.clone();
                }
                if s.focused.as_deref() == Some(blank) {
                    s.focused = Some(tab.id.clone());
                }
            }
        }
        *self.tabs.borrow_mut() = row;
        self.remove_empty_group(old_group.as_deref());
        self.switcher.borrow_mut().remove(blank);
        self.end_editing();
        self.typed.borrow_mut().clear();
        self.tell(Event::Tabs);
        self.select(&tab.id);
        self.save_soon();
    }

    /// Browser.leaveSplit.
    pub fn leave_split(&self, id: &str) {
        let active = self.active().map(|t| t.id.clone());
        let mut s = self.splits.borrow_mut();
        let Some(i) = s.iter().position(|p| p.contains(id)) else {
            return;
        };
        let rest = &mut s[i];
        rest.tabs.retain(|t| t != id);
        if rest.tabs.len() > 1 {
            rest.sizes = session::even(rest.tabs.len());
            if rest.focused.as_deref() == Some(id) {
                rest.focused = active.filter(|a| rest.contains(a));
            }
        } else {
            s.remove(i);
        }
        drop(s);
        self.save_soon();
    }

    /// Browser.openLinkBeside: a link ⌥-clicked (or a picture's Open Image
    /// in Split View): in a tab of its own beside the page it came from, the
    /// two as a pair, with the keys. A pair that can't be made leaves it
    /// behind, as upstream.
    pub fn open_link_beside(&self, url: &str, opener: &str) {
        if self.tab(opener).is_none() {
            return;
        }
        let tab = self.open(Some(url), true);
        self.pair(&tab.id, opener, false);
    }

    /// Browser.pair: `dragged` beside `target`, on its left or right; into
    /// `target`'s split when it has room, else the two make a pair. `dragged`
    /// leaves any split it was in.
    pub fn pair(&self, dragged: &str, target: &str, on_left: bool) {
        if !self.can_join(dragged, target) {
            return;
        }
        let (Some(d), Some(t)) = (self.tab(dragged), self.tab(target)) else {
            return;
        };
        let both_pins = d.pin.borrow().is_some()
            && t.pin.borrow().is_some()
            && !d.everywhere.get()
            && !t.everywhere.get();
        let d = self.splittable(&d, both_pins);
        let t = self.splittable(&t, both_pins);
        if both_pins {
            if d.listed.get() != Some(true) {
                self.set_listed(&d.id, true);
            }
            if t.listed.get() != Some(true) {
                self.set_listed(&t.id, true);
            }
        }
        self.leave_split(&d.id);
        let old_group = d.group_id.borrow().clone();
        *d.group_id.borrow_mut() = t.group_id.borrow().clone();
        let mut row: Vec<_> = self
            .tabs
            .borrow()
            .iter()
            .filter(|x| x.id != d.id)
            .cloned()
            .collect();
        let Some(index) = row.iter().position(|x| x.id == t.id) else {
            return;
        };
        row.insert(if on_left { index } else { index + 1 }, d.clone());
        let mut splits = self.splits.borrow_mut();
        if let Some(at) = splits.iter().position(|p| p.contains(&t.id)) {
            let s = &mut splits[at];
            let i = s.tabs.iter().position(|x| *x == t.id).unwrap_or(0);
            s.tabs.insert(if on_left { i } else { i + 1 }, d.id.clone());
            s.sizes = session::even(s.tabs.len());
            s.focused = Some(d.id.clone());
        } else {
            let (left, right) = if on_left { (&d, &t) } else { (&t, &d) };
            splits.push(TabSplit::new(
                vec![left.id.clone(), right.id.clone()],
                Some(d.id.clone()),
            ));
        }
        drop(splits);
        *self.tabs.borrow_mut() = row;
        self.remove_empty_group(old_group.as_deref());
        self.tell(Event::Tabs);
        self.select(&d.id);
        self.save_soon();
    }

    /// Browser.dropTabIntoStrip: a pair's half let go over another row (or
    /// past the last) leaves its pair and takes that place.
    pub fn drop_tab_into_strip(&self, id: &str, before: Option<&str>) {
        let Some(source_index) = self.index(id) else {
            return;
        };
        let Some(tab) = self.tab(id) else { return };
        if let Some(target) = before {
            let Some(t) = self.tab(target) else { return };
            let Some(target_index) = self.index(target) else {
                return;
            };
            if target == id
                || self.split_for(id).is_some_and(|p| p.contains(target))
                || tab.pin.borrow().is_none() != t.pin.borrow().is_none()
                || !self.joins(&tab, &t)
            {
                return;
            }
            let target_start = self
                .split_for(target)
                .and_then(|p| p.tabs.first().and_then(|l| self.index(l)))
                .unwrap_or(target_index);
            self.leave_split(id);
            let previous = tab.group_id.borrow().clone();
            *tab.group_id.borrow_mut() = t.group_id.borrow().clone();
            let mut row = self.tabs.borrow().clone();
            row.remove(source_index);
            let at = if source_index < target_start {
                target_start - 1
            } else {
                target_start
            };
            row.insert(at, tab.clone());
            *self.tabs.borrow_mut() = row;
            self.remove_empty_group(previous.as_deref());
        } else {
            self.leave_split(id);
            let mut row = self.tabs.borrow().clone();
            row.remove(source_index);
            let at = if tab.pin.borrow().is_none() {
                row.len()
            } else {
                let listed = tab.listed.get() == Some(true);
                row.iter()
                    .filter(|x| {
                        x.pin.borrow().is_some() && (listed || x.listed.get() != Some(true))
                    })
                    .count()
            };
            row.insert(at, tab.clone());
            *self.tabs.borrow_mut() = row;
        }
        self.tell(Event::Tabs);
        self.tell(Event::Active);
        self.save_soon();
    }

    /// Browser.joins: a pin row and a pin square don't swap kinds, unless the
    /// column shows no rows.
    pub(crate) fn joins(&self, tab: &crate::tab::TabRef, anchor: &crate::tab::TabRef) -> bool {
        if tab.pin.borrow().is_none()
            || anchor.pin.borrow().is_none()
            || tab.listed.get() == anchor.listed.get()
        {
            return true;
        }
        if crate::browser_pin_folders::shows_pin_rows() {
            return false;
        }
        tab.listed.set(anchor.listed.get());
        true
    }

    /// A closed tab leaves its split; a split of one is no split.
    pub fn drop_from_splits(&self, id: &str) {
        let mut s = self.splits.borrow_mut();
        for pair in s.iter_mut() {
            if let Some(i) = pair.tabs.iter().position(|t| t == id) {
                pair.tabs.remove(i);
                pair.sizes = session::even(pair.tabs.len());
                if pair.focused.as_deref() == Some(id) {
                    pair.focused = pair.tabs.first().cloned();
                }
            }
        }
        s.retain(|p| p.tabs.len() > 1);
    }

    /// The splits as the session keeps them: by place among the kept tabs.
    pub fn split_records(&self, kept: &[String]) -> Vec<session::Split> {
        self.splits
            .borrow()
            .iter()
            .filter_map(|p| {
                let tabs: Vec<usize> = p
                    .tabs
                    .iter()
                    .filter_map(|t| kept.iter().position(|k| k == t))
                    .collect();
                (tabs.len() == p.tabs.len()).then(|| session::Split {
                    tabs,
                    axis: p.axis.clone(),
                    sizes: p.sizes.clone(),
                    focused: p
                        .focused
                        .as_ref()
                        .and_then(|f| kept.iter().position(|k| k == f)),
                })
            })
            .collect()
    }

    pub fn restore_splits(&self, records: &[session::Split], ids: &[String]) {
        let made: Vec<TabSplit> = records
            .iter()
            .filter_map(|r| {
                let tabs: Vec<String> =
                    r.tabs.iter().filter_map(|i| ids.get(*i).cloned()).collect();
                (tabs.len() == r.tabs.len() && tabs.len() > 1).then(|| TabSplit {
                    id: crate::ids::uuid(),
                    tabs,
                    axis: r.axis.clone(),
                    sizes: r.sizes.clone(),
                    focused: r.focused.and_then(|f| ids.get(f).cloned()),
                })
            })
            .collect();
        *self.splits.borrow_mut() = made;
    }
}

/// What a carried tab would do to the page under it, drawn over the stage
/// (SplitStage's overlay): over a page it could split, before the hand is at
/// an edge or has stopped, the two bands that split it (SplitDropHint); once
/// a split is shown, each page as it would stand with the carried one marked
/// (SplitDropPreview). Nothing here takes a click. `frame_of` says where a
/// page is on the stage.
pub fn drop_layer(
    browser: &crate::browser::BrowserRef,
    frame_of: impl Fn(&str) -> Option<crate::tab_drag::Rect> + 'static,
) -> gtk::Fixed {
    use crate::tab_drag::{self, Side};
    use gtk::prelude::*;
    let layer = gtk::Fixed::new();
    layer.set_can_target(false);
    layer.set_hexpand(true);
    layer.set_vexpand(true);
    let weak = layer.downgrade();
    let b = std::rc::Rc::downgrade(browser);
    let active = std::cell::RefCell::new(None::<gtk::Widget>);
    let previous = std::cell::RefCell::new((None, None));
    tab_drag::shared().watch(move || {
        let (Some(layer), Some(b)) = (weak.upgrade(), b.upgrade()) else {
            return;
        };
        let drag = tab_drag::shared();
        let me = std::rc::Rc::as_ptr(&b) as usize;
        let preview = drag.preview.borrow().clone().filter(|p| p.browser == me);
        let over = drag
            .over
            .borrow()
            .clone()
            .filter(|o| o.browser == me && preview.is_none());
        let state = (preview.clone(), over.clone());
        if *previous.borrow() == state {
            return;
        }
        *previous.borrow_mut() = state;
        if let Some(old) = active.take() {
            let weak_layer = layer.downgrade();
            crate::motion_run::run(
                &old,
                "opacity",
                crate::design::motion::quick_curve(),
                old.opacity(),
                0.0,
                move |widget, value| {
                    widget.set_opacity(value);
                    if value == 0.0
                        && let Some(layer) = weak_layer.upgrade()
                    {
                        layer.remove(widget);
                    }
                },
            );
        }
        let show = |widget: &gtk::Box, x, y| {
            widget.set_opacity(0.0);
            layer.put(widget, x, y);
            crate::motion_run::quick_opacity(widget, 1.0);
            active.replace(Some(widget.clone().upcast()));
        };
        if let Some(preview) = preview {
            let label = |id: &str| {
                b.tab(id)
                    .map(|t| t.label())
                    .filter(|l| !l.is_empty())
                    .unwrap_or_else(|| "New Tab".into())
            };
            let carried = preview
                .source
                .as_deref()
                .map(label)
                .unwrap_or_else(|| "New Tab".into());
            let split = b.split_for(&preview.target);
            let mut row: Vec<(String, String, bool)> = split
                .map(|s| s.tabs)
                .unwrap_or_else(|| vec![preview.target.clone()])
                .into_iter()
                .filter(|id| Some(id) != preview.source.as_ref())
                .map(|id| {
                    let title = b
                        .tab(&id)
                        .map(|t| t.label())
                        .unwrap_or_else(|| "Page".into());
                    (id, title, false)
                })
                .collect();
            let at = row
                .iter()
                .position(|(id, _, _)| *id == preview.target)
                .map(|i| if preview.side == Side::Left { i } else { i + 1 })
                .unwrap_or(row.len());
            row.insert(at.min(row.len()), ("carried".into(), carried, true));
            let whole = gtk::Box::new(gtk::Orientation::Horizontal, 2);
            whole.add_css_class("split-preview");
            whole.set_homogeneous(true);
            for (_, title, proposed) in row {
                let half = gtk::Box::new(gtk::Orientation::Vertical, 0);
                half.add_css_class("split-half");
                let edge = gtk::Box::new(gtk::Orientation::Vertical, 0);
                edge.add_css_class("split-half-edge");
                edge.set_vexpand(true);
                let text = gtk::Label::new(Some(if title.is_empty() { "New Tab" } else { &title }));
                text.set_ellipsize(gtk::pango::EllipsizeMode::End);
                text.set_vexpand(true);
                text.set_margin_start(20);
                text.set_margin_end(20);
                edge.append(&text);
                half.append(&edge);
                if proposed {
                    half.add_css_class("proposed");
                }
                whole.append(&half);
            }
            whole.set_size_request(layer.width(), layer.height());
            show(&whole, 0.0, 0.0);
            return;
        }
        if let Some(over) = over
            && let Some(f) = frame_of(&over.target)
        {
            let band = (f.w / 2.0).min(tab_drag::BAND.max(f.w * tab_drag::BAND_SHARE));
            let hint = gtk::Box::new(gtk::Orientation::Horizontal, 0);
            for start in [true, false] {
                let edge = gtk::Box::new(gtk::Orientation::Vertical, 0);
                edge.add_css_class("split-hint-edge");
                edge.set_size_request((band - 12.0).max(0.0) as i32, (f.h - 12.0).max(0.0) as i32);
                edge.set_margin_start(6);
                edge.set_margin_end(6);
                edge.set_margin_top(6);
                edge.set_margin_bottom(6);
                let icon = gtk::Image::from_icon_name("view-dual-symbolic");
                icon.set_pixel_size(15);
                icon.set_vexpand(true);
                edge.append(&icon);
                if !start {
                    let gap = gtk::Box::new(gtk::Orientation::Horizontal, 0);
                    gap.set_size_request((f.w - 2.0 * band).max(0.0) as i32, -1);
                    hint.append(&gap);
                }
                hint.append(&edge);
            }
            show(&hint, f.x, f.y);
        }
    });
    layer
}

#[cfg(test)]
mod tests {

    /// SplitManyTests.testClampKeepsEveryPageVisible
    #[test]
    fn clamp_keeps_every_page_visible() {
        let shares = super::clamp(&[0.9, 0.05, 0.05]);
        assert!((shares.iter().sum::<f64>() - 1.0).abs() < 0.0001);
        assert!(
            shares.iter().all(|s| *s >= super::least(3) - 0.0001),
            "{shares:?}"
        );
        let two = super::clamp(&[0.95, 0.05]);
        assert!((two[0] - 0.8).abs() < 0.0001, "two as it always was");
        assert!((two[1] - 0.2).abs() < 0.0001);
    }

    /// SplitManyTests.testPartnerIsTheNeighbour
    #[test]
    fn partner_is_the_neighbour() {
        let ids: Vec<String> = (0..3).map(|_| crate::ids::uuid()).collect();
        let split = super::TabSplit::new(ids.clone(), None);
        assert_eq!(split.partner(&ids[0]).as_ref(), Some(&ids[1]));
        assert_eq!(
            split.partner(&ids[1]).as_ref(),
            Some(&ids[2]),
            "the one to its right"
        );
        assert_eq!(
            split.partner(&ids[2]).as_ref(),
            Some(&ids[1]),
            "the last, the one to its left"
        );
        let two = super::TabSplit::new(vec![ids[0].clone(), ids[1].clone()], None);
        assert_eq!(
            two.partner(&ids[0]).as_ref(),
            Some(&ids[1]),
            "of two, the other, as ever"
        );
        assert_eq!(two.partner(&ids[1]).as_ref(), Some(&ids[0]));
    }
    use super::*;

    #[test]
    fn splits_hold_up_to_four() {
        let s = TabSplit::new(vec!["a".into(), "b".into()], None);
        assert!(s.contains("a") && !s.is_full());
        assert_eq!(s.sizes, vec![0.5, 0.5]);
        let full = TabSplit::new((0..4).map(|i| i.to_string()).collect(), None);
        assert!(full.is_full());
    }

    /// Two tabs picked in the column, put side by side by ⌥⌘N, and three
    /// picked closed as one act (Browser.pairPickedTabs / closePickedTabs).
    #[test]
    fn picked_tabs_pair_and_close_together() {
        crate::move_picked::tests::on_webkit(|| {
            let b = crate::browser::Browser::new("test-picked-split");
            let mut made = vec![];
            for word in ["one", "two", "three"] {
                let t = crate::tab::Tab::new(false, "test-picked-split");
                t.restore(&format!("https://{word}.example/"), word, None);
                b.tabs.borrow_mut().push(t.clone());
                made.push(t);
            }
            b.set_active_for_test(&made[0].id);
            b.selected
                .borrow_mut()
                .extend([made[0].id.clone(), made[1].id.clone()]);
            assert_eq!(b.picked_split().map(|p| p.len()), Some(2));
            b.pair_picked_tabs(None);
            let pair = b.split_for(&made[0].id).expect("a pair was made");
            assert!(pair.contains(&made[1].id), "both pages are in it");
            assert!(b.picked_tabs().is_empty(), "the picking is let go");
            // Picked again, and closed as one act.
            b.selected
                .borrow_mut()
                .extend([made[0].id.clone(), made[2].id.clone()]);
            b.close_picked_tabs();
            assert!(b.tab(&made[0].id).is_none());
            assert!(b.tab(&made[2].id).is_none());
            assert!(b.tab(&made[1].id).is_some(), "the one not picked stays");
        });
    }

    /// A browser of nine tabs, "Notes" last and looked at longest ago, the
    /// first in front with an empty page beside it (EmptyHalfOpenTabsTests'
    /// withBrowser, startSplit).
    fn empty_half(world: &str) -> (crate::browser::BrowserRef, Vec<crate::tab::TabRef>, String) {
        let b = crate::browser::Browser::new(world);
        let mut made = vec![];
        let titles: Vec<String> = (1..=8)
            .map(|n| format!("Page {n}"))
            .chain(["Notes".into()])
            .collect();
        for (n, title) in titles.iter().enumerate() {
            let t = crate::tab::Tab::new(false, world);
            t.restore(&format!("https://example.invalid/{}", n + 1), title, None);
            t.touched.set(1000.0 - n as f64);
            b.tabs.borrow_mut().push(t.clone());
            made.push(t);
        }
        b.set_active_for_test(&made[0].id);
        b.split_key();
        let blank = b.active().expect("the empty page");
        assert!(blank.is_blank());
        (b, made, blank.id.clone())
    }

    /// SplitView's OpenTabs: the six looked at last, never the pair's own
    /// page, and none on an empty tab on its own.
    #[test]
    fn an_empty_half_lists_six_open_tabs() {
        crate::move_picked::tests::on_webkit(|| {
            let (b, made, blank) = empty_half("test-empty-half-list");
            let list: Vec<String> = b
                .open_tabs_for(&blank)
                .iter()
                .map(|t| t.id.clone())
                .collect();
            assert_eq!(list.len(), 6, "six at most");
            assert!(!list.contains(&made[0].id), "already beside it");
            assert_eq!(list[0], made[1].id, "looked at last, first");
            assert!(!list.contains(&made[8].id), "Notes is past the six");
            b.split_key();
            let lone = crate::tab::Tab::new(false, "test-empty-half-list");
            b.tabs.borrow_mut().push(lone.clone());
            assert!(
                b.open_tabs_for(&lone.id).is_empty(),
                "not in a pair, nothing"
            );
        });
    }

    /// EmptyHalfOpenTabsTests.testTypingFindsATabPastTheFirstSix: taken,
    /// the tab comes in beside the page and the empty one goes.
    #[test]
    fn taking_a_tab_brings_it_into_the_pair() {
        crate::move_picked::tests::on_webkit(|| {
            let (b, made, blank) = empty_half("test-empty-half-fill");
            let offers = crate::omnibox::place_offers(&b, "notes").0;
            let first = offers.first().expect("an offer");
            assert_eq!(
                first.tab.as_deref(),
                Some(made[8].id.as_str()),
                "the open tab first"
            );
            assert_eq!(offers.iter().filter(|o| o.url == first.url).count(), 1);
            assert!(b.fills_pair(&made[8].id), "from the empty half it fills");
            b.fill(&blank, &made[8].id);
            let pair = b.active_split().expect("still a pair");
            assert_eq!(pair.tabs, vec![made[0].id.clone(), made[8].id.clone()]);
            assert!(b.tab(&blank).is_none(), "the empty page goes");
            assert_eq!(b.tabs.borrow().len(), made.len(), "nothing loaded again");
            assert_eq!(b.active().map(|t| t.id.clone()), Some(made[8].id.clone()));
            assert!(!b.fills_pair(&made[1].id), "no empty half in front now");
        });
    }

    /// EmptyHalfOpenTabsTests.testThePairsOwnPageIsNotOffered.
    #[test]
    fn the_pairs_own_page_is_not_offered() {
        crate::move_picked::tests::on_webkit(|| {
            let (b, made, _) = empty_half("test-empty-half-own");
            let offers = crate::omnibox::place_offers(&b, "page 1").0;
            assert!(
                !offers
                    .iter()
                    .any(|o| o.tab.as_deref() == Some(made[0].id.as_str()))
            );
        });
    }
}
