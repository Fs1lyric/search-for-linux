//! Port of StatusLine.swift: where a link goes, shown at the foot of the
//! page while the pointer is on it (Settings › Browsing › Show links), in a
//! 26-high capsule at 12 points, never wider than 60% of the page or 640.

use gtk::prelude::*;
use std::cell::RefCell;
use webkit6::prelude::*;

pub struct StatusLine {
    pub root: gtk::Label,
    pending: RefCell<Option<gtk::glib::SourceId>>,
}

impl StatusLine {
    pub fn new() -> std::rc::Rc<StatusLine> {
        let root = gtk::Label::new(None);
        root.add_css_class("status-line");
        root.set_halign(gtk::Align::Start);
        root.set_valign(gtk::Align::End);
        root.set_margin_start(10);
        root.set_margin_bottom(10);
        root.set_ellipsize(gtk::pango::EllipsizeMode::Middle);
        root.set_max_width_chars(80);
        root.set_can_target(false);
        root.set_visible(false);
        std::rc::Rc::new(StatusLine {
            root,
            pending: RefCell::new(None),
        })
    }

    /// A page's pointer moved: over a link, its address after a moment;
    /// off it, nothing.
    pub fn watch(self: &std::rc::Rc<Self>, view: &webkit6::WebView) {
        let me = std::rc::Rc::downgrade(self);
        view.connect_mouse_target_changed(move |_, hit, _| {
            let Some(s) = me.upgrade() else { return };
            if let Some(id) = s.pending.borrow_mut().take() {
                id.remove();
            }
            let link: Option<String> = if hit.context_is_link() {
                hit.link_uri().map(|u| u.to_string())
            } else {
                None
            };
            match link {
                Some(uri) if crate::prefs::with(|p| p.shows_links()) => {
                    s.root.set_text(&crate::address::editable(&uri));
                    crate::motion_run::fade_visible(
                        &s.root,
                        true,
                        crate::design::motion::fade_curve(0.12),
                    );
                }
                _ => {
                    let owner = std::rc::Rc::downgrade(&s);
                    let id = gtk::glib::timeout_add_local_once(
                        std::time::Duration::from_millis(120),
                        move || {
                            if let Some(s) = owner.upgrade() {
                                s.pending.borrow_mut().take();
                                crate::motion_run::fade_visible(
                                    &s.root,
                                    false,
                                    crate::design::motion::fade_curve(0.12),
                                );
                            }
                        },
                    );
                    *s.pending.borrow_mut() = Some(id);
                }
            }
        });
    }
}
