//! Port of PinPreview.swift: a glance at a pin (idea 1205): rest the pointer
//! on a pinned Gmail, Calendar or any other pin in the column and, after a
//! moment, a small card beside it shows a picture of its page, its title
//! and, for a mailbox, how many are unread — the way Chrome's tab hover
//! cards and Arc's previews do, without going to it. Moving along the pins
//! while one is up shows the next at once.
//!
//! Only what is already there is shown: a page that is loaded is pictured
//! as it is, one asleep by the picture kept for its waking, and one never
//! opened since launch by its name alone. Nothing is loaded or woken to be
//! shown.
//!
//! The card is drawn only, and it goes as the pointer leaves the pin, at a
//! click, or as Search goes to the back. Settings › Spaces › Pins › Preview
//! pins on hover; on unless turned off.
//!
//! Linux: upstream's borderless child NSPanel is a GTK popover that never
//! takes focus or hides itself, beside the square.

use crate::browser::BrowserRef;
use crate::tab::TabRef;
use gtk::glib;
use gtk::prelude::*;
use std::cell::RefCell;
use std::rc::{Rc, Weak};

/// What a page's title says is waiting, beyond the "(3) …" at its front
/// that Unread reads: a mailbox's own way of saying it, "Inbox (3) – … –
/// Gmail".
pub mod glance {
    /// Webmail that says its unread count inside its title.
    pub const MAIL_HOSTS: [&str; 9] = [
        "mail.google.com",
        "outlook.live.com",
        "outlook.office.com",
        "outlook.office365.com",
        "mail.proton.me",
        "app.fastmail.com",
        "mail.yahoo.com",
        "mail.zoho.com",
        "app.hey.com",
    ];

    /// The unread count, as the pin's badge shows one: "3", "99+"; None for
    /// none.
    pub fn unread(title: &str, host: Option<&str>) -> Option<String> {
        if let Some(front) = crate::unread_badge::count(title) {
            return Some(front);
        }
        let host = host?.to_lowercase();
        if !MAIL_HOSTS.contains(&host.as_str()) {
            return None;
        }
        // The mailbox's own part, before the account and the site's name.
        let first = title.split(" - ").next().unwrap_or(title);
        let part = first.split(" – ").next().unwrap_or(first);
        let open = part.find('(')?;
        let close = open + part[open..].find(')')?;
        let inside: String = part[open + 1..close]
            .chars()
            .filter(|c| !matches!(c, ',' | '.' | '\u{202F}' | ' '))
            .collect();
        crate::unread_badge::count(&format!("({inside})"))
    }
}

/// How long the pointer rests before the first card; the next pin's while
/// one is up.
pub const FIRST_DELAY: u64 = 600;
pub const NEXT_DELAY: u64 = 80;
/// PinPreviewCard.width.
pub const WIDTH: i32 = 260;

#[derive(Default)]
struct State {
    panel: Option<gtk::Popover>,
    shown_tab: Option<String>,
    waiting: Option<glib::SourceId>,
    leaving: Option<glib::SourceId>,
    /// The pin a picture is on its way for.
    asked: Option<String>,
    /// The window's watchers while a card is up: (window, controllers, notify).
    watching: Option<(
        gtk::Window,
        Vec<gtk::EventController>,
        glib::SignalHandlerId,
    )>,
}

thread_local! {
    static STATE: RefCell<State> = RefCell::new(State::default());
}

pub fn is_shown() -> bool {
    STATE.with(|s| s.borrow().panel.is_some())
}

/// The pointer onto a pin's square (`on`) or off it.
pub fn hover(on: bool, tab: &TabRef, square: &gtk::Widget, browser: &BrowserRef) {
    if let Some(w) = STATE.with(|s| s.borrow_mut().waiting.take()) {
        w.remove();
    }
    if !on {
        // A moment's grace, for the pointer going from one pin to the next:
        // the card is taken by the next one, not put away first.
        let away = glib::timeout_add_local_once(std::time::Duration::from_millis(120), || {
            STATE.with(|s| s.borrow_mut().leaving = None);
            hide();
        });
        if let Some(old) = STATE.with(|s| s.borrow_mut().leaving.replace(away)) {
            old.remove();
        }
        return;
    }
    if !crate::prefs::with(|p| p.pin_previews()) {
        return;
    }
    if let Some(l) = STATE.with(|s| s.borrow_mut().leaving.take()) {
        l.remove();
    }
    let delay = if is_shown() { NEXT_DELAY } else { FIRST_DELAY };
    let (tab, square, browser): (
        Weak<crate::tab::Tab>,
        glib::WeakRef<gtk::Widget>,
        Weak<crate::browser::Browser>,
    ) = (
        Rc::downgrade(tab),
        square.downgrade(),
        Rc::downgrade(browser),
    );
    let work = glib::timeout_add_local_once(std::time::Duration::from_millis(delay), move || {
        STATE.with(|s| s.borrow_mut().waiting = None);
        if let (Some(tab), Some(square), Some(browser)) =
            (tab.upgrade(), square.upgrade(), browser.upgrade())
        {
            show(&tab, &square, &browser);
        }
    });
    STATE.with(|s| s.borrow_mut().waiting = Some(work));
}

/// Why a card for `tab` would not be shown now, None when it would.
pub fn refusal(
    tab: &TabRef,
    square: Option<&gtk::Widget>,
    browser: &BrowserRef,
) -> Option<&'static str> {
    if !crate::prefs::with(|p| p.pin_previews()) {
        return Some("off");
    }
    if tab.pin.borrow().is_none() {
        return Some("not a pin");
    }
    if browser.active().is_some_and(|a| a.id == tab.id) {
        return Some("the pin in front");
    }
    if browser.editing_tab().as_deref() == Some(tab.id.as_str()) {
        return Some("being renamed");
    }
    let Some(square) = square else {
        return Some("no square");
    };
    if !square.is_mapped() {
        return Some("no square");
    }
    let Some(window) = square.root().and_downcast::<gtk::Window>() else {
        return Some("window not in front");
    };
    if !window.is_visible() || !window.is_active() {
        return Some("window not in front");
    }
    // A button down: the square is being pressed or carried.
    let held = WidgetExt::display(&window)
        .default_seat()
        .and_then(|s| s.pointer())
        .and_then(|p| window.surface().map(|w| w.device_position(&p)))
        .and_then(|p| p)
        .is_some_and(|(_, _, mask)| {
            mask.intersects(
                gtk::gdk::ModifierType::BUTTON1_MASK
                    | gtk::gdk::ModifierType::BUTTON2_MASK
                    | gtk::gdk::ModifierType::BUTTON3_MASK,
            )
        });
    if held {
        return Some("a button is down");
    }
    None
}

fn show(tab: &TabRef, square: &gtk::Widget, browser: &BrowserRef) {
    if refusal(tab, Some(square), browser).is_some() {
        return;
    }
    let shown = STATE.with(|s| {
        let s = s.borrow();
        s.panel.is_some() && s.shown_tab.as_deref() == Some(tab.id.as_str())
    });
    if shown {
        return;
    }
    // The picture first, so the card comes in at its size: the one kept
    // for a sleeping page, or the page as it is. A private tab's page is
    // never pictured outside it.
    STATE.with(|s| s.borrow_mut().asked = Some(tab.id.clone()));
    if tab.shy {
        present(tab, square, None, browser);
        return;
    }
    if let Some(view) = tab.built() {
        let (t, sq, b) = (
            Rc::downgrade(tab),
            square.downgrade(),
            Rc::downgrade(browser),
        );
        webkit6::prelude::WebViewExt::snapshot(
            &view,
            webkit6::SnapshotRegion::Visible,
            webkit6::SnapshotOptions::NONE,
            gtk::gio::Cancellable::NONE,
            move |r| {
                let (Some(t), Some(sq), Some(b)) = (t.upgrade(), sq.upgrade(), b.upgrade()) else {
                    return;
                };
                if STATE.with(|s| s.borrow().asked.as_deref() != Some(t.id.as_str())) {
                    return;
                }
                present(&t, &sq, r.ok(), &b);
            },
        );
        return;
    }
    // Asleep: the picture kept for its waking, if one was.
    let kept = browser
        .switcher
        .borrow()
        .preview(&tab.id, tab.address().as_deref());
    present(tab, square, kept, browser);
}

fn present(
    tab: &TabRef,
    square: &gtk::Widget,
    picture: Option<gtk::gdk::Texture>,
    browser: &BrowserRef,
) {
    // Still on it, and still nothing in the way.
    if refusal(tab, Some(square), browser).is_some() {
        return;
    }
    hide();
    let card = card(tab, glance_of(tab).as_deref(), picture.as_ref());
    let panel = gtk::Popover::new();
    panel.add_css_class("pin-preview");
    panel.set_has_arrow(false);
    panel.set_autohide(false);
    panel.set_can_focus(false);
    panel.set_can_target(false);
    // Beside the square, on the page's side of it, its top in line with
    // the square's.
    let window = square.root().and_downcast::<gtk::Window>();
    let page_on_right = window
        .as_ref()
        .and_then(|w| square.compute_point(w, &gtk::graphene::Point::new(0.0, 0.0)))
        .zip(window.as_ref())
        .is_none_or(|(p, w)| (p.x() as i32) < w.width() / 2);
    panel.set_position(if page_on_right {
        gtk::PositionType::Right
    } else {
        gtk::PositionType::Left
    });
    panel.set_offset(0, 10);
    panel.set_child(Some(&card));
    panel.set_parent(square);
    panel.set_opacity(0.0);
    panel.popup();
    crate::motion_run::run(
        &panel,
        "opacity",
        crate::design::motion::fade_curve(0.12),
        0.0,
        1.0,
        |panel, value| panel.set_opacity(value),
    );
    STATE.with(|s| {
        let mut s = s.borrow_mut();
        s.panel = Some(panel);
        s.shown_tab = Some(tab.id.clone());
    });
    // Away at any click or key, and as Search goes to the back.
    let Some(window) = window else { return };
    let click = gtk::GestureClick::new();
    click.set_button(0);
    click.set_propagation_phase(gtk::PropagationPhase::Capture);
    click.connect_pressed(|_, _, _, _| {
        glib::idle_add_local_once(hide);
    });
    let keys = gtk::EventControllerKey::new();
    keys.set_propagation_phase(gtk::PropagationPhase::Capture);
    keys.connect_key_pressed(|_, _, _, _| {
        glib::idle_add_local_once(hide);
        glib::Propagation::Proceed
    });
    let scroll = gtk::EventControllerScroll::new(gtk::EventControllerScrollFlags::BOTH_AXES);
    scroll.set_propagation_phase(gtk::PropagationPhase::Capture);
    scroll.connect_scroll(|_, _, _| {
        glib::idle_add_local_once(hide);
        glib::Propagation::Proceed
    });
    let controllers: Vec<gtk::EventController> =
        vec![click.upcast(), keys.upcast(), scroll.upcast()];
    for c in &controllers {
        window.add_controller(c.clone());
    }
    let resign = window.connect_is_active_notify(|w| {
        if !w.is_active() {
            glib::idle_add_local_once(hide);
        }
    });
    STATE.with(|s| s.borrow_mut().watching = Some((window, controllers, resign)));
}

pub fn hide() {
    let (panel, watching, waiting) = STATE.with(|s| {
        let mut s = s.borrow_mut();
        s.asked = None;
        s.shown_tab = None;
        (s.panel.take(), s.watching.take(), s.waiting.take())
    });
    if let Some(w) = waiting {
        w.remove();
    }
    if let Some((window, controllers, resign)) = watching {
        for c in controllers {
            window.remove_controller(&c);
        }
        window.disconnect(resign);
    }
    if let Some(panel) = panel {
        panel.popdown();
        panel.unparent();
    }
}

/// What the pin's page says is waiting, awake: asleep, the title it last
/// had may be long out of date (as Tab.unread).
pub fn glance_of(tab: &TabRef) -> Option<String> {
    if tab.asleep() {
        return None;
    }
    let host = tab
        .page_address()
        .and_then(|a| url::Url::parse(&a).ok())
        .and_then(|u| u.host_str().map(str::to_string));
    glance::unread(&tab.title(), host.as_deref())
}

/// SiteCard.site: the host without its www., "File" for a file.
fn site(url: &str) -> String {
    let host = url::Url::parse(url)
        .ok()
        .and_then(|u| u.host_str().map(str::to_string));
    if let Some(host) = host.filter(|h| !h.is_empty()) {
        return host.strip_prefix("www.").unwrap_or(&host).to_string();
    }
    if url.starts_with("file:") {
        return "File".into();
    }
    url.split(':').next().unwrap_or(url).to_string()
}

/// PinPreviewCard: the page's picture when there is one, then its title,
/// and what is waiting.
fn card(tab: &TabRef, unread: Option<&str>, picture: Option<&gtk::gdk::Texture>) -> gtk::Widget {
    let b = gtk::Box::new(gtk::Orientation::Vertical, 0);
    b.add_css_class("pin-preview-card");
    b.set_size_request(WIDTH, -1);
    b.set_overflow(gtk::Overflow::Hidden);
    if let Some(picture) = picture {
        let p = gtk::Picture::for_paintable(picture);
        p.set_content_fit(gtk::ContentFit::Cover);
        p.set_size_request(WIDTH, (WIDTH as f64 * 0.62) as i32);
        p.set_valign(gtk::Align::Start);
        b.append(&p);
    }
    let text = gtk::Box::new(gtk::Orientation::Vertical, 3);
    text.add_css_class("pin-preview-text");
    let title = tab.title();
    let name = gtk::Label::new(Some(
        if title.is_empty() { tab.label() } else { title }.as_str(),
    ));
    name.add_css_class("pin-preview-title");
    name.set_wrap(true);
    name.set_lines(2);
    name.set_ellipsize(gtk::pango::EllipsizeMode::End);
    name.set_xalign(0.0);
    name.set_max_width_chars(1);
    name.set_hexpand(true);
    text.append(&name);
    let line = gtk::Box::new(gtk::Orientation::Horizontal, 6);
    line.add_css_class("pin-preview-line");
    if let Some(host) = tab.page_address().map(|a| site(&a)) {
        let l = gtk::Label::new(Some(&host));
        l.set_ellipsize(gtk::pango::EllipsizeMode::End);
        line.append(&l);
    }
    if let Some(unread) = unread {
        line.append(&gtk::Label::new(Some("·")));
        let u = gtk::Label::new(Some(&format!("{unread} unread")));
        u.add_css_class("ink");
        line.append(&u);
    } else if tab.asleep() {
        line.append(&gtk::Label::new(Some("·")));
        line.append(&gtk::Label::new(Some("Asleep")));
    }
    text.append(&line);
    b.append(&text);
    b.upcast()
}

#[cfg(test)]
mod tests {
    use super::glance::unread;

    #[test]
    fn unread_from_titles() {
        assert_eq!(
            unread(
                "Inbox (3) - someone@example.com - Gmail",
                Some("mail.google.com")
            )
            .as_deref(),
            Some("3")
        );
        assert_eq!(
            unread(
                "Boîte de réception (1 204) - someone@example.com - Gmail",
                Some("mail.google.com")
            )
            .as_deref(),
            Some("99+")
        );
        assert_eq!(
            unread(
                "Inbox (1,204) - someone@example.com - Gmail",
                Some("mail.google.com")
            )
            .as_deref(),
            Some("99+")
        );
        assert_eq!(
            unread(
                "Inbox - someone@example.com - Gmail",
                Some("mail.google.com")
            ),
            None
        );
        // The front count, anywhere: WhatsApp, Outlook.
        assert_eq!(
            unread("(12) WhatsApp", Some("web.whatsapp.com")).as_deref(),
            Some("12")
        );
        assert_eq!(
            unread("(2) Mail - Someone - Outlook", Some("outlook.office.com")).as_deref(),
            Some("2")
        );
        // Not a mailbox: a number in brackets is as likely a year.
        assert_eq!(unread("Dune (2021) - IMDb", Some("www.imdb.com")), None);
        assert_eq!(unread("Notes (3) - Docs", Some("docs.google.com")), None);
        // A mailbox's own subject line further along isn't its count.
        assert_eq!(
            unread("Inbox - Meeting (2) - Gmail", Some("mail.google.com")),
            None
        );
    }

    #[test]
    fn on_by_default() {
        assert_eq!(
            crate::prefs::Preferences::bool_default("pins.preview"),
            Some(true)
        );
        assert!(
            crate::settings::INDEX.contains("\"id\": \"pins.preview\"")
                || crate::settings::INDEX.contains("\"id\":\"pins.preview\""),
            "Settings has the row"
        );
    }
}
