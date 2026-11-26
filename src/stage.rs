//! Port of Stage.swift: where the page in front is shown — a card inset
//! from the window's edges with the tabs down the side (Design's CardEdge),
//! the loading line along its top, and what a failed load says.

use crate::browser::{BrowserRef, Event};
use crate::prefs;
use crate::tab::Change;
use gtk::prelude::*;
use std::cell::RefCell;
use std::rc::Rc;
use webkit6::prelude::*;

/// A door: one of the small square buttons Search draws (26 points).
pub fn door(icon: &str, tip: &str) -> gtk::Button {
    let b = gtk::Button::from_icon_name(icon);
    b.add_css_class("door");
    b.set_size_request(26, 26);
    b.set_valign(gtk::Align::Center);
    b.set_tooltip_text(Some(tip));
    b
}

/// Back, forward and reload — the doors Settings leaves shown.
pub fn helm(browser: &BrowserRef) -> gtk::Box {
    let row = gtk::Box::new(gtk::Orientation::Horizontal, 4);
    row.add_css_class("helm");
    row.set_margin_start(10);
    let (hb, hf, hr) = prefs::with(|p| (p.hides_back(), p.hides_forward(), p.hides_reload()));
    let back = door("go-previous-symbolic", "Back");
    back.set_action_name(Some("win.back"));
    let fwd = door("go-next-symbolic", "Forward");
    fwd.set_action_name(Some("win.forward"));
    let reload = door("view-refresh-symbolic", "Reload");
    reload.set_action_name(Some("win.reload"));
    back.set_visible(!hb);
    fwd.set_visible(!hf);
    reload.set_visible(!hr);
    row.append(&back);
    row.append(&fwd);
    row.append(&reload);
    let _ = browser;
    row
}

pub struct Stage {
    pub root: gtk::Overlay,
    card: gtk::Box,
    pages: gtk::Stack,
    line: gtk::ProgressBar,
    failure: gtk::Box,
    failure_text: gtk::Label,
    browser: BrowserRef,
    shown: RefCell<Option<String>>,
}

impl Stage {
    pub fn new(browser: &BrowserRef) -> Rc<Stage> {
        let root = gtk::Overlay::new();
        root.add_css_class("stage");
        root.set_hexpand(true);
        root.set_vexpand(true);

        let card = gtk::Box::new(gtk::Orientation::Vertical, 0);
        card.add_css_class("card");
        card.set_overflow(gtk::Overflow::Hidden);
        let pages = gtk::Stack::new();
        pages.set_hexpand(true);
        pages.set_vexpand(true);
        pages.set_transition_type(gtk::StackTransitionType::None);
        let blank = gtk::Box::new(gtk::Orientation::Vertical, 0);
        blank.add_css_class("blank");
        pages.add_named(&blank, Some("blank"));
        card.append(&pages);
        root.set_child(Some(&card));

        let line = gtk::ProgressBar::new();
        line.add_css_class("loading-line");
        line.set_valign(gtk::Align::Start);
        line.set_visible(false);
        line.set_can_target(false);
        root.add_overlay(&line);

        let failure = gtk::Box::new(gtk::Orientation::Vertical, 8);
        failure.add_css_class("failure");
        failure.set_halign(gtk::Align::Center);
        failure.set_valign(gtk::Align::Center);
        let head = gtk::Label::new(Some("This page didn't open"));
        head.add_css_class("failure-head");
        let failure_text = gtk::Label::new(None);
        failure_text.add_css_class("failure-text");
        failure_text.set_wrap(true);
        failure_text.set_max_width_chars(60);
        let again = gtk::Button::with_label("Try Again");
        again.add_css_class("plain-button");
        again.set_action_name(Some("win.reload"));
        again.set_halign(gtk::Align::Start);
        failure.append(&head);
        failure.append(&failure_text);
        failure.append(&again);
        failure.set_visible(false);
        root.add_overlay(&failure);

        let stage = Rc::new(Stage { root, card, pages, line, failure, failure_text, browser: browser.clone(), shown: RefCell::new(None) });
        stage.apply_layout();
        let weak = Rc::downgrade(&stage);
        browser.watch(move |b, e| {
            let Some(s) = weak.upgrade() else { return };
            match e {
                Event::Active | Event::Tabs => s.show(),
                Event::Tab(id, c) if b.active().is_some_and(|a| &a.id == id) => match c {
                    Change::Loading => s.loading(),
                    Change::Built | Change::Address => s.show(),
                    _ => {}
                },
                _ => {}
            }
        });
        let weak = Rc::downgrade(&stage);
        prefs::watch(move |k| {
            if let Some(s) = weak.upgrade() {
                if matches!(k, "layout.cards" | "sidebar") {
                    s.apply_layout();
                }
            }
        });
        stage
    }

    /// With the tabs down the side the page is a card: 8 from the window's
    /// edges, its corners 10 round.
    fn apply_layout(&self) {
        let cards = prefs::with(|p| p.cards() && p.sidebar());
        let gap = if cards { crate::design::metrics::CARD_GAP as i32 } else { 0 };
        self.card.set_margin_top(gap);
        self.card.set_margin_bottom(gap);
        self.card.set_margin_end(gap);
        self.card.set_margin_start(0);
        if cards {
            self.card.add_css_class("on");
        } else {
            self.card.remove_css_class("on");
        }
        self.line.set_margin_top(gap);
        self.line.set_margin_end(gap);
    }

    fn show(&self) {
        let active = self.browser.active();
        // Pages no longer in this window leave the stack.
        let ids: Vec<String> = self.browser.tabs.borrow().iter().map(|t| t.id.clone()).collect();
        let mut child = self.pages.first_child();
        while let Some(c) = child {
            child = c.next_sibling();
            let name = self.pages.page(&c).name().map(|n| n.to_string()).unwrap_or_default();
            let gone = name != "blank" && !ids.contains(&name);
            let slept = self.browser.tab(&name).is_some_and(|t| t.built().is_none() || t.floating.get());
            if gone || slept {
                self.pages.remove(&c);
            }
        }
        match active {
            Some(t) if !t.is_blank() && !t.floating.get() => {
                let view = t.web();
                if view.parent().is_none() {
                    self.pages.add_named(&view, Some(&t.id));
                }
                self.pages.set_visible_child_name(&t.id);
                *self.shown.borrow_mut() = Some(t.id.clone());
                if !self.browser.editing.get() {
                    view.grab_focus();
                }
                let failed = t.failure.borrow().clone();
                self.failure.set_visible(failed.is_some());
                if let Some(f) = failed {
                    self.failure_text.set_text(&f);
                }
            }
            _ => {
                self.pages.set_visible_child_name("blank");
                *self.shown.borrow_mut() = None;
                self.failure.set_visible(false);
            }
        }
        self.loading();
    }

    fn loading(&self) {
        let Some(t) = self.browser.active() else {
            self.line.set_visible(false);
            return;
        };
        let on = prefs::with(|p| p.shows_loading_line()) && t.loading.get();
        self.line.set_visible(on);
        self.line.set_fraction(t.progress.get());
        let failed = t.failure.borrow().clone();
        self.failure.set_visible(failed.is_some());
        if let Some(f) = failed {
            self.failure_text.set_text(&f);
        }
    }

    pub fn web(&self) -> Option<webkit6::WebView> {
        self.browser.active().and_then(|t| t.built())
    }
}
