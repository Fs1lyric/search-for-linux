//! Port of BrowserPinFolders.swift: folders among the pinned rows, as the
//! column and the menus use them (see pin_folders.rs for what they are and
//! where they are kept). Only rows of this space's own go in one; the row's
//! order on disk is the order drawn.
//!
//! With it, Browser.setListed (a square made a row, a row a square),
//! Browser.tiered and MovePicked.movePins.

use crate::browser::{Browser, Event};
use crate::pin_folders::{self, Line, PinFolder};
use crate::tab::TabRef;
use std::collections::HashMap;

/// One line of the pinned rows as the column draws it.
pub enum PinRowLine {
    Folder(PinFolder, usize),
    Pin(TabRef, usize),
    Item(pin_folders::FeedItem, String, usize),
}

/// Settings › Spaces & Pins › Pinned rows, with the column showing.
pub fn shows_pin_rows() -> bool {
    crate::prefs::with(|p| p.lists_pins() && p.sidebar())
}

/// Whether the pinned rows are drawn in their folders.
pub fn shows_pin_folders() -> bool {
    crate::prefs::with(|p| p.pin_folders()) && shows_pin_rows()
}

/// The squares, then the rows (Browser.tiered).
pub fn tiered(pins: Vec<TabRef>) -> Vec<TabRef> {
    let (rows, squares): (Vec<TabRef>, Vec<TabRef>) =
        pins.into_iter().partition(|t| t.listed.get() == Some(true));
    squares.into_iter().chain(rows).collect()
}

/// A row's pins with the rows in the order their folders draw them: the
/// squares as they are, the rows every space shows first, then this space's
/// own in folder order, then the rest.
pub fn arranged_pins(row: &[TabRef], folders: &[PinFolder]) -> Vec<TabRef> {
    let pinned: Vec<&TabRef> = row
        .iter()
        .filter(|t| t.pin.borrow().is_some() && !t.shy)
        .collect();
    let loose = row.iter().filter(|t| t.pin.borrow().is_none() || t.shy);
    let rows: Vec<&TabRef> = pinned
        .iter()
        .copied()
        .filter(|t| t.listed.get() == Some(true))
        .collect();
    let own: Vec<&TabRef> = rows
        .iter()
        .copied()
        .filter(|t| !t.everywhere.get())
        .collect();
    let by_id: HashMap<&str, &TabRef> = own.iter().map(|t| (t.id.as_str(), *t)).collect();
    let pairs: Vec<(String, Option<String>)> = own
        .iter()
        .map(|t| (t.id.clone(), t.pin_folder.borrow().clone()))
        .collect();
    let ordered = pin_folders::ordered_ids(&pairs, folders)
        .into_iter()
        .filter_map(|id| by_id.get(id.as_str()).map(|t| (*t).clone()));
    pinned
        .iter()
        .filter(|t| t.listed.get() != Some(true))
        .map(|t| (*t).clone())
        .chain(
            rows.iter()
                .filter(|t| t.everywhere.get())
                .map(|t| (*t).clone()),
        )
        .chain(ordered)
        .chain(loose.cloned())
        .collect()
}

impl Browser {
    /// The pinned rows, while they show.
    pub fn listed_pins(&self) -> Vec<TabRef> {
        if !shows_pin_rows() {
            return vec![];
        }
        self.tabs
            .borrow()
            .iter()
            .filter(|t| t.pin.borrow().is_some() && t.listed.get() == Some(true))
            .cloned()
            .collect()
    }

    /// This space's pin folders.
    pub fn pin_folders(&self) -> Vec<PinFolder> {
        pin_folders::folders(&self.space.borrow())
    }

    /// The pinned rows as drawn, folders and all. `showing`: the tab in
    /// front, drawn even inside a folded folder.
    pub fn pin_row_lines(&self) -> Vec<PinRowLine> {
        let rows = self.listed_pins();
        let folders = if shows_pin_folders() {
            self.pin_folders()
        } else {
            vec![]
        };
        let by_id: HashMap<String, TabRef> =
            rows.iter().map(|t| (t.id.clone(), t.clone())).collect();
        let pairs: Vec<(String, Option<String>)> = rows
            .iter()
            .map(|t| {
                (
                    t.id.clone(),
                    if t.everywhere.get() {
                        None
                    } else {
                        t.pin_folder.borrow().clone()
                    },
                )
            })
            .collect();
        let active = self.active().map(|t| t.id.clone());
        pin_folders::lines(&pairs, &folders, active.as_deref())
            .into_iter()
            .filter_map(|l| match l {
                Line::Folder(f, d) => Some(PinRowLine::Folder(f, d)),
                Line::Pin(id, d) => by_id.get(&id).map(|t| PinRowLine::Pin(t.clone(), d)),
                Line::Item(i, f, d) => Some(PinRowLine::Item(i, f, d)),
            })
            .collect()
    }

    /// The row put in folder order, when it isn't.
    pub fn arrange_pin_folders(&self) {
        if !crate::prefs::with(|p| p.pin_folders()) {
            return;
        }
        let row = arranged_pins(&self.tabs.borrow(), &self.pin_folders());
        *self.tabs.borrow_mut() = row;
    }

    fn save_pin_folders(&self, folders: &[PinFolder]) {
        pin_folders::set(&self.space.borrow(), folders);
        self.tell(Event::Tabs);
    }

    /// Whether a pin can go in a folder: a row of this space's own.
    pub fn takes_folder(&self, tab: &TabRef) -> bool {
        tab.pin.borrow().is_some()
            && tab.listed.get() == Some(true)
            && !tab.everywhere.get()
            && !tab.shy
    }

    /// A square made a row, or a row a square: it keeps its letter, its page
    /// and its home, and moves to the nearer end of its new kind (the top of
    /// the rows, or the end of the squares).
    pub fn set_listed(&self, id: &str, listed: bool) {
        let Some(tab) = self.tab(id) else { return };
        // A split pinned whole stays rows (see pin).
        if tab.pin.borrow().is_none()
            || (tab.listed.get() == Some(true)) == listed
            || self.pinned_pair(&tab).is_some()
        {
            return;
        }
        tab.listed.set(listed.then_some(true));
        // A square is in no folder.
        if !listed {
            *tab.pin_folder.borrow_mut() = None;
        }
        {
            let mut tabs = self.tabs.borrow_mut();
            if let Some(i) = tabs.iter().position(|t| t.id == id) {
                let t = tabs.remove(i);
                let squares = tabs
                    .iter()
                    .filter(|x| x.pin.borrow().is_some() && x.listed.get() != Some(true))
                    .count();
                tabs.insert(squares, t);
            }
        }
        self.tell(Event::Tabs);
        self.save_now();
    }

    /// New Folder: inside `parent`, or beside `tab` in the folder it is in,
    /// holding it. Nil when no folder may be made there.
    pub fn new_pin_folder(
        &self,
        name: &str,
        parent: Option<&str>,
        holding: Option<&TabRef>,
    ) -> Option<String> {
        let mut folders = self.pin_folders();
        if let Some(t) = holding
            && !self.takes_folder(t)
        {
            return None;
        }
        let asked = parent.is_some();
        let mut parent: Option<String> = parent
            .map(String::from)
            .or_else(|| holding.and_then(|t| t.pin_folder.borrow().clone()));
        if parent
            .as_ref()
            .is_some_and(|p| !folders.iter().any(|f| &f.id == p))
        {
            parent = None;
        }
        // Beside a pin in the deepest folder there is: one level up.
        if let Some(at) = parent.clone()
            && !pin_folders::can_make(Some(&at), &folders)
        {
            if asked {
                return None;
            }
            parent = folders
                .iter()
                .find(|f| f.id == at)
                .and_then(|f| f.parent.clone());
        }
        if !pin_folders::can_make(parent.as_deref(), &folders) {
            return None;
        }
        let trimmed = name.trim();
        let made = PinFolder::new(
            &crate::ids::uuid(),
            if trimmed.is_empty() {
                "New Folder"
            } else {
                trimmed
            },
            parent.as_deref(),
        );
        let id = made.id.clone();
        folders.push(made);
        self.save_pin_folders(&folders);
        match holding {
            Some(t) => self.move_pins(std::slice::from_ref(t), Some(&id), None, false),
            None => {
                self.arrange_pin_folders();
                self.save_now();
            }
        }
        Some(id)
    }

    pub fn rename_pin_folder(&self, id: &str, name: &str) {
        let trimmed = name.trim();
        let mut folders = self.pin_folders();
        let Some(f) = folders.iter_mut().find(|f| f.id == id) else {
            return;
        };
        if trimmed.is_empty() {
            return;
        }
        f.name = trimmed.chars().take(200).collect();
        self.save_pin_folders(&folders);
    }

    /// Folded or opened.
    pub fn set_pin_folder_folded(&self, id: &str, folded: bool) {
        let mut folders = self.pin_folders();
        let Some(f) = folders.iter_mut().find(|f| f.id == id) else {
            return;
        };
        if f.collapsed == folded {
            return;
        }
        f.collapsed = folded;
        self.save_pin_folders(&folders);
    }

    pub fn toggle_pin_folder(&self, id: &str) {
        let Some(f) = self.pin_folders().into_iter().find(|f| f.id == id) else {
            return;
        };
        self.set_pin_folder_folded(id, !f.collapsed);
    }

    /// Delete Folder: what it held, folders and pins, goes up into the
    /// folder that held it. No pin is closed.
    pub fn delete_pin_folder(&self, id: &str) {
        let folders = self.pin_folders();
        let Some(gone) = folders.iter().find(|f| f.id == id).cloned() else {
            return;
        };
        let (kept, _) = pin_folders::removing(id, &folders, &[]);
        pin_folders::set(&self.space.borrow(), &kept);
        crate::live_folders::forget(id);
        for t in self.tabs.borrow().iter() {
            if t.pin_folder.borrow().as_deref() == Some(id) {
                *t.pin_folder.borrow_mut() = gone.parent.clone();
            }
        }
        self.arrange_pin_folders();
        self.tell(Event::Tabs);
        self.save_now();
    }

    /// A folder into another (nil: the top), if it fits there.
    pub fn move_pin_folder(&self, id: &str, parent: Option<&str>) {
        let mut folders = self.pin_folders();
        let Some(i) = folders.iter().position(|f| f.id == id) else {
            return;
        };
        if folders[i].parent.as_deref() == parent || !pin_folders::can_move(id, parent, &folders) {
            return;
        }
        folders[i].parent = parent.map(String::from);
        self.save_pin_folders(&folders);
        self.arrange_pin_folders();
        self.save_now();
    }

    /// Pinned rows into a folder (nil: the top), beside `anchor`, or at the
    /// end of that folder's pins (MovePicked.movePins).
    pub fn move_pins(
        &self,
        pins: &[TabRef],
        folder: Option<&str>,
        anchor: Option<&str>,
        after: bool,
    ) {
        let ids: Vec<&str> = pins.iter().map(|t| t.id.as_str()).collect();
        let moving: Vec<TabRef> = self
            .tabs
            .borrow()
            .iter()
            .filter(|t| ids.contains(&t.id.as_str()) && self.takes_folder(t))
            .cloned()
            .collect();
        if moving.is_empty() {
            return;
        }
        self.undoable_move(|| self.carry_pins(&moving, folder, anchor, after));
    }

    fn carry_pins(
        &self,
        moving: &[TabRef],
        folder: Option<&str>,
        anchor: Option<&str>,
        after: bool,
    ) {
        // Never into a live folder: what it holds is its feed's.
        let folders = self.pin_folders();
        let folder = folder
            .filter(|id| folders.iter().any(|f| f.id == *id && !f.is_live()))
            .map(String::from);
        for t in moving {
            *t.pin_folder.borrow_mut() = folder.clone();
        }
        let carried: Vec<&str> = moving.iter().map(|t| t.id.as_str()).collect();
        let mut row: Vec<TabRef> = self
            .tabs
            .borrow()
            .iter()
            .filter(|t| !carried.contains(&t.id.as_str()))
            .cloned()
            .collect();
        match anchor.and_then(|a| row.iter().position(|t| t.id == a)) {
            Some(at) => {
                let at = if after { at + 1 } else { at };
                row.splice(at..at, moving.iter().cloned());
            }
            None => {
                let end = row
                    .iter()
                    .rposition(|t| {
                        t.pin.borrow().is_some() && t.listed.get() == Some(true) && !t.shy
                    })
                    .map(|i| i + 1)
                    .or_else(|| row.iter().position(|t| t.pin.borrow().is_none() || t.shy))
                    .unwrap_or(row.len());
                row.splice(end..end, moving.iter().cloned());
            }
        }
        *self.tabs.borrow_mut() = row;
        self.arrange_pin_folders();
        self.tell(Event::Tabs);
        self.save_now();
    }
}
