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
}

pub struct Questions {
    pub ask_bar: gtk::Box,
    ask_text: gtk::Label,
    pub waiting: std::cell::RefCell<Option<Ask>>,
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

        let ask_bar = gtk::Box::new(gtk::Orientation::Horizontal, 12);
        ask_bar.add_css_class("question");
        ask_bar.set_halign(gtk::Align::Center);
        ask_bar.set_valign(gtk::Align::Start);
        ask_bar.set_margin_top(18);
        let ask_text = gtk::Label::new(None);
        ask_text.add_css_class("question-text");
        let allow = gtk::Button::with_label("Allow");
        allow.add_css_class("question-keep");
        let deny = gtk::Button::with_label("Don't allow");
        deny.add_css_class("question-quiet");
        ask_bar.append(&ask_text);
        ask_bar.append(&allow);
        ask_bar.append(&deny);
        ask_bar.set_visible(false);

        let q = Rc::new(Questions {
            ask_bar,
            ask_text,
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
                q.answer(true);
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
            if let Some(t) = b.active() {
                if let Some(o) = t.credentials.borrow_mut().take() {
                    let l = o.login;
                    crate::vault::save(
                        &l.host,
                        &l.user,
                        &l.password,
                        Some(crate::vault::now_1970()),
                        l.clear,
                    );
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
        } else {
            request.deny();
            return true;
        };
        if let (Some(k), false) = (kind, shy) {
            if let Some(d) = cc::decision(k, &origin) {
                if d {
                    request.allow()
                } else {
                    request.deny()
                }
                return true;
            }
        }
        if let Some(old) = self.waiting.borrow_mut().take() {
            old.request.deny();
        }
        self.ask_text.set_text(&cc::question(
            &host,
            kind.map(|k| k.wants()).unwrap_or("screen"),
            screen,
        ));
        *self.waiting.borrow_mut() = Some(Ask {
            request: request.clone(),
            kind,
            origin,
            shy,
        });
        self.ask_bar.set_visible(true);
        true
    }

    fn answer(&self, yes: bool) {
        self.ask_bar.set_visible(false);
        let Some(a) = self.waiting.borrow_mut().take() else {
            return;
        };
        if yes {
            a.request.allow()
        } else {
            a.request.deny()
        }
        if let (Some(k), false) = (a.kind, a.shy) {
            crate::capture_choices::remember(k, &a.origin, yes);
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
    /// filled on their own (Settings › Passwords › Fill in).
    fn offer_accounts(&self) {
        while let Some(r) = self.list.first_child() {
            self.list.remove(&r);
        }
        let Some(tab) = self.browser.active() else {
            return self.accounts.set_visible(false);
        };
        let (Some(rect), Some(host)) = (*tab.field.borrow(), tab.page_host()) else {
            return self.accounts.set_visible(false);
        };
        if !crate::prefs::with(|p| p.fills_passwords()) {
            return self.accounts.set_visible(false);
        }
        let kept = crate::vault::kept_matching(&host, true);
        if kept.is_empty() {
            return self.accounts.set_visible(false);
        }
        let zoom = tab.built().map(|v| v.zoom_level()).unwrap_or(1.0);
        let gap = if crate::prefs::with(|p| p.cards() && p.sidebar()) {
            crate::design::metrics::CARD_GAP
        } else {
            0.0
        };
        self.accounts
            .set_margin_start(((rect.0 * zoom) as i32).max(0));
        self.accounts
            .set_margin_top(((rect.1 + rect.3) * zoom + gap + 4.0) as i32);
        for k in kept.into_iter().take(6) {
            let row = gtk::ListBoxRow::new();
            row.add_css_class("offer");
            let b = gtk::Box::new(gtk::Orientation::Vertical, 0);
            let who = gtk::Label::new(Some(if k.user.is_empty() {
                "(no user name)"
            } else {
                &k.user
            }));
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
