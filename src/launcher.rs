//! Port of Launcher.swift: the address field from any app (Settings ›
//! Keyboard & Mouse › From any app). A key of your own raises it over
//! whichever app is in front. What is typed there is answered as ⌘L answers
//! it (bookmarks, where you have been, the pages already open) and Return
//! opens it in Search's window, or goes to the tab that has it, and brings
//! Search forward. Escape, Ctrl+W or the key again puts it away.
//!
//! Its own field and list, not a window's: one shared with the window showed
//! every key typed here in that window too. What answers what is typed is
//! the window's own (omnibox::place_offers).
//!
//! Nothing is asked of a search engine while typing.
//!
//! Linux: Carbon's RegisterEventHotKey has no equivalent, so the key is
//! asked of the desktop's own GlobalShortcuts portal (hot_key.rs), which
//! KDE and GNOME answer. Where no portal does, `search-for-linux --launcher`
//! raises the field and the key is bound in the desktop's own config
//! (Hyprland: `bind = SHIFT, space, exec, search-for-linux --launcher`).
//! The panel is a window titled "Search Launcher", for a window rule to
//! float it.

use crate::browser::BrowserRef;
use crate::history::{Kind, Suggestion};
use gtk::prelude::*;
use std::cell::{Cell, RefCell};
use std::rc::Rc;

/// What Settings offers in one click: Spotlight's key, with ⇧.
pub const SUGGESTED: &str = "Shift+Space";

pub struct Launcher {
    panel: gtk::Window,
    entry: gtk::Entry,
    list: gtk::ListBox,
    card: gtk::Box,
    target: RefCell<Option<BrowserRef>>,
    offers: RefCell<Vec<Suggestion>>,
    picked: Cell<i32>,
    /// What was typed when the field was put away without going anywhere,
    /// for the next time, as ⌘T keeps its words.
    draft: RefCell<String>,
    up: Cell<bool>,
}

thread_local! {
    static SHARED: RefCell<Option<Rc<Launcher>>> = const { RefCell::new(None) };
}

/// With a window of Search's in front, the key is the page's: the field over
/// it is ⌘L's. Everywhere else it is the launcher's.
pub fn stands_aside(active: bool, window_showing: bool) -> bool {
    active && window_showing
}

/// The key pressed: up if it was down, down if it was up.
pub fn toggle(app: &gtk::Application, target: &BrowserRef) {
    if !crate::prefs::with(|p| p.launcher()) {
        return;
    }
    let l = SHARED.with(|s| s.borrow().clone()).unwrap_or_else(|| {
        let l = Launcher::new(app);
        SHARED.with(|s| *s.borrow_mut() = Some(l.clone()));
        l
    });
    if l.up.get() {
        l.dismiss(true);
    } else {
        l.show(target);
    }
}

impl Launcher {
    fn new(app: &gtk::Application) -> Rc<Launcher> {
        let panel = gtk::Window::builder()
            .application(app)
            .title("Search Launcher")
            .decorated(false)
            .resizable(false)
            .default_width(crate::design::metrics::FIELD_WIDTH as i32 + 64)
            .build();
        panel.add_css_class("search");
        panel.add_css_class("launcher");
        let root = gtk::Box::new(gtk::Orientation::Vertical, 8);
        root.add_css_class("omnibox");
        root.set_margin_top(32);
        root.set_margin_bottom(32);
        root.set_margin_start(32);
        root.set_margin_end(32);
        let field = gtk::Box::new(gtk::Orientation::Horizontal, 8);
        field.add_css_class("field");
        let entry = gtk::Entry::new();
        entry.add_css_class("field-entry");
        entry.set_hexpand(true);
        entry.set_has_frame(false);
        entry.set_placeholder_text(Some("Enter a web address"));
        field.append(&entry);
        root.append(&field);
        let card = gtk::Box::new(gtk::Orientation::Vertical, 0);
        card.add_css_class("offers");
        let list = gtk::ListBox::new();
        list.add_css_class("offer-list");
        list.set_selection_mode(gtk::SelectionMode::None);
        list.set_activate_on_single_click(true);
        card.append(&list);
        card.set_visible(false);
        root.append(&card);
        panel.set_child(Some(&root));

        let l = Rc::new(Launcher {
            panel,
            entry,
            list,
            card,
            target: RefCell::new(None),
            offers: RefCell::new(vec![]),
            picked: Cell::new(-1),
            draft: RefCell::new(String::new()),
            up: Cell::new(false),
        });
        l.wire();
        l
    }

    fn wire(self: &Rc<Self>) {
        let w = Rc::downgrade(self);
        self.entry.connect_changed(move |e| {
            if let Some(l) = w.upgrade() {
                l.guess(&e.text());
            }
        });
        let w = Rc::downgrade(self);
        self.entry.connect_activate(move |_| {
            if let Some(l) = w.upgrade() {
                l.submit();
            }
        });
        let w = Rc::downgrade(self);
        self.list.connect_row_activated(move |_, row| {
            if let Some(l) = w.upgrade() {
                l.picked.set(row.index());
                l.submit();
            }
        });
        // Escape and Ctrl+W put it away; the arrows walk the list.
        let keys = gtk::EventControllerKey::new();
        keys.set_propagation_phase(gtk::PropagationPhase::Capture);
        let w = Rc::downgrade(self);
        keys.connect_key_pressed(move |_, key, _, mods| {
            let Some(l) = w.upgrade() else {
                return gtk::glib::Propagation::Proceed;
            };
            use gtk::gdk::Key;
            let ctrl = mods.contains(gtk::gdk::ModifierType::CONTROL_MASK);
            if key == Key::Escape || (ctrl && key == Key::w) {
                l.dismiss(true);
                return gtk::glib::Propagation::Stop;
            }
            if key == Key::Down || key == Key::Up {
                l.walk(if key == Key::Down { 1 } else { -1 });
                return gtk::glib::Propagation::Stop;
            }
            gtk::glib::Propagation::Proceed
        });
        self.panel.add_controller(keys);
        // Gone behind another window: put away, as windowDidResignKey.
        let w = Rc::downgrade(self);
        self.panel.connect_is_active_notify(move |p| {
            if let Some(l) = w.upgrade()
                && !p.is_active()
                && l.up.get()
            {
                l.dismiss(true);
            }
        });
        let w = Rc::downgrade(self);
        self.panel.connect_close_request(move |_| {
            if let Some(l) = w.upgrade() {
                l.dismiss(true);
            }
            gtk::glib::Propagation::Stop
        });
    }

    fn show(&self, target: &BrowserRef) {
        *self.target.borrow_mut() = Some(target.clone());
        self.up.set(true);
        let draft = std::mem::take(&mut *self.draft.borrow_mut());
        self.entry.set_text(&draft);
        self.guess(&draft);
        self.panel.present();
        self.entry.grab_focus();
    }

    /// Put away. What was typed waits for the next time, unless it went
    /// somewhere.
    fn dismiss(&self, keeping: bool) {
        if !self.up.get() {
            return;
        }
        *self.draft.borrow_mut() = if keeping {
            self.entry.text().to_string()
        } else {
            String::new()
        };
        self.up.set(false);
        self.offers.borrow_mut().clear();
        self.picked.set(-1);
        self.panel.set_visible(false);
    }

    /// The arrow keys walk the list, and walking off either end lets go.
    fn walk(&self, step: i32) {
        let n = self.offers.borrow().len() as i32;
        if n == 0 {
            return;
        }
        let next = match self.picked.get() {
            -1 => {
                if step > 0 {
                    0
                } else {
                    n - 1
                }
            }
            here => {
                let next = here + step;
                if next < 0 || next >= n { -1 } else { next }
            }
        };
        self.picked.set(next);
        let mut i = 0;
        while let Some(r) = self.list.row_at_index(i) {
            if i == next {
                r.add_css_class("picked");
            } else {
                r.remove_css_class("picked");
            }
            i += 1;
        }
    }

    /// What ⌘L's field would offer for the same words, in the window the key
    /// was pressed over, with the pages already open first.
    fn guess(&self, typed: &str) {
        self.picked.set(-1);
        while let Some(r) = self.list.first_child() {
            self.list.remove(&r);
        }
        let target = self.target.borrow().clone();
        let offers = match target {
            Some(t) if !typed.trim().is_empty() => {
                let (offers, _) = crate::omnibox::place_offers(&t, typed);
                // Never a page asked of the engine: words typed over another
                // app are not a page Search was asked to show.
                offers
                    .into_iter()
                    .filter(|o| o.kind != Kind::Suggested)
                    .collect()
            }
            _ => vec![],
        };
        for s in &offers {
            self.list.append(&crate::omnibox::row(s));
        }
        self.card.set_visible(!offers.is_empty());
        *self.offers.borrow_mut() = offers;
        // Settings › Browsing › Return takes the top suggestion: only a place
        // may be picked by typing — a search on top is what Return does
        // already, and a command on top keeps Return (Launcher.guess).
        if crate::prefs::with(|p| p.return_takes_top())
            && self
                .offers
                .borrow()
                .first()
                .is_some_and(|o| o.can_be_picked_while_typing(typed, None))
        {
            self.walk(1);
        }
    }

    /// Return: the tab that has it, a command from the list, or what was
    /// typed opened in a new tab, and Search's window in front.
    fn submit(&self) {
        let Some(target) = self.target.borrow().clone() else {
            return;
        };
        let typed = self.entry.text().to_string();
        let chosen = usize::try_from(self.picked.get())
            .ok()
            .and_then(|i| self.offers.borrow().get(i).cloned());
        if let Some(id) = chosen.as_ref().and_then(|c| c.tab.clone()) {
            self.dismiss(false);
            target.select(&id);
            come_forward(&target);
            return;
        }
        // A command is only ever on top, and there it is what Return does.
        let top = chosen
            .clone()
            .or_else(|| self.offers.borrow().first().cloned());
        if let Some(Kind::Command(c)) = top.map(|t| t.kind) {
            self.dismiss(false);
            c.run(&target, &self.entry);
            come_forward(&target);
            return;
        }
        let url = match &chosen {
            Some(c) => Some(c.url.clone()),
            None => target.destination(&typed),
        };
        let Some(url) = url else {
            // No address and nothing to search for: the field shakes.
            crate::motion_run::shake(&self.entry);
            self.entry.error_bell();
            return;
        };
        self.dismiss(false);
        if let Some(page) = crate::internal_pages::InternalPage::from_url(&url) {
            target.show_page(&page);
        } else if let Some(open) = target
            .tabs
            .borrow()
            .iter()
            .find(|t| t.address().is_some_and(|a| crate::tab::same_page(&a, &url)))
            .map(|t| t.id.clone())
        {
            // Already open: that tab, not a second one.
            target.select(&open);
        } else {
            crate::links::take(&url);
        }
        come_forward(&target);
    }
}

/// The window what was asked for went to, on screen.
fn come_forward(_target: &BrowserRef) {
    for w in gtk::Window::list_toplevels() {
        if let Ok(w) = w.downcast::<gtk::ApplicationWindow>() {
            w.present();
            return;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stands_aside_only_over_its_own_window() {
        assert!(stands_aside(true, true));
        assert!(!stands_aside(false, true));
        assert!(!stands_aside(true, false));
        assert!(!stands_aside(false, false));
    }
}
