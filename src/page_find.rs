//! Port of PageFind.swift: ⌘F finds on the page, in a small bar over it.

use crate::browser::BrowserRef;
use gtk::prelude::*;
use gtk::{gdk, glib};
use std::rc::Rc;
use webkit6::prelude::*;

#[derive(Clone)]
pub struct PageFind {
    pub root: gtk::Box,
    entry: gtk::Entry,
    count: gtk::Label,
    browser: BrowserRef,
}

impl PageFind {
    pub fn new(browser: &BrowserRef) -> PageFind {
        let root = gtk::Box::new(gtk::Orientation::Horizontal, 8);
        root.add_css_class("findbar");
        root.set_halign(gtk::Align::End);
        root.set_valign(gtk::Align::Start);
        root.set_width_request(300);
        let entry = gtk::Entry::new();
        entry.set_placeholder_text(Some("Find on page"));
        entry.set_hexpand(true);
        let count = gtk::Label::new(None);
        root.append(&entry);
        root.append(&count);
        root.set_visible(false);
        let f = PageFind {
            root,
            entry,
            count,
            browser: browser.clone(),
        };
        let me = f.clone();
        f.entry
            .connect_changed(move |e| me.search(&e.text(), false));
        let me = f.clone();
        f.entry.connect_activate(move |_| me.next(true));
        let keys = gtk::EventControllerKey::new();
        let me = f.clone();
        keys.connect_key_pressed(move |_, k, _, m| match k {
            gdk::Key::Escape => {
                me.hide();
                glib::Propagation::Stop
            }
            gdk::Key::Return | gdk::Key::KP_Enter if m.contains(gdk::ModifierType::SHIFT_MASK) => {
                me.next(false);
                glib::Propagation::Stop
            }
            _ => glib::Propagation::Proceed,
        });
        f.entry.add_controller(keys);
        f
    }

    fn controller(&self) -> Option<webkit6::FindController> {
        self.browser
            .active()
            .and_then(|t| t.built())
            .and_then(|v| v.find_controller())
    }

    pub fn show(&self) {
        self.root.set_visible(true);
        self.entry.grab_focus();
        self.entry.select_region(0, -1);
        let text = self.entry.text();
        if !text.is_empty() {
            self.search(&text, true);
        }
    }

    pub fn hide(&self) {
        self.root.set_visible(false);
        if let Some(c) = self.controller() {
            c.search_finish();
        }
        if let Some(v) = self.browser.active().and_then(|t| t.built()) {
            v.grab_focus();
        }
    }

    fn search(&self, text: &str, _again: bool) {
        let Some(c) = self.controller() else { return };
        if text.is_empty() {
            c.search_finish();
            self.count.set_text("");
            return;
        }
        let opts = webkit6::FindOptions::CASE_INSENSITIVE | webkit6::FindOptions::WRAP_AROUND;
        let count = self.count.clone();
        c.connect_counted_matches(move |_, n| count.set_text(&format!("{n}")));
        let count = self.count.clone();
        c.connect_failed_to_find_text(move |_| count.set_text("0"));
        c.count_matches(text, opts.bits(), 1000);
        c.search(text, opts.bits(), 1000);
    }

    fn next(&self, forward: bool) {
        if let Some(c) = self.controller() {
            if forward {
                c.search_next()
            } else {
                c.search_previous()
            }
        }
    }
}

#[allow(dead_code)]
fn _keep(_: Rc<()>) {}
