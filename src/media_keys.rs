//! Port of MediaKeys.swift: a paused tab gives the media keys back.
//!
//! As soon as a page plays sound, WebKitGTK puts an MPRIS player of its own
//! on the session bus (`org.mpris.MediaPlayer2.webkit.instance…`), which is
//! what the desktop's play/pause key reaches, as WebKit makes the app the
//! Mac's Now Playing one. It keeps it after the video is paused, so a tab
//! paused and forgotten took the keys from the music player that had them
//! before. WebKitGTK has no setting for it, and muting the page as a whole
//! doesn't change it: what counts is the element's own `muted`.
//!
//! So once a tab that played sound has been quiet for ten seconds, a script
//! in Search's world mutes the media there that is paused, remembers which,
//! and unmutes those when one of them plays again. Ten seconds, so the
//! play/pause key pressed twice still resumes the video. The page reads the
//! real value and hears the change, as it would any other; a page that
//! muted something itself is never touched, and one that unmutes what
//! Search muted keeps its answer, Search forgetting that element.
//!
//! The script is upstream's own, as it wrote it (assets/js/
//! MediaKeys.watch.js). It carries the other half of the file too: the
//! page's own document says whether a video of its own is playing, each
//! time that changes, which is what leaving a tab reaches for the floating
//! window by (Float.lift) and what the player's row is drawn from
//! (player.rs).
//!
//! **What is different here.** Upstream keeps each frame below the page
//! that has played (WKFrameInfo) and hushes those frames as well.
//! WebKitGTK's script messages carry no frame, and it can only run a script
//! in the main frame, so, as in page_drafts.rs, the frames are a count of
//! the ones that said they played: the main frame is hushed, and an
//! embedded player in another frame keeps the keys. The count is what the
//! bench and the tests read.
//!
//! Whether muting the last playing element really takes WebKitGTK's MPRIS
//! player off the bus is **not measured** — it wants a machine with sound
//! and a second player to hand the keys to, which a headless run has not
//! got. What is measured is what the script does to the page.

use crate::tab::{Tab, TabRef};
use std::cell::RefCell;

/// The name the script posts to (upstream's "officeMedia").
pub const NAME: &str = "officeMedia";

/// Every frame, in Search's world: the page never sees it, and it sees the
/// page's media and their events as they are.
pub const SCRIPT: &str = include_str!("../assets/js/MediaKeys.watch.js");

/// What the timer runs in the page.
pub const HUSH: &str = "window.__officeMedia && window.__officeMedia(); 0";

/// How long a tab that played sound has to be quiet.
pub const WAIT: f64 = 10.0;

/// The newest few frames below the page that said they played, upstream's
/// `MediaKeys.frames` as a count, and the quiet timer of each tab.
#[derive(Default)]
struct Media {
    frames: Vec<(String, usize)>,
    quiet: Vec<(String, gtk::glib::SourceId)>,
}

thread_local! {
    static MEDIA: RefCell<Media> = RefCell::new(Media::default());
}

/// How many frames below the page have said they played (upstream's
/// `frames.count`, kept to the newest eight as upstream keeps them).
pub fn frames(tab: &str) -> usize {
    MEDIA.with(|m| {
        m.borrow()
            .frames
            .iter()
            .find(|(t, _)| t == tab)
            .map_or(0, |(_, n)| *n)
    })
}

/// A frame below the page says once that it plays.
fn note(tab: &str) {
    MEDIA.with(|m| {
        let mut m = m.borrow_mut();
        match m.frames.iter_mut().find(|(t, _)| t == tab) {
            Some((_, n)) => *n = (*n + 1).min(8),
            None => m.frames.push((tab.to_string(), 1)),
        }
    });
}

/// The page went: its frames with it.
pub fn forget(tab: &str) {
    MEDIA.with(|m| {
        let mut m = m.borrow_mut();
        m.frames.retain(|(t, _)| t != tab);
    });
    drop_timer(tab);
}

fn drop_timer(tab: &str) {
    let old = MEDIA.with(|m| {
        let mut m = m.borrow_mut();
        let at = m.quiet.iter().position(|(t, _)| t == tab)?;
        Some(m.quiet.remove(at).1)
    });
    if let Some(id) = old {
        id.remove();
    }
}

/// What the script said: the page's own document whether a video plays, a
/// frame below it that it has played (Tab::hear_media).
pub fn said(tab: &TabRef, body: &str) {
    match body {
        "playing" | "still" => {
            let playing = body == "playing";
            if tab.playing_video.get() != playing {
                tab.playing_video.set(playing);
                tab.tell(crate::tab::Change::Playing);
            }
        }
        "plays" => note(&tab.id),
        _ => {}
    }
}

impl Tab {
    /// The page's sound started or stopped (WebKitGTK's is-playing-audio).
    /// Stopped, after it had played, one timer counts down; started again,
    /// or the page gone, it is dropped.
    pub fn heard(&self, on: bool) {
        if std::env::var_os("SEARCH_TRACE").is_some() {
            eprintln!(
                "media: sound {} on {}",
                if on { "on" } else { "off" },
                self.id
            );
        }
        let was = self.noisy.get();
        self.noisy.set(on);
        // Playing again, from the player or from the page: nothing paused.
        if on && self.stilled.get() {
            self.stilled.set(false);
        }
        if was != on || on {
            self.tell(crate::tab::Change::Playing);
        }
        drop_timer(&self.id);
        if !was || on {
            return;
        }
        let me = self.me();
        let id = gtk::glib::timeout_add_local_once(
            std::time::Duration::from_secs_f64(WAIT),
            move || {
                drop_timer(&me.id);
                me.hush();
            },
        );
        MEDIA.with(|m| m.borrow_mut().quiet.push((self.id.clone(), id)));
    }

    /// Quiet long enough: the paused media muted, in the page, so the
    /// desktop can hand the media keys back.
    pub fn hush(&self) {
        if std::env::var_os("SEARCH_TRACE").is_some() {
            eprintln!("media: hush, noisy={}", self.noisy.get());
        }
        if self.noisy.get() {
            return;
        }
        self.in_search(HUSH);
    }

    /// The page is going: its count and its timer with it.
    pub fn leaving_media(&self) {
        forget(&self.id);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The script upstream wrote, as it wrote it.
    #[test]
    fn the_script_is_upstreams() {
        let s = SCRIPT;
        assert!(s.contains("window.__officeMedia"));
        // Only what has played, and only while it is paused and unmuted.
        assert!(s.contains("played = new WeakSet()"));
        assert!(
            s.contains("if (!el.paused || el.muted || held.has(el) || !played.has(el)) return;")
        );
        // The page's own mute wins over Search's.
        assert!(s.contains("if (held.has(e.target) && !e.target.muted) held.delete(e.target);"));
        // A synthetic play neither marks an element as played nor unmutes it.
        assert!(s.contains("if (!e.isTrusted) return;"));
        // The other half: whether a video of the page's own is playing.
        assert!(s.contains("relay.postMessage(now ? 'playing' : 'still')"));
        assert!(s.contains("relay.postMessage('plays')"));
        // A silent video paused as its page goes out of sight is no stop.
        assert!(s.contains("document.visibilityState === 'hidden'"));
        assert!(HUSH.contains("window.__officeMedia && window.__officeMedia()"));
    }

    /// Ten seconds, as upstream waits, so the key pressed twice still
    /// resumes the video.
    #[test]
    fn ten_seconds_of_quiet() {
        assert_eq!(WAIT, 10.0);
    }

    /// Each frame below the page that played is counted, the newest eight.
    #[test]
    fn the_frames_that_played_are_counted() {
        let t = "frames-test";
        forget(t);
        assert_eq!(frames(t), 0);
        for _ in 0..12 {
            note(t);
        }
        assert_eq!(frames(t), 8, "the newest few, as upstream keeps them");
        forget(t);
        assert_eq!(frames(t), 0, "the page went: its frames with it");
    }

    /// What the page says of its own video is the tab's `playing_video`.
    #[test]
    fn the_page_says_whether_a_video_plays() {
        crate::move_picked::tests::on_webkit(|| {
            let tab = Tab::new(false, crate::session::FIRST_SPACE);
            assert!(!tab.playing_video.get());
            said(&tab, "playing");
            assert!(tab.playing_video.get());
            said(&tab, "still");
            assert!(!tab.playing_video.get());
            // A frame below it is counted, not taken for the page's own.
            said(&tab, "plays");
            assert!(!tab.playing_video.get());
            assert_eq!(frames(&tab.id), 1);
            forget(&tab.id);
        });
    }

    /// Sound stopping after sound starts the wait; sound again drops it.
    #[test]
    fn the_wait_starts_when_the_sound_stops() {
        crate::move_picked::tests::on_webkit(|| {
            let tab = Tab::new(false, crate::session::FIRST_SPACE);
            let waiting = || MEDIA.with(|m| m.borrow().quiet.iter().any(|(t, _)| *t == tab.id));
            tab.heard(false);
            assert!(!waiting(), "a tab that never played waits for nothing");
            tab.heard(true);
            assert!(!waiting());
            tab.heard(false);
            assert!(waiting(), "quiet after sound: the ten seconds are counting");
            tab.heard(true);
            assert!(!waiting(), "sound again drops the timer");
            tab.heard(false);
            tab.leaving_media();
            assert!(!waiting(), "and so does the page going");
        });
    }
}
