//! Port of ExtensionSiteAccess.swift: where an extension runs, Chrome's
//! "Site access", per extension (#698).
//!
//! Settings › Extensions, an extension's "Runs on", and a right-click on its
//! button. Every site it asked for (as ever, and the default), only the sites
//! you name, or only where you click its button.
//!
//! Linux: upstream holds this in WebKit's own grants, taking away the ones
//! outside the chosen sites and working out the difference against a fresh
//! context. The engine here is Search's own, so the choice is one list on
//! the context (`Context::sites`) that `has_access`, the CORS allowlist and
//! the content scripts' match lists all read. The grants themselves are
//! never touched, so going back to every site brings back everything it
//! held, its optional grants included, with no diffing. As upstream, a page
//! it was on keeps what its scripts already did until that page loads again.

use crate::platform::web_extension::{Context, MatchPattern, controller};
use crate::store::Settings;
use serde_json::{Map, Value, json};
use std::cell::RefCell;
use std::collections::{BTreeSet, HashMap, HashSet};

/// What an extension is let onto.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Mode {
    /// Every site it asked for: what it always was.
    #[default]
    All,
    /// The sites you name, each with its subdomains.
    Some,
    /// None until you click its button, then that tab's site, until the
    /// tab goes to another site.
    Click,
}

impl Mode {
    pub const EVERY: [Mode; 3] = [Mode::All, Mode::Some, Mode::Click];

    pub fn raw(self) -> &'static str {
        match self {
            Mode::All => "all",
            Mode::Some => "some",
            Mode::Click => "click",
        }
    }

    pub fn from_raw(raw: &str) -> Option<Mode> {
        Mode::EVERY.into_iter().find(|m| m.raw() == raw)
    }

    pub fn title(self) -> &'static str {
        match self {
            Mode::All => "All sites",
            Mode::Some => "Some sites",
            Mode::Click => "On click",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct SiteAccess {
    pub mode: Mode,
    /// The sites named for `Some`, as hosts ("example.com"). Kept when
    /// another mode is picked, so going back to it brings them back.
    pub hosts: Vec<String>,
}

impl SiteAccess {
    pub fn restricted(&self) -> bool {
        self.mode != Mode::All
    }

    // MARK: kept

    /// One object per extension, written only once it isn't the default:
    /// an extension never touched has none, and reads as every site.
    pub fn key(id: &str) -> String {
        format!("extensions.sites.{id}")
    }

    pub fn of(id: &str) -> SiteAccess {
        SiteAccess::of_in(id, crate::store::settings())
    }

    pub fn of_in(id: &str, settings: &Settings) -> SiteAccess {
        let Some(Value::Object(kept)) = settings.object(&SiteAccess::key(id)) else {
            return SiteAccess::default();
        };
        let mode = kept
            .get("mode")
            .and_then(Value::as_str)
            .and_then(Mode::from_raw)
            .unwrap_or_default();
        let hosts = kept
            .get("hosts")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .filter_map(Value::as_str)
            .filter_map(SiteAccess::host)
            .collect();
        SiteAccess {
            mode,
            hosts: unique(hosts),
        }
    }

    pub fn save(&self, id: &str) {
        self.save_in(id, crate::store::settings());
    }

    pub fn save_in(&self, id: &str, settings: &Settings) {
        if *self == SiteAccess::default() {
            settings.remove(&SiteAccess::key(id));
            return;
        }
        settings.set(
            &SiteAccess::key(id),
            json!({"mode": self.mode.raw(), "hosts": self.hosts}),
        );
    }

    pub fn forget(id: &str) {
        crate::store::settings().remove(&SiteAccess::key(id));
        CLICKS.with(|c| c.borrow_mut().remove(id));
    }

    // MARK: hosts

    /// The host in what was typed — a site, an address, "*.site" — lower
    /// case, without "www." or a port. `None` for what names no site.
    pub fn host(text: &str) -> Option<String> {
        let mut text = text.trim().to_lowercase();
        if text.is_empty() {
            return None;
        }
        if !text.contains("://") {
            text = format!("http://{text}");
        }
        // "*.site" isn't an address url parses: the wildcard goes first.
        let text = match text.split_once("://") {
            // Nothing between the slashes and the path ("https:///path"):
            // URLComponents finds no host there, where url would take the
            // path's first part for one.
            Some((_, rest)) if rest.starts_with('/') => return None,
            Some((scheme, rest)) => format!("{scheme}://{}", rest.strip_prefix("*.").unwrap_or(rest)),
            None => text,
        };
        let parsed = url::Url::parse(&text).ok()?;
        let mut host = match parsed.host()? {
            url::Host::Domain(d) => d.to_string(),
            url::Host::Ipv4(a) => a.to_string(),
            // An IPv6 address names no site Chrome lets you type here.
            url::Host::Ipv6(_) => return None,
        };
        while host.ends_with('.') {
            host.pop();
        }
        if host.starts_with("www.") && host[4..].contains('.') {
            host.drain(..4);
        }
        let allowed = |c: char| c.is_ascii_lowercase() || c.is_ascii_digit() || ".-_".contains(c);
        if host.is_empty() || !host.chars().all(allowed) || host.starts_with('.') || host.contains("..")
        {
            return None;
        }
        Some(host)
    }

    /// Whether `host` is one of `hosts` or under one: example.com covers
    /// news.example.com, never notexample.com or example.com.evil.
    pub fn covers_any(hosts: &[String], host: &str) -> bool {
        let host = host.to_lowercase();
        hosts
            .iter()
            .any(|h| host == *h || host.ends_with(&format!(".{h}")))
    }

    pub fn covers(&self, host: &str) -> bool {
        match self.mode {
            Mode::All => true,
            Mode::Some => SiteAccess::covers_any(&self.hosts, host),
            Mode::Click => false,
        }
    }

    /// The site a page's address names, for "this site": web pages only.
    pub fn site_of(url: &str) -> Option<String> {
        let u = url::Url::parse(url).ok()?;
        if !matches!(u.scheme(), "http" | "https") {
            return None;
        }
        u.host_str().map(|h| h.trim_matches(['[', ']']).to_lowercase())
    }

    pub fn adding(&self, host: &str) -> SiteAccess {
        let mut hosts = self.hosts.clone();
        hosts.push(host.to_string());
        SiteAccess {
            mode: Mode::Some,
            hosts: unique(hosts),
        }
    }

    pub fn removing(&self, host: &str) -> SiteAccess {
        // The site and anything named under it: taking example.com away
        // shouldn't leave news.example.com quietly allowed.
        let hosts = self
            .hosts
            .iter()
            .filter(|h| {
                *h != host && !h.ends_with(&format!(".{host}")) && !host.ends_with(&format!(".{h}"))
            })
            .cloned()
            .collect();
        SiteAccess {
            mode: self.mode,
            hosts,
        }
    }

    // MARK: patterns

    /// What is left of one pattern an extension asked for, on `host` — and
    /// under it when `subdomains` — as a match pattern's text. The asked-for
    /// scheme and path are kept; `None` when the two don't meet. A pattern
    /// narrower than the host is kept as it is.
    pub fn narrow(scheme: &str, asked: &str, path: &str, host: &str, subdomains: bool) -> Option<String> {
        let mine = if subdomains && !is_address(host) {
            format!("*.{host}")
        } else {
            host.to_string()
        };
        if asked == "*" {
            return Some(format!("{scheme}://{mine}{path}"));
        }
        if let Some(base) = asked.strip_prefix("*.") {
            // Its wildcard covers the host: the host it is, then.
            if host == base || host.ends_with(&format!(".{base}")) {
                return Some(format!("{scheme}://{mine}{path}"));
            }
            // Under the host: kept, when subdomains count.
            if subdomains && base.ends_with(&format!(".{host}")) {
                return Some(format!("{scheme}://{asked}{path}"));
            }
            return None;
        }
        if asked == host || (subdomains && asked.ends_with(&format!(".{host}"))) {
            return Some(format!("{scheme}://{asked}{path}"));
        }
        None
    }

    /// The patterns that let an extension onto `host` as far as it asked,
    /// as few as reach the same (see `fewest`).
    pub fn patterns(asked: &[String], host: &str, subdomains: bool) -> Vec<String> {
        fewest(&SiteAccess::narrowed(asked, host, subdomains))
    }

    /// Every asked-for pattern narrowed to `host`, one each, overlaps and
    /// all: what "Some sites" granted before #2066.
    pub fn narrowed(asked: &[String], host: &str, subdomains: bool) -> Vec<String> {
        let mut texts = BTreeSet::new();
        for pattern in asked.iter().filter_map(|p| MatchPattern::parse(p)) {
            if withheld(&pattern) {
                continue;
            }
            let text = if pattern.matches_all_urls() {
                SiteAccess::narrow("*", "*", "/*", host, subdomains)
            } else {
                SiteAccess::narrow(&pattern.scheme, &pattern.host, &pattern.path, host, subdomains)
            };
            if let Some(text) = text {
                texts.insert(text);
            }
        }
        texts.into_iter().collect()
    }

    /// Extensions that only do their job everywhere: a password manager
    /// fills sign-ins on whatever site you're on. Told, never stopped.
    pub fn needs_every_site(name: &str, said: &Map<String, Value>) -> bool {
        if said.get("privacy.services.passwordSavingEnabled") == Some(&Value::Bool(false)) {
            return true;
        }
        let name = name.to_lowercase();
        [
            "password", "passkey", "1password", "bitwarden", "lastpass", "dashlane", "keeper",
            "proton pass", "nordpass", "enpass", "roboform",
        ]
        .iter()
        .any(|n| name.contains(n))
    }
}

/// An IP address or a one-word host (localhost), which has no subdomains.
fn is_address(host: &str) -> bool {
    !host.contains('.') || host.chars().all(|c| c.is_ascii_digit() || c == '.')
}

/// What is never a website: files, and extension pages.
pub fn withheld(pattern: &MatchPattern) -> bool {
    !pattern.matches_all_urls()
        && !matches!(pattern.scheme.as_str(), "*" | "http" | "https" | "ws" | "wss" | "ftp")
}

fn unique(hosts: Vec<String>) -> Vec<String> {
    let mut seen = HashSet::new();
    hosts.into_iter().filter(|h| seen.insert(h.clone())).collect()
}

/// Whether a host is in the sites "Runs on" leaves it: named with its
/// subdomains, or exactly (a click's site).
pub fn within(sites: &[(String, bool)], host: &str) -> bool {
    let host = host.to_lowercase();
    sites
        .iter()
        .any(|(h, sub)| host == *h || (*sub && host.ends_with(&format!(".{h}"))))
}

/// Every pattern narrowed to the sites, as few as reach the same. Across
/// the sites too: example.com's *.example.com covers what news.example.com
/// would add.
pub fn narrow_all(patterns: &[String], sites: &[(String, bool)]) -> Vec<String> {
    let mut out = BTreeSet::new();
    for (host, sub) in sites {
        out.extend(SiteAccess::narrowed(patterns, host, *sub));
    }
    let mut kept = fewest(&out.into_iter().collect::<Vec<_>>());
    kept.sort();
    kept
}

/// The same sites in as few patterns as it takes. The engine builds a copy
/// of an extension's content scripts for every granted pattern whose host
/// meets a script's, and hands each copy to every page: a wildcard already
/// covers its named hosts, a site's /* its narrower paths, *:// its http://
/// and https:// counterparts, and <all_urls> every web pattern (Enhancer
/// for YouTube's scripts ran four times on every YouTube page, #1465;
/// Augmented Steam's overlapping patterns made gigabytes, #2066). Only a
/// pattern already fully covered by surviving ones is left out, so nothing
/// is reached that wasn't. Patterns that don't parse are kept as they are.
pub fn fewest(patterns: &[String]) -> Vec<String> {
    let mut seen = HashSet::new();
    let unique: Vec<&String> = patterns.iter().filter(|p| seen.insert(p.as_str())).collect();
    let parsed: Vec<Option<MatchPattern>> = unique.iter().map(|p| MatchPattern::parse(p)).collect();
    let kept: Vec<(String, Option<MatchPattern>)> = unique
        .iter()
        .zip(&parsed)
        .filter(|(text, pattern)| {
            let Some(pattern) = pattern else { return true };
            !unique.iter().zip(&parsed).any(|(other_text, other)| {
                let Some(other) = other else { return false };
                other_text.as_str() != text.as_str()
                    && covers(other, pattern)
                    && (!covers(pattern, other) || other_text.as_str() < text.as_str())
            })
        })
        .map(|(t, p)| ((*t).clone(), p.clone()))
        .collect();
    // A *:// pattern is also redundant when both its http:// and https://
    // halves are already covered by surviving http/https patterns (e.g.
    // http://*/* + https://*/* beside *://shop.example/*).
    kept.iter()
        .filter(|(_, pattern)| {
            let Some(pattern) = pattern else { return true };
            if pattern.matches_all_urls() || pattern.scheme != "*" {
                return true;
            }
            let half = |scheme: &str| {
                MatchPattern::parse(&format!("{scheme}://{}{}", pattern.host, pattern.path))
            };
            let (Some(http), Some(https)) = (half("http"), half("https")) else {
                return true;
            };
            let covered = |scheme: &str, inner: &MatchPattern| {
                kept.iter().any(|(_, p)| p.as_ref().is_some_and(|p| p.scheme == scheme && covers(p, inner)))
            };
            !(covered("http", &http) && covered("https", &https))
        })
        .map(|(t, _)| t.clone())
        .collect()
}

/// Whether every address `inner` reaches, `outer` reaches too. `<all_urls>`
/// covers any web pattern (http, https, * — never file:, ftp: or extension
/// schemes), and `*://` covers http:// and https://. Hosts are compared
/// with their "*.": https://example.com/* doesn't cover
/// https://*.example.com/news/*, which reaches news.example.com.
pub fn covers(outer: &MatchPattern, inner: &MatchPattern) -> bool {
    if outer == inner {
        return true;
    }
    if inner.matches_all_urls() {
        return false;
    }
    let inner_scheme = inner.scheme.as_str();
    if outer.matches_all_urls() {
        return matches!(inner_scheme, "http" | "https" | "*");
    }
    let scheme = outer.scheme.as_str();
    if !(scheme == inner_scheme || (scheme == "*" && matches!(inner_scheme, "http" | "https"))) {
        return false;
    }
    let (host, other) = (outer.host.as_str(), inner.host.as_str());
    let host_covered = if host == "*" {
        true
    } else if let Some(base) = host.strip_prefix("*.") {
        let under = other.strip_prefix("*.").unwrap_or(other);
        other != "*" && (under == base || under.ends_with(&format!(".{base}")))
    } else {
        other == host
    };
    host_covered && crate::extension_redirect_policy::wildcard(&inner.path, &outer.path)
}

// MARK: - in force

thread_local! {
    /// Sites given by a click while "Runs on" isn't every site: by
    /// extension, then tab, the site given.
    static CLICKS: RefCell<HashMap<String, HashMap<String, String>>> = RefCell::new(HashMap::new());
}

/// The sites in force for an extension: `None` for every site, otherwise
/// those named (with subdomains) and those its clicks gave (exactly).
pub fn sites_for(access: &SiteAccess, clicks: &[String]) -> Option<Vec<(String, bool)>> {
    if !access.restricted() {
        return None;
    }
    let mut sites: Vec<(String, bool)> = Vec::new();
    if access.mode == Mode::Some {
        sites.extend(access.hosts.iter().map(|h| (h.clone(), true)));
    }
    for host in clicks {
        if !sites.iter().any(|(h, _)| h == host) {
            sites.push((host.clone(), false));
        }
    }
    Some(sites)
}

fn clicks_of(id: &str) -> Vec<String> {
    CLICKS.with(|c| {
        let mut hosts: Vec<String> = c
            .borrow()
            .get(id)
            .map(|tabs| tabs.values().cloned().collect())
            .unwrap_or_default();
        hosts.sort();
        hosts.dedup();
        hosts
    })
}

/// "Runs on" as it stands, put on the context. Run as it loads, before its
/// scripts go onto pages, and whenever the choice or a click changes it.
pub fn put_in_force(context: &Context) {
    let id = &context.unique_identifier;
    *context.sites.borrow_mut() = sites_for(&SiteAccess::of(id), &clicks_of(id));
}

/// After a change: the limit, every page's scripts, the buttons.
fn refresh(context: &Context) {
    put_in_force(context);
    controller::shared().scripts_changed();
    crate::extensions_manager::buttons_changed();
}

/// "Runs on" for an installed extension.
pub fn site_access(id: &str) -> SiteAccess {
    SiteAccess::of(id)
}

pub fn set_site_access(id: &str, access: &SiteAccess) {
    access.save(id);
    if !access.restricted() {
        CLICKS.with(|c| c.borrow_mut().remove(id));
    } else {
        crate::extension_optional_grants::forget_sites(&crate::extension_optional_grants::file(id));
    }
    if let Some(context) = controller::shared().context(id) {
        refresh(&context);
    }
    crate::extensions_manager::changed();
}

/// Whether an extension asks for any website at all — one that doesn't
/// has nothing for "Runs on" to choose.
pub fn asks_for_sites(context: &Context) -> bool {
    let mut asked = context.web_extension.requested_match_patterns();
    for script in context.web_extension.content_scripts() {
        asked.extend(script.matches);
    }
    asked
        .iter()
        .filter_map(|p| MatchPattern::parse(p))
        .any(|p| !withheld(&p))
}

/// Its button pressed on a tab whose site it isn't let onto: that site, for
/// this tab, until the tab goes to another site (Chrome's "on click").
/// Given before the press reaches the extension, so its popup or onClicked
/// finds the page reachable. Its content scripts go onto the page's next
/// load (WebKitGTK puts a script into pages as they load, not into one
/// already there).
pub fn grant_click(context: &Context, tab_id: &str, url: &str) -> bool {
    let id = &context.unique_identifier;
    let access = SiteAccess::of(id);
    let Some(host) = SiteAccess::site_of(url) else {
        return false;
    };
    // Only a site it asked for: its grants, without "Runs on".
    if !access.restricted() || context.has_access(url) || !context.permissions.borrow().has_access(url)
    {
        return false;
    }
    CLICKS.with(|c| {
        c.borrow_mut()
            .entry(id.clone())
            .or_default()
            .insert(tab_id.to_string(), host)
    });
    refresh(context);
    true
}

/// "Run on This Site": the click's grant, without the click.
pub fn run_here(id: &str, browser: &crate::browser::BrowserRef) {
    let Some(context) = controller::shared().context(id) else {
        return;
    };
    let Some(tab) = browser.active() else { return };
    if let Some(url) = tab.address() {
        grant_click(&context, &tab.id, &url);
    }
}

/// Whether it may run on the tab in front now: by "Runs on", or by a click.
pub fn runs_here(id: &str, browser: &crate::browser::BrowserRef) -> bool {
    let Some(context) = controller::shared().context(id) else {
        return false;
    };
    browser
        .active()
        .and_then(|t| t.address())
        .is_some_and(|url| context.has_access(&url))
}

/// A tab went somewhere (or closed, `url` `None`): a click's grant goes once
/// the tab is off the site it was given for.
pub fn left_site(tab_id: &str, url: Option<&str>) {
    let host = url.and_then(SiteAccess::site_of);
    let gone: Vec<String> = CLICKS.with(|c| {
        let mut c = c.borrow_mut();
        let mut gone = Vec::new();
        for (id, tabs) in c.iter_mut() {
            if tabs.get(tab_id).is_some_and(|h| Some(h) != host.as_ref()) {
                tabs.remove(tab_id);
                gone.push(id.clone());
            }
        }
        c.retain(|_, tabs| !tabs.is_empty());
        gone
    });
    for id in gone {
        if let Some(context) = controller::shared().context(&id) {
            refresh(&context);
        }
    }
}

/// The contexts a click gave a site to, for the bench and the tests.
pub fn clicked(id: &str) -> Vec<String> {
    clicks_of(id)
}

#[cfg(test)]
mod tests {

    /// ExtensionSitePatternsTests.swift: "Some sites" and "All sites" grant
    /// the fewest patterns that reach the same addresses (#2066, #2303).
    mod site_patterns {
        use super::super::*;

        const HOSTS: [&str; 18] = [
            "example.com", "www.example.com", "news.example.com", "deep.news.example.com", "mail.example.com",
            "notexample.com", "example.com.evil.test", "other.test", "sub.other.test", "127.0.0.1", "localhost",
            "steampowered.com", "store.steampowered.com", "help.steampowered.com", "steamcommunity.com",
            "x.steamcommunity.com", "isthereanydeal.com", "api.isthereanydeal.com",
        ];
        const PATHS: [&str; 10] = ["/", "/a", "/a/", "/a/b", "/app/123", "/app/?x", "/news/x", "/inbox/1", "/?q=1", "/sub/9/"];

        fn urls() -> Vec<String> {
            let mut out = Vec::new();
            for scheme in ["http", "https"] {
                for host in HOSTS {
                    for port in ["", ":8080"] {
                        for path in PATHS {
                            out.push(format!("{scheme}://{host}{port}{path}"));
                        }
                    }
                }
            }
            out.push("file:///tmp/example".into());
            out.push("ftp://example.com/a".into());
            out
        }

        fn reach(patterns: &[String]) -> Vec<bool> {
            let parsed: Vec<MatchPattern> = patterns.iter().filter_map(|p| MatchPattern::parse(p)).collect();
            urls().iter().map(|u| parsed.iter().any(|p| p.matches_url(u))).collect()
        }

        fn same_reach(before: &[String], after: &[String], label: &str) {
            let (was, now) = (reach(before), reach(after));
            for (index, url) in urls().iter().enumerate() {
                assert_eq!(was[index], now[index], "{label}: {url} — before {before:?}, after {after:?}");
            }
            let distinct: HashSet<&String> = before.iter().collect();
            assert!(after.len() <= distinct.len(), "{label}");
        }

        fn s(list: &[&str]) -> Vec<String> {
            list.iter().map(|x| x.to_string()).collect()
        }

        fn some_sites(asked: &[String], hosts: &[&str]) -> (Vec<String>, Vec<String>) {
            let before: Vec<String> = hosts.iter().flat_map(|h| SiteAccess::narrowed(asked, h, true)).collect();
            let after = fewest(&before);
            (before, after)
        }

        fn cases() -> Vec<(&'static str, Vec<String>, Vec<&'static str>)> {
            vec![
                ("every site, a site and its subdomain named", s(&["<all_urls>"]), vec!["example.com", "news.example.com"]),
                ("*.example.com and www.example.com", s(&["https://*.example.com/*", "https://www.example.com/*", "http://example.com/*"]), vec!["example.com"]),
                ("www named on its own", s(&["https://*.example.com/*", "https://www.example.com/*"]), vec!["www.example.com", "example.com"]),
                ("paths under a site", s(&["*://example.com/a/*", "*://example.com/*", "*://*.example.com/news/*"]), vec!["example.com"]),
                ("a bare host doesn't cover a wildcard's paths", s(&["https://example.com/*", "https://*.example.com/news/*"]), vec!["example.com"]),
                ("addresses and one-word hosts, ports aside", s(&["*://*/*"]), vec!["127.0.0.1", "localhost", "example.com"]),
                ("narrower than the site", s(&["https://mail.example.com/inbox/*", "https://*.news.example.com/*", "https://other.test/a/*"]), vec!["example.com", "other.test"]),
                ("http and https kept apart", s(&["http://*/*", "https://example.com/*", "https://*/*"]), vec!["example.com", "other.test"]),
                ("scheme wildcard beside a scheme", s(&["*://*.example.com/*", "https://www.example.com/a/*"]), vec!["example.com"]),
                ("unrelated site named", s(&["https://*.example.com/*"]), vec!["other.test", "example.com"]),
                ("overlapping hosts named twice", s(&["*://*/*", "*://*.news.example.com/a/*"]), vec!["news.example.com", "deep.news.example.com", "example.com"]),
                ("steam", s(&["*://*.steampowered.com/*", "*://steamcommunity.com/*", "*://*.isthereanydeal.com/",
                    "*://store.steampowered.com/app/*", "*://store.steampowered.com/app/?*", "*://store.steampowered.com/sub/*",
                    "*://steamcommunity.com/id/*", "*://steamcommunity.com/profiles/*", "https://store.steampowered.com/*"]),
                    vec!["steampowered.com", "steamcommunity.com", "isthereanydeal.com"]),
            ]
        }

        #[test]
        fn some_sites_reaches_exactly_what_it_did_before() {
            for (label, asked, hosts) in cases() {
                let (before, after) = some_sites(&asked, &hosts);
                same_reach(&before, &after, label);
                for host in &hosts {
                    let one = SiteAccess::narrowed(&asked, host, false);
                    same_reach(&one, &SiteAccess::patterns(&asked, host, false), &format!("{label}, click on {host}"));
                }
            }
        }

        /// Random sets from a vocabulary that mixes schemes, wildcards,
        /// nested hosts and paths: never one address gained or lost.
        #[test]
        fn fewest_never_changes_what_is_reached() {
            let vocabulary = [
                "<all_urls>", "*://*/*", "https://*/*", "http://*/*", "*://*.example.com/*", "https://*.example.com/*",
                "https://example.com/*", "http://example.com/*", "https://www.example.com/*", "https://example.com/a/*",
                "https://*.example.com/a/*", "https://*.news.example.com/*", "https://news.example.com/*", "https://news.example.com/news/*",
                "*://*.example.com/news/*", "https://example.com/a/b", "https://example.com/", "https://*.example.com/",
                "*://127.0.0.1/*", "*://localhost/*", "https://other.test/*", "*://*.other.test/a/*", "https://example.com/app/?*",
                "https://example.com/app/*", "https://*.com/*",
            ];
            let mut seed: u64 = 0x2066;
            let mut next = move || {
                seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
                (seed >> 33) as u32
            };
            for round in 0..200 {
                let picked: Vec<String> = vocabulary.iter().filter(|_| next() % 4 == 0).map(|x| x.to_string()).collect();
                same_reach(&picked, &fewest(&picked), &format!("round {round}: {picked:?}"));
                let hosts: Vec<&str> = ["example.com", "news.example.com", "other.test", "127.0.0.1"]
                    .into_iter()
                    .filter(|_| next() % 2 == 0)
                    .collect();
                let (before, after) = some_sites(&picked, &hosts);
                same_reach(&before, &after, &format!("round {round} on {hosts:?}: {picked:?}"));
                // Only leaves out: never adds one it wasn't given.
                assert!(fewest(&picked).iter().all(|p| picked.contains(p)));
                assert_eq!(fewest(&picked).is_empty(), picked.is_empty());
            }
        }

        #[test]
        fn covers_compares_hosts_with_their_wildcard() {
            let c = |a: &str, b: &str| covers(&MatchPattern::parse(a).unwrap(), &MatchPattern::parse(b).unwrap());
            assert!(c("https://*.example.com/*", "https://news.example.com/a/*"));
            assert!(c("https://*.example.com/*", "https://*.news.example.com/*"));
            assert!(c("https://example.com/*", "https://example.com/a/*"));
            assert!(!c("https://example.com/*", "https://*.example.com/news/*"));
            assert!(!c("https://*.example.com/*", "https://notexample.com/*"));
            assert!(c("*://*.example.com/*", "https://example.com/*"));
            assert!(c("*://*.example.com/*", "http://news.example.com/a/*"));
            assert!(c("<all_urls>", "https://example.com/a/*"));
            assert!(c("<all_urls>", "*://*/*"));
            assert!(!c("<all_urls>", "file:///*"));
            assert!(!c("<all_urls>", "ftp://example.com/*"));
            assert!(!c("*://*/*", "file:///*"));
            assert!(!c("*://*/*", "ftp://example.com/*"));
            assert!(!c("*://*/*", "<all_urls>"));
            assert!(!c("https://example.com/a/*", "https://example.com/*"));
            assert!(!c("https://*/*", "<all_urls>"));
        }

        /// "Some sites" never holds every website, whatever was asked.
        #[test]
        fn some_sites_never_holds_every_website() {
            let asked = s(&["<all_urls>", "*://*/*", "https://*/*"]);
            let some = narrow_all(&asked, &[("example.com".into(), true), ("other.test".into(), false)]);
            for p in &some {
                let pattern = MatchPattern::parse(p).unwrap();
                assert!(!pattern.matches_all_urls() && !pattern.matches_all_hosts(), "{p}");
                assert!(!pattern.matches_url("https://evil.test/"), "{p}");
            }
        }

        #[test]
        fn all_sites_collapses_web_patterns_under_all_urls_and_wildcard_schemes() {
            let shops: Vec<String> = (1..=30).map(|n| format!("https://shop{n}.example/*"))
                .chain((1..=10).map(|n| format!("http://shop{n}.example/*"))).collect();
            let star_shops: Vec<String> = (1..=30).map(|n| format!("*://shop{n}.example/*")).collect();
            let steam_paths: Vec<String> = (1..=30).map(|n| format!("https://store.steampowered.com/app{n}/*")).collect();
            let cases: Vec<(&str, Vec<String>, Vec<String>, usize)> = vec![
                ("<all_urls> with 40 shop patterns", s(&["<all_urls>"]), shops.clone(), 1),
                ("*://*/* with 40 shop patterns", s(&["*://*/*"]), shops, 1),
                ("http://*/* + https://*/* with 30 *:// shop patterns", s(&["http://*/*", "https://*/*"]), star_shops, 2),
                ("*://*.steampowered.com/* with 30 https:// store paths", s(&["*://*.steampowered.com/*"]), steam_paths, 1),
            ];
            for (label, hosts, content, expected) in cases {
                let all: Vec<String> = hosts.into_iter().chain(content).collect();
                let compact = fewest(&all);
                assert_eq!(compact.len(), expected, "{label}: {compact:?}");
                same_reach(&all, &compact, label);
            }
            // Keeping *:// when both its halves are present must not cycle to empty.
            assert_eq!(
                fewest(&s(&["*://example.com/*", "http://example.com/*", "https://example.com/*"])),
                s(&["*://example.com/*"])
            );
        }
    }
    use super::*;

    fn s(v: &[&str]) -> Vec<String> {
        v.iter().map(|x| x.to_string()).collect()
    }

    #[test]
    fn a_typed_site_reads_as_its_host() {
        assert_eq!(SiteAccess::host("Example.COM").as_deref(), Some("example.com"));
        assert_eq!(SiteAccess::host("https://www.example.com:8080/a?b").as_deref(), Some("example.com"));
        assert_eq!(SiteAccess::host("*.news.example.com").as_deref(), Some("news.example.com"));
        assert_eq!(SiteAccess::host("www.com").as_deref(), Some("www.com"));
        assert_eq!(SiteAccess::host("localhost").as_deref(), Some("localhost"));
        assert_eq!(SiteAccess::host("127.0.0.1").as_deref(), Some("127.0.0.1"));
        assert_eq!(SiteAccess::host("   "), None);
        assert_eq!(SiteAccess::host("exa mple.com"), None);
    }

    #[test]
    fn a_site_covers_its_subdomains_and_nothing_that_only_looks_like_it() {
        let hosts = s(&["example.com"]);
        assert!(SiteAccess::covers_any(&hosts, "example.com"));
        assert!(SiteAccess::covers_any(&hosts, "News.Example.com"));
        assert!(!SiteAccess::covers_any(&hosts, "notexample.com"));
        assert!(!SiteAccess::covers_any(&hosts, "example.com.evil"));
        let on_click = SiteAccess { mode: Mode::Click, hosts: hosts.clone() };
        assert!(!on_click.covers("example.com"));
        assert!(SiteAccess::default().covers("anything.org"));
    }

    #[test]
    fn adding_picks_some_and_removing_takes_what_is_under() {
        let a = SiteAccess::default().adding("example.com").adding("news.example.com").adding("example.com");
        assert_eq!(a.mode, Mode::Some);
        assert_eq!(a.hosts, s(&["example.com", "news.example.com"]));
        let b = a.adding("other.org").removing("example.com");
        assert_eq!(b.hosts, s(&["other.org"]));
        // Taking a subdomain away takes the site named above it too.
        let c = a.removing("news.example.com");
        assert!(c.hosts.is_empty());
    }

    #[test]
    fn narrowing_keeps_scheme_and_path() {
        assert_eq!(SiteAccess::narrow("https", "*", "/api/*", "example.com", true).as_deref(), Some("https://*.example.com/api/*"));
        assert_eq!(SiteAccess::narrow("*", "*.example.com", "/*", "news.example.com", false).as_deref(), Some("*://news.example.com/*"));
        assert_eq!(SiteAccess::narrow("*", "*.a.example.com", "/*", "example.com", true).as_deref(), Some("*://*.a.example.com/*"));
        assert_eq!(SiteAccess::narrow("*", "*.a.example.com", "/*", "example.com", false), None);
        assert_eq!(SiteAccess::narrow("*", "mail.example.com", "/*", "example.com", true).as_deref(), Some("*://mail.example.com/*"));
        assert_eq!(SiteAccess::narrow("*", "other.org", "/*", "example.com", true), None);
        // An address has no subdomains.
        assert_eq!(SiteAccess::narrow("*", "*", "/*", "127.0.0.1", true).as_deref(), Some("*://127.0.0.1/*"));
        assert_eq!(SiteAccess::narrow("*", "*", "/*", "localhost", true).as_deref(), Some("*://localhost/*"));
    }

    #[test]
    fn patterns_skip_files_and_extension_pages() {
        let asked = s(&["<all_urls>", "file:///*", "https://*.github.com/*", "https://gitlab.com/*"]);
        assert_eq!(SiteAccess::narrowed(&asked, "github.com", true), s(&["*://*.github.com/*", "https://*.github.com/*"]));
        assert_eq!(SiteAccess::narrowed(&asked, "gitlab.com", false), s(&["*://gitlab.com/*", "https://gitlab.com/*"]));
        // As few as reach the same: *:// covers its https:// half (#2066).
        assert_eq!(SiteAccess::patterns(&asked, "github.com", true), s(&["*://*.github.com/*"]));
        assert_eq!(SiteAccess::patterns(&asked, "gitlab.com", false), s(&["*://gitlab.com/*"]));
    }

    #[test]
    fn sites_in_force_join_named_and_clicked() {
        assert_eq!(sites_for(&SiteAccess::default(), &s(&["a.com"])), None);
        let some = SiteAccess { mode: Mode::Some, hosts: s(&["example.com"]) };
        assert_eq!(
            sites_for(&some, &s(&["b.org", "example.com"])),
            Some(vec![("example.com".into(), true), ("b.org".into(), false)])
        );
        // On click keeps its named hosts for later but runs on none of them.
        let click = SiteAccess { mode: Mode::Click, hosts: s(&["example.com"]) };
        assert_eq!(sites_for(&click, &[]), Some(vec![]));
        let sites = vec![("example.com".to_string(), true), ("b.org".to_string(), false)];
        assert!(within(&sites, "x.example.com"));
        assert!(within(&sites, "b.org"));
        assert!(!within(&sites, "x.b.org"));
        assert_eq!(narrow_all(&s(&["<all_urls>"]), &sites), s(&["*://*.example.com/*", "*://b.org/*"]));
    }

    #[test]
    fn kept_only_once_it_is_not_the_default() {
        let dir = std::env::temp_dir().join(format!("site-access-{}", std::process::id()));
        let settings = Settings::at(dir.join("settings.json"));
        let some = SiteAccess { mode: Mode::Some, hosts: s(&["example.com"]) };
        some.save_in("abc", &settings);
        assert_eq!(SiteAccess::of_in("abc", &settings), some);
        SiteAccess::default().save_in("abc", &settings);
        assert!(settings.object(&SiteAccess::key("abc")).is_none());
        assert_eq!(SiteAccess::of_in("abc", &settings), SiteAccess::default());
    }

    #[test]
    fn password_managers_are_told() {
        assert!(SiteAccess::needs_every_site("Bitwarden Password Manager", &Map::new()));
        assert!(!SiteAccess::needs_every_site("uBlock Origin Lite", &Map::new()));
    }

    #[test]
    fn a_context_limited_to_sites_reaches_only_them() {
        let dir = std::env::temp_dir().join(format!("site-access-ctx-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(
            dir.join("manifest.json"),
            r#"{"manifest_version":3,"name":"t","version":"1","host_permissions":["<all_urls>"]}"#,
        )
        .unwrap();
        let ext = crate::platform::web_extension::WebExtension::load(&dir).unwrap();
        let context = Context::new(ext, "abc");
        context.grant_requested();
        assert!(context.has_access("https://other.org/"));
        *context.sites.borrow_mut() = Some(vec![("example.com".into(), true)]);
        assert!(context.has_access("https://news.example.com/x"));
        assert!(!context.has_access("https://other.org/"));
        // The grant is still held: back to every site, it is in force again.
        *context.sites.borrow_mut() = None;
        assert!(context.has_access("https://other.org/"));
    }
}
