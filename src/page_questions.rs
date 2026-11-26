//! Port of PageQuestions.swift (the save-password question) and the accounts
//! offered under a sign-in box (Forms' offer list): over the page, in the
//! page card, as upstream draws them.

use crate::browser::{BrowserRef, Event};
use crate::tab::Change;
use gtk::prelude::*;
use std::rc::Rc;
use webkit6::prelude::*;

pub struct Questions {
    pub bar: gtk::Box,
    text: gtk::Label,
    keep: gtk::Button,
    never: gtk::Button,
    pub accounts: gtk::Box,
    list: gtk::ListBox,
    browser: BrowserRef,
}

impl Questions {
    pub fn new(browser: &BrowserRef) -> Rc<Questions> {
        let bar = gtk::Box::new(gtk::Orientation::Horizontal, 12);
        bar.add_css_class("question");
        bar.set_halign(gtk::Align::Center);
        bar.set_valign(gtk::Align::Start);
        bar.set_margin_top(18);
        let text = gtk::Label::new(None);
        text.add_css_class("question-text");
        let keep = gtk::Button::with_label("Save");
        keep.add_css_class("question-keep");
        let not_now = gtk::Button::with_label("Not now");
        not_now.add_css_class("question-quiet");
        let never = gtk::Button::with_label("Never here");
        never.add_css_class("question-quiet");
        bar.append(&text);
        bar.append(&keep);
        bar.append(&not_now);
        bar.append(&never);
        bar.set_visible(false);

        let accounts = gtk::Box::new(gtk::Orientation::Vertical, 0);
        accounts.add_css_class("offers");
        accounts.set_halign(gtk::Align::Start);
        accounts.set_valign(gtk::Align::Start);
        accounts.set_width_request(280);
        let list = gtk::ListBox::new();
        list.add_css_class("offer-list");
        list.set_selection_mode(gtk::SelectionMode::None);
        accounts.append(&list);
        accounts.set_visible(false);

        let q = Rc::new(Questions { bar, text, keep: keep.clone(), never: never.clone(), accounts, list, browser: browser.clone() });
        let b = browser.clone();
        let w = Rc::downgrade(&q);
        keep.connect_clicked(move |_| {
            if let Some(t) = b.active() {
                if let Some(o) = t.credentials.borrow_mut().take() {
                    let l = o.login;
                    crate::vault::save(&l.host, &l.user, &l.password, Some(crate::vault::now_1970()), l.clear);
                }
            }
            if let Some(q) = w.upgrade() {
                q.bar.set_visible(false);
            }
        });
        let b = browser.clone();
        let w = Rc::downgrade(&q);
        not_now.connect_clicked(move |_| {
            if let Some(t) = b.active() {
                t.credentials.borrow_mut().take();
            }
            if let Some(q) = w.upgrade() {
                q.bar.set_visible(false);
            }
        });
        let b = browser.clone();
        let w = Rc::downgrade(&q);
        never.connect_clicked(move |_| {
            if let Some(t) = b.active() {
                if let Some(o) = t.credentials.borrow_mut().take() {
                    crate::vault::set_never(&o.login.host);
                }
            }
            if let Some(q) = w.upgrade() {
                q.bar.set_visible(false);
            }
        });
        let w = Rc::downgrade(&q);
        browser.watch(move |b, e| {
            let Some(q) = w.upgrade() else { return };
            match e {
                Event::Active => {
                    q.ask();
                    q.offer_accounts();
                }
                Event::Tab(id, Change::Offer) if b.active().is_some_and(|a| &a.id == id) => q.ask(),
                Event::Tab(id, Change::Field) if b.active().is_some_and(|a| &a.id == id) => q.offer_accounts(),
                _ => {}
            }
        });
        q
    }

    fn ask(&self) {
        let offer = self.browser.active().and_then(|t| t.credentials.borrow().clone());
        match offer {
            Some(o) => {
                self.text.set_text(&o.question());
                self.keep.set_label(if o.changed { "Update" } else { "Save" });
                self.never.set_visible(!o.changed);
                self.bar.set_visible(true);
            }
            None => self.bar.set_visible(false),
        }
    }

    /// Under a sign-in box with the caret: this site's saved accounts, never
    /// filled on their own (Settings › Passwords › Fill in).
    fn offer_accounts(&self) {
        while let Some(r) = self.list.first_child() {
            self.list.remove(&r);
        }
        let Some(tab) = self.browser.active() else { return self.accounts.set_visible(false) };
        let (Some(rect), Some(host)) = (*tab.field.borrow(), tab.page_host()) else { return self.accounts.set_visible(false) };
        if !crate::prefs::with(|p| p.fills_passwords()) {
            return self.accounts.set_visible(false);
        }
        let kept = crate::vault::kept_matching(&host, true);
        if kept.is_empty() {
            return self.accounts.set_visible(false);
        }
        let zoom = tab.built().map(|v| v.zoom_level()).unwrap_or(1.0);
        let gap = if crate::prefs::with(|p| p.cards() && p.sidebar()) { crate::design::metrics::CARD_GAP } else { 0.0 };
        self.accounts.set_margin_start(((rect.0 * zoom) as i32).max(0));
        self.accounts.set_margin_top(((rect.1 + rect.3) * zoom + gap + 4.0) as i32);
        for k in kept.into_iter().take(6) {
            let row = gtk::ListBoxRow::new();
            row.add_css_class("offer");
            let b = gtk::Box::new(gtk::Orientation::Vertical, 0);
            let who = gtk::Label::new(Some(if k.user.is_empty() { "(no user name)" } else { &k.user }));
            who.add_css_class("offer-title");
            who.set_xalign(0.0);
            let site = gtk::Label::new(Some(&k.host));
            site.add_css_class("offer-address");
            site.set_xalign(0.0);
            b.append(&who);
            b.append(&site);
            row.set_child(Some(&b));
            let click = gtk::GestureClick::new();
            let t = tab.clone();
            let box_ = self.accounts.clone();
            click.connect_released(move |_, _, _, _| {
                if let Some(login) = crate::vault::login(&k) {
                    t.fill(&login.user, &login.password);
                    crate::vault::touch(&login);
                }
                box_.set_visible(false);
            });
            row.add_controller(click);
            self.list.append(&row);
        }
        self.accounts.set_visible(true);
    }
}
