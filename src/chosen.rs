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
use std::cell::Cell;
use std::rc::Rc;

pub struct Chosen {
    /// The row, with the white behind it: put this where the row went.
    pub holder: gtk::Overlay,
    mark: gtk::Box,
    row: gtk::Widget,
    /// The first placement is where it already was, not a move from the
    /// corner: there is nothing to follow when the control first appears.
    first: Cell<bool>,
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
        })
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
        let from_x = f64::from(self.mark.margin_start());
        let from_y = f64::from(self.mark.margin_top());
        if self.first.replace(false) {
            motion_run::cancel(&self.mark, "chosen");
            self.mark.set_margin_start(to_x as i32);
            self.mark.set_margin_top(to_y as i32);
            return;
        }
        let (dx, dy) = (to_x - from_x, to_y - from_y);
        let mark = self.mark.clone();
        motion_run::run(&self.mark, "chosen", curve, 0.0, 1.0, move |_, travel| {
            mark.set_margin_start((from_x + dx * travel).round() as i32);
            mark.set_margin_top((from_y + dy * travel).round() as i32);
        });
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
