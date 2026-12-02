//! Port of Scrollbars.swift: scroll bars that fade away when nothing is
//! scrolling, even where the desktop asks for scroll bars always shown.
//!
//! Off unless turned on in Settings › Appearance › Window. WebKitGTK draws a
//! page's scroll bars as GTK prefers (gtk-overlay-scrolling), and asks again
//! when GTK says the setting has changed (it watches notify::gtk-overlay-scrolling):
//! answered "overlay" for Search alone, pages get thin bars over the page
//! instead of beside it, that come up as it scrolls and fade out once it
//! stops. The same goes for Search's own lists. Off, the desktop's answer is
//! given as it always was.
//!
//! Upstream swaps NSScroller.preferredScrollerStyle's implementation; GTK's
//! answer is a settings property, so it is set here and put back.

use gtk::prelude::*;
use std::cell::Cell;

thread_local! {
    /// Settings › Appearance › Window › Fade scroll bars when scrolling stops.
    static FADE: Cell<bool> = const { Cell::new(false) };
    static INSTALLED: Cell<bool> = const { Cell::new(false) };
    /// The desktop's own answer, looked at first.
    static ORIGINAL: Cell<bool> = const { Cell::new(true) };
}

pub fn fade() -> bool {
    FADE.with(Cell::get)
}

pub fn set_fade(fade: bool) {
    if fade == FADE.with(|f| f.replace(fade)) {
        return;
    }
    if fade {
        install();
    }
    let Some(settings) = gtk::Settings::default() else {
        return;
    };
    // WebKit hears this and tells every page's process; a page already up
    // changes at once.
    settings.set_gtk_overlay_scrolling(if fade { true } else { ORIGINAL.with(Cell::get) });
}

/// Once, the first time it is turned on: GTK's answer, looked at first.
fn install() {
    if INSTALLED.with(Cell::get) {
        return;
    }
    let Some(settings) = gtk::Settings::default() else {
        return;
    };
    INSTALLED.with(|i| i.set(true));
    ORIGINAL.with(|o| o.set(settings.is_gtk_overlay_scrolling()));
}

/// The pref read at launch and followed from then on.
pub fn follow() {
    set_fade(crate::prefs::with(|p| p.scrollbars_fade()));
    crate::prefs::watch(|k| {
        if k == "scrollbars.fade" {
            set_fade(crate::prefs::with(|p| p.scrollbars_fade()));
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::move_picked::tests::on_webkit;

    #[test]
    fn overlay_only_while_on() {
        on_webkit(|| {
            let saved = fade();
            set_fade(false);
            let s = gtk::Settings::default().unwrap();
            s.set_gtk_overlay_scrolling(false);
            let mac = s.is_gtk_overlay_scrolling();
            set_fade(true);
            assert!(s.is_gtk_overlay_scrolling());
            set_fade(false);
            assert_eq!(
                s.is_gtk_overlay_scrolling(),
                mac,
                "Off: the desktop's answer again"
            );
            set_fade(saved);
        });
    }

    #[test]
    fn change_is_announced() {
        on_webkit(|| {
            let saved = fade();
            set_fade(false);
            let s = gtk::Settings::default().unwrap();
            s.set_gtk_overlay_scrolling(false);
            let heard = std::rc::Rc::new(Cell::new(false));
            let h = heard.clone();
            let id = s.connect_gtk_overlay_scrolling_notify(move |_| h.set(true));
            set_fade(true);
            assert!(heard.get());
            s.disconnect(id);
            set_fade(saved);
        });
    }

    #[test]
    fn off_by_default() {
        assert_eq!(
            crate::prefs::Preferences::bool_default("scrollbars.fade"),
            Some(false)
        );
        assert!(include_str!("../assets/settings.json").contains("\"id\": \"scrollbars.fade\""));
    }
}
