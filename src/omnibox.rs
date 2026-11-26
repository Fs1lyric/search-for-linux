//! Port of Omnibox.swift: one field, in the middle, and the few places it
//! thinks you mean.
//!
//! The field is 22 high with 14 of air above and below and 22 at the sides,
//! on the ground colour with 14-point corners, a hairline and a soft shadow;
//! its rows sit in a card of their own under it. Text at 15.5.

use crate::browser::{BrowserRef, Event};
use crate::history::{self, Kind, Suggestion};
use crate::{address, design};
use gtk::prelude::*;
use gtk::{gdk, glib};
use std::cell::{Cell, RefCell};
use std::rc::Rc;

pub struct Omnibox {
    pub root: gtk::Box,
    entry: gtk::Entry,
    list: gtk::ListBox,
    list_card: gtk::Box,
    browser: BrowserRef,
    offers: RefCell<Vec<Suggestion>>,
    picked: Cell<i32>,
    /// What the field put after the caret itself (the inline completion).
    ending: RefCell<Option<String>>,
    syncing: Cell<bool>,
    deleting: Cell<bool>,
}

/// The words the empty field shows.
pub fn placeholder(browser: &BrowserRef) -> &'static str {
    if browser.switching.get() {
        "Switch to an open tab"
    } else if browser.active().is_none_or(|t| t.is_blank()) {
        "Enter a web address"
    } else if browser.for_new_tab.get() {
        "New tab: enter a web address"
    } else {
        "This tab: enter a web address"
    }
}

impl Omnibox {
    pub fn new(browser: &BrowserRef) -> Rc<Omnibox> {
        let root = gtk::Box::new(gtk::Orientation::Vertical, 8);
        root.add_css_class("omnibox");
        root.set_halign(gtk::Align::Center);
        root.set_valign(gtk::Align::Center);
        root.set_width_request(design::metrics::FIELD_WIDTH as i32);
        root.set_margin_bottom(60);

        let field = gtk::Box::new(gtk::Orientation::Horizontal, 8);
        field.add_css_class("field");
        let entry = gtk::Entry::new();
        entry.add_css_class("field-entry");
        entry.set_hexpand(true);
        entry.set_has_frame(false);
        field.append(&entry);
        root.append(&field);

        let list_card = gtk::Box::new(gtk::Orientation::Vertical, 0);
        list_card.add_css_class("offers");
        let list = gtk::ListBox::new();
        list.add_css_class("offer-list");
        list.set_selection_mode(gtk::SelectionMode::None);
        list.set_activate_on_single_click(true);
        list_card.append(&list);
        list_card.set_visible(false);
        root.append(&list_card);

        let o = Rc::new(Omnibox {
            root,
            entry,
            list,
            list_card,
            browser: browser.clone(),
            offers: RefCell::new(vec![]),
            picked: Cell::new(-1),
            ending: RefCell::new(None),
            syncing: Cell::new(false),
            deleting: Cell::new(false),
        });
        o.wire();
        o.sync();
        o
    }

    fn wire(self: &Rc<Self>) {
        let weak = Rc::downgrade(self);
        self.browser.watch(move |_, e| {
            if let (Some(o), Event::Field | Event::Active) = (weak.upgrade(), e) {
                o.sync();
            }
        });

        let weak = Rc::downgrade(self);
        self.entry.connect_changed(move |e| {
            let Some(o) = weak.upgrade() else { return };
            if o.syncing.get() {
                return;
            }
            let text = e.text().to_string();
            let typed = match o.ending.borrow().as_ref() {
                Some(end) if text.ends_with(end.as_str()) && e.selection_bounds().is_some() => {
                    text[..text.len() - end.len()].to_string()
                }
                _ => text,
            };
            *o.ending.borrow_mut() = None;
            *o.browser.typed.borrow_mut() = typed.clone();
            o.offer(&typed);
        });

        let weak = Rc::downgrade(self);
        self.entry.connect_activate(move |_| {
            if let Some(o) = weak.upgrade() {
                o.take();
            }
        });

        let keys = gtk::EventControllerKey::new();
        keys.set_propagation_phase(gtk::PropagationPhase::Capture);
        let weak = Rc::downgrade(self);
        keys.connect_key_pressed(move |_, key, _, _| {
            let Some(o) = weak.upgrade() else {
                return glib::Propagation::Proceed;
            };
            o.deleting
                .set(matches!(key, gdk::Key::BackSpace | gdk::Key::Delete));
            match key {
                gdk::Key::Escape => {
                    o.browser.end_editing();
                    glib::Propagation::Stop
                }
                gdk::Key::Down => {
                    o.pick(1);
                    glib::Propagation::Stop
                }
                gdk::Key::Up => {
                    o.pick(-1);
                    glib::Propagation::Stop
                }
                _ => glib::Propagation::Proceed,
            }
        });
        self.entry.add_controller(keys);

        let weak = Rc::downgrade(self);
        self.list.connect_row_activated(move |_, row| {
            if let Some(o) = weak.upgrade() {
                let i = row.index();
                if let Some(s) = o.offers.borrow().get(i as usize).cloned() {
                    o.go(&s);
                }
            }
        });
    }

    fn sync(&self) {
        let on = self.browser.editing.get() || self.browser.active().is_none_or(|t| t.is_blank());
        self.root.set_visible(on);
        if !on {
            return;
        }
        self.syncing.set(true);
        self.entry
            .set_placeholder_text(Some(placeholder(&self.browser)));
        let typed = self.browser.typed.borrow().clone();
        if self.entry.text() != typed {
            self.entry.set_text(&typed);
        }
        self.syncing.set(false);
        self.entry.grab_focus();
        self.entry.select_region(0, -1);
        self.offer(&typed);
    }

    /// The rows under the field for what is typed: open tabs, then pages
    /// from history; the empty field offers the most recent pages.
    fn offer(&self, typed: &str) {
        let mut offers: Vec<Suggestion> = vec![];
        let needle = history::stripped(typed);
        // The switcher: every open tab of this space whose name or address
        // holds what is typed, the one you left last first.
        if self.browser.switching.get() {
            let mut tabs = self.browser.tabs.borrow().clone();
            tabs.sort_by(|a, b| b.touched.get().total_cmp(&a.touched.get()));
            for t in tabs {
                let Some(a) = t.address() else { continue };
                if self.browser.active().is_some_and(|x| x.id == t.id) {
                    continue;
                }
                let findable = format!("{} {}", t.label().to_lowercase(), history::stripped(&a));
                if needle.split_whitespace().all(|w| findable.contains(w)) {
                    offers.push(Suggestion {
                        key: address::editable(&a),
                        title: t.label(),
                        url: a,
                        kind: Kind::Open,
                        tab: Some(t.id.clone()),
                    });
                }
            }
            offers.truncate(8);
            self.picked.set(-1);
            while let Some(r) = self.list.first_child() {
                self.list.remove(&r);
            }
            for s in &offers {
                self.list.append(&row(s));
            }
            self.list_card.set_visible(!offers.is_empty());
            *self.offers.borrow_mut() = offers;
            if !self.offers.borrow().is_empty() {
                self.pick(1);
            }
            return;
        }
        if !needle.is_empty() {
            for t in self.browser.tabs.borrow().iter() {
                let Some(a) = t.address() else { continue };
                if self.browser.active().is_some_and(|x| x.id == t.id) {
                    continue;
                }
                let findable = format!("{} {}", t.label().to_lowercase(), history::stripped(&a));
                if needle.split_whitespace().all(|w| findable.contains(w)) {
                    offers.push(Suggestion {
                        key: address::editable(&a),
                        title: t.label(),
                        url: a,
                        kind: Kind::Open,
                        tab: Some(t.id.clone()),
                    });
                }
                if offers.len() >= 3 {
                    break;
                }
            }
            for (b, _) in crate::bookmarks::with(|m| m.matches(typed))
                .into_iter()
                .take(2)
            {
                if let Some(u) = b.url.clone() {
                    if !offers
                        .iter()
                        .any(|o| history::identity(&o.url) == history::identity(&u))
                    {
                        offers.push(Suggestion {
                            key: address::editable(&u),
                            title: b.label(),
                            url: u,
                            kind: Kind::Bookmark,
                            tab: None,
                        });
                    }
                }
            }
            let seen: Vec<String> = offers.iter().map(|o| history::identity(&o.url)).collect();
            offers.extend(
                history::with(|h| h.suggestions(typed, 6))
                    .into_iter()
                    .filter(|s| !seen.contains(&history::identity(&s.url)))
                    .take(6 - offers.len().min(6)),
            );
        } else if self.browser.for_new_tab.get()
            || self.browser.active().is_none_or(|t| t.is_blank())
        {
            offers = history::with(|h| h.recent())
                .into_iter()
                .take(5)
                .map(|t| Suggestion {
                    key: t.address,
                    title: t.title,
                    url: t.url,
                    kind: Kind::Visited,
                    tab: None,
                })
                .collect();
        }
        // The rest of the first address, after the caret, while typing forward.
        if !self.deleting.get() && !typed.is_empty() {
            if let Some(rest) = history::History::completion(typed, &offers) {
                self.syncing.set(true);
                self.entry.set_text(&format!("{typed}{rest}"));
                let start = typed.chars().count() as i32;
                self.entry.select_region(start, -1);
                self.syncing.set(false);
                *self.ending.borrow_mut() = Some(rest);
            }
        }
        self.picked.set(-1);
        while let Some(r) = self.list.first_child() {
            self.list.remove(&r);
        }
        for s in &offers {
            self.list.append(&row(s));
        }
        self.list_card.set_visible(!offers.is_empty());
        *self.offers.borrow_mut() = offers;
    }

    fn pick(&self, by: i32) {
        let n = self.offers.borrow().len() as i32;
        if n == 0 {
            return;
        }
        let next = (self.picked.get() + by).clamp(-1, n - 1);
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

    fn take(&self) {
        let i = self.picked.get();
        if i >= 0 {
            if let Some(s) = self.offers.borrow().get(i as usize).cloned() {
                self.go(&s);
                return;
            }
        }
        let text = self.entry.text().to_string();
        if text.trim().is_empty() {
            return;
        }
        *self.ending.borrow_mut() = None;
        self.browser.commit(&text);
    }

    fn go(&self, s: &Suggestion) {
        if let Some(id) = &s.tab {
            self.browser.end_editing();
            self.browser.select(id);
            return;
        }
        self.browser.commit(&s.url);
    }
}

/// A row: the site's letter, the title, and the address quieter after it.
fn row(s: &Suggestion) -> gtk::ListBoxRow {
    let r = gtk::ListBoxRow::new();
    r.add_css_class("offer");
    let b = gtk::Box::new(gtk::Orientation::Horizontal, 10);
    let letter = gtk::Label::new(Some(&crate::tab::monogram_for(Some(&s.url))));
    letter.add_css_class("offer-mark");
    letter.set_size_request(14, 14);
    b.append(&letter);
    let title = if s.title.is_empty() {
        s.key.clone()
    } else {
        s.title.clone()
    };
    let t = gtk::Label::new(Some(&title));
    t.add_css_class("offer-title");
    t.set_ellipsize(gtk::pango::EllipsizeMode::End);
    t.set_xalign(0.0);
    b.append(&t);
    if !s.title.is_empty() {
        let a = gtk::Label::new(Some(&s.key));
        a.add_css_class("offer-address");
        a.set_ellipsize(gtk::pango::EllipsizeMode::End);
        a.set_xalign(0.0);
        a.set_hexpand(true);
        b.append(&a);
    } else {
        t.set_hexpand(true);
    }
    if s.kind == Kind::Open {
        let tag = gtk::Label::new(Some("Switch to Tab"));
        tag.add_css_class("offer-tag");
        b.append(&tag);
    }
    r.set_child(Some(&b));
    r
}
