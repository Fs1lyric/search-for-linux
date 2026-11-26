//! Port of MovePicked.swift: several tabs picked in the column (Ctrl- or
//! Shift-click, see Browser.extend_tab_selection) go into a pin folder or a
//! tab group together, by a drag or by the tab menu, in the order the column
//! shows them. One move of them is one step back: Ctrl+Z right after the
//! move puts every one of them back where it was, folders and groups as
//! they were. movePins is in browser_pin_folders.rs, run through undoable_move.

use crate::browser::{Browser, Event};
use crate::pin_folders::PinFolder;
use crate::tab::TabRef;
use crate::tab_group::TabGroup;
use std::cell::{Cell, RefCell};
use std::collections::HashMap;

/// What the row was just before a move.
#[derive(Clone)]
pub struct MoveUndo {
    browser: *const Browser,
    space: String,
    row: Vec<String>,
    group_of: HashMap<String, Option<String>>,
    folder_of: HashMap<String, Option<String>>,
    groups: Vec<TabGroup>,
    folders: Vec<PinFolder>,
    /// The row as the move left it: undone only while nothing has changed since.
    scene: Vec<String>,
}

thread_local! {
    /// The last move, while it is the last thing done: any key but Ctrl+Z,
    /// a click or a close forgets it (forget_move).
    static LAST_MOVE: RefCell<Option<MoveUndo>> = const { RefCell::new(None) };
    static MOVING: Cell<bool> = const { Cell::new(false) };
}

/// Forgets the last move, as a click, a key or a close does.
pub fn forget_move() {
    LAST_MOVE.with(|m| *m.borrow_mut() = None);
}

impl Browser {
    /// The row as compared for undo: order, groups and folders.
    fn move_scene(&self) -> Vec<String> {
        let mut out = vec![self.space.borrow().clone()];
        for t in self.tabs.borrow().iter() {
            out.push(format!(
                "{}/{}/{}",
                t.id,
                t.group_id.borrow().clone().unwrap_or_default(),
                t.pin_folder.borrow().clone().unwrap_or_default()
            ));
        }
        for g in self.tab_groups.borrow().iter() {
            out.push(format!("{}/{}", g.id, g.collapsed));
        }
        for f in self.pin_folders() {
            out.push(format!("{}/{}", f.id, f.parent.clone().unwrap_or_default()));
        }
        out
    }

    /// `change`, kept as one step for undo when it moved anything. A move
    /// made inside another is part of that one.
    pub fn undoable_move(&self, change: impl FnOnce()) {
        if MOVING.with(Cell::get) {
            return change();
        }
        let tabs = self.tabs.borrow().clone();
        let mut before = MoveUndo {
            browser: self as *const Browser,
            space: self.space.borrow().clone(),
            row: tabs.iter().map(|t| t.id.clone()).collect(),
            group_of: tabs
                .iter()
                .map(|t| (t.id.clone(), t.group_id.borrow().clone()))
                .collect(),
            folder_of: tabs
                .iter()
                .map(|t| (t.id.clone(), t.pin_folder.borrow().clone()))
                .collect(),
            groups: self.tab_groups.borrow().clone(),
            folders: self.pin_folders(),
            scene: vec![],
        };
        let was = self.move_scene();
        MOVING.with(|m| m.set(true));
        change();
        MOVING.with(|m| m.set(false));
        let now = self.move_scene();
        if now == was {
            return;
        }
        before.scene = now;
        LAST_MOVE.with(|m| *m.borrow_mut() = Some(before));
    }

    pub fn can_undo_move(&self) -> bool {
        LAST_MOVE.with(|m| {
            m.borrow().as_ref().is_some_and(|last| {
                std::ptr::eq(last.browser, self)
                    && last.space == *self.space.borrow()
                    && last.scene == self.move_scene()
            })
        })
    }

    /// Ctrl+Z, just after a move: every tab it moved back where it was.
    pub fn undo_move(&self) {
        if !self.can_undo_move() {
            return;
        }
        let Some(last) = LAST_MOVE.with(|m| m.borrow_mut().take()) else {
            return;
        };
        if last.folders != self.pin_folders() {
            crate::pin_folders::set(&self.space.borrow(), &last.folders);
        }
        *self.tab_groups.borrow_mut() = last.groups.clone();
        for tab in self.tabs.borrow().iter() {
            if let Some(g) = last.group_of.get(&tab.id) {
                *tab.group_id.borrow_mut() = g.clone();
            }
            if let Some(f) = last.folder_of.get(&tab.id) {
                *tab.pin_folder.borrow_mut() = f.clone();
            }
        }
        let place: HashMap<&str, usize> = last
            .row
            .iter()
            .enumerate()
            .map(|(i, id)| (id.as_str(), i))
            .collect();
        // A tab opened since the move (none while it can be undone) keeps
        // its place at the end.
        let mut row: Vec<(usize, TabRef)> = self
            .tabs
            .borrow()
            .iter()
            .enumerate()
            .map(|(i, t)| {
                (
                    place
                        .get(t.id.as_str())
                        .copied()
                        .unwrap_or(last.row.len() + i),
                    t.clone(),
                )
            })
            .collect();
        row.sort_by_key(|(k, _)| *k);
        *self.tabs.borrow_mut() = row.into_iter().map(|(_, t)| t).collect();
        self.arrange_pin_folders();
        self.tell(Event::Tabs);
        self.save_now();
    }

    /// Tabs into a group (None: out of their groups) together, as the tab
    /// menu's Move to Group does: each keeps its place among the others.
    pub fn move_many_to_group(&self, several: &[TabRef], id: Option<&str>) {
        self.undoable_move(|| {
            for t in several {
                self.move_to_group(t, id);
            }
        });
    }

    /// The tab menu's Move to Group › New Group: a group holding these, in
    /// their order, named for its editing.
    pub fn add_tab_group_containing(&self, several: &[TabRef]) -> Option<String> {
        let first = several.first()?;
        let mut made = None;
        self.undoable_move(|| {
            let id = self.add_tab_group(first);
            for t in &several[1..] {
                self.move_to_group(t, Some(&id));
            }
            made = Some(id);
        });
        made
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use crate::browser::Browser;
    use crate::browser_tab_groups::Held;
    use crate::tab::TabRef;
    use crate::tab_groups::GroupDropTarget;

    /// WebKit ties its main run loop to the first thread that touches it,
    /// and a page made on any other thread waits on that loop forever. So
    /// every test that makes tabs runs on one long-lived thread, one at a
    /// time, its panic handed back to the test's own thread. Run them under
    /// tools/headless.sh, so GTK has a display to set up on.
    pub(crate) fn on_webkit(test: impl FnOnce() + Send + 'static) {
        type Job = (
            Box<dyn FnOnce() + Send>,
            std::sync::mpsc::Sender<std::thread::Result<()>>,
        );
        static JOBS: std::sync::OnceLock<std::sync::Mutex<std::sync::mpsc::Sender<Job>>> =
            std::sync::OnceLock::new();
        let jobs = JOBS.get_or_init(|| {
            let (tx, rx) = std::sync::mpsc::channel::<Job>();
            std::thread::Builder::new()
                .name("webkit-tests".into())
                .spawn(move || {
                    // A test that brings a tab to the front builds its page,
                    // a GTK widget: GTK set up here, the thread it lives on.
                    let _ = gtk::init();
                    for (job, done) in rx {
                        let _ = done.send(std::panic::catch_unwind(
                            std::panic::AssertUnwindSafe(job),
                        ));
                    }
                })
                .expect("webkit test thread");
            std::sync::Mutex::new(tx)
        });
        let (done, result) = std::sync::mpsc::channel();
        jobs.lock()
            .unwrap_or_else(|e| e.into_inner())
            .send((Box::new(test), done))
            .expect("webkit test thread alive");
        if let Err(panic) = result.recv().expect("webkit test finished") {
            std::panic::resume_unwind(panic);
        }
    }

    const CTRL: Held = Held {
        command: true,
        shift: false,
    };

    fn browser() -> (crate::browser::BrowserRef, Vec<TabRef>) {
        let b = Browser::new("test-move-picked");
        for word in ["one", "two", "three", "four", "five", "six", "seven"] {
            let t = crate::tab::Tab::new(false, "test-move-picked");
            t.restore(&format!("about:blank#{word}"), word, None);
            b.tabs.borrow_mut().push(t);
        }
        let t = b.tabs.borrow().clone();
        (b, t)
    }

    fn ids(t: &[TabRef]) -> Vec<String> {
        t.iter().map(|t| t.id.clone()).collect()
    }

    /// Seven tabs, the first in a group "Work", the fourth in front, and
    /// five picked around it: two, three, five, six, seven.
    fn set_up_picked() -> (crate::browser::BrowserRef, Vec<TabRef>, String, Vec<TabRef>) {
        let (b, t) = browser();
        let work = b.add_tab_group(&t[0]);
        *b.editing_group.borrow_mut() = None;
        b.set_active_for_test(&t[3].id);
        let five = vec![
            t[1].clone(),
            t[2].clone(),
            t[4].clone(),
            t[5].clone(),
            t[6].clone(),
        ];
        for tab in &five {
            b.extend_tab_selection(tab, CTRL);
        }
        // The first Ctrl-click picked the tab in front too: let it go.
        b.extend_tab_selection(&t[3], CTRL);
        assert_eq!(ids(&b.picked_tabs()), ids(&five));
        (b, t, work, five)
    }

    fn state(b: &Browser) -> Vec<String> {
        let mut s: Vec<String> = b
            .tabs
            .borrow()
            .iter()
            .map(|t| {
                format!(
                    "{}/{}",
                    t.id,
                    t.group_id.borrow().clone().unwrap_or_default()
                )
            })
            .collect();
        s.extend(b.tab_groups.borrow().iter().map(|g| g.id.clone()));
        s
    }

    #[test]
    fn the_menu_moves_them_all_in_order_and_one_undo_brings_them_back() {
        on_webkit(|| {
            super::forget_move();
            let (b, t, work, five) = set_up_picked();
            let before = state(&b);
            b.move_many_to_group(&b.picked_tabs(), Some(&work));
            let mut want = vec![t[0].clone()];
            want.extend(five);
            assert_eq!(
                ids(&b.tabs_in(Some(&work))),
                ids(&want),
                "after Work's own, in their order"
            );
            assert!(b.can_undo_move());
            b.undo_move();
            assert_eq!(state(&b), before, "every one back, in one step");
            assert!(!b.can_undo_move(), "nothing more to undo");
        });
    }

    #[test]
    fn a_drag_of_one_takes_the_picked_with_it() {
        on_webkit(|| {
            super::forget_move();
            let (b, t, work, five) = set_up_picked();
            let before = state(&b);
            b.move_to_target(
                &t[5],
                &GroupDropTarget {
                    group: work.clone(),
                    member: Some(t[0].id.clone()),
                    after: false,
                },
                false,
            );
            let mut want = five;
            want.push(t[0].clone());
            assert_eq!(
                ids(&b.tabs_in(Some(&work))),
                ids(&want),
                "before Work's tab, in their order"
            );
            b.undo_move();
            assert_eq!(state(&b), before);
        });
    }

    #[test]
    fn new_group_holds_them_in_order_and_undo_takes_it_away() {
        on_webkit(|| {
            super::forget_move();
            let (b, _, work, five) = set_up_picked();
            let before = state(&b);
            let fresh = b
                .add_tab_group_containing(&b.picked_tabs())
                .expect("a group");
            assert_eq!(ids(&b.tabs_in(Some(&fresh))), ids(&five));
            let groups: Vec<String> = b.tab_groups.borrow().iter().map(|g| g.id.clone()).collect();
            assert_eq!(groups, vec![work, fresh]);
            b.undo_move();
            assert_eq!(state(&b), before, "the new group goes, the five back");
        });
    }

    #[test]
    fn a_change_since_the_move_keeps_it_from_being_undone() {
        on_webkit(|| {
            super::forget_move();
            let (b, t, work, _) = set_up_picked();
            b.move_many_to_group(&b.picked_tabs(), Some(&work));
            b.move_to_group(&t[3], Some(&work));
            assert!(!b.can_undo_move(), "the row isn't as the move left it");
            let after = state(&b);
            b.undo_move();
            assert_eq!(state(&b), after, "nothing undone");
        });
    }

    #[test]
    fn one_tab_not_picked_moves_alone() {
        on_webkit(|| {
            super::forget_move();
            let (b, t) = browser();
            let work = b.add_tab_group(&t[0]);
            b.set_active_for_test(&t[2].id);
            b.move_to_target(&t[4], &GroupDropTarget::group(&work), false);
            assert_eq!(
                ids(&b.tabs_in(Some(&work))),
                ids(&[t[0].clone(), t[4].clone()])
            );
            assert_eq!(b.group_of(&t[3]), None);
        });
    }

    // TabSelectionTests.testCommandTogglesAndShiftSelectsVisibleRange
    #[test]
    fn command_toggles_and_shift_selects_visible_range() {
        on_webkit(|| {
            let b = Browser::new("test-selection");
            for word in ["one", "two", "three", "four"] {
                let t = crate::tab::Tab::new(false, "test-selection");
                t.restore(&format!("https://{word}.example/"), word, None);
                b.tabs.borrow_mut().push(t);
            }
            let tabs = b.shown_tabs();
            assert_eq!(tabs.len(), 4);
            b.set_active_for_test(&tabs[3].id);
            b.extend_tab_selection(&tabs[0], CTRL);
            b.extend_tab_selection(&tabs[2], CTRL);
            let sel = |v: &[usize]| -> std::collections::HashSet<String> {
                v.iter().map(|i| tabs[*i].id.clone()).collect()
            };
            assert_eq!(*b.selected.borrow(), sel(&[0, 2, 3]));
            assert_eq!(
                b.selected_tab_links(),
                [
                    "https://one.example/",
                    "https://three.example/",
                    "https://four.example/"
                ]
            );
            let shift = Held {
                command: false,
                shift: true,
            };
            b.extend_tab_selection(&tabs[1], shift);
            assert_eq!(*b.selected.borrow(), sel(&[1, 2]));
            b.extend_tab_selection(&tabs[2], CTRL);
            assert_eq!(*b.selected.borrow(), sel(&[1]));
            b.clear_tab_selection();
            assert!(b.selected.borrow().is_empty());
        });
    }
}
