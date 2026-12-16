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

    /// The patterns that let an extension onto `host` as far as it asked.
    pub fn patterns(asked: &[String], host: &str, subdomains: bool) -> Vec<String> {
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
fn withheld(pattern: &MatchPattern) -> bool {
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

/// Every pattern narrowed to the sites, as one sorted list.
pub fn narrow_all(patterns: &[String], sites: &[(String, bool)]) -> Vec<String> {
    let mut out = BTreeSet::new();
    for (host, sub) in sites {
        out.extend(SiteAccess::patterns(patterns, host, *sub));
    }
    out.into_iter().collect()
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
        assert_eq!(SiteAccess::patterns(&asked, "github.com", true), s(&["*://*.github.com/*", "https://*.github.com/*"]));
        assert_eq!(SiteAccess::patterns(&asked, "gitlab.com", false), s(&["*://gitlab.com/*", "https://gitlab.com/*"]));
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
