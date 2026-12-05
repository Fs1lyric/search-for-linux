//! Port of Browser.swift's "the address, in the tab itself" section (and
//! Browser.tabOffers(for:) / relevance(of:to:whole:) beside it).
//!
//! Clicking the tab you are already on turns it into the address, short
//! form, ready to be changed. The same field names the tab (Rename).
//!
//! Linux: a command picked from the tab's list needs the window to run in,
//! so `take_tab_offer` / `commit_tab_edit` hand it back to the caller that
//! has one, where upstream runs it on the spot. Upstream's `refusals` (the
//! field shaking when Return has nowhere to go) isn't ported: the edit just
//! stays open, as upstream's does.

use crate::address;
use crate::address_commands::AddressCommand;
use crate::browser::{Browser, Event};
use crate::history::{Kind, Suggestion};
use crate::tab::TabRef;

/// Browser.swift's @Published tab-edit state.
#[derive(Default)]
pub struct TabEdit {
    pub editing_tab: Option<String>,
    pub tab_draft: String,
    /// Set while that field is being used to name the tab rather than to go
    /// somewhere: the same field, the same keys, a different thing at the end.
    pub renaming_tab: bool,
    /// What the field in the tab offers as you type, as ⌘L's does (#534),
    /// and the row the arrow keys are on.
    pub tab_offers: Vec<Suggestion>,
    pub tab_picked: Option<usize>,
    /// The address the edit began with: nothing is offered for that.
    tab_original: String,
    /// Whether this edit brings the site card under the field: not for a
    /// click with Settings › "Clicking the tab you're on edits its address
    /// only" on; always for Site Information… (SiteCardPanel.follow).
    pub tab_edit_card: bool,
}

/// Prefs.iconColumn: the column of icons, or the strip narrowed to them.
/// The narrow strip isn't ported, so it's the column's own switch.
pub fn icon_column() -> bool {
    crate::prefs::with(|p| p.sidebar() && p.side_icons())
}

impl Browser {
    pub fn editing_tab(&self) -> Option<String> {
        self.tab_edit.borrow().editing_tab.clone()
    }
    pub fn renaming_tab(&self) -> bool {
        self.tab_edit.borrow().renaming_tab
    }
    pub fn tab_draft(&self) -> String {
        self.tab_edit.borrow().tab_draft.clone()
    }
    pub fn set_tab_draft(&self, text: &str) {
        self.tab_edit.borrow_mut().tab_draft = text.to_string();
    }
    pub fn tab_offers(&self) -> Vec<Suggestion> {
        self.tab_edit.borrow().tab_offers.clone()
    }
    pub fn tab_picked(&self) -> Option<usize> {
        self.tab_edit.borrow().tab_picked
    }

    /// A click on the tab you're on does nothing: Settings' switch is on and
    /// the address bar it needs is in sight. Not in the column of icons,
    /// which has no address bar (Side.swift draws it with the titles).
    pub fn click_keeps_tab_name(&self) -> bool {
        crate::prefs::with(|p| p.tab_click_keeps_name() && p.address_line()) && !icon_column()
    }

    /// A click on the tab you're on renames it (Settings › Tabs › Double
    /// click to rename). Ahead of keeping the name: the two can't both answer
    /// the click.
    pub fn click_renames_tab(&self) -> bool {
        crate::prefs::with(|p| p.tab_click_renames()) && !icon_column()
    }

    /// `card`: None for a click on the tab, which follows the setting.
    pub fn begin_tab_edit(&self, tab: &TabRef, card: Option<bool>) {
        if card.is_none() && self.click_renames_tab() && self.renames_in_place(tab) {
            self.begin_tab_rename(tab);
            return;
        }
        // A click, with the address already in sight in its bar: the tab
        // keeps its name (Settings › Tabs › Clicking the tab you're on keeps
        // its name). Site Information… and ⌘L still open it.
        if card.is_none() && self.click_keeps_tab_name() {
            return;
        }
        // The column of icons has no row to type in: the field over the
        // page, with the address in it, as ⌘L brings it.
        let Some(url) = tab.page_address().filter(|_| !icon_column()) else {
            self.edit_address();
            return;
        };
        {
            let mut e = self.tab_edit.borrow_mut();
            e.renaming_tab = false;
            e.tab_draft = address::editable(&url);
            e.tab_original = e.tab_draft.clone();
            e.tab_offers = vec![];
            e.tab_picked = None;
            e.tab_edit_card =
                card.unwrap_or_else(|| !crate::prefs::with(|p| p.tab_click_address_only()));
            e.editing_tab = Some(tab.id.clone());
        }
        self.tell(Event::TabEdit);
    }

    /// Typed into the field in the tab: its list, and the rest of the
    /// address the field completes to, if any.
    pub fn tab_typed(&self, text: &str) -> Option<String> {
        let (editing, renaming, original) = {
            let mut e = self.tab_edit.borrow_mut();
            e.tab_picked = None;
            e.tab_draft = text.to_string();
            (
                e.editing_tab.is_some(),
                e.renaming_tab,
                e.tab_original.clone(),
            )
        };
        let words = text.trim_matches(' ');
        if !editing || renaming || words.is_empty() || text == original {
            self.tab_edit.borrow_mut().tab_offers = vec![];
            self.tell(Event::TabOffers);
            return None;
        }
        let (offers, ending) = self.place_offers(text);
        self.tab_edit.borrow_mut().tab_offers = offers;
        self.tell(Event::TabOffers);
        ending
    }

    /// Browser.placeOffers' (offers, ending), from the field's own list:
    /// the ending is history's completion over the places, none with a
    /// command on top.
    fn place_offers(&self, typed: &str) -> (Vec<Suggestion>, Option<String>) {
        let Some(me) = self.me().upgrade() else {
            return (vec![], None);
        };
        let (offers, command) = crate::omnibox::place_offers(&me, typed);
        let places: Vec<Suggestion> = offers
            .iter()
            .filter(|o| !matches!(o.kind, Kind::Command(_) | Kind::Open | Kind::Elsewhere))
            .cloned()
            .collect();
        let ending = if command.is_some() {
            None
        } else {
            crate::history::History::completion(typed, &places)
        };
        (offers, ending)
    }

    /// ↓ and ↑ in the tab's field, off either end and back to what was typed.
    pub fn walk_tab(&self, step: i32) {
        {
            let mut e = self.tab_edit.borrow_mut();
            if e.tab_offers.is_empty() {
                return;
            }
            let count = e.tab_offers.len() as i32;
            e.tab_picked = match e.tab_picked {
                None => Some(if step > 0 { 0 } else { (count - 1) as usize }),
                Some(here) => {
                    let next = here as i32 + step;
                    (0..count).contains(&next).then_some(next as usize)
                }
            };
        }
        self.tell(Event::TabOffers);
    }

    /// A row of the tab's list, clicked or walked to and Return pressed.
    /// A command comes back, for the caller to run in its window.
    pub fn take_tab_offer(&self, offer: &Suggestion) -> Option<AddressCommand> {
        let tab = self.editing_tab().and_then(|id| self.tab(&id))?;
        self.cancel_tab_edit();
        if let Kind::Command(command) = &offer.kind {
            return Some(command.clone());
        } else if let Some(other) = offer.tab.as_deref().and_then(|id| self.tab(id)) {
            self.select(&other.id);
        } else {
            tab.go(&offer.url);
        }
        None
    }

    /// Rename. The name the tab is wearing arrives selected, so typing
    /// replaces it; emptying the field gives the page its own title back.
    /// False when the tab has no title to type over: the caller asks for
    /// the name in a small sheet (upstream's Ask.name).
    pub fn begin_tab_rename(&self, tab: &TabRef) -> bool {
        // A pinned square or the column of icons has no title to type
        // over: the field never came, and the edit stayed open, unseen,
        // until Escape (#1354).
        if !self.renames_in_place(tab) {
            self.cancel_tab_edit();
            return false;
        }
        {
            let mut e = self.tab_edit.borrow_mut();
            e.renaming_tab = true;
            e.tab_draft = tab.label();
            e.tab_original = tab.label();
            e.editing_tab = Some(tab.id.clone());
        }
        self.tell(Event::TabEdit);
        true
    }

    /// The sheet's answer for a tab that can't be renamed in place.
    pub fn rename_from_sheet(&self, tab: &TabRef, shown: &str, typed: &str) {
        // Rename pressed on the title as it came: still no name (see commit_tab_edit).
        if tab.name.borrow().is_none() && typed == shown.trim() {
            return;
        }
        tab.set_name((!typed.is_empty()).then(|| typed.to_string()));
        self.save_soon();
    }

    /// Whether the tab is drawn with its title, where Rename can be typed:
    /// a row of the column, or a tab across the top. Not a pinned square,
    /// nor any tab in the column of icons.
    pub fn renames_in_place(&self, tab: &TabRef) -> bool {
        if !crate::prefs::with(|p| p.sidebar()) {
            return true;
        }
        if icon_column() {
            return false;
        }
        tab.pin.borrow().is_none()
            || (tab.listed.get() == Some(true) && crate::browser_pin_folders::shows_pin_rows())
    }

    /// Return in the tab's field. A command picked from its list comes back
    /// for the caller to run.
    pub fn commit_tab_edit(&self, address: Option<&str>) -> Option<AddressCommand> {
        let tab = self.editing_tab().and_then(|id| self.tab(&id))?;
        if self.renaming_tab() {
            if address.is_some() {
                return None;
            }
            let (typed, original) = {
                let e = self.tab_edit.borrow();
                (
                    e.tab_draft.trim().to_string(),
                    e.tab_original.trim().to_string(),
                )
            };
            // A tab with no name of its own, its page's title left as it
            // was: still no name, so it goes on following its page (#1354 —
            // an edit ended before anything was typed kept the title it was
            // showing as the tab's name for good).
            if tab.name.borrow().is_none() && typed == original {
                self.cancel_tab_edit();
                return None;
            }
            tab.set_name((!typed.is_empty()).then_some(typed));
            self.cancel_tab_edit();
            self.save_soon();
            return None;
        }
        let picked = {
            let e = self.tab_edit.borrow();
            e.tab_picked.and_then(|i| e.tab_offers.get(i).cloned())
        };
        if address.is_none()
            && let Some(offer) = picked
        {
            return self.take_tab_offer(&offer);
        }
        // Stay put rather than quietly throwing the edit away.
        let url = address
            .map(str::to_string)
            .or_else(|| self.destination(&self.tab_draft()))?;
        {
            let mut e = self.tab_edit.borrow_mut();
            e.editing_tab = None;
            e.tab_offers = vec![];
            e.tab_picked = None;
        }
        self.tell(Event::TabEdit);
        tab.go(&url);
        None
    }

    pub fn cancel_tab_edit(&self) {
        let was = {
            let mut e = self.tab_edit.borrow_mut();
            let was = e.editing_tab.is_some();
            e.editing_tab = None;
            e.renaming_tab = false;
            e.tab_draft.clear();
            e.tab_offers = vec![];
            e.tab_picked = None;
            was
        };
        if was {
            self.tell(Event::TabEdit);
        }
    }

    /// A click somewhere else — the page, the column below, the rest of the
    /// strip — while a tab's address or name is being edited in the tab: what
    /// was typed is kept, as Return keeps it. An address left as it was loads
    /// nothing again, and a field left empty is let go.
    /// The same, from the field made for `tab`'s edit: nothing once
    /// another tab's edit has begun.
    pub fn finish_tab_edit_of(&self, tab: Option<&str>) {
        if self.editing_tab().as_deref() != tab {
            return;
        }
        self.finish_tab_edit();
    }

    pub fn finish_tab_edit(&self) {
        let Some(tab) = self.editing_tab().and_then(|id| self.tab(&id)) else {
            return;
        };
        if self.renaming_tab() {
            self.commit_tab_edit(None);
            return;
        }
        let draft = self.tab_draft().trim().to_string();
        if draft.is_empty()
            || tab
                .address()
                .is_some_and(|a| address::editable(&a) == draft)
            || self.destination(&draft).is_none()
        {
            self.cancel_tab_edit();
            return;
        }
        self.commit_tab_edit(None);
    }

    /// The open tabs, then the pins, that answer to what is typed, the best
    /// answer first and, between equals, the one looked at last: at most
    /// three of the one and two of the other, so the list stays short. Not
    /// the tab the field was raised over, which is already in front.
    pub fn tab_offers_for(&self, typed: &str) -> Vec<Suggestion> {
        let whole = typed.trim_matches(' ').to_lowercase();
        let words: Vec<String> = whole.split_whitespace().map(str::to_string).collect();
        if words.is_empty() {
            return vec![];
        }
        let front = self.active().map(|t| t.id.clone());
        let candidates: Vec<TabRef> = self
            .tabs
            .borrow()
            .iter()
            .filter(|t| Some(&t.id) != front.as_ref() && !t.is_blank())
            .cloned()
            .collect();
        let mut ranked: Vec<(TabRef, i32)> = candidates
            .into_iter()
            .map(|t| {
                let s = Browser::relevance(&t, &words, &whole);
                (t, s)
            })
            .filter(|(_, s)| *s > 0)
            .collect();
        ranked.sort_by(|a, b| {
            b.1.cmp(&a.1)
                .then(b.0.touched.get().total_cmp(&a.0.touched.get()))
        });
        let open = ranked
            .iter()
            .filter(|(t, _)| t.pin.borrow().is_none())
            .take(3);
        let pins = ranked
            .iter()
            .filter(|(t, _)| t.pin.borrow().is_some())
            .take(2);
        open.chain(pins)
            .filter_map(|(t, _)| {
                let url = t.address()?;
                Some(Suggestion {
                    key: t.label(),
                    title: address::pretty(&url),
                    url,
                    kind: Kind::Open,
                    tab: Some(t.id.clone()),
                })
            })
            .collect()
    }

    /// How well what is typed names a tab: 3 when its name or address starts
    /// with it, 2 when every word typed starts a word of the name or a part
    /// of the address, 1 when every word is somewhere in them, 0 not at all.
    /// One letter counts only at the start of a word, or "e" would name
    /// every tab there is.
    pub fn relevance(tab: &TabRef, words: &[String], whole: &str) -> i32 {
        let name = tab.label().to_lowercase();
        let address = tab
            .address()
            .map(|a| address::pretty(&a).to_lowercase())
            .unwrap_or_default();
        if name.starts_with(whole) || address.starts_with(whole) {
            return 3;
        }
        let text = format!("{name} {address}");
        let parts: Vec<&str> = text
            .split(|c: char| !c.is_alphanumeric())
            .filter(|p| !p.is_empty())
            .collect();
        if words
            .iter()
            .all(|w| parts.iter().any(|p| p.starts_with(w.as_str())))
        {
            return 2;
        }
        if whole.chars().count() >= 2 && words.iter().all(|w| text.contains(w.as_str())) {
            return 1;
        }
        0
    }
}

#[cfg(test)]
mod tests {
    use crate::browser::Browser;
    use crate::move_picked::tests::on_webkit;
    use crate::tab::TabRef;

    fn browser() -> (crate::browser::BrowserRef, Vec<TabRef>) {
        let b = Browser::new("test-tab-edit");
        for word in ["one", "two", "three"] {
            let t = crate::tab::Tab::new(false, "test-tab-edit");
            t.restore(&format!("https://{word}.example/"), word, None);
            b.tabs.borrow_mut().push(t);
        }
        let t = b.tabs.borrow().clone();
        b.set_active_for_test(&t[0].id);
        (b, t)
    }

    #[test]
    fn a_click_on_the_tab_youre_on_edits_its_address() {
        on_webkit(|| {
            let (b, t) = browser();
            b.begin_tab_edit(&t[0], None);
            assert_eq!(b.editing_tab(), Some(t[0].id.clone()));
            assert!(!b.renaming_tab());
            assert_eq!(b.tab_draft(), "one.example");
            // Nothing offered for the address it began with.
            assert_eq!(b.tab_typed("one.example"), None);
            assert!(b.tab_offers().is_empty());
            b.cancel_tab_edit();
            assert_eq!(b.editing_tab(), None);
        });
    }

    #[test]
    fn walking_the_list_goes_off_either_end_and_back() {
        on_webkit(|| {
            let (b, t) = browser();
            b.begin_tab_edit(&t[0], None);
            b.tab_edit.borrow_mut().tab_offers = b.tab_offers_for("t");
            assert_eq!(
                b.tab_offers().len(),
                2,
                "two and three, not the tab in front"
            );
            b.walk_tab(1);
            assert_eq!(b.tab_picked(), Some(0));
            b.walk_tab(1);
            assert_eq!(b.tab_picked(), Some(1));
            b.walk_tab(1);
            assert_eq!(b.tab_picked(), None, "off the end: back to what was typed");
            b.walk_tab(-1);
            assert_eq!(b.tab_picked(), Some(1), "up from the field: the last row");
        });
    }

    #[test]
    fn return_on_a_picked_open_tab_goes_to_it() {
        on_webkit(|| {
            let (b, t) = browser();
            b.begin_tab_edit(&t[0], None);
            b.tab_edit.borrow_mut().tab_offers = b.tab_offers_for("three");
            b.walk_tab(1);
            assert!(b.commit_tab_edit(None).is_none());
            assert_eq!(b.active().map(|a| a.id.clone()), Some(t[2].id.clone()));
            assert_eq!(b.editing_tab(), None);
        });
    }

    #[test]
    fn rename_left_as_it_came_keeps_following_the_page() {
        on_webkit(|| {
            let (b, t) = browser();
            assert!(b.begin_tab_rename(&t[0]));
            assert!(b.renaming_tab());
            b.commit_tab_edit(None);
            assert_eq!(*t[0].name.borrow(), None, "#1354");
            assert!(b.begin_tab_rename(&t[0]));
            b.set_tab_draft("Renamed");
            b.commit_tab_edit(None);
            assert_eq!(t[0].name.borrow().as_deref(), Some("Renamed"));
        });
    }

    #[test]
    fn finishing_an_unchanged_address_loads_nothing() {
        on_webkit(|| {
            let (b, t) = browser();
            b.begin_tab_edit(&t[0], None);
            b.finish_tab_edit_of(Some(&t[1].id));
            assert!(b.editing_tab().is_some(), "another tab's field: nothing");
            b.finish_tab_edit_of(Some(&t[0].id));
            assert_eq!(b.editing_tab(), None);
            assert_eq!(t[0].address().as_deref(), Some("https://one.example/"));
        });
    }

    #[test]
    fn the_switchers_last_row_says_where_the_words_go() {
        on_webkit(|| {
            let (b, t) = browser();
            // Over a page: a new tab takes them.
            let row = b.switcher_fallback("rust docs").expect("a row");
            assert_eq!(row.title, "Search in a new tab");
            assert_eq!(row.kind, crate::history::Kind::Search);
            // An address says open, not search.
            let row = b.switcher_fallback("example.net").expect("a row");
            assert_eq!(row.title, "Open in a new tab");
            assert_eq!(row.kind, crate::history::Kind::Known);
            // On a blank tab that tab takes them.
            let blank = crate::tab::Tab::new(false, "test-tab-edit");
            b.tabs.borrow_mut().push(blank.clone());
            b.set_active_for_test(&blank.id);
            assert_eq!(
                b.switcher_fallback("example.net").map(|r| r.title),
                Some("Open in this tab".to_string())
            );
            // Nothing typed, nothing offered.
            assert!(b.switcher_fallback("   ").is_none());
            let _ = t;
        });
    }

    #[test]
    fn a_typed_address_that_redirects_is_kept_under_what_was_typed() {
        on_webkit(|| {
            let (b, t) = browser();
            b.typed_to.borrow_mut().insert(
                t[0].id.clone(),
                (
                    "https://twitter.com/".to_string(),
                    std::time::Instant::now(),
                ),
            );
            // Another site: what was typed is kept too.
            assert_eq!(
                b.typed_elsewhere(&t[0].id, "https://x.com/home"),
                Some("https://twitter.com/".to_string())
            );
            // Taken away as the page came in: asked twice, said once.
            assert_eq!(b.typed_elsewhere(&t[0].id, "https://x.com/home"), None);
            // The same site, www and all: nothing to keep.
            b.typed_to.borrow_mut().insert(
                t[0].id.clone(),
                (
                    "https://twitter.com/".to_string(),
                    std::time::Instant::now(),
                ),
            );
            assert_eq!(
                b.typed_elsewhere(&t[0].id, "https://www.twitter.com/x"),
                None
            );
        });
    }

    #[test]
    fn a_tab_opened_for_a_file_goes_when_it_never_had_a_page() {
        on_webkit(|| {
            let (b, t) = browser();
            let empty = crate::tab::Tab::new(false, "test-tab-edit");
            *empty.opener.borrow_mut() = Some(t[1].id.clone());
            b.tabs.borrow_mut().push(empty.clone());
            b.set_active_for_test(&empty.id);
            b.drop_empty(&empty);
            assert!(b.tab(&empty.id).is_none(), "the empty tab went");
            assert_eq!(
                b.active().map(|a| a.id.clone()),
                Some(t[1].id.clone()),
                "back on whoever opened it"
            );
            // A pin is never dropped, however empty it looks.
            *t[0].pin.borrow_mut() = Some("a-pin".to_string());
            b.set_active_for_test(&t[0].id);
            b.drop_empty(&t[0]);
            assert!(b.tab(&t[0].id).is_some());
            assert!(t[0].address().is_some(), "and it keeps its address");
        });
    }

    #[test]
    fn a_link_out_of_a_grouped_page_joins_its_group() {
        on_webkit(|| {
            let (b, t) = browser();
            let group = b.add_tab_group(&t[0]);
            assert_eq!(t[0].group_id.borrow().clone(), Some(group.clone()));
            b.set_active_for_test(&t[0].id);
            let opened = b.open(Some("https://linked.example/"), true);
            assert_eq!(
                opened.group_id.borrow().clone(),
                Some(group.clone()),
                "the link's tab is in the group its page is in"
            );
            // A new tab of its own belongs to no group.
            let fresh = b.open(None, false);
            assert_eq!(fresh.group_id.borrow().clone(), None);
        });
    }

    #[test]
    fn back_from_a_links_first_page_closes_its_tab() {
        on_webkit(|| {
            let (b, t) = browser();
            let was = crate::prefs::with(|p| p.swipe_back_closes());
            crate::prefs::with(|p| p.set_swipe_back_closes(true));
            let opened = crate::tab::Tab::new(false, "test-tab-edit");
            opened.restore("https://linked.example/", "linked", None);
            *opened.opener.borrow_mut() = Some(t[1].id.clone());
            b.tabs.borrow_mut().push(opened.clone());
            b.set_active_for_test(&opened.id);
            assert!(b.leave_closes(&opened));
            assert!(b.leave_back(&opened));
            assert!(b.tab(&opened.id).is_none(), "the link's tab went");
            assert_eq!(
                b.active().map(|a| a.id.clone()),
                Some(t[1].id.clone()),
                "and you land where the link was"
            );
            // A tab nothing opened is never closed by going back.
            assert!(!b.leave_closes(&t[0]));
            assert!(!b.leave_back(&t[0]));
            // Nor is a pin.
            let pinned = crate::tab::Tab::new(false, "test-tab-edit");
            *pinned.opener.borrow_mut() = Some(t[1].id.clone());
            *pinned.pin.borrow_mut() = Some("a-pin".to_string());
            assert!(!b.leave_closes(&pinned));
            crate::prefs::with(|p| p.set_swipe_back_closes(was));
        });
    }
}
