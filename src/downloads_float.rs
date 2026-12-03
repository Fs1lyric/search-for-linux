//! Port of Fetching.swift's FetchDoor and DownloadsFloat: the downloads
//! button at the foot of the column, and the card of downloads that hangs
//! beside it (Settings › Downloads › Open Downloads › Floating by the
//! button).
//!
//! Upstream's card is a small window of its own, so that it never takes the
//! keys from the page and a click on it is only a click. A GTK popover is
//! that here: it hangs off the button, the page keeps the keyboard, and a
//! click anywhere else, Escape or the button again puts it away.
//!
//! The button is there while a download is coming in, for a few seconds
//! after the last one lands (fetching::LINGER), always with Settings ›
//! Downloads › Always show the downloads button, and while its own card
//! hangs — ⇧⌘J asks for the card with nothing coming in, and the card needs
//! a button to hang from.

use crate::browser::{BrowserRef, Event};
use crate::fetching;
use gtk::prelude::*;
use std::rc::Rc;

/// Whether the button is in the row at all (FetchDoor.shows).
pub fn shows(hanging: bool) -> bool {
    fetching::showing()
        || !fetching::entries().is_empty()
        || crate::prefs::with(|p| p.always_shows_downloads())
        || hanging
}

/// The button, with the card that hangs off it.
pub fn door(browser: &BrowserRef) -> gtk::Widget {
    let button = crate::stage::door("document-save-symbolic", "Downloads");
    let pop = gtk::Popover::new();
    pop.add_css_class("downloads-float");
    pop.set_parent(&button);
    pop.set_position(gtk::PositionType::Top);
    // It never takes the keyboard: the page keeps it, as upstream's panel
    // does with becomesKeyOnlyIfNeeded.
    pop.set_autohide(true);
    pop.set_can_focus(false);
    let b = browser.clone();
    button.connect_clicked(move |_| b.show_downloads(true));
    let b = browser.clone();
    pop.connect_closed(move |_| b.set_downloads_hanging(false));

    let draw = {
        let button = button.clone();
        let pop = pop.clone();
        move |browser: &BrowserRef| {
            let hanging = browser.downloads_hanging();
            button.set_visible(shows(hanging));
            set_icon(&button);
            if !hanging || !button.is_visible() {
                pop.popdown();
                return;
            }
            let b = browser.clone();
            let close: Rc<dyn Fn()> = Rc::new(move || b.set_downloads_hanging(false));
            let list = crate::recall::downloads_panel(true, Some(close));
            list.set_size_request(WIDTH, -1);
            pop.set_child(Some(&list));
            pop.popup();
        }
    };
    draw(browser);
    let weak = Rc::downgrade(browser);
    let again = draw.clone();
    browser.watch(move |_, e| {
        let Some(browser) = weak.upgrade() else {
            return;
        };
        if matches!(e, Event::Downloads) {
            again(&browser);
        }
    });
    // A download starting or ending brings the button in and takes it away.
    let weak = Rc::downgrade(browser);
    fetching::watch(move || {
        let Some(browser) = weak.upgrade() else {
            return;
        };
        draw(&browser);
    });
    button.upcast()
}

/// As wide as the side panel's card, which it stands in for.
const WIDTH: i32 = 320;

/// An arrow at rest, the circle while a file comes in, and the arrow alone
/// for the moment after the last one lands (FetchDoor's body).
fn set_icon(button: &gtk::Button) {
    let icon = if !fetching::showing() {
        "document-save-symbolic"
    } else if fetching::done() {
        "go-down-symbolic"
    } else {
        "content-loading-symbolic"
    };
    button.set_icon_name(icon);
    match fetching::fraction() {
        Some(f) if fetching::showing() && !fetching::done() => button.set_tooltip_text(Some(
            &format!("Downloads — {}%", (f * 100.0).round() as i64),
        )),
        _ => button.set_tooltip_text(Some("Downloads")),
    }
}

#[cfg(test)]
mod tests {
    use super::shows;

    #[test]
    fn the_button_is_there_while_something_comes_in_or_its_card_hangs() {
        let was = crate::prefs::with(|p| p.always_shows_downloads());
        crate::prefs::with(|p| p.set_always_shows_downloads(false));
        // Nothing coming in, the button out of the row: away.
        assert!(!shows(false));
        // ⇧⌘J with nothing coming in: the card needs a button to hang from.
        assert!(shows(true));
        crate::prefs::with(|p| p.set_always_shows_downloads(true));
        assert!(shows(false), "always on, whatever is coming in");
        crate::prefs::with(|p| p.set_always_shows_downloads(was));
    }
}
