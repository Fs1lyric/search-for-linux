//! Port of Sleep.swift and Closing.swift: tabs left alone sleep (their page
//! let go, their place kept), and — Settings › Tabs › Close tabs after —
//! close themselves, kept in History.

use crate::browser::Browser;
use crate::prefs::{self, SleepPace};
use crate::tab::TabRef;
use webkit6::prelude::*;

impl SleepPace {
    /// How long a tab is left before it sleeps.
    pub fn wait(self) -> f64 {
        match self {
            SleepPace::Later => 2.0 * 60.0 * 60.0,
            SleepPace::Normal => 30.0 * 60.0,
            SleepPace::Sooner => 10.0 * 60.0,
        }
    }
    pub fn detail(self) -> &'static str {
        match self {
            SleepPace::Later => "After two hours away.",
            SleepPace::Normal => "After half an hour away.",
            SleepPace::Sooner => "After ten minutes away.",
        }
    }
}

/// Upstream's override for tests (`sleep.after`), else the chosen pace.
pub fn sleep_after() -> f64 {
    let set = crate::store::settings().double("sleep.after");
    if set > 0.0 {
        set
    } else {
        prefs::with(|p| p.sleep_pace()).wait()
    }
}

pub fn keeps_awake(tab: &TabRef) -> bool {
    let Some(host) = tab.page_host() else {
        return false;
    };
    prefs::with(|p| p.keeps_sites_awake_on() && p.awake_sites().contains(&host))
}

impl prefs::Preferences {
    /// Settings › Tabs › Keep selected sites awake (upstream's keepsSitesAwake, on).
    pub fn keeps_sites_awake_on(&self) -> bool {
        true
    }
}

impl Browser {
    /// Why a tab stays awake, or none.
    pub fn busy(&self, tab: &TabRef) -> Option<&'static str> {
        if keeps_awake(tab) {
            return Some("kept awake for this site");
        }
        if let Some(web) = tab.built() {
            if web.is_playing_audio() {
                return Some("playing sound");
            }
            if web.camera_capture_state() != webkit6::MediaCaptureState::None
                || web.microphone_capture_state() != webkit6::MediaCaptureState::None
            {
                return Some("on a call");
            }
        }
        if self
            .active()
            .and_then(|a| a.opener.borrow().clone())
            .as_deref()
            == Some(tab.id.as_str())
        {
            return Some("the page on screen came from it");
        }
        None
    }

    pub fn awake_because(&self, tab: &TabRef) -> Option<&'static str> {
        if self.active().is_some_and(|a| a.id == tab.id) {
            return Some("on screen");
        }
        if tab.built().is_none() {
            return Some("asleep already");
        }
        self.busy(tab)
    }

    /// Every tab left alone long enough, asleep.
    pub fn sleep_idle(&self) {
        if !prefs::with(|p| p.sleeps_tabs()) {
            return;
        }
        let wait = sleep_after();
        let now = crate::session::now();
        let tabs = self.tabs.borrow().clone();
        for t in tabs {
            if now - t.touched.get() >= wait && self.awake_because(&t).is_none() {
                // Asks the page whether it holds anything typed first.
                let tab = t.clone();
                t.unsaved(move |typed| {
                    if !typed {
                        tab.sleep();
                    }
                });
            }
        }
    }

    /// Settings › Tabs › Close tabs after: nil for never.
    pub fn close_after(&self) -> Option<f64> {
        let chosen = prefs::with(|p| p.tab_life()).interval()?;
        let set = crate::store::settings().double("close.after");
        Some(if set > 0.0 { set } else { chosen })
    }

    /// Why a tab isn't closed for being left alone, or none.
    pub fn stays(&self, tab: &TabRef) -> Option<&'static str> {
        if self.active().is_some_and(|a| a.id == tab.id) {
            return Some("on screen");
        }
        if tab.pin.borrow().is_some() {
            return Some("pinned");
        }
        if tab.name.borrow().is_some() {
            return Some("named");
        }
        if tab.group_id.borrow().is_some() {
            return Some("in a group");
        }
        if tab.shy {
            return Some("private");
        }
        if tab.is_blank() {
            return Some("blank");
        }
        self.busy(tab)
    }

    pub fn close_left_alone(&self) {
        let Some(wait) = self.close_after() else {
            return;
        };
        let since = crate::session::now() - wait;
        let due: Vec<TabRef> = self
            .tabs
            .borrow()
            .iter()
            .filter(|t| {
                t.touched.get().max(t.let_go.get().unwrap_or(f64::MIN)) <= since
                    && self.stays(t).is_none()
            })
            .cloned()
            .collect();
        for t in due {
            // Into the archive first (Archive.swift's Browser.archive).
            crate::archive::archive(crate::archive::PERSONAL, &t);
            self.close(&t.id);
        }
    }

    /// Looked at once a minute, as upstream's timer.
    pub fn watch_for_sleep(self: &std::rc::Rc<Self>) {
        let me = std::rc::Rc::downgrade(self);
        gtk::glib::timeout_add_seconds_local(60, move || {
            let Some(b) = me.upgrade() else {
                return gtk::glib::ControlFlow::Break;
            };
            b.sleep_idle();
            b.close_left_alone();
            gtk::glib::ControlFlow::Continue
        });
    }
}

#[cfg(test)]
mod tests {
    use crate::prefs::SleepPace;

    #[test]
    fn paces() {
        assert_eq!(SleepPace::Normal.wait(), 1800.0);
        assert_eq!(SleepPace::Later.wait(), 7200.0);
        assert_eq!(SleepPace::Sooner.wait(), 600.0);
    }
}
