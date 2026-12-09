//! Port of SiteCard.swift: the site card, what a click on the tab you are
//! on shows under its address — whether the connection is private, and the
//! few things that belong to the page (copy its address, print it, its zoom,
//! whether the blocker works there, whether it may play sound by itself,
//! whether its videos float out, whether Search darkens it, what the site is
//! allowed to use). Right-click › Site Information… opens the same.
//!
//! What differs from upstream, and why:
//!
//!  - **It is a GtkPopover, not a panel of its own.** Upstream builds a
//!    borderless `NSPanel`, places it on the screen under the field with the
//!    caret, follows that field with a timer as the row moves, and watches
//!    for clicks outside it and for the app losing focus. A popover is all
//!    of that already: GTK hangs it off the widget it is given, moves it
//!    with that widget, and takes it down on a click outside or a key. So
//!    `SiteCardPanel`'s placement, `keepUnder`, `follower`, the click
//!    monitor, the resign watcher, `FirstClick`, `Spot` and the rounded
//!    mask have no counterpart here, and `geometry` (which exists for
//!    upstream's bench) goes with them.
//!  - **A pin's square needs no map of its own.** `SiteCardPanel.squares`
//!    exists because SwiftUI gives upstream no view to hang a panel from;
//!    here the square *is* a widget, so Site Information… hangs the popover
//!    straight off it.
//!  - **Show Certificate… draws the certificate itself.** macOS has
//!    `SFCertificatePanel`; Linux has no system certificate sheet, so the
//!    card shows what the certificate says — who it is for, who issued it,
//!    when it stops being valid, and whether this computer trusts it.
//!  - **"Parts of this page are not secure"** is WebKitGTK's
//!    `insecure-content-detected`, kept on the tab, where upstream reads
//!    `hasOnlySecureContent` off the view.

use crate::browser::{Browser, BrowserRef};
use crate::capture_choices::{self as cc, Kind};
use crate::tab::TabRef;
use gtk::prelude::*;
use std::rc::Rc;
use webkit6::prelude::*;

/// The host as a person says it, without the www. A page with no host — a
/// file, about:blank — is named by what it is.
pub fn site(url: &str) -> String {
    let Ok(u) = url::Url::parse(url) else {
        return url.to_string();
    };
    if let Some(host) = u.host_str().filter(|h| !h.is_empty()) {
        return host
            .strip_prefix("www.")
            .map(String::from)
            .unwrap_or_else(|| host.to_string());
    }
    if u.scheme() == "file" {
        return "File".to_string();
    }
    if u.scheme().is_empty() {
        url.to_string()
    } else {
        u.scheme().to_string()
    }
}

/// What there is to say about the connection, from a page's own address and
/// what WebKitGTK knows of how it came.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Safety {
    pub title: &'static str,
    pub detail: &'static str,
    /// For the line's colour: private, or not.
    pub safe: bool,
}

/// Asked when the card opens: a page that pulls in something over plain
/// http after that is not worth a card that changes under you.
///
/// `trusted` is whether this computer trusts the certificate the page came
/// with — only one it refused and you let through anyway gets this far
/// untrusted. `mixed` is whether the page fetched anything over plain http.
pub fn safety(scheme: &str, trusted: bool, mixed: bool) -> Option<Safety> {
    match scheme {
        "https" if !trusted => Some(Safety {
            title: "Connection is not secure",
            detail: "This site's certificate isn't trusted by this computer. Someone could be reading what you send.",
            safe: false,
        }),
        "https" if mixed => Some(Safety {
            title: "Parts of this page are not secure",
            detail: "The page came privately, but some of what it shows was fetched over plain http, where anyone on the network could read or change it.",
            safe: false,
        }),
        "https" => Some(Safety {
            title: "Connection is secure",
            detail: "Your information (for example, passwords or credit card numbers) is private when it is sent to this site.",
            safe: true,
        }),
        "http" => Some(Safety {
            title: "Connection is not secure",
            detail: "Don't enter passwords or credit card numbers here: anything sent to this site can be read on the way.",
            safe: false,
        }),
        _ => None,
    }
}

/// The site the blocker line is about, when the card has that line: with the
/// blocker on and nothing wrong with it, and not in a private tab, which
/// remembers nothing.
pub fn blocker_host(tab: &TabRef) -> Option<String> {
    if tab.shy || !crate::shield::enabled() || crate::shield::trouble().is_some() {
        return None;
    }
    web_host(tab.page_address().as_deref())
}

/// The host of a page that is a website, for the lines kept per site.
pub fn web_host(url: Option<&str>) -> Option<String> {
    let u = url::Url::parse(url?).ok()?;
    if !matches!(u.scheme(), "http" | "https") {
        return None;
    }
    u.host_str().map(|h| h.to_string())
}

/// Whether a tab's menu offers Site Information…: a tab with a page, a
/// pin's too (idea 1081), whose blocker and the rest were out of reach.
pub fn offers_site_information(tab: &TabRef) -> bool {
    !tab.is_blank() && tab.address().is_some()
}

/// Which page of the card is showing.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Page {
    Front,
    Permissions,
    Security,
}

/// The card, hung off `under`. Upstream hangs it under the address being
/// edited, under the address bar's own button, or under a pin's square; all
/// three are a widget here, so all three come through this.
pub fn show(browser: &BrowserRef, tab: &TabRef, under: &impl IsA<gtk::Widget>) {
    show_at(browser, tab, under, None);
}

/// The same, pointing at one place in `under` rather than at the whole of
/// it: for a card hung off something as big as the window.
pub fn show_at(
    browser: &BrowserRef,
    tab: &TabRef,
    under: &impl IsA<gtk::Widget>,
    at: Option<gtk::gdk::Rectangle>,
) {
    let card = gtk::Popover::new();
    card.add_css_class("popup-menu");
    card.add_css_class("site-card");
    card.set_parent(under);
    card.set_autohide(true);
    // Under the address, as upstream places it; GTK puts it over instead
    // when there is no room below.
    card.set_position(gtk::PositionType::Bottom);
    if let Some(at) = at {
        card.set_pointing_to(Some(&at));
    }
    draw(&card, browser, tab, Page::Front);
    card.popup();
}

fn draw(card: &gtk::Popover, browser: &BrowserRef, tab: &TabRef, page: Page) {
    let child = match page {
        Page::Front => front(card, browser, tab),
        Page::Permissions => permissions(card, browser, tab),
        Page::Security => security(card, browser, tab),
    };
    card.set_child(Some(&child));
}

/// Draw it again, on the page asked for: a step in, or Back. The new page
/// fades in on quick (SiteCard's `.transition(.opacity)` with
/// `.animation(Motion.quick, value: deeper)`).
fn turn(card: &gtk::Popover, browser: &BrowserRef, tab: &TabRef, page: Page) {
    draw(card, browser, tab, page);
    if let Some(child) = card.child() {
        child.set_opacity(0.0);
        crate::motion_run::quick_opacity(&child, 1.0);
    }
}

/// The site's name over the lines, as a menu's section header is drawn.
fn header(title: &str) -> gtk::Widget {
    let label = gtk::Label::new(Some(title));
    label.add_css_class("popup-menu-heading");
    label.set_xalign(0.0);
    label.set_ellipsize(gtk::pango::EllipsizeMode::Middle);
    label.upcast()
}

/// One line, as a menu item draws it: its title, a key at the end, and the
/// submenu's chevron for a line that opens more.
fn row(title: &str, keys: &str, submenu: bool) -> gtk::Box {
    let item = gtk::Box::new(gtk::Orientation::Horizontal, 8);
    item.add_css_class("popup-menu-item");
    let label = gtk::Label::new(Some(title));
    label.set_xalign(0.0);
    label.set_hexpand(true);
    item.append(&label);
    if !keys.is_empty() {
        let k = gtk::Label::new(Some(keys));
        k.add_css_class("muted");
        item.append(&k);
    }
    if submenu {
        let chevron = gtk::Image::from_icon_name("go-next-symbolic");
        chevron.set_pixel_size(10);
        item.append(&chevron);
    }
    item
}

/// A line that does something, and takes the card down first: a print sheet
/// coming up under a popover still on its way out lands behind it.
fn acts(item: &gtk::Box, card: &gtk::Popover, act: impl Fn() + 'static) {
    let click = gtk::GestureClick::new();
    let card = card.clone();
    click.connect_released(move |_, _, _, _| {
        card.popdown();
        act();
    });
    item.add_controller(click);
}

/// A line with a switch at its end, as the sound's and the blocker's are.
fn switch_row(title: &str, keys: &str, on: bool, flip: impl Fn(bool) + 'static) -> gtk::Box {
    let item = row(title, keys, false);
    let switch = gtk::Switch::new();
    switch.set_active(on);
    switch.set_valign(gtk::Align::Center);
    switch.update_property(&[gtk::accessible::Property::Label(title)]);
    switch.connect_state_set(move |_, now| {
        flip(now);
        gtk::glib::Propagation::Proceed
    });
    item.append(&switch);
    item
}

/// The key a command answers to now: Settings › Shortcuts can move it.
fn key_of(id: &str) -> String {
    crate::shortcuts_page::key_label(id)
}

/// A note under the lines, in the smaller letters a menu's note uses.
fn note(text: &str) -> gtk::Widget {
    let label = gtk::Label::new(Some(text));
    label.add_css_class("muted");
    label.set_xalign(0.0);
    label.set_wrap(true);
    label.set_max_width_chars(34);
    label.set_margin_start(16);
    label.set_margin_end(16);
    label.set_margin_top(4);
    label.set_margin_bottom(6);
    label.upcast()
}

fn rule() -> gtk::Widget {
    gtk::Separator::new(gtk::Orientation::Horizontal).upcast()
}

fn front(card: &gtk::Popover, browser: &BrowserRef, tab: &TabRef) -> gtk::Widget {
    let root = gtk::Box::new(gtk::Orientation::Vertical, 0);
    root.set_size_request(260, -1);
    let address = tab.page_address();
    if let Some(url) = address.as_deref() {
        root.append(&header(&site(url)));
    }
    let list = gtk::Box::new(gtk::Orientation::Vertical, 1);
    list.add_css_class("popup-menu-list");

    // The connection, a step in to what it means and the certificate behind
    // it.
    if let Some(safety) = safety_of(tab) {
        let item = row(safety.title, "", true);
        item.add_css_class(if safety.safe {
            "site-card-safe"
        } else {
            "site-card-unsafe"
        });
        let (c, b, t) = (card.clone(), browser.clone(), tab.clone());
        let click = gtk::GestureClick::new();
        click.connect_released(move |_, _, _, _| turn(&c, &b, &t, Page::Security));
        item.add_controller(click);
        list.append(&item);
    }

    let item = row("Copy Address", &key_of("tabs.copyAddress"), false);
    let w = card.clone();
    acts(&item, card, move || {
        let _ = w.activate_action("win.copy-address", None);
    });
    list.append(&item);
    root.append(&list);
    root.append(&rule());

    let list = gtk::Box::new(gtk::Orientation::Vertical, 1);
    list.add_css_class("popup-menu-list");
    let item = row("Print…", &key_of("file.print"), false);
    let w = card.clone();
    acts(&item, card, move || {
        let _ = w.activate_action("win.print", None);
    });
    list.append(&item);

    // The page's size, remembered for the site, with the steps at its end.
    // The number puts it back to the size every site starts at.
    list.append(&zoom(card, tab));

    // The blocker, whose page reloads: it is decided for a page as it
    // starts (#861).
    if let Some(host) = blocker_host(tab) {
        let t = tab.clone();
        let item = switch_row(
            "Block Ads and Trackers",
            "",
            !crate::shield::is_paused(Some(&host)),
            move |on| {
                crate::shield::pause(&host, !on);
                t.reload();
            },
        );
        item.set_tooltip_text(Some("Turn off here if the site breaks; the page reloads"));
        list.append(&item);
    }

    if web_host(address.as_deref()).is_some() {
        let item = row("Site Permissions", "", true);
        let (c, b, t) = (card.clone(), browser.clone(), tab.clone());
        let click = gtk::GestureClick::new();
        click.connect_released(move |_, _, _, _| turn(&c, &b, &t, Page::Permissions));
        item.add_controller(click);
        list.append(&item);
    }

    // Whether the site may play sound by itself. WebKit takes it as a page
    // loads, so a page already open stays as it came, and the line says so
    // once flipped.
    if !tab.shy
        && !crate::web::waits_for_play()
        && let Some(host) = web_host(address.as_deref())
    {
        let was = crate::tab::autoplay::allowed(&host);
        let said = gtk::Label::new(Some("from the next page"));
        said.add_css_class("muted");
        said.set_visible(false);
        let item = {
            let said = said.clone();
            let host = host.clone();
            switch_row("Play Sound by Itself", "", was, move |on| {
                crate::tab::autoplay::set(on, &host);
                said.set_visible(on != was);
            })
        };
        // The note sits before the switch, which is the last thing in the
        // row, as upstream puts it.
        item.insert_child_after(&said, item.first_child().as_ref());
        list.append(&item);
    }

    // Whether the site's videos float out on their own. Only with one of
    // Settings › General's Float the video switches on, and not in a
    // private tab.
    if !tab.shy
        && crate::prefs::with(|p| p.floats_on_leave() || p.floats_away())
        && let Some(host) = web_host(address.as_deref())
    {
        list.append(&switch_row(
            "Don't Float Videos Here",
            "",
            crate::float::grounded::holds(&host),
            move |on| crate::float::grounded::set(on, &host),
        ));
    }

    // Whether Search darkens the site, a switch like the sound's. Only
    // while dark pages are on and doing something. It takes effect on the
    // page at once.
    if can_dusk(tab)
        && let Some(host) = web_host(address.as_deref())
    {
        let t = tab.clone();
        list.append(&switch_row(
            "Darken This Site",
            &key_of("view.dusk"),
            crate::dusk::wanted(Some(&host)),
            move |on| {
                crate::dusk::choose(on, &host);
                t.reload_veils();
                t.reload();
            },
        ));
    }

    // Developer Mode for the site: its bar over the page, at once.
    if crate::dev_mode::host(address.as_deref()).is_some() {
        let t = tab.clone();
        let item = switch_row(
            "Developer Mode",
            &key_of("view.developerMode"),
            crate::dev_mode::is_on_tab(tab),
            move |on| crate::dev_mode::set(on, t.page_address().as_deref(), t.shy),
        );
        item.set_tooltip_text(Some(
            "The page's whole address and quick tools: Web Inspector, reload ignoring cache, cache off",
        ));
        list.append(&item);
    }

    // Keep This Site Awake: only for a site that can be kept awake.
    if crate::prefs::with(|p| p.keeps_sites_awake_on())
        && let Some(host) = tab.page_host()
    {
        let item = switch_row(
            "Keep This Site Awake",
            "",
            crate::sleep::keeps_awake(tab),
            move |on| keep_awake(on, &host),
        );
        item.set_tooltip_text(Some(if tab.shy {
            "Only in this private tab, until it closes. Uses more memory."
        } else {
            "Prevents sleep and automatic closure, even when memory is low. You can still close the tab."
        }));
        list.append(&item);
    }
    root.append(&list);
    let _ = browser;
    root.upcast()
}

/// Settings › Tabs' list of sites kept awake, as upstream's
/// `Browser.keepAwake` writes it.
fn keep_awake(on: bool, host: &str) {
    let mut sites = crate::prefs::with(|p| p.awake_sites());
    if on {
        sites.insert(host.to_string());
    } else {
        sites.remove(host);
    }
    crate::prefs::with(|p| p.set_awake_sites(&sites));
}

/// Whether the darken line is there: dark pages on, not paused, and the
/// frame dark (upstream's `Browser.canDusk`).
pub fn can_dusk(tab: &TabRef) -> bool {
    !crate::dusk::paused()
        && crate::dusk::active()
        && crate::dusk::frame_is_dark()
        && web_host(tab.page_address().as_deref()).is_some()
}

/// The zoom line: the name, and the steps at its end.
fn zoom(card: &gtk::Popover, tab: &TabRef) -> gtk::Box {
    let item = row("Zoom", "", false);
    let out = gtk::Button::from_icon_name("list-remove-symbolic");
    let now = gtk::Button::with_label(&format!(
        "{}%",
        (tab.built().map(|v| v.zoom_level()).unwrap_or(1.0) * 100.0).round() as i64
    ));
    let into = gtk::Button::from_icon_name("list-add-symbolic");
    for (button, action, tip, id) in [
        (&out, "win.zoom-out", "Zoom Out", "view.zoomOut"),
        (&now, "win.zoom-reset", "Actual Size", "view.actualSize"),
        (&into, "win.zoom-in", "Zoom In", "view.zoomIn"),
    ] {
        button.add_css_class("flat");
        button.set_valign(gtk::Align::Center);
        let keys = key_of(id);
        button.set_tooltip_text(Some(&if keys.is_empty() {
            tip.to_string()
        } else {
            format!("{tip} ({keys})")
        }));
        let (w, action) = (card.clone(), action.to_string());
        button.connect_clicked(move |_| {
            let _ = w.activate_action(&action, None);
        });
        item.append(button);
    }
    item
}

/// One step in: what a site is allowed to use, each row Ask, Allow or
/// Refuse.
fn permissions(card: &gtk::Popover, browser: &BrowserRef, tab: &TabRef) -> gtk::Widget {
    let root = gtk::Box::new(gtk::Orientation::Vertical, 0);
    root.set_size_request(260, -1);
    let Some(url) = tab.page_address() else {
        return root.upcast();
    };
    let origin = cc::origin(&url);
    root.append(&header(&origin));
    if tab.shy {
        root.append(&note("Permissions aren't saved in a private tab."));
    } else {
        let list = gtk::Box::new(gtk::Orientation::Vertical, 1);
        list.add_css_class("popup-menu-list");
        let notifications_on = crate::prefs::with(|p| p.site_notifications());
        for kind in [
            Kind::Camera,
            Kind::Microphone,
            Kind::Location,
            Kind::Notifications,
        ] {
            let now = cc::choice(kind, &origin);
            let item = row(kind.title(), "", false);
            let picker = gtk::DropDown::from_strings(&["Ask", "Allow", "Refuse"]);
            picker.set_selected(match now {
                cc::Choice::Allow => 1,
                cc::Choice::Refuse => 2,
                // Saved two ways: nothing is picked out, and the note below
                // asks you to pick one.
                _ => 0,
            });
            picker.set_valign(gtk::Align::Center);
            picker.update_property(&[gtk::accessible::Property::Label(&format!(
                "{}: {}",
                kind.title(),
                now.title()
            ))]);
            picker.set_sensitive(kind != Kind::Notifications || notifications_on);
            let (origin2, c, b, t) = (origin.clone(), card.clone(), browser.clone(), tab.clone());
            picker.connect_selected_notify(move |p| {
                let answer = match p.selected() {
                    1 => Some(true),
                    2 => Some(false),
                    _ => None,
                };
                cc::set_site_permission(answer, kind, &origin2);
                turn(&c, &b, &t, Page::Permissions);
            });
            item.append(&picker);
            list.append(&item);
        }
        root.append(&list);
        if !notifications_on {
            root.append(&note("Notifications are off in Settings › Privacy."));
        }
        if [
            Kind::Camera,
            Kind::Microphone,
            Kind::Location,
            Kind::Notifications,
        ]
        .iter()
        .any(|k| cc::choice(*k, &origin) == cc::Choice::Different)
        {
            root.append(&note("Saved two ways for this site. Pick one to keep."));
        }
    }
    root.append(&rule());
    root.append(&back(card, browser, tab, Page::Front));
    root.upcast()
}

/// One step in: the connection, said in full, and the certificate behind it.
fn security(card: &gtk::Popover, browser: &BrowserRef, tab: &TabRef) -> gtk::Widget {
    let root = gtk::Box::new(gtk::Orientation::Vertical, 0);
    root.set_size_request(260, -1);
    if let Some(url) = tab.page_address() {
        root.append(&header(&site(&url)));
    }
    let Some(safety) = safety_of(tab) else {
        return root.upcast();
    };
    let title = gtk::Label::new(Some(safety.title));
    title.set_xalign(0.0);
    title.set_margin_start(16);
    title.set_margin_end(16);
    title.set_margin_top(4);
    root.append(&title);
    root.append(&note(safety.detail));
    root.append(&rule());
    let list = gtk::Box::new(gtk::Orientation::Vertical, 1);
    list.add_css_class("popup-menu-list");
    if let Some((certificate, errors)) = tab.built().and_then(|v| v.tls_info()) {
        let valid = errors.is_empty();
        let item = row(
            if valid {
                "Show Certificate…"
            } else {
                "Show Certificate (Not Valid)…"
            },
            "",
            false,
        );
        let window = card.root().and_downcast::<gtk::Window>();
        acts(&item, card, move || {
            show_certificate(&certificate, valid, window.as_ref());
        });
        list.append(&item);
    }
    root.append(&list);
    root.append(&back(card, browser, tab, Page::Front));
    root.upcast()
}

fn back(card: &gtk::Popover, browser: &BrowserRef, tab: &TabRef, to: Page) -> gtk::Widget {
    let list = gtk::Box::new(gtk::Orientation::Vertical, 1);
    list.add_css_class("popup-menu-list");
    let item = row("Back", "", false);
    let (c, b, t) = (card.clone(), browser.clone(), tab.clone());
    let click = gtk::GestureClick::new();
    click.connect_released(move |_, _, _, _| turn(&c, &b, &t, to));
    item.add_controller(click);
    list.append(&item);
    list.upcast()
}

/// What the certificate says, in place of macOS's own sheet: who it is for,
/// who issued it, when it stops being valid, and whether this computer
/// trusts it.
pub fn certificate_lines(
    subject: Option<&str>,
    issuer: Option<&str>,
    expires: Option<i64>,
    valid: bool,
) -> Vec<(String, String)> {
    let said = |text: Option<&str>| {
        text.filter(|t| !t.is_empty())
            .map(String::from)
            .unwrap_or_else(|| "Not said".to_string())
    };
    let when = expires
        .and_then(|e| gtk::glib::DateTime::from_unix_local(e).ok())
        .and_then(|d| d.format("%d %B %Y").ok())
        .map(|s| s.to_string())
        .unwrap_or_else(|| "Not said".to_string());
    vec![
        ("Issued to".to_string(), said(subject)),
        ("Issued by".to_string(), said(issuer)),
        ("Valid until".to_string(), when),
        (
            "This computer".to_string(),
            if valid {
                "Trusts this certificate".to_string()
            } else {
                "Does not trust this certificate".to_string()
            },
        ),
    ]
}

fn show_certificate(
    certificate: &gtk::gio::TlsCertificate,
    valid: bool,
    parent: Option<&gtk::Window>,
) {
    use gtk::gio::prelude::TlsCertificateExt;
    let w = gtk::Window::builder()
        .modal(parent.is_some())
        .title("Certificate")
        .resizable(false)
        .build();
    if let Some(parent) = parent {
        w.set_transient_for(Some(parent));
    }
    w.add_css_class("search");
    let column = gtk::Box::new(gtk::Orientation::Vertical, 8);
    column.set_margin_top(18);
    column.set_margin_bottom(18);
    column.set_margin_start(18);
    column.set_margin_end(18);
    let lines = certificate_lines(
        certificate.subject_name().as_deref(),
        certificate.issuer_name().as_deref(),
        certificate.not_valid_after().map(|d| d.to_unix()),
        valid,
    );
    for (name, value) in lines {
        let row = gtk::Box::new(gtk::Orientation::Horizontal, 12);
        let left = gtk::Label::new(Some(&name));
        left.add_css_class("muted");
        left.set_xalign(0.0);
        left.set_size_request(110, -1);
        let right = gtk::Label::new(Some(&value));
        right.set_xalign(0.0);
        right.set_wrap(true);
        right.set_max_width_chars(42);
        row.append(&left);
        row.append(&right);
        column.append(&row);
    }
    let ok = gtk::Button::with_label("OK");
    ok.add_css_class("plain-button");
    ok.set_halign(gtk::Align::End);
    let w1 = w.clone();
    ok.connect_clicked(move |_| w1.close());
    column.append(&ok);
    w.set_child(Some(&column));
    w.present();
}

/// The card's own reading of the connection, off the tab's page.
fn safety_of(tab: &TabRef) -> Option<Safety> {
    let url = tab.page_address()?;
    let scheme = url::Url::parse(&url).ok()?.scheme().to_string();
    let trusted = tab
        .built()
        .and_then(|v| v.tls_info())
        .map(|(_, errors)| errors.is_empty())
        // No page of our own to ask: taken as it came, so an https page
        // says it is secure rather than crying wolf.
        .unwrap_or(true);
    safety(&scheme, trusted, tab.insecure_content.get())
}

impl Browser {
    /// The tab's menu › Site Information…: the card a click on the tab you
    /// are on shows under its address. Hung off whatever widget is standing
    /// for that tab now — its row, its pin's square, the address line.
    pub fn show_site_information(self: &Rc<Self>, tab: &TabRef) {
        if self.active_id.borrow().as_deref() != Some(tab.id.as_str()) {
            self.select(&tab.id);
        }
        if let Some(under) = (self.site_card_anchor.borrow())(&tab.id) {
            return show(self, tab, &under);
        }
        // Nothing is standing for this tab — the card was asked for from a
        // command rather than from a row or a button. Upstream falls back
        // to opening the tab's address with the card under it; here it
        // hangs from the top of the window, which is where that field is.
        if let Some(w) = crate::windows::of(self)
            && let Some(under) = w.window.child()
        {
            let at = gtk::gdk::Rectangle::new(16, 8, 1, 1);
            show_at(self, tab, &under, Some(at));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_site_as_a_person_says_it() {
        assert_eq!(site("https://www.example.com/a/b"), "example.com");
        assert_eq!(site("https://example.com"), "example.com");
        assert_eq!(site("http://127.0.0.1:8080/x"), "127.0.0.1");
        // A page with no host is named by what it is.
        assert_eq!(site("file:///home/me/a.html"), "File");
        assert_eq!(site("about:blank"), "about");
        assert_eq!(site("nonsense"), "nonsense");
    }

    #[test]
    fn what_the_connection_line_says() {
        let secure = safety("https", true, false).unwrap();
        assert_eq!(secure.title, "Connection is secure");
        assert!(secure.safe);
        // A certificate this computer refused and you let through anyway.
        let untrusted = safety("https", false, false).unwrap();
        assert_eq!(untrusted.title, "Connection is not secure");
        assert!(!untrusted.safe);
        // Untrusted beats mixed: the worse thing is said.
        assert_eq!(safety("https", false, true).unwrap().title, untrusted.title);
        let mixed = safety("https", true, true).unwrap();
        assert_eq!(mixed.title, "Parts of this page are not secure");
        assert!(!mixed.safe);
        let plain = safety("http", true, false).unwrap();
        assert_eq!(plain.title, "Connection is not secure");
        assert!(plain.detail.contains("read on the way"));
        // Nothing to say about a page that didn't come over the network.
        assert!(safety("file", true, false).is_none());
        assert!(safety("search", true, false).is_none());
    }

    #[test]
    fn the_lines_kept_per_site_are_for_websites_only() {
        assert_eq!(web_host(Some("https://a.com/x")).as_deref(), Some("a.com"));
        assert_eq!(web_host(Some("http://a.com")).as_deref(), Some("a.com"));
        for not in ["file:///a", "search://history", "about:blank", "nonsense"] {
            assert!(web_host(Some(not)).is_none(), "{not}");
        }
        assert!(web_host(None).is_none());
    }

    #[test]
    fn what_the_certificate_window_says() {
        let lines = certificate_lines(Some("CN=a.com"), Some("CN=A CA"), Some(1_767_225_600), true);
        assert_eq!(lines[0], ("Issued to".into(), "CN=a.com".into()));
        assert_eq!(lines[1], ("Issued by".into(), "CN=A CA".into()));
        assert!(lines[2].1.contains("2026"), "{:?}", lines[2]);
        assert_eq!(lines[3].1, "Trusts this certificate");
        // Nothing said, and a certificate this computer refuses.
        let bare = certificate_lines(None, Some(""), None, false);
        assert_eq!(bare[0].1, "Not said");
        assert_eq!(bare[1].1, "Not said");
        assert_eq!(bare[2].1, "Not said");
        assert_eq!(bare[3].1, "Does not trust this certificate");
    }
}
