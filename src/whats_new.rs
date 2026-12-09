//! Port of WhatsNew.swift: what's new, once, after an update.
//!
//! New features start off, so someone who never opens Settings never meets
//! them. The first time a newer version opens, a small card shows its new
//! switches, each with a line of what it does and the switch itself, and —
//! so nothing gets lost — the switches from earlier versions that are still
//! off. Nothing else: few words. Closed, it doesn't come back for that
//! version. Not after a fresh install: the welcome is for that. Every
//! version's notes are in Settings › About › What's New…
//!
//! A release edits `TOGGLES` (its new switches, marked with its version),
//! and `releases`/`notes`, which come from upstream's own file through
//! upstream-map/whats_new.py into assets/whats-new.json.
//!
//! Dropped with the Mac: the two leading switches, Sync with iCloud and
//! Handoff (ICloudSync.swift, SyncDefault.swift, DROPPED.md), and Your
//! Apple passwords. The `lead` field stays, since a later release can lead
//! with a switch of its own.

use crate::plate;
use crate::prefs;
use gtk::prelude::*;
use std::cell::RefCell;
use std::rc::Rc;

/// What a switch on the card reads and writes. Most are one setting, by
/// upstream's own key; the rest are the derived ones upstream writes with a
/// closure.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Knob {
    /// One switch, by its settings key.
    Key(&'static str),
    /// The sidebar, on the right.
    SidebarRight,
    /// A sidebar that hides.
    SidebarHides,
    /// Float the video when you switch apps.
    FloatAway,
    /// Pages at 120 Hz.
    FastPages,
    /// Pins keep their site (the home and peek keys as one).
    PinsKeepSite,
}

impl Knob {
    pub fn get(self) -> bool {
        match self {
            Knob::Key(key) => prefs::with(|p| p.bool_by_key(key)).unwrap_or(false),
            Knob::SidebarRight => {
                prefs::with(|p| p.sidebar() && p.side_position() == prefs::SidebarPosition::Right)
            }
            Knob::SidebarHides => prefs::with(|p| p.sidebar() && p.side_hides()),
            Knob::FloatAway => prefs::with(|p| p.floats_away()),
            Knob::FastPages => prefs::with(|p| p.fast_pages() != prefs::FastPages::Never),
            Knob::PinsKeepSite => prefs::with(|p| p.pins_go_home()),
        }
    }

    pub fn set(self, on: bool) {
        match self {
            Knob::Key(key) => {
                prefs::with(|p| p.set_bool_by_key(key, on));
            }
            Knob::SidebarRight => prefs::with(|p| {
                if on {
                    p.set_sidebar(true);
                }
                p.set_side_position(if on {
                    prefs::SidebarPosition::Right
                } else {
                    prefs::SidebarPosition::Left
                });
            }),
            Knob::SidebarHides => prefs::with(|p| {
                if on {
                    p.set_sidebar(true);
                }
                p.set_side_hides(on);
            }),
            Knob::FloatAway => {
                if on {
                    crate::settings::set_float_own(crate::settings::FloatOwn::TabsOrApps);
                } else {
                    prefs::with(|p| p.set_floats_away(false));
                }
            }
            Knob::FastPages => prefs::with(|p| {
                p.set_fast_pages(if on {
                    prefs::FastPages::OnPower
                } else {
                    prefs::FastPages::Never
                })
            }),
            Knob::PinsKeepSite => prefs::with(|p| p.set_pins_go_home(on)),
        }
    }
}

/// Whether a switch can do anything now: one that needs another on stays
/// off the card until it is (upstream's `shown`).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Needs {
    Always,
    NotIconColumn,
    AddressLineAndNotRenaming,
    AddressOnlyIsFree,
    BookmarksBarOutsideTheSidebar,
    FloatingNewTab,
    Spaces,
    CardsInTheSidebar,
}

impl Needs {
    pub fn met(self) -> bool {
        match self {
            Needs::Always => true,
            Needs::NotIconColumn => !crate::browser_tab_edit::icon_column(),
            Needs::AddressLineAndNotRenaming => {
                prefs::with(|p| p.address_line() && !p.tab_click_renames())
                    && !crate::browser_tab_edit::icon_column()
            }
            Needs::AddressOnlyIsFree => {
                crate::browser_tab_edit::icon_column()
                    || prefs::with(|p| {
                        !(p.tab_click_renames() || p.tab_click_keeps_name() && p.address_line())
                    })
            }
            Needs::BookmarksBarOutsideTheSidebar => {
                prefs::with(|p| p.bookmarks_bar() && !p.bookmarks_in_sidebar())
            }
            Needs::FloatingNewTab => prefs::with(|p| p.floating_new_tab()),
            Needs::Spaces => prefs::with(|p| p.uses_spaces()),
            Needs::CardsInTheSidebar => prefs::with(|p| p.sidebar() && p.cards()),
        }
    }
}

/// A switch the card offers: the same setting as in Settings.
#[derive(Clone, Copy, Debug)]
pub struct Toggle {
    pub title: &'static str,
    pub detail: &'static str,
    /// The version it came in.
    pub since: &'static str,
    pub knob: Knob,
    pub needs: Needs,
    /// First on every card while it is off, whatever its version.
    pub lead: bool,
}

const fn t(title: &'static str, detail: &'static str, since: &'static str, knob: Knob) -> Toggle {
    Toggle {
        title,
        detail,
        since,
        knob,
        needs: Needs::Always,
        lead: false,
    }
}

const fn needing(mut toggle: Toggle, needs: Needs) -> Toggle {
    toggle.needs = needs;
    toggle
}

/// Every switch worth meeting, the leading ones first, then oldest last.
/// The card shows the leading ones still off, this version's, and the older
/// ones still off. Only switches that are off unless turned on.
pub const TOGGLES: &[Toggle] = &[
    needing(
        t(
            "Double click to rename",
            "Click on the tab you're on to rename it, as Rename in its menu does, instead of editing its address.",
            "1.0.22",
            Knob::Key("tabs.clickRenames"),
        ),
        Needs::NotIconColumn,
    ),
    t(
        "Backspace goes back",
        "⌫ goes back a page and ⇧⌫ forward, when you aren't typing in a field.",
        "1.0.21",
        Knob::Key(prefs::BACKSPACE_KEY),
    ),
    t(
        "Hide the page behind the field",
        "⌘T's and ⌘L's field over a plain ground, the page out of sight instead of dimmed.",
        "1.0.21",
        Knob::Key("field.hidesPage"),
    ),
    t(
        "Return takes the top suggestion",
        "Return goes to the place on top of the field's list as you type, as in Arc's command bar; ↑ lets go of it.",
        "1.0.21",
        Knob::Key("field.top"),
    ),
    t(
        "Links from pins open in a new tab",
        "A link clicked in a pinned tab opens in a tab of its own, and the pin stays on its page.",
        "1.0.20",
        Knob::Key("pins.linksNewTab"),
    ),
    t(
        "Keep the window when its last tab closes",
        "⌘W on the last, empty tab leaves it there, as in Arc; ⇧⌘W still closes the window.",
        "1.0.20",
        Knob::Key("tabs.keepWindow"),
    ),
    needing(
        t(
            "Clicking the tab you're on keeps its name",
            "With the address bar always shown, the address is edited there or with ⌘L.",
            "1.0.20",
            Knob::Key("tabs.clickKeepsName"),
        ),
        Needs::AddressLineAndNotRenaming,
    ),
    t(
        "Fade scroll bars",
        "Thin bars over the page that come up as it scrolls and fade when it stops, even with a mouse.",
        "1.0.20",
        Knob::Key("scrollbars.fade"),
    ),
    t(
        "Update ready, in the window",
        "When a new version is waiting, \"Update ready\" and Restart at the foot of the sidebar, or a pill by the tabs. On; × hides it until the next one.",
        "1.0.20",
        Knob::Key("update.notice"),
    ),
    needing(
        t(
            "Bookmarks bar only on new tabs",
            "The bookmarks bar above a new tab only, gone once a page opens, as in Chrome and Edge.",
            "1.0.20",
            Knob::Key("bookmarks.newTabOnly"),
        ),
        Needs::BookmarksBarOutsideTheSidebar,
    ),
    t(
        "Bookmarks bar in the sidebar",
        "The bookmarks bar at the top of the sidebar, in every space.",
        "1.0.19",
        Knob::Key("bookmarks.side"),
    ),
    t(
        "The field in the middle of the window",
        "⌘T's and ⌘L's field centred on the window and higher up, as in Arc.",
        "1.0.19",
        Knob::Key("field.window"),
    ),
    needing(
        t(
            "Click the tab you're on to edit its address",
            "Without the site card.",
            "1.0.19",
            Knob::Key("tabs.clickAddressOnly"),
        ),
        Needs::AddressOnlyIsFree,
    ),
    t(
        "Touch ID before filling a password",
        "Touch ID, or your Mac's password, before a saved password goes into a page.",
        "1.0.19",
        Knob::Key("passwords.fill.prove"),
    ),
    t(
        "Icons only on the bookmarks bar",
        "Each bookmark its site's icon, its name on hover. Folders keep their names.",
        "1.0.19",
        Knob::Key("bookmarks.iconsOnly"),
    ),
    t(
        "Sidebar button",
        "Beside the window's buttons, it hides the sidebar as ⌘S does.",
        "1.0.18",
        Knob::Key("sidebar.foldButton"),
    ),
    t(
        "Narrow to icons",
        "Pull the sidebar narrower and it becomes a strip of site icons.",
        "1.0.18",
        Knob::Key("sidebar.narrowIcons"),
    ),
    needing(
        t(
            "⌘T finds your open tabs",
            "As you type in ⌘T's field, a matching open tab or pin comes first.",
            "1.0.17",
            Knob::Key("newtab.arc"),
        ),
        Needs::FloatingNewTab,
    ),
    needing(
        t(
            "One button per space",
            "Every space beside the bookmarks, one click away.",
            "1.0.17",
            Knob::Key(prefs::SPACE_BUTTONS_KEY),
        ),
        Needs::Spaces,
    ),
    t(
        "Always show the address bar",
        "The page's full address stays in sight, to type in.",
        "1.0.16",
        Knob::Key("address.shown"),
    ),
    t(
        "Glass window",
        "The column and the window's edge as frosted glass over your desktop.",
        "1.0.16",
        Knob::Key("window.glass"),
    ),
    t(
        "Buttons at the top",
        "The column's bottom buttons beside back, forward and reload.",
        "1.0.16",
        Knob::Key("sidebar.doorsUp"),
    ),
    t(
        "Ask which space a link opens in",
        "For links from other apps.",
        "1.0.16",
        Knob::Key("links.ask"),
    ),
    t(
        "Dim sleeping tabs",
        "A tab put to sleep fades until you come back to it.",
        "1.0.16",
        Knob::Key("tabs.sleep.dim"),
    ),
    t(
        "High contrast tab text",
        "Tab titles in full black or white.",
        "1.0.16",
        Knob::Key("tabs.highContrast"),
    ),
    needing(
        t(
            "⌘1–⌘9 switch spaces",
            "As in Arc: the tabs move to ⌃1–⌃9.",
            "1.0.15",
            Knob::Key(prefs::SPACES_ON_COMMAND_KEY),
        ),
        Needs::Spaces,
    ),
    t(
        "Same tabs in every window",
        "Every window lists the same open tabs, as Arc's sidebar does.",
        "1.0.15",
        Knob::Key("tabs.mirror"),
    ),
    t(
        "⌥-click a link opens it in Split View",
        "Beside the page you're reading.",
        "1.0.15",
        Knob::Key("links.optionSplit"),
    ),
    t(
        "Bounce at the top and bottom",
        "Pages stretch past their ends and spring back, as in Safari.",
        "1.0.15",
        Knob::Key("pages.bounce"),
    ),
    t(
        "Slide the column in and out",
        "An eased slide for ⌘S and the column that hides.",
        "1.0.15",
        Knob::Key("sidebar.slides"),
    ),
    needing(
        t(
            "Keep the card in full screen",
            "The page keeps its room and rounded corners when the window fills the screen.",
            "1.0.14",
            Knob::Key("layout.cardsFullScreen"),
        ),
        Needs::CardsInTheSidebar,
    ),
    t(
        "⌘-click on a pin opens a new tab",
        "As in Arc, or takes a page that wandered off into the loose tabs.",
        "1.0.14",
        Knob::Key("pins.commandNewTab"),
    ),
    needing(
        t(
            "Send links to a space",
            "Links to the sites you choose open in their space, with its sign-ins, as in Arc.",
            "1.0.11",
            Knob::Key("spaces.links"),
        ),
        Needs::Spaces,
    ),
    t(
        "Profiles in one window",
        "A space of another profile opens in the same window, with that profile's sign-ins, as in Arc.",
        "1.0.9",
        Knob::Key("profiles.oneWindow"),
    ),
    t(
        "Close goes back",
        "Closing the tab you're on takes you to the one you were on before it, as ⌃Tab would.",
        "1.0.8",
        Knob::Key("tabs.closeGoesBack"),
    ),
    t(
        "Ask before quitting",
        "⌘Q asks first, so a slip doesn't close every window.",
        "1.0.7",
        Knob::Key(prefs::CONFIRM_QUIT_KEY),
    ),
    t(
        "Tab numbers while ⌘ is held",
        "See which tab ⌘1–⌘9 goes to.",
        "1.0.7",
        Knob::Key("tabs.shortcuts"),
    ),
    t(
        "A column of icons only",
        "The tabs as icons down the side, nothing that grows under the pointer.",
        "1.0.7",
        Knob::Key("sidebar.icons"),
    ),
    t(
        "Escape twice to leave full screen",
        "One Escape stays with the page, a second leaves full screen.",
        "1.0.7",
        Knob::Key("fullscreen.escapeTwice"),
    ),
    t(
        "Suggestions from your search engine",
        "Searches suggested as you type. What you type is sent to your engine; never from a private tab.",
        "1.0.6",
        Knob::Key("search.suggest"),
    ),
    t(
        "Pins keep their site",
        "Links elsewhere open in a peek, and ⌘W takes a pin back to its page, as in Arc.",
        "1.0.6",
        Knob::PinsKeepSite,
    ),
    t(
        "Darken light pages",
        "While Search is dark, pages with no dark look of their own are darkened.",
        "1.0.6",
        Knob::Key("pages.dusk"),
    ),
    t(
        "Roomier tabs",
        "Taller rows and larger titles in the sidebar.",
        "1.0.6",
        Knob::Key("sidebar.roomy"),
    ),
    t(
        "New tab in a floating field",
        "⌘T raises the address field over the page you are on, as in Arc.",
        "1.0.6",
        Knob::Key("newtab.floating"),
    ),
    t(
        "Pinned rows",
        "Pins as rows with their names, under the squares, as in Arc. Right-click a tab to pin it as a row.",
        "1.0.5",
        Knob::Key("pins.list"),
    ),
    t(
        "Start with a fresh window",
        "Your pinned tabs, tab groups and named tabs, and none of last time's others.",
        "1.0.5",
        Knob::Key(prefs::FRESH_KEY),
    ),
    t(
        "Sidebar on the right",
        "The tabs down the right edge of the window.",
        "1.0.4",
        Knob::SidebarRight,
    ),
    t(
        "Videos wait for a click",
        "Videos don't start by themselves, even without sound.",
        "1.0.4",
        Knob::Key(prefs::WAITS_KEY),
    ),
    t(
        "Always show the downloads button",
        "Your downloads one click away, beside the other buttons.",
        "1.0.4",
        Knob::Key("downloads.button"),
    ),
    t(
        "Spaces",
        "Separate sets of tabs, each with its own sign-ins. ⌃1–⌃9 to switch.",
        "1.0.1",
        Knob::Key("spaces"),
    ),
    t(
        "A sidebar that hides",
        "The page takes the whole window; the tabs come out at the edge.",
        "1.0.1",
        Knob::SidebarHides,
    ),
    t(
        "Bookmarks bar",
        "Your bookmarks in a row above the page.",
        "1.0.2",
        Knob::Key("bookmarks.bar"),
    ),
    t(
        "Float the video when you switch apps",
        "A playing video follows you out into a small window.",
        "1.0.2",
        Knob::FloatAway,
    ),
    t(
        "Pages at 120 Hz",
        "Smoother scrolling and animations on screens that can. Uses more battery.",
        "1.0.2",
        Knob::FastPages,
    ),
    t(
        "Scroll with the middle button",
        "Click the wheel, then move the mouse to scroll, as on Windows.",
        "1.0.3",
        Knob::Key("autoscroll"),
    ),
];

/// Upstream's own releases and notes, pulled out of WhatsNew.swift by
/// upstream-map/whats_new.py.
const FILE: &str = include_str!("../assets/whats-new.json");

/// What a version brought, for Settings › About › What's New…
#[derive(Clone, Debug, serde::Deserialize)]
pub struct Notes {
    pub version: String,
    pub date: String,
    /// A sentence or two: what the version is about.
    pub headline: String,
    pub new: Vec<String>,
    pub better: Vec<String>,
    pub fixed: Vec<String>,
}

#[derive(Clone, Debug, serde::Deserialize)]
struct File {
    releases: Vec<String>,
    notes: Vec<Notes>,
}

fn file() -> &'static File {
    static F: std::sync::OnceLock<File> = std::sync::OnceLock::new();
    F.get_or_init(|| serde_json::from_str(FILE).expect("what's new"))
}

/// The versions that have a card, newest first.
pub fn releases() -> &'static [String] {
    &file().releases
}

/// Every version's notes, newest first.
pub fn notes() -> &'static [Notes] {
    &file().notes
}

/// This version's card, when it has one.
pub fn current() -> Option<&'static str> {
    let version = env!("CARGO_PKG_VERSION");
    releases()
        .iter()
        .find(|v| *v == version)
        .map(|v| v.as_str())
}

/// Version strings in order: 1.0.10 after 1.0.9.
pub fn older(one: &str, than: &str) -> bool {
    let read = |s: &str| -> Vec<i64> { s.split('.').filter_map(|p| p.parse().ok()).collect() };
    let (a, b) = (read(one), read(than));
    for i in 0..a.len().max(b.len()) {
        let (x, y) = (
            a.get(i).copied().unwrap_or(0),
            b.get(i).copied().unwrap_or(0),
        );
        if x != y {
            return x < y;
        }
    }
    false
}

/// What a card opened now lists: first the leading switches still off, then
/// the version's own; under their caption, the earlier ones still off.
pub fn rows(release: &str) -> (Vec<Toggle>, Vec<Toggle>, Vec<Toggle>) {
    let leading: Vec<Toggle> = TOGGLES
        .iter()
        .filter(|t| t.lead && !t.knob.get() && t.needs.met())
        .copied()
        .collect();
    let own: Vec<Toggle> = TOGGLES
        .iter()
        .filter(|t| !t.lead && t.since == release && t.needs.met())
        .copied()
        .collect();
    let earlier: Vec<Toggle> = TOGGLES
        .iter()
        .filter(|t| !t.lead && older(t.since, release) && !t.knob.get() && t.needs.met())
        .copied()
        .collect();
    (leading, own, earlier)
}

pub const SEEN_KEY: &str = "whatsnew.seen";

/// At launch, once: whether the card is due. Not on a fresh install (the
/// welcome is up, and this version counts as seen), nor in a test world;
/// otherwise once per version that has a card.
pub fn due(welcoming: bool) -> bool {
    let store = crate::store::settings();
    let Some(current) = current() else {
        return false;
    };
    if crate::store::testing() {
        return false;
    }
    if welcoming {
        store.set(SEEN_KEY, current);
        return false;
    }
    if store.string(SEEN_KEY).as_deref() == Some(current) {
        return false;
    }
    store.set(SEEN_KEY, current);
    true
}

// MARK: - the card

/// The card: what's new in this version, its switches right there, and the
/// earlier ones still off (WhatsNewCard). `notes` opens every version's
/// notes; `open` takes a link from the card into a tab.
pub fn card(
    release: &str,
    close: impl Fn() + Clone + 'static,
    show_notes: impl Fn() + 'static,
    open: impl Fn(&str) + Clone + 'static,
) -> gtk::Widget {
    // The leading and earlier switches, read once as the card opens: one
    // turned on here stays in the list rather than vanishing under the
    // hand. The version's own are read as they stand.
    let (leading, _, earlier) = rows(release);
    // The email block, read once as the card opens: offered until an email
    // has been given, and kept after one is, for its thanks. Left off while
    // the machine is offline, where a press could only fail.
    let offering = crate::opt_in::offered(crate::store::settings()) && crate::opt_in::online();

    let body = gtk::Box::new(gtk::Orientation::Vertical, 14);
    let held = gtk::ScrolledWindow::new();
    held.set_policy(gtk::PolicyType::Never, gtk::PolicyType::Automatic);
    held.set_max_content_height(if offering { 360 } else { 470 });
    held.set_propagate_natural_height(true);
    let list = gtk::Box::new(gtk::Orientation::Vertical, 14);
    let own = rows(release).1;
    list.append(&card_rows(
        leading.into_iter().chain(own).collect::<Vec<_>>(),
    ));
    if !earlier.is_empty() {
        let caption = plate::caption("From earlier versions, in case you missed them");
        caption.set_xalign(0.0);
        caption.set_margin_top(6);
        list.append(&caption);
        list.append(&card_rows(earlier));
    }
    held.set_child(Some(&list));
    body.append(&held);
    if offering {
        body.append(&crate::opt_in::block(crate::opt_in::Source::WhatsNew, open));
    }

    let foot = gtk::Box::new(gtk::Orientation::Horizontal, 0);
    let everything = plate::quick("Everything that's new…", move || show_notes());
    foot.append(&everything);
    let gap = gtk::Box::new(gtk::Orientation::Horizontal, 0);
    gap.set_hexpand(true);
    foot.append(&gap);
    let shut = close.clone();
    foot.append(&plate::pill("Close", true, move || shut()));

    let plate = plate::Plate::new(&format!("New in Search {release}"), 460, false, close);
    plate.content.append(&body);
    plate.foot.append(&foot);
    plate.foot.set_visible(true);
    plate.root.clone().upcast()
}

fn card_rows(toggles: Vec<Toggle>) -> gtk::Widget {
    let card = plate::card();
    for (i, toggle) in toggles.iter().enumerate() {
        if i > 0 {
            card.append(&plate::rule(None));
        }
        let knob = toggle.knob;
        let s = gtk::Switch::new();
        s.set_active(knob.get());
        s.set_valign(gtk::Align::Center);
        s.connect_state_set(move |_, on| {
            knob.set(on);
            gtk::glib::Propagation::Proceed
        });
        card.append(&plate::line(
            toggle.title,
            Some(toggle.detail),
            Some(s.upcast_ref()),
        ));
    }
    card.upcast()
}

/// Every version's notes, newest first: Settings › About › What's New…
/// (ReleaseNotesPanel).
pub fn release_notes(close: impl Fn() + Clone + 'static) -> gtk::Widget {
    let held = gtk::ScrolledWindow::new();
    held.set_policy(gtk::PolicyType::Never, gtk::PolicyType::Automatic);
    held.set_max_content_height(480);
    held.set_propagate_natural_height(true);
    let column = gtk::Box::new(gtk::Orientation::Vertical, 26);
    for note in notes() {
        column.append(&version(note));
    }
    held.set_child(Some(&column));
    let plate = plate::Plate::new("What's New", 560, false, close);
    plate.content.append(&held);
    plate.root.clone().upcast()
}

fn version(note: &Notes) -> gtk::Widget {
    let column = gtk::Box::new(gtk::Orientation::Vertical, 10);
    let head = gtk::Box::new(gtk::Orientation::Horizontal, 8);
    let name = gtk::Label::new(Some(&format!("Search {}", note.version)));
    name.add_css_class("news-version");
    head.append(&name);
    if !note.date.is_empty() {
        let when = plate::foot_text(&note.date, true);
        head.append(&when);
    }
    column.append(&head);
    let headline = gtk::Label::new(Some(&note.headline));
    headline.add_css_class("news-headline");
    headline.set_xalign(0.0);
    headline.set_wrap(true);
    headline.set_selectable(true);
    column.append(&headline);
    for (title, lines) in [
        ("New", &note.new),
        ("Better", &note.better),
        ("Fixed", &note.fixed),
    ] {
        if lines.is_empty() {
            continue;
        }
        let part = gtk::Box::new(gtk::Orientation::Vertical, 5);
        let caption = gtk::Label::new(Some(title));
        caption.add_css_class("news-caption");
        caption.set_xalign(0.0);
        part.append(&caption);
        for line in lines {
            let row = gtk::Box::new(gtk::Orientation::Horizontal, 8);
            let dot = gtk::Label::new(Some("•"));
            dot.add_css_class("news-dot");
            dot.set_valign(gtk::Align::Start);
            row.append(&dot);
            let words = gtk::Label::new(Some(&crate::platform::keys::said(line)));
            words.add_css_class("news-line");
            words.set_xalign(0.0);
            words.set_wrap(true);
            words.set_selectable(true);
            row.append(&words);
            part.append(&row);
        }
        column.append(&part);
    }
    column.upcast()
}

/// Every version's notes in their own tab (`search://release-notes`),
/// which is what closes them: no plate's cross.
pub fn release_notes_page() -> gtk::Widget {
    let plate = plate::Plate::new("What's New", 560, true, || {});
    let column = gtk::Box::new(gtk::Orientation::Vertical, 26);
    for note in notes() {
        column.append(&version(note));
    }
    plate.content.append(&column);
    let held = gtk::ScrolledWindow::new();
    held.set_policy(gtk::PolicyType::Never, gtk::PolicyType::Automatic);
    held.set_hexpand(true);
    held.set_vexpand(true);
    held.set_child(Some(&plate.root));
    held.upcast()
}

thread_local! {
    /// The card over each window, hidden until it is wanted
    /// (Browser.newsShowing).
    static CARDS: RefCell<Vec<gtk::Box>> = const { RefCell::new(Vec::new()) };
}

/// The card and the dim behind it going away together.
fn shut_sheet(over: &gtk::Box) {
    if let Some(card) = over.first_child() {
        crate::app::sheet_shown(over, &card, false);
    }
}

/// The card over one window, built hidden. Shown at launch when it is due
/// (`due`), and again by Search › What's New… (`show_again`).
pub fn panel(browser: &crate::browser::BrowserRef) -> gtk::Widget {
    let Some(release) = current() else {
        let empty = gtk::Box::new(gtk::Orientation::Vertical, 0);
        empty.set_visible(false);
        return empty.upcast();
    };
    let over = gtk::Box::new(gtk::Orientation::Vertical, 0);
    over.add_css_class("news-over");
    over.set_visible(false);
    over.set_hexpand(true);
    over.set_vexpand(true);

    let shut = {
        let over = over.clone();
        move || shut_sheet(&over)
    };
    let b = browser.clone();
    let notes_tab = browser.clone();
    let hide = shut.clone();
    let card = card(
        release,
        shut,
        move || {
            hide();
            notes_tab.show_page(&crate::internal_pages::InternalPage::new(
                crate::internal_pages::Kind::Notes,
                None,
            ));
        },
        move |url| {
            b.open(Some(url), false);
        },
    );
    over.append(&card);
    CARDS.with(|c| c.borrow_mut().push(over.clone()));
    over.upcast()
}

/// Search › What's New… and the About window's button: this version's card
/// again, exactly as after an update, switches and all. Nothing is marked:
/// the card was already seen once (showAgain).
pub fn show_again() {
    CARDS.with(|c| {
        if let Some(over) = c.borrow().last() {
            if let Some(card) = over.first_child() {
                crate::app::sheet_shown(over, &card, true);
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    /// WhatsNewTests' own: versions in order, and 1.0.10 after 1.0.9.
    #[test]
    fn versions_in_order() {
        assert!(older("1.0.9", "1.0.10"));
        assert!(!older("1.0.10", "1.0.9"));
        assert!(older("1.0", "1.0.1"));
        assert!(!older("1.0.20", "1.0.20"));
    }

    /// Upstream's releases and notes came over whole, newest first.
    #[test]
    fn every_version_has_its_notes() {
        assert_eq!(releases().first().map(|s| s.as_str()), Some("1.0.21"));
        assert_eq!(releases().len(), 18);
        let notes = notes();
        assert_eq!(notes.len(), 22);
        assert_eq!(notes[0].version, "1.0.21");
        assert_eq!(notes[0].date, "25 November 2026");
        assert!(notes[0].headline.starts_with("Your fixes, from NordPass"));
        assert!(
            notes[0]
                .fixed
                .iter()
                .any(|l| l.starts_with("NordPass freezing"))
        );
        assert_eq!(notes.last().map(|n| n.version.as_str()), Some("1.0"));
        // Newest first, and each has something to say.
        for pair in notes.windows(2) {
            assert!(
                older(&pair[1].version, &pair[0].version),
                "{:?}",
                pair[0].version
            );
        }
        for note in notes {
            assert!(!note.headline.is_empty());
            assert!(!(note.new.is_empty() && note.better.is_empty() && note.fixed.is_empty()));
        }
        // Every release with a card has notes.
        for version in releases() {
            assert!(notes.iter().any(|n| &n.version == version), "{version}");
        }
    }

    /// Every switch on the card is one the settings know, and the card's
    /// three lists are the versions they say they are.
    #[test]
    fn every_switch_is_a_setting_and_the_lists_sort_by_version() {
        for toggle in TOGGLES {
            assert!(!toggle.title.is_empty());
            assert!(!toggle.detail.is_empty());
            if let Knob::Key(key) = toggle.knob {
                assert!(
                    crate::prefs::with(|p| p.bool_by_key(key)).is_some(),
                    "{key} is no switch here"
                );
            }
        }
        let (_, own, earlier) = rows("1.0.20");
        assert!(own.iter().all(|t| t.since == "1.0.20"));
        assert!(own.iter().any(|t| t.title == "Fade scroll bars"));
        assert!(earlier.iter().all(|t| older(t.since, "1.0.20")));
        assert!(!earlier.iter().any(|t| t.since == "1.0.21"));
    }
}
