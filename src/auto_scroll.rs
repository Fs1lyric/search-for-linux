//! Port of AutoScroll.swift: scrolling with the middle button, as on Windows.
//! A click of the wheel on a page (not on a link, which it still opens in a
//! new tab) leaves a mark where it was, and the page scrolls towards the
//! pointer, faster the further away it is. Another click, Escape or the wheel
//! stops it; held down and dragged, it stops when the button is let go.
//!
//! Off unless turned on in Settings › General. Done in the page, which knows
//! what is under the pointer and which part of it scrolls. The script is
//! upstream's own (assets/js/AutoScroll.script.js).

pub const SCRIPT: &str = include_str!("../assets/js/AutoScroll.script.js");

/// For a page already up when it is turned off.
pub const OFF: &str = "window.__searchAutoScrollOff = true;";

/// Settings › General › Scroll with the middle button.
pub fn on() -> bool {
    crate::prefs::with(|p| p.auto_scroll())
}

/// Browser's sink on prefs.$autoScroll: every tab's next page, and the page
/// each is showing now.
pub fn follow() {
    crate::prefs::watch(|k| {
        if k != "autoscroll" {
            return;
        }
        let on = on();
        for w in crate::windows::all() {
            let b = &w.browser;
            let mut tabs = b.tabs.borrow().clone();
            for (parked, _) in b.parked.borrow().values() {
                tabs.extend(parked.iter().cloned());
            }
            for tab in tabs {
                tab.rearm();
                tab.in_search(if on { SCRIPT } else { OFF });
            }
        }
    });
}

#[cfg(test)]
mod tests {
    #[test]
    fn script_is_upstreams() {
        assert!(super::SCRIPT.contains("window.__searchAutoScrollOff = false;"));
        assert!(super::SCRIPT.contains("e.button !== 1 || window.__searchAutoScrollOff"));
    }

    #[test]
    fn off_by_default() {
        assert_eq!(
            crate::prefs::Preferences::bool_default("autoscroll"),
            Some(false)
        );
    }
}
