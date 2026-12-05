//! Port of About.swift: Search › About Search — the mark, the name and the
//! version. Upstream also puts a What's New button under the version line
//! (idea 968); it waits on WhatsNew.swift.
//!
//! Upstream builds a window of its own because the standard AppKit panel
//! takes no button; here there is no standard panel at all, so the window
//! is the whole of it: 320 wide, the mark drawn from `design::logomark`
//! rather than an app icon file, and the copyright line under it. Shown
//! once — asked for again, the window that is up comes forward. Never in a
//! test run, as upstream: `view()` is what is read there.

use gtk::prelude::*;
use std::cell::RefCell;

thread_local! {
    static WINDOW: RefCell<Option<gtk::Window>> = const { RefCell::new(None) };
}

/// As the standard panel writes it: "Version 1.0.18 (202611221830)".
pub fn version_line() -> String {
    let version = env!("CARGO_PKG_VERSION");
    match option_env!("SEARCH_BUILD") {
        Some(build) if !build.is_empty() => format!("Version {version} ({build})"),
        _ => format!("Version {version}"),
    }
}

pub const COPYRIGHT: &str = "© Office Commun · Search";

/// Shown, or brought forward if it is already up.
pub fn show() {
    if crate::store::testing() {
        return;
    }
    if let Some(window) = WINDOW.with(|w| w.borrow().clone()) {
        window.present();
        return;
    }
    let window = gtk::Window::builder()
        .title("About Search")
        .resizable(false)
        .modal(false)
        .build();
    window.add_css_class("search");
    window.set_child(Some(&view()));
    window.connect_close_request(|_| {
        WINDOW.with(|w| *w.borrow_mut() = None);
        gtk::glib::Propagation::Proceed
    });
    WINDOW.with(|w| *w.borrow_mut() = Some(window.clone()));
    window.present();
}

pub fn close() {
    if let Some(window) = WINDOW.with(|w| w.borrow_mut().take()) {
        window.close();
    }
}

/// What the About window holds. Its own widget, so a test can read it.
pub fn view() -> gtk::Widget {
    let column = gtk::Box::new(gtk::Orientation::Vertical, 0);
    column.add_css_class("about");
    column.set_size_request(320, -1);

    let mark = gtk::DrawingArea::new();
    mark.set_content_width(72);
    mark.set_content_height(72);
    mark.set_margin_bottom(10);
    mark.set_halign(gtk::Align::Center);
    mark.set_draw_func(|area, cr, w, h| {
        let ink = crate::design::palette::INK.get(crate::style::dark());
        cr.set_source_rgba(ink.0, ink.1, ink.2, ink.3);
        crate::design::logomark::draw(cr, 0.0, 0.0, f64::from(w), f64::from(h));
        let _ = cr.fill();
        let _ = area;
    });
    column.append(&mark);

    let name = gtk::Label::new(Some("Search"));
    name.add_css_class("about-name");
    column.append(&name);

    let version = gtk::Label::new(Some(&version_line()));
    version.add_css_class("about-version");
    version.set_selectable(true);
    column.append(&version);

    // Upstream's What's New button under the version line, which brings
    // this version's card back (WhatsNew.showAgain).
    if crate::whats_new::current().is_some() {
        let button = crate::plate::quick("What's New…", crate::whats_new::show_again);
        button.set_halign(gtk::Align::Center);
        button.set_margin_top(10);
        column.append(&button);
    }

    let copyright = gtk::Label::new(Some(COPYRIGHT));
    copyright.add_css_class("about-copyright");
    copyright.set_margin_top(16);
    column.append(&copyright);
    column.upcast()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The line the standard panel writes, with the build when there is one.
    #[test]
    fn the_version_line_is_the_panels() {
        let line = version_line();
        assert!(line.starts_with("Version "), "{line}");
        assert!(line.contains(env!("CARGO_PKG_VERSION")));
    }

    /// The window never comes up in a test run; the view is what is read.
    #[test]
    fn a_test_run_puts_up_no_window() {
        crate::move_picked::tests::on_webkit(|| {
            show();
            assert!(WINDOW.with(|w| w.borrow().is_none()));
            let v = view();
            assert!(v.has_css_class("about"));
        });
    }
}
