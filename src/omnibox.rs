//! Port of Omnibox.swift: one field, in the middle, and the few places it
//! thinks you mean.
//!
//! The field is 22 high with 14 of air above and below and 22 at the sides,
//! on the ground colour with 14-point corners, a hairline and a soft shadow;
//! its rows sit in a card of their own under it. Text at 15.5.

use crate::address_commands::AddressCommand;
use crate::browser::{BrowserRef, Event};
use crate::history::{self, Kind, Suggestion};
use crate::{address, design};
use gtk::prelude::*;
use gtk::{gdk, glib};
use std::cell::{Cell, RefCell};
use std::rc::Rc;

pub struct Omnibox {
    pub root: gtk::Box,
    /// The page under the field, dimmed (or hidden, Settings › Hide the
    /// page behind the field) while the field is over it; a click on it
    /// puts the field away (Omnibox.content's `over` Rectangle).
    pub cover: gtk::Box,
    /// The site in the field (Omnibox's SiteChip), empty and hidden until
    /// Tab takes the offered one.
    chip: gtk::Box,
    /// "Search Reddit", above the rows, while a site is offered.
    site_row: gtk::Box,
    entry: gtk::Entry,
    list: gtk::ListBox,
    list_card: gtk::Box,
    browser: BrowserRef,
    offers: RefCell<Vec<Suggestion>>,
    picked: Cell<i32>,
    /// What the field put after the caret itself (the inline completion).
    ending: RefCell<Option<String>>,
    syncing: Cell<bool>,
    deleting: Cell<bool>,
    /// The engine's words (EngineSuggest.swift), one question at a time.
    suggester: Rc<crate::engine_suggest::EngineSuggester>,
    engine_words: RefCell<(String, Vec<String>)>,
    me: RefCell<std::rc::Weak<Omnibox>>,
}

/// The words the empty field shows.
pub fn placeholder(browser: &BrowserRef) -> String {
    if let Some(site) = browser.site_chip.borrow().as_ref() {
        return format!("Search {}", site.name);
    }
    plain_placeholder(browser).to_string()
}

fn plain_placeholder(browser: &BrowserRef) -> &'static str {
    if browser.switching.get() {
        "Switch to an open tab"
    } else if browser.active().is_none_or(|t| t.is_blank()) {
        "Enter a web address"
    } else if browser.for_new_tab.get() {
        "New tab: enter a web address"
    } else {
        "This tab: enter a web address"
    }
}

impl Omnibox {
    pub fn new(browser: &BrowserRef) -> Rc<Omnibox> {
        let root = gtk::Box::new(gtk::Orientation::Vertical, 8);
        root.add_css_class("omnibox");
        root.set_halign(gtk::Align::Center);
        root.set_valign(gtk::Align::Center);
        root.set_width_request(design::metrics::FIELD_WIDTH as i32);
        root.set_margin_bottom(60);

        let field = gtk::Box::new(gtk::Orientation::Horizontal, 8);
        field.add_css_class("field");
        // The site Tab put in the field, before what is typed (SiteChip).
        let chip = gtk::Box::new(gtk::Orientation::Horizontal, 6);
        chip.add_css_class("site-chip");
        chip.set_valign(gtk::Align::Center);
        chip.set_visible(false);
        field.append(&chip);
        let entry = gtk::Entry::new();
        entry.add_css_class("field-entry");
        entry.set_hexpand(true);
        entry.set_has_frame(false);
        field.append(&entry);
        root.append(&field);

        let list_card = gtk::Box::new(gtk::Orientation::Vertical, 0);
        list_card.add_css_class("offers");
        // "Search Reddit", first in the list, with the key that takes it
        // (Omnibox's SiteOfferRow).
        let site_row = gtk::Box::new(gtk::Orientation::Vertical, 0);
        list_card.append(&site_row);
        let list = gtk::ListBox::new();
        list.add_css_class("offer-list");
        list.set_selection_mode(gtk::SelectionMode::None);
        list.set_activate_on_single_click(true);
        list_card.append(&list);
        list_card.set_visible(false);
        root.append(&list_card);

        let cover = gtk::Box::new(gtk::Orientation::Vertical, 0);
        cover.add_css_class("field-cover");
        cover.set_visible(false);
        let o = Rc::new(Omnibox {
            root,
            cover,
            chip,
            site_row,
            entry,
            list,
            list_card,
            browser: browser.clone(),
            offers: RefCell::new(vec![]),
            picked: Cell::new(-1),
            ending: RefCell::new(None),
            syncing: Cell::new(false),
            deleting: Cell::new(false),
            suggester: Rc::new(Default::default()),
            engine_words: RefCell::new((String::new(), vec![])),
            me: RefCell::new(std::rc::Weak::new()),
        });
        *o.me.borrow_mut() = Rc::downgrade(&o);
        o.wire();
        o.sync();
        o
    }

    fn wire(self: &Rc<Self>) {
        // A click on the page under the field: the field goes, the page
        // stays as it was (Browser.dismiss over a page).
        let click = gtk::GestureClick::new();
        let weak = Rc::downgrade(self);
        click.connect_released(move |_, _, _, _| {
            if let Some(o) = weak.upgrade() {
                o.browser.typed.borrow_mut().clear();
                o.browser.end_editing();
            }
        });
        self.cover.add_controller(click);
        let weak = Rc::downgrade(self);
        self.browser.watch(move |_, e| {
            let Some(o) = weak.upgrade() else { return };
            match e {
                Event::Field | Event::Active => o.sync(),
                // ⌘K again with ⌃ down: one step down the list
                // (Browser.stepSummon).
                Event::FieldStep => o.pick(1),
                // ⌃ let go of: the row the walk landed on is taken
                // (Browser.landSummon).
                Event::FieldLand => {
                    if o.picked.get() >= 0 {
                        o.take();
                    }
                }
                _ => {}
            }
        });

        let weak = Rc::downgrade(self);
        self.entry.connect_changed(move |e| {
            let Some(o) = weak.upgrade() else { return };
            if o.syncing.get() {
                return;
            }
            let text = e.text().to_string();
            let typed = match o.ending.borrow().as_ref() {
                Some(end) if text.ends_with(end.as_str()) && e.selection_bounds().is_some() => {
                    text[..text.len() - end.len()].to_string()
                }
                _ => text,
            };
            *o.ending.borrow_mut() = None;
            let was = o.browser.typed.replace(typed.clone());
            if was.is_empty() != typed.is_empty() {
                o.browser.tell(crate::browser::Event::Typed);
            }
            o.offer(&typed);
        });

        let weak = Rc::downgrade(self);
        self.entry.connect_activate(move |_| {
            if let Some(o) = weak.upgrade() {
                o.take();
            }
        });

        let keys = gtk::EventControllerKey::new();
        keys.set_propagation_phase(gtk::PropagationPhase::Capture);
        let weak = Rc::downgrade(self);
        keys.connect_key_pressed(move |_, key, _, held| {
            let Some(o) = weak.upgrade() else {
                return glib::Propagation::Proceed;
            };
            o.deleting
                .set(matches!(key, gdk::Key::BackSpace | gdk::Key::Delete));
            // Shift+Return: the second engine, when Settings › Search gives
            // one (Browser.submitToShiftEngine). Nothing picked in the list,
            // which Return there goes to as before.
            if matches!(key, gdk::Key::Return | gdk::Key::KP_Enter)
                && held.contains(gdk::ModifierType::SHIFT_MASK)
                && o.picked.get() < 0
            {
                let text = o.entry.text().to_string();
                if !text.trim().is_empty() && o.browser.submit_to_shift_engine(&text) {
                    return glib::Propagation::Stop;
                }
            }
            match key {
                gdk::Key::Escape => {
                    // Esc with a site in the field: the site goes, the
                    // field stays (Browser.letGo).
                    if o.browser.drop_site_chip() {
                        o.sync();
                    } else {
                        o.browser.end_editing();
                    }
                    glib::Propagation::Stop
                }
                gdk::Key::Down => {
                    o.pick(1);
                    glib::Propagation::Stop
                }
                gdk::Key::Up => {
                    o.pick(-1);
                    glib::Propagation::Stop
                }
                // Tab takes the offered site into the field (App.swift's
                // key handling; Shift+Tab is the view's own).
                gdk::Key::Tab if o.browser.lock_site_offer() => {
                    o.sync();
                    glib::Propagation::Stop
                }
                // Backspace in an empty field takes the site back out
                // (Omnibox's deleteBackward).
                gdk::Key::BackSpace if o.entry.text().is_empty() && o.browser.drop_site_chip() => {
                    o.sync();
                    glib::Propagation::Stop
                }
                _ => glib::Propagation::Proceed,
            }
        });
        self.entry.add_controller(keys);

        let weak = Rc::downgrade(self);
        self.list.connect_row_activated(move |_, row| {
            if let Some(o) = weak.upgrade() {
                let i = row.index();
                if let Some(s) = o.offers.borrow().get(i as usize).cloned() {
                    o.go(&s);
                }
            }
        });
    }

    fn sync(&self) {
        let on = self.browser.editing.get() || self.browser.active().is_none_or(|t| t.is_blank());
        // The field comes on its spring and goes quickly: once Return is
        // pressed the page is on its way, and the field is not what there is
        // to watch (App.swift). It grows from just under full size, out of
        // its top edge (Omnibox.swift's .scale(0.98, anchor: .top)).
        // The cover, over a page only: a blank tab has nothing behind the
        // field to dim. It fades in and out with the field
        // (`.transition(.opacity)`).
        let over = on && self.browser.active().is_some_and(|t| !t.is_blank());
        if over {
            let hides = crate::prefs::with(|p| p.field_hides_page());
            self.cover.set_css_classes(if hides {
                &["field-cover", "hides"]
            } else {
                &["field-cover"]
            });
        }
        crate::motion_run::fade_visible(
            &self.cover,
            over,
            if over {
                crate::design::motion::settle_curve()
            } else {
                crate::design::motion::quick_curve()
            },
        );
        crate::motion_run::show_scaled(
            &self.root,
            on,
            0.98,
            crate::motion_run::Anchor::Top,
            if on {
                crate::design::motion::settle_curve()
            } else {
                crate::design::motion::quick_curve()
            },
        );
        if !on {
            return;
        }
        self.syncing.set(true);
        self.draw_chip();
        self.entry
            .set_placeholder_text(Some(&placeholder(&self.browser)));
        let typed = self.browser.typed.borrow().clone();
        if self.entry.text() != typed {
            self.entry.set_text(&typed);
        }
        self.syncing.set(false);
        self.entry.grab_focus();
        self.entry.select_region(0, -1);
        self.offer(&typed);
    }

    /// The rows under the field for what is typed: open tabs, then pages
    /// from history; the empty field offers the most recent pages.
    fn offer(&self, typed: &str) {
        // The question has changed: the grey ending of the last answer goes,
        // so backspace takes it away rather than growing it back, and the
        // switcher's and a site's lists never carry one
        // (Browser.stopCompleting, guess's `ending = nil`).
        self.stop_completing();
        let mut offers: Vec<Suggestion> = vec![];
        let needle = history::stripped(typed);
        // The switcher: every open tab of this space whose name or address
        // holds what is typed, the one you left last first.
        if self.browser.switching.get() {
            let mut tabs = self.browser.tabs.borrow().clone();
            tabs.sort_by(|a, b| b.touched.get().total_cmp(&a.touched.get()));
            for t in tabs {
                let Some(a) = t.address() else { continue };
                if self.browser.active().is_some_and(|x| x.id == t.id) {
                    continue;
                }
                let findable = format!("{} {}", t.label().to_lowercase(), history::stripped(&a));
                if needle.split_whitespace().all(|w| findable.contains(w)) {
                    offers.push(Suggestion {
                        key: address::editable(&a),
                        title: t.label(),
                        url: a,
                        kind: Kind::Open,
                        tab: Some(t.id.clone()),
                    });
                }
            }
            offers.truncate(8);
            // Its last row: what was typed, when it isn't a page you have
            // open (Browser.switcherFallback).
            if let Some(fallback) = self.browser.switcher_fallback(typed) {
                offers.push(fallback);
            }
            self.picked.set(-1);
            while let Some(r) = self.list.first_child() {
                self.list.remove(&r);
            }
            for s in &offers {
                self.list.append(&row(s));
            }
            crate::motion_run::show_scaled(
                &self.list_card,
                !offers.is_empty(),
                0.97,
                crate::motion_run::Anchor::Center,
                crate::design::motion::quick_curve(),
            );
            *self.offers.borrow_mut() = offers;
            if !self.offers.borrow().is_empty() {
                self.pick(1);
            }
            return;
        }
        // A site in the field: what is typed searches it, and what was
        // searched on it before comes under (Browser.guess's siteChip).
        if let Some(site) = self.browser.site_chip.borrow().clone() {
            *self.browser.site_offer.borrow_mut() = None;
            let words = typed.trim().to_string();
            if let Some(url) = site.url(&words) {
                offers.push(Suggestion {
                    key: words.clone(),
                    title: site.name.clone(),
                    url,
                    kind: Kind::Search,
                    tab: None,
                });
            }
            offers.extend(self.browser.searched_offers(&words, &site));
            self.picked.set(-1);
            *self.offers.borrow_mut() = offers;
            if !words.is_empty() {
                self.ask_engine(typed);
            }
            if let Some(me) = self.me.borrow().upgrade() {
                me.draw_site_offer();
            }
            self.draw_offers();
            return;
        }
        // "red": Reddit's search, a Tab away (Browser.guess).
        let offered = self.browser.site_offer_for(typed);
        if *self.browser.site_offer.borrow() != offered {
            *self.browser.site_offer.borrow_mut() = offered;
        }
        // An empty field (not ⌘K's) offers nothing, or on a new tab the
        // places you were last, when Settings asks for them (Browser.guess:
        // `launching && prefs.recentInNewTab ? recentPlaces() : []`). On
        // the empty page of a pair, the open tabs stand there instead
        // (SplitView's OpenTabsUntilTyped).
        if needle.is_empty() {
            let recent =
                self.browser.for_new_tab.get() && crate::prefs::with(|p| p.recent_in_new_tab());
            let offers = if recent {
                self.browser.recent_places()
            } else {
                vec![]
            };
            *self.browser.site_offer.borrow_mut() = None;
            self.picked.set(-1);
            while let Some(r) = self.list.first_child() {
                self.list.remove(&r);
            }
            *self.offers.borrow_mut() = offers;
            if let Some(me) = self.me.borrow().upgrade() {
                me.draw_site_offer();
            }
            self.draw_offers();
            return;
        }
        let (mut offers2, command) = place_offers(&self.browser, typed);
        offers.append(&mut offers2);
        // The rest of the first address, after the caret, while typing forward.
        // With a command on top, Return runs it: a grey ending would promise
        // a place Return doesn't go to.
        if !self.deleting.get() && !typed.is_empty() && command.is_none() {
            // Places only: neither a page already open nor a command has an
            // address to complete towards.
            let places: Vec<Suggestion> = offers
                .iter()
                .filter(|o| !matches!(o.kind, Kind::Command(_) | Kind::Open | Kind::Elsewhere))
                .cloned()
                .collect();
            if let Some(rest) = history::History::completion(typed, &places) {
                self.syncing.set(true);
                self.entry.set_text(&format!("{typed}{rest}"));
                let start = typed.chars().count() as i32;
                self.entry.select_region(start, -1);
                self.syncing.set(false);
                *self.ending.borrow_mut() = Some(rest);
            }
        }
        self.picked.set(-1);
        while let Some(r) = self.list.first_child() {
            self.list.remove(&r);
        }
        *self.offers.borrow_mut() = offers;
        // Settings › New Tab › Arc-style tab popup: the open tabs that answer
        // to what is typed go above the places (Browser.offerTabs).
        if self.browser.for_new_tab.get() && crate::prefs::with(|p| p.arc_tab_popup()) {
            self.offer_tabs(typed);
        }
        // Settings › Browsing › Return takes the top suggestion.
        if crate::prefs::with(|p| p.return_takes_top()) && self.picked.get() < 0 {
            self.pick_top(typed);
        }
        self.ask_engine(typed);
        if let Some(me) = self.me.borrow().upgrade() {
            me.draw_site_offer();
        }
        self.draw_offers();
    }

    /// The site in the field: its mark and its name, in a wash (SiteChip).
    fn draw_chip(&self) {
        while let Some(c) = self.chip.first_child() {
            self.chip.remove(&c);
        }
        let Some(site) = self.browser.site_chip.borrow().clone() else {
            crate::motion_run::show_scaled(
                &self.chip,
                false,
                0.9,
                crate::motion_run::Anchor::Leading,
                crate::design::motion::quick_curve(),
            );
            return;
        };
        crate::motion_run::show_scaled(
            &self.chip,
            true,
            0.9,
            crate::motion_run::Anchor::Leading,
            crate::design::motion::quick_curve(),
        );
        self.chip.append(&site_mark(&site));
        let name = gtk::Label::new(Some(&site.name));
        name.add_css_class("site-chip-name");
        self.chip.append(&name);
        self.chip
            .update_property(&[gtk::accessible::Property::Label(&format!(
                "Searching {}",
                site.name
            ))]);
    }

    /// "Search Reddit", first in the list, with the key that takes it
    /// (SiteOfferRow). A click takes it as Tab does.
    fn draw_site_offer(self: &Rc<Self>) {
        while let Some(c) = self.site_row.first_child() {
            self.site_row.remove(&c);
        }
        let Some(site) = self.browser.site_offer.borrow().clone() else {
            crate::motion_run::fade_visible(
                &self.site_row,
                false,
                crate::design::motion::quick_curve(),
            );
            return;
        };
        crate::motion_run::fade_visible(&self.site_row, true, crate::design::motion::quick_curve());
        let b = gtk::Box::new(gtk::Orientation::Horizontal, 10);
        b.add_css_class("site-offer");
        b.append(&site_mark(&site));
        let text = gtk::Label::new(Some(&format!("Search {}", site.name)));
        text.add_css_class("offer-title");
        text.set_hexpand(true);
        text.set_xalign(0.0);
        text.set_ellipsize(gtk::pango::EllipsizeMode::End);
        b.append(&text);
        let key = gtk::Label::new(Some("Tab"));
        key.add_css_class("offer-key");
        b.append(&key);
        b.update_property(&[gtk::accessible::Property::Label(&format!(
            "Search {}, press Tab",
            site.name
        ))]);
        let click = gtk::GestureClick::new();
        let weak = Rc::downgrade(self);
        click.connect_released(move |_, _, _, _| {
            if let Some(o) = weak.upgrade()
                && o.browser.lock_site_offer()
            {
                o.sync();
            }
        });
        b.add_controller(click);
        self.site_row.append(&b);
    }

    fn draw_offers(&self) {
        while let Some(r) = self.list.first_child() {
            self.list.remove(&r);
        }
        let offers = self.offers.borrow();
        for s in offers.iter() {
            self.list.append(&row(s));
        }
        crate::motion_run::show_scaled(
            &self.list_card,
            !offers.is_empty() || self.site_row.is_visible(),
            0.97,
            crate::motion_run::Anchor::Center,
            crate::design::motion::quick_curve(),
        );
    }

    /// Browser.askEngine: the engine's words under the field's own rows; until
    /// the answer, last time's words that still begin with these.
    fn ask_engine(&self, typed: &str) {
        let Some(question) = self.browser.engine_question(typed) else {
            self.suggester.stop();
            *self.engine_words.borrow_mut() = (String::new(), vec![]);
            return;
        };
        let words = typed.trim().to_string();
        let lower = words.to_lowercase();
        let places: std::collections::HashSet<String> = self
            .offers
            .borrow()
            .iter()
            .map(|o| o.key.to_lowercase())
            .collect();
        let still: Vec<String> = self
            .engine_words
            .borrow()
            .1
            .iter()
            .filter(|w| {
                let l = w.to_lowercase();
                l.starts_with(&lower) && l != lower && !places.contains(&l)
            })
            .cloned()
            .collect();
        if !still.is_empty() {
            let more = self.engine_offers(&still);
            self.offers.borrow_mut().extend(more);
        }
        let me = self.me.borrow().clone();
        let asked = words.clone();
        self.suggester.ask(&question, &asked, move |answer| {
            let Some(o) = me.upgrade() else { return };
            // Typed on since, or the field gone: nothing to answer.
            if o.browser.typed.borrow().trim() != words
                || !o.root.is_visible()
                || o.browser
                    .engine_question(&o.browser.typed.borrow())
                    .is_none()
            {
                return;
            }
            let mine: Vec<Suggestion> = o
                .offers
                .borrow()
                .iter()
                .filter(|s| s.kind != Kind::Suggested)
                .cloned()
                .collect();
            // A row of the engine's that the arrow keys are on stays put.
            if o.picked.get() >= 0 && o.picked.get() as usize >= mine.len() {
                return;
            }
            *o.engine_words.borrow_mut() = (words.clone(), answer.clone());
            let places: std::collections::HashSet<String> =
                mine.iter().map(|s| s.key.to_lowercase()).collect();
            let fresh: Vec<String> = answer
                .into_iter()
                .filter(|w| !places.contains(&w.to_lowercase()))
                .collect();
            let picked = o.picked.get();
            *o.offers.borrow_mut() = mine.into_iter().chain(o.engine_offers(&fresh)).collect();
            o.draw_offers();
            // The row the arrow keys were on, still picked.
            if picked >= 0 {
                o.picked.set(-1);
                o.pick(picked + 1);
            }
        });
    }

    fn engine_offers(&self, words: &[String]) -> Vec<Suggestion> {
        words
            .iter()
            .take(crate::engine_suggest::MOST)
            .filter_map(|w| {
                self.browser.search_url(w).map(|url| Suggestion {
                    key: w.clone(),
                    title: String::new(),
                    url,
                    kind: Kind::Suggested,
                    tab: None,
                })
            })
            .collect()
    }

    /// ⌘T's field with Arc-style tab popup on: the open tabs, then the pins,
    /// that answer to what is typed go above the places a new tab would go,
    /// and the first of them is picked as you type, so Return goes to the
    /// page you have rather than opening it again. The field keeps what was
    /// typed; the rest of the tab's address follows it in grey when what was
    /// typed starts it. A command on top keeps Return, as it does everywhere
    /// else (Browser.offerTabs).
    fn offer_tabs(&self, typed: &str) {
        let found = self.browser.tab_offers_for(typed);
        if found.is_empty() {
            return;
        }
        let shown: std::collections::HashSet<String> =
            found.iter().map(|s| history::identity(&s.url)).collect();
        let rest: Vec<Suggestion> = self
            .offers
            .borrow()
            .iter()
            .filter(|o| {
                matches!(o.kind, Kind::Command(_)) || !shown.contains(&history::identity(&o.url))
            })
            .cloned()
            .collect();
        let command = rest
            .first()
            .is_some_and(|o| matches!(o.kind, Kind::Command(_)));
        let mut merged: Vec<Suggestion> = vec![];
        if command {
            merged.push(rest[0].clone());
            merged.extend(found.iter().cloned());
            merged.extend(rest.iter().skip(1).cloned());
        } else {
            merged.extend(found.iter().cloned());
            merged.extend(rest.iter().cloned());
        }
        *self.offers.borrow_mut() = merged;
        if command {
            return;
        }
        let first = &found[0];
        self.picked.set(0);
        // Grey after the caret only what Return now goes to: the rest of the
        // tab's address, never history's.
        let words = typed.trim_matches(' ');
        let address = crate::address::pretty(&first.url);
        let rest_of = (!words.is_empty()
            && words == typed
            && address.to_lowercase().starts_with(&words.to_lowercase())
            && address.chars().count() > words.chars().count())
        .then(|| {
            address
                .chars()
                .skip(words.chars().count())
                .collect::<String>()
        });
        self.set_ending(typed, rest_of);
    }

    /// Settings › Browsing › Return takes the top suggestion (#1556): the
    /// place on top of the list is picked as you type, as in Arc's command
    /// bar, so Return goes to the page you can see rather than searching for
    /// the words. Only a place: a search on top is what Return does already,
    /// and a command on top keeps Return as it does everywhere
    /// (Browser.pickTop).
    fn pick_top(&self, typed: &str) {
        let ending = self.ending.borrow().clone();
        let can = self
            .offers
            .borrow()
            .first()
            .is_some_and(|o| o.can_be_picked_while_typing(typed, ending.as_deref()));
        if can {
            self.picked.set(0);
        }
    }

    /// The grey rest of an address after the caret, or none at all.
    fn set_ending(&self, typed: &str, rest: Option<String>) {
        match rest {
            Some(rest) => {
                self.syncing.set(true);
                self.entry.set_text(&format!("{typed}{rest}"));
                let start = typed.chars().count() as i32;
                self.entry.select_region(start, -1);
                self.syncing.set(false);
                *self.ending.borrow_mut() = Some(rest);
            }
            None => {
                *self.ending.borrow_mut() = None;
            }
        }
    }

    /// The field stops finishing what is typed (Browser.stopCompleting).
    pub fn stop_completing(&self) {
        *self.ending.borrow_mut() = None;
    }

    fn pick(&self, by: i32) {
        let n = self.offers.borrow().len() as i32;
        if n == 0 {
            return;
        }
        let next = (self.picked.get() + by).clamp(-1, n - 1);
        self.picked.set(next);
        let mut i = 0;
        while let Some(r) = self.list.row_at_index(i) {
            if i == next {
                r.add_css_class("picked");
            } else {
                r.remove_css_class("picked");
            }
            i += 1;
        }
    }

    fn take(&self) {
        let i = self.picked.get();
        if i >= 0
            && let Some(s) = self.offers.borrow().get(i as usize).cloned()
        {
            self.go(&s);
            return;
        }
        // The top row when none is picked: a command is only ever on top,
        // and there it is what Return does.
        let top = self.offers.borrow().first().cloned();
        if let Some(s) = top.filter(|s| matches!(s.kind, Kind::Command(_))) {
            self.go(&s);
            return;
        }
        let text = self.entry.text().to_string();
        if text.trim().is_empty() {
            crate::motion_run::shake(&self.entry);
            return;
        }
        *self.ending.borrow_mut() = None;
        if let Some(url) = self.browser.destination(&text) {
            self.browser
                .commit_to(&url, crate::address::url(&text).is_some());
        } else {
            crate::motion_run::shake(&self.entry);
        }
    }

    fn go(&self, s: &Suggestion) {
        if let Kind::Command(c) = &s.kind {
            self.browser.end_editing();
            c.run(&self.browser, &self.entry);
            return;
        }
        if let Some(id) = &s.tab {
            // From the empty page of a pair, that tab comes into the pair
            // (Browser.take, submit).
            if self.browser.fills_pair(id)
                && let Some(blank) = self.browser.active()
            {
                self.browser.fill(&blank.id, id);
                return;
            }
            self.browser.end_editing();
            self.browser.select(id);
            return;
        }
        self.browser.commit(&s.url);
    }
}

/// Browser.placeOffers: what the field offers for `typed`, without a word
/// asked of the engine: the open pages (three), bookmarks, history and the
/// commands. The command typed whole, when there is one, comes back too.
pub fn place_offers(
    browser: &BrowserRef,
    typed: &str,
) -> (Vec<Suggestion>, Option<AddressCommand>) {
    let mut offers: Vec<Suggestion> = vec![];
    let needle = history::stripped(typed);
    // An empty field is the summon's whole point: what is open, most
    // recently looked at first, and three places from history under them
    // (Browser.openPages, recentPlaces).
    if needle.is_empty() {
        offers.extend(browser.open_pages("", false));
        let seen: Vec<String> = offers.iter().map(|o| history::identity(&o.url)).collect();
        offers.extend(
            browser
                .recent_places()
                .into_iter()
                .filter(|p| !seen.contains(&history::identity(&p.url))),
        );
        return (offers, None);
    }
    if !needle.is_empty() {
        // From the empty page of a pair, the pages already beside it aren't
        // offered: they are there (EmptyHalfOpenTabsTests).
        let beside = browser
            .active()
            .filter(|a| a.is_blank())
            .and_then(|a| browser.split_for(&a.id));
        for t in browser.tabs.borrow().iter() {
            let Some(a) = t.address() else { continue };
            if browser.active().is_some_and(|x| x.id == t.id)
                || beside.as_ref().is_some_and(|p| p.contains(&t.id))
            {
                continue;
            }
            let findable = format!("{} {}", t.label().to_lowercase(), history::stripped(&a));
            if needle.split_whitespace().all(|w| findable.contains(w)) {
                offers.push(Suggestion {
                    key: address::editable(&a),
                    title: t.label(),
                    url: a,
                    kind: Kind::Open,
                    tab: Some(t.id.clone()),
                });
            }
            if offers.len() >= 3 {
                break;
            }
        }
        for (b, _) in crate::bookmarks::with(|m| m.matches(typed))
            .into_iter()
            .take(2)
        {
            if let Some(u) = b.url.clone()
                && !offers
                    .iter()
                    .any(|o| history::identity(&o.url) == history::identity(&u))
            {
                offers.push(Suggestion {
                    key: address::editable(&u),
                    title: b.label(),
                    url: u,
                    kind: Kind::Bookmark,
                    tab: None,
                });
            }
        }
        let seen: Vec<String> = offers.iter().map(|o| history::identity(&o.url)).collect();
        // A results page from history reads as the search it was
        // (Browser.readAsSearches), before the list is cut to size.
        let from_history =
            browser.read_as_searches(history::with(|h| h.suggestions(typed, 6)), typed);
        offers.extend(
            from_history
                .into_iter()
                .filter(|s| !seen.contains(&history::identity(&s.url)))
                .take(6 - offers.len().min(6)),
        );
    } else if browser.for_new_tab.get() || browser.active().is_none_or(|t| t.is_blank()) {
        offers = history::with(|h| h.recent())
            .into_iter()
            .take(5)
            .map(|t| Suggestion {
                key: t.address,
                title: t.title,
                url: t.url,
                kind: Kind::Visited,
                tab: None,
            })
            .collect();
    }
    // First, not last: typing "settings" to reach Settings is the whole
    // point, and it would otherwise sit under a search for the word.
    let commands = crate::prefs::with(|p| p.command_bar());
    let command = if commands {
        AddressCommand::matching(typed, browser)
    } else {
        None
    };
    if let Some(c) = &command {
        offers.insert(0, command_offer(c.clone()));
    }
    // A partial command goes last, so Return still does what it did.
    if commands && let Some(near) = AddressCommand::near(typed, browser) {
        offers.push(command_offer(near));
    }
    // The menus' commands and Settings' pages, as Arc's Command Bar has
    // them: under the rest, never the row Return takes. (Upstream's list
    // always has a search row by now; this field's Return is that row.)
    if commands && !typed.trim().is_empty() {
        offers.extend(
            AddressCommand::listed(typed, browser, 4)
                .into_iter()
                .map(command_offer),
        );
    }
    (offers, command)
}

/// History.swift's Suggestion.command: a command goes nowhere, but the
/// field still needs *a* URL to carry; `take` and `go` read the kind first
/// and never follow this one.
fn command_offer(c: AddressCommand) -> Suggestion {
    Suggestion {
        key: c.title(),
        title: String::new(),
        url: "about:blank".into(),
        kind: Kind::Command(c),
        tab: None,
    }
}

/// A row: the site's letter, the title, and the address quieter after it.
pub fn row(s: &Suggestion) -> gtk::ListBoxRow {
    let r = gtk::ListBoxRow::new();
    r.add_css_class("offer");
    let b = gtk::Box::new(gtk::Orientation::Horizontal, 10);
    if let Kind::Command(_) = s.kind {
        let mark = gtk::Image::from_icon_name("system-run-symbolic");
        mark.add_css_class("offer-glass");
        mark.set_pixel_size(12);
        mark.set_size_request(14, 14);
        b.append(&mark);
    } else if s.kind == Kind::Suggested {
        let glass = gtk::Image::from_icon_name("system-search-symbolic");
        glass.add_css_class("offer-glass");
        glass.set_pixel_size(12);
        glass.set_size_request(14, 14);
        b.append(&glass);
    } else {
        let letter = gtk::Label::new(Some(&crate::tab::monogram_for(Some(&s.url))));
        letter.add_css_class("offer-mark");
        letter.set_size_request(14, 14);
        b.append(&letter);
    }
    let title = if s.title.is_empty() {
        s.key.clone()
    } else {
        s.title.clone()
    };
    let t = gtk::Label::new(Some(&title));
    t.add_css_class("offer-title");
    t.set_ellipsize(gtk::pango::EllipsizeMode::End);
    t.set_xalign(0.0);
    b.append(&t);
    if !s.title.is_empty() {
        let a = gtk::Label::new(Some(&s.key));
        a.add_css_class("offer-address");
        a.set_ellipsize(gtk::pango::EllipsizeMode::End);
        a.set_xalign(0.0);
        a.set_hexpand(true);
        b.append(&a);
    } else {
        t.set_hexpand(true);
    }
    // A command's key, as Arc's Command Bar shows it.
    if let Kind::Command(c) = &s.kind
        && let Some(key) = c.key()
    {
        let k = gtk::Label::new(Some(&crate::platform::keys::said(&key)));
        k.add_css_class("offer-address");
        b.append(&k);
    }
    if s.kind == Kind::Open {
        let tag = gtk::Label::new(Some("Switch to Tab"));
        tag.add_css_class("offer-tag");
        b.append(&tag);
    }
    r.set_child(Some(&b));
    r
}

/// A site's mark in the field and its row (Omnibox's SiteIcon): its icon
/// where there is one on disk, else its first letter.
fn site_mark(site: &crate::site_search::SearchSite) -> gtk::Widget {
    let url = format!("https://{}/", site.host);
    let letter = gtk::Label::new(Some(&crate::tab::monogram_for(Some(&url))));
    letter.add_css_class("offer-mark");
    letter.set_size_request(14, 14);
    letter.upcast()
}
