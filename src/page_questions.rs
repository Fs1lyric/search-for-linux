//! Port of PageQuestions.swift (the save-password question) and the accounts
//! offered under a sign-in box (Forms' offer list): over the page, in the
//! page card, as upstream draws them.

use crate::browser::{BrowserRef, Event};
use crate::tab::Change;
use gtk::prelude::*;
use std::rc::Rc;
use webkit6::prelude::*;

/// A site's question waiting for an answer.
pub struct Ask {
    pub request: webkit6::PermissionRequest,
    pub kind: Option<crate::capture_choices::Kind>,
    pub origin: String,
    pub shy: bool,
    /// Where you are is answered for this page alone unless Always allow is
    /// pressed (Browser.CaptureAsk.once).
    pub once: bool,
    /// Whether there is anything to keep: never in a private tab
    /// (CaptureAsk.keeps).
    pub keeps: bool,
    /// When the card came up. A page can time a click to land where Allow is
    /// about to be: the card takes none in its first half second
    /// (CaptureAsk.shown).
    pub shown: std::time::Instant,
    /// The tab that asked, so a page going elsewhere takes its question with
    /// it (Browser.decideTab).
    pub tab: Option<String>,
}

pub struct Questions {
    pub ask_bar: gtk::Box,
    ask_text: gtk::Label,
    allow: gtk::Button,
    always: gtk::Button,
    pub waiting: std::cell::RefCell<Option<Ask>>,
    pub bar: gtk::Box,
    text: gtk::Label,
    keep: gtk::Button,
    never: gtk::Button,
    pub accounts: gtk::Box,
    list: Rc<crate::accounts::AccountList>,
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

        // The accounts under a sign-in box: AccountList (accounts.rs).
        let list = crate::accounts::AccountList::new(browser);
        let accounts = list.root.clone();

        let ask_bar = gtk::Box::new(gtk::Orientation::Horizontal, 12);
        ask_bar.add_css_class("question");
        ask_bar.set_halign(gtk::Align::Center);
        ask_bar.set_valign(gtk::Align::Start);
        ask_bar.set_margin_top(18);
        let ask_text = gtk::Label::new(None);
        ask_text.add_css_class("question-text");
        let allow = gtk::Button::with_label("Allow");
        allow.add_css_class("question-keep");
        // Where you are, answered for this page alone: Always allow beside it
        // keeps the answer for the site (PageQuestions' buttons).
        let always = gtk::Button::with_label("Always allow");
        always.add_css_class("question-quiet");
        always.set_visible(false);
        let deny = gtk::Button::with_label("Don't allow");
        deny.add_css_class("question-quiet");
        ask_bar.append(&ask_text);
        ask_bar.append(&allow);
        ask_bar.append(&always);
        ask_bar.append(&deny);
        ask_bar.set_visible(false);

        let q = Rc::new(Questions {
            ask_bar,
            ask_text,
            allow: allow.clone(),
            always: always.clone(),
            waiting: std::cell::RefCell::new(None),
            bar,
            text,
            keep: keep.clone(),
            never: never.clone(),
            accounts,
            list,
            browser: browser.clone(),
        });
        let w = Rc::downgrade(&q);
        allow.connect_clicked(move |_| {
            if let Some(q) = w.upgrade() {
                // Allow once for where you are: the answer is not kept.
                let once = q.waiting.borrow().as_ref().is_some_and(|a| a.once);
                q.answer_keeping(true, !once);
            }
        });
        let w = Rc::downgrade(&q);
        always.connect_clicked(move |_| {
            if let Some(q) = w.upgrade() {
                q.answer_keeping(true, true);
            }
        });
        let w = Rc::downgrade(&q);
        deny.connect_clicked(move |_| {
            if let Some(q) = w.upgrade() {
                q.answer(false);
            }
        });
        let b = browser.clone();
        let w = Rc::downgrade(&q);
        keep.connect_clicked(move |_| {
            if let Some(t) = b.active()
                && let Some(o) = t.credentials.borrow_mut().take()
            {
                let l = o.login;
                let kept = crate::vault::save(
                    &l.host,
                    &l.user,
                    &l.password,
                    Some(crate::vault::now_1970()),
                    l.clear,
                );
                // What happened, said over the page: the keyring can refuse,
                // and a password kept in silence is one nobody trusts
                // (Browser.keepOffer).
                if kept {
                    // The Passwords panel, if one is open, shows it at once.
                    crate::passwords_panel::relist();
                    b.announce(&if o.changed {
                        format!("Password updated for {}", l.host)
                    } else {
                        format!("Password saved for {}", l.host)
                    });
                } else {
                    b.announce("The keyring refused it");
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
            if let Some(t) = b.active()
                && let Some(o) = t.credentials.borrow_mut().take()
            {
                crate::vault::set_never(&o.login.host);
                b.announce(&format!("Never for {}", o.login.host));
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
                Event::Tab(id, Change::Field) if b.active().is_some_and(|a| &a.id == id) => {
                    q.offer_accounts()
                }
                _ => {}
            }
        });
        q
    }

    /// A site asks to use something: a choice made before answers at once,
    /// else the question goes up over the page.
    pub fn permission(
        &self,
        request: &webkit6::PermissionRequest,
        page: Option<String>,
        shy: bool,
    ) -> bool {
        use crate::capture_choices::{self as cc, Kind};
        let origin = page.as_deref().map(cc::origin).unwrap_or_default();
        let host = url::Url::parse(&origin)
            .ok()
            .and_then(|u| u.host_str().map(String::from))
            .unwrap_or_else(|| "This page".into());
        let (kind, screen) = if let Some(m) =
            request.downcast_ref::<webkit6::UserMediaPermissionRequest>()
        {
            let display = unsafe {
                use gtk::glib::translate::ToGlibPtr;
                webkit6::ffi::webkit_user_media_permission_is_for_display_device(m.to_glib_none().0)
                    != 0
            };
            if display {
                (None, true)
            } else {
                let (a, v) = (m.is_for_audio_device(), m.is_for_video_device());
                (
                    Some(if a && v {
                        Kind::CameraAndMicrophone
                    } else if v {
                        Kind::Camera
                    } else {
                        Kind::Microphone
                    }),
                    false,
                )
            }
        } else if request.is::<webkit6::GeolocationPermissionRequest>() {
            (Some(Kind::Location), false)
        } else if request.is::<webkit6::NotificationPermissionRequest>() {
            if !crate::prefs::with(|p| p.site_notifications()) {
                request.deny();
                return true;
            }
            (Some(Kind::Notifications), false)
        } else if let Some(cookies) =
            request.downcast_ref::<webkit6::WebsiteDataAccessPermissionRequest>()
        {
            // A framed site asking for its own cookies on the page it is in
            // (Browser.askedForStorageAccess): asked for, never kept, and
            // refused outright when either site is missing or they are the
            // same site, which has its cookies already.
            let framed = cookies.requesting_domain().unwrap_or_default().to_string();
            let under = cookies.current_domain().unwrap_or_default().to_string();
            if framed.is_empty() || under.is_empty() || framed == under {
                request.deny();
                return true;
            }
            if let Some(old) = self.waiting.borrow_mut().take() {
                old.request.deny();
            }
            self.ask_text
                .set_text(&cc::cookies_question(&framed, &under));
            self.show(Ask {
                request: request.clone(),
                kind: None,
                origin: String::new(),
                shy,
                once: true,
                keeps: false,
                shown: std::time::Instant::now(),
                tab: self.browser.active().map(|t| t.id.clone()),
            });
            return true;
        } else {
            request.deny();
            return true;
        };
        if let (Some(k), false) = (kind, shy)
            && let Some(d) = cc::decision(k, &origin)
        {
            if d {
                request.allow()
            } else {
                request.deny()
            }
            return true;
        }
        if let Some(old) = self.waiting.borrow_mut().take() {
            old.request.deny();
        }
        self.ask_text.set_text(&cc::question(
            &host,
            kind.map(|k| k.wants()).unwrap_or("screen"),
            screen,
        ));
        self.show(Ask {
            request: request.clone(),
            kind,
            origin,
            shy,
            // Where you are is answered for this page alone unless Always
            // allow is pressed; the rest is kept as it is answered.
            once: kind == Some(Kind::Location),
            keeps: !shy,
            shown: std::time::Instant::now(),
            tab: self.browser.active().map(|t| t.id.clone()),
        });
        true
    }

    /// The card over the page, with the buttons this question needs.
    fn show(&self, ask: Ask) {
        self.allow
            .set_label(if ask.once { "Allow once" } else { "Allow" });
        self.always.set_visible(ask.once && ask.keeps);
        *self.waiting.borrow_mut() = Some(ask);
        self.ask_bar.set_visible(true);
    }

    fn answer(&self, yes: bool) {
        self.answer_keeping(yes, true);
    }

    /// An answer given, and whether the site keeps it: Allow once does not
    /// (Browser.answerCapture's `keep`).
    fn answer_keeping(&self, yes: bool, keep: bool) {
        // A page can time a click to land where Allow is about to be: the
        // card takes none in its first half second (CaptureAsk.shown).
        if self
            .waiting
            .borrow()
            .as_ref()
            .is_some_and(|a| a.shown.elapsed() < std::time::Duration::from_millis(500))
        {
            return;
        }
        self.ask_bar.set_visible(false);
        let Some(a) = self.waiting.borrow_mut().take() else {
            return;
        };
        if yes {
            a.request.allow()
        } else {
            a.request.deny()
        }
        if let (Some(k), false, true) = (a.kind, a.shy, keep) {
            crate::capture_choices::remember(k, &a.origin, yes);
        }
    }

    /// A page going away, or going elsewhere: its question is refused rather
    /// than left over another page, which would answer for a site that never
    /// asked (Browser.cancelDisplay / settleCapture).
    pub fn settle_capture(&self, tab: &str) {
        let mine = self
            .waiting
            .borrow()
            .as_ref()
            .is_some_and(|a| a.tab.as_deref() == Some(tab));
        if !mine {
            return;
        }
        self.ask_bar.set_visible(false);
        if let Some(a) = self.waiting.borrow_mut().take() {
            a.request.deny();
        }
    }

    fn ask(&self) {
        let offer = self
            .browser
            .active()
            .and_then(|t| t.credentials.borrow().clone());
        match offer {
            Some(o) => {
                self.text.set_text(&o.question());
                self.keep
                    .set_label(if o.changed { "Update" } else { "Save" });
                self.never.set_visible(!o.changed);
                self.bar.set_visible(true);
            }
            None => self.bar.set_visible(false),
        }
    }

    /// Under a sign-in box with the caret: this site's saved accounts, never
    /// filled on their own (Settings › Passwords › Fill in). Browser.hang
    /// keeps the list; AccountList draws it.
    fn offer_accounts(&self) {
        let Some(tab) = self.browser.active() else {
            return self.browser.drop_choice();
        };
        let (passwords, name, wide) = tab.field_says.get();
        let spot = *tab.field.borrow();
        self.browser.hang(&tab, spot, passwords, name, wide);
        self.list.draw();
    }
}
