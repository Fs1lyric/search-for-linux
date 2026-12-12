//! Port of Hidden.swift (HiddenPanel, HiddenPanelPlace) and the Browser side
//! it calls (hereHost, hereVeils, peek, stopPeeking, restore, restoreAll,
//! reveil, hiddenPanelSpot): what you have taken off this site, and the way
//! back.
//!
//! A list of selectors is not something anyone can read. So resting the
//! pointer on a row puts that one thing back on the page, outlined, and
//! scrolls to it — you decide what to restore by looking at it, not by
//! decoding its name.

use crate::browser::BrowserRef;
use crate::curtain::{self, Veil};
use crate::plate;
use gtk::prelude::*;
use std::cell::{Cell, RefCell};
use std::rc::{Rc, Weak};

const WIDTH: f64 = 380.0;
const MARGIN: f64 = 14.0;

/// Where the panel opens: the top left when more of what was hidden here sat
/// on the right of the page, as noted when it was hidden, so the panel isn't
/// over the very thing a row brings back; else the top right.
pub fn leading(veils: &[Veil]) -> bool {
    let sides: Vec<&str> = veils
        .iter()
        .filter_map(|v| v.note.as_deref().and_then(|n| n.split(' ').next_back()))
        .collect();
    sides.iter().filter(|s| **s == "right").count() > sides.iter().filter(|s| **s == "left").count()
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Spot {
    pub leading: bool,
    pub offset: (f64, f64),
}

fn strip() -> f64 {
    crate::design::metrics::strip(
        crate::prefs::with(|p| p.compact_strip()),
        crate::prefs::with(|p| p.sidebar()),
    )
}

/// The offset from its corner, moved, with the panel still in the room:
/// across to the other edge at most, and its top never above the strip nor
/// lower than a title's height from the bottom.
pub fn kept(spot: Spot, moved: (f64, f64), room: (f64, f64), strip: f64) -> (f64, f64) {
    let across = (room.0 - WIDTH - 2.0 * MARGIN).max(0.0);
    let x = spot.offset.0 + moved.0;
    let y = spot.offset.1 + moved.1;
    (
        if spot.leading {
            x.max(0.0).min(across)
        } else {
            x.max(-across).min(0.0)
        },
        y.max(-strip).min((room.1 - strip - 8.0 - 60.0).max(0.0)),
    )
}

/// Browser.hereHost.
pub fn here_host(b: &BrowserRef) -> Option<String> {
    curtain::host(b.active().and_then(|t| t.address()).as_deref())
}

/// Browser.hereVeils.
pub fn here_veils(b: &BrowserRef) -> Vec<Veil> {
    let host = here_host(b);
    curtain::with(|c| c.veils(host.as_deref()))
}

fn escape(text: &str) -> String {
    text.replace('\\', "\\\\")
        .replace('`', "\\`")
        .replace('$', "\\$")
}

/// Browser.peek: that one thing back, outlined.
pub fn peek(b: &BrowserRef, veil: &Veil) {
    let Some(tab) = b.active() else { return };
    let host = here_host(b);
    let css = curtain::with(|c| c.css(host.as_deref(), Some(&veil.selector)));
    tab.in_search(&format!(
        "window.__officeVeil && window.__officeVeil.peek(`{}`, `{}`)",
        escape(&css),
        escape(&veil.target())
    ));
}

/// Browser.stopPeeking: the page back the way it was.
pub fn stop_peeking(b: &BrowserRef) {
    let Some(tab) = b.active() else { return };
    let host = here_host(b);
    let css = curtain::with(|c| c.css(host.as_deref(), None));
    tab.in_search(&format!(
        "window.__officeVeil && window.__officeVeil.unpeek(`{}`)",
        escape(&css)
    ));
}

/// A site's hidden things as they now stand, into every open page of it and
/// the next page each loads, in every window (Browser.reveil).
fn reveil(host: &str) {
    for w in crate::windows::all() {
        let b = &w.browser;
        let mut tabs = b.tabs.borrow().clone();
        for (parked, _) in b.parked.borrow().values() {
            tabs.extend(parked.iter().cloned());
        }
        for tab in tabs {
            if curtain::host(tab.address().as_deref()).as_deref() != Some(host) {
                continue;
            }
            if tab.built().is_some() {
                tab.apply_veils();
            } else {
                tab.rearm();
            }
        }
    }
}

/// The panel over the page and the window's side of it.
pub struct Hidden {
    pub root: gtk::Fixed,
    browser: BrowserRef,
    /// True while the list of what is hidden here is up (Browser.reviewing).
    pub reviewing: Cell<bool>,
    /// Where it was last dragged in this window (Browser.hiddenPanelSpot).
    spot: Cell<Option<Spot>>,
    /// The corner picked as it opened, kept while it is up.
    opened: Cell<bool>,
    drag: Cell<(f64, f64)>,
    panel: RefCell<Option<gtk::Widget>>,
    me: RefCell<Weak<Hidden>>,
}

pub type HiddenRef = Rc<Hidden>;

impl Hidden {
    pub fn new(browser: &BrowserRef) -> HiddenRef {
        let root = gtk::Fixed::new();
        root.set_can_target(true);
        root.set_visible(false);
        let h = Rc::new(Hidden {
            root,
            browser: browser.clone(),
            reviewing: Cell::new(false),
            spot: Cell::new(None),
            opened: Cell::new(false),
            drag: Cell::new((0.0, 0.0)),
            panel: RefCell::new(None),
            me: RefCell::new(Weak::new()),
        });
        *h.me.borrow_mut() = Rc::downgrade(&h);
        // A tab in front that's another site: the list follows it.
        let me = Rc::downgrade(&h);
        browser.watch(move |_, e| {
            if let Some(h) = me.upgrade()
                && h.reviewing.get()
                && matches!(e, crate::browser::Event::Active)
            {
                h.rebuild();
            }
        });
        h
    }

    /// View › Hidden on This Site….
    pub fn toggle(&self) {
        self.set_reviewing(!self.reviewing.get());
    }

    pub fn set_reviewing(&self, on: bool) {
        if on == self.reviewing.get() {
            return;
        }
        self.reviewing.set(on);
        if on {
            self.opened.set(leading(&here_veils(&self.browser)));
            self.rebuild();
            crate::motion_run::fade_visible(
                &self.root,
                true,
                crate::design::motion::settle_curve(),
            );
            if let Some(panel) = self.panel.borrow().as_ref() {
                crate::motion_run::show_scaled(
                    panel,
                    true,
                    0.97,
                    crate::motion_run::Anchor::Top,
                    crate::design::motion::settle_curve(),
                );
            }
        } else {
            stop_peeking(&self.browser);
            let root = self.root.clone();
            let panel = self.panel.clone();
            crate::motion_run::fade_out_then(
                &self.root,
                crate::design::motion::settle_curve(),
                move || {
                    if let Some(p) = panel.borrow_mut().take() {
                        root.remove(&p);
                    }
                },
            );
        }
    }

    fn restore(&self, veil: &Veil) {
        let Some(host) = here_host(&self.browser) else {
            return;
        };
        curtain::with(|c| c.restore(&veil.selector, &host));
        reveil(&host);
        // The list itself, watched too: a row restored leaves it at once.
        self.rebuild();
    }

    fn restore_all(&self) {
        let Some(host) = here_host(&self.browser) else {
            return;
        };
        curtain::with(|c| c.restore_all(&host));
        reveil(&host);
        self.set_reviewing(false);
    }

    /// HiddenPanel's body, for the veils as they now stand.
    fn rebuild(&self) {
        if let Some(p) = self.panel.borrow_mut().take() {
            self.root.remove(&p);
        }
        let b = self.browser.clone();
        let me = self.me.borrow().clone();
        let host = here_host(&b);
        let veils = here_veils(&b);
        let close = {
            let me = me.clone();
            move || {
                if let Some(h) = me.upgrade() {
                    h.set_reviewing(false);
                }
            }
        };
        let p = plate::Plate::new(
            host.as_deref().unwrap_or("This page"),
            WIDTH as i32,
            false,
            close,
        );
        p.root.add_css_class("hidden-panel");
        if veils.is_empty() {
            let card = plate::card();
            card.append(&plate::nothing("Nothing is hidden here."));
            p.content.append(&card);
        } else {
            let col = gtk::Box::new(gtk::Orientation::Vertical, 6);
            col.append(&plate::caption(
                "Hidden on this site — rest on a line to see it",
            ));
            let card = plate::card();
            for (i, veil) in veils.iter().enumerate() {
                if i > 0 {
                    card.append(&plate::rule(None));
                }
                card.append(&self.row(veil));
            }
            let scroll = gtk::ScrolledWindow::new();
            scroll.set_policy(gtk::PolicyType::Never, gtk::PolicyType::Automatic);
            scroll.set_propagate_natural_height(true);
            scroll.set_propagate_natural_width(true);
            scroll.set_max_content_height(320);
            scroll.set_min_content_height(card.preferred_size().1.height().min(320));
            scroll.set_child(Some(&card));
            card.set_margin_bottom(2);
            col.append(&scroll);
            p.content.append(&col);
        }
        let root = self.root.clone();
        let hide = plate::pill("Hide something…", true, move || {
            let _ = root.activate_action("win.hide", None);
        });
        hide.set_tooltip_text(Some("Hide Something   ⇧Ctrl+H"));
        p.foot.append(&hide);
        if !veils.is_empty() {
            let me2 = me.clone();
            p.foot.append(&plate::pill("Restore all", false, move || {
                if let Some(h) = me2.upgrade() {
                    h.restore_all();
                }
            }));
        }
        p.show_foot();
        p.root.set_halign(gtk::Align::Fill);
        p.root.set_valign(gtk::Align::Start);
        // Leaving the panel puts the page back the way it was.
        let hover = gtk::EventControllerMotion::new();
        let b2 = b.clone();
        hover.connect_leave(move |_| stop_peeking(&b2));
        p.root.add_controller(hover);
        // A drag anywhere on it moves it, kept inside the window.
        let drag = gtk::GestureDrag::new();
        let m = me.clone();
        drag.connect_drag_update(move |_, dx, dy| {
            if let Some(h) = m.upgrade()
                && (dx.abs() >= 3.0 || dy.abs() >= 3.0 || h.drag.get() != (0.0, 0.0))
            {
                h.drag.set((dx, dy));
                h.place();
            }
        });
        let m = me.clone();
        drag.connect_drag_end(move |_, dx, dy| {
            if let Some(h) = m.upgrade() {
                let spot = h.spot_now();
                h.spot.set(Some(Spot {
                    leading: spot.leading,
                    offset: kept(spot, (dx, dy), h.room(), strip()),
                }));
                h.drag.set((0.0, 0.0));
                h.place();
            }
        });
        p.root.add_controller(drag);
        let w: gtk::Widget = p.root.upcast();
        self.root.put(&w, 0.0, 0.0);
        *self.panel.borrow_mut() = Some(w);
        self.place();
    }

    fn row(&self, veil: &Veil) -> gtk::Widget {
        let row = gtk::Box::new(gtk::Orientation::Horizontal, 10);
        row.add_css_class("hidden-row");
        let words = gtk::Box::new(gtk::Orientation::Vertical, 2);
        words.set_hexpand(true);
        let label = gtk::Label::new(Some(&veil.label));
        label.set_xalign(0.0);
        label.set_ellipsize(gtk::pango::EllipsizeMode::End);
        label.add_css_class("hidden-label");
        words.append(&label);
        if let Some(note) = veil.note.as_deref().filter(|n| !n.is_empty()) {
            let n = gtk::Label::new(Some(note));
            n.set_xalign(0.0);
            n.set_ellipsize(gtk::pango::EllipsizeMode::End);
            n.add_css_class("hidden-note");
            words.append(&n);
        }
        row.append(&words);
        let me = self.me.borrow().clone();
        let v = veil.clone();
        let restore = plate::quick("Restore", move || {
            if let Some(h) = me.upgrade() {
                h.restore(&v);
            }
        });
        restore.set_opacity(0.0);
        row.append(&restore);
        let hover = gtk::EventControllerMotion::new();
        let (r1, q1) = (row.clone(), restore.clone());
        let b = self.browser.clone();
        let v = veil.clone();
        hover.connect_enter(move |_, _, _| {
            r1.add_css_class("hovering");
            crate::motion_run::quick_opacity(&q1, 1.0);
            peek(&b, &v);
        });
        let (r2, q2) = (row.clone(), restore.clone());
        hover.connect_leave(move |_| {
            r2.remove_css_class("hovering");
            crate::motion_run::quick_opacity(&q2, 0.0);
        });
        row.add_controller(hover);
        row.upcast()
    }

    fn room(&self) -> (f64, f64) {
        (self.root.width() as f64, self.root.height() as f64)
    }

    fn spot_now(&self) -> Spot {
        self.spot.get().unwrap_or(Spot {
            leading: self.opened.get(),
            offset: (0.0, 0.0),
        })
    }

    /// HiddenPanelPlace: its corner, under the strip, moved as dragged.
    fn place(&self) {
        let Some(p) = self.panel.borrow().clone() else {
            return;
        };
        let room = self.room();
        let spot = self.spot_now();
        let (dx, dy) = kept(spot, self.drag.get(), room, strip());
        let x = if spot.leading {
            MARGIN + dx
        } else {
            room.0 - MARGIN - WIDTH + dx
        };
        let y = strip() + 8.0 + dy;
        self.root.move_(&p, x.max(0.0), y.max(0.0));
        // The room is known once the overlay has laid it out.
        if room.0 <= 0.0 {
            let me = self.me.borrow().clone();
            gtk::glib::idle_add_local_once(move || {
                if let Some(h) = me.upgrade()
                    && h.root.width() > 0
                {
                    h.place();
                }
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn veil(note: Option<&str>) -> Veil {
        Veil {
            selector: crate::ids::uuid(),
            label: "x".into(),
            note: note.map(String::from),
            date: 0.0,
            print: None,
            family: None,
        }
    }

    #[test]
    fn opens_away_from_where_the_hidden_things_sat() {
        assert!(!leading(&[]), "the right edge, as before");
        assert!(!leading(&[veil(Some("10×10 · top left")), veil(None)]));
        assert!(
            leading(&[veil(Some("10×10 · top right"))]),
            "a thing on the right: the left edge"
        );
        assert!(leading(&[
            veil(Some("1×1 · middle right")),
            veil(Some("1×1 · bottom right")),
            veil(Some("1×1 · top left"))
        ]));
        assert!(!leading(&[veil(Some("1×1 · top centre"))]));
    }

    #[test]
    fn dragged_stays_in_the_window() {
        let room = (1000.0, 700.0);
        let s = 52.0;
        let right = Spot {
            leading: false,
            offset: (0.0, 0.0),
        };
        assert_eq!(kept(right, (-200.0, 100.0), room, s), (-200.0, 100.0));
        assert_eq!(
            kept(right, (500.0, 0.0), room, s).0,
            0.0,
            "no further right than its corner"
        );
        assert_eq!(
            kept(right, (-5000.0, 0.0), room, s).0,
            -(1000.0 - 380.0 - 28.0),
            "across to the left edge at most"
        );
        let left = Spot {
            leading: true,
            offset: (50.0, 0.0),
        };
        assert_eq!(kept(left, (-500.0, 0.0), room, s).0, 0.0);
        assert!(
            kept(left, (0.0, 5000.0), room, s).1 < 700.0,
            "its title stays in the window"
        );
    }
}
