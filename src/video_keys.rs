//! Port of VideoKeys.swift: Space and the arrow keys on a video's own
//! controls, as in Chrome and Firefox. Once a video with the browser's
//! controls has been clicked, Space plays or pauses it and ← → go five
//! seconds back or on.
//!
//! WebKit's controls take Space only while the video fills the screen; in
//! the page the keys reach the page and do nothing, in Safari too. Players a
//! site draws itself (YouTube's, Vimeo's) handle their own keys and are left
//! alone: only a <video> or <audio> showing the browser's controls, holding
//! the focus, and a key the page left unused, with no ⌘, ⌃ or ⌥.
//!
//! On unless turned off in Settings › Videos. Done in Search's own world,
//! which sees the page's events but none of its scripts. The script is
//! upstream's own (assets/js/VideoKeys.script.js).

pub const SCRIPT: &str = include_str!("../assets/js/VideoKeys.script.js");

/// For a page already up when it is turned off.
pub const OFF: &str = "window.__searchVideoKeysOff = true;";

/// Settings › Videos › Space and arrow keys control videos.
pub fn on() -> bool {
    crate::prefs::with(|p| p.video_keys())
}

/// Browser's sink on prefs.$videoKeys: every tab's next page, and the page
/// each is showing now.
pub fn follow() {
    crate::prefs::watch(|k| {
        if k != "video.keys" {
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
    /// The script upstream wrote, as it wrote it: the marks it sets, the
    /// keys it takes and the five seconds it steps.
    #[test]
    fn the_script_is_upstreams() {
        let s = super::SCRIPT;
        assert!(s.contains("window.__searchVideoKeys"));
        assert!(s.contains("HTMLMediaElement"));
        assert!(s.contains("media.controls"));
        // Left to WebKit's own controls while the video fills the screen.
        assert!(s.contains("document.fullscreenElement"));
        assert!(s.contains("webkitDisplayingFullscreen"));
        // Five seconds, either way, and never past the ends.
        assert!(s.contains("5 : -5"));
        assert!(s.contains("Math.max(0, Math.min(media.duration, to))"));
        // A key the page has taken, or one with a modifier, is left alone.
        assert!(s.contains("e.defaultPrevented"));
        assert!(s.contains("e.metaKey || e.ctrlKey || e.altKey"));
        assert!(super::OFF.contains("__searchVideoKeysOff = true"));
    }

    #[test]
    fn on_unless_turned_off() {
        assert!(crate::prefs::with(|p| p.video_keys()), "on by default");
    }
}
