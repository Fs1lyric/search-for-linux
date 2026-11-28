//! Port of Lights.swift: the window's buttons where a Mac app with a toolbar
//! has them, set in from the corner and centred in the strip's height,
//! without the toolbar.
//!
//! Linux: the title bar is hidden as upstream hides it, so the buttons are
//! the desktop's own (GtkWindowControls, following gtk-decoration-layout):
//! in the column's band, or at the start of the strip across the top. A
//! desktop that wants none (a tiling one, its layout empty) shows none.

use gtk::prelude::*;

/// Where the close button's centre goes, from the window's top left: x 26,
/// down the strip's middle.
pub const CENTRE_X: i32 = 26;

/// The buttons, for the band at the start of the column or the strip.
pub fn controls() -> gtk::Widget {
    let c = gtk::WindowControls::new(gtk::PackType::Start);
    c.add_css_class("lights");
    c.set_valign(gtk::Align::Center);
    // Nothing to show: no room taken either.
    let set = {
        let c = c.clone();
        move || c.set_visible(!c.is_empty())
    };
    set();
    c.connect_empty_notify(move |_| set());
    c.upcast()
}

/// The buttons at the end of the strip, for a layout that puts them there
/// (close on the right, as GNOME does).
pub fn end_controls() -> gtk::Widget {
    let c = gtk::WindowControls::new(gtk::PackType::End);
    c.add_css_class("lights");
    c.set_valign(gtk::Align::Center);
    let set = {
        let c = c.clone();
        move || c.set_visible(!c.is_empty())
    };
    set();
    c.connect_empty_notify(move |_| set());
    c.upcast()
}

/// Lights, vertical (SideIcons.swift's band): the window's buttons one over
/// the other, for the column of icons, which has no room for them in a
/// row. GTK's window controls only lie in a row, so these are the window's
/// own actions as buttons.
pub fn stacked() -> gtk::Widget {
    let b = gtk::Box::new(gtk::Orientation::Vertical, 4);
    b.add_css_class("lights-stacked");
    b.set_halign(gtk::Align::Center);
    b.set_margin_top(8);
    for (icon, action, tip) in [
        ("window-close-symbolic", "window.close", "Close"),
        ("window-minimize-symbolic", "window.minimize", "Minimize"),
        (
            "window-maximize-symbolic",
            "window.toggle-maximized",
            "Zoom",
        ),
    ] {
        let d = gtk::Button::from_icon_name(icon);
        d.add_css_class("light");
        d.set_tooltip_text(Some(tip));
        d.set_action_name(Some(action));
        b.append(&d);
    }
    b.upcast()
}
