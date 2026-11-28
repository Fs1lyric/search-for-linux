//! Port of TabDrag.swift: a tab's drag asks passive markers (SplitDropZone)
//! what is under the pointer: a page's edge splits it with the carried tab,
//! a carried pair's half over another row comes apart from its pair.
//!
//! On Linux the drag is GTK's (DragSource in the column); the pointer comes
//! from a DropControllerMotion on the window (`moved`), and a marker is a
//! widget whose bounds are read against the window's content. Escape is
//! GTK's own: a drag it cancels says so (`call_off`). No haptics on Linux.
//! Owed: `putAway`/`bringBack` (#625) wait for TabPress.

use crate::browser::Browser;
use gtk::glib;
use gtk::prelude::*;
use std::cell::{Cell, RefCell};
use std::rc::{Rc, Weak};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Stage,
    Strip,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Side {
    Left,
    Right,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Rect {
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
}

impl Rect {
    fn contains(&self, (x, y): (f64, f64)) -> bool {
        x >= self.x && x <= self.x + self.w && y >= self.y && y <= self.y + self.h
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Preview {
    pub browser: usize,
    pub target: String,
    pub side: Side,
    /// The tab being carried, to name it in the half it would take.
    pub source: Option<String>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Drop {
    Stage(String, bool),
    Strip(Option<String>),
    Outside,
    Cancelled,
}

/// The page a carried tab is over, anywhere on it, when that page could be
/// split with it (see split::drop_layer).
#[derive(Clone, Debug, PartialEq)]
pub struct Over {
    pub browser: usize,
    pub target: String,
}

/// SplitDropZone.Marker: where it is (None once hidden or gone) and the tab
/// it stands for (None: the column's ground, or a page that isn't shown).
struct Marker {
    browser: Weak<Browser>,
    kind: Kind,
    tab: Box<dyn Fn() -> Option<String>>,
    frame: Box<dyn Fn() -> Option<Rect>>,
}

/// Only a page's edges split it, a band of either side about a quarter of its
/// width, and no narrower than this.
pub const BAND: f64 = 120.0;
pub const BAND_SHARE: f64 = 0.24;
/// How far out of the band the pointer goes before a shown split lets go.
pub const SLACK: f64 = 20.0;
/// The pointer at rest in a band, moved less than this in `STILL`.
pub const SETTLE: f64 = 6.0;
pub const STILL: f64 = 0.09;
/// How long a carried pair's half rests over another tab before it is shown
/// coming apart.
pub const PARTING: f64 = 0.3;

fn key(browser: &Browser) -> usize {
    browser as *const Browser as usize
}

fn uptime() -> f64 {
    glib::monotonic_time() as f64 / 1_000_000.0
}

#[derive(Default)]
pub struct TabDrag {
    markers: RefCell<Vec<(u64, Marker)>>,
    next: Cell<u64>,
    pub preview: RefCell<Option<Preview>>,
    pub cancelled: RefCell<Option<String>>,
    pub over: RefCell<Option<Over>>,
    /// PairSeparation.leaving: the half a carried pair lets go of, once shown.
    pub leaving: RefCell<Option<String>>,
    source_browser: RefCell<Weak<Browser>>,
    gesture_tab: RefCell<Option<String>>,
    source_tab: RefCell<Option<String>>,
    target: RefCell<Option<Drop>>,
    separation: RefCell<Option<(String, Option<String>)>>,
    trail: RefCell<Vec<((f64, f64), f64)>>,
    recheck: RefCell<Option<glib::SourceId>>,
    /// Where the pointer is, in the window content's coordinates.
    pointer: Cell<(f64, f64)>,
    /// A test's hand.
    pub test_pointer: Cell<Option<(f64, f64)>>,
    watchers: RefCell<Vec<Box<dyn Fn()>>>,
}

thread_local! {
    static SHARED: Rc<TabDrag> = Rc::new(TabDrag::default());
}

pub fn shared() -> Rc<TabDrag> {
    SHARED.with(Rc::clone)
}

impl TabDrag {
    /// Told whenever `preview`, `over` or `leaving` changes.
    pub fn watch(&self, f: impl Fn() + 'static) {
        self.watchers.borrow_mut().push(Box::new(f));
    }

    fn changed(&self) {
        for w in self.watchers.borrow().iter() {
            w();
        }
    }

    pub fn register(
        &self,
        browser: &Rc<Browser>,
        kind: Kind,
        tab: impl Fn() -> Option<String> + 'static,
        frame: impl Fn() -> Option<Rect> + 'static,
    ) -> u64 {
        let id = self.next.get() + 1;
        self.next.set(id);
        self.markers.borrow_mut().push((
            id,
            Marker {
                browser: Rc::downgrade(browser),
                kind,
                tab: Box::new(tab),
                frame: Box::new(frame),
            },
        ));
        id
    }

    pub fn unregister(&self, id: u64) {
        self.markers.borrow_mut().retain(|(m, _)| *m != id);
    }

    /// A widget as a marker: its bounds against `root`, while it is drawn;
    /// unregistered once the widget goes.
    pub fn register_widget(
        &self,
        browser: &Rc<Browser>,
        kind: Kind,
        widget: &impl IsA<gtk::Widget>,
        tab: impl Fn() -> Option<String> + 'static,
    ) {
        let weak = widget.as_ref().downgrade();
        let id = self.register(browser, kind, tab, move || {
            let w = weak.upgrade()?;
            if !w.is_drawable() {
                return None;
            }
            let root = w.root()?;
            let child = root.dynamic_cast_ref::<gtk::Window>()?.child()?;
            let b = w.compute_bounds(&child)?;
            Some(Rect {
                x: b.x() as f64,
                y: b.y() as f64,
                w: b.width() as f64,
                h: b.height() as f64,
            })
        });
        widget
            .as_ref()
            .connect_destroy(move |_| shared().unregister(id));
    }

    /// The markers of `browser` under `point`, and whether each is shown.
    fn under(&self, browser: &Browser, point: (f64, f64)) -> Vec<(Kind, Option<String>, Rect)> {
        let mut found = vec![];
        self.markers
            .borrow_mut()
            .retain(|(_, m)| m.browser.strong_count() > 0);
        for (_, m) in self.markers.borrow().iter() {
            if m.browser.upgrade().is_none_or(|b| key(&b) != key(browser)) {
                continue;
            }
            if let Some(frame) = (m.frame)()
                && frame.contains(point)
            {
                found.push((m.kind, (m.tab)(), frame));
            }
        }
        found
    }

    /// The pointer moved over the window during a drag (GTK's DnD motion).
    pub fn moved(&self, browser: &Browser, x: f64, y: f64) {
        self.pointer.set((x, y));
        let Some(tab) = self.gesture_tab.borrow().clone() else {
            return;
        };
        if self
            .source_browser
            .borrow()
            .upgrade()
            .is_some_and(|b| key(&b) == key(browser))
        {
            self.update(browser, &tab, (0.0, 0.0));
        }
    }

    /// A drag of `tab` set off (the DragSource's drag-begin), the pointer at
    /// `origin` in the window content's coordinates.
    pub fn start(&self, browser: &Browser, tab: &str, origin: (f64, f64)) {
        self.pointer.set(origin);
        self.begin(browser, tab, origin);
    }

    pub fn update(&self, browser: &Browser, tab: &str, translation: (f64, f64)) -> bool {
        let same = self
            .source_browser
            .borrow()
            .upgrade()
            .is_some_and(|b| key(&b) == key(browser));
        if !same || self.gesture_tab.borrow().as_deref() != Some(tab) {
            let p = self.pointer_in(browser);
            let origin = (p.0 - translation.0, p.1 - translation.1);
            self.begin(browser, tab, origin);
        }
        if self.cancelled.borrow().as_deref() == Some(tab) {
            return true;
        }
        if self.source_tab.borrow().is_none() {
            return false;
        }
        let point = self.pointer_in(browser);
        let now = uptime();
        let mut trail = self.trail.borrow_mut();
        trail.push((point, now));
        trail.retain(|(_, at)| now - at <= 0.5);
        drop(trail);
        self.look(browser, point)
    }

    /// The split under the pointer, shown once the pointer has settled in an
    /// edge band, or kept while it is still near the one shown.
    fn look(&self, browser: &Browser, point: (f64, f64)) -> bool {
        let Some(source) = self.source_tab.borrow().clone() else {
            return false;
        };
        let page = self.splittable_page(browser, &source, point);
        let now = page.map(|t| Over {
            browser: key(browser),
            target: t,
        });
        if *self.over.borrow() != now {
            *self.over.borrow_mut() = now;
            self.changed();
        }
        let matched = self.matching(browser, &source, point);
        *self.target.borrow_mut() = Some(matched.clone());
        if let Drop::Strip(place) = &matched {
            self.set_preview(None);
            self.separate(&source, place.clone(), browser, point);
            return false;
        }
        if self.separation.borrow().is_some() {
            self.show_separation(None);
        }
        let Drop::Stage(page, on_left) = matched else {
            self.cancel_recheck();
            self.set_preview(None);
            return false;
        };
        let wanted = Preview {
            browser: key(browser),
            target: page,
            side: if on_left { Side::Left } else { Side::Right },
            source: Some(source),
        };
        if self.preview.borrow().as_ref() == Some(&wanted) {
            return true;
        }
        if !self.settled(point, STILL) {
            // Look again once it may have stopped: a hand at rest sends
            // nothing more to look at.
            self.look_again(browser, STILL);
            return true;
        }
        self.set_preview(Some(wanted));
        true
    }

    fn set_preview(&self, p: Option<Preview>) {
        if *self.preview.borrow() != p {
            *self.preview.borrow_mut() = p;
            self.changed();
        }
    }

    fn cancel_recheck(&self) {
        if let Some(id) = self.recheck.borrow_mut().take() {
            id.remove();
        }
    }

    fn look_again(&self, browser: &Browser, after: f64) {
        self.cancel_recheck();
        if cfg!(test) {
            return;
        }
        let me = Rc::downgrade(&shared());
        let b = browser.me();
        let id =
            glib::timeout_add_local_once(std::time::Duration::from_secs_f64(after), move || {
                let (Some(me), Some(b)) = (me.upgrade(), b.upgrade()) else {
                    return;
                };
                me.recheck.borrow_mut().take();
                let same = me
                    .source_browser
                    .borrow()
                    .upgrade()
                    .is_some_and(|s| key(&s) == key(&b));
                if same {
                    let p = me.pointer_in(&b);
                    me.look(&b, p);
                }
            });
        *self.recheck.borrow_mut() = Some(id);
    }

    /// A carried pair's half over another tab, or past the last: the half that
    /// stays dims once the hand rests there. Carried along without stopping it
    /// shows nothing, and the pair is let go of as one (#883).
    fn separate(&self, half: &str, place: Option<String>, browser: &Browser, point: (f64, f64)) {
        if let Some((leaving, before)) = self.separation.borrow().as_ref()
            && leaving == half
            && *before == place
        {
            return;
        }
        if self.separation.borrow().is_some() {
            self.show_separation(None);
        }
        // Known for less than that, the hand has only just set off.
        let now = uptime();
        let known = self
            .trail
            .borrow()
            .first()
            .is_some_and(|(_, at)| now - at >= PARTING);
        if !known || !self.settled(point, PARTING) {
            self.look_again(browser, PARTING + 0.02);
            return;
        }
        self.show_separation(Some((half.to_string(), place)));
    }

    fn show_separation(&self, shown: Option<(String, Option<String>)>) {
        let leaving = shown.as_ref().map(|s| s.0.clone());
        *self.separation.borrow_mut() = shown;
        if *self.leaving.borrow() != leaving {
            *self.leaving.borrow_mut() = leaving;
            self.changed();
        }
    }

    fn settled(&self, point: (f64, f64), still: f64) -> bool {
        let now = uptime();
        let trail = self.trail.borrow();
        let recent: Vec<_> = trail.iter().filter(|(_, at)| now - at <= still).collect();
        // Nothing new for a while: at rest.
        let Some(first) = recent.first() else {
            return true;
        };
        let near = |p: (f64, f64)| (p.0 - point.0).hypot(p.1 - point.1) < SETTLE;
        recent.iter().all(|(p, _)| near(*p)) && near(first.0)
    }

    /// What letting go of `tab` does: the tab a drop takes (of a pair, the
    /// half under the hand), where, and the point.
    pub fn finish(&self, browser: &Browser, tab: &str) -> (String, Drop, (f64, f64)) {
        let source = self
            .source_tab
            .borrow()
            .clone()
            .unwrap_or_else(|| tab.to_string());
        let point = self.pointer_in(browser);
        let same = self
            .source_browser
            .borrow()
            .upgrade()
            .is_some_and(|b| key(&b) == key(browser));
        let mut result;
        if self.cancelled.borrow().as_deref() == Some(tab) {
            result = Drop::Cancelled;
        } else if same && self.gesture_tab.borrow().as_deref() == Some(tab) {
            result = self.matching(browser, &source, point);
            // A split only where one was shown.
            if let Drop::Stage(page, on_left) = &result {
                let shown = Preview {
                    browser: key(browser),
                    target: page.clone(),
                    side: if *on_left { Side::Left } else { Side::Right },
                    source: self.source_tab.borrow().clone(),
                };
                if self.preview.borrow().as_ref() != Some(&shown) {
                    result = Drop::Outside;
                }
            }
            // A pair apart only where that was shown.
            if let Drop::Strip(place) = &result
                && !self
                    .separation
                    .borrow()
                    .as_ref()
                    .is_some_and(|(l, b)| *l == source && b == place)
            {
                result = Drop::Outside;
            }
        } else {
            result = Drop::Outside;
        }
        self.clear();
        (source, result, point)
    }

    pub fn pointer_in(&self, _browser: &Browser) -> (f64, f64) {
        self.test_pointer.get().unwrap_or(self.pointer.get())
    }

    fn begin(&self, browser: &Browser, tab: &str, origin: (f64, f64)) {
        self.clear();
        *self.cancelled.borrow_mut() = None;
        *self.source_browser.borrow_mut() = browser.me();
        *self.gesture_tab.borrow_mut() = Some(tab.to_string());
        *self.source_tab.borrow_mut() = Some(self.source_half(browser, tab, origin));
    }

    /// The tab a drop would take when the drag picked up `tab`: of a pair, the
    /// half under the hand. None until the drag has been updated.
    pub fn source_of(&self, tab: &str) -> Option<String> {
        if self.gesture_tab.borrow().as_deref() == Some(tab) {
            self.source_tab.borrow().clone()
        } else {
            None
        }
    }

    /// The drag carrying `tab` ended without a drop here (GTK cancelled it,
    /// Escape included, or it was let go elsewhere): what it showed goes.
    pub fn call_off(&self, tab: &str) {
        if self.gesture_tab.borrow().as_deref() == Some(tab) {
            self.clear();
        }
    }

    pub fn cancel(&self) {
        let Some(tab) = self.gesture_tab.borrow().clone() else {
            return;
        };
        *self.cancelled.borrow_mut() = Some(tab);
        *self.preview.borrow_mut() = None;
        *self.over.borrow_mut() = None;
        self.show_separation(None);
        *self.target.borrow_mut() = Some(Drop::Cancelled);
        self.changed();
    }

    fn clear(&self) {
        self.cancel_recheck();
        self.trail.borrow_mut().clear();
        let had =
            self.preview.borrow_mut().take().is_some() | self.over.borrow_mut().take().is_some();
        self.show_separation(None);
        *self.source_browser.borrow_mut() = Weak::new();
        *self.gesture_tab.borrow_mut() = None;
        *self.source_tab.borrow_mut() = None;
        *self.target.borrow_mut() = Some(Drop::Outside);
        if had {
            self.changed();
        }
    }

    /// The page under the hand, anywhere on it, that the carried tab could be
    /// split with.
    fn splittable_page(
        &self,
        browser: &Browser,
        source: &str,
        point: (f64, f64),
    ) -> Option<String> {
        let under = self.under(browser, point);
        if under.iter().any(|(k, _, _)| *k == Kind::Strip) {
            return None;
        }
        under.into_iter().find_map(|(k, tab, _)| {
            let tab = tab?;
            (k == Kind::Stage && browser.can_join(source, &tab)).then_some(tab)
        })
    }

    fn matching(&self, browser: &Browser, source: &str, point: (f64, f64)) -> Drop {
        let candidates = self.under(browser, point);
        // The column out over the page (Fold) lies over the page's edge: a
        // tab carried along it splits nothing there (idea 1025).
        let over_tabs = candidates.iter().any(|(k, _, _)| *k == Kind::Strip);
        if !over_tabs
            && let Some((_, Some(page), frame)) = candidates.iter().find(|(k, tab, _)| {
                *k == Kind::Stage && tab.as_ref().is_some_and(|t| browser.can_join(source, t))
            })
        {
            let band = BAND.max(frame.w * BAND_SHARE);
            // The side shown keeps a little more room before it lets go.
            let shown = self
                .preview
                .borrow()
                .as_ref()
                .filter(|p| p.target == *page)
                .map(|p| p.side);
            let left = band
                + if shown == Some(Side::Left) {
                    SLACK
                } else {
                    0.0
                };
            let right = band
                + if shown == Some(Side::Right) {
                    SLACK
                } else {
                    0.0
                };
            if point.0 <= frame.x + left {
                return Drop::Stage(page.clone(), true);
            }
            if point.0 >= frame.x + frame.w - right {
                return Drop::Stage(page.clone(), false);
            }
        }
        let Some(pair) = browser.split_for(source) else {
            return Drop::Outside;
        };
        if let Some((_, Some(page), _)) = candidates.iter().find(|(k, tab, _)| {
            *k == Kind::Strip && tab.as_ref().is_some_and(|t| !pair.contains(t))
        }) {
            return Drop::Strip(Some(page.clone()));
        }
        if candidates
            .iter()
            .any(|(k, tab, _)| *k == Kind::Strip && tab.as_ref().is_some_and(|t| pair.contains(t)))
        {
            return Drop::Outside;
        }
        if candidates
            .iter()
            .any(|(k, tab, _)| *k == Kind::Strip && tab.is_none())
        {
            return Drop::Strip(None);
        }
        Drop::Outside
    }

    fn source_half(&self, browser: &Browser, gesture: &str, point: (f64, f64)) -> String {
        let Some(pair) = browser.split_for(gesture) else {
            return gesture.to_string();
        };
        self.under(browser, point)
            .into_iter()
            .find_map(|(k, tab, _)| {
                let tab = tab?;
                (k == Kind::Strip && pair.contains(&tab)).then_some(tab)
            })
            .unwrap_or_else(|| gesture.to_string())
    }
}

#[cfg(test)]
mod tests {
    //! SplitZonesTests and PairSeparateTests: the hand told to TabDrag through
    //! `test_pointer`, markers standing in for the page and the rows.
    use super::*;
    use crate::tab::TabRef;

    fn browser(world: &str) -> (Rc<Browser>, Vec<TabRef>) {
        let b = Browser::new(world);
        for word in ["one", "two", "three", "four", "five"] {
            let t = crate::tab::Tab::new(false, world);
            t.restore(&format!("about:blank#{word}"), word, None);
            b.tabs.borrow_mut().push(t);
        }
        let t = b.tabs.borrow().clone();
        b.set_active_for_test(&t[0].id);
        (b, t)
    }

    /// 200 points of nothing, then the page on screen, 600 wide.
    fn zones(drag: &TabDrag, b: &Rc<Browser>) {
        let me = Rc::downgrade(b);
        drag.register(
            b,
            Kind::Stage,
            move || me.upgrade()?.active().map(|t| t.id.clone()),
            || {
                Some(Rect {
                    x: 200.0,
                    y: 0.0,
                    w: 600.0,
                    h: 400.0,
                })
            },
        );
    }

    fn carry(drag: &TabDrag, b: &Browser, tab: &str, share: f64) {
        let mut x = 40.0;
        let end = 200.0 + 600.0 * share;
        while x < end {
            x = end.min(x + 8.0);
            drag.test_pointer.set(Some((x, 200.0)));
            drag.update(b, tab, (x - 40.0, 0.0));
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
    }

    fn wait(ms: u64) {
        std::thread::sleep(std::time::Duration::from_millis(ms));
    }

    #[test]
    fn over_the_middle_the_zones_show_and_nothing_splits() {
        crate::move_picked::tests::on_webkit(|| {
            let (b, t) = browser("test-tab-drag");
            let drag = TabDrag::default();
            zones(&drag, &b);
            carry(&drag, &b, &t[2].id, 0.5);
            wait(200);
            assert_eq!(
                drag.over.borrow().as_ref().map(|o| o.target.clone()),
                Some(t[0].id.clone())
            );
            assert!(
                drag.preview.borrow().is_none(),
                "no split shown over the middle"
            );
            let (_, d, _) = drag.finish(&b, &t[2].id);
            assert!(
                !matches!(d, Drop::Stage(..)),
                "nothing splits over the middle"
            );
            assert!(drag.over.borrow().is_none(), "gone once let go");
        });
    }

    #[test]
    fn at_an_edge_the_split_takes_over() {
        crate::move_picked::tests::on_webkit(|| {
            let (b, t) = browser("test-tab-drag");
            let drag = TabDrag::default();
            zones(&drag, &b);
            carry(&drag, &b, &t[2].id, 0.95);
            wait(200);
            drag.test_pointer.set(Some((200.0 + 600.0 * 0.95, 200.0)));
            drag.update(&b, &t[2].id, (0.0, 0.0));
            assert_eq!(
                drag.preview.borrow().as_ref().map(|p| p.side),
                Some(Side::Right)
            );
            assert_eq!(
                drag.over.borrow().as_ref().map(|o| o.target.clone()),
                Some(t[0].id.clone())
            );
            let (source, d, _) = drag.finish(&b, &t[2].id);
            assert_eq!(d, Drop::Stage(t[0].id.clone(), false));
            b.pair(&source, &t[0].id, false);
            let pair = b.split_for(&t[0].id).expect("paired");
            assert_eq!(pair.tabs, vec![t[0].id.clone(), t[2].id.clone()]);
            assert!(drag.over.borrow().is_none());
        });
    }

    #[test]
    fn off_the_page_no_zones() {
        crate::move_picked::tests::on_webkit(|| {
            let (b, t) = browser("test-tab-drag");
            let drag = TabDrag::default();
            zones(&drag, &b);
            carry(&drag, &b, &t[2].id, 0.5);
            assert!(drag.over.borrow().is_some());
            drag.test_pointer.set(Some((40.0, 200.0)));
            drag.update(&b, &t[2].id, (0.0, 0.0));
            assert!(drag.over.borrow().is_none(), "gone off the page");
        });
    }

    #[test]
    fn the_page_of_the_carried_tab_itself_shows_none() {
        crate::move_picked::tests::on_webkit(|| {
            let (b, t) = browser("test-tab-drag");
            let drag = TabDrag::default();
            zones(&drag, &b);
            carry(&drag, &b, &t[0].id, 0.5);
            assert!(
                drag.over.borrow().is_none(),
                "a page can't be split with itself"
            );
        });
    }

    /// The rows: one 0–28, two 30–58, three 58–86 (two + three a pair), four
    /// 88–116, five 118–146; the column's ground under them all.
    fn column(drag: &TabDrag, b: &Rc<Browser>, t: &[TabRef]) {
        b.pair(&t[2].id, &t[1].id, false);
        let rows = [(0, 0.0), (1, 30.0), (2, 58.0), (3, 88.0), (4, 118.0)];
        for (i, y) in rows {
            let id = t[i].id.clone();
            drag.register(
                b,
                Kind::Strip,
                move || Some(id.clone()),
                move || {
                    Some(Rect {
                        x: 0.0,
                        y,
                        w: 200.0,
                        h: 28.0,
                    })
                },
            );
        }
        drag.register(
            b,
            Kind::Strip,
            || None,
            || {
                Some(Rect {
                    x: 0.0,
                    y: 0.0,
                    w: 200.0,
                    h: 400.0,
                })
            },
        );
    }

    fn down(drag: &TabDrag, b: &Browser, tab: &str, from: f64, to: f64) {
        let mut y = from;
        drag.test_pointer.set(Some((100.0, y)));
        drag.start(b, tab, (100.0, y));
        while y < to {
            y = to.min(y + 4.0);
            drag.test_pointer.set(Some((100.0, y)));
            drag.update(b, tab, (0.0, 0.0));
            wait(10);
        }
    }

    #[test]
    fn carried_on_without_stopping_stays_a_pair() {
        crate::move_picked::tests::on_webkit(|| {
            let (b, t) = browser("test-tab-drag");
            let drag = TabDrag::default();
            column(&drag, &b, &t);
            down(&drag, &b, &t[2].id, 82.0, 94.0);
            assert!(drag.leaving.borrow().is_none(), "nothing shown");
            let (_, d, _) = drag.finish(&b, &t[2].id);
            assert_eq!(d, Drop::Outside, "let go as one");
        });
    }

    #[test]
    fn at_rest_over_another_tab_shows_it_then_separates() {
        crate::move_picked::tests::on_webkit(|| {
            let (b, t) = browser("test-tab-drag");
            let drag = TabDrag::default();
            column(&drag, &b, &t);
            down(&drag, &b, &t[2].id, 82.0, 94.0);
            // The look again a hand at rest gets (no main loop in a test).
            wait(320);
            drag.look(&b, drag.pointer_in(&b));
            assert_eq!(
                drag.leaving.borrow().clone(),
                Some(t[2].id.clone()),
                "the half held leaves"
            );
            let (source, d, _) = drag.finish(&b, &t[2].id);
            assert_eq!(d, Drop::Strip(Some(t[3].id.clone())));
            b.drop_tab_into_strip(&source, Some(&t[3].id));
            assert!(b.split_for(&t[1].id).is_none(), "apart, as shown");
            assert!(drag.leaving.borrow().is_none(), "nothing shown once let go");
        });
    }

    #[test]
    fn back_over_its_own_place_takes_the_separation_back() {
        crate::move_picked::tests::on_webkit(|| {
            let (b, t) = browser("test-tab-drag");
            let drag = TabDrag::default();
            column(&drag, &b, &t);
            down(&drag, &b, &t[2].id, 82.0, 94.0);
            // The look again a hand at rest gets (no main loop in a test).
            wait(320);
            drag.look(&b, drag.pointer_in(&b));
            assert_eq!(drag.leaving.borrow().clone(), Some(t[2].id.clone()));
            for y in [90.0, 86.0, 82.0, 78.0] {
                drag.test_pointer.set(Some((100.0, y)));
                drag.update(&b, &t[2].id, (0.0, 0.0));
            }
            assert!(drag.leaving.borrow().is_none(), "taken back");
            let (_, d, _) = drag.finish(&b, &t[2].id);
            assert_eq!(d, Drop::Outside, "still a pair");
        });
    }
}
