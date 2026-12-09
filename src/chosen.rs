//! The white behind the one you picked, moved rather than switched on and
//! off: SwiftUI's `matchedGeometryEffect(id: "chosen", in:)`.
//!
//! Upstream draws the chosen row's or the chosen word's background in that
//! row alone, and hands SwiftUI a namespace: when the choice changes,
//! SwiftUI matches the two backgrounds and tweens one into the other, so
//! what the eye sees is one white sliding along the rail (Settings' PageRow)
//! or along the control (Segmented). GTK has no such match, so the white is
//! one widget of its own, behind the buttons, put where the chosen button
//! stands and moved there on upstream's own curve.

use crate::motion_run;
use gtk::prelude::*;
use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::rc::Rc;

thread_local! {
    /// Where each keyed white last stood, so a control drawn again starts
    /// its white there rather than snapping (see `Chosen::keyed`).
    static STOOD: RefCell<HashMap<String, (i32, i32)>> = RefCell::new(HashMap::new());
}

/// A keyed white's place, kept for the next control of that key.
pub fn remember(key: &str, at: (i32, i32)) {
    STOOD.with(|s| s.borrow_mut().insert(key.to_string(), at));
}

/// Where the last white of `key` stood, if one has.
pub fn recalled(key: &str) -> Option<(i32, i32)> {
    STOOD.with(|s| s.borrow().get(key).copied())
}

pub struct Chosen {
    /// The row, with the white behind it: put this where the row went.
    pub holder: gtk::Overlay,
    mark: gtk::Box,
    row: gtk::Widget,
    /// The first placement is where it already was, not a move from the
    /// corner: there is nothing to follow when the control first appears.
    first: Cell<bool>,
    /// For a control that is drawn again on every pick: where its white
    /// stood is kept under this name, and the next control's first
    /// placement slides from there.
    key: Option<String>,
}

impl Chosen {
    /// `class` is the mark's own CSS class, so each control dresses its
    /// white itself (its colour, its radius, its shadow).
    pub fn around(row: &impl IsA<gtk::Widget>, class: &str) -> Rc<Self> {
        let mark = gtk::Box::new(gtk::Orientation::Vertical, 0);
        mark.add_css_class(class);
        mark.set_halign(gtk::Align::Start);
        mark.set_valign(gtk::Align::Start);
        mark.set_opacity(0.0);
        let holder = gtk::Overlay::new();
        holder.set_child(Some(&mark));
        holder.add_overlay(row);
        holder.set_measure_overlay(row, true);
        Rc::new(Self {
            holder,
            mark,
            row: row.clone().upcast(),
            first: Cell::new(true),
            key: None,
        })
    }

    /// The same, for a control rebuilt whenever it is used (a page that
    /// redraws on every change): SwiftUI matches the old white to the new
    /// one across the redraw, and so does this, by `key`.
    pub fn keyed(row: &impl IsA<gtk::Widget>, class: &str, key: &str) -> Rc<Self> {
        let me = Self::around(row, class);
        let mut me = Rc::try_unwrap(me).ok().expect("just made");
        me.key = Some(key.to_string());
        Rc::new(me)
    }

    fn keep(&self, at: (i32, i32)) {
        if let Some(k) = &self.key {
            remember(k, at);
        }
    }

    /// Nothing is chosen (a search over the rail, say): no white at all.
    pub fn none(&self) {
        motion_run::cancel(&self.mark, "chosen");
        self.mark.set_opacity(0.0);
        self.first.set(true);
    }

    /// Put the white where `button` stands. `curve` is the control's own
    /// animation; with Reduce animations on it is `None` and the white is
    /// simply there.
    pub fn at(&self, button: &impl IsA<gtk::Widget>, curve: Option<motion_run::Curve>) {
        // Not laid out yet: its bounds would be GTK's placeholder (a few
        // points up and left of the corner), and a keyed white would keep
        // that as where it stood.
        if button.as_ref().width() < 1 || !button.as_ref().is_mapped() {
            return;
        }
        let Some(bounds) = button.as_ref().compute_bounds(&self.holder) else {
            return;
        };
        if bounds.width() < 1.0 || bounds.height() < 1.0 {
            return;
        }
        self.mark.set_opacity(1.0);
        self.mark
            .set_size_request(bounds.width() as i32, bounds.height() as i32);
        let (to_x, to_y) = (f64::from(bounds.x()), f64::from(bounds.y()));
        if self.first.replace(false) {
            match self.key.as_deref().and_then(recalled) {
                // A control drawn again: its white comes from where the
                // last one stood.
                Some((x, y)) if curve.is_some() => {
                    self.mark.set_margin_start(x);
                    self.mark.set_margin_top(y);
                }
                _ => {
                    motion_run::cancel(&self.mark, "chosen");
                    self.mark.set_margin_start(to_x as i32);
                    self.mark.set_margin_top(to_y as i32);
                    self.keep((to_x as i32, to_y as i32));
                    return;
                }
            }
        }
        let from_x = f64::from(self.mark.margin_start());
        let from_y = f64::from(self.mark.margin_top());
        let (dx, dy) = (to_x - from_x, to_y - from_y);
        let mark = self.mark.clone();
        let key = self.key.clone();
        self.keep((to_x as i32, to_y as i32));
        motion_run::run(&self.mark, "chosen", curve, 0.0, 1.0, move |_, travel| {
            let at = (
                (from_x + dx * travel).round() as i32,
                (from_y + dy * travel).round() as i32,
            );
            mark.set_margin_start(at.0);
            mark.set_margin_top(at.1);
            // Mid-slide, a redraw takes over from here, not from the end.
            if let Some(k) = &key {
                remember(k, at);
            }
        });
    }

    /// The same, but for a row that has only just been built or shown: GTK
    /// gives a widget its place during the layout pass, so until that pass
    /// has run a button's bounds are nonsense (a grid that has not been laid
    /// out hands back 16x16 at -8,-8). Waits one paint, as
    /// `RowPositions::settle` does, and puts the white where the button
    /// landed.
    pub fn when_laid_out(
        self: &Rc<Self>,
        button: &impl IsA<gtk::Widget>,
        curve: Option<motion_run::Curve>,
    ) {
        let button = button.clone().upcast::<gtk::Widget>();
        if self.row.width() > 0 && button.width() > 0 {
            self.at(&button, curve);
            return;
        }
        let Some(clock) = self.holder.frame_clock() else {
            // Not on screen yet (a control built before it is put in its
            // page): wait for it to be, then for its first layout.
            if !self.holder.is_mapped() {
                let me = self.clone();
                let once = Rc::new(RefCell::new(None));
                let own = once.clone();
                *once.borrow_mut() = Some(self.holder.connect_map(move |holder| {
                    if let Some(id) = own.borrow_mut().take() {
                        holder.disconnect(id);
                    }
                    me.when_laid_out(&button, curve);
                }));
                return;
            }
            self.at(&button, curve);
            return;
        };
        let me = self.clone();
        let handler = Rc::new(RefCell::new(None));
        let own = handler.clone();
        *handler.borrow_mut() = Some(clock.connect_after_paint(move |clock| {
            if let Some(id) = own.borrow_mut().take() {
                clock.disconnect(id);
            }
            me.at(&button, curve);
        }));
        self.holder.queue_allocate();
    }

    /// Where the white stands, for the probe and for tests.
    pub fn reading(&self) -> (i32, i32, i32, i32, f64) {
        (
            self.mark.margin_start(),
            self.mark.margin_top(),
            self.mark.width(),
            self.mark.height(),
            self.mark.opacity(),
        )
    }

    /// The row the white sits behind.
    pub fn row(&self) -> &gtk::Widget {
        &self.row
    }
}
