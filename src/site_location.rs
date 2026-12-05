//! Port of SiteLocation.swift: where you are, for a page you let ask.
//!
//! Answering a page's question (Browser.askedForLocation, here
//! page_questions' permission bar) is only half of it. WebKit then asks the
//! app for the position through the geolocation manager of the page's
//! network session. Upstream sets a C provider on it because the Mac's WebKit
//! asks nobody without one; WebKitGTK's manager has the same hooks as signals
//! (`start`, `stop`, `enable-high-accuracy`), and Search answers them here.
//!
//! On Linux CoreLocation is GeoClue2 (`org.freedesktop.GeoClue2` on the
//! system bus): its agent asks you, as macOS's Location Services do. GeoClue
//! is touched only when WebKit starts updating, which it does only after a
//! page has been allowed, so the system's question comes after yours, never
//! at launch. A test run never touches GeoClue at all: the page is told its
//! position can't be found.

use gtk::gio;
use gtk::glib;
use gtk::prelude::*;
use std::cell::RefCell;
use std::rc::Rc;

/// CLAuthorizationStatus, as much of it as SiteLocation reads.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Status {
    NotDetermined,
    Denied,
    Restricted,
    Authorized,
}

/// A CLLocation's parts WebKit is handed. Negative accuracies, courses and
/// speeds mean "not known", as CoreLocation's do.
#[derive(Clone, Debug, PartialEq)]
pub struct Place {
    /// Seconds since 1970.
    pub timestamp: f64,
    pub latitude: f64,
    pub longitude: f64,
    pub horizontal_accuracy: f64,
    pub altitude: f64,
    pub vertical_accuracy: f64,
    pub course: f64,
    pub speed: f64,
}

/// CLError's codes SiteLocation tells apart.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LocateError {
    LocationUnknown,
    Denied,
    Other,
}

type Hook<T> = Option<Box<dyn Fn(T)>>;

/// What stands in for CoreLocation: GeoClue, or a test's.
pub trait Locating {
    fn status(&self) -> Status;
    fn precise(&self) -> bool;
    fn set_precise(&self, on: bool);
    /// The system's own question. Only ever called while a page you allowed
    /// is waiting for its position.
    fn ask(&self);
    fn start(&self);
    fn stop(&self);
    fn set_status_changed(&self, f: Box<dyn Fn()>);
    fn set_found(&self, f: Box<dyn Fn(Place)>);
    fn set_failed(&self, f: Box<dyn Fn(LocateError)>);
}

/// One geolocation manager waiting for a position (upstream's Ref). A
/// WebKit manager, or a test's.
pub trait Waiter {
    fn id(&self) -> usize;
    fn changed(&self, place: &Place);
    fn failed(&self);
}

impl Waiter for webkit6::GeolocationManager {
    fn id(&self) -> usize {
        use glib::translate::ToGlibPtr;
        let p: *mut webkit6::ffi::WebKitGeolocationManager = self.to_glib_none().0;
        p as usize
    }
    fn changed(&self, place: &Place) {
        let mut position = webkit6::GeolocationPosition::new(
            place.latitude,
            place.longitude,
            place.horizontal_accuracy.max(0.0),
        );
        position.set_timestamp(place.timestamp.max(0.0) as u64);
        if place.vertical_accuracy >= 0.0 {
            position.set_altitude(place.altitude);
            position.set_altitude_accuracy(place.vertical_accuracy);
        }
        if place.course >= 0.0 {
            position.set_heading(place.course);
        }
        if place.speed >= 0.0 {
            position.set_speed(place.speed);
        }
        self.update_position(&mut position);
    }
    fn failed(&self) {
        webkit6::GeolocationManager::failed(self, "");
    }
}

/// GeoClue2 itself, made the first time a page you allowed wants a position.
pub struct GeoClue {
    client: RefCell<Option<gio::DBusProxy>>,
    status: RefCell<Status>,
    precise: RefCell<bool>,
    running: RefCell<bool>,
    status_changed: RefCell<Option<Box<dyn Fn()>>>,
    found: RefCell<Hook<Place>>,
    failed: RefCell<Hook<LocateError>>,
}

thread_local! {
    static CLUE: RefCell<std::rc::Weak<GeoClue>> = const { RefCell::new(std::rc::Weak::new()) };
}

const GEOCLUE: &str = "org.freedesktop.GeoClue2";
/// GClueAccuracyLevel: CITY stands for a hundred metres, EXACT for the best.
const CITY: u32 = 4;
const EXACT: u32 = 8;

impl GeoClue {
    pub fn new() -> Rc<GeoClue> {
        // Whether the system has GeoClue at all decides the status: without
        // it nobody can be asked, which is macOS's "restricted".
        let status = match gio::bus_get_sync(gio::BusType::System, gio::Cancellable::NONE) {
            Ok(bus) => {
                let owned = bus
                    .call_sync(
                        Some("org.freedesktop.DBus"),
                        "/org/freedesktop/DBus",
                        "org.freedesktop.DBus",
                        "ListActivatableNames",
                        None,
                        None,
                        gio::DBusCallFlags::NONE,
                        1000,
                        gio::Cancellable::NONE,
                    )
                    .ok()
                    .and_then(|v| v.child_value(0).get::<Vec<String>>())
                    .unwrap_or_default();
                if owned.iter().any(|n| n == GEOCLUE) {
                    Status::NotDetermined
                } else {
                    Status::Restricted
                }
            }
            Err(_) => Status::Restricted,
        };
        Rc::new(GeoClue {
            client: RefCell::new(None),
            status: RefCell::new(status),
            precise: RefCell::new(false),
            running: RefCell::new(false),
            status_changed: RefCell::new(None),
            found: RefCell::new(None),
            failed: RefCell::new(None),
        })
    }

    fn level(&self) -> u32 {
        if *self.precise.borrow() { EXACT } else { CITY }
    }

    /// The client GeoClue keeps for this app, asked for once.
    fn client(self: &Rc<Self>) -> Option<gio::DBusProxy> {
        if let Some(c) = self.client.borrow().as_ref() {
            return Some(c.clone());
        }
        let manager = gio::DBusProxy::for_bus_sync(
            gio::BusType::System,
            gio::DBusProxyFlags::NONE,
            None,
            GEOCLUE,
            "/org/freedesktop/GeoClue2/Manager",
            "org.freedesktop.GeoClue2.Manager",
            gio::Cancellable::NONE,
        )
        .ok()?;
        let path = manager
            .call_sync(
                "GetClient",
                None,
                gio::DBusCallFlags::NONE,
                5000,
                gio::Cancellable::NONE,
            )
            .ok()?
            .child_value(0)
            .str()?
            .to_string();
        let client = gio::DBusProxy::for_bus_sync(
            gio::BusType::System,
            gio::DBusProxyFlags::NONE,
            None,
            GEOCLUE,
            &path,
            "org.freedesktop.GeoClue2.Client",
            gio::Cancellable::NONE,
        )
        .ok()?;
        self.set(&client, "DesktopId", &"search".to_variant());
        self.set(
            &client,
            "RequestedAccuracyLevel",
            &self.level().to_variant(),
        );
        // The proxy's signals come on this (main) thread; the closure has to be
        // Send, so it finds this GeoClue again through the thread's own slot.
        CLUE.with(|c| *c.borrow_mut() = Rc::downgrade(self));
        // The `None` is every signal, not one by name: gio takes a detail
        // here once its GLib 2.72 calls are turned on (Cargo.toml).
        client.connect_g_signal(None, |_, _, signal, args| {
            if signal != "LocationUpdated" {
                return;
            }
            let Some(path) = args.child_value(1).str().map(String::from) else {
                return;
            };
            let Some(me) = CLUE.with(|c| c.borrow().upgrade()) else {
                return;
            };
            if let Some(place) = GeoClue::read(&path)
                && let Some(f) = me.found.borrow().as_ref()
            {
                f(place)
            }
        });
        *self.client.borrow_mut() = Some(client.clone());
        Some(client)
    }

    fn set(&self, client: &gio::DBusProxy, name: &str, value: &glib::Variant) {
        let _ = client.connection().call_sync(
            Some(GEOCLUE),
            &client.object_path(),
            "org.freedesktop.DBus.Properties",
            "Set",
            Some(&("org.freedesktop.GeoClue2.Client", name, value.to_variant()).to_variant()),
            None,
            gio::DBusCallFlags::NONE,
            5000,
            gio::Cancellable::NONE,
        );
    }

    /// One org.freedesktop.GeoClue2.Location, as a Place.
    fn read(path: &str) -> Option<Place> {
        let location = gio::DBusProxy::for_bus_sync(
            gio::BusType::System,
            gio::DBusProxyFlags::NONE,
            None,
            GEOCLUE,
            path,
            "org.freedesktop.GeoClue2.Location",
            gio::Cancellable::NONE,
        )
        .ok()?;
        let f = |name: &str| location.cached_property(name).and_then(|v| v.get::<f64>());
        // GeoClue says -1.7976931348623157e+308 for what it doesn't know.
        let known = |v: Option<f64>| v.filter(|v| *v > -1e300);
        let timestamp = location
            .cached_property("Timestamp")
            .and_then(|v| v.get::<(u64, u64)>())
            .map(|(s, us)| s as f64 + us as f64 / 1e6)
            .unwrap_or(0.0);
        let altitude = known(f("Altitude"));
        Some(Place {
            timestamp,
            latitude: f("Latitude")?,
            longitude: f("Longitude")?,
            horizontal_accuracy: f("Accuracy").unwrap_or(0.0),
            altitude: altitude.unwrap_or(0.0),
            // GeoClue gives no altitude accuracy: an altitude it knows is
            // given with the horizontal one.
            vertical_accuracy: if altitude.is_some() {
                f("Accuracy").unwrap_or(0.0)
            } else {
                -1.0
            },
            course: known(f("Heading")).filter(|h| *h >= 0.0).unwrap_or(-1.0),
            speed: known(f("Speed")).filter(|s| *s >= 0.0).unwrap_or(-1.0),
        })
    }
}

/// Hands an Rc<GeoClue> to SiteLocation as a Locating.
struct Shared(Rc<GeoClue>);

impl Locating for Shared {
    fn status(&self) -> Status {
        *self.0.status.borrow()
    }
    fn precise(&self) -> bool {
        *self.0.precise.borrow()
    }
    fn set_precise(&self, on: bool) {
        *self.0.precise.borrow_mut() = on;
        if let Some(c) = self.0.client.borrow().as_ref() {
            self.0
                .set(c, "RequestedAccuracyLevel", &self.0.level().to_variant());
        }
    }
    /// GeoClue's agent asks when the client starts: asking is starting.
    fn ask(&self) {
        self.start()
    }
    fn start(&self) {
        if *self.0.running.borrow() {
            return;
        }
        let Some(client) = self.0.client() else {
            *self.0.status.borrow_mut() = Status::Restricted;
            if let Some(f) = self.0.status_changed.borrow().as_ref() {
                f()
            }
            return;
        };
        let me = Rc::downgrade(&self.0);
        *self.0.running.borrow_mut() = true;
        client.call(
            "Start",
            None,
            gio::DBusCallFlags::NONE,
            -1,
            gio::Cancellable::NONE,
            move |r| {
                let Some(me) = me.upgrade() else { return };
                let before = *me.status.borrow();
                match r {
                    Ok(_) => *me.status.borrow_mut() = Status::Authorized,
                    Err(e) => {
                        *me.running.borrow_mut() = false;
                        let denied = gio::DBusError::remote_error(&e)
                            .map(|n| n.as_str().contains("AccessDenied"))
                            .unwrap_or(false);
                        if denied {
                            *me.status.borrow_mut() = Status::Denied;
                            if let Some(f) = me.failed.borrow().as_ref() {
                                f(LocateError::Denied)
                            }
                        } else if let Some(f) = me.failed.borrow().as_ref() {
                            f(LocateError::Other)
                        }
                    }
                }
                if before != *me.status.borrow()
                    && let Some(f) = me.status_changed.borrow().as_ref()
                {
                    f()
                }
            },
        );
    }
    fn stop(&self) {
        if !self.0.running.replace(false) {
            return;
        }
        if let Some(c) = self.0.client.borrow().as_ref() {
            c.call(
                "Stop",
                None,
                gio::DBusCallFlags::NONE,
                -1,
                gio::Cancellable::NONE,
                |_| {},
            );
        }
    }
    fn set_status_changed(&self, f: Box<dyn Fn()>) {
        *self.0.status_changed.borrow_mut() = Some(f);
    }
    fn set_found(&self, f: Box<dyn Fn(Place)>) {
        *self.0.found.borrow_mut() = Some(f);
    }
    fn set_failed(&self, f: Box<dyn Fn(LocateError)>) {
        *self.0.failed.borrow_mut() = Some(f);
    }
}

type MakeLocator = Box<dyn Fn() -> Option<Box<dyn Locating>>>;

pub struct SiteLocation {
    /// Makes the locator the first time one is needed. A test run gets none,
    /// so GeoClue is never touched there; tests put in their own.
    pub make_locator: RefCell<MakeLocator>,
    /// Told when the system refuses Search the location, so the page you
    /// allowed isn't simply left with an error and no reason.
    pub refused: RefCell<Box<dyn Fn()>>,
    locator: RefCell<Option<Box<dyn Locating>>>,
    /// The geolocation managers waiting for a position (one per session).
    waiting: RefCell<Vec<Rc<dyn Waiter>>>,
    precise: RefCell<bool>,
    told: RefCell<bool>,
    /// Every manager the provider was set on.
    provided: RefCell<Vec<usize>>,
}

thread_local! {
    static SHARED: Rc<SiteLocation> = Rc::new(SiteLocation::new());
}

pub fn shared() -> Rc<SiteLocation> {
    SHARED.with(Rc::clone)
}

impl SiteLocation {
    fn new() -> SiteLocation {
        SiteLocation {
            make_locator: RefCell::new(Box::new(|| {
                if crate::store::testing() {
                    None
                } else {
                    Some(Box::new(Shared(GeoClue::new())) as Box<dyn Locating>)
                }
            })),
            refused: RefCell::new(Box::new(|| {
                crate::windows::announce("Your system isn't sharing your location with Search")
            })),
            locator: RefCell::new(None),
            waiting: RefCell::new(Vec::new()),
            precise: RefCell::new(false),
            told: RefCell::new(false),
            provided: RefCell::new(Vec::new()),
        }
    }

    /// Set on the web context's geolocation manager, once (every page of
    /// every session shares it). Nothing here asks the system anything.
    pub fn provide() {
        let Some(manager) = webkit6::WebContext::default().and_then(|c| c.geolocation_manager())
        else {
            return;
        };
        let me = shared();
        let id = Waiter::id(&manager);
        if me.provided.borrow().contains(&id) {
            return;
        }
        me.provided.borrow_mut().push(id);
        manager.connect_start(|m| {
            shared().start(Rc::new(m.clone()));
            true
        });
        manager.connect_stop(|m| shared().stop(Waiter::id(m)));
        manager.connect_enable_high_accuracy_notify(|m| {
            shared().set_precise(m.enables_high_accuracy())
        });
    }

    // MARK: - WebKit's calls

    pub fn start(self: &Rc<Self>, manager: Rc<dyn Waiter>) {
        if !self.waiting.borrow().iter().any(|w| w.id() == manager.id()) {
            self.waiting.borrow_mut().push(manager);
        }
        *self.told.borrow_mut() = false;
        if self.locator.borrow().is_none() {
            let made = (self.make_locator.borrow())();
            if let Some(l) = made.as_ref() {
                let me = Rc::downgrade(self);
                l.set_status_changed(Box::new(move || {
                    if let Some(s) = me.upgrade() {
                        s.status_changed()
                    }
                }));
                let me = Rc::downgrade(self);
                l.set_found(Box::new(move |p| {
                    if let Some(s) = me.upgrade() {
                        s.found(&p)
                    }
                }));
                let me = Rc::downgrade(self);
                l.set_failed(Box::new(move |e| {
                    if let Some(s) = me.upgrade() {
                        s.failed(e)
                    }
                }));
            }
            *self.locator.borrow_mut() = made;
        }
        let status = {
            let locator = self.locator.borrow();
            let Some(locator) = locator.as_ref() else {
                drop(locator);
                return self.fail();
            };
            locator.set_precise(*self.precise.borrow());
            locator.status()
        };
        match status {
            Status::NotDetermined => self.with_locator(|l| l.ask()),
            Status::Denied | Status::Restricted => self.refuse(),
            Status::Authorized => self.with_locator(|l| l.start()),
        }
    }

    pub fn stop(&self, manager: usize) {
        self.waiting.borrow_mut().retain(|w| w.id() != manager);
        if self.waiting.borrow().is_empty() {
            self.with_locator(|l| l.stop());
        }
    }

    pub fn set_precise(&self, on: bool) {
        *self.precise.borrow_mut() = on;
        self.with_locator(|l| l.set_precise(on));
    }

    fn with_locator(&self, f: impl FnOnce(&dyn Locating)) {
        if let Some(l) = self.locator.borrow().as_ref() {
            f(l.as_ref())
        }
    }

    // MARK: - The locator's answers

    fn status_changed(&self) {
        if self.waiting.borrow().is_empty() {
            return;
        }
        let Some(status) = self.locator.borrow().as_ref().map(|l| l.status()) else {
            return;
        };
        match status {
            Status::NotDetermined => {}
            Status::Denied | Status::Restricted => self.refuse(),
            Status::Authorized => self.with_locator(|l| l.start()),
        }
    }

    fn found(&self, place: &Place) {
        let waiting = self.waiting.borrow().clone();
        for manager in waiting {
            manager.changed(place)
        }
    }

    fn failed(&self, error: LocateError) {
        match error {
            // Not known yet is the locator still looking: it keeps trying.
            LocateError::LocationUnknown => {}
            LocateError::Denied => self.refuse(),
            LocateError::Other => self.fail(),
        }
    }

    /// The system said no, now or before: the page is told, and you once.
    fn refuse(&self) {
        if !self.told.replace(true) {
            (self.refused.borrow())();
        }
        self.fail()
    }

    fn fail(&self) {
        let waiting = self.waiting.borrow().clone();
        for manager in waiting {
            manager.failed()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::Cell;

    #[derive(Default)]
    struct Fake {
        status: Cell<Option<Status>>,
        precise: Cell<bool>,
        asked: Cell<u32>,
        started: Cell<u32>,
        stopped: Cell<u32>,
        status_changed: RefCell<Option<Box<dyn Fn()>>>,
        found: RefCell<Hook<Place>>,
        failed: RefCell<Hook<LocateError>>,
    }

    struct Handle(Rc<Fake>);
    impl Locating for Handle {
        fn status(&self) -> Status {
            self.0.status.get().unwrap_or(Status::NotDetermined)
        }
        fn precise(&self) -> bool {
            self.0.precise.get()
        }
        fn set_precise(&self, on: bool) {
            self.0.precise.set(on)
        }
        fn ask(&self) {
            self.0.asked.set(self.0.asked.get() + 1)
        }
        fn start(&self) {
            self.0.started.set(self.0.started.get() + 1)
        }
        fn stop(&self) {
            self.0.stopped.set(self.0.stopped.get() + 1)
        }
        fn set_status_changed(&self, f: Box<dyn Fn()>) {
            *self.0.status_changed.borrow_mut() = Some(f)
        }
        fn set_found(&self, f: Box<dyn Fn(Place)>) {
            *self.0.found.borrow_mut() = Some(f)
        }
        fn set_failed(&self, f: Box<dyn Fn(LocateError)>) {
            *self.0.failed.borrow_mut() = Some(f)
        }
    }

    #[derive(Default)]
    struct Manager {
        id: usize,
        places: RefCell<Vec<Place>>,
        failures: Cell<u32>,
    }
    impl Waiter for Manager {
        fn id(&self) -> usize {
            self.id
        }
        fn changed(&self, place: &Place) {
            self.places.borrow_mut().push(place.clone())
        }
        fn failed(&self) {
            self.failures.set(self.failures.get() + 1)
        }
    }

    fn rig(status: Status) -> (Rc<SiteLocation>, Rc<Fake>, Rc<Cell<u32>>) {
        let s = Rc::new(SiteLocation::new());
        let fake = Rc::new(Fake::default());
        fake.status.set(Some(status));
        let f = fake.clone();
        *s.make_locator.borrow_mut() = Box::new(move || Some(Box::new(Handle(f.clone()))));
        let refusals = Rc::new(Cell::new(0));
        let r = refusals.clone();
        *s.refused.borrow_mut() = Box::new(move || r.set(r.get() + 1));
        (s, fake, refusals)
    }

    fn place() -> Place {
        Place {
            timestamp: 1.0,
            latitude: 52.5,
            longitude: 13.4,
            horizontal_accuracy: 30.0,
            altitude: 0.0,
            vertical_accuracy: -1.0,
            course: -1.0,
            speed: -1.0,
        }
    }

    #[test]
    fn no_locator_fails_the_page() {
        let s = Rc::new(SiteLocation::new());
        *s.make_locator.borrow_mut() = Box::new(|| None);
        let m = Rc::new(Manager {
            id: 1,
            ..Default::default()
        });
        s.start(m.clone());
        assert_eq!(m.failures.get(), 1);
    }

    #[test]
    fn not_determined_asks_then_starts_when_allowed() {
        let (s, fake, refusals) = rig(Status::NotDetermined);
        let m = Rc::new(Manager {
            id: 1,
            ..Default::default()
        });
        s.start(m.clone());
        assert_eq!((fake.asked.get(), fake.started.get()), (1, 0));
        fake.status.set(Some(Status::Authorized));
        (fake.status_changed.borrow().as_ref().unwrap())();
        assert_eq!(fake.started.get(), 1);
        (fake.found.borrow().as_ref().unwrap())(place());
        assert_eq!(m.places.borrow().len(), 1);
        assert_eq!(refusals.get(), 0);
    }

    #[test]
    fn refused_is_said_once_and_every_page_fails() {
        let (s, fake, refusals) = rig(Status::Denied);
        let a = Rc::new(Manager {
            id: 1,
            ..Default::default()
        });
        s.start(a.clone());
        assert_eq!(refusals.get(), 1);
        assert_eq!(a.failures.get(), 1);
        (fake.failed.borrow().as_ref().unwrap())(LocateError::Denied);
        assert_eq!(refusals.get(), 1);
        assert_eq!(a.failures.get(), 2);
    }

    #[test]
    fn unknown_keeps_looking_other_errors_fail() {
        let (s, fake, _) = rig(Status::Authorized);
        let m = Rc::new(Manager {
            id: 1,
            ..Default::default()
        });
        s.start(m.clone());
        (fake.failed.borrow().as_ref().unwrap())(LocateError::LocationUnknown);
        assert_eq!(m.failures.get(), 0);
        (fake.failed.borrow().as_ref().unwrap())(LocateError::Other);
        assert_eq!(m.failures.get(), 1);
    }

    #[test]
    fn stops_only_when_nobody_waits_and_precision_carries() {
        let (s, fake, _) = rig(Status::Authorized);
        s.set_precise(true);
        let a = Rc::new(Manager {
            id: 1,
            ..Default::default()
        });
        let b = Rc::new(Manager {
            id: 2,
            ..Default::default()
        });
        s.start(a.clone());
        s.start(b.clone());
        s.start(a.clone());
        assert!(fake.precise.get());
        assert_eq!(s.waiting.borrow().len(), 2);
        s.stop(1);
        assert_eq!(fake.stopped.get(), 0);
        s.stop(2);
        assert_eq!(fake.stopped.get(), 1);
    }
}
