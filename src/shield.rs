//! Port of Shield.swift: an ad blocker that runs before the page.
//!
//! Third-party trackers and ad networks are stopped at the network level, and
//! ad slots hidden, by one content rule list in WebKit's own format (Safari's;
//! WebKitGTK's UserContentFilterStore compiles the same JSON). Compiled once,
//! kept under a name that is the hash of its rules, so a new list replaces the
//! old one and an unchanged one is only looked up.
//!
//! Tabs can also have a second list with the rules their user added in
//! Settings (custom_filters.rs), and local responses for those rules are
//! installed only on matching sites (filter_responses.rs).

use serde_json::{Value, json};
use std::cell::RefCell;
use std::collections::BTreeSet;
use webkit6::prelude::*;

const UNWANTED: [&str; 53] = [
    "doubleclick.net",
    "googlesyndication.com",
    "googleadservices.com",
    "googletagservices.com",
    "google-analytics.com",
    "googletagmanager.com",
    "adservice.google.com",
    "amazon-adsystem.com",
    "adnxs.com",
    "adsrvr.org",
    "criteo.com",
    "criteo.net",
    "taboola.com",
    "outbrain.com",
    "rubiconproject.com",
    "pubmatic.com",
    "openx.net",
    "casalemedia.com",
    "smartadserver.com",
    "sharethrough.com",
    "indexww.com",
    "bidswitch.net",
    "33across.com",
    "teads.tv",
    "moatads.com",
    "adroll.com",
    "scorecardresearch.com",
    "quantserve.com",
    "chartbeat.com",
    "hotjar.com",
    "mouseflow.com",
    "fullstory.com",
    "clarity.ms",
    "mixpanel.com",
    "amplitude.com",
    "segment.com",
    "segment.io",
    "branch.io",
    "appsflyer.com",
    "adjust.com",
    "analytics.tiktok.com",
    "connect.facebook.net",
    "ads-twitter.com",
    "analytics.twitter.com",
    "intergient.com",
    "btloader.com",
    "ad-delivery.net",
    "mentorsticks.com",
    "dns-finder.com",
    "confiant-integrations.net",
    "cloudflareinsights.com",
    // RaiPlay's display and video ads (ad.sxp.smartclip.net, drawn in its
    // s7p_ frames) and Nielsen's audience measurement: a whole-domain block
    // in EasyList and EasyPrivacy respectively.
    "smartclip.net",
    "imrworldwide.com",
];

const SLOTS: [&str; 24] = [
    ".adsbygoogle",
    "ins.adsbygoogle",
    "[id^=\"google_ads_\"]",
    "[id^=\"div-gpt-ad\"]",
    "[id^=\"taboola-\"]",
    "#taboola-below-article",
    "iframe[src*=\"doubleclick.net\"]",
    "iframe[src*=\"googlesyndication\"]",
    "iframe[src*=\"amazon-adsystem\"]",
    ".ad-slot",
    ".ad-slot-container",
    ".top-banner-ad-container",
    ".ad-leaderboard",
    ".ad-billboard",
    ".ad-giga",
    ".ad-mpu",
    ".ad-mrec",
    ".ad-unit",
    ".adunit",
    ".adslot",
    ".dfp-ad",
    ".gpt-ad",
    ".w_ad",
    "",
];

const SLOTS_BY_SITE: [(&[&str], &str); 5] = [
    (&["*as.com", "*elpais.com"], ".ad"),
    (&["*theguardian.com"], ".top-fronts-banner-ad-container"),
    (
        &["*independent.co.uk", "*the-independent.com"],
        "#billboard-wrapper",
    ),
    (&["*cnn.com"], ".ad-slot-header__wrapper"),
    (&["*albumoftheyear.org"], ".headerAd, .homePageAdSquare"),
];

const REDDIT: [&str; 6] = [
    "shreddit-ad-post",
    "shreddit-comments-page-ad",
    "shreddit-sidebar-ad",
    "shreddit-dynamic-ad-link",
    "comment-tree-ad",
    ".promotedlink",
];

pub fn reddit_sites() -> Vec<String> {
    let mut s = vec!["*reddit.com".to_string()];
    if crate::store::testing() {
        s.extend(
            crate::store::settings()
                .strings("test.redditHosts")
                .into_iter()
                .map(|h| format!("*{h}")),
        );
    }
    s
}

pub fn network_filter(domain: &str) -> String {
    format!(r"^https?://([^/]+\.)?{}[:/]", domain.replace('.', r"\."))
}

/// The rules, in upstream's order.
pub fn rules() -> Vec<Value> {
    let mut rules: Vec<Value> = UNWANTED
        .iter()
        .map(|d| json!({"trigger": {"url-filter": network_filter(d), "load-type": ["third-party"]}, "action": {"type": "block"}}))
        .collect();
    let slots: Vec<&str> = SLOTS.iter().copied().filter(|s| !s.is_empty()).collect();
    rules.push(json!({"trigger": {"url-filter": ".*"}, "action": {"type": "css-display-none", "selector": slots.join(", ")}}));
    rules.extend(crate::you_tube_ads::rules());
    // SoundCloud's audio ads and banner boxes (see sound_cloud_ads.rs).
    rules.extend(crate::sound_cloud_ads::rules());
    for (sites, selector) in SLOTS_BY_SITE {
        rules.push(json!({"trigger": {"url-filter": ".*", "if-domain": sites}, "action": {"type": "css-display-none", "selector": selector}}));
    }
    rules.push(json!({"trigger": {"url-filter": ".*", "if-domain": reddit_sites()}, "action": {"type": "css-display-none", "selector": REDDIT.join(", ")}}));
    rules
}

/// Sorted keys, as JSONSerialization's .sortedKeys, so the hash is stable.
pub fn encoded() -> String {
    fn sort(v: &Value) -> Value {
        match v {
            Value::Object(m) => {
                let mut keys: Vec<&String> = m.keys().collect();
                keys.sort();
                Value::Object(keys.into_iter().map(|k| (k.clone(), sort(&m[k]))).collect())
            }
            Value::Array(a) => Value::Array(a.iter().map(sort).collect()),
            o => o.clone(),
        }
    }
    serde_json::to_string(&sort(&Value::Array(rules()))).unwrap_or_default()
}

/// The list's name: upstream's "office-shield-" and a hash of its rules.
pub fn identifier(json: &str) -> String {
    // FNV-1a 64, twice with different seeds: a stable name, not a secret.
    let mut a: u64 = 0xcbf29ce484222325;
    let mut b: u64 = 0x84222325cbf29ce4;
    for byte in json.bytes() {
        a = (a ^ byte as u64).wrapping_mul(0x100000001b3);
        b = (b ^ byte as u64).wrapping_mul(0x100000001b3).rotate_left(5);
    }
    format!("office-shield-{a:016x}{b:016x}")
}

/// What one page's controller holds, as it was last given: the host of its
/// last main-frame navigation decision, and the lists on it, by name.
struct Page {
    manager: gtk::glib::WeakRef<webkit6::UserContentManager>,
    host: Option<String>,
    built_in: Option<String>,
    custom: Vec<String>,
}

#[derive(Default)]
struct State {
    filter: Option<webkit6::UserContentFilter>,
    custom: Vec<webkit6::UserContentFilter>,
    responses: crate::filter_responses::FilterResponses,
    responding: Vec<gtk::glib::WeakRef<webkit6::WebView>>,
    pages: Vec<Page>,
    preparing: bool,
    restoring_custom: bool,
    held: Vec<Box<dyn FnOnce()>>,
    settled: bool,
    trouble: Option<String>,
    watching: bool,
}

thread_local! {
    static STATE: RefCell<State> = RefCell::new(State::default());
}

pub fn enabled() -> bool {
    crate::prefs::with(|p| p.shielded())
}

/// Sites it is off for — the ones it broke. Each covers its subdomains.
pub fn paused() -> BTreeSet<String> {
    crate::store::settings()
        .strings("shield.paused")
        .into_iter()
        .collect()
}

/// A site typed into Settings, as a host: `www.` and a scheme, path or port
/// dropped (SiteAccess.host).
pub fn normalized_host(text: &str) -> Option<String> {
    crate::extension_site_access::SiteAccess::host(text)
}

fn matches(site: &str, host: &str) -> bool {
    let host = host.to_lowercase();
    let host = host.trim_matches('.');
    if host == site {
        return true;
    }
    // Single-label hosts can be paused exactly, never as a suffix.
    site.contains('.') && host.ends_with(&format!(".{site}"))
}

pub fn is_paused(host: Option<&str>) -> bool {
    host.is_some_and(|h| paused().iter().any(|s| matches(s, h)))
}

/// Off (or back on) for one site, as the site card's switch does.
pub fn pause(host: &str, off: bool) {
    let mut p = paused();
    if off {
        p.insert(host.to_string());
    } else {
        p.remove(host);
    }
    save_paused(p);
}

/// On again for a host: every paused site that covers it goes.
pub fn resume_blocking(host: &str) {
    save_paused(paused().into_iter().filter(|s| !matches(s, host)).collect());
}

fn save_paused(sites: BTreeSet<String>) {
    if sites == paused() {
        return;
    }
    crate::store::settings().set("shield.paused", sites.into_iter().collect::<Vec<_>>());
    crate::prefs::told("shield.paused");
    apply();
}

pub fn trouble() -> Option<String> {
    STATE.with(|s| s.borrow().trouble.clone())
}

/// A load waits for the list the first time, at most a second, so the very
/// first page isn't the one that slips through. Custom filters being
/// restored at launch count as the list still being prepared.
pub fn when_ready(load: impl FnOnce() + 'static) {
    let wait = STATE.with(|s| {
        let s = s.borrow();
        !s.settled && (s.preparing || s.restoring_custom)
    }) && enabled();
    if !wait {
        return load();
    }
    let first = STATE.with(|s| {
        let mut s = s.borrow_mut();
        s.held.push(Box::new(load));
        s.held.len() == 1
    });
    if first {
        gtk::glib::timeout_add_local_once(std::time::Duration::from_secs(1), release);
    }
}

pub fn set_restoring_custom_filters(restoring: bool) {
    let changed = STATE.with(|s| {
        let mut s = s.borrow_mut();
        let changed = s.restoring_custom != restoring;
        s.restoring_custom = restoring;
        changed
    });
    if changed {
        release_if_ready();
    }
}

fn release_if_ready() {
    if STATE.with(|s| !s.borrow().preparing && !s.borrow().restoring_custom) {
        release();
    }
}

fn release() {
    let held = STATE.with(|s| {
        let mut s = s.borrow_mut();
        s.settled = true;
        std::mem::take(&mut s.held)
    });
    for h in held {
        h();
    }
}

pub fn store() -> webkit6::UserContentFilterStore {
    webkit6::UserContentFilterStore::new(
        &crate::store::cache_folder()
            .join("ContentFilters")
            .to_string_lossy(),
    )
}

/// Compiles the list (or finds it compiled) and puts it on every page.
pub fn compile() {
    watch();
    if STATE.with(|s| s.borrow().filter.is_some() || s.borrow().preparing) {
        return;
    }
    let json = encoded();
    let id = identifier(&json);
    STATE.with(|s| s.borrow_mut().preparing = true);
    let st = store();
    let id2 = id.clone();
    st.load(&id, gtk::gio::Cancellable::NONE, move |found| match found {
        Ok(f) => ready(f, &id2),
        Err(_) => {
            let bytes = gtk::glib::Bytes::from_owned(json.into_bytes());
            let id3 = id2.clone();
            store().save(
                &id2,
                &bytes,
                gtk::gio::Cancellable::NONE,
                move |r| match r {
                    Ok(f) => ready(f, &id3),
                    Err(e) => {
                        STATE.with(|s| {
                            let mut s = s.borrow_mut();
                            s.preparing = false;
                            s.trouble = Some(e.message().to_string());
                            eprintln!("shield: {}", e.message());
                        });
                        release_if_ready();
                    }
                },
            );
        }
    });
}

/// The switch in Settings: on or off for every open page.
fn watch() {
    if STATE.with(|s| std::mem::replace(&mut s.borrow_mut().watching, true)) {
        return;
    }
    crate::prefs::watch(|key| {
        if key == "shield" {
            apply();
        }
    });
}

fn ready(filter: webkit6::UserContentFilter, id: &str) {
    STATE.with(|s| {
        let mut s = s.borrow_mut();
        s.preparing = false;
        s.filter = Some(filter);
    });
    // Tabs that opened while this was still preparing get it now.
    apply();
    release_if_ready();
    // Older lists go: the store keeps each as ContentRuleList-<name>. Your
    // own filters' lists, and other users of the store, are left alone.
    let dir = crate::store::cache_folder().join("ContentFilters");
    if let Ok(entries) = std::fs::read_dir(&dir) {
        for e in entries.flatten() {
            let name = e.file_name().to_string_lossy().to_string();
            if let Some(old) = name.strip_prefix("ContentRuleList-")
                && old != id
                && !old.starts_with(crate::custom_filters::IDENTIFIER_PREFIX)
                && (old == "office-shield" || old.starts_with("office-shield-"))
            {
                store().remove(old, gtk::gio::Cancellable::NONE, |_| {});
            }
        }
    }
}

fn name(f: &webkit6::UserContentFilter) -> String {
    f.identifier().map(|g| g.to_string()).unwrap_or_default()
}

/// Puts on a page's controller what it should hold, and takes off what it
/// shouldn't: a page heading to another with Shield on, as before, is left
/// as it is rather than its lists taken out and put back.
fn set(manager: &webkit6::UserContentManager, on: bool) {
    let (built_in, custom) = STATE.with(|s| {
        let s = s.borrow();
        if on {
            (s.filter.clone(), s.custom.clone())
        } else {
            (None, vec![])
        }
    });
    let want_built_in = built_in.as_ref().map(name);
    let want_custom: Vec<String> = custom.iter().map(name).collect();
    let (had_built_in, had_custom) = STATE.with(|s| {
        let s = s.borrow();
        s.pages
            .iter()
            .find(|p| p.manager.upgrade().as_ref() == Some(manager))
            .map(|p| (p.built_in.clone(), p.custom.clone()))
            .unwrap_or_default()
    });
    if had_built_in != want_built_in {
        if let Some(old) = &had_built_in {
            manager.remove_filter_by_id(old);
        }
        if let Some(f) = &built_in {
            manager.add_filter(f);
        }
    }
    if had_custom != want_custom {
        for old in &had_custom {
            manager.remove_filter_by_id(old);
        }
        for f in &custom {
            manager.add_filter(f);
        }
    }
    STATE.with(|s| {
        if let Some(p) = s
            .borrow_mut()
            .pages
            .iter_mut()
            .find(|p| p.manager.upgrade().as_ref() == Some(manager))
        {
            p.built_in = want_built_in;
            p.custom = want_custom;
        }
    });
}

/// A page's scripts and rules: registered even if neither list is ready.
pub fn protect(manager: &webkit6::UserContentManager) {
    let host = STATE.with(|s| {
        s.borrow()
            .pages
            .iter()
            .find(|p| p.manager.upgrade().as_ref() == Some(manager))
            .and_then(|p| p.host.clone())
    });
    tune(manager, host.as_deref());
}

/// Before each page: the lists go on or off for the site this tab is
/// heading to. The page keeps that host, even while a list is compiling.
pub fn tune(manager: &webkit6::UserContentManager, host: Option<&str>) {
    STATE.with(|s| {
        let mut s = s.borrow_mut();
        s.pages.retain(|p| p.manager.upgrade().is_some());
        match s
            .pages
            .iter_mut()
            .find(|p| p.manager.upgrade().as_ref() == Some(manager))
        {
            Some(p) => p.host = host.map(str::to_string),
            None => s.pages.push(Page {
                manager: manager.downgrade(),
                host: host.map(str::to_string),
                built_in: None,
                custom: vec![],
            }),
        }
    });
    set(manager, enabled() && !is_paused(host));
}

/// Every page's controller, across all windows and spaces, set again from
/// the host it last headed to; response scripts retired where it is off.
pub fn apply() {
    let views: Vec<webkit6::WebView> = STATE.with(|s| {
        s.borrow()
            .responding
            .iter()
            .filter_map(|w| w.upgrade())
            .collect()
    });
    for web in views {
        let host = web
            .uri()
            .and_then(|u| url::Url::parse(&u).ok())
            .and_then(|u| u.host_str().map(str::to_string));
        if !enabled() || is_paused(host.as_deref()) {
            disable_responses(&web);
        }
    }
    let pages: Vec<(webkit6::UserContentManager, Option<String>)> = STATE.with(|s| {
        s.borrow()
            .pages
            .iter()
            .filter_map(|p| p.manager.upgrade().map(|m| (m, p.host.clone())))
            .collect()
    });
    for (manager, host) in pages {
        set(&manager, enabled() && !is_paused(host.as_deref()));
    }
}

/// The local responses your filters give on this page's site, as a
/// main-frame script at document start in the page's world (#2473).
pub fn response_script(url: Option<&str>, web: Option<&webkit6::WebView>) -> Option<webkit6::UserScript> {
    let u = url::Url::parse(url?).ok()?;
    if !enabled() || !["http", "https"].contains(&u.scheme()) {
        return None;
    }
    let host = u.host_str()?.to_lowercase();
    if is_paused(Some(&host)) {
        return None;
    }
    let source = STATE.with(|s| s.borrow().responses.script(&host))?;
    // A page not built yet has nothing to retire; it is told when it is.
    if let Some(web) = web {
        STATE.with(|s| {
            let mut s = s.borrow_mut();
            s.responding.retain(|w| w.upgrade().is_some_and(|v| &v != web));
            s.responding.push(web.downgrade());
        });
    }
    Some(webkit6::UserScript::new(
        &source,
        webkit6::UserContentInjectedFrames::TopFrame,
        webkit6::UserScriptInjectionTime::Start,
        &[],
        &[],
    ))
}

/// What the response script for an address would be, as a short key: a tab
/// arms its scripts again when it changes.
pub fn response_key(url: Option<&str>) -> usize {
    url.and_then(|u| url::Url::parse(u).ok())
        .and_then(|u| u.host_str().map(str::to_lowercase))
        .filter(|_| enabled())
        .and_then(|h| STATE.with(|s| s.borrow().responses.script(&h)))
        .map_or(0, |s| s.len())
}

/// A page may have saved the wrapper: retire it without replacing whatever
/// the site has since assigned to window.fetch.
fn disable_responses(web: &webkit6::WebView) {
    web.evaluate_javascript(
        "window.dispatchEvent(new Event('search-disable-filter-responses'))",
        None,
        None,
        gtk::gio::Cancellable::NONE,
        |_| {},
    );
    STATE.with(|s| s.borrow_mut().responding.retain(|w| w.upgrade().is_some_and(|v| &v != web)));
}

/// Your own filters' lists and responses, from custom_filters.rs.
pub fn set_custom_list(
    lists: Vec<webkit6::UserContentFilter>,
    responses: crate::filter_responses::FilterResponses,
) {
    let new_responses = STATE.with(|s| s.borrow().responses != responses);
    if new_responses {
        let views: Vec<webkit6::WebView> =
            STATE.with(|s| s.borrow().responding.iter().filter_map(|w| w.upgrade()).collect());
        for web in views {
            disable_responses(&web);
        }
        STATE.with(|s| s.borrow_mut().responses = responses);
    }
    let same = STATE.with(|s| {
        let s = s.borrow();
        s.custom.iter().map(name).eq(lists.iter().map(name))
    });
    if same {
        return;
    }
    STATE.with(|s| s.borrow_mut().custom = lists);
    apply();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rules_in_upstreams_order_and_shape() {
        let r = rules();
        assert_eq!(r.len(), 53 + 1 + 11 + 4 + 5 + 1);
        assert_eq!(
            r[0]["trigger"]["url-filter"],
            r"^https?://([^/]+\.)?doubleclick\.net[:/]"
        );
        assert_eq!(r[0]["trigger"]["load-type"][0], "third-party");
        assert_eq!(r[53]["action"]["type"], "css-display-none");
        assert!(
            encoded().starts_with(
                r#"[{"action":{"type":"block"},"trigger":{"load-type":["third-party"]"#
            )
        );
        assert_eq!(identifier(&encoded()), identifier(&encoded()));
        assert!(identifier("a") != identifier("b"));
        assert!(UNWANTED.contains(&"smartclip.net") && UNWANTED.contains(&"imrworldwide.com"));
    }

    /// Shield's own list (YouTube's and SoundCloud's rules in it, the
    /// ad_status exception's if-frame-url too), and your own filters as the
    /// converter writes them, compiled by WebKitGTK's own store.
    #[test]
    fn lists_compile_in_web_kit() {
        let dir = std::env::temp_dir().join(format!(
            "shield-compile-{}-{}",
            std::process::id(),
            std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        let custom = crate::filter_rules::convert(
            "[Adblock Plus 2.0]\n||ads.example.com^$third-party,script,image\n|https://example.com/ads^*pixel.js|\n|https://example.com/slot^\n/asset[0-9]+\\.png$/\n/ping.js$xmlhttprequest,media,font,stylesheet,subdocument,popup,websocket,other,ping\npixel$domain=news.test|shop.test\npixel$domain=~news.test\n##.ads\n##div[data-ad]\nnews.test##.sponsor\n~shop.test##.promoted\n@@||news.test^$generichide\n@@||other.test^$elemhide\n@@||example.com^$document\n@@|https://ads.example.com/allowed.js|$script\n||alpha.example/events/$redirect=noop.json",
        );
        assert_eq!(custom.skipped, 0);
        let lists = [
            ("built-in", encoded()),
            ("custom", serde_json::to_string(&custom.chunks[0]).unwrap()),
        ];
        // WebKit hands its answer to the default main context (its main run
        // loop), so that is the one turned here; a minute at most, so a
        // store that never answers fails the test rather than holding CI.
        let context = gtk::glib::MainContext::default();
        let finished = context.block_on(gtk::glib::future_with_timeout(std::time::Duration::from_secs(60), async {
            let store = webkit6::UserContentFilterStore::new(&dir.to_string_lossy());
            for (id, json) in lists {
                let bytes = gtk::glib::Bytes::from_owned(json.into_bytes());
                let compiled = store.save_future(id, &bytes).await;
                assert!(compiled.is_ok(), "{id}: {:?}", compiled.err().map(|e| e.message().to_string()));
            }
        }));
        assert!(finished.is_ok(), "WebKit's store didn't answer within a minute");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn allowlist_normalization_and_parent_matching() {
        let site = normalized_host("  HTTPS://WWW.Example.COM.:8443/a?b=1  ").unwrap();
        assert_eq!(site, "example.com");
        assert_eq!(normalized_host(" News.Example.com/path ").as_deref(), Some("news.example.com"));
        assert_eq!(normalized_host("https:///path"), None);
        assert_eq!(normalized_host("just words"), None);

        crate::store::settings().set("shield.paused", Vec::<String>::new());
        pause(&site, true);
        pause("news.example.com", true);
        pause("com", true);
        for host in ["example.com", "www.example.com", "news.example.com", "deep.news.example.com"] {
            assert!(is_paused(Some(host)), "{host}");
        }
        for host in ["notexample.com", "example.com.evil.test", "elsewhere.com"] {
            assert!(!is_paused(Some(host)), "{host}");
        }
        assert!(!is_paused(None));

        resume_blocking("deep.news.example.com");
        assert!(!is_paused(Some("deep.news.example.com")));
        assert_eq!(crate::store::settings().strings("shield.paused"), ["com"]);
    }
}
