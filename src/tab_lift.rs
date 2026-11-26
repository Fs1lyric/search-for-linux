//! Port of TabLift.swift: a tab carried off its row shows its icon and title
//! under the pointer, wherever the pointer goes. Upstream draws a small
//! window of its own that follows the pointer; GTK's drag icon is that
//! window, so the face is handed to the drag as its icon.

use crate::tab::TabRef;
use gtk::prelude::*;

pub const WIDTH: i32 = 180;
pub const LINE: i32 = 30;

/// What the carried tab looks like: its mark and title, 180×30 on the
/// ground with a hairline and 9-point corners.
pub fn face(tab: &TabRef) -> gtk::Widget {
    let b = gtk::Box::new(gtk::Orientation::Horizontal, 7);
    b.add_css_class("tab-lift");
    b.set_size_request(WIDTH, LINE);
    let mark = crate::side::mark(tab, 15);
    if tab.asleep() {
        mark.set_opacity(0.45);
    }
    b.append(&mark);
    let t = gtk::Label::new(Some(&tab.title()));
    t.set_ellipsize(gtk::pango::EllipsizeMode::End);
    t.set_xalign(0.0);
    t.set_hexpand(true);
    b.append(&t);
    b.upcast()
}

/// Carry `tab` on `source`'s drags.
pub fn carry(source: &gtk::DragSource, tab: &TabRef) {
    let tab = tab.clone();
    source.connect_drag_begin(move |s, drag| {
        let icon = gtk::DragIcon::for_drag(drag);
        icon.set_child(Some(&face(&tab)));
        let _ = s;
        // The pointer's place on the tab: 30 in, 15 down.
        drag.set_hotspot(30, 15);
    });
}
