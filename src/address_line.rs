//! Port of AddressLine.swift: the address of the page in front, always in
//! sight, for whoever wants it (Settings › Appearance › Window › Always show
//! the address bar). Off unless asked for: Search shows the address when you
//! go to change it, with ⌘L. On, it sits at the top of the column, as tall as
//! a tab and in line with them, or before the tabs across the top, Small or
//! Medium.
//!
//! A click there is ⌘L's editing. Search's own pages show their own address,
//! and a tab with nothing in it what to type.
//!
//! Owed: upstream edits in place (Browser.inlineEdit, suggestions hanging
//! under the line). Here the click raises ⌘L's field over the page until
//! that is ported. The site card's button at the end of the line is here
//! (site_card.rs).

use crate::browser::{BrowserRef, Event};
use crate::prefs::AddressWidth;
use crate::tab::Change;
use gtk::prelude::*;
use std::rc::Rc;

/// The room after it, before the tabs across the top.
pub const AFTER: i32 = 8;

pub fn width(w: AddressWidth) -> i32 {
    match w {
        AddressWidth::Small => 220,
        AddressWidth::Medium => 340,
    }
}

/// What the line says: the page's address, or what to type.
pub fn said(address: &str) -> (&str, bool) {
    if address.is_empty() {
        ("Search or enter address", true)
    } else {
        (address, false)
    }
}

/// The line, kept up to date with the tab in front and shown only while the
/// setting asks for it. `height` is a tab's height in the column; the row's
/// across the top. `across`: before the tabs across the top (fixed width).
pub fn new(browser: &BrowserRef, height: i32, across: bool) -> gtk::Widget {
    let line = gtk::Box::new(gtk::Orientation::Horizontal, 6);
    line.add_css_class("address-line");
    line.set_size_request(-1, height);
    line.set_tooltip_text(Some(&crate::shortcuts::with(|s| {
        s.tip("Type an address or a search", Some("file.openAddress"))
    })));
    let text = gtk::Label::new(None);
    text.set_ellipsize(gtk::pango::EllipsizeMode::Middle);
    text.set_xalign(0.0);
    text.set_hexpand(true);
    line.append(&text);

    let click = gtk::GestureClick::new();
    let b = Rc::downgrade(browser);
    click.connect_released(move |_, _, _, _| {
        if let Some(b) = b.upgrade()
            && !b.editing.get()
        {
            b.edit_address();
        }
    });
    line.add_controller(click);

    // The site card's own button at the end of the line (SiteCard.swift's
    // `toggle`): a click shows the card for the tab in front, hung off the
    // button, and the button again puts it away. The card is a popover
    // here, so GTK's own autohide does the rest.
    let card = gtk::Button::from_icon_name("dialog-information-symbolic");
    card.add_css_class("flat");
    card.add_css_class("address-card");
    card.set_valign(gtk::Align::Center);
    card.set_tooltip_text(Some("Site Information"));
    let b = Rc::downgrade(browser);
    let anchor = card.clone();
    card.connect_clicked(move |_| {
        let Some(b) = b.upgrade() else { return };
        let Some(tab) = b.active() else { return };
        if !crate::site_card::offers_site_information(&tab) {
            return;
        }
        let under = anchor.clone();
        let mine = tab.id.clone();
        *b.site_card_anchor.borrow_mut() =
            Box::new(move |want| (want == mine).then(|| under.clone().upcast()));
        b.show_site_information(&tab);
    });
    line.append(&card);

    let show = {
        let line = line.clone();
        let text = text.clone();
        let b = Rc::downgrade(browser);
        move || {
            let Some(b) = b.upgrade() else { return };
            let (on, w) = crate::prefs::with(|p| (p.address_line(), p.address_width()));
            line.set_visible(on);
            if across {
                line.set_size_request(width(w), height);
                line.set_margin_end(AFTER);
            }
            let address = b
                .active()
                .and_then(|t| t.page_address().or_else(|| t.address()))
                .unwrap_or_default();
            let (s, empty) = said(&address);
            text.set_text(s);
            card.set_visible(
                b.active()
                    .is_some_and(|t| crate::site_card::offers_site_information(&t)),
            );
            if empty {
                line.add_css_class("empty");
            } else {
                line.remove_css_class("empty");
            }
        }
    };
    show();
    let s = show.clone();
    browser.watch(move |_, e| {
        if matches!(
            e,
            Event::Active | Event::Tabs | Event::Space | Event::Tab(_, Change::Address)
        ) {
            s();
        }
    });
    crate::prefs::watch(move |key| {
        if key == "address.shown" || key == "address.width" {
            show();
        }
    });
    line.upcast()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn widths_are_upstreams() {
        assert_eq!(width(AddressWidth::Small), 220);
        assert_eq!(width(AddressWidth::Medium), 340);
    }

    #[test]
    fn an_empty_tab_says_what_to_type() {
        assert_eq!(said(""), ("Search or enter address", true));
        assert_eq!(said("https://a.b/"), ("https://a.b/", false));
    }
}
