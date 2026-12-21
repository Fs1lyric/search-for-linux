//! Port of Float.swift: a video that keeps playing after you have gone
//! somewhere else, in a small window of its own.
//!
//! As upstream: the engine is not asked. The page itself is moved —
//! everything but the video made invisible (Isolate.on, upstream's script),
//! the video stretched to fill it, and the whole web view lifted out of the
//! window into a small one. It never stops, because it is the same page.
//!
//! On Wayland an app can't keep its own window above the others; the
//! window is named "Picture in Picture" so the desktop's rules can (on
//! Hyprland: `windowrule = float, pin, title:^Picture in Picture$`).

use crate::browser::{BrowserRef, Event};
use gtk::prelude::*;
use std::cell::RefCell;
use std::rc::Rc;
use webkit6::prelude::*;

pub const ON: &str = include_str!("../assets/js/Float.on.js");
pub const OFF: &str = include_str!("../assets/js/Float.off.js");
pub const REAL: &str = include_str!("../assets/js/Float.real.js");
pub const TOGGLE: &str = include_str!("../assets/js/Float.toggle.js");
pub const SKIP: &str = include_str!("../assets/js/Float.skip.js");
pub const WATCH: &str = include_str!("../assets/js/Float.watch.js");
pub const GONE: &str = include_str!("../assets/js/Float.gone.js");

pub fn skip(seconds: f64) -> String {
    SKIP.replace("{{seconds}}", &format!("{seconds}"))
}

/// Isolate.quietly: only a video somebody is watching, then on.
pub fn quietly() -> String {
    format!("{REAL}{ON}")
}

pub struct Float {
    browser: BrowserRef,
    window: RefCell<Option<gtk::Window>>,
    /// The tab whose page is out.
    pub floating: RefCell<Option<String>>,
    /// The video was lifted because you went to another app, not by hand:
    /// coming back to the same tab puts it home (Browser.liftedAway).
    lifted_away: std::cell::Cell<bool>,
}

impl Float {
    pub fn new(browser: &BrowserRef) -> Rc<Float> {
        let f = Rc::new(Float {
            browser: browser.clone(),
            window: RefCell::new(None),
            floating: RefCell::new(None),
            lifted_away: std::cell::Cell::new(false),
        });
        // Leaving a tab whose video plays lifts it out (Settings › Browsing ›
        // Video floats when you leave its tab); coming back puts it home.
        let w = Rc::downgrade(&f);
        let last = RefCell::new(None::<String>);
        browser.watch(move |b, e| {
            let Some(f) = w.upgrade() else { return };
            if !matches!(e, Event::Active) {
                return;
            }
            let now = b.active().map(|t| t.id.clone());
            if f.floating.borrow().is_some() && *f.floating.borrow() == now {
                f.land();
            }
            let before = last.replace(now.clone());
            if let Some(id) = before.filter(|id| Some(id) != now.as_ref())
                && crate::prefs::with(|p| p.floats_on_leave())
                && f.floating.borrow().is_none()
                && let Some(t) = b.tab(&id)
                && !grounded::holds_url(t.page_address().as_deref())
                && t.built().is_some_and(|v| v.is_playing_audio())
            {
                f.lift(&id, true);
            }
        });
        f
    }

    /// You have gone to another app (Settings › Browsing › Video floats when
    /// you leave Search): nothing happens while the window is still in view
    /// beside the app you went to — there is nothing to get out of the way
    /// of — and the video is lifted once the window is out of sight, covered
    /// or minimised, as the system says by `suspended`
    /// (Browser.appLeft / outOfSight / liftAway).
    pub fn app_left(self: &Rc<Self>, out_of_sight: bool) {
        if !crate::prefs::with(|p| p.floats_away()) || !out_of_sight {
            return;
        }
        let Some(tab) = self.browser.active() else {
            return;
        };
        if grounded::holds_url(tab.page_address().as_deref()) {
            return;
        }
        if self.floating.borrow().is_some() {
            return;
        }
        if !tab.built().is_some_and(|v| v.is_playing_audio()) {
            return;
        }
        self.lifted_away.set(true);
        self.lift(&tab.id, true);
    }

    /// Leaving a space whose page has a video playing (Settings › Browsing ›
    /// Video floats when you leave its tab): out into its own window, so it
    /// keeps playing in the space you have gone to
    /// (Browser.leavingSpace).
    pub fn leaving_space(self: &Rc<Self>) {
        if !crate::prefs::with(|p| p.floats_on_leave()) || self.floating.borrow().is_some() {
            return;
        }
        let Some(tab) = self.browser.active() else {
            return;
        };
        if grounded::holds_url(tab.page_address().as_deref())
            || !tab.built().is_some_and(|v| v.is_playing_audio())
        {
            return;
        }
        self.lift(&tab.id, true);
    }

    /// Arrived in the space the floating page belongs to: it is on screen
    /// again, so the video goes back into it (Browser.returnSpaceVideo).
    pub fn return_space_video(&self) {
        let Some(id) = self.floating.borrow().clone() else {
            return;
        };
        if self.browser.tab(&id).is_some() {
            self.land();
        }
    }

    /// Back in Search, and still on the tab it came from: the video into its
    /// page again. Lifted by hand, it stays out (Browser.appBack).
    pub fn app_back(&self) {
        if !self.lifted_away.replace(false) {
            return;
        }
        let floating = self.floating.borrow().clone();
        let active = self.browser.active().map(|t| t.id.clone());
        if floating.is_some() && floating == active {
            self.land();
        }
    }

    /// ⇧⌘P, or leaving the tab: the page's video out into its own window.
    pub fn lift(self: &Rc<Self>, id: &str, quietly: bool) {
        let Some(tab) = self.browser.tab(id) else {
            return;
        };
        let Some(view) = tab.built() else { return };
        let me = Rc::downgrade(self);
        let id = id.to_string();
        let script = if quietly {
            self::quietly()
        } else {
            ON.to_string()
        };
        view.clone().evaluate_javascript(
            &script,
            Some(crate::web::WORLD),
            None,
            gtk::gio::Cancellable::NONE,
            move |r| {
                let Some(f) = me.upgrade() else { return };
                if std::env::var_os("SEARCH_TRACE").is_some() {
                    eprintln!(
                        "float: {:?}",
                        r.as_ref().map(|v| v.to_json(0)).map_err(|e| e.to_string())
                    );
                }
                let floated = r
                    .ok()
                    .and_then(|v| v.to_json(0))
                    .and_then(|j| serde_json::from_str::<serde_json::Value>(&j).ok())
                    .is_some_and(|v| v.get("floating").and_then(|f| f.as_bool()) == Some(true));
                if floated {
                    f.out(&id, &view);
                }
            },
        );
    }

    fn out(self: &Rc<Self>, id: &str, view: &webkit6::WebView) {
        if let Some(parent) = view.parent()
            && let Some(stack) = parent.downcast_ref::<gtk::Stack>()
        {
            stack.remove(view);
        }
        let win = gtk::Window::builder()
            .title("Picture in Picture")
            .default_width(480)
            .default_height(270)
            .decorated(false)
            .build();
        win.add_css_class("float");
        let overlay = gtk::Overlay::new();
        overlay.set_child(Some(view));
        let bar = gtk::Box::new(gtk::Orientation::Horizontal, 4);
        bar.add_css_class("float-bar");
        bar.set_halign(gtk::Align::Center);
        bar.set_valign(gtk::Align::End);
        bar.set_margin_bottom(10);
        let back10 = crate::stage::door("media-seek-backward-symbolic", "Back 10 seconds");
        let play = crate::stage::door("media-playback-pause-symbolic", "Play or Pause");
        let fwd10 = crate::stage::door("media-seek-forward-symbolic", "Forward 10 seconds");
        let home = crate::stage::door("go-jump-symbolic", "Back to the Tab");
        let close = crate::stage::door("window-close-symbolic", "Close");
        for b in [&back10, &play, &fwd10, &home, &close] {
            bar.append(b);
        }
        // YouTube's Skip Ad for the video that's out (YouTubePiPSkip), when
        // Settings has it on: shown while the floated player's own button
        // would be there to press, asked every half second.
        let skip_ad = gtk::Button::with_label("Skip Ad");
        skip_ad.add_css_class("float-skip-ad");
        skip_ad.update_property(&[gtk::accessible::Property::Label("Skip Ad")]);
        skip_ad.set_visible(false);
        bar.append(&skip_ad);
        {
            let v = view.clone();
            skip_ad.connect_clicked(move |b| {
                let b = b.clone();
                let hosts = crate::you_tube_ads::hosts_this_run();
                v.evaluate_javascript(
                    &crate::you_tube_pi_p_skip::press(&hosts),
                    Some(crate::web::WORLD),
                    None,
                    gtk::gio::Cancellable::NONE,
                    move |_| b.set_visible(false),
                );
            });
            let (v, b) = (view.downgrade(), skip_ad.downgrade());
            gtk::glib::timeout_add_local(std::time::Duration::from_millis(500), move || {
                let (Some(v), Some(b)) = (v.upgrade(), b.upgrade()) else {
                    return gtk::glib::ControlFlow::Break;
                };
                if b.root().is_none() {
                    return gtk::glib::ControlFlow::Break;
                }
                if !crate::you_tube_pi_p_skip::enabled()
                    || !crate::you_tube_pi_p_skip::is_you_tube(v.uri().as_deref())
                {
                    b.set_visible(false);
                    return gtk::glib::ControlFlow::Continue;
                }
                let hosts = crate::you_tube_ads::hosts_this_run();
                let shown = b.clone();
                v.evaluate_javascript(
                    &crate::you_tube_pi_p_skip::floating(&hosts, false),
                    Some(crate::web::WORLD),
                    None,
                    gtk::gio::Cancellable::NONE,
                    move |r| shown.set_visible(r.ok().is_some_and(|v| v.to_boolean())),
                );
                gtk::glib::ControlFlow::Continue
            });
        }
        bar.set_opacity(0.0);
        let hover = gtk::EventControllerMotion::new();
        let fade = |bar: &gtk::Box, to| {
            crate::motion_run::run(
                bar,
                "opacity",
                crate::design::motion::fade_curve(0.16),
                bar.opacity(),
                to,
                |bar, value| bar.set_opacity(value),
            );
        };
        let controls = bar.clone();
        hover.connect_enter(move |_, _, _| fade(&controls, 1.0));
        let controls = bar.clone();
        hover.connect_leave(move |_| fade(&controls, 0.0));
        overlay.add_controller(hover);
        let handle = gtk::WindowHandle::new();
        handle.set_child(Some(&bar));
        handle.set_valign(gtk::Align::End);
        overlay.add_overlay(&handle);
        win.set_child(Some(&overlay));

        let v = view.clone();
        back10.connect_clicked(move |_| {
            v.evaluate_javascript(
                &skip(-10.0),
                Some(crate::web::WORLD),
                None,
                gtk::gio::Cancellable::NONE,
                |_| {},
            )
        });
        let v = view.clone();
        fwd10.connect_clicked(move |_| {
            v.evaluate_javascript(
                &skip(10.0),
                Some(crate::web::WORLD),
                None,
                gtk::gio::Cancellable::NONE,
                |_| {},
            )
        });
        let v = view.clone();
        play.connect_clicked(move |b| {
            let b = b.clone();
            v.evaluate_javascript(
                TOGGLE,
                Some(crate::web::WORLD),
                None,
                gtk::gio::Cancellable::NONE,
                move |r| {
                    let playing = r.ok().is_some_and(|v| v.to_boolean());
                    b.set_icon_name(if playing {
                        "media-playback-pause-symbolic"
                    } else {
                        "media-playback-start-symbolic"
                    });
                },
            );
        });
        let (me, tid) = (Rc::downgrade(self), id.to_string());
        home.connect_clicked(move |_| {
            if let Some(f) = me.upgrade() {
                f.browser.select(&tid);
            }
        });
        let me = Rc::downgrade(self);
        close.connect_clicked(move |_| {
            if let Some(f) = me.upgrade() {
                f.land();
            }
        });
        let me = Rc::downgrade(self);
        win.connect_close_request(move |_| {
            if let Some(f) = me.upgrade() {
                f.land();
            }
            gtk::glib::Propagation::Stop
        });
        win.present();
        *self.window.borrow_mut() = Some(win);
        *self.floating.borrow_mut() = Some(id.to_string());
        if let Some(t) = self.browser.tab(id) {
            t.floating.set(true);
        }
    }

    /// The video back in its page, the page back in its tab.
    pub fn land(&self) {
        self.lifted_away.set(false);
        let Some(id) = self.floating.borrow_mut().take() else {
            return;
        };
        let win = self.window.borrow_mut().take();
        if let Some(t) = self.browser.tab(&id) {
            t.floating.set(false);
            if let Some(v) = t.built() {
                if let Some(o) = v.parent().and_then(|p| p.downcast::<gtk::Overlay>().ok()) {
                    o.set_child(None::<&gtk::Widget>);
                }
                v.evaluate_javascript(
                    OFF,
                    Some(crate::web::WORLD),
                    None,
                    gtk::gio::Cancellable::NONE,
                    |_| {},
                );
            }
        }
        if let Some(w) = win {
            w.destroy();
        }
        self.browser.tell(Event::Active);
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn scripts_are_whole() {
        assert!(!super::skip(10.0).contains("{{"));
        assert!(super::ON.contains("querySelectorAll('video')"));
        assert!(super::quietly().len() > super::ON.len());
    }
}

/// Port of Float.swift's `enum Grounded`: the sites whose videos stay on
/// the page, said on the site card's "Don't Float Videos Here" line. Off
/// keeps nothing, as Autoplay's does.
pub mod grounded {
    const PREFIX: &str = "nofloat.";

    pub fn holds(host: &str) -> bool {
        crate::store::settings().bool(&format!("{PREFIX}{host}"))
    }

    pub fn holds_url(url: Option<&str>) -> bool {
        host_of(url).is_some_and(|h| holds(&h))
    }

    pub fn set(on: bool, host: &str) {
        let key = format!("{PREFIX}{host}");
        if on {
            crate::store::settings().set(&key, true);
        } else {
            crate::store::settings().remove(&key);
        }
    }

    pub fn host_of(url: Option<&str>) -> Option<String> {
        url::Url::parse(url?)
            .ok()?
            .host_str()
            .map(|h| h.to_string())
    }
}
