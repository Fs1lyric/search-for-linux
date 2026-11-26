//! Port of Dialogs.swift (the first part): the small questions a window asks.

use gtk::prelude::*;

/// A sheet with one line to type in, OK and Cancel.
pub fn ask_text(parent: &impl IsA<gtk::Window>, title: &str, now: &str, done: impl Fn(&str) + 'static) {
    let w = gtk::Window::builder().transient_for(parent).modal(true).title(title).resizable(false).build();
    w.add_css_class("search");
    let b = gtk::Box::new(gtk::Orientation::Vertical, 12);
    b.set_margin_top(18);
    b.set_margin_bottom(18);
    b.set_margin_start(18);
    b.set_margin_end(18);
    let head = gtk::Label::new(Some(title));
    head.set_xalign(0.0);
    head.add_css_class("failure-head");
    let entry = gtk::Entry::new();
    entry.set_text(now);
    entry.set_width_chars(36);
    let row = gtk::Box::new(gtk::Orientation::Horizontal, 8);
    row.set_halign(gtk::Align::End);
    let cancel = gtk::Button::with_label("Cancel");
    let ok = gtk::Button::with_label("OK");
    ok.add_css_class("plain-button");
    row.append(&cancel);
    row.append(&ok);
    b.append(&head);
    b.append(&entry);
    b.append(&row);
    w.set_child(Some(&b));
    let done = std::rc::Rc::new(done);
    let (w1, e1, d1) = (w.clone(), entry.clone(), done.clone());
    ok.connect_clicked(move |_| {
        d1(&e1.text());
        w1.close();
    });
    let (w1, d1) = (w.clone(), done.clone());
    entry.connect_activate(move |e| {
        d1(&e.text());
        w1.close();
    });
    let w1 = w.clone();
    cancel.connect_clicked(move |_| w1.close());
    w.present();
}
