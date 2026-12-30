//! Port of Browser.swift: one window's tabs and what is typed in its field.
//!
//! The model only — what the window draws watches it through `watch`.

#![forbid(unsafe_code)]

use crate::engine::{self, Engine};
use crate::keyword::Keyword;
use crate::session::{self, Shape};
use crate::tab::{Change, Tab, TabRef};
use crate::{address, prefs};
use std::cell::{Cell, RefCell};
use std::rc::{Rc, Weak};
use webkit6::prelude::*;

/// What changed in the window, for whoever draws it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Event {
    /// The list of tabs (added, closed, moved, pinned).
    Tabs,
    /// The tab in front.
    Active,
    /// Something on one tab (its title, icon, address).
    Tab(String, Change),
    /// The field opened, closed or its text changed.
    Field,
    /// The space in front, or the list of spaces.
    Space,
    /// A swipe between spaces carried the rows (SpaceSwipe.swift): the
    /// column and the strip follow it, frame by frame.
    Swipe,
    /// ⌃Tab's switcher came up, walked or went (TabSwitcher.swift).
    Switcher,
    /// A tab's address or name began or stopped being edited in the tab.
    TabEdit,
    /// The tab's field's list, or the row picked in it (TabOffers.swift).
    TabOffers,
    /// The side panel opened, closed, or its page moved on (SidePanel.swift).
    SidePanel,
    /// A line rose from the bottom, said one thing, and left (Browser.announce).
    Announcement,
    /// The bookmarks button's dropdown or card opened or closed
    /// (Browser.bookmarksOpen, bookmarkCard).
    Bookmarks,
    /// Downloads' card by the button came or went
    /// (Browser.downloadsHanging).
    Downloads,
    /// ⌘K again with ⌘ still down: one step down its list
    /// (Browser.stepSummon).
    FieldStep,
    /// ⌘ let go of after a walk: the row it landed on is taken
    /// (Browser.landSummon).
    FieldLand,
    /// A page of the pair asked something, or its question went
    /// (Browser.paneQuestions).
    PaneQuestions,
    /// The field went from empty to typed in, or back (FieldState.typed,
    /// watched by SplitView's OpenTabsUntilTyped): told only on the change,
    /// not per key.
    Typed,
}

/// What one bulk close was (Browser.CloseKind), for what the History menu
/// calls it.
#[derive(Clone, Copy, PartialEq, Debug, Default)]
pub enum CloseKind {
    /// Clear: the row emptied, an empty tab left in its place.
    #[default]
    Clear,
    /// Close Other Tabs, Close Tabs Below, the picked ones, a split.
    Tabs,
    /// Close Group.
    Group,
}

/// The links one page has opened behind it, in click order
/// (Browser.LinkRun): the next one goes after the last of them.
#[derive(Clone, Debug)]
pub struct LinkRun {
    pub opener: String,
    pub last: String,
    pub opened: Vec<String>,
}

/// A closed tab, kept for Reopen Closed Tab.
#[derive(Clone, Debug)]
pub struct Ghost {
    pub entry: session::Entry,
    pub index: usize,
    pub at: f64,
    /// The tab it was.
    pub id: String,
    /// Closed as part of one act: every ghost of that act comes back on one
    /// ⇧⌘T (Browser.closingTogether).
    pub batch: Option<String>,
    pub kind: CloseKind,
    /// The one that was in front when the act began: in front again after.
    pub front: bool,
    /// The page it was split with, and which side it was on.
    pub partner: Option<String>,
    pub on_left: bool,
}

impl Ghost {
    /// A ghost of no batch, as a single close leaves it.
    fn alone(entry: session::Entry, index: usize, id: String) -> Ghost {
        Ghost {
            entry,
            index,
            at: session::now(),
            id,
            batch: None,
            kind: CloseKind::Clear,
            front: false,
            partner: None,
            on_left: false,
        }
    }
}

pub type BrowserRef = Rc<Browser>;

pub struct Browser {
    pub space: RefCell<String>,
    pub tabs: RefCell<Vec<TabRef>>,
    pub(crate) active_id: RefCell<Option<String>>,
    pub ghosts: RefCell<Vec<Ghost>>,
    /// The bookmarks button's dropdown is up (Browser.bookmarksOpen), and
    /// what hangs off it instead of the list: the card for one bookmark
    /// (Browser.bookmarkCard).
    /// The pin whose letter is being typed into its square
    /// (Browser.editingPin).
    pub(crate) editing_pin: RefCell<Option<String>>,
    /// Downloads as a card floating by its button (Browser.downloadsHanging).
    pub(crate) downloads_hanging: Cell<bool>,
    pub(crate) bookmarks_open: Cell<bool>,
    pub(crate) bookmark_card: RefCell<Option<String>>,
    /// The run of links opened behind one page (Browser.linkRun).
    pub(crate) link_run: RefCell<Option<LinkRun>>,
    /// This window has gone for good (Browser.retired): nothing of it is
    /// written down any more.
    pub(crate) retired: Cell<bool>,
    /// The tab doing the picking, which is not always the one in front
    /// (Browser.picking; veiling is whether there is one).
    pub(crate) picking: RefCell<Option<String>>,
    /// A bulk close under way: its id and what it is (Browser.batching).
    pub(crate) batching: RefCell<Option<(String, CloseKind)>>,
    /// The field is up: over the page (⌘L) or for a new tab (⌘T).
    pub editing: Cell<bool>,
    /// ⌘ (Ctrl) held down, for the tabs' shortcut numbers.
    pub command_held: Cell<bool>,
    /// ⌃Tab's switcher (TabSwitcher.swift).
    pub switcher: RefCell<crate::tab_switcher::TabSwitcher>,
    /// The field was raised for a new tab rather than over the page.
    pub for_new_tab: Cell<bool>,
    /// The field is the tab switcher (⌘K).
    pub switching: Cell<bool>,
    /// ⌘K raised with ⌘ still down (Browser.summonHeld): the next press of
    /// its key walks the list rather than putting the field away. Let go of
    /// ⌃ and it is false again, so ⌘K, let go, ⌘K puts the field away.
    pub summon_held: Cell<bool>,
    /// ⌘K's list has been walked with ⌘ down (Browser.cycling): letting ⌘
    /// go takes whatever the walk landed on.
    pub summon_cycling: Cell<bool>,
    pub typed: RefCell<String>,
    /// What the pages of the pair on screen asked, each over its own page
    /// (Browser.paneQuestions; see pane_question.rs).
    pub pane_questions: RefCell<Vec<std::rc::Rc<crate::pane_question::PaneQuestion>>>,
    /// An address typed into the field, by the tab it was sent to and when
    /// (Browser.typedTo): kept until that page comes in, so a site that
    /// sends you elsewhere — twitter.com to x.com — leaves the name you
    /// typed in History too.
    pub typed_to: RefCell<std::collections::HashMap<String, (String, std::time::Instant)>>,
    /// "red" and a Tab away from Reddit's own search: the site the field
    /// offers (Browser.siteOffer, SiteSearch.swift).
    pub site_offer: RefCell<Option<crate::site_search::SearchSite>>,
    /// The site Tab put in the field: what is typed next searches it
    /// (Browser.siteChip).
    pub site_chip: RefCell<Option<crate::site_search::SearchSite>>,
    /// Capture…'s layer is up over a page (Browser.snapping/snapTab).
    pub snapping: std::cell::Cell<bool>,
    pub snap_tab: RefCell<Option<String>>,
    pub folded: Cell<bool>,
    watchers: RefCell<Vec<Box<dyn Fn(&Browser, &Event)>>>,
    pub(crate) me: RefCell<Weak<Browser>>,
    saving: Cell<bool>,
    pub space_list: RefCell<Vec<crate::spaces::Space>>,
    /// What the window does to every page as it is built.
    pub page_hook: RefCell<Option<Rc<dyn Fn(&TabRef, &webkit6::WebView)>>>,
    /// Where the site card hangs from, for a tab id: its row in the column
    /// or the strip, or its pin's square (SiteCard.swift's `squares`, which
    /// exists because SwiftUI gives upstream no widget to hang it from).
    #[allow(clippy::type_complexity)]
    pub site_card_anchor: RefCell<Box<dyn Fn(&str) -> Option<gtk::Widget>>>,
    pub splits: RefCell<Vec<crate::split::TabSplit>>,
    /// Each other space's tabs, put aside as they were, and the one in front.
    pub parked: RefCell<std::collections::HashMap<String, (Vec<TabRef>, Option<String>)>>,
    /// Named tab sections in this space, in display order (browser_tab_groups.rs).
    pub tab_groups: RefCell<Vec<crate::tab_group::TabGroup>>,
    /// What is in the side panel, and whether it is up (SidePanel.swift).
    pub side_panel: RefCell<Option<crate::side_panel::SidePanelContent>>,
    pub side_panel_shown: Cell<bool>,
    /// The group whose name is being typed.
    pub editing_group: RefCell<Option<String>>,
    /// The profile this window belongs to for its whole life (Profiles.swift).
    pub profile: String,
    /// How far a swipe between spaces has carried the rows
    /// (SpaceSwipe.swift's SwipeOffset), which way (-1, 0, 1; SwipeSide),
    /// the space on its way in and the slot it is drawn in, the way the
    /// last one came, the card for a new space being filled in, and the
    /// space whose colour the column wears while one comes.
    pub space_swipe: Cell<f64>,
    pub swipe_side: Cell<i32>,
    pub space_coming: RefCell<Option<String>>,
    pub coming_slot: Cell<i32>,
    pub space_step: Cell<i32>,
    pub making_space: Cell<bool>,
    pub space_heading: RefCell<Option<String>>,
    /// The page of the space on its way in, on the stage before the
    /// column takes the space (Browser.pageAhead).
    pub page_ahead: RefCell<Option<TabRef>>,
    /// Which merged window it is part of, with profiles in one window
    /// (OneWindow.swift); none for a window of its own.
    pub merge_id: RefCell<Option<String>>,
    /// Tucked behind the one of its merged window that is on screen.
    pub tucked: Cell<bool>,
    /// Tabs picked with Ctrl or Shift. The page in front stays where it is.
    pub selected: RefCell<std::collections::HashSet<String>>,
    pub selection_anchor: RefCell<Option<String>>,
    /// The address, in the tab itself (browser_tab_edit.rs).
    pub tab_edit: RefCell<crate::browser_tab_edit::TabEdit>,
    /// What the line at the foot of the window says, while it says it.
    pub announcement: RefCell<Option<String>>,
    /// A file just saved: the line offers to show it.
    pub announced_file: RefCell<Option<std::path::PathBuf>>,
    /// The timer that takes the line away again.
    hush: RefCell<Option<gtk::glib::SourceId>>,
    /// The tabs that have made a sound, the newest last: the player's row
    /// is the newest of them that is out of sight (Player.swift).
    pub sounding: RefCell<Vec<String>>,
    /// Whether its rows are the session files (Browser.usesFiles): true for
    /// the oldest window of its profile, which a relaunch opens with.
    /// Another window's rows are its own, in `rows`, until it takes them.
    pub uses_files: Cell<bool>,
    /// Its rows by space while another window has the files
    /// (WindowRecord.rows).
    rows: RefCell<std::collections::HashMap<String, Shape>>,
    /// It has taken in the open tabs every window lists (Twins.swift), and
    /// a pass of its own to them is due.
    pub(crate) twins_joined: Cell<bool>,
    pub(crate) twins_due: Cell<bool>,
}

impl Browser {
    pub fn new(space: &str) -> BrowserRef {
        // A window belongs to one profile for its whole life: the one whose
        // space it opens at (Profiles.swift), and it shows that profile's
        // spaces, and all it shows (Spaces.read(profile:)).
        let profile = crate::spaces::read()
            .into_iter()
            .find(|s| s.id == space)
            .map(|s| s.profile_id())
            .unwrap_or_else(|| crate::profiles::PERSONAL_ID.to_string());
        let uses_files = crate::windows::owns_files(
            &profile,
            &crate::windows::all()
                .iter()
                .map(|w| w.browser.clone())
                .collect::<Vec<_>>(),
        );
        let b = Rc::new(Browser {
            space: RefCell::new(space.to_string()),
            tabs: RefCell::new(Vec::new()),
            active_id: RefCell::new(None),
            ghosts: RefCell::new(Vec::new()),
            link_run: RefCell::new(None),
            retired: Cell::new(false),
            editing_pin: RefCell::new(None),
            downloads_hanging: Cell::new(false),
            bookmarks_open: Cell::new(false),
            bookmark_card: RefCell::new(None),
            picking: RefCell::new(None),
            batching: RefCell::new(None),
            editing: Cell::new(false),
            command_held: Cell::new(false),
            summon_held: Cell::new(false),
            summon_cycling: Cell::new(false),
            switcher: RefCell::new(Default::default()),
            for_new_tab: Cell::new(false),
            switching: Cell::new(false),
            site_offer: RefCell::new(None),
            site_chip: RefCell::new(None),
            typed: RefCell::new(String::new()),
            pane_questions: RefCell::new(Vec::new()),
            typed_to: RefCell::new(std::collections::HashMap::new()),
            folded: Cell::new(false),
            watchers: RefCell::new(Vec::new()),
            me: RefCell::new(Weak::new()),
            saving: Cell::new(false),
            space_list: RefCell::new(crate::spaces::read_profile(&profile)),
            page_hook: RefCell::new(None),
            site_card_anchor: RefCell::new(Box::new(|_| None)),
            snapping: std::cell::Cell::new(false),
            snap_tab: RefCell::new(None),
            splits: RefCell::new(Vec::new()),
            parked: RefCell::new(std::collections::HashMap::new()),
            tab_groups: RefCell::new(Vec::new()),
            side_panel: RefCell::new(None),
            side_panel_shown: Cell::new(false),
            editing_group: RefCell::new(None),
            space_swipe: Cell::new(0.0),
            swipe_side: Cell::new(0),
            space_coming: RefCell::new(None),
            coming_slot: Cell::new(0),
            space_step: Cell::new(0),
            making_space: Cell::new(false),
            space_heading: RefCell::new(None),
            page_ahead: RefCell::new(None),
            merge_id: RefCell::new(None),
            tucked: Cell::new(false),
            profile,
            selected: RefCell::new(Default::default()),
            selection_anchor: RefCell::new(None),
            tab_edit: RefCell::new(Default::default()),
            announcement: RefCell::new(None),
            announced_file: RefCell::new(None),
            hush: RefCell::new(None),
            sounding: RefCell::new(Vec::new()),
            uses_files: Cell::new(uses_files),
            rows: RefCell::new(std::collections::HashMap::new()),
            twins_joined: Cell::new(false),
            twins_due: Cell::new(false),
        });
        *b.me.borrow_mut() = Rc::downgrade(&b);
        crate::extensions::follow(&b);
        b
    }

    pub fn watch(&self, f: impl Fn(&Browser, &Event) + 'static) {
        self.watchers.borrow_mut().push(Box::new(f));
    }

    /// How far the swipe has carried the rows, told to the column and the
    /// strip (SwipeOffset). The side is -1, 0 or 1, and only its changes
    /// are worth a redraw of the neighbour's rows (SwipeSide).
    pub fn set_space_swipe(&self, at: f64) {
        if self.space_swipe.get() == at {
            return;
        }
        self.space_swipe.set(at);
        let side = if at > 0.0 {
            1
        } else if at < 0.0 {
            -1
        } else {
            0
        };
        self.swipe_side.set(side);
        self.tell(Event::Swipe);
    }

    pub fn tell(&self, e: Event) {
        for w in self.watchers.borrow().iter() {
            w(self, &e);
        }
        if matches!(
            e,
            Event::Tabs
                | Event::Active
                | Event::Tab(_, Change::Address)
                | Event::Tab(_, Change::Title)
        ) {
            self.save_soon();
        }
    }

    // MARK: - Tabs

    pub fn active(&self) -> Option<TabRef> {
        let id = self.active_id.borrow().clone()?;
        self.tabs.borrow().iter().find(|t| t.id == id).cloned()
    }

    /// Check visibility without creating a WebView or changing focus.
    pub(crate) fn sleep_view_is_protected(&self, tab: &TabRef, view: &webkit6::WebView) -> bool {
        if tab.floating.get() || view.is_mapped() || self.twin_on_screen(tab) {
            return true;
        }

        let Some(owner) = self.me().upgrade() else {
            return true;
        };
        let windows = crate::windows::all();
        if !windows.iter().any(|window| Rc::ptr_eq(&window.browser, &owner)) {
            return true;
        }

        windows.iter().any(|window| {
            let browser = &window.browser;
            browser.active_id.borrow().as_deref() == Some(tab.id.as_str())
                || browser.active_split().is_some_and(|split| split.contains(&tab.id))
                || browser
                    .page_ahead
                    .borrow()
                    .as_ref()
                    .is_some_and(|page| page.id == tab.id)
        })
    }

    /// This browser, as the drag and its timers keep it.
    pub fn me(&self) -> Weak<Browser> {
        self.me.borrow().clone()
    }

    pub fn tab(&self, id: &str) -> Option<TabRef> {
        self.tabs.borrow().iter().find(|t| t.id == id).cloned()
    }

    pub fn index(&self, id: &str) -> Option<usize> {
        self.tabs.borrow().iter().position(|t| t.id == id)
    }

    pub fn pins(&self) -> Vec<TabRef> {
        self.tabs
            .borrow()
            .iter()
            .filter(|t| t.pin.borrow().is_some())
            .cloned()
            .collect()
    }

    pub fn ordinary(&self) -> Vec<TabRef> {
        self.tabs
            .borrow()
            .iter()
            .filter(|t| t.pin.borrow().is_none())
            .cloned()
            .collect()
    }

    pub fn adopt_tab(&self, tab: &TabRef) {
        self.adopt(tab);
    }

    fn adopt(&self, tab: &TabRef) {
        if let Some(h) = self.page_hook.borrow().clone() {
            *tab.on_build.borrow_mut() = Some(Box::new(move |t, v| h(t, v)));
        }
        let me = self.me.borrow().clone();
        tab.watch(move |t, c| {
            if let Some(b) = me.upgrade() {
                // Its sound started or stopped, or the player paused it:
                // the row at the foot of the column follows (Player.swift).
                if c == Change::Playing {
                    b.heard(t, t.noisy.get(), t.stilled.get());
                }
                b.tell(Event::Tab(t.id.clone(), c));
            }
        });
    }

    /// The tab in front, set without waking it (tests have no GTK).
    #[cfg(test)]
    pub fn set_active_for_test(&self, id: &str) {
        *self.active_id.borrow_mut() = Some(id.to_string());
    }

    pub fn clear_active(&self) {
        *self.active_id.borrow_mut() = None;
        self.tell(Event::Active);
    }

    /// Puts a tab in front, waking it if it slept.
    pub fn select(&self, id: &str) {
        let Some(tab) = self.tab(id) else { return };
        if let Some(old) = self.active()
            && old.id != id
        {
            old.touched.set(session::now());
            // Left: first in ⌃Tab's order, pictured for its card.
            let alive: Vec<String> = self.tabs.borrow().iter().map(|t| t.id.clone()).collect();
            self.switcher.borrow_mut().left(&old.id, &alive);
            if let Some(me) = self.me.borrow().upgrade() {
                crate::tab_switcher::picture(&me, &old);
            }
        }
        // Asleep here and read in another window since: it wakes where that
        // window is (see twins.rs).
        self.catch_up(&tab);
        *self.active_id.borrow_mut() = Some(id.to_string());
        // Its process went away while nobody was looking: the page is loaded
        // again rather than showing the white that is left (Tab.revive).
        tab.revive();
        tab.touched.set(session::now());
        let in_split = self
            .splits
            .borrow()
            .iter()
            .find(|s| s.contains(id))
            .cloned();
        if let Some(mut pair) = in_split {
            pair.focused = Some(id.to_string());
            for t in pair.tabs.clone() {
                if let Some(x) = self.tab(&t)
                    && !x.is_blank()
                {
                    x.web();
                }
            }
            self.replace_split(pair);
        }
        if !tab.is_blank() {
            tab.web();
        }
        self.tell(Event::Active);
    }

    /// Where a new tab goes (Browser.placeForNew): next to the one in
    /// front, at the top of the list, or at its end. A pair is one place:
    /// the new tab goes after its right-hand page, not between the two.
    pub fn place_for_new(&self) -> usize {
        let tabs = self.tabs.borrow();
        let pins = tabs
            .iter()
            .position(|t| t.pin.borrow().is_none())
            .unwrap_or(tabs.len());
        match prefs::with(|p| (p.new_tab_place(), p.new_tab_after_last())) {
            (_, true) | (prefs::NewTabPlace::End, _) => tabs.len(),
            (prefs::NewTabPlace::Top, _) => pins,
            (prefs::NewTabPlace::Next, _) => {
                let active = self.active_id.borrow().clone();
                let Some(here) = active
                    .as_deref()
                    .and_then(|id| tabs.iter().position(|t| t.id == id))
                else {
                    return tabs.len();
                };
                let after = active
                    .as_deref()
                    .and_then(|id| self.split_for(id))
                    .and_then(|pair| {
                        pair.tabs
                            .last()
                            .and_then(|right| tabs.iter().position(|t| &t.id == right))
                    })
                    .unwrap_or(here);
                (after + 1).max(pins)
            }
        }
    }

    /// Where ⌘T's tab goes, a private one, and a page a link opens in front
    /// of you (Browser.placeForFront): the end of the row, as always,
    /// unless the top was chosen. After current is for links opened from
    /// the tab you are on.
    pub fn place_for_front(&self) -> usize {
        let tabs = self.tabs.borrow();
        let pins = tabs
            .iter()
            .position(|t| t.pin.borrow().is_none())
            .unwrap_or(tabs.len());
        match prefs::with(|p| (p.new_tab_place(), p.new_tab_after_last())) {
            (prefs::NewTabPlace::Top, false) => pins,
            _ => tabs.len(),
        }
    }

    /// Settings › Tabs › Links opened in front go beside their page, which
    /// counts only with After current: Top and Bottom are for pages opened
    /// in front (Browser.frontLinksBeside).
    pub fn front_links_beside(&self) -> bool {
        prefs::with(|p| p.front_links_beside() && p.new_tab_place() == prefs::NewTabPlace::Next)
    }

    /// Where a link opened behind its page goes (Browser.placeForLink) —
    /// ⌘-click, the middle button, Open Link in New Tab — with After
    /// current: right after that page, and after the links it already
    /// opened, so a row of them reads in the order they were clicked, as in
    /// Safari, Chrome and Arc. The run ends when you go to another tab or
    /// the page goes somewhere else. In a group the run stays in it, and a
    /// pair is one place.
    pub fn place_for_link(&self, source: Option<&TabRef>) -> usize {
        let tabs = self.tabs.borrow().clone();
        let source = source
            .and_then(|s| tabs.iter().find(|t| t.id == s.id).cloned())
            .or_else(|| self.active());
        let (Some(source), Some(here)) = (
            source.clone(),
            source.and_then(|s| tabs.iter().position(|t| t.id == s.id)),
        ) else {
            return self.place_for_new();
        };
        let pins = tabs
            .iter()
            .position(|t| t.pin.borrow().is_none())
            .unwrap_or(tabs.len());
        let mut anchor = here;
        let run = self.link_run.borrow().clone();
        if let Some(run) = run.filter(|r| r.opener == source.id) {
            // With links opened in front beside their page, the last of the
            // run still in the row: one of them closed on the way back to
            // the page shouldn't send the next in front of the others.
            let last = if self.front_links_beside() {
                tabs.iter().rposition(|t| run.opened.contains(&t.id))
            } else {
                tabs.iter().position(|t| t.id == run.last)
            };
            if let Some(last) = last
                && last > here
                && *tabs[last].group_id.borrow() == *source.group_id.borrow()
            {
                anchor = last;
            }
        }
        let after = self
            .split_for(&tabs[anchor].id)
            .and_then(|pair| {
                pair.tabs
                    .last()
                    .and_then(|right| tabs.iter().position(|t| &t.id == right))
            })
            .unwrap_or(anchor);
        (after + 1).max(pins)
    }

    /// A link just opened behind `source`: the next one goes after it
    /// (Browser.noteLink). Every link opened behind passes here, so ⌃Tab
    /// finds it too.
    pub fn note_link(&self, tab: &TabRef, source: Option<&TabRef>) {
        self.switcher.borrow_mut().opened_behind(&tab.id);
        let Some(source) = source.filter(|s| self.index(&s.id).is_some()) else {
            return;
        };
        let mut opened = self
            .link_run
            .borrow()
            .clone()
            .filter(|r| r.opener == source.id)
            .map(|r| r.opened)
            .unwrap_or_default();
        if !opened.contains(&tab.id) {
            opened.push(tab.id.clone());
        }
        *self.link_run.borrow_mut() = Some(LinkRun {
            opener: source.id.clone(),
            last: tab.id.clone(),
            opened,
        });
    }

    /// A new tab, blank or at an address, put in front unless `behind`.
    /// Browser.openBookmark: a bookmark, from the bar, the menu or a grid
    /// of them, in a tab of its own, never in place of the one you are on —
    /// an empty new tab is the one exception, since nothing is lost by
    /// using it. With ⌘ (Ctrl) it opens behind.
    pub fn open_bookmark(&self, url: &str, behind: bool) {
        let here = self
            .active()
            .filter(|t| t.is_blank() && t.pin.borrow().is_none() && !t.floating.get());
        match here.filter(|_| !behind) {
            Some(tab) => {
                tab.go(url);
                self.editing.set(false);
                self.typed.borrow_mut().clear();
                self.tell(Event::Field);
            }
            None => {
                self.open(Some(url), behind);
            }
        }
    }

    pub fn open(&self, url: Option<&str>, behind: bool) -> TabRef {
        let tab = Tab::new(false, &self.space.borrow());
        self.adopt(&tab);
        if let Some(active) = self.active() {
            *tab.opener.borrow_mut() = Some(active.id.clone());
        }
        // A link opened behind its page goes after that page and the links
        // it already opened; one opened in front goes where ⌘T's does,
        // unless Settings puts links in front beside their page
        // (Browser.open's placeForLink / placeForFront).
        let source = self.active();
        let beside = !behind && self.front_links_beside() && url.is_some();
        let at = if behind || beside {
            self.place_for_link(source.as_ref())
        } else if url.is_some() {
            self.place_for_front()
        } else {
            self.place_for_new()
        };
        // A link opened out of a page in a group joins that group, open or
        // folded away (Browser.openClicked / open's groupID). The group
        // unfolds, so the tab is not hidden the moment it is made.
        if url.is_some()
            && crate::browser_tab_groups::uses_tab_groups()
            && !tab.shy
            && let Some(source) = source.as_ref()
            && let Some(group) = self.group_of(source)
        {
            *tab.group_id.borrow_mut() = Some(group.clone());
            if let Some(g) = self
                .tab_groups
                .borrow_mut()
                .iter_mut()
                .find(|g| g.id == group)
            {
                g.collapsed = false;
            }
        }
        self.tabs.borrow_mut().insert(at, tab.clone());
        if (behind || beside) && url.is_some() {
            self.note_link(&tab, source.as_ref());
        }
        if let Some(u) = url {
            tab.go(u);
        }
        self.tell(Event::Tabs);
        if !behind {
            self.select(&tab.id);
        }
        tab
    }

    /// ⌘T: the field, for a new tab. The tab is only made when something is
    /// typed and taken, so an empty one never piles up.
    /// The tab in this window's row showing that kind of page, if any.
    pub fn page_tab(&self, kind: crate::internal_pages::Kind) -> Option<TabRef> {
        let tabs = self.tabs.borrow();
        tabs.iter()
            .find(|t| {
                t.address()
                    .and_then(|a| crate::internal_pages::InternalPage::from_url(&a))
                    .is_some_and(|p| p.kind == kind)
            })
            .cloned()
    }

    /// The page's tab, brought forward if it is open, made otherwise. An
    /// empty tab in front becomes the page rather than being left behind it;
    /// a private one doesn't, and the page opens beside it.
    pub fn show_page(&self, page: &crate::internal_pages::InternalPage) -> TabRef {
        let tab = if let Some(open) = self.page_tab(page.kind) {
            if page.detail.is_some() && open.address().as_deref() != Some(&page.url()) {
                open.go(&page.url());
            }
            open
        } else if let Some(blank) = self.active().filter(|b| {
            b.is_blank() && !b.shy && b.pin.borrow().is_none() && self.typed.borrow().is_empty()
        }) {
            blank.go(&page.url());
            blank
        } else {
            return self.open(Some(&page.url()), false);
        };
        self.editing.set(false);
        self.typed.borrow_mut().clear();
        if self.active().is_none_or(|a| a.id != tab.id) {
            self.select(&tab.id);
        }
        self.tell(Event::Tabs);
        self.save_soon();
        tab
    }

    /// The tab asking, when it is a page of the pair on screen: its
    /// question goes over it, not over the window (Browser.paneAsking).
    pub fn pane_asking(&self, tab: &str) -> bool {
        self.active_split().is_some_and(|pair| pair.contains(tab))
    }

    /// A question over one page of the pair (Browser.askInPane).
    pub fn ask_in_pane(&self, question: crate::pane_question::PaneQuestion) {
        self.pane_questions
            .borrow_mut()
            .push(std::rc::Rc::new(question));
        self.tell(Event::PaneQuestions);
    }

    /// The card's buttons (Browser.answer).
    pub fn answer(&self, id: u64, ok: bool, text: Option<String>) {
        let question = {
            let mut list = self.pane_questions.borrow_mut();
            let at = list.iter().position(|q| q.id == id);
            at.map(|at| list.remove(at))
        };
        if let Some(question) = question {
            question.answer(ok, text);
            self.tell(Event::PaneQuestions);
        }
    }

    /// A page closed, gone to another address, or out of Split View: what
    /// it asked is answered as dismissed (Browser.dropQuestions).
    pub fn drop_questions(&self, tab: Option<&str>) {
        let dropping: Vec<_> = {
            let mut list = self.pane_questions.borrow_mut();
            let (gone, kept) = list.drain(..).partition(|q| tab.is_none_or(|t| q.tab == t));
            *list = kept;
            gone
        };
        if dropping.is_empty() {
            return;
        }
        for question in &dropping {
            question.answer(false, None);
        }
        self.tell(Event::PaneQuestions);
    }

    /// The question over this page, if it asked one.
    pub fn question_for(
        &self,
        tab: &str,
    ) -> Option<std::rc::Rc<crate::pane_question::PaneQuestion>> {
        self.pane_questions
            .borrow()
            .iter()
            .find(|q| q.tab == tab)
            .cloned()
    }

    /// The page in this tab, if it is showing one and the page isn't open
    /// in a tab of its own; otherwise as show_page (Browser.lead).
    pub fn lead(&self, page: &crate::internal_pages::InternalPage) {
        let here = self
            .active()
            .filter(|t| !t.is_blank() && self.page_tab(page.kind).is_none());
        let Some(here) = here else {
            self.show_page(page);
            return;
        };
        // As show_page does: the list read before the page is drawn.
        if page.kind == crate::internal_pages::Kind::Passwords {
            crate::passwords_panel::relist();
        }
        here.go(&page.url());
        self.save_soon();
    }

    /// The page's tab closed, as Ctrl+W would close it.
    #[allow(dead_code)]
    pub fn put_away(&self, kind: crate::internal_pages::Kind) {
        if let Some(t) = self.page_tab(kind) {
            self.close(&t.id);
        }
    }

    pub fn new_tab(&self) {
        if let Some(me) = self.me.borrow().upgrade() {
            crate::windows::come_back_if_shut(&me);
        }
        self.switching.set(false);
        self.for_new_tab.set(true);
        self.editing.set(true);
        self.typed.borrow_mut().clear();
        self.tell(Event::Field);
    }

    /// ⇧⌘N (Browser.newShyTab): a tab that keeps nothing. Never two empty
    /// private tabs, as ⌘T never makes two empty ones: one already open is
    /// put in front instead.
    pub fn new_shy_tab(self: &Rc<Self>) {
        crate::windows::come_back_if_shut(self);
        let blank = self
            .tabs
            .borrow()
            .iter()
            .rev()
            .find(|t| {
                t.is_blank() && t.shy && !self.splits.borrow().iter().any(|p| p.contains(&t.id))
            })
            .cloned();
        if let Some(blank) = blank {
            self.select(&blank.id);
            self.switching.set(false);
            self.typed.borrow_mut().clear();
            self.editing.set(false);
            self.tell(Event::Field);
            return;
        }
        let tab = Tab::new(true, &self.space.borrow());
        self.adopt(&tab);
        let at = self.place_for_front();
        self.tabs.borrow_mut().insert(at, tab.clone());
        self.tell(Event::Tabs);
        self.select(&tab.id);
        self.switching.set(false);
        self.typed.borrow_mut().clear();
        self.editing.set(false);
        self.tell(Event::Field);
        self.announce("A tab that keeps nothing");
    }

    /// ⇧⌘V, when nothing is being typed (Browser.pasteAndGo): what is in
    /// the clipboard, if it is a place — or a search — in the tab you're on.
    pub fn paste_and_go(self: &Rc<Self>, text: &str) {
        let Some(url) = self.destination(text.trim()) else {
            return;
        };
        let tab = self
            .active()
            .or_else(|| self.tabs.borrow().first().cloned());
        if let Some(t) = tab {
            t.go(&url);
        }
        self.editing.set(false);
        self.typed.borrow_mut().clear();
        self.tell(Event::Field);
    }

    /// ⌘K: the field, as the tab switcher (Switch to an open tab)
    /// (Browser.summon). Raised with ⌃ down, the next press of the key
    /// walks its list instead of putting it away.
    pub fn search_tabs(&self) {
        self.for_new_tab.set(false);
        self.cancel_tab_edit();
        self.switching.set(true);
        self.editing.set(true);
        self.summon_held.set(self.command_held.get());
        self.summon_cycling.set(false);
        self.typed.borrow_mut().clear();
        self.tell(Event::Field);
    }

    /// ⌘K pressed, by its key or its menu item (Browser.searchTabsKey).
    /// With ⌃ still down from the press that raised the switcher, a step
    /// down its list, as ⌃Tab walks; pressed afresh while it is up, it is
    /// put away, as ⌘T and ⌘L put theirs. It used to raise the field again
    /// on every press, so ⌘K, let go, ⌘K left the list as it was.
    pub fn search_tabs_key(&self) {
        let up = self.switching.get() && self.editing.get();
        if up && self.summon_held.get() && !self.open_pages("", false).is_empty() {
            self.step_summon();
        } else if up {
            // Back to the blank tab's own field, or the page as it was.
            self.end_editing();
        } else {
            self.search_tabs();
        }
    }

    /// ⌘K again, with ⌃ still down: one step further down the list
    /// (Browser.stepSummon).
    pub fn step_summon(&self) {
        self.summon_cycling.set(true);
        self.tell(Event::FieldStep);
    }

    /// ⌃ let go of: take whatever the walk landed on (Browser.landSummon).
    pub fn land_summon(&self) {
        self.summon_held.set(false);
        if !self.summon_cycling.replace(false) {
            return;
        }
        if self.switching.get() && self.editing.get() {
            self.tell(Event::FieldLand);
        }
    }

    /// Put the cursor back in the field, from wherever asked
    /// (Browser.askFocus). The field draws itself again and takes the
    /// keyboard; with no field on screen there is nothing to ask.
    pub fn ask_focus(&self) {
        if self.editing.get() || self.active().is_none_or(|t| t.is_blank()) {
            self.tell(Event::Field);
        }
    }

    /// ⌘L: the field, over the page, holding its address.
    pub fn edit_address(&self) {
        self.switching.set(false);
        self.for_new_tab.set(false);
        self.editing.set(true);
        *self.typed.borrow_mut() = self
            .active()
            .and_then(|t| t.address())
            .map(|a| address::editable(&a))
            .unwrap_or_default();
        self.tell(Event::Field);
    }

    pub fn end_editing(&self) {
        self.switching.set(false);
        // The field put away takes its chip with it (Browser.editing's didSet).
        *self.site_chip.borrow_mut() = None;
        *self.site_offer.borrow_mut() = None;
        if self.editing.replace(false) {
            self.tell(Event::Field);
        }
    }

    /// Closes a tab; the one it came from, or the next, comes to the front.
    /// A pin is put back to rest at its home rather than closed.
    pub fn close(&self, id: &str) {
        // Its question, if it had one up, is refused as it goes
        // (Browser.settleCapture(for:)), and what it asked over its half
        // of the pair is answered as dismissed (Browser.close).
        crate::windows::settle_questions(id);
        self.drop_questions(Some(id));
        self.switcher.borrow_mut().remove(id);
        self.tell(Event::Switcher);
        let Some(i) = self.index(id) else { return };
        let tab = self.tabs.borrow()[i].clone();
        // A page open in a group is put away rather than closed: its row
        // stays in the group, as a pin stays in the column
        // (Browser.putsAway).
        if self.puts_away(&tab) {
            return self.put_away_tab(&tab);
        }
        if tab.pin.borrow().is_some() {
            let home = tab.home.borrow().clone();
            tab.rest(home.as_deref());
            if self.active_id.borrow().as_deref() == Some(id) {
                self.front_after_closing(i, &tab);
            }
            self.tell(Event::Tabs);
            return;
        }
        if !tab.is_blank() {
            let batching = self.batching.borrow().clone();
            let pair = self
                .splits
                .borrow()
                .iter()
                .find(|p| p.contains(id))
                .cloned();
            let mut ghost = Ghost::alone(tab.entry(), i, id.to_string());
            if let Some((batch, kind)) = batching {
                ghost.batch = Some(batch);
                ghost.kind = kind;
            }
            if let Some(pair) = pair {
                ghost.partner = pair.tabs.iter().find(|m| *m != id).cloned();
                ghost.on_left = pair.tabs.first().map(String::as_str) == Some(id);
            }
            self.ghosts.borrow_mut().push(ghost);
            self.remembered_close();
            // Twelve steps back, a bulk close counting as one: its tabs come
            // back together or not at all, however many there were
            // (Browser.remember's cap).
            let mut g = self.ghosts.borrow_mut();
            let mut steps: Vec<&str> = Vec::new();
            let mut count = 0;
            for ghost in g.iter() {
                match ghost.batch.as_deref() {
                    None => count += 1,
                    Some(b) if !steps.contains(&b) => {
                        steps.push(b);
                        count += 1;
                    }
                    Some(_) => {}
                }
            }
            if count > 12 {
                match g.first().and_then(|x| x.batch.clone()) {
                    Some(batch) => g.retain(|x| x.batch.as_deref() != Some(batch.as_str())),
                    None => {
                        g.remove(0);
                    }
                }
            }
        }
        tab.clear_sleep_state();
        self.tabs.borrow_mut().remove(i);
        self.drop_from_splits(id);
        self.prune_selection();
        crate::move_picked::forget_move();
        // A group lasts as long as its tabs.
        if let Some(g) = tab.group_id.borrow().clone()
            && !self
                .tabs
                .borrow()
                .iter()
                .any(|t| t.group_id.borrow().as_deref() == Some(g.as_str()))
        {
            self.tab_groups.borrow_mut().retain(|x| x.id != g);
        }
        if let Some(v) = tab.built() {
            retire_view(v);
        }
        // Gone for good: a certificate question it was asked is answered
        // with nothing sent, and what it cancelled or chose in private goes
        // with it (ClientCertificates.swift).
        crate::client_certificates::drop_asks(id);
        crate::client_certificates::forget(id);
        if self.active_id.borrow().as_deref() == Some(id) {
            self.front_after_closing(i, &tab);
        }
        self.tell(Event::Tabs);
        // The close through: the row as it now stands is what ⌘Z compares.
        // In a bulk close the act isn't over yet (see closing_together).
        if self.batching.borrow().is_none() {
            self.settle_close();
        }
    }

    /// Browser.liftable: a tab that can go into a small window of its own
    /// — not a pin, not a private tab, a website, and still in this row.
    pub fn liftable(&self, tab: &TabRef) -> bool {
        tab.pin.borrow().is_none() && !tab.shy && tab.is_web() && self.index(&tab.id).is_some()
    }

    /// Browser.openInLittleWindow: into the small window a link from
    /// another app uses (see little.rs), the page as it is, beside this
    /// window. Open in Search puts it back.
    pub fn open_in_little_window(self: &Rc<Self>, tab: &TabRef) {
        if !self.liftable(tab) {
            return;
        }
        // A tab asleep has only its address: the small window draws the
        // page, so the page is loaded first.
        if tab.asleep()
            && let Some(url) = tab.rest_address()
        {
            tab.go(&url);
        }
        self.detach(tab);
        // In front, as upstream's; a test run notes it instead (see
        // little::LittleWindow::front).
        crate::little::show_tab(tab, self, true, true, None);
        self.save_now();
    }

    /// Browser.rememberLifted: a lifted tab's small window closed — ⇧⌘T
    /// brings it back, at the end of the row, as it would a tab closed
    /// there.
    pub fn remember_lifted(&self, tab: &TabRef) {
        let index = self.tabs.borrow().len();
        self.ghosts
            .borrow_mut()
            .push(Ghost::alone(tab.entry(), index, tab.id.clone()));
    }

    /// Browser.dropLifted: a lifted tab's small window was closed, or the
    /// tab was kept — the space it came from forgets it. The space on
    /// screen is written again without it; one only on disk loses the
    /// entry written for this tab, found by its mark, since two tabs can
    /// have the same address and only one of them was lifted.
    pub fn drop_lifted(&self, id: &str, from: &str) {
        if from == *self.space.borrow() {
            self.save_now();
            return;
        }
        let mut saved = self.read_row(from);
        let count = saved.tabs.len();
        saved.tabs.retain(|e| e.lifted.as_deref() != Some(id));
        // Not there, as in a space deleted since: nothing to write.
        if saved.tabs.len() < count {
            self.write_row(from, &saved, true);
        }
    }

    /// Out of this row, not closed: it is on its way to another window.
    pub fn detach(&self, tab: &TabRef) {
        let Some(i) = self.index(&tab.id) else { return };
        self.switcher.borrow_mut().remove(&tab.id);
        self.leave_split(&tab.id);
        self.tabs.borrow_mut().remove(i);
        self.drop_from_splits(&tab.id);
        // A group lasts as long as its tabs.
        if let Some(g) = tab.group_id.borrow().clone()
            && !self
                .tabs
                .borrow()
                .iter()
                .any(|t| t.group_id.borrow().as_deref() == Some(g.as_str()))
        {
            self.tab_groups.borrow_mut().retain(|x| x.id != g);
        }
        *tab.group_id.borrow_mut() = None;
        self.prune_selection();
        if self.active_id.borrow().as_deref() == Some(tab.id.as_str()) {
            self.front_after_closing(i, tab);
        }
        if self.tabs.borrow().is_empty() {
            let fresh = crate::tab::Tab::new(false, &self.space.borrow());
            self.adopt_tab(&fresh);
            self.tabs.borrow_mut().push(fresh.clone());
            self.select(&fresh.id);
        }
        self.tell(Event::Tabs);
    }

    fn front_after_closing(&self, i: usize, closed: &TabRef) {
        let tabs = self.tabs.borrow().clone();
        let back = if prefs::with(|p| p.close_goes_back()) {
            closed
                .opener
                .borrow()
                .clone()
                .and_then(|o| tabs.iter().find(|t| t.id == o).cloned())
        } else {
            None
        };
        let next = back
            .or_else(|| {
                tabs.iter()
                    .filter(|t| t.pin.borrow().is_none() && t.id != closed.id)
                    .nth(i.saturating_sub(self.pins().len()))
                    .cloned()
            })
            .or_else(|| {
                tabs.iter()
                    .rev()
                    .find(|t| t.pin.borrow().is_none() && t.id != closed.id)
                    .cloned()
            });
        match next {
            Some(n) => self.select(&n.id),
            None => {
                *self.active_id.borrow_mut() = None;
                self.tell(Event::Active);
            }
        }
    }

    /// Tabs closed as one act (Browser.closingTogether): remembered
    /// together, so that one ⇧⌘T brings every one of them back, and the one
    /// you were on, if it went too, in front.
    pub fn closing_together(&self, kind: CloseKind, close: impl FnOnce()) {
        let batch = crate::ids::uuid();
        let was = self.active_id.borrow().clone();
        *self.batching.borrow_mut() = Some((batch.clone(), kind));
        close();
        *self.batching.borrow_mut() = None;
        if let Some(was) = was {
            let mut g = self.ghosts.borrow_mut();
            if let Some(at) = g
                .iter()
                .rposition(|x| x.batch.as_deref() == Some(batch.as_str()) && x.id == was)
            {
                g[at].front = true;
            }
        }
        self.settle_close();
    }

    /// Each bulk close has one place in the list, however many tabs it held
    /// (Browser.recentlyClosed): newest first.
    pub fn recently_closed(&self) -> Vec<Ghost> {
        let mut batches: Vec<String> = Vec::new();
        self.ghosts
            .borrow()
            .iter()
            .rev()
            .filter(|g| match &g.batch {
                None => true,
                Some(b) => {
                    let first = !batches.iter().any(|x| x == b);
                    if first {
                        batches.push(b.clone());
                    }
                    first
                }
            })
            .cloned()
            .collect()
    }

    /// What the History menu calls a ghost (Browser.closedTitle).
    pub fn closed_title(&self, ghost: &Ghost) -> String {
        let Some(batch) = ghost.batch.as_deref() else {
            return ghost.entry.title.clone();
        };
        let count = self
            .ghosts
            .borrow()
            .iter()
            .filter(|g| g.batch.as_deref() == Some(batch))
            .count();
        match ghost.kind {
            CloseKind::Group => "Closed Group".into(),
            CloseKind::Clear if count == 1 => "Cleared Tab".into(),
            CloseKind::Clear => format!("{count} Cleared Tabs"),
            CloseKind::Tabs if count == 1 => "Closed Tab".into(),
            CloseKind::Tabs => format!("{count} Closed Tabs"),
        }
    }

    /// What ⇧⌘T brings back, for the menu to say (Browser.reopenTitle).
    pub fn reopen_title(&self) -> String {
        let last = self.ghosts.borrow().last().cloned();
        match last {
            Some(g) if g.batch.is_some() => format!("Reopen {}", self.closed_title(&g)),
            _ => "Reopen Closed Tab".into(),
        }
    }

    /// ⇧⌘T: the last tab closed, back where it was — or, if it went with
    /// others in one act, all of them (Browser.reopen).
    pub fn reopen(&self) {
        let last = self.ghosts.borrow().last().cloned();
        let Some(g) = last else { return };
        if let Some(batch) = g.batch.clone() {
            self.reopen_batch(&batch);
            return;
        }
        self.ghosts.borrow_mut().pop();
        let tab = Tab::from_entry(&g.entry, &self.space.borrow());
        self.adopt(&tab);
        let at = self.safe_insertion_index(g.index);
        self.tabs.borrow_mut().insert(at, tab.clone());
        self.tell(Event::Tabs);
        self.select(&tab.id);
    }

    /// Everything one bulk close closed, back as it was (Browser.reopen(batch:)):
    /// each tab at its place, the newest closed first, so each goes into the
    /// row as it stood just before that tab left it, and the one you were on
    /// in front. A pair closed together is a pair again, made as it stands
    /// rather than through pair(), which would wake both pages.
    pub fn reopen_batch(&self, batch: &str) {
        let members: Vec<Ghost> = self
            .ghosts
            .borrow()
            .iter()
            .filter(|g| g.batch.as_deref() == Some(batch))
            .cloned()
            .collect();
        self.ghosts
            .borrow_mut()
            .retain(|g| g.batch.as_deref() != Some(batch));
        let mut back: std::collections::HashMap<String, String> = std::collections::HashMap::new();
        let mut front: Option<String> = None;
        for ghost in members.iter().rev() {
            let tab = Tab::from_entry(&ghost.entry, &self.space.borrow());
            self.adopt(&tab);
            let at = self.safe_insertion_index(ghost.index);
            self.tabs.borrow_mut().insert(at, tab.clone());
            back.insert(ghost.id.clone(), tab.id.clone());
            if ghost.front {
                front = Some(tab.id.clone());
            }
            if let Some(partner) = ghost.partner.as_ref().and_then(|p| back.get(p)).cloned() {
                self.repair(&tab.id, &partner, ghost.on_left);
            }
        }
        self.tell(Event::Tabs);
        if let Some(front) = front {
            self.select(&front);
        }
        self.save_soon();
    }

    /// Two tabs coming back from one close made a pair again, as they stand
    /// (no focus taken, no page woken).
    fn repair(&self, id: &str, partner: &str, on_left: bool) {
        let mut splits = self.splits.borrow_mut();
        if let Some(at) = splits.iter().position(|p| p.contains(partner)) {
            let pair = &mut splits[at];
            if pair.tabs.len() >= crate::split::MOST || pair.contains(id) {
                return;
            }
            let beside = pair.tabs.iter().position(|m| m == partner).unwrap_or(0);
            let place = if on_left { beside } else { beside + 1 };
            pair.tabs.insert(place, id.to_string());
            pair.sizes = session::even(pair.tabs.len());
            return;
        }
        let tabs = if on_left {
            vec![id.to_string(), partner.to_string()]
        } else {
            vec![partner.to_string(), id.to_string()]
        };
        splits.push(crate::split::TabSplit::new(tabs, Some(id.to_string())));
    }

    /// Where a tab coming back goes, never inside a split but after it
    /// (Browser.safeInsertionIndex).
    fn safe_insertion_index(&self, proposed: usize) -> usize {
        let tabs = self.tabs.borrow();
        let index = proposed.min(tabs.len());
        if index >= tabs.len() {
            return index;
        }
        let here = tabs[index].id.clone();
        let splits = self.splits.borrow();
        let Some(pair) = splits.iter().find(|p| p.contains(&here)) else {
            return index;
        };
        if pair.tabs.first().map(String::as_str) == Some(here.as_str()) {
            return index;
        }
        // Inside a split: after its last page.
        pair.tabs
            .last()
            .and_then(|last| tabs.iter().position(|t| &t.id == last))
            .map(|i| i + 1)
            .unwrap_or(index + 1)
    }

    /// Pins a tab, wearing its site's letter, at its present page; or takes
    /// the pin off.
    /// A pin back to the page it was pinned at (Browser.goHome). At home
    /// already, upstream edits its letter; that comes with Pins.swift.
    pub fn go_home(&self, tab: &TabRef) {
        if tab.pin.borrow().is_none() {
            return;
        }
        let home = tab.home.borrow().clone();
        let Some(home) = home else { return };
        if tab
            .address()
            .is_some_and(|a| crate::tab::same_page(&home, &a))
        {
            return;
        }
        tab.go(&home);
        self.save_soon();
    }

    /// Pins every space shows: while spaces are in use (Prefs.showsSharedPins;
    /// upstream's sharesPins is always on).
    pub fn shows_shared_pins(&self) -> bool {
        crate::prefs::with(|p| p.uses_spaces())
    }

    /// A pin's own title (Browser.settlePinTitle), taken from its page only
    /// while it has none worth keeping: none yet, or the host that stood in
    /// for the page's title, and the pin is showing the page it was pinned
    /// at. Anything else it has — a name brought in from Arc or Zen, the
    /// page's title when pinned — stays, wherever the pin goes.
    pub fn settle_pin_title(tab: &TabRef) {
        let had = tab.pin_title.borrow().clone().unwrap_or_default();
        let home = tab.home.borrow().clone();
        let host = home
            .as_deref()
            .and_then(|h| crate::curtain::host(Some(h)))
            .unwrap_or_default();
        if !(had.is_empty() || had == host || Some(had.as_str()) == home.as_deref()) {
            return;
        }
        let (Some(home), Some(here)) = (home, tab.address()) else {
            return;
        };
        if tab.asleep() || tab.title().is_empty() || !crate::tab::same_page(&home, &here) {
            return;
        }
        *tab.pin_title.borrow_mut() = Some(tab.title());
    }

    /// The pins as the row has them (Browser.pinDefs).
    pub fn pin_defs(&self) -> Vec<crate::pins::PinDef> {
        self.tabs
            .borrow()
            .iter()
            .filter(|t| t.pin.borrow().is_some() && !t.shy)
            .map(|t| {
                if t.pin_id.borrow().is_none() {
                    *t.pin_id.borrow_mut() = Some(crate::ids::uuid());
                }
                Browser::settle_pin_title(t);
                crate::pins::PinDef {
                    id: t.pin_id.borrow().clone().unwrap_or_default(),
                    letter: t.pin.borrow().clone().unwrap_or_default(),
                    home: t
                        .home
                        .borrow()
                        .clone()
                        .or_else(|| t.address())
                        .unwrap_or_default(),
                    title: t
                        .pin_title
                        .borrow()
                        .clone()
                        .filter(|p| !p.is_empty())
                        .unwrap_or_else(|| t.title()),
                    name: t.name.borrow().clone(),
                    listed: t.listed.get().filter(|l| *l),
                    folder: t.pin_folder.borrow().clone(),
                    // A pair pinned together is a pair in every window
                    // (Browser.pinDefs).
                    pair: self.pinned_pair(t).map(|p| p.id.clone()),
                    titled: t.pin_title.borrow().is_some().then_some(true),
                }
            })
            .collect()
    }

    /// The pins as they are here, written down: the space's own, and the
    /// ones every space shows (only from a row that holds them).
    fn write_pins(&self) {
        let defs = self.pin_defs();
        let everywhere: std::collections::HashSet<String> = self
            .tabs
            .borrow()
            .iter()
            .filter(|t| t.everywhere.get())
            .filter_map(|t| t.pin_id.borrow().clone())
            .collect();
        let (own, shared) = crate::pins::split(&defs, &everywhere);
        crate::pins::set(&self.space.borrow(), own);
        if let Some(shared) = crate::pins::shared_to_write(&shared, self.shows_shared_pins()) {
            crate::pins::set_shared(crate::pins::PERSONAL, shared);
        }
    }

    /// A row's pins made to match pins.json: the shared ones first, then the
    /// space's own, each found among the row's pinned tabs by its id (or its
    /// letter and page), made asleep at its page when the row has none for
    /// it. Pinned tabs no def names are closed (Browser.reconcilePins).
    pub fn reconcile_pins(&self, row: Vec<TabRef>, space: &str) -> Vec<TabRef> {
        let showing = self.shows_shared_pins();
        let shared = if showing {
            crate::pins::shared(crate::pins::PERSONAL)
        } else {
            vec![]
        };
        let shared_ids: std::collections::HashSet<&str> =
            shared.iter().map(|p| p.id.as_str()).collect();
        let defs = crate::pins::row(&crate::pins::defs(space), &shared, showing);
        let (mut pinned, loose): (Vec<TabRef>, Vec<TabRef>) = row
            .into_iter()
            .partition(|t| t.pin.borrow().is_some() && !t.shy);
        if defs.is_empty() && !pinned.is_empty() {
            // Nothing written yet: the row's own pins are what there is.
            return pinned.into_iter().chain(loose).collect();
        }
        let mut out = vec![];
        for def in &defs {
            let at = pinned
                .iter()
                .position(|t| t.pin_id.borrow().as_deref() == Some(def.id.as_str()))
                .or_else(|| {
                    pinned.iter().position(|t| {
                        t.pin_id.borrow().is_none()
                            && t.pin.borrow().as_deref() == Some(def.letter.as_str())
                            && t.home.borrow().clone().unwrap_or_default() == def.home
                    })
                })
                .or_else(|| pinned.iter().position(|t| t.pin_id.borrow().is_none()));
            let tab = match at {
                Some(i) => pinned.remove(i),
                None => {
                    let t = Tab::new(false, space);
                    self.adopt(&t);
                    t.restore(&def.home, &def.title, def.name.clone());
                    *t.icon.borrow_mut() = crate::icons::with(|f| f.cached(Some(&def.home)));
                    t
                }
            };
            *tab.pin_id.borrow_mut() = Some(def.id.clone());
            tab.everywhere.set(shared_ids.contains(def.id.as_str()));
            *tab.pin.borrow_mut() = Some(def.letter.clone());
            *tab.name.borrow_mut() = def.name.clone();
            tab.listed.set(def.listed.filter(|l| *l));
            *tab.home.borrow_mut() = Some(def.home.clone());
            *tab.pin_folder.borrow_mut() = def.folder.clone();
            // Its own title, kept wherever the pin goes (PinDef.titled).
            *tab.pin_title.borrow_mut() = def
                .titled
                .unwrap_or(false)
                .then(|| def.title.clone())
                .filter(|t| !t.is_empty());
            out.push(tab);
        }
        for gone in pinned {
            if let Some(v) = gone.built() {
                v.terminate_web_process();
            }
        }
        out.extend(loose);
        // The squares, then the rows; with pin folders on, the rows in the
        // order their folders draw them.
        let (pins, loose): (Vec<TabRef>, Vec<TabRef>) = out
            .into_iter()
            .partition(|t| t.pin.borrow().is_some() && !t.shy);
        let tiered: Vec<TabRef> = crate::browser_pin_folders::tiered(pins)
            .into_iter()
            .chain(loose)
            .collect();
        if crate::prefs::with(|p| p.pin_folders()) {
            crate::browser_pin_folders::arranged_pins(&tiered, &crate::pin_folders::folders(space))
        } else {
            tiered
        }
    }

    /// Pin menu › Keep in Every Space: this space's pin, shown by every space
    /// from now on, after the shared ones.
    pub fn share_everywhere(&self, id: &str) {
        let Some(tab) = self.tab(id) else { return };
        if !self.shows_shared_pins()
            || tab.pin.borrow().is_none()
            || tab.everywhere.get()
            || tab.shy
        {
            return;
        }
        self.save_now();
        let Some(pin) = tab.pin_id.borrow().clone() else {
            return;
        };
        let space = self.space.borrow().clone();
        let (own, shared) = crate::pins::share(
            &pin,
            &crate::pins::defs(&space),
            &crate::pins::shared(crate::pins::PERSONAL),
        );
        crate::pins::set_shared(crate::pins::PERSONAL, shared);
        crate::pins::set(&space, own);
        self.shared_pins_changed();
    }

    /// Pin menu › Only in This Space: a shared pin kept by this space alone,
    /// first among its own. The other spaces close theirs.
    pub fn keep_here(&self, id: &str) {
        let Some(tab) = self.tab(id) else { return };
        if !tab.everywhere.get() {
            return;
        }
        let Some(pin) = tab.pin_id.borrow().clone() else {
            return;
        };
        let space = self.space.borrow().clone();
        let (own, shared) = crate::pins::unshare(
            &pin,
            &crate::pins::defs(&space),
            &crate::pins::shared(crate::pins::PERSONAL),
        );
        crate::pins::set(&space, own);
        crate::pins::set_shared(crate::pins::PERSONAL, shared);
        self.shared_pins_changed();
    }

    /// The shared pins changed: this row follows, and the parked spaces'
    /// rows when they come back (reconciled in switch_space).
    fn shared_pins_changed(&self) {
        let space = self.space.borrow().clone();
        let row = self.tabs.borrow().clone();
        let row = self.reconcile_pins(row, &space);
        *self.tabs.borrow_mut() = row;
        self.tell(Event::Tabs);
        self.save_now();
    }

    /// Pin Tab / Unpin Tab, as the menu has them.
    pub fn toggle_pin(&self, id: &str) {
        let Some(tab) = self.tab(id) else { return };
        if tab.pin.borrow().is_some() {
            self.unpin(&tab, false);
        } else {
            self.pin(&tab, false);
        }
    }

    pub fn pinned_count(&self) -> usize {
        self.tabs
            .borrow()
            .iter()
            .filter(|t| t.pin.borrow().is_some())
            .count()
    }

    /// `listed`: as a row under the squares rather than as a square. A page
    /// in Split View brings the rest of its split along, pinned together and
    /// always as rows, which draw a split as one (a square has room for one
    /// page), when every page of it can be a pin; otherwise it leaves the
    /// split and is pinned alone.
    pub fn pin(&self, tab: &TabRef, listed: bool) {
        if tab.pin.borrow().is_none()
            && let Some(members) = self.pinnable_split(tab)
        {
            for member in &members {
                self.pin_keeping(member, true, true);
            }
            self.tell(Event::Tabs);
            return;
        }
        self.pin_keeping(tab, listed, false);
        self.tell(Event::Tabs);
    }

    /// `keeping_split`: still in its Split View, for a split pinned whole.
    fn pin_keeping(&self, tab: &TabRef, listed: bool, keeping_split: bool) {
        // Pins are the space's, kept on disk and shown in every window: a
        // private tab can't be one, or its page would outlive it there. An
        // already-pinned tab stays as it is: pinned with its pair, it stays
        // in the pair.
        if tab.shy || tab.page().is_some() || tab.pin.borrow().is_some() {
            return;
        }
        if !keeping_split {
            self.leave_split(&tab.id);
        }
        let previous_group = tab.group_id.borrow_mut().take();
        self.remove_empty_group(previous_group.as_deref());
        *tab.pin.borrow_mut() = Some(tab.monogram());
        *tab.home.borrow_mut() = tab.pending().or_else(|| tab.address());
        *tab.pin_id.borrow_mut() = Some(crate::ids::uuid());
        // Pinned tabs live at the head of the row, in the order they were
        // pinned, so their letters never move under your hand: a square
        // after the squares, a row after the rows.
        tab.listed.set(listed.then_some(true));
        self.settle_pin(tab, false);
        self.save_now();
    }

    /// The pages of the tab's Split View, when every one of them could be a
    /// pin: web pages, none private, none pinned yet.
    pub fn pinnable_split(&self, tab: &TabRef) -> Option<Vec<TabRef>> {
        let pair = self.split_for(&tab.id)?;
        let members: Vec<TabRef> = pair.tabs.iter().filter_map(|id| self.tab(id)).collect();
        (members.len() == pair.tabs.len()
            && members
                .iter()
                .all(|m| m.pin.borrow().is_none() && m.is_web() && !m.shy && m.page().is_none()))
        .then_some(members)
    }

    /// The Split View a pin is in with other pins alone (see pin).
    pub fn pinned_pair(&self, tab: &TabRef) -> Option<crate::split::TabSplit> {
        if tab.pin.borrow().is_none() {
            return None;
        }
        let pair = self
            .splits
            .borrow()
            .iter()
            .find(|s| s.contains(&tab.id))
            .cloned()?;
        let members: Vec<TabRef> = pair.tabs.iter().filter_map(|id| self.tab(id)).collect();
        (members.len() == pair.tabs.len() && members.iter().all(|m| m.pin.borrow().is_some()))
            .then_some(pair)
    }

    /// A pin put where its kind goes: a square after the squares, a row
    /// after the rows (`first`: at the top of the rows).
    fn settle_pin(&self, tab: &TabRef, first: bool) {
        let mut row = self.tabs.borrow().clone();
        let Some(here) = row.iter().position(|t| t.id == tab.id) else {
            return;
        };
        row.remove(here);
        let squares = row
            .iter()
            .filter(|t| t.pin.borrow().is_some() && t.listed.get() != Some(true))
            .count();
        let pins = row.iter().filter(|t| t.pin.borrow().is_some()).count();
        let at = if tab.listed.get() == Some(true) {
            if first { squares } else { pins }
        } else {
            squares
        };
        row.insert(at, tab.clone());
        *self.tabs.borrow_mut() = row;
    }

    /// `keeping_split`: still in its Split View, for a pinned split carried
    /// out among the tabs whole (see unpin_dropped).
    pub fn unpin(&self, tab: &TabRef, keeping_split: bool) {
        // Pinned with a pair: both pages come out of the pins, still a Split
        // View among the tabs (the pair acts as a group).
        if !keeping_split && let Some(pair) = self.pinned_pair(tab) {
            let members: Vec<TabRef> = pair.tabs.iter().filter_map(|id| self.tab(id)).collect();
            for member in &members {
                self.clear_pin(member);
            }
            // The pair stays side by side where the pins were; move it as
            // one to the head of the loose tabs, in its order.
            let mut row: Vec<TabRef> = self
                .tabs
                .borrow()
                .iter()
                .filter(|t| !pair.contains(&t.id))
                .cloned()
                .collect();
            let at = row
                .iter()
                .position(|t| t.pin.borrow().is_none())
                .unwrap_or(row.len());
            row.splice(at..at, members);
            *self.tabs.borrow_mut() = row;
            self.tell(Event::Tabs);
            self.save_now();
            return;
        }
        self.clear_pin(tab);
        // Back out of the pinned block, to the head of the loose tabs.
        if let Some(here) = self.index(&tab.id) {
            let home = self.pinned_count();
            let mut tabs = self.tabs.borrow_mut();
            let t = tabs.remove(here);
            let at = home.min(tabs.len());
            tabs.insert(at, t);
        }
        self.tell(Event::Tabs);
        self.save_now();
    }

    /// A tab's pin bits dropped; it stays where it is in the row, so a pair
    /// taken out together keeps its order (see unpin).
    fn clear_pin(&self, tab: &TabRef) {
        // One every space shows: out of them all, as unpinning in one window
        // is out of every window.
        if tab.everywhere.replace(false)
            && let Some(pid) = tab.pin_id.borrow().clone()
        {
            let left: Vec<_> = crate::pins::shared(crate::pins::PERSONAL)
                .into_iter()
                .filter(|p| p.id != pid)
                .collect();
            crate::pins::set_shared(crate::pins::PERSONAL, left);
        }
        *tab.pin.borrow_mut() = None;
        tab.listed.set(None);
        *tab.pin_folder.borrow_mut() = None;
        *tab.home.borrow_mut() = None;
        *tab.pin_id.borrow_mut() = None;
    }

    /// A pin brought over from another browser: asleep at its page until
    /// clicked, after the pins already here.
    pub fn add_pin(&self, url: &str, title: &str) -> TabRef {
        let tab = Tab::new(false, &self.space.borrow());
        self.adopt(&tab);
        tab.restore(url, title, None);
        *tab.pin.borrow_mut() = Some(crate::tab::monogram_for(Some(url)));
        *tab.home.borrow_mut() = Some(url.to_string());
        *tab.pin_id.borrow_mut() = Some(crate::ids::uuid());
        let at = self
            .tabs
            .borrow()
            .iter()
            .position(|t| t.pin.borrow().is_none())
            .unwrap_or(self.tabs.borrow().len());
        self.tabs.borrow_mut().insert(at, tab.clone());
        self.tell(Event::Tabs);
        tab
    }

    /// A tab brought over from another browser: asleep at its page, at the
    /// end of this space, until it is clicked (ImportPanel's takeSession).
    pub fn open_asleep(&self, url: &str, title: &str) -> TabRef {
        let tab = Tab::new(false, &self.space.borrow());
        self.adopt(&tab);
        tab.restore(url, title, None);
        self.tabs.borrow_mut().push(tab.clone());
        self.tell(Event::Tabs);
        tab
    }

    /// Moves a tab to `to` among all the tabs.
    pub fn move_tab(&self, id: &str, to: usize) {
        let Some(i) = self.index(id) else { return };
        let mut tabs = self.tabs.borrow_mut();
        let t = tabs.remove(i);
        let to = to.min(tabs.len());
        tabs.insert(to, t);
        drop(tabs);
        self.tell(Event::Tabs);
    }

    /// ⌘1…⌘8 the tab at that place, ⌘9 the last.
    /// The tabs ⌘1–⌘9 count through, in order (Browser.tabShortcutTargets).
    pub fn tab_shortcut_targets(&self) -> Vec<String> {
        self.tabs.borrow().iter().map(|t| t.id.clone()).collect()
    }

    /// Browser.tabShortcutNumbers.
    pub fn tab_shortcut_numbers(&self) -> std::collections::HashMap<String, usize> {
        crate::tab_shortcut_hint::numbers(
            self.command_held.get(),
            crate::prefs::with(|p| p.shows_tab_shortcuts()),
            &self.tab_shortcut_targets(),
        )
    }

    /// Ctrl went down or up: the numbers show or go.
    pub fn set_command_held(&self, held: bool) {
        if self.command_held.get() == held {
            return;
        }
        self.command_held.set(held);
        if crate::prefs::with(|p| p.shows_tab_shortcuts()) {
            self.tell(Event::Tabs);
        }
    }

    /// The row's tabs the switcher offers (Browser.switcherRow): not a pin
    /// put down, nor a grouped tab put away, which hold no page and are
    /// drawn dimmed in the column as closed. With Settings › Tabs ›
    /// ⌃Tab leaves out pinned tabs on, pins are left out. The tab you're on
    /// stays, whatever it is.
    pub fn switcher_row(&self) -> Vec<String> {
        let current = self.switcher_current();
        let leaves_out_pins = prefs::with(|p| p.switcher_leaves_out_pins());
        let groups_on = crate::browser_tab_groups::uses_tab_groups();
        self.tabs
            .borrow()
            .iter()
            .filter(|t| {
                let mine = Some(t.id.as_str()) == current.as_deref();
                self.stands_in_row(t)
                    && (!leaves_out_pins || t.pin.borrow().is_none() || mine)
                    && (mine
                        || !t.asleep()
                        || (t.pin.borrow().is_none() && !(groups_on && self.group_of(t).is_some())))
            })
            .map(|t| t.id.clone())
            .collect()
    }

    /// What the switcher counts as the tab you are on: a pair's left page
    /// stands for both (Browser.switchTabs).
    fn switcher_current(&self) -> Option<String> {
        let active = self.active_id.borrow().clone()?;
        Some(
            self.split_for(&active)
                .and_then(|p| p.tabs.first().cloned())
                .unwrap_or(active),
        )
    }

    /// The tab looked at before this one, among those standing in the row
    /// (Browser.tabBefore).
    pub fn tab_before(&self, tab: &TabRef) -> Option<TabRef> {
        let row: Vec<TabRef> = self
            .tabs
            .borrow()
            .iter()
            .filter(|t| self.stands_in_row(t))
            .cloned()
            .collect();
        let ids: Vec<String> = row.iter().map(|t| t.id.clone()).collect();
        let id = self.switcher.borrow().last_left(&ids, &tab.id)?;
        row.into_iter().find(|t| t.id == id)
    }

    /// ⌃ let go, or a card clicked (Browser.commitTabSwitch).
    pub fn commit_tab_switch(&self, picking: Option<&str>) {
        let Some(target) = self.switcher.borrow_mut().finish(picking) else {
            return;
        };
        self.tell(Event::Switcher);
        if self.tab(&target).is_some() {
            self.select(&target);
        } else {
            // A moon: its small window comes forward, and the row stays as
            // it was (Little.swift).
            if let Some(window) = crate::little::holding(&target) {
                window.front();
            }
        }
    }

    /// ⌃Tab (or its key) pressed: the switcher comes up, or walks on.
    pub fn recent_step(&self, backwards: bool) {
        let row = self.switcher_row();
        let Some(current) = self.switcher_current() else {
            return;
        };
        // The small windows beside the grid, as its moons (Little.swift).
        let moons = crate::little::stacked();
        self.switcher.borrow_mut().partners = self.switcher_partners();
        let started = self
            .switcher
            .borrow_mut()
            .step_with_moons(&row, &current, backwards, &moons);
        if !started {
            return;
        }
        // Shown a moment after the first press: a quick ⌃Tab just goes back.
        let shown = self.switcher.borrow().visible;
        if !shown {
            let me = self.me.borrow().clone();
            gtk::glib::timeout_add_local_once(std::time::Duration::from_millis(150), move || {
                if let Some(b) = me.upgrade() {
                    let mut s = b.switcher.borrow_mut();
                    if s.active() && !s.visible {
                        s.visible = true;
                        drop(s);
                        b.tell(Event::Switcher);
                    }
                }
            });
        }
        self.tell(Event::Switcher);
    }

    /// ⌃ let go: the card picked is the tab on screen.
    /// Browser.switcherPartners: each pair's left page and its right, so
    /// one card stands for both.
    pub fn switcher_partners(&self) -> std::collections::HashMap<String, String> {
        let mut out = std::collections::HashMap::new();
        for split in self.splits.borrow().iter() {
            if let (Some(left), Some(right)) = (split.tabs.first(), split.tabs.get(1)) {
                out.entry(left.clone()).or_insert_with(|| right.clone());
            }
        }
        out
    }

    /// Browser.switcherPlanet: the row as the switcher's grid shows it,
    /// for a small window's switcher to show as its planet.
    pub fn switcher_planet(&self) -> Vec<String> {
        let row: Vec<String> = self.tabs.borrow().iter().map(|t| t.id.clone()).collect();
        let current = self.active().map(|t| t.id.clone());
        let behind_first = crate::prefs::with(|p| p.switcher_behind_first());
        self.switcher
            .borrow()
            .ordered(&row, current.as_deref(), behind_first)
    }

    pub fn recent_finish(&self) {
        if !self.switcher.borrow().active() {
            return;
        }
        // A moon picked is its small window, not a tab of this row
        // (Browser.commitTabSwitch).
        self.commit_tab_switch(None);
    }

    pub fn select_number(&self, n: usize) {
        let tabs: Vec<_> = self
            .tab_shortcut_targets()
            .iter()
            .filter_map(|id| self.tab(id))
            .collect();
        let pick = if n == 9 {
            tabs.last().cloned()
        } else {
            tabs.get(n.saturating_sub(1)).cloned()
        };
        if let Some(t) = pick {
            self.select(&t.id);
        }
    }

    /// ⌃Tab and ⌃⇧Tab: the next tab or the one before, going round.
    pub fn step(&self, by: isize) {
        let tabs = self.tabs.borrow().clone();
        if tabs.is_empty() {
            return;
        }
        let at = self
            .active()
            .and_then(|a| tabs.iter().position(|t| t.id == a.id))
            .unwrap_or(0) as isize;
        let n = tabs.len() as isize;
        let next = ((at + by) % n + n) % n;
        self.select(&tabs[next as usize].id);
    }

    // MARK: - The field

    pub fn engine(&self) -> Engine {
        prefs::with(|p| Engine::from_raw(&p.engine_raw()).unwrap_or_default())
    }

    pub fn search_url(&self, text: &str) -> Option<String> {
        let custom = prefs::with(|p| p.custom_engine());
        engine::url(text, &self.engine().template(&custom))
    }

    /// Where the field asks the engine about what is typed, if anywhere
    /// (EngineSuggest.swift): only with the switch on, never from a private
    /// tab, never for a keyword's words, and only for words that may leave.
    pub fn engine_question(&self, typed: &str) -> Option<String> {
        if !prefs::with(|p| p.engine_suggests())
            || self.switching.get()
            || self.active().is_some_and(|t| t.shy)
            || !crate::engine_suggest::sendable(typed)
        {
            return None;
        }
        // A site in the field is asked only when it is your engine: the
        // switch says your engine, so words typed to Reddit never go to
        // Google, nor words typed to Google when DuckDuckGo is yours.
        if let Some(site) = self.site_chip.borrow().as_ref() {
            let custom = prefs::with(|p| p.custom_engine());
            if crate::engine::bare_host(&self.engine().template(&custom)).as_deref()
                != Some(site.host.as_str())
            {
                return None;
            }
        } else if Keyword::find(typed, &self.keywords()).is_some() {
            return None;
        }
        let custom = prefs::with(|p| p.custom_suggest());
        crate::engine_suggest::url(
            typed.trim(),
            self.engine(),
            &custom,
            crate::engine_suggest::test_endpoint().as_deref(),
        )
    }

    /// Browser.lockSiteOffer: Tab takes the offered site into the field as
    /// a chip, and what was typed to find it goes.
    pub fn lock_site_offer(&self) -> bool {
        if self.site_chip.borrow().is_some() {
            return false;
        }
        let Some(site) = self.site_offer.borrow_mut().take() else {
            return false;
        };
        *self.typed.borrow_mut() = String::new();
        *self.site_chip.borrow_mut() = Some(site);
        self.tell(Event::Field);
        true
    }

    /// Esc with a site in the field: the site goes, the field stays
    /// (Browser.letGo).
    pub fn drop_site_chip(&self) -> bool {
        let had = self.site_chip.borrow_mut().take().is_some();
        if had {
            self.tell(Event::Field);
        }
        had
    }

    /// "red": Reddit's search, a Tab away (Browser.guess). Always on: it
    /// only adds a command, so upstream has no switch for it.
    pub fn site_offer_for(&self, typed: &str) -> Option<crate::site_search::SearchSite> {
        if self.switching.get() || self.site_chip.borrow().is_some() {
            return None;
        }
        // The sites learned from visits are Personal's (SiteSearch.match).
        crate::site_search::find(
            typed,
            self.profile == crate::profiles::PERSONAL_ID,
            &self.keywords(),
            &|sites: &[crate::site_search::SearchSite]| {
                crate::history::with(|h| {
                    h.visits(&sites.iter().map(|s| s.host.clone()).collect::<Vec<_>>())
                })
            },
        )
    }

    /// Browser.searchedOffers: what was searched on this site before, under
    /// the search itself.
    pub fn searched_offers(
        &self,
        words: &str,
        site: &crate::site_search::SearchSite,
    ) -> Vec<crate::history::Suggestion> {
        if self.active().is_some_and(|t| t.shy) {
            return vec![];
        }
        let needle = words.to_lowercase();
        let host = site
            .host
            .split('/')
            .next()
            .unwrap_or(&site.host)
            .to_string();
        let past = crate::history::with(|h| {
            crate::site_search::past_searches(site, &h.everything(&host), 24)
        });
        past.into_iter()
            .filter(|w| {
                let w = w.to_lowercase();
                w.starts_with(&needle) && w != needle
            })
            .take(if words.is_empty() { 5 } else { 3 })
            .filter_map(|word| {
                site.url(&word).map(|url| crate::history::Suggestion {
                    key: word.clone(),
                    title: String::new(),
                    url,
                    kind: crate::history::Kind::Searched,
                    tab: None,
                })
            })
            .collect()
    }

    /// Shift+Return in the field (Browser.submitToShiftEngine): what was
    /// typed searched with the second engine, when Settings › Search gives
    /// one. Says whether it took the Return.
    pub fn submit_to_shift_engine(&self, text: &str) -> bool {
        let Some(engine) = prefs::with(|p| p.shift_engine_raw()) else {
            return false;
        };
        let custom = prefs::with(|p| p.shift_custom());
        let Some(which) = Engine::from_raw(&engine) else {
            return false;
        };
        let template = which.template(&custom);
        let Some(url) = engine::url(text, &template) else {
            return true;
        };
        *self.site_chip.borrow_mut() = None;
        let tab = self
            .active()
            .or_else(|| self.tabs.borrow().first().cloned());
        if let Some(t) = tab {
            t.go(&url);
        }
        self.editing.set(false);
        self.typed.borrow_mut().clear();
        self.tell(Event::Field);
        true
    }

    pub fn keywords(&self) -> Vec<Keyword> {
        prefs::with(|p| p.store().get("search.keywords").unwrap_or_default())
    }

    /// Where Return takes what was typed: a file, an address, a keyword's
    /// site, else a search.
    pub fn destination(&self, typed: &str) -> Option<String> {
        // A site in the field: what is typed searches it, whatever it looks
        // like (Browser.destination).
        if let Some(site) = self.site_chip.borrow().as_ref() {
            return site.url(typed);
        }
        if let Some(u) = address::file(typed).or_else(|| address::url(typed)) {
            return Some(address::reachable(&u).unwrap_or(u));
        }
        let keywords = self.keywords();
        if let Some((k, rest)) = Keyword::find(typed, &keywords)
            && let Some(u) = engine::url(&rest, &k.template)
        {
            return Some(u);
        }
        self.search_url(typed)
    }

    /// Whether going back from the first page of this tab closes it
    /// (Settings › Tabs › Going back from a link's first page closes its tab,
    /// Browser.armSwipeClose): only a tab something opened, never a pin, a
    /// pop-up window's page or a page lifted into a small window.
    pub fn leave_closes(&self, tab: &TabRef) -> bool {
        crate::prefs::with(|p| p.swipe_back_closes())
            && crate::little::holding(&tab.id).is_none()
            && tab.opener.borrow().is_some()
            && tab.pin.borrow().is_none()
    }

    /// Back pressed on a tab's first page: the tab closes and you land on
    /// whoever opened it, which is what going back from a link's page means
    /// (Browser.close(_:goingBack:)).
    pub fn leave_back(&self, tab: &TabRef) -> bool {
        if !self.leave_closes(tab) || self.tab(&tab.id).is_none() {
            return false;
        }
        if let Some(opener) = tab.opener.borrow().clone()
            && self.tab(&opener).is_some()
        {
            self.select(&opener);
        }
        self.close(&tab.id);
        true
    }

    /// A tab opened only to send a file to disk: it never had a page, so it
    /// goes rather than sitting there empty, and you land back on whoever
    /// opened it (Browser.dropEmpty). Judged by WebKitGTK's own list too — a
    /// tab with any page behind it is never one opened for a file.
    pub fn drop_empty(&self, tab: &TabRef) {
        if tab.committed_page().is_some() || tab.pin.borrow().is_some() {
            return;
        }
        if tab
            .built()
            .and_then(|v| v.back_forward_list())
            .and_then(|l| l.current_item())
            .is_some()
        {
            return;
        }
        // Without its address, it is not offered back by ⇧⌘T either.
        tab.forget();
        if self.tabs.borrow().len() < 2 {
            return;
        }
        if self.active().is_some_and(|a| a.id == tab.id)
            && let Some(opener) = tab.opener.borrow().clone()
            && self.tab(&opener).is_some()
        {
            self.select(&opener);
        }
        self.close(&tab.id);
    }

    /// ⌘K's last row: where what was typed goes when it isn't an open page.
    /// On a blank tab that tab takes it, as before; over a page, a new tab
    /// (Browser.switcherFallback). The switcher proposes nothing but pages
    /// you have open, and it still has to accept an address typed into it:
    /// the two fields look alike, and a Return that quietly does nothing is
    /// the worst answer either could give.
    pub fn switcher_fallback(&self, typed: &str) -> Option<crate::history::Suggestion> {
        let words = typed.trim_matches(' ');
        if words.is_empty() {
            return None;
        }
        let url = self.destination(words)?;
        let is_address =
            crate::address::file(words).is_some() || crate::address::url(words).is_some();
        let here = self.active().is_none_or(|t| t.is_blank());
        let title = match (is_address, here) {
            (true, true) => "Open in this tab",
            (true, false) => "Open in a new tab",
            (false, true) => "Search in this tab",
            (false, false) => "Search in a new tab",
        };
        Some(crate::history::Suggestion {
            key: words.to_string(),
            title: title.to_string(),
            url,
            kind: if is_address {
                crate::history::Kind::Known
            } else {
                crate::history::Kind::Search
            },
            tab: None,
        })
    }

    /// Return in the field: a new tab, or the page in front, goes there
    /// (Browser.goFromField).
    pub fn commit(&self, typed: &str) {
        let Some(url) = self.destination(typed) else {
            return;
        };
        // An address typed out, not a search: kept under the name it was
        // typed by if the site sends you elsewhere.
        let typed_address = crate::address::url(typed).is_some();
        self.commit_to(&url, typed_address);
    }

    /// Where Return in the field sends an address: the field's own tab, or a
    /// new one for the floating new tab and for ⌘K over a page, whose words
    /// never take the page the field was raised over (Browser.goFromField).
    pub fn commit_to(&self, url: &str, typed_address: bool) {
        crate::history::visit(url, None);
        // Words given to ⌘K over a page go to a new tab (switcherFallback).
        let from_switcher = self.switching.get() && self.active().is_some_and(|t| !t.is_blank());
        let new = self.for_new_tab.get() || from_switcher || self.active().is_none();
        self.end_editing();
        let going = if new {
            Some(self.open(Some(url), false))
        } else if let Some(t) = self.active() {
            t.go(url);
            self.tell(Event::Active);
            Some(t)
        } else {
            None
        };
        if typed_address && let Some(t) = going {
            self.typed_to
                .borrow_mut()
                .insert(t.id.clone(), (url.to_string(), std::time::Instant::now()));
        }
    }

    /// The address typed to a tab, taken away as its page comes in: the one
    /// typed less than half a minute ago, and only when it sent you to
    /// another site (Browser.typedTo's use in didFinish).
    pub fn typed_elsewhere(&self, id: &str, arrived: &str) -> Option<String> {
        let (url, at) = self.typed_to.borrow_mut().remove(id)?;
        if at.elapsed() > std::time::Duration::from_secs(30) {
            return None;
        }
        let host = |u: &str| {
            url::Url::parse(u)
                .ok()
                .and_then(|p| p.host_str().map(crate::history::stripped))
        };
        (host(&url) != host(arrived)).then_some(url)
    }

    // MARK: - Session

    pub fn restore_session(&self) {
        let space = self.space.borrow().clone();
        let saved = self.twinned(self.read_row(&space), &space);
        let mut row = vec![];
        for e in &saved.tabs {
            // A tab still in its small window: written so a quit keeps it,
            // not made a second time while it is open.
            if let Some(lifted) = &e.lifted
                && crate::little::holding(lifted).is_some()
            {
                continue;
            }
            let t = Tab::from_entry(e, &space);
            self.adopt(&t);
            row.push(t);
        }
        // Split views name tabs by their place in the saved row: they are
        // found before the pins are matched to pins.json.
        let saved_ids: Vec<String> = row.iter().map(|t| t.id.clone()).collect();
        let row = self.reconcile_pins(row, &space);
        self.tabs.borrow_mut().extend(row);
        let tabs = self.tabs.borrow().clone();
        let by_id: std::collections::HashMap<&str, &TabRef> =
            tabs.iter().map(|t| (t.id.as_str(), t)).collect();
        let saved_tabs: Vec<TabRef> = saved_ids
            .iter()
            .filter_map(|id| by_id.get(id.as_str()).map(|t| (*t).clone()))
            .collect();
        let ids: Vec<String> = saved_tabs.iter().map(|t| t.id.clone()).collect();
        self.restore_splits(&saved.splits, &ids);
        // A pair pinned together in another window is a pair here too
        // (Browser.pinnedPairs), beside the splits the session already has.
        let row = self.tabs.borrow().clone();
        let had = self.splits.borrow().clone();
        let pairs = self.pinned_pairs(&row, &space, &had);
        if !pairs.is_empty() {
            self.splits.borrow_mut().extend(pairs);
        }
        self.restore_groups(saved.groups.as_deref().unwrap_or_default());
        let front = if saved.tabs.is_empty() || saved.active < 0 {
            None
        } else {
            saved_tabs
                .get(saved.active as usize)
                .cloned()
                .or_else(|| tabs.iter().find(|t| t.pin.borrow().is_none()).cloned())
        };
        self.tell(Event::Tabs);
        if let Some(f) = front {
            self.select(&f.id);
        }
        self.twins_soon();
    }

    pub fn shape(&self) -> Shape {
        let tabs = self.tabs.borrow();
        let entries: Vec<_> = tabs
            .iter()
            .filter(|t| !t.is_blank() || t.pin.borrow().is_some())
            .map(|t| t.entry())
            .collect();
        // Tabs lifted into small windows, written after the row and
        // marked, so a quit keeps them and a relaunch puts them back where
        // they came from (Little.swift's parked).
        let space = self.space.borrow().clone();
        let me = self.me.borrow().upgrade();
        let mut entries = entries;
        if let Some(me) = me {
            for tab in crate::little::parked(&me, &space) {
                let mut entry = tab.entry();
                entry.lifted = Some(tab.id.clone());
                entries.push(entry);
            }
        }
        let kept: Vec<_> = tabs
            .iter()
            .filter(|t| !t.is_blank() || t.pin.borrow().is_some())
            .collect();
        let kept_ids: Vec<String> = kept.iter().map(|t| t.id.clone()).collect();
        let active = self
            .active_id
            .borrow()
            .as_ref()
            .and_then(|id| kept.iter().position(|t| &t.id == id))
            .map(|i| i as i64)
            .unwrap_or(-1);
        Shape {
            tabs: entries,
            active,
            groups: self.group_records(),
            splits: self.split_records(&kept_ids),
        }
    }

    pub fn save_now(&self) {
        if self.retired.get() {
            return;
        }
        self.write_pins();
        let space = self.space.borrow().clone();
        self.write_row(&space, &self.shape(), true);
        self.twins_soon();
    }

    /// Saved a moment after the last change, not at every one.
    pub fn save_soon(&self) {
        if self.retired.get() {
            return;
        }
        // The other windows hear at once; the file waits a moment.
        self.twins_soon();
        if self.saving.replace(true) {
            return;
        }
        let me = self.me.borrow().clone();
        gtk::glib::timeout_add_local_once(std::time::Duration::from_millis(800), move || {
            if let Some(b) = me.upgrade() {
                b.saving.set(false);
                let space = b.space.borrow().clone();
                b.write_row(&space, &b.shape(), false);
            }
        });
    }

    // MARK: - this window's rows, wherever they are kept

    /// A space's row as saved: the session files' for the oldest window of
    /// its profile, this window's own for any other (Browser.readRow).
    pub fn read_row(&self, space: &str) -> Shape {
        if self.uses_files.get() {
            session::read(space)
        } else {
            self.rows
                .borrow()
                .get(space)
                .cloned()
                .unwrap_or_else(empty_row)
        }
    }

    /// Browser.writeRow.
    pub fn write_row(&self, space: &str, shape: &Shape, now: bool) {
        if self.uses_files.get() {
            session::write(now, space, shape);
        } else {
            self.rows
                .borrow_mut()
                .insert(space.to_string(), shape.clone());
        }
    }

    /// Every row this window has, by space: the one on screen, and the
    /// rest as saved — a parked space's row is written as it changes here
    /// (Browser.allRows).
    fn all_rows(&self) -> std::collections::HashMap<String, Shape> {
        let mut rows = std::collections::HashMap::new();
        for space in self.spaces() {
            let saved = self.read_row(&space.id);
            if !saved.tabs.is_empty() {
                rows.insert(space.id, saved);
            }
        }
        rows.insert(self.space.borrow().clone(), self.shape());
        rows
    }

    /// The oldest window of its profile closed: this one's rows go into the
    /// profile's session files, every space's — an empty row where it has
    /// none, or the closed window's would come back there
    /// (Browser.takeFiles).
    pub fn take_files(&self) {
        if self.uses_files.get() {
            return;
        }
        let rows = self.all_rows();
        self.uses_files.set(true);
        let mut spaces: Vec<String> = self.spaces().into_iter().map(|s| s.id).collect();
        let here = self.space.borrow().clone();
        if !spaces.contains(&here) {
            spaces.push(here);
        }
        for space in spaces {
            let row = rows.get(&space).cloned().unwrap_or_else(empty_row);
            session::write(true, &space, &row);
        }
        self.rows.borrow_mut().clear();
    }

    /// The last window of its profile closing, others open: its rows stay
    /// in the profile's files, written now, and nothing it does from here
    /// on touches them — the next window of the profile opens with its
    /// tabs (Browser.leaveFiles).
    pub fn leave_files(&self) {
        if !self.uses_files.get() {
            return;
        }
        self.save_now();
        let rows = self.all_rows();
        *self.rows.borrow_mut() = rows;
        self.uses_files.set(false);
    }
}

/// A row with no tabs (Session.Shape(tabs: [], active: 0)).
fn empty_row() -> Shape {
    Shape {
        active: -1,
        ..Shape::default()
    }
}

impl Browser {
    /// A line that rises from the bottom, says one thing, and leaves: 1.7
    /// seconds for a word, 4 for a file just saved, which it also offers to
    /// show (ContentView.announcement).
    pub fn announce(self: &Rc<Self>, text: &str) {
        self.announce_file(text, None);
    }

    pub fn announce_file(self: &Rc<Self>, text: &str, file: Option<std::path::PathBuf>) {
        let seconds = if file.is_none() { 1.7 } else { 4.0 };
        *self.announcement.borrow_mut() = Some(text.to_string());
        *self.announced_file.borrow_mut() = file;
        if let Some(old) = self.hush.borrow_mut().take() {
            old.remove();
        }
        self.tell(Event::Announcement);
        let me = Rc::downgrade(self);
        let work = gtk::glib::timeout_add_local_once(
            std::time::Duration::from_secs_f64(seconds),
            move || {
                if let Some(b) = me.upgrade() {
                    b.hush.borrow_mut().take();
                    *b.announcement.borrow_mut() = None;
                    *b.announced_file.borrow_mut() = None;
                    b.tell(Event::Announcement);
                }
            },
        );
        *self.hush.borrow_mut() = Some(work);
    }
}

/// A page as a Markdown link, its title the text (Browser.markdownLink). A
/// backslash first, so the ones added next aren't doubled; then both
/// brackets, either of which would end or break the link's text.
pub fn markdown_link(title: &str, url: &str) -> String {
    let text = title
        .replace('\\', "\\\\")
        .replace('[', "\\[")
        .replace(']', "\\]");
    format!("[{text}]({url})")
}

#[cfg(test)]
mod link_tests {
    #[test]
    fn a_markdown_link_escapes_what_would_break_it() {
        assert_eq!(
            super::markdown_link("A [odd] \\ name", "https://a.test/"),
            "[A \\[odd\\] \\\\ name](https://a.test/)"
        );
    }
}

/// What Open File… offers (Browser.openableFiles). The Mac's UTTypes as the
/// endings they stand for, since a GTK filter is written in endings.
pub const OPENABLE_FILES: &[&str] = &[
    "html", "htm", "xhtml", "mhtml", "pdf", "png", "jpg", "jpeg", "gif", "webp", "heic", "tif",
    "tiff", "bmp", "txt",
];

impl Browser {
    /// File › Open File… (⌘O): files chosen in the dialog, each in a tab in
    /// front. Upstream's save/open panels are sheets on the window; GTK's
    /// dialog is the same thing here.
    pub fn open_file(self: &Rc<Self>) {
        let filter = gtk::FileFilter::new();
        filter.set_name(Some("Pages, pictures and text"));
        for end in OPENABLE_FILES {
            filter.add_suffix(end);
        }
        let filters = gtk::gio::ListStore::new::<gtk::FileFilter>();
        filters.append(&filter);
        let dialog = gtk::FileDialog::builder()
            .title("Open File")
            .filters(&filters)
            .default_filter(&filter)
            .build();
        let parent = crate::windows::of(self).map(|w| w.window.clone());
        let me = Rc::downgrade(self);
        dialog.open_multiple(
            parent
                .as_ref()
                .map(gtk::prelude::Cast::upcast_ref::<gtk::Window>),
            gtk::gio::Cancellable::NONE,
            move |answer| {
                let (Ok(files), Some(b)) = (answer, me.upgrade()) else {
                    return;
                };
                for i in 0..files.n_items() {
                    let Some(file) = files
                        .item(i)
                        .and_then(|o| gtk::prelude::Cast::downcast::<gtk::gio::File>(o).ok())
                    else {
                        continue;
                    };
                    b.open(Some(&file.uri()), false);
                }
            },
        );
    }

    /// The save dialog for a page, named after its title (or its site), in
    /// Downloads (Browser.askWhereToSave). The tab it was opened for is kept,
    /// even if another is in front when it finishes.
    fn ask_where_to_save(
        self: &Rc<Self>,
        ending: &'static str,
        what: &str,
        save: impl Fn(&Rc<Self>, &TabRef, std::path::PathBuf) + 'static,
    ) {
        let Some(tab) = self.active().filter(|t| t.is_web()) else {
            return;
        };
        let title = tab.title();
        let title = title.trim();
        let stem = if title.is_empty() {
            tab.address()
                .and_then(|a| crate::curtain::host(Some(&a)))
                .unwrap_or_else(|| "Page".into())
        } else {
            title.to_string()
        }
        .replace('/', "-")
        .replace(':', "-");
        let name = if stem.to_lowercase().ends_with(&format!(".{ending}")) {
            stem
        } else {
            format!("{stem}.{ending}")
        };
        let filter = gtk::FileFilter::new();
        filter.set_name(Some(what));
        filter.add_suffix(ending);
        let filters = gtk::gio::ListStore::new::<gtk::FileFilter>();
        filters.append(&filter);
        let dialog = gtk::FileDialog::builder()
            .initial_name(&name)
            .filters(&filters)
            .default_filter(&filter)
            .build();
        dialog.set_initial_folder(Some(&gtk::gio::File::for_path(crate::prefs::with(|p| {
            p.downloads()
        }))));
        let parent = crate::windows::of(self).map(|w| w.window.clone());
        let me = Rc::downgrade(self);
        dialog.save(
            parent
                .as_ref()
                .map(gtk::prelude::Cast::upcast_ref::<gtk::Window>),
            gtk::gio::Cancellable::NONE,
            move |answer| {
                let (Ok(file), Some(b)) = (answer, me.upgrade()) else {
                    return;
                };
                let Some(mut path) = file.path() else { return };
                if path.extension().is_none() {
                    path.set_extension(ending);
                }
                save(&b, &tab, path);
            },
        );
    }

    /// File › Save Page As…: the page with its pictures and styles in one
    /// file. Upstream saves a Safari web archive; WebKitGTK has no such
    /// writer, so this is MHTML, which it does write and read back.
    pub fn save_page(self: &Rc<Self>) {
        self.ask_where_to_save(
            "mhtml",
            "Page with everything in it (MHTML)",
            |b, tab, path| b.save_page_to(tab, path),
        );
    }

    /// The writing half, which a headless check drives without the dialog
    /// (`save:PATH`).
    pub fn save_page_to(self: &Rc<Self>, tab: &TabRef, path: std::path::PathBuf) {
        let Some(view) = tab.built() else { return };
        let file = gtk::gio::File::for_path(&path);
        let me = Rc::downgrade(self);
        webkit6::prelude::WebViewExt::save_to_file(
            &view,
            &file,
            webkit6::SaveMode::Mhtml,
            gtk::gio::Cancellable::NONE,
            move |done| {
                let Some(b) = me.upgrade() else { return };
                if done.is_ok() {
                    b.announce_file("Page saved", Some(path));
                } else {
                    b.announce("The page couldn't be saved");
                }
            },
        );
    }

    /// File › Export as PDF…: unlike Print, no dialog — the page straight to
    /// the file, as WebKitGTK's print operation writes it.
    pub fn export_pdf(self: &Rc<Self>) {
        self.ask_where_to_save("pdf", "PDF", |b, tab, path| b.export_pdf_to(tab, path));
    }

    /// The writing half (`pdf:PATH` in a headless check).
    pub fn export_pdf_to(self: &Rc<Self>, tab: &TabRef, path: std::path::PathBuf) {
        let Some(view) = tab.built() else { return };
        let print = webkit6::PrintOperation::new(&view);
        let settings = gtk::PrintSettings::new();
        settings.set(
            gtk::PRINT_SETTINGS_OUTPUT_URI,
            Some(&format!("file://{}", path.display())),
        );
        settings.set_printer("Print to File");
        print.set_print_settings(&settings);
        let me = Rc::downgrade(self);
        print.connect_finished(move |_| {
            if let Some(b) = me.upgrade() {
                b.announce_file("Saved as PDF", Some(path.clone()));
            }
        });
        print.print();
    }

    /// History › Clear Browsing Data… (⇧⌘⌫): the history page with its
    /// sweeps already showing (Browser.clearBrowsingData's recallMode).
    pub fn clear_browsing_data(self: &Rc<Self>) {
        crate::recall::clearing_next();
        self.open(Some("search://history"), false);
    }
}

impl Browser {
    /// The tabs under this one in the row (Browser.tabsBelow), for Close
    /// Tabs Below. The row already follows the groups' order, including
    /// folded members. Both pages of a clicked split stay; pins keep their
    /// places too.
    pub fn tabs_below(&self, tab: &TabRef) -> Vec<TabRef> {
        let tabs = self.tabs.borrow();
        let Some(index) = tabs.iter().position(|t| t.id == tab.id) else {
            return Vec::new();
        };
        let members = self
            .splits
            .borrow()
            .iter()
            .find(|p| p.contains(&tab.id))
            .map(|p| p.tabs.clone())
            .unwrap_or_default();
        let end = members
            .iter()
            .filter_map(|id| tabs.iter().position(|t| &t.id == id))
            .max()
            .map(|last| last.max(index))
            .unwrap_or(index);
        tabs.iter()
            .skip(end + 1)
            .filter(|t| t.pin.borrow().is_none())
            .cloned()
            .collect()
    }
}

#[cfg(test)]
mod closing_tests {
    use super::{Browser, CloseKind};

    fn row(space: &str, n: usize) -> crate::browser::BrowserRef {
        let b = Browser::new(space);
        for i in 0..n {
            let t = crate::tab::Tab::new(false, space);
            t.restore(&format!("https://a{i}.test/"), &format!("a{i}"), None);
            b.tabs.borrow_mut().push(t);
        }
        let first = b.tabs.borrow()[0].id.clone();
        *b.active_id.borrow_mut() = Some(first);
        b
    }

    #[test]
    fn tabs_closed_together_all_come_back_on_one_reopen() {
        crate::move_picked::tests::on_webkit(|| {
            let b = row("test-closing-batch", 4);
            let going: Vec<String> = b.tabs.borrow()[1..].iter().map(|t| t.id.clone()).collect();
            b.closing_together(CloseKind::Tabs, || {
                for id in &going {
                    b.close(id);
                }
            });
            assert_eq!(b.tabs.borrow().len(), 1);
            assert_eq!(b.ghosts.borrow().len(), 3);
            // One place in the list, not three.
            assert_eq!(b.recently_closed().len(), 1);
            assert_eq!(b.reopen_title(), "Reopen 3 Closed Tabs");
            b.reopen();
            assert_eq!(b.tabs.borrow().len(), 4);
            assert!(b.ghosts.borrow().is_empty());
            let addresses: Vec<String> = b
                .tabs
                .borrow()
                .iter()
                .filter_map(|t| t.rest_address())
                .collect();
            assert_eq!(
                addresses,
                [
                    "https://a0.test/",
                    "https://a1.test/",
                    "https://a2.test/",
                    "https://a3.test/"
                ]
            );
        });
    }

    #[test]
    fn the_one_in_front_when_it_began_is_in_front_again() {
        crate::move_picked::tests::on_webkit(|| {
            let b = row("test-closing-front", 3);
            let was = b.tabs.borrow()[1].id.clone();
            *b.active_id.borrow_mut() = Some(was.clone());
            let going: Vec<String> = b.tabs.borrow().iter().map(|t| t.id.clone()).collect();
            b.closing_together(CloseKind::Tabs, || {
                for id in &going {
                    b.close(id);
                }
            });
            let front = b.ghosts.borrow().iter().filter(|g| g.front).count();
            assert_eq!(front, 1);
            b.reopen();
            let active = b.active_id.borrow().clone().expect("one in front");
            let at = b.index(&active).expect("in the row");
            assert_eq!(at, 1, "the second tab is in front again");
        });
    }

    #[test]
    fn a_tab_closed_on_its_own_still_comes_back_alone() {
        crate::move_picked::tests::on_webkit(|| {
            let b = row("test-closing-alone", 3);
            let (one, two) = (b.tabs.borrow()[1].id.clone(), b.tabs.borrow()[2].id.clone());
            b.close(&one);
            b.close(&two);
            assert_eq!(b.reopen_title(), "Reopen Closed Tab");
            b.reopen();
            assert_eq!(b.tabs.borrow().len(), 2);
            assert_eq!(b.ghosts.borrow().len(), 1);
        });
    }

    #[test]
    fn close_tabs_below_leaves_the_pins_and_both_halves_of_a_split() {
        crate::move_picked::tests::on_webkit(|| {
            let b = row("test-closing-below", 4);
            let (left, right) = (b.tabs.borrow()[1].id.clone(), b.tabs.borrow()[2].id.clone());
            b.splits.borrow_mut().push(crate::split::TabSplit::new(
                vec![left.clone(), right.clone()],
                Some(left.clone()),
            ));
            let tab = b.tab(&left).expect("the left half");
            let below: Vec<String> = b.tabs_below(&tab).iter().map(|t| t.id.clone()).collect();
            assert!(!below.contains(&right), "the other half of the split stays");
            assert_eq!(below.len(), 1, "only the tab after the pair goes");
        });
    }
}

impl Browser {
    /// ⌥⇧⌘D (Browser.pauseDusk): every page as its site made it, until
    /// pressed again or Search quits. For showing someone a site the way
    /// they see it.
    pub fn pause_dusk(self: &Rc<Self>) {
        if !crate::prefs::with(|p| p.darkens_pages()) {
            return;
        }
        let paused = crate::dusk::pause(!crate::dusk::paused());
        for tab in self.tabs.borrow().iter() {
            tab.redusk();
        }
        self.announce(if paused {
            "Pages as their sites made them, until ⌥⇧⌘D"
        } else {
            "Light pages darkened again"
        });
    }

    /// ⌘W (Browser.closeFront): what is in front goes — the field raised
    /// over a page, then a peek, then a side panel, then the tab. Escape
    /// puts things away in the same order, so the two keys agree on what is
    /// in front.
    pub fn close_front(self: &Rc<Self>, peek: Option<&Rc<crate::peek::Peek>>) {
        // The field ⌘L or ⌘K raised over a page: it looks the same whichever
        // key raised it, and ⌘W closed the page under it unless ⌘T had. A
        // blank tab's field is the tab itself, and goes with it as before.
        if self.editing.get() && self.active().is_some_and(|t| !t.is_blank()) {
            self.end_editing();
            return;
        }
        if let Some(peek) = peek.filter(|p| p.showing()) {
            peek.close();
            return;
        }
        if self.side_panel_showing() {
            self.close_side_panel();
            return;
        }
        if let Some(tab) = self.active() {
            self.close(&tab.id);
        }
    }
}

impl Browser {
    /// A page from history that is a search's results reads as the search it
    /// was (Browser.readAsSearches): "naruto vs one piece" on Reddit, instead
    /// of reddit.com/search/?q=naruto%20vs%20one%20piece. It still goes to
    /// that page. One that is the search the field is already offering —
    /// your engine for exactly what was typed — isn't shown twice, and
    /// "naruto+vs" and "naruto%20vs" are two pages but one search.
    pub fn read_as_searches(
        &self,
        list: Vec<crate::history::Suggestion>,
        typed: &str,
    ) -> Vec<crate::history::Suggestion> {
        use crate::history::Kind;
        if !list.iter().any(|s| s.kind == Kind::Visited) {
            return list;
        }
        let custom = prefs::with(|p| p.custom_engine());
        let engine = self.engine().template(&custom);
        let mut sites = vec![crate::site_search::SearchSite {
            name: self.engine().title().to_string(),
            host: engine::bare_host(&engine).unwrap_or_default(),
            template: engine.clone(),
            aliases: Vec::new(),
        }];
        sites.extend(self.keywords().iter().filter_map(|k| {
            crate::engine::accepts(&k.template).then(|| crate::site_search::SearchSite {
                name: k.name().to_string(),
                host: k.name().to_string(),
                template: k.template.clone(),
                aliases: Vec::new(),
            })
        }));
        sites.extend(crate::site_search::built_in());
        sites.extend(crate::site_search::learned());
        let asked = typed.trim().to_lowercase();
        let mut seen: Vec<String> = Vec::new();
        list.into_iter()
            .filter_map(|place| {
                if place.kind != Kind::Visited {
                    return Some(place);
                }
                let found = sites.iter().find_map(|site| {
                    crate::site_search::words(&place.url, site).map(|w| (site, w))
                });
                let Some((site, words)) = found else {
                    return Some(place);
                };
                if site.template == engine && words.to_lowercase() == asked {
                    return None;
                }
                let key = format!("{} {}", site.host, words.to_lowercase());
                if seen.contains(&key) {
                    return None;
                }
                seen.push(key);
                Some(crate::history::Suggestion {
                    key: words,
                    title: site.name.clone(),
                    url: place.url,
                    kind: Kind::Searched,
                    tab: None,
                })
            })
            .collect()
    }
}

#[cfg(test)]
mod field_tests {
    use super::Browser;
    use crate::history::{Kind, Suggestion};

    fn visited(url: &str) -> Suggestion {
        Suggestion {
            key: url.to_string(),
            title: "a page".into(),
            url: url.to_string(),
            kind: Kind::Visited,
            tab: None,
        }
    }

    #[test]
    fn a_results_page_from_history_reads_as_the_search_it_was() {
        crate::move_picked::tests::on_webkit(|| {
            let b = Browser::new("test-read-as-searches");
            let read = b.read_as_searches(
                vec![
                    visited("https://www.reddit.com/search/?q=naruto%20vs%20one%20piece"),
                    visited("https://example.test/plain"),
                ],
                "nar",
            );
            assert_eq!(read.len(), 2);
            assert_eq!(read[0].kind, Kind::Searched);
            assert_eq!(read[0].key, "naruto vs one piece");
            assert_eq!(read[0].title, "Reddit");
            assert_eq!(
                read[0].url,
                "https://www.reddit.com/search/?q=naruto%20vs%20one%20piece"
            );
            assert_eq!(read[1].kind, Kind::Visited, "a plain page is left alone");
        });
    }

    #[test]
    fn one_search_twice_over_is_listed_once() {
        crate::move_picked::tests::on_webkit(|| {
            let b = Browser::new("test-read-as-searches-twice");
            let read = b.read_as_searches(
                vec![
                    visited("https://www.reddit.com/search/?q=naruto+vs"),
                    visited("https://www.reddit.com/search/?q=naruto%20vs"),
                ],
                "nar",
            );
            assert_eq!(read.len(), 1);
        });
    }

    #[test]
    fn the_search_the_field_already_offers_is_not_shown_twice() {
        crate::move_picked::tests::on_webkit(|| {
            let b = Browser::new("test-read-as-searches-engine");
            let engine = b.engine().template("");
            let url = crate::engine::url("cats", &engine).expect("a search");
            let read = b.read_as_searches(vec![visited(&url)], " Cats ");
            assert!(
                read.is_empty(),
                "the engine's own search for what was typed"
            );
        });
    }
}

/// ⌘Z, just after a close (Browser.LastClose): which browser closed what,
/// and the row as it stood once the close was through.
struct LastClose {
    browser: *const Browser,
    /// The ghost it left: the tab it was, and when it was closed.
    ghost: (String, f64),
    scene: Option<Vec<String>>,
}

thread_local! {
    static LAST_CLOSE: RefCell<Option<LastClose>> = const { RefCell::new(None) };
}

/// Anything else done since: ⌘Z is the page's again (Browser.lastClose = nil).
pub fn forget_close() {
    LAST_CLOSE.with(|c| *c.borrow_mut() = None);
}

impl Browser {
    /// What `LastClose.scene` compares (Browser.closeScene): the tab in
    /// front, then the row.
    fn close_scene(&self) -> Vec<String> {
        let mut out: Vec<String> = self.active_id.borrow().clone().into_iter().collect();
        out.extend(self.tabs.borrow().iter().map(|t| t.id.clone()));
        out
    }

    /// A close just remembered: ⌘Z's to undo while it stays the last thing
    /// done (Browser.remember's second half).
    fn remembered_close(&self) {
        let Some(ghost) = self.ghosts.borrow().last().map(|g| (g.id.clone(), g.at)) else {
            return;
        };
        LAST_CLOSE.with(|c| {
            *c.borrow_mut() = Some(LastClose {
                browser: self as *const Browser,
                ghost,
                scene: None,
            })
        });
    }

    /// The row read once the close is through — a tab in front still to be
    /// chosen, a bulk close's other tabs still to go. Upstream waits a turn
    /// of the main queue for that; here the act itself says when it is
    /// over, which is the same moment and needs no timer.
    fn settle_close(&self) {
        LAST_CLOSE.with(|c| {
            if let Some(last) = c.borrow_mut().as_mut()
                && std::ptr::eq(last.browser, self)
                && last.scene.is_none()
            {
                last.scene = Some(self.close_scene());
            }
        });
    }

    /// Whether ⌘Z brings back a close (Browser.canUndoClose): the one made
    /// last here, with nothing done since, not even a window closed.
    pub fn can_undo_close(&self) -> bool {
        let window_closed = crate::windows::last_closed_at().unwrap_or(f64::MIN);
        LAST_CLOSE.with(|c| {
            c.borrow().as_ref().is_some_and(|last| {
                std::ptr::eq(last.browser, self)
                    && self.ghosts.borrow().last().is_some_and(|g| {
                        (g.id.clone(), g.at) == last.ghost && window_closed <= g.at
                    })
                    && last.scene.as_ref().is_none_or(|s| *s == self.close_scene())
            })
        })
    }

    /// ⌘Z, just after a close (Browser.undoClose): what ⇧⌘T would bring
    /// back, once.
    pub fn undo_close(&self) {
        if !self.can_undo_close() {
            return;
        }
        forget_close();
        self.reopen();
    }

    /// The same tabs in another order, for the pin folders
    /// (Browser.rearrangeTabs); anything else is turned away.
    pub fn rearrange_tabs(&self, row: Vec<TabRef>) {
        let now: Vec<String> = self.tabs.borrow().iter().map(|t| t.id.clone()).collect();
        let asked: Vec<String> = row.iter().map(|t| t.id.clone()).collect();
        if asked.len() != now.len() || asked == now {
            return;
        }
        let mut a = asked.clone();
        let mut b = now.clone();
        a.sort();
        b.sort();
        if a != b {
            return;
        }
        *self.tabs.borrow_mut() = row;
        self.tell(Event::Tabs);
    }

    /// Arc's Clear, on the line above the tabs that come and go
    /// (Browser.clearTabs): each of them closed as ⌘W closes it, and all of
    /// it remembered as one, so a single ⇧⌘T puts every tab back. Pins stay,
    /// and so does a tab group: a section you named is one you are keeping.
    /// The page on screen goes last — closed first, a neighbour would wake
    /// only to be closed.
    ///
    /// Upstream's `clear` then opens an empty tab in front and its undo
    /// takes that tab away again (Browser.lastClear). Here the field over an
    /// empty row *is* that tab (see home_grid), so there is none to make or
    /// to take away.
    pub fn clear_tabs(&self) {
        let going: Vec<TabRef> = self
            .tabs
            .borrow()
            .iter()
            .filter(|t| t.pin.borrow().is_none() && self.group_of(t).is_none())
            .cloned()
            .collect();
        if going.is_empty() {
            return;
        }
        let on = self.on_screen();
        self.closing_together(CloseKind::Clear, || {
            for t in going.iter().filter(|t| !on.contains(&t.id)) {
                self.close(&t.id);
            }
            for t in going.iter().filter(|t| on.contains(&t.id)) {
                self.close(&t.id);
            }
        });
    }
}

#[cfg(test)]
mod undo_close_tests {
    use super::{Browser, CloseKind};

    fn row(space: &str, n: usize) -> crate::browser::BrowserRef {
        let b = Browser::new(space);
        for i in 0..n {
            let t = crate::tab::Tab::new(false, space);
            t.restore(&format!("https://a{i}.test/"), &format!("a{i}"), None);
            b.tabs.borrow_mut().push(t);
        }
        let first = b.tabs.borrow().first().map(|t| t.id.clone());
        *b.active_id.borrow_mut() = first;
        b
    }

    #[test]
    fn the_tab_just_closed_comes_back_on_an_undo() {
        crate::move_picked::tests::on_webkit(|| {
            let b = row("test-undo-close", 3);
            let going = b.tabs.borrow()[2].id.clone();
            b.close(&going);
            assert!(b.can_undo_close(), "the close is the last thing done");
            b.undo_close();
            assert_eq!(b.tabs.borrow().len(), 3);
            assert!(b.ghosts.borrow().is_empty());
            assert!(!b.can_undo_close(), "once only");
        });
    }

    /// Nothing done since, not even a window closed (Browser.canUndoClose's
    /// Browsers.lastClosedAt).
    #[test]
    fn a_window_closed_since_turns_the_undo_down() {
        crate::move_picked::tests::on_webkit(|| {
            let b = row("test-undo-close-window", 3);
            let going = b.tabs.borrow()[2].id.clone();
            b.close(&going);
            assert!(b.can_undo_close());
            let at = b.ghosts.borrow().last().map(|g| g.at).unwrap_or_default();
            crate::windows::window_closed(at + 1.0);
            assert!(!b.can_undo_close(), "a window closed since");
            b.undo_close();
            assert_eq!(b.tabs.borrow().len(), 2, "nothing came back");
            crate::windows::window_closed(f64::MIN);
        });
    }

    #[test]
    fn a_row_changed_since_keeps_its_undo_to_itself() {
        crate::move_picked::tests::on_webkit(|| {
            let b = row("test-undo-close-moved", 3);
            let going = b.tabs.borrow()[2].id.clone();
            b.close(&going);
            let t = crate::tab::Tab::new(false, "test-undo-close-moved");
            b.adopt(&t);
            b.tabs.borrow_mut().push(t);
            assert!(!b.can_undo_close(), "a tab opened since");
            b.undo_close();
            assert_eq!(b.tabs.borrow().len(), 3, "nothing came back");
        });
    }

    #[test]
    fn a_bulk_close_comes_back_whole_on_an_undo() {
        crate::move_picked::tests::on_webkit(|| {
            let b = row("test-undo-close-batch", 4);
            let going: Vec<String> = b.tabs.borrow()[1..].iter().map(|t| t.id.clone()).collect();
            b.closing_together(CloseKind::Tabs, || {
                for id in &going {
                    b.close(id);
                }
            });
            assert!(b.can_undo_close());
            b.undo_close();
            assert_eq!(b.tabs.borrow().len(), 4);
        });
    }

    #[test]
    fn clear_takes_the_loose_tabs_and_one_reopen_brings_them_back() {
        crate::move_picked::tests::on_webkit(|| {
            let b = row("test-clear-tabs", 3);
            // A pin stays, as Clear keeps it.
            let pin = crate::tab::Tab::new(false, "test-clear-tabs");
            pin.restore("https://pinned.test/", "pinned", None);
            *pin.pin.borrow_mut() = Some("P".into());
            b.adopt(&pin);
            b.tabs.borrow_mut().insert(0, pin.clone());
            b.clear_tabs();
            assert_eq!(b.tabs.borrow().len(), 1, "the pin alone");
            assert_eq!(b.tabs.borrow()[0].id, pin.id);
            assert_eq!(b.reopen_title(), "Reopen 3 Cleared Tabs");
            b.reopen();
            assert_eq!(b.tabs.borrow().len(), 4);
        });
    }

    #[test]
    fn the_same_tabs_in_another_order_are_taken_and_anything_else_turned_away() {
        crate::move_picked::tests::on_webkit(|| {
            let b = row("test-rearrange", 3);
            let mut row: Vec<crate::tab::TabRef> = b.tabs.borrow().clone();
            row.reverse();
            let want: Vec<String> = row.iter().map(|t| t.id.clone()).collect();
            b.rearrange_tabs(row);
            let now: Vec<String> = b.tabs.borrow().iter().map(|t| t.id.clone()).collect();
            assert_eq!(now, want);
            // One short: turned away.
            let short = b.tabs.borrow()[..2].to_vec();
            b.rearrange_tabs(short);
            assert_eq!(b.tabs.borrow().len(), 3);
            // A stranger among them: turned away.
            let mut odd: Vec<crate::tab::TabRef> = b.tabs.borrow()[..2].to_vec();
            odd.push(crate::tab::Tab::new(false, "test-rearrange"));
            b.rearrange_tabs(odd);
            let after: Vec<String> = b.tabs.borrow().iter().map(|t| t.id.clone()).collect();
            assert_eq!(after, want);
        });
    }

    #[test]
    fn only_twelve_steps_of_closes_are_kept() {
        crate::move_picked::tests::on_webkit(|| {
            let b = row("test-ghost-cap", 0);
            for i in 0..15 {
                let t = crate::tab::Tab::new(false, "test-ghost-cap");
                t.restore(&format!("https://g{i}.test/"), &format!("g{i}"), None);
                b.adopt(&t);
                b.tabs.borrow_mut().push(t.clone());
                b.close(&t.id);
            }
            assert_eq!(b.ghosts.borrow().len(), 12);
            assert_eq!(
                b.ghosts.borrow()[0].entry.url,
                "https://g3.test/",
                "the oldest went first"
            );
        });
    }
}

/// What a private tab took off its page, kept for that page only
/// (Browser.passingVeils): never written down, hidden.json included.
thread_local! {
    static PASSING: RefCell<std::collections::HashMap<String, Vec<crate::curtain::Veil>>> =
        RefCell::new(std::collections::HashMap::new());
}

impl Browser {
    /// Said when the page keeps what you picked on screen whatever its
    /// stylesheet says (Browser.keptOnScreen).
    pub const KEPT_ON_SCREEN: &'static str =
        "The page keeps that on screen — try ↑ for what's around it";

    /// Whether the picker is on (Browser.veiling), and on which tab.
    pub fn veiling(&self) -> bool {
        self.picking.borrow().is_some()
    }

    /// ⇧⌘H (Browser.toggleHiding): the picker over the page, or off. The
    /// list of what is hidden here goes, as upstream's does; Capture…'s
    /// layer is snap's, which closes itself.
    pub fn toggle_hiding(self: &Rc<Self>) {
        if self.veiling() {
            return self.stop_hiding();
        }
        let Some(tab) = self.active().filter(|t| t.is_web()) else {
            return;
        };
        crate::snap::stop(self);
        tab.start_picking();
        *self.picking.borrow_mut() = Some(tab.id.clone());
        // The keyboard to the page, for ↑ and ↓ (see Veiling.picker): left
        // in the address field or the column, they would never reach it.
        if let Some(view) = tab.built() {
            view.grab_focus();
        }
    }

    /// The picker off (Browser.stopHiding).
    pub fn stop_hiding(&self) {
        let Some(id) = self.picking.borrow_mut().take() else {
            return;
        };
        if let Some(tab) = self.tab(&id) {
            tab.stop_picking();
        }
    }

    /// The picker ended from the page itself (Browser's onPickEnd).
    pub fn picking_ended(&self, id: &str) {
        let mine = self.picking.borrow().as_deref() == Some(id);
        if mine {
            *self.picking.borrow_mut() = None;
        }
    }

    /// A private tab's own veils, as CSS (Browser.passingCSS).
    pub fn passing_css(&self, id: &str) -> String {
        PASSING.with(|p| {
            p.borrow()
                .get(id)
                .map(|list| {
                    list.iter()
                        .map(|v| format!("\n{}", v.rule()))
                        .collect::<String>()
                })
                .unwrap_or_default()
        })
    }

    /// Something picked on a page (Browser's onVeil): a private tab writes
    /// nothing down and keeps it for that page only; every other tab hides
    /// it on the site for good. Either way it is said once the page shows
    /// it gone, not before — a rule the page outranks is neither kept nor
    /// listed.
    pub fn picked_veil(self: &Rc<Self>, tab: &TabRef, veil: crate::curtain::Veil, host: &str) {
        let selector = veil.selector.clone();
        let target = veil.target();
        let me = Rc::downgrade(self);
        let which = tab.clone();
        if tab.shy {
            PASSING.with(|p| p.borrow_mut().entry(tab.id.clone()).or_default().push(veil));
            self.wear_passing(tab, host);
            let host = host.to_string();
            tab.still_shows(&target, move |shows| {
                let (Some(b), tab) = (me.upgrade(), which) else {
                    return;
                };
                if !shows {
                    return b.announce("Hidden on this page — ⌘Z puts it back");
                }
                PASSING.with(|p| {
                    if let Some(list) = p.borrow_mut().get_mut(&tab.id) {
                        list.retain(|v| v.selector != selector);
                    }
                });
                b.wear_passing(&tab, &host);
                b.announce(Browser::KEPT_ON_SCREEN);
            });
            return;
        }
        crate::curtain::with(|c| c.hide(veil, host));
        tab.apply_veils();
        let host = host.to_string();
        tab.still_shows(&target, move |shows| {
            let (Some(b), tab) = (me.upgrade(), which) else {
                return;
            };
            if !shows {
                return b.announce("Hidden — ⌘Z puts it back");
            }
            crate::curtain::with(|c| c.restore(&selector, &host));
            tab.apply_veils();
            b.announce(Browser::KEPT_ON_SCREEN);
        });
    }

    /// A private tab's page wearing the site's veils and its own.
    fn wear_passing(&self, tab: &TabRef, host: &str) {
        let css = crate::curtain::with(|c| c.css(Some(host), None)) + &self.passing_css(&tab.id);
        tab.in_search(&crate::curtain::style(&css));
    }

    /// ⌘Z, while pointing (Browser.undoHiding): the last thing you took off
    /// comes back.
    pub fn undo_hiding(self: &Rc<Self>) {
        let Some(tab) = self.active() else { return };
        let Some(host) = crate::curtain::host(tab.address().as_deref()) else {
            return;
        };
        if tab.shy {
            let had = PASSING.with(|p| {
                let mut p = p.borrow_mut();
                let list = p.entry(tab.id.clone()).or_default();
                list.pop().is_some()
            });
            if !had {
                return;
            }
            self.wear_passing(&tab, &host);
            self.announce("It's back");
            return;
        }
        let Some(back) = crate::curtain::with(|c| c.undo(&host)) else {
            return;
        };
        tab.reload_veils();
        self.announce(&format!("{} is back", back.label));
    }
}

#[cfg(test)]
mod hiding_tests {
    use super::Browser;
    use crate::curtain::Veil;

    fn veil(selector: &str) -> Veil {
        Veil {
            selector: selector.into(),
            label: selector.into(),
            note: None,
            date: 0.0,
            print: None,
            family: None,
        }
    }

    #[test]
    fn a_private_tabs_picks_are_its_own_and_undo_takes_the_last_one_back() {
        crate::move_picked::tests::on_webkit(|| {
            let b = Browser::new("test-passing-veils");
            let tab = crate::tab::Tab::new(true, "test-passing-veils");
            tab.restore("https://hiding.test/page", "hiding", None);
            b.adopt(&tab);
            b.tabs.borrow_mut().push(tab.clone());
            b.select(&tab.id);
            super::PASSING.with(|p| {
                p.borrow_mut()
                    .insert(tab.id.clone(), vec![veil(".ad"), veil(".banner")])
            });
            let css = b.passing_css(&tab.id);
            assert!(css.contains(".ad") && css.contains(".banner"));
            // Nothing written down: hidden.json knows nothing of this page.
            assert!(crate::curtain::with(|c| c
                .veils(Some("hiding.test"))
                .is_empty()));
            b.undo_hiding();
            let css = b.passing_css(&tab.id);
            assert!(css.contains(".ad"), "the first is still off the page");
            assert!(!css.contains(".banner"), "the last one came back");
        });
    }

    #[test]
    fn the_picker_is_on_one_tab_and_a_second_press_takes_it_off() {
        crate::move_picked::tests::on_webkit(|| {
            let b = Browser::new("test-veiling");
            let tab = crate::tab::Tab::new(false, "test-veiling");
            tab.restore("https://hiding.test/", "hiding", None);
            b.adopt(&tab);
            b.tabs.borrow_mut().push(tab.clone());
            b.select(&tab.id);
            assert!(!b.veiling());
            b.toggle_hiding();
            assert!(b.veiling());
            b.toggle_hiding();
            assert!(!b.veiling());
            // The page saying it ended clears it too.
            b.toggle_hiding();
            b.picking_ended(&tab.id);
            assert!(!b.veiling());
        });
    }
}

impl Browser {
    /// The page you are on is kept, wherever it is filed (Browser.pageKept).
    pub fn page_kept(&self) -> bool {
        self.active()
            .and_then(|t| t.address())
            .is_some_and(|a| crate::bookmarks::with(|m| m.contains(&a)))
    }

    /// Whether the button's dropdown is up.
    pub fn bookmarks_open(&self) -> bool {
        self.bookmarks_open.get()
    }

    /// What hangs off the button instead of the list.
    pub fn bookmark_card(&self) -> Option<String> {
        self.bookmark_card.borrow().clone()
    }

    /// A click on the button (Browser.toggleBookmarks): the list, or away.
    pub fn toggle_bookmarks(&self) {
        if !self.bookmarks_open.get() {
            *self.bookmark_card.borrow_mut() = None;
        }
        self.bookmarks_open.set(!self.bookmarks_open.get());
        self.tell(Event::Bookmarks);
    }

    pub fn close_bookmarks(&self) {
        if self.bookmarks_open.replace(false) {
            self.tell(Event::Bookmarks);
        }
    }

    /// ⇧⌘B (Browser.bookmarkCurrent). The page you are on, at the end of
    /// the list, and the card off the button to name it and file it — or
    /// the card for it, if it was kept already. Without the button on
    /// screen (the tabs folded away, or the button taken out in Settings ›
    /// Buttons under the column) there is nothing to hang the card from,
    /// and a word says what happened instead.
    pub fn bookmark_current(self: &Rc<Self>) {
        let Some(tab) = self.active() else { return };
        let Some(url) = tab.address() else { return };
        let kept = crate::bookmarks::with(|m| m.bookmark_for(&url));
        let Some(id) = kept
            .clone()
            .or_else(|| crate::bookmarks::with(|m| m.add(&url, &tab.label())))
            .map(|b| b.id)
        else {
            return;
        };
        // A new one goes into the folder picked last on the card, not the
        // top level every time. One kept before stays where it is.
        let folder = match kept {
            Some(_) => None,
            None => crate::bookmarks::with(|m| m.last_folder()),
        };
        if let Some(folder) = folder.as_deref() {
            crate::bookmarks::with(|m| m.move_into(id.as_str(), Some(folder)));
        }
        if self.folded.get() || prefs::with(|p| p.hides_bookmarks_door()) {
            let name = folder
                .and_then(|f| crate::bookmarks::with(|m| m.bookmark(&f)))
                .map(|f| f.title);
            self.announce(&match (kept.is_some(), name) {
                (true, _) => "Already a bookmark".to_string(),
                (false, Some(name)) => format!("Bookmarked in {name}"),
                (false, None) => "Bookmarked".to_string(),
            });
            return;
        }
        *self.bookmark_card.borrow_mut() = Some(id);
        self.bookmarks_open.set(true);
        self.tell(Event::Bookmarks);
    }
}

#[cfg(test)]
mod bookmark_tests {
    use super::Browser;
    use crate::prefs;

    /// The test world's bookmarks.json and settings outlive a run, and a
    /// test that stops short leaves what it made: each starts from a known
    /// state rather than trusting the last one to have cleared up.
    fn clear(url: &str) {
        prefs::with(|p| p.set_hides_bookmarks_door(false));
        crate::bookmarks::with(|m| {
            m.set_last_folder(None);
            m.remove_url(url);
            let strays: Vec<String> = m
                .roots
                .iter()
                .filter(|n| n.title == "Reading")
                .map(|n| n.id.clone())
                .collect();
            for id in strays {
                m.remove(&id);
            }
        });
    }

    #[test]
    fn the_page_is_kept_and_the_card_opens_on_it() {
        crate::move_picked::tests::on_webkit(|| {
            clear("https://kept.test/page");
            let b = Browser::new("test-bookmark-card");
            let tab = crate::tab::Tab::new(false, "test-bookmark-card");
            tab.restore("https://kept.test/page", "Kept", None);
            b.adopt(&tab);
            b.tabs.borrow_mut().push(tab.clone());
            b.select(&tab.id);
            assert!(!b.page_kept());
            b.bookmark_current();
            assert!(b.page_kept(), "the page is a bookmark now");
            let card = b.bookmark_card().expect("the card hangs off the button");
            assert!(b.bookmarks_open());
            // A second ⇧⌘B on a page kept already opens its card, not another
            // bookmark.
            b.close_bookmarks();
            b.bookmark_current();
            assert_eq!(b.bookmark_card().as_deref(), Some(card.as_str()));
            assert_eq!(
                crate::bookmarks::with(|m| m
                    .roots
                    .iter()
                    .filter(|n| n.url.as_deref() == Some("https://kept.test/page"))
                    .count()),
                1
            );
            crate::bookmarks::with(|m| m.remove_url("https://kept.test/page"));
        });
    }

    #[test]
    fn a_new_bookmark_goes_into_the_folder_picked_last() {
        crate::move_picked::tests::on_webkit(|| {
            clear("https://filed.test/page");
            let b = Browser::new("test-bookmark-folder");
            let tab = crate::tab::Tab::new(false, "test-bookmark-folder");
            tab.restore("https://filed.test/page", "Filed", None);
            b.adopt(&tab);
            b.tabs.borrow_mut().push(tab.clone());
            b.select(&tab.id);
            let folder = crate::bookmarks::with(|m| {
                m.insert(crate::bookmarks::Bookmark::folder("Reading", vec![]), None)
            });
            crate::bookmarks::with(|m| m.set_last_folder(Some(&folder.id)));
            b.bookmark_current();
            let id = b.bookmark_card().expect("a card");
            let path = crate::bookmarks::with(|m| m.path(&id)).expect("filed somewhere");
            assert_eq!(path.last().map(|f| f.id.clone()), Some(folder.id.clone()));
            crate::bookmarks::with(|m| {
                m.set_last_folder(None);
                m.remove(&id);
                m.remove(&folder.id);
            });
        });
    }

    #[test]
    fn with_the_button_taken_out_a_word_says_what_happened() {
        crate::move_picked::tests::on_webkit(|| {
            clear("https://quiet.test/page");
            let b = Browser::new("test-bookmark-no-door");
            let tab = crate::tab::Tab::new(false, "test-bookmark-no-door");
            tab.restore("https://quiet.test/page", "Quiet", None);
            b.adopt(&tab);
            b.tabs.borrow_mut().push(tab.clone());
            b.select(&tab.id);
            let was = prefs::with(|p| p.hides_bookmarks_door());
            prefs::with(|p| p.set_hides_bookmarks_door(true));
            b.bookmark_current();
            assert!(b.bookmark_card().is_none(), "no card without the button");
            assert!(b.page_kept(), "still kept");
            assert_eq!(b.announcement.borrow().as_deref(), Some("Bookmarked"));
            prefs::with(|p| p.set_hides_bookmarks_door(was));
            crate::bookmarks::with(|m| m.remove_url("https://quiet.test/page"));
        });
    }
}

impl Browser {
    pub fn downloads_hanging(&self) -> bool {
        self.downloads_hanging.get()
    }

    pub fn set_downloads_hanging(&self, on: bool) {
        if self.downloads_hanging.replace(on) != on {
            self.tell(Event::Downloads);
        }
    }

    /// Downloads, wherever Settings › Downloads › Open Downloads says
    /// (Browser.showDownloads). `toggles`: the button, which closes the list
    /// or the panel it opened; ⇧⌘J and the menu only ever show, as they do
    /// the tab.
    pub fn show_downloads(&self, toggles: bool) {
        match prefs::with(|p| p.downloads_opening()) {
            prefs::DownloadsOpening::Tab => {
                self.open(Some("search://downloads"), false);
            }
            prefs::DownloadsOpening::Popover => {
                let on = if toggles {
                    !self.downloads_hanging.get()
                } else {
                    true
                };
                self.set_downloads_hanging(on);
            }
            prefs::DownloadsOpening::Panel => self.toggle_downloads_panel(toggles),
        }
    }
}

#[cfg(test)]
mod downloads_tests {
    use super::Browser;
    use crate::prefs::{self, DownloadsOpening};

    #[test]
    fn where_downloads_open_follows_the_setting() {
        crate::move_picked::tests::on_webkit(|| {
            let was = prefs::with(|p| p.downloads_opening());
            let b = Browser::new("test-downloads-opening");
            prefs::with(|p| p.set_downloads_opening(DownloadsOpening::Popover));
            // ⇧⌘J only ever shows; the button closes what it opened.
            b.show_downloads(false);
            assert!(b.downloads_hanging());
            b.show_downloads(false);
            assert!(b.downloads_hanging(), "⇧⌘J doesn't put it away");
            b.show_downloads(true);
            assert!(!b.downloads_hanging(), "the button does");

            prefs::with(|p| p.set_downloads_opening(DownloadsOpening::Tab));
            b.show_downloads(false);
            assert!(!b.downloads_hanging(), "no card for the tab");
            assert!(
                b.tabs
                    .borrow()
                    .iter()
                    .any(|t| t.address().as_deref() == Some("search://downloads")),
                "the page is in the row"
            );
            prefs::with(|p| p.set_downloads_opening(was));
        });
    }
}

impl Browser {
    /// Which pin is having its letter typed, if any.
    pub fn editing_pin(&self) -> Option<String> {
        self.editing_pin.borrow().clone()
    }

    /// Change Letter, from the tab's menu or a double-click on the square
    /// of the pin you are already on (Browser.editLetter).
    pub fn edit_letter(&self, tab: &TabRef) {
        if tab.pin.borrow().is_none() {
            return;
        }
        *self.editing_pin.borrow_mut() = Some(tab.id.clone());
        self.tell(Event::Tabs);
    }

    /// Typed into the square (Browser.letter). Empty leaves the letter as
    /// it was — a pinned tab with nothing on it would be a blank square you
    /// could never identify.
    pub fn letter(&self, typed: &str, tab: &TabRef) {
        let Some(first) = typed.trim().chars().next() else {
            return;
        };
        *tab.pin.borrow_mut() = Some(first.to_uppercase().to_string());
        tab.tell(crate::tab::Change::Pin);
    }

    /// Return, Escape, Tab or the square losing the keyboard
    /// (Browser.endPinEdit): the letter as it stands is written down.
    pub fn end_pin_edit(&self) {
        if self.editing_pin.borrow_mut().take().is_none() {
            return;
        }
        self.save_now();
        self.tell(Event::Tabs);
    }
}

#[cfg(test)]
mod pin_letter_tests {
    use super::Browser;

    #[test]
    fn the_letter_is_one_character_in_capitals_and_empty_leaves_it() {
        crate::move_picked::tests::on_webkit(|| {
            let b = Browser::new("test-pin-letter");
            let tab = crate::tab::Tab::new(false, "test-pin-letter");
            tab.restore("https://letter.test/", "Letter", None);
            b.adopt(&tab);
            b.tabs.borrow_mut().push(tab.clone());
            *tab.pin.borrow_mut() = Some("L".into());
            b.letter("gh", &tab);
            assert_eq!(tab.pin.borrow().as_deref(), Some("G"), "the first, capital");
            b.letter("   ", &tab);
            assert_eq!(tab.pin.borrow().as_deref(), Some("G"), "empty leaves it");
            b.letter("ß", &tab);
            assert_eq!(tab.pin.borrow().as_deref(), Some("SS"), "as it capitalises");
        });
    }

    #[test]
    fn only_a_pin_is_lettered_and_the_edit_ends_once() {
        crate::move_picked::tests::on_webkit(|| {
            let b = Browser::new("test-pin-letter-edit");
            let tab = crate::tab::Tab::new(false, "test-pin-letter-edit");
            tab.restore("https://letter.test/two", "Two", None);
            b.adopt(&tab);
            b.tabs.borrow_mut().push(tab.clone());
            b.edit_letter(&tab);
            assert!(b.editing_pin().is_none(), "not a pin, nothing to letter");
            *tab.pin.borrow_mut() = Some("T".into());
            b.edit_letter(&tab);
            assert_eq!(b.editing_pin().as_deref(), Some(tab.id.as_str()));
            b.end_pin_edit();
            assert!(b.editing_pin().is_none());
            b.end_pin_edit();
        });
    }
}

impl Browser {
    /// Whether a pin stands at a page (Browser.samePin): the same site, and
    /// one folder inside the other — a pin for /docs/ is the pin for
    /// /docs/guide, and /me is never taken for the start of /media.
    pub fn same_pin(pin: &crate::pins::PinDef, url: &str) -> bool {
        let (Some(mine), Some(theirs)) = (pin_site(url), pin_site(&pin.home)) else {
            return pin.home == url;
        };
        if mine != theirs {
            return false;
        }
        let (a, b) = (pin_folder(url), pin_folder(&pin.home));
        a.starts_with(&b) || b.starts_with(&a)
    }

    /// A space nothing was put in (Browser.isUntouched): no pins, no
    /// folders, and no tab but an empty one.
    pub fn is_untouched(&self, space: &str) -> bool {
        if !crate::pins::defs(space).is_empty() || !crate::pin_folders::folders(space).is_empty() {
            return false;
        }
        if space == *self.space.borrow() {
            return self
                .tabs
                .borrow()
                .iter()
                .all(|t| t.pin.borrow().is_none() && t.is_blank());
        }
        if let Some((row, _)) = self.parked.borrow().get(space) {
            return row.iter().all(|t| t.pin.borrow().is_none() && t.is_blank());
        }
        self.read_row(space)
            .tabs
            .iter()
            .all(|e| e.pin.is_none() && (e.url.is_empty() || e.url == "about:blank"))
    }

    /// The pairs pinned together as pins.json has them (Browser.pinnedPairs),
    /// for a row whose pins were just matched to it: one for each set of
    /// pins sharing a pair that don't already stand together, and still
    /// hold. So a pair pinned in one window is a pair in the others too.
    pub fn pinned_pairs(
        &self,
        row: &[TabRef],
        space: &str,
        besides: &[crate::split::TabSplit],
    ) -> Vec<crate::split::TabSplit> {
        let showing = self.shows_shared_pins();
        let own = crate::pins::defs(space);
        let shared = if showing {
            crate::pins::shared(&self.profile)
        } else {
            vec![]
        };
        let defs = crate::pins::row(&own, &shared, showing);
        let taken: Vec<&String> = besides.iter().flat_map(|p| p.tabs.iter()).collect();
        let mut made = vec![];
        let mut seen: Vec<String> = vec![];
        for def in &defs {
            let Some(pair) = def.pair.clone() else {
                continue;
            };
            if seen.contains(&pair) {
                continue;
            }
            seen.push(pair.clone());
            let members: Vec<&TabRef> = defs
                .iter()
                .filter(|d| d.pair.as_ref() == Some(&pair))
                .filter_map(|d| {
                    row.iter()
                        .find(|t| t.pin_id.borrow().as_deref() == Some(d.id.as_str()))
                })
                .collect();
            if members.len() < 2 || members.iter().any(|t| taken.contains(&&t.id)) {
                continue;
            }
            let ids: Vec<String> = members.iter().map(|t| t.id.clone()).collect();
            let mut split = crate::split::TabSplit::new(ids, None);
            split.id = pair;
            made.push(split);
        }
        made
    }

    /// This window going for good, with others open (Browser.closeAll):
    /// everything it holds let go of, so no page of it keeps running.
    pub fn close_all(&self) {
        self.retired.set(true);
        // Upstream also cancels the questions a page is waiting on
        // (cancelDisplay, cancelCapture): those are still to be ported
        // (SWEEP.md's A5). Its minute timer needs no stopping here — it
        // holds the browser weakly and stops when this one goes.
        self.close_side_panel();
        for tab in self.tabs.borrow().iter().chain(
            self.parked
                .borrow()
                .values()
                .flat_map(|(row, _)| row.iter()),
        ) {
            if let Some(v) = tab.built() {
                v.terminate_web_process();
            }
        }
        self.parked.borrow_mut().clear();
        self.splits.borrow_mut().clear();
        self.tabs.borrow_mut().clear();
        self.tell(Event::Tabs);
    }
}

/// samePin's site: the host without "www.", with its port (Browser.site(of:)).
fn pin_site(url: &str) -> Option<String> {
    let parsed = url::Url::parse(url).ok()?;
    let host = parsed.host_str()?.to_lowercase();
    if host.is_empty() {
        return None;
    }
    let name = host.strip_prefix("www.").unwrap_or(&host).to_string();
    Some(match parsed.port() {
        Some(port) => format!("{name}:{port}"),
        None => name,
    })
}

/// samePin's folder: the path, ending in a slash, so that /me is never
/// taken for the start of /media (Browser.folder(of:)).
fn pin_folder(url: &str) -> String {
    let path = url::Url::parse(url)
        .map(|u| u.path().to_lowercase())
        .unwrap_or_default();
    if path.ends_with('/') {
        path
    } else {
        format!("{path}/")
    }
}

#[cfg(test)]
mod sweep_a1_tests {
    use super::Browser;
    use crate::pins::PinDef;

    fn pin(home: &str) -> PinDef {
        PinDef {
            id: crate::ids::uuid(),
            letter: "P".into(),
            home: home.into(),
            title: "P".into(),
            name: None,
            listed: None,
            folder: None,
            pair: None,
            titled: None,
        }
    }

    #[test]
    fn a_pin_stands_at_a_page_of_its_own_folder_and_no_other() {
        let p = pin("https://www.example.test/docs/");
        assert!(Browser::same_pin(&p, "https://example.test/docs/guide"));
        assert!(
            Browser::same_pin(&p, "https://example.test/"),
            "a folder above"
        );
        assert!(!Browser::same_pin(&p, "https://other.test/docs/"));
        // /me is never taken for the start of /media.
        let me = pin("https://example.test/me");
        assert!(!Browser::same_pin(&me, "https://example.test/media"));
        assert!(Browser::same_pin(&me, "https://example.test/me/posts"));
        // A port is part of the site.
        let port = pin("https://example.test:8080/");
        assert!(!Browser::same_pin(&port, "https://example.test/"));
    }

    #[test]
    fn a_pins_own_title_is_taken_from_its_page_only_while_it_has_none() {
        crate::move_picked::tests::on_webkit(|| {
            let b = Browser::new("test-pin-title");
            let tab = crate::tab::Tab::new(false, "test-pin-title");
            tab.restore("https://pinned.test/home", "", None);
            b.adopt(&tab);
            *tab.pin.borrow_mut() = Some("P".into());
            *tab.home.borrow_mut() = Some("https://pinned.test/home".into());
            // Asleep, with no title: nothing to take.
            Browser::settle_pin_title(&tab);
            assert!(tab.pin_title.borrow().is_none());
            // Awake at its own page, with a title: that is its name now.
            tab.pretend_loaded("https://pinned.test/home", "Pinned Home");
            Browser::settle_pin_title(&tab);
            assert_eq!(tab.pin_title.borrow().as_deref(), Some("Pinned Home"));
            // A title it already has is kept, wherever the pin goes.
            tab.pretend_loaded("https://pinned.test/home", "Somewhere else");
            Browser::settle_pin_title(&tab);
            assert_eq!(tab.pin_title.borrow().as_deref(), Some("Pinned Home"));
        });
    }

    #[test]
    fn a_space_with_nothing_in_it_is_untouched() {
        crate::move_picked::tests::on_webkit(|| {
            let b = Browser::new("test-untouched");
            assert!(b.is_untouched("test-untouched"), "an empty row");
            let tab = crate::tab::Tab::new(false, "test-untouched");
            tab.restore("https://something.test/", "Something", None);
            b.adopt(&tab);
            b.tabs.borrow_mut().push(tab);
            assert!(!b.is_untouched("test-untouched"));
        });
    }

    #[test]
    fn a_window_gone_for_good_writes_nothing_more() {
        crate::move_picked::tests::on_webkit(|| {
            let b = Browser::new("test-close-all");
            let tab = crate::tab::Tab::new(false, "test-close-all");
            tab.restore("https://going.test/", "Going", None);
            b.adopt(&tab);
            b.tabs.borrow_mut().push(tab);
            b.close_all();
            assert!(b.tabs.borrow().is_empty());
            assert!(b.retired.get());
            // Nothing of it is written down any more (writeSession's guard).
            b.save_now();
        });
    }
}

#[cfg(test)]
mod sweep_a2_tests {
    use super::Browser;
    use crate::prefs::{self, NewTabPlace};

    fn row(space: &str, n: usize) -> crate::browser::BrowserRef {
        let b = Browser::new(space);
        for i in 0..n {
            let t = crate::tab::Tab::new(false, space);
            t.restore(&format!("https://p{i}.test/"), &format!("p{i}"), None);
            b.adopt(&t);
            b.tabs.borrow_mut().push(t);
        }
        let first = b.tabs.borrow().first().map(|t| t.id.clone());
        *b.active_id.borrow_mut() = first;
        b
    }

    fn places(b: &Browser) -> Vec<String> {
        b.tabs.borrow().iter().map(|t| t.id.clone()).collect()
    }

    #[test]
    fn links_opened_behind_one_page_read_in_the_order_they_were_clicked() {
        crate::move_picked::tests::on_webkit(|| {
            let was = prefs::with(|p| (p.new_tab_place(), p.new_tab_after_last()));
            prefs::with(|p| {
                p.set_new_tab_place(NewTabPlace::Next);
                p.set_new_tab_after_last(false);
            });
            let b = row("test-link-run", 3);
            // The page you are on is the first; three links clicked on it.
            let first = b.open(Some("https://one.test/"), true);
            let second = b.open(Some("https://two.test/"), true);
            let third = b.open(Some("https://three.test/"), true);
            let row = places(&b);
            let at = |id: &str| row.iter().position(|x| x == id).unwrap();
            assert!(at(&first.id) < at(&second.id) && at(&second.id) < at(&third.id));
            assert_eq!(at(&first.id), 1, "right after the page they came from");
            prefs::with(|p| {
                p.set_new_tab_place(was.0);
                p.set_new_tab_after_last(was.1);
            });
        });
    }

    #[test]
    fn the_run_ends_when_the_page_you_are_on_changes() {
        crate::move_picked::tests::on_webkit(|| {
            let was = prefs::with(|p| (p.new_tab_place(), p.new_tab_after_last()));
            prefs::with(|p| {
                p.set_new_tab_place(NewTabPlace::Next);
                p.set_new_tab_after_last(false);
            });
            let b = row("test-link-run-ends", 3);
            let first = b.open(Some("https://one.test/"), true);
            // Away to another tab, and back: the next link starts a run of
            // its own, right after the page it came from.
            let other = b.tabs.borrow()[2].id.clone();
            b.select(&other);
            let next = b.open(Some("https://two.test/"), true);
            let row = places(&b);
            let at = |id: &str| row.iter().position(|x| x == id).unwrap();
            assert_eq!(at(&next.id), at(&other) + 1);
            assert!(at(&next.id) > at(&first.id));
            prefs::with(|p| {
                p.set_new_tab_place(was.0);
                p.set_new_tab_after_last(was.1);
            });
        });
    }

    #[test]
    fn where_a_new_tab_lands_follows_the_setting() {
        crate::move_picked::tests::on_webkit(|| {
            let was = prefs::with(|p| (p.new_tab_place(), p.new_tab_after_last()));
            prefs::with(|p| p.set_new_tab_after_last(false));
            let b = row("test-new-place", 3);
            let middle = b.tabs.borrow()[1].id.clone();
            b.select(&middle);
            prefs::with(|p| p.set_new_tab_place(NewTabPlace::Top));
            assert_eq!(b.place_for_new(), 0);
            assert_eq!(b.place_for_front(), 0);
            prefs::with(|p| p.set_new_tab_place(NewTabPlace::End));
            assert_eq!(b.place_for_new(), 3);
            assert_eq!(b.place_for_front(), 3);
            prefs::with(|p| p.set_new_tab_place(NewTabPlace::Next));
            assert_eq!(b.place_for_new(), 2, "after the one in front");
            assert_eq!(b.place_for_front(), 3, "a page in front goes to the end");
            prefs::with(|p| {
                p.set_new_tab_place(was.0);
                p.set_new_tab_after_last(was.1);
            });
        });
    }
}

impl Browser {
    /// Whether Close Tab puts this tab away rather than closing it
    /// (Browser.putsAway): a page open in a group, with groups on. Not an
    /// empty tab, which has nothing to come back to, nor one already put
    /// away or asleep: that one goes. Nor one put away, gone back to, and
    /// still at that page — ⌘W reaches only the tab on screen, so it would
    /// put that tab away each time and a grouped tab could be closed only
    /// out of its group.
    pub fn puts_away(&self, tab: &TabRef) -> bool {
        crate::browser_tab_groups::uses_tab_groups()
            && self.group_of(tab).is_some()
            && !tab.asleep()
            && !tab.is_blank()
            && tab.address().is_some()
            && !tab
                .put_away_at
                .borrow()
                .as_deref()
                .zip(tab.address())
                .is_some_and(|(was, now)| crate::tab::same_page(was, &now))
    }

    /// A grouped tab's page let go where it stands, as a pin is put down
    /// (Browser.putAway): out of its pair, if it was in one, the row left
    /// in the group, and you on whatever you were looking at before. It
    /// comes back at the address it had.
    pub fn put_away_tab(&self, tab: &TabRef) {
        if self.index(&tab.id).is_none() {
            return;
        }
        self.leave_split(&tab.id);
        self.drop_questions(Some(&tab.id));
        let address = tab.address();
        *tab.put_away_at.borrow_mut() = address.clone();
        tab.rest(address.as_deref());
        if self.active_id.borrow().as_deref() == Some(tab.id.as_str()) {
            let at = self.index(&tab.id).unwrap_or(0);
            self.front_after_closing(at, tab);
        }
        self.tell(Event::Tabs);
        self.save_now();
    }

    // MARK: - a tab to another window

    /// A tab out of another window into this row, after the one in front,
    /// and in front here (Browser.receive). It keeps its page: nothing is
    /// loaded again.
    pub fn receive(self: &Rc<Self>, tab: &TabRef) {
        self.adopt_tab(tab);
        let at = self
            .active_id
            .borrow()
            .clone()
            .and_then(|id| self.index(&id))
            .map(|i| i + 1)
            .unwrap_or_else(|| self.tabs.borrow().len());
        self.tabs.borrow_mut().insert(at, tab.clone());
        self.select(&tab.id);
        self.tell(Event::Tabs);
        self.save_now();
    }

    /// The tab's menu: Move to New Window, or to another window open. The
    /// tab goes as it is, page and all, into the other window's row after
    /// the tab in front there. Not a pin: pins are in every window already
    /// (Browser.moveToWindow). Whether it moved.
    pub fn move_to_window(self: &Rc<Self>, tab: &TabRef, target: Option<&BrowserRef>) -> bool {
        if tab.pin.borrow().is_some()
            || target.is_some_and(|t| Rc::ptr_eq(t, self))
            || self.tab(&tab.id).is_none()
            // A window of its own for the only tab here, and an empty one
            // at that, would leave this window empty to make that one.
            || (target.is_none() && self.tabs.borrow().len() < 2)
            // A window of another profile is another browser: never there.
            || target.is_some_and(|t| t.profile != self.profile)
        {
            return false;
        }
        let destination = match target {
            Some(t) => t.clone(),
            None => {
                let Some(fresh) = crate::windows::open_beside(&self.space.borrow()) else {
                    return false;
                };
                fresh
            }
        };
        // With Same tabs in every window, it is there already: that window
        // goes to it, and this one keeps it (see twins.rs).
        if !self.show_twin(tab, &destination) {
            self.detach(tab);
            destination.receive(tab);
        }
        crate::windows::show(&destination);
        self.announce(&format!(
            "Moved to {}",
            crate::windows::name_of(&destination)
        ));
        self.save_now();
        true
    }

    /// A tab dragged off the column and let go outside this window: into a
    /// window of its own, as in Chrome and Safari (Browser.dragOut). False
    /// when it can't leave — a pin, or the only tab here — and then the
    /// drag keeps the meaning it had.
    ///
    /// Upstream asks `isPastEdge` whether the pointer was let go outside
    /// the window's frame. Wayland tells a window neither where it is on
    /// screen nor where the pointer is outside it, so the question is put
    /// to GTK instead: a drag that ends with `DragCancelReason::NoTarget`
    /// was let go where nothing of this application's took it (see
    /// side.rs), which is the same answer by another road.
    pub fn drag_out(self: &Rc<Self>, tab: &TabRef) -> bool {
        self.move_to_window(tab, None)
    }

    /// The oldest window closed: this one is the oldest now, and its rows
    /// go into the session files, every space's (Browser.becomePrimary);
    /// the space it shows is the one a new window opens at.
    pub fn become_primary(self: &Rc<Self>) {
        self.take_files();
        crate::store::settings().set("space.current", self.space.borrow().clone());
        self.save_now();
    }

    /// The window's last tab, an empty one, closed: with Settings › Tabs ›
    /// Keep the window when its last tab closes on, the tab stays and the
    /// field comes up, as in Arc (Browser.keepEmpty / closeEmptyWindow).
    /// Whether the window should go.
    pub fn close_empty_window(&self, tab: &TabRef) -> bool {
        if !prefs::with(|p| p.keep_window_after_last()) {
            return true;
        }
        // Upstream also empties the tab's own draft; the field's text is
        // this tree's draft for an empty tab (see omnibox.rs).
        let _ = tab;
        self.typed.borrow_mut().clear();
        self.editing.set(false);
        self.tell(Event::Field);
        false
    }
}

#[cfg(test)]
mod sweep_a2b_tests {
    use super::Browser;

    #[test]
    fn close_puts_a_grouped_page_away_and_closes_it_the_second_time() {
        crate::move_picked::tests::on_webkit(|| {
            let b = Browser::new("test-puts-away");
            let tab = crate::tab::Tab::new(false, "test-puts-away");
            tab.pretend_loaded("https://grouped.test/page", "Grouped");
            b.adopt(&tab);
            b.tabs.borrow_mut().push(tab.clone());
            b.select(&tab.id);
            b.add_tab_group(&tab);
            assert!(b.group_of(&tab).is_some(), "the tab is in a group");
            assert!(b.puts_away(&tab));
            b.close(&tab.id);
            assert_eq!(b.tabs.borrow().len(), 1, "the row stays in the group");
            assert!(tab.asleep(), "its page was let go");
            assert_eq!(
                tab.put_away_at.borrow().as_deref(),
                Some("https://grouped.test/page")
            );
            // Back at that page, ⌘W closes it rather than putting it away
            // again.
            tab.pretend_loaded("https://grouped.test/page", "Grouped");
            assert!(!b.puts_away(&tab));
            b.close(&tab.id);
            assert!(b.tabs.borrow().is_empty());
        });
    }

    #[test]
    fn the_window_stays_for_its_last_empty_tab_when_the_setting_says_so() {
        crate::move_picked::tests::on_webkit(|| {
            let was = crate::prefs::with(|p| p.keep_window_after_last());
            let b = Browser::new("test-keep-window");
            let tab = crate::tab::Tab::new(false, "test-keep-window");
            b.adopt(&tab);
            crate::prefs::with(|p| p.set_keep_window_after_last(false));
            assert!(b.close_empty_window(&tab), "the window goes");
            crate::prefs::with(|p| p.set_keep_window_after_last(true));
            b.editing.set(true);
            assert!(!b.close_empty_window(&tab), "the window stays");
            assert!(!b.editing.get());
            crate::prefs::with(|p| p.set_keep_window_after_last(was));
        });
    }
}

impl Browser {
    /// What is open, most recently looked at first, filtered by what has
    /// been typed (Browser.openPages). On an empty field this is the whole
    /// point of the summon: it is the tab strip, except you read it only
    /// when you ask for it. Not the tab in front, which ⌘K is pressed over
    /// — unless `front`: the field raised from another app (launcher.rs) is
    /// pressed over none.
    pub fn open_pages(&self, typed: &str, front: bool) -> Vec<crate::history::Suggestion> {
        let needle = typed.trim().to_lowercase();
        let active = self.active_id.borrow().clone();
        let mut open: Vec<TabRef> = self
            .tabs
            .borrow()
            .iter()
            .filter(|t| (front || Some(t.id.as_str()) != active.as_deref()) && !t.is_blank())
            .filter(|t| {
                if needle.is_empty() {
                    return true;
                }
                let address = t.address().map(|a| address::pretty(&a)).unwrap_or_default();
                t.label().to_lowercase().contains(&needle) || address.contains(&needle)
            })
            .cloned()
            .collect();
        open.sort_by(|a, b| b.touched.get().total_cmp(&a.touched.get()));
        open.truncate(if needle.is_empty() { 6 } else { 3 });
        open.into_iter()
            .filter_map(|t| {
                let url = t.address()?;
                Some(crate::history::Suggestion {
                    key: t.label(),
                    title: address::pretty(&url),
                    url,
                    kind: crate::history::Kind::Open,
                    tab: Some(t.id.clone()),
                })
            })
            .collect()
    }

    /// Three places from history, newest first, that aren't open already
    /// (Browser.recentPlaces): what an empty field offers under the open
    /// pages. A private tab is offered none.
    pub fn recent_places(&self) -> Vec<crate::history::Suggestion> {
        if self.active().is_some_and(|t| t.shy) {
            return vec![];
        }
        let open: Vec<String> = self
            .tabs
            .borrow()
            .iter()
            .filter_map(|t| t.address().map(|a| crate::history::identity(&a)))
            .collect();
        crate::history::with(|h| h.recent())
            .into_iter()
            .filter(|t| !open.contains(&crate::history::identity(&t.url)))
            .take(3)
            .map(|t| crate::history::Suggestion {
                key: t.address.clone(),
                title: t.title.clone(),
                url: t.url.clone(),
                kind: crate::history::Kind::Visited,
                tab: None,
            })
            .collect()
    }
}

#[cfg(test)]
mod sweep_a3_tests {
    use super::{Browser, Event};
    use std::cell::RefCell;
    use std::rc::Rc;

    /// ⌘K's key: raised, then walked while ⌃ is down, then put away once ⌃
    /// has been let go of (Browser.searchTabsKey).
    #[test]
    fn the_summons_key_raises_then_walks_then_puts_away() {
        crate::move_picked::tests::on_webkit(|| {
            let b = Browser::new("test-summon-key");
            let one = crate::tab::Tab::new(false, "test-summon-key");
            one.pretend_loaded("https://one.example.test/", "one");
            b.adopt(&one);
            b.tabs.borrow_mut().push(one.clone());
            let two = crate::tab::Tab::new(false, "test-summon-key");
            two.pretend_loaded("https://two.example.test/", "two");
            b.adopt(&two);
            b.tabs.borrow_mut().push(two.clone());
            *b.active_id.borrow_mut() = Some(two.id.clone());
            let said: Rc<RefCell<Vec<Event>>> = Rc::new(RefCell::new(vec![]));
            let s = said.clone();
            b.watch(move |_, e| s.borrow_mut().push(e.clone()));

            // Pressed by its key, so ⌃ is down.
            b.set_command_held(true);
            b.search_tabs_key();
            assert!(b.switching.get() && b.editing.get(), "the field is up");
            assert!(b.summon_held.get());

            // Again with ⌃ still down: a step, not the field put away.
            said.borrow_mut().clear();
            b.search_tabs_key();
            assert!(b.editing.get(), "the field stays up");
            assert!(b.summon_cycling.get());
            assert!(said.borrow().contains(&Event::FieldStep));

            // ⌃ let go of: the walk's row is taken.
            said.borrow_mut().clear();
            b.set_command_held(false);
            b.land_summon();
            assert!(!b.summon_held.get());
            assert!(!b.summon_cycling.get());
            assert!(said.borrow().contains(&Event::FieldLand));

            // Pressed afresh with the field still up: put away.
            b.search_tabs_key();
            assert!(!b.editing.get(), "the field goes");
            assert!(!b.switching.get());
        });
    }

    /// ⌘K from the menu, with ⌃ never down: the next press puts the field
    /// away rather than walking a list nobody is holding ⌃ for.
    #[test]
    fn the_summon_from_the_menu_is_not_held() {
        crate::move_picked::tests::on_webkit(|| {
            let b = Browser::new("test-summon-menu");
            let tab = crate::tab::Tab::new(false, "test-summon-menu");
            tab.pretend_loaded("https://one.example.test/", "tab");
            b.adopt(&tab);
            b.tabs.borrow_mut().push(tab.clone());
            b.set_command_held(false);
            b.search_tabs_key();
            assert!(b.editing.get());
            assert!(!b.summon_held.get(), "⌃ was never down");
            b.search_tabs_key();
            assert!(!b.editing.get(), "the second press puts it away");
        });
    }

    /// Nothing open to walk: the second press puts the field away, rather
    /// than stepping an empty list (Browser.searchTabsKey's `!offers.isEmpty`).
    #[test]
    fn with_nothing_open_the_second_press_puts_the_field_away() {
        crate::move_picked::tests::on_webkit(|| {
            let b = Browser::new("test-summon-empty");
            let blank = crate::tab::Tab::new(false, "test-summon-empty");
            b.adopt(&blank);
            b.tabs.borrow_mut().push(blank.clone());
            *b.active_id.borrow_mut() = Some(blank.id.clone());
            b.set_command_held(true);
            b.search_tabs_key();
            assert!(b.editing.get());
            b.search_tabs_key();
            assert!(!b.editing.get());
            assert!(!b.summon_cycling.get());
        });
    }
}

#[cfg(test)]
mod move_to_window_tests {
    use super::Browser;

    /// A tab moved to another window leaves this row and lands in that one,
    /// in front there (Browser.moveToWindow).
    #[test]
    fn a_tab_moved_to_another_window_changes_rows() {
        crate::move_picked::tests::on_webkit(|| {
            let here = Browser::new("test-move-window-here");
            let there = Browser::new("test-move-window-there");
            let tab = here.open(Some("https://example.com/moved"), false);
            let stay = here.open(Some("https://example.com/stays"), true);
            assert!(here.move_to_window(&tab, Some(&there)));
            assert!(here.tab(&tab.id).is_none(), "it left this window");
            assert!(there.tab(&tab.id).is_some(), "it is in the other window");
            assert_eq!(there.active().map(|t| t.id.clone()), Some(tab.id.clone()));
            assert!(here.tab(&stay.id).is_some(), "the rest of the row stays");
        });
    }

    /// Pins are in every window already, so one never moves; and a window
    /// whose only tab is empty has nothing to send out.
    #[test]
    fn a_pin_and_a_lone_empty_tab_do_not_move() {
        crate::move_picked::tests::on_webkit(|| {
            let here = Browser::new("test-move-window-no");
            let there = Browser::new("test-move-window-no-target");
            let pinned = here.open(Some("https://example.com/pinned"), false);
            here.pin(&pinned, true);
            assert!(!here.move_to_window(&pinned, Some(&there)));
            assert!(here.tab(&pinned.id).is_some());

            let lone = Browser::new("test-move-window-lone");
            let blank = lone.open(None, false);
            assert!(!lone.move_to_window(&blank, None), "nothing to carry out");
            // Into a window that is already open, a blank tab may go.
            assert!(lone.move_to_window(&blank, Some(&there)));
        });
    }

    /// The window it is already in is no move at all. (The other half of
    /// upstream's guard, a window of another profile, would want a second
    /// profile's space written into the test world's spaces.json, which
    /// outlives the run and would poison the next test: the guard is in
    /// `move_to_window`, unexercised here.)
    #[test]
    fn this_same_window_is_refused() {
        crate::move_picked::tests::on_webkit(|| {
            let here = Browser::new("test-move-window-profile");
            let tab = here.open(Some("https://example.com/one"), false);
            here.open(Some("https://example.com/two"), true);
            assert!(!here.move_to_window(&tab, Some(&here)), "not to itself");
        });
    }

    /// Let go outside the window, a tab goes to a window of its own
    /// (Browser.dragOut). A pin, and a lone tab, stay.
    #[test]
    fn let_go_outside_the_window_carries_the_tab_out() {
        crate::move_picked::tests::on_webkit(|| {
            let b = Browser::new("test-drag-out");
            let tab = b.open(Some("https://example.com/out"), false);
            assert!(!b.drag_out(&tab), "the only tab stays");
            b.open(Some("https://example.com/kept"), true);
            let pinned = b.open(Some("https://example.com/pin"), true);
            b.pin(&pinned, true);
            assert!(!b.drag_out(&pinned), "a pin never leaves");
            assert!(b.drag_out(&tab), "with another tab behind it, out it goes");
            assert!(b.tab(&tab.id).is_none());
        });
    }
}

/// A closed tab's page, its process ended once it is off the screen. Ended
/// while a pane of a split still showed it (Close Split closes both halves
/// in one go, before the stage lets go of them), WebKit crashed on its next
/// frame. So: the stage redraws first, on idle anything still holding the
/// view lets go of it, and then the process ends.
pub fn retire_view(view: webkit6::WebView) {
    release_view_on_idle(view, true);
}

/// Sleeping releases this view without stopping a potentially shared process.
pub(crate) fn retire_sleep_view(view: webkit6::WebView) {
    release_view_on_idle(view, false);
}

fn release_view_on_idle(view: webkit6::WebView, terminate: bool) {
    gtk::glib::idle_add_local_once(move || {
        use gtk::prelude::*;
        use webkit6::prelude::*;
        if let Some(parent) = view.parent() {
            if let Some(stack) = parent.downcast_ref::<gtk::Stack>() {
                stack.remove(&view);
            } else if let Some(over) = parent.downcast_ref::<gtk::Overlay>() {
                if over.child().as_ref() == Some(view.upcast_ref::<gtk::Widget>()) {
                    over.set_child(gtk::Widget::NONE);
                } else {
                    over.remove_overlay(&view);
                }
            } else if let Some(b) = parent.downcast_ref::<gtk::Box>() {
                b.remove(&view);
            } else {
                view.unparent();
            }
        }
        if terminate {
            view.terminate_web_process();
        }
    });
}

#[cfg(test)]
mod session_files_tests {
    use super::Browser;

    fn urls(space: &str) -> Vec<String> {
        crate::session::read(space)
            .tabs
            .iter()
            .map(|e| e.url.clone())
            .collect()
    }

    /// Two windows of one profile at one space: only the oldest writes the
    /// session files (Browser.usesFiles), and closing either never loses
    /// the other's tabs or mixes the two after a relaunch (takeFiles /
    /// leaveFiles, Browsers.retire).
    #[test]
    fn closing_either_window_keeps_the_others_tabs() {
        crate::move_picked::tests::on_webkit(|| {
            for close_oldest in [false, true] {
                let space = format!("test-files-{close_oldest}");
                crate::session::erase(&space);
                let old = Browser::new(&space);
                let new = Browser::new(&space);
                // Opened second, beside a window of its profile that has them.
                new.uses_files.set(crate::windows::owns_files(
                    &new.profile,
                    std::slice::from_ref(&old),
                ));
                assert!(old.uses_files.get() && !new.uses_files.get());
                old.open(Some("https://example.com/old"), false);
                new.open(Some("https://example.com/new"), false);
                old.save_now();
                new.save_now();
                assert_eq!(urls(&space), ["https://example.com/old"], "the oldest's");
                let (closing, open) = if close_oldest {
                    (&old, &new)
                } else {
                    (&new, &old)
                };
                crate::windows::hand_over_files(closing, std::slice::from_ref(open));
                // What the closing window writes on its way out (windows.rs).
                closing.save_now();
                open.save_now();
                let kept = if close_oldest {
                    "https://example.com/new"
                } else {
                    "https://example.com/old"
                };
                assert_eq!(urls(&space), [kept], "the window left open's, alone");
                assert!(open.uses_files.get(), "the window left keeps the files");
                // And it goes on writing them.
                open.open(Some("https://example.com/later"), true);
                open.save_now();
                assert_eq!(urls(&space).len(), 2);
                crate::session::erase(&space);
            }
        });
    }
}
