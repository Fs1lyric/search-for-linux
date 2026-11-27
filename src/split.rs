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
    tab_drag::shared().watch(move || {
        let (Some(layer), Some(b)) = (weak.upgrade(), b.upgrade()) else {
            return;
        };
        while let Some(c) = layer.first_child() {
            layer.remove(&c);
        }
        let drag = tab_drag::shared();
        let me = std::rc::Rc::as_ptr(&b) as usize;
        let preview = drag.preview.borrow().clone().filter(|p| p.browser == me);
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
            layer.put(&whole, 0.0, 0.0);
            return;
        }
        let over = drag.over.borrow().clone().filter(|o| o.browser == me);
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
            layer.put(&hint, f.x, f.y);
        }
    });
    layer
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
