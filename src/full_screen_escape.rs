//! Port of FullScreenEscape.swift: Escape pressed twice to leave full
//! screen, as in Arc — Settings › Videos › Press Esc twice to leave full
//! screen.
//!
//! WebKit leaves full screen on the first Escape it is given, before the
//! page's own listeners, so a video went at a touch of the key that was
//! meant for something else. With the switch on, the first press is kept
//! from the page and from WebKitGTK, its key-up too, and a reminder comes up
//! over the video; a second press in the same full screen goes on, and
//! WebKitGTK leaves. The second counts only within `WITHIN` of the first, by
//! the keys' own clock: a quick double press, never one saved up. Once the
//! time is up the count is back to nothing, the reminder goes, and the next
//! press is a first again. A key held down sends Escape again and again:
//! each is kept and none counts, as a press or as time. Leaving full screen
//! any other way, the page's own button, takes the reminder with it at once.
//!
//! Upstream's second case, a browser window in macOS full screen, is here
//! too: Escape in a window the desktop has in full screen with no page
//! filling it (`window.is_fullscreen()` and not `full_screen::immersed`)
//! counts the same way, and the second press takes the window out of full
//! screen itself, since nothing else on Linux does it on a key.
//!
//! **Where the key is caught.** Upstream reads the key in
//! ContentView.watchKeys, after Search's own Escape jobs — a find bar, the
//! address field, a peek, a panel — have passed it over. Here the watcher is
//! a Capture-phase controller on the page's own view: GTK walks the capture
//! phase from the window down to the widget holding the keys, so every one
//! of those jobs (each a controller on a widget above the page, or on a
//! widget of its own that has the keys) still gets the press first, and
//! WebKitGTK, which handles keys at the target phase, gets it last. A press
//! only ever reaches us while the page itself holds the keys, which is
//! upstream's `passes(_:to:)`.
//!
//! Not ported: `cameBack` and `handOver` (AppKit hands a key WebKit didn't
//! use back to the app; GTK has no such second pass), and the
//! `exitingFullscreen` branch — WebKitGTK has no fullscreen-state property,
//! so a page on its way out is heard through `full_screen::when_it_changes`
//! instead, which ends the wait just as upstream's observation does.

use crate::design::motion;
use gtk::prelude::*;
use gtk::{gdk, glib};
use std::cell::RefCell;

/// How long after the first press a second one still leaves.
pub const WITHIN: f64 = 2.0;

/// From the top of the full screen to the top of the pill.
const FROM_TOP: i32 = 44;

/// What the pill says, the key as a key.
pub const WORDS: &str = "Press Esc again to exit full screen";

/// What a press is worth.
#[derive(Debug, PartialEq, Eq)]
pub enum Verdict {
    /// Kept from the page: the reminder is up, or this is a held key's own
    /// repeat.
    Kept,
    /// The second press: on to WebKitGTK, which leaves the page's full
    /// screen.
    LetGo,
    /// The second press in a window the desktop holds in full screen:
    /// nothing else leaves it, so Search does.
    LeaveWindow,
}

/// The full screen waiting for its second press. The deadline alone says
/// whether a press is the second, by its own timestamp, so one the main loop
/// was too busy to get to in time still counts; the reminder, up or fading,
/// has no say.
#[derive(Default)]
struct Wait {
    /// The window the first press went to, by its address.
    window: Option<usize>,
    /// The page in it, or none for the window's own full screen.
    page: Option<usize>,
    /// When the wait is over, on the clock key events are stamped with.
    deadline: f64,
    expiry: Option<glib::SourceId>,
    /// Whether the reminder is up, for the bench. Not while it fades.
    showing: bool,
    /// The reminder fading once the wait is over, and which fade it is, so
    /// that one cut short by a new first press doesn't take the new
    /// reminder away when it ends.
    fading: bool,
    fades: u64,
    /// The key-up of a press kept from the page, kept too.
    keeps_key_up: bool,
    /// Whether the press still down, if it is held, was one kept: its
    /// repeats then keep their key-ups too.
    held_kept: bool,
    /// A press whose key-up hasn't come: GDK asks for detectable auto-repeat,
    /// so a held key sends presses with no release between them, and that is
    /// how a repeat is known (upstream reads NSEvent.isARepeat).
    held: bool,
    /// The last press decided, by the event's own address, and what was
    /// decided: the same press can be asked about twice.
    decided: Option<(usize, bool)>,
    /// Whether the page leaving full screen is being listened for yet.
    listening: bool,
}

thread_local! {
    static WAIT: RefCell<Wait> = RefCell::new(Wait::default());
    /// The reminder pill of each window, by the window's address.
    static PILLS: RefCell<Vec<(usize, gtk::Widget)>> = const { RefCell::new(Vec::new()) };
}

/// Settings › Videos › Press Esc twice to leave full screen.
pub fn on() -> bool {
    crate::prefs::with(|p| p.escape_twice())
}

/// Whether the reminder is up (Bench, probe).
pub fn showing() -> bool {
    WAIT.with(|w| w.borrow().showing)
}

fn key(window: &impl IsA<gtk::Window>) -> usize {
    window.as_ref().as_ptr() as usize
}

/// Every page says what an Escape of its own is worth (Tab::hook).
pub fn watch(view: &webkit6::WebView) {
    let keys = gtk::EventControllerLegacy::new();
    keys.set_propagation_phase(gtk::PropagationPhase::Capture);
    keys.connect_event(move |c, event| {
        use gdk::EventType;
        let press = match event.event_type() {
            EventType::KeyPress => true,
            EventType::KeyRelease => false,
            _ => return glib::Propagation::Proceed,
        };
        let Some(ev) = event.downcast_ref::<gdk::KeyEvent>() else {
            return glib::Propagation::Proceed;
        };
        if ev.keyval() != gdk::Key::Escape {
            return glib::Propagation::Proceed;
        }
        let Some(window) = c
            .widget()
            .and_then(|w| w.root())
            .and_downcast::<gtk::Window>()
        else {
            return glib::Propagation::Proceed;
        };
        if !press {
            return released();
        }
        let view = c.widget().map(|w| w.as_ptr() as usize);
        pressed(&window, view, event.time(), event.as_ptr() as usize)
    });
    view.add_controller(keys);
}

/// An Escape on its way to a page that fills the screen, or to a page in a
/// window the desktop holds in full screen: kept, or let go on.
fn pressed(
    window: &gtk::Window,
    view: Option<usize>,
    time: u32,
    event: usize,
) -> glib::Propagation {
    if !on() {
        return glib::Propagation::Proceed;
    }
    // Asked about again, by a second controller or by WebKitGTK handing the
    // key back: decided once (upstream's `decided`).
    if let Some(passes) = WAIT.with(|w| {
        w.borrow()
            .decided
            .and_then(|(e, p)| (e == event).then_some(p))
    }) {
        return if passes {
            glib::Propagation::Proceed
        } else {
            glib::Propagation::Stop
        };
    }
    let immersed = crate::full_screen::immersed(window);
    // Nothing is full screen: there is nothing to guard, and Escape is the
    // page's as before.
    if !immersed && !window.is_fullscreen() {
        return glib::Propagation::Proceed;
    }
    let page = if immersed { view } else { None };
    let verdict = decide(key(window), page, time as f64 / 1000.0);
    let passes = verdict == Verdict::LetGo;
    WAIT.with(|w| w.borrow_mut().decided = Some((event, passes)));
    match verdict {
        Verdict::Kept => {
            show(window);
            listen();
            glib::Propagation::Stop
        }
        Verdict::LetGo => glib::Propagation::Proceed,
        Verdict::LeaveWindow => {
            window.unfullscreen();
            glib::Propagation::Stop
        }
    }
}

/// The key-up of a press kept from the page, kept from it too: a page
/// listening for keyup would otherwise see half a press, and might close
/// something of its own on it.
fn released() -> glib::Propagation {
    WAIT.with(|w| {
        let mut w = w.borrow_mut();
        w.held = false;
        if w.keeps_key_up {
            w.keeps_key_up = false;
            glib::Propagation::Stop
        } else {
            glib::Propagation::Proceed
        }
    })
}

/// What this press is worth, and the wait kept or started on it. `now` is
/// the event's own timestamp in seconds, which is the clock the deadline is
/// on.
pub fn decide(window: usize, page: Option<usize>, now: f64) -> Verdict {
    let waiting = WAIT.with(|w| {
        let w = w.borrow();
        w.window == Some(window) && w.page == page && now < w.deadline
    });
    // Held down: kept, and nothing more. It is neither a second press nor
    // more time for one; once the second has gone on, its own repeats are
    // kept too, and bring nothing up.
    let repeat = WAIT.with(|w| w.borrow().held);
    if repeat {
        WAIT.with(|w| {
            let mut w = w.borrow_mut();
            if w.held_kept {
                w.keeps_key_up = true;
            }
        });
        return Verdict::Kept;
    }
    WAIT.with(|w| w.borrow_mut().held = true);
    if waiting {
        disarm();
        WAIT.with(|w| w.borrow_mut().held_kept = false);
        return if page.is_some() {
            Verdict::LetGo
        } else {
            Verdict::LeaveWindow
        };
    }
    arm(window, page, now);
    WAIT.with(|w| {
        let mut w = w.borrow_mut();
        w.keeps_key_up = true;
        w.held_kept = true;
    });
    Verdict::Kept
}

fn arm(window: usize, page: Option<usize>, now: f64) {
    let old = WAIT.with(|w| {
        let mut w = w.borrow_mut();
        w.window = Some(window);
        w.page = page;
        w.deadline = now + WITHIN;
        w.showing = true;
        w.fading = false;
        w.expiry.take()
    });
    if let Some(id) = old {
        id.remove();
    }
    let id = glib::timeout_add_local_once(std::time::Duration::from_secs_f64(WITHIN), expire);
    WAIT.with(|w| w.borrow_mut().expiry = Some(id));
}

/// The wait is over: the reminder fades, and the next press is a first
/// again. The fade is ended by the clock rather than by any word that the
/// animation finished.
fn expire() {
    let fade = WAIT.with(|w| {
        let mut w = w.borrow_mut();
        w.expiry = None;
        w.showing = false;
        if motion::reduced() {
            return None;
        }
        w.fading = true;
        w.fades += 1;
        Some(w.fades)
    });
    let Some(fade) = fade else { return end() };
    for (_, pill) in PILLS.with(|p| p.borrow().clone()) {
        pill.add_css_class("fading");
    }
    glib::timeout_add_local_once(std::time::Duration::from_millis(250), move || {
        // Up again for a new first press while it faded, or taken away
        // already: it stays as it is.
        let mine = WAIT.with(|w| {
            let w = w.borrow();
            w.fading && w.fades == fade
        });
        if mine {
            end();
        }
    });
}

/// The wait over at once: the second press has gone on, or the page is
/// leaving full screen by itself. The reminder goes without a fade.
fn disarm() {
    let old = WAIT.with(|w| {
        let mut w = w.borrow_mut();
        w.window = None;
        w.page = None;
        w.deadline = 0.0;
        w.showing = false;
        w.keeps_key_up = false;
        w.expiry.take()
    });
    if let Some(id) = old {
        id.remove();
    }
    end();
}

/// The reminder gone, faded or not.
fn end() {
    WAIT.with(|w| w.borrow_mut().fading = false);
    for (_, pill) in PILLS.with(|p| p.borrow().clone()) {
        pill.set_visible(false);
        pill.remove_css_class("fading");
    }
}

/// A page leaving full screen some other way, its own button, ends the wait
/// and takes the reminder with it. One listener, made the first time it is
/// needed; a window taken out of full screen is heard the same way, since
/// WebKitGTK leaves the window's full screen with the page's.
fn listen() {
    if WAIT.with(|w| std::mem::replace(&mut w.borrow_mut().listening, true)) {
        return;
    }
    crate::full_screen::when_it_changes(|| {
        let waiting = WAIT.with(|w| w.borrow().window);
        let Some(k) = waiting else { return };
        let still = crate::windows::all()
            .into_iter()
            .any(|w| crate::full_screen::immersed(&w.window) && key(&w.window) == k);
        if !still {
            disarm();
        }
    });
}

// MARK: - the reminder

/// The pill over the window the key went to, near the top of the page:
/// light on dark whatever the look, since it lies over a video. The
/// pointer goes through it, so the page keeps the keys and the clicks.
/// Upstream's is a child window, which a test run never puts up; here it is
/// a layer of the stage, like the find bar, so a headless run can see it and
/// `showing` is read beside it.
fn show(window: &gtk::Window) {
    let k = key(window);
    if let Some(pill) = PILLS.with(|p| {
        p.borrow()
            .iter()
            .find(|(o, _)| *o == k)
            .map(|(_, w)| w.clone())
    }) {
        pill.remove_css_class("fading");
        pill.set_visible(true);
        return;
    }
    let Some(stage) = crate::windows::all()
        .into_iter()
        .find(|w| key(&w.window) == k)
        .map(|w| w.stage.root.clone())
    else {
        return;
    };
    let pill = reminder();
    stage.add_overlay(&pill);
    PILLS.with(|p| p.borrow_mut().push((k, pill.clone())));
    pill.set_visible(true);
}

/// The pill itself: "Press Esc again to exit full screen", the key drawn as
/// a key.
pub fn reminder() -> gtk::Widget {
    let row = gtk::Box::new(gtk::Orientation::Horizontal, 6);
    row.add_css_class("esc-reminder");
    row.set_halign(gtk::Align::Center);
    row.set_valign(gtk::Align::Start);
    row.set_margin_top(FROM_TOP);
    row.set_can_target(false);
    row.set_visible(false);
    let (before, after) = WORDS.split_once("Esc").unwrap_or((WORDS, ""));
    let head = gtk::Label::new(Some(before.trim_end()));
    let cap = gtk::Label::new(Some("Esc"));
    cap.add_css_class("esc-key");
    let tail = gtk::Label::new(Some(after.trim_start()));
    row.append(&head);
    row.append(&cap);
    row.append(&tail);
    // The pill is never focused, so a screen reader is told what it says.
    row.update_property(&[gtk::accessible::Property::Label(WORDS)]);
    row.upcast()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fresh() {
        WAIT.with(|w| *w.borrow_mut() = Wait::default());
    }

    /// Off by default: Escape leaves at the first press, as WebKit does.
    #[test]
    fn off_unless_turned_on() {
        assert!(!crate::prefs::with(|p| p.escape_twice()));
    }

    /// The first press is kept and the reminder is up; the second within
    /// the time goes on to WebKitGTK.
    #[test]
    fn the_second_press_leaves() {
        crate::move_picked::tests::on_webkit(|| {
            fresh();
            assert_eq!(decide(1, Some(9), 100.0), Verdict::Kept);
            assert!(showing(), "the reminder is up");
            // The key let go between the two presses.
            released();
            assert_eq!(decide(1, Some(9), 100.5), Verdict::LetGo);
            assert!(!showing(), "and the reminder has gone");
        });
    }

    /// Too late: the wait is over, so it is a first press again.
    #[test]
    fn a_press_saved_up_is_a_first_press() {
        crate::move_picked::tests::on_webkit(|| {
            fresh();
            assert_eq!(decide(1, Some(9), 100.0), Verdict::Kept);
            released();
            assert_eq!(decide(1, Some(9), 100.0 + WITHIN + 0.1), Verdict::Kept);
        });
    }

    /// Another window, or another page in the same window: a first press.
    #[test]
    fn only_the_same_full_screen_counts() {
        crate::move_picked::tests::on_webkit(|| {
            fresh();
            assert_eq!(decide(1, Some(9), 100.0), Verdict::Kept);
            released();
            assert_eq!(decide(2, Some(9), 100.2), Verdict::Kept);
            released();
            assert_eq!(decide(2, Some(8), 100.3), Verdict::Kept);
            released();
            assert_eq!(decide(2, Some(8), 100.4), Verdict::LetGo);
        });
    }

    /// A key held down: every repeat is kept, and none of them counts as a
    /// press or buys more time.
    #[test]
    fn a_held_key_never_leaves() {
        crate::move_picked::tests::on_webkit(|| {
            fresh();
            assert_eq!(decide(1, Some(9), 100.0), Verdict::Kept);
            for i in 1..20 {
                assert_eq!(
                    decide(1, Some(9), 100.0 + f64::from(i) * 0.04),
                    Verdict::Kept,
                    "repeat {i}"
                );
            }
            // Let go, and the next press is the second one after all: the wait
            // is still the first press's.
            released();
            assert_eq!(decide(1, Some(9), 101.0), Verdict::LetGo);
        });
    }

    /// The window's own full screen: the second press takes it out itself,
    /// since nothing else on Linux leaves it on a key.
    #[test]
    fn the_windows_full_screen_is_left_by_search() {
        crate::move_picked::tests::on_webkit(|| {
            fresh();
            assert_eq!(decide(1, None, 100.0), Verdict::Kept);
            released();
            assert_eq!(decide(1, None, 100.3), Verdict::LeaveWindow);
        });
    }

    /// A page's full screen and the window's own are not the same wait.
    #[test]
    fn a_page_and_its_window_are_told_apart() {
        crate::move_picked::tests::on_webkit(|| {
            fresh();
            assert_eq!(decide(1, Some(9), 100.0), Verdict::Kept);
            released();
            assert_eq!(decide(1, None, 100.2), Verdict::Kept);
        });
    }

    /// A kept press keeps its key-up from the page too, and only that one.
    #[test]
    fn the_kept_presss_key_up_is_kept() {
        crate::move_picked::tests::on_webkit(|| {
            fresh();
            decide(1, Some(9), 100.0);
            assert_eq!(released(), glib::Propagation::Stop);
            assert_eq!(
                released(),
                glib::Propagation::Proceed,
                "a key-up of its own is the page's"
            );
        });
    }

    /// Leaving full screen by the page's own button ends the wait.
    #[test]
    fn leaving_some_other_way_ends_the_wait() {
        crate::move_picked::tests::on_webkit(|| {
            fresh();
            decide(1, Some(9), 100.0);
            assert!(showing());
            disarm();
            assert!(!showing());
            released();
            // The next press is a first again.
            assert_eq!(decide(1, Some(9), 100.5), Verdict::Kept);
        });
    }

    /// What the pill says, and the key drawn as a key.
    #[test]
    fn the_reminder_says_what_upstream_says() {
        crate::move_picked::tests::on_webkit(|| {
            let pill = reminder();
            assert_eq!(WORDS, "Press Esc again to exit full screen");
            assert!(pill.has_css_class("esc-reminder"));
            assert!(!pill.can_target(), "the pointer goes through it");
            assert!(!pill.is_visible(), "up only once a press has been kept");
        });
    }
}
