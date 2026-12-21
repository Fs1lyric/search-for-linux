//! Port of PopupGesture.swift: one new browsing context for a recent real
//! interaction. WebKit's form submission path still uses its synchronous
//! gesture indicator; after a fetch, a POST to _blank can be refused even
//! while userActivation is active. Search keeps the short-lived permission
//! outside the page instead.
//!
//! Upstream keeps one on each Tab (`tab.popupGesture`); here they are kept
//! beside the tabs, by tab id (`with`), and forgotten with the tab.
//!
//! PopupGestureRelay: WebKitGTK hands a script message no WKFrameInfo, so
//! the relay's message carries its frame's origin itself (`frame()` below,
//! read in the Search world, where the page's code can't reach).

use std::cell::RefCell;
use std::collections::HashMap;

/// Seconds since the machine started (ProcessInfo.systemUptime).
pub fn uptime() -> f64 {
    gtk::glib::monotonic_time() as f64 / 1e6
}

#[derive(Clone, Debug, Default)]
pub struct PopupGesture {
    origin: Option<String>,
    recorded: bool,
    time: f64,
    consumed: bool,
    /// Whether this interaction already handed a link to another app.
    handed: bool,
    input: bool,
    menu: bool,
    /// The interaction was the middle button: a window the page opens for
    /// it goes behind, as a middle-clicked link's tab does (#1243).
    pub middle: bool,
    /// The interaction was on the page itself, not in one of its frames.
    on_page: bool,
    /// ⌘ (Ctrl here) or ⇧ was held for it (#1888). WebKit hands a window
    /// the page opens over with no modifier flags, so the press says.
    pub command: bool,
    pub shift: bool,
    /// The interaction was a press of the mouse, not a key or a menu, and
    /// the link it was on, if any (see pop_unders.rs).
    pub pointer: bool,
    pub link: Option<String>,
    /// Which interaction this is, kept across clear(), and the tab the
    /// page's own window for it became (see opened() and claim()).
    serial: u64,
    made: Option<(u64, String)>,
}

/// What the relay says of one press besides its kind: the frame it was in,
/// the keys held, whether it was the mouse, and the link under it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Press {
    pub main_frame: bool,
    pub command: bool,
    pub shift: bool,
    pub mouse: bool,
    pub link: Option<String>,
}

/// "input", or "input+cmd+shift" with the keys held (#1888), "+mouse" for a
/// press of the mouse, and the link it was on after a line break.
pub fn read(body: &str) -> Option<(String, Press)> {
    let mut lines = body.splitn(2, '\n');
    let first = lines.next().unwrap_or("");
    let mut parts = first.split('+');
    let kind = parts.next()?;
    if !["input", "middle", "click", "menu"].contains(&kind) {
        return None;
    }
    let flags: Vec<&str> = parts.collect();
    if flags.iter().any(|f| !["cmd", "shift", "mouse"].contains(f)) {
        return None;
    }
    let link = lines
        .next()
        .and_then(|l| url::Url::parse(l).ok())
        .map(|u| u.to_string());
    Some((
        kind.to_string(),
        Press {
            main_frame: false,
            command: flags.contains(&"cmd"),
            shift: flags.contains(&"shift"),
            mouse: flags.contains(&"mouse"),
            link,
        },
    ))
}

impl PopupGesture {
    /// The window this interaction grants goes behind: for the middle button
    /// or ⌘, as a link's tab would, unless ⇧ brings it forward.
    pub fn behind(&self) -> bool {
        (self.middle || self.command) && !self.shift
    }

    /// A key was held: not a plain click.
    pub fn held(&self) -> bool {
        self.command || self.shift
    }

    pub fn record(&mut self, origin: Option<&str>, kind: &str, now: f64) {
        self.record_press(origin, kind, Press::default(), now);
    }

    pub fn record_press(&mut self, origin: Option<&str>, kind: &str, press: Press, now: f64) {
        // A press of the middle button is an input like any other; it only
        // says where the window it grants goes.
        let pressed_middle = kind == "middle";
        let kind = if pressed_middle { "input" } else { kind };
        // Click and contextmenu follow mousedown (or keyboard activation).
        // They must not grant a second window after the first event already
        // opened one, even when the button was held for most of the
        // activation window.
        if kind != "input"
            && self.input
            && self.origin.as_deref() == origin
            && now >= self.time
            && now - self.time <= 5.0
        {
            if kind == "menu" {
                self.menu = true;
                self.pointer = false;
            }
            if self.link.is_none() {
                self.link = press.link;
            }
            return;
        }
        self.origin = origin.map(str::to_string);
        self.serial += 1;
        self.recorded = true;
        self.time = now;
        self.consumed = false;
        self.handed = false;
        self.input = kind != "click";
        self.menu = kind == "menu";
        self.middle = pressed_middle;
        self.on_page = press.main_frame;
        self.command = press.command;
        self.shift = press.shift;
        self.pointer = press.mouse && kind != "menu";
        self.link = press.link;
    }

    pub fn take(&mut self, origin: Option<&str>, main_frame: bool, now: f64) -> bool {
        // Activation in an iframe also activates its top-level document.
        // It does not activate an unrelated third-party sibling frame.
        // Opaque origins have no tuple to compare. They can activate the
        // top-level document, never another opaque (or named) subframe.
        if !self.recorded
            || !(main_frame || (origin.is_some() && self.origin.as_deref() == origin))
            || self.consumed
            || now < self.time
            || now - self.time > 5.0
        {
            return false;
        }
        self.consumed = true;
        true
    }

    /// Whether a refused window came from an interaction that already had
    /// its one: a second window for the same click, or a page's own beside
    /// the tab Search opened for a Ctrl-click (see claim()). That one is the
    /// duplicate one click must not make, not a pop-up to offer.
    pub fn spent(&self, now: f64) -> bool {
        self.recorded && self.consumed && now >= self.time && now - self.time <= 5.0
    }

    /// Whether the page had a real click or key within the activation
    /// window, without spending it: pointer lock asks for one (see
    /// PointerLock) but opens nothing.
    pub fn recent(&self, now: f64) -> bool {
        self.recorded && now >= self.time && now - self.time <= 5.0
    }

    /// A link for another app (ms-excel:, zoommtg:…) asked for by a frame of
    /// another site, right after a real click or key in that very frame.
    /// Or right after one on the page itself: OneDrive's own Open in app,
    /// on its page, has Word's frame of another site hand the link over
    /// (idea 1315). Never after a click in another of the page's frames.
    /// Once per interaction, and apart from the one window it grants
    /// (take()).
    pub fn take_hand_off(&mut self, origin: Option<&str>, now: f64) -> bool {
        if !self.recorded
            || origin.is_none()
            || (self.origin.as_deref() != origin && !self.on_page)
            || self.handed
            || now < self.time
            || now - self.time > 5.0
        {
            return false;
        }
        self.handed = true;
        true
    }

    pub fn clear(&mut self) {
        let serial = self.serial;
        *self = PopupGesture::default();
        self.serial = serial;
    }

    /// The window take() just granted became this tab.
    pub fn opened(&mut self, tab: &str) {
        self.made = Some((self.serial, tab.to_string()));
    }

    /// A tab Search opens itself for a click — Ctrl-click, the middle
    /// button. One click makes one tab: a page that also calls window.open
    /// from the same click gets no second one, whichever comes first.
    /// Returns the tab the page's window already became for this
    /// interaction, if it came first; otherwise the interaction is spent,
    /// so a window.open after this is refused.
    pub fn claim(&mut self, now: f64) -> Option<String> {
        if !self.recorded || now < self.time || now - self.time > 5.0 {
            return None;
        }
        if self.consumed
            && let Some((serial, tab)) = &self.made
            && *serial == self.serial
        {
            return Some(tab.clone());
        }
        self.consumed = true;
        None
    }

    /// A native menu can remain open beyond the activation window. Keep the
    /// recorded frame and one-use limit when its action finally reaches
    /// WebKit.
    pub fn menu_closed(&mut self, now: f64) {
        if !self.menu {
            return;
        }
        self.menu = false;
        if !self.recorded || self.consumed || now < self.time {
            return;
        }
        self.time = now;
    }

    /// Whether a main-frame navigation leaves the page's document, which
    /// takes the interaction with it. A jump to a #fragment of the same
    /// address stays in the document, as in Safari and Chrome (idea 1200).
    /// A reload or a POST to the same address is a new document.
    pub fn leaves_document(
        to: Option<&str>,
        from: Option<&str>,
        reload: bool,
        method: Option<&str>,
    ) -> bool {
        if reload || method.unwrap_or("GET").to_uppercase() != "GET" {
            return true;
        }
        let (Some(to), Some(from)) = (
            to.and_then(|u| url::Url::parse(u).ok()),
            from.and_then(|u| url::Url::parse(u).ok()),
        ) else {
            return true;
        };
        if to.fragment().is_none() {
            return true;
        }
        let bare = |mut u: url::Url| {
            u.set_fragment(None);
            u.to_string()
        };
        bare(to) != bare(from)
    }

    pub fn origin_key(scheme: &str, host: &str, port: u16) -> Option<String> {
        if scheme.is_empty() || host.is_empty() {
            return None;
        }
        Some(format!("{scheme}://{host}:{port}"))
    }

    /// The relay's frame as upstream's `origin(_ info: WKFrameInfo)` keys
    /// it: its origin's tuple, or a sandboxed subframe by its own document.
    pub fn origin(origin: &str, href: &str, main_frame: bool) -> Option<String> {
        if let Ok(u) = url::Url::parse(origin)
            && let Some(key) = PopupGesture::origin_key(
                u.scheme(),
                u.host_str().unwrap_or(""),
                u.port_or_known_default().unwrap_or(0),
            )
        {
            return Some(key);
        }
        if main_frame || href.is_empty() {
            return None;
        }
        Some(format!("opaque {href}"))
    }
}

thread_local! {
    static GESTURES: RefCell<HashMap<String, PopupGesture>> = RefCell::new(HashMap::new());
}

/// A tab's PopupGesture (upstream's `tab.popupGesture`).
pub fn with<R>(tab: &str, f: impl FnOnce(&mut PopupGesture) -> R) -> R {
    GESTURES.with(|g| f(g.borrow_mut().entry(tab.to_string()).or_default()))
}

/// The tab is gone: so is its gesture.
#[allow(dead_code)]
pub fn forget(tab: &str) {
    GESTURES.with(|g| g.borrow_mut().remove(tab));
}

// MARK: - PopupGestureRelay

pub const NAME: &str = "officePopupGesture";

const SCRIPT: &str = include_str!("../assets/js/PopupGesture.script.js");

/// Upstream's relay script, its message carrying the frame (see the top).
pub fn script() -> String {
    SCRIPT
        .replacen(
            "(() => {\n",
            "(() => {\n  const frame = kind => JSON.stringify({ kind, origin: location.origin, \
             href: location.href, top: window === window.top });\n",
            1,
        )
        .replacen(
            "officePopupGesture.postMessage(\n",
            "officePopupGesture.postMessage(frame(\n",
            1,
        )
        .replacen(": ''));", ": '')));", 1)
        // ⌘ is Ctrl here.
        .replacen("(e.metaKey ? '+cmd' : '')", "(e.metaKey || e.ctrlKey ? '+cmd' : '')", 1)
}

pub fn user_script() -> webkit6::UserScript {
    webkit6::UserScript::for_world(
        &script(),
        webkit6::UserContentInjectedFrames::AllFrames,
        webkit6::UserScriptInjectionTime::Start,
        crate::web::WORLD,
        &[],
        &[],
    )
}

/// Only the isolated Search world has this handler. Website code cannot
/// call it or replace its listener; dispatched events do not grant windows.
pub fn install(content: &webkit6::UserContentManager, tab: &str) {
    content.register_script_message_handler(NAME, Some(crate::web::WORLD));
    let tab = tab.to_string();
    content.connect_script_message_received(Some(NAME), move |_, value| {
        let Ok(said) = serde_json::from_str::<serde_json::Value>(&value.to_str()) else {
            return;
        };
        let Some((kind, mut press)) = read(said["kind"].as_str().unwrap_or("")) else {
            return;
        };
        press.main_frame = said["top"].as_bool().unwrap_or(false);
        let origin = PopupGesture::origin(
            said["origin"].as_str().unwrap_or(""),
            said["href"].as_str().unwrap_or(""),
            press.main_frame,
        );
        with(&tab, |g| g.record_press(origin.as_deref(), &kind, press, uptime()));
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    fn some(s: &str) -> Option<&str> {
        Some(s)
    }

    #[test]
    fn long_lived_menu_preserves_frame_and_one_window_limit() {
        let mut p = PopupGesture::default();
        p.record(some("iframe"), "menu", 10.0);
        assert!(!p.take(some("iframe"), false, 20.0));
        p.menu_closed(20.0);
        assert!(!p.take(some("sibling"), false, 20.1));
        assert!(p.take(some("iframe"), false, 20.2));
        p.menu_closed(21.0);
        assert!(!p.take(some("iframe"), false, 21.1));
    }

    #[test]
    fn menu_cannot_create_or_rearm_a_gesture() {
        let mut p = PopupGesture::default();
        p.menu_closed(10.0);
        assert!(!p.take(some("same"), false, 10.1));
        p.record(some("same"), "input", 10.0);
        p.menu_closed(20.0);
        assert!(!p.take(some("same"), false, 20.1));
        p.record(some("same"), "input", 11.0);
        assert!(p.take(some("same"), false, 11.1));
        p.record(some("same"), "menu", 11.2);
        p.menu_closed(20.0);
        assert!(!p.take(some("same"), false, 20.1));
        p.record(some("same"), "menu", 21.0);
        p.clear();
        p.menu_closed(22.0);
        assert!(!p.take(some("same"), false, 22.1));
    }

    #[test]
    fn hand_off_after_a_click_in_the_same_frame_once() {
        let mut p = PopupGesture::default();
        let frame = "https://excel.officeapps.live.com:443";
        assert!(!p.take_hand_off(some(frame), 10.0));
        p.record(some(frame), "input", 10.0);
        assert!(!p.take_hand_off(some("https://ads.example:443"), 10.5));
        assert!(!p.take_hand_off(None, 10.5));
        assert!(p.take_hand_off(some(frame), 11.0));
        assert!(!p.take_hand_off(some(frame), 11.1));
        assert!(p.take(some(frame), false, 11.2));
        p.record(some(frame), "input", 20.0);
        assert!(!p.take_hand_off(some(frame), 25.5));
    }

    fn on_page() -> Press {
        Press { main_frame: true, ..Press::default() }
    }

    /// Idea 1315: OneDrive's own Open in app, a click on the page itself,
    /// has Word's frame of another site hand the link over; once. A click
    /// in one frame still lets no other frame do it.
    #[test]
    fn hand_off_from_a_frame_after_a_click_on_the_page_once() {
        let mut p = PopupGesture::default();
        let (page, frame) = ("https://onedrive.live.com:443", "https://word.cloud.microsoft:443");
        p.record_press(some(page), "input", on_page(), 10.0);
        assert!(p.take_hand_off(some(frame), 11.0));
        assert!(!p.take_hand_off(some(frame), 11.1));
        p.record_press(some(page), "input", on_page(), 20.0);
        assert!(!p.take_hand_off(some(frame), 25.5));
        p.record(some(frame), "input", 30.0);
        assert!(!p.take_hand_off(some("https://ads.example:443"), 30.5));
    }

    /// #1888: a window a page opens for a press with ⌘ held goes behind, as
    /// a ⌘-clicked link's tab does; ⇧ as well brings it forward, for the
    /// middle button too.
    #[test]
    fn command_sends_the_window_behind_unless_shift() {
        let cmd = |shift| Press { command: true, shift, ..Press::default() };
        let mut g = PopupGesture::default();
        g.record(some("a"), "input", 1.0);
        assert!(!g.behind());
        g.record_press(some("a"), "input", cmd(false), 2.0);
        assert!(g.behind());
        // The click that follows the ⌘ press is the same interaction.
        g.record(some("a"), "click", 2.1);
        assert!(g.behind());
        g.record_press(some("a"), "input", cmd(true), 3.0);
        assert!(!g.behind());
        g.record(some("a"), "middle", 4.0);
        assert!(g.behind());
        g.record_press(some("a"), "middle", Press { shift: true, ..Press::default() }, 5.0);
        assert!(!g.behind());
        // An assistive click on its own, with ⌘: behind as well.
        g.record_press(some("b"), "click", cmd(false), 9.0);
        assert!(g.behind());
    }

    #[test]
    fn relay_reads_the_keys_held_from_its_message() {
        let r = |body: &str| read(body).map(|(k, p)| format!("{k} {} {}", p.command, p.shift));
        assert_eq!(r("input").as_deref(), Some("input false false"));
        assert_eq!(r("input+cmd").as_deref(), Some("input true false"));
        assert_eq!(r("middle+cmd+shift").as_deref(), Some("middle true true"));
        assert_eq!(r("click+shift").as_deref(), Some("click false true"));
        assert_eq!(r("other+cmd"), None);
        assert_eq!(r("input+opt"), None);
    }

    /// A press of the mouse says so, and the link it was on after a line
    /// break (see pop_unders.rs).
    #[test]
    fn relay_reads_the_press_and_its_link() {
        let (_, plain) = read("input+mouse").unwrap();
        assert!(plain.mouse);
        assert_eq!(plain.link, None);
        let (kind, linked) = read("click+cmd+mouse\nhttps://example.com/a?b=1").unwrap();
        assert_eq!(kind, "click");
        assert!(linked.command);
        assert_eq!(linked.link.as_deref(), Some("https://example.com/a?b=1"));
        assert!(!read("input").unwrap().1.mouse);
    }

    /// The relay names the link under a press of the mouse, or under Enter,
    /// and says Ctrl as ⌘.
    #[test]
    fn relay_script_names_the_link_and_the_keys() {
        let s = script();
        assert!(s.contains("e.composedPath()"));
        assert!(s.contains("(e.metaKey || e.ctrlKey ? '+cmd' : '')"));
        assert!(s.contains(": '')));"), "the message is wrapped in frame()");
        assert!(s.contains("postMessage(frame("));
    }

    #[test]
    fn async_request_can_open_once_within_activation_window() {
        let mut p = PopupGesture::default();
        assert!(!p.take(some("https://example.com:443"), false, 10.0));
        p.record(some("https://example.com:443"), "input", 10.0);
        assert!(p.take(some("https://example.com:443"), false, 12.0));
        assert!(!p.take(some("https://example.com:443"), false, 12.1));
    }

    #[test]
    fn one_click_one_tab_whichever_opens_first() {
        let mut p = PopupGesture::default();
        let made = "made";
        p.record(some("same"), "input", 10.0);
        p.record(some("same"), "click", 10.05);
        assert!(p.take(some("same"), false, 10.1));
        p.opened(made);
        assert_eq!(p.claim(10.2).as_deref(), Some(made));

        p.record(some("same"), "input", 20.0);
        assert_eq!(p.claim(20.1), None);
        assert!(!p.take(some("same"), false, 20.2));

        p.record(some("same"), "input", 30.0);
        assert!(p.take(some("same"), false, 30.1));
        p.opened(made);
        p.record(some("same"), "input", 31.0);
        assert_eq!(p.claim(31.1), None);
        assert!(!p.take(some("same"), false, 31.2));

        p.record(some("same"), "input", 40.0);
        assert!(p.take(some("same"), false, 40.1));
        p.opened(made);
        p.clear();
        p.record(some("same"), "input", 41.0);
        assert_eq!(p.claim(41.1), None);

        let mut idle = PopupGesture::default();
        assert_eq!(idle.claim(50.0), None);
        idle.record(some("same"), "input", 50.0);
        assert_eq!(idle.claim(56.0), None);
    }

    #[test]
    fn click_does_not_rearm_consumed_mousedown() {
        let mut p = PopupGesture::default();
        p.record(some("same"), "input", 10.0);
        assert!(p.take(some("same"), false, 10.01));
        p.record(some("same"), "click", 10.1);
        assert!(!p.take(some("same"), false, 10.2));
        p.record(some("same"), "input", 10.3);
        assert!(p.take(some("same"), false, 10.4));
    }

    #[test]
    fn unrelated_frame_expired_gesture_and_new_document_cannot_open() {
        let mut p = PopupGesture::default();
        p.record(some("first"), "input", 10.0);
        assert!(!p.take(some("third-party"), false, 11.0));
        assert!(!p.take(some("first"), false, 15.01));
        p.record(some("first"), "input", 20.0);
        p.clear();
        assert!(!p.take(some("first"), false, 20.1));
    }

    #[test]
    fn assistive_click_can_open_without_mousedown() {
        let mut p = PopupGesture::default();
        p.record(some("same"), "click", 10.0);
        assert!(p.take(some("same"), false, 10.1));
        p.record(some("same"), "click", 10.2);
        assert!(p.take(some("same"), false, 10.3));
    }

    #[test]
    fn iframe_interaction_also_activates_its_top_level_page() {
        let mut p = PopupGesture::default();
        p.record(some("iframe"), "input", 10.0);
        assert!(!p.take(some("sibling"), false, 10.1));
        assert!(p.take(some("parent"), true, 10.2));
        assert!(!p.take(some("iframe"), false, 10.3));
    }

    #[test]
    fn opaque_origins_cannot_authorize_each_other() {
        let mut p = PopupGesture::default();
        p.record(None, "input", 10.0);
        assert!(!p.take(None, false, 11.0));
        assert!(!p.take(some("https://ads.example:443"), false, 11.0));
        assert!(p.take(some("https://parent.example:443"), true, 12.0));
        assert!(!p.take(None, true, 12.1));
    }

    #[test]
    fn opaque_main_frame_can_use_its_own_gesture_once() {
        let mut p = PopupGesture::default();
        p.record(None, "click", 10.0);
        assert!(p.take(None, true, 12.0));
        assert!(!p.take(None, true, 12.1));
    }

    #[test]
    fn empty_origin_components_never_make_a_shared_key() {
        assert_eq!(PopupGesture::origin_key("", "", 0), None);
        assert_eq!(PopupGesture::origin_key("data", "", 0), None);
        assert_eq!(PopupGesture::origin_key("file", "", 0), None);
        assert_eq!(
            PopupGesture::origin_key("https", "example.com", 443).as_deref(),
            Some("https://example.com:443")
        );
        assert_ne!(
            PopupGesture::origin_key("http", "example.com", 80),
            PopupGesture::origin_key("http", "example.com", 8080)
        );
        // The relay's own frames: a tuple, or a sandboxed subframe by its page.
        assert_eq!(
            PopupGesture::origin("https://game.test", "https://game.test/a", true).as_deref(),
            Some("https://game.test:443")
        );
        assert_eq!(
            PopupGesture::origin("null", "https://chat.test/frame", false).as_deref(),
            Some("opaque https://chat.test/frame")
        );
        assert_eq!(PopupGesture::origin("null", "about:blank", true), None);
    }

    #[test]
    fn delayed_click_does_not_rearm_consumed_mousedown() {
        for delay in [1.01, 2.0, 4.99, 5.0] {
            let mut p = PopupGesture::default();
            p.record(some("same"), "input", 10.0);
            assert!(p.take(some("same"), false, 10.01));
            p.record(some("same"), "click", 10.0 + delay);
            assert!(!p.take(some("same"), false, 10.0 + delay));
        }
    }

    #[test]
    fn delayed_click_does_not_extend_unused_mousedown() {
        let mut p = PopupGesture::default();
        p.record(some("same"), "input", 10.0);
        p.record(some("same"), "click", 14.9);
        assert!(!p.take(some("same"), false, 15.01));
        p.record(some("same"), "click", 15.1);
        assert!(p.take(some("same"), false, 15.2));
    }

    #[test]
    fn repeated_ad_requests_cannot_steal_or_rearm_page_gesture() {
        let mut p = PopupGesture::default();
        p.record(some("page"), "input", 10.0);
        for offset in 1..=20 {
            assert!(!p.take(some("ad"), false, 10.0 + offset as f64 / 10.0));
        }
        assert!(p.take(some("page"), true, 12.0));
        assert!(!p.take(some("page"), true, 12.1));
    }

    #[test]
    fn navigation_revokes_gesture_before_unload_and_menu_close() {
        let mut p = PopupGesture::default();
        p.record(some("same"), "menu", 10.0);
        p.clear();
        assert!(!p.take(some("same"), true, 10.1));
        p.menu_closed(20.0);
        assert!(!p.take(some("same"), true, 20.1));
    }

    #[test]
    fn fragment_jump_keeps_the_document() {
        let page = Some("https://teams.example/v2/");
        let leaves = |to: &str, reload: bool, method: Option<&str>| {
            PopupGesture::leaves_document(Some(to), page, reload, method)
        };
        assert!(!leaves(
            "https://teams.example/v2/#signin",
            false,
            Some("GET")
        ));
        assert!(!leaves("https://teams.example/v2/#signin", false, None));
        assert!(leaves(
            "https://teams.example/v2/#signin",
            true,
            Some("GET")
        ));
        assert!(leaves(
            "https://teams.example/v2/#signin",
            false,
            Some("POST")
        ));
        assert!(leaves("https://teams.example/v2/", false, Some("GET")));
        assert!(leaves(
            "https://teams.example/other#signin",
            false,
            Some("GET")
        ));
        assert!(leaves("https://login.example/#signin", false, Some("GET")));
        assert!(PopupGesture::leaves_document(
            Some("https://teams.example/v2/#a"),
            None,
            false,
            Some("GET")
        ));
    }

    #[test]
    fn relay_script_carries_its_frame() {
        let s = script();
        assert!(s.contains("postMessage(frame("));
        // The whole message, keys and link included, goes into frame().
        assert!(s.contains("href.slice(0, 2000) : '')));"));
        assert!(s.contains("const frame = kind =>"));
    }
}
