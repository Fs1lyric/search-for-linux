//! Port of Windows.swift and App.swift's menu commands: a window, its
//! column, its page and its field, and the commands its keys run.
//!
//! ⌘ on the Mac is Ctrl here; ⌥ is Alt.

use crate::browser::{Browser, BrowserRef, Event};
use crate::omnibox::Omnibox;
use crate::side::Side;
use crate::stage::Stage;
use crate::{prefs, window_title};
use gtk::prelude::*;
use gtk::{gdk, gio, glib};
use std::rc::Rc;
use webkit6::prelude::*;

thread_local! {
    /// Every window open, the newest last (Browsers.all).
    static ALL: std::cell::RefCell<Vec<Rc<Window>>> = const { std::cell::RefCell::new(Vec::new()) };
    static PEEK: std::cell::RefCell<Option<Rc<crate::peek::Peek>>> = const { std::cell::RefCell::new(None) };
    static STATUS: std::cell::RefCell<Option<Rc<crate::status_line::StatusLine>>> = const { std::cell::RefCell::new(None) };
    static FLOAT: std::cell::RefCell<Option<Rc<crate::float::Float>>> = const { std::cell::RefCell::new(None) };
    static QUESTIONS: std::cell::RefCell<Option<Rc<crate::page_questions::Questions>>> = const { std::cell::RefCell::new(None) };
    /// When a window last closed with others open (Browsers.lastClosedAt).
    static LAST_CLOSED: std::cell::Cell<Option<f64>> = const { std::cell::Cell::new(None) };
}

/// A window closed, at `at`, while others stayed open.
pub fn window_closed(at: f64) {
    LAST_CLOSED.with(|c| c.set(Some(at)));
}

/// When a window last closed with others open, if one has
/// (Browsers.lastClosedAt).
pub fn last_closed_at() -> Option<f64> {
    LAST_CLOSED.with(|c| c.get())
}

pub struct Window {
    pub window: gtk::ApplicationWindow,
    pub browser: BrowserRef,
    pub side: Rc<Side>,
    pub stage: Rc<Stage>,
    fold: Rc<crate::fold::Fold>,
    pub omnibox: Rc<Omnibox>,
    pub find: crate::find::FindRef,
    pub hidden: crate::hidden::HiddenRef,
    pub style: crate::site_styles::StyleRef,
    /// The column's pane and the strip, for a test run's `say:chrome`.
    paned: gtk::Paned,
    strip: gtk::Widget,
}

impl Window {
    /// Where the chrome stands this frame: the column's width, and whether
    /// the column and the strip are shown, each with its opacity. A test run
    /// reads it mid-animation to tell a slide from a jump.
    pub fn chrome_reading(&self) -> (i32, bool, f64, bool, f64) {
        (
            self.paned.position(),
            self.side.root.is_visible(),
            self.side.root.opacity(),
            self.strip.is_visible(),
            self.strip.opacity(),
        )
    }
}

/// The window in front, or the last one opened (Browsers.front).
pub fn front() -> Option<Rc<Window>> {
    ALL.with(|a| {
        let a = a.borrow();
        a.iter()
            .rev()
            .find(|w| w.window.is_active())
            .or(a.last())
            .cloned()
    })
}

/// Every window open, the newest last (Browsers.all).
pub fn all() -> Vec<Rc<Window>> {
    ALL.with(|a| a.borrow().clone())
}

/// The window holding `browser`, if it is open.
pub fn of(browser: &BrowserRef) -> Option<Rc<Window>> {
    all().into_iter().find(|w| Rc::ptr_eq(&w.browser, browser))
}

/// A window of its own for a tab carried out of this one, at `space`
/// (Browsers.open, called from Browser.moveToWindow with no target).
///
/// With no application to open it under — a test, where there are browsers
/// but no windows — the row is made without one, so what the move did to
/// the two rows can still be read.
pub fn open_beside(space: &str) -> Option<BrowserRef> {
    match gtk::gio::Application::default().and_downcast::<gtk::Application>() {
        Some(app) => Some(open_in(&app, space).browser.clone()),
        None => Some(Browser::new(space)),
    }
}

/// Whether a window of `profile` opening beside `others` has the session
/// files: when no other window of the profile has them (Browser.init's
/// usesFiles).
pub fn owns_files(profile: &str, others: &[BrowserRef]) -> bool {
    !others
        .iter()
        .any(|b| b.profile == profile && b.uses_files.get())
}

/// The window that takes over from one closing, `rest` the ones still
/// open, oldest first: the oldest of its profile (Browsers.retire's heir).
pub fn heir_of(closing: &BrowserRef, rest: &[BrowserRef]) -> Option<BrowserRef> {
    rest.iter()
        .find(|b| b.profile == closing.profile && !b.retired.get())
        .cloned()
}

/// A window showing the space `id`: one already at it, the one in front
/// first; otherwise `source`, or a window of its profile, moved to it
/// (Browsers.window(showing:)). None when the space is gone, and while
/// spaces are off, even for a space a window shows.
pub fn window_showing(id: &str, source: &BrowserRef) -> Option<BrowserRef> {
    let space = crate::spaces::read().into_iter().find(|s| s.id == id)?;
    let mut windows: Vec<BrowserRef> = front().map(|w| w.browser.clone()).into_iter().collect();
    windows.extend(all().iter().rev().map(|w| w.browser.clone()));
    window_showing_among(&space, source, &windows)
}

/// As `window_showing`, from `windows`, the one in front first.
pub fn window_showing_among(
    space: &crate::spaces::Space,
    source: &BrowserRef,
    windows: &[BrowserRef],
) -> Option<BrowserRef> {
    if !crate::prefs::with(|p| p.uses_spaces()) {
        return None;
    }
    crate::space_routes::window_among(space, source, windows)
}

/// A window closing, `rest` the ones still open, oldest first: its
/// profile's session files go to the oldest other window of the profile,
/// or are kept as they are for the next one (Browsers.retire's `owned`).
pub fn hand_over_files(closing: &BrowserRef, rest: &[BrowserRef]) {
    if !closing.uses_files.get() {
        return;
    }
    closing.leave_files();
    if let Some(heir) = rest.iter().find(|b| b.profile == closing.profile) {
        heir.take_files();
    }
}

/// What a window is called where one is named — its space, as the window
/// menu's rows name them (Browser.windowName).
pub fn name_of(browser: &BrowserRef) -> String {
    let space = browser.space.borrow().clone();
    browser
        .space_list
        .borrow()
        .iter()
        .find(|s| s.id == space)
        .map(|s| s.name.clone())
        .unwrap_or_else(|| "New Window".to_string())
}

/// Ctrl+T or Ctrl+Shift+N with the window out of sight — the one the
/// launcher made hidden, with no window open — and its new tab would sit
/// there unseen: the window comes back first (Browser.comeBackIfShut).
pub fn come_back_if_shut(browser: &BrowserRef) {
    if let Some(w) = of(browser)
        && comes_back(w.window.is_visible(), browser.tucked.get())
    {
        w.window.present();
    }
}

/// Whether a window comes back for a new tab: out of sight, and not tucked
/// behind another profile's (OneWindow).
fn comes_back(visible: bool, tucked: bool) -> bool {
    !visible && !tucked
}

/// Browsers.show: that window brought to the front.
pub fn show(browser: &BrowserRef) {
    if let Some(w) = of(browser) {
        w.window.present();
    }
}

pub fn open(app: &gtk::Application) -> Rc<Window> {
    let current = crate::store::settings()
        .string("space.current")
        .filter(|id| crate::spaces::read().iter().any(|s| &s.id == id));
    open_in(
        app,
        current.as_deref().unwrap_or(crate::session::FIRST_SPACE),
    )
}

/// ⌘N (Browsers.newWindow): a new window, with one empty tab, in the
/// space of the window in front. Folded or not as the window it came from
/// already: the fold is one setting for every window here (fold::KEY).
pub fn new_window(app: &gtk::Application) -> Rc<Window> {
    let space = new_window_space(front().map(|w| w.browser.clone()).as_ref());
    let w = open_in(app, &space);
    w.window.present();
    w
}

/// The space a new window opens at: the front window's, or the first.
fn new_window_space(front: Option<&BrowserRef>) -> String {
    front
        .map(|b| b.space.borrow().clone())
        .unwrap_or_else(|| crate::session::FIRST_SPACE.to_string())
}

/// A window at `space` (Browser(record: WindowRecord(space:))).
pub fn open_in(app: &gtk::Application, space: &str) -> Rc<Window> {
    let browser = Browser::new(space);
    let window = gtk::ApplicationWindow::builder()
        .application(app)
        .title("Search")
        .default_width(1280)
        .default_height(820)
        .build();
    window.add_css_class("search");
    // The title bar is hidden: the column's band is where the window is
    // dragged from (WindowHandle).
    let none = gtk::Box::new(gtk::Orientation::Horizontal, 0);
    none.set_visible(false);
    window.set_titlebar(Some(&none));
    crate::trim::start(&window);
    crate::glass::attach(&window);

    let side = Side::new(&browser);
    let stage = Stage::new(&browser);
    let omnibox = Omnibox::new(&browser);
    let find = crate::find::Find::new(&browser);
    stage.root.add_overlay(&omnibox.cover);
    stage.root.add_overlay(&omnibox.root);
    // Over a split, the field stands over the pane with the keys, as wide
    // as fits it (SplitView: `Omnibox(…, fitted: true)`, its width
    // `min(fieldWidth, pane − 28)`).
    {
        let (field, cover, held) = (
            omnibox.root.clone(),
            omnibox.cover.clone(),
            Rc::downgrade(&stage),
        );
        stage.root.connect_get_child_position(move |_, child| {
            // The cover is the pane's alone over a split (`fitted`: it
            // keeps to the pane rather than the window).
            if child == cover.upcast_ref::<gtk::Widget>() {
                let pane = held.upgrade()?.field_pane()?;
                return Some(gtk::gdk::Rectangle::new(
                    pane.x() as i32,
                    pane.y() as i32,
                    pane.width() as i32,
                    pane.height() as i32,
                ));
            }
            if child != field.upcast_ref::<gtk::Widget>() {
                return None;
            }
            let pane = held.upgrade()?.field_pane()?;
            let least = child.measure(gtk::Orientation::Horizontal, -1).0;
            let room = pane.width() as i32;
            let width = (crate::design::metrics::FIELD_WIDTH as i32)
                .min(room - 28)
                .max(least);
            Some(gtk::gdk::Rectangle::new(
                pane.x() as i32 + (room - width) / 2,
                pane.y() as i32,
                width,
                pane.height() as i32,
            ))
        });
    }
    stage.root.add_overlay(&find.root);
    let hidden = crate::hidden::Hidden::new(&browser);
    stage.root.add_overlay(&hidden.root);
    let style = crate::site_styles::Style::new(&browser);
    stage.root.add_overlay(&style.root);
    stage
        .root
        .add_overlay(&crate::tab_switcher::overlay(&browser));
    let peek = crate::peek::Peek::new(&browser);
    stage.root.add_overlay(&peek.root);
    PEEK.with(|x| *x.borrow_mut() = Some(peek));
    let status = crate::status_line::StatusLine::new();
    stage.root.add_overlay(&status.root);
    // Developer Mode's bar, over the page's bottom corner (DevMode.swift).
    stage.root.add_overlay(&crate::dev_mode::bar(&browser));
    STATUS.with(|x| *x.borrow_mut() = Some(status));
    let float = crate::float::Float::new(&browser);
    FLOAT.with(|f| *f.borrow_mut() = Some(float));
    let questions = crate::page_questions::Questions::new(&browser);
    stage.root.add_overlay(&questions.bar);
    stage.root.add_overlay(&questions.ask_bar);
    stage.root.add_overlay(&questions.accounts);
    crate::accounts::keys(&window, &browser);
    QUESTIONS.with(|q| *q.borrow_mut() = Some(questions));
    // A file landed: "Saved <name>", with the file, so the word can open it
    // (Browser.saved).
    let b = Rc::downgrade(&browser);
    crate::fetching::on_saved(move |name, file| {
        if let Some(b) = b.upgrade() {
            b.announce_file(&format!("Saved {name}"), Some(file.to_path_buf()));
        }
    });
    stage.root.add_overlay(&announcement());
    stage
        .root
        .add_overlay(&crate::pointer_lock::shared().pill(&stage.root));

    let paned = gtk::Paned::new(gtk::Orientation::Horizontal);
    paned.add_css_class("search-paned");
    paned.set_wide_handle(false);
    paned.set_shrink_start_child(false);
    paned.set_resize_start_child(false);
    paned.set_start_child(Some(&side.root));
    // Mirror only the split, leaving both panes' contents in reading order.
    let split = paned.downgrade();
    let position = move || {
        if let Some(p) = split.upgrade() {
            // Settings.swift:619–624. Left to Right keeps the same widths.
            // Follow the two allocations across the split on Motion.glide.
            let rows: Vec<_> = [p.start_child(), p.end_child()]
                .into_iter()
                .flatten()
                .enumerate()
                .map(|(i, w)| (i.to_string(), w))
                .collect();
            let old = crate::motion_run::RowPositions::capture(&p, &rows);
            p.set_direction(
                if prefs::with(|x| x.side_position()) == prefs::SidebarPosition::Right {
                    gtk::TextDirection::Rtl
                } else {
                    gtk::TextDirection::Ltr
                },
            );
            old.glide(&p, &rows);
        }
    };
    position();
    prefs::watch(move |k| {
        if k == "sidebar.position" {
            position();
        }
    });
    // The page, and the side panel beside it (SidePanel.swift).
    let beside = crate::side_panel::Beside::new(&browser);
    let page_and_panel = gtk::Box::new(gtk::Orientation::Horizontal, 0);
    stage.root.set_hexpand(true);
    // The bookmarks bar, in a thin row above the page and nowhere else:
    // the page gives up a strip of its height to it (BookmarksBar.swift).
    let page_and_bar = gtk::Box::new(gtk::Orientation::Vertical, 0);
    let bookmarks_bar = crate::bookmarks_bar::bar(&browser);
    crate::space_gradient::wears_wash(&browser, &bookmarks_bar);
    page_and_bar.append(&bookmarks_bar);
    stage.root.set_vexpand(true);
    page_and_bar.append(&stage.root);
    page_and_bar.set_hexpand(true);
    page_and_panel.append(&page_and_bar);
    page_and_panel.append(&beside.root);
    {
        let (b, p) = (Rc::downgrade(&beside), page_and_panel.downgrade());
        let place = move || {
            let (Some(b), Some(p)) = (b.upgrade(), p.upgrade()) else {
                return;
            };
            b.place();
            // On the side away from the column.
            let left = prefs::with(|x| x.sidebar())
                && prefs::with(|x| x.side_position()) == crate::prefs::SidebarPosition::Right;
            if left {
                p.reorder_child_after(&b.root, None::<&gtk::Widget>);
            } else if let Some(last) = p.last_child()
                && last != b.root
            {
                p.reorder_child_after(&b.root, Some(&last));
            }
        };
        place();
        prefs::watch(move |k| {
            if k == "sidebar" || k == "sidebar.position" {
                place();
            }
        });
    }
    std::mem::forget(beside);
    // Held still while the chrome glides around it (page_hold.rs).
    let hold = crate::page_hold::PageHold::new(&page_and_panel);
    paned.set_end_child(Some(&hold.root));
    paned.set_position(prefs::with(|p| p.column_width()) as i32);
    paned.connect_position_notify(|p| {
        // Mid-slide the position is the animation's, not a pull's: neither
        // the least width nor the remembered one applies until it lands.
        if sliding() {
            return;
        }
        // Side.swift:174–178,477–480. Only a pull changes the remembered strip.
        if prefs::with(|x| x.sidebar() && !x.side_icons() && x.narrows_to_icons()) {
            let narrow = (p.position() as f64) < crate::design::metrics::NARROW_LINE;
            if narrow != prefs::with(|x| x.narrowed()) {
                prefs::with(|x| x.set_narrowed(narrow));
                return;
            }
        }
        // Icons only: a fixed width; the one pulled is kept, not used.
        if crate::browser_tab_edit::icon_column() {
            let w = crate::design::metrics::ICON_COLUMN as i32;
            if p.position() != w {
                p.set_position(w);
            }
            return;
        }
        let w = (p.position() as f64).clamp(
            crate::design::metrics::SIDE_MIN,
            crate::design::metrics::SIDE_MAX,
        );
        if (w - prefs::with(|x| x.side_width())).abs() >= 1.0 {
            prefs::with(|x| x.set_side_width(w));
        }
    });
    // Tabs down the side, or across the top (Settings › Appearance).
    let bar = crate::tab_bar::TabBar::new(&browser);
    // The space's wash: one line across the window, each piece of chrome
    // showing its own stretch of it (SpaceGradient.swift).
    crate::space_gradient::wears_wash(&browser, &side.root);
    crate::space_gradient::wears_wash(&browser, &bar.root);
    crate::space_gradient::wears_wash(&browser, &stage.root);
    crate::space_gradient::watch(&browser, &window);
    let column = gtk::Box::new(gtk::Orientation::Vertical, 0);
    // The strip's room glides with it rather than being taken at once.
    let room = Rc::new(crate::page_hold::Room::new(&bar.root));
    // Settings.swift:644–648. The page below the strip keeps its larger size.
    let strip = bar.root.child().unwrap().downgrade();
    let page = Rc::downgrade(&hold);
    prefs::watch(move |key| {
        if key != "tabs.compact" {
            return;
        }
        let (Some(strip), Some(page)) = (strip.upgrade(), page.upgrade()) else {
            return;
        };
        let to = crate::design::metrics::strip(prefs::with(|p| p.compact_strip()), false);
        let from = strip.height_request() as f64;
        let curve = strip
            .is_mapped()
            .then(crate::design::motion::glide_curve)
            .flatten();
        if curve.is_some() {
            let (w, h) = page.page_size();
            page.glide("compact", (w, h + (from - to) as i32));
        }
        crate::motion_run::run(&strip, "compact", curve, from, to, move |s, height| {
            s.set_height_request(height.round() as i32);
            if height == to {
                page.landed("compact");
            }
        });
    });
    column.append(&room.root);
    column.append(&paned);
    paned.set_vexpand(true);
    let place = {
        let (side, bar_root, window) = (side.root.clone(), bar.root.clone(), window.clone());
        let paned_for_place = paned.clone();
        let (hold, room) = (hold.clone(), room.clone());
        move || {
            // A page filling the screen has the window to itself: no column,
            // no strip (full_screen.rs, the Linux side of App.swift's
            // immersing — a Mac lends the page to a window of its own).
            let sidebar = prefs::with(|p| p.sidebar()) && !crate::full_screen::immersed(&window);
            let strip = !prefs::with(|p| p.sidebar()) && !crate::full_screen::immersed(&window);
            // Upstream animates the whole window on Motion.glide as
            // prefs.sidebar changes, and gives the strip a move-from-the-top
            // transition (App.swift). Here the column's width and the strip's
            // room are tweened on the same curve, the strip coming down out
            // of the window's top edge, and the page is held at the larger
            // of its two sizes meanwhile (page_hold.rs), since GTK tweens no
            // layout of its own and WebKitGTK draws nothing new mid-resize.
            let curve = crate::design::motion::glide_curve();
            if curve.is_some() {
                let (pw, ph) = hold.page_size();
                let column_now = if side.get_visible() {
                    paned_for_place.position()
                } else {
                    0
                };
                let column_then = if sidebar {
                    prefs::with(|p| p.column_width()) as i32
                } else {
                    0
                };
                let strip_now = if bar_root.get_visible() {
                    room.root.height()
                } else {
                    0
                };
                let strip_then = if strip {
                    bar_root.measure(gtk::Orientation::Vertical, -1).1
                } else {
                    0
                };
                let to = (pw + column_now - column_then, ph + strip_now - strip_then);
                if to != (pw, ph) {
                    hold.glide("column", to);
                    hold.glide("strip", to);
                }
            }
            let h = hold.clone();
            slide_column(&paned_for_place, &side, sidebar, move || h.landed("column"));
            let h = hold.clone();
            glide_strip(&room, bar_root.upcast_ref(), strip, curve, move || {
                h.landed("strip")
            });
            if sidebar {
                window.remove_css_class("edge")
            } else {
                window.add_css_class("edge")
            }
        }
    };
    place();
    let sd = Rc::downgrade(&side);
    crate::full_screen::when_it_changes({
        let place = place.clone();
        move || place()
    });
    prefs::watch(move |k| {
        if matches!(
            k,
            "sidebar" | "sidebar.icons" | "sidebar.narrowIcons" | "sidebar.narrowed"
        ) {
            place();
            if let Some(s) = sd.upgrade() {
                s.lay_out();
            }
        }
    });
    let strip = bar.root.clone();
    std::mem::forget(bar);
    // Over everything: the folded column comes out here (Fold.swift).
    let over = gtk::Overlay::new();
    over.set_child(Some(&column));
    window.set_child(Some(&over));
    // Where the hand is during a tab's drag, anywhere on the window
    // (TabDrag's pointer; GTK's DnD motion stands in for the gesture's).
    let motion = gtk::DropControllerMotion::new();
    let b = browser.clone();
    motion.connect_motion(move |_, x, y| crate::tab_drag::shared().moved(&b, x, y));
    over.add_controller(motion);
    // The first time: four short pages over the whole window, away once
    // they are left or skipped (Welcome.swift).
    let welcoming = crate::welcome::wanted();
    over.add_overlay(&crate::welcome::panel(&browser));
    // What's new, once after an update (WhatsNew.swift). The welcome counts
    // this version as seen: the welcome is for a fresh install.
    over.add_overlay(&crate::whats_new::panel(&browser));
    if crate::whats_new::due(welcoming) {
        crate::whats_new::show_again();
    }
    let fold = crate::fold::Fold::new(
        &browser,
        &paned,
        side.root.upcast_ref(),
        strip.upcast_ref(),
        &room.root,
        &over,
        &hold,
    );

    let w = Rc::new(Window {
        window: window.clone(),
        browser: browser.clone(),
        side,
        stage,
        fold,
        omnibox,
        find,
        hidden,
        style,
        paned: paned.clone(),
        strip: strip.clone().upcast(),
    });
    actions(&w);
    hook_pages(&w);

    // The window's name follows the page in front.
    let win = window.clone();
    browser.watch(move |b, e| {
        if matches!(e, Event::Active | Event::Tab(_, crate::tab::Change::Title)) {
            match b.active() {
                Some(t) => window_title::set(&win, t.name.borrow().as_deref(), &t.title(), t.shy),
                None => window_title::set(&win, None, "", false),
            }
        }
    });

    browser.restore_session();
    // The open tabs every window lists, a turn from now (see twins.rs).
    let me = Rc::downgrade(&browser);
    glib::idle_add_local_once(move || {
        if let Some(b) = me.upgrade() {
            b.join_twins();
        }
    });
    // Same tabs in every window, switched: on, every window's open tabs
    // come together, nothing lost; off, each window keeps what it has.
    // On the next turn, once the setting has changed.
    let me = Rc::downgrade(&browser);
    prefs::watch(move |key| {
        if key != "tabs.mirror" {
            return;
        }
        let me = me.clone();
        glib::idle_add_local_once(move || {
            let Some(b) = me.upgrade() else { return };
            if crate::prefs::with(|p| p.mirrors_tabs()) {
                b.join_twins();
            } else {
                b.leave_twins();
            }
        });
    });
    browser.watch_for_sleep();
    // Two fingers sideways over the tabs, a wheel's notch, the mouse's
    // back and forward buttons: the spaces, paged through (SpaceSwipe).
    crate::space_swipe::watch(&window, &browser);
    let b = browser.clone();
    window.connect_close_request(move |_| {
        // Its downloads card goes with it; another window's stays
        // (DownloadsFloat.hide(for:), upstream's willClose watch).
        let was_oldest = all().first().is_some_and(|w| Rc::ptr_eq(&w.browser, &b));
        crate::downloads_float::hide_for(&b);
        crate::links::window_closed(&b);
        // The one on screen of a merged window takes its tucked ones with
        // it (OneWindow.swift).
        crate::one_window::closing(&b);
        ALL.with(|a| a.borrow_mut().retain(|w| !Rc::ptr_eq(&w.browser, &b)));
        // Its profile's session files: written now, then to another window
        // of the profile, or kept as they are for the next one. Before
        // anything else writes, so nothing of it lands in them after.
        let rest: Vec<BrowserRef> = all().iter().map(|w| w.browser.clone()).collect();
        hand_over_files(&b, &rest);
        if !rest.is_empty() {
            window_closed(crate::session::now());
        }
        // Gone from the windows the open tabs are passed to.
        b.forget_twins();
        // Its tabs in small windows stay open: another window of this
        // profile keeps them, so a quit still writes them down
        // (LittleWindow.rehome).
        if let Some(heir) = heir_of(&b, &rest) {
            crate::little::rehome(&b, &heir);
            heir.save_now();
        }
        // The oldest window closed: the next oldest is the oldest now, and
        // a new window opens at its space (Browser.becomePrimary).
        if was_oldest && let Some(next) = all().first().map(|w| w.browser.clone()) {
            next.become_primary();
        }
        crate::one_window::tidy();
        b.save_now();
        crate::store::settings().flush();
        crate::store::Disk::drain();
        glib::Propagation::Proceed
    });
    // Ctrl held: the tabs' shortcut numbers (TabShortcutHint.swift). Let go,
    // or the window left, they go.
    // Escape with the pointer held by a page is the page's (PointerLock).
    let escape = gtk::EventControllerKey::new();
    escape.set_propagation_phase(gtk::PropagationPhase::Capture);
    let win = window.clone();
    escape.connect_key_pressed(move |_, key, _, _| {
        if crate::pointer_lock::shared().escape(key, win.upcast_ref()) {
            glib::Propagation::Stop
        } else {
            glib::Propagation::Proceed
        }
    });
    window.add_controller(escape);
    let held = gtk::EventControllerKey::new();
    held.set_propagation_phase(gtk::PropagationPhase::Capture);
    let b = browser.clone();
    held.connect_key_pressed(move |_, key, _, mods| {
        if matches!(key, gdk::Key::Control_L | gdk::Key::Control_R) {
            b.set_command_held(true);
        }
        let ctrl = mods.contains(gdk::ModifierType::CONTROL_MASK);
        // ⌘Z (Ctrl+Z) just after a move of tabs into a folder or a group, or
        // out of one: all of them back in one step (MovePicked.swift, App's
        // "z"). Any other key forgets the move.
        if !matches!(
            key,
            gdk::Key::Control_L | gdk::Key::Control_R | gdk::Key::Shift_L | gdk::Key::Shift_R
        ) {
            let z = ctrl
                && !mods.contains(gdk::ModifierType::SHIFT_MASK)
                && key.to_lower() == gdk::Key::z;
            // While pointing, the last thing hidden comes back
            // (App.swift's "z").
            if z && b.veiling() {
                b.undo_hiding();
                return glib::Propagation::Stop;
            }
            if z && prefs::with(|p| p.undo_reopens_tab()) {
                // A move of tabs first, then the tab just closed, as
                // ⇧⌘T would bring it back (App.swift's "z").
                if b.can_undo_move() {
                    b.undo_move();
                    return glib::Propagation::Stop;
                }
                if b.can_undo_close() {
                    b.undo_close();
                    return glib::Propagation::Stop;
                }
            }
            crate::move_picked::forget_move();
            crate::browser::forget_close();
        }
        // ⌃Tab's switcher (TabSwitcher.swift): ⌃⇧Tab walks back.
        if ctrl && matches!(key, gdk::Key::Tab | gdk::Key::ISO_Left_Tab) {
            b.recent_step(mods.contains(gdk::ModifierType::SHIFT_MASK));
            return glib::Propagation::Stop;
        }
        if b.switcher.borrow().active() {
            use crate::tab_switcher::Direction;
            let dir = match key {
                gdk::Key::Left => Some(Direction::Left),
                gdk::Key::Right => Some(Direction::Right),
                gdk::Key::Up => Some(Direction::Up),
                gdk::Key::Down => Some(Direction::Down),
                _ => None,
            };
            if let Some(d) = dir {
                b.switcher.borrow_mut().move_by(d);
                b.tell(crate::browser::Event::Switcher);
                return glib::Propagation::Stop;
            }
            if key == gdk::Key::Escape {
                b.switcher.borrow_mut().cancel();
                b.tell(crate::browser::Event::Switcher);
                return glib::Propagation::Stop;
            }
            if key == gdk::Key::Return {
                b.recent_finish();
                return glib::Propagation::Stop;
            }
        }
        glib::Propagation::Proceed
    });
    let b = browser.clone();
    held.connect_key_released(move |_, key, _, _| {
        if matches!(key, gdk::Key::Control_L | gdk::Key::Control_R) {
            b.set_command_held(false);
            // ⌘K's list, walked with ⌃ down: the row it landed on is taken
            // (Browser.landSummon).
            b.land_summon();
            b.recent_finish();
        }
    });
    window.add_controller(held);
    let b = browser.clone();
    window.connect_is_active_notify(move |w| {
        if !w.is_active() {
            b.set_command_held(false);
            b.switcher.borrow_mut().cancel();
            b.tell(crate::browser::Event::Switcher);
            // Gone to another app: a playing video is lifted out once this
            // window is out of sight (Browser.appLeft).
            FLOAT.with(|f| {
                if let Some(f) = f.borrow().as_ref() {
                    f.app_left(w.is_suspended());
                }
            });
        } else {
            // Back, and still on the tab it came from: the video goes home
            // (Browser.appBack).
            FLOAT.with(|f| {
                if let Some(f) = f.borrow().as_ref() {
                    f.app_back();
                }
            });
        }
    });
    // Out of sight while you are elsewhere — covered, minimised, on another
    // workspace — is when the video is lifted, not the first click away
    // (Browser's occlusion watch → outOfSight).
    window.connect_suspended_notify(move |w| {
        if w.is_active() || !w.is_suspended() {
            return;
        }
        FLOAT.with(|f| {
            if let Some(f) = f.borrow().as_ref() {
                f.app_left(true);
            }
        });
    });
    window.present();
    ALL.with(|a| a.borrow_mut().push(w.clone()));
    w
}

/// Leaving a space: a playing video is lifted out, so it keeps playing in
/// the space you go to (Browser.leavingSpace).
pub fn space_float_leaving() {
    FLOAT.with(|f| {
        if let Some(f) = f.borrow().as_ref() {
            f.leaving_space();
        }
    });
}

/// Arrived in the space the floating page belongs to: the video goes back
/// into it (Browser.returnSpaceVideo).
pub fn space_video_returning() {
    FLOAT.with(|f| {
        if let Some(f) = f.borrow().as_ref() {
            f.return_space_video();
        }
    });
}

/// A page going elsewhere, or its tab closing: the question it had up is
/// refused rather than left over another page
/// (Browser.cancelDisplay / settleCapture).
pub fn settle_questions(tab: &str) {
    QUESTIONS.with(|q| {
        if let Some(q) = q.borrow().as_ref() {
            q.settle_capture(tab);
        }
    });
}

/// Every page this window builds: links that ask for a new window open as
/// tabs, downloads go to the downloads folder, a title is written to history.
fn hook_pages(w: &Rc<Window>) {
    let browser = Rc::downgrade(&w.browser);
    let hook = move |tab: &crate::tab::TabRef, view: &webkit6::WebView| {
        // alert(), confirm() or prompt() from a page of the pair on screen:
        // over that page alone, the other one going on working
        // (Dialogs.swift's runJavaScript…Panel and askInPane). Any other
        // page's is WebKitGTK's own, over the page.
        {
            let (b, me) = (browser.clone(), Rc::downgrade(tab));
            view.connect_script_dialog(move |v, dialog| {
                let (Some(b), Some(me)) = (b.upgrade(), me.upgrade()) else {
                    return false;
                };
                use crate::pane_question::Kind;
                let kind = match dialog.dialog_type() {
                    webkit6::ScriptDialogType::Alert => Kind::Alert,
                    webkit6::ScriptDialogType::Confirm => Kind::Confirm,
                    webkit6::ScriptDialogType::Prompt => Kind::Prompt(
                        dialog
                            .prompt_get_default_text()
                            .map(|t| t.to_string())
                            .unwrap_or_default(),
                    ),
                    _ => return false,
                };
                if !b.pane_asking(&me.id) {
                    return false;
                }
                let host = v
                    .uri()
                    .and_then(|u| url::Url::parse(&u).ok())
                    .and_then(|u| u.host_str().map(str::to_string))
                    .unwrap_or_default();
                let message = dialog.message().map(|m| m.to_string()).unwrap_or_default();
                b.ask_in_pane(crate::pane_question::PaneQuestion::new(
                    &me.id,
                    &host,
                    &message,
                    kind,
                    crate::pane_question::reply_to(dialog.clone()),
                ));
                true
            });
        }
        // Gone to another page, or its process gone: what the last one
        // asked goes unanswered no longer (SplitView's onChange(of:
        // committed), Browser.pageProcessEnded).
        {
            let (b, id) = (browser.clone(), tab.id.clone());
            view.connect_load_changed(move |_, e| {
                if e == webkit6::LoadEvent::Committed
                    && let Some(b) = b.upgrade()
                {
                    b.drop_questions(Some(&id));
                }
            });
            let (b, id) = (browser.clone(), tab.id.clone());
            view.connect_web_process_terminated(move |_, _| {
                if let Some(b) = b.upgrade() {
                    b.drop_questions(Some(&id));
                }
            });
        }
        let b = browser.clone();
        let opener = Rc::downgrade(tab);
        view.connect_create(move |v, action| {
            let b = b.upgrade()?;
            let opener = opener.upgrade()?;
            // A window the page asks for: only for a click or a key just
            // before (PopupGesture), or from a site you allow pop-ups from
            // (BlockedPopups.swift).
            let now = crate::popup_gesture::uptime();
            let frame = action
                .request()
                .and_then(|r| r.uri())
                .and_then(|u| url::Url::parse(&u).ok());
            let clicked = crate::popup_gesture::with(&opener.id, |g| g.take(None, true, now));
            if !clicked {
                // A second window for a click that already had its one: the
                // duplicate one click must not make, said nowhere.
                if crate::popup_gesture::with(&opener.id, |g| g.spent(now)) {
                    return None;
                }
                // WebKitGTK hands no asking frame over: the page's own site
                // is what an allowed site is matched against.
                let top = opener.page_address();
                let (scheme, host) = top
                    .as_deref()
                    .and_then(|a| url::Url::parse(a).ok())
                    .map(|u| {
                        (
                            u.scheme().to_string(),
                            u.host_str().unwrap_or("").to_string(),
                        )
                    })
                    .unwrap_or_default();
                if !b.popups_allowed(&opener, &scheme, &host, top.as_deref()) {
                    opener.note_blocked(action.request().and_then(|r| r.uri()).as_deref());
                    return None;
                }
            }
            let _ = frame;
            let uri = action
                .request()
                .and_then(|r| r.uri())
                .map(|u| u.to_string())?;
            // A link clicked open in a new tab, to a site Settings sends to
            // another space: there instead, without its opener, which is in
            // another space's store anyway (see space_routes.rs).
            let mut action = action.clone();
            let get = action
                .request()
                .and_then(|r| r.http_method())
                .is_none_or(|m| m.eq_ignore_ascii_case("GET"));
            if action.navigation_type() == webkit6::NavigationType::LinkClicked
                && get
                && b.send_to_space(&uri, Some(&opener))
            {
                return None;
            }
            // A link ⌃-clicked open (⌘-click upstream): behind the page it
            // came from unless ⇧ was held too, which is what Browser's
            // openClicked is given for `foreground`. Anything else the page
            // asked for itself comes in front.
            let state = gdk::ModifierType::from_bits_truncate(action.modifiers());
            let by_hand = action.navigation_type() == webkit6::NavigationType::LinkClicked
                && (state.contains(gdk::ModifierType::CONTROL_MASK) || action.mouse_button() == 2);
            let shift = state.contains(gdk::ModifierType::SHIFT_MASK);
            // A window the page opens for a press of the middle button, or
            // with ⌘ (Ctrl) held — a palette's ⌘↵, a row's ⌘-click — goes
            // behind too, as such a link's tab does; ⇧ brings it forward
            // (#1243, #1888). WebKit hands these over with no modifiers.
            let (pointer, link, gesture_behind) = crate::popup_gesture::with(&opener.id, |g| {
                (g.pointer, g.link.clone(), g.behind())
            });
            let behind = (by_hand && !shift) || (clicked && gesture_behind && !shift);
            // A pop-under: a tab for another site, opened by a press of the
            // mouse that wasn't on a link to it (see pop_unders.rs). Not
            // where the blocker is off, nor a page you allowed pop-ups from.
            // WebKitGTK hands no asking frame over: the page's own site
            // stands for it. Whether it was given a size is known only at
            // ready-to-show, so the tab is made and closed again then.
            let page = opener.page_address();
            let (scheme, host) = page
                .as_deref()
                .and_then(|a| url::Url::parse(a).ok())
                .map(|u| (u.scheme().to_string(), u.host_str().unwrap_or("").to_string()))
                .unwrap_or_default();
            let suspect = clicked
                && !behind
                && pointer
                && crate::pop_unders::on(page.as_deref())
                && crate::pop_unders::refuses(Some(&uri), page.as_deref(), &scheme, &host, link.as_deref(), false)
                && !b.popups_allowed(&opener, &scheme, &host, page.as_deref());
            let tab = crate::web::made_beside(v, || b.open(Some(&uri), behind));
            if clicked {
                crate::popup_gesture::with(&opener.id, |g| g.opened(&tab.id));
            }
            if suspect {
                let (bw, ow, id, asked) = (Rc::downgrade(&b), Rc::downgrade(&opener), tab.id.clone(), uri.clone());
                tab.web().connect_ready_to_show(move |view| {
                    if crate::pop_unders::sized(view) {
                        return;
                    }
                    if let (Some(b), Some(o)) = (bw.upgrade(), ow.upgrade()) {
                        b.close(&id);
                        o.note_blocked(Some(&asked));
                    }
                });
            }
            Some(tab.web().upcast())
        });
        // The page closes itself — a sign-in, once done: its tab goes, and
        // you land back on whoever opened it rather than wherever the row
        // happens to put you (Browser.webViewDidClose). Left alone, the tab
        // stayed on the blank page the sign-in ended on.
        let t = Rc::downgrade(tab);
        let shut = browser.clone();
        view.connect_close(move |_| {
            let (Some(t), Some(b)) = (t.upgrade(), shut.upgrade()) else {
                return;
            };
            // A page lifted into its own small window: the window goes with it.
            if let Some(little) = crate::little::holding(&t.id) {
                little.close();
                return;
            }
            if let Some(opener) = t.opener.borrow().clone()
                && b.tab(&opener).is_some()
            {
                b.select(&opener);
            }
            *t.pin.borrow_mut() = None;
            b.close(&t.id);
        });
        let t = Rc::downgrade(tab);
        let home = browser.clone();
        let personal = browser
            .upgrade()
            .is_some_and(|b| b.profile == crate::profiles::PERSONAL_ID);
        view.connect_load_changed(move |v, e| {
            if e == webkit6::LoadEvent::Finished
                && let (Some(uri), Some(t)) = (v.uri(), t.upgrade())
                && !t.shy
            {
                crate::history::with(|h| h.record(&uri, &t.title()));
                // An address you typed that sent you to another site —
                // twitter.com to x.com — is kept too, as Chrome keeps it, so
                // its first letters finish it next time: otherwise only the
                // site it went to was ever in History, and "tw" never became
                // twitter.com again (Browser.typedTo).
                if let Some(b) = home.upgrade()
                    && let Some(typed) = b.typed_elsewhere(&t.id, &uri)
                {
                    crate::history::with(|h| h.record(&typed, &t.title()));
                }
                // A site's home page that says where its search is
                // (OpenSearch): it joins the list (SiteSearch.learn).
                // Personal's only, https only, and the home page only.
                if personal
                    && let Ok(u) = url::Url::parse(&uri)
                    && u.scheme() == "https"
                    && (u.path().is_empty() || u.path() == "/")
                {
                    let page = uri.to_string();
                    v.evaluate_javascript(
                        crate::site_search::LOOKUP,
                        Some(crate::web::WORLD),
                        None,
                        gtk::gio::Cancellable::NONE,
                        move |r| {
                            if let Ok(value) = r {
                                let found = value.to_str().to_string();
                                if !found.is_empty() && found != "null" {
                                    crate::site_search::learn(&page, &found);
                                }
                            }
                        },
                    );
                }
            }
        });
        let t = Rc::downgrade(tab);
        view.connect_title_notify(move |v| {
            if let (Some(uri), Some(title), Some(t)) = (v.uri(), v.title(), t.upgrade())
                && !t.shy
            {
                crate::history::with(|h| h.retitle(&uri, &title));
            }
        });
        // A main-frame navigation leaving the document takes the page's
        // click with it (PopupGesture.leavesDocument).
        let t = Rc::downgrade(tab);
        view.connect_decide_policy(move |v, decision, kind| {
            if kind == webkit6::PolicyDecisionType::NavigationAction
                && let Some(t) = t.upgrade()
                && let Some(d) = decision.downcast_ref::<webkit6::NavigationPolicyDecision>()
                && let Some(a) = d.navigation_action()
                && let Some(r) = a.request()
            {
                let reload = a.navigation_type() == webkit6::NavigationType::Reload;
                let to = r.uri();
                let from = v.uri();
                if crate::popup_gesture::PopupGesture::leaves_document(
                    to.as_deref(),
                    from.as_deref(),
                    reload,
                    r.http_method().as_deref(),
                ) {
                    crate::popup_gesture::with(&t.id, |g| g.clear());
                }
            }
            false
        });
        // An email link clicked in a page, written in the webmail chosen
        // (Webmail.swift): its compose page in a tab beside this one, and
        // the page itself goes nowhere.
        let b = browser.clone();
        view.connect_decide_policy(move |_, decision, kind| {
            if kind != webkit6::PolicyDecisionType::NavigationAction
                && kind != webkit6::PolicyDecisionType::NewWindowAction
            {
                return false;
            }
            let Some(uri) = decision
                .downcast_ref::<webkit6::NavigationPolicyDecision>()
                .and_then(|d| d.navigation_action())
                .and_then(|a| a.request())
                .and_then(|r| r.uri())
            else {
                return false;
            };
            let Some(b) = b.upgrade() else { return false };
            if crate::webmail::took(&b, &uri) {
                decision.ignore();
                return true;
            }
            false
        });
        let t = Rc::downgrade(tab);
        let dropper = browser.clone();
        view.connect_decide_policy(move |_, decision, kind| {
            // The peek click on a link opens it over the page (Peek.swift).
            if (kind == webkit6::PolicyDecisionType::NavigationAction
                || kind == webkit6::PolicyDecisionType::NewWindowAction)
                && let Some(d) = decision.downcast_ref::<webkit6::NavigationPolicyDecision>()
                && let Some(a) = d.navigation_action()
            {
                let state = gdk::ModifierType::from_bits_truncate(a.modifiers());
                let link = a.navigation_type() == webkit6::NavigationType::LinkClicked
                    && a.mouse_button() == 1;
                if link
                    && crate::prefs::with(|p| p.peeks_links())
                    && crate::peek::is_peek_click(state)
                    && let Some(uri) = a.request().and_then(|r| r.uri())
                {
                    decision.ignore();
                    PEEK.with(|p| {
                        if let Some(p) = p.borrow().as_ref() {
                            p.open(&uri)
                        }
                    });
                    return true;
                }
            }
            if kind == webkit6::PolicyDecisionType::Response
                && let Some(r) = decision.downcast_ref::<webkit6::ResponsePolicyDecision>()
                && r.is_main_frame_main_resource()
                && let mime = r
                    .response()
                    .and_then(|x| x.mime_type())
                    .map(|m| m.to_string())
                    .unwrap_or_default()
                && crate::response_policy::downloads(&mime, r.is_mime_type_supported())
            {
                eprintln!(
                    "search: downloading {} ({mime})",
                    r.response().and_then(|x| x.uri()).unwrap_or_default()
                );
                decision.download();
                // A tab opened only to send this file to disk never had a
                // page: it goes rather than sitting there empty
                // (Browser.dropEmpty).
                if let (Some(t), Some(b)) = (t.upgrade(), dropper.upgrade()) {
                    b.drop_empty(&t);
                }
                return true;
            }
            false
        });
        if let Some(b) = browser.upgrade() {
            // A right-click on a picture: this app's own items (ImageMenu).
            crate::image_menu::watch(&b, tab, view);
        }
        STATUS.with(|x| {
            if let Some(s) = x.borrow().as_ref() {
                s.watch(view)
            }
        });
        // A page asking for the pointer (PointerLock.swift).
        let t = Rc::downgrade(tab);
        let b = browser.clone();
        view.connect_permission_request(move |v, request| {
            if !request.is::<webkit6::PointerLockPermissionRequest>() {
                return false;
            }
            let t = t.upgrade();
            let front = match (b.upgrade(), t.as_ref()) {
                (Some(b), Some(t)) => b.active().map(|a| a.id == t.id).unwrap_or(false),
                _ => false,
            };
            crate::pointer_lock::shared().request(v, t.as_ref(), front, request)
        });
        let t = Rc::downgrade(tab);
        view.connect_permission_request(move |_, request| {
            let Some(t) = t.upgrade() else { return false };
            QUESTIONS.with(|q| {
                q.borrow()
                    .as_ref()
                    .map(|q| q.permission(request, t.page_address(), t.shy))
                    .unwrap_or(false)
            })
        });
        // The page fetched something over plain http: the site card says so
        // (SiteCard.swift's `hasOnlySecureContent`).
        let t = Rc::downgrade(tab);
        view.connect_insecure_content_detected(move |_, _| {
            if let Some(t) = t.upgrade() {
                t.insecure_content.set(true);
            }
        });
        // What the page records, for the pill and the row's dot
        // (RecordingIndicator.swift).
        crate::recording_indicator::watch(view, tab);
        // What a site you allowed sends (Notifications.swift).
        crate::site_notifications::watch(view, tab);
        // A site asking who you are with a certificate
        // (ClientCertificates.swift).
        if let Some(b) = browser.upgrade() {
            crate::client_certificates::watch(view, tab, b.space.borrow().clone());
        }
        if let Some(session) = view.network_session() {
            crate::fetching::attach(&session);
        }
    };
    *w.browser.page_hook.borrow_mut() = Some(Rc::new(hook));
}

fn add(w: &gtk::ApplicationWindow, name: &str, f: impl Fn() + 'static) {
    let a = gio::SimpleAction::new(name, None);
    a.connect_activate(move |_, _| f());
    w.add_action(&a);
}

fn add_id(w: &gtk::ApplicationWindow, name: &str, f: impl Fn(&str) + 'static) {
    let a = gio::SimpleAction::new(name, Some(glib::VariantTy::STRING));
    a.connect_activate(move |_, v| {
        if let Some(id) = v.and_then(|v| v.get::<String>()) {
            f(&id);
        }
    });
    w.add_action(&a);
}

fn actions(w: &Rc<Window>) {
    let win = &w.window;
    let b = w.browser.clone();
    let page = {
        let b = b.clone();
        move || b.active().and_then(|t| t.built())
    };

    let b1 = b.clone();
    add(win, "new-tab", move || b1.new_tab());
    let app = w.window.application();
    add(win, "new-window", move || {
        if let Some(app) = &app {
            new_window(app);
        }
    });
    let b1 = b.clone();
    add(win, "open-address", move || b1.edit_address());
    let b1 = b.clone();
    add(win, "close-tab", move || {
        let peek = PEEK.with(|p| p.borrow().clone());
        b1.close_front(peek.as_ref());
    });
    // ⌥⇧⌘D: the darkening paused for every page until it is pressed again.
    let b1 = b.clone();
    add(win, "dusk-pause", move || b1.pause_dusk());
    let b1 = b.clone();
    add(win, "reopen", move || b1.reopen());
    let p = page.clone();
    let b1 = b.clone();
    add(win, "back", move || {
        // Nowhere back to go, on a tab a link opened: back closes it and
        // lands you where the link was (Browser.armSwipeClose).
        if let Some(t) = b1.active()
            && t.built().is_none_or(|v| !v.can_go_back())
            && b1.leave_back(&t)
        {
            return;
        }
        if let Some(v) = p() {
            v.go_back();
        }
    });
    let p = page.clone();
    add(win, "forward", move || {
        if let Some(v) = p() {
            v.go_forward();
        }
    });
    let p = page.clone();
    add(win, "reload", move || {
        if let Some(v) = p() {
            v.reload();
        }
    });
    let p = page.clone();
    add(win, "reload-hard", move || {
        if let Some(v) = p() {
            v.reload_bypass_cache();
        }
    });
    // ⌘+, ⌘−, ⌘0: a step bigger or smaller, kept for the site, and back to
    // the size every site starts at (Tab.magnify / resetZoom).
    let b1 = b.clone();
    add(win, "zoom-in", move || {
        if let Some(t) = b1.active() {
            t.magnify_by(1.1);
        }
    });
    let b1 = b.clone();
    add(win, "zoom-out", move || {
        if let Some(t) = b1.active() {
            t.magnify_by(1.0 / 1.1);
        }
    });
    let b1 = b.clone();
    add(win, "zoom-reset", move || {
        if let Some(t) = b1.active() {
            t.reset_zoom();
        }
    });
    // Search › Welcome…: the welcome's pages again (Welcome.swift).
    add(win, "welcome", crate::welcome::show_again);
    // The Web Inspector, its console and Inspect Element (Inspector.swift).
    let b1 = b.clone();
    add(win, "inspect", move || crate::inspector::toggle(&b1));
    let b1 = b.clone();
    add(win, "console", move || crate::inspector::show_console(&b1));
    let b1 = b.clone();
    add(win, "inspect-element", move || {
        crate::inspector::inspect_element(&b1)
    });
    let b1 = b.clone();
    add(win, "copy-address", move || {
        if let Some(a) = b1.active().and_then(|t| t.address())
            && let Some(d) = gdk::Display::default()
        {
            d.clipboard().set_text(&a);
        }
    });
    let b1 = b.clone();
    add(win, "export-spaces", move || {
        b1.export_spaces();
    });
    let b1 = b.clone();
    add(win, "import", move || {
        // Bring things over: the sheet, where you pick the browser, the
        // profile and what of it (ImportPanel).
        b1.open(Some("search://import"), false);
    });
    let b1 = b.clone();
    // ⇧⌘B: the page kept, and the card off the button to name it and file
    // it (Browser.bookmarkCurrent).
    add(win, "bookmark", move || b1.bookmark_current());
    let b1 = b.clone();
    add(win, "bookmarks", move || {
        b1.open(Some("search://bookmarks"), false);
    });
    let b1 = b.clone();
    add(win, "clear-history", move || {
        crate::history::with(|h| h.forget_all());
        crate::icons::with(|f| f.forget_all());
        let _ = &b1;
    });
    let b1 = b.clone();
    add(win, "forget-choices", move || {
        let gone = crate::capture_choices::forget_all();
        if gone > 0 {
            b1.announce("Camera, microphone, location and notification choices forgotten");
        }
    });
    let w2 = win.clone();
    crate::settings::on_action(move |a| {
        let _ = gtk::prelude::WidgetExt::activate_action(&w2, &format!("win.{a}"), None);
    });
    // ⇧⌘N: a tab that keeps nothing (Browser.newShyTab).
    let b1 = b.clone();
    add(win, "new-private-tab", move || b1.new_shy_tab());
    // ⌥⇧⌘C: the page as a Markdown link (Browser.copyMarkdownLink).
    let b1 = b.clone();
    add(win, "copy-markdown-link", move || {
        if let (Some(t), Some(d)) = (b1.active(), gdk::Display::default())
            && let Some(a) = t.address()
        {
            d.clipboard()
                .set_text(&crate::browser::markdown_link(&t.label(), &a));
            b1.announce("Link copied");
        }
    });
    // ⇧⌘V with nothing being typed: what is in the clipboard, gone to
    // (Browser.pasteAndGo).
    let b1 = b.clone();
    add(win, "paste-and-go", move || {
        let Some(d) = gdk::Display::default() else {
            return;
        };
        let b2 = b1.clone();
        d.clipboard()
            .read_text_async(gtk::gio::Cancellable::NONE, move |r| {
                if let Ok(Some(text)) = r {
                    b2.paste_and_go(&text);
                }
            });
    });
    let b1 = b.clone();
    add(win, "copy-clean-link", move || {
        if let (Some(a), Some(d)) = (
            b1.active().and_then(|t| t.address()),
            gdk::Display::default(),
        ) {
            d.clipboard().set_text(&crate::clean_link::clean(&a));
        }
    });
    add(win, "sidebar-layout", move || {
        prefs::with(|p| p.set_sidebar(!p.sidebar()))
    });
    let b1 = b.clone();
    add(win, "search-tabs", move || b1.search_tabs_key());
    let b1 = b.clone();
    // File › Open File… (⌘O), Save Page As… and Export as PDF…
    // (Browser.openFile/savePage/exportPDF).
    let b1 = b.clone();
    add(win, "open-file", move || b1.open_file());
    let b1 = b.clone();
    add(win, "save-page", move || b1.save_page());
    let b1 = b.clone();
    add(win, "export-pdf", move || b1.export_pdf());
    // History › Clear Browsing Data…: the history page on its sweeps.
    let b1 = b.clone();
    add(win, "clear-data", move || b1.clear_browsing_data());
    // Edit › Paste and Match Style: the clipboard as plain text, where you
    // are typing (Browser.pasteMatchingStyle).
    let w2 = win.clone();
    add(win, "paste-match-style", move || {
        let _ = gtk::prelude::WidgetExt::activate_action(&w2, "clipboard.paste", None);
    });
    let b1 = b.clone();
    add(win, "print", move || {
        if let Some(v) = b1.active().and_then(|t| t.built()) {
            webkit6::PrintOperation::new(&v).run_dialog(None::<&gtk::Window>);
        }
    });
    let b1 = b.clone();
    add(win, "passwords", move || {
        b1.open(Some("search://passwords"), false);
    });
    let fold = w.fold.clone();
    add(win, "toggle-sidebar", move || fold.toggle());
    let b1 = b.clone();
    add(win, "next-tab", move || b1.step(1));
    let b1 = b.clone();
    add(win, "recent-tab", move || b1.recent_step(false));
    let b1 = b.clone();
    add(win, "previous-tab", move || b1.step(-1));
    for n in 1..=9 {
        let b1 = b.clone();
        add(win, &format!("tab-{n}"), move || b1.select_number(n));
    }
    let f = w.find.clone();
    let st = w.stage.clone();
    let fb = w.browser.clone();
    add(win, "find", move || {
        // ⌘F on the Settings tab: its Find a setting field takes the keys
        // (Browser.openFind, settingsFind).
        let on_settings = fb
            .page_tab(crate::internal_pages::Kind::Settings)
            .zip(fb.active())
            .is_some_and(|(s, a)| s.id == a.id);
        if on_settings && crate::settings_panel::focus_find(&st.root) {
            return;
        }
        f.fit(Some(st.root.width()).filter(|w| *w > 0));
        f.open_find();
    });
    // ⌘G and ⇧⌘G: the next and the one before, in the find bar already up
    // (FindBar's own next/previous).
    let f = w.find.clone();
    let st = w.stage.clone();
    add(win, "find-next", move || {
        f.fit(Some(st.root.width()).filter(|w| *w > 0));
        f.open_find();
        f.look(true);
    });
    let f = w.find.clone();
    let st = w.stage.clone();
    add(win, "find-previous", move || {
        f.fit(Some(st.root.width()).filter(|w| *w > 0));
        f.open_find();
        f.look(false);
    });
    // The panes of a split: the one on the left, the one on the right, and
    // the other one (Browser.focusOtherPane).
    let b1 = b.clone();
    add(win, "focus-left-pane", move || b1.focus_pane_on_left(true));
    let b1 = b.clone();
    add(win, "focus-right-pane", move || {
        b1.focus_pane_on_left(false)
    });
    let b1 = b.clone();
    add(win, "focus-other-pane", move || {
        let Some(pair) = b1.active_split() else {
            return;
        };
        let here = b1.active().map(|t| t.id.clone());
        let Some(other) = here.as_deref().and_then(|id| pair.partner(id)) else {
            return;
        };
        b1.focus_pane(&other);
    });
    // The page in front, out of its split and on its own again
    // (Browser.leaveSplit).
    let b1 = b.clone();
    add(win, "separate-split", move || {
        if let Some(t) = b1.active() {
            b1.leave_split(&t.id);
        }
    });
    let _b1 = b.clone();
    // A page in a new tab in front (ColumnMenu's Paste and Go).
    let b1 = b.clone();
    add_id(win, "open-url", move |url| {
        b1.open(Some(url), false);
    });
    // Settings › Tabs (ColumnMenu's Sidebar Settings…).
    let b1 = b.clone();
    add(win, "settings-tabs", move || {
        b1.show_page(&crate::internal_pages::InternalPage::new(
            crate::internal_pages::Kind::Settings,
            Some("tabs"),
        ));
    });
    // Search › About Search (About.swift).
    add(win, "about", crate::about::show);
    // ⇧⌥⌘I: Developer Mode for the site in front (DevMode.swift).
    let b1 = b.clone();
    add(win, "developer-mode", move || {
        crate::dev_mode::toggle_front(&b1);
    });
    let b1 = b.clone();
    add(win, "settings", move || {
        if let Some(t) = b1
            .tabs
            .borrow()
            .iter()
            .find(|t| {
                t.address()
                    .is_some_and(|a| a.starts_with("search://settings"))
            })
            .cloned()
        {
            b1.select(&t.id);
        } else {
            b1.open(Some("search://settings"), false);
        }
    });
    let b1 = b.clone();
    add(win, "history", move || {
        b1.open(Some("search://history"), false);
    });
    let b1 = b.clone();
    add(win, "archive", move || {
        // History › Archived Tabs… (Shortcuts' history.archive, no key).
        b1.show_page(&crate::internal_pages::InternalPage::new(
            crate::internal_pages::Kind::Archive,
            None,
        ));
    });
    let b1 = b.clone();
    // ⇧⌘J: wherever Settings › Downloads › Open Downloads says
    // (Browser.showDownloads).
    add(win, "downloads", move || b1.show_downloads(false));
    let b1 = b.clone();
    add(win, "float", move || {
        FLOAT.with(|f| {
            if let Some(f) = f.borrow().as_ref() {
                if f.floating.borrow().is_some() {
                    f.land();
                } else if let Some(t) = b1.active() {
                    f.lift(&t.id, false);
                }
            }
        });
    });
    let b1 = b.clone();
    add(win, "dusk", move || {
        if let Some(t) = b1.active() {
            t.toggle_dusk();
        }
    });
    let b1 = b.clone();
    add(win, "split", move || b1.split_key());
    let b1 = b.clone();
    add(win, "split-add", move || b1.add_pane());
    let b1 = b.clone();
    add(win, "split-turn", move || b1.turn_split());
    // The divider's menu (PaneDivider.menu).
    let b1 = b.clone();
    add(win, "split-swap", move || b1.swap_split());
    let b1 = b.clone();
    add(win, "split-even", move || b1.even_split());
    let b1 = b.clone();
    add(win, "split-separate", move || {
        if let Some(t) = b1.active() {
            b1.leave_split(&t.id);
        }
    });
    let b1 = b.clone();
    add(win, "split-close", move || b1.close_split());
    let b1 = b.clone();
    add(win, "reader", move || {
        if let Some(t) = b1.active() {
            t.toggle_reader(|_| {});
        }
    });
    let b1 = b.clone();
    add(win, "hide", move || b1.toggle_hiding());
    let b1 = b.clone();
    let h1 = w.hidden.clone();
    add(win, "hidden", move || {
        let _ = &b1;
        h1.toggle();
    });
    let s1 = w.style.clone();
    add(win, "style", move || s1.toggle());
    let b1 = b.clone();
    // Capture… (Snap.swift): the layer over the page, or down again.
    add(win, "capture", move || crate::snap::toggle(&b1));
    let b1 = b.clone();
    add(win, "unhide-last", move || b1.undo_hiding());
    let b1 = b.clone();
    // ⇧⌘M, Stop Sound in Tab: what the page is playing is paused, as
    // upstream's pauseAllMediaPlayback does. (The tab's own Mute Tab, in its
    // menu, is the other thing: sound off, the video playing on.)
    add(win, "mute", move || {
        if let Some(t) = b1.active() {
            t.still();
            b1.announce("Paused");
        }
    });
    let b1 = b.clone();
    add(win, "pin", move || {
        if let Some(t) = b1.active() {
            b1.toggle_pin(&t.id);
        }
    });
    // Open in Small Window (Little.swift), on only with small windows
    // turned on in Settings › General.
    let b1 = b.clone();
    add(win, "little-window", move || {
        if let Some(t) = b1.active() {
            b1.open_in_little_window(&t);
        }
    });
    let b1 = b.clone();
    add_id(win, "tab-little", move |id| {
        if let Some(t) = b1.tab(id) {
            b1.open_in_little_window(&t);
        }
    });
    let b1 = b.clone();
    add(win, "duplicate", move || {
        if let Some(a) = b1.active().and_then(|t| t.address()) {
            b1.open(Some(&a), false);
        }
    });

    // The tab menu's commands, by tab id.
    let b1 = b.clone();
    add_id(win, "tab-pin", move |id| b1.toggle_pin(id));
    let b1 = b.clone();
    add_id(win, "tab-side-panel", move |id| {
        if let Some(t) = b1.tab(id) {
            b1.open_in_side_panel(&t);
        }
    });
    // Pinned rows and their folders (BrowserPinFolders.swift).
    let b1 = b.clone();
    add_id(win, "pin-listed", move |id| {
        let listed = b1.tab(id).is_some_and(|t| t.listed.get() == Some(true));
        b1.set_listed(id, !listed);
    });
    let b1 = b.clone();
    add_id(win, "pin-folder-new", move |id| {
        if let Some(t) = b1.tab(id) {
            b1.new_pin_folder("New Folder", None, Some(&t));
        }
    });
    let b1 = b.clone();
    add(win, "pin-folder-new-top", move || {
        b1.new_pin_folder("New Folder", None, None);
    });
    let b1 = b.clone();
    add_id(win, "pin-folder-new-in", move |id| {
        b1.new_pin_folder("New Folder", Some(id), None);
    });
    let b1 = b.clone();
    add_id(win, "pin-to-folder", move |arg| {
        let (id, folder) = arg.split_once('|').unwrap_or((arg, ""));
        if let Some(t) = b1.tab(id) {
            b1.move_pins(&[t], (!folder.is_empty()).then_some(folder), None, false);
        }
    });
    // Tab groups (TabGroups.swift, Browser's group commands).
    let b1 = b.clone();
    add_id(win, "group-add", move |id| {
        if let Some(t) = b1.tab(id) {
            let moving = b1.carried(&t);
            let mut several = vec![t.clone()];
            several.extend(moving.into_iter().filter(|m| m.id != t.id));
            b1.add_tab_group_containing(&several);
        }
    });
    let b1 = b.clone();
    add_id(win, "group-move", move |arg| {
        let (id, group) = arg.split_once('|').unwrap_or((arg, ""));
        if let Some(t) = b1.tab(id) {
            let moving = b1.carried(&t);
            b1.move_many_to_group(&moving, (!group.is_empty()).then_some(group));
        }
    });
    let b1 = b.clone();
    add_id(win, "group-new-tab", move |id| b1.new_tab_in_group(id));
    let b1 = b.clone();
    add_id(win, "group-rename", move |id| {
        *b1.editing_group.borrow_mut() = Some(id.to_string());
        b1.tell(crate::browser::Event::Tabs);
    });
    let b1 = b.clone();
    add_id(win, "group-toggle", move |id| b1.toggle_tab_group(id));
    let b1 = b.clone();
    add_id(win, "group-colour", move |arg| {
        if let Some((id, n)) = arg.split_once('|') {
            b1.set_tab_group_colour(id, n.parse().unwrap_or(0));
        }
    });
    let b1 = b.clone();
    add_id(win, "group-ungroup", move |id| b1.remove_tab_group(id));
    let b1 = b.clone();
    add_id(win, "group-close", move |id| b1.close_tab_group(id));
    let b1 = b.clone();
    add_id(win, "pin-folder-toggle", move |id| b1.toggle_pin_folder(id));
    let b1 = b.clone();
    add_id(win, "pin-folder-delete", move |id| b1.delete_pin_folder(id));
    let b1 = b.clone();
    add(win, "live-folder-new-top", move || {
        crate::live_folders::ask(&b1, None)
    });
    let b1 = b.clone();
    add_id(win, "live-folder-new-in", move |id| {
        crate::live_folders::ask(&b1, Some(id))
    });
    let b1 = b.clone();
    add_id(win, "live-folder-refresh", move |id| {
        let space = b1.space.borrow().clone();
        crate::live_folders::refresh(id, &space)
    });
    let b1 = b.clone();
    add_id(win, "pin-folder-move", move |arg| {
        let (id, parent) = arg.split_once('|').unwrap_or((arg, ""));
        b1.move_pin_folder(id, (!parent.is_empty()).then_some(parent));
    });
    let b1 = b.clone();
    let wref = win.clone();
    add_id(win, "pin-folder-rename", move |id| {
        let Some(f) = b1.pin_folders().into_iter().find(|f| f.id == id) else {
            return;
        };
        let b2 = b1.clone();
        let id = id.to_string();
        crate::dialogs::ask_text(&wref, "Rename Folder", &f.name, move |name| {
            b2.rename_pin_folder(&id, name);
        });
    });
    let b1 = b.clone();
    add_id(win, "pin-everywhere", move |id| b1.share_everywhere(id));
    let b1 = b.clone();
    add_id(win, "pin-keep-here", move |id| b1.keep_here(id));
    let b1 = b.clone();
    add_id(win, "tab-close", move |id| b1.close(id));
    let b1 = b.clone();
    add_id(win, "tab-mute", move |id| {
        if let Some(t) = b1.tab(id) {
            t.set_muted(!t.muted.get());
        }
    });
    // Several tabs picked in the column: side by side, or closed as one act
    // (Browser.pairPickedTabs / closePickedTabs).
    let b1 = b.clone();
    add_id(win, "tabs-pair-picked", move |id| {
        b1.pair_picked_tabs(Some(id));
    });
    let b1 = b.clone();
    add(win, "tabs-close-picked", move || b1.close_picked_tabs());
    // Another window, or a new one: the tab goes as it is
    // (Browser.moveToWindow, TabBar's "Move to New Window").
    let b1 = b.clone();
    add_id(win, "tab-move-window", move |id| {
        if let Some(t) = b1.tab(id) {
            b1.move_to_window(&t, None);
        }
    });
    let b1 = b.clone();
    add_id(win, "tab-move-to-window", move |arg| {
        // "<tab id>|<the window's place in the list>".
        let Some((id, which)) = arg.rsplit_once('|') else {
            return;
        };
        let Ok(which) = which.parse::<usize>() else {
            return;
        };
        let Some(t) = b1.tab(id) else { return };
        if let Some(target) = all().get(which).map(|w| w.browser.clone()) {
            b1.move_to_window(&t, Some(&target));
        }
    });
    let b1 = b.clone();
    add_id(win, "tab-duplicate", move |id| {
        if let Some(a) = b1.tab(id).and_then(|t| t.address()) {
            b1.open(Some(&a), false);
        }
    });
    let b1 = b.clone();
    add_id(win, "tab-copy", move |id| {
        // One of several picked: every picked tab's address, one a line
        // (Browser.copySelectedTabLinks, the many-tab menu's Copy Addresses).
        let picked = b1.tab(id).is_some_and(|t| b1.is_picked_among_others(&t));
        let text = if picked {
            Some(b1.selected_tab_links().join("\n")).filter(|t| !t.is_empty())
        } else {
            b1.tab(id).and_then(|t| t.address())
        };
        if let (Some(a), Some(d)) = (text, gdk::Display::default()) {
            d.clipboard().set_text(&a);
        }
    });
    let b1 = b.clone();
    add_id(win, "tab-close-others", move |id| {
        let others: Vec<String> = b1
            .ordinary()
            .iter()
            .filter(|t| t.id != id)
            .map(|t| t.id.clone())
            .collect();
        b1.closing_together(crate::browser::CloseKind::Tabs, || {
            for o in others {
                b1.close(&o);
            }
        });
    });
    let b1 = b.clone();
    add_id(win, "tab-close-below", move |id| {
        let Some(tab) = b1.tab(id) else { return };
        let below = b1.tabs_below(&tab);
        b1.closing_together(crate::browser::CloseKind::Tabs, || {
            for t in below {
                b1.close(&t.id);
            }
        });
    });
    let b1 = b.clone();
    // The site card for the tab in front, from a command (Site
    // Information… in the menu bar, and the headless checks).
    add(win, "site-card", move || {
        if let Some(t) = b1.active()
            && crate::site_card::offers_site_information(&t)
        {
            b1.show_site_information(&t);
        }
    });
    let b1 = b.clone();
    // Site Information…: the site card, hung off the row or square the menu
    // came up on (SiteCard.swift).
    add_id(win, "tab-site-card", move |id| {
        if let Some(t) = b1.tab(id) {
            b1.show_site_information(&t);
        }
    });
    let b1 = b.clone();
    // Change Letter: the pin's square becomes a field of one character.
    add_id(win, "pin-letter", move |id| {
        if let Some(t) = b1.tab(id) {
            b1.edit_letter(&t);
        }
    });
    let b1 = b.clone();
    let wref = win.clone();
    add_id(win, "tab-rename", move |id| {
        let Some(tab) = b1.tab(id) else { return };
        // In the tab, where it's drawn with its title; else a small sheet.
        if b1.begin_tab_rename(&tab) {
            return;
        }
        let shown = tab.label();
        let b2 = b1.clone();
        crate::dialogs::ask_text(&wref, "Rename Tab", &shown.clone(), move |name| {
            b2.rename_from_sheet(&tab, &shown, name.trim())
        });
    });

    let b1 = b.clone();
    let wref = win.clone();
    add(win, "new-space", move || {
        let b2 = b1.clone();
        crate::dialogs::ask_text(&wref, "New Space", "", move |name| {
            let name = name.trim();
            b2.add_space(if name.is_empty() { "Space" } else { name }, true);
        });
    });
    let b1 = b.clone();
    let wref = win.clone();
    add_id(win, "space-rename", move |id| {
        let now = b1
            .spaces()
            .into_iter()
            .find(|s| s.id == id)
            .map(|s| s.name)
            .unwrap_or_default();
        let (b2, id) = (b1.clone(), id.to_string());
        crate::dialogs::ask_text(&wref, "Rename Space", &now, move |name| {
            b2.rename_space(&id, name.trim())
        });
    });
    let b1 = b.clone();
    add_id(win, "space-colour", move |arg| {
        if let Some((id, c)) = arg.split_once('|') {
            b1.set_space_colour(id, c.parse().unwrap_or(0));
        }
    });
    let b1 = b.clone();
    add_id(win, "space-look", move |_id| {
        crate::space_gradient::show_picker(&b1);
    });
    let b1 = b.clone();
    add_id(win, "space-icon", move |arg| {
        if let Some((id, icon)) = arg.split_once('|') {
            b1.set_space_icon(id, icon);
        }
    });
    let b1 = b.clone();
    add_id(win, "space-delete", move |id| b1.delete_space(id));
    // The dot's menu: every space, the one you're in ticked (SpaceMenu's
    // `checked: space.id == browser.spaceID`), as a radio over its id.
    let go = gio::SimpleAction::new_stateful(
        "space-go",
        Some(glib::VariantTy::STRING),
        &b.space().id.to_variant(),
    );
    let b1 = b.clone();
    go.connect_change_state(move |a, v| {
        if let Some(id) = v.and_then(|v| v.get::<String>()) {
            a.set_state(&id.to_variant());
            if b1.merges() {
                crate::one_window::join_space(&id, &b1);
            } else {
                b1.go_to_space(&id);
            }
        }
    });
    win.add_action(&go);
    let b1 = b.clone();
    add(win, "next-space", move || b1.step_space(1));
    let b1 = b.clone();
    add(win, "previous-space", move || b1.step_space(-1));
    for n in 1..=9 {
        let b1 = b.clone();
        add(win, &format!("space-{n}"), move || {
            b1.switch_space_index(n - 1)
        });
    }
    // The group menu's Move Group to Space (TabGroups.swift).
    let b1 = b.clone();
    add_id(win, "group-to-space", move |arg| {
        if let Some((group, space)) = arg.split_once('|') {
            b1.move_group_to_space(group, space);
        }
    });
    // The badge's menu: a profile chosen, and New Profile… (ProfileMenu).
    add_id(win, "profile-open", move |id| {
        crate::profiles::open(id);
    });
    let wref = win.clone();
    add(win, "profile-new", move || {
        crate::profile_badge::ask_new(&wref);
    });
    // Next Profile, Previous Profile and Profile 1–9 (Profiles.go/step).
    let b1 = b.clone();
    add(win, "next-profile", move || crate::profiles::step(1, &b1));
    let b1 = b.clone();
    add(win, "previous-profile", move || {
        crate::profiles::step(-1, &b1)
    });
    for n in 1..=9 {
        let b1 = b.clone();
        add(win, &format!("profile-{n}"), move || {
            crate::profiles::go(n - 1, &b1)
        });
    }

    let app = win.application().expect("app");
    keys(&app);
    // Settings › Shortcuts changed a key: the window's keys follow.
    crate::shortcuts::with(|s| {
        s.watch(move || {
            let app = app.clone();
            glib::idle_add_local_once(move || keys(&app));
        })
    });
}

/// The menus' keys as they stand (Shortcuts.swift), the tabs' numbers, and
/// the keys every Linux browser also takes.
fn keys(app: &gtk::Application) {
    for action in app.list_action_descriptions() {
        app.set_accels_for_action(&action, &[]);
    }
    crate::shortcuts::apply(app);
    for n in 1..=9 {
        let accels = crate::platform::keys::accels(&crate::shortcuts::KeyCombo::tab_number(n));
        let refs: Vec<&str> = accels.iter().map(String::as_str).collect();
        app.set_accels_for_action(&format!("win.tab-{n}"), &refs);
    }
    for (action, extra) in crate::platform::keys::EXTRA {
        let mut have: Vec<String> = app
            .accels_for_action(&format!("win.{action}"))
            .iter()
            .map(|g| g.to_string())
            .collect();
        have.extend(extra.iter().map(|s| s.to_string()));
        let refs: Vec<&str> = have.iter().map(String::as_str).collect();
        app.set_accels_for_action(&format!("win.{action}"), &refs);
    }
}

// Browser.announce and App.swift's `announcement`: a line that rises from
// the bottom, says one thing, and leaves (after 1.7 s, or 4 s for a file
// just saved, which it shows in the file manager when clicked).
thread_local! {
    static ANNOUNCED: std::cell::RefCell<Vec<(gtk::Box, gtk::Label, gtk::Label)>> = const { std::cell::RefCell::new(Vec::new()) };
    static ANNOUNCED_FILE: std::cell::RefCell<Option<std::path::PathBuf>> = const { std::cell::RefCell::new(None) };
    static HUSH: std::cell::RefCell<Option<gtk::glib::SourceId>> = const { std::cell::RefCell::new(None) };
    static LAST_ANNOUNCEMENT: std::cell::RefCell<Option<String>> = const { std::cell::RefCell::new(None) };
}

/// Whether the column is mid-slide, so the handler that keeps a pulled
/// width out of the way (`position_notify`) leaves the animation alone.
thread_local! {
    static SLIDING: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

fn sliding() -> bool {
    SLIDING.with(|s| s.get())
}

/// The column arriving beside the page or leaving it, on upstream's glide:
/// its width is tweened rather than switched, so the page is pushed over
/// instead of jumping (App.swift's `.animation(Motion.glide, value:
/// browser.prefs.sidebar)`).
fn slide_column(
    paned: &gtk::Paned,
    side: &impl IsA<gtk::Widget>,
    shown: bool,
    landed: impl Fn() + 'static,
) {
    let side = side.as_ref();
    let home = prefs::with(|p| p.column_width()) as f64;
    let Some(curve) = crate::design::motion::glide_curve() else {
        crate::motion_run::cancel(paned, "column");
        SLIDING.with(|s| s.set(false));
        side.set_visible(shown);
        paned.set_position(home as i32);
        landed();
        return;
    };
    if !side.get_visible() && !shown {
        landed();
        return;
    }
    SLIDING.with(|s| s.set(true));
    // The pane will not take a position under its first child's own least
    // width unless it may shrink it: while the column slides it may, and
    // the pull-to-resize behaviour comes back when it lands.
    paned.set_shrink_start_child(true);
    if !side.get_visible() {
        paned.set_position(0);
        side.set_visible(true);
    }
    let side = side.clone();
    crate::motion_run::run(
        paned,
        "column",
        Some(curve),
        paned.position() as f64,
        if shown { home } else { 0.0 },
        move |p, width| {
            p.set_position(width.round().max(0.0) as i32);
            if !shown && width <= 0.0 {
                side.set_visible(false);
            }
            if (width - if shown { home } else { 0.0 }).abs() < 0.5 {
                SLIDING.with(|s| s.set(false));
                p.set_shrink_start_child(false);
                landed();
            }
        },
    );
}

/// The strip across the top coming down out of the window's top edge, or
/// going back up it, its room growing or shrinking with it (App.swift's
/// `.transition(.move(edge: .top))` on Motion.glide).
pub(crate) fn glide_strip(
    room: &Rc<crate::page_hold::Room>,
    strip: &gtk::Widget,
    shown: bool,
    curve: Option<crate::motion_run::Curve>,
    landed: impl Fn() + 'static,
) {
    let at_rest = strip.get_visible() && room.fraction().is_none();
    if curve.is_none() || at_rest == shown && room.fraction().is_none() {
        crate::motion_run::cancel(&room.root, "strip");
        room.set_fraction(None);
        strip.set_visible(shown);
        landed();
        return;
    }
    let from = room
        .fraction()
        .unwrap_or(if strip.get_visible() { 1.0 } else { 0.0 });
    strip.set_visible(true);
    room.set_fraction(Some(from));
    let (room2, strip) = (room.clone(), strip.clone());
    crate::motion_run::run(
        &room.root,
        "strip",
        curve,
        from,
        if shown { 1.0 } else { 0.0 },
        move |_, f| {
            room2.set_fraction(Some(f));
            if (f - if shown { 1.0 } else { 0.0 }).abs() < 1e-3 {
                room2.set_fraction(None);
                strip.set_visible(shown);
                landed();
            }
        },
    );
}

/// The announcement coming up from the foot of the page and going back down
/// (App.swift: move(edge: .bottom) with opacity, on Motion.settle).
fn rise(line: &gtk::Box, shown: bool) {
    crate::motion_run::show_moved(
        line,
        shown,
        crate::motion_run::Edge::Bottom,
        crate::design::motion::settle_curve(),
    );
}

/// The line over one window's page.
fn announcement() -> gtk::Box {
    let line = gtk::Box::new(gtk::Orientation::Horizontal, 8);
    line.add_css_class("announcement");
    line.set_halign(gtk::Align::Center);
    line.set_valign(gtk::Align::End);
    line.set_margin_bottom(14);
    line.set_visible(false);
    let text = gtk::Label::new(None);
    let show = gtk::Label::new(Some("Show in Files"));
    show.add_css_class("muted");
    show.set_visible(false);
    line.append(&text);
    line.append(&show);
    let click = gtk::GestureClick::new();
    click.connect_released(|_, _, _, _| {
        if let Some(file) = ANNOUNCED_FILE.with(|f| f.borrow().clone()) {
            crate::platform::show_in_files(&file);
        }
    });
    line.add_controller(click);
    ANNOUNCED.with(|a| a.borrow_mut().push((line.clone(), text, show)));
    line
}

/// Says one thing at the foot of the page (Browser.announce).
pub fn announce(text: &str) {
    announce_file(text, None)
}

pub fn announce_file(text: &str, file: Option<std::path::PathBuf>) {
    let long = file.is_some();
    LAST_ANNOUNCEMENT.with(|l| *l.borrow_mut() = Some(text.to_string()));
    ANNOUNCED_FILE.with(|f| *f.borrow_mut() = file);
    ANNOUNCED.with(|a| {
        for (line, label, show) in a.borrow().iter() {
            label.set_text(text);
            show.set_visible(long);
            rise(line, true);
        }
    });
    HUSH.with(|h| {
        if let Some(id) = h.borrow_mut().take() {
            id.remove();
        }
        let id = gtk::glib::timeout_add_local_once(
            std::time::Duration::from_millis(if long { 4000 } else { 1700 }),
            || {
                HUSH.with(|h| h.borrow_mut().take());
                LAST_ANNOUNCEMENT.with(|l| *l.borrow_mut() = None);
                ANNOUNCED_FILE.with(|f| *f.borrow_mut() = None);
                ANNOUNCED.with(|a| {
                    for (line, _, _) in a.borrow().iter() {
                        rise(line, false);
                    }
                })
            },
        );
        *h.borrow_mut() = Some(id);
    });
}

/// What the line says now, if anything (Browser.announcement).
#[allow(dead_code)]
pub fn announcement_text() -> Option<String> {
    LAST_ANNOUNCEMENT.with(|l| l.borrow().clone())
}

#[cfg(test)]
mod tests {
    /// ⌘N (Browsers.newWindow): Ctrl+N runs New Window, and the new window
    /// opens at the space of the window in front, or the first space with
    /// none.
    #[test]
    fn new_window_is_ctrl_n_at_the_front_space() {
        let command = crate::shortcuts::Command::named("file.newWindow").expect("New Window");
        assert!(command.runs(), "New Window runs");
        assert!(matches!(
            command.run,
            crate::shortcuts::Run::Action("new-window")
        ));
        assert_eq!(
            command.default_key(),
            Some(crate::shortcuts::KeyCombo::cmd("n"))
        );
        assert_eq!(super::new_window_space(None), crate::session::FIRST_SPACE);
        let front = crate::browser::Browser::new("work");
        assert_eq!(super::new_window_space(Some(&front)), "work");
    }

    /// Ctrl+T or Ctrl+Shift+N in a window that is out of sight comes back
    /// first — one the launcher made hidden; never one tucked behind
    /// another profile's (Browser.comeBackIfShut).
    #[test]
    fn a_shut_window_comes_back_for_a_new_tab() {
        assert!(super::comes_back(false, false), "hidden: it comes back");
        assert!(!super::comes_back(true, false), "on screen already");
        assert!(!super::comes_back(false, true), "tucked: it stays tucked");
    }

    /// A window closing hands its small windows to the oldest other open
    /// window of its profile (Browsers.retire's heir), never a gone one.
    #[test]
    fn the_heir_is_the_oldest_open_window_of_the_profile() {
        crate::move_picked::tests::on_webkit(|| {
            let closing = crate::browser::Browser::new("test-heir-closing");
            let gone = crate::browser::Browser::new("test-heir-gone");
            gone.retired.set(true);
            let open = crate::browser::Browser::new("test-heir-open");
            let later = crate::browser::Browser::new("test-heir-later");
            let heir = super::heir_of(&closing, &[gone, open.clone(), later]);
            assert!(heir.is_some_and(|h| std::rc::Rc::ptr_eq(&h, &open)));
            assert!(super::heir_of(&closing, &[]).is_none(), "none open: none");
        });
    }
}
