//! Port of Tab.swift: one tab and its page.
//!
//! The page is built the first time anyone asks for it, not when the tab is —
//! a session of twenty tabs coming back is twenty objects, not twenty web
//! views and their processes fighting the first frame.

#![forbid(unsafe_code)]

#[path = "wake_state.rs"]
mod wake_state;

use crate::{address, session, web};
use std::cell::{Cell, RefCell};
use std::rc::{Rc, Weak};
use wake_state::WakeState;
use webkit6::prelude::*;

pub type TabRef = Rc<Tab>;

/// What changed on a tab, for whoever draws it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Change {
    Title,
    Address,
    Icon,
    Loading,
    Pin,
    Built,
    Picking,
    Offer,
    Field,
    /// Its sound started or stopped, its video began or ended, or the
    /// player paused it (MediaKeys.swift, Player.swift).
    Playing,
    /// The marks beside the title changed (BlockedPopups' sign).
    Look,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum ReplayHistory {
    Unverified,
    GetOnly,
    Protected,
}

pub struct Tab {
    pub id: String,
    pub shy: bool,
    pub space: std::cell::RefCell<String>,
    built: RefCell<Option<webkit6::WebView>>,
    pub(crate) content: webkit6::UserContentManager,
    title: RefCell<String>,
    address: RefCell<Option<String>>,
    committed: RefCell<Option<String>>,
    pub failure: RefCell<Option<String>>,
    /// How often this page's process has died lately (Tab.crashes).
    crashes: RefCell<CrashCount>,
    /// Its process went away while nobody was looking (Tab.stale).
    pub stale: std::cell::Cell<bool>,
    pub icon: RefCell<Option<gtk::gdk::Texture>>,
    pub progress: Cell<f64>,
    pub loading: Cell<bool>,
    /// The letter a pinned tab wears; none for an ordinary tab.
    pub pin: RefCell<Option<String>>,
    pub pin_id: RefCell<Option<String>>,
    /// A pin every space shows (Pins.shared).
    pub everywhere: Cell<bool>,
    /// The folder among the pinned rows that holds it (PinDef.folder).
    pub pin_folder: RefCell<Option<String>>,
    /// A pin's own page, the one it was pinned at.
    pub home: RefCell<Option<String>>,
    /// Where a grouped tab was when ⌘W put it away (Tab.putAwayAt): going
    /// back to that page and pressing ⌘W again closes it, rather than
    /// putting it away a second time.
    pub put_away_at: RefCell<Option<String>>,
    /// A pin's own title (Tab.pinTitle), kept in pins.json: what it says
    /// wherever the pin goes, while the page it is showing has no title of
    /// its own worth saying.
    pub pin_title: RefCell<Option<String>>,
    pub listed: Cell<Option<bool>>,
    /// The name you gave the tab.
    pub name: RefCell<Option<String>>,
    pub group_id: RefCell<Option<String>>,
    pub muted: Cell<bool>,
    /// Where the tab waits to load: set while it sleeps or is restored.
    pending: RefCell<Option<String>>,
    wake_state: RefCell<Option<WakeState>>,
    sleep_generation: Cell<u64>,
    replay_history: Cell<ReplayHistory>,
    /// The page that asked for this one (windows.rs `create`): its view is
    /// made beside that one, and WebKit loads it.
    beside: RefCell<Option<webkit6::WebView>>,
    pub touched: Cell<f64>,
    pub let_go: Cell<Option<f64>>,
    /// The tab that opened this one, for closing back to it.
    pub opener: RefCell<Option<String>>,
    watchers: RefCell<Vec<Box<dyn Fn(&Tab, Change)>>>,
    /// Called when the page is built, so the browser can hook its signals.
    pub on_build: RefCell<Option<Box<dyn Fn(&TabRef, &webkit6::WebView)>>>,
    me: RefCell<Weak<Tab>>,
    armed: RefCell<Option<String>>,
    /// The page scripts `arm` put on, to take off the next time.
    scripts: RefCell<Vec<webkit6::UserScript>>,
    named: RefCell<Option<(String, String, f64)>>,
    sent: RefCell<Option<(String, String, String, bool, f64)>>,
    /// The save offer waiting for an answer.
    pub credentials: RefCell<Option<crate::forms::Offer>>,
    /// The sign-in box with the caret, on the page.
    pub field: RefCell<Option<(f64, f64, f64, f64)>>,
    /// What that box said of itself: (passwords, name, wide) (accounts.rs).
    pub field_says: Cell<(bool, bool, bool)>,
    /// A box that takes something on your own card instead (Tab.Fill.contact):
    /// its kind, as autocomplete names it, and the page's number for it.
    pub field_contact: RefCell<Option<(String, i64)>>,
    pub reader: Cell<bool>,
    /// A twin asked for and not yet answered (Tab.seekingTwin).
    seeking_twin: Cell<bool>,
    /// Which tab it is in every window, with Same tabs in every window on
    /// (Tab.twinID, Twins.swift).
    pub twin_id: RefCell<Option<String>>,
    pub picking: Cell<bool>,
    /// Its page is out in the floating window.
    pub floating: Cell<bool>,
    /// A video of the page's own is playing, as its document says
    /// (MediaKeys.watch).
    pub playing_video: Cell<bool>,
    /// The page is making a sound (WebKitGTK's is-playing-audio).
    pub noisy: Cell<bool>,
    /// The page is recording something — the screen, the camera, the
    /// microphone — so the row wears a dot (RecordingIndicator.swift).
    pub recording: Cell<bool>,
    /// The page fetched something over plain http (WebKitGTK's
    /// insecure-content-detected), which the site card says in place of
    /// upstream's `hasOnlySecureContent`.
    pub insecure_content: Cell<bool>,
    /// Paused from the player's row, and waiting for its play
    /// (Player.swift).
    pub stilled: Cell<bool>,
    /// Windows this page asked for and didn't get (BlockedPopups.swift).
    pub blocked_popups: RefCell<Vec<crate::blocked_popups::BlockedPopup>>,
    /// Sites a private tab allows pop-ups from, until it closes.
    pub popup_sites: RefCell<std::collections::BTreeSet<String>>,
}

impl Tab {
    pub fn new(shy: bool, space: &str) -> TabRef {
        let content = webkit6::UserContentManager::new();
        crate::shield::protect(&content);
        content.register_script_message_handler("officeVeil", Some(crate::web::WORLD));
        content.register_script_message_handler(crate::forms::NAME, Some(crate::web::WORLD));
        content.register_script_message_handler(crate::dusk::NAME, Some(crate::web::WORLD));
        content.register_script_message_handler(crate::store_relay::NAME, Some(crate::web::WORLD));
        content.register_script_message_handler(crate::swipe::NAME, Some(crate::web::WORLD));
        content.register_script_message_handler(crate::media_keys::NAME, Some(crate::web::WORLD));
        let tab = Rc::new(Tab {
            id: crate::ids::uuid(),
            shy,
            space: std::cell::RefCell::new(space.to_string()),
            built: RefCell::new(None),
            content,
            title: RefCell::new(String::new()),
            address: RefCell::new(None),
            committed: RefCell::new(None),
            failure: RefCell::new(None),
            crashes: RefCell::new(CrashCount::default()),
            stale: std::cell::Cell::new(false),
            icon: RefCell::new(None),
            progress: Cell::new(0.0),
            loading: Cell::new(false),
            pin: RefCell::new(None),
            pin_id: RefCell::new(None),
            everywhere: Cell::new(false),
            pin_folder: RefCell::new(None),
            home: RefCell::new(None),
            put_away_at: RefCell::new(None),
            pin_title: RefCell::new(None),
            listed: Cell::new(None),
            name: RefCell::new(None),
            group_id: RefCell::new(None),
            muted: Cell::new(false),
            pending: RefCell::new(None),
            wake_state: RefCell::new(None),
            sleep_generation: Cell::new(0),
            replay_history: Cell::new(ReplayHistory::Unverified),
            beside: RefCell::new(crate::web::take_beside()),
            touched: Cell::new(session::now()),
            let_go: Cell::new(None),
            opener: RefCell::new(None),
            watchers: RefCell::new(Vec::new()),
            on_build: RefCell::new(None),
            me: RefCell::new(Weak::new()),
            armed: RefCell::new(None),
            scripts: RefCell::new(Vec::new()),
            named: RefCell::new(None),
            sent: RefCell::new(None),
            credentials: RefCell::new(None),
            field: RefCell::new(None),
            field_says: Cell::new((true, false, true)),
            field_contact: RefCell::new(None),
            reader: Cell::new(false),
            seeking_twin: Cell::new(false),
            twin_id: RefCell::new(None),
            picking: Cell::new(false),
            floating: Cell::new(false),
            playing_video: Cell::new(false),
            noisy: Cell::new(false),
            recording: Cell::new(false),
            insecure_content: Cell::new(false),
            stilled: Cell::new(false),
            blocked_popups: RefCell::new(Vec::new()),
            popup_sites: RefCell::new(std::collections::BTreeSet::new()),
        });
        *tab.me.borrow_mut() = Rc::downgrade(&tab);
        // Extensions' content scripts and network rules. A private tab gets
        // none: no extension is let into private tabs by default.
        if !shy {
            crate::extensions::attach_tab(&tab.content, &tab.id);
        }
        tab.arm(None);
        tab.hear_veils();
        tab.hear_forms();
        tab.hear_dusk();
        crate::page_drafts::hear(&tab);
        crate::popup_gesture::install(&tab.content, &tab.id);
        let me = Rc::downgrade(&tab);
        crate::pointer_lock::install(&tab.content, move || {
            me.upgrade().and_then(|t| t.built.borrow().clone())
        });
        tab.hear_scroll();
        tab.hear_store();
        tab.hear_media();
        tab
    }

    pub fn me(&self) -> TabRef {
        self.me.borrow().upgrade().expect("tab alive")
    }

    pub fn watch(&self, f: impl Fn(&Tab, Change) + 'static) {
        self.watchers.borrow_mut().push(Box::new(f));
    }

    /// A watcher-visible change from another module (BlockedPopups).
    pub fn changed(&self, c: Change) {
        self.tell(c)
    }

    pub(crate) fn tell(&self, c: Change) {
        for w in self.watchers.borrow().iter() {
            w(self, c);
        }
    }

    pub fn content(&self) -> &webkit6::UserContentManager {
        &self.content
    }

    /// The web view if there is one yet, for callers that must not be the
    /// reason there is.
    pub fn built(&self) -> Option<webkit6::WebView> {
        self.built.borrow().clone()
    }

    /// The page, built now if it wasn't.
    pub fn web(&self) -> webkit6::WebView {
        if let Some(v) = self.built() {
            return v;
        }
        let beside = self.beside.borrow_mut().take();
        let view = match &beside {
            Some(related) => web::view_beside(related, self.shy, &self.content),
            None => web::view(self.shy, &self.space.borrow(), &self.content),
        };
        // A related window may retain an opener and its browsing context.
        self.replay_history.set(if beside.is_some() {
            ReplayHistory::Protected
        } else {
            ReplayHistory::Unverified
        });
        self.hook(&view);
        *self.built.borrow_mut() = Some(view.clone());
        if let Some(f) = self.on_build.borrow().as_ref() {
            f(&self.me(), &view);
        }
        let pending = self.pending.borrow_mut().take();
        let wake_state = self.wake_state.borrow_mut().take();
        // A page made for `create` is loaded by WebKit, with the request
        // the opener made (its method, body and referrer).
        if let Some(url) = pending
            && beside.is_none()
        {
            let space = self.space.borrow().clone();
            if let Some(state) = wake_state.filter(|state| state.belongs_to(&view, &space, &url)) {
                if let Some(item) = state.restore_history(&view) {
                    *self.wake_state.borrow_mut() = Some(state);
                    view.go_to_back_forward_list_item(&item);
                } else {
                    *self.failure.borrow_mut() =
                        Some("The sleeping tab’s history could not be restored.".to_string());
                }
            } else {
                view.load_uri(&url);
            }
        }
        self.tell(Change::Built);
        view
    }

    fn hook(&self, view: &webkit6::WebView) {
        // A page going full screen takes the window (full_screen.rs), and
        // Escape there may be the first of two (full_screen_escape.rs).
        crate::full_screen::watch(view);
        crate::full_screen_escape::watch(view);
        let me = self.me.borrow().clone();
        view.connect_title_notify({
            let me = me.clone();
            move |v| {
                if let Some(t) = me.upgrade() {
                    *t.title.borrow_mut() = v.title().map(|s| s.to_string()).unwrap_or_default();
                    t.tell(Change::Title);
                }
            }
        });
        view.connect_uri_notify({
            let me = me.clone();
            move |v| {
                if let Some(t) = me.upgrade().filter(|t| t.is_current_view(v)) {
                    let uri = v.uri().map(|s| s.to_string());
                    if *t.address.borrow() != uri {
                        t.advance_sleep_generation();
                    }
                    if let Some(fresh) = uri.as_deref().filter(|u| !u.is_empty()) {
                        // Within the same origin (history.pushState, a
                        // fragment), the page on screen is the one at the
                        // new address: the address line follows it
                        // (Tab.swift's url watch). Another origin waits for
                        // its commit.
                        let follows = t
                            .committed
                            .borrow()
                            .as_deref()
                            .is_some_and(|now| same_origin(now, fresh));
                        if follows {
                            *t.committed.borrow_mut() = Some(fresh.to_string());
                        }
                        *t.address.borrow_mut() = uri;
                        t.tell(Change::Address);
                    }
                }
            }
        });
        view.connect_favicon_notify({
            let me = me.clone();
            move |v| {
                if let Some(t) = me.upgrade() {
                    let icon = v.favicon();
                    // Kept for the next time, on disk (Icons.swift).
                    if let (Some(i), Some(u)) = (icon.as_ref(), v.uri()) {
                        crate::icons::with(|f| f.wear(&u, i, t.shy));
                    }
                    if icon.is_some() || t.icon.borrow().is_none() {
                        *t.icon.borrow_mut() = icon;
                        t.tell(Change::Icon);
                    }
                }
            }
        });
        // The page's sound starting or stopping (Tab.ears / Tab.heard).
        view.connect_is_playing_audio_notify({
            let me = me.clone();
            move |v| {
                if let Some(t) = me.upgrade() {
                    t.heard(v.is_playing_audio());
                }
            }
        });
        view.connect_estimated_load_progress_notify({
            let me = me.clone();
            move |v| {
                if let Some(t) = me.upgrade() {
                    t.progress.set(v.estimated_load_progress());
                    t.tell(Change::Loading);
                }
            }
        });
        view.connect_is_loading_notify({
            let me = me.clone();
            move |v| {
                if let Some(t) = me.upgrade().filter(|t| t.is_current_view(v)) {
                    t.loading.set(v.is_loading());
                    t.tell(Change::Loading);
                }
            }
        });
        view.connect_load_changed({
            let me = me.clone();
            move |v, e| {
                if let Some(t) = me.upgrade().filter(|t| t.is_current_view(v)) {
                    if matches!(
                        e,
                        webkit6::LoadEvent::Started | webkit6::LoadEvent::Committed
                    ) {
                        t.advance_sleep_generation();
                    }
                    {
                        let failed = t.failure.borrow().is_some();
                        let mut wake = t.wake_state.borrow_mut();
                        if wake
                            .as_mut()
                            .is_some_and(|state| state.load_changed(v, e, failed))
                        {
                            wake.take();
                        }
                    }
                    if e == webkit6::LoadEvent::Finished {
                        t.settle_sign_in(true);
                    }
                    if e == webkit6::LoadEvent::Committed {
                        t.reader.set(false);
                        // The page is going: the frames that played, the
                        // quiet timer and the player's pause with it.
                        t.leaving_media();
                        t.hand_pause();
                        crate::page_drafts::committed(&t.id);
                        // The page that asked for your camera, where you are
                        // or its cookies has gone: its question goes with it
                        // (Browser.cancelDisplay).
                        crate::windows::settle_questions(&t.id);
                        // The size this site was last read at (Tab.
                        // applyRememberedZoom).
                        t.apply_remembered_zoom();
                        *t.field.borrow_mut() = None;
                        *t.committed.borrow_mut() = v.uri().map(|s| s.to_string());
                        *t.failure.borrow_mut() = None;
                        // A new page: what it was refused goes with it.
                        t.blocked_popups.borrow_mut().clear();
                    }
                }
            }
        });
        // The page's process went away (WebKitGTK's web-process-terminated,
        // upstream's webContentProcessDidTerminate): made again while that
        // is still worth it, and only now if the tab is the one on screen —
        // one behind is marked stale and loaded when you come back to it
        // (Tab.recoverFromCrash, revive).
        view.connect_web_process_terminated({
            let me = me.clone();
            move |v, reason| {
                let Some(t) = me.upgrade().filter(|t| t.is_current_view(v)) else {
                    return;
                };
                t.clear_sleep_state();
                t.advance_sleep_generation();
                let said = match reason {
                    webkit6::WebProcessTerminationReason::ExceededMemoryLimit => {
                        "This page kept running out of memory."
                    }
                    _ => "This page kept crashing.",
                };
                if v.is_mapped() {
                    t.recover_from_crash(Some(said));
                } else {
                    t.stale.set(true);
                }
            }
        });
        view.connect_load_failed({
            let me = me.clone();
            move |v, _, uri, err| {
                if let Some(t) = me.upgrade().filter(|t| t.is_current_view(v))
                    && !err.matches(webkit6::NetworkError::Cancelled)
                {
                    *t.failure.borrow_mut() = Some(err.message().to_string());
                    *t.address.borrow_mut() = Some(uri.to_string());
                    t.tell(Change::Address);
                    // The stage's own failure covers the page; WebKit's
                    // error page, white in every look, isn't loaded.
                    return true;
                }
                false
            }
        });
        let me2 = self.me.borrow().clone();
        view.connect_decide_policy(move |v, decision, kind| {
            let Some(t) = me2.upgrade().filter(|t| t.is_current_view(v)) else {
                return false;
            };
            if kind == webkit6::PolicyDecisionType::NavigationAction {
                // Policy can arrive before the URI or load-state signals.
                // Invalidate any sleep probe before this request proceeds.
                t.advance_sleep_generation();
                let action = decision
                    .downcast_ref::<webkit6::NavigationPolicyDecision>()
                    .and_then(|decision| decision.navigation_action());
                let request = action.as_ref().and_then(|action| action.request());
                let is_form = action.as_ref().is_some_and(|action| {
                    matches!(
                        action.navigation_type(),
                        webkit6::NavigationType::FormSubmitted
                            | webkit6::NavigationType::FormResubmitted
                    )
                });
                if is_form || !request.as_ref().is_some_and(is_replayable_request) {
                    t.replay_history.set(ReplayHistory::Protected);
                }
                if let Some(uri) = request.and_then(|request| request.uri()) {
                    t.arm(Some(&uri));
                }
            } else if kind == webkit6::PolicyDecisionType::Response
                && let Some(response) = decision.downcast_ref::<webkit6::ResponsePolicyDecision>()
                && response.is_main_frame_main_resource()
                && t.replay_history.get() != ReplayHistory::Protected
            {
                t.replay_history.set(
                    if response
                        .request()
                        .as_ref()
                        .is_some_and(is_replayable_request)
                    {
                        ReplayHistory::GetOnly
                    } else {
                        ReplayHistory::Protected
                    },
                );
            }
            false
        });
        view.set_is_muted(self.muted.get());
        // Settings is a page that talks back (settings.rs), only from search://.
        self.content
            .register_script_message_handler("searchSettings", None);
        let v = view.downgrade();
        self.content
            .connect_script_message_received(Some("searchSettings"), move |_, value| {
                let ours = v
                    .upgrade()
                    .and_then(|v| v.uri())
                    .is_some_and(|u| u.starts_with("search://"));
                if ours {
                    // What Settings is told back: a line of script run in
                    // the page (a key box's note, shortcuts_page.rs).
                    if let Some(js) = crate::settings::told(&value.to_str()) {
                        if let Some(v) = v.upgrade() {
                            v.evaluate_javascript(
                                &js,
                                None,
                                None,
                                gtk::gio::Cancellable::NONE,
                                |_| {},
                            );
                        }
                    }
                }
            });
    }

    pub fn title(&self) -> String {
        self.title.borrow().clone()
    }
    pub fn address(&self) -> Option<String> {
        self.address.borrow().clone()
    }
    /// The address of the page actually on screen.
    pub fn page_address(&self) -> Option<String> {
        self.committed.borrow().clone().or_else(|| self.address())
    }

    /// How much bigger the page is drawn. Not a glass over the rendered page
    /// — the page is laid out again at this size, so text stays as sharp at
    /// 200% as it was at 100% (Tab.zoom).
    pub fn zoom(&self) -> f64 {
        self.built().map(|v| v.zoom_level()).unwrap_or(1.0)
    }

    /// The size every site starts at: Settings › Appearance › Page zoom
    /// (Tab.defaultZoom).
    pub fn default_zoom() -> f64 {
        crate::prefs::with(|p| p.page_zoom())
    }

    /// Drawn at `value`, within what a page may be drawn at, and kept for
    /// the site (Tab.magnify(to:)).
    pub fn magnify_to(&self, value: f64) {
        let Some(view) = self.built() else { return };
        let wanted = value.clamp(0.4, 3.0);
        if (wanted - view.zoom_level()).abs() <= 0.004 {
            return;
        }
        view.set_zoom_level(wanted);
        self.remember_zoom();
        self.tell(Change::Address);
    }

    /// ⌘+ and ⌘−: a step bigger or smaller (Tab.magnify(by:)).
    pub fn magnify_by(&self, factor: f64) {
        self.magnify_to(self.zoom() * factor);
    }

    /// ⌘0: back to the size every site starts at (Tab.resetZoom).
    pub fn reset_zoom(&self) {
        self.magnify_to(Self::default_zoom());
    }

    /// The size this site is read at, kept under its host; the usual size
    /// keeps nothing, so changing the default moves every site that was
    /// never set by hand. Never for a private tab, whose reading says no
    /// more than its history does (Tab.rememberZoom).
    pub fn remember_zoom(&self) {
        if self.shy {
            return;
        }
        let Some(host) = self
            .address()
            .and_then(|a| url::Url::parse(&a).ok())
            .and_then(|u| u.host_str().map(String::from))
        else {
            return;
        };
        let key = format!("zoom.{host}");
        let s = crate::store::settings();
        let zoom = self.zoom();
        if (zoom - Self::default_zoom()).abs() < 0.01 {
            s.remove(&key);
        } else {
            s.set(&key, zoom);
        }
    }

    /// The size this site was last read at, as its page comes in
    /// (Tab.applyRememberedZoom).
    pub fn apply_remembered_zoom(&self) {
        let Some(view) = self.built() else { return };
        let host = self
            .address()
            .and_then(|a| url::Url::parse(&a).ok())
            .and_then(|u| u.host_str().map(String::from));
        let Some(host) = host else { return };
        let kept = crate::store::settings()
            .object(&format!("zoom.{host}"))
            .and_then(|v| v.as_f64())
            .unwrap_or_else(Self::default_zoom);
        if (kept - view.zoom_level()).abs() <= 0.004 {
            return;
        }
        view.set_zoom_level(kept);
    }

    /// The page's process went away: made again, unless it has gone too
    /// often lately — twice in a minute is where upstream stops, and then
    /// the failure stands over the page rather than a loop of reloads
    /// (Tab.recoverFromCrash, CrashCount).
    pub fn recover_from_crash(&self, reason: Option<&str>) -> bool {
        let Some(address) = self.address() else {
            return false;
        };
        if !self.crashes.borrow_mut().another(now_seconds()) {
            *self.failure.borrow_mut() =
                Some(reason.unwrap_or("This page kept crashing.").to_string());
            self.tell(Change::Address);
            return false;
        }
        *self.failure.borrow_mut() = None;
        if let Some(view) = self.built() {
            view.load_uri(&address);
        }
        true
    }

    /// Set when the page's process went away while nobody was looking at the
    /// tab: coming back to it loads the page again rather than showing the
    /// white that is left (Tab.stale, revive).
    pub fn revive(&self) {
        if !self.stale.replace(false) {
            return;
        }
        self.recover_from_crash(None);
    }

    /// The page committed in this tab, if one ever was (Tab.committed).
    pub fn committed_page(&self) -> Option<String> {
        self.committed.borrow().clone()
    }

    /// The tab names no page at all: nothing in the field, no mark
    /// (Tab.forget). A tab forgotten is not offered back by ⇧⌘T either.
    pub fn forget(&self) {
        self.clear_sleep_state();
        self.advance_sleep_generation();
        *self.address.borrow_mut() = None;
        *self.icon.borrow_mut() = None;
        self.tell(Change::Address);
    }

    /// Where the tab's page comes from, as said at rest: the address while it
    /// has no page, the page committed once it has.
    pub fn rest_address(&self) -> Option<String> {
        // One of Search's own pages has no address of its own upstream
        // (Tab.page with address nil): nothing to say at rest.
        if self.page().is_some() {
            return None;
        }
        // A load that failed before arriving: where it was going (upstream's
        // failedAt), which is still the address here.
        if self.built().is_none() || self.failure.borrow().is_some() {
            self.address()
        } else {
            self.committed.borrow().clone()
        }
    }

    /// The native page this tab shows, if it shows one.
    pub fn page(&self) -> Option<crate::internal_pages::InternalPage> {
        self.address()
            .and_then(|a| crate::internal_pages::InternalPage::from_url(&a))
            .filter(|p| p.native())
    }

    /// Tab.isWeb: a web page in it. Search's own pages keep their
    /// search:// address here, where upstream keeps none.
    pub fn is_web(&self) -> bool {
        self.address
            .borrow()
            .as_deref()
            .is_some_and(|a| !a.starts_with("search://"))
    }
    pub fn is_blank(&self) -> bool {
        self.address.borrow().is_none()
    }
    /// Where an asleep tab will go when woken (Tab.pending).
    pub fn pending(&self) -> Option<String> {
        self.pending.borrow().clone()
    }
    pub fn asleep(&self) -> bool {
        self.pending.borrow().is_some()
    }

    /// At its pinned page: a pin, asleep, at its home.
    pub fn at_pinned_page(&self) -> bool {
        let (Some(home), Some(addr)) = (self.home.borrow().clone(), self.address()) else {
            return false;
        };
        self.pin.borrow().is_some() && self.asleep() && same_page(&home, &addr)
    }

    /// What the tab says: the name you gave it, else the page's title, else
    /// its address, else New Tab.
    pub fn label(&self) -> String {
        if let Some(n) = self.name.borrow().as_ref().filter(|n| !n.is_empty()) {
            return n.clone();
        }
        let title = self.title();
        if !title.is_empty() {
            return title;
        }
        // A pin at the page it was pinned at, with nothing from the page
        // yet: its own title (Tab.label's pinTitle).
        if self.at_pinned_page()
            && let Some(kept) = self.pin_title.borrow().as_ref().filter(|t| !t.is_empty())
        {
            return kept.clone();
        }
        if let Some(a) = self.address() {
            return address::pretty(&a);
        }
        "New Tab".into()
    }

    /// The letter a pinned tab is reduced to, and what a tab shows in place
    /// of an icon it doesn't have yet.
    pub fn monogram(&self) -> String {
        monogram_for(self.address().as_deref())
    }

    /// Goes somewhere: the page is built if it wasn't, and opens the address.
    pub fn go(&self, url: &str) {
        self.clear_sleep_state();
        self.advance_sleep_generation();
        // You went somewhere yourself: a certificate you cancelled on the
        // page before is asked about again here (ClientCertificates.swift,
        // `forgetCertificates`). What was chosen is kept.
        crate::client_certificates::drop_asks(&self.id);
        crate::client_certificates::declined_no_more(&self.id);
        *self.address.borrow_mut() = Some(url.to_string());
        *self.title.borrow_mut() = String::new();
        *self.failure.borrow_mut() = None;
        *self.icon.borrow_mut() = None;
        *self.pending.borrow_mut() = None;
        self.insecure_content.set(false);
        // One of Search's own pages drawn natively: the tab holds no web
        // view while it shows one (InternalPages.swift).
        if let Some(page) =
            crate::internal_pages::InternalPage::from_url(url).filter(|p| p.native())
        {
            *self.title.borrow_mut() = page.title().to_string();
            *self.built.borrow_mut() = None;
            self.tell(Change::Address);
            self.tell(Change::Title);
            return;
        }
        self.tell(Change::Address);
        self.tell(Change::Title);
        let view = self.web();
        let url = url.to_string();
        // Whether this site may play sound by itself, decided as the page
        // loads, as WebKit decides it (Tab.swift's Autoplay).
        if let Some(settings) = webkit6::prelude::WebViewExt::settings(&view) {
            use webkit6::prelude::SettingsExt;
            settings.set_media_playback_requires_user_gesture(autoplay::requires_gesture(
                Some(&url),
                self.shy,
            ));
        }
        crate::shield::when_ready(move || load_and_verify(&view, &url));
    }

    /// The same page, moved to one of its own sections: Settings › Privacy
    /// chosen in the window writes `search://settings/privacy` into the
    /// address, so the field, the session entry and a tab brought back next
    /// time all say which section it was left on (Browser.settingsMoved).
    /// The panel on screen is left alone — it moved itself, and `go` would
    /// have it drawn again from nothing.
    pub fn moved_to(&self, url: &str) {
        if self.address().as_deref() == Some(url) {
            return;
        }
        self.clear_sleep_state();
        self.advance_sleep_generation();
        *self.address.borrow_mut() = Some(url.to_string());
        if let Some(page) =
            crate::internal_pages::InternalPage::from_url(url).filter(|p| p.native())
        {
            *self.title.borrow_mut() = page.title().to_string();
        }
        self.tell(Change::Address);
        self.tell(Change::Title);
    }

    /// Brought back from the last session: its address and title, loaded when
    /// it is first shown.
    pub fn restore(&self, url: &str, title: &str, name: Option<String>) {
        self.clear_sleep_state();
        self.advance_sleep_generation();
        *self.address.borrow_mut() = Some(url.to_string());
        *self.title.borrow_mut() = title.to_string();
        *self.name.borrow_mut() = name;
        *self.pending.borrow_mut() = Some(url.to_string());
    }

    /// A page loaded and its title in, without a web view to load it: for
    /// tests, which have no network and no page to tell them a title.
    #[cfg(test)]
    pub(crate) fn pretend_loaded(&self, url: &str, title: &str) {
        *self.address.borrow_mut() = Some(url.to_string());
        *self.title.borrow_mut() = title.to_string();
        *self.pending.borrow_mut() = None;
    }

    /// Put to rest at its home (a pin) or where it is: the page goes, the
    /// address stays, and it loads again when shown.
    pub fn rest(&self, home: Option<&str>) {
        let Some(url) = home.map(String::from).or_else(|| self.address()) else {
            return;
        };
        if let Some(h) = home
            && self.address().as_deref() != Some(h)
        {
            *self.address.borrow_mut() = Some(h.to_string());
            *self.title.borrow_mut() = url::Url::parse(h)
                .ok()
                .and_then(|u| u.host_str().map(String::from))
                .unwrap_or_default();
        }
        *self.pending.borrow_mut() = Some(url);
        // Put away or put down: what it was asked is taken down and
        // answered with nothing sent. What it cancelled stays cancelled.
        crate::client_certificates::drop_asks(&self.id);
        self.discard();
        self.tell(Change::Address);
    }

    fn is_current_view(&self, view: &webkit6::WebView) -> bool {
        self.built.borrow().as_ref() == Some(view)
    }

    fn advance_sleep_generation(&self) {
        self.sleep_generation
            .set(self.sleep_generation.get().wrapping_add(1));
    }

    pub(crate) fn sleep_generation(&self) -> u64 {
        self.sleep_generation.get()
    }

    pub(crate) fn clear_sleep_state(&self) {
        self.wake_state.borrow_mut().take();
    }

    /// Commit a validated sleep ticket on the GTK thread. A tab stays awake
    /// unless its original view has bounded state that can be replayed.
    pub(crate) fn sleep_if_restorable(
        &self,
        view: &webkit6::WebView,
        scroll: Option<(f64, f64)>,
    ) -> bool {
        if self.shy
            || self.stale.get()
            || self.reader.get()
            || self.failure.borrow().is_some()
            || self.pending.borrow().is_some()
            || self.wake_state.borrow().is_some()
            || self.replay_history.get() != ReplayHistory::GetOnly
            || !self.is_current_view(view)
            || view.is_loading()
        {
            return false;
        }
        let Some(url) = self
            .address()
            .filter(|url| view.uri().as_deref() == Some(url.as_str()))
        else {
            return false;
        };
        let Some(state) = WakeState::capture(view, &self.space.borrow(), &url, scroll) else {
            return false;
        };
        *self.pending.borrow_mut() = Some(url);
        *self.wake_state.borrow_mut() = Some(state);
        self.retire_built_view(crate::browser::retire_sleep_view);
        true
    }

    /// Moved to another space (Browser's Move to Space, Move Group to
    /// Space): its page is made again with that space's sign-ins, where
    /// it had some of its own. Its address is kept, and the page is built
    /// again when the tab is next shown (Tab.rehome).
    pub fn rehome(&self, space: &str) {
        if self.shy || *self.space.borrow() == space {
            return;
        }
        self.clear_sleep_state();
        self.advance_sleep_generation();
        let same = crate::web::session(&self.space.borrow()) == crate::web::session(space);
        *self.space.borrow_mut() = space.to_string();
        if same {
            return;
        }
        if self.built.borrow().is_some() {
            // Upstream keeps the page's interactionState; WebKitGTK has
            // no such thing, so the address is what comes back.
            *self.pending.borrow_mut() = self.address();
            self.discard();
        }
    }

    pub(crate) fn discard(&self) {
        self.clear_sleep_state();
        self.retire_built_view(crate::browser::retire_view);
    }

    fn retire_built_view(&self, retire: fn(webkit6::WebView)) {
        self.advance_sleep_generation();
        let built = self.built.borrow_mut().take();
        // The page goes: the frames that played, the quiet timer and the
        // player's pause with it (MediaKeys.leaving, Player.swift).
        self.leaving_media();
        self.hand_pause();
        self.noisy.set(false);
        self.playing_video.set(false);
        self.recording.set(false);
        // Quiet now, so the player's row lets it go (Browser.heard).
        self.tell(Change::Playing);
        // The browser defers GTK detachment until after the redraw.
        if let Some(v) = built {
            retire(v);
        }
        self.tell(Change::Built);
    }

    /// The page's scripts for where it is going (upstream's `arm(hiding:)`):
    /// the picker, YouTube's, and what is hidden on that site.
    pub fn arm(&self, url: Option<&str>) {
        let host = crate::curtain::host(url.or(self.address().as_deref()));
        let css = crate::curtain::with(|c| c.css(host.as_deref(), None));
        let style = crate::site_styles::with(|s| s.css(host.as_deref())).unwrap_or_default();
        let key = format!(
            "{}|{}|{}",
            host.clone().unwrap_or_default(),
            css.len(),
            style.len()
        );
        if self.armed.borrow().as_deref() == Some(key.as_str()) {
            return;
        }
        *self.armed.borrow_mut() = Some(key);
        let c = &self.content;
        // Only the ones put here: the extensions' content scripts are on the
        // same manager, and stay (Controller.put_scripts).
        let mut own = self.scripts.borrow_mut();
        for script in own.drain(..) {
            c.remove_script(&script);
        }
        let mut add = |script: webkit6::UserScript| {
            c.add_script(&script);
            own.push(script);
        };
        let search = |src: &str, main: bool| {
            webkit6::UserScript::for_world(
                src,
                if main {
                    webkit6::UserContentInjectedFrames::TopFrame
                } else {
                    webkit6::UserContentInjectedFrames::AllFrames
                },
                webkit6::UserScriptInjectionTime::Start,
                crate::web::WORLD,
                &[],
                &[],
            )
        };
        // At the start, so its pageshow runs ahead of the page's own
        // (see kept_scroll.rs).
        add(search(crate::kept_scroll::SCRIPT, true));
        add(search(&crate::curtain::picker(), true));
        add(search(crate::page_drafts::SCRIPT, false));
        add(search(crate::float::WATCH, false));
        add(crate::popup_gesture::user_script());
        add(crate::pointer_lock::user_script());
        // Whether a sideways swipe here would scroll something, asked of
        // every frame (Swipe.watch).
        add(search(crate::swipe::WATCH, false));
        // What plays here, and what is paused and may be muted once the tab
        // has been quiet (MediaKeys.watch).
        add(search(crate::media_keys::SCRIPT, false));
        add(webkit6::UserScript::for_world(
            crate::forms::SCRIPT,
            webkit6::UserContentInjectedFrames::AllFrames,
            webkit6::UserScriptInjectionTime::End,
            crate::web::WORLD,
            &[],
            &[],
        ));
        add(webkit6::UserScript::new(
            crate::forms::WITHOUT_PASSKEYS,
            webkit6::UserContentInjectedFrames::AllFrames,
            webkit6::UserScriptInjectionTime::Start,
            &[],
            &[],
        ));
        for s in crate::you_tube_ads::scripts(host.as_deref()) {
            add(s);
        }
        // The store's own pages, mended (StoreRelay.script): every page,
        // the main frame, and it returns at once anywhere but the store.
        add(search(crate::store_relay::SCRIPT, true));
        if let Some(d) = crate::dusk::script(host.as_deref()) {
            add(search(&d, false));
        }
        if !css.is_empty() {
            add(search(&crate::curtain::style(&css), true));
        }
        // Your own style for this site, last in the document once there is
        // one (see site_styles.rs).
        if !style.is_empty() {
            add(search(&crate::site_styles::script(&style), true));
        }
        if crate::auto_scroll::on() {
            add(webkit6::UserScript::for_world(
                crate::auto_scroll::SCRIPT,
                webkit6::UserContentInjectedFrames::TopFrame,
                webkit6::UserScriptInjectionTime::End,
                crate::web::WORLD,
                &[],
                &[],
            ));
        }
        // Fill in your contact details is on: the form script looks at boxes
        // for your card. Off, it doesn't, and costs the pages nothing
        // (FormRelay.contactsOn).
        if crate::prefs::with(|p| p.fills_contacts()) {
            add(webkit6::UserScript::for_world(
                crate::me_card::ON,
                webkit6::UserContentInjectedFrames::TopFrame,
                webkit6::UserScriptInjectionTime::Start,
                crate::web::WORLD,
                &[],
                &[],
            ));
        }
        // Space and the arrows on a video's own controls (VideoKeys).
        if crate::video_keys::on() {
            add(webkit6::UserScript::for_world(
                crate::video_keys::SCRIPT,
                webkit6::UserContentInjectedFrames::TopFrame,
                webkit6::UserScriptInjectionTime::End,
                crate::web::WORLD,
                &[],
                &[],
            ));
        }
        crate::shield::tune(c, host.as_deref());
    }

    fn hear_veils(&self) {
        let me = self.me.borrow().clone();
        self.content
            .connect_script_message_received(Some("officeVeil"), move |_, value| {
                let Some(t) = me.upgrade() else { return };
                let Ok(body) = serde_json::from_str::<serde_json::Value>(
                    &value.to_json(0).map(|s| s.to_string()).unwrap_or_default(),
                ) else {
                    return;
                };
                // The window this tab is in: a private tab's picks are
                // its own, and what is said belongs to its window
                // (Browser.onVeil, onPickEnd).
                let browser = crate::windows::all()
                    .into_iter()
                    .find(|w| w.browser.tab(&t.id).is_some())
                    .map(|w| w.browser.clone());
                match crate::curtain::read_message(&body) {
                    Some(crate::curtain::Said::Picked(veil)) => {
                        let Some(host) = crate::curtain::host(t.address().as_deref()) else {
                            return;
                        };
                        match browser {
                            Some(b) => b.picked_veil(&t, veil, &host),
                            None => {
                                crate::curtain::with(|c| c.hide(veil, &host));
                                t.apply_veils();
                            }
                        }
                    }
                    Some(crate::curtain::Said::Ended) => {
                        if let Some(b) = browser {
                            b.picking_ended(&t.id);
                        }
                        t.tell(Change::Picking)
                    }
                    Some(crate::curtain::Said::Trouble(_)) | None => {}
                }
            });
    }

    /// What the page said of its media: whether a video of its own plays,
    /// and which frames below it have played (MediaKeys.swift).
    fn hear_media(&self) {
        let me = self.me.borrow().clone();
        self.content.connect_script_message_received(
            Some(crate::media_keys::NAME),
            move |_, value| {
                let Some(t) = me.upgrade() else { return };
                crate::media_keys::said(&t, &value.to_str());
            },
        );
    }

    /// What the page said of a sideways swipe: free, or taken by the page
    /// (Swipe.watch, through ScrollRelay's `side`).
    fn hear_scroll(&self) {
        let me = self.me.borrow().clone();
        self.content
            .connect_script_message_received(Some(crate::swipe::NAME), move |_, value| {
                let Some(t) = me.upgrade() else { return };
                let Ok(body) = serde_json::from_str::<serde_json::Value>(
                    &value.to_json(0).map(|s| s.to_string()).unwrap_or_default(),
                ) else {
                    return;
                };
                if let Some(side) = body.get("side").and_then(|s| s.as_str()) {
                    crate::swipe::answered(&t.id, side == "free");
                }
            });
    }

    fn hear_dusk(&self) {
        let me = self.me.borrow().clone();
        self.content
            .connect_script_message_received(Some(crate::dusk::NAME), move |_, value| {
                let Some(t) = me.upgrade() else { return };
                let Ok(body) = serde_json::from_str::<serde_json::Value>(
                    &value.to_json(0).map(|s| s.to_string()).unwrap_or_default(),
                ) else {
                    return;
                };
                if let (Some(host), Some(dark)) = (
                    crate::curtain::host(t.address().as_deref()),
                    body.get("dark").and_then(|d| d.as_bool()),
                ) {
                    crate::dusk::saw(&host, dark);
                }
            });
    }

    /// What a store page says: its "Add to Search" pressed, or its button
    /// put in place (StoreRelay.userContentController).
    fn hear_store(&self) {
        let me = self.me.borrow().clone();
        self.content.connect_script_message_received(
            Some(crate::store_relay::NAME),
            move |_, value| {
                let Some(t) = me.upgrade() else { return };
                let Ok(body) = serde_json::from_str::<serde_json::Value>(
                    &value.to_json(0).map(|s| s.to_string()).unwrap_or_default(),
                ) else {
                    return;
                };
                match crate::store_relay::read_message(&body) {
                    Some(crate::store_relay::Said::Add) => {
                        if let Some(b) = crate::windows::all()
                            .into_iter()
                            .find(|w| w.browser.tab(&t.id).is_some())
                            .map(|w| w.browser.clone())
                        {
                            b.add_from_store(&t);
                        }
                    }
                    // The button is in place: this page is ours to tell.
                    Some(crate::store_relay::Said::Placed(_)) => {
                        if let Some(b) = crate::windows::all()
                            .into_iter()
                            .find(|w| w.browser.tab(&t.id).is_some())
                            .map(|w| w.browser.clone())
                        {
                            b.tell_store(&t);
                        }
                    }
                    None => {}
                }
            },
        );
    }

    /// ⇧⌘D: this site darkened or not, from now on.
    /// The page follows the darkening as it now stands (Browser.redusk):
    /// used when ⌥⇧⌘D pauses it for every page at once.
    pub fn redusk(&self) {
        let Some(host) = crate::curtain::host(self.address().as_deref()) else {
            return;
        };
        if crate::dusk::wanted(Some(&host)) {
            if let Some(d) = crate::dusk::script(Some(&host)) {
                self.in_search(&d);
            }
        } else {
            self.in_search(crate::dusk::LET_GO);
        }
    }

    pub fn toggle_dusk(&self) {
        let Some(host) = crate::curtain::host(self.address().as_deref()) else {
            return;
        };
        let on = !crate::dusk::wanted(Some(&host));
        crate::dusk::choose(on, &host);
        *self.armed.borrow_mut() = None;
        self.arm(None);
        if on {
            if let Some(d) = crate::dusk::script(Some(&host)) {
                self.in_search(&d);
            }
        } else {
            self.in_search(crate::dusk::LET_GO);
        }
    }

    fn hear_forms(&self) {
        let me = self.me.borrow().clone();
        self.content
            .connect_script_message_received(Some(crate::forms::NAME), move |_, value| {
                let Some(t) = me.upgrade() else { return };
                let Ok(body) = serde_json::from_str::<serde_json::Value>(
                    &value.to_json(0).map(|s| s.to_string()).unwrap_or_default(),
                ) else {
                    return;
                };
                if std::env::var_os("SEARCH_TRACE").is_some() {
                    eprintln!("forms: {body}");
                }
                match crate::forms::read(&body) {
                    Some(crate::forms::Said::Submit { user, password }) => {
                        t.sent_sign_in(&user, &password)
                    }
                    Some(crate::forms::Said::Name(user)) => t.gave_name(&user),
                    Some(crate::forms::Said::Settled) => t.settle_sign_in(false),
                    Some(crate::forms::Said::Focus {
                        rect,
                        passwords,
                        name,
                        wide,
                        contact,
                        box_,
                        ..
                    }) => {
                        *t.field.borrow_mut() = rect.filter(|_| passwords || contact.is_some());
                        t.field_says.set((passwords, name, wide));
                        // A box for a detail of yours rather than a sign-in's.
                        *t.field_contact.borrow_mut() = match (contact, box_) {
                            (Some(kind), Some(box_)) if rect.is_some() => Some((kind, box_)),
                            _ => None,
                        };
                        t.tell(Change::Field);
                    }
                    _ => {}
                }
            });
    }

    fn gave_name(&self, user: &str) {
        let Some(host) = self.page_host() else { return };
        if user.is_empty() || user.chars().count() > 256 {
            return;
        }
        *self.named.borrow_mut() = Some((
            crate::vault::registrable(&host),
            user.to_string(),
            crate::session::now(),
        ));
    }

    pub(crate) fn given_name(&self) -> Option<String> {
        let (site, user, at) = self.named.borrow().clone()?;
        let host = self.page_host()?;
        (crate::session::now() - at < 300.0 && crate::vault::registrable(&host) == site)
            .then_some(user)
    }

    pub fn page_host(&self) -> Option<String> {
        url::Url::parse(&self.page_address()?)
            .ok()?
            .host_str()
            .map(|h| h.to_lowercase())
    }

    fn sent_sign_in(&self, user: &str, password: &str) {
        let Some(host) = self.page_host() else { return };
        let bare = host.strip_prefix("www.").unwrap_or(&host).to_string();
        let user = if user.is_empty() {
            self.given_name().unwrap_or_default()
        } else {
            user.to_string()
        };
        let clear = self.page_address().is_some_and(|a| a.starts_with("http:"));
        *self.sent.borrow_mut() = Some((
            bare,
            user,
            password.to_string(),
            clear,
            crate::session::now(),
        ));
    }

    /// A sign-in that was sent, offered for saving once it has worked: the
    /// page moved on and has no password box any more.
    pub fn settle_sign_in(&self, navigated: bool) {
        let Some(sent) = self.sent.borrow().clone() else {
            return;
        };
        if crate::session::now() - sent.4 >= 45.0 {
            *self.sent.borrow_mut() = None;
            return;
        }
        if !navigated {
            let me = self.me.borrow().clone();
            let stamp = sent.4;
            gtk::glib::timeout_add_local_once(std::time::Duration::from_millis(1500), move || {
                if let Some(t) = me.upgrade()
                    && t.sent.borrow().as_ref().is_some_and(|s| s.4 == stamp)
                {
                    t.settle_sign_in(true);
                }
            });
            return;
        }
        let Some(view) = self.built() else { return };
        let me = self.me.borrow().clone();
        view.evaluate_javascript(
            "!!(window.__officeForms && window.__officeForms.hasPassword())",
            Some(crate::web::WORLD),
            None,
            gtk::gio::Cancellable::NONE,
            move |r| {
                let Some(t) = me.upgrade() else { return };
                if r.ok().is_some_and(|v| v.to_boolean()) {
                    return;
                }
                let Some((host, user, password, clear, _)) = t.sent.borrow_mut().take() else {
                    return;
                };
                *t.named.borrow_mut() = None;
                *t.credentials.borrow_mut() =
                    crate::forms::offer_for(&host, &user, &password, clear);
                t.tell(Change::Offer);
            },
        );
    }

    /// A first step's name box: the name alone (Tab.fillName).
    pub fn fill_name(&self, user: &str) {
        let Some(view) = self.built() else { return };
        let args = gtk::glib::VariantDict::new(None);
        args.insert("user", user);
        view.call_async_javascript_function(
            "return window.__officeForms ? window.__officeForms.name(user) : false",
            Some(&args.end()),
            Some(crate::web::WORLD),
            None,
            gtk::gio::Cancellable::NONE,
            |_| {},
        );
    }

    /// Fills a saved account into the page's sign-in box.
    pub fn fill(&self, user: &str, password: &str) {
        let Some(view) = self.built() else { return };
        let args = gtk::glib::VariantDict::new(None);
        args.insert("user", user);
        args.insert("password", password);
        view.call_async_javascript_function(
            "return window.__officeForms ? window.__officeForms.fill(user, password) : false",
            Some(&args.end()),
            Some(crate::web::WORLD),
            None,
            gtk::gio::Cancellable::NONE,
            |_| {},
        );
    }

    /// Your card's details, picked from under a box for one, into the boxes
    /// of its form: `fields` by kind, as autocomplete names them. `alone`:
    /// the box with the caret only, not the rest of its form. `box_`: the
    /// page's number for the box the list hung from. `page`: the page the
    /// list was made for, whose origin, port and all, the page has to still
    /// be. `flash`: the boxes it fills flash in the accent colour
    /// (Tab.fillContact).
    pub fn fill_contact(
        &self,
        fields: &serde_json::Value,
        alone: bool,
        box_: Option<i64>,
        page: Option<&str>,
        flash: bool,
    ) {
        let Some(view) = self.built() else { return };
        let origin = match page {
            Some(p) => match crate::me_card::origin_of(p) {
                Some(o) => o,
                None => return,
            },
            None => String::new(),
        };
        let args = gtk::glib::VariantDict::new(None);
        args.insert("origin", origin);
        args.insert("card", fields.to_string());
        // WebKitGTK's async-function arguments take no boolean: a number,
        // as elsewhere in these calls.
        args.insert("alone", i32::from(alone));
        args.insert("box", box_.unwrap_or(-1) as i32);
        args.insert(
            "tint",
            if flash {
                crate::me_card::tint()
            } else {
                String::new()
            },
        );
        view.call_async_javascript_function(
            "if (origin && location.origin !== origin) return false;\n\
             return !!(window.__officeForms && window.__officeForms.contact(\n\
               JSON.parse(card), !!alone, box < 0 ? null : box, tint || null) > 0);",
            Some(&args.end()),
            Some(crate::web::WORLD),
            None,
            gtk::gio::Cancellable::NONE,
            |r| {
                if std::env::var_os("SEARCH_TRACE").is_some() {
                    eprintln!(
                        "fill_contact: {:?}",
                        r.map(|v| v.to_str()).map_err(|e| e.to_string())
                    );
                }
            },
        );
    }

    /// The next document's scripts made again (a switch they depend on changed).
    pub fn rearm(&self) {
        *self.armed.borrow_mut() = None;
        self.arm(None);
    }

    /// What is hidden on this site, put on the page now.
    pub fn apply_veils(&self) {
        let host = crate::curtain::host(self.address().as_deref());
        let css = crate::curtain::with(|c| c.css(host.as_deref(), None));
        *self.armed.borrow_mut() = None;
        self.arm(None);
        self.in_search(&crate::curtain::style(&css));
    }

    /// After a veil was taken back: the page drawn again without it.
    pub fn reload_veils(&self) {
        *self.armed.borrow_mut() = None;
        self.arm(None);
        if let Some(v) = self.built() {
            v.reload();
        }
    }

    /// Runs a script in Search's own world on the page.
    pub fn in_search(&self, js: &str) {
        if let Some(v) = self.built() {
            v.evaluate_javascript(
                js,
                Some(crate::web::WORLD),
                None,
                gtk::gio::Cancellable::NONE,
                |r| {
                    if std::env::var_os("SEARCH_TRACE").is_some()
                        && let Err(e) = r
                    {
                        eprintln!("in search: {}", e.message());
                    }
                },
            );
        }
    }

    /// Whether what was picked is still in front of you (Tab.stillShows):
    /// a rule the page outranks hides nothing, and is neither kept nor
    /// listed.
    pub fn still_shows(&self, selector: &str, then: impl FnOnce(bool) + 'static) {
        let Some(view) = self.built() else {
            return then(false);
        };
        let args = gtk::glib::VariantDict::new(None);
        args.insert("selector", selector);
        view.call_async_javascript_function(
            "try {\n  var el = document.querySelector(selector);\n  return !!el && getComputedStyle(el).display !== 'none';\n} catch (e) { return false; }",
            Some(&args.end()),
            Some(crate::web::WORLD),
            None,
            gtk::gio::Cancellable::NONE,
            move |r| then(r.ok().and_then(|v| v.to_boolean().into()).unwrap_or(false)),
        );
    }

    /// ⇧⌘H: the picker on, or off.
    pub fn start_picking(&self) {
        self.picking.set(true);
        self.in_search("window.__officeVeil && window.__officeVeil.on()");
    }
    pub fn stop_picking(&self) {
        self.picking.set(false);
        self.in_search("window.__officeVeil && window.__officeVeil.off()");
    }

    /// The page again, as the window's Reload does: the site card's
    /// blocker line reloads, since the blocker is decided for a page as it
    /// starts (#861).
    pub fn reload(&self) {
        if let Some(view) = self.built() {
            view.reload();
        }
    }

    /// ⇧⌘R: reading mode on (the article, under upstream's sheet), or off
    /// (the page again).
    pub fn toggle_reader(&self, done: impl FnOnce(bool) + 'static) {
        let Some(view) = self.built() else {
            return done(false);
        };
        if self.reader.get() {
            self.reader.set(false);
            view.reload();
            return done(true);
        }
        if !crate::prefs::with(|p| p.reads_twins()) {
            return self.guess_reader(done);
        }
        // Asking the site for its markdown, which can take a moment; a
        // second ⇧⌘R meanwhile is the same request, not another.
        if self.seeking_twin.get() {
            return;
        }
        self.seeking_twin.set(true);
        let me = self.me.borrow().clone();
        let page = view.uri().map(|u| u.to_string());
        let held = view.clone();
        view.call_async_javascript_function(
            crate::reader::TWIN,
            None,
            Some(crate::web::WORLD),
            None,
            gtk::gio::Cancellable::NONE,
            move |r| {
                let Some(t) = me.upgrade() else { return };
                t.seeking_twin.set(false);
                if t.built().as_ref() != Some(&held) {
                    return;
                }
                // Gone somewhere else while the twin was on its way: it
                // belongs to a page that isn't there any more, and so does
                // the guess.
                if held.uri().map(|u| u.to_string()) != page {
                    return;
                }
                let found = r
                    .ok()
                    .and_then(|v| v.to_json(0))
                    .and_then(|s| serde_json::from_str::<serde_json::Value>(s.as_str()).ok());
                let said = |key: &str| {
                    found
                        .as_ref()
                        .and_then(|f| f.get(key))
                        .and_then(|v| v.as_str())
                        .map(|s| s.to_string())
                };
                let (Some(text), Some(address)) = (said("text"), said("url")) else {
                    return t.guess_reader(done);
                };
                let twin = crate::markdown::page(&text, url::Url::parse(&address).ok().as_ref());
                if twin.html.is_empty() {
                    return t.guess_reader(done);
                }
                let from = match said("from") {
                    Some(f) if f.is_empty() => "markdown".to_string(),
                    Some(f) => format!("{f} · markdown"),
                    None => "markdown".to_string(),
                };
                let args = gtk::glib::VariantDict::new(None);
                args.insert("html", twin.html);
                args.insert(
                    "title",
                    twin.title.or_else(|| said("title")).unwrap_or_default(),
                );
                args.insert("from", from);
                args.insert("sheet", crate::reader::SHEET);
                args.insert("readerLook", crate::reader::look().raw());
                let me = t.me.borrow().clone();
                held.call_async_javascript_function(
                    &crate::reader::show(),
                    Some(&args.end()),
                    Some(crate::web::WORLD),
                    None,
                    gtk::gio::Cancellable::NONE,
                    move |r| {
                        let worked = r
                            .ok()
                            .is_some_and(|v| v.is_string() && v.to_str() == "read");
                        if let (true, Some(t)) = (worked, me.upgrade()) {
                            t.reader.set(true);
                        }
                        done(worked);
                    },
                );
            },
        );
    }

    /// Tab.guess: no twin (or none wanted) — the article found in the page
    /// itself.
    fn guess_reader(&self, done: impl FnOnce(bool) + 'static) {
        let Some(view) = self.built() else {
            return done(false);
        };
        let args = gtk::glib::VariantDict::new(None);
        args.insert("sheet", crate::reader::SHEET);
        args.insert("readerLook", crate::reader::look().raw());
        let me = self.me.borrow().clone();
        view.call_async_javascript_function(
            &crate::reader::script(),
            Some(&args.end()),
            Some(crate::web::WORLD),
            None,
            gtk::gio::Cancellable::NONE,
            move |r| {
                let worked = r
                    .ok()
                    .is_some_and(|v| v.is_string() && v.to_str() == "read");
                if let (true, Some(t)) = (worked, me.upgrade()) {
                    t.reader.set(true);
                }
                done(worked);
            },
        );
    }

    pub fn set_muted(&self, on: bool) {
        self.muted.set(on);
        if let Some(v) = self.built() {
            v.set_is_muted(on);
        }
    }

    pub fn set_pin(&self, letter: Option<String>) {
        *self.pin.borrow_mut() = letter;
        self.tell(Change::Pin);
    }

    pub fn set_name(&self, name: Option<String>) {
        *self.name.borrow_mut() = name.filter(|n| !n.trim().is_empty());
        self.tell(Change::Title);
    }

    /// The session's entry for this tab.
    pub fn entry(&self) -> session::Entry {
        session::Entry {
            url: self.address().unwrap_or_default(),
            title: self.title(),
            pin: self.pin.borrow().clone(),
            name: self.name.borrow().clone(),
            home: self.home.borrow().clone(),
            group_id: self.group_id.borrow().clone(),
            pin_id: self.pin_id.borrow().clone(),
            touched: Some(self.touched.get()),
            let_go: self.let_go.get(),
            listed: self.listed.get(),
            muted: self.muted.get(),
            // Only with Same tabs in every window on: off, the file is what
            // it always was.
            twin_id: (crate::prefs::with(|p| p.mirrors_tabs()) && self.twinnable())
                .then(|| self.twin_id.borrow().clone())
                .flatten(),
            lifted: None,
        }
    }

    pub fn from_entry(e: &session::Entry, space: &str) -> TabRef {
        let t = Tab::new(false, space);
        if !e.url.is_empty() {
            t.restore(&e.url, &e.title, e.name.clone());
        } else {
            *t.name.borrow_mut() = e.name.clone();
        }
        // Its icon before it has a page (Favicons.cached).
        if !e.url.is_empty() {
            *t.icon.borrow_mut() = crate::icons::with(|f| f.cached(Some(&e.url)));
        }
        *t.pin.borrow_mut() = e.pin.clone();
        *t.pin_id.borrow_mut() = e.pin_id.clone();
        *t.home.borrow_mut() = e.home.clone();
        *t.group_id.borrow_mut() = e.group_id.clone();
        *t.twin_id.borrow_mut() = e.twin_id.clone();
        t.listed.set(e.listed);
        t.muted.set(e.muted);
        t.let_go.set(e.let_go);
        if let Some(touched) = e.touched {
            t.touched.set(touched);
        }
        t
    }
}

fn is_replayable_request(request: &webkit6::URIRequest) -> bool {
    match request.http_method().as_deref() {
        Some("GET") => true,
        None => request.uri().as_deref() == Some("about:blank"),
        _ => false,
    }
}

/// The letter for an address: a file's name's first letter, else the host's
/// without www, else a dot.
pub fn monogram_for(address: Option<&str>) -> String {
    let Some(a) = address else {
        return "•".into();
    };
    let Ok(u) = url::Url::parse(a) else {
        return "•".into();
    };
    if u.scheme() == "file" {
        let name = u
            .path_segments()
            .and_then(|mut s| s.next_back().map(String::from))
            .unwrap_or_default();
        let name = name.trim_matches(|c| c == '/' || c == '.');
        return name
            .chars()
            .next()
            .map(|c| c.to_uppercase().to_string())
            .unwrap_or_else(|| "•".into());
    }
    let host = u.host_str().unwrap_or("").replace("www.", "");
    host.chars()
        .next()
        .map(|c| c.to_uppercase().to_string())
        .unwrap_or_else(|| "•".into())
}

/// Whether two addresses are the same page: equal but for a trailing slash
/// and the fragment.
pub fn same_page(a: &str, b: &str) -> bool {
    let norm = |s: &str| {
        let s = s.split('#').next().unwrap_or(s);
        s.trim_end_matches('/').to_lowercase()
    };
    norm(a) == norm(b)
}

/// `load_uri`, checked a moment later rather than trusted outright
/// (Tab.loadAndVerify): a load handed over right after a process died, or as
/// the very first thing a freshly-built view is asked to do, does not always
/// take — no error, no navigation, just a view that goes on sitting on
/// about:blank with nothing left to say so. Still sitting there a third of a
/// second later, it is asked once more.
pub fn load_and_verify(view: &webkit6::WebView, url: &str) {
    view.load_uri(url);
    let again = view.clone();
    let wanted = url.to_string();
    gtk::glib::timeout_add_local_once(std::time::Duration::from_millis(350), move || {
        if again.is_loading() {
            return;
        }
        let there = again.uri().map(|u| u.to_string()).unwrap_or_default();
        if there.is_empty() || there == "about:blank" {
            again.load_uri(&wanted);
        }
    });
}

/// Port of Tab.swift's `CrashCount`: a page made again after its process
/// goes, until it has gone too often to be worth it.
#[derive(Default)]
pub struct CrashCount {
    times: Vec<f64>,
}

impl CrashCount {
    /// One more death. Answers whether making the page again is still worth
    /// it: twice in a minute, and no more.
    pub fn another(&mut self, now: f64) -> bool {
        self.times.retain(|t| now - t < 60.0);
        self.times.push(now);
        self.times.len() <= 2
    }

    pub fn gave_up(&self) -> bool {
        self.times.len() > 2
    }
}

/// Seconds since the machine came up, for the counts that only measure how
/// far apart two things were.
pub fn now_seconds() -> f64 {
    crate::popup_gesture::uptime()
}

/// Same scheme, host and port (Tab.swift's url watch: `now.scheme ==
/// fresh.scheme, now.host() == fresh.host(), now.port == fresh.port`).
fn same_origin(a: &str, b: &str) -> bool {
    let (Ok(a), Ok(b)) = (url::Url::parse(a), url::Url::parse(b)) else {
        return false;
    };
    a.scheme() == b.scheme()
        && a.host_str() == b.host_str()
        && a.port_or_known_default() == b.port_or_known_default()
}

#[cfg(test)]
mod tests {
    /// Tab.swift's url watch: within the same origin (history.pushState,
    /// a fragment) the page on screen is the one at the new address, so
    /// the address line follows it; another origin waits for the commit.
    #[test]
    fn a_page_moving_within_its_origin_is_committed_there() {
        let at = "https://accounts.google.com/v3/signin/accountchooser?x=1";
        assert!(super::same_origin(
            at,
            "https://accounts.google.com/v3/signin/challenge/pwd"
        ));
        assert!(super::same_origin(
            at,
            "https://accounts.google.com/v3/signin/accountchooser?x=1#top"
        ));
        assert!(
            !super::same_origin(at, "https://www.youtube.com/"),
            "another host"
        );
        assert!(
            !super::same_origin(at, "http://accounts.google.com/"),
            "another scheme"
        );
        assert!(
            !super::same_origin("http://localhost:3000/", "http://localhost:5173/"),
            "another port"
        );
        assert!(!super::same_origin("not a url", "https://a.com/"));
    }

    use super::*;

    /// A page made again after its process goes, twice in a minute and no
    /// more (Tab.CrashCount).
    #[test]
    fn a_page_is_made_again_until_it_keeps_crashing() {
        let mut c = CrashCount::default();
        assert!(c.another(10.0), "the first death: made again");
        assert!(c.another(20.0), "the second: made again");
        assert!(
            !c.another(30.0),
            "the third in a minute: the failure stands"
        );
        assert!(c.gave_up());
        // A minute of quiet, and it is worth trying again.
        assert!(c.another(200.0));
        assert!(!c.gave_up());
    }
    #[test]
    fn monograms() {
        assert_eq!(monogram_for(Some("https://www.github.com/x")), "G");
        assert_eq!(monogram_for(Some("file:///home/me/.notes.txt")), "N");
        assert_eq!(monogram_for(None), "•");
    }

    #[test]
    fn same_pages() {
        assert!(same_page("https://a.com/", "https://A.com#top"));
        assert!(!same_page("https://a.com/x", "https://a.com/y"));
    }

    /// The size a site is read at is kept under its host, and the usual size
    /// keeps nothing (Tab.rememberZoom / applyRememberedZoom).
    #[test]
    fn a_sites_reading_size_is_kept_under_its_host() {
        crate::move_picked::tests::on_webkit(|| {
            let s = crate::store::settings();
            let was = crate::prefs::with(|p| p.page_zoom());
            crate::prefs::with(|p| p.set_page_zoom(1.0));
            let t = Tab::new(false, "test-zoom");
            t.restore("https://zoom.example/a", "A", None);
            let _ = t.web();
            t.magnify_to(1.5);
            assert!((t.zoom() - 1.5).abs() < 0.001);
            assert_eq!(
                s.object("zoom.zoom.example").and_then(|v| v.as_f64()),
                Some(1.5)
            );
            // Another page of the same site opens at that size.
            let other = Tab::new(false, "test-zoom");
            other.restore("https://zoom.example/b", "B", None);
            let _ = other.web();
            other.apply_remembered_zoom();
            assert!((other.zoom() - 1.5).abs() < 0.001);
            // Back to the size every site starts at: nothing is kept.
            t.reset_zoom();
            assert!(s.object("zoom.zoom.example").is_none());
            // A private tab keeps nothing.
            let shy = Tab::new(true, "test-zoom");
            shy.restore("https://shy.example/", "S", None);
            let _ = shy.web();
            shy.magnify_to(1.5);
            assert!(s.object("zoom.shy.example").is_none());
            crate::prefs::with(|p| p.set_page_zoom(was));
        });
    }
}

/// Port of Tab.swift's `enum Autoplay`: the sites allowed to play sound by
/// themselves, said on the site card's "Play Sound by Itself" line. Off
/// keeps nothing, as a site at the usual zoom keeps nothing.
///
/// WebKit fixes the policy as a page loads, which is why the card's line
/// says "from the next page" once it is flipped: `requires_gesture` is read
/// where a page is sent somewhere (`Tab::go`), not here.
pub mod autoplay {
    fn key(host: &str) -> String {
        format!("autoplay.{host}")
    }

    pub fn allowed(host: &str) -> bool {
        crate::store::settings().bool(&key(host))
    }

    pub fn set(on: bool, host: &str) {
        if on {
            crate::store::settings().set(&key(host), true);
        } else {
            crate::store::settings().remove(&key(host));
        }
    }

    /// Whether a page at `url` must be clicked before it plays: what
    /// Settings › Videos wait for a click says, unless this site is one you
    /// allowed. A private tab is never one of them, as upstream's `apply`
    /// leaves `shy` out of the allowing.
    pub fn requires_gesture(url: Option<&str>, shy: bool) -> bool {
        let waits = crate::web::waits_for_play();
        if !waits || shy {
            return waits;
        }
        let host = url
            .and_then(|u| url::Url::parse(u).ok())
            .and_then(|u| u.host_str().map(String::from));
        !host.is_some_and(|h| allowed(&h))
    }
}
