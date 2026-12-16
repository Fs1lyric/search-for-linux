//! Port of Tab.swift's `enum Web`: how a page is made.
//!
//! WKWebsiteDataStore → webkit6::NetworkSession (one persistent session per
//! space's store, an ephemeral one per private tab); WKPreferences →
//! webkit6::Settings; WKUserContentController → UserContentManager.

use crate::store;
use std::cell::RefCell;
use std::collections::HashMap;
use webkit6::prelude::*;

/// Search's own script world (upstream's WKContentWorld named "Search").
pub const WORLD: &str = "Search";

thread_local! {
    static SESSIONS: RefCell<HashMap<String, webkit6::NetworkSession>> = RefCell::new(HashMap::new());
}

/// The store for a space: cookies, sign-ins and caches kept under the data
/// folder (a test world has its own folder, so its own store).
pub fn session(space: &str) -> webkit6::NetworkSession {
    session_of(&key(space))
}

/// Which store a space draws on: its own, its profile's, or the shared one.
/// Public because a choice held against a store is held against this name
/// (client_certificates.rs, upstream's `remembered`).
pub fn key(space: &str) -> String {
    // Only a space signed out of the others has a store of its own; every
    // other space shares its profile's (Profiles.store). Personal's is the
    // store there always was; another profile's is a folder of its own, so
    // its spaces are signed in as themselves.
    let here = crate::spaces::read().into_iter().find(|s| s.id == space);
    let own = here.as_ref().is_some_and(|s| s.owns_store());
    let profile = here
        .map(|s| s.profile_id())
        .unwrap_or_else(|| crate::profiles::PERSONAL_ID.to_string());
    if own {
        space.to_string()
    } else if profile == crate::profiles::PERSONAL_ID {
        "shared".to_string()
    } else {
        profile.clone()
    }
}

fn session_of(key: &str) -> webkit6::NetworkSession {
    let key = key.to_string();
    SESSIONS.with(|s| {
        s.borrow_mut()
            .entry(key.clone())
            .or_insert_with(|| {
                let (data, cache) = if key == "shared" {
                    (
                        store::websites_folder(),
                        store::cache_folder().join("WebKit"),
                    )
                } else {
                    (
                        store::websites_folder().join(&key),
                        store::cache_folder().join("WebKit").join(&key),
                    )
                };
                let session = webkit6::NetworkSession::new(
                    Some(&data.to_string_lossy()),
                    Some(&cache.to_string_lossy()),
                );
                // Pages' icons handed over (Icons.swift).
                if let Some(data) = session.website_data_manager() {
                    data.set_favicons_enabled(true);
                }
                crate::site_location::SiteLocation::provide();
                session.set_itp_enabled(!crate::prefs::with(|p| p.keeps_sign_ins()));
                // The proxy, if one is set (Proxy.swift): put on each
                // session as it is made, never where one is read.
                crate::proxy::attach(&session);
                if let Some(cookies) = session.cookie_manager() {
                    cookies.set_persistent_storage(
                        &data.join("cookies.sqlite").to_string_lossy(),
                        webkit6::CookiePersistentStorage::Sqlite,
                    );
                    cookies.set_accept_policy(webkit6::CookieAcceptPolicy::NoThirdParty);
                }
                session
            })
            .clone()
    })
}

/// How much memory the pages may have before WebKit starts giving it back,
/// and when it starts: Linux-only.
///
/// A Mac tells every app when memory runs short (Sleep.swift listens for it),
/// and WebKit on a Mac hears it too. Nothing tells a Linux process that, so
/// WebKitGTK only watches its own use, and only if it's told a limit — left
/// alone it keeps every cache it has made until the kernel kills something.
/// The limit is half of what the machine has, so a 4 GiB laptop lets the
/// pages have 2 GiB: at a third of that WebKit lets go of what it can spare,
/// at half it clears caches hard. `kill_threshold` stays off — a page dying
/// to save memory is upstream's `Stuck`, not this.
fn pressure() -> webkit6::MemoryPressureSettings {
    let mut settings = webkit6::MemoryPressureSettings::new();
    settings.set_memory_limit(platform_memory_limit());
    settings.set_conservative_threshold(0.33);
    settings.set_strict_threshold(0.5);
    settings.set_poll_interval(30.0);
    settings
}

/// Half of the machine's memory, in MiB, between 512 MiB and 8 GiB.
fn platform_memory_limit() -> u32 {
    let total = std::fs::read_to_string("/proc/meminfo")
        .ok()
        .and_then(|text| {
            text.lines()
                .find_map(|l| l.strip_prefix("MemTotal:"))
                .and_then(|rest| rest.split_whitespace().next()?.parse::<u64>().ok())
        })
        .unwrap_or(4 * 1024 * 1024);
    ((total / 1024 / 2) as u32).clamp(512, 8 * 1024)
}

/// The context every page is made on: the default one, but made ourselves so
/// it can be given the memory limit above (it can only be set as a context is
/// made). search:// is registered on it (InternalPages).
pub fn context() -> webkit6::WebContext {
    thread_local! {
        static CONTEXT: webkit6::WebContext = {
            // Said once, before any network process starts, and it holds for
            // every session made after.
            webkit6::NetworkSession::set_memory_pressure_settings(&mut pressure());
            webkit6::WebContext::builder()
                .memory_pressure_settings(&pressure())
                .build()
        };
    }
    CONTEXT.with(|c| c.clone())
}

/// Media that waits for a click: everything, or only sound (upstream's
/// `playback`).
pub fn waits_for_play() -> bool {
    store::settings().bool(crate::prefs::WAITS_KEY)
}

/// The Safari a WebKitGTK release matches, by the features they ship:
/// 2.46 ≈ 18.0, 2.48 ≈ 18.4, then 2.50 ≈ 26.0 and two Safari minors a
/// release after it. (Upstream reads the Mac's Safari.app for this;
/// there's none here, so the engine's own release stands in for it.)
fn safari_for(major: u32, minor: u32) -> String {
    match (major, minor) {
        (2, m) if m >= 50 => format!("26.{}", m - 50),
        (2, 48 | 49) => "18.4".into(),
        _ => "18.0".into(),
    }
}

/// `ua` with its `Version/…` token (WebKitGTK's own number, not a Safari)
/// made the Safari the engine matches.
fn agent_for(ua: &str, major: u32, minor: u32) -> String {
    let Some(at) = ua.find("Version/") else {
        return ua.to_string();
    };
    let start = at + "Version/".len();
    let end = ua[start..]
        .find(' ')
        .map(|n| start + n)
        .unwrap_or(ua.len());
    format!("{}{}{}", &ua[..start], safari_for(major, minor), &ua[end..])
}

/// The settings every page is made with.
pub fn settings(shy: bool) -> webkit6::Settings {
    let s = webkit6::Settings::new();
    s.set_enable_developer_extras(true);
    s.set_enable_fullscreen(true);
    s.set_javascript_can_open_windows_automatically(true);
    s.set_media_playback_requires_user_gesture(waits_for_play());
    s.set_enable_back_forward_navigation_gestures(crate::prefs::with(|p| p.holds_history()));
    s.set_enable_smooth_scrolling(crate::prefs::with(|p| p.wheel_glides()));
    s.set_enable_webgl(true);
    s.set_enable_media_stream(true);
    s.set_enable_encrypted_media(true);
    crate::privacy::apply(&s, shy);
    if let Some(ua) = s.user_agent() {
        s.set_user_agent(Some(&agent_for(
            &ua,
            webkit6::functions::major_version(),
            webkit6::functions::minor_version(),
        )));
    }
    if crate::store::testing() {
        s.set_enable_write_console_messages_to_stdout(true);
    }
    s
}

/// A page, made as Search makes them.
///
/// Every page of one space is given that space's session, so they share its
/// cookies, caches and sign-ins; a private tab gets an ephemeral one of its
/// own (upstream's ephemeral store).
///
/// Each page still gets a web process of its own, and that is not something
/// to fix: pages made beside each other (`related-view`) do start in one
/// process, but WebKitGTK moves a page to its own process as soon as it
/// navigates, exactly as WebKit on a Mac does, so tabs anyone has actually
/// loaded are one process each either way — measured, 2026-12-02, five
/// loaded tabs are five web processes with or without it. Making every tab
/// beside the last would also put them all in one browsing context group,
/// where a page's `window.open(..., "name")` could reach a tab it has
/// nothing to do with. So: one page, one process, as upstream has it.
pub fn view(shy: bool, space: &str, content: &webkit6::UserContentManager) -> webkit6::WebView {
    let session = if shy {
        let session = webkit6::NetworkSession::new_ephemeral();
        crate::site_location::SiteLocation::provide();
        crate::proxy::attach(&session);
        session
    } else {
        session(space)
    };
    let view: webkit6::WebView = gtk::glib::Object::builder()
        .property("web-context", context())
        .property("network-session", &session)
        .property("settings", settings(shy))
        .property("user-content-manager", content)
        .build();
    view.set_vexpand(true);
    view.set_hexpand(true);
    view
}

/// A page a page asked for (the `create` signal): made beside the one
/// that asked, as WebKitGTK requires of the view `create` returns
/// (`related-view`, whose web context and session it takes). Returned
/// unrelated, WebKit later read the new window's features that were never
/// set and aborted (std::optional<WindowFeatures>::operator*, 2026-12-11).
pub fn view_beside(
    related: &webkit6::WebView,
    shy: bool,
    content: &webkit6::UserContentManager,
) -> webkit6::WebView {
    let view: webkit6::WebView = gtk::glib::Object::builder()
        .property("related-view", related)
        .property("settings", settings(shy))
        .property("user-content-manager", content)
        .build();
    view.set_vexpand(true);
    view.set_hexpand(true);
    view
}

thread_local! {
    /// The page asking for a new one, handed to the next tab made, which
    /// is the one opened for it (windows.rs `create`).
    static BESIDE: std::cell::RefCell<Option<webkit6::WebView>> = const { std::cell::RefCell::new(None) };
}

/// Run `make` with `related` handed to the tab it makes first.
pub fn made_beside<T>(related: &webkit6::WebView, make: impl FnOnce() -> T) -> T {
    BESIDE.with(|b| *b.borrow_mut() = Some(related.clone()));
    let made = make();
    BESIDE.with(|b| b.borrow_mut().take());
    made
}

/// The page a tab being made now is to be made beside, if any.
pub fn take_beside() -> Option<webkit6::WebView> {
    BESIDE.with(|b| b.borrow_mut().take())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// WebKitGTK puts its own minor number where Safari's version goes
    /// ("Version/60.5" on 2.54): a Safari that doesn't exist, which sites
    /// that read the version turn away. Pages are told the Safari the engine
    /// matches instead, as upstream tells them the Mac's (Web.userAgentName).
    #[test]
    fn pages_are_told_the_safari_the_engine_matches() {
        let gtk = "Mozilla/5.0 (X11; Linux x86_64) AppleWebKit/605.1.15 (KHTML, like Gecko) Version/60.5 Safari/605.1.15";
        assert_eq!(
            agent_for(gtk, 2, 54),
            "Mozilla/5.0 (X11; Linux x86_64) AppleWebKit/605.1.15 (KHTML, like Gecko) Version/26.4 Safari/605.1.15"
        );
        assert_eq!(safari_for(2, 50), "26.0");
        assert_eq!(safari_for(2, 48), "18.4");
        assert_eq!(safari_for(2, 46), "18.0");
        // No Version token to mend: left as it is.
        assert_eq!(agent_for("Mozilla/5.0 Foo", 2, 54), "Mozilla/5.0 Foo");
    }

    #[test]
    fn every_page_is_given_the_mended_agent() {
        crate::move_picked::tests::on_webkit(|| {
            let ua = settings(false).user_agent().unwrap_or_default().to_string();
            assert!(!ua.contains("Version/60."), "{ua}");
            assert!(ua.contains(" Safari/605.1.15"), "{ua}");
        });
    }

    /// A page a page asked for (`create`) is made beside it, as WebKitGTK
    /// requires (`related-view`): on its store, never one of its own.
    #[test]
    fn a_page_asked_for_is_made_beside_its_opener() {
        crate::move_picked::tests::on_webkit(|| {
            let content = webkit6::UserContentManager::new();
            let opener = view(false, "personal", &content);
            let asked = view_beside(&opener, false, &webkit6::UserContentManager::new());
            assert_eq!(
                asked.network_session().map(|s| s.as_ptr()),
                opener.network_session().map(|s| s.as_ptr()),
            );
        });
    }

    /// Two pages of one space are on one store: the same session object,
    /// not two folders of cookies.
    #[test]
    fn pages_of_one_space_share() {
        crate::move_picked::tests::on_webkit(|| {
            let content = webkit6::UserContentManager::new();
            let first = view(false, "personal", &content);
            let second = view(false, "personal", &content);
            assert_eq!(
                first.network_session().map(|s| s.as_ptr()),
                second.network_session().map(|s| s.as_ptr()),
                "both pages are on the space's one store"
            );
        });
    }

    /// Half the machine's memory, inside the bounds, whatever it reads.
    #[test]
    fn the_memory_limit_is_a_share_of_the_machine() {
        let limit = platform_memory_limit();
        assert!((512..=8 * 1024).contains(&limit), "{limit} MiB");
        let total = std::fs::read_to_string("/proc/meminfo")
            .ok()
            .and_then(|t| {
                t.lines()
                    .find_map(|l| l.strip_prefix("MemTotal:"))
                    .and_then(|r| r.split_whitespace().next()?.parse::<u64>().ok())
            })
            .unwrap_or(0);
        if (1024 * 1024..16 * 1024 * 1024).contains(&total) {
            assert_eq!(u64::from(limit), total / 1024 / 2);
        }
    }

    /// A private tab shares nothing: its own ephemeral store, its own process.
    #[test]
    fn a_private_page_is_on_its_own() {
        crate::move_picked::tests::on_webkit(|| {
            let content = webkit6::UserContentManager::new();
            let open = view(false, "personal", &content);
            let shy = view(true, "personal", &content);
            assert_ne!(
                open.network_session().map(|s| s.as_ptr()),
                shy.network_session().map(|s| s.as_ptr())
            );
            assert!(shy.network_session().is_some_and(|s| s.is_ephemeral()));
        });
    }
}
