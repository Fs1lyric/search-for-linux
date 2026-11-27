//! Port of Fold.swift: the column of tabs, folded away with ⌘S (Ctrl+S).
//!
//! Folded, the page takes the whole window. The tabs are one push against
//! its edge away: the column slides out over the page, the same column with
//! the same rows, and goes again once the pointer leaves it. A short grace
//! before it goes, so a hand that overshoots on the way back in doesn't lose
//! it.
//!
//! Folding lasts as long as you leave it: the fold is written down with the
//! window and comes back with it at the next launch.
//!
//! While a tab's address is being typed, the column stays out.
//!
//! Not ported: the cover WebKit's undrawn room wears (WebKitGTK draws the
//! page's own ground while it lays the page out again), the overshoot past
//! a window that isn't against the screen's edge (Wayland says nothing of a
//! pointer outside the window), and the strip across the top folding up.

use gtk::prelude::*;
use std::cell::{Cell, RefCell};
use std::rc::Rc;

/// How near the edge the pointer has to be.
pub const EDGE: i32 = 6;
/// The column going back in, a moment after the pointer left it.
pub const GRACE_MS: u64 = 300;
/// The column coming out once the pointer has settled on the edge, when it
/// was folded for good rather than by hand (dwell).
pub const DWELL_MS: u64 = 180;

/// Where the fold is written down (upstream: windows.json's `folded`).
pub const KEY: &str = "window.folded";

pub struct Fold {
    /// Beside the page: the column's place in the window.
    paned: gtk::Paned,
    /// Out over the page while folded: the column slides in this.
    reveal: gtk::Revealer,
    holder: gtk::Box,
    edge: gtk::Box,
    over: gtk::Overlay,
    side: gtk::Widget,
    pub folded: Cell<bool>,
    pub peeking: Cell<bool>,
    away: RefCell<Option<gtk::glib::SourceId>>,
    browser: crate::browser::BrowserRef,
}

impl Fold {
    /// `over`: the window's overlay, over the page, where the folded column
    /// comes out.
    pub fn new(
        browser: &crate::browser::BrowserRef,
        paned: &gtk::Paned,
        side: &gtk::Widget,
        over: &gtk::Overlay,
    ) -> Rc<Fold> {
        let holder = gtk::Box::new(gtk::Orientation::Vertical, 0);
        holder.add_css_class("fold-column");
        let reveal = gtk::Revealer::new();
        reveal.set_transition_type(gtk::RevealerTransitionType::SlideRight);
        reveal.set_transition_duration(if crate::prefs::with(|p| p.instant_motion()) {
            0
        } else {
            180
        });
        reveal.set_child(Some(&holder));
        reveal.set_halign(gtk::Align::Start);
        reveal.set_valign(gtk::Align::Fill);
        reveal.set_can_target(true);
        let edge = gtk::Box::new(gtk::Orientation::Vertical, 0);
        edge.add_css_class("fold-edge");
        edge.set_size_request(EDGE, -1);
        edge.set_halign(gtk::Align::Start);
        edge.set_valign(gtk::Align::Fill);
        edge.set_visible(false);
        over.add_overlay(&edge);
        over.add_overlay(&reveal);
        // The column out over the page is as wide as it is beside the page,
        // whatever its titles would like.
        let r = reveal.clone();
        over.connect_get_child_position(move |o, child| {
            if child != r.upcast_ref::<gtk::Widget>() {
                return None;
            }
            let w = crate::prefs::with(|p| p.side_width()) as i32;
            Some(gtk::gdk::Rectangle::new(0, 0, w, o.height()))
        });
        let f = Rc::new(Fold {
            paned: paned.clone(),
            reveal,
            holder,
            edge,
            over: over.clone(),
            side: side.clone(),
            folded: Cell::new(false),
            peeking: Cell::new(false),
            away: RefCell::new(None),
            browser: browser.clone(),
        });
        f.watch();
        if crate::store::settings().bool(KEY) {
            f.set_folded(true);
        }
        f
    }

    fn watch(self: &Rc<Self>) {
        // The pointer at the edge: the column comes out. Watched on the
        // whole window, before the page hears it: a page under the pointer
        // takes its moves for itself.
        let m = gtk::EventControllerMotion::new();
        m.set_propagation_phase(gtk::PropagationPhase::Capture);
        let w = Rc::downgrade(self);
        m.connect_motion(move |_, x, _| {
            let Some(f) = w.upgrade() else { return };
            if !f.folded.get() || f.peeking.get() || x > EDGE as f64 {
                return;
            }
            f.cancel_away();
            let f2 = f.clone();
            gtk::glib::timeout_add_local_once(
                std::time::Duration::from_millis(DWELL_MS / 3),
                move || {
                    if f2.folded.get() && !f2.peeking.get() {
                        f2.peek(true);
                    }
                },
            );
        });
        self.over.add_controller(m);
        // Over the column: it stays; left, it goes after the grace.
        let m = gtk::EventControllerMotion::new();
        let w = Rc::downgrade(self);
        m.connect_enter(move |_, _, _| {
            if let Some(f) = w.upgrade() {
                f.cancel_away();
            }
        });
        let w = Rc::downgrade(self);
        m.connect_leave(move |_| {
            if let Some(f) = w.upgrade() {
                f.away_soon();
            }
        });
        self.reveal.add_controller(m);
    }

    fn cancel_away(&self) {
        if let Some(id) = self.away.borrow_mut().take() {
            id.remove();
        }
    }

    fn away_soon(self: &Rc<Self>) {
        self.cancel_away();
        let w = Rc::downgrade(self);
        let id = gtk::glib::timeout_add_local_once(
            std::time::Duration::from_millis(GRACE_MS),
            move || {
                let Some(f) = w.upgrade() else { return };
                *f.away.borrow_mut() = None;
                // While an address is being typed, the column stays out.
                if f.browser.editing.get() {
                    return;
                }
                f.peek(false);
            },
        );
        *self.away.borrow_mut() = Some(id);
    }

    /// The folded column out over the page, or back in.
    pub fn peek(&self, out: bool) {
        if !self.folded.get() {
            return;
        }
        self.peeking.set(out);
        self.reveal.set_reveal_child(out);
    }

    /// ⌘S. The column out of the way, or back. Out over the page already
    /// (the pointer brought it): it stays where it is, beside the page now.
    pub fn toggle(&self) {
        if !crate::prefs::with(|p| p.sidebar()) {
            return;
        }
        self.set_folded(!self.folded.get());
    }

    pub fn set_folded(&self, folded: bool) {
        if self.folded.get() == folded {
            return;
        }
        self.cancel_away();
        self.folded.set(folded);
        self.peeking.set(false);
        crate::store::settings().set(KEY, folded);
        crate::prefs::told(KEY);
        if folded {
            // The page takes the column's room; the column waits off the edge.
            self.paned.set_start_child(gtk::Widget::NONE);
            self.holder.append(&self.side);
            self.reveal.set_reveal_child(false);
            self.edge.set_visible(true);
        } else {
            self.reveal.set_reveal_child(false);
            self.holder.remove(&self.side);
            self.paned.set_start_child(Some(&self.side));
            self.paned
                .set_position(crate::prefs::with(|p| p.side_width()) as i32);
            self.edge.set_visible(false);
        }
    }
}
