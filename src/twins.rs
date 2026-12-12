//! Port of Twins.swift: Same tabs in every window, Settings › Tabs ›
//! Windows, off unless asked for. Arc's sidebar is the same in every
//! window; a user asked for it ("tabs reflecting across windows (like
//! arc)").
//!
//! The pins have always been every window's (see pins.rs), and the open
//! tabs are done the same way: each window holds its own tab for each, its
//! own page in its own view, and only what makes the tab that tab is shared
//! — which one it is (its twin id), its page, its title, the name you gave
//! it, its group, its place in the row — per space. Opened, closed, moved,
//! grouped or renamed in one window, so in the others.
//!
//! A page can only be on screen in one window, and with a view of each
//! window's own it never has to be in two: the same tab picked in two
//! windows is two views of the same page, as a pin picked in two windows
//! always was. A tab asleep here, picked while another window has looked
//! at it since, wakes where that window is (Browser::catch_up). And a tab
//! another window took to another page, not on screen here, goes there
//! too, asleep until it is looked at (follow).
//!
//! Nothing is written apart: each window's rows hold the tabs with their
//! twin ids, so the next launch matches them up again. Here in memory, the
//! rows as the windows last said them, and every twin ever said this run,
//! so that a tab missing from a row is told apart: closed, if a window said
//! it before; new, from a window that hasn't said it yet, if not. Turned
//! on, every window's tabs come together: nothing any window had is lost.
//!
//! Never a private tab, an empty one, a pin, or one of Search's own pages.
//!
//! Port differences: upstream's NotificationCenter post is a call here, to
//! each window that has taken the twins in (`join_twins`). A tab caught up
//! with another window's (catchUp) takes its page and title; WebKitGTK's
//! session state is not kept per tab here, so not its history and scroll.

use crate::browser::{Browser, BrowserRef, Event};
use crate::session::{Entry, Shape, Split, TabGroupRecord};
use crate::tab::{Tab, TabRef};
use crate::tab_group::TabGroup;
use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::rc::{Rc, Weak};

/// An open tab as every window of its profile lists it.
#[derive(Clone, Debug, PartialEq)]
pub struct TwinDef {
    pub id: String,
    pub url: String,
    pub title: String,
    pub name: Option<String>,
    pub group: Option<String>,
}

#[derive(Default)]
struct State {
    /// Each space's open tabs, in their order, as a window last said them.
    rows: HashMap<String, Vec<TwinDef>>,
    /// The groups holding them, by space.
    groups_by: HashMap<String, Vec<TabGroup>>,
    /// Every twin a window has said this run (see plan).
    known: HashSet<String>,
    /// Whether the rows here are this run's since the switch last came on.
    live: bool,
    /// The windows that have taken the twins in: told when a row changes.
    windows: Vec<Weak<Browser>>,
}

thread_local! {
    static STATE: RefCell<State> = RefCell::new(State::default());
}

pub fn row(space: &str) -> Option<Vec<TwinDef>> {
    STATE.with(|s| s.borrow().rows.get(space).cloned())
}

pub fn groups(space: &str) -> Vec<TabGroup> {
    STATE.with(|s| s.borrow().groups_by.get(space).cloned().unwrap_or_default())
}

pub fn known() -> HashSet<String> {
    STATE.with(|s| s.borrow().known.clone())
}

/// The switch on, or the first window of a launch with it on: what was
/// said before it went off is nothing to go by.
pub fn turned_on() {
    STATE.with(|s| {
        let mut s = s.borrow_mut();
        if s.live {
            return;
        }
        s.live = true;
        s.rows.clear();
        s.groups_by.clear();
        s.known.clear();
    });
}

pub fn turned_off() {
    STATE.with(|s| s.borrow_mut().live = false);
}

/// A window's row for a space as it now is, passed to the other windows
/// when it differs from what was there. Only the groups that hold one of
/// its tabs, each open: folding a group is each window's own. A group the
/// window didn't give (a space in memory whose groups it hasn't read)
/// stays as it was here.
pub fn set(space: &str, defs: Vec<TwinDef>, groups: &[TabGroup], from: Option<&Browser>) {
    let tell = STATE.with(|s| {
        let mut s = s.borrow_mut();
        s.known.extend(defs.iter().map(|d| d.id.clone()));
        let before = s.groups_by.get(space).cloned().unwrap_or_default();
        let shared = shared_groups(&defs, groups, &before);
        if s.rows.get(space) == Some(&defs) && s.groups_by.get(space) == Some(&shared) {
            return Vec::new();
        }
        s.rows.insert(space.to_string(), defs);
        s.groups_by.insert(space.to_string(), shared);
        s.windows.retain(|w| w.strong_count() > 0);
        s.windows
            .iter()
            .filter_map(Weak::upgrade)
            .collect::<Vec<_>>()
    });
    for window in tell {
        if from.is_some_and(|f| std::ptr::eq(f, Rc::as_ptr(&window))) {
            continue;
        }
        window.twins_changed(space);
    }
}

/// The groups that hold a twin, in the order given, each open; one not
/// given, as it was before.
pub fn shared_groups(defs: &[TwinDef], given: &[TabGroup], before: &[TabGroup]) -> Vec<TabGroup> {
    let used: HashSet<&str> = defs.iter().filter_map(|d| d.group.as_deref()).collect();
    let given_ids: HashSet<&str> = given.iter().map(|g| g.id.as_str()).collect();
    given
        .iter()
        .chain(before.iter().filter(|g| !given_ids.contains(g.id.as_str())))
        .filter(|g| used.contains(g.id.as_str()))
        .map(|g| TabGroup {
            collapsed: false,
            ..g.clone()
        })
        .collect()
}

// MARK: - a row, worked out

/// Where each tab of the new row comes from: one this window has, by its
/// place in the row it had, or one made for a twin, by its place among the
/// twins.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Place {
    Kept(usize),
    Made(usize),
}

/// A window's open tabs, by their twins (none for one that is the window's
/// alone: empty, private, or not said yet), set against the twins as they
/// now are. The twins come in their order, each the window's own tab for it
/// or one made; a tab whose twin was said and is gone goes; the window's
/// own tabs, and twins never said, stay, each after the tab it followed.
/// `gone`: places in `current`.
pub fn plan(
    current: &[Option<String>],
    twins: &[String],
    known: &HashSet<String>,
) -> (Vec<Place>, Vec<usize>) {
    let mut position: HashMap<&str, usize> = HashMap::new();
    for (index, id) in twins.iter().enumerate() {
        position.entry(id.as_str()).or_insert(index);
    }
    let mut held: HashMap<usize, usize> = HashMap::new();
    // The window's own tabs, by the twin they came after (-1: first).
    let mut after: HashMap<i64, Vec<usize>> = HashMap::new();
    let mut gone = vec![];
    let mut last: i64 = -1;
    for (index, id) in current.iter().enumerate() {
        match id {
            Some(id) if position.contains_key(id.as_str()) => {
                let at = position[id.as_str()];
                // One tab for each twin: a second one goes.
                if held.contains_key(&at) {
                    gone.push(index);
                    continue;
                }
                held.insert(at, index);
                last = at as i64;
            }
            Some(id) if known.contains(id) => gone.push(index),
            _ => after.entry(last).or_default().push(index),
        }
    }
    let mut order: Vec<Place> = after
        .get(&-1)
        .into_iter()
        .flatten()
        .map(|&i| Place::Kept(i))
        .collect();
    for at in 0..twins.len() {
        order.push(held.get(&at).map_or(Place::Made(at), |&i| Place::Kept(i)));
        order.extend(
            after
                .get(&(at as i64))
                .into_iter()
                .flatten()
                .map(|&i| Place::Kept(i)),
        );
    }
    (order, gone)
}

/// The twins' groups, each folded as this window had it, then the window's
/// own groups that still hold a tab of its own.
pub fn merge(theirs: &[TabGroup], ours: &[TabGroup], local: &HashSet<String>) -> Vec<TabGroup> {
    let mut mine: HashMap<&str, &TabGroup> = HashMap::new();
    for g in ours {
        mine.entry(g.id.as_str()).or_insert(g);
    }
    let mut out: Vec<TabGroup> = theirs
        .iter()
        .map(|g| {
            let mut kept = g.clone();
            if let Some(own) = mine.get(g.id.as_str()) {
                kept.collapsed = own.collapsed;
            }
            kept
        })
        .collect();
    let shared: HashSet<String> = out.iter().map(|g| g.id.clone()).collect();
    out.extend(
        ours.iter()
            .filter(|g| !shared.contains(&g.id) && local.contains(&g.id))
            .cloned(),
    );
    out
}

fn to_groups(records: &[TabGroupRecord]) -> Vec<TabGroup> {
    records
        .iter()
        .filter_map(|r| serde_json::from_value(serde_json::to_value(r).ok()?).ok())
        .collect()
}

fn to_records(groups: &[TabGroup]) -> Vec<TabGroupRecord> {
    groups
        .iter()
        .filter_map(|g| serde_json::from_value(serde_json::to_value(g).ok()?).ok())
        .collect()
}

/// A row read from its file, as the twins now have it (see plan): the pins
/// as they were, then the open tabs in the twins' order, each twin's page,
/// name and group from the twin. The tab in front, gone, gives way to the
/// one after it; pairs keep only what stays.
pub fn apply(
    shape: &Shape,
    defs: &[TwinDef],
    groups: &[TabGroup],
    known: &HashSet<String>,
) -> Shape {
    let pinned: Vec<usize> = (0..shape.tabs.len())
        .filter(|&i| shape.tabs[i].pin.is_some())
        .collect();
    let loose: Vec<usize> = (0..shape.tabs.len())
        .filter(|&i| shape.tabs[i].pin.is_none())
        .collect();
    let current: Vec<Option<String>> = loose
        .iter()
        .map(|&i| shape.tabs[i].twin_id.clone())
        .collect();
    let ids: Vec<String> = defs.iter().map(|d| d.id.clone()).collect();
    let (order, _) = plan(&current, &ids, known);
    let mut by_id: HashMap<&str, &TwinDef> = HashMap::new();
    for d in defs {
        by_id.entry(d.id.as_str()).or_insert(d);
    }
    let mut tabs: Vec<Entry> = vec![];
    let mut places: HashMap<usize, usize> = HashMap::new();
    for &index in &pinned {
        places.insert(index, tabs.len());
        tabs.push(shape.tabs[index].clone());
    }
    let mut local = HashSet::new();
    for place in order {
        match place {
            Place::Kept(at) => {
                let index = loose[at];
                let mut entry = shape.tabs[index].clone();
                if let Some(def) = entry.twin_id.as_deref().and_then(|id| by_id.get(id)) {
                    if entry.url != def.url {
                        entry.url = def.url.clone();
                        entry.title = def.title.clone();
                    } else if !def.title.is_empty() {
                        entry.title = def.title.clone();
                    }
                    entry.name = def.name.clone();
                    entry.group_id = def.group.clone();
                } else if let Some(group) = &entry.group_id {
                    local.insert(group.clone());
                }
                places.insert(index, tabs.len());
                tabs.push(entry);
            }
            Place::Made(at) => {
                let def = &defs[at];
                tabs.push(Entry {
                    url: def.url.clone(),
                    title: def.title.clone(),
                    name: def.name.clone(),
                    group_id: def.group.clone(),
                    twin_id: Some(def.id.clone()),
                    ..Entry::default()
                });
            }
        }
    }
    // The tab in front, or the nearest that stays after it, or before.
    let mut active = -1;
    if shape.active >= 0 {
        let from = shape.active as usize;
        let after = (from..shape.tabs.len()).find(|i| places.contains_key(i));
        let before = (0..from.min(shape.tabs.len()))
            .rev()
            .find(|i| places.contains_key(i));
        active = after
            .or(before)
            .and_then(|i| places.get(&i))
            .map_or(-1, |&p| p as i64);
    }
    let splits: Vec<Split> = shape
        .splits
        .iter()
        .filter_map(|pair| {
            let moved: Vec<usize> = pair
                .tabs
                .iter()
                .filter_map(|i| places.get(i).copied())
                .collect();
            if moved.len() != pair.tabs.len() {
                return None;
            }
            let mut kept = pair.clone();
            kept.tabs = moved;
            kept.focused = pair.focused.and_then(|f| places.get(&f).copied());
            Some(kept)
        })
        .collect();
    // No groups and none before: none written, as before.
    let merged = merge(
        groups,
        &to_groups(shape.groups.as_deref().unwrap_or_default()),
        &local,
    );
    Shape {
        tabs,
        active,
        groups: if merged.is_empty() && shape.groups.is_none() {
            None
        } else {
            Some(to_records(&merged))
        },
        splits,
    }
}

// MARK: - a tab's part

impl Tab {
    /// Whether a tab is one every window lists: what the session keeps of
    /// an open tab, never a pin, a private tab, nor one of Search's own
    /// pages — Settings or History, called up in one window, is that
    /// window's (Browser.twinnable).
    pub fn twinnable(&self) -> bool {
        self.pin.borrow().is_none()
            && !self.shy
            && !self.is_blank()
            && !self.address().is_some_and(|a| a.starts_with("search://"))
    }
}

/// What a row of a window's tabs is, worked out against the twins.
struct TwinRow {
    row: Vec<TabRef>,
    gone: Vec<TabRef>,
    groups: Vec<TabGroup>,
    changed: bool,
    /// It holds tabs the twins don't have yet, to be said.
    fresh: bool,
}

// MARK: - a window's part

impl Browser {
    /// Whether this window lists the same open tabs as the others.
    pub fn mirrors(&self) -> bool {
        crate::prefs::with(|p| p.mirrors_tabs()) && !self.retired.get()
    }

    /// What makes a row's open tabs those tabs, in their order. A tab not
    /// yet one of the twins is given its id here.
    pub fn twin_defs(&self, row: &[TabRef]) -> Vec<TwinDef> {
        row.iter()
            .filter(|t| t.twinnable())
            .filter_map(|tab| {
                let url = tab.pending().or_else(|| tab.address())?;
                let id = tab
                    .twin_id
                    .borrow_mut()
                    .get_or_insert_with(crate::ids::uuid)
                    .clone();
                Some(TwinDef {
                    id,
                    url,
                    title: tab.title(),
                    name: tab.name.borrow().clone(),
                    group: tab.group_id.borrow().clone(),
                })
            })
            .collect()
    }

    /// This window's rows as they are, for the other windows: the space on
    /// screen and every space in memory. Not before the window has taken
    /// the twins in (join_twins): a new window's empty row would close
    /// every other window's tabs.
    pub fn publish_twins(&self) {
        if !self.mirrors() || !self.twins_joined.get() {
            return;
        }
        let space = self.space.borrow().clone();
        let tabs = self.tabs.borrow().clone();
        let groups = self.tab_groups.borrow().clone();
        set(&space, self.twin_defs(&tabs), &groups, Some(self));
        let parked: Vec<(String, Vec<TabRef>)> = self
            .parked
            .borrow()
            .iter()
            .map(|(s, (row, _))| (s.clone(), row.clone()))
            .collect();
        for (space, row) in parked {
            // A space in memory keeps its groups in its file: none given,
            // they stay as the twins have them (see set).
            set(&space, self.twin_defs(&row), &[], Some(self));
        }
    }

    /// Once this turn of the main loop is over, so that a change made in
    /// several steps is passed on once, whole.
    pub fn twins_soon(&self) {
        if !self.mirrors() || !self.twins_joined.get() || self.twins_due.replace(true) {
            return;
        }
        let me = self.me.borrow().clone();
        gtk::glib::idle_add_local_once(move || {
            if let Some(b) = me.upgrade() {
                b.twins_due.set(false);
                b.publish_twins();
            }
        });
    }

    /// The window takes the twins in: a turn after it is made, or as the
    /// switch comes on. Every row it holds follows them; then it says its
    /// own, which adds the tabs only it had.
    pub fn join_twins(self: &Rc<Self>) {
        if !self.mirrors() {
            return;
        }
        turned_on();
        self.twins_joined.set(true);
        STATE.with(|s| {
            let mut s = s.borrow_mut();
            s.windows.retain(|w| w.strong_count() > 0);
            if !s
                .windows
                .iter()
                .any(|w| std::ptr::eq(w.as_ptr(), Rc::as_ptr(self)))
            {
                s.windows.push(Rc::downgrade(self));
            }
        });
        let space = self.space.borrow().clone();
        self.twins_changed(&space);
        let parked: Vec<String> = self.parked.borrow().keys().cloned().collect();
        for space in parked {
            self.twins_changed(&space);
        }
        self.publish_twins();
    }

    /// The switch off: what this window has stays as it is.
    pub fn leave_twins(&self) {
        turned_off();
        self.forget_twins();
    }

    /// The window gone: no longer told, nor asked for its tabs.
    pub fn forget_twins(&self) {
        self.twins_joined.set(false);
        STATE.with(|s| {
            s.borrow_mut()
                .windows
                .retain(|w| w.strong_count() > 0 && !std::ptr::eq(w.as_ptr(), self));
        });
    }

    /// A row read from its file, as the twins have it (see apply).
    pub fn twinned(&self, shape: Shape, space: &str) -> Shape {
        if !self.mirrors() || !self.twins_joined.get() {
            return shape;
        }
        match row(space) {
            Some(defs) => apply(&shape, &defs, &groups(space), &known()),
            None => shape,
        }
    }

    /// The tabs on screen: the one in front, and its pair's.
    fn visible_tab_ids(&self) -> HashSet<String> {
        let Some(active) = self.active_id.borrow().clone() else {
            return HashSet::new();
        };
        let mut ids: HashSet<String> = self
            .splits
            .borrow()
            .iter()
            .find(|s| s.contains(&active))
            .map(|s| s.tabs.iter().cloned().collect())
            .unwrap_or_default();
        ids.insert(active);
        ids
    }

    /// Another window changed a space's open tabs: this window's row there
    /// follows, the one on screen or one in memory. A tab closed there is
    /// closed here, quietly — Ctrl+Shift+T is the other window's — and one
    /// opened there is here asleep, at its page.
    pub fn twins_changed(&self, space: &str) {
        let Some(defs) = (if self.mirrors() { row(space) } else { None }) else {
            return;
        };
        if *self.space.borrow() == space {
            let old = self.tabs.borrow().clone();
            let ours = self.tab_groups.borrow().clone();
            let done = self.twin_row(&old, space, &defs, &ours, &self.visible_tab_ids());
            if !done.changed {
                return;
            }
            for tab in &done.gone {
                self.let_go_of_twin(tab);
            }
            if ours != done.groups {
                *self.tab_groups.borrow_mut() = done.groups.clone();
            }
            *self.tabs.borrow_mut() = done.row.clone();
            let ids: HashSet<String> = done.row.iter().map(|t| t.id.clone()).collect();
            self.splits
                .borrow_mut()
                .retain(|s| s.tabs.iter().all(|t| ids.contains(t)));
            self.tell(Event::Tabs);
            let active = self.active_id.borrow().clone();
            if let Some(active) = active
                && !ids.contains(&active)
            {
                let at = old.iter().position(|t| t.id == active).unwrap_or(old.len());
                let stays = |t: &&TabRef| t.pin.borrow().is_none() && ids.contains(&t.id);
                let next = old
                    .get((at + 1).min(old.len())..)
                    .and_then(|rest| rest.iter().find(stays))
                    .or_else(|| old[..at.min(old.len())].iter().rev().find(stays))
                    .cloned();
                match next {
                    Some(next) => self.select(&next.id),
                    None => self.clear_active(),
                }
            }
            for tab in &done.gone {
                tab.discard();
            }
            let shape = self.shape();
            self.write_row(space, &shape, false);
            if done.fresh {
                self.twins_soon();
            }
        } else {
            let Some((row, active)) = self.parked.borrow().get(space).cloned() else {
                return;
            };
            let saved = self.read_row(space);
            let ours = to_groups(saved.groups.as_deref().unwrap_or_default());
            let done = self.twin_row(&row, space, &defs, &ours, &HashSet::new());
            if !done.changed {
                return;
            }
            let active = active
                .filter(|a| done.row.iter().any(|t| &t.id == a))
                .or_else(|| {
                    done.row
                        .iter()
                        .find(|t| t.pin.borrow().is_none())
                        .or(done.row.first())
                        .map(|t| t.id.clone())
                });
            for tab in &done.gone {
                tab.discard();
            }
            self.parked
                .borrow_mut()
                .insert(space.to_string(), (done.row.clone(), active.clone()));
            // Written as Browser.writeSession writes a space in memory: its
            // groups the ones worked out here, its pairs those that stay.
            let kept: Vec<&TabRef> = done
                .row
                .iter()
                .filter(|t| !t.is_blank() || t.pin.borrow().is_some())
                .collect();
            let old_kept: Vec<String> = row
                .iter()
                .filter(|t| !t.is_blank() || t.pin.borrow().is_some())
                .map(|t| t.id.clone())
                .collect();
            let place = |id: &str| kept.iter().position(|t| t.id == id);
            let splits = saved
                .splits
                .iter()
                .filter_map(|pair| {
                    let moved: Vec<usize> = pair
                        .tabs
                        .iter()
                        .filter_map(|&i| old_kept.get(i).and_then(|id| place(id)))
                        .collect();
                    (moved.len() == pair.tabs.len()).then(|| Split {
                        tabs: moved,
                        focused: pair
                            .focused
                            .and_then(|f| old_kept.get(f).and_then(|id| place(id))),
                        ..pair.clone()
                    })
                })
                .collect();
            let shape = Shape {
                tabs: kept.iter().map(|t| t.entry()).collect(),
                active: active
                    .and_then(|a| kept.iter().position(|t| t.id == a))
                    .map_or(-1, |i| i as i64),
                groups: (!done.groups.is_empty() || saved.groups.is_some())
                    .then(|| to_records(&done.groups)),
                splits,
            };
            self.write_row(space, &shape, false);
            if done.fresh {
                self.twins_soon();
            }
        }
    }

    /// A row of this window's tabs as the twins have it: its pins, then its
    /// open tabs in their order (see plan), each following its twin.
    fn twin_row(
        &self,
        row: &[TabRef],
        space: &str,
        defs: &[TwinDef],
        ours: &[TabGroup],
        visible: &HashSet<String>,
    ) -> TwinRow {
        let pinned: Vec<TabRef> = row
            .iter()
            .filter(|t| t.pin.borrow().is_some())
            .cloned()
            .collect();
        let loose: Vec<TabRef> = row
            .iter()
            .filter(|t| t.pin.borrow().is_none())
            .cloned()
            .collect();
        let current: Vec<Option<String>> = loose
            .iter()
            .map(|t| {
                if t.twinnable() {
                    t.twin_id.borrow().clone()
                } else {
                    None
                }
            })
            .collect();
        let ids: Vec<String> = defs.iter().map(|d| d.id.clone()).collect();
        let (order, gone) = plan(&current, &ids, &known());
        let mut by_id: HashMap<&str, &TwinDef> = HashMap::new();
        for d in defs {
            by_id.entry(d.id.as_str()).or_insert(d);
        }
        let mut out = pinned;
        let mut changed = !gone.is_empty();
        let mut fresh = false;
        let mut local = HashSet::new();
        for place in order {
            match place {
                Place::Kept(at) => {
                    let tab = &loose[at];
                    match current[at].as_deref().and_then(|id| by_id.get(id)) {
                        Some(def) => {
                            if follow(tab, def, visible) {
                                changed = true;
                            }
                        }
                        None => {
                            if tab.twinnable() {
                                fresh = true;
                            }
                            if let Some(group) = tab.group_id.borrow().clone() {
                                local.insert(group);
                            }
                        }
                    }
                    out.push(tab.clone());
                }
                Place::Made(at) => {
                    out.push(self.make_twin(&defs[at], space));
                    changed = true;
                }
            }
        }
        if out.len() != row.len() || out.iter().zip(row).any(|(a, b)| !Rc::ptr_eq(a, b)) {
            changed = true;
        }
        let groups = merge(&groups(space), ours, &local);
        if groups != ours {
            changed = true;
        }
        TwinRow {
            row: out,
            gone: gone.into_iter().map(|i| loose[i].clone()).collect(),
            groups,
            changed,
            fresh,
        }
    }

    /// This window's tab for a twin, made asleep at its page.
    fn make_twin(&self, def: &TwinDef, space: &str) -> TabRef {
        let tab = Tab::new(false, space);
        self.adopt_tab(&tab);
        tab.restore(&def.url, &def.title, def.name.clone());
        *tab.twin_id.borrow_mut() = Some(def.id.clone());
        *tab.group_id.borrow_mut() = def.group.clone();
        tab
    }

    /// A tab closed in another window, before it goes here: what hangs on
    /// it here goes first, as when it is closed here.
    fn let_go_of_twin(&self, tab: &TabRef) {
        crate::windows::settle_questions(&tab.id);
        self.drop_questions(Some(&tab.id));
        crate::client_certificates::drop_asks(&tab.id);
        self.leave_split(&tab.id);
    }

    /// Every other window's tab for a twin.
    fn twins_of(&self, id: &str) -> Vec<(BrowserRef, TabRef)> {
        let windows: Vec<BrowserRef> = STATE.with(|s| {
            s.borrow()
                .windows
                .iter()
                .filter_map(Weak::upgrade)
                .collect()
        });
        windows
            .into_iter()
            .filter(|b| {
                !std::ptr::eq(Rc::as_ptr(b), self) && b.profile == self.profile && !b.retired.get()
            })
            .flat_map(|b| {
                let mut all = b.tabs.borrow().clone();
                for (row, _) in b.parked.borrow().values() {
                    all.extend(row.iter().cloned());
                }
                all.into_iter()
                    .filter(|t| t.twin_id.borrow().as_deref() == Some(id))
                    .map(|t| (b.clone(), t))
                    .collect::<Vec<_>>()
            })
            .collect()
    }

    /// A tab asleep here, picked: when another window has looked at its
    /// page since — or has it on screen now — it wakes at that window's
    /// page, rather than where this window last left it (Browser.catchUp).
    pub fn catch_up(&self, tab: &TabRef) {
        if !self.mirrors() || !self.twins_joined.get() || !tab.asleep() {
            return;
        }
        let Some(id) = tab.twin_id.borrow().clone() else {
            return;
        };
        let mut best: Option<(TabRef, bool)> = None;
        for (browser, twin) in self.twins_of(&id) {
            let live = crate::windows::of(&browser).is_some()
                && browser.visible_tab_ids().contains(&twin.id);
            if !(live || twin.touched.get() > tab.touched.get()) || twin.address().is_none() {
                continue;
            }
            if let Some((chosen, chosen_live)) = &best
                && ((*chosen_live && !live)
                    || (*chosen_live == live && chosen.touched.get() >= twin.touched.get()))
            {
                continue;
            }
            best = Some((twin, live));
        }
        let Some((twin, _)) = best else { return };
        let Some(url) = twin.address() else { return };
        if tab.pending().as_deref() != Some(url.as_str()) {
            tab.restore(&url, &twin.title(), tab.name.borrow().clone());
        }
    }

    /// When a tab every window lists was last left, in any window: a tab
    /// left alone here and read in another isn't left alone (Closing.swift).
    pub fn last_left(&self, tab: &TabRef) -> f64 {
        let left = |t: &TabRef| t.touched.get().max(t.let_go.get().unwrap_or(f64::MIN));
        let here = left(tab);
        let Some(id) = tab.twin_id.borrow().clone().filter(|_| self.mirrors()) else {
            return here;
        };
        self.twins_of(&id)
            .iter()
            .fold(here, |at, (_, twin)| at.max(left(twin)))
    }

    /// Whether another window has this tab's twin on screen.
    pub fn twin_on_screen(&self, tab: &TabRef) -> bool {
        let Some(id) = tab.twin_id.borrow().clone().filter(|_| self.mirrors()) else {
            return false;
        };
        self.twins_of(&id)
            .iter()
            .any(|(b, t)| crate::windows::of(b).is_some() && b.visible_tab_ids().contains(&t.id))
    }

    /// Move to Window with every window listing the tab: it is there
    /// already, so that window goes to its own tab for it, in the same
    /// space, and this one keeps it. False for a tab the windows don't
    /// share, which moves as it always did (Browser.showTwin).
    pub fn show_twin(self: &Rc<Self>, tab: &TabRef, destination: &BrowserRef) -> bool {
        if !self.mirrors() || !self.twins_joined.get() || !tab.twinnable() || !destination.mirrors()
        {
            return false;
        }
        self.publish_twins();
        let Some(id) = tab.twin_id.borrow().clone() else {
            return false;
        };
        if !destination.twins_joined.get() {
            destination.join_twins();
        }
        let space = self.space.borrow().clone();
        if *destination.space.borrow() != space {
            destination.switch_space(&space);
        }
        destination.twins_changed(&space);
        let twin = destination
            .tabs
            .borrow()
            .iter()
            .find(|t| t.twin_id.borrow().as_deref() == Some(id.as_str()))
            .cloned();
        let Some(twin) = twin else { return false };
        destination.select(&twin.id);
        true
    }
}

/// This window's tab takes its twin's name, group and page. A page asleep
/// here goes to the twin's at once; one awake here, out of sight and not
/// playing, is let go and sleeps at the twin's page; one on screen, or
/// playing, is this window's own until it is left.
fn follow(tab: &TabRef, def: &TwinDef, visible: &HashSet<String>) -> bool {
    let mut changed = false;
    if *tab.name.borrow() != def.name {
        *tab.name.borrow_mut() = def.name.clone();
        changed = true;
    }
    if *tab.group_id.borrow() != def.group {
        *tab.group_id.borrow_mut() = def.group.clone();
        changed = true;
    }
    let here = tab.pending().or_else(|| tab.address());
    let name = tab.name.borrow().clone();
    if tab.built().is_none() {
        if here.as_deref() != Some(def.url.as_str()) {
            tab.restore(&def.url, &def.title, name);
            changed = true;
        } else if !def.title.is_empty() && tab.title() != def.title {
            // The same page, named since.
            tab.restore(&def.url, &def.title, name);
            changed = true;
        }
    } else if here.as_deref() != Some(def.url.as_str())
        && !visible.contains(&tab.id)
        && !tab.noisy.get()
    {
        tab.rest(None);
        tab.restore(&def.url, &def.title, name);
        changed = true;
    }
    changed
}

#[cfg(test)]
mod tests {
    //! TwinsTests.swift.
    use super::*;

    fn ids(v: &[&str]) -> Vec<String> {
        v.iter().map(|s| s.to_string()).collect()
    }
    fn some(v: &[Option<&str>]) -> Vec<Option<String>> {
        v.iter().map(|s| s.map(String::from)).collect()
    }
    fn set_of(v: &[&str]) -> HashSet<String> {
        v.iter().map(|s| s.to_string()).collect()
    }
    use Place::{Kept, Made};

    // MARK: - plan

    #[test]
    fn a_twin_new_to_the_window_is_made_in_its_place() {
        let (order, gone) = plan(
            &some(&[Some("a"), Some("c")]),
            &ids(&["a", "b", "c"]),
            &set_of(&["a", "b", "c"]),
        );
        assert_eq!(order, [Kept(0), Made(1), Kept(1)]);
        assert!(gone.is_empty());
    }

    #[test]
    fn a_twin_closed_elsewhere_goes() {
        let (order, gone) = plan(
            &some(&[Some("a"), Some("b"), Some("c")]),
            &ids(&["a", "c"]),
            &set_of(&["a", "b", "c"]),
        );
        assert_eq!(order, [Kept(0), Kept(2)]);
        assert_eq!(gone, [1]);
    }

    #[test]
    fn the_twins_order_wins() {
        let (order, _) = plan(
            &some(&[Some("a"), Some("b"), Some("c")]),
            &ids(&["c", "a", "b"]),
            &set_of(&["a", "b", "c"]),
        );
        assert_eq!(order, [Kept(2), Kept(0), Kept(1)]);
    }

    #[test]
    fn the_windows_own_tabs_stay_after_the_tab_they_followed() {
        // None: an empty or private tab; d: a tab no window has said yet.
        let (order, gone) = plan(
            &some(&[None, Some("a"), Some("d"), Some("b"), None]),
            &ids(&["b", "a"]),
            &set_of(&["a", "b"]),
        );
        assert_eq!(order, [Kept(0), Kept(3), Kept(4), Kept(1), Kept(2)]);
        assert!(gone.is_empty());
    }

    #[test]
    fn a_tab_never_said_is_not_taken_for_closed() {
        // Turned on with each window's tabs of its own: they come together.
        let (order, gone) = plan(
            &some(&[Some("c"), Some("d")]),
            &ids(&["a", "b"]),
            &set_of(&["a", "b"]),
        );
        assert_eq!(order, [Kept(0), Kept(1), Made(0), Made(1)]);
        assert!(gone.is_empty());
    }

    #[test]
    fn one_tab_for_each_twin() {
        let (order, gone) = plan(
            &some(&[Some("a"), Some("a")]),
            &ids(&["a"]),
            &set_of(&["a"]),
        );
        assert_eq!(order, [Kept(0)]);
        assert_eq!(gone, [1]);
    }

    // MARK: - groups

    fn group(id: &str, name: &str, collapsed: bool) -> TabGroup {
        TabGroup {
            id: id.into(),
            name: name.into(),
            collapsed,
            colour: None,
        }
    }

    #[test]
    fn groups_are_the_twins_folded_as_this_window_had_them() {
        let theirs = [group("g", "Work", false), group("h", "New", false)];
        let ours = [
            group("g", "Old name", true),
            group("own", "Mine", false),
            group("empty", "Empty", false),
        ];
        let merged = merge(&theirs, &ours, &set_of(&["own"]));
        let names: Vec<&str> = merged.iter().map(|g| g.name.as_str()).collect();
        assert_eq!(names, ["Work", "New", "Mine"]);
        let folded: Vec<bool> = merged.iter().map(|g| g.collapsed).collect();
        assert_eq!(folded, [true, false, false]);
    }

    fn def(id: &str, path: &str, name: Option<&str>, group: Option<&str>) -> TwinDef {
        TwinDef {
            id: id.into(),
            url: format!("https://{path}.example/"),
            title: path.to_uppercase(),
            name: name.map(String::from),
            group: group.map(String::from),
        }
    }

    #[test]
    fn a_group_not_given_stays_as_it_was() {
        let defs = [
            def("a", "a", None, Some("g")),
            def("b", "b", None, Some("h")),
        ];
        let before = [group("g", "Kept", true), group("x", "Gone", false)];
        let given = [group("h", "Given", true)];
        let shared = shared_groups(&defs, &given, &before);
        let names: Vec<&str> = shared.iter().map(|g| g.name.as_str()).collect();
        assert_eq!(names, ["Given", "Kept"]);
        assert!(shared.iter().all(|g| !g.collapsed));
    }

    // MARK: - a row read from its file

    fn entry(path: &str, twin: Option<&str>, pin: Option<&str>) -> Entry {
        Entry {
            url: format!("https://{path}.example/"),
            title: path.into(),
            pin: pin.map(String::from),
            twin_id: twin.map(String::from),
            ..Entry::default()
        }
    }

    #[test]
    fn a_row_from_its_file_takes_the_twins() {
        let shape = Shape {
            tabs: vec![
                entry("pin", None, Some("P")),
                entry("a", Some("a"), None),
                entry("b", Some("b"), None),
                entry("own", None, None),
            ],
            active: 2,
            ..Shape::default()
        };
        let out = apply(
            &shape,
            &[
                def("a", "moved", Some("Named"), None),
                def("c", "c", None, None),
            ],
            &[],
            &set_of(&["a", "b", "c"]),
        );
        let urls: Vec<&str> = out.tabs.iter().map(|e| e.url.as_str()).collect();
        assert_eq!(
            urls,
            [
                "https://pin.example/",
                "https://moved.example/",
                "https://own.example/",
                "https://c.example/"
            ]
        );
        assert_eq!(out.tabs[1].name.as_deref(), Some("Named"));
        assert_eq!(out.tabs[1].title, "MOVED");
        assert_eq!(out.tabs[3].twin_id.as_deref(), Some("c"));
        assert_eq!(out.tabs[0].pin.as_deref(), Some("P"));
        // b was in front and is gone: the tab after it is.
        assert_eq!(out.active, 2);
        assert!(out.groups.is_none());
    }

    #[test]
    fn a_pair_keeps_only_what_stays() {
        let pair = |tabs: Vec<usize>| Split {
            tabs,
            axis: "horizontal".into(),
            sizes: vec![0.5, 0.5],
            focused: None,
        };
        let shape = Shape {
            tabs: vec![
                entry("a", Some("a"), None),
                entry("b", Some("b"), None),
                entry("c", Some("c"), None),
            ],
            active: 0,
            splits: vec![pair(vec![1, 2]), pair(vec![0, 1])],
            ..Shape::default()
        };
        let out = apply(
            &shape,
            &[def("b", "b", None, None), def("c", "c", None, None)],
            &[],
            &set_of(&["a", "b", "c"]),
        );
        let splits: Vec<Vec<usize>> = out.splits.iter().map(|s| s.tabs.clone()).collect();
        assert_eq!(splits, [vec![0, 1]]);
        assert_eq!(out.active, 0);
    }

    #[test]
    fn a_row_takes_the_twins_groups() {
        let shape = Shape {
            tabs: vec![entry("a", Some("a"), None)],
            active: 0,
            ..Shape::default()
        };
        let out = apply(
            &shape,
            &[def("a", "a", None, Some("g"))],
            &[group("g", "Work", false)],
            &set_of(&["a"]),
        );
        assert_eq!(out.tabs[0].group_id.as_deref(), Some("g"));
        let names: Vec<String> = to_groups(out.groups.as_deref().unwrap_or_default())
            .into_iter()
            .map(|g| g.name)
            .collect();
        assert_eq!(names, ["Work"]);
    }

    // MARK: - the session file

    #[test]
    fn off_the_file_is_what_it_was() {
        let plain = serde_json::to_string(&entry("a", None, None)).unwrap();
        assert!(!plain.contains("twinID"));
        let twinned = serde_json::to_string(&entry("a", Some("a"), None)).unwrap();
        let back: Entry = serde_json::from_str(&twinned).unwrap();
        assert_eq!(back.twin_id.as_deref(), Some("a"));
        let back: Entry = serde_json::from_str(&plain).unwrap();
        assert!(back.twin_id.is_none());
    }

    #[test]
    fn off_by_default() {
        crate::move_picked::tests::on_webkit(|| {
            let saved = crate::store::settings().object("tabs.mirror");
            crate::store::settings().remove("tabs.mirror");
            assert!(!crate::prefs::with(|p| p.mirrors_tabs()));
            if let Some(saved) = saved.and_then(|v| v.as_bool()) {
                crate::store::settings().set("tabs.mirror", saved);
            }
        });
    }

    // MARK: - two windows

    fn open(b: &BrowserRef, path: &str) -> TabRef {
        b.open(Some(&format!("https://{path}.example/")), true)
    }

    fn paths(b: &BrowserRef) -> HashSet<String> {
        b.tabs
            .borrow()
            .iter()
            .filter_map(|t| t.address())
            .filter_map(|a| url::Url::parse(&a).ok()?.host_str().map(String::from))
            .map(|h| h.split('.').next().unwrap_or_default().to_string())
            .collect()
    }

    #[test]
    fn two_windows_list_the_same_tabs() {
        crate::move_picked::tests::on_webkit(|| {
            let was = crate::prefs::with(|p| p.mirrors_tabs());
            crate::prefs::with(|p| p.set_mirrors_tabs(false));
            let space = "test-twins-two";
            crate::session::erase(space);
            let one = Browser::new(space);
            let two = Browser::new(space);
            two.uses_files.set(false);
            open(&one, "a");
            open(&two, "b");
            assert!(!paths(&one).contains("b"), "off: each window's own");

            // On: they come together, nothing lost.
            crate::prefs::with(|p| p.set_mirrors_tabs(true));
            one.join_twins();
            two.join_twins();
            one.publish_twins();
            assert_eq!(paths(&one), set_of(&["a", "b"]));
            assert_eq!(paths(&two), set_of(&["a", "b"]));

            // Opened in one, it is in the other, asleep.
            open(&one, "c");
            one.publish_twins();
            let c = two
                .tabs
                .borrow()
                .iter()
                .find(|t| t.address().is_some_and(|a| a.contains("c.example")))
                .cloned();
            assert!(c.as_ref().is_some_and(|c| c.asleep()));

            // Named in the other, so in the first.
            if let Some(c) = &c {
                *c.name.borrow_mut() = Some("Kept".into());
            }
            two.publish_twins();
            let named = one
                .tabs
                .borrow()
                .iter()
                .find(|t| t.address().is_some_and(|a| a.contains("c.example")))
                .and_then(|t| t.name.borrow().clone());
            assert_eq!(named.as_deref(), Some("Kept"));

            // Closed in one, gone from both.
            let b = one
                .tabs
                .borrow()
                .iter()
                .find(|t| t.address().is_some_and(|a| a.contains("b.example")))
                .cloned();
            if let Some(b) = b {
                one.close(&b.id);
            }
            one.publish_twins();
            assert!(!paths(&two).contains("b"));

            // A window gone leaves the other's tabs.
            two.leave_twins();
            two.retired.set(true);
            one.publish_twins();
            assert_eq!(paths(&one), set_of(&["a", "c"]));

            one.leave_twins();
            crate::prefs::with(|p| p.set_mirrors_tabs(was));
            crate::session::erase(space);
        });
    }

    /// Move to Window with Same tabs in every window: the other window goes
    /// to its own tab for it, and this one keeps it (Browser.showTwin).
    #[test]
    fn move_to_window_shows_the_twin_and_keeps_the_tab() {
        crate::move_picked::tests::on_webkit(|| {
            let was = crate::prefs::with(|p| p.mirrors_tabs());
            crate::prefs::with(|p| p.set_mirrors_tabs(true));
            let space = "test-twins-move";
            crate::session::erase(space);
            let here = Browser::new(space);
            let there = Browser::new(space);
            there.uses_files.set(false);
            here.join_twins();
            there.join_twins();
            let tab = open(&here, "moved");
            open(&here, "stays");
            here.publish_twins();
            assert!(here.move_to_window(&tab, Some(&there)));
            assert!(here.tab(&tab.id).is_some(), "this window keeps it");
            let front = there.active().and_then(|t| t.address());
            assert_eq!(front.as_deref(), Some("https://moved.example/"));
            here.leave_twins();
            there.leave_twins();
            crate::prefs::with(|p| p.set_mirrors_tabs(was));
            crate::session::erase(space);
        });
    }
}
