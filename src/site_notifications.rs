//! Port of Notifications.swift: web notifications (#328).
//!
//! A site asks, and you answer on a card over its own page, as for the
//! camera (page_questions.rs); the answer is kept per origin with the others
//! under `capture.`, and Forget choices takes it back. A private tab is
//! never asked and keeps nothing: it is simply refused.
//!
//! What a site then sends is posted as a desktop notification over
//! `org.freedesktop.Notifications`, named by the site and wearing its icon.
//! A click brings the site's tab back to the front and goes back to the
//! page, as in Chrome; a dismissal tells the page its notification closed.
//!
//! A test run posts nothing: a real notification would land on the screen of
//! whoever is working beside it. It keeps what it would have posted, for the
//! tests.
//!
//! What differs from upstream, and why:
//!
//!  - **One path, not two.** On a Mac a page's own `new Notification(…)`
//!    reaches the app only through WebKit's C notification provider, looked
//!    up by name with `dlsym`, while a service worker's comes through the
//!    data store's private delegate. WebKitGTK has one public way in for
//!    both: the view's `show-notification` signal, with
//!    `WebKitNotification`'s own `clicked` and `closed`. So the whole of
//!    upstream's `WebKitC` and `PageNotifications` — the hand-laid provider
//!    table, `WKNotificationManager…`, the `_processPersistentNotification…`
//!    calls — is replaced by that signal, and none of it is ported.
//!  - **`getNotifications()` and `clients.openWindow()` have no way in.**
//!    Both are store-delegate calls on a Mac
//!    (`getDisplayedNotificationsForWorkerOrigin`, `openWindow`); WebKitGTK
//!    offers neither, and a worker here is answered by WebKit itself. They
//!    are in DROPPED.md.
//!  - **The permissions dictionary is not handed over either.** WebKitGTK
//!    asks per request (`WebKitNotificationPermissionRequest`, answered in
//!    page_questions.rs from the same keys), so there is nothing to answer
//!    `notificationPermissionsForWebsiteDataStore:` with.

use gtk::gio;
use gtk::glib;
use gtk::prelude::*;
use std::cell::RefCell;
use std::collections::BTreeMap;
use webkit6::prelude::*;

/// The key a site's answer is kept under, as capture_choices spells it.
pub fn key(origin: &str) -> String {
    format!("capture.{origin}|notifications")
}

/// Every origin answered, allowed or not.
pub fn choices() -> BTreeMap<String, bool> {
    let settings = crate::store::settings();
    let mut out = BTreeMap::new();
    for k in settings.keys() {
        if let Some(rest) = k.strip_prefix("capture.")
            && let Some(origin) = rest.strip_suffix("|notifications")
            && let Some(allowed) = settings.object(&k).and_then(|v| v.as_bool())
        {
            out.insert(origin.to_string(), allowed);
        }
    }
    out
}

/// The sites allowed to send notifications, for Settings › Privacy.
pub fn allowed() -> Vec<String> {
    choices()
        .into_iter()
        .filter(|(_, v)| *v)
        .map(|(k, _)| k)
        .collect()
}

pub fn forget(origin: &str) {
    crate::store::settings().remove(&key(origin));
}

/// Whether this origin may post now: the switch on, and the site allowed.
pub fn may(origin: &str) -> bool {
    crate::prefs::with(|p| p.site_notifications()) && choices().get(origin) == Some(&true)
}

/// What a test run would have posted, newest last.
#[derive(Clone, Debug, PartialEq)]
pub struct Record {
    pub title: String,
    pub body: String,
    pub origin: String,
    pub tag: String,
    pub tab: String,
}

/// One notification on screen, for its click and its close.
struct Shown {
    /// What the desktop calls it.
    id: u32,
    origin: String,
    /// The tab that sent it, so a click brings that tab forward.
    tab: String,
    /// The page's own notification, told when it is clicked or closed.
    notification: webkit6::Notification,
}

thread_local! {
    static SHOWN: RefCell<Vec<Shown>> = const { RefCell::new(Vec::new()) };
    static RECORDED: RefCell<Vec<Record>> = const { RefCell::new(Vec::new()) };
    static LISTENING: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    /// Notification ids the desktop gave out, against the tag they replace,
    /// so a site that names a tag replaces its own notification rather than
    /// stacking another beside it.
    static TAGGED: RefCell<BTreeMap<String, u32>> = const { RefCell::new(BTreeMap::new()) };
}

pub fn recorded() -> Vec<Record> {
    RECORDED.with(|r| r.borrow().clone())
}

pub fn forget_recorded() {
    RECORDED.with(|r| r.borrow_mut().clear());
}

/// Set on a page as it is made: what it sends is posted from here.
pub fn watch(view: &webkit6::WebView, tab: &std::rc::Rc<crate::tab::Tab>) {
    let id = tab.id.clone();
    let shy = tab.shy;
    view.connect_show_notification(move |v, notification| {
        let origin = v
            .uri()
            .map(|u| crate::capture_choices::origin(&u))
            .unwrap_or_default();
        show(notification, &origin, &id, shy)
    });
}

/// A notification from a page. True when Search has taken it: WebKitGTK
/// shows nothing of its own then.
///
/// A private tab's is refused outright, as upstream refuses one: it is
/// never asked and keeps nothing, so there is no answer for it to have.
pub fn show(notification: &webkit6::Notification, origin: &str, tab: &str, shy: bool) -> bool {
    let title = notification
        .title()
        .map(|s| s.to_string())
        .unwrap_or_default();
    let body = notification
        .body()
        .map(|s| s.to_string())
        .unwrap_or_default();
    let tag = notification
        .tag()
        .map(|s| s.to_string())
        .unwrap_or_default();
    if !posts(&title, &body, &tag, origin, tab, shy) {
        // Taken and dropped: WebKitGTK must not show it either.
        return true;
    }
    let replaces = if tag.is_empty() {
        0
    } else {
        TAGGED.with(|t| {
            t.borrow()
                .get(&format!("{origin}|{tag}"))
                .copied()
                .unwrap_or(0)
        })
    };
    let Some(id) = notify(&title, &body, origin, replaces) else {
        return true;
    };
    if !tag.is_empty() {
        TAGGED.with(|t| {
            t.borrow_mut().insert(format!("{origin}|{tag}"), id);
        });
    }
    SHOWN.with(|s| {
        s.borrow_mut().push(Shown {
            id,
            origin: origin.to_string(),
            tab: tab.to_string(),
            notification: notification.clone(),
        })
    });
    // The page saying `notification.close()`, or the notification going
    // away with its page: taken off the desktop too.
    let gone = notification.clone();
    notification.connect_closed(move |_| {
        let id = SHOWN.with(|s| {
            let mut all = s.borrow_mut();
            let at = all.iter().position(|x| x.notification == gone)?;
            Some(all.remove(at).id)
        });
        if let Some(id) = id {
            close(id);
        }
    });
    listen();
    true
}

/// Whether this one goes to the desktop. A private tab's is refused
/// outright, as upstream refuses one, and so is a site you have not
/// allowed or every site while the switch is off. A test run records what it
/// would have posted and says no, so nothing reaches the screen of whoever
/// is working beside it.
pub fn posts(title: &str, body: &str, tag: &str, origin: &str, tab: &str, shy: bool) -> bool {
    if shy || !may(origin) {
        return false;
    }
    if crate::store::testing() {
        RECORDED.with(|r| {
            r.borrow_mut().push(Record {
                title: title.to_string(),
                body: body.to_string(),
                origin: origin.to_string(),
                tag: tag.to_string(),
                tab: tab.to_string(),
            })
        });
        return false;
    }
    true
}

/// The desktop's own notification, and the number it gives it.
fn notify(title: &str, body: &str, origin: &str, replaces: u32) -> Option<u32> {
    let proxy = bus()?;
    // The site under the title, as upstream puts it in the subtitle.
    let site = said(origin);
    let icon = icon_file(origin).unwrap_or_default();
    let hints: Vec<(&str, glib::Variant)> = vec![
        // Grouped by site, as upstream's threadIdentifier groups them.
        ("desktop-entry", "search".to_variant()),
        ("category", "im.received".to_variant()),
    ];
    let actions: Vec<&str> = vec!["default", "Open"];
    let answer = proxy
        .call_sync(
            "Notify",
            Some(
                &(
                    format!("Search — {site}"),
                    replaces,
                    icon,
                    title.to_string(),
                    body.to_string(),
                    actions,
                    hints
                        .into_iter()
                        .collect::<std::collections::HashMap<_, _>>(),
                    -1i32,
                )
                    .to_variant(),
            ),
            gio::DBusCallFlags::NONE,
            2000,
            gio::Cancellable::NONE,
        )
        .ok()?;
    answer.child_value(0).get::<u32>()
}

/// The site as a person says it, for the line under the title.
pub fn said(origin: &str) -> String {
    url::Url::parse(origin)
        .ok()
        .and_then(|u| u.host_str().map(String::from))
        .map(|h| {
            h.strip_prefix("www.")
                .map(String::from)
                .unwrap_or_else(|| h.clone())
        })
        .unwrap_or_else(|| origin.to_string())
}

/// The site's icon as a file, which is how the desktop takes one: written
/// again each time, since a cached icon can change under it.
fn icon_file(origin: &str) -> Option<String> {
    let texture = crate::icons::with(|f| f.cached(Some(origin)))?;
    let host = url::Url::parse(origin)
        .ok()
        .and_then(|u| u.host_str().map(String::from))?;
    let folder = std::env::temp_dir().join("search-notifications");
    std::fs::create_dir_all(&folder).ok()?;
    let file = folder.join(format!("{host}.png"));
    texture.save_to_png(&file).ok()?;
    Some(file.to_string_lossy().to_string())
}

fn bus() -> Option<gio::DBusProxy> {
    thread_local! {
        static PROXY: RefCell<Option<gio::DBusProxy>> = const { RefCell::new(None) };
    }
    PROXY.with(|p| {
        if p.borrow().is_none() {
            let made = gio::DBusProxy::for_bus_sync(
                gio::BusType::Session,
                gio::DBusProxyFlags::NONE,
                None,
                "org.freedesktop.Notifications",
                "/org/freedesktop/Notifications",
                "org.freedesktop.Notifications",
                gio::Cancellable::NONE,
            )
            .ok();
            *p.borrow_mut() = made;
        }
        p.borrow().clone()
    })
}

/// Taken off the desktop.
fn close(id: u32) {
    if let Some(proxy) = bus() {
        let _ = proxy.call_sync(
            "CloseNotification",
            Some(&(id,).to_variant()),
            gio::DBusCallFlags::NONE,
            2000,
            gio::Cancellable::NONE,
        );
    }
}

/// The desktop's answers: a click (`ActionInvoked`) and a dismissal
/// (`NotificationClosed`). Listened for once, the first time anything is
/// posted, so a browser that never posts never watches the bus.
fn listen() {
    if LISTENING.with(|l| l.replace(true)) {
        return;
    }
    let Some(proxy) = bus() else {
        LISTENING.with(|l| l.set(false));
        return;
    };
    proxy.connect_g_signal(None, |_, _, signal, args| {
        let Some(id) = args.child_value(0).get::<u32>() else {
            return;
        };
        match signal {
            "ActionInvoked" => clicked(id),
            // Reason 2 is the person dismissing it; 3 is CloseNotification,
            // which is us, and the page has already been told.
            "NotificationClosed" if args.child_value(1).get::<u32>() != Some(3) => dismissed(id),
            _ => {}
        }
    });
}

/// Clicked: the site's tab in front, and the click back to the page.
pub fn clicked(id: u32) {
    let Some(shown) = take(id) else { return };
    bring_forward(&shown.tab, &shown.origin);
    shown.notification.clicked();
}

/// Dismissed: the page hears its notification closed.
pub fn dismissed(id: u32) {
    if let Some(shown) = take(id) {
        shown.notification.close();
    }
}

fn take(id: u32) -> Option<Shown> {
    SHOWN.with(|s| {
        let mut all = s.borrow_mut();
        let at = all.iter().position(|x| x.id == id)?;
        Some(all.remove(at))
    })
}

/// One tab showing a site, for `pick`.
#[derive(Clone, Debug, PartialEq)]
pub struct Seen {
    /// Which window it is in.
    pub window: usize,
    pub tab: String,
    /// The origin of the page it is on.
    pub origin: String,
    pub shy: bool,
    /// The name its sign-ins are kept under (`web::key`).
    pub store: String,
}

/// The tab to bring to the front: the one that sent the notification, while
/// it is still there and still signed in the same way, then one signed in
/// with the same store, then any tab on the site. Never a private tab,
/// whose pages are never allowed to post in the first place.
///
/// Upstream also tells one profile's stores from another's; here the store's
/// own name carries the profile (`web::key` maps a space to its profile's
/// store), so matching on it is matching on both.
pub fn pick(sender: &str, origin: &str, store: &str, among: &[Seen]) -> Option<(usize, String)> {
    let on_site: Vec<&Seen> = among
        .iter()
        .filter(|s| !s.shy && s.origin == origin)
        .collect();
    let found = on_site
        .iter()
        .find(|s| s.tab == sender && s.store == store)
        .or_else(|| on_site.iter().find(|s| s.store == store))
        .or_else(|| on_site.first())?;
    Some((found.window, found.tab.clone()))
}

/// What the windows show now, for `pick`.
fn seen() -> Vec<Seen> {
    let mut out = Vec::new();
    for (window, w) in crate::windows::all().iter().enumerate() {
        let store = crate::web::key(&w.browser.space.borrow());
        for tab in w.browser.tabs.borrow().iter() {
            let origin = tab
                .page_address()
                .map(|u| crate::capture_choices::origin(&u))
                .unwrap_or_default();
            out.push(Seen {
                window,
                tab: tab.id.clone(),
                origin,
                shy: tab.shy,
                store: store.clone(),
            });
        }
    }
    out
}

fn bring_forward(sender: &str, origin: &str) {
    let windows = crate::windows::all();
    let here = windows
        .iter()
        .enumerate()
        .find(|(_, w)| w.browser.tabs.borrow().iter().any(|t| t.id == sender))
        .map(|(_, w)| crate::web::key(&w.browser.space.borrow()))
        .unwrap_or_else(|| crate::web::key(""));
    let Some((window, tab)) = pick(sender, origin, &here, &seen()) else {
        return;
    };
    let Some(w) = windows.get(window) else { return };
    w.browser.select(&tab);
    crate::windows::show(&w.browser);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_choice_is_kept_under_the_capture_key() {
        assert_eq!(key("https://a.com"), "capture.https://a.com|notifications");
    }

    /// A site allowed, under an origin of this test's own: the settings are
    /// one map for the whole run (import_record.rs's note).
    fn allow(origin: &str) {
        crate::store::settings().set(&key(origin), true);
    }

    #[test]
    fn a_test_run_posts_nothing_and_keeps_what_it_would_have() {
        let origin = "https://posts.example";
        allow(origin);
        forget_recorded();
        assert!(!posts("Hi", "there", "chat", origin, "one", false));
        let kept = recorded();
        assert_eq!(kept.len(), 1);
        assert_eq!(kept[0].title, "Hi");
        assert_eq!(kept[0].body, "there");
        assert_eq!(kept[0].tag, "chat");
        assert_eq!(kept[0].origin, origin);
        assert_eq!(kept[0].tab, "one");
        forget_recorded();
    }

    #[test]
    fn a_site_you_have_not_answered_for_sends_nothing() {
        forget_recorded();
        assert!(!posts(
            "Hi",
            "",
            "",
            "https://unasked.example",
            "one",
            false
        ));
        assert!(recorded().is_empty());
    }

    #[test]
    fn a_private_tab_sends_nothing_and_is_not_even_recorded() {
        let origin = "https://shy.example";
        allow(origin);
        forget_recorded();
        assert!(!posts("Hi", "", "", origin, "one", true));
        assert!(recorded().is_empty());
        forget(origin);
        assert!(!allowed().contains(&origin.to_string()));
    }

    #[test]
    fn the_site_as_a_person_says_it() {
        assert_eq!(said("https://www.example.com"), "example.com");
        assert_eq!(said("https://example.com:8443"), "example.com");
        // Nothing to read: the origin as it stands.
        assert_eq!(said("about:blank"), "about:blank");
    }

    fn seen_at(window: usize, tab: &str, origin: &str, store: &str, shy: bool) -> Seen {
        Seen {
            window,
            tab: tab.into(),
            origin: origin.into(),
            store: store.into(),
            shy,
        }
    }

    #[test]
    fn the_tab_that_sent_it_comes_forward() {
        let among = vec![
            seen_at(0, "one", "https://a.com", "shared", false),
            seen_at(1, "two", "https://a.com", "shared", false),
        ];
        assert_eq!(
            pick("two", "https://a.com", "shared", &among),
            Some((1, "two".into()))
        );
    }

    #[test]
    fn the_sender_gone_another_tab_on_the_site_does() {
        let among = vec![seen_at(0, "one", "https://a.com", "shared", false)];
        assert_eq!(
            pick("gone", "https://a.com", "shared", &among),
            Some((0, "one".into()))
        );
    }

    #[test]
    fn a_tab_signed_in_as_someone_else_is_not_it() {
        let among = vec![
            seen_at(0, "work", "https://a.com", "work", false),
            seen_at(1, "mine", "https://a.com", "shared", false),
        ];
        // The store the notification came from wins, whatever order they
        // are in.
        assert_eq!(
            pick("gone", "https://a.com", "shared", &among),
            Some((1, "mine".into()))
        );
        // The sender itself, moved to another sign-in since, loses to a tab
        // signed in the way the notification was.
        assert_eq!(
            pick("work", "https://a.com", "shared", &among),
            Some((1, "mine".into()))
        );
    }

    #[test]
    fn never_a_private_tab_and_never_another_site() {
        let among = vec![
            seen_at(0, "shy", "https://a.com", "shared", true),
            seen_at(0, "else", "https://b.com", "shared", false),
        ];
        assert_eq!(pick("shy", "https://a.com", "shared", &among), None);
    }

    #[test]
    fn no_tab_on_the_site_at_all() {
        assert_eq!(pick("one", "https://a.com", "shared", &[]), None);
    }
}
