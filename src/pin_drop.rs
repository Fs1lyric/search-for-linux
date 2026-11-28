//! Port of PinDrop.swift: a tab carried across the line between the pins and
//! the tabs, as in Arc: a tab let go over the grid becomes a pin there, a pin
//! let go among the tabs becomes a tab there, and the block it is over makes
//! room for it on the way — a place opened in the grid, a line opened among
//! the rows — so where it will land is seen before it is let go.
//!
//! The gestures stay each row's and each square's own (side.rs); this is
//! only where in the column the hand is, worked out in one space every block
//! is measured in (the column's).
//!
//! Also Browser.swift's "carried onto the pins, and off them" section.

use crate::browser::{Browser, Event};
use crate::tab::TabRef;
use gtk::prelude::*;
use std::cell::RefCell;

/// Where a carried tab would land.
#[derive(Clone, Debug, PartialEq)]
pub enum Target {
    /// Among the squares, at this place.
    Squares(usize),
    /// Among the pinned rows (Settings › Tabs › Pinned rows).
    Listed(usize),
    /// Among the tabs in no group.
    Loose(usize),
    /// Into a group, over its heading.
    Group(String),
}

/// The tab being carried and where it would land: what the column shows
/// while it is over a block that would take it.
#[derive(Clone, Debug, PartialEq)]
pub struct Crossing {
    pub tab: String,
    pub target: Target,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Zone {
    Squares,
    Listed,
    Loose,
    None,
}

/// A rectangle in the column's space.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Rect {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}

impl Rect {
    pub fn new(x: f64, y: f64, width: f64, height: f64) -> Rect {
        Rect {
            x,
            y,
            width,
            height,
        }
    }
    pub fn mid_x(&self) -> f64 {
        self.x + self.width / 2.0
    }
    pub fn mid_y(&self) -> f64 {
        self.y + self.height / 2.0
    }
    pub fn max_y(&self) -> f64 {
        self.y + self.height
    }
}

/// The half of the margin under the grid that still counts as the grid, so
/// the hand needn't reach a square to aim between two.
pub const GRID_SLACK: f64 = 5.0;
/// How far beside the column the hand may stray and still be in it.
pub const SIDE_SLACK: f64 = 10.0;

/// Which block a point is over, in the column's space: the grid's —
/// everything above its bottom edge, the band of the window's buttons
/// included, which is where a first pin is made when there is none — then
/// the pinned rows, then the tabs. Beside the column, none. `grid_bottom`
/// None: no grid drawn, and its block is above the page.
pub fn zone(point: (f64, f64), width: f64, grid_bottom: Option<f64>, listed: Option<Rect>) -> Zone {
    let (x, y) = point;
    if x < -SIDE_SLACK || x > width + SIDE_SLACK {
        return Zone::None;
    }
    let edge = grid_bottom.map(|b| b + GRID_SLACK).unwrap_or(0.0);
    if y < edge {
        return Zone::Squares;
    }
    if let Some(listed) = listed
        && listed.height > 0.0
        && y < listed.max_y() + 1.0
    {
        return Zone::Listed;
    }
    Zone::Loose
}

/// The place among the squares a point is over, once the grid has made room
/// for one more: the nearest of `cells`, laid out for that many. The place
/// opened is one of them, so the hand over it keeps it.
pub fn grid_slot(point: (f64, f64), cells: &[Rect]) -> usize {
    let distance = |c: &Rect| (c.mid_x() - point.0).hypot(c.mid_y() - point.1);
    (0..cells.len())
        .min_by(|a, b| distance(&cells[*a]).total_cmp(&distance(&cells[*b])))
        .unwrap_or(0)
}

/// The place among rows of `heights` (top to bottom, `gap` between) a point
/// `y` down from the first is over: before the first row whose middle it is
/// above. `ghost`: the line already opened, at its place and of its height —
/// the hand anywhere on it keeps it, and the rows after it are measured
/// where they now are, below it.
pub fn row_slot(y: f64, heights: &[f64], gap: f64, ghost: Option<(usize, f64)>) -> usize {
    let mut top = 0.0;
    for (index, height) in heights.iter().enumerate() {
        if let Some((at, h)) = ghost
            && at == index
        {
            if y < top + h {
                return index;
            }
            top += h + gap;
        }
        if y < top + height / 2.0 {
            return index;
        }
        top += height + gap;
    }
    heights.len()
}

/// Where the column's blocks are, in its space. Measured on every layout and
/// every scroll, and read only while a tab is carried, so it never draws the
/// column again.
#[derive(Default)]
pub struct ColumnFrames {
    pub grid: Option<Rect>,
    pub listed: Option<Rect>,
    pub rows: Rect,
}

thread_local! {
    /// The column's frames (one column per window; the window in front's).
    pub static FRAMES: RefCell<ColumnFrames> = RefCell::new(ColumnFrames::default());
}

// MARK: - carried onto the pins, and off them (Browser.swift)

impl Browser {
    /// Whether a tab carried onto the pins may become one there. Not a
    /// private tab (see pin). A page in Split View only when the whole split
    /// can go, pinned together: one half pinned would undo the pair under
    /// the hand.
    pub fn pins_by_drag(&self, tab: &TabRef) -> bool {
        tab.pin.borrow().is_none()
            && !tab.shy
            && (self.split_for(&tab.id).is_none() || self.pinnable_split(tab).is_some())
            && self.tab(&tab.id).is_some()
    }

    /// The place a tab let go at `proposed` among the squares (or, with
    /// `listed`, the pinned rows) would really take: past the pins every
    /// space shows, which keep the head of the block — and a shared pin
    /// among them — and never past the end.
    pub fn pin_slot(&self, tab: &TabRef, listed: bool, proposed: usize) -> usize {
        let tier: Vec<TabRef> = self
            .tabs
            .borrow()
            .iter()
            .filter(|t| {
                t.pin.borrow().is_some()
                    && (t.listed.get() == Some(true)) == listed
                    && t.id != tab.id
            })
            .cloned()
            .collect();
        let shared = if self.shows_shared_pins() {
            tier.iter().take_while(|t| t.everywhere.get()).count()
        } else {
            0
        };
        let low = if tab.everywhere.get() { 0 } else { shared };
        let high = if tab.everywhere.get() {
            shared
        } else {
            tier.len()
        };
        proposed.max(low).min(high)
    }

    /// A tab carried onto the pins and let go there (Arc's drag): pinned as
    /// Pin Tab pins it — its page, its web view and its place in history
    /// kept — then put at `slot` among the squares, or with `listed` among
    /// the pinned rows. A pin of the other kind carried there changes kind,
    /// as Show as Row does. The pin is this space's own, as Pin Tab makes it;
    /// with pins in every space on, it lands after the shared ones.
    pub fn pin_dropped(&self, tab: &TabRef, listed: bool, slot: usize) -> bool {
        // A split goes among the rows, whole, never into the squares.
        if !listed && self.split_for(&tab.id).is_some() {
            return false;
        }
        if tab.pin.borrow().is_none() {
            if !self.pins_by_drag(tab) {
                return false;
            }
            self.pin(tab, listed);
            if tab.pin.borrow().is_none() {
                return false;
            }
        } else if (tab.listed.get() == Some(true)) != listed {
            self.set_listed(&tab.id, listed);
        }
        let at = self.pin_slot(tab, listed, slot);
        // A split pinned whole lands as one, its pages in their order.
        let moving: Vec<TabRef> = self
            .pinned_pair(tab)
            .map(|pair| pair.tabs.iter().filter_map(|id| self.tab(id)).collect())
            .unwrap_or_else(|| vec![tab.clone()]);
        let carried: Vec<&str> = moving.iter().map(|t| t.id.as_str()).collect();
        let all = self.tabs.borrow().clone();
        let pins: Vec<TabRef> = all
            .iter()
            .filter(|t| t.pin.borrow().is_some())
            .cloned()
            .collect();
        let is_listed = |t: &TabRef| t.listed.get() == Some(true);
        let mut tier: Vec<TabRef> = pins
            .iter()
            .filter(|t| is_listed(t) == listed && !carried.contains(&t.id.as_str()))
            .cloned()
            .collect();
        let at = at.min(tier.len());
        tier.splice(at..at, moving.iter().cloned());
        let squares: Vec<TabRef> = if listed {
            pins.iter().filter(|t| !is_listed(t)).cloned().collect()
        } else {
            tier.clone()
        };
        let rows: Vec<TabRef> = if listed {
            tier
        } else {
            pins.iter().filter(|t| is_listed(t)).cloned().collect()
        };
        let row: Vec<TabRef> = squares
            .into_iter()
            .chain(rows)
            .chain(all.iter().filter(|t| t.pin.borrow().is_none()).cloned())
            .collect();
        if !row.iter().map(|t| &t.id).eq(all.iter().map(|t| &t.id)) {
            *self.tabs.borrow_mut() = row;
            self.tell(Event::Tabs);
        }
        self.save_now();
        true
    }

    /// A pin carried out among the tabs and let go there: unpinned as Unpin
    /// unpins it — a pin every space shows leaves them all, as it does from
    /// the menu — and put at `slot` among the tabs in no group, or into
    /// `group`. The page stays as it is.
    pub fn unpin_dropped(&self, tab: &TabRef, slot: usize, group: Option<&str>) -> bool {
        if tab.pin.borrow().is_none() || self.tab(&tab.id).is_none() {
            return false;
        }
        // A split pinned whole comes out whole, still a split: the last page
        // first, as each goes to the head of the tabs.
        let together: Option<Vec<TabRef>> = self
            .pinned_pair(tab)
            .map(|pair| pair.tabs.iter().filter_map(|id| self.tab(id)).collect());
        if let Some(together) = &together {
            for member in together.iter().rev() {
                self.unpin(member, true);
            }
        } else {
            self.unpin(tab, false);
        }
        let lead = together
            .as_ref()
            .and_then(|t| t.first().cloned())
            .unwrap_or_else(|| tab.clone());
        let groups = crate::browser_tab_groups::uses_tab_groups();
        if let Some(group) = group
            && groups
            && self.tab_groups.borrow().iter().any(|g| g.id == group)
        {
            self.move_to_group(&lead, Some(group));
        } else if groups {
            let peers: Vec<TabRef> = self
                .tabs_in(None)
                .into_iter()
                .filter(|t| self.stands_in_row(t))
                .collect();
            if !peers.is_empty() {
                self.move_within(&lead, None, slot.min(peers.len() - 1));
            }
        } else {
            let shown = self.displayed_tabs().len();
            if shown > 0 {
                self.move_displayed_tab(&lead, (self.pinned_count() + slot).min(shown - 1));
            }
        }
        self.save_now();
        true
    }

    /// Browser.move(_:within:to:): among the tabs of `group` that stand in
    /// the row, to the place of the one at `index`.
    pub fn move_within(&self, tab: &TabRef, group: Option<&str>, index: usize) {
        let peers: Vec<TabRef> = self
            .tabs_in(group)
            .into_iter()
            .filter(|t| self.stands_in_row(t))
            .collect();
        let Some(from) = peers.iter().position(|t| t.id == tab.id) else {
            return;
        };
        if index >= peers.len() || from == index {
            return;
        }
        let Some(destination) = self.index(&peers[index].id) else {
            return;
        };
        self.move_tab(&tab.id, destination);
    }

    /// Browser.moveDisplayedTab: to `index` among the tabs as shown (a split
    /// counted once), the picked ones carried along, landing beside the
    /// nearest tab that stays put.
    pub fn move_displayed_tab(&self, tab: &TabRef, index: usize) {
        let shown = self.displayed_tabs();
        if index >= shown.len() {
            return;
        }
        let representative = match self.split_for(&tab.id) {
            Some(pair) => pair.tabs.first().cloned(),
            None => self.tab(&tab.id).map(|t| t.id.clone()),
        };
        let Some(representative) = representative else {
            return;
        };
        let Some(from) = shown.iter().position(|t| t.id == representative) else {
            return;
        };
        if from == index {
            return;
        }
        let moving = self.carried(tab);
        let ids: Vec<&str> = moving.iter().map(|t| t.id.as_str()).collect();
        // The block lands beside the tab nearest the drop that stays put:
        // with several picked, the place dropped on may be one of their own.
        let passed: Vec<TabRef> = if from < index {
            shown[from + 1..=index].iter().rev().cloned().collect()
        } else {
            shown[index..from].to_vec()
        };
        let Some(anchor) = passed.into_iter().find(|t| !ids.contains(&t.id.as_str())) else {
            return;
        };
        let anchor_pinned = anchor.pin.borrow().is_some();
        if !moving
            .iter()
            .all(|t| t.pin.borrow().is_some() == anchor_pinned)
            || !self.joins(tab, &anchor)
        {
            return;
        }
        let mut row: Vec<TabRef> = self
            .tabs
            .borrow()
            .iter()
            .filter(|t| !ids.contains(&t.id.as_str()))
            .cloned()
            .collect();
        let Some(target) = row.iter().position(|t| t.id == anchor.id) else {
            return;
        };
        let target_size = self
            .split_for(&anchor.id)
            .map(|p| p.tabs.len())
            .unwrap_or(1);
        let at = if from < index {
            target + target_size
        } else {
            target
        };
        row.splice(at..at, moving.iter().cloned());
        // Picked tabs from other groups join the carried tab's, or setting
        // the row would put each back in its own.
        let regrouped = crate::browser_tab_groups::uses_tab_groups() && tab.pin.borrow().is_none();
        let mut previous: Vec<String> = vec![];
        if regrouped {
            for member in &moving {
                if let Some(g) = member.group_id.borrow().clone()
                    && !previous.contains(&g)
                {
                    previous.push(g);
                }
                *member.group_id.borrow_mut() = tab.group_id.borrow().clone();
            }
        }
        *self.tabs.borrow_mut() = row;
        self.arrange_grouped_tabs();
        let now = tab.group_id.borrow().clone();
        for id in previous.iter().filter(|id| Some(*id) != now.as_ref()) {
            self.remove_empty_group(Some(id));
        }
        self.tell(Event::Tabs);
        self.save_soon();
    }
}

// MARK: - the carry, as the column sees it

thread_local! {
    /// The tab being carried in the column (its row's or square's drag).
    static CARRIED: RefCell<Option<String>> = const { RefCell::new(None) };
    /// Where it would land, while over a block that would take it.
    static CROSSING: RefCell<Option<Crossing>> = const { RefCell::new(None) };
    /// The place opened for it: a PinGhost in the grid or a RowGhost.
    static GHOST: RefCell<Option<gtk::Widget>> = const { RefCell::new(None) };
}

/// A row or square picked up (Some) or put down (None).
pub fn carry(tab: Option<&str>) {
    CARRIED.with(|c| *c.borrow_mut() = tab.map(str::to_string));
    if tab.is_none() {
        set_crossing(None);
    }
}

pub fn carried() -> Option<String> {
    CARRIED.with(|c| c.borrow().clone())
}

pub fn crossing() -> Option<Crossing> {
    CROSSING.with(|c| c.borrow().clone())
}

pub fn ghost() -> Option<gtk::Widget> {
    GHOST.with(|g| g.borrow().clone())
}

/// The crossing shown (or none), the place opened before by its ghost
/// taken away; the caller opens the new one (Side.cross).
pub fn set_crossing(now: Option<Crossing>) {
    CROSSING.with(|c| *c.borrow_mut() = now);
    if let Some(g) = GHOST.with(|g| g.borrow_mut().take())
        && let Some(parent) = g.parent()
    {
        if let Some(flow) = parent.parent().and_downcast::<gtk::FlowBox>() {
            flow.remove(&parent);
        } else if let Some(b) = parent.downcast_ref::<gtk::Box>() {
            b.remove(&g);
        }
    }
}

pub fn set_ghost(w: &gtk::Widget) {
    GHOST.with(|g| *g.borrow_mut() = Some(w.clone()));
}

/// Let go (Side.land): where it was shown it would land is where it lands;
/// true when that was across the line.
pub fn land(browser: &Browser, tab: &str) -> bool {
    let shown = crossing().filter(|c| c.tab == tab).map(|c| c.target);
    set_crossing(None);
    let (Some(shown), Some(t)) = (shown, browser.tab(tab)) else {
        return false;
    };
    match shown {
        Target::Squares(at) => {
            browser.pin_dropped(&t, false, at);
        }
        Target::Listed(at) => {
            if browser.pin_dropped(&t, true, at) && crate::browser_pin_folders::shows_pin_folders()
            {
                browser.arrange_pin_folders();
            }
        }
        Target::Loose(at) => {
            browser.unpin_dropped(&t, at, None);
        }
        Target::Group(id) => {
            browser.unpin_dropped(&t, 0, Some(&id));
        }
    }
    browser.tell(Event::Tabs);
    true
}

/// PinGhost: the place opened in the grid for a tab carried there: its
/// mark, faint, on the hover grey.
pub fn pin_ghost(tab: &TabRef, width: i32, height: i32) -> gtk::Widget {
    let b = gtk::Box::new(gtk::Orientation::Horizontal, 0);
    b.add_css_class("pin-ghost");
    b.set_size_request(width, height);
    b.set_can_target(false);
    let scale = width.min(height);
    let mark = crate::side::mark(tab, scale * 16 / 34);
    mark.set_opacity(0.55);
    mark.set_hexpand(true);
    mark.set_halign(gtk::Align::Center);
    mark.set_valign(gtk::Align::Center);
    b.append(&mark);
    b.upcast()
}

/// RowGhost: the line opened among the rows for a tab carried there: its
/// mark and name, faint, on the hover grey.
pub fn row_ghost(tab: &TabRef, height: i32) -> gtk::Widget {
    let b = gtk::Box::new(gtk::Orientation::Horizontal, 8);
    b.add_css_class("row-ghost");
    b.set_size_request(-1, height);
    b.set_can_target(false);
    b.append(&crate::side::mark(tab, 15));
    let name = gtk::Label::new(Some(&tab.label()));
    name.set_ellipsize(gtk::pango::EllipsizeMode::End);
    name.set_xalign(0.0);
    b.append(&name);
    b.set_opacity(0.6);
    b.upcast()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::move_picked::tests::on_webkit;

    #[test]
    fn zones() {
        assert_eq!(zone((50.0, 10.0), 212.0, Some(34.0), None), Zone::Squares);
        assert_eq!(
            zone((50.0, 38.0), 212.0, Some(34.0), None),
            Zone::Squares,
            "the upper half of the margin is the grid's"
        );
        assert_eq!(zone((50.0, 41.0), 212.0, Some(34.0), None), Zone::Loose);
        assert_eq!(
            zone((50.0, -20.0), 212.0, None, None),
            Zone::Squares,
            "no pins: above the rows makes the first"
        );
        assert_eq!(zone((50.0, 5.0), 212.0, None, None), Zone::Loose);
        assert_eq!(
            zone(
                (50.0, 60.0),
                212.0,
                Some(34.0),
                Some(Rect::new(0.0, 44.0, 212.0, 58.0))
            ),
            Zone::Listed
        );
        assert_eq!(
            zone((400.0, 10.0), 212.0, Some(34.0), None),
            Zone::None,
            "over the page: not the column"
        );
    }

    #[test]
    fn row_slots() {
        let rows = [28.0, 28.0, 28.0];
        assert_eq!(row_slot(5.0, &rows, 2.0, None), 0);
        assert_eq!(row_slot(20.0, &rows, 2.0, None), 1);
        assert_eq!(row_slot(200.0, &rows, 2.0, None), 3);
        // A line open at 1: anywhere on it keeps it, and the rows after it
        // are where they now are.
        assert_eq!(row_slot(31.0, &rows, 2.0, Some((1, 28.0))), 1);
        assert_eq!(row_slot(57.0, &rows, 2.0, Some((1, 28.0))), 1);
        assert_eq!(
            row_slot(70.0, &rows, 2.0, Some((1, 28.0))),
            1,
            "upper half of the row now under it"
        );
        assert_eq!(row_slot(80.0, &rows, 2.0, Some((1, 28.0))), 2);
    }

    #[test]
    fn grid_slots() {
        let cells: Vec<Rect> = (0..3)
            .map(|i| Rect::new(i as f64 * 70.0, 0.0, 66.0, 34.0))
            .collect();
        assert_eq!(grid_slot((10.0, 17.0), &cells), 0);
        assert_eq!(grid_slot((100.0, 17.0), &cells), 1);
        assert_eq!(grid_slot((300.0, 60.0), &cells), 2);
    }

    fn make_browser(count: usize) -> (crate::browser::BrowserRef, Vec<TabRef>) {
        let b = Browser::new("test-pin-drag");
        for i in 0..count {
            let t = crate::tab::Tab::new(false, "test-pin-drag");
            t.restore(
                &format!("https://site{i}.example/"),
                &format!("Site {i}"),
                None,
            );
            b.tabs.borrow_mut().push(t);
        }
        let t = b.tabs.borrow().clone();
        (b, t)
    }

    fn ids(b: &Browser) -> Vec<String> {
        b.tabs.borrow().iter().map(|t| t.id.clone()).collect()
    }

    #[test]
    fn pin_slot_keeps_shared_pins_ahead() {
        on_webkit(|| {
            let (b, t) = make_browser(4);
            b.pin(&t[0], false);
            b.pin(&t[1], false);
            t[0].everywhere.set(true);
            // Upstream's sharesPins is always on here (Browser.shows_shared_pins).
            let had = crate::prefs::with(|p| p.uses_spaces());
            crate::prefs::with(|p| p.set_uses_spaces(true));
            assert_eq!(
                b.pin_slot(&t[2], false, 0),
                1,
                "after the one every space shows"
            );
            assert_eq!(b.pin_slot(&t[2], false, 9), 2);
            crate::prefs::with(|p| p.set_uses_spaces(false));
            let off = b.pin_slot(&t[2], false, 0);
            crate::prefs::with(|p| p.set_uses_spaces(had));
            assert_eq!(off, 0);
        });
    }

    #[test]
    fn dropped_on_the_pins_pins_in_place_and_keeps_the_page() {
        on_webkit(|| {
            let (b, t) = make_browser(5);
            b.pin(&t[0], false);
            b.pin(&t[1], false);
            assert!(b.pin_dropped(&t[3], false, 1));
            let want: Vec<String> = [0, 3, 1, 2, 4].iter().map(|i| t[*i].id.clone()).collect();
            assert_eq!(ids(&b), want);
            assert!(t[3].pin.borrow().is_some());
            assert!(b.unpin_dropped(&t[0], 1, None));
            let want: Vec<String> = [3, 1, 2, 0, 4].iter().map(|i| t[*i].id.clone()).collect();
            assert_eq!(ids(&b), want);
            assert!(t[0].pin.borrow().is_none());
            assert!(t[0].home.borrow().is_none());
        });
    }

    #[test]
    fn a_pair_is_pinned_whole_by_a_drag() {
        on_webkit(|| {
            let (b, t) = make_browser(4);
            b.pair(&t[2].id, &t[1].id, false);
            assert!(b.pins_by_drag(&t[2]));
            assert!(!b.pin_dropped(&t[2], false, 0), "never into the squares");
            assert!(t[2].pin.borrow().is_none());
            assert!(b.pin_dropped(&t[2], true, 0));
            assert!(t[1].pin.borrow().is_some());
            assert!(t[2].pin.borrow().is_some());
            assert!(
                t[1].listed.get() == Some(true) && t[2].listed.get() == Some(true),
                "rows, both"
            );
            assert_eq!(
                ids(&b)[..2],
                [t[1].id.clone(), t[2].id.clone()],
                "the split lands whole, in its order"
            );
            assert_eq!(
                b.pinned_pair(&t[1]).map(|p| p.tabs),
                Some(vec![t[1].id.clone(), t[2].id.clone()]),
                "the pair stays a pair"
            );
        });
    }
}
