//! Port of Welcome.swift: the first time. Four short pages over the
//! window, in the app's own language: what this is, what to bring over,
//! how to hold it, and whether links from other apps should come here —
//! and a fifth, until an email has been given once, offering the iPhone
//! beta and news by email (opt_in.rs). Nothing is asked twice, and every
//! page can be skipped.
//!
//! Dropped with the Mac: the first page's Sync with iCloud and Handoff
//! card (SyncDefault.swift, ICloudSync.swift — see DROPPED.md), so the
//! first page is the mark, the name and the line. Chromium.unreadable()'s
//! keychain trouble has no Linux side either: the keyring either answers or
//! it doesn't, and the bring says so then.

use crate::plate;
use crate::prefs;
use gtk::prelude::*;
use std::cell::{Cell, RefCell};
use std::rc::Rc;

/// What a tab wears in the two small pictures, as Tabs wear has it.
const LETTERS: [&str; 4] = ["G", "M", "Y", "W"];
/// The tints where a site's own icon would be.
const TINTS: [(f64, f64, f64); 4] = [
    (0.90, 0.22, 0.21),
    (0.20, 0.47, 0.96),
    (0.22, 0.66, 0.33),
    (0.98, 0.58, 0.11),
];

/// A few things worth knowing, as upstream writes them: the keys go
/// through platform::keys::said, so each is named as this keyboard
/// presses it.
const KEYS: [(&str, &str); 13] = [
    ("⌘T", "A new tab. Type a place, or words to search."),
    ("⌘K", "Every open tab, by name."),
    (
        "⌘,",
        "Settings, including passwords and updates. ⌘F there finds any setting.",
    ),
    (
        "⌃1",
        "Spaces: separate tabs and sign-ins. Turn them on in Settings › Spaces & Pins, or Set Up Like Arc there.",
    ),
    (
        "⌥⌘N",
        "Split a page in two, ⌥-click a tab to put it beside the page, or drag a tab onto a page; ⌃⌘← and ⌃⌘→ go from one page to the other, and ⌥⌘N again puts them apart.",
    ),
    (
        "⌘O",
        "Links from other apps open in a small window; ⌘O keeps one as a tab. Settings › Browsing.",
    ),
    (
        "⌘L",
        "Suggestions from your search engine as you type — off until you turn them on in Settings › Browsing.",
    ),
    (
        "⌘",
        "Held, it can show each tab's number for ⌘1–9. Settings › Tabs.",
    ),
    (
        "⌘,",
        "A painted wall behind the blank tab, if you want one — Settings › Themes. Off until you choose.",
    ),
    ("⌘1", "Pressed again on its pin, back to where you were."),
    (
        "⇧⌘P",
        "Float a video in Search's window, or in the compositor's picture in picture. Settings › Browsing.",
    ),
    (
        "⌃-click",
        "Claude or ChatGPT in a side panel beside the page: right-click a tab › Open in Side Panel, or View › Side Panel.",
    ),
    ("⌘Q", "Search can ask before it quits. Settings › General."),
];

/// What the welcome is holding while it is up.
struct State {
    page: Cell<usize>,
    /// Read once: the email page stays to the end once it is there, for
    /// its thanks.
    offers_email: bool,
    // Bringing things over. None until one is picked, which means the
    // first.
    source: RefCell<Option<crate::import_panel::Which>>,
    wants_passwords: Cell<bool>,
    wants_history: Cell<bool>,
    wants_bookmarks: Cell<bool>,
    bringing: Cell<bool>,
    brought: RefCell<Option<String>>,
    // The default browser.
    is_default: Cell<bool>,
    asked: Cell<bool>,
    /// Set Up Like Arc from the welcome: what it turned on, for its line
    /// and Undo. Nothing changes unless it is pressed.
    arc_said: RefCell<Option<String>>,
}

impl State {
    fn pages(&self) -> usize {
        if self.offers_email { 5 } else { 4 }
    }
}

/// The welcome over one window, hidden until it is wanted.
pub fn panel(browser: &crate::browser::BrowserRef) -> gtk::Widget {
    let state = Rc::new(State {
        page: Cell::new(0),
        offers_email: crate::opt_in::offered(crate::store::settings()),
        source: RefCell::new(None),
        wants_passwords: Cell::new(true),
        wants_history: Cell::new(true),
        wants_bookmarks: Cell::new(true),
        bringing: Cell::new(false),
        brought: RefCell::new(None),
        is_default: Cell::new(crate::links::is_default()),
        asked: Cell::new(false),
        arc_said: RefCell::new(None),
    });

    let root = gtk::Box::new(gtk::Orientation::Vertical, 0);
    root.add_css_class("welcome");
    root.set_hexpand(true);
    root.set_vexpand(true);
    root.set_visible(!prefs::with(|p| p.welcomed()));

    let held = gtk::ScrolledWindow::new();
    held.set_policy(gtk::PolicyType::Never, gtk::PolicyType::Automatic);
    held.set_vexpand(true);
    let middle = gtk::Box::new(gtk::Orientation::Vertical, 0);
    middle.set_valign(gtk::Align::Center);
    middle.set_halign(gtk::Align::Center);
    middle.set_margin_top(40);
    middle.set_margin_bottom(40);
    middle.set_margin_start(40);
    middle.set_margin_end(40);
    middle.set_size_request(520, -1);
    let pages = gtk::Overlay::new();
    middle.append(&pages);
    held.set_child(Some(&middle));
    root.append(&held);

    let foot = gtk::Box::new(gtk::Orientation::Horizontal, 14);
    foot.add_css_class("welcome-foot");
    foot.set_margin_start(40);
    foot.set_margin_end(40);
    foot.set_margin_bottom(40);
    root.append(&foot);

    PANELS.with(|p| p.borrow_mut().push(root.clone()));

    let draw: Rc<RefCell<Option<Rc<dyn Fn()>>>> = Rc::new(RefCell::new(None));
    let redraw = {
        let draw = draw.clone();
        move || {
            if let Some(d) = draw.borrow().clone() {
                d()
            }
        }
    };

    let paint: Rc<dyn Fn()> = {
        let (pages, foot, state, browser, root) = (
            pages.clone(),
            foot.clone(),
            state.clone(),
            browser.clone(),
            root.clone(),
        );
        let redraw = redraw.clone();
        let last_page = Cell::new(state.page.get());
        let travel = Rc::new(Cell::new(0));
        let offset = travel.clone();
        pages.connect_get_child_position(move |overlay, _| {
            Some(gtk::gdk::Rectangle::new(-offset.get(), 0, overlay.width(), overlay.height()))
        });
        Rc::new(move || {
            while let Some(c) = foot.first_child() {
                foot.remove(&c);
            }
            let page: gtk::Widget = match state.page.get() {
                0 => welcome_page(),
                1 => bring(&state, &browser, redraw.clone()),
                2 => hold(&state, redraw.clone()),
                3 => links(&state, redraw.clone()),
                _ => {
                    let b = browser.clone();
                    crate::opt_in::welcome_page(move |url| {
                        b.open(Some(url), false);
                    })
                }
            };
            crate::motion_run::cancel(&pages, "page");
            while let Some(c) = pages.last_child() {
                if pages.child().as_ref() == Some(&c) { break; }
                pages.remove_overlay(&c);
            }
            let old = pages.child();
            pages.set_child(Some(&page));
            let before = last_page.replace(state.page.get());
            if let Some(old) = old && before != state.page.get() {
                let direction = if before < state.page.get() { 1.0 } else { -1.0 };
                old.set_can_target(false);
                pages.add_overlay(&old);
                let incoming = crate::motion_run::Transform::new(&page);
                let travel = travel.clone();
                crate::motion_run::run(&pages, "page", crate::design::motion::glide_curve(), 0.0, 1.0,
                    move |pages, value| {
                        incoming.translate(40.0 * direction * (1.0 - value), 0.0);
                        travel.set((40.0 * direction * value).round() as i32);
                        old.set_opacity((1.0 - value).clamp(0.0, 1.0));
                        page.set_opacity(value.clamp(0.0, 1.0));
                        pages.queue_allocate();
                        if value == 1.0 { pages.remove_overlay(&old); }
                    });
            }
            for piece in foot_pieces(&state, &root, redraw.clone()) {
                foot.append(&piece);
            }
        })
    };
    *draw.borrow_mut() = Some(paint.clone());
    paint();
    root.upcast()
}

/// Up when nothing has been seen yet, and away once it is left.
pub fn wanted() -> bool {
    !prefs::with(|p| p.welcomed())
}

thread_local! {
    /// The welcome over each window, for Search › Welcome…
    /// (Browser.welcoming).
    static PANELS: RefCell<Vec<gtk::Box>> = const { RefCell::new(Vec::new()) };
}

/// Search › Welcome…: the four pages again, from the first.
pub fn show_again() {
    PANELS.with(|p| {
        if let Some(panel) = p.borrow().last() {
            crate::motion_run::fade_visible(panel, true, crate::design::motion::settle_curve());
        }
    });
}

fn finish(root: &gtk::Box) {
    prefs::with(|p| p.set_welcomed(true));
    crate::motion_run::fade_visible(root, false, crate::design::motion::settle_curve());
}

// MARK: - the pages

fn heading(title: &str, line: &str) -> gtk::Box {
    let column = gtk::Box::new(gtk::Orientation::Vertical, 8);
    let head = gtk::Label::new(Some(title));
    head.add_css_class("welcome-heading");
    head.set_xalign(0.0);
    head.set_wrap(true);
    column.append(&head);
    let words = gtk::Label::new(Some(line));
    words.add_css_class("welcome-line");
    words.set_xalign(0.0);
    words.set_wrap(true);
    column.append(&words);
    column
}

fn welcome_page() -> gtk::Widget {
    let column = gtk::Box::new(gtk::Orientation::Vertical, 22);
    column.set_halign(gtk::Align::Center);
    // The mark alone, at the height the page wants — no plate behind it,
    // the same as everywhere else it's drawn.
    let mark = gtk::DrawingArea::new();
    // Upstream's Plate(size: 72): the mark at 0.56 of that height, as
    // wide as its own canvas makes it.
    let high = 72.0 * 0.56;
    mark.set_content_height(high as i32);
    mark.set_content_width(
        (high * crate::design::logomark::CANVAS.0 / crate::design::logomark::CANVAS.1).ceil()
            as i32,
    );
    mark.set_halign(gtk::Align::Center);
    mark.set_draw_func(|_, cr, w, h| {
        let ink = crate::design::palette::INK.get(crate::style::dark());
        cr.set_source_rgba(ink.0, ink.1, ink.2, ink.3);
        crate::design::logomark::draw(cr, 0.0, 0.0, f64::from(w), f64::from(h));
        let _ = cr.fill();
    });
    column.append(&mark);
    let name = gtk::Label::new(Some("Search"));
    name.add_css_class("welcome-name");
    column.append(&name);
    let line = gtk::Label::new(Some(
        "A browser with nothing in the way. Four megabytes, the engine already on your computer, and as little around the page as we could manage.",
    ));
    line.add_css_class("welcome-line");
    line.set_wrap(true);
    line.set_justify(gtk::Justification::Center);
    line.set_size_request(400, -1);
    column.append(&line);
    column.upcast()
}

fn bring(
    state: &Rc<State>,
    browser: &crate::browser::BrowserRef,
    redraw: impl Fn() + Clone + 'static,
) -> gtk::Widget {
    let column = gtk::Box::new(gtk::Orientation::Vertical, 22);
    column.append(&heading(
        "Bring things over.",
        "Passwords go into your keyring, bookmarks into the menu, and history means the address field already knows where you go. Nothing in the other browser changes.",
    ));

    let sources = crate::import_panel::installed();
    if sources.is_empty() {
        let none = plate::foot_text(
            "No other browser found on this computer — nothing to bring.",
            true,
        );
        none.set_xalign(0.0);
        none.set_wrap(true);
        column.append(&none);
    } else {
        let now = state
            .source
            .borrow()
            .clone()
            .unwrap_or_else(|| sources[0].clone());
        let inner = gtk::Box::new(gtk::Orientation::Vertical, 14);
        if sources.len() > 1 {
            let row = gtk::Box::new(gtk::Orientation::Horizontal, 0);
            row.add_css_class("linked");
            row.add_css_class("segmented");
            row.set_halign(gtk::Align::Start);
            let mut first: Option<gtk::ToggleButton> = None;
            for which in &sources {
                let b = gtk::ToggleButton::with_label(which.name());
                b.set_active(*which == now);
                if let Some(head) = &first {
                    b.set_group(Some(head));
                    b.set_active(*which == now);
                } else {
                    first = Some(b.clone());
                }
                let (state, which, again) = (state.clone(), which.clone(), redraw.clone());
                b.connect_toggled(move |b| {
                    if b.is_active() && *state.source.borrow() != Some(which.clone()) {
                        *state.source.borrow_mut() = Some(which.clone());
                        *state.brought.borrow_mut() = None;
                        again();
                    }
                });
                row.append(&b);
            }
            inner.append(&row);
        } else {
            let from = plate::foot_text(&format!("From {}", now.name()), false);
            from.set_xalign(0.0);
            inner.append(&from);
        }

        // What can come from it at all; spaces and open tabs are in the
        // full panel (search://import).
        let seen = crate::import_panel::preview(&now, None);
        let can = plate::foot_text(
            &format!(
                "{} can bring: {}",
                now.name(),
                crate::import_panel::detail(&now, &seen).to_lowercase()
            ),
            true,
        );
        can.set_xalign(0.0);
        can.set_wrap(true);
        inner.append(&can);

        if now.imports_passwords() {
            inner.append(&choice(
                "Passwords",
                "The keyring is asked once for that browser's word",
                state.wants_passwords.get(),
                {
                    let state = state.clone();
                    move |on| state.wants_passwords.set(on)
                },
            ));
        } else {
            let no = plate::foot_text(
                &format!("Passwords from {} aren't supported yet.", now.name()),
                false,
            );
            no.set_xalign(0.0);
            no.set_wrap(true);
            inner.append(&no);
        }
        inner.append(&choice(
            "Bookmarks",
            "Folders and all, behind the bookmark button",
            state.wants_bookmarks.get(),
            {
                let state = state.clone();
                move |on| state.wants_bookmarks.set(on)
            },
        ));
        inner.append(&choice(
            "History",
            "The last few thousand places, for finishing addresses",
            state.wants_history.get(),
            {
                let state = state.clone();
                move |on| state.wants_history.set(on)
            },
        ));
        column.append(&inner);

        let row = gtk::Box::new(gtk::Orientation::Horizontal, 12);
        let anything = (now.imports_passwords() && state.wants_passwords.get())
            || state.wants_history.get()
            || state.wants_bookmarks.get();
        let go = {
            let (state, browser, which, seen, again) = (
                state.clone(),
                browser.clone(),
                now.clone(),
                seen.clone(),
                redraw.clone(),
            );
            plate::pill(
                if state.bringing.get() {
                    "Bringing…"
                } else {
                    "Bring them in"
                },
                true,
                move || {
                    bring_all(&state, &browser, &which, &seen);
                    again();
                },
            )
        };
        go.set_sensitive(!state.bringing.get() && state.brought.borrow().is_none() && anything);
        row.append(&go);
        if let Some(said) = state.brought.borrow().clone() {
            let line = plate::foot_text(&said, false);
            line.set_wrap(true);
            row.append(&line);
        }
        column.append(&row);
    }

    // A browser on another computer, one Search can't read: what it
    // exported, bookmarks or passwords.
    let b = browser.clone();
    let again = redraw;
    column.append(&plate::pill(
        "From a file another browser exported…",
        false,
        move || {
            let again = again.clone();
            crate::import_panel::choose_file(&b, move || again());
        },
    ));
    column.upcast()
}

/// Upstream's Choice: a title, the line under it, and a switch.
fn choice(title: &str, detail: &str, on: bool, then: impl Fn(bool) + 'static) -> gtk::Widget {
    let s = gtk::Switch::new();
    s.set_active(on);
    s.set_valign(gtk::Align::Center);
    s.connect_state_set(move |_, on| {
        then(on);
        gtk::glib::Propagation::Proceed
    });
    plate::line(title, Some(detail), Some(s.upcast_ref())).upcast()
}

fn bring_all(
    state: &Rc<State>,
    browser: &crate::browser::BrowserRef,
    which: &crate::import_panel::Which,
    seen: &crate::import_panel::Preview,
) {
    state.bringing.set(true);
    let said = crate::import_panel::bring(
        browser,
        which,
        None,
        crate::import_panel::Wants {
            passwords: state.wants_passwords.get(),
            bookmarks: state.wants_bookmarks.get(),
            history: state.wants_history.get(),
            tabs: false,
            spaces: false,
        },
        seen,
    );
    state.bringing.set(false);
    // Upstream calls browser.relist() here; the panels in this port
    // listen for what a bring added and draw themselves again.
    *state.brought.borrow_mut() = Some(
        said.iter()
            .map(|s| s.text.clone())
            .collect::<Vec<_>>()
            .join(" · "),
    );
}

fn hold(state: &Rc<State>, redraw: impl Fn() + Clone + 'static) -> gtk::Widget {
    let column = gtk::Box::new(gtk::Orientation::Vertical, 22);
    column.append(&heading(
        "Two ways to hold it.",
        &crate::platform::keys::said(
            "Titles down the side, or across the top. The grey slides to the tab you pick either way, and you can change your mind with ⇧⌘S.",
        ),
    ));
    let ways = gtk::Box::new(gtk::Orientation::Horizontal, 12);
    let glyph = prefs::with(|p| p.glyph());
    let side = prefs::with(|p| p.sidebar());
    for (title, sidebar) in [("Sidebar", true), ("Tab strip", false)] {
        let again = redraw.clone();
        ways.append(&way(title, sidebar, glyph, side == sidebar, move || {
            prefs::with(|p| p.set_sidebar(sidebar));
            again();
        }));
    }
    column.append(&ways);

    let wear = gtk::Box::new(gtk::Orientation::Horizontal, 12);
    let says = plate::foot_text("Tabs wear", false);
    wear.append(&says);
    let row = gtk::Box::new(gtk::Orientation::Horizontal, 0);
    row.add_css_class("linked");
    row.add_css_class("segmented");
    let mut first: Option<gtk::ToggleButton> = None;
    for g in prefs::Glyph::ALL.iter().copied() {
        let b = gtk::ToggleButton::with_label(g.title());
        b.set_active(g == glyph);
        if let Some(head) = &first {
            b.set_group(Some(head));
            b.set_active(g == glyph);
        } else {
            first = Some(b.clone());
        }
        let again = redraw.clone();
        b.connect_toggled(move |b| {
            if b.is_active() && prefs::with(|p| p.glyph()) != g {
                prefs::with(|p| p.set_glyph(g));
                again();
            }
        });
        row.append(&b);
    }
    wear.append(&row);
    column.append(&wear);
    column.append(&arc_card(state, redraw));
    column.upcast()
}

/// Coming from Arc? One button for Arc's way (LikeArc), optional like
/// everything here: Continue goes on without it.
fn arc_card(state: &Rc<State>, redraw: impl Fn() + Clone + 'static) -> gtk::Widget {
    let row = gtk::Box::new(gtk::Orientation::Horizontal, 14);
    row.add_css_class("welcome-card");
    let words = gtk::Box::new(gtk::Orientation::Vertical, 3);
    words.set_hexpand(true);
    let head = gtk::Label::new(Some("Coming from Arc?"));
    head.add_css_class("welcome-card-title");
    head.set_xalign(0.0);
    words.append(&head);
    let said = state.arc_said.borrow().clone();
    let line = gtk::Label::new(Some(said.as_deref().unwrap_or(
        "Tabs on the left, spaces, pinned rows, and Arc's habits: tabs that close after 12 hours, peek, the floating video.",
    )));
    line.add_css_class("welcome-card-line");
    line.set_xalign(0.0);
    line.set_wrap(true);
    words.append(&line);
    row.append(&words);

    if said.is_some() && crate::settings::like_arc_undoable() {
        let (state, again) = (state.clone(), redraw.clone());
        row.append(&plate::pill("Undo", false, move || {
            crate::settings::like_arc_undo();
            *state.arc_said.borrow_mut() = None;
            again();
        }));
    } else if crate::settings::looks_like_arc() {
        if said.is_none() {
            row.append(&plate::foot_text("Set up like Arc", true));
        }
    } else {
        let (state, again) = (state.clone(), redraw);
        row.append(&plate::pill("Set Up Like Arc", false, move || {
            let changed = crate::settings::like_arc_set_up();
            *state.arc_said.borrow_mut() = Some(crate::settings::like_arc_said(&changed));
            again();
        }));
    }
    row.upcast()
}

fn links(state: &Rc<State>, redraw: impl Fn() + Clone + 'static) -> gtk::Widget {
    let column = gtk::Box::new(gtk::Orientation::Vertical, 22);
    column.append(&heading(
        "Links from other apps.",
        "A click in Mail, in Slack, in a PDF — your desktop sends it to whichever browser is the default. It can be this one.",
    ));
    let row = gtk::Box::new(gtk::Orientation::Horizontal, 12);
    if state.is_default.get() {
        let yes = gtk::Label::new(Some("✓  Search is the default browser"));
        yes.add_css_class("welcome-default");
        row.append(&yes);
    } else {
        let (held, again) = (state.clone(), redraw.clone());
        row.append(&plate::pill("Make Search the default", true, move || {
            let state = held.clone();
            state.asked.set(true);
            let (state, again) = (state.clone(), again.clone());
            crate::links::become_default(move |_| {
                state.is_default.set(crate::links::is_default());
                again();
            });
        }));
        if state.asked.get() && !state.is_default.get() {
            let waiting = plate::foot_text("The desktop asks in its own dialog", true);
            row.append(&waiting);
        }
    }
    column.append(&row);

    let knowing = gtk::Box::new(gtk::Orientation::Vertical, 8);
    let caption = plate::caption("A FEW THINGS WORTH KNOWING");
    caption.set_xalign(0.0);
    knowing.append(&caption);
    for (keys, what) in KEYS {
        knowing.append(&key_line(keys, what));
    }
    if crate::settings::AI_SHIPPED {
        knowing.append(&key_line(
            "⌘,",
            "AI summaries and questions about a page — off until you turn it on in Settings › AI.",
        ));
    }
    column.append(&knowing);
    column.upcast()
}

fn key_line(keys: &str, what: &str) -> gtk::Widget {
    let row = gtk::Box::new(gtk::Orientation::Horizontal, 10);
    let key = gtk::Label::new(Some(&crate::platform::keys::said(keys)));
    key.add_css_class("welcome-key");
    key.set_xalign(0.0);
    key.set_valign(gtk::Align::Start);
    key.set_size_request(44, -1);
    row.append(&key);
    let words = gtk::Label::new(Some(&crate::platform::keys::said(what)));
    words.add_css_class("welcome-line");
    words.set_xalign(0.0);
    words.set_wrap(true);
    words.set_hexpand(true);
    row.append(&words);
    row.upcast()
}

/// One of the two ways, as a small drawing of the window.
fn way(
    title: &str,
    sidebar: bool,
    glyph: prefs::Glyph,
    chosen: bool,
    pick: impl Fn() + 'static,
) -> gtk::Widget {
    let column = gtk::Box::new(gtk::Orientation::Vertical, 10);
    let picture = gtk::DrawingArea::new();
    picture.set_content_width(190);
    picture.set_content_height(110);
    picture.set_draw_func(move |_, cr, w, h| {
        let dark = crate::style::dark();
        let (w, h) = (f64::from(w), f64::from(h));
        let ground = crate::design::palette::GROUND.get(dark);
        let wash = crate::design::palette::WASH.get(dark);
        let hover = crate::design::palette::HOVER.get(dark);
        let hair = crate::design::palette::HAIRLINE.get(dark);
        let faint = crate::design::palette::FAINT.get(dark);
        let ink = crate::design::palette::INK.get(dark);
        cr.set_source_rgba(ground.0, ground.1, ground.2, ground.3);
        let _ = cr.paint();
        let dot = |cr: &cairo::Context, x: f64, y: f64| {
            cr.set_source_rgba(faint.0, faint.1, faint.2, faint.3);
            cr.arc(x, y, 2.5, 0.0, std::f64::consts::TAU);
            let _ = cr.fill();
        };
        let bar = |cr: &cairo::Context, x: f64, y: f64, bw: f64, bh: f64, first: bool| {
            let c = if first { wash } else { hover };
            cr.set_source_rgba(c.0, c.1, c.2, c.3);
            cr.rectangle(x, y, bw, bh);
            let _ = cr.fill();
        };
        let wearing = |cr: &cairo::Context, x: f64, y: f64, tab: usize| {
            if glyph == prefs::Glyph::Icons {
                let t = TINTS[tab];
                cr.set_source_rgba(t.0, t.1, t.2, 0.7);
            } else {
                cr.set_source_rgba(ink.0, ink.1, ink.2, 0.06);
            }
            cr.rectangle(x, y, 10.0, 10.0);
            let _ = cr.fill();
            if glyph == prefs::Glyph::Letters {
                cr.set_source_rgba(0.55, 0.55, 0.55, 1.0);
                cr.select_font_face("sans", cairo::FontSlant::Normal, cairo::FontWeight::Bold);
                cr.set_font_size(6.5);
                cr.move_to(x + 2.5, y + 7.5);
                let _ = cr.show_text(LETTERS[tab]);
            }
        };
        if sidebar {
            cr.set_source_rgba(hair.0, hair.1, hair.2, hair.3);
            cr.rectangle(62.0, 0.0, 1.0, h);
            let _ = cr.fill();
            for (i, x) in [12.0, 22.0, 32.0].iter().enumerate() {
                let _ = i;
                dot(cr, *x, 13.0);
            }
            for i in 0..4 {
                let y = 26.0 + i as f64 * 12.0;
                wearing(cr, 8.0, y, i);
                bar(cr, 21.0, y + 1.0, 33.0, 8.0, i == 0);
            }
        } else {
            for x in [12.0, 22.0, 32.0] {
                dot(cr, x, 13.0);
            }
            for i in 0..4 {
                let x = 46.0 + i as f64 * 40.0;
                wearing(cr, x, 8.0, i);
                bar(cr, x + 13.0, 9.0, 24.0, 8.0, i == 0);
            }
        }
        cr.set_source_rgba(hair.0, hair.1, hair.2, hair.3);
        cr.set_line_width(1.0);
        cr.rectangle(0.5, 0.5, w - 1.0, h - 1.0);
        let _ = cr.stroke();
    });
    picture.add_css_class("welcome-way-picture");
    column.append(&picture);
    let name = gtk::Label::new(Some(title));
    name.add_css_class("welcome-way-name");
    if chosen {
        name.add_css_class("on");
    }
    column.append(&name);
    let button = gtk::Button::new();
    button.add_css_class("welcome-way");
    button.add_css_class("flat");
    if chosen {
        button.add_css_class("on");
    }
    button.set_child(Some(&column));
    button.connect_clicked(move |_| pick());
    button.upcast()
}

// MARK: - the bottom edge

fn foot_pieces(
    state: &Rc<State>,
    root: &gtk::Box,
    redraw: impl Fn() + Clone + 'static,
) -> Vec<gtk::Widget> {
    let mut out: Vec<gtk::Widget> = vec![];
    let dots = gtk::Box::new(gtk::Orientation::Horizontal, 6);
    for i in 0..state.pages() {
        let dot = gtk::DrawingArea::new();
        dot.set_content_width(6);
        dot.set_content_height(6);
        dot.set_valign(gtk::Align::Center);
        let here = i == state.page.get();
        dot.set_draw_func(move |_, cr, w, h| {
            let dark = crate::style::dark();
            let c = if here {
                crate::design::palette::INK.get(dark)
            } else {
                crate::design::palette::FAINT.get(dark)
            };
            cr.set_source_rgba(c.0, c.1, c.2, if here { c.3 } else { c.3 * 0.6 });
            cr.arc(
                f64::from(w) / 2.0,
                f64::from(h) / 2.0,
                3.0,
                0.0,
                std::f64::consts::TAU,
            );
            let _ = cr.fill();
        });
        dots.append(&dot);
    }
    out.push(dots.upcast());

    let gap = gtk::Box::new(gtk::Orientation::Horizontal, 0);
    gap.set_hexpand(true);
    out.push(gap.upcast());

    if state.page.get() > 0 {
        let (state, again) = (state.clone(), redraw.clone());
        let back = plate::quick("Back", move || {
            state.page.set(state.page.get() - 1);
            again();
        });
        out.push(back.upcast());
    }
    if state.page.get() < state.pages() - 1 {
        let r = root.clone();
        let skip = plate::quick("Skip", move || finish(&r));
        out.push(skip.upcast());
    }
    let last = state.page.get() >= state.pages() - 1;
    let (state, r, again) = (state.clone(), root.clone(), redraw);
    let go = plate::pill(
        if last { "Start browsing" } else { "Continue" },
        true,
        move || {
            if state.page.get() < state.pages() - 1 {
                state.page.set(state.page.get() + 1);
                again();
            } else {
                finish(&r);
            }
        },
    );
    out.push(go.upcast());
    out
}

#[cfg(test)]
mod tests {
    /// Four pages, or five while the email page is still offered, and the
    /// welcome is up until it is left.
    #[test]
    fn five_pages_while_the_email_page_is_offered() {
        let state = super::State {
            page: std::cell::Cell::new(0),
            offers_email: true,
            source: std::cell::RefCell::new(None),
            wants_passwords: std::cell::Cell::new(true),
            wants_history: std::cell::Cell::new(true),
            wants_bookmarks: std::cell::Cell::new(true),
            bringing: std::cell::Cell::new(false),
            brought: std::cell::RefCell::new(None),
            is_default: std::cell::Cell::new(false),
            asked: std::cell::Cell::new(false),
            arc_said: std::cell::RefCell::new(None),
        };
        assert_eq!(state.pages(), 5);
        let four = super::State {
            offers_email: false,
            ..state
        };
        assert_eq!(four.pages(), 4);
    }

    /// Every key line is named as this keyboard presses it: no ⌘ left.
    #[test]
    fn the_keys_are_said_the_way_this_keyboard_presses_them() {
        for (keys, what) in super::KEYS {
            let said = crate::platform::keys::said(keys);
            assert!(!said.contains('⌘'), "{keys} → {said}");
            assert!(!crate::platform::keys::said(what).contains('⌘'), "{what}");
        }
    }
}
