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
    // Only a space signed out of the others has a store of its own; every
    // other space shares its profile's (Profiles.store). Personal's is the
    // store there always was; another profile's is a folder of its own, so
    // its spaces are signed in as themselves.
    let here = crate::spaces::read().into_iter().find(|s| s.id == space);
    let own = here.as_ref().is_some_and(|s| s.owns_store());
    let profile = here
        .map(|s| s.profile_id())
        .unwrap_or_else(|| crate::profiles::PERSONAL_ID.to_string());
    let key = if own {
        space.to_string()
    } else if profile == crate::profiles::PERSONAL_ID {
        "shared".to_string()
    } else {
        profile.clone()
    };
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

/// Media that waits for a click: everything, or only sound (upstream's
/// `playback`).
pub fn waits_for_play() -> bool {
    store::settings().bool(crate::prefs::WAITS_KEY)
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
    if crate::store::testing() {
        s.set_enable_write_console_messages_to_stdout(true);
    }
    s
}

/// A page, made as Search makes them.
pub fn view(shy: bool, space: &str, content: &webkit6::UserContentManager) -> webkit6::WebView {
    let session = if shy {
        let session = webkit6::NetworkSession::new_ephemeral();
        crate::site_location::SiteLocation::provide();
        session
    } else {
        session(space)
    };
    let view: webkit6::WebView = gtk::glib::Object::builder()
        .property("network-session", &session)
        .property("settings", settings(shy))
        .property("user-content-manager", content)
        .build();
    view.set_vexpand(true);
    view.set_hexpand(true);
    view
}
