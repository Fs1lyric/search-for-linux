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

/// Upstream's override for tests (`sleep.after`), else the chosen pace —
/// and never longer than Sooner's ten minutes while the machine is saving
/// power (upstream's `Motion.savingPower`).
pub fn sleep_after() -> f64 {
    let set = crate::store::settings().double("sleep.after");
    if set > 0.0 {
        return set;
    }
    let wait = prefs::with(|p| p.sleep_pace()).wait();
    if saving_power() {
        wait.min(SleepPace::Sooner.wait())
    } else {
        wait
    }
}

/// Low Power Mode's Linux counterpart: the platform profile, as
/// power-profiles-daemon sets it, says `low-power`; failing that, a laptop
/// running on its battery.
pub fn saving_power() -> bool {
    if let Ok(profile) = std::fs::read_to_string("/sys/firmware/acpi/platform_profile")
        && profile.trim() == "low-power"
    {
        return true;
    }
    let Ok(supplies) = std::fs::read_dir("/sys/class/power_supply") else {
        return false;
    };
    supplies.filter_map(Result::ok).any(|s| {
        std::fs::read_to_string(s.path().join("type")).is_ok_and(|t| t.trim() == "Battery")
            && std::fs::read_to_string(s.path().join("status"))
                .is_ok_and(|t| t.trim() == "Discharging")
    })
}

/// How hard memory is being squeezed, from the kernel's own pressure stall
/// numbers: the share of the last ten seconds in which work stalled waiting
/// for memory. A Mac is told this (`DispatchSource.makeMemoryPressureSource`
/// in Sleep.swift); on Linux nothing is sent, so /proc/pressure/memory is
/// read on each round of the sleep timer.
#[derive(PartialEq, Debug, Clone, Copy)]
pub enum Squeeze {
    None,
    /// Some work is waiting for memory: upstream's `.warning`.
    Warning,
    /// Everything is waiting for memory: upstream's `.critical`.
    Critical,
}

/// Upstream reads the event's data; this reads the two lines PSI gives.
pub fn squeeze_from(psi: &str) -> Squeeze {
    let avg10 = |which: &str| -> f64 {
        psi.lines()
            .find(|l| l.starts_with(which))
            .and_then(|l| l.split_whitespace().find_map(|w| w.strip_prefix("avg10=")))
            .and_then(|v| v.parse().ok())
            .unwrap_or(0.0)
    };
    // "full" is every task stalled at once, which is the moment before the
    // kernel starts killing things.
    if avg10("full") >= 5.0 {
        Squeeze::Critical
    } else if avg10("some") >= 10.0 {
        Squeeze::Warning
    } else {
        Squeeze::None
    }
}

pub fn squeeze() -> Squeeze {
    std::fs::read_to_string("/proc/pressure/memory")
        .map(|psi| squeeze_from(&psi))
        .unwrap_or(Squeeze::None)
}

/// The tabs still to go to sleep, in the order they go.
type Resting = std::rc::Rc<std::cell::RefCell<std::collections::VecDeque<TabRef>>>;

/// The next tab on the list asleep, then the one after it.
fn next_to_sleep(rest: Resting, wait: f64) {
    let Some(tab) = rest.borrow_mut().pop_front() else {
        return;
    };
    // Looked at since the list was made, while the ones before it slept: not
    // idle any more.
    if crate::session::now() - tab.touched.get() < wait {
        return next_to_sleep(rest, wait);
    }
    let moved = std::rc::Rc::new(std::cell::Cell::new(false));
    let onward = {
        let (rest, moved) = (rest.clone(), moved.clone());
        move || {
            if !moved.replace(true) {
                next_to_sleep(rest.clone(), wait);
            }
        }
    };
    // Asks the page whether it holds anything typed first.
    let (asleep, go) = (tab.clone(), onward.clone());
    tab.unsaved(move |typed| {
        if !typed {
            asleep.sleep();
        }
        go();
    });
    // A page that never answers doesn't stop the rest.
    gtk::glib::timeout_add_seconds_local_once(3, onward);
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
        if self.twin_on_screen(tab) {
            return Some("on screen in another window");
        }
        if tab.built().is_none() {
            return Some("asleep already");
        }
        self.busy(tab)
    }

    /// Every tab left alone long enough, asleep, the one left longest
    /// first. `within` is how long counts as long enough: none for the
    /// chosen pace, and under memory pressure a shorter while (0 for every
    /// idle tab now).
    pub fn sleep_idle(&self) {
        self.sleep_idle_within(None);
    }

    pub fn sleep_idle_within(&self, within: Option<f64>) {
        if !prefs::with(|p| p.sleeps_tabs()) {
            return;
        }
        let wait = within.unwrap_or_else(sleep_after);
        let now = crate::session::now();
        // The rows of the other spaces too: parked is not the same as used.
        let mut tabs = self.tabs.borrow().clone();
        for (parked, _) in self.parked.borrow().values() {
            tabs.extend(parked.iter().cloned());
        }
        let mut idle: Vec<TabRef> = tabs
            .into_iter()
            .filter(|t| now - t.touched.get() >= wait && self.awake_because(t).is_none())
            .collect();
        idle.sort_by(|a, b| a.touched.get().total_cmp(&b.touched.get()));
        // One after another, not all at once: each page is pictured at the
        // screen's pixels before it goes, and under memory pressure every
        // idle tab pictured together asked for the most memory in the very
        // moment there was the least. A page that never answers holds up the
        // rest for a moment at most.
        let rest: Resting = std::rc::Rc::new(std::cell::RefCell::new(idle.into()));
        next_to_sleep(rest, wait);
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
                self.last_left(t) <= since && self.stays(t).is_none()
            })
            .cloned()
            .collect();
        for t in due {
            // Into the archive first (Archive.swift's Browser.archive).
            crate::archive::archive(&self.profile, &t);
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
            match squeeze() {
                // Upstream's handler: critical takes every idle tab now,
                // a warning those left alone five minutes.
                Squeeze::Critical => b.sleep_idle_within(Some(0.0)),
                Squeeze::Warning => b.sleep_idle_within(Some(5.0 * 60.0)),
                Squeeze::None => b.sleep_idle(),
            }
            b.close_left_alone();
            gtk::glib::ControlFlow::Continue
        });
    }
}

#[cfg(test)]
mod tests {
    use crate::prefs::SleepPace;

    #[test]
    fn pressure_read_from_psi() {
        use crate::sleep::{Squeeze, squeeze_from};
        let quiet = "some avg10=0.00 avg60=0.04 avg300=0.34 total=1\nfull avg10=0.00 avg60=0.00 avg300=0.00 total=1";
        assert_eq!(squeeze_from(quiet), Squeeze::None);
        let some = "some avg10=23.50 avg60=4.00 avg300=1.00 total=1\nfull avg10=1.00 avg60=0.00 avg300=0.00 total=1";
        assert_eq!(squeeze_from(some), Squeeze::Warning);
        let all = "some avg10=80.00 avg60=40.00 avg300=10.00 total=1\nfull avg10=30.00 avg60=9.00 avg300=1.00 total=1";
        assert_eq!(squeeze_from(all), Squeeze::Critical);
        assert_eq!(squeeze_from(""), Squeeze::None);
    }

    #[test]
    fn paces() {
        assert_eq!(SleepPace::Normal.wait(), 1800.0);
        assert_eq!(SleepPace::Later.wait(), 7200.0);
        assert_eq!(SleepPace::Sooner.wait(), 600.0);
    }
}
