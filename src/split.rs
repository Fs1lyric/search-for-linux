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
    pub fn is_full(&self) -> bool {
        self.tabs.len() >= MOST
    }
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn splits_hold_up_to_four() {
        let s = TabSplit::new(vec!["a".into(), "b".into()], None);
        assert!(s.contains("a") && !s.is_full());
        assert_eq!(s.sizes, vec![0.5, 0.5]);
        let full = TabSplit::new((0..4).map(|i| i.to_string()).collect(), None);
        assert!(full.is_full());
    }
}
