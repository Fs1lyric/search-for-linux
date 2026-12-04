//! Port of Accounts.swift (AccountList) and the list it draws, Browser.swift's
//! `Suggesting` with the part of Browser that hangs it, walks it and picks
//! from it.
//!
//! The accounts kept for a site, hanging from the sign-in box the caret is
//! in. The same white and hairline as everything else that floats over a
//! page; one line per account, the name in ink and the site under it in
//! grey; a click puts both into the form. The passkeys for a page waiting for
//! one come first, as in Safari. Under a box for your name, email, phone or
//! address, your card, and a click fills the form. ↓ and ↑ light a row from
//! the keyboard and Return takes it, as a click (App.swift's `take`). It
//! follows the box when the page scrolls, and goes when the caret does.
//! Many accounts for one site (#1215): the list is no taller than the room
//! under the box, or above it when there is more room there, and scrolls; a
//! row lit from the keyboard is scrolled to.
//!
//! Linux: Apple Passwords' rows (apple, code, connect, offer) are left out
//! with ApplePasswords.swift, which the user dropped (DROPPED.md).

use crate::browser::{Browser, BrowserRef};
use crate::vault::Kept;
use gtk::prelude::*;
use std::cell::RefCell;
use std::rc::Rc;
use webkit6::prelude::*;

/// Passkeys.Offered: a passkey the page waiting for one can be signed in
/// with (Passkeys.swift, Part 3's).
#[derive(Clone, Debug, PartialEq)]
pub struct PasskeyOffered {
    pub id: String,
    pub name: String,
    pub provider: Option<String>,
}

/// MeCard.Offer: one row from your card (MeCard.swift, Part 3's).
#[derive(Clone, Debug, PartialEq)]
pub struct ContactOffer {
    pub title: String,
    pub detail: String,
    pub fields: serde_json::Value,
}

/// A box's spot on the page: x, y, width, height, from its top-left.
pub type Spot = (f64, f64, f64, f64);

/// The accounts kept for the site whose sign-in box has the caret, and where
/// that box is — a list hangs from it, and a click fills the form. Nothing is
/// put into a page until you have pointed at it.
#[derive(Clone, Debug, PartialEq)]
pub struct Suggesting {
    pub tab: String,
    pub spot: Spot,
    /// Without secrets: one is read only for the account picked.
    pub logins: Vec<Kept>,
    /// The passkeys for a page waiting for one under its field.
    pub passkeys: Vec<PasskeyOffered>,
    /// The page the list was made for: its site, and whether it came in the
    /// clear. A click fills only a page that still is that one.
    pub host: String,
    pub clear: bool,
    /// Hung from a first step's name box: a pick puts in the name alone.
    pub name_only: bool,
    /// When it came up. A page can put the caret in a sign-in box itself, an
    /// invisible one under the pointer included: a click that was already on
    /// its way is not a choice, so the list takes none for its first half
    /// second, as Chrome's does.
    pub shown: f64,
    /// Hung from a box that is clearly a sign-in's, with the site's other
    /// hosts' accounts; false: this host's alone.
    pub wide: bool,
    /// Hung from a box for your name, email, phone or address: your card, a
    /// row per address, email or number.
    pub contacts: Vec<ContactOffer>,
    /// For those: the page's number for the box, and the page they were
    /// offered on, which a pick has to find still up, origin and all.
    pub box_: Option<i64>,
    pub page: Option<String>,
    /// The row ↓ and ↑ have come to (`choices`, counted from 0), which Return
    /// takes as a click on it. None until an arrow is pressed: Return is the
    /// page's until then.
    pub lit: Option<usize>,
}

impl Suggesting {
    pub fn new(tab: &str, spot: Spot, logins: Vec<Kept>, host: &str, clear: bool) -> Suggesting {
        Suggesting {
            tab: tab.to_string(),
            spot,
            logins,
            passkeys: Vec::new(),
            host: host.to_string(),
            clear,
            name_only: false,
            shown: crate::session::now(),
            wide: true,
            contacts: Vec::new(),
            box_: None,
            page: None,
            lit: None,
        }
    }
}

/// One row of the list, which a click or Return on it picks.
#[derive(Clone, Debug, PartialEq)]
pub enum Choice {
    Passkey(PasskeyOffered),
    Login(Kept),
    Contact(ContactOffer),
}

impl Suggesting {
    /// The rows top to bottom, as drawn and as ↓ walks them.
    pub fn choices(&self) -> Vec<Choice> {
        self.passkeys
            .iter()
            .cloned()
            .map(Choice::Passkey)
            .chain(self.own_logins().into_iter().map(Choice::Login))
            .chain(self.site_logins().into_iter().map(Choice::Login))
            .chain(self.contacts.iter().cloned().map(Choice::Contact))
            .collect()
    }

    /// Where "Other accounts on …" goes, before the first of the rest of the
    /// site's accounts: only when this host has some of its own above them.
    pub fn others_from(&self) -> Option<usize> {
        let (own, site) = (self.own_logins(), self.site_logins());
        if own.is_empty() || site.is_empty() {
            return None;
        }
        Some(self.passkeys.len() + own.len())
    }

    fn own_logins(&self) -> Vec<Kept> {
        self.logins
            .iter()
            .filter(|k| crate::vault::belongs(&k.host, &self.host, false, None))
            .cloned()
            .collect()
    }

    fn site_logins(&self) -> Vec<Kept> {
        self.logins
            .iter()
            .filter(|k| !crate::vault::belongs(&k.host, &self.host, false, None))
            .cloned()
            .collect()
    }

    /// Nothing but your card's rows.
    fn contacts_only(&self) -> bool {
        !self.contacts.is_empty() && self.logins.is_empty() && self.passkeys.is_empty()
    }

    fn footer(&self) -> &'static str {
        if self.contacts_only() {
            // Upstream says "in Contacts"; here the card is your own vCard
            // (me_card.rs), so the row says where it came from and no more.
            return "From your card";
        }
        if self.logins.is_empty() {
            return "Passkeys on this computer";
        }
        "From your keyring"
    }
}

/// Kept clear between the list and the host's edge.
pub const MARGIN: f64 = 8.0;
/// Less room than this under the box, and more above it: the list goes
/// above. Never shorter than this either, if the page is that small.
pub const LEAST: f64 = 140.0;

/// Where the list goes for a box at `spot` on a page `height` tall: under it
/// or above it, and how tall it may be.
pub fn place(spot: Spot, height: f64) -> (bool, f64) {
    let below = height - (spot.1 + spot.3) - 6.0 - MARGIN;
    let above = spot.1 - 6.0 - MARGIN;
    let up = below < LEAST && above > below;
    (up, (if up { above } else { below }).max(LEAST))
}

// MARK: - Browser's side

/// The browser's list and what goes with it (Browser.swift's suggesting,
/// pickedInto, lowering, looked).
#[derive(Default)]
pub struct State {
    pub suggesting: Option<Suggesting>,
    /// Set once you have picked, so the list doesn't come straight back for
    /// the box you are still in. Cleared when the caret leaves the boxes.
    picked_into: Option<String>,
    /// The list is taken down a beat after the caret leaves, not the same
    /// instant: clicking a row can take the caret out of the page first.
    lowering: Option<gtk::glib::SourceId>,
    /// The page whose accounts were last looked up for the box the caret is
    /// in: the keyring is asked once per box, not per frame of a scroll.
    #[allow(clippy::type_complexity)]
    looked: Option<(String, String, bool, bool, bool, Option<(String, i64)>)>,
}

thread_local! {
    static STATES: RefCell<Vec<(std::rc::Weak<Browser>, Rc<RefCell<State>>)>> = const { RefCell::new(Vec::new()) };
    static WATCHERS: RefCell<Vec<(std::rc::Weak<Browser>, Rc<dyn Fn()>)>> = const { RefCell::new(Vec::new()) };
}

fn state(b: &Browser) -> Rc<RefCell<State>> {
    STATES.with(|s| {
        let mut s = s.borrow_mut();
        s.retain(|(w, _)| w.strong_count() > 0);
        if let Some((_, st)) = s.iter().find(|(w, _)| std::ptr::eq(w.as_ptr(), b)) {
            return st.clone();
        }
        let st = Rc::new(RefCell::new(State::default()));
        s.push((b.me.borrow().clone(), st.clone()));
        st
    })
}

/// Told whenever the list changes (@Published suggesting).
pub fn watch(b: &BrowserRef, f: impl Fn() + 'static) {
    WATCHERS.with(|w| w.borrow_mut().push((Rc::downgrade(b), Rc::new(f))));
}

fn changed(b: &Browser) {
    let fs: Vec<Rc<dyn Fn()>> = WATCHERS.with(|w| {
        w.borrow()
            .iter()
            .filter(|(x, _)| std::ptr::eq(x.as_ptr(), b))
            .map(|(_, f)| f.clone())
            .collect()
    });
    for f in fs {
        f();
    }
}

impl Browser {
    pub fn suggesting(&self) -> Option<Suggesting> {
        state(self).borrow().suggesting.clone()
    }

    fn set_suggesting(&self, list: Option<Suggesting>) {
        let st = state(self);
        let old = st.borrow().suggesting.clone();
        let mut list = list;
        // Rows joining the list while one is lit: the light stays on the same
        // row, not the same place, which is now another account's.
        if let (Some(old), Some(new)) = (&old, &mut list)
            && let Some(at) = old.lit
            && new.tab == old.tab
            && new.lit == Some(at)
        {
            let was = old.choices();
            let now = new.choices();
            if at < was.len() && now != was {
                new.lit = now.iter().position(|c| *c == was[at]);
            }
        }
        if old == list {
            return;
        }
        st.borrow_mut().suggesting = list;
        changed(self);
    }

    /// The caret is in a box of `tab` at `spot` on its page (None: it left
    /// the boxes): the accounts for its site hang from it.
    pub fn hang(
        &self,
        tab: &crate::tab::TabRef,
        spot: Option<Spot>,
        passwords: bool,
        name: bool,
        wide: bool,
    ) {
        let st = state(self);
        let Some(spot) = spot else {
            {
                let mut s = st.borrow_mut();
                if s.looked.as_ref().is_some_and(|l| l.0 == tab.id) {
                    s.looked = None;
                }
                if s.picked_into.as_deref() == Some(&tab.id) {
                    s.picked_into = None;
                }
                if s.suggesting.as_ref().is_none_or(|l| l.tab != tab.id) {
                    return;
                }
                if let Some(l) = s.lowering.take() {
                    l.remove();
                }
            }
            let me = self.me.borrow().clone();
            let id = tab.id.clone();
            let work = gtk::glib::timeout_add_local_once(
                std::time::Duration::from_millis(200),
                move || {
                    let Some(b) = me.upgrade() else { return };
                    state(&b).borrow_mut().lowering = None;
                    if b.suggesting().is_some_and(|l| l.tab == id) {
                        b.set_suggesting(None);
                    }
                },
            );
            st.borrow_mut().lowering = Some(work);
            return;
        };
        if let Some(l) = st.borrow_mut().lowering.take() {
            l.remove();
        }
        let active = self.active().is_some_and(|a| a.id == tab.id);
        let picked = st.borrow().picked_into.as_deref() == Some(&tab.id);
        let Some(host) = tab.page_host() else { return };
        if !active || picked {
            return;
        }
        // A page that came over plain http can have been written by anyone on
        // the way here. It is offered only what was kept from plain http too,
        // never an account kept from the https site of the same name.
        let in_the_clear = tab
            .page_address()
            .is_some_and(|a| a.to_lowercase().starts_with("http:"));
        // The same box, moved by a scroll: the list up follows it, keeping its
        // accounts and the moment it came up.
        let key = (
            tab.id.clone(),
            host.clone(),
            in_the_clear,
            name,
            wide,
            tab.field_contact.borrow().clone(),
        );
        if st.borrow().looked.as_ref() == Some(&key) {
            if let Some(mut up) = self.suggesting()
                && up.tab == tab.id
                && up.spot != spot
            {
                up.spot = spot;
                self.set_suggesting(Some(up));
            }
            return;
        }
        st.borrow_mut().looked = Some(key);
        // Passwords only for a box that goes with one. A box that only might
        // be a sign-in's gets this host's own accounts, never the rest of the
        // site's.
        let mut kept: Vec<Kept> = if crate::prefs::with(|p| p.fills_passwords()) && passwords {
            crate::vault::kept_matching(&host, wide)
                .into_iter()
                .filter(|k| !in_the_clear || k.clear)
                .collect()
        } else {
            Vec::new()
        };
        // The account whose name the step before was sent with comes first.
        if let Some(given) = tab.given_name()
            && let Some(at) = kept
                .iter()
                .position(|k| k.user.eq_ignore_ascii_case(&given))
        {
            let k = kept.remove(at);
            kept.insert(0, k);
        }
        let known: Vec<Kept> = kept.into_iter().take(5).collect();
        // A box for a detail of yours: your card, if turned on and there is
        // one (me_card.rs). Passkeys are dropped here — see DROPPED.md.
        let (kind, box_) = match tab.field_contact.borrow().clone() {
            Some((kind, box_)) => (Some(kind), Some(box_)),
            None => (None, None),
        };
        let contacts = match &kind {
            Some(kind) => crate::me_card::offers(kind),
            None => Vec::new(),
        };
        let page = (!contacts.is_empty()).then(|| tab.page_address()).flatten();
        if known.is_empty() && contacts.is_empty() {
            self.set_suggesting(None);
            return;
        }
        // What is under the pointer changed: the half second starts again.
        if let Some(mut up) = self.suggesting()
            && up.tab == tab.id
            && up.logins == known
            && up.name_only == name
            && up.wide == wide
            && up.contacts == contacts
            && up.box_ == box_
            && up.page == page
        {
            up.spot = spot;
            self.set_suggesting(Some(up));
            return;
        }
        let mut list = Suggesting::new(&tab.id, spot, known, &host, in_the_clear);
        list.name_only = name;
        list.wide = wide;
        list.contacts = contacts;
        list.box_ = box_;
        list.page = page;
        self.set_suggesting(Some(list));
    }

    /// For a test run only: `list` hung up as `hang` puts one up.
    pub fn test_suggest(&self, list: Suggesting) {
        if !crate::store::testing() {
            return;
        }
        self.set_suggesting(Some(list));
    }

    /// One of the accounts in the list, picked by name.
    pub fn choose_login(&self, login: &Kept) {
        let st = state(self);
        if let Some(l) = st.borrow_mut().lowering.take() {
            l.remove();
        }
        let Some(list) = self.suggesting() else {
            return;
        };
        let Some(tab) = self
            .tabs
            .borrow()
            .iter()
            .find(|t| t.id == list.tab)
            .cloned()
        else {
            return;
        };
        if crate::session::now() - list.shown <= 0.5 {
            return;
        }
        self.set_suggesting(None);
        // The tab may have gone somewhere else while the list was up: what was
        // offered for one site is never put into another's page.
        let clear = tab
            .page_address()
            .is_some_and(|a| a.to_lowercase().starts_with("http:"));
        if tab.page_host().as_deref() != Some(&list.host) || clear != list.clear {
            return;
        }
        st.borrow_mut().picked_into = Some(tab.id.clone());
        // A first step: the name alone, the password waits for its page.
        if list.name_only {
            tab.fill_name(&login.user);
            return;
        }
        let Some(secret) = crate::vault::login(login) else {
            return;
        };
        tab.fill(&secret.user, &secret.password);
        crate::vault::touch(&secret);
    }

    /// One of the rows from your card: its details into the boxes of the
    /// form, if the page is still the one it was offered on. `alone` (Shift
    /// held as it was clicked): into the box with the caret only
    /// (Browser.choose(_ contact:)).
    pub fn choose_contact(&self, contact: &ContactOffer, alone: bool) {
        let st = state(self);
        if let Some(l) = st.borrow_mut().lowering.take() {
            l.remove();
        }
        let Some(list) = self.suggesting() else {
            return;
        };
        let Some(tab) = self
            .tabs
            .borrow()
            .iter()
            .find(|t| t.id == list.tab)
            .cloned()
        else {
            return;
        };
        if crate::session::now() - list.shown <= 0.5 {
            return;
        }
        self.set_suggesting(None);
        let Some(page) = list.page.clone() else {
            return;
        };
        let Some(origin) = crate::me_card::origin_of(&page) else {
            return;
        };
        if tab
            .page_address()
            .as_deref()
            .and_then(crate::me_card::origin_of)
            .as_deref()
            != Some(&origin)
        {
            return;
        }
        st.borrow_mut().picked_into = Some(tab.id.clone());
        tab.fill_contact(
            &contact.fields,
            alone,
            list.box_,
            Some(&page),
            !crate::design::motion::reduced(),
        );
    }

    pub fn drop_choice(&self) {
        self.set_suggesting(None);
    }

    /// ↓ or ↑ while the list hangs from the box the caret is in: the row lit
    /// moves, as in Safari. ↓ from the box lights the first; ↑ from the first
    /// goes back to the box, nothing lit; ↓ on the last stays there. False
    /// when the key isn't the list's: no list, or ↑ with nothing lit, which
    /// stays the page's.
    pub fn move_choice(&self, step: i32) -> bool {
        let Some(mut list) = self.suggesting() else {
            return false;
        };
        if self.active_id.borrow().as_deref() != Some(&list.tab) {
            return false;
        }
        let count = list.choices().len();
        if count == 0 {
            return false;
        }
        list.lit = match (list.lit, step > 0) {
            (None, true) => Some(0),
            (None, false) => return false,
            (Some(at), true) => Some((at + 1).min(count - 1)),
            (Some(at), false) => at.checked_sub(1),
        };
        self.set_suggesting(Some(list));
        true
    }

    /// Return on the row lit: as a click on it. False with nothing lit:
    /// Return is the page's, and sends its form.
    pub fn take_lit_choice(&self) -> bool {
        let Some(mut list) = self.suggesting() else {
            return false;
        };
        if self.active_id.borrow().as_deref() != Some(&list.tab) {
            return false;
        }
        let choices = list.choices();
        let Some(choice) = list.lit.and_then(|at| choices.get(at).cloned()) else {
            return false;
        };
        // Come to with the arrows: chosen, not a click already on its way.
        list.shown = f64::MIN;
        self.set_suggesting(Some(list));
        match choice {
            Choice::Login(login) => self.choose_login(&login),
            Choice::Contact(c) => self.choose_contact(&c, false),
            // Passkeys are dropped here: WebKitGTK has no WKWebAuthn
            // (upstream-map/DROPPED.md).
            Choice::Passkey(_) => self.drop_choice(),
        }
        true
    }
}

// MARK: - the list

/// AccountList: drawn over the page in `host` (an overlay child at the
/// page's top-left), following the browser's list.
pub struct AccountList {
    pub root: gtk::Box,
    browser: BrowserRef,
    /// How far below the top of its host the page starts.
    pub top: std::cell::Cell<f64>,
}

impl AccountList {
    pub fn new(browser: &BrowserRef) -> Rc<AccountList> {
        let root = gtk::Box::new(gtk::Orientation::Vertical, 0);
        root.add_css_class("account-list");
        root.set_halign(gtk::Align::Start);
        root.set_valign(gtk::Align::Start);
        root.set_visible(false);
        let me = Rc::new(AccountList {
            root,
            browser: browser.clone(),
            top: std::cell::Cell::new(0.0),
        });
        let w = Rc::downgrade(&me);
        watch(browser, move || {
            if let Some(me) = w.upgrade() {
                me.draw();
            }
        });
        me
    }

    pub fn draw(&self) {
        while let Some(c) = self.root.first_child() {
            self.root.remove(&c);
        }
        let Some(asked) = self.browser.suggesting() else {
            self.root.set_visible(false);
            return;
        };
        let zoom = self
            .browser
            .active()
            .and_then(|t| t.built())
            .map(|v| v.zoom_level())
            .unwrap_or(1.0);
        let top = self.top.get();
        let spot = (
            asked.spot.0 * zoom,
            asked.spot.1 * zoom + top,
            asked.spot.2 * zoom,
            asked.spot.3 * zoom,
        );
        let height = self
            .root
            .parent()
            .map(|p| p.height() as f64)
            .filter(|h| *h > 0.0)
            .unwrap_or(600.0);
        let (up, room) = place(spot, height);
        let card = self.card(&asked, room);
        card.set_width_request(spot.2.clamp(240.0, 360.0) as i32);
        self.root.append(&card);
        self.root.set_margin_start(spot.0.max(0.0) as i32);
        if up {
            // Above the box: its foot 6 points over the box's top.
            self.root.set_valign(gtk::Align::End);
            self.root.set_margin_top(0);
            self.root
                .set_margin_bottom((height - (spot.1 - 6.0)).max(0.0) as i32);
        } else {
            // Just under the box, left edges lined up.
            self.root.set_valign(gtk::Align::Start);
            self.root.set_margin_bottom(0);
            self.root.set_margin_top((spot.1 + spot.3 + 6.0) as i32);
        }
        self.root.set_visible(true);
    }

    fn card(&self, asked: &Suggesting, room: f64) -> gtk::Box {
        let card = gtk::Box::new(gtk::Orientation::Vertical, 0);
        card.add_css_class("account-card");
        // As tall as the rows when they fit; otherwise they scroll under a
        // footer that stays.
        let rows = gtk::Box::new(gtk::Orientation::Vertical, 0);
        let choices = asked.choices();
        let mut lit_row: Option<gtk::Widget> = None;
        for (at, choice) in choices.iter().enumerate() {
            if Some(at) == asked.others_from() {
                let line = gtk::Label::new(Some(&format!(
                    "Other accounts on {}",
                    crate::vault::registrable(&asked.host)
                )));
                line.add_css_class("account-others");
                line.set_xalign(0.0);
                rows.append(&line);
            }
            let lit = asked.lit == Some(at);
            let row = self.row(choice, lit);
            if lit {
                lit_row = Some(row.clone().upcast());
            }
            rows.append(&row);
        }
        let footer_height = 26.0;
        let scroller = gtk::ScrolledWindow::builder()
            .hscrollbar_policy(gtk::PolicyType::Never)
            .propagate_natural_height(true)
            .max_content_height((room - footer_height).max(40.0) as i32)
            .child(&rows)
            .build();
        card.append(&scroller);
        if let Some(row) = lit_row {
            let s = scroller.clone();
            gtk::glib::idle_add_local_once(move || {
                if let Some(b) = row.compute_bounds(&s.child().unwrap()) {
                    let adj = s.vadjustment();
                    let (y, h) = (b.y() as f64, b.height() as f64);
                    if y < adj.value() {
                        adj.set_value(y);
                    } else if y + h > adj.value() + adj.page_size() {
                        adj.set_value(y + h - adj.page_size());
                    }
                }
            });
        }
        let foot = gtk::Box::new(gtk::Orientation::Horizontal, 6);
        foot.add_css_class("account-foot");
        let icon = gtk::Image::from_icon_name(if asked.contacts_only() {
            "contact-new-symbolic"
        } else {
            "dialog-password-symbolic"
        });
        icon.set_pixel_size(9);
        foot.append(&icon);
        let words = gtk::Label::new(Some(asked.footer()));
        words.set_xalign(0.0);
        foot.append(&words);
        card.append(&foot);
        card
    }

    fn row(&self, choice: &Choice, lit: bool) -> gtk::Box {
        let (mark, name, detail, symbol) = match choice {
            Choice::Passkey(p) => (
                String::new(),
                p.name.clone(),
                format!(
                    "Passkey{}",
                    p.provider
                        .as_ref()
                        .map(|v| format!(" · {v}"))
                        .unwrap_or_default()
                ),
                Some("system-users-symbolic"),
            ),
            Choice::Login(l) => (
                l.user
                    .chars()
                    .next()
                    .map(|c| c.to_uppercase().to_string())
                    .unwrap_or_else(|| "•".into()),
                if l.user.is_empty() {
                    "No name".into()
                } else {
                    l.user.clone()
                },
                l.host.clone(),
                None,
            ),
            Choice::Contact(c) => (
                String::new(),
                c.title.clone(),
                c.detail.clone(),
                Some("avatar-default-symbolic"),
            ),
        };
        let row = gtk::Box::new(gtk::Orientation::Horizontal, 10);
        row.add_css_class("account-row");
        if lit {
            row.add_css_class("lit");
        }
        let badge = gtk::Box::new(gtk::Orientation::Horizontal, 0);
        badge.add_css_class("account-mark");
        badge.set_valign(gtk::Align::Center);
        badge.set_halign(gtk::Align::Start);
        badge.set_hexpand(false);
        match symbol {
            Some(s) => {
                let i = gtk::Image::from_icon_name(s);
                i.set_pixel_size(10);
                i.set_size_request(22, 22);
                badge.append(&i);
            }
            None => {
                let l = gtk::Label::new(Some(&mark));
                l.set_size_request(22, 22);
                badge.append(&l);
            }
        }
        row.append(&badge);
        let words = gtk::Box::new(gtk::Orientation::Vertical, 1);
        words.set_hexpand(true);
        let n = gtk::Label::new(Some(&name));
        n.add_css_class("account-name");
        n.set_xalign(0.0);
        n.set_ellipsize(gtk::pango::EllipsizeMode::End);
        let d = gtk::Label::new(Some(&detail));
        d.add_css_class("account-detail");
        d.set_xalign(0.0);
        d.set_ellipsize(gtk::pango::EllipsizeMode::End);
        words.append(&n);
        words.append(&d);
        row.append(&words);
        let click = gtk::GestureClick::new();
        let b = self.browser.clone();
        let choice = choice.clone();
        let shift = click.clone();
        click.connect_released(move |_, _, _, _| {
            // Shift held: the box with the caret alone, not the rest of its
            // form (Browser.choose(_:alone:)).
            let alone = shift
                .current_event_state()
                .contains(gtk::gdk::ModifierType::SHIFT_MASK);
            match &choice {
                Choice::Login(l) => b.choose_login(l),
                Choice::Contact(c) => b.choose_contact(c, alone),
                Choice::Passkey(_) => b.drop_choice(),
            }
        });
        row.add_controller(click);
        row
    }
}

/// ↓, ↑ and Return while the list is up: the list's, before the page sees
/// them (App.swift's `take`).
pub fn keys(window: &gtk::ApplicationWindow, browser: &BrowserRef) {
    let keys = gtk::EventControllerKey::new();
    keys.set_propagation_phase(gtk::PropagationPhase::Capture);
    let b = Rc::downgrade(browser);
    keys.connect_key_pressed(move |_, key, _, state| {
        let Some(b) = b.upgrade() else {
            return gtk::glib::Propagation::Proceed;
        };
        if b.suggesting().is_none()
            || state
                .intersects(gtk::gdk::ModifierType::CONTROL_MASK | gtk::gdk::ModifierType::ALT_MASK)
        {
            return gtk::glib::Propagation::Proceed;
        }
        let taken = match key {
            gtk::gdk::Key::Down => b.move_choice(1),
            gtk::gdk::Key::Up => b.move_choice(-1),
            gtk::gdk::Key::Return | gtk::gdk::Key::KP_Enter => b.take_lit_choice(),
            gtk::gdk::Key::Escape => {
                b.drop_choice();
                false
            }
            _ => false,
        };
        if taken {
            gtk::glib::Propagation::Stop
        } else {
            gtk::glib::Propagation::Proceed
        }
    });
    window.add_controller(keys);
}

pub const CSS: &str = "
.account-card { background: @search_ground; border-radius: 10px; box-shadow: 0 8px 22px alpha(black, 0.14), inset 0 0 0 1px @search_hairline; }
.account-row { padding: 7px 10px; }
.account-row:hover, .account-row.lit { background: @search_hover; }
.account-mark { background: @search_wash; border-radius: 6px; color: @search_ink; font-size: 11px; font-weight: 500; }
.account-name { font-size: 12.5px; color: @search_ink; }
.account-detail { font-size: 10.5px; color: @search_muted; }
.account-others { font-size: 10.5px; color: @search_faint; padding: 5px 12px; border-top: 1px solid @search_hairline; }
.account-foot { padding: 7px 12px; font-size: 10.5px; color: @search_faint; background: alpha(@search_wash, 0.5); }
";

#[cfg(test)]
mod tests {
    use super::*;

    fn kept(host: &str, user: &str) -> Kept {
        Kept {
            host: host.into(),
            user: user.into(),
            used: None,
            clear: false,
        }
    }

    fn list(tab: &str) -> Suggesting {
        let mut list = Suggesting::new(
            tab,
            (40.0, 120.0, 280.0, 30.0),
            vec![kept("mail.example.com", "ann"), kept("example.com", "bob")],
            "mail.example.com",
            false,
        );
        list.shown = crate::session::now() - 1.0;
        list
    }

    #[test]
    fn the_rows_in_the_order_they_are_drawn() {
        let list = list("t");
        assert_eq!(
            list.choices(),
            [
                Choice::Login(kept("mail.example.com", "ann")),
                Choice::Login(kept("example.com", "bob")),
            ]
        );
        assert_eq!(
            list.others_from(),
            Some(1),
            "the rest of the site's under a line"
        );
    }

    #[test]
    fn placement() {
        let spot = (40.0, 120.0, 280.0, 30.0);
        let (up, room) = place(spot, 600.0);
        assert!(!up);
        assert_eq!(room, 600.0 - 150.0 - 6.0 - MARGIN);
        let (up, room) = place((40.0, 520.0, 280.0, 30.0), 600.0);
        assert!(up, "little room under the box, more above: above");
        assert_eq!(room, 520.0 - 6.0 - MARGIN);
        let (_, room) = place((0.0, 40.0, 200.0, 30.0), 120.0);
        assert_eq!(room, LEAST, "never shorter than that");
    }

    fn browser_with(tab: &str) -> BrowserRef {
        let b = Browser::new(crate::session::FIRST_SPACE);
        *b.active_id.borrow_mut() = Some(tab.into());
        b
    }

    #[test]
    fn arrows_move_the_light() {
        crate::move_picked::tests::on_webkit(|| {
            let b = browser_with("t1");
            b.test_suggest(list("t1"));
            assert!(!b.move_choice(-1), "↑ with nothing lit is the page's");
            assert!(
                !b.take_lit_choice(),
                "Return with nothing lit is the page's"
            );
            assert!(b.move_choice(1));
            assert_eq!(b.suggesting().unwrap().lit, Some(0));
            assert!(b.move_choice(1));
            assert!(b.move_choice(1));
            assert_eq!(
                b.suggesting().unwrap().lit,
                Some(1),
                "↓ on the last stays there"
            );
            assert!(b.move_choice(-1));
            assert_eq!(b.suggesting().unwrap().lit, Some(0));
            assert!(
                b.move_choice(-1),
                "↑ from the first is the list's: back to the box"
            );
            assert_eq!(b.suggesting().unwrap().lit, None);
        });
    }

    #[test]
    fn only_the_tab_in_front() {
        crate::move_picked::tests::on_webkit(|| {
            let b = browser_with("front");
            b.test_suggest(list("behind"));
            assert!(!b.move_choice(1));
            assert_eq!(b.suggesting().unwrap().lit, None);
        });
    }

    #[test]
    fn the_light_stays_on_its_row_as_rows_join() {
        crate::move_picked::tests::on_webkit(|| {
            let b = browser_with("t2");
            b.test_suggest(list("t2"));
            b.move_choice(1);
            b.move_choice(1);
            assert_eq!(b.suggesting().unwrap().lit, Some(1));
            // Another of this host's own joins, above bob's.
            let mut joined = b.suggesting().unwrap();
            joined.logins.insert(1, kept("mail.example.com", "cat"));
            b.test_suggest(joined);
            assert_eq!(b.suggesting().unwrap().lit, Some(2));
            assert_eq!(
                b.suggesting().unwrap().choices()[2],
                Choice::Login(kept("example.com", "bob"))
            );
        });
    }
}
