//! Port of Fetching.swift's FetchDoor and DownloadsFloat: the downloads
//! button at the foot of the column, and the card of downloads that hangs
//! beside it (Settings › Downloads › Open Downloads › Floating by the
//! button).
//!
//! Upstream's card is a small window of its own, so that it never takes the
//! keys from the page and a click on it is only a click. A GTK popover is
//! that here: it hangs off the button, the page keeps the keyboard, and a
//! click anywhere else, Escape or the button again puts it away.
//!
//! The button is there while a download is coming in, for a few seconds
//! after the last one lands (fetching::LINGER), always with Settings ›
//! Downloads › Always show the downloads button, and while its own card
//! hangs — ⇧⌘J asks for the card with nothing coming in, and the card needs
//! a button to hang from.

use crate::browser::{BrowserRef, Event};
use crate::fetching;
use gtk::prelude::*;
use std::rc::Rc;

/// Whether the button is in the row at all (FetchDoor.shows).
pub fn shows(hanging: bool) -> bool {
    fetching::showing()
        || !fetching::entries().is_empty()
        || crate::prefs::with(|p| p.always_shows_downloads())
        || hanging
}

/// The button, with the card that hangs off it.
pub fn door(browser: &BrowserRef) -> gtk::Widget {
    let button = crate::stage::door("document-save-symbolic", "Downloads");
    let pop = gtk::Popover::new();
    pop.add_css_class("downloads-float");
    pop.set_parent(&button);
    pop.set_position(gtk::PositionType::Top);
    // It never takes the keyboard: the page keeps it, as upstream's panel
    // does with becomesKeyOnlyIfNeeded.
    pop.set_autohide(true);
    pop.set_can_focus(false);
    let b = browser.clone();
    button.connect_clicked(move |_| b.show_downloads(true));
    let b = browser.clone();
    pop.connect_closed(move |_| b.set_downloads_hanging(false));

    let draw = {
        let button = button.clone();
        let pop = pop.clone();
        move |browser: &BrowserRef| {
            let hanging = browser.downloads_hanging();
            // The button arrives and leaves the way upstream's does:
            // .transition(.scale(scale: 0.6).combined(with: .opacity)) on
            // Motion.quick.
            crate::motion_run::show_scaled(
                &button,
                shows(hanging),
                0.6,
                crate::motion_run::Anchor::Center,
                crate::design::motion::quick_curve(),
            );
            pulse(&button);
            set_icon(&button);
            if !hanging || !button.is_visible() {
                pop.popdown();
                return;
            }
            let b = browser.clone();
            let close: Rc<dyn Fn()> = Rc::new(move || b.set_downloads_hanging(false));
            let list = crate::recall::downloads_panel(true, Some(close));
            // Beside a button at the column's foot, on the side away from
            // the column's own edge: upstream's .trailing, or .leading with
            // the column on the right.
            let edge = if crate::prefs::with(|p| p.side_position())
                == crate::prefs::SidebarPosition::Right
            {
                Edge::Leading
            } else {
                Edge::Trailing
            };
            pop.set_position(match edge {
                Edge::Leading => gtk::PositionType::Left,
                Edge::Trailing => gtk::PositionType::Right,
                Edge::Top => gtk::PositionType::Bottom,
                Edge::Bottom => gtk::PositionType::Top,
            });
            let (card, _) = size(&button, &list, edge);
            list.set_size_request(card.w.round() as i32, card.h.round() as i32);
            pop.set_child(Some(&list));
            // Another window's card goes as this one comes in, as upstream's
            // show() clears the one it finds hanging.
            hang(browser, &pop);
            pop.popup();
        }
    };
    draw(browser);
    let weak = Rc::downgrade(browser);
    let again = draw.clone();
    browser.watch(move |_, e| {
        let Some(browser) = weak.upgrade() else {
            return;
        };
        if matches!(e, Event::Downloads) {
            again(&browser);
        }
    });
    // A download starting or ending brings the button in and takes it away.
    let weak = Rc::downgrade(browser);
    let again = draw.clone();
    fetching::watch(move || {
        let Some(browser) = weak.upgrade() else {
            return;
        };
        again(&browser);
    });
    // A download landing or the list cleared while the card hangs: it is
    // drawn again, so it grows or shrinks to what it lists (upstream's
    // loot.$kept and fetches.$entries sinks, which call place(animated:)).
    let weak = Rc::downgrade(browser);
    crate::loot::with(|l| {
        l.on_change(move || {
            let Some(browser) = weak.upgrade() else {
                return;
            };
            if browser.downloads_hanging() {
                draw(&browser);
            }
        })
    });
    button.upcast()
}

/// How wide and how tall the card is drawn: as wide as the side panel, as
/// tall as what it lists up to half the window, worked out by `layout` from
/// the button and the window it is in.
///
/// GTK places a popover itself, so only the card's own size comes from
/// upstream's geometry; the window's margin around it is the popover's own
/// shadow and arrow.
fn size(button: &gtk::Button, list: &gtk::Widget, edge: Edge) -> (Rect, Rect) {
    let width = crate::prefs::with(|p| p.side_panel_width());
    let root = button.root();
    let (window_width, window_height) = match root.as_ref() {
        Some(r) => (r.width() as f64, r.height() as f64),
        None => (1180.0, 780.0),
    };
    let gap = crate::design::metrics::CARD_GAP;
    let room = Rect::new(
        gap,
        gap,
        (window_width - 2.0 * gap).max(1.0),
        (window_height - 2.0 * gap).max(1.0),
    );
    // Where the button sits in the window, in upstream's points: y upwards.
    let spot = button
        .compute_bounds(
            root.as_ref()
                .map(|r| r.upcast_ref::<gtk::Widget>())
                .unwrap_or(button.upcast_ref()),
        )
        .map(|b| {
            Rect::new(
                b.x() as f64,
                window_height - (b.y() + b.height()) as f64,
                b.width() as f64,
                b.height() as f64,
            )
        })
        .unwrap_or(Rect::new(10.0, 10.0, 26.0, 26.0));
    // How tall the card would be to show all it lists, at that width
    // (DownloadsFloat.height(of:width:)): GTK's own measurement stands in
    // for upstream's NSHostingView.fittingSize.
    let (_, natural, _, _) = list.measure(gtk::Orientation::Vertical, width.round() as i32);
    layout(edge, spot, room, width, window_height, Some(natural as f64))
}

// The card hanging now, for `hide_for` to put away and for a card coming in
// to clear.
thread_local! {
    static HANGING: std::cell::RefCell<Option<(std::rc::Weak<crate::browser::Browser>, gtk::Popover)>> =
        const { std::cell::RefCell::new(None) };
}

/// This window's card is the one hanging: any other window's goes.
fn hang(browser: &BrowserRef, pop: &gtk::Popover) {
    let held = HANGING.with(|h| h.borrow().clone());
    if let Some((owner, other)) = held
        && other != *pop
    {
        other.popdown();
        if let Some(owner) = owner.upgrade() {
            owner.set_downloads_hanging(false);
        }
    }
    HANGING.with(|h| *h.borrow_mut() = Some((Rc::downgrade(browser), pop.clone())));
}

/// DownloadsFloat.hide(for:animated:): only the card shown for `browser` —
/// another window's stays.
pub fn hide_for(browser: &BrowserRef) {
    HANGING.with(|h| {
        let held = h.borrow().clone();
        if let Some((owner, pop)) = held
            && owner.upgrade().is_some_and(|o| Rc::ptr_eq(&o, browser))
        {
            pop.popdown();
        }
    });
}

/// The pulse the button gives as a download begins (FetchDoor.pulse): how
/// big it swells, how long it takes to get there, and how long to come back.
/// A quick file's ring is gone before anyone looks, so the swell is what
/// says a download started at all. Nothing with Reduce animations on.
pub fn pulse_shape(reduced: bool, light: bool) -> (f64, f64, f64) {
    let seconds = if light { 0.16 } else { 0.3 };
    (
        if reduced { 1.0 } else { 1.35 },
        seconds * 0.4,
        seconds * 0.6,
    )
}

thread_local! {
    /// How many downloads had begun when the button last pulsed, so each
    /// new one pulses once (upstream's `trigger: fetches.started`).
    static PULSED: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

/// Swell and settle, once per download that begins.
fn pulse(button: &gtk::Button) {
    let started = crate::fetching::started();
    if PULSED.with(|p| p.replace(started)) >= started {
        return;
    }
    let (peak, up, down) = pulse_shape(
        crate::design::motion::reduced(),
        crate::design::motion::light(),
    );
    if peak == 1.0 || !button.is_visible() {
        return;
    }
    let style = crate::motion_run::Transform::new(button.upcast_ref::<gtk::Widget>());
    let back = button.clone();
    crate::motion_run::run(
        button,
        "pulse",
        Some(crate::motion_run::Curve::EaseInOut(up)),
        1.0,
        peak,
        move |_, scale| {
            style.scaled(scale, crate::motion_run::Anchor::Center);
            if (scale - peak).abs() < 0.0001 {
                settle_pulse(&back, peak, down);
            }
        },
    );
}

/// The way back down from the swell.
fn settle_pulse(button: &gtk::Button, peak: f64, down: f64) {
    let style = crate::motion_run::Transform::new(button.upcast_ref::<gtk::Widget>());
    crate::motion_run::run(
        button,
        "pulse-back",
        Some(crate::motion_run::Curve::EaseInOut(down)),
        peak,
        1.0,
        move |_, scale| style.scaled(scale, crate::motion_run::Anchor::Center),
    );
}

/// An arrow at rest, the circle while a file comes in, and the arrow alone
/// for the moment after the last one lands (FetchDoor's body).
fn set_icon(button: &gtk::Button) {
    let icon = if !fetching::showing() {
        "document-save-symbolic"
    } else if fetching::done() {
        "go-down-symbolic"
    } else {
        "content-loading-symbolic"
    };
    button.set_icon_name(icon);
    match fetching::fraction() {
        Some(f) if fetching::showing() && !fetching::done() => button.set_tooltip_text(Some(
            &format!("Downloads — {}%", (f * 100.0).round() as i64),
        )),
        _ => button.set_tooltip_text(Some("Downloads")),
    }
}

// ---------------------------------------------------------------------------
// DownloadsFloat's geometry: where the card goes beside its button
// ---------------------------------------------------------------------------

use crate::popover_side::Rect;

/// The side of the button the card stands on: under a button in the row,
/// beside one in the column (upstream's SwiftUI `Edge`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Edge {
    Top,
    Bottom,
    Leading,
    Trailing,
}

/// The card's corner nearest the button, which it grows from
/// (DownloadsFloat.corner), as a unit point.
///
/// Nothing draws with it here: GTK grows a popover from its own arrow, so
/// upstream's scaleEffect anchor has no counterpart. Ported with its sums
/// and its test, for a card that one day animates itself.
#[allow(dead_code)]
pub fn corner(edge: Edge) -> (f64, f64) {
    match edge {
        Edge::Bottom => (1.0, 1.0),
        Edge::Trailing => (0.0, 0.0),
        Edge::Leading | Edge::Top => (1.0, 0.0),
    }
}

/// Room around the card, inside its window, for its shadow and for it to
/// grow into (DownloadsFloat.margin).
pub const MARGIN: f64 = 24.0;

/// What the card keeps from its button, which is also the window's margin on
/// that side: its shadow fades out inside it (DownloadsFloat.nearGap).
pub const NEAR_GAP: f64 = 18.0;

/// The margin on each side of the card, inside its window
/// (DownloadsFloat.insets): top, leading, bottom, trailing.
pub fn insets(edge: Edge) -> (f64, f64, f64, f64) {
    (
        if edge == Edge::Bottom {
            NEAR_GAP
        } else {
            MARGIN
        },
        if edge == Edge::Trailing {
            NEAR_GAP
        } else {
            MARGIN
        },
        if edge == Edge::Top { NEAR_GAP } else { MARGIN },
        if edge == Edge::Leading {
            NEAR_GAP
        } else {
            MARGIN
        },
    )
}

/// The least the card may be, either way (DownloadsFloat.layout's `least`).
const LEAST: f64 = 120.0;

/// Where the card goes, and its window with the margin around it, in the
/// same points `button` and `room` are given in, y upwards as upstream's
/// are, so these are upstream's own sums and its own tests
/// (DownloadsFloat.layout). `content`: how tall the card would be to show
/// everything (None: as tall as it may be).
///
/// Apart from the drawing so the rule — never over the button — holds for
/// every edge and every squeeze: short of room on the button's side the
/// card is smaller rather than pushed back onto it.
pub fn layout(
    edge: Edge,
    button: Rect,
    room: Rect,
    asked: f64,
    window_height: f64,
    content: Option<f64>,
) -> (Rect, Rect) {
    let gap = NEAR_GAP;
    let mut width = asked.min(240.0_f64.max(room.w));
    // As tall as what it lists, up to half the window; at most, enough for
    // its title, two downloads and its foot in a short window.
    let most = 170.0_f64.max(window_height / 2.0);
    let mut height = content
        .map(|c| c.ceil().min(most))
        .unwrap_or(most)
        .min(room.h);
    let mut card = match edge {
        Edge::Bottom => {
            height = LEAST.max(height.min(button.y - gap - room.y));
            Rect {
                x: button.x + button.w - width,
                y: button.y - gap - height,
                w: width,
                h: height,
            }
        }
        Edge::Top => {
            height = LEAST.max(height.min(room.y + room.h - (button.y + button.h) - gap));
            Rect {
                x: button.x + button.w - width,
                y: button.y + button.h + gap,
                w: width,
                h: height,
            }
        }
        Edge::Trailing => {
            width = LEAST.max(width.min(room.x + room.w - (button.x + button.w) - gap));
            Rect {
                x: button.x + button.w + gap,
                y: button.y,
                w: width,
                h: height,
            }
        }
        Edge::Leading => {
            width = LEAST.max(width.min(button.x - gap - room.x));
            Rect {
                x: button.x - gap - width,
                y: button.y,
                w: width,
                h: height,
            }
        }
    };
    // Kept inside the window along the card's own length.
    match edge {
        Edge::Bottom | Edge::Top => {
            card.x = card.x.min(room.x + room.w - card.w).max(room.x);
        }
        Edge::Trailing | Edge::Leading => {
            card.y = card.y.min(room.y + room.h - card.h).max(room.y);
        }
    }
    let (top, leading, bottom, trailing) = insets(edge);
    let window = Rect {
        x: card.x - leading,
        y: card.y - bottom,
        w: card.w + leading + trailing,
        h: card.h + top + bottom,
    };
    (card, window)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::popover_side::Rect;

    fn overlaps(a: Rect, b: Rect) -> bool {
        a.x < b.x + b.w && b.x < a.x + a.w && a.y < b.y + b.h && b.y < a.y + a.h
    }

    fn inside(outer: Rect, inner: Rect) -> bool {
        inner.x >= outer.x
            && inner.y >= outer.y
            && inner.x + inner.w <= outer.x + outer.w
            && inner.y + inner.h <= outer.y + outer.h
    }

    #[test]
    fn the_button_is_there_while_something_comes_in_or_its_card_hangs() {
        let was = crate::prefs::with(|p| p.always_shows_downloads());
        crate::prefs::with(|p| p.set_always_shows_downloads(false));
        // Nothing coming in, the button out of the row: away.
        assert_eq!(pulse_shape(false, false), (1.35, 0.3 * 0.4, 0.3 * 0.6));
        assert_eq!(pulse_shape(false, true), (1.35, 0.16 * 0.4, 0.16 * 0.6));
        assert_eq!(
            pulse_shape(true, false).0,
            1.0,
            "no swell with Reduce animations on"
        );
        assert!(!shows(false));
        // ⇧⌘J with nothing coming in: the card needs a button to hang from.
        assert!(shows(true));
        crate::prefs::with(|p| p.set_always_shows_downloads(true));
        assert!(shows(false), "always on, whatever is coming in");
        crate::prefs::with(|p| p.set_always_shows_downloads(was));
    }
    /// DownloadsOpeningTests.testTheFloatingCardNeverCoversItsButton: the
    /// card, and its window with it, keeps off the button at every edge, in
    /// a roomy window and a cramped one alike.
    #[test]
    fn the_floating_card_never_covers_its_button() {
        for (w, h) in [(1180.0, 780.0), (600.0, 420.0), (420.0, 300.0)] {
            let frame = Rect::new(0.0, 0.0, w, h);
            let room = Rect::new(8.0, 8.0, w - 16.0, h - 16.0);
            let door = (26.0, 26.0);
            let places = [
                (
                    "in the row",
                    Edge::Bottom,
                    Rect::new(frame.w - 60.0, frame.h - 34.0, door.0, door.1),
                ),
                (
                    "at the column's foot",
                    Edge::Trailing,
                    Rect::new(12.0, 10.0, door.0, door.1),
                ),
                (
                    "icons only, on the left",
                    Edge::Trailing,
                    Rect::new(9.0, 40.0, door.0, door.1),
                ),
                (
                    "icons only, on the right",
                    Edge::Leading,
                    Rect::new(frame.w - 35.0, 40.0, door.0, door.1),
                ),
            ];
            for (name, edge, button) in places {
                let (card, window) = layout(edge, button, room, 380.0, frame.h, None);
                let place = format!("{name} in {}x{}", frame.w as i64, frame.h as i64);
                assert!(!overlaps(card, button), "the card over the button: {place}");
                assert!(
                    !overlaps(window, button),
                    "its window over the button: {place}"
                );
                assert!(inside(window, card), "{place}");
            }
        }
    }

    /// DownloadsOpeningTests.testTheFloatingCardFollowsWhatItLists: as tall
    /// as what it lists, up to half the window; an empty list is a short
    /// card, not a quarter of the window of nothing.
    #[test]
    fn the_floating_card_follows_what_it_lists() {
        let frame = Rect::new(0.0, 0.0, 1180.0, 780.0);
        let button = Rect::new(1120.0, 746.0, 26.0, 26.0);
        let card = |content: Option<f64>| {
            layout(
                Edge::Bottom,
                button,
                Rect::new(8.0, 8.0, frame.w - 16.0, frame.h - 16.0),
                380.0,
                780.0,
                content,
            )
            .0
        };
        assert_eq!(card(Some(150.0)).h, 150.0, "as tall as its list");
        assert_eq!(card(Some(149.2)).h, 150.0, "whole points");
        assert_eq!(card(Some(900.0)).h, 390.0, "half the window at most");
        assert_eq!(card(None).h, 390.0);
        assert_eq!(
            card(Some(40.0)).h,
            120.0,
            "never less than its title and a line"
        );
        assert_eq!(card(Some(150.0)).w, 380.0);
        let c = card(Some(150.0));
        assert_eq!(
            c.x + c.w,
            button.x + button.w,
            "its right edge with the button's"
        );
        assert_eq!(
            c.y + c.h,
            button.y - NEAR_GAP,
            "hanging from under the button"
        );
    }

    /// DownloadsOpeningTests.testTheFloatingCardHasRoomOnTheButtonsSide: its
    /// shadow and edge have room on every side, the button's too; its window
    /// reaches the button's edge, never over it.
    #[test]
    fn the_floating_card_has_room_on_the_buttons_side() {
        let room = Rect::new(8.0, 8.0, 1164.0, 764.0);
        let button = Rect::new(150.0, 10.0, 26.0, 26.0);
        let (card, window) = layout(Edge::Trailing, button, room, 380.0, 780.0, Some(200.0));
        assert!(card.x > window.x, "room for its shadow on its left");
        assert_eq!(
            window.x,
            button.x + button.w,
            "up to the button, not over it"
        );
        assert_eq!(card.y, button.y, "level with the button's bottom");
        assert_eq!(card.h, 200.0);
    }

    /// The corner it grows from is the one nearest its button.
    #[test]
    fn it_grows_from_the_corner_by_its_button() {
        assert_eq!(corner(Edge::Bottom), (1.0, 1.0));
        assert_eq!(corner(Edge::Trailing), (0.0, 0.0));
        assert_eq!(corner(Edge::Leading), (1.0, 0.0));
        assert_eq!(corner(Edge::Top), (1.0, 0.0));
    }
}
