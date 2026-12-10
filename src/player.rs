//! Port of Player.swift: what plays in another tab, at the foot of the
//! column — the tab's mark and title, its pause, and a click on it to go
//! there. Paused from here it stays, with its play and a cross to put it
//! away, until it plays again, its page goes or the tab sleeps.
//!
//! On unless turned off in Settings › Appearance › Tabs, and only with the
//! tabs down the side, titles and all: a column of icons alone has no room
//! for a title and buttons. Off, nothing of it reaches a page: the pause is
//! a script run in Search's world when it is pressed, and never before.
//!
//! For the newest tab to make a sound that is out of sight: not the page on
//! screen, nor the other page of a pair on screen, nor one out in the
//! floating window, which has its own controls. Of this space's row only.
//!
//! **What is different here.** Upstream's pause has two halves: a script
//! pauses what it can reach, and then WebKit suspends whatever it can't — a
//! player kept in a shadow root, one never put in the page, as on most
//! music sites. WebKitGTK has neither `setAllMediaPlaybackSuspended` nor
//! `pauseAllMediaPlayback`, so only the script's half is here: a player a
//! script can't reach keeps playing, and the row says so by staying as it
//! was rather than claiming a pause it didn't make. With nothing suspended
//! there is nothing to hand back either, so `hand_pause` is only the row
//! being put away.

use crate::browser::{Browser, BrowserRef, Event};
use crate::tab::{Tab, TabRef};
use gtk::prelude::*;
use std::rc::Rc;
use webkit6::prelude::*;

/// What plays here, paused and remembered: the page sees its media paused,
/// as by its own button, and nothing of who did it. How many.
pub const STILL: &str = include_str!("../assets/js/Player.still.js");

/// What `STILL` paused, playing again: whatever the page played again
/// itself, or took out of the page, is left as it is.
pub const AGAIN: &str = include_str!("../assets/js/Player.again.js");

impl Browser {
    /// The tab the player is for: the newest to make a sound, of the ones
    /// in this row that are out of sight. None with the switch off, with
    /// the tabs across the top, or with the column as icons only.
    pub fn player(&self) -> Option<TabRef> {
        let (on, side, icons) =
            crate::prefs::with(|p| (p.shows_player(), p.sidebar(), p.side_icons()));
        if !on || !side || icons {
            return None;
        }
        let shown: Vec<String> = self.on_screen();
        for id in self.sounding.borrow().iter().rev() {
            if shown.contains(id) {
                continue;
            }
            if let Some(tab) = self.tab(id).filter(|t| !t.floating.get()) {
                return Some(tab);
            }
        }
        None
    }

    /// The pages on screen: the tab in front, and the other half of a pair
    /// shown beside it (upstream's visibleTabIDs).
    pub(crate) fn on_screen(&self) -> Vec<String> {
        let Some(active) = self.active() else {
            return vec![];
        };
        match self.split_for(&active.id) {
            Some(split) => split.tabs.clone(),
            None => vec![active.id.clone()],
        }
    }

    /// A tab's sound started or stopped, or the player paused it or let it
    /// go. Started, it is the newest; quiet and not paused from the player,
    /// it has nothing to show.
    pub fn heard(&self, tab: &Tab, noisy: bool, stilled: bool) {
        let mut sounding = self.sounding.borrow_mut();
        if noisy {
            if sounding.last() == Some(&tab.id) {
                return;
            }
            sounding.retain(|id| id != &tab.id);
            sounding.push(tab.id.clone());
        } else if !stilled {
            sounding.retain(|id| id != &tab.id);
        }
    }
}

impl Tab {
    /// The player's pause: what plays is paused and remembered. Nothing
    /// the script could reach, nothing claimed: the row stays as it was.
    pub fn still(&self) {
        if !self.noisy.get() {
            return;
        }
        let Some(built) = self.built() else { return };
        let me = self.me();
        built.evaluate_javascript(
            STILL,
            Some(crate::web::WORLD),
            None,
            gtk::gio::Cancellable::NONE,
            move |r| {
                let held = r
                    .ok()
                    .and_then(|v| v.to_json(0))
                    .and_then(|j| j.parse::<f64>().ok())
                    .unwrap_or(0.0);
                if held > 0.0 {
                    me.stilled.set(true);
                    me.tell(crate::tab::Change::Playing);
                }
            },
        );
    }

    /// The player's play: what its pause stopped, playing again.
    pub fn play_again(&self) {
        if !self.stilled.get() {
            return;
        }
        let Some(built) = self.built() else { return };
        self.stilled.set(false);
        self.tell(crate::tab::Change::Playing);
        built.evaluate_javascript(
            AGAIN,
            Some(crate::web::WORLD),
            None,
            gtk::gio::Cancellable::NONE,
            |_| {},
        );
    }

    /// The pause given up — put away with its cross, the tab gone to, its
    /// page leaving: the row goes, and the page is left as it is.
    pub fn hand_pause(&self) {
        if !self.stilled.get() {
            return;
        }
        self.stilled.set(false);
        self.tell(crate::tab::Change::Playing);
    }
}

/// The row itself, above the doors at the foot of the column. A card's
/// hairline rather than a tab's ground, so it never reads as one more tab.
pub fn row(browser: &BrowserRef) -> gtk::Widget {
    let holder = gtk::Box::new(gtk::Orientation::Vertical, 0);
    holder.add_css_class("player-holder");
    holder.set_visible(false);
    let b = browser.clone();
    let h = holder.clone();
    let fill = move || {
        while let Some(c) = h.first_child() {
            h.remove(&c);
        }
        let Some(tab) = b.player() else {
            h.set_visible(false);
            return;
        };
        h.append(&one(&b, &tab));
        h.set_visible(true);
    };
    fill();
    let mut watcher = fill;
    browser.watch(move |_, e| {
        if matches!(
            e,
            Event::Tabs
                | Event::Active
                | Event::Space
                | Event::Tab(_, crate::tab::Change::Playing)
                | Event::Tab(_, crate::tab::Change::Title)
                | Event::Tab(_, crate::tab::Change::Icon)
        ) {
            watcher();
        }
    });
    holder.upcast()
}

fn one(browser: &BrowserRef, tab: &TabRef) -> gtk::Widget {
    let row = gtk::Box::new(gtk::Orientation::Horizontal, 8);
    row.add_css_class("player-row");
    row.set_size_request(-1, crate::side::row_height());
    row.append(&crate::side::mark(
        tab,
        if crate::prefs::with(|p| p.roomy_tabs()) {
            17
        } else {
            15
        },
    ));
    let title = gtk::Label::new(Some(&tab.label()));
    title.add_css_class("player-title");
    title.set_ellipsize(gtk::pango::EllipsizeMode::End);
    title.set_xalign(0.0);
    title.set_hexpand(true);
    row.append(&title);
    // Paused from here and not wanted again: the row goes until the tab
    // plays again. Under the pointer only, as upstream shows it.
    if tab.stilled.get() {
        let t = tab.clone();
        let away = button("window-close-symbolic", "Put Away", move || t.hand_pause());
        away.set_visible(false);
        row.append(&away);
        let hover = gtk::EventControllerMotion::new();
        let a = away.clone();
        // Comes and goes by its opacity, on quick (PlayerRow's `.transition(.opacity)`).
        hover.connect_enter(move |_, _, _| {
            crate::motion_run::fade_visible(&a, true, crate::design::motion::quick_curve())
        });
        let a = away.clone();
        hover.connect_leave(move |_| {
            crate::motion_run::fade_visible(&a, false, crate::design::motion::quick_curve())
        });
        row.add_controller(hover);
    }
    let t = tab.clone();
    let stilled = tab.stilled.get();
    row.append(&button(
        if stilled {
            "media-playback-start-symbolic"
        } else {
            "media-playback-pause-symbolic"
        },
        if stilled { "Play" } else { "Pause" },
        move || {
            if t.stilled.get() {
                t.play_again();
            } else {
                t.still();
            }
        },
    ));
    // The buttons take their own clicks; the rest of the row is the way to
    // the tab.
    let press = gtk::GestureClick::new();
    let b = browser.clone();
    let t = tab.clone();
    press.connect_released(move |_, _, _, _| b.select(&t.id));
    row.add_controller(press);
    row.set_tooltip_text(Some("Go to the tab"));
    row.upcast()
}

/// One of the row's buttons, drawn as the tab's speaker is.
fn button(icon: &str, help: &str, act: impl Fn() + 'static) -> gtk::Button {
    let b = gtk::Button::from_icon_name(icon);
    b.add_css_class("player-button");
    b.set_tooltip_text(Some(help));
    b.set_valign(gtk::Align::Center);
    b.connect_clicked(move |_| act());
    b
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::browser::Browser;

    /// The scripts upstream wrote, as it wrote them.
    #[test]
    fn the_scripts_are_upstreams() {
        assert!(STILL.contains("document.querySelectorAll('audio, video')"));
        assert!(STILL.contains("window.__officeStilled = held;"));
        assert!(STILL.contains("return held.length;"));
        // Played again itself, or taken out of the page: left as it is.
        assert!(AGAIN.contains("if (!el.paused || !el.isConnected) return;"));
        assert!(AGAIN.contains("window.__officeStilled = null;"));
    }

    /// On unless turned off, and only with the tabs down the side.
    #[test]
    fn on_unless_turned_off() {
        assert!(crate::prefs::with(|p| p.shows_player()));
    }

    /// The newest tab to make a sound is the one the row is for; quiet
    /// takes it off the list, unless the player paused it.
    #[test]
    fn the_newest_sound_is_the_players() {
        crate::move_picked::tests::on_webkit(|| {
            let b = Browser::new(crate::session::FIRST_SPACE);
            let one = b.open(None, false);
            let two = b.open(None, false);
            b.heard(&one, true, false);
            b.heard(&two, true, false);
            assert_eq!(
                b.sounding.borrow().clone(),
                vec![one.id.clone(), two.id.clone()]
            );
            // Sound again from the one already newest changes nothing.
            b.heard(&two, true, false);
            assert_eq!(b.sounding.borrow().len(), 2);
            // The older one noisy again is the newest now.
            b.heard(&one, true, false);
            assert_eq!(b.sounding.borrow().last(), Some(&one.id));
            // Quiet: off the list.
            b.heard(&one, false, false);
            assert_eq!(b.sounding.borrow().clone(), vec![two.id.clone()]);
            // Quiet because the player paused it: it stays, with its play.
            b.heard(&two, false, true);
            assert_eq!(b.sounding.borrow().clone(), vec![two.id.clone()]);
        });
    }

    /// The row is for a tab out of sight: never the one on screen.
    #[test]
    fn the_tab_on_screen_is_not_the_players() {
        crate::move_picked::tests::on_webkit(|| {
            // A test world's column may start across the top: the row is
            // the sidebar's, so it is put back at the end.
            let was = crate::prefs::with(|p| p.sidebar());
            crate::prefs::with(|p| p.set_sidebar(true));
            let b = Browser::new(crate::session::FIRST_SPACE);
            let one = b.open(None, false);
            let two = b.open(None, false);
            b.set_active_for_test(&two.id);
            b.heard(&two, true, false);
            assert!(b.player().is_none(), "the page on screen has no row");
            b.heard(&one, true, false);
            assert_eq!(b.player().map(|t| t.id.clone()), Some(one.id.clone()));
            // Out in the floating window: it has controls of its own.
            one.floating.set(true);
            assert!(b.player().is_none());
            one.floating.set(false);
            // With the tabs across the top there is no room for the row.
            crate::prefs::with(|p| p.set_sidebar(false));
            assert!(b.player().is_none());
            crate::prefs::with(|p| p.set_sidebar(true));
            // Turned off, nothing of it reaches a page.
            crate::prefs::with(|p| p.set_shows_player(false));
            assert!(b.player().is_none());
            crate::prefs::with(|p| p.set_shows_player(true));
            assert!(b.player().is_some());
            crate::prefs::with(|p| p.set_sidebar(was));
        });
    }

    /// The row: the tab's mark, its title and its pause; paused from
    /// here, a play and the cross that puts it away.
    #[test]
    fn the_row_shows_the_pause_then_the_play() {
        crate::move_picked::tests::on_webkit(|| {
            let b = Browser::new(crate::session::FIRST_SPACE);
            let tab = b.open(None, false);
            let buttons = |w: &gtk::Widget| {
                let mut out = vec![];
                let mut at = w.first_child();
                while let Some(c) = at {
                    if let Some(b) = c.downcast_ref::<gtk::Button>() {
                        out.push(b.tooltip_text().map(|t| t.to_string()).unwrap_or_default());
                    }
                    at = c.next_sibling();
                }
                out
            };
            let r = one(&b, &tab);
            assert_eq!(buttons(&r), vec!["Pause".to_string()]);
            tab.stilled.set(true);
            let r = one(&b, &tab);
            assert_eq!(
                buttons(&r),
                vec!["Put Away".to_string(), "Play".to_string()]
            );
            assert_eq!(r.tooltip_text().as_deref(), Some("Go to the tab"));
        });
    }

    /// Put away with its cross: the row goes until the tab plays again.
    #[test]
    fn put_away_takes_the_row() {
        crate::move_picked::tests::on_webkit(|| {
            let b = Browser::new(crate::session::FIRST_SPACE);
            let one = b.open(None, false);
            let two = b.open(None, false);
            b.set_active_for_test(&two.id);
            b.heard(&one, true, false);
            one.stilled.set(true);
            one.hand_pause();
            assert!(!one.stilled.get());
            b.heard(&one, false, false);
            assert!(b.player().is_none(), "quiet and let go: no row");
        });
    }
}
