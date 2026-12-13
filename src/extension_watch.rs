//! Port of ExtensionWatch.swift: pushes tab group and idle events as they
//! happen.
//!
//! WebKit implements neither chrome.tabGroups events nor
//! chrome.idle.onStateChanged, so the shim used to poll: groups every 3 s and
//! idle state every 15 s, for as long as an extension listened. Every poll
//! was a native call that woke the extension's worker, around the clock,
//! even when nothing had changed.
//!
//! Search knows when a group is created, renamed, collapsed or emptied, and
//! when the computer goes idle or locks. So a listening context opens a
//! native port here and Search sends on it only when something changes. The
//! shim still fetches the groups and diffs them itself, but now only when
//! told they changed, not every few seconds. With no listeners nothing runs:
//! no timer, no observer, no reads.
//!
//! The shim repeats "hello" on a new port until it gets a reply, like the
//! socket does (see ExtensionSocket), because messages sent in a port's
//! first moments are often dropped in both directions. So every hello is
//! answered with "listening", and anything the shim may have missed is
//! resent with it.
//!
//! Linux: logind's session replaces the Mac's CGSession lock flag,
//! CGEventSource idle seconds and screenIsLocked/Unlocked notifications:
//! `LockedHint`, `IdleHint` with `IdleSinceHintMonotonic`, and the session's
//! PropertiesChanged signal. If no idle daemon ever sets IdleHint, the
//! session reads as active, as Chrome on Linux does.

use gtk::gio::prelude::*;
use serde_json::{Value, json};
use std::cell::{Cell, RefCell};
use std::collections::HashSet;
use std::rc::Rc;

/// A listening context (an "ear"): how to send to it, and whether it is
/// still connected.
pub struct ExtensionEar {
    pub extension_id: String,
    /// A worker's ear dies with the worker, which doesn't always send a
    /// disconnect.
    pub worker: Cell<bool>,
    pub say: Box<dyn Fn(Value)>,
    pub hears: Box<dyn Fn() -> bool>,
    pub close: Box<dyn Fn()>,
    /// Idle only: seconds of inactivity before this context counts as
    /// idle, and the last state sent to it (the shim starts at "active").
    pub threshold: Cell<f64>,
    pub told: RefCell<String>,
}

impl ExtensionEar {
    pub fn new(
        extension_id: &str,
        say: impl Fn(Value) + 'static,
        hears: impl Fn() -> bool + 'static,
        close: impl Fn() + 'static,
    ) -> Rc<ExtensionEar> {
        Rc::new(ExtensionEar {
            extension_id: extension_id.to_string(),
            worker: Cell::new(false),
            say: Box::new(say),
            hears: Box::new(hears),
            close: Box::new(close),
            threshold: Cell::new(60.0),
            told: RefCell::new("active".into()),
        })
    }
}

/// The parts of a group an extension can see change: title and collapsed
/// state. The shim reports nothing else (see `shape` there).
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Shape {
    pub id: String,
    pub name: String,
    pub collapsed: bool,
}

/// Sends "changed" to every listening context when the groups visible to
/// extensions differ from last time.
pub struct GroupWatch {
    read: Box<dyn Fn() -> HashSet<Shape>>,
    soon: Box<dyn Fn(Box<dyn FnOnce()>)>,
    ears: RefCell<Vec<Rc<ExtensionEar>>>,
    last: RefCell<HashSet<Shape>>,
    settling: Cell<bool>,
}

impl GroupWatch {
    pub fn new(
        read: impl Fn() -> HashSet<Shape> + 'static,
        soon: impl Fn(Box<dyn FnOnce()>) + 'static,
    ) -> Rc<GroupWatch> {
        Rc::new(GroupWatch {
            read: Box::new(read),
            soon: Box::new(soon),
            ears: RefCell::new(Vec::new()),
            last: RefCell::new(HashSet::new()),
            settling: Cell::new(false),
        })
    }

    pub fn is_listened(&self) -> bool {
        !self.ears.borrow().is_empty()
    }

    pub fn add(&self, ear: &Rc<ExtensionEar>) {
        self.ears.borrow_mut().retain(|e| (e.hears)());
        if self.ears.borrow().iter().any(|e| Rc::ptr_eq(e, ear)) {
            return;
        }
        if self.ears.borrow().is_empty() {
            *self.last.borrow_mut() = (self.read)();
        }
        self.ears.borrow_mut().push(ear.clone());
    }

    pub fn remove(&self, ear: &Rc<ExtensionEar>) {
        self.ears.borrow_mut().retain(|e| !Rc::ptr_eq(e, ear));
    }

    /// Call wherever a group, or a tab's group membership, may have
    /// changed. Nearly free with no listeners, which is the usual case. The
    /// check is deferred until after the change, since callers fire before
    /// it lands, and several changes at once (closing a group with its
    /// tabs) are coalesced into one check.
    pub fn changed(self: &Rc<Self>) {
        if self.ears.borrow().is_empty() || self.settling.get() {
            return;
        }
        self.settling.set(true);
        let weak = Rc::downgrade(self);
        (self.soon)(Box::new(move || {
            if let Some(watch) = weak.upgrade() {
                watch.settle();
            }
        }));
    }

    fn settle(&self) {
        self.settling.set(false);
        self.ears.borrow_mut().retain(|e| (e.hears)());
        if self.ears.borrow().is_empty() {
            return;
        }
        let now = (self.read)();
        if now == *self.last.borrow() {
            return;
        }
        *self.last.borrow_mut() = now;
        let ears = self.ears.borrow().clone();
        for ear in ears {
            (ear.say)(json!({ "changed": true }));
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Reading {
    pub locked: bool,
    pub quiet: f64,
}

type Cancel = Box<dyn FnOnce()>;

/// Notifies each listening context when the computer goes idle, locks or
/// becomes active again, like chrome.idle, without polling from the shim.
pub struct IdleWatch {
    read: Box<dyn Fn() -> Reading>,
    after: Box<dyn Fn(f64, Box<dyn FnOnce()>) -> Cancel>,
    signals: Box<dyn Fn(Box<dyn Fn()>) -> Cancel>,
    ears: RefCell<Vec<Rc<ExtensionEar>>>,
    cancel_check: RefCell<Option<Cancel>>,
    stop_signals: RefCell<Option<Cancel>>,
}

impl IdleWatch {
    /// `after` schedules the closure once and returns a cancel handle.
    /// `signals` calls it on every lock or unlock and returns a stop handle.
    pub fn new(
        read: impl Fn() -> Reading + 'static,
        after: impl Fn(f64, Box<dyn FnOnce()>) -> Cancel + 'static,
        signals: impl Fn(Box<dyn Fn()>) -> Cancel + 'static,
    ) -> Rc<IdleWatch> {
        Rc::new(IdleWatch {
            read: Box::new(read),
            after: Box::new(after),
            signals: Box::new(signals),
            ears: RefCell::new(Vec::new()),
            cancel_check: RefCell::new(None),
            stop_signals: RefCell::new(None),
        })
    }

    /// Whether anything is scheduled or observed. Always false with no
    /// listeners.
    pub fn is_running(&self) -> bool {
        self.cancel_check.borrow().is_some() || self.stop_signals.borrow().is_some()
    }

    /// The chrome.idle state for a reading. Locked takes priority over idle.
    pub fn state(reading: Reading, threshold: f64) -> &'static str {
        if reading.locked {
            "locked"
        } else if reading.quiet >= threshold {
            "idle"
        } else {
            "active"
        }
    }

    /// Seconds until the state could next change.
    pub fn wait(state: &str, quiet: f64, threshold: f64) -> f64 {
        match state {
            // Becomes idle once the remaining time passes, plus 1 s so the
            // check is never early. Input resets the timer; the check then
            // notices and waits again.
            "active" => (threshold - quiet).max(0.0) + 1.0,
            // logind signals unlocks. This is only a fallback in case the
            // signal never arrives.
            "locked" => 300.0,
            // Nothing signals when the user returns, so poll idle at the
            // old 15 s rate.
            _ => 15.0,
        }
    }

    pub fn add(self: &Rc<Self>, ear: &Rc<ExtensionEar>, threshold: f64) {
        ear.threshold.set(threshold);
        if !self.ears.borrow().iter().any(|e| Rc::ptr_eq(e, ear)) {
            self.ears.borrow_mut().push(ear.clone());
        }
        if self.stop_signals.borrow().is_none() {
            let weak = Rc::downgrade(self);
            let stop = (self.signals)(Box::new(move || {
                if let Some(watch) = weak.upgrade() {
                    watch.check();
                }
            }));
            *self.stop_signals.borrow_mut() = Some(stop);
        }
        self.check();
    }

    pub fn remove(&self, ear: &Rc<ExtensionEar>) {
        self.ears.borrow_mut().retain(|e| !Rc::ptr_eq(e, ear));
        if self.ears.borrow().is_empty() {
            self.stop();
        }
    }

    fn stop(&self) {
        if let Some(cancel) = self.cancel_check.borrow_mut().take() {
            cancel();
        }
        if let Some(stop) = self.stop_signals.borrow_mut().take() {
            stop();
        }
    }

    pub fn check(self: &Rc<Self>) {
        if let Some(cancel) = self.cancel_check.borrow_mut().take() {
            cancel();
        }
        self.ears.borrow_mut().retain(|e| (e.hears)());
        if self.ears.borrow().is_empty() {
            self.stop();
            return;
        }
        let reading = (self.read)();
        let mut next = f64::INFINITY;
        let ears = self.ears.borrow().clone();
        for ear in ears {
            let state = Self::state(reading, ear.threshold.get());
            if *ear.told.borrow() != state {
                *ear.told.borrow_mut() = state.to_string();
                (ear.say)(json!({ "state": state }));
            }
            next = next.min(Self::wait(state, reading.quiet, ear.threshold.get()));
        }
        let weak = Rc::downgrade(self);
        let cancel = (self.after)(
            next,
            Box::new(move || {
                if let Some(watch) = weak.upgrade() {
                    watch.check();
                }
            }),
        );
        *self.cancel_check.borrow_mut() = Some(cancel);
    }
}

// MARK: - ExtensionWatch

pub const GROUPS_PORT: &str = "search.groups";
pub const IDLE_PORT: &str = "search.idle";

thread_local! {
    // Every window's groups, as tabGroups.query lists them. Private tabs are
    // never grouped today; if that changes, exclude private windows here and
    // in query.
    static GROUPS: Rc<GroupWatch> = GroupWatch::new(
        || {
            crate::windows::all()
                .iter()
                .flat_map(|w| w.browser.tab_groups.borrow().clone())
                .map(|g| Shape { id: g.id, name: g.name, collapsed: g.collapsed })
                .collect()
        },
        |work| {
            let work = RefCell::new(Some(work));
            gtk::glib::idle_add_local_once(move || {
                if let Some(work) = work.borrow_mut().take() {
                    work();
                }
            });
        },
    );

    static IDLE: Rc<IdleWatch> = IdleWatch::new(
        || Reading { locked: screen_locked(), quiet: quiet_seconds() },
        |delay, work| {
            // Nothing here is urgent, so second precision is enough.
            let id = gtk::glib::timeout_add_seconds_local_once(delay.ceil().min(u32::MAX as f64) as u32, work);
            let id = Cell::new(Some(id));
            Box::new(move || {
                if let Some(id) = id.take() {
                    id.remove();
                }
            })
        },
        |work| {
            let Some(session) = logind_session() else {
                return Box::new(|| {});
            };
            // connect_local because the typed connect needs a Send closure
            // and `work` lives on the main thread.
            let handler = session.connect_local("g-properties-changed", false, move |_| {
                work();
                None
            });
            Box::new(move || session.disconnect(handler))
        },
    );

    /// Kept alive from when the port opens until either side disconnects.
    static OPEN: RefCell<Vec<Rc<ExtensionEar>>> = const { RefCell::new(Vec::new()) };
}

pub fn groups() -> Rc<GroupWatch> {
    GROUPS.with(|g| g.clone())
}

pub fn idle() -> Rc<IdleWatch> {
    IDLE.with(|i| i.clone())
}

/// The current login session, from logind.
fn logind_session() -> Option<gtk::gio::DBusProxy> {
    gtk::gio::DBusProxy::for_bus_sync(
        gtk::gio::BusType::System,
        gtk::gio::DBusProxyFlags::NONE,
        None,
        "org.freedesktop.login1",
        "/org/freedesktop/login1/session/auto",
        "org.freedesktop.login1.Session",
        gtk::gio::Cancellable::NONE,
    )
    .ok()
}

fn session_property(name: &str) -> Option<gtk::glib::Variant> {
    logind_session()?.cached_property(name)
}

pub fn screen_locked() -> bool {
    session_property("LockedHint")
        .and_then(|v| v.get::<bool>())
        .unwrap_or(false)
}

/// Seconds since the last keyboard or pointer input, as reported to logind
/// by the session's idle daemon.
pub fn quiet_seconds() -> f64 {
    let idle = session_property("IdleHint")
        .and_then(|v| v.get::<bool>())
        .unwrap_or(false);
    if !idle {
        return 0.0;
    }
    let since = session_property("IdleSinceHintMonotonic")
        .and_then(|v| v.get::<u64>())
        .unwrap_or(0);
    let now = gtk::glib::monotonic_time().max(0) as u64;
    now.saturating_sub(since) as f64 / 1_000_000.0
}

/// The value `chrome.idle.queryState` returns.
pub fn idle_state(threshold: f64) -> &'static str {
    IdleWatch::state(
        Reading {
            locked: screen_locked(),
            quiet: quiet_seconds(),
        },
        threshold,
    )
}

/// What is currently watched for extensions, for the bench. Empty with no
/// listeners.
pub fn status() -> Value {
    json!({
        "groups": groups().is_listened(),
        "idle": idle().is_running(),
        "ports": OPEN.with(|o| o.borrow().len()),
    })
}

#[derive(Debug, Clone, PartialEq)]
pub struct Unsupported(pub String);

/// A port the shim opened to receive group or idle events. Only allowed for
/// extensions with the matching permission, same as the shim's own calls,
/// so it never learns more than it could query. The port's owner passes
/// incoming messages to `message` and the disconnect to `release`.
pub fn connect(
    id: &str,
    application: &str,
    allowed: bool,
    say: impl Fn(Value) + 'static,
    hears: impl Fn() -> bool + 'static,
    close: impl Fn() + 'static,
) -> Result<Rc<ExtensionEar>, Unsupported> {
    let permission = if application == IDLE_PORT {
        "idle"
    } else {
        "tabGroups"
    };
    if !allowed {
        return Err(Unsupported(format!(
            "The extension never asked for \u{201C}{permission}\u{201D}"
        )));
    }
    sweep();
    let ear = ExtensionEar::new(id, say, hears, close);
    OPEN.with(|o| o.borrow_mut().push(ear.clone()));
    (ear.say)(json!({ "ready": true }));
    Ok(ear)
}

/// Handles a message from the shim: a hello, which is answered every time.
pub fn message(ear: &Rc<ExtensionEar>, application: &str, hello: &Value) {
    if hello.get("listen").and_then(|v| v.as_bool()) != Some(true) {
        return;
    }
    ear.worker
        .set(hello.get("worker").and_then(|v| v.as_bool()) == Some(true));
    (ear.say)(json!({ "listening": true }));
    if application == IDLE_PORT {
        // The shim starts from "active", so reset and resend any missed state.
        *ear.told.borrow_mut() = "active".into();
        let every = hello.get("every").and_then(|v| v.as_f64()).unwrap_or(60.0);
        idle().add(
            ear,
            if every.is_finite() {
                every.max(15.0)
            } else {
                60.0
            },
        );
    } else {
        groups().add(ear);
    }
}

/// The port's handlers hold the ear and the ear holds the port, so both are
/// released together.
pub fn release(ear: &Rc<ExtensionEar>) {
    groups().remove(ear);
    idle().remove(ear);
    OPEN.with(|o| o.borrow_mut().retain(|e| !Rc::ptr_eq(e, ear)));
    (ear.close)();
}

/// Releases ports that disconnected without saying so.
fn sweep() {
    let gone: Vec<_> = OPEN.with(|o| {
        o.borrow()
            .iter()
            .filter(|e| !(e.hears)())
            .cloned()
            .collect()
    });
    for ear in gone {
        release(&ear);
    }
}

/// A worker's ports die with it, without always disconnecting (see
/// ExtensionNative.stopWorkerHosts). So when an extension's worker
/// restarts, release the ears its previous worker opened.
pub fn worker_gone(extension_id: &str) {
    let gone: Vec<_> = OPEN.with(|o| {
        o.borrow()
            .iter()
            .filter(|e| e.worker.get() && e.extension_id == extension_id)
            .cloned()
            .collect()
    });
    for ear in gone {
        release(&ear);
    }
}

#[cfg(test)]
mod tests {
    //! ExtensionWatchTests.swift: no work with no listeners, and one message
    //! per port (not one read per listener) when something changes.
    use super::*;

    /// A fake listening context that records what it was sent.
    struct Context {
        told: Rc<RefCell<Vec<Value>>>,
        alive: Rc<Cell<bool>>,
        ear: Rc<ExtensionEar>,
    }

    fn context() -> Context {
        let told = Rc::new(RefCell::new(Vec::new()));
        let alive = Rc::new(Cell::new(true));
        let (t, a) = (told.clone(), alive.clone());
        let ear = ExtensionEar::new(
            "test",
            move |v| t.borrow_mut().push(v),
            move || a.get(),
            || {},
        );
        Context { told, alive, ear }
    }

    fn states(c: &Context) -> Vec<String> {
        c.told
            .borrow()
            .iter()
            .filter_map(|v| v.get("state").and_then(|s| s.as_str()).map(String::from))
            .collect()
    }

    // MARK: groups

    fn shape(id: u8, name: &str, collapsed: bool) -> Shape {
        Shape {
            id: id.to_string(),
            name: name.into(),
            collapsed,
        }
    }

    struct Groups {
        now: Rc<RefCell<HashSet<Shape>>>,
        reads: Rc<Cell<usize>>,
        deferred: Rc<RefCell<Vec<Box<dyn FnOnce()>>>>,
        watch: Rc<GroupWatch>,
    }

    impl Groups {
        fn new() -> Groups {
            let now = Rc::new(RefCell::new(HashSet::new()));
            let reads = Rc::new(Cell::new(0));
            let deferred: Rc<RefCell<Vec<Box<dyn FnOnce()>>>> = Rc::new(RefCell::new(Vec::new()));
            let (n, r, d) = (now.clone(), reads.clone(), deferred.clone());
            let watch = GroupWatch::new(
                move || {
                    r.set(r.get() + 1);
                    n.borrow().clone()
                },
                move |work| d.borrow_mut().push(work),
            );
            Groups {
                now,
                reads,
                deferred,
                watch,
            }
        }
        fn set(&self, shapes: &[Shape]) {
            *self.now.borrow_mut() = shapes.iter().cloned().collect();
        }
        fn run(&self) {
            let work: Vec<_> = self.deferred.borrow_mut().drain(..).collect();
            for w in work {
                w();
            }
        }
    }

    #[test]
    fn groups_are_neither_read_nor_scheduled_while_nobody_listens() {
        let groups = Groups::new();
        for _ in 0..5 {
            groups.watch.changed();
        }
        assert_eq!(groups.reads.get(), 0);
        assert!(groups.deferred.borrow().is_empty());
        assert!(!groups.watch.is_listened());
    }

    #[test]
    fn a_group_change_is_one_word_to_each_listener() {
        let groups = Groups::new();
        let (first, second) = (context(), context());
        groups.set(&[shape(1, "Reading", false)]);
        groups.watch.add(&first.ear);
        groups.watch.add(&second.ear);
        groups.watch.add(&second.ear);
        assert_eq!(
            groups.reads.get(),
            1,
            "the groups as they are, once, as the first one starts to listen"
        );

        groups.set(&[shape(1, "Later", false), shape(2, "Work", false)]);
        for _ in 0..4 {
            groups.watch.changed();
        }
        assert_eq!(
            groups.deferred.borrow().len(),
            1,
            "several changes at once are one look"
        );
        assert!(
            first.told.borrow().is_empty(),
            "nothing is said before the change has been made"
        );
        groups.run();
        assert_eq!(groups.reads.get(), 2);
        assert_eq!(first.told.borrow().len(), 1);
        assert_eq!(first.told.borrow()[0]["changed"], json!(true));
        assert_eq!(
            second.told.borrow().len(),
            1,
            "listening twice is still one ear"
        );
    }

    #[test]
    fn a_change_an_extension_cannot_see_is_not_said() {
        let groups = Groups::new();
        let c = context();
        groups.set(&[shape(1, "Reading", false)]);
        groups.watch.add(&c.ear);
        // Opening or closing a tab in a group doesn't change what extensions see.
        groups.watch.changed();
        groups.run();
        assert!(c.told.borrow().is_empty());
        // Collapsing is visible to extensions.
        groups.set(&[shape(1, "Reading", true)]);
        groups.watch.changed();
        groups.run();
        assert_eq!(c.told.borrow().len(), 1);
        // Repeating the same state sends nothing.
        groups.watch.changed();
        groups.run();
        assert_eq!(c.told.borrow().len(), 1);
    }

    #[test]
    fn a_context_that_has_gone_is_dropped_and_the_last_one_going_stops_the_watch() {
        let groups = Groups::new();
        let (gone, staying) = (context(), context());
        groups.watch.add(&gone.ear);
        groups.watch.add(&staying.ear);
        gone.alive.set(false);
        groups.set(&[shape(1, "New", false)]);
        groups.watch.changed();
        groups.run();
        assert!(gone.told.borrow().is_empty());
        assert_eq!(staying.told.borrow().len(), 1);
        groups.watch.remove(&staying.ear);
        assert!(!groups.watch.is_listened());
        let reads = groups.reads.get();
        groups.watch.changed();
        assert!(groups.deferred.borrow().is_empty());
        assert_eq!(groups.reads.get(), reads);
    }

    // MARK: idle

    struct Scheduled {
        delay: f64,
        work: Option<Box<dyn FnOnce()>>,
        cancelled: bool,
    }

    /// A manual clock that records what was scheduled and cancelled.
    struct Idle {
        reading: Rc<Cell<Reading>>,
        scheduled: Rc<RefCell<Vec<Scheduled>>>,
        observing: Rc<Cell<usize>>,
        stopped_observing: Rc<Cell<usize>>,
        watch: Rc<IdleWatch>,
    }

    impl Idle {
        fn new() -> Idle {
            let reading = Rc::new(Cell::new(Reading {
                locked: false,
                quiet: 0.0,
            }));
            let scheduled: Rc<RefCell<Vec<Scheduled>>> = Rc::new(RefCell::new(Vec::new()));
            let observing = Rc::new(Cell::new(0));
            let stopped_observing = Rc::new(Cell::new(0));
            let (r, s, o, so) = (
                reading.clone(),
                scheduled.clone(),
                observing.clone(),
                stopped_observing.clone(),
            );
            let watch = IdleWatch::new(
                move || r.get(),
                move |delay, work| {
                    s.borrow_mut().push(Scheduled {
                        delay,
                        work: Some(work),
                        cancelled: false,
                    });
                    let index = s.borrow().len() - 1;
                    let s = s.clone();
                    Box::new(move || s.borrow_mut()[index].cancelled = true)
                },
                move |_| {
                    o.set(o.get() + 1);
                    let so = so.clone();
                    Box::new(move || so.set(so.get() + 1))
                },
            );
            Idle {
                reading,
                scheduled,
                observing,
                stopped_observing,
                watch,
            }
        }
        fn set(&self, locked: bool, quiet: f64) {
            self.reading.set(Reading { locked, quiet });
        }
        fn pending(&self) -> Vec<f64> {
            self.scheduled
                .borrow()
                .iter()
                .filter(|s| !s.cancelled)
                .map(|s| s.delay)
                .collect()
        }
        /// Advances to the next scheduled check and runs it.
        fn tick(&self) {
            let work = {
                let mut s = self.scheduled.borrow_mut();
                s.iter_mut()
                    .rev()
                    .find(|s| !s.cancelled)
                    .and_then(|s| s.work.take())
            };
            if let Some(work) = work {
                work();
            }
        }
    }

    #[test]
    fn nothing_is_scheduled_or_observed_for_idleness_while_nobody_listens() {
        let idle = Idle::new();
        assert!(!idle.watch.is_running());
        assert!(idle.scheduled.borrow().is_empty());
        assert_eq!(idle.observing.get(), 0);
    }

    #[test]
    fn idle_is_looked_for_when_it_could_begin_not_every_fifteen_seconds() {
        let idle = Idle::new();
        let c = context();
        idle.set(false, 10.0);
        idle.watch.add(&c.ear, 60.0);
        assert!(c.told.borrow().is_empty(), "active, as the shim begins");
        assert_eq!(
            idle.pending().len(),
            1,
            "one look, not a timer that repeats"
        );
        assert_eq!(
            idle.pending()[0],
            51.0,
            "the 50 s still to go, and a second over"
        );
        assert_eq!(idle.observing.get(), 1);

        idle.set(false, 61.0);
        idle.tick();
        assert_eq!(states(&c), ["idle"]);
        assert_eq!(idle.pending().len(), 1);
        assert_eq!(
            idle.pending()[0],
            15.0,
            "coming back is looked for as often as it was"
        );
    }

    #[test]
    fn someone_who_was_active_in_the_meantime_puts_the_look_off() {
        let idle = Idle::new();
        let c = context();
        idle.set(false, 10.0);
        idle.watch.add(&c.ear, 60.0);
        idle.set(false, 2.0);
        idle.tick();
        assert!(c.told.borrow().is_empty());
        assert_eq!(idle.pending()[0], 59.0);
    }

    #[test]
    fn locking_is_told_at_once_and_waits_for_the_unlock() {
        let idle = Idle::new();
        let c = context();
        idle.watch.add(&c.ear, 60.0);
        idle.set(true, 3.0);
        idle.watch.check();
        assert_eq!(states(&c), ["locked"]);
        assert_eq!(idle.pending().len(), 1);
        assert!(idle.pending()[0] >= 60.0, "no quick look while locked");
        idle.set(false, 1.0);
        idle.watch.check();
        assert_eq!(states(&c), ["locked", "active"]);
    }

    #[test]
    fn the_nearest_look_serves_every_listener() {
        let idle = Idle::new();
        let (short, long) = (context(), context());
        idle.set(false, 20.0);
        idle.watch.add(&long.ear, 300.0);
        idle.watch.add(&short.ear, 30.0);
        assert_eq!(
            idle.pending().len(),
            1,
            "the earlier look is put off, not kept"
        );
        assert_eq!(idle.pending()[0], 11.0);
        idle.set(false, 31.0);
        idle.tick();
        assert_eq!(short.told.borrow().len(), 1);
        assert!(long.told.borrow().is_empty());
    }

    #[test]
    fn the_last_listener_going_ends_the_looks_and_the_observing() {
        let idle = Idle::new();
        let (first, second) = (context(), context());
        idle.watch.add(&first.ear, 60.0);
        idle.watch.add(&second.ear, 60.0);
        assert_eq!(idle.observing.get(), 1, "one observer for both");
        idle.watch.remove(&first.ear);
        assert!(idle.watch.is_running());
        idle.watch.remove(&second.ear);
        assert!(!idle.watch.is_running());
        assert!(idle.pending().is_empty(), "nothing left scheduled");
        assert_eq!(idle.stopped_observing.get(), 1);
    }

    #[test]
    fn a_context_that_has_gone_ends_the_looks_at_the_next_one() {
        let idle = Idle::new();
        let c = context();
        idle.watch.add(&c.ear, 60.0);
        c.alive.set(false);
        idle.tick();
        assert!(!idle.watch.is_running());
        assert!(idle.pending().is_empty());
    }

    #[test]
    fn a_listener_added_again_is_told_what_it_may_have_missed() {
        let idle = Idle::new();
        let c = context();
        idle.set(false, 100.0);
        idle.watch.add(&c.ear, 60.0);
        assert_eq!(c.told.borrow().len(), 1);
        // The shim repeats hello (the first may have been lost) and starts
        // from active, so idle is sent again.
        *c.ear.told.borrow_mut() = "active".into();
        idle.watch.add(&c.ear, 60.0);
        assert_eq!(c.told.borrow().len(), 2);
        assert_eq!(idle.pending().len(), 1);
    }

    #[test]
    fn state_and_wait() {
        let r = |locked, quiet| Reading { locked, quiet };
        assert_eq!(IdleWatch::state(r(false, 59.0), 60.0), "active");
        assert_eq!(IdleWatch::state(r(false, 60.0), 60.0), "idle");
        assert_eq!(
            IdleWatch::state(r(true, 600.0), 60.0),
            "locked",
            "locked beats idle"
        );
        assert_eq!(IdleWatch::wait("active", 0.0, 60.0), 61.0);
        assert_eq!(IdleWatch::wait("active", 59.0, 60.0), 2.0);
        assert_eq!(IdleWatch::wait("idle", 90.0, 60.0), 15.0);
    }
}
