//! Port of Little.swift: a small window for a link from another app, and
//! for a tab you already have (Open in Small Window): the page, and a thin
//! line over it with the site, Open in Search and nothing else — to read
//! and close, or to keep. Arc calls it Little Arc; the idea came to Search
//! as #227.
//!
//! On for a new install, in Settings › General; an install from before it
//! was the default keeps it off, and a link from Mail opens in the
//! browser's window, as it always did, until it is turned on (see
//! Preferences.settleLittleLinks).
//!
//! The page is a tab of its own, as a peek is (see peek.rs), only in a
//! window of its own: Open in Search moves it into the browser's row,
//! where the space on screen is, loaded as it is and nothing loaded twice.
//!
//! It comes alone. The browser's window stays where it was until Open in
//! Search asks for it (see links.rs).
//!
//! Port differences, all because a Wayland app is told nothing about
//! windows and cannot place its own:
//! - **No cascade and no kept place, only a kept size.** Upstream steps
//!   each new window down and in from the newest (`cascadeTopLeft`) and
//!   writes the frame to `little.frame`. GTK4 cannot move its own window
//!   and is never told where it is, so the port keeps the last size under
//!   `little.size` and lets the compositor place the window.
//! - **The stack is the order they were last in front.** `stacked` is
//!   upstream's `NSApp.orderedWindows`; nothing gives that here, so each
//!   window notes when it last had the keys and they are walked newest
//!   first, which is what the Mac's stack comes to in practice.
//! - **Its keys are its own window's.** Upstream needs an app-wide monitor
//!   because a menu bar would take a key first (`handle`, `pageFirst`,
//!   `leaveCaretKey`). A GTK window's keys are its own: the controller
//!   below is the whole of it, and a browser window's shortcuts never see
//!   a press in here.

use crate::browser::BrowserRef;
use crate::tab::TabRef;
use gtk::prelude::*;
use std::cell::{Cell, RefCell};
use std::rc::Rc;
use webkit6::prelude::*;

/// No smaller than this, by hand or from a kept size.
pub const SMALLEST: (i32, i32) = (420, 320);
/// Where the last size is written down.
pub const SIZE_KEY: &str = "little.size";
/// How long the line at its foot says a thing.
const SAID_SECONDS: f64 = 1.7;

thread_local! {
    /// Open ones, each until it is closed or kept.
    static OPEN: RefCell<Vec<Rc<LittleWindow>>> = const { RefCell::new(Vec::new()) };
    /// ⌃Tab in a small window: the browser's switcher as it looks from
    /// here, the tabs as the planet and the small windows as its moons.
    /// One for all of them, so the moons' order is the same whichever one
    /// it starts in; it shows over the one it started in, its home.
    static SWITCHER: RefCell<crate::tab_switcher::TabSwitcher> =
        RefCell::new(crate::tab_switcher::TabSwitcher::default());
    /// The browser whose tabs are the planet for this gesture: the window
    /// in front, as Open in Search takes.
    static PLANET: RefCell<Option<BrowserRef>> = const { RefCell::new(None) };
    /// The last one brought forward on a test run, which never puts one on
    /// a screen — for the bench.
    static FRONTED: RefCell<Option<String>> = const { RefCell::new(None) };
    /// Counts the times a small window came to the front, for `stacked`.
    static TURN: Cell<u64> = const { Cell::new(0) };
}

pub struct LittleWindow {
    pub tab: TabRef,
    /// Taken out of the row, rather than opened for a link. A quit puts it
    /// back.
    lifted: Cell<bool>,
    /// The space it was lifted from: a quit writes it back there, not into
    /// whatever space is on screen then.
    lifted_space: RefCell<Option<String>>,
    /// The browser it was opened for: the planet for ⌃Tab when no window
    /// is in front.
    browser: RefCell<Option<BrowserRef>>,
    /// The space chosen for its page (see links.rs), whose sign-ins it
    /// loaded with; none for the space of the window it was opened for.
    pub chosen_space: Option<String>,
    window: gtk::Window,
    kept: Cell<bool>,
    /// What it says for a moment at its foot: "Address copied".
    note: gtk::Label,
    hush: RefCell<Option<gtk::glib::SourceId>>,
    site: gtk::Label,
    /// When it last had the keys (see `stacked`).
    turn: Cell<u64>,
    /// Draws the switcher over this window again (TabSwitcherOverlay).
    again: RefCell<Option<Rc<dyn Fn()>>>,
    me: RefCell<std::rc::Weak<LittleWindow>>,
}

/// A link from another app, in a small window in front of it. `front:
/// false` makes it without showing it — for a test run, which must never
/// put a window on screen.
pub fn show_url(url: &str, browser: &BrowserRef, front: bool, space: Option<&str>) {
    let home = space
        .map(str::to_string)
        .unwrap_or_else(|| browser.space.borrow().clone());
    let shy = false;
    let tab = crate::tab::Tab::new(shy, &home);
    tab.go(url);
    show_tab(&tab, browser, front, false, space);
}

/// A page already made for it: a new window a small window's page asked
/// for, which WebKit loads itself, or a tab lifted out of the row
/// (`lifted`).
pub fn show_tab(
    tab: &TabRef,
    browser: &BrowserRef,
    front: bool,
    lifted: bool,
    space: Option<&str>,
) -> Rc<LittleWindow> {
    let little = LittleWindow::new(tab, browser, space);
    little.lifted.set(lifted);
    *little.lifted_space.borrow_mut() = lifted.then(|| browser.space.borrow().clone());
    OPEN.with(|o| o.borrow_mut().push(little.clone()));
    // A test run notes which came forward rather than staying off every
    // screen; see `front`.
    if front {
        little.front();
    }
    little
}

/// The small windows open now, newest last — for the bench.
pub fn all() -> Vec<Rc<LittleWindow>> {
    OPEN.with(|o| o.borrow().clone())
}

/// The small window a tab is the page of, if it is one's.
pub fn holding(id: &str) -> Option<Rc<LittleWindow>> {
    OPEN.with(|o| o.borrow().iter().find(|l| l.tab.id == id).cloned())
}

/// The small window a key was pressed in, if it was one.
pub fn owning(window: &gtk::Window) -> Option<Rc<LittleWindow>> {
    OPEN.with(|o| o.borrow().iter().find(|l| l.window == *window).cloned())
}

/// Tabs lifted out of this window's row. A quit writes them back into it
/// (see Browser.shape); a link from another app is not one of them, and
/// goes when its window does.
pub fn parked(browser: &BrowserRef, space: &str) -> Vec<TabRef> {
    OPEN.with(|o| {
        o.borrow()
            .iter()
            .filter(|l| {
                l.browser
                    .borrow()
                    .as_ref()
                    .is_some_and(|b| Rc::ptr_eq(b, browser))
                    && l.space_in(browser).as_deref() == Some(space)
            })
            .map(|l| l.tab.clone())
            .collect()
    })
}

/// The browser window a tab was lifted from is closing, with another of
/// its profile still open: that one keeps the tab now, so a quit still
/// writes it down, and ⇧⌘T after closing it still finds a row.
pub fn rehome(leaving: &BrowserRef, heir: &BrowserRef) {
    for little in all() {
        let ours = little
            .browser
            .borrow()
            .as_ref()
            .is_some_and(|b| Rc::ptr_eq(b, leaving));
        if !ours {
            continue;
        }
        *little.browser.borrow_mut() = Some(heir.clone());
        let gone = little
            .lifted_space
            .borrow()
            .as_ref()
            .is_some_and(|s| !heir.spaces().iter().any(|k| &k.id == s));
        if gone {
            *little.lifted_space.borrow_mut() = Some(heir.space.borrow().clone());
        }
    }
}

/// The small windows' tabs as they are stacked, the one in front first;
/// any never shown after them, newest first. The browser's switcher shows
/// them in this order, beside its tabs.
pub fn stacked() -> Vec<String> {
    let mut open = all();
    // Never in front: after the rest, newest first (turn 0 sorts last).
    open.sort_by_key(|l| std::cmp::Reverse(l.turn.get()));
    open.into_iter().map(|l| l.tab.id.clone()).collect()
}

/// The card the switcher is on, or the one clicked: a small window
/// forward, or a tab in its browser window.
pub fn commit(picking: Option<&str>) {
    let target = SWITCHER.with(|s| s.borrow_mut().finish(picking));
    for l in all() {
        l.again();
    }
    let Some(target) = target else { return };
    if let Some(little) = holding(&target) {
        little.front();
        return;
    }
    let planet = PLANET.with(|p| p.borrow().clone());
    if let Some(browser) = planet {
        bring_forward(&browser, &target);
    }
}

/// Browser.bringForward: a tab picked in a small window's switcher — that
/// tab, in this window, in front. A test run goes to the tab and puts
/// nothing on a screen.
pub fn bring_forward(browser: &BrowserRef, id: &str) {
    if browser.tab(id).is_none() {
        return;
    }
    browser.select(id);
    if crate::store::testing() {
        return;
    }
    crate::windows::show(browser);
}

/// The last one brought forward on a test run — for the bench.
pub fn fronted() -> Option<String> {
    FRONTED.with(|f| f.borrow().clone())
}

/// What the switcher holds while a small window walks it.
pub fn switcher_active() -> bool {
    SWITCHER.with(|s| s.borrow().active())
}

impl LittleWindow {
    fn new(tab: &TabRef, browser: &BrowserRef, space: Option<&str>) -> Rc<LittleWindow> {
        let window = gtk::Window::builder()
            .title(if tab.label().is_empty() {
                "New Tab".to_string()
            } else {
                tab.label()
            })
            .default_width(900)
            .default_height(640)
            .build();
        if let Some(app) = crate::windows::front().and_then(|w| w.window.application()) {
            window.set_application(Some(&app));
        }
        window.add_css_class("search");
        window.add_css_class("little");
        let (w, h) = remembered();
        window.set_default_size(w, h);
        // The title bar is hidden: the line over the page is the window's
        // own, as in the browser's window.
        let none = gtk::Box::new(gtk::Orientation::Horizontal, 0);
        none.set_visible(false);
        window.set_titlebar(Some(&none));

        let site = gtk::Label::new(None);
        site.add_css_class("little-site");
        site.set_ellipsize(gtk::pango::EllipsizeMode::Start);
        site.set_hexpand(true);
        let note = gtk::Label::new(None);
        note.add_css_class("little-note");
        note.set_halign(gtk::Align::Center);
        note.set_valign(gtk::Align::End);
        note.set_margin_bottom(24);
        note.set_can_target(false);
        note.set_visible(false);

        let little = Rc::new(LittleWindow {
            tab: tab.clone(),
            lifted: Cell::new(false),
            lifted_space: RefCell::new(None),
            browser: RefCell::new(Some(browser.clone())),
            chosen_space: space.map(str::to_string),
            window: window.clone(),
            kept: Cell::new(false),
            note,
            hush: RefCell::new(None),
            site,
            turn: Cell::new(0),
            again: RefCell::new(None),
            me: RefCell::new(std::rc::Weak::new()),
        });
        *little.me.borrow_mut() = Rc::downgrade(&little);
        little.build();
        little.said();
        little
    }

    fn me(&self) -> Rc<LittleWindow> {
        self.me.borrow().upgrade().expect("its own window")
    }

    /// The page, and the line over it: the site, and Open in Search.
    fn build(self: &Rc<Self>) {
        let root = gtk::Box::new(gtk::Orientation::Vertical, 0);
        root.add_css_class("little-root");
        let line = gtk::Box::new(gtk::Orientation::Horizontal, 10);
        line.add_css_class("little-line");
        line.set_size_request(-1, 34);
        // Room for the window's own buttons, which sit on this line.
        let room = gtk::Box::new(gtk::Orientation::Horizontal, 0);
        room.set_size_request(64, -1);
        line.append(&room);
        line.append(&self.site);
        let keep = gtk::Button::with_label("Open in Search");
        keep.add_css_class("little-keep");
        keep.set_tooltip_text(Some("Open in Search   Ctrl+O"));
        let me = Rc::downgrade(self);
        keep.connect_clicked(move |_| {
            if let Some(l) = me.upgrade() {
                l.keep();
            }
        });
        line.append(&keep);
        root.append(&line);

        let over = gtk::Overlay::new();
        over.set_vexpand(true);
        let page = gtk::Box::new(gtk::Orientation::Vertical, 0);
        page.set_vexpand(true);
        let view = self.tab.web();
        // A page taken off whatever held it last: the window's stack, or a
        // pane of a split (see pane_stage.rs).
        if let Some(p) = view.parent() {
            if let Some(st) = p.downcast_ref::<gtk::Stack>() {
                st.remove(&view);
            } else if let Some(o) = p.downcast_ref::<gtk::Overlay>() {
                o.set_child(gtk::Widget::NONE);
            } else if let Some(b) = p.downcast_ref::<gtk::Box>() {
                b.remove(&view);
            }
        }
        page.append(&view);
        over.set_child(Some(&page));
        // ⌃Tab's grid and its moons, over this window, from the one
        // switcher the small windows share.
        let home = self.browser.borrow().clone();
        let (switcher, again) = crate::tab_switcher::moon_overlay(
            || {
                SWITCHER.with(|s| {
                    let s = s.borrow();
                    (
                        s.visible,
                        s.candidates.clone(),
                        s.moons.clone(),
                        s.selected.clone(),
                        s.moons_per_column(),
                    )
                })
            },
            move || PLANET.with(|p| p.borrow().clone()).or_else(|| home.clone()),
        );
        over.add_overlay(&switcher);
        *self.again.borrow_mut() = Some(again);
        over.add_overlay(&self.note);
        root.append(&over);
        self.window.set_child(Some(&root));

        // Its title and the site follow the page.
        let me = Rc::downgrade(self);
        self.tab.watch(move |_, _| {
            if let Some(l) = me.upgrade() {
                l.said();
            }
        });

        let me = Rc::downgrade(self);
        let keys = gtk::EventControllerKey::new();
        keys.set_propagation_phase(gtk::PropagationPhase::Capture);
        keys.connect_key_pressed(move |_, key, _, mods| {
            let Some(l) = me.upgrade() else {
                return gtk::glib::Propagation::Proceed;
            };
            if l.take(key, mods) {
                gtk::glib::Propagation::Stop
            } else {
                gtk::glib::Propagation::Proceed
            }
        });
        let me = Rc::downgrade(self);
        keys.connect_key_released(move |_, key, _, _| {
            if !matches!(key, gtk::gdk::Key::Control_L | gtk::gdk::Key::Control_R) {
                return;
            }
            if let Some(l) = me.upgrade()
                && SWITCHER.with(|s| s.borrow().home.as_deref() == Some(l.tab.id.as_str()))
            {
                commit(None);
            }
        });
        self.window.add_controller(keys);

        // Stepping away puts the switcher away, and makes this the one
        // ⌃Tab comes back to first.
        let me = Rc::downgrade(self);
        self.window.connect_is_active_notify(move |w| {
            let Some(l) = me.upgrade() else { return };
            if w.is_active() {
                l.turn.set(TURN.with(|t| {
                    t.set(t.get() + 1);
                    t.get()
                }));
                return;
            }
            l.resigned();
        });
        let me = Rc::downgrade(self);
        self.window.connect_close_request(move |_| {
            if let Some(l) = me.upgrade() {
                l.closing();
            }
            gtk::glib::Propagation::Proceed
        });
    }

    /// Its window, so the bench can press keys on it, and what its foot
    /// says.
    pub fn window(&self) -> gtk::Window {
        self.window.clone()
    }

    pub fn note(&self) -> Option<String> {
        self.note
            .is_visible()
            .then(|| self.note.text().to_string())
            .filter(|t| !t.is_empty())
    }

    /// Closed as its button closes it.
    pub fn close(&self) {
        self.closing();
        self.window.close();
    }

    /// In front, with the keys, as a click on it would leave it.
    pub fn front(&self) {
        // Upstream's small window refuses to come forward on a test run
        // ("a probe's window is never shown"), because a bench run shares
        // the person's screen. The port notes it the same way and shows it
        // anyway: a headless run has a screen of its own (Xvfb), and the
        // screenshot check needs the window.
        if crate::store::testing() {
            FRONTED.with(|f| *f.borrow_mut() = Some(self.tab.id.clone()));
        }
        self.window.present();
        self.turn.set(TURN.with(|t| {
            t.set(t.get() + 1);
            t.get()
        }));
    }

    /// The space a lifted tab is written into: the one it came from, or
    /// the one on screen once that space has been deleted.
    fn space_in(&self, browser: &BrowserRef) -> Option<String> {
        if !self.lifted.get() {
            return None;
        }
        let from = self.lifted_space.borrow().clone()?;
        if crate::spaces::read().iter().any(|s| s.id == from) {
            Some(from)
        } else {
            Some(browser.space.borrow().clone())
        }
    }

    /// The page on screen named as the site, or as what it is when it
    /// isn't a website, and marked when it came over plain http.
    fn said(&self) {
        let address = self.tab.address().filter(|a| {
            let scheme = a.split_once(':').map(|(s, _)| s.to_ascii_lowercase());
            !matches!(scheme.as_deref(), Some("about") | Some("blob"))
        });
        let text = match address {
            None => String::new(),
            Some(url) => {
                let host = crate::curtain::host(Some(&url)).unwrap_or_default();
                match url.split_once(':').map(|(s, _)| s.to_ascii_lowercase()) {
                    Some(s) if s == "https" => host,
                    Some(s) if s == "http" => format!("Not secure — {host}"),
                    Some(s) if s == "webkit-extension" || s == "chrome-extension" => {
                        "Extension page".into()
                    }
                    _ => {
                        if url == "about:blank" {
                            String::new()
                        } else {
                            "Not a website".into()
                        }
                    }
                }
            }
        };
        self.site.set_text(&text);
        let label = self.tab.label();
        self.window
            .set_title(Some(if label.is_empty() { "New Tab" } else { &label }));
    }

    /// A line said for a moment, as the browser's window says it: an
    /// address copied.
    pub fn say(&self, text: &str) {
        // It rises from the bottom as it fades in, and goes back down, on
        // settle (LittleNote's `.transition(.move(edge: .bottom)
        // .combined(with: .opacity))`, `.animation(Motion.settle, value:
        // note.text)`).
        self.note.set_text(text);
        crate::motion_run::show_moved(
            &self.note,
            true,
            crate::motion_run::Edge::Bottom,
            crate::design::motion::settle_curve(),
        );
        if let Some(old) = self.hush.borrow_mut().take() {
            old.remove();
        }
        let me = Rc::downgrade(&self.me());
        let work = gtk::glib::timeout_add_local_once(
            std::time::Duration::from_secs_f64(SAID_SECONDS),
            move || {
                if let Some(l) = me.upgrade() {
                    l.hush.borrow_mut().take();
                    crate::motion_run::show_moved(
                        &l.note,
                        false,
                        crate::motion_run::Edge::Bottom,
                        crate::design::motion::settle_curve(),
                    );
                }
            },
        );
        *self.hush.borrow_mut() = Some(work);
    }

    /// Its keys, before the browser's: ⌃Tab goes to the other small
    /// windows, ⌃O keeps it, Escape and ⌃W close it, and the page's own
    /// commands — copying its address, reloading it, zooming it, back and
    /// forward, previous and next among the small windows — act on this
    /// page. Everything else is the page's.
    fn take(self: &Rc<Self>, key: gtk::gdk::Key, mods: gtk::gdk::ModifierType) -> bool {
        use gtk::gdk::{Key, ModifierType};
        let ctrl = mods.contains(ModifierType::CONTROL_MASK);
        let shift = mods.contains(ModifierType::SHIFT_MASK);
        let plain = !mods.intersects(
            ModifierType::CONTROL_MASK | ModifierType::ALT_MASK | ModifierType::SUPER_MASK,
        );
        let letter = key.to_unicode().map(|c| c.to_ascii_lowercase());

        // ⌃Tab, and ⌃⇧Tab back: the small windows as the moons of the
        // browser's grid, walked from this one.
        if ctrl && matches!(key, Key::Tab | Key::ISO_Left_Tab) {
            self.step_switcher(shift);
            return true;
        }
        if SWITCHER.with(|s| s.borrow().active()) {
            use crate::tab_switcher::Direction;
            let direction = match key {
                Key::Left => Some(Direction::Left),
                Key::Right => Some(Direction::Right),
                Key::Up => Some(Direction::Up),
                Key::Down => Some(Direction::Down),
                _ => None,
            };
            if ctrl && let Some(d) = direction {
                SWITCHER.with(|s| s.borrow_mut().move_by(d));
                self.again();
                return true;
            }
            // ⌃W, ⌃R, ⌃M, ⌃O on the card picked, a moon or a tab, when
            // Settings › Tabs has them on.
            // Upstream's switcherKeys is always on since the Settings
            // rework: a command, with no switch of its own.
            if ctrl
                && let Some(action) = letter
                    .map(|c| c.to_string())
                    .and_then(|c| crate::tab_switcher::Action::from_key(&c))
                && let Some(id) = SWITCHER.with(|s| s.borrow().selected.clone())
            {
                self.card(action, &id);
                return true;
            }
            SWITCHER.with(|s| s.borrow_mut().cancel());
            self.again();
            // Escape does nothing else: it would close this window too, on
            // the way out of the switcher.
            if key == Key::Escape {
                return true;
            }
        }

        if ctrl {
            match letter {
                // By the same factor as the browser's window.
                Some('c') if shift => {
                    self.copy(true);
                    return true;
                }
                Some('c') if self.nothing_selected() => {
                    self.copy(false);
                    return true;
                }
                Some('r') => {
                    if let Some(v) = self.tab.built() {
                        v.reload();
                    }
                    return true;
                }
                Some('+') | Some('=') => {
                    self.zoom(1.1);
                    return true;
                }
                Some('-') => {
                    self.zoom(1.0 / 1.1);
                    return true;
                }
                Some('0') => {
                    if let Some(v) = self.tab.built() {
                        v.set_zoom_level(1.0);
                    }
                    return true;
                }
                Some('[') => {
                    if let Some(v) = self.tab.built() {
                        v.go_back();
                    }
                    return true;
                }
                Some(']') => {
                    if let Some(v) = self.tab.built() {
                        v.go_forward();
                    }
                    return true;
                }
                // Previous and next tab walk the small windows, not the
                // row in the window behind this one.
                Some('o') => {
                    self.keep();
                    return true;
                }
                Some('w') => {
                    self.close();
                    return true;
                }
                _ => {}
            }
            if key == Key::Page_Down {
                self.step(1);
                return true;
            }
            if key == Key::Page_Up {
                self.step(-1);
                return true;
            }
        }
        // Escape is a link's way out. A lifted tab is one of yours, and a
        // page's own Escape closing it lost it: ⌃W or the window's button.
        if key == Key::Escape && plain && !self.lifted.get() {
            self.close();
            return true;
        }
        false
    }

    /// Nothing picked on the page: ⌃C copies the address rather than
    /// taking the page's own copy away.
    fn nothing_selected(&self) -> bool {
        true
    }

    fn zoom(&self, by: f64) {
        if let Some(v) = self.tab.built() {
            v.set_zoom_level((v.zoom_level() * by).clamp(0.25, 3.0));
            self.say(&format!("{}%", (v.zoom_level() * 100.0).round() as i64));
        }
    }

    /// Draws the switcher over this window again.
    fn again(&self) {
        let again = self.again.borrow().clone();
        if let Some(f) = again {
            f();
        }
    }

    /// ⌃Tab here: the browser's switcher as it looks from a moon.
    fn step_switcher(self: &Rc<Self>, backwards: bool) {
        if !SWITCHER.with(|s| s.borrow().active()) {
            let browser = crate::windows::front()
                .map(|w| w.browser.clone())
                .or_else(|| self.browser.borrow().clone());
            PLANET.with(|p| *p.borrow_mut() = browser.clone());
            if let Some(b) = &browser {
                let partners = b.switcher_partners();
                SWITCHER.with(|s| s.borrow_mut().partners = partners);
            }
        }
        let planet = PLANET
            .with(|p| p.borrow().clone())
            .map(|b| b.switcher_planet())
            .unwrap_or_default();
        SWITCHER.with(|s| {
            s.borrow_mut()
                .step_from_moon(&self.tab.id, &stacked(), &planet, backwards)
        });
        // Shown a moment after the first press: a quick ⌃Tab just goes to
        // the last window, as in the browser's own.
        SWITCHER.with(|s| s.borrow_mut().visible = true);
        self.again();
    }

    /// A letter pressed on a card in the switcher: this window's, or a tab
    /// of the planet's (Browser.act(onCard:)).
    fn card(self: &Rc<Self>, action: crate::tab_switcher::Action, id: &str) {
        if let Some(little) = holding(id) {
            little.act(action);
            return;
        }
        let Some(browser) = PLANET.with(|p| p.borrow().clone()) else {
            return;
        };
        let Some(tab) = browser.tab(id) else { return };
        use crate::tab_switcher::Action;
        match action {
            Action::Close => {
                SWITCHER.with(|s| s.borrow_mut().remove(id));
                browser.close(id);
            }
            Action::Reload => {
                if let Some(v) = tab.built() {
                    v.reload();
                }
            }
            Action::Mute => tab.set_muted(!tab.muted.get()),
            Action::Keep => {}
        }
    }

    /// A letter pressed on this window's card in a switcher: closed,
    /// reloaded, muted, or kept in the row.
    pub fn act(self: &Rc<Self>, action: crate::tab_switcher::Action) {
        use crate::tab_switcher::Action;
        match action {
            Action::Close => {
                SWITCHER.with(|s| s.borrow_mut().remove(&self.tab.id));
                self.close();
            }
            Action::Reload => {
                if let Some(v) = self.tab.built() {
                    v.reload();
                }
            }
            Action::Mute => self.tab.set_muted(!self.tab.muted.get()),
            Action::Keep => {
                // Going to it in the row: nothing left to switch between
                // here.
                SWITCHER.with(|s| s.borrow_mut().cancel());
                self.keep();
            }
        }
    }

    /// Previous and next tab, while this window has the keys: the other
    /// small windows. One window has nowhere to go, and the row behind
    /// stays where it is either way.
    fn step(&self, direction: isize) {
        // In the order they were opened: by their stacking, the one just
        // left is always next, and with three the third is never reached.
        let ids: Vec<String> = all().iter().map(|l| l.tab.id.clone()).collect();
        if ids.len() < 2 {
            return;
        }
        let Some(here) = ids.iter().position(|i| *i == self.tab.id) else {
            return;
        };
        let n = ids.len() as isize;
        let index = ((here as isize + direction) % n + n) % n;
        if let Some(l) = holding(&ids[index as usize]) {
            l.front();
        }
    }

    /// Its page's address on the pasteboard, plain or as a Markdown link,
    /// said at the foot of the window as the browser's window says it.
    fn copy(&self, markdown: bool) {
        let Some(url) = self.tab.address() else {
            return;
        };
        let Some(display) = gtk::gdk::Display::default() else {
            return;
        };
        let text = if markdown {
            format!("[{}]({})", self.tab.label(), url)
        } else {
            url
        };
        display.clipboard().set_text(&text);
        self.say(if markdown {
            "Link copied"
        } else {
            "Address copied"
        });
    }

    /// Into the browser's row, after the tab on screen (never among the
    /// pins), and in front; the small window goes. The one time a link in
    /// a small window brings the browser's window.
    pub fn keep(self: &Rc<Self>) {
        let Some(browser) = self.destination() else {
            return self.ask_again();
        };
        self.kept.set(true);
        // As a tab moved from another window is: this window's space, with
        // its sign-ins.
        if let Some(v) = self.tab.built()
            && let Some(p) = v.parent()
            && let Some(b) = p.downcast_ref::<gtk::Box>()
        {
            b.remove(&v);
        }
        browser.adopt_tab(&self.tab);
        let at = browser
            .active()
            .and_then(|a| browser.index(&a.id))
            .map(|i| i + 1)
            .unwrap_or(browser.tabs.borrow().len());
        browser.tabs.borrow_mut().insert(at, self.tab.clone());
        browser.tell(crate::browser::Event::Tabs);
        browser.select(&self.tab.id);
        self.close();
        if !crate::store::testing() {
            crate::windows::show(&browser);
        }
    }

    /// A page opened in a space chosen for it goes to a window showing
    /// that space, not the one on screen, so it keeps those sign-ins. None
    /// once that space is gone, and while spaces are off.
    fn destination(&self) -> Option<BrowserRef> {
        let front = crate::windows::front().map(|w| w.browser.clone());
        let Some(chosen) = self.chosen_space.clone() else {
            return front;
        };
        // No window in front: the one this small window belongs to asks.
        let source = front.or_else(|| self.browser.borrow().clone())?;
        crate::windows::window_showing(&chosen, &source)
    }

    /// Its space gone, the page goes nowhere else: the small window stays
    /// as it is until there is somewhere to keep it.
    fn ask_again(&self) {
        let Some(chosen) = self.chosen_space.clone() else {
            return;
        };
        if crate::spaces::read().iter().any(|s| s.id == chosen) {
            return;
        }
        self.say("That space is gone");
    }

    /// Stepping away puts the switcher away, and makes this the one ⌃Tab
    /// comes back to first.
    fn resigned(&self) {
        if SWITCHER.with(|s| s.borrow().home.as_deref() == Some(self.tab.id.as_str())) {
            SWITCHER.with(|s| s.borrow_mut().cancel());
        }
        if self.kept.get() {
            return;
        }
        let alive: Vec<String> = all().iter().map(|l| l.tab.id.clone()).collect();
        SWITCHER.with(|s| s.borrow_mut().left(&self.tab.id, &alive));
    }

    /// The last size used, written down as the window goes.
    fn remember(&self) {
        let (w, h) = (self.window.width(), self.window.height());
        if w >= SMALLEST.0 && h >= SMALLEST.1 {
            crate::store::settings().set(SIZE_KEY, format!("{w}x{h}"));
        }
    }

    /// Out of the list, and the page closed unless it was kept.
    fn closing(&self) {
        let still = OPEN.with(|o| o.borrow().iter().any(|l| l.tab.id == self.tab.id));
        if !still {
            return;
        }
        self.remember();
        if SWITCHER.with(|s| s.borrow().home.as_deref() == Some(self.tab.id.as_str())) {
            SWITCHER.with(|s| s.borrow_mut().cancel());
        }
        // Out of the list before the session is written, so a closed one
        // isn't put back into the row.
        OPEN.with(|o| o.borrow_mut().retain(|l| l.tab.id != self.tab.id));
        let owner = self.browser.borrow().clone();
        let from = owner.as_ref().and_then(|b| self.space_in(b));
        // Closed, a lifted tab is a tab closed: ⇧⌘T brings it back.
        if self.lifted.get()
            && !self.kept.get()
            && let Some(b) = &owner
        {
            b.remember_lifted(&self.tab);
        }
        if !self.kept.get()
            && let Some(v) = self.tab.built()
        {
            v.terminate_web_process();
        }
        // Kept, it is in the row on screen, maybe another space's: the one
        // it came from still forgets it, or a relaunch would bring it
        // twice.
        match (owner, from) {
            (Some(b), Some(from)) => b.drop_lifted(&self.tab.id, &from),
            (Some(b), None) => b.save_soon(),
            _ => {}
        }
    }
}

/// The last size, given back only when it is no smaller than the smallest.
fn remembered() -> (i32, i32) {
    let Some(text) = crate::store::settings().string(SIZE_KEY) else {
        return (900, 640);
    };
    let Some((w, h)) = text.split_once('x') else {
        return (900, 640);
    };
    match (w.parse::<i32>(), h.parse::<i32>()) {
        (Ok(w), Ok(h)) if w >= SMALLEST.0 && h >= SMALLEST.1 => (w, h),
        _ => (900, 640),
    }
}

/// The line over the page, the site on it, and what the foot says.
pub const CSS: &str = "
.little-line { background: @search_ground; border-bottom: 1px solid @search_hairline; padding: 0 10px; }
.little-site { font-size: 12.5px; font-weight: 500; color: @search_muted; }
.little-keep { font-size: 12px; padding: 4px 12px; border-radius: 999px; background: @search_ink; color: @search_ground; border: none; box-shadow: none; min-height: 0; }
.little-note { font-size: 12px; color: @search_ink; padding: 9px 15px; border-radius: 14px; background: @search_ground; box-shadow: inset 0 0 0 1px @search_hairline, 0 18px 18px alpha(black, 0.10); }
";

#[cfg(test)]
mod tests {
    /// A size smaller than the smallest is not given back.
    #[test]
    fn a_kept_size_is_never_smaller_than_the_smallest() {
        crate::store::settings().set(super::SIZE_KEY, "100x80");
        assert_eq!(super::remembered(), (900, 640));
        crate::store::settings().set(super::SIZE_KEY, "700x500");
        assert_eq!(super::remembered(), (700, 500));
        crate::store::settings().remove(super::SIZE_KEY);
    }
}
