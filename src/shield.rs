//! Port of Shield.swift: an ad blocker that runs before the page.
//!
//! Third-party trackers and ad networks are stopped at the network level, and
//! ad slots hidden, by one content rule list in WebKit's own format (Safari's;
//! WebKitGTK's UserContentFilterStore compiles the same JSON). Compiled once,
//! kept under a name that is the hash of its rules, so a new list replaces the
//! old one and an unchanged one is only looked up.

use serde_json::{Value, json};
use std::cell::RefCell;
use std::collections::BTreeSet;
use webkit6::prelude::*;

const UNWANTED: [&str; 51] = [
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

struct State {
    filter: Option<webkit6::UserContentFilter>,
    waiting: Vec<webkit6::UserContentManager>,
    preparing: bool,
    held: Vec<Box<dyn FnOnce()>>,
    settled: bool,
    trouble: Option<String>,
}

thread_local! {
    static STATE: RefCell<State> = RefCell::new(State { filter: None, waiting: vec![], preparing: false, held: vec![], settled: false, trouble: None });
}

pub fn enabled() -> bool {
    crate::prefs::with(|p| p.shielded())
}

pub fn paused() -> BTreeSet<String> {
    crate::store::settings()
        .strings("shield.paused")
        .into_iter()
        .collect()
}

pub fn is_paused(host: Option<&str>) -> bool {
    host.is_some_and(|h| paused().contains(h))
}

/// Off (or back on) for one site, as the site card's switch does.
pub fn pause(host: &str, off: bool) {
    let mut p = paused();
    if off {
        p.insert(host.to_string());
    } else {
        p.remove(host);
    }
    crate::store::settings().set("shield.paused", p.into_iter().collect::<Vec<_>>());
}

pub fn trouble() -> Option<String> {
    STATE.with(|s| s.borrow().trouble.clone())
}

/// A load waits for the list the first time, at most a second, so the very
/// first page isn't the one that slips through.
pub fn when_ready(load: impl FnOnce() + 'static) {
    let wait = STATE.with(|s| {
        let s = s.borrow();
        !s.settled && s.preparing && enabled()
    });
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

fn store() -> webkit6::UserContentFilterStore {
    webkit6::UserContentFilterStore::new(
        &crate::store::cache_folder()
            .join("ContentFilters")
            .to_string_lossy(),
    )
}

/// Compiles the list (or finds it compiled) and puts it on every page.
pub fn compile() {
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
                        release();
                    }
                },
            );
        }
    });
}

fn ready(filter: webkit6::UserContentFilter, id: &str) {
    let waiting = STATE.with(|s| {
        let mut s = s.borrow_mut();
        s.preparing = false;
        s.filter = Some(filter.clone());
        std::mem::take(&mut s.waiting)
    });
    if enabled() {
        for m in waiting {
            m.add_filter(&filter);
        }
    }
    release();
    // Older lists go: the store keeps each as ContentRuleList-<name>.
    let dir = crate::store::cache_folder().join("ContentFilters");
    if let Ok(entries) = std::fs::read_dir(&dir) {
        for e in entries.flatten() {
            let name = e.file_name().to_string_lossy().to_string();
            if let Some(old) = name.strip_prefix("ContentRuleList-")
                && old != id
                && (old == "office-shield" || old.starts_with("office-shield-"))
            {
                store().remove(old, gtk::gio::Cancellable::NONE, |_| {});
            }
        }
    }
}

/// A page's scripts and rules: the list on it as soon as there is one.
pub fn protect(manager: &webkit6::UserContentManager) {
    let filter = STATE.with(|s| s.borrow().filter.clone());
    match filter {
        Some(f) => {
            if enabled() {
                manager.add_filter(&f);
            }
        }
        None => STATE.with(|s| s.borrow_mut().waiting.push(manager.clone())),
    }
}

/// On or off for a page, by its site (paused there, or the shield off).
pub fn tune(manager: &webkit6::UserContentManager, host: Option<&str>) {
    let Some(f) = STATE.with(|s| s.borrow().filter.clone()) else {
        return;
    };
    manager.remove_filter(&f);
    if enabled() && !is_paused(host) {
        manager.add_filter(&f);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rules_in_upstreams_order_and_shape() {
        let r = rules();
        assert_eq!(r.len(), 51 + 1 + 10 + 4 + 5 + 1);
        assert_eq!(
            r[0]["trigger"]["url-filter"],
            r"^https?://([^/]+\.)?doubleclick\.net[:/]"
        );
        assert_eq!(r[0]["trigger"]["load-type"][0], "third-party");
        assert_eq!(r[51]["action"]["type"], "css-display-none");
        assert!(
            encoded().starts_with(
                r#"[{"action":{"type":"block"},"trigger":{"load-type":["third-party"]"#
            )
        );
        assert_eq!(identifier(&encoded()), identifier(&encoded()));
        assert!(identifier("a") != identifier("b"));
    }
}
