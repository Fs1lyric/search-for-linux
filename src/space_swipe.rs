//! Port of SpaceSwipe.swift: spaces, paged through.
//!
//! In the column, two fingers sideways go from one space to the next, the
//! rows following them, as in Arc; in the bar across the top, the same up
//! and down, the row of tabs following them — or a mouse wheel's notch,
//! one space at a time, or the mouse's back and forward buttons with the
//! pointer over the tabs. Past the last space a new one is made in place.
//!
//! Port differences, all of them where AppKit's events or SwiftUI's views
//! have no counterpart:
//! - **No event monitor.** Upstream reads the trackpad's scroll events
//!   before any view sees them (`NSEvent.addLocalMonitorForEvents`) and
//!   hands back the ones it doesn't want. GTK has no such tap: a
//!   `GtkEventControllerScroll` in the capture phase on the window does
//!   the same job, and `moved` answering false lets the event run on to
//!   the rows under it, which is what returning the event does there.
//! - **Phases.** `began`/`changed`/`ended` are the controller's own
//!   begin/scroll/end; a `mayBegin` (two fingers resting) is never told,
//!   so `fingersDown` is set as the gesture begins. The glide after the
//!   fingers lift is GTK's `decelerate`, which is told once rather than
//!   as a run of events, so `gliding` is set there and cleared at the next
//!   gesture.
//! - **Which device.** GTK says whether a scroll came from a mouse wheel
//!   (`GDK_SCROLL_WHEEL` / no deltas of its own) or a trackpad, which is
//!   what `hasPreciseScrollingDeltas` says.
//! - **The map.** Upstream's column draws every space's rows side by side
//!   (SideBar.others) and slides the lot. The port draws the space it
//!   shows and, beside it, the one coming in — the two the swipe can see —
//!   and shifts them together (`shift`). The rest of the map comes with
//!   side.rs's own rework.
//! - **The spring** steps on the widget's frame clock
//!   (`add_tick_callback`) in place of CADisplayLink, with the same maths
//!   and the same numbers; a hidden window gets frames all the same, so
//!   the `watch` timer that stands in for them is not needed.
//! - `glidesHidden`, `feed`, `feedSwipe` and `started` are the bench's way
//!   in; the port's headless script drives `began`/`moved`/`ended` the
//!   same way through the `swipe:` step.

use crate::browser::BrowserRef;
use gtk::prelude::*;
use std::cell::{Cell, RefCell};
use std::rc::Rc;

/// Not quite in place: drawn in place, the map still showing (land).
pub const HAIR: f64 = 0.001;

/// How long after a space comes before another can.
pub const REST: f64 = 0.4;
/// How long after a stroke a stroke the other way is the hand coming
/// back, let go by (began).
pub const BACK: f64 = 0.2;

/// How quickly the spring pulls, a second (SwipeGlide.pull).
const PULL: f64 = 34.0;

/// How far the fingers have to go for the next space to come: 50 points in
/// the column; in a bar only 52 tall, most of its height.
pub fn enough(browser: &BrowserRef) -> f64 {
    if crate::prefs::with(|p| p.sidebar()) {
        50.0
    } else {
        strip() * 0.6
    }
}

/// A page of the spaces: the column's width, or the bar's height.
pub fn page(browser: &BrowserRef) -> f64 {
    let _ = browser;
    if crate::prefs::with(|p| p.sidebar()) {
        crate::prefs::with(|p| p.column_width())
    } else {
        strip()
    }
}

fn strip() -> f64 {
    crate::design::metrics::strip(crate::prefs::with(|p| p.compact_strip()), false)
}

fn now() -> f64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs_f64())
        .unwrap_or(0.0)
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Axis {
    Undecided,
    Across,
    Along,
}

/// The swipe between spaces: one for the app, as upstream's `shared` is.
pub struct SpaceSwipe {
    browser: RefCell<Option<BrowserRef>>,
    axis: Cell<Axis>,
    tracking: Cell<bool>,
    /// The glide after a swipe that was taken, which is taken too.
    gliding: Cell<bool>,
    gathered: Cell<(f64, f64)>,
    /// When the wheel last turned over the bar, whether a space came of it
    /// or not.
    notched: Cell<f64>,
    /// Until when a new gesture is let go by.
    resting: Cell<f64>,
    /// A gesture let go by while resting, kept whole, glide included.
    ignoring: Cell<bool>,
    /// A gesture begun while resting: let go by only once it shows it goes
    /// back the way the last space came.
    early: Cell<bool>,
    /// Which way the last space came: 1 the next, -1 the one before.
    last_step: Cell<i32>,
    /// Where the fingers had the rows lately, for how fast they were going.
    trail: RefCell<Vec<(f64, f64)>>,
    /// That speed, in points a second, for the slide that follows.
    let_go_speed: Cell<Option<f64>>,
    /// When two fingers last moved over the tabs (pressed).
    fingers_at: Cell<f64>,
    /// True once the fingers have the rows.
    holding: Cell<bool>,
    base: Cell<f64>,
    /// Two fingers on the trackpad: the hand about to go on.
    fingers_down: Cell<bool>,
    /// The space on its way in, to be taken a moment after its rows stop.
    landing: RefCell<Option<gtk::glib::SourceId>>,
}

thread_local! {
    static SHARED: Rc<SpaceSwipe> = Rc::new(SpaceSwipe {
        browser: RefCell::new(None),
        axis: Cell::new(Axis::Undecided),
        tracking: Cell::new(false),
        gliding: Cell::new(false),
        gathered: Cell::new((0.0, 0.0)),
        notched: Cell::new(f64::NEG_INFINITY),
        resting: Cell::new(f64::NEG_INFINITY),
        ignoring: Cell::new(false),
        early: Cell::new(false),
        last_step: Cell::new(0),
        trail: RefCell::new(Vec::new()),
        let_go_speed: Cell::new(None),
        fingers_at: Cell::new(0.0),
        holding: Cell::new(false),
        base: Cell::new(0.0),
        fingers_down: Cell::new(false),
        landing: RefCell::new(None),
    });
}

/// The one swipe, as upstream's `SpaceSwipe.shared`.
pub fn shared() -> Rc<SpaceSwipe> {
    SHARED.with(|s| s.clone())
}

impl SpaceSwipe {
    /// The window the fingers are over.
    pub fn start(&self, browser: &BrowserRef) {
        *self.browser.borrow_mut() = Some(browser.clone());
    }

    fn browser(&self) -> Option<BrowserRef> {
        self.browser.borrow().clone()
    }

    /// The furthest page a stroke or a notch can bring: the card for a new
    /// space past the last one, but not while there is only one space.
    pub fn furthest(&self, browser: &BrowserRef) -> i32 {
        let count = browser.spaces().len() as i32;
        if count > 1 || browser.making_space.get() {
            count
        } else {
            count - 1
        }
    }

    /// With profiles in one window, past this window's first space or its
    /// last: the space of the profile that comes before or after.
    pub fn beyond(&self, browser: &BrowserRef, target: i32) -> Option<String> {
        if target < 0 {
            return browser.space_beyond(-1);
        }
        if target >= browser.spaces().len() as i32 && !browser.making_space.get() {
            return browser.space_beyond(1);
        }
        None
    }

    /// The space the column has: one past the last while the card for a
    /// new one is up.
    pub fn taken(&self, browser: &BrowserRef) -> i32 {
        if browser.making_space.get() {
            return browser.spaces().len() as i32;
        }
        let here = browser.space.borrow().clone();
        browser
            .spaces()
            .iter()
            .position(|s| s.id == here)
            .unwrap_or(0) as i32
    }

    /// The one it shows: the one on its way in, if one is.
    pub fn shown(&self, browser: &BrowserRef) -> i32 {
        if browser.making_space.get() {
            return self.taken(browser);
        }
        let Some(id) = browser.space_coming.borrow().clone() else {
            return self.taken(browser);
        };
        browser
            .spaces()
            .iter()
            .position(|s| s.id == id)
            .map(|i| i as i32)
            .unwrap_or_else(|| self.taken(browser))
    }

    /// Fingers going from the last space toward the card for a new one.
    pub fn to_card(&self, travel: f64, browser: &BrowserRef) -> bool {
        travel < 0.0
            && !browser.making_space.get()
            && self.shown(browser) == browser.spaces().len() as i32 - 1
            && self
                .beyond(browser, browser.spaces().len() as i32)
                .is_none()
    }

    /// Nothing that way: the rows give a little, and come back. Toward the
    /// card for a new space they go heavily.
    pub fn resisted(&self, travel: f64, browser: &BrowserRef) -> f64 {
        let here = self.shown(browser);
        let blocked = (travel > 0.0 && here == 0 && browser.profile_beyond(-1).is_none())
            || (travel < 0.0 && here >= self.furthest(browser));
        if blocked {
            travel / 4.0
        } else if self.to_card(travel, browser) {
            travel * 0.6
        } else {
            travel
        }
    }

    // MARK: - the gesture

    pub fn began(&self) {
        // The fingers take the rows from wherever a slide has them: in the
        // column, once they move them; in the bar, taken now.
        if !crate::prefs::with(|p| p.sidebar()) {
            glide_stop();
        }
        self.holding.set(false);
        self.axis.set(Axis::Undecided);
        self.gathered.set((0.0, 0.0));
        self.trail.borrow_mut().clear();
        // Just after a space came, the hand's next stroke is let go by if
        // it goes back the way it came: that is the hand coming back.
        self.early.set(now() <= self.resting.get() + BACK - REST);
        self.ignoring.set(false);
        self.tracking.set(true);
    }

    /// True while the gesture is this one's to take. The spaces lie
    /// sideways in the column and one above the other in the bar.
    pub fn moved(&self, dx: f64, dy: f64) -> bool {
        let Some(browser) = self.browser() else {
            return false;
        };
        if !self.tracking.get() {
            return false;
        }
        let (step, aside) = if crate::prefs::with(|p| p.sidebar()) {
            (dx, dy)
        } else {
            (dy, dx)
        };
        let (mut w, mut h) = self.gathered.get();
        w += step;
        h += aside;
        self.gathered.set((w, h));
        if self.axis.get() == Axis::Undecided {
            if w.abs() + h.abs() <= 6.0 {
                return false;
            }
            // A quick stroke is seldom quite level: at one and a half
            // times as far across as up or down, it was often taken for a
            // scroll of the rows.
            self.axis.set(if w.abs() > h.abs() * 1.2 {
                Axis::Across
            } else {
                Axis::Along
            });
            // Scrolling the rows: those of the space on its way in.
            if self.axis.get() == Axis::Along {
                self.land(&browser);
            }
        }
        if self.axis.get() != Axis::Across {
            return false;
        }
        if self.early.get() {
            self.early.set(false);
            // Fingers to the left bring the next space (ended).
            let step = if w < 0.0 { 1 } else { -1 };
            if step != self.last_step.get() {
                self.ignoring.set(true);
                self.tracking.set(false);
                return true;
            }
        }
        if !self.holding.get() {
            self.holding.set(true);
            glide_pause();
            // From where they are, not jumping the few points it took to
            // tell which way the fingers go.
            let at = browser.space_swipe.get();
            self.base.set(if at == 0.0 {
                0.0
            } else {
                at - self.resisted(w, &browser)
            });
        }
        browser.set_space_swipe(self.base.get() + self.resisted(w, &browser));
        let at = now();
        let mut trail = self.trail.borrow_mut();
        trail.push((at, browser.space_swipe.get()));
        trail.retain(|(t, _)| at - t <= 0.08);
        true
    }

    /// Along the spaces' axis, whichever it is.
    pub fn moved_along(&self, travel: f64) -> bool {
        if crate::prefs::with(|p| p.sidebar()) {
            self.moved(travel, 0.0)
        } else {
            self.moved(0.0, travel)
        }
    }

    /// How fast the fingers were carrying the rows over their last moves.
    fn finger_speed(&self) -> f64 {
        let trail = self.trail.borrow();
        let (Some(first), Some(last)) = (trail.first(), trail.last()) else {
            return 0.0;
        };
        if last.0 - first.0 <= 0.008 {
            return 0.0;
        }
        (last.1 - first.1) / (last.0 - first.0)
    }

    pub fn ended(&self, cancelled: bool) {
        let held = self.holding.get();
        self.tracking.set(false);
        self.holding.set(false);
        let Some(browser) = self.browser() else {
            return;
        };
        if self.axis.get() != Axis::Across || !held {
            return;
        }
        let travel = self.gathered.get().0;
        let speed = self.finger_speed();
        let here = self.shown(&browser);
        // Far enough, or a flick: short, but quick and still going that way
        // as the fingers let go.
        let flick = travel.abs() >= 12.0 && speed.abs() > 400.0 && (speed < 0.0) == (travel < 0.0);
        // The card for a new space takes a longer stroke, and no flick.
        let far = if self.to_card(travel, &browser) {
            travel.abs() >= 2.0 * enough(&browser)
        } else {
            travel.abs() >= enough(&browser) || flick
        };
        let target = if cancelled || !far {
            here
        } else if travel < 0.0 {
            here + 1
        } else {
            here - 1
        };
        if target != here
            && let Some(other) = self.beyond(&browser, target)
        {
            self.leave(&browser, &other, target - here);
            return;
        }
        if target == here || target < 0 || target > self.furthest(&browser) {
            // Back where they were: the space on screen, or on its way in.
            let coming = browser.space_coming.borrow().clone();
            if let Some(coming) = coming.filter(|_| !browser.making_space.get()) {
                self.let_go_speed.set(Some(speed));
                self.bring(&browser, &coming, self.last_step.get());
                self.let_go_speed.set(None);
            } else {
                glide_start(&browser, 0.0, Some(speed), None, None, Box::new(|| {}));
            }
            return;
        }
        self.let_go_speed.set(Some(speed));
        self.slide(&browser, target, here);
        self.let_go_speed.set(None);
    }

    // MARK: - bringing a space

    /// One space on (1) or back (-1), from a button or a swipe over the
    /// tabs.
    pub fn go(&self, step: i32, browser: &BrowserRef) -> bool {
        if browser.folded.get() || !crate::prefs::with(|p| p.uses_spaces()) {
            return false;
        }
        self.start(browser);
        let here = self.shown(browser);
        let target = here + step;
        if let Some(other) = self.beyond(browser, target) {
            self.leave(browser, &other, step);
        } else if target >= 0 && target <= self.furthest(browser) {
            self.slide(browser, target, here);
        }
        true
    }

    /// A mouse wheel's notch over the tabs: one space, and the next waits
    /// for the wheel to have rested.
    pub fn notch(&self, step: f64, browser: &BrowserRef) -> bool {
        if step == 0.0 || !crate::prefs::with(|p| p.uses_spaces()) {
            return false;
        }
        self.start(browser);
        let at = now();
        let rested = at - self.notched.get() > 0.3 && at > self.resting.get();
        self.notched.set(at);
        if !rested {
            return true;
        }
        let here = self.shown(browser);
        let target = here + if step < 0.0 { 1 } else { -1 };
        if let Some(other) = self.beyond(browser, target) {
            self.leave(browser, &other, target - here);
        } else if target >= 0 && target <= self.furthest(browser) {
            self.slide(browser, target, here);
        }
        true
    }

    /// Off to another profile's space: this window's rows go the way the
    /// fingers went, and that profile's window takes this one's place, its
    /// rows coming in from the other side (see one_window.rs).
    pub fn leave(&self, browser: &BrowserRef, space: &str, step: i32) {
        let width = page(browser);
        self.land(browser);
        browser.space_step.set(step);
        self.resting.set(now() + REST);
        self.last_step.set(step);
        let (b, id) = (browser.clone(), space.to_string());
        carry(browser, -(step as f64) * width, move || {
            crate::one_window::join_space(&id, &b);
            b.set_space_swipe(0.0);
            let Some(next) = crate::windows::front().map(|w| w.browser.clone()) else {
                return;
            };
            if std::rc::Rc::ptr_eq(&next, &b) || *next.space.borrow() != id {
                return;
            }
            shared().start(&next);
            next.space_step.set(step);
            next.set_space_swipe(step as f64 * page(&next));
            glide_start(&next, 0.0, None, None, None, Box::new(|| {}));
        });
    }

    /// Space `id` brought in from the side `step` says: its rows carried
    /// into place a frame at a time from wherever the fingers left them,
    /// and only once they stand there the space itself.
    pub fn bring(&self, browser: &BrowserRef, id: &str, step: i32) {
        let width = page(browser);
        self.resting.set(now() + REST);
        self.last_step.set(step);
        browser.space_step.set(step);
        if crate::prefs::with(|p| p.sidebar()) {
            return self.glide_to(browser, id, step, width);
        }
        *browser.space_coming.borrow_mut() = Some(id.to_string());
        browser.tell(crate::browser::Event::Space);
        browser.show_ahead(id);
        let (b, id) = (browser.clone(), id.to_string());
        let land_b = b.clone();
        let land_id = id.clone();
        glide_start(
            browser,
            -(step as f64) * width,
            self.let_go_speed.get(),
            Some(Box::new(move || {
                *land_b.space_coming.borrow_mut() = None;
                *land_b.page_ahead.borrow_mut() = None;
                land_b.making_space.set(false);
                land_b.switch_space(&land_id);
                // Its rows are the column's own now, and their place is its.
                0.0
            })),
            None,
            Box::new(|| {}),
        );
    }

    /// Along the map to space `id`: the one beside the space it shows, or
    /// back to its own.
    fn glide_to(&self, browser: &BrowserRef, id: &str, step: i32, width: f64) {
        glide_pause();
        // One that came from further along is taken before going on.
        let coming = browser.space_coming.borrow().clone();
        if let Some(coming) = coming
            && let Some(at) = browser.spaces().iter().position(|s| s.id == coming)
            && browser.coming_slot.get() != at as i32 - self.taken(browser)
        {
            self.land(browser);
        }
        let here = self.taken(browser);
        let from = self.shown(browser);
        let Some(to) = browser
            .spaces()
            .iter()
            .position(|s| s.id == id)
            .map(|i| i as i32)
        else {
            return;
        };
        let slot = if to == here {
            0
        } else if (to - from).abs() <= 1 {
            to - here
        } else {
            from - here + step
        };
        // Carried back to its own space: the wash with it, not the one
        // clicked. Carried on to another: its colour with its rows.
        if to == here {
            if browser.space_heading.borrow_mut().take().is_some() {
                crate::space_gradient::heading_moved();
            }
        } else if browser.space_heading.borrow().as_deref() != Some(id) {
            *browser.space_heading.borrow_mut() = Some(id.to_string());
            crate::space_gradient::heading_moved();
        }
        *browser.space_coming.borrow_mut() = if to == here {
            None
        } else {
            Some(id.to_string())
        };
        browser.coming_slot.set(slot);
        browser.tell(crate::browser::Event::Space);
        self.stop_landing();
        let (b, id) = (browser.clone(), id.to_string());
        let done_b = b.clone();
        let done_id = id.clone();
        // Its page comes halfway: put in front as they set off, the
        // stage's work stalled the slide's first frames; put there as they
        // stopped, the page fell behind them.
        let half_b = Rc::downgrade(&b);
        let half_id = id.clone();
        glide_start(
            browser,
            -(slot as f64) * width,
            self.let_go_speed.get(),
            None,
            Some(Box::new(move || {
                if let Some(b) = half_b.upgrade()
                    && (b.space_coming.borrow().as_deref() == Some(half_id.as_str())
                        || *b.space.borrow() == half_id)
                {
                    b.show_ahead(&half_id);
                }
            })),
            Box::new(move || {
                if done_b.space_coming.borrow().as_deref() == Some(done_id.as_str())
                    || *done_b.space.borrow() == done_id
                {
                    shared().land_soon(&done_b);
                }
            }),
        );
    }

    /// The space on its way in taken once the hand has been still a
    /// moment, or as the pointer sets off.
    pub fn land_soon(&self, browser: &BrowserRef) {
        self.stop_landing();
        if browser.space_coming.borrow().is_none() {
            return;
        }
        let b = browser.clone();
        let id =
            gtk::glib::timeout_add_local_once(std::time::Duration::from_millis(800), move || {
                let me = shared();
                *me.landing.borrow_mut() = None;
                if me.fingers_down.get() || (me.tracking.get() && me.holding.get()) {
                    return;
                }
                me.land(&b);
            });
        *self.landing.borrow_mut() = Some(id);
    }

    fn stop_landing(&self) {
        if let Some(id) = self.landing.borrow_mut().take() {
            id.remove();
        }
    }

    /// The pointer moved: the space on its way in taken, once its rows
    /// stand still and no fingers are on them.
    pub fn reached(&self) {
        let Some(browser) = self.browser() else {
            return;
        };
        if browser.space_coming.borrow().is_none()
            || !glide_idle()
            || self.fingers_down.get()
            || self.tracking.get()
        {
            return;
        }
        self.land(&browser);
    }

    /// A key or a click: the space on its way in taken first, for it to be
    /// the one they act on.
    pub fn interrupted(&self) {
        if let Some(browser) = self.browser() {
            self.land(&browser);
        }
    }

    /// The space on its way in, taken: its rows the column's own, from
    /// where the map had them.
    pub fn land(&self, browser: &BrowserRef) {
        let Some(id) = browser.space_coming.borrow().clone() else {
            return;
        };
        self.stop_landing();
        let width = page(browser);
        let shift = browser.coming_slot.get() as f64 * width;
        *browser.space_coming.borrow_mut() = None;
        browser.coming_slot.set(0);
        *browser.page_ahead.borrow_mut() = None;
        browser.making_space.set(false);
        browser.switch_space(&id);
        browser.set_space_swipe(browser.space_swipe.get() + shift);
        glide_rebase(shift);
        self.base.set(self.base.get() + shift);
        // Its rows in the map a turn longer, a hair off their place and
        // drawn on it.
        if browser.space_swipe.get() == 0.0 && glide_idle() && !self.holding.get() {
            browser.set_space_swipe(HAIR);
            let b = browser.clone();
            gtk::glib::idle_add_local_once(move || {
                if b.space_swipe.get() == HAIR {
                    b.set_space_swipe(0.0);
                }
            });
        }
    }

    /// The pages carry on the way the fingers went until the next one is
    /// where this one was. One past the last space is the card for a new
    /// one.
    pub fn slide(&self, browser: &BrowserRef, target: i32, here: i32) {
        let width = page(browser);
        let count = browser.spaces().len() as i32;
        if browser.making_space.get() && target != count {
            browser.making_space.set(false);
            // Off the card now, the rows where they are.
            let shift = (count - self.taken(browser)) as f64 * width;
            browser.set_space_swipe(browser.space_swipe.get() - shift);
            glide_rebase(-shift);
            self.base.set(self.base.get() - shift);
        }
        let away: f64 = if target > here { -1.0 } else { 1.0 };
        browser.space_step.set(if target > here { 1 } else { -1 });
        self.resting.set(now() + REST);
        self.last_step.set(browser.space_step.get());
        // Another space: its rows carried on into place from where they
        // left them, and the space taken once they stand there (bring).
        if target < count {
            let id = browser.spaces()[target as usize].id.clone();
            self.bring(browser, &id, if target > here { 1 } else { -1 });
            return;
        }
        // From the space the column shows, taken first.
        self.land(browser);
        let b = browser.clone();
        carry(browser, away * width, move || {
            b.making_space.set(true);
            b.set_space_swipe(0.0);
            b.tell(crate::browser::Event::Space);
        });
    }

    /// The card for a new space left: back to the space it was made from,
    /// the way it came (NewSpaceCard.cancel).
    pub fn cancel_card(&self, browser: &BrowserRef) {
        browser.making_space.set(false);
        let here = browser.space.borrow().clone();
        let back = browser
            .spaces()
            .iter()
            .position(|s| s.id == here)
            .unwrap_or(0) as i32;
        self.slide(browser, back, browser.spaces().len() as i32);
    }
}

/// How long a carry takes (SpaceSwipe.carry's `.easeOut(duration: 0.22)`).
pub const CARRY: f64 = 0.22;

/// Where a carry that set off `x0` from home stands `t` seconds in.
fn carried(x0: f64, t: f64) -> f64 {
    x0 * (1.0 - crate::motion_run::Curve::EaseOut(CARRY).at(t))
}

/// The rows carried on to `offset`, where the next space's lie, and then
/// `arrived`, on an ease-out of 0.22. With Reduce Motion on nothing
/// travels: `arrived` at once, and the space is simply there, as a swipe
/// let go short already snaps back without moving (SpaceSwipe.carry).
fn carry(browser: &BrowserRef, offset: f64, arrived: impl FnOnce() + 'static) {
    if crate::design::motion::reduced() {
        glide_stop();
        return arrived();
    }
    let mut arrived = Some(arrived);
    glide_start(
        browser,
        offset,
        None,
        None,
        None,
        Box::new(move || {
            if let Some(arrived) = arrived.take() {
                arrived();
            }
        }),
    );
    CURRENT.with(|c| {
        if let Some(g) = c.borrow().as_ref() {
            g.eased.set(true);
        }
    });
}

// MARK: - SwipeGlide

/// The rows carried the rest of the way into place after a space has come
/// — let go of mid-swipe, or with ⌃1–⌃9 — on a spring, a frame at a time,
/// set as the fingers set them. Critically damped, as Arc's and Dia's
/// spaces move, settled in about a fifth of a second.
struct SwipeGlide {
    browser: BrowserRef,
    from: Cell<f64>,
    to: Cell<f64>,
    speed: Option<f64>,
    land: RefCell<Option<Box<dyn FnOnce() -> f64>>>,
    halfway: RefCell<Option<Box<dyn FnOnce()>>>,
    done: RefCell<Option<Box<dyn FnOnce()>>>,
    began: Cell<Option<f64>>,
    tick: RefCell<Option<gtk::TickCallbackId>>,
    /// On upstream's ease-out (a carry) rather than the fingers' spring.
    eased: Cell<bool>,
}

thread_local! {
    static CURRENT: RefCell<Option<Rc<SwipeGlide>>> = const { RefCell::new(None) };
    /// How many slides have set off, for the headless check.
    static STARTED: Cell<u64> = const { Cell::new(0) };
}

/// How many slides have set off ("spacestroke").
pub fn started() -> u64 {
    STARTED.with(|s| s.get())
}

/// No slide under way.
pub fn glide_idle() -> bool {
    CURRENT.with(|c| c.borrow().is_none())
}

/// The fingers have the rows now, or another slide does: this one done at
/// once, where it was going.
pub fn glide_stop() {
    let glide = CURRENT.with(|c| c.borrow_mut().take());
    if let Some(glide) = glide {
        glide.end();
        glide.finish();
    }
}

/// The fingers have the rows: this one stopped where it had them, and
/// nothing more done.
pub fn glide_pause() {
    let glide = CURRENT.with(|c| c.borrow_mut().take());
    if let Some(glide) = glide {
        glide.end();
    }
}

/// The rows' place moved by `shift` under it, the same frame as the rows.
pub fn glide_rebase(shift: f64) {
    CURRENT.with(|c| {
        if let Some(glide) = c.borrow().as_ref() {
            glide.from.set(glide.from.get() + shift);
            glide.to.set(glide.to.get() + shift);
        }
    });
}

/// From where the rows are now to `to`, setting off at `speed` points a
/// second — the fingers' own; without, at half the spring's own pace.
fn glide_start(
    browser: &BrowserRef,
    to: f64,
    speed: Option<f64>,
    land: Option<Box<dyn FnOnce() -> f64>>,
    halfway: Option<Box<dyn FnOnce()>>,
    done: Box<dyn FnOnce()>,
) {
    glide_stop();
    STARTED.with(|s| s.set(s.get() + 1));
    let glide = Rc::new(SwipeGlide {
        browser: browser.clone(),
        from: Cell::new(browser.space_swipe.get()),
        to: Cell::new(to),
        speed,
        land: RefCell::new(land),
        halfway: RefCell::new(halfway),
        done: RefCell::new(Some(done)),
        began: Cell::new(None),
        tick: RefCell::new(None),
        eased: Cell::new(false),
    });
    let Some(window) = crate::windows::of(browser).map(|w| w.window.clone()) else {
        glide.finish();
        return;
    };
    CURRENT.with(|c| *c.borrow_mut() = Some(glide.clone()));
    let stepping = glide.clone();
    let id = window.add_tick_callback(move |_, clock| {
        let at = clock.frame_time() as f64 / 1_000_000.0;
        if stepping.step(at) {
            gtk::glib::ControlFlow::Break
        } else {
            gtk::glib::ControlFlow::Continue
        }
    });
    *glide.tick.borrow_mut() = Some(id);
}

impl SwipeGlide {
    fn end(&self) {
        if let Some(id) = self.tick.borrow_mut().take() {
            id.remove();
        }
    }

    /// In its place: landed, if it hadn't, and done.
    fn finish(&self) {
        if let Some(halfway) = self.halfway.borrow_mut().take() {
            halfway();
        }
        if let Some(land) = self.land.borrow_mut().take() {
            self.to.set(land());
        }
        self.browser.set_space_swipe(self.to.get());
        if let Some(done) = self.done.borrow_mut().take() {
            done();
        }
    }

    /// One frame. True once it is over.
    fn step(&self, at: f64) -> bool {
        // Timed from the first frame, not from the call.
        let began = self.began.get().unwrap_or(at);
        self.began.set(Some(began));
        let t = at - began;
        // x(t) = (x0 + (v0 + ωx0)t)e^(−ωt), its speed
        // (v0 − ω(v0 + ωx0)t)e^(−ωt).
        let w = PULL;
        let x0 = self.from.get() - self.to.get();
        let v0 = self.speed.unwrap_or(-0.5 * w * x0);
        let fade = (-w * t).exp();
        let (mut x, v) = if self.eased.get() {
            (carried(x0, t), if t >= CARRY { 0.0 } else { f64::MAX })
        } else {
            (
                (x0 + (v0 + w * x0) * t) * fade,
                (v0 - w * (v0 + w * x0) * t) * fade,
            )
        };
        // A flick faster than the spring would have it goes all the way
        // and stops there, rather than past its place and back.
        if x * x0 < 0.0 {
            x = 0.0;
        }
        if x.abs() <= x0.abs() / 2.0
            && let Some(halfway) = self.halfway.borrow_mut().take()
        {
            halfway();
        }
        if x.abs() < 3.0
            && let Some(land) = self.land.borrow_mut().take()
        {
            self.to.set(land());
        }
        self.browser.set_space_swipe(self.to.get() + x);
        if !(x == 0.0 || (x.abs() < 1.0 && v.abs() < 30.0) || t > 0.8) {
            return false;
        }
        self.end();
        let mine = CURRENT.with(|c| {
            let same = c
                .borrow()
                .as_ref()
                .is_some_and(|g| std::ptr::eq(g.as_ref(), self));
            if same {
                *c.borrow_mut() = None;
            }
            same
        });
        let _ = mine;
        self.finish();
        true
    }
}

// MARK: - the map: the rows that slide

mod layout {
    use super::*;
    use gtk::glib;
    use gtk::subclass::prelude::*;

    /// Where each child of the map goes, worked out by `Map::plan`.
    pub type Plan = Rc<dyn Fn(i32, i32) -> Vec<(gtk::Widget, (i32, i32, i32, i32))>>;

    #[derive(Default)]
    pub struct MapLayout {
        pub plan: RefCell<Option<Plan>>,
    }

    #[glib::object_subclass]
    impl ObjectSubclass for MapLayout {
        const NAME: &'static str = "SearchSwipeMapLayout";
        type Type = super::MapLayout;
        type ParentType = gtk::LayoutManager;
    }

    impl ObjectImpl for MapLayout {}

    impl LayoutManagerImpl for MapLayout {
        /// The map takes what it is given, as the column's place is the
        /// column's (upstream's rows are laid in their own frame too).
        fn measure(
            &self,
            _widget: &gtk::Widget,
            _orientation: gtk::Orientation,
            _for_size: i32,
        ) -> (i32, i32, i32, i32) {
            (0, 0, -1, -1)
        }

        fn allocate(&self, _widget: &gtk::Widget, width: i32, height: i32, _baseline: i32) {
            let Some(plan) = self.plan.borrow().clone() else {
                return;
            };
            for (child, (x, y, w, h)) in plan(width, height) {
                child.size_allocate(&gtk::Allocation::new(x, y, w, h), -1);
            }
        }
    }
}

gtk::glib::wrapper! {
    pub struct MapLayout(ObjectSubclass<layout::MapLayout>) @extends gtk::LayoutManager;
}

impl Default for MapLayout {
    fn default() -> Self {
        gtk::glib::Object::new()
    }
}

/// The rows of the space on screen and, beside it, the one coming in or
/// the card for a new space, carried together by the swipe (SwipeShift).
/// Upstream's column draws every space's rows; the port draws the two the
/// swipe can see (see the note at the top).
pub struct Map {
    pub root: gtk::Widget,
    here: gtk::Widget,
    beside: gtk::Box,
    browser: BrowserRef,
}

impl Map {
    /// `here`: the column's own rows (its scroller), which the map now
    /// holds and places.
    pub fn new(browser: &BrowserRef, here: &impl IsA<gtk::Widget>) -> Rc<Map> {
        let root = gtk::Widget::from(gtk::Box::new(gtk::Orientation::Vertical, 0));
        let holder: gtk::Box = root.clone().downcast().expect("a box");
        holder.add_css_class("swipe-map");
        let beside = gtk::Box::new(gtk::Orientation::Vertical, 0);
        beside.add_css_class("swipe-beside");
        beside.set_visible(false);
        let here: gtk::Widget = here.clone().upcast();
        holder.append(&here);
        holder.append(&beside);
        let map = Rc::new(Map {
            root: root.clone(),
            here,
            beside,
            browser: browser.clone(),
        });
        let layout = MapLayout::default();
        let me = map.clone();
        use gtk::subclass::prelude::ObjectSubclassIsExt;
        *layout.imp().plan.borrow_mut() = Some(Rc::new(move |w, h| me.plan(w, h)));
        holder.set_layout_manager(Some(layout));
        let me = map.clone();
        browser.watch(move |_, e| {
            if matches!(
                e,
                crate::browser::Event::Swipe | crate::browser::Event::Space
            ) {
                me.follow();
            }
        });
        map
    }

    /// Where the rows lie: the space on screen at the swipe's offset, and
    /// the one coming in a page further along the way it comes from.
    fn plan(&self, width: i32, height: i32) -> Vec<(gtk::Widget, (i32, i32, i32, i32))> {
        let across = crate::prefs::with(|p| p.sidebar());
        let shift = self.browser.space_swipe.get();
        // On the screen's own pixels: moved by fractions of one, the
        // titles were drawn afresh at each frame and flickered.
        let shift = shift.round() as i32;
        let step = if self.browser.space_step.get() >= 0 {
            1
        } else {
            -1
        };
        let page = if across { width } else { height };
        let mut out = vec![];
        // With the card up, the card is what the column shows and the
        // rows lie a page back the way they went (makingSpace: `taken` is
        // one past the last space).
        let card = self.browser.making_space.get();
        let mine = if card { shift - step * page } else { shift };
        if across {
            out.push((self.here.clone(), (mine, 0, width, height)));
        } else {
            out.push((self.here.clone(), (0, mine, width, height)));
        }
        if self.beside.get_visible() {
            let beside = if card { shift } else { shift + step * page };
            let place = if across {
                (beside, 0, width, height)
            } else {
                (0, beside, width, height)
            };
            out.push((self.beside.clone().upcast(), place));
        }
        out
    }

    /// The rows moved, or the space beside them changed: the map drawn
    /// again.
    fn follow(&self) {
        let coming = self.browser.space_coming.borrow().clone();
        let card = self.browser.making_space.get();
        let wanted = card || coming.is_some();
        if wanted != self.beside.get_visible() {
            while let Some(c) = self.beside.first_child() {
                self.beside.remove(&c);
            }
            if card {
                self.beside.append(&new_space_card(&self.browser));
            } else if coming.is_some() {
                // The space coming in: its rows are drawn by the column
                // when it lands; until then its name stands for them, as
                // the map's own rows do before they are built.
                let name = coming
                    .as_deref()
                    .and_then(|id| {
                        self.browser
                            .spaces()
                            .into_iter()
                            .find(|s| s.id == id)
                            .map(|s| s.name)
                    })
                    .unwrap_or_default();
                let label = gtk::Label::new(Some(&name));
                label.add_css_class("swipe-coming");
                label.set_valign(gtk::Align::Start);
                self.beside.append(&label);
            }
            self.beside.set_visible(wanted);
        }
        self.root.queue_allocate();
    }
}

// MARK: - the card

/// A new space, made where the next one would have been: its name, its
/// icon, and on its way. Escape, Cancel or two fingers back leave it
/// (NewSpaceCard).
pub fn new_space_card(browser: &BrowserRef) -> gtk::Widget {
    let card = gtk::Box::new(gtk::Orientation::Vertical, 12);
    card.add_css_class("new-space-card");
    card.set_margin_start(10);
    card.set_margin_end(10);
    card.set_valign(gtk::Align::Center);

    let icon = Rc::new(RefCell::new(browser.free_icon()));
    let pick = gtk::Button::new();
    pick.add_css_class("flat");
    pick.add_css_class("new-space-icon");
    pick.set_halign(gtk::Align::Center);
    // The icon cross-fades to the one picked, on quick (NewSpaceCard.pick's
    // `.id(icon).transition(.opacity)`).
    let shown = gtk::Stack::new();
    shown.set_transition_type(gtk::StackTransitionType::Crossfade);
    shown.add_named(
        &gtk::Image::from_icon_name(crate::spaces::gtk_icon(&icon.borrow())),
        Some(icon.borrow().as_str()),
    );
    pick.set_child(Some(&shown));
    pick.set_tooltip_text(Some("Choose an icon"));
    card.append(&pick);

    let head = gtk::Label::new(Some("New space"));
    head.add_css_class("new-space-head");
    card.append(&head);
    let under = gtk::Label::new(Some("Its own tabs."));
    under.add_css_class("new-space-line");
    card.append(&under);

    let field = gtk::Entry::new();
    field.add_css_class("new-space-field");
    field.set_placeholder_text(Some("Name"));
    card.append(&field);

    // Most people want Google and the rest to know them here too; some
    // want a clean slate.
    let shared_on = Rc::new(Cell::new(true));
    let pair = gtk::Box::new(gtk::Orientation::Horizontal, 0);
    pair.add_css_class("linked");
    pair.set_homogeneous(true);
    let signed_in = gtk::ToggleButton::with_label("Signed in");
    let signed_out = gtk::ToggleButton::with_label("Signed out");
    signed_out.set_group(Some(&signed_in));
    signed_in.set_active(true);
    pair.append(&signed_in);
    pair.append(&signed_out);
    card.append(&pair);
    let saying = gtk::Label::new(Some("Signed in wherever your other spaces are."));
    saying.add_css_class("new-space-line");
    saying.set_wrap(true);
    card.append(&saying);
    let (on, say) = (shared_on.clone(), saying.clone());
    signed_in.connect_toggled(move |b| {
        on.set(b.is_active());
        say.set_text(if b.is_active() {
            "Signed in wherever your other spaces are."
        } else {
            "Its own cookies and sign-ins, starting from none."
        });
    });

    let buttons = gtk::Box::new(gtk::Orientation::Horizontal, 8);
    buttons.set_halign(gtk::Align::Center);
    let cancel = gtk::Button::with_label("Cancel");
    let create = gtk::Button::with_label("Create");
    cancel.add_css_class("plate-pill");
    create.add_css_class("plate-pill-filled");
    buttons.append(&cancel);
    buttons.append(&create);
    card.append(&buttons);

    // The icons, a few to a row, the chosen one on a grey of its own.
    let chosen = icon.clone();
    let on_pick = pick.clone();
    let shown_icon = shown.clone();
    pick.connect_clicked(move |_| {
        let grid = gtk::FlowBox::new();
        grid.set_selection_mode(gtk::SelectionMode::None);
        grid.set_min_children_per_line(6);
        grid.set_max_children_per_line(6);
        let pop = gtk::Popover::new();
        for (symbol, name) in crate::spaces::ICONS
            .iter()
            .zip(crate::spaces::ICON_NAMES.iter())
        {
            let b = gtk::Button::new();
            b.add_css_class("flat");
            b.set_child(Some(&gtk::Image::from_icon_name(crate::spaces::gtk_icon(
                symbol,
            ))));
            b.set_tooltip_text(Some(name));
            if *symbol == chosen.borrow().as_str() {
                b.add_css_class("live");
            }
            let (chosen, pop2, shown, symbol) = (
                chosen.clone(),
                pop.clone(),
                shown_icon.clone(),
                symbol.to_string(),
            );
            b.connect_clicked(move |_| {
                *chosen.borrow_mut() = symbol.clone();
                if shown.child_by_name(&symbol).is_none() {
                    shown.add_named(
                        &gtk::Image::from_icon_name(crate::spaces::gtk_icon(&symbol)),
                        Some(&symbol),
                    );
                }
                let length = if crate::design::motion::reduced() {
                    0
                } else {
                    140
                };
                shown.set_transition_duration(length);
                shown.set_visible_child_name(&symbol);
                pop2.popdown();
            });
            grid.append(&b);
        }
        pop.set_child(Some(&grid));
        let w = on_pick.width() as f64;
        let h = on_pick.height() as f64;
        crate::popover_side::show(
            &pop,
            crate::popover_side::Rect::new(0.0, 0.0, w, h),
            on_pick.upcast_ref(),
            gtk::PositionType::Bottom,
            true,
        );
    });

    let (b, f, chosen, on) = (
        browser.clone(),
        field.clone(),
        icon.clone(),
        shared_on.clone(),
    );
    let make = move || {
        let named = f.text().trim().to_string();
        if named.is_empty() {
            f.grab_focus();
            return;
        }
        let made = b.add_space(&named, on.get());
        b.set_space_icon(&made.id, &chosen.borrow());
        b.making_space.set(false);
        b.switch_space(&made.id);
        b.set_space_swipe(0.0);
    };
    let m = make.clone();
    create.connect_clicked(move |_| m());
    let m = make.clone();
    field.connect_activate(move |_| m());
    let b = browser.clone();
    cancel.connect_clicked(move |_| shared().cancel_card(&b));
    card.upcast()
}

// MARK: - where the events come from

/// Whether the pointer is over the tabs: the column, or the bar across
/// the top (overTabs).
fn over_tabs(browser: &BrowserRef, x: f64, y: f64) -> bool {
    let Some(window) = crate::windows::of(browser).map(|w| w.window.clone()) else {
        return false;
    };
    if crate::prefs::with(|p| p.sidebar()) {
        let width = crate::prefs::with(|p| p.column_width());
        return if crate::prefs::with(|p| p.side_position()) == crate::prefs::SidebarPosition::Right
        {
            x >= window.width() as f64 - width
        } else {
            x < width
        };
    }
    y <= strip()
}

/// The window's scroll, buttons and pointer, read before the rows under
/// them see them (SpaceSwipe.start's monitors).
pub fn watch(window: &gtk::ApplicationWindow, browser: &BrowserRef) {
    let me = shared();
    me.start(browser);

    // A trackpad's strokes, and a mouse wheel's notches.
    let scroll = gtk::EventControllerScroll::new(
        gtk::EventControllerScrollFlags::BOTH_AXES | gtk::EventControllerScrollFlags::KINETIC,
    );
    scroll.set_propagation_phase(gtk::PropagationPhase::Capture);
    let where_at = Rc::new(Cell::new((0.0_f64, 0.0_f64)));
    let motion = gtk::EventControllerMotion::new();
    motion.set_propagation_phase(gtk::PropagationPhase::Capture);
    let (spot, b) = (where_at.clone(), browser.clone());
    motion.connect_motion(move |_, x, y| {
        let (was_x, was_y) = spot.get();
        spot.set((x, y));
        // The pointer setting off once the rows stand still: the hand is
        // going for a tab, not on to another space (reached).
        if (x - was_x).abs() + (y - was_y).abs() > 2.0 {
            let me = shared();
            me.start(&b);
            me.reached();
        }
    });
    window.add_controller(motion);

    let (spot, b) = (where_at.clone(), browser.clone());
    scroll.connect_scroll_begin(move |c| {
        let me = shared();
        me.start(&b);
        me.fingers_down.set(true);
        me.gliding.set(false);
        me.ignoring.set(false);
        me.fingers_at.set(now());
        // Only a gesture that starts over the tabs.
        let (x, y) = spot.get();
        if !crate::prefs::with(|p| p.uses_spaces()) || b.folded.get() || !over_tabs(&b, x, y) {
            me.tracking.set(false);
            return;
        }
        me.began();
        let _ = c;
    });
    let (spot, b) = (where_at.clone(), browser.clone());
    scroll.connect_scroll(move |c, dx, dy| {
        let me = shared();
        let wheel = c
            .current_event()
            .and_then(|e| e.downcast::<gtk::gdk::ScrollEvent>().ok())
            .map(|e| e.unit() == gtk::gdk::ScrollUnit::Wheel)
            .unwrap_or(true);
        if wheel {
            // A notch along the spaces' axis — up or down in the bar,
            // sideways in the column — brings one space.
            let (x, y) = spot.get();
            if b.folded.get() || !over_tabs(&b, x, y) {
                return gtk::glib::Propagation::Proceed;
            }
            let step = if crate::prefs::with(|p| p.sidebar()) {
                if dx.abs() > dy.abs() { dx } else { 0.0 }
            } else {
                dy
            };
            // GTK counts a wheel's notch the other way round from
            // AppKit's deltas: a notch down is +1 here, -1 there.
            return if me.notch(-step, &b) {
                gtk::glib::Propagation::Stop
            } else {
                gtk::glib::Propagation::Proceed
            };
        }
        if me.ignoring.get() {
            return gtk::glib::Propagation::Stop;
        }
        if !me.tracking.get() {
            return gtk::glib::Propagation::Proceed;
        }
        me.fingers_at.set(now());
        // GTK's deltas go the way the content moves, AppKit's the way the
        // fingers do.
        if me.moved(-dx, -dy) {
            gtk::glib::Propagation::Stop
        } else {
            gtk::glib::Propagation::Proceed
        }
    });
    let b = browser.clone();
    scroll.connect_scroll_end(move |_| {
        let me = shared();
        me.fingers_down.set(false);
        // Fingers lifted without going anywhere: the space can come.
        if !me.tracking.get() && glide_idle() {
            me.land_soon(&b);
        }
        if me.ignoring.get() {
            me.ignoring.set(false);
            me.gliding.set(true);
            return;
        }
        if !me.tracking.get() {
            return;
        }
        let taken = me.axis.get() == Axis::Across;
        me.ended(false);
        me.gliding.set(taken);
    });
    window.add_controller(scroll);

    // The mouse's back and forward buttons over the tabs: the space
    // before, or the one after (pressed). Over the page they stay the
    // page's own.
    let click = gtk::GestureClick::new();
    click.set_button(0);
    click.set_propagation_phase(gtk::PropagationPhase::Capture);
    let b = browser.clone();
    click.connect_pressed(move |c, _, x, y| {
        let me = shared();
        let step = match c.current_button() {
            8 => -1,
            9 => 1,
            // A key or a click: the space on its way in taken first, for
            // it to be the one they act on (interrupted).
            _ => {
                me.start(&b);
                me.interrupted();
                return;
            }
        };
        if !over_tabs(&b, x, y) {
            return;
        }
        me.start(&b);
        if me.go(step, &b) {
            c.set_state(gtk::EventSequenceState::Claimed);
        }
    });
    window.add_controller(click);

    // A key: as a click, the space on its way in is taken first, unless
    // it is ⌃1–⌃9 going on from it (Browser.goToSpace).
    let keys = gtk::EventControllerKey::new();
    keys.set_propagation_phase(gtk::PropagationPhase::Capture);
    let b = browser.clone();
    keys.connect_key_pressed(move |_, _, _, state| {
        if !state.contains(gtk::gdk::ModifierType::CONTROL_MASK) {
            let me = shared();
            me.start(&b);
            me.interrupted();
        }
        gtk::glib::Propagation::Proceed
    });
    window.add_controller(keys);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_carry_eases_out_over_upstreams_fifth_of_a_second() {
        // Carried 300 points: under way at 0.11 s, more than half there
        // (an ease-out front-loads), and home, exactly, at 0.22.
        let mid = carried(-300.0, 0.11);
        assert!(mid < 0.0 && mid > -150.0, "{mid}");
        assert_eq!(carried(-300.0, 0.0), -300.0);
        assert_eq!(carried(-300.0, CARRY), 0.0);
        assert_eq!(carried(-300.0, 1.0), 0.0);
    }

    fn browser() -> BrowserRef {
        crate::browser::Browser::new("test-space-swipe")
    }

    /// How far the fingers have to go, and how wide a page of spaces is:
    /// the column's width, or the bar's height (enough/page).
    #[test]
    fn a_page_of_spaces() {
        crate::move_picked::tests::on_webkit(|| {
            let b = browser();
            let was = crate::prefs::with(|p| p.sidebar());
            crate::prefs::with(|p| p.set_sidebar(true));
            assert_eq!(enough(&b), 50.0);
            assert_eq!(page(&b), crate::prefs::with(|p| p.column_width()));
            crate::prefs::with(|p| p.set_sidebar(false));
            assert_eq!(page(&b), super::strip());
            assert!((enough(&b) - super::strip() * 0.6).abs() < 0.001);
            crate::prefs::with(|p| p.set_sidebar(was));
        });
    }

    /// Past the last space the card for a new one, but not while there is
    /// only one space (furthest); and nothing past that (resisted gives a
    /// quarter).
    #[test]
    fn the_card_is_the_furthest_a_stroke_goes() {
        crate::move_picked::tests::on_webkit(|| {
            let b = browser();
            let me = shared();
            me.start(&b);
            let count = b.spaces().len() as i32;
            if count > 1 {
                assert_eq!(me.furthest(&b), count, "the card past the last");
            } else {
                assert_eq!(me.furthest(&b), 0, "nothing to swipe to");
            }
            // Fingers on past the card: the rows give a quarter.
            b.making_space.set(true);
            assert_eq!(me.resisted(-40.0, &b), -10.0, "nothing that way");
            b.making_space.set(false);
        });
    }

    /// Toward the card the rows go heavily, and it takes twice the stroke
    /// (toCard, ended).
    #[test]
    fn toward_the_card_the_rows_go_heavily() {
        crate::move_picked::tests::on_webkit(|| {
            let b = browser();
            let me = shared();
            me.start(&b);
            let count = b.spaces().len();
            if count < 2 {
                return;
            }
            let last = b.spaces()[count - 1].id.clone();
            b.switch_space(&last);
            assert!(me.to_card(-20.0, &b), "from the last space, the card");
            assert!(!me.to_card(20.0, &b), "the other way is a space");
            assert_eq!(me.resisted(-20.0, &b), -12.0, "0.6 of the way");
        });
    }

    /// The spring: from rest it sets off gently, is most of the way there
    /// in a tenth of a second and within a point of its place in a fifth
    /// (SwipeGlide.step's maths, run here without a window).
    #[test]
    fn the_spring_settles_in_about_a_fifth_of_a_second() {
        let w = super::PULL;
        let x0 = 100.0_f64;
        let at = |t: f64| {
            let v0 = -0.5 * w * x0;
            (x0 + (v0 + w * x0) * t) * (-w * t).exp()
        };
        assert!(at(0.0) == 100.0);
        assert!(at(0.01).abs() < 100.0, "under way at once");
        assert!(at(0.1).abs() < 25.0, "most of the way in a tenth");
        assert!(at(0.2).abs() < 1.0, "within a point in a fifth");
        assert!(at(0.2) * x0 > 0.0, "never past its place");
    }
}
