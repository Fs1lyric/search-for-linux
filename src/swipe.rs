//! Port of Swipe.swift: two fingers sideways means back, or forward.
//!
//! WebKit has a swipe of its own, and it drags the whole page across the
//! window with a picture of the last one behind it. This is the other
//! kind: a disc comes in from the edge you are pulling from, and past a
//! certain point it is armed. Let go then, and the page simply goes back.
//! Let go before, and it slips out again. Nothing slides, nothing is kept
//! in memory to slide.
//!
//! The one hard question is whether a sideways swipe belongs to the page —
//! a carousel, a wide table, a map, a canvas — or is free to mean
//! something. The page is asked, on every sideways wheel event, whether
//! anything under the pointer could scroll that way, or whether the page
//! took the event for itself. The answer arrives a frame or two after the
//! gesture starts, which is before there is anything to show.
//!
//! Port differences:
//! - **`followsTheMac` has nothing to ask.** macOS has one switch for
//!   "Swipe between pages" (System Settings › Trackpad and › Mouse) and
//!   says, per event, whether the device it came from has it on. Neither
//!   GTK nor Wayland tells an app anything of the kind, so the port
//!   follows Settings' own setting (`holds_history`, upstream's
//!   Prefs.holdsHistory, which is the row that turns this swipe on), and
//!   a test run still stands in for it (`testing`).
//! - **`calm` is dropped.** It turns WebKit's rubber-banding off along
//!   chosen edges through the private `_setRubberBandingEnabled:`.
//!   WebKitGTK neither bounces at an edge nor has that selector, so there
//!   is nothing to turn off. `bounces` goes with it.
//! - The disc a `Pull` draws is PageView's, in Tab.swift: it comes with
//!   tab.rs's rework (PLAN.md). `Pull` and `Stop` are ported here, as
//!   upstream has them, and space_swipe.rs uses them for the space swipe.

/// The page's answers come back under this name (Tab.swift's ScrollRelay).
pub const NAME: &str = "officeScroll";

/// Whether a sideways swipe here would scroll something. Said once per
/// change of mind, and at most ten times a second, so the page is never
/// made to shout. Upstream's script, word for word.
pub const WATCH: &str = include_str!("../assets/js/Swipe.watch.js");

/// Asked as the fingers lift (PageView.heard): settled once every wheel
/// event before it has been answered, which the 50 ms in `WATCH` allows
/// for.
pub const HEARD: &str =
    "await new Promise(function (done) { setTimeout(done, 80); }); return true;";

thread_local! {
    /// Set only by a test run (see Bench), never by the browser people use.
    static TESTING: std::cell::Cell<Option<bool>> = const { std::cell::Cell::new(None) };
}

/// A test run's stand-in for the setting.
pub fn set_testing(on: Option<bool>) {
    TESTING.with(|t| t.set(on));
}

/// Whether a sideways scroll may mean back or forward. See the note at the
/// top: the Mac asks the system per event, the port asks Settings.
pub fn follows_the_mac() -> bool {
    TESTING
        .with(|t| t.get())
        .unwrap_or_else(|| crate::prefs::with(|p| p.holds_history()))
}

thread_local! {
    /// The last thing each page said of a sideways swipe: free, or taken
    /// by the page. Upstream keeps it on the PageView (`answer(free:)`);
    /// the port keeps it beside the tab's id until tab.rs's rework brings
    /// PageView over.
    static FREE: std::cell::RefCell<std::collections::HashMap<String, bool>> =
        std::cell::RefCell::new(std::collections::HashMap::new());
}

/// What the page said (ScrollRelay's `side`).
pub fn answered(tab: &str, free: bool) {
    FREE.with(|f| f.borrow_mut().insert(tab.to_string(), free));
}

/// Whether a sideways swipe on this page is free to mean back or forward.
/// A page that hasn't been asked yet is free, as upstream's PageView is
/// before its first answer.
pub fn free(tab: &str) -> bool {
    FREE.with(|f| f.borrow().get(tab).copied().unwrap_or(true))
}

/// Its tab closed.
pub fn forget(tab: &str) {
    FREE.with(|f| f.borrow_mut().remove(tab));
}

/// Where a sideways swipe has got to, for the disc that shows it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Pull {
    /// Pulling from the left edge, to go back; otherwise from the right.
    pub back: bool,
    /// How far the fingers have come, in points, before any damping.
    pub travel: f64,
    /// Far enough that letting go will do it.
    pub armed: bool,
    /// Let go while armed: the page is on its way, and the disc leaves.
    pub going: bool,
    /// Held once armed: the pages that way, top to bottom, in place of the
    /// disc, and the one letting go would open (see PageView.openList).
    pub stops: Option<Vec<Stop>>,
    pub picked: usize,
    /// Going back from the first page, where back means leaving: the small
    /// window closes rather than the page changing (see little.rs).
    pub leaves: bool,
}

/// A page in the list a held swipe shows.
#[derive(Clone, Debug, PartialEq)]
pub struct Stop {
    pub title: String,
    pub url: String,
}

#[cfg(test)]
mod tests {
    /// A test run answers for the setting, and puts it back.
    #[test]
    fn a_test_run_stands_in_for_the_setting() {
        let was = crate::prefs::with(|p| p.holds_history());
        super::set_testing(Some(true));
        assert!(super::follows_the_mac());
        super::set_testing(Some(false));
        assert!(!super::follows_the_mac());
        super::set_testing(None);
        assert_eq!(super::follows_the_mac(), was, "Settings answers again");
    }

    /// The page's answer is kept, and a page never asked is free.
    #[test]
    fn what_the_page_said_is_kept() {
        assert!(super::free("test-swipe-never-asked"));
        super::answered("test-swipe", false);
        assert!(!super::free("test-swipe"), "the page took it");
        super::answered("test-swipe", true);
        assert!(super::free("test-swipe"));
        super::forget("test-swipe");
        assert!(super::free("test-swipe"), "forgotten, free again");
    }

    /// Upstream's script is copied as it is: the page is asked on a
    /// sideways wheel event, and answers free or taken under its name.
    #[test]
    fn the_watch_script_is_upstreams() {
        assert!(super::WATCH.contains("window.__officeSwipe"));
        assert!(
            super::WATCH.contains(&format!("messageHandlers.{}", super::NAME)),
            "answers under officeScroll"
        );
        assert!(super::WATCH.contains("overscrollBehaviorX"), "idea 990");
        assert!(super::WATCH.contains("resting"), "#1219: a box at rest");
    }
}
