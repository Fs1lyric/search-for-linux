//! Port of ExtensionWorkerRecovery.swift.
//!
//! Passive port subscriptions, scoped to the native background they belong to.
//! Neither this bridge nor its messages can initiate recovery or call APIs.
//!
//! Linux: a background's identity is the engine's hidden view for it
//! (`Context::background_page`), where upstream reads WebKit's private
//! `_backgroundWebView`; a lifetime is a number, not a UUID. The handler is
//! put on each tab's own UserContentManager, as upstream puts it on every
//! WKUserContentController, with the page-script handler beside it.

use crate::platform::web_extension::{Context, controller};
use serde_json::Value;
use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::rc::{Rc, Weak};
use webkit6::javascriptcore;

pub const OBSERVER_LIMIT: usize = 4096;
const HANDLER_NAME: &str = "searchWorkerRecovery";

type Lifetime = u64;
type Reply = Box<dyn FnOnce(Option<i64>)>;

struct Observation {
    lifetime: Option<Lifetime>,
    reply: Reply,
}

struct Background {
    view: glib_weak::WeakView,
    lifetime: Lifetime,
}

mod glib_weak {
    use gtk::glib::prelude::*;
    pub struct WeakView(gtk::glib::WeakRef<webkit6::WebView>);
    impl WeakView {
        pub fn new(view: &webkit6::WebView) -> WeakView {
            WeakView(view.downgrade())
        }
        pub fn is(&self, view: &webkit6::WebView) -> bool {
            self.0.upgrade().as_ref() == Some(view)
        }
    }
}

#[derive(Default)]
pub struct ExtensionWorkerRecovery {
    managers: RefCell<Vec<gtk::glib::WeakRef<webkit6::UserContentManager>>>,
    handlers: RefCell<HashMap<String, Rc<Handler>>>,
    contexts: RefCell<HashMap<String, Weak<Context>>>,
    backgrounds: RefCell<HashMap<String, Background>>,
    generations: RefCell<HashMap<String, i64>>,
    waiting: RefCell<HashMap<String, HashMap<String, Observation>>>,
    next_lifetime: Cell<Lifetime>,
}

thread_local! {
    static SHARED: Rc<ExtensionWorkerRecovery> = Rc::new(ExtensionWorkerRecovery::default());
}

pub fn shared() -> Rc<ExtensionWorkerRecovery> {
    SHARED.with(|s| s.clone())
}

impl ExtensionWorkerRecovery {
    pub fn new() -> Self {
        Self::default()
    }

    /// Written into newly installed shims. Worker-only wake does not advance
    /// it: a new page must not mistake earlier idle wakes for its own restart.
    pub fn generation(&self, id: &str) -> i64 {
        self.generations.borrow().get(id).copied().unwrap_or(0)
    }

    /// For a tab's manager, with that tab's view (the page-script handler
    /// needs to know which tab asks).
    pub fn attach(&self, manager: &webkit6::UserContentManager, view: &webkit6::WebView) {
        use gtk::glib::prelude::*;
        if self
            .managers
            .borrow()
            .iter()
            .any(|m| m.upgrade().as_ref() == Some(manager))
        {
            return;
        }
        self.managers.borrow_mut().push(manager.downgrade());
        // Views ride along with their manager: one per tab here.
        unsafe { manager.set_data("search-recovery-view", view.downgrade()) };
        let handlers: Vec<_> = self.handlers.borrow().values().cloned().collect();
        for handler in handlers {
            handler.attach(manager);
        }
    }

    fn managers(&self) -> Vec<webkit6::UserContentManager> {
        self.managers.borrow_mut().retain(|m| m.upgrade().is_some());
        self.managers
            .borrow()
            .iter()
            .filter_map(|m| m.upgrade())
            .collect()
    }

    /// Registration precedes controller.load because its first background
    /// callback can be synchronous. The caller rolls back if loading fails.
    pub fn register(self: &Rc<Self>, context: &Rc<Context>) -> impl FnOnce() + use<> {
        let id = context.unique_identifier.clone();
        let previous = self.contexts.borrow().get(&id).cloned();
        let previous_background = self.backgrounds.borrow_mut().remove(&id);
        let added_handler = !self.handlers.borrow().contains_key(&id);
        self.contexts
            .borrow_mut()
            .insert(id.clone(), Rc::downgrade(context));
        if added_handler {
            let handler = Rc::new(Handler {
                id: id.clone(),
                owner: Rc::downgrade(self),
            });
            self.handlers
                .borrow_mut()
                .insert(id.clone(), handler.clone());
            for manager in self.managers() {
                handler.attach(&manager);
            }
        }
        let this = Rc::downgrade(self);
        let context = Rc::downgrade(context);
        move || {
            let (Some(this), Some(context)) = (this.upgrade(), context.upgrade()) else {
                return;
            };
            let same = this
                .contexts
                .borrow()
                .get(&id)
                .and_then(|c| c.upgrade())
                .is_some_and(|c| Rc::ptr_eq(&c, &context));
            if !same {
                return;
            }
            if added_handler {
                this.unregister(&id);
            }
            match previous {
                Some(p) => this.contexts.borrow_mut().insert(id.clone(), p),
                None => this.contexts.borrow_mut().remove(&id),
            };
            if let Some(b) = previous_background {
                this.backgrounds.borrow_mut().insert(id, b);
            }
        }
    }

    /// A replacement/removal must not carry this extension's bridge into
    /// future tabs. Automatic same-context recovery deliberately keeps it.
    pub fn unregister(&self, id: &str) {
        let handler = self.handlers.borrow_mut().remove(id);
        if let Some(handler) = handler {
            for manager in self.managers() {
                handler.detach(&manager);
            }
        }
        self.contexts.borrow_mut().remove(id);
        self.backgrounds.borrow_mut().remove(id);
        let replies = self.waiting.borrow_mut().remove(id).unwrap_or_default();
        for (_, o) in replies {
            (o.reply)(None);
        }
    }

    fn context(&self, id: &str) -> Option<Rc<Context>> {
        self.contexts.borrow().get(id).and_then(|c| c.upgrade())
    }

    fn lifetime(&self, id: &str) -> Option<Lifetime> {
        let context = self.context(id).filter(|c| c.is_loaded.get())?;
        // A running background is told from a connect that is about to wake
        // a new one by the engine's view for it.
        let view = context.background_page()?.view;
        self.created(&view, &context);
        self.backgrounds.borrow().get(id).map(|b| b.lifetime)
    }

    pub fn observe(
        &self,
        id: &str,
        generation: i64,
        token: &str,
        lifetime: Option<Lifetime>,
        reply: impl FnOnce(Option<i64>) + 'static,
    ) {
        let current = self.generation(id);
        if token.is_empty() || token.chars().count() > 128 || generation < 0 || generation > current
        {
            reply(None);
            return;
        }
        if generation < current {
            reply(Some(current));
            return;
        }
        self.cancel(id, token);
        let full = self
            .waiting
            .borrow()
            .get(id)
            .is_some_and(|w| w.len() >= OBSERVER_LIMIT);
        if full {
            reply(None);
            return;
        }
        self.waiting
            .borrow_mut()
            .entry(id.to_string())
            .or_default()
            .insert(
                token.to_string(),
                Observation {
                    lifetime,
                    reply: Box::new(reply),
                },
            );
    }

    pub fn cancel(&self, id: &str, token: &str) {
        let removed = {
            let mut waiting = self.waiting.borrow_mut();
            let removed = waiting.get_mut(id).and_then(|w| w.remove(token));
            if waiting.get(id).is_some_and(|w| w.is_empty()) {
                waiting.remove(id);
            }
            removed
        };
        if let Some(o) = removed {
            (o.reply)(None);
        }
    }

    pub fn restarted(&self, id: &str, replacing_context: bool) {
        let generation = self.generation(id) + i64::from(replacing_context);
        self.generations
            .borrow_mut()
            .insert(id.to_string(), generation);
        self.backgrounds.borrow_mut().remove(id);
        let replies = self.waiting.borrow_mut().remove(id).unwrap_or_default();
        for (_, o) in replies {
            (o.reply)(Some(generation));
        }
    }

    pub fn created(&self, view: &webkit6::WebView, context: &Rc<Context>) {
        let id = context.unique_identifier.clone();
        let ours = self.context(&id).is_some_and(|c| Rc::ptr_eq(&c, context));
        let same_view = self
            .backgrounds
            .borrow()
            .get(&id)
            .is_some_and(|b| b.view.is(view));
        if !ours || !context.is_loaded.get() || same_view {
            return;
        }
        let lifetime = self.next_lifetime.get() + 1;
        self.next_lifetime.set(lifetime);
        self.backgrounds.borrow_mut().insert(
            id.clone(),
            Background {
                view: glib_weak::WeakView::new(view),
                lifetime,
            },
        );
        // The worker before this one is gone, and its hosts with it.
        crate::extension_watch::worker_gone(&id);
        self.created_worker(&id, lifetime);
    }

    pub fn created_worker(&self, id: &str, lifetime: Lifetime) {
        let mut replies: Vec<Reply> = Vec::new();
        {
            let mut waiting = self.waiting.borrow_mut();
            if let Some(observers) = waiting.get_mut(id) {
                let tokens: Vec<String> = observers.keys().cloned().collect();
                for token in tokens {
                    let observation = observers.get_mut(&token).expect("listed");
                    match observation.lifetime {
                        // The caller connected while no background existed.
                        // It is waiting for this one; it did not belong to
                        // the retired one.
                        None => observation.lifetime = Some(lifetime),
                        Some(had) if had != lifetime => {
                            let o = observers.remove(&token).expect("listed");
                            replies.push(o.reply);
                        }
                        Some(_) => {}
                    }
                }
            }
        }
        // Remove old observers before callbacks can register fresh ports.
        let generation = self.generation(id);
        for reply in replies {
            reply(Some(generation));
        }
    }

    /// A lifetime no worker has, for tests and for a connect with no
    /// background running.
    pub fn new_lifetime(&self) -> Lifetime {
        let lifetime = self.next_lifetime.get() + 1;
        self.next_lifetime.set(lifetime);
        lifetime
    }
}

struct Handler {
    id: String,
    owner: Weak<ExtensionWorkerRecovery>,
}

impl Handler {
    // WebKit uses this shared named world for isolated scripts. Retained
    // through recovery; no website main-world handler is added.
    fn attach(self: &Rc<Self>, manager: &webkit6::UserContentManager) {
        use gtk::glib::prelude::*;
        let world = controller::shared().world(&self.id);
        manager.register_script_message_handler_with_reply(HANDLER_NAME, Some(&world));
        let me = Rc::downgrade(self);
        manager.connect_script_message_with_reply_received(
            Some(HANDLER_NAME),
            move |_, value: &javascriptcore::Value, reply: &webkit6::ScriptMessageReply| {
                if let Some(me) = me.upgrade() {
                    let text = value.to_json(0).map(|s| s.to_string()).unwrap_or_default();
                    me.received(
                        &serde_json::from_str(&text).unwrap_or(Value::Null),
                        reply.clone(),
                    );
                }
                true
            },
        );
        // Beside it in the same world, with the same life: a content
        // script's own script that a page's policy refused (see
        // ExtensionPageScript).
        let view = unsafe {
            manager
                .data::<gtk::glib::WeakRef<webkit6::WebView>>("search-recovery-view")
                .and_then(|v| v.as_ref().upgrade())
        };
        if let Some(view) = view {
            crate::extension_page_script::attach(manager, &self.id, &view);
        }
    }

    fn detach(&self, manager: &webkit6::UserContentManager) {
        let world = controller::shared().world(&self.id);
        manager.unregister_script_message_handler(HANDLER_NAME, Some(&world));
        crate::extension_page_script::detach(manager, &self.id);
    }

    fn received(self: &Rc<Self>, request: &Value, reply: webkit6::ScriptMessageReply) {
        let Some(owner) = self.owner.upgrade() else {
            return reply.return_error_message("Extension registration was replaced");
        };
        let token = request.get("token").and_then(|v| v.as_str()).unwrap_or("");
        if token.is_empty() || token.chars().count() > 128 {
            return reply.return_error_message("Invalid observer");
        }
        let current = owner
            .handlers
            .borrow()
            .get(&self.id)
            .is_some_and(|h| Rc::ptr_eq(h, self));
        if !current {
            return reply.return_error_message("Extension registration was replaced");
        }
        let send = {
            let reply = reply.clone();
            move |value: Option<i64>| {
                let context = javascriptcore::Context::new();
                let json = value
                    .map(|v| v.to_string())
                    .unwrap_or_else(|| "null".into());
                reply.return_value(&javascriptcore::Value::from_json(&context, &json));
            }
        };
        if request.get("cancel").and_then(|v| v.as_bool()) == Some(true) {
            owner.cancel(&self.id, token);
            send(None);
            return;
        }
        if !owner.context(&self.id).is_some_and(|c| c.is_loaded.get()) {
            return reply.return_error_message("Extension context is not loaded");
        }
        let generation = request.get("generation").and_then(|v| v.as_i64());
        let Some(generation) = generation.filter(|g| *g >= 0 && *g <= owner.generation(&self.id))
        else {
            return reply.return_error_message("Invalid worker generation");
        };
        let lifetime = owner.lifetime(&self.id);
        owner.observe(&self.id, generation, token, lifetime, send);
    }
}

#[cfg(test)]
mod tests {
    //! ExtensionWorkerPortTests.swift's native half. Its shim half (the
    //! harness run in JavaScriptCore) belongs with extension_shims.
    use super::*;

    fn counter() -> (
        Rc<RefCell<Vec<Option<i64>>>>,
        impl Fn() -> Box<dyn FnOnce(Option<i64>)>,
    ) {
        let got = Rc::new(RefCell::new(Vec::new()));
        let g = got.clone();
        (got, move || {
            let g = g.clone();
            Box::new(move |v| g.borrow_mut().push(v))
        })
    }

    #[test]
    fn native_generation_catches_late_subscribers_and_isolates_extensions() {
        let recovery = ExtensionWorkerRecovery::new();
        assert_eq!(recovery.generation("first"), 0);
        recovery.restarted("first", true);
        let (late, r) = counter();
        recovery.observe("first", 0, "old-page", None, r());
        assert_eq!(*late.borrow(), [Some(1)]);
        assert_eq!(recovery.generation("second"), 0);
        recovery.restarted("first", true);
        let (twice, r) = counter();
        recovery.observe("first", 1, "old-page", None, r());
        assert_eq!(*twice.borrow(), [Some(2)]);
    }

    #[test]
    fn observer_limit_is_per_extension_and_cancellation_releases_capacity() {
        let recovery = ExtensionWorkerRecovery::new();
        let (retired, r) = counter();
        for index in 0..OBSERVER_LIMIT {
            recovery.observe("first", 0, &format!("port-{index}"), None, r());
        }
        let (rejected, rj) = counter();
        recovery.observe("first", 0, "overflow", None, rj());
        assert_eq!(*rejected.borrow(), [None]);
        assert!(
            retired.borrow().is_empty(),
            "Overflow must not evict working ports"
        );
        let (other, o) = counter();
        recovery.observe("second", 0, "other", None, o());
        assert!(
            other.borrow().is_empty(),
            "Another extension has its own capacity"
        );
        let (replacement, rp) = counter();
        recovery.observe("first", 0, "port-0", None, rp());
        assert_eq!(
            retired.borrow().len(),
            1,
            "Replacing a token at capacity must remain possible"
        );
        assert!(replacement.borrow().is_empty());
        recovery.cancel("first", "port-1");
        assert_eq!(retired.borrow().len(), 2);
        recovery.observe("first", 0, "new", None, rp());
        assert!(replacement.borrow().is_empty());
        recovery.restarted("first", true);
        assert_eq!(retired.borrow().len(), OBSERVER_LIMIT);
        assert_eq!(replacement.borrow().len(), 2);
        assert_eq!(
            rejected.borrow().len(),
            1,
            "A rejected observer is never queued"
        );
        assert!(other.borrow().is_empty());
        recovery.unregister("second");
        assert_eq!(other.borrow().len(), 1);
    }

    #[test]
    fn cancellation_does_not_advance_native_generation() {
        let recovery = ExtensionWorkerRecovery::new();
        let (got, r) = counter();
        recovery.observe("first", 0, "closing-page", None, r());
        recovery.cancel("first", "closing-page");
        assert_eq!(*got.borrow(), [None]);
        assert_eq!(recovery.generation("first"), 0);
    }

    #[test]
    fn worker_only_wake_retires_old_ports_but_keeps_the_connection_waking_it() {
        let recovery = ExtensionWorkerRecovery::new();
        let (old_worker, fresh_worker) = (recovery.new_lifetime(), recovery.new_lifetime());
        let (old, o) = counter();
        let (waking, w) = counter();
        recovery.observe("first", 0, "old-port", Some(old_worker), o());
        recovery.observe("first", 0, "new-port", None, w());
        recovery.created_worker("first", fresh_worker);
        assert_eq!(*old.borrow(), [Some(0)]);
        assert!(waking.borrow().is_empty());
        assert_eq!(recovery.generation("first"), 0);
        recovery.created_worker("first", fresh_worker);
        assert_eq!(
            *old.borrow(),
            [Some(0)],
            "A repeated creation report is not another restart"
        );
        assert!(waking.borrow().is_empty());
        recovery.created_worker("first", recovery.new_lifetime());
        assert_eq!(
            *waking.borrow(),
            [Some(0)],
            "The fresh port retires only on the following worker"
        );
    }

    #[test]
    fn reloading_same_context_retires_ports_without_staling_cached_shims() {
        let recovery = ExtensionWorkerRecovery::new();
        let (old, o) = counter();
        let (fresh, f) = counter();
        recovery.observe("first", 0, "old", Some(recovery.new_lifetime()), o());
        recovery.restarted("first", false);
        assert_eq!(*old.borrow(), [Some(0)]);
        assert_eq!(recovery.generation("first"), 0);
        recovery.observe("first", 0, "fresh", None, f());
        recovery.created_worker("first", recovery.new_lifetime());
        assert!(fresh.borrow().is_empty());
        recovery.cancel("first", "fresh");
    }

    #[test]
    fn unregister_cancels_pending_observers_without_claiming_restart() {
        let recovery = ExtensionWorkerRecovery::new();
        recovery.restarted("first", true);
        let (replies, r) = counter();
        let (other, o) = counter();
        recovery.observe("first", 1, "pending", None, r());
        recovery.observe("second", 0, "pending", None, o());
        recovery.unregister("first");
        assert_eq!(*replies.borrow(), [None]);
        recovery.created_worker("first", recovery.new_lifetime());
        assert_eq!(replies.borrow().len(), 1);
        assert_eq!(
            recovery.generation("first"),
            1,
            "Cleanup must preserve a previous context generation"
        );
        assert!(
            other.borrow().is_empty(),
            "Another extension's subscriptions are retained"
        );
        recovery.cancel("second", "pending");
        assert_eq!(other.borrow().len(), 1);
    }
}
