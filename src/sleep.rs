//! Port of Sleep.swift and Closing.swift: tabs left alone sleep (their page
//! let go, their place kept), and — Settings › Tabs › Close tabs after —
//! close themselves, kept in History.

#![forbid(unsafe_code)]

use crate::browser::Browser;
use crate::page_drafts::{self, SleepProbe};
use crate::prefs::{self, SleepPace};
use crate::tab::{Tab, TabRef};
use gtk::{gio, glib};
use std::cell::{Cell, RefCell};
use std::collections::VecDeque;
use std::rc::{Rc, Weak};
use std::time::{Duration, Instant};
use webkit6::prelude::*;

// Retiring a WebView can lose page state that the draft probe cannot observe.
pub(crate) const TAB_SUSPENSION_AVAILABLE: bool = false;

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

const PROBE_LIMIT: Duration = Duration::from_secs(3);

struct Candidate {
    tab: Weak<Tab>,
    view: glib::WeakRef<webkit6::WebView>,
    document: u64,
    activity: f64,
    uri: glib::GString,
}

struct SleepRound {
    browser: Weak<Browser>,
    within: Option<f64>,
    waiting: VecDeque<Candidate>,
}

thread_local! {
    // A round stays at the front until its last attempt completes. Each
    // browser may have one queued round and only the front may probe a page.
    static SLEEP_ROUNDS: RefCell<VecDeque<SleepRound>> = const { RefCell::new(VecDeque::new()) };
}

impl Candidate {
    fn current(
        &self,
        browser: &Browser,
        within: Option<f64>,
    ) -> Result<(TabRef, webkit6::WebView), &'static str> {
        let tab = self.tab.upgrade().ok_or("tab-closed")?;
        let view = self.view.upgrade().ok_or("view-ended")?;
        let owned = browser.tabs.borrow().iter().any(|t| Rc::ptr_eq(t, &tab))
            || browser
                .parked
                .borrow()
                .values()
                .any(|(tabs, _)| tabs.iter().any(|t| Rc::ptr_eq(t, &tab)));
        if !owned {
            return Err("tab-moved");
        }
        if tab.built().as_ref() != Some(&view)
            || tab.sleep_generation() != self.document
            || view.uri().as_ref() != Some(&self.uri)
        {
            return Err("document-changed");
        }
        let activity = browser.last_left(&tab);
        let wait = within.unwrap_or_else(sleep_after);
        if activity != self.activity || crate::session::now() - activity < wait {
            return Err("recent-activity");
        }
        if !TAB_SUSPENSION_AVAILABLE || !prefs::with(|p| p.sleeps_tabs()) {
            return Err("sleep-disabled");
        }
        if let Some(reason) = browser.sleep_blocker(&tab, &view) {
            return Err(reason);
        }
        Ok((tab, view))
    }
}

// The same permit spans both observations and the final GTK turn. A reply
// after the deadline cannot win even if the timer source has not dispatched.
struct Authorization {
    deadline: Instant,
    stage: Cell<ProbeStage>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ProbeStage {
    Observe,
    Confirm,
    Commit,
    Finished,
}

#[derive(Debug, PartialEq, Eq)]
enum Claim {
    Granted,
    Expired,
    Consumed,
}

impl Authorization {
    fn consume(&self) -> bool {
        self.stage.replace(ProbeStage::Finished) != ProbeStage::Finished
    }

    fn advance(&self, from: ProbeStage, to: ProbeStage, now: Instant) -> Claim {
        if from == ProbeStage::Finished || self.stage.get() != from {
            Claim::Consumed
        } else if now >= self.deadline {
            self.consume();
            Claim::Expired
        } else {
            self.stage.set(to);
            Claim::Granted
        }
    }
}

struct SleepAttempt {
    browser: Weak<Browser>,
    within: Option<f64>,
    candidate: Candidate,
    authorization: Authorization,
    timer: Cell<Option<glib::SourceId>>,
    cancellable: gio::Cancellable,
}

impl SleepAttempt {
    fn advance(&self, from: ProbeStage, to: ProbeStage) -> bool {
        match self.authorization.advance(from, to, Instant::now()) {
            Claim::Granted => true,
            Claim::Expired => {
                self.finish("timeout");
                false
            }
            Claim::Consumed => false,
        }
    }

    fn finish(&self, reason: &str) {
        if let Some(timer) = self.timer.take() {
            timer.remove();
        }
        log_sleep(reason);
        glib::idle_add_local_once(next_to_sleep);
    }

    fn timeout(&self) {
        let _ = self.timer.take();
        if self.authorization.consume() {
            self.cancellable.cancel();
            self.finish("timeout");
        }
    }

    fn current(&self) -> Result<(TabRef, webkit6::WebView), &'static str> {
        let browser = self.browser.upgrade().ok_or("window-closed")?;
        self.candidate.current(&browser, self.within)
    }

    fn reply(self: &Rc<Self>, expected_document: Option<f64>, result: SleepProbe) {
        let stage = if expected_document.is_some() {
            ProbeStage::Confirm
        } else {
            ProbeStage::Observe
        };
        let (document, scroll) = match result {
            SleepProbe::Ready { document, scroll } => (document, scroll),
            SleepProbe::Protected => return self.reject(stage, "page-state-protected"),
            SleepProbe::Unavailable => return self.reject(stage, "page-state-unavailable"),
        };

        let attempt = Rc::clone(self);
        if let Some(expected) = expected_document {
            if document != expected {
                return self.reject(stage, "document-changed");
            }
            if self.advance(stage, ProbeStage::Commit) {
                glib::idle_add_local_once(move || attempt.commit(scroll));
            }
        } else if self.advance(stage, ProbeStage::Confirm) {
            // Yield to ready WebKit/GTK sources, then make a fresh renderer
            // round trip. A navigation requested just before the first reply
            // may not have reached the UI process when that reply arrives.
            // Idle turns give queued notifications a chance to run and do
            // not impose a cross-process ordering guarantee.
            glib::idle_add_local_once(move || attempt.confirm(document));
        }
    }

    fn reject(&self, stage: ProbeStage, reason: &str) {
        if self.advance(stage, ProbeStage::Finished) {
            self.finish(reason);
        }
    }

    fn confirm(self: &Rc<Self>, document: f64) {
        if self.authorization.stage.get() != ProbeStage::Confirm {
            return;
        }
        if Instant::now() >= self.authorization.deadline {
            return self.reject(ProbeStage::Confirm, "timeout");
        }
        let (_, view) = match self.current() {
            Ok(current) => current,
            Err(reason) => return self.reject(ProbeStage::Confirm, reason),
        };
        let attempt = Rc::clone(self);
        page_drafts::probe_sleep(&view, &self.cancellable, move |result| {
            attempt.reply(Some(document), result)
        });
    }

    fn commit(&self, scroll: Option<(f64, f64)>) {
        if !self.advance(ProbeStage::Commit, ProbeStage::Finished) {
            return;
        }
        let (tab, view) = match self.current() {
            Ok(current) => current,
            Err(reason) => return self.finish(reason),
        };
        if Instant::now() >= self.authorization.deadline {
            return self.finish("timeout");
        }
        let reason = if tab.sleep_if_restorable(&view, scroll) {
            "slept"
        } else {
            "recovery-unavailable"
        };
        self.finish(reason);
    }
}

fn pop_candidate() -> Option<(Weak<Browser>, Option<f64>, Candidate)> {
    SLEEP_ROUNDS.with(|rounds| {
        let mut rounds = rounds.borrow_mut();
        while let Some(round) = rounds.front_mut() {
            if let Some(candidate) = round.waiting.pop_front() {
                return Some((round.browser.clone(), round.within, candidate));
            }
            rounds.pop_front();
        }
        None
    })
}

fn next_to_sleep() {
    while let Some((owner, within, candidate)) = pop_candidate() {
        let Some(browser) = owner.upgrade() else {
            log_sleep("window-closed");
            continue;
        };
        let view = match candidate.current(&browser, within) {
            Ok((_, view)) => view,
            Err(reason) => {
                log_sleep(reason);
                continue;
            }
        };
        let attempt = Rc::new(SleepAttempt {
            browser: owner,
            within,
            candidate,
            authorization: Authorization {
                deadline: Instant::now() + PROBE_LIMIT,
                stage: Cell::new(ProbeStage::Observe),
            },
            timer: Cell::new(None),
            cancellable: gio::Cancellable::new(),
        });
        let timeout = attempt.clone();
        let timer = glib::timeout_add_local_once(PROBE_LIMIT, move || timeout.timeout());
        attempt.timer.set(Some(timer));
        let reply = attempt.clone();
        page_drafts::probe_sleep(&view, &attempt.cancellable, move |result| {
            reply.reply(None, result)
        });
        return;
    }
}

fn log_sleep(reason: &str) {
    if std::env::var("SEARCH_LAB").as_deref() == Ok("1") {
        eprintln!("lab sleep {reason}");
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

    fn sleep_blocker(&self, tab: &TabRef, view: &webkit6::WebView) -> Option<&'static str> {
        if tab.shy || tab.pin.borrow().is_some() {
            return Some("private-or-pinned");
        }
        if !tab.is_web()
            || tab.stale.get()
            || tab.pending().is_some()
            || tab.failure.borrow().is_some()
            || view.is_loading()
        {
            return Some("document-unsettled");
        }
        if self.sleep_view_is_protected(tab, view) {
            return Some("visible");
        }
        if tab.recording.get()
            || tab.playing_video.get()
            || view.display_capture_state() != webkit6::MediaCaptureState::None
        {
            return Some("media");
        }
        if page_drafts::frames(&tab.id) > 0
            || tab.credentials.borrow().is_some()
            || self.question_for(&tab.id).is_some()
        {
            return Some("draft-or-question");
        }
        if crate::fetching::entries().iter().any(|entry| {
            *entry.state.borrow() == crate::fetching::FetchState::Downloading
                && entry
                    .download
                    .web_view()
                    .as_ref()
                    .is_none_or(|owner| owner == view)
        }) {
            return Some("download");
        }
        for window in crate::windows::all() {
            let browser = &window.browser;
            let opens_from_tab = |t: TabRef| t.opener.borrow().as_deref() == Some(tab.id.as_str());
            if browser.active().is_some_and(opens_from_tab)
                || browser.active_split().is_some_and(|split| {
                    split
                        .tabs
                        .iter()
                        .filter_map(|id| browser.tab(id))
                        .any(opens_from_tab)
                })
            {
                return Some("active-opener");
            }
        }
        self.busy(tab)
    }

    /// Every tab left alone long enough, asleep, the one left longest
    /// first. A caller may vary only the minimum idle age.
    pub fn sleep_idle(&self) {
        self.sleep_idle_within(None);
    }

    pub fn sleep_idle_within(&self, within: Option<f64>) {
        if !TAB_SUSPENSION_AVAILABLE || !prefs::with(|p| p.sleeps_tabs()) {
            return;
        }
        let owner = self.me();
        if SLEEP_ROUNDS.with(|rounds| {
            rounds
                .borrow()
                .iter()
                .any(|round| Weak::ptr_eq(&round.browser, &owner))
        }) {
            return;
        }
        let wait = within.unwrap_or_else(sleep_after);
        let now = crate::session::now();
        let mut tabs = self.tabs.borrow().clone();
        for (parked, _) in self.parked.borrow().values() {
            tabs.extend(parked.iter().cloned());
        }
        let mut idle = Vec::new();
        for tab in tabs {
            let activity = self.last_left(&tab);
            if !activity.is_finite() || now - activity < wait {
                continue;
            }
            let Some(view) = tab.built() else {
                continue;
            };
            if let Some(reason) = self.sleep_blocker(&tab, &view) {
                log_sleep(reason);
                continue;
            }
            let Some(uri) = view.uri() else {
                log_sleep("document-unsettled");
                continue;
            };
            idle.push(Candidate {
                tab: Rc::downgrade(&tab),
                view: view.downgrade(),
                document: tab.sleep_generation(),
                activity,
                uri,
            });
        }
        if idle.is_empty() {
            return;
        }
        idle.sort_by(|a, b| a.activity.total_cmp(&b.activity));
        let start = SLEEP_ROUNDS.with(|rounds| {
            let mut rounds = rounds.borrow_mut();
            let start = rounds.is_empty();
            rounds.push_back(SleepRound {
                browser: owner,
                within,
                waiting: idle.into(),
            });
            start
        });
        if start {
            glib::idle_add_local_once(next_to_sleep);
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
            .filter(|t| self.last_left(t) <= since && self.stays(t).is_none())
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
            if TAB_SUSPENSION_AVAILABLE {
                match squeeze() {
                    // Upstream's handler: critical takes every idle tab now,
                    // a warning those left alone five minutes.
                    Squeeze::Critical => b.sleep_idle_within(Some(0.0)),
                    Squeeze::Warning => b.sleep_idle_within(Some(5.0 * 60.0)),
                    Squeeze::None => b.sleep_idle(),
                }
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
    fn sleep_authorization_requires_both_replies_before_one_commit() {
        use super::{Authorization, Claim, PROBE_LIMIT, ProbeStage::*};
        use std::cell::Cell;
        use std::time::Instant;

        let now = Instant::now();
        let permit = Authorization {
            deadline: now + PROBE_LIMIT,
            stage: Cell::new(Observe),
        };
        assert_eq!(permit.advance(Commit, Finished, now), Claim::Consumed);
        assert_eq!(permit.advance(Observe, Confirm, now), Claim::Granted);
        assert_eq!(permit.advance(Observe, Confirm, now), Claim::Consumed);
        assert_eq!(permit.advance(Confirm, Commit, now), Claim::Granted);
        assert_eq!(permit.advance(Confirm, Commit, now), Claim::Consumed);
        assert_eq!(permit.advance(Commit, Finished, now), Claim::Granted);
        assert_eq!(permit.advance(Commit, Finished, now), Claim::Consumed);
    }

    #[test]
    fn sleep_authorization_keeps_its_original_deadline_during_confirmation() {
        use super::{Authorization, Claim, PROBE_LIMIT, ProbeStage::*};
        use std::cell::Cell;
        use std::time::Instant;

        let now = Instant::now();
        for (stage, next) in [(Observe, Confirm), (Confirm, Commit), (Commit, Finished)] {
            let permit = Authorization {
                deadline: now + PROBE_LIMIT,
                stage: Cell::new(stage),
            };
            assert_eq!(
                permit.advance(stage, next, now + PROBE_LIMIT),
                Claim::Expired
            );
            assert!(!permit.consume());
            assert_eq!(permit.advance(stage, next, now), Claim::Consumed);

            let timed_out = Authorization {
                deadline: now + PROBE_LIMIT,
                stage: Cell::new(stage),
            };
            assert!(timed_out.consume());
            assert!(!timed_out.consume());
            assert_eq!(timed_out.advance(stage, next, now), Claim::Consumed);
        }
    }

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
