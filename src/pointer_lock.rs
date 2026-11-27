//! Port of PointerLock.swift: a page asking for the pointer
//! (element.requestPointerLock), as browser games do to turn the mouse into
//! a camera (#1305). WebKitGTK asks through a PointerLockPermissionRequest
//! on the page's permission-request signal.
//!
//! Granted as Safari grants it: to the tab in front only, never to a coding
//! agent's tab, and only right after a real click or key in that page (the
//! page's own trusted input, PopupGesture) — a page can't take the pointer
//! from someone just moving across it. While it is held a pill over the page
//! says "Press Esc to show your pointer" for a few seconds; Escape always
//! reaches the page then, ahead of Search's own Escape jobs, and WebKit lets
//! the pointer go on it.
//!
//! A test run never locks the pointer: that would take the mouse of whoever
//! is working beside it. The answer is kept instead, the lock is held here
//! as if granted, and Escape lets it go here; `showing` is what is tested.
//!
//! WebKitGTK has no "lost the pointer" call (upstream's private
//! _webViewDidLosePointerLock): the Search world hears the page's own
//! pointerlockchange instead (`WATCH`).

use gtk::glib;
use gtk::prelude::*;
use std::cell::{Cell, RefCell};
use std::rc::Rc;
use webkit6::prelude::*;

/// How long the pill stays up once the pointer is taken.
pub const SHOWN: f64 = 3.0;

pub const WORDS: &str = "Press Esc to show your pointer";

pub const NAME: &str = "searchPointerLock";

/// The page's own word that it let the pointer go (or lost it).
pub const WATCH: &str = "document.addEventListener('pointerlockchange', () => {\n  \
     if (!document.pointerLockElement) window.webkit.messageHandlers.searchPointerLock.postMessage('lost');\n\
     }, true);";

#[derive(Default)]
pub struct PointerLock {
    /// The page holding the pointer.
    page: RefCell<glib::WeakRef<webkit6::WebView>>,
    /// What the last request was answered: "granted", or "denied" and why.
    pub answered: RefCell<String>,
    /// How many requests reached Search.
    pub asked: Cell<u32>,
    /// Whether the pill is up. Not while it fades.
    pub showing: Cell<bool>,
    pills: RefCell<Vec<(glib::WeakRef<gtk::Widget>, gtk::Box)>>,
    expiry: RefCell<Option<glib::SourceId>>,
}

thread_local! {
    static SHARED: Rc<PointerLock> = Rc::new(PointerLock::default());
}

pub fn shared() -> Rc<PointerLock> {
    SHARED.with(Rc::clone)
}

impl PointerLock {
    /// Why a page is refused the pointer, or None when it may have it: never
    /// in a coding agent's tab, only in the tab in front, and only right
    /// after a real click or key in the page.
    pub fn refusal(agent: bool, front: bool, input: bool) -> Option<&'static str> {
        if agent {
            return Some("agent");
        }
        if !front {
            return Some("not in front");
        }
        if !input {
            return Some("no gesture");
        }
        None
    }

    /// A page asking for the pointer: yes only for the front tab, not an
    /// agent's, right after its own real input. True when it was answered.
    pub fn request(
        &self,
        view: &webkit6::WebView,
        tab: Option<&crate::tab::TabRef>,
        front: bool,
        request: &webkit6::PermissionRequest,
    ) -> bool {
        self.asked.set(self.asked.get() + 1);
        let refuse = |why: &str| {
            *self.answered.borrow_mut() = format!("denied: {why}");
            request.deny();
            true
        };
        let Some(tab) = tab else {
            return refuse("not a tab");
        };
        let input =
            crate::popup_gesture::with(&tab.id, |g| g.recent(crate::popup_gesture::uptime()));
        // No coding agent's tabs in this port (B14 is dropped).
        if let Some(why) = PointerLock::refusal(false, front, input) {
            return refuse(why);
        }
        *self.answered.borrow_mut() = "granted".into();
        self.page.borrow().set(Some(view));
        self.show(view);
        if crate::store::testing() {
            request.deny()
        } else {
            request.allow()
        }
        true
    }

    /// The page no longer has the pointer: Escape, the page letting go, the
    /// tab or window losing focus.
    pub fn lost(&self, view: &webkit6::WebView) {
        if self.page.borrow().upgrade().as_ref() != Some(view) {
            return;
        }
        self.release();
    }

    /// An Escape on its way through a browser window: with the pointer held
    /// by a page there, the key is the page's — WebKit lets the pointer go
    /// on it — and none of Search's own Escape jobs. True when it goes on to
    /// the page.
    pub fn escape(&self, key: gtk::gdk::Key, window: &gtk::Window) -> bool {
        if key != gtk::gdk::Key::Escape {
            return false;
        }
        let Some(page) = self.page.borrow().upgrade() else {
            return false;
        };
        if page.root().and_downcast::<gtk::Window>().as_ref() != Some(window) {
            return false;
        }
        if !page.has_focus() {
            page.grab_focus();
        }
        // A test run held it only here: Escape lets it go here.
        if crate::store::testing() {
            self.release()
        } else {
            self.hide()
        }
        true
    }

    fn release(&self) {
        self.page.borrow().set(None);
        self.hide();
    }

    // MARK: - the pill

    /// The pill over one window's page: "Press Esc to show your pointer",
    /// the key as a key, light on dark whatever the page is; near the top,
    /// nothing the pointer can catch.
    pub fn pill(&self, stage: &impl IsA<gtk::Widget>) -> gtk::Box {
        let pill = gtk::Box::new(gtk::Orientation::Horizontal, 6);
        pill.add_css_class("pointer-lock-hint");
        pill.set_halign(gtk::Align::Center);
        pill.set_valign(gtk::Align::Start);
        pill.set_margin_top(24);
        pill.set_can_target(false);
        pill.set_visible(false);
        let key = gtk::Label::new(Some("Esc"));
        key.add_css_class("key");
        pill.append(&gtk::Label::new(Some("Press")));
        pill.append(&key);
        pill.append(&gtk::Label::new(Some("to show your pointer")));
        pill.update_property(&[gtk::accessible::Property::Label(WORDS)]);
        self.pills
            .borrow_mut()
            .push((stage.upcast_ref::<gtk::Widget>().downgrade(), pill.clone()));
        pill
    }

    fn show(&self, page: &webkit6::WebView) {
        self.showing.set(true);
        if let Some(id) = self.expiry.borrow_mut().take() {
            id.remove();
        }
        let id = glib::timeout_add_local_once(std::time::Duration::from_secs_f64(SHOWN), || {
            let me = shared();
            me.expiry.borrow_mut().take();
            me.hide()
        });
        *self.expiry.borrow_mut() = Some(id);
        // A test run never puts the pill up: `showing` is what it reads.
        if crate::store::testing() && std::env::var_os("SEARCH_OPEN").is_none() {
            return;
        }
        self.pills
            .borrow_mut()
            .retain(|(s, _)| s.upgrade().is_some());
        for (stage, pill) in self.pills.borrow().iter() {
            let over = stage
                .upgrade()
                .map(|s| page.is_ancestor(&s))
                .unwrap_or(false);
            pill.set_visible(over);
        }
    }

    fn hide(&self) {
        if let Some(id) = self.expiry.borrow_mut().take() {
            id.remove();
        }
        self.showing.set(false);
        for (_, pill) in self.pills.borrow().iter() {
            pill.set_visible(false);
        }
    }
}

/// The Search world hears the page let the pointer go (see the top).
pub fn install(
    content: &webkit6::UserContentManager,
    view: impl Fn() -> Option<webkit6::WebView> + 'static,
) {
    content.register_script_message_handler(NAME, Some(crate::web::WORLD));
    content.connect_script_message_received(Some(NAME), move |_, _| {
        if let Some(v) = view() {
            shared().lost(&v)
        }
    });
}

pub fn user_script() -> webkit6::UserScript {
    webkit6::UserScript::for_world(
        WATCH,
        webkit6::UserContentInjectedFrames::AllFrames,
        webkit6::UserScriptInjectionTime::Start,
        crate::web::WORLD,
        &[],
        &[],
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::popup_gesture::PopupGesture;

    #[test]
    fn only_the_front_tab_right_after_input_and_never_an_agent() {
        assert_eq!(PointerLock::refusal(false, true, true), None);
        assert_eq!(PointerLock::refusal(true, true, true), Some("agent"));
        assert_eq!(
            PointerLock::refusal(false, false, true),
            Some("not in front")
        );
        assert_eq!(PointerLock::refusal(false, true, false), Some("no gesture"));
    }

    #[test]
    fn input_counts_for_five_seconds_without_being_spent() {
        let mut input = PopupGesture::default();
        assert!(!input.recent(10.0));
        input.record(Some("https://game.test:443"), "click", 10.0);
        assert!(input.recent(11.0));
        // Asking for the pointer leaves the click its one window.
        assert!(input.take(Some("https://game.test:443"), false, 11.0));
        assert!(input.recent(14.9));
        assert!(!input.recent(15.1));
        input.record(Some("https://game.test:443"), "input", 20.0);
        input.clear();
        assert!(!input.recent(20.1));
    }
}
