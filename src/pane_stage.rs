//! Port of PaneStage.swift and SplitView.swift: Split View's stage — one
//! widget that holds every page on screen, one to four, and is never
//! rebuilt: not from one tab to the next, not from one page to two or more.
//! Each page keeps a slot of its own, so everything the stage learned about
//! taking a page back holds here too.
//!
//! The dividers are this widget's own: one between each two pages, each
//! follows the pointer, lays the pages out as it goes, and tells the split
//! once, when the button comes up. Nothing is told to the window, the row or
//! the menus while it moves.
//!
//! Where upstream has an NSView whose `layout()` places the pages, the port
//! has a GtkLayoutManager of its own (PaneLayout) over a plain box: GTK
//! calls it exactly when the stage changes size, as AppKit calls `layout()`.
//!
//! Not ported:
//! - the pictures that glide from where the pages were to where they are
//!   (PaneStage.animate/capture): WebKitGTK only takes a page's picture
//!   asynchronously, and a frame-by-frame move of a live web view is not
//!   something GTK can do over it. The change is a cut, as upstream's is
//!   under Reduce Motion.
//! - backPages/unbackPages: `_setDrawsBackground:` is a private WebKit
//!   selector with no WebKitGTK counterpart.
//!
//! Elsewhere in the port, not here:
//! - `clip(card:corner:)` — the page as a card, 8 in from the window's edges
//!   with 10-round corners, is `Stage.apply_layout` (stage.rs), which holds
//!   the stack this stage sits in, so the card is cut once for every page
//!   whether there is one on screen or four.
//! - `showFind` / `showAccounts` / `showPairing` and their hosts
//!   (`AccountHost`, `PairingHost`, `CardsOverPage`, `pillFrame`) — upstream
//!   hangs those cards off the stage because AppKit has nowhere else over the
//!   page to put them. The port already draws them over the page card:
//!   page_find.rs (the find bar) and page_questions.rs (the sign-in
//!   accounts, AccountList from accounts.rs). They follow the focused page,
//!   which `frames()` here gives them. `PairingHost`/`ApplePairingCard` has
//!   nothing to show: ApplePasswordsSettings.swift is in DROPPED.md
//!   (Mac-only, Apple Passwords).

use crate::browser::BrowserRef;
use crate::split::TabSplit;
use crate::tab::TabRef;
use gtk::glib;
use gtk::prelude::*;
use std::cell::{Cell, RefCell};
use std::rc::Rc;

/// Between the pages: room for the divider, and to keep it off the left
/// page's scroll bar.
pub const GUTTER: f64 = 7.0;
/// Narrower than this, a page is no use: the pair shows the focused page
/// alone until there is room again, and stays a pair.
pub const NARROWEST: f64 = 250.0;
/// How close to even the divider has to come to settle there.
pub const SNAP: f64 = 15.0;
/// And how far past it the pointer goes before it lets go.
pub const UNSNAP: f64 = 20.0;

/// How far either side of the gutter a press still takes the divider.
const REACH: f64 = 3.0;

/// The grip in the middle of a divider (Design.swift's Grip).
use crate::design::grip;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Action {
    Swap,
    Even,
    Separate,
    CloseBoth,
}

impl Action {
    /// Where upstream sends `onAction` to the window, the port has the
    /// window's own action (windows.rs), so the keys and the menu bar reach
    /// the same code.
    pub fn action(self) -> &'static str {
        match self {
            Action::Swap => "win.split-swap",
            Action::Even => "win.split-even",
            Action::Separate => "win.split-separate",
            Action::CloseBoth => "win.split-close",
        }
    }
}

/// Room for `count` pages side by side, none narrower than `narrowest`.
pub fn fits(width: f64, count: usize) -> bool {
    width - (count.saturating_sub(1)) as f64 * GUTTER >= count as f64 * NARROWEST
}

/// The pages' width between the dividers.
pub fn room(width: f64, count: usize) -> f64 {
    width - (count.saturating_sub(1)) as f64 * GUTTER
}

/// Neither page narrower than `narrowest` while both are on screen.
pub fn clamp_left(left: f64, room: f64) -> f64 {
    left.max(NARROWEST).min(room - NARROWEST)
}

/// Each page's width from its share, none narrower than `narrowest`: what a
/// page under it is short is taken from the others, in proportion to what
/// they have over it. Of two, the first page's share clamped, as it always
/// was.
pub fn widths(room: f64, shares: &[f64]) -> Vec<f64> {
    if shares.len() == 2 {
        let left = clamp_left(room * shares[0], room);
        return vec![left, room - left];
    }
    let widths: Vec<f64> = shares.iter().map(|s| room * s).collect();
    let short: f64 = widths.iter().map(|w| (NARROWEST - w).max(0.0)).sum();
    if short <= 0.0 {
        return widths;
    }
    let spare: f64 = widths.iter().map(|w| (w - NARROWEST).max(0.0)).sum();
    if spare <= 0.0 {
        return vec![room / widths.len() as f64; widths.len()];
    }
    widths
        .iter()
        .map(|w| {
            if *w < NARROWEST {
                NARROWEST
            } else {
                w - (w - NARROWEST) / spare * short
            }
        })
        .collect()
}

/// PaneStage.dividerMoved's arithmetic: where the pointer leaves the two
/// pages either side of divider `index`, and whether the divider is settled
/// on even. Returns the shares and the new snapped state, or None when the
/// hand has not moved the divider at all.
#[allow(clippy::too_many_arguments)]
pub fn moved(
    shares: &[f64],
    index: usize,
    x: f64,
    room: f64,
    snapped: bool,
) -> Option<(Vec<f64>, bool)> {
    if index + 1 >= shares.len() || room <= 0.0 {
        return None;
    }
    let mut shares = shares.to_vec();
    // The two pages either side of it share their room between them; the
    // others stay as they are.
    let start = shares[..index].iter().sum::<f64>() * room + index as f64 * GUTTER;
    let both = (shares[index] + shares[index + 1]) * room;
    let mut left = clamp_left(x - GUTTER / 2.0 - start, both);
    let even = both / 2.0;
    let mut snapped = snapped;
    if snapped {
        if (left - even).abs() > UNSNAP {
            snapped = false;
        } else {
            left = even;
        }
    } else if (left - even).abs() <= SNAP {
        snapped = true;
        left = even;
    }
    let first = left / room;
    let second = (both - left) / room;
    if first == shares[index] {
        return None;
    }
    let two = shares.len() == 2;
    shares[index] = first;
    shares[index + 1] = if two { 1.0 - first } else { second };
    Some((shares, snapped))
}

/// PaneStage.setShare: the line between two pages put at `fraction` of the
/// stage. Of two, the whole stage.
pub fn set_share(shares: &[f64], fraction: f64, index: usize) -> Option<Vec<f64>> {
    if index + 1 >= shares.len() {
        return None;
    }
    if shares.len() == 2 {
        return Some(crate::split::clamp(&[fraction, 1.0 - fraction]));
    }
    let mut shares = shares.to_vec();
    let before: f64 = shares[..index].iter().sum();
    let both = shares[index] + shares[index + 1];
    let least = crate::split::least(shares.len());
    let first = (fraction - before).clamp(least, both - least);
    shares[index] = first;
    shares[index + 1] = both - first;
    Some(crate::split::clamp(&shares))
}

/// Where divider `index` stands, as a share of the stage from its left.
pub fn current_share(shares: &[f64], index: usize) -> f64 {
    shares[..(index + 1).min(shares.len())].iter().sum()
}

/// Where the two pages either side of divider `index` would be even.
pub fn even_share(shares: &[f64], index: usize) -> f64 {
    if index + 1 >= shares.len() {
        return 0.5;
    }
    shares[..index].iter().sum::<f64>() + (shares[index] + shares[index + 1]) / 2.0
}

/// Whether a page says whose it is, over the page itself (SplitView's
/// `whose`): only in a pair, never the page with the keys, under the
/// pointer or while the tabs are folded away, and only a page with a site.
pub fn says_whose(
    paired: bool,
    focused: bool,
    hovered: bool,
    folded: bool,
    blank: bool,
    host: bool,
) -> bool {
    paired && !focused && (hovered || folded) && !blank && host
}

/// Whether the page in slot `index` is on screen (PaneStage.shown).
pub fn shown(
    index: usize,
    count: usize,
    width: f64,
    immersed: Option<usize>,
    focused: Option<usize>,
) -> bool {
    if count < 2 {
        return true;
    }
    if let Some(immersed) = immersed {
        return index == immersed;
    }
    if fits(width, count) || width == 0.0 {
        return true;
    }
    index == focused.unwrap_or(0)
}

// MARK: - the stage itself

mod layout {
    use super::*;
    use gtk::subclass::prelude::*;

    /// What the stage's layout manager is told to do each pass: where each
    /// child goes, worked out by PaneStage::plan.
    pub type Plan = Rc<dyn Fn(i32, i32) -> Vec<(gtk::Widget, (i32, i32, i32, i32))>>;

    #[derive(Default)]
    pub struct PaneLayout {
        pub plan: RefCell<Option<Plan>>,
    }

    #[glib::object_subclass]
    impl ObjectSubclass for PaneLayout {
        const NAME: &'static str = "SearchPaneLayout";
        type Type = super::PaneLayout;
        type ParentType = gtk::LayoutManager;
    }

    impl ObjectImpl for PaneLayout {}

    impl LayoutManagerImpl for PaneLayout {
        /// The stage takes what it is given: a page is never asked how wide
        /// it would like to be, as upstream's slots are not.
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

glib::wrapper! {
    pub struct PaneLayout(ObjectSubclass<layout::PaneLayout>) @extends gtk::LayoutManager;
}

impl Default for PaneLayout {
    fn default() -> Self {
        glib::Object::new()
    }
}

pub struct PaneStage {
    pub root: gtk::Widget,
    layout: PaneLayout,
    browser: BrowserRef,
    /// One slot per page, made as the pages need them and never thrown away.
    slots: RefCell<Vec<gtk::Box>>,
    /// Between the first two pages: always there. Then one more for each
    /// page past two.
    dividers: RefCell<Vec<gtk::Widget>>,
    tabs: RefCell<Vec<TabRef>>,
    split: RefCell<Option<TabSplit>>,
    focused: RefCell<Option<String>>,
    /// A page lent to full screen: its slot has the stage.
    immersed: RefCell<Option<String>>,
    /// Each page's share while a divider is held; None otherwise.
    live: RefCell<Option<Vec<f64>>>,
    /// The divider held: the one after this page.
    live_index: Cell<usize>,
    snapped: Cell<bool>,
    /// What each slot was last told to show: the page itself, so a tab
    /// that was blank and now has one is given it (PaneStage.fed).
    fed: RefCell<Vec<Option<(String, Option<gtk::Widget>)>>>,
    /// Where each page is, as the stage last said.
    told: RefCell<Vec<(String, (i32, i32, i32, i32))>>,
    /// The page under the pointer, as it changes.
    hovered: RefCell<Option<String>>,
    /// The stage itself, for its dividers (upstream's `weak var stage`).
    me: RefCell<std::rc::Weak<PaneStage>>,
}

impl PaneStage {
    pub fn new(browser: &BrowserRef) -> Rc<PaneStage> {
        let root = gtk::Box::new(gtk::Orientation::Horizontal, 0);
        root.add_css_class("pane-stage");
        let layout = PaneLayout::default();
        root.set_layout_manager(Some(layout.clone()));
        let stage = Rc::new(PaneStage {
            root: root.clone().upcast(),
            layout,
            browser: browser.clone(),
            slots: RefCell::new(vec![]),
            dividers: RefCell::new(vec![]),
            tabs: RefCell::new(vec![]),
            split: RefCell::new(None),
            focused: RefCell::new(None),
            immersed: RefCell::new(None),
            live: RefCell::new(None),
            live_index: Cell::new(0),
            snapped: Cell::new(false),
            fed: RefCell::new(vec![]),
            told: RefCell::new(vec![]),
            hovered: RefCell::new(None),
            me: RefCell::new(std::rc::Weak::new()),
        });
        *stage.me.borrow_mut() = Rc::downgrade(&stage);
        // The page under the pointer, as it changes; none off the stage.
        let motion = gtk::EventControllerMotion::new();
        let weak = Rc::downgrade(&stage);
        motion.connect_motion(move |_, x, y| {
            if let Some(s) = weak.upgrade() {
                s.hover(s.page_at(x, y));
                if s.live.borrow().is_none() {
                    s.light(s.gutter_at(x, y));
                }
            }
        });
        let weak = Rc::downgrade(&stage);
        motion.connect_leave(move |_| {
            if let Some(s) = weak.upgrade() {
                s.hover(None);
                if s.live.borrow().is_none() {
                    s.light(None);
                }
            }
        });
        root.add_controller(motion);
        // With two pages up, a click in the one without the keys gives
        // them to it, and is still the page's click: watched rather than
        // taken (upstream's local event monitor), so the divider's own drag
        // and the page's own clicks are untouched.
        let watch = gtk::EventControllerLegacy::new();
        watch.set_propagation_phase(gtk::PropagationPhase::Capture);
        let weak = Rc::downgrade(&stage);
        watch.connect_event(move |c, event| {
            use gtk::gdk::EventType;
            if event.event_type() != EventType::ButtonPress {
                return glib::Propagation::Proceed;
            }
            let Some(s) = weak.upgrade() else {
                return glib::Propagation::Proceed;
            };
            if !s.paired() {
                return glib::Propagation::Proceed;
            }
            let Some((x, y)) = event.position() else {
                return glib::Propagation::Proceed;
            };
            // The pointer comes in the surface's coordinates: the stage's
            // own are what the frames are in.
            let Some(point) = c.widget().and_then(|w| w.root()).and_then(|r| {
                r.upcast_ref::<gtk::Widget>()
                    .compute_point(&s.root, &gtk::graphene::Point::new(x as f32, y as f32))
            }) else {
                return glib::Propagation::Proceed;
            };
            if let Some(id) = s.page_at(point.x() as f64, point.y() as f64)
                && s.focused.borrow().as_deref() != Some(id.as_str())
            {
                let (b, id) = (s.browser.clone(), id);
                glib::idle_add_local_once(move || b.focus_pane(&id));
            }
            glib::Propagation::Proceed
        });
        root.add_controller(watch);
        // A press in a gutter takes the divider; anywhere else the page
        // keeps the press.
        let drag = gtk::GestureDrag::new();
        drag.set_propagation_phase(gtk::PropagationPhase::Capture);
        let weak = Rc::downgrade(&stage);
        let held: Rc<Cell<Option<usize>>> = Rc::new(Cell::new(None));
        let (h, w2) = (held.clone(), weak.clone());
        drag.connect_drag_begin(move |g, x, y| {
            let Some(s) = w2.upgrade() else { return };
            match s.gutter_at(x, y) {
                Some(index) => {
                    h.set(Some(index));
                    g.set_state(gtk::EventSequenceState::Claimed);
                    s.light(Some(index));
                    s.divider_began(index);
                }
                None => {
                    h.set(None);
                    g.set_state(gtk::EventSequenceState::Denied);
                }
            }
        });
        let (h, w2) = (held.clone(), weak.clone());
        drag.connect_drag_update(move |g, dx, _| {
            if h.get().is_none() {
                return;
            }
            let Some(s) = w2.upgrade() else { return };
            let Some((x, _)) = g.start_point() else {
                return;
            };
            s.divider_moved(x + dx);
        });
        let (h, w2) = (held.clone(), weak.clone());
        drag.connect_drag_end(move |_, _, _| {
            if h.take().is_none() {
                return;
            }
            if let Some(s) = w2.upgrade() {
                s.divider_ended();
                s.light(None);
            }
        });
        root.add_controller(drag);
        // Double-clicked, the two pages either side are made even; the
        // right button opens the divider's menu.
        let press = gtk::GestureClick::new();
        press.set_button(0);
        press.set_propagation_phase(gtk::PropagationPhase::Capture);
        let weak = Rc::downgrade(&stage);
        press.connect_pressed(move |g, presses, x, y| {
            let Some(s) = weak.upgrade() else { return };
            let Some(index) = s.gutter_at(x, y) else {
                g.set_state(gtk::EventSequenceState::Denied);
                return;
            };
            match g.current_button() {
                1 if presses >= 2 => {
                    g.set_state(gtk::EventSequenceState::Claimed);
                    s.share_set(even_share(&s.shares(), index), index);
                }
                3 => {
                    g.set_state(gtk::EventSequenceState::Claimed);
                    s.divider_menu(x, y);
                }
                _ => {}
            }
        });
        root.add_controller(press);
        // Folded away, the other page says whose it is all the time
        // (SplitView's `whose`).
        let weak = Rc::downgrade(&stage);
        crate::prefs::watch(move |k| {
            if let Some(s) = weak.upgrade()
                && k == crate::fold::KEY
            {
                s.whose();
            }
        });
        let weak = Rc::downgrade(&stage);
        stage
            .layout
            .imp_plan(Rc::new(move |width, height| match weak.upgrade() {
                Some(s) => s.plan(width as f64, height as f64),
                None => vec![],
            }));
        stage
    }

    /// What the stage shows: the pages of the split (or the one page), the
    /// split itself, and which page the keys go to.
    pub fn show(&self, tabs: &[TabRef], split: Option<TabSplit>, focused: Option<&str>) {
        *self.tabs.borrow_mut() = tabs.to_vec();
        let count = tabs.len();
        *self.split.borrow_mut() = split;
        *self.focused.borrow_mut() = focused.map(str::to_string);
        if self
            .live
            .borrow()
            .as_ref()
            .is_some_and(|l| self.split.borrow().is_none() || l.len() != count)
        {
            *self.live.borrow_mut() = None;
        }
        self.refill();
        self.open_tabs();
    }

    /// SplitView's OpenTabsUntilTyped: on an empty page of a pair, the tabs
    /// already open, to bring one in, under the field (60 above the middle)
    /// and under the Home grid when it stands on that side. Drawn again
    /// when the stage is; typing only hides it (`typed`).
    pub fn open_tabs(&self) {
        let tabs = self.tabs.borrow().clone();
        let slots = self.slots.borrow().clone();
        // In a pair, as the browser has it: the stage may not be laid out
        // yet when it is first shown.
        let paired = self.split.borrow().is_some();
        for (index, slot) in slots.iter().enumerate() {
            let Some(blank) = layers(slot)
                .child()
                .and_then(|c| c.downcast::<gtk::Box>().ok())
                .filter(|b| b.has_css_class("blank"))
            else {
                continue;
            };
            while let Some(c) = blank.first_child() {
                blank.remove(&c);
            }
            let Some(tab) = tabs.get(index).filter(|_| paired) else {
                continue;
            };
            let list = self.browser.open_tabs_for(&tab.id);
            if list.is_empty() {
                continue;
            }
            // Halves of the page: the list hangs from the middle.
            blank.set_homogeneous(true);
            blank.append(&gtk::Box::new(gtk::Orientation::Vertical, 0));
            let column = gtk::Box::new(gtk::Orientation::Vertical, 2);
            column.add_css_class("pane-open-tabs");
            column.set_valign(gtk::Align::Start);
            column.set_halign(gtk::Align::Center);
            let room = slot.width();
            let width = if room > 0 {
                (crate::design::metrics::FIELD_WIDTH as i32).min((room - 28).max(0))
            } else {
                crate::design::metrics::FIELD_WIDTH as i32
            };
            column.set_size_request(width, -1);
            let grid = if self.browser.active().is_some_and(|a| a.id == tab.id) {
                crate::home_grid::height(&self.browser)
            } else {
                0
            };
            column.set_margin_top(10 + if grid > 0 { grid + 20 } else { 0 });
            let head = gtk::Label::new(Some("Or bring in an open tab"));
            head.add_css_class("pane-open-tabs-head");
            head.set_xalign(0.0);
            column.append(&head);
            for other in list {
                column.append(&self.open_tab_row(&tab.id, &other));
            }
            column.set_visible(self.browser.typed.borrow().is_empty());
            let bottom = gtk::Box::new(gtk::Orientation::Vertical, 0);
            bottom.append(&column);
            blank.append(&bottom);
        }
    }

    /// Something typed, or the field emptied: the open tabs go while the
    /// field's own list is there (OpenTabsUntilTyped).
    pub fn typed(&self) {
        let shown = self.browser.typed.borrow().is_empty();
        for slot in self.slots.borrow().iter() {
            let Some(blank) = layers(slot).child() else {
                continue;
            };
            let mut half = blank.first_child();
            while let Some(h) = half {
                if let Some(list) = h
                    .first_child()
                    .filter(|c| c.has_css_class("pane-open-tabs"))
                {
                    list.set_visible(shown);
                }
                half = h.next_sibling();
            }
        }
    }

    /// One open tab, a click away from the pair (SplitView's OpenTabRow).
    fn open_tab_row(&self, blank: &str, tab: &TabRef) -> gtk::Widget {
        let row = gtk::Box::new(gtk::Orientation::Horizontal, 8);
        row.add_css_class("pane-open-tab");
        row.append(&crate::side::mark(tab, 15));
        let label = tab.label();
        let name = gtk::Label::new(Some(if label.is_empty() { "New Tab" } else { &label }));
        name.set_ellipsize(gtk::pango::EllipsizeMode::End);
        name.set_xalign(0.0);
        name.set_hexpand(true);
        row.append(&name);
        row.set_tooltip_text(Some("Bring this tab into the split"));
        let click = gtk::GestureClick::new();
        let (browser, blank, id) = (self.browser.clone(), blank.to_string(), tab.id.clone());
        click.connect_released(move |_, _, _, _| browser.fill(&blank, &id));
        row.add_controller(click);
        row.upcast()
    }

    /// The stage emptied: its pages go back on the stack, one at a time
    /// (the split is over).
    pub fn empty(&self) {
        for slot in self.slots.borrow().iter() {
            layers(slot).set_child(gtk::Widget::NONE);
            slot.set_visible(false);
        }
        self.fed.borrow_mut().clear();
        self.tabs.borrow_mut().clear();
        *self.split.borrow_mut() = None;
        self.told.borrow_mut().clear();
    }

    /// A page gone full screen stands alone on the stage, the pair kept
    /// (PaneStageView.immersed, App.swift's fullscreenTab). Nothing calls
    /// this yet: a page's own full screen is B08 (Part 3's
    /// FullScreenReveal/FullScreenReturn), which wires it at the merge.
    pub fn set_immersed(&self, id: Option<&str>) {
        let was = self.immersed.borrow().clone();
        if was.as_deref() == id {
            return;
        }
        *self.immersed.borrow_mut() = id.map(str::to_string);
        self.root.queue_allocate();
    }

    /// Slots and dividers enough for the pages, made once and kept.
    fn refill(&self) {
        let count = self.tabs.borrow().len();
        while self.slots.borrow().len() < count {
            let slot = gtk::Box::new(gtk::Orientation::Vertical, 0);
            slot.add_css_class("pane");
            // SplitView's PaneLayers: the page, and over it whose page it
            // is (`whose`). The layers the page carries of its own — its
            // cover, the link bubble, what it asked — are the page's.
            let over = gtk::Overlay::new();
            over.set_hexpand(true);
            over.set_vexpand(true);
            let said = gtk::Label::new(None);
            said.add_css_class("pane-whose");
            said.set_halign(gtk::Align::End);
            said.set_valign(gtk::Align::Start);
            said.set_margin_top(10);
            said.set_margin_end(10);
            said.set_can_target(false);
            said.set_visible(false);
            over.add_overlay(&said);
            slot.append(&over);
            slot.set_parent(&self.root);
            self.slots.borrow_mut().push(slot);
        }
        while self.dividers.borrow().len() < count.saturating_sub(1).max(1) {
            let index = self.dividers.borrow().len();
            let line = self.divider(index);
            line.set_parent(&self.root);
            self.dividers.borrow_mut().push(line);
        }
        self.feed();
        self.root.queue_allocate();
    }

    /// The page a tab puts on the stage: none while it is blank, asleep or
    /// floating, as Page decides it.
    fn page(&self, tab: &TabRef) -> Option<gtk::Widget> {
        if tab.is_blank() || tab.asleep() || tab.floating.get() {
            return None;
        }
        Some(tab.web().upcast())
    }

    /// Each slot its page, told only when that changes: which pages are on
    /// screen depends on the tabs and on the room, and both can change.
    fn feed(&self) {
        let tabs = self.tabs.borrow().clone();
        let slots = self.slots.borrow().clone();
        while self.fed.borrow().len() < slots.len() {
            self.fed.borrow_mut().push(None);
        }
        for (index, slot) in slots.iter().enumerate() {
            let wanted = tabs.get(index).map(|t| (t.id.clone(), self.page(t)));
            let same = match (&self.fed.borrow()[index], &wanted) {
                (Some((a, x)), Some((b, y))) => a == b && same_widget(x.as_ref(), y.as_ref()),
                (None, None) => true,
                _ => false,
            };
            if same {
                continue;
            }
            self.fed.borrow_mut()[index] = wanted.clone();
            let over = layers(slot);
            over.set_child(gtk::Widget::NONE);
            let Some(tab) = tabs.get(index) else { continue };
            slot.set_widget_name(&tab.id);
            match wanted.and_then(|(_, w)| w) {
                Some(view) => {
                    // A page taken off whatever held it last: the stack, a
                    // pane of an older split.
                    if let Some(p) = view.parent() {
                        if let Some(st) = p.downcast_ref::<gtk::Stack>() {
                            st.remove(&view);
                        } else if let Some(o) = p.downcast_ref::<gtk::Overlay>() {
                            o.set_child(gtk::Widget::NONE);
                        } else if let Some(b) = p.downcast_ref::<gtk::Box>() {
                            b.remove(&view);
                        }
                    }
                    over.set_child(Some(&view));
                }
                None => {
                    let blank = gtk::Box::new(gtk::Orientation::Vertical, 0);
                    blank.add_css_class("blank");
                    blank.set_vexpand(true);
                    over.set_child(Some(&blank));
                }
            }
            let tid = tab.id.clone();
            crate::tab_drag::shared().register_widget(
                &self.browser,
                crate::tab_drag::Kind::Stage,
                slot,
                move || Some(tid.clone()),
            );
        }
        // The page the keys go to wears the outline.
        for (index, slot) in slots.iter().enumerate() {
            let lit = tabs
                .get(index)
                .is_some_and(|t| self.focused.borrow().as_deref() == Some(t.id.as_str()));
            if lit && tabs.len() > 1 {
                slot.add_css_class("focused");
            } else {
                slot.remove_css_class("focused");
            }
        }
        self.whose();
        self.questions();
        self.stood();
    }

    /// What each page asked, over that page alone (SplitView's
    /// PaneQuestionCard): in and out by its opacity, on quick, a new
    /// question a new card (`.id(question.id)`).
    pub fn questions(&self) {
        let tabs = self.tabs.borrow().clone();
        let slots = self.slots.borrow().clone();
        for (index, slot) in slots.iter().enumerate() {
            let over = layers(slot);
            let want = tabs
                .get(index)
                .and_then(|t| self.browser.question_for(&t.id));
            let mut had = None;
            let mut c = over.first_child();
            while let Some(w) = c {
                c = w.next_sibling();
                if w.has_css_class("pane-question-layer") && !w.has_css_class("leaving") {
                    had = Some(w);
                }
            }
            let had_id = had.as_ref().map(|w| w.widget_name().to_string());
            let want_id = want.as_ref().map(|q| format!("question-{}", q.id));
            if had_id == want_id {
                continue;
            }
            if let Some(old) = had {
                old.add_css_class("leaving");
                old.set_can_target(false);
                let over = over.clone();
                crate::motion_run::run(
                    &old,
                    "opacity",
                    crate::design::motion::quick_curve(),
                    old.opacity(),
                    0.0,
                    move |w, v| {
                        w.set_opacity(v.clamp(0.0, 1.0));
                        if v <= 0.0 && w.parent().is_some() {
                            over.remove_overlay(w);
                        }
                    },
                );
            }
            if let (Some(q), Some(tab)) = (want, tabs.get(index)) {
                let card = question_card(&self.browser, tab, &q, slot.width() as f64);
                card.set_widget_name(&format!("question-{}", q.id));
                card.set_opacity(0.0);
                over.add_overlay(&card);
                crate::motion_run::run(
                    &card,
                    "opacity",
                    crate::design::motion::quick_curve(),
                    0.0,
                    1.0,
                    |w, v| w.set_opacity(v.clamp(0.0, 1.0)),
                );
            }
        }
    }

    /// Where each divider stands now, for a screen reader
    /// (PaneDivider.accessibilityValue).
    fn stood(&self) {
        let shares = self.shares();
        for (index, line) in self.dividers.borrow().iter().enumerate() {
            line.update_property(&[gtk::accessible::Property::ValueNow(
                (current_share(&shares, index) * 100.0).round(),
            )]);
        }
    }

    /// Each page's share, as it is drawn now.
    fn shares(&self) -> Vec<f64> {
        let count = self.tabs.borrow().len();
        if let Some(live) = self.live.borrow().clone()
            && live.len() == count
        {
            return live;
        }
        if let Some(sizes) = self.split.borrow().as_ref().map(|s| s.sizes.clone())
            && sizes.len() == count
        {
            return sizes;
        }
        crate::session::even(count)
    }

    fn immersed_index(&self) -> Option<usize> {
        let id = self.immersed.borrow().clone()?;
        self.tabs.borrow().iter().position(|t| t.id == id)
    }

    /// The pane the keys are in, while two or more stand side by side:
    /// the field goes over it, fitted to it (SplitView's
    /// `Omnibox(…, fitted: true)` in the focused pane).
    pub fn focused_slot(&self) -> Option<gtk::Widget> {
        if !self.paired() || !self.root.is_mapped() {
            return None;
        }
        let i = self.focused_index()?;
        self.slots.borrow().get(i).map(|s| s.clone().upcast())
    }

    fn focused_index(&self) -> Option<usize> {
        let id = self.focused.borrow().clone()?;
        self.tabs.borrow().iter().position(|t| t.id == id)
    }

    /// Two or more pages side by side, with room enough for all.
    fn paired(&self) -> bool {
        let count = self.tabs.borrow().len();
        count >= 2 && self.immersed.borrow().is_none() && fits(self.root.width() as f64, count)
    }

    /// Where every child goes this pass (PaneStage.layout).
    fn plan(&self, width: f64, height: f64) -> Vec<(gtk::Widget, (i32, i32, i32, i32))> {
        let tabs = self.tabs.borrow().clone();
        let slots = self.slots.borrow().clone();
        let lines = self.dividers.borrow().clone();
        let count = tabs.len();
        let immersed = self.immersed_index();
        let focused = self.focused_index();
        let mut out = vec![];
        let mut frames: Vec<(i32, i32, i32, i32)> = vec![(0, 0, 0, 0); count];
        let paired = count >= 2 && immersed.is_none() && fits(width, count);
        let mut used: Vec<bool> = vec![false; lines.len()];
        if paired {
            let widths = widths(room(width, count), &self.shares());
            let mut x = 0.0;
            for index in 0..count {
                let w = widths.get(index).copied().unwrap_or(0.0);
                frames[index] = (x as i32, 0, w as i32, height as i32);
                x += w;
                if index + 1 < count
                    && let Some(line) = lines.get(index)
                {
                    out.push((line.clone(), (x as i32, 0, GUTTER as i32, height as i32)));
                    used[index] = true;
                    x += GUTTER;
                }
            }
        } else {
            for (index, frame) in frames.iter_mut().enumerate() {
                if shown(index, count, width, immersed, focused) {
                    *frame = (0, 0, width as i32, height as i32);
                }
            }
        }
        for (index, slot) in slots.iter().enumerate() {
            let frame = frames.get(index).copied().unwrap_or((0, 0, 0, 0));
            let visible =
                index < count && shown(index, count, width, immersed, focused) && frame.2 > 0;
            if slot.get_visible() != visible {
                slot.set_visible(visible);
            }
            if visible {
                out.push((slot.clone().upcast(), frame));
            }
        }
        for (index, line) in lines.iter().enumerate() {
            let on = used.get(index).copied().unwrap_or(false);
            if line.get_visible() != on {
                line.set_visible(on);
            }
        }
        // Where each page is, each time that changes — never while a
        // divider is held.
        let mut now: Vec<(String, (i32, i32, i32, i32))> = vec![];
        for (index, tab) in tabs.iter().enumerate() {
            if shown(index, count, width, immersed, focused) {
                now.push((tab.id.clone(), frames[index]));
            }
        }
        if self.live.borrow().is_none() && *self.told.borrow() != now {
            *self.told.borrow_mut() = now;
        }
        out
    }

    /// Where each page on screen is, from the stage's top left
    /// (PaneStage.onFrames). What hangs over a page asks this for the pane
    /// to hang over: Part 2's find bar wants it.
    pub fn frames(&self) -> Vec<(String, (i32, i32, i32, i32))> {
        self.told.borrow().clone()
    }

    /// The page the pointer is over, with two or more up.
    fn page_at(&self, x: f64, y: f64) -> Option<String> {
        if !self.paired() {
            return None;
        }
        let tabs = self.tabs.borrow().clone();
        for (id, (fx, fy, fw, fh)) in self.told.borrow().iter() {
            if x >= *fx as f64
                && x < (*fx + *fw) as f64
                && y >= *fy as f64
                && y < (*fy + *fh) as f64
            {
                return tabs.iter().find(|t| &t.id == id).map(|t| t.id.clone());
            }
        }
        None
    }

    fn hover(&self, id: Option<String>) {
        if *self.hovered.borrow() == id {
            return;
        }
        *self.hovered.borrow_mut() = id;
        self.whose();
    }

    /// Whose page the other one is, said on the page itself (SplitView's
    /// `whose`): under the pointer, or all the time while the tabs are
    /// folded away and nothing else on screen says so. Never on the page
    /// with the keys, never on a blank one.
    fn whose(&self) {
        let tabs = self.tabs.borrow().clone();
        let slots = self.slots.borrow().clone();
        let paired = self.paired();
        let folded = crate::store::settings().bool(crate::fold::KEY);
        let hovered = self.hovered.borrow().clone();
        let focused = self.focused.borrow().clone();
        for (index, slot) in slots.iter().enumerate() {
            let label = said(slot);
            let Some(tab) = tabs.get(index) else {
                label.set_visible(false);
                continue;
            };
            let over = hovered.as_deref() == Some(tab.id.as_str());
            let host = tab.address().and_then(|a| crate::curtain::host(Some(&a)));
            let show = says_whose(
                paired,
                focused.as_deref() == Some(tab.id.as_str()),
                over,
                folded,
                tab.is_blank(),
                host.is_some(),
            );
            if let Some(host) = host.filter(|_| show) {
                label.set_text(host.strip_prefix("www.").unwrap_or(&host));
            }
            // In and out by its opacity, on quick (SplitView's `whose`,
            // `.transition(.opacity)` under `.animation(Motion.quick, value: hovered)`).
            crate::motion_run::fade_visible(&label, show, crate::design::motion::quick_curve());
        }
    }

    /// The page under the pointer, with two up (PaneStage.onHover). Read
    /// on the stage by `whose`; it is public for the row, which lights the
    /// half of a split under the pointer (split_tab_item.rs keeps its own
    /// while the pointer is in the row).
    pub fn hovered(&self) -> Option<String> {
        self.hovered.borrow().clone()
    }

    // MARK: - a divider, held

    fn divider_began(&self, index: usize) {
        let count = self.tabs.borrow().len();
        if index + 1 >= count {
            return;
        }
        let room = room(self.root.width() as f64, count);
        // Of three or four, as drawn, so the pages don't jump when the hand
        // first moves; of two, as kept, as it always was.
        let live = if count > 2 && room > 0.0 {
            widths(room, &self.shares())
                .iter()
                .map(|w| w / room)
                .collect()
        } else {
            self.shares()
        };
        let pair: f64 = live[index] + live[index + 1];
        self.snapped.set((live[index] - pair / 2.0).abs() < 0.0001);
        *self.live.borrow_mut() = Some(live);
        self.live_index.set(index);
    }

    fn divider_moved(&self, x: f64) {
        if std::env::var("SEARCH_TRACE").is_ok() {
            eprintln!("[panes] moved {x:.0} live={:?}", self.live.borrow());
        }
        let Some(shares) = self.live.borrow().clone() else {
            return;
        };
        let index = self.live_index.get();
        let room = room(self.root.width() as f64, self.tabs.borrow().len());
        let Some((shares, snapped)) = moved(&shares, index, x, room, self.snapped.get()) else {
            return;
        };
        self.snapped.set(snapped);
        *self.live.borrow_mut() = Some(shares);
        // Laid out now, not on the next pass: the pages are to keep up with
        // the hand.
        self.root.queue_allocate();
    }

    fn divider_ended(&self) {
        if std::env::var("SEARCH_TRACE").is_ok() {
            eprintln!("[panes] ended live={:?}", self.live.borrow());
        }
        let Some(shares) = self.live.borrow_mut().take() else {
            return;
        };
        let id = self.split.borrow().as_ref().map(|s| s.id.clone());
        self.root.queue_allocate();
        if let Some(id) = id {
            self.browser.set_split_sizes(&id, &shares);
        }
        self.stood();
    }

    /// Double-clicked, or asked for: the two pages either side of divider
    /// `index` made even, or the line between them a step either way.
    fn share_set(&self, fraction: f64, index: usize) {
        let Some(id) = self.split.borrow().as_ref().map(|s| s.id.clone()) else {
            return;
        };
        if index + 1 >= self.tabs.borrow().len() {
            return;
        }
        if let Some(shares) = set_share(&self.shares(), fraction, index) {
            self.browser.set_split_sizes(&id, &shares);
            self.stood();
            self.root.queue_allocate();
        }
    }

    /// Between two pages: a narrow gutter, with a small pill in its middle
    /// (Grip) — faint at rest, longer and darker under the pointer and
    /// while held. As cards, the gap is what parts the pages; edge to edge,
    /// a hairline down the gutter does. Dragged, the pages follow it;
    /// double-clicked, they are made even. It never takes the keys: the
    /// page keeps them.
    ///
    /// Upstream's divider is a view with its own mouse handlers. Here the
    /// gutter is drawn by a child of the stage but the hand is read on the
    /// stage itself: a press on a seven-point child between two WebKit
    /// pages never reached it (GTK sends the press to the page the pointer
    /// was last over), so the stage watches for a press in a gutter, as it
    /// watches for a click on a page.
    fn divider(&self, index: usize) -> gtk::Widget {
        // PaneDivider's VoiceOver: a splitter, named, whose value is where
        // it stands in hundredths. Upstream also takes increment and
        // decrement from VoiceOver (±0.05); GTK has no setter on a
        // widget's accessible value, so a reader can say where the line is
        // but not move it — the pointer and the menu's Even Out do.
        let line = gtk::DrawingArea::builder()
            .accessible_role(gtk::AccessibleRole::Separator)
            .build();
        line.update_property(&[
            gtk::accessible::Property::Label("Divider between the pages"),
            gtk::accessible::Property::ValueMin(0.0),
            gtk::accessible::Property::ValueMax(100.0),
            gtk::accessible::Property::ValueNow(
                (current_share(&self.shares(), index) * 100.0).round(),
            ),
        ]);
        line.add_css_class("pane-divider");
        line.set_size_request(GUTTER as i32, -1);
        line.set_cursor_from_name(Some("col-resize"));
        line.set_can_target(false);
        let lit = Rc::new(Cell::new(false));
        let l = lit.clone();
        line.set_draw_func(move |_, cr, w, h| {
            let dark = crate::style::dark();
            let hairline = crate::design::palette::HAIRLINE.get(dark);
            let grip = if l.get() {
                crate::design::palette::MUTED.get(dark)
            } else {
                crate::design::palette::FAINT.get(dark)
            };
            cr.set_source_rgba(hairline.0, hairline.1, hairline.2, hairline.3);
            cr.rectangle((w as f64 - 1.0) / 2.0, 0.0, 1.0, h as f64);
            let _ = cr.fill();
            let length = (h as f64).min(if l.get() { grip::LIT } else { grip::REST });
            cr.set_source_rgba(grip.0, grip.1, grip.2, grip.3);
            let (x, y) = ((w as f64 - grip::WIDTH) / 2.0, (h as f64 - length) / 2.0);
            rounded(cr, x, y, grip::WIDTH, length, grip::WIDTH / 2.0);
            let _ = cr.fill();
        });
        unsafe { line.set_data("lit", lit) };
        line.upcast()
    }

    /// What can be done with the pair, from the page area itself, where
    /// the tabs may be folded away (PaneDivider.menu).
    fn divider_menu(&self, x: f64, y: f64) {
        let model = gtk::gio::Menu::new();
        let all = if self.tabs.borrow().len() > 2 {
            "Close All"
        } else {
            "Close Both"
        };
        let rest = gtk::gio::Menu::new();
        for (title, action) in [
            ("Swap Pages", Action::Swap),
            ("Even Out", Action::Even),
            ("Separate", Action::Separate),
            (all, Action::CloseBoth),
        ] {
            // A line under Even Out, as upstream's separator.
            let into = if matches!(action, Action::Swap | Action::Even) {
                &model
            } else {
                &rest
            };
            into.append(Some(title), Some(action.action()));
        }
        model.append_section(None, &rest);
        let pop = gtk::PopoverMenu::from_model(Some(&model));
        pop.set_parent(&self.root);
        pop.set_has_arrow(false);
        pop.set_pointing_to(Some(&gtk::gdk::Rectangle::new(x as i32, y as i32, 1, 1)));
        pop.connect_closed(|p| {
            let p = p.clone();
            glib::idle_add_local_once(move || p.unparent());
        });
        pop.popup();
    }

    /// Which gutter the pointer is in, if any: the divider after that page.
    fn gutter_at(&self, x: f64, y: f64) -> Option<usize> {
        if !self.paired() {
            return None;
        }
        for (index, line) in self.dividers.borrow().iter().enumerate() {
            if !line.get_visible() {
                continue;
            }
            // A little either side of the seven points, as the pointer's
            // resize cursor covers (upstream's cursor rect is the gutter,
            // and GTK reports a press a point or two off the hot spot).
            // `allocation()` is deprecated since GTK 4.12: ask the widget
            // where it came out, in the stage's own coordinates.
            let Some(a) = line.compute_bounds(&self.root) else {
                continue;
            };
            if x >= a.x() as f64 - REACH
                && x < (a.x() + a.width()) as f64 + REACH
                && y >= a.y() as f64
                && y < (a.y() + a.height()) as f64
            {
                return Some(index);
            }
        }
        None
    }

    /// The pill under the pointer or held: longer and darker.
    fn light(&self, index: Option<usize>) {
        for (at, line) in self.dividers.borrow().iter().enumerate() {
            let lit = unsafe { line.data::<Rc<Cell<bool>>>("lit") };
            let Some(lit) = lit else { continue };
            let lit = unsafe { lit.as_ref() };
            let on = index == Some(at);
            if lit.get() != on {
                lit.set(on);
                line.queue_draw();
            }
        }
    }
}

/// alert(), confirm() or prompt() from a page of the pair, over that page
/// only: the page dims, the other one goes on working. Named for the site
/// that asks, and plain, so nothing on it passes for Search's. It takes no
/// keys by itself: a prompt's field gets them when it is clicked. For its
/// first half second it takes no click, so one already on its way can't
/// land on OK (PaneQuestionCard).
fn question_card(
    browser: &BrowserRef,
    tab: &TabRef,
    q: &Rc<crate::pane_question::PaneQuestion>,
    width: f64,
) -> gtk::Widget {
    let layer = gtk::Overlay::new();
    layer.add_css_class("pane-question-layer");
    layer.set_hexpand(true);
    layer.set_vexpand(true);
    // The page under it, out of reach until it is answered.
    let dim = gtk::Box::new(gtk::Orientation::Vertical, 0);
    dim.add_css_class("pane-question-dim");
    dim.set_hexpand(true);
    dim.set_vexpand(true);
    layer.set_child(Some(&dim));
    let focus = {
        let (browser, id) = (browser.clone(), tab.id.clone());
        move || browser.focus_pane(&id)
    };
    let click = gtk::GestureClick::new();
    {
        let focus = focus.clone();
        click.connect_released(move |_, _, _, _| focus());
    }
    dim.add_controller(click);

    let card = gtk::Box::new(gtk::Orientation::Vertical, 10);
    card.add_css_class("pane-question");
    card.set_halign(gtk::Align::Center);
    card.set_valign(gtk::Align::Start);
    card.set_margin_top(56);
    card.set_size_request((380.0_f64).min((width - 32.0).max(0.0)) as i32, -1);
    let click = gtk::GestureClick::new();
    click.set_propagation_phase(gtk::PropagationPhase::Capture);
    click.connect_pressed(move |_, _, _, _| focus());
    card.add_controller(click);

    let host = gtk::Label::new(Some(q.heading()));
    host.add_css_class("pane-question-host");
    host.set_xalign(0.0);
    host.set_ellipsize(gtk::pango::EllipsizeMode::Middle);
    card.append(&host);
    let said = gtk::Label::new(Some(&q.message));
    said.add_css_class("pane-question-said");
    said.set_xalign(0.0);
    said.set_wrap(true);
    said.set_wrap_mode(gtk::pango::WrapMode::WordChar);
    said.set_selectable(true);
    let scroll = gtk::ScrolledWindow::new();
    scroll.set_hscrollbar_policy(gtk::PolicyType::Never);
    scroll.set_propagate_natural_height(true);
    scroll.set_max_content_height(200);
    scroll.set_child(Some(&said));
    card.append(&scroll);

    let entry = q.prompting().then(|| {
        let e = gtk::Entry::new();
        if let crate::pane_question::Kind::Prompt(given) = &q.kind {
            e.set_text(given);
        }
        card.append(&e);
        e
    });
    let answer = {
        let (browser, id, entry) = (browser.clone(), q.id, entry.clone());
        move |ok: bool| browser.answer(id, ok, entry.as_ref().map(|e| e.text().to_string()))
    };
    let ready = Rc::new(Cell::new(false));
    if let Some(e) = &entry {
        let (answer, ready) = (answer.clone(), ready.clone());
        e.connect_activate(move |_| {
            if ready.get() {
                answer(true)
            }
        });
    }
    let row = gtk::Box::new(gtk::Orientation::Horizontal, 8);
    row.set_halign(gtk::Align::End);
    row.set_margin_top(2);
    let mut buttons = vec![];
    if q.kind != crate::pane_question::Kind::Alert {
        let b = gtk::Button::with_label("Cancel");
        b.add_css_class("ask-cancel");
        let answer = answer.clone();
        b.connect_clicked(move |_| answer(false));
        row.append(&b);
        buttons.push(b);
    }
    let ok = gtk::Button::with_label("OK");
    ok.add_css_class("ask-ok");
    ok.connect_clicked(move |_| answer(true));
    row.append(&ok);
    buttons.push(ok);
    for b in &buttons {
        b.set_has_frame(false);
        b.set_sensitive(false);
        b.set_opacity(0.5);
        b.set_focus_on_click(false);
    }
    card.append(&row);
    gtk::glib::timeout_add_local_once(q.wait(), move || {
        ready.set(true);
        for b in &buttons {
            b.set_sensitive(true);
            b.set_opacity(1.0);
        }
    });
    layer.add_overlay(&card);
    layer.upcast()
}

/// A slot's layers: the overlay that holds its page and what goes over it.
fn layers(slot: &gtk::Box) -> gtk::Overlay {
    slot.first_child()
        .and_then(|c| c.downcast::<gtk::Overlay>().ok())
        .expect("a slot is made with its layers")
}

/// The capsule over a page saying whose it is (SplitView's `whose`).
fn said(slot: &gtk::Box) -> gtk::Label {
    let over = layers(slot);
    let mut c = over.first_child();
    while let Some(w) = c {
        if let Ok(l) = w.clone().downcast::<gtk::Label>()
            && l.has_css_class("pane-whose")
        {
            return l;
        }
        c = w.next_sibling();
    }
    unreachable!("a slot is made with its capsule")
}

/// Two slots' pages are the same page.
fn same_widget(a: Option<&gtk::Widget>, b: Option<&gtk::Widget>) -> bool {
    match (a, b) {
        (Some(a), Some(b)) => a == b,
        (None, None) => true,
        _ => false,
    }
}

fn rounded(cr: &gtk::cairo::Context, x: f64, y: f64, w: f64, h: f64, r: f64) {
    use std::f64::consts::PI;
    cr.new_sub_path();
    cr.arc(x + w - r, y + r, r, -PI / 2.0, 0.0);
    cr.arc(x + w - r, y + h - r, r, 0.0, PI / 2.0);
    cr.arc(x + r, y + h - r, r, PI / 2.0, PI);
    cr.arc(x + r, y + r, r, PI, 1.5 * PI);
    cr.close_path();
}

impl PaneLayout {
    fn imp_plan(&self, plan: layout::Plan) {
        use gtk::subclass::prelude::ObjectSubclassIsExt;
        *self.imp().plan.borrow_mut() = Some(plan);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    /// SplitView's PaneLayers: the host capsule over the other page.
    #[test]
    fn the_other_page_says_whose_it_is_under_the_pointer_or_folded() {
        // The page with the keys never says it; the one beside it does,
        // under the pointer.
        assert!(!super::says_whose(true, true, true, false, false, true));
        assert!(super::says_whose(true, false, true, false, false, true));
        // Folded away, it says it all the time — nothing else on screen does.
        assert!(super::says_whose(true, false, false, true, false, true));
        assert!(!super::says_whose(true, false, false, false, false, true));
        // Never alone on the stage, never on a blank page, never without a site.
        assert!(!super::says_whose(false, false, true, true, false, true));
        assert!(!super::says_whose(true, false, true, true, true, true));
        assert!(!super::says_whose(true, false, true, true, false, false));
    }

    #[test]
    fn two_pages_need_the_room_for_both_and_the_gutter() {
        assert!(fits(2.0 * NARROWEST + GUTTER, 2));
        assert!(!fits(2.0 * NARROWEST + GUTTER - 1.0, 2));
        assert!(!fits(3.0 * NARROWEST, 3));
        assert!(fits(3.0 * NARROWEST + 2.0 * GUTTER, 3));
        // One page: asked of a stage too narrow even for one, it says no —
        // upstream asks it only of two or more (see `paired` and `shown`).
        assert!(!fits(10.0, 1));
        assert!(fits(NARROWEST, 1));
    }

    #[test]
    fn a_page_short_of_the_narrowest_takes_from_the_others_in_proportion() {
        // Of two: the first page's share clamped.
        let w = widths(1000.0, &[0.9, 0.1]);
        assert_eq!(w, vec![750.0, 250.0]);
        assert_eq!(widths(1000.0, &[0.5, 0.5]), vec![500.0, 500.0]);
        // Of three: the short page raised, the others giving in proportion
        // to what they have over the least.
        let w = widths(1000.0, &[0.6, 0.3, 0.1]);
        assert!((w.iter().sum::<f64>() - 1000.0).abs() < 0.001, "{w:?}");
        assert!(w.iter().all(|x| *x >= NARROWEST - 0.001), "{w:?}");
        assert!(w[0] > w[1] && w[1] > w[2], "{w:?}");
        // Too little room for three: the short pages are raised to the
        // narrowest and the one with room over gives all of it, even below
        // the narrowest itself — what the stage does before `fits` takes
        // the other pages off.
        assert_eq!(widths(600.0, &[0.5, 0.3, 0.2]), vec![100.0, 250.0, 250.0]);
        // Nothing over the narrowest anywhere: even shares.
        assert_eq!(widths(600.0, &[1.0 / 3.0; 3]), vec![200.0, 200.0, 200.0]);
    }

    #[test]
    fn the_divider_settles_on_even_and_lets_go_further_out() {
        let room = 1000.0;
        // From even, a small move stays snapped.
        let (shares, snapped) =
            moved(&[0.4, 0.6], 0, 500.0 + GUTTER / 2.0, room, false).expect("moved");
        assert!(snapped);
        assert!((shares[0] - 0.5).abs() < 0.0001, "{shares:?}");
        // Snapped, a move inside UNSNAP keeps it even — and so moves
        // nothing at all.
        assert_eq!(
            moved(&[0.5, 0.5], 0, 500.0 + GUTTER / 2.0 + 18.0, room, true),
            None
        );
        // Past it, the divider lets go and follows the hand.
        let (shares, snapped) =
            moved(&[0.5, 0.5], 0, 500.0 + GUTTER / 2.0 + 30.0, room, true).expect("moved");
        assert!(!snapped);
        assert!((shares[0] - 0.53).abs() < 0.0001, "{shares:?}");
        // Neither page is let under the narrowest.
        let (shares, _) = moved(&[0.5, 0.5], 0, 10.0, room, false).expect("moved");
        assert!((shares[0] - 0.25).abs() < 0.0001, "{shares:?}");
        assert!((shares[0] + shares[1] - 1.0).abs() < 0.0001);
    }

    #[test]
    fn the_middle_divider_moves_only_its_own_two_pages() {
        let shares = [1.0 / 3.0; 3];
        let room = room(1200.0, 3);
        let x = shares[0] * room + GUTTER + 0.6 * (shares[1] + shares[2]) * room + GUTTER / 2.0;
        let (now, _) = moved(&shares, 1, x, room, false).expect("moved");
        assert!((now[0] - shares[0]).abs() < 0.0001, "the first stays");
        assert!((now.iter().sum::<f64>() - 1.0).abs() < 0.0001);
        assert!(now[1] > now[2]);
    }

    #[test]
    fn a_line_set_by_hand_keeps_every_page_above_its_least_share() {
        // Of two, the whole stage.
        let two = set_share(&[0.5, 0.5], 0.3, 0).expect("set");
        assert!((two[0] - 0.3).abs() < 0.0001 && (two[1] - 0.7).abs() < 0.0001);
        let far = set_share(&[0.5, 0.5], 0.95, 0).expect("set");
        assert!((far[0] - 0.8).abs() < 0.0001 && (far[1] - 0.2).abs() < 0.0001);
        // Of three, the two either side of the line.
        let now = set_share(&[1.0 / 3.0, 1.0 / 3.0, 1.0 / 3.0], 0.5, 1).expect("set");
        assert!((now[0] - 1.0 / 3.0).abs() < 0.0001, "{now:?}");
        assert!((now.iter().sum::<f64>() - 1.0).abs() < 0.0001);
        // Past the last divider there is nothing to set.
        assert_eq!(set_share(&[0.5, 0.5], 0.5, 1), None);
    }

    #[test]
    fn a_divider_stands_where_the_pages_before_it_end() {
        assert!((current_share(&[0.25, 0.25, 0.5], 0) - 0.25).abs() < 0.0001);
        assert!((current_share(&[0.25, 0.25, 0.5], 1) - 0.5).abs() < 0.0001);
        assert!((even_share(&[0.25, 0.25, 0.5], 1) - 0.625).abs() < 0.0001);
        assert!((even_share(&[0.3, 0.7], 0) - 0.5).abs() < 0.0001);
    }

    #[test]
    fn too_narrow_for_both_the_stage_shows_the_page_the_keys_are_on() {
        // Room for both: both are shown.
        assert!(shown(0, 2, 1000.0, None, Some(1)));
        assert!(shown(1, 2, 1000.0, None, Some(1)));
        // Too narrow: the focused page alone, and the pair stays a pair.
        assert!(!shown(0, 2, 400.0, None, Some(1)));
        assert!(shown(1, 2, 400.0, None, Some(1)));
        // None focused: the first page.
        assert!(shown(0, 2, 400.0, None, None));
        // A page in full screen has the stage to itself.
        assert!(!shown(0, 2, 1000.0, Some(1), Some(0)));
        assert!(shown(1, 2, 1000.0, Some(1), Some(0)));
        // One page is always shown.
        assert!(shown(0, 1, 10.0, None, None));
    }
}
