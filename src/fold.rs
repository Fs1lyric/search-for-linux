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
//! Folding away, the page is given the column's room first and the column
//! slides once WebKit has drawn the page at that size; the room it hasn't
//! drawn yet is covered in the page's colour (fold_cover.rs).
//!
//! Not ported: the overshoot past
//! a window that isn't against the screen's edge (Wayland says nothing of a
//! pointer outside the window).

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

fn slide_x(progress: f64, width: i32) -> i32 {
    ((progress - 1.0) * f64::from(width)).round() as i32
}

fn fold_frame(
    sidebar: bool,
    progress: f64,
    column: i32,
    strip: i32,
    width: i32,
    height: i32,
) -> gtk::gdk::Rectangle {
    if sidebar {
        gtk::gdk::Rectangle::new(slide_x(progress, column), 0, column, height)
    } else {
        gtk::gdk::Rectangle::new(0, slide_x(progress, strip), width, strip)
    }
}

pub struct Fold {
    /// Beside the page: the column's place in the window.
    paned: gtk::Paned,
    strip: gtk::Widget,
    column: gtk::Box,
    /// Out over the page while folded: the column slides in this.
    progress: Rc<Cell<f64>>,
    holder: gtk::Box,
    edge: gtk::Box,
    over: gtk::Overlay,
    side: gtk::Widget,
    pub folded: Cell<bool>,
    pub peeking: Cell<bool>,
    /// Folded, the column waiting for the page to be drawn at its new size
    /// before it slides (Fold.swift `foldingAway`, `foldTicket`).
    folding_away: Cell<bool>,
    ticket: Cell<u64>,
    away: RefCell<Option<gtk::glib::SourceId>>,
    browser: crate::browser::BrowserRef,
    /// The page, whose edge follows the column or the strip as it docks or
    /// goes (page_hold.rs).
    hold: Rc<crate::page_hold::PageHold>,
}

impl Fold {
    /// `over`: the window's overlay, over the page, where the folded column
    /// comes out.
    pub fn new(
        browser: &crate::browser::BrowserRef,
        paned: &gtk::Paned,
        side: &gtk::Widget,
        strip: &gtk::Widget,
        column: &gtk::Box,
        over: &gtk::Overlay,
        hold: &Rc<crate::page_hold::PageHold>,
    ) -> Rc<Fold> {
        let holder = gtk::Box::new(gtk::Orientation::Vertical, 0);
        holder.add_css_class("fold-column");
        holder.set_visible(false);
        let progress = Rc::new(Cell::new(0.0));
        let edge = gtk::Box::new(gtk::Orientation::Vertical, 0);
        edge.add_css_class("fold-edge");
        edge.set_visible(false);
        over.add_overlay(&edge);
        over.add_overlay(&holder);
        // The column out over the page is as wide as it is beside the page,
        // whatever its titles would like.
        let r = holder.clone();
        let position = progress.clone();
        let hit = edge.clone();
        over.connect_get_child_position(move |o, child| {
            let sidebar = crate::prefs::with(|p| p.sidebar());
            if child == hit.upcast_ref::<gtk::Widget>() {
                return Some(fold_frame(sidebar, 1.0, EDGE, EDGE, o.width(), o.height()));
            }
            if child != r.upcast_ref::<gtk::Widget>() {
                return None;
            }
            let (column, strip) = crate::prefs::with(|p| {
                (
                    p.column_width() as i32,
                    crate::design::metrics::strip(p.compact_strip(), false) as i32,
                )
            });
            Some(fold_frame(
                sidebar,
                position.get(),
                column,
                strip,
                o.width(),
                o.height(),
            ))
        });
        let f = Rc::new(Fold {
            paned: paned.clone(),
            strip: strip.clone(),
            column: column.clone(),
            progress,
            holder,
            edge,
            over: over.clone(),
            side: side.clone(),
            folded: Cell::new(false),
            peeking: Cell::new(false),
            folding_away: Cell::new(false),
            ticket: Cell::new(0),
            away: RefCell::new(None),
            browser: browser.clone(),
            hold: hold.clone(),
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
        m.connect_motion(move |_, x, y| {
            let Some(f) = w.upgrade() else { return };
            if !f.folded.get()
                || f.peeking.get()
                || (if crate::prefs::with(|p| p.sidebar()) {
                    x
                } else {
                    y
                }) > EDGE as f64
            {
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
        self.holder.add_controller(m);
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
        if self.peeking.replace(out) == out {
            return;
        }
        self.slide(out, false, false);
    }

    /// The column's (or the strip's) room across the page's edge.
    fn room(sidebar: bool) -> f64 {
        crate::prefs::with(|p| {
            if sidebar {
                p.column_width()
            } else {
                crate::design::metrics::strip(p.compact_strip(), false)
            }
        })
    }

    /// `push`: the page's edge goes with the column, docking or going for
    /// good (Fold.swift: the page's frame on the same animation as the
    /// slide). Without it the column goes over the page and back.
    fn slide(&self, out: bool, dock: bool, push: bool) {
        self.holder.set_visible(true);
        let sidebar = crate::prefs::with(|p| p.sidebar());
        let room = Self::room(sidebar);
        let hold = self.hold.clone();
        if push {
            let size = hold.page_size();
            let to = if out || sidebar {
                size
            } else {
                (size.0, size.1 + room as i32)
            };
            hold.glide("fold", to);
        }
        let progress = self.progress.clone();
        let holder = self.holder.clone();
        let side = self.side.clone();
        let paned = self.paned.clone();
        let strip = self.strip.clone();
        let column = self.column.clone();
        crate::motion_run::run(
            &self.over,
            "fold",
            crate::design::motion::folding(out),
            progress.get(),
            if out { 1.0 } else { 0.0 },
            move |overlay, value| {
                progress.set(value);
                overlay.queue_allocate();
                if push {
                    let inset = crate::page_hold::inset_at(room, value);
                    if sidebar {
                        hold.set_inset(inset, 0.0);
                    } else {
                        hold.set_inset(0.0, inset);
                    }
                }
                if !out && value == 0.0 {
                    holder.set_visible(false);
                    if push {
                        hold.landed("fold");
                    }
                } else if dock
                    && value == 1.0
                    && side.parent().as_ref() == Some(holder.upcast_ref())
                {
                    holder.remove(&strip);
                    column.prepend(&strip);
                    holder.remove(&side);
                    paned.set_start_child(Some(&side));
                    paned.set_position(crate::prefs::with(|p| p.column_width()) as i32);
                    holder.set_visible(false);
                    hold.landed("fold");
                }
            },
        );
    }

    /// ⌘S. The column out of the way, or back. Out over the page already
    /// (the pointer brought it): it stays where it is, beside the page now.
    pub fn toggle(self: &Rc<Self>) {
        self.set_folded(!self.folded.get());
    }

    pub fn set_folded(self: &Rc<Self>, folded: bool) {
        if self.folded.get() == folded {
            return;
        }
        self.cancel_away();
        self.ticket.set(self.ticket.get() + 1);
        // Pressed again before the column went: it stays.
        let was_going = self.folding_away.replace(false);
        // Going away, what the page grows into wears its own colour until
        // WebKit has drawn it there.
        let pages = crate::fold_cover::shown_pages(&self.browser);
        if folded && !was_going {
            crate::fold_cover::cover(&self.over, &pages);
        }
        self.folded.set(folded);
        self.peeking.set(false);
        crate::store::settings().set(KEY, folded);
        crate::prefs::told(KEY);
        self.edge.set_visible(folded);
        if folded && self.paned.start_child().as_ref() == Some(&self.side) {
            self.paned.set_start_child(gtk::Widget::NONE);
            self.column.remove(&self.strip);
            self.holder.append(&self.strip);
            self.holder.append(&self.side);
            self.progress.set(1.0);
        }
        // Going away, the page is given the column's room first, and the
        // column slides only once WebKit has drawn the page at that size.
        let sidebar = crate::prefs::with(|p| p.sidebar());
        if folded && sidebar && crate::design::motion::folding(false).is_some() && !pages.is_empty()
        {
            self.folding_away.set(true);
            self.holder.set_visible(true);
            let ticket = self.ticket.get();
            let me = Rc::downgrade(self);
            crate::fold_cover::drawn(&pages, 0.12, move || {
                let Some(me) = me.upgrade() else { return };
                if me.ticket.get() != ticket || !me.folding_away.replace(false) {
                    return;
                }
                me.slide(false, false, false);
            });
            return;
        }
        // The strip going for good: the page's top goes up with it.
        self.slide(!folded, !folded, !folded || !sidebar);
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn folded_strip_slides_from_the_top() {
        let frame = super::fold_frame(false, 0.5, 240, 52, 1100, 700);
        assert_eq!(
            (frame.x(), frame.y(), frame.width(), frame.height()),
            (0, -26, 1100, 52)
        );
    }

    #[test]
    fn sidebar_slide_preserves_spring_overshoot() {
        assert_eq!(super::slide_x(0.0, 200), -200);
        assert_eq!(super::slide_x(0.5, 200), -100);
        assert_eq!(super::slide_x(1.0, 200), 0);
        assert_eq!(super::slide_x(1.02, 200), 4);
    }
}
