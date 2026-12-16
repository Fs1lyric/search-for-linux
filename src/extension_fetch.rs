//! Port of ExtensionFetch.swift: an extension's own fetch to a site it has
//! been granted, sent as Chrome sends it, with the site's cookies.
//!
//! An extension's page or worker asking another site counts as cross-site,
//! so a site's SameSite=Lax cookies never go with it. Claude in Chrome's
//! panel asks claude.ai with credentials, gets no session, and says "Log in"
//! although its tabs are signed in (#837). Chrome counts a host the
//! extension has been granted as same-site.
//!
//! So the shim (ExtensionShims.script.js, copied verbatim) sends such a
//! fetch here over a native port named `search.fetch`: credentials
//! "include" or "same-origin" from the extension's own page or worker to
//! another http(s) origin, and any fetch from its worker to an app on this
//! computer (localhost, which sends no CORS headers). The port says which
//! extension opened it; no page or other extension can speak for it. Only
//! for an address that extension has been granted (checked again on every
//! redirect) does it go out, with the cookies a top-level request would
//! carry, from the store its windows use, and come back in chunks as it
//! arrives, so a stream of server-sent events stays a stream. What the
//! site sets comes back into that store, held to the rules a browser holds
//! a response to (`accepts`). Anything else is answered "pass", and the
//! engine's own fetch runs.
//!
//! Linux: libsoup sends it (one session per fetch, as upstream makes one
//! URLSession each, with no jar of its own), and the cookies are WebKitGTK's
//! CookieManager's. The `regex` crate never backtracks, so upstream's
//! deadlines, lanes and slow-pattern list around header-rule matching have
//! nothing to guard against and are gone. Side panels for extensions aren't
//! shown here, so the store is the one every window shares, or none.
//!
//! `extensions.credentialedFetch` (default on, not in Settings) turns it off.

use crate::platform::web_extension::{Context, MessagePort, controller};
use gtk::glib;
use gtk::prelude::*;
use soup::prelude::*;
use serde_json::{Map, Value, json};
use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::rc::{Rc, Weak};

pub const NAME: &str = "search.fetch";
pub const KEY: &str = "extensions.credentialedFetch";

pub fn on() -> bool {
    crate::store::settings().bool_or(KEY, true)
}

// MARK: - which addresses

/// The extension's own grant for this address, as Chrome's same-site rule
/// reads it: explicit, or by its manifest for an app on this computer.
pub fn granted(url: &str, context: &Context) -> bool {
    granted_with(url, context, true)
}

/// `declared_loopback`: an app on this computer named in the manifest
/// counts too; never for an embedded panel's XHR (#2336).
pub fn granted_with(url: &str, context: &Context, declared_loopback: bool) -> bool {
    let Ok(u) = url::Url::parse(url) else { return false };
    if !matches!(u.scheme(), "http" | "https") {
        return false;
    }
    context.has_access(url)
        || (declared_loopback && loopback(&u) && declares(&u, &context.web_extension.manifest))
}

/// What an extension's panel framed in a website may send its XHR to
/// through Search (OAuth sign-in from embedded panels, #2336): https, or an
/// app on this computer reached without having come from https; never an
/// address carrying a user name or password.
pub fn allows_embedded_xhr(url: &url::Url, previous: Option<&url::Url>) -> bool {
    if !url.username().is_empty() || url.password().is_some() {
        return false;
    }
    if url.scheme() == "https" {
        return true;
    }
    url.scheme() == "http" && previous.is_none_or(|p| p.scheme() != "https") && loopback(url)
}

/// An app on this computer its manifest names with a port, as Chrome takes
/// it: "http://localhost:41595/*" (Eagle's helper). The match patterns here
/// drop the port, as WebKit's do, so it was granted nothing there. Only
/// loopback, only the scheme, host and port named, and only what it asks for
/// outright (host_permissions, or an MV2 extension's permissions).
pub fn declares(url: &url::Url, manifest: &Value) -> bool {
    let scheme = url.scheme();
    let Some(host) = url.host_str() else { return false };
    let port = url.port_or_known_default().unwrap_or(80);
    let shape = regex::Regex::new(r"^(\*|https?)://(localhost|127\.0\.0\.1|\[::1\]):(\d{1,5}|\*)/")
        .expect("pattern");
    let named = ["host_permissions", "permissions"]
        .iter()
        .filter_map(|k| manifest.get(k).and_then(Value::as_array))
        .flatten()
        .filter_map(Value::as_str);
    let bare = |h: &str| h.trim_matches(['[', ']']).to_lowercase();
    for pattern in named {
        let Some(found) = shape.captures(pattern) else { continue };
        let (s, h, p) = (&found[1], &found[2], &found[3]);
        let scheme_ok = if s == "*" {
            matches!(scheme, "http" | "https")
        } else {
            s == scheme
        };
        if !scheme_ok || bare(h) != bare(host) {
            continue;
        }
        if p == "*" || p.parse::<u16>().ok() == Some(port) {
            return true;
        }
    }
    false
}

/// An app on this computer: localhost, 127.0.0.1 or [::1].
pub fn loopback(url: &url::Url) -> bool {
    matches!(url.scheme(), "http" | "https") && url.host_str().is_some_and(loopback_host)
}

/// localhost and every name under it; 127.0.0.0/8 and 0.0.0.0, however
/// written (127.1, 2130706433…); ::1, :: and ::ffff:127.0.0.0/104. A
/// trailing dot or brackets change nothing.
pub fn loopback_host(raw: &str) -> bool {
    let mut host = raw.to_lowercase();
    if host.starts_with('[') && host.ends_with(']') {
        host = host[1..host.len() - 1].to_string();
    }
    while host.ends_with('.') {
        host.pop();
    }
    if host == "localhost" || host.ends_with(".localhost") {
        return true;
    }
    if !host.contains(':') {
        if let Some(address) = inet_aton(&host) {
            return address >> 24 == 127 || address == 0;
        }
        return false;
    }
    let Ok(v6) = host.parse::<std::net::Ipv6Addr>() else { return false };
    let b = v6.octets();
    let zeros = b[..15].iter().all(|x| *x == 0);
    if zeros && (b[15] == 0 || b[15] == 1) {
        return true;
    }
    let mapped = b[..10].iter().all(|x| *x == 0) && b[10] == 0xff && b[11] == 0xff;
    mapped && b[12] == 127
}

/// inet_aton's reading of an IPv4 address: one to four parts, each decimal,
/// octal (a leading 0) or hex (0x), the last filling what is left.
fn inet_aton(text: &str) -> Option<u32> {
    let parts: Vec<&str> = text.split('.').collect();
    if parts.is_empty() || parts.len() > 4 {
        return None;
    }
    let number = |p: &str| -> Option<u64> {
        if p.is_empty() {
            return None;
        }
        if let Some(hex) = p.strip_prefix("0x").or_else(|| p.strip_prefix("0X")) {
            return if hex.is_empty() { Some(0) } else { u64::from_str_radix(hex, 16).ok() };
        }
        if p.len() > 1 && p.starts_with('0') {
            return u64::from_str_radix(&p[1..], 8).ok();
        }
        p.parse::<u64>().ok()
    };
    let values: Vec<u64> = parts.iter().map(|p| number(p)).collect::<Option<_>>()?;
    let (last, head) = values.split_last()?;
    if head.iter().any(|v| *v > 255) {
        return None;
    }
    let room = 32 - 8 * head.len() as u32;
    if *last >= 1u64 << room {
        return None;
    }
    let mut out: u64 = 0;
    for (i, v) in head.iter().enumerate() {
        out |= v << (24 - 8 * i as u32);
    }
    Some((out | last) as u32)
}

// MARK: - which cookies go

/// A cookie as kept, in what the rules here read.
#[derive(Debug, Clone, PartialEq)]
pub struct Kept {
    pub name: String,
    pub domain: String,
    pub path: String,
    pub secure: bool,
    /// Seconds since 1970; `None` for a session cookie.
    pub expires: Option<i64>,
}

impl Kept {
    pub fn of(cookie: &soup::Cookie) -> Kept {
        let mut c = cookie.clone();
        Kept {
            name: c.name().map(|s| s.to_string()).unwrap_or_default(),
            domain: c.domain().map(|s| s.to_string()).unwrap_or_default(),
            path: c.path().map(|s| s.to_string()).unwrap_or_default(),
            secure: c.is_secure(),
            expires: c.expires().map(|e| e.to_unix()),
        }
    }
}

/// Whether a top-level request to `url` would carry `cookie`, SameSite aside.
pub fn sends(cookie: &Kept, url: &url::Url, now: i64) -> bool {
    let Some(host) = url.host_str().map(str::to_lowercase).filter(|h| !h.is_empty()) else {
        return false;
    };
    if cookie.expires.is_some_and(|e| e <= now) {
        return false;
    }
    if cookie.secure && url.scheme() != "https" {
        return false;
    }
    domain_matches(&host, &cookie.domain) && path_matches(raw_path(url), &cookie.path)
}

/// The request's path as sent, percent-encoded, its trailing slash kept.
pub fn raw_path(url: &url::Url) -> &str {
    let p = url.path();
    if p.is_empty() { "/" } else { p }
}

/// RFC 6265 domain-match: a host-only cookie (no leading dot) is its host
/// alone; a domain cookie its domain and every name under it.
pub fn domain_matches(host: &str, cookie_domain: &str) -> bool {
    let domain = cookie_domain.to_lowercase();
    let Some(bare) = domain.strip_prefix('.') else {
        return host == domain;
    };
    !bare.is_empty() && (host == bare || host.ends_with(&domain))
}

/// RFC 6265 path-match.
pub fn path_matches(path: &str, cookie_path: &str) -> bool {
    let prefix = if cookie_path.is_empty() { "/" } else { cookie_path };
    path == prefix
        || (path.starts_with(prefix)
            && (prefix.ends_with('/') || path[prefix.len()..].starts_with('/')))
}

// MARK: - which cookies are kept

/// One Set-Cookie line, read for the rules: the cookie, whether it named a
/// Domain, and whether it was Partitioned (never kept: it would be kept
/// unpartitioned).
#[derive(Debug, Clone, PartialEq)]
pub struct Incoming {
    pub cookie: Kept,
    pub named_domain: bool,
}

/// What a Set-Cookie line says beyond the cookie libsoup reads: whether it
/// is partitioned, and whether it named a Domain.
pub fn line_attributes(line: &str) -> (bool, bool) {
    let attributes: Vec<String> = line
        .split(';')
        .skip(1)
        .map(|a| a.trim().to_lowercase())
        .collect();
    let partitioned = attributes
        .iter()
        .any(|a| a == "partitioned" || a.starts_with("partitioned="));
    let named = attributes
        .iter()
        .any(|a| a.starts_with("domain=") && a.len() > "domain=".len());
    (partitioned, named)
}

/// Whether a browser would take this cookie from a response from `url`
/// (RFC 6265bis): libsoup's parser checks little of it.
/// `stored`: the cookies of that name already kept, for the rule that a
/// response not over https never replaces nor removes a Secure one.
/// `is_suffix`: the public suffix test (`None`: none known, so a named
/// Domain is taken only when it is the host itself).
pub fn accepts(set: &Incoming, url: &url::Url, stored: &[Kept], is_suffix: Option<&dyn Fn(&str) -> bool>) -> bool {
    let cookie = &set.cookie;
    let Some(host) = url.host_str().map(|h| h.trim_matches(['[', ']']).to_lowercase()) else {
        return false;
    };
    if host.is_empty() {
        return false;
    }
    let secure_response = url.scheme() == "https";
    let domain = cookie.domain.to_lowercase().trim_matches('.').to_string();
    let address = host.contains(':') || host.chars().all(|c| c.is_ascii_digit() || c == '.');
    // Its domain is the host, or one the host is under.
    if !(domain == host || host.ends_with(&format!(".{domain}"))) {
        return false;
    }
    if set.named_domain {
        // An address takes host-only cookies only.
        if address {
            return false;
        }
        if domain != host {
            // Never a public suffix (com, co.uk, github.io), and never
            // without a list to tell.
            let Some(is_suffix) = is_suffix else { return false };
            if !domain.contains('.') || is_suffix(&domain) {
                return false;
            }
        }
    }
    // Secure only from https.
    if cookie.secure && !secure_response {
        return false;
    }
    let name = cookie.name.to_lowercase();
    if name.starts_with("__secure-") && !(cookie.secure && secure_response) {
        return false;
    }
    if name.starts_with("__host-")
        && !(cookie.secure && secure_response && !set.named_domain && cookie.path == "/")
    {
        return false;
    }
    // Leave Secure cookies alone: not replaced, nor removed, by a response
    // that isn't https.
    if !secure_response {
        for old in stored.iter().filter(|o| o.secure && o.name == cookie.name) {
            let old_domain = old.domain.to_lowercase().trim_matches('.').to_string();
            let overlap = old_domain == domain
                || old_domain.ends_with(&format!(".{domain}"))
                || domain.ends_with(&format!(".{old_domain}"));
            if overlap && (path_matches(&cookie.path, &old.path) || path_matches(&old.path, &cookie.path)) {
                return false;
            }
        }
    }
    true
}

// MARK: - its own header rules

// An extension's declarativeNetRequest rules that change request headers
// apply, in Chrome, to its own requests too. A fetch sent here goes past
// the engine, so the shim hands the extension's own rules over with each
// fetch, and the ones that match are applied here: only for an extension
// that may use declarativeNetRequest, only to an address it has, and never
// to the headers below, which are the browser's to set.

/// Never changed by a rule: how the request is framed and sent, and its
/// cookies (which come from the store, see `sign`).
const NEVER_BY_RULE: [&str; 12] = [
    "host", "content-length", "transfer-encoding", "connection", "keep-alive", "te", "trailer",
    "upgrade", "expect", "cookie", "cookie2", "accept-encoding",
];

fn token(name: &str) -> bool {
    !name.is_empty()
        && name
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || "!#$%&'*+.^_`|~-".contains(c))
}

pub fn rule_may_change(name: &str) -> bool {
    let lower = name.to_lowercase();
    token(name) && !NEVER_BY_RULE.contains(&lower.as_str()) && !lower.starts_with("proxy-")
}

/// A header value that would end its line: CR, LF or NUL.
pub fn breaks_line(value: &str) -> bool {
    value.chars().any(|c| matches!(c, '\r' | '\n' | '\0'))
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HeaderChange {
    pub name: String,
    pub operation: String,
    pub value: Option<String>,
}

/// What the rules that match this request do to its headers, as Chrome
/// orders them: the highest priority first; an allow rule at the same or a
/// higher priority than a header rule cancels it; for each header the first
/// rule decides — a set or a remove ends it, an append lets only later
/// appends add to it. Nothing for a request to an app on this computer may
/// touch its Origin or Sec-* headers: local apps go by Origin.
pub fn header_changes(rules: &[Value], url: &url::Url, method: &str) -> Vec<HeaderChange> {
    struct Hit<'a> {
        priority: i64,
        id: i64,
        allow: bool,
        rule: &'a Value,
    }
    let mut matching = Vec::new();
    for rule in rules {
        let kind = rule.pointer("/action/type").and_then(Value::as_str).unwrap_or("");
        if kind != "modifyHeaders" && kind != "allow" {
            continue;
        }
        let empty = Map::new();
        let condition = rule.get("condition").and_then(Value::as_object).unwrap_or(&empty);
        if !rule_matches(condition, url, method) {
            continue;
        }
        matching.push(Hit {
            priority: rule.get("priority").and_then(Value::as_i64).unwrap_or(1),
            id: rule.get("id").and_then(Value::as_i64).unwrap_or(0),
            allow: kind == "allow",
            rule,
        });
    }
    let allowed_above = matching.iter().filter(|h| h.allow).map(|h| h.priority).max();
    let mut ordered: Vec<&Hit> = matching
        .iter()
        .filter(|h| !h.allow && allowed_above.is_none_or(|a| h.priority > a))
        .collect();
    ordered.sort_by(|a, b| b.priority.cmp(&a.priority).then(a.id.cmp(&b.id)));
    let local = loopback(url);
    let mut first: HashMap<String, String> = HashMap::new();
    let mut changes = Vec::new();
    for hit in ordered {
        let entries = hit
            .rule
            .pointer("/action/requestHeaders")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default();
        for entry in entries {
            let Some(name) = entry.get("header").and_then(Value::as_str) else { continue };
            let Some(operation) = entry.get("operation").and_then(Value::as_str) else { continue };
            if !rule_may_change(name) || !["set", "remove", "append"].contains(&operation) {
                continue;
            }
            let key = name.to_lowercase();
            if local && (key == "origin" || key.starts_with("sec-")) {
                continue;
            }
            let value = entry.get("value").and_then(Value::as_str).map(String::from);
            if operation != "remove" && value.as_deref().is_none_or(breaks_line) {
                continue;
            }
            if let Some(decided) = first.get(&key) {
                if decided != "append" || operation != "append" {
                    continue;
                }
            }
            first.entry(key).or_insert_with(|| operation.to_string());
            changes.push(HeaderChange {
                name: name.to_string(),
                operation: operation.to_string(),
                value,
            });
        }
    }
    changes
}

/// The changes, onto a request's headers (name, value pairs).
pub fn apply(changes: &[HeaderChange], headers: &mut Vec<(String, String)>) {
    for change in changes {
        let same = |(n, _): &(String, String)| n.eq_ignore_ascii_case(&change.name);
        match change.operation.as_str() {
            "remove" => headers.retain(|h| !same(h)),
            "set" => {
                headers.retain(|h| !same(h));
                if let Some(v) = &change.value {
                    headers.push((change.name.clone(), v.clone()));
                }
            }
            _ => {
                if let Some(v) = &change.value {
                    match headers.iter_mut().find(|h| same(h)) {
                        Some(h) => h.1 = format!("{}, {v}", h.1),
                        None => headers.push((change.name.clone(), v.clone())),
                    }
                }
            }
        }
    }
}

/// Whether a rule's condition takes this request, as Chrome reads it for a
/// request the extension itself makes: resource type xmlhttprequest, from
/// no tab and no site. A condition this can't judge (domainType, initiator
/// domains), or a regexFilter Chrome wouldn't take, doesn't match.
pub fn rule_matches(c: &Map<String, Value>, url: &url::Url, method: &str) -> bool {
    let Some(host) = url.host_str().map(str::to_lowercase) else { return false };
    let strings = |key: &str| -> Option<Vec<String>> {
        c.get(key).and_then(Value::as_array).map(|a| {
            a.iter()
                .filter_map(Value::as_str)
                .map(str::to_lowercase)
                .collect()
        })
    };
    let ints = |key: &str| -> Option<Vec<i64>> {
        c.get(key)
            .and_then(Value::as_array)
            .map(|a| a.iter().filter_map(Value::as_i64).collect())
    };
    let under = |domains: &[String]| {
        domains
            .iter()
            .any(|d| host == *d || host.ends_with(&format!(".{d}")))
    };
    let method = method.to_lowercase();
    if c.contains_key("domainType") || c.contains_key("initiatorDomains") || c.contains_key("domains") {
        return false;
    }
    if strings("resourceTypes").is_some_and(|t| !t.iter().any(|x| x == "xmlhttprequest")) {
        return false;
    }
    if strings("excludedResourceTypes").is_some_and(|t| t.iter().any(|x| x == "xmlhttprequest")) {
        return false;
    }
    if strings("requestMethods").is_some_and(|m| !m.contains(&method)) {
        return false;
    }
    if strings("excludedRequestMethods").is_some_and(|m| m.contains(&method)) {
        return false;
    }
    if strings("requestDomains").is_some_and(|d| !under(&d)) {
        return false;
    }
    if strings("excludedRequestDomains").is_some_and(|d| under(&d)) {
        return false;
    }
    if ints("tabIds").is_some_and(|t| !t.contains(&-1)) {
        return false;
    }
    if ints("excludedTabIds").is_some_and(|t| t.contains(&-1)) {
        return false;
    }
    let sensitive = c
        .get("isUrlFilterCaseSensitive")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    let address = url.as_str();
    if let Some(filter) = c.get("urlFilter").and_then(Value::as_str) {
        if filter.len() > 4096 || address.len() > 8192 {
            return false;
        }
        if !url_filter_matches(filter, address, sensitive) {
            return false;
        }
    }
    if let Some(source) = c.get("regexFilter").and_then(Value::as_str) {
        if address.len() > 2048 {
            return false;
        }
        return compiled(source, sensitive).is_some_and(|r| r.is_match(address));
    }
    true
}

/// A regexFilter as Chrome takes it (RE2): not over 2 KB. The `regex` crate
/// is RE2's kind, so it refuses backreferences and lookaround itself, and
/// never backtracks.
pub fn regex_allowed(source: &str) -> bool {
    !source.is_empty() && source.len() <= 2048
}

thread_local! {
    static REGEXES: RefCell<HashMap<(bool, String), Option<regex::Regex>>> = RefCell::new(HashMap::new());
}

fn compiled(source: &str, case_sensitive: bool) -> Option<regex::Regex> {
    if !regex_allowed(source) {
        return None;
    }
    REGEXES.with(|r| {
        let mut r = r.borrow_mut();
        let key = (case_sensitive, source.to_string());
        if let Some(found) = r.get(&key) {
            return found.clone();
        }
        if r.len() >= 1000 {
            r.clear();
        }
        let made = regex::RegexBuilder::new(source)
            .case_insensitive(!case_sensitive)
            .size_limit(1 << 20)
            .build()
            .ok();
        r.insert(key, made.clone());
        made
    })
}

/// Chrome's urlFilter, matched without a regular expression: `||` anchors
/// at the start of a domain label, `|` at the start or end of the address,
/// `*` is anything, `^` a separator (or the end).
pub fn url_filter_matches(filter: &str, address: &str, case_sensitive: bool) -> bool {
    let lower = |s: &str| if case_sensitive { s.to_string() } else { s.to_lowercase() };
    let mut pattern: Vec<char> = lower(filter).chars().collect();
    let text: Vec<char> = lower(address).chars().collect();
    let (mut domain_anchor, mut start_anchor, mut end_anchor) = (false, false, false);
    if pattern.starts_with(&['|', '|']) {
        domain_anchor = true;
        pattern.drain(..2);
    } else if pattern.first() == Some(&'|') {
        start_anchor = true;
        pattern.remove(0);
    }
    if pattern.last() == Some(&'|') {
        end_anchor = true;
        pattern.pop();
    }
    let starts: Vec<Option<usize>> = if domain_anchor {
        let Some(colon) = (0..text.len().saturating_sub(2))
            .find(|&k| text[k] == ':' && text[k + 1] == '/' && text[k + 2] == '/')
        else {
            return false;
        };
        let host_start = colon + 3;
        let mut host_end = host_start;
        while host_end < text.len() && !matches!(text[host_end], '/' | '?' | '#') {
            host_end += 1;
        }
        let mut s = vec![Some(host_start)];
        s.extend((host_start..host_end).filter(|&k| text[k] == '.').map(|k| Some(k + 1)));
        s
    } else if start_anchor {
        vec![Some(0)]
    } else {
        vec![None]
    };
    let separator = |c: char| !(c.is_alphanumeric() || matches!(c, '_' | '-' | '.' | '%'));
    for start in starts {
        let (body, from) = match start {
            None => {
                let mut b = vec!['*'];
                b.extend(&pattern);
                (b, 0)
            }
            Some(at) => (pattern.clone(), at),
        };
        if wildcard(&body, &text[from.min(text.len())..], end_anchor, &separator) {
            return true;
        }
    }
    false
}

/// `*` and `^` matched greedily with one point to come back to: the classic
/// linear wildcard match.
fn wildcard(p: &[char], t: &[char], to_end: bool, separator: &dyn Fn(char) -> bool) -> bool {
    let (mut i, mut j) = (0usize, 0usize);
    let (mut star, mut mark): (Option<usize>, usize) = (None, 0);
    while j < t.len() {
        if i < p.len() && p[i] == '*' {
            star = Some(i);
            mark = j;
            i += 1;
            continue;
        }
        if i < p.len() && (if p[i] == '^' { separator(t[j]) } else { p[i] == t[j] }) {
            i += 1;
            j += 1;
            continue;
        }
        if !to_end && i == p.len() {
            return true;
        }
        if let Some(s) = star {
            i = s + 1;
            mark += 1;
            j = mark;
            continue;
        }
        return false;
    }
    // The address is spent: what is left must be `*`s, and a `^` may stand
    // for its end.
    while i < p.len() && (p[i] == '*' || p[i] == '^') {
        i += 1;
    }
    i == p.len()
}

// MARK: - the request

/// Headers the page may not set, as fetch forbids them; the browser sets
/// its own.
const FORBIDDEN: [&str; 23] = [
    "cookie", "cookie2", "host", "origin", "referer", "content-length", "connection", "keep-alive",
    "te", "trailer", "transfer-encoding", "upgrade", "via", "expect", "date", "dnt",
    "accept-encoding", "accept-charset", "access-control-request-headers",
    "access-control-request-method", "x-http-method", "x-http-method-override", "x-method-override",
];

/// A method fetch may send: a token, and not one fetch forbids.
pub fn allowed_method(method: &str) -> bool {
    token(method) && !["CONNECT", "TRACE", "TRACK"].contains(&method.to_uppercase().as_str())
}

/// The page's headers that may go: none fetch forbids.
pub fn sendable(name: &str) -> bool {
    let lower = name.to_lowercase();
    token(name)
        && !FORBIDDEN.contains(&lower.as_str())
        && !lower.starts_with("sec-")
        && !lower.starts_with("proxy-")
}

/// Headers that follow a redirect to another origin: the CORS-safelisted
/// ones, and the browser's own.
const FOLLOWS_ACROSS_ORIGINS: [&str; 6] = [
    "accept", "accept-language", "content-language", "content-type", "user-agent", "origin",
];

pub fn same_origin(a: &url::Url, b: &url::Url) -> bool {
    a.origin() == b.origin()
}

/// A redirect's next headers: across origins, only what follows, and an
/// Origin that says it came from no origin in particular.
pub fn hop(headers: &[(String, String)], from: &url::Url, to: &url::Url) -> Vec<(String, String)> {
    if same_origin(from, to) {
        return headers.to_vec();
    }
    headers
        .iter()
        .filter(|(n, _)| FOLLOWS_ACROSS_ORIGINS.contains(&n.to_lowercase().as_str()))
        .map(|(n, v)| {
            if n.eq_ignore_ascii_case("origin") {
                (n.clone(), "null".to_string())
            } else {
                (n.clone(), v.clone())
            }
        })
        .collect()
}

// MARK: - which store

thread_local! {
    /// The window each extension's popup was last opened from: its fetch
    /// goes with that window's cookies.
    static POPUP_FROM: RefCell<HashMap<String, Weak<crate::browser::Browser>>> = RefCell::new(HashMap::new());
    static OPEN: RefCell<Vec<Rc<Exchange>>> = const { RefCell::new(Vec::new()) };
}

/// Its popup opened in this window (extensions_ui::open_popup).
pub fn popup_opened(id: &str, browser: &crate::browser::BrowserRef) {
    POPUP_FROM.with(|p| p.borrow_mut().insert(id.to_string(), Rc::downgrade(browser)));
}

/// The store whose cookies go: the popup's window's, or that every window
/// shares — and none when windows of different spaces are open, as it
/// isn't known whose sign-in to send.
fn store(id: &str, popup: bool) -> Option<webkit6::NetworkSession> {
    if popup {
        if let Some(b) = POPUP_FROM.with(|p| p.borrow().get(id).and_then(Weak::upgrade)) {
            return Some(crate::web::session(&b.space.borrow()));
        }
    }
    let sessions: Vec<webkit6::NetworkSession> = crate::extension_api::browsers()
        .iter()
        .map(|b| crate::web::session(&b.space.borrow()))
        .collect();
    only(&sessions).cloned()
}

/// The one, if they are all that one.
pub fn only<T: PartialEq>(items: &[T]) -> Option<&T> {
    let first = items.first()?;
    items.iter().all(|x| x == first).then_some(first)
}

fn cookies_at(manager: &webkit6::CookieManager, url: &str) -> futures_channel::oneshot::Receiver<Vec<soup::Cookie>> {
    let (tx, rx) = futures_channel::oneshot::channel();
    manager.cookies(url, None::<&gtk::gio::Cancellable>, move |r| {
        let _ = tx.send(r.unwrap_or_default());
    });
    rx
}

fn all_cookies(manager: &webkit6::CookieManager) -> futures_channel::oneshot::Receiver<Vec<soup::Cookie>> {
    let (tx, rx) = futures_channel::oneshot::channel();
    manager.all_cookies(None::<&gtk::gio::Cancellable>, move |r| {
        let _ = tx.send(r.unwrap_or_default());
    });
    rx
}

/// What a response from a granted address sets, into the store; each
/// cookie, and each removal, only as `accepts` allows.
async fn keep(message: &soup::Message, url: &url::Url, manager: &webkit6::CookieManager) {
    let mut lines = Vec::new();
    if let Some(headers) = message.response_headers() {
        headers.foreach(|name, value| {
            if name.eq_ignore_ascii_case("set-cookie") {
                lines.push(value.to_string());
            }
        });
    }
    if lines.is_empty() {
        return;
    }
    let Ok(origin) = glib::Uri::parse(url.as_str(), glib::UriFlags::NONE) else { return };
    let all: Vec<soup::Cookie> = all_cookies(manager).await.unwrap_or_default();
    let all_kept: Vec<(Kept, soup::Cookie)> = all.iter().map(|c| (Kept::of(c), c.clone())).collect();
    let is_suffix = |name: &str| soup::tld_domain_is_public_suffix(name);
    let now = glib::DateTime::now_utc().map(|d| d.to_unix()).unwrap_or(0);
    for line in lines {
        let (partitioned, named) = line_attributes(&line);
        if partitioned {
            continue;
        }
        let Some(cookie) = soup::Cookie::parse(&line, Some(&origin)) else { continue };
        let incoming = Incoming {
            cookie: Kept::of(&cookie),
            named_domain: named,
        };
        let named_same: Vec<Kept> = all_kept
            .iter()
            .filter(|(k, _)| k.name == incoming.cookie.name)
            .map(|(k, _)| k.clone())
            .collect();
        if !accepts(&incoming, url, &named_same, Some(&is_suffix)) {
            continue;
        }
        if incoming.cookie.expires.is_some_and(|e| e <= now) {
            for (k, old) in &all_kept {
                if k.name == incoming.cookie.name
                    && k.domain.eq_ignore_ascii_case(&incoming.cookie.domain)
                    && k.path == incoming.cookie.path
                {
                    manager.delete_cookie(old, None::<&gtk::gio::Cancellable>, |_| {});
                }
            }
        } else {
            manager.add_cookie(&cookie, None::<&gtk::gio::Cancellable>, |_| {});
        }
    }
}

// MARK: - the exchange

/// One fetch, from the shim's hello to its end.
pub struct Exchange {
    port: Rc<MessagePort>,
    extension: String,
    origin: String,
    id: RefCell<Option<String>>,
    session: soup::Session,
    ended: Cell<bool>,
}

/// A port to `search.fetch` opened (extension_native::connect).
pub fn connect(port: Rc<MessagePort>, extension_id: &str) {
    let session = soup::Session::new();
    crate::proxy::stamp(&session);
    let exchange = Rc::new(Exchange {
        port: port.clone(),
        extension: extension_id.to_string(),
        origin: format!("{}://{extension_id}", crate::extensions::SCHEME),
        id: RefCell::new(None),
        session,
        ended: Cell::new(false),
    });
    let weak = Rc::downgrade(&exchange);
    *port.message_handler.borrow_mut() = Some(Box::new(move |message| {
        if let Some(e) = weak.upgrade() {
            e.take(message);
        }
    }));
    let weak = Rc::downgrade(&exchange);
    *port.disconnect_handler.borrow_mut() = Some(Box::new(move || {
        if let Some(e) = weak.upgrade() {
            e.end();
        }
    }));
    OPEN.with(|o| o.borrow_mut().push(exchange));
}

/// What the shim asked for, read.
struct Ask {
    url: url::Url,
    method: String,
    headers: Vec<(String, String)>,
    body: Option<Vec<u8>>,
    mode: String,
    rules: Vec<Value>,
    tell: Option<String>,
    store: Option<webkit6::NetworkSession>,
    /// An embedded panel's XHR (#2336): no cookies, no declared loopback,
    /// https only, and only when it carries its own Authorization.
    xhr: bool,
}

impl Exchange {
    fn post(&self, message: Value) {
        if !self.port.is_disconnected() {
            self.port.send_message(&message);
        }
    }

    fn take(self: &Rc<Self>, message: &Value) {
        // A worker's shim asks every port to an app whether it has arrived.
        if let Some(word) = message.get("__searchNative") {
            if word.as_str() == Some("here?") {
                self.post(json!({"__searchNative": "here"}));
            }
            return;
        }
        let Some(asked) = message.get("fetch").and_then(Value::as_str) else { return };
        // Said again until heard: a repeat is only acknowledged.
        self.post(json!({"accepted": asked}));
        if self.id.borrow().is_some() {
            return;
        }
        *self.id.borrow_mut() = Some(asked.to_string());
        match self.read(message) {
            Ok(ask) => {
                let me = self.clone();
                glib::MainContext::default().spawn_local(async move { me.run(ask).await });
            }
            Err(true) => self.fail(),
            Err(false) => self.pass(),
        }
    }

    /// The hello, read and checked. `Err(true)`: refused outright (a
    /// forbidden method); `Err(false)`: not for here, the engine's own
    /// fetch runs.
    fn read(&self, message: &Value) -> Result<Ask, bool> {
        let s = |k: &str| message.get(k).and_then(Value::as_str);
        let mode = s("redirect").unwrap_or("follow").to_string();
        let method = s("method").unwrap_or("GET").to_string();
        if !allowed_method(&method) {
            return Err(true);
        }
        let context = controller::shared().context(&self.extension).ok_or(false)?;
        let address = s("url").ok_or(false)?;
        let url = url::Url::parse(address).map_err(|_| false)?;
        let xhr = message.get("xhr").and_then(Value::as_bool) == Some(true);
        let permitted = granted_with(address, &context, !xhr) && (!xhr || allows_embedded_xhr(&url, None));
        if !on() || !permitted || !["follow", "manual", "error"].contains(&mode.as_str()) {
            return Err(false);
        }
        // An app on this computer is reached without a store: a worker's
        // fetch there comes here for CORS, not for cookies. An embedded
        // panel's XHR never carries the browser's cookies.
        let popup = message.get("popup").and_then(Value::as_bool) == Some(true);
        let store = if xhr { None } else { store(&self.extension, popup) };
        if !xhr && store.is_none() && !loopback(&url) {
            return Err(false);
        }
        let store = if s("credentials") == Some("omit") { None } else { store };
        let mut headers: Vec<(String, String)> = message
            .get("headers")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .filter_map(|pair| {
                let pair = pair.as_array()?;
                let (n, v) = (pair.first()?.as_str()?, pair.get(1)?.as_str()?);
                (pair.len() == 2 && sendable(n) && !breaks_line(v)).then(|| (n.to_string(), v.to_string()))
            })
            .collect();
        headers.retain(|(n, _)| !n.eq_ignore_ascii_case("user-agent"));
        // An XHR without its own sign-in is the page's to make.
        if xhr && !headers.iter().any(|(n, v)| n.eq_ignore_ascii_case("authorization") && !v.is_empty()) {
            return Err(false);
        }
        headers.push(("Origin".into(), self.origin.clone()));
        if let Some(agent) = s("userAgent").filter(|a| !breaks_line(a)) {
            headers.push(("User-Agent".into(), agent.to_string()));
        }
        let body = s("body").map(|b| glib::base64_decode(b).to_vec());
        let may_rule = context.has_permission("declarativeNetRequest")
            || context.has_permission("declarativeNetRequestWithHostAccess");
        let rules = match message.get("headerRules").and_then(Value::as_array) {
            Some(r) if may_rule => r.iter().take(500).cloned().collect(),
            _ => Vec::new(),
        };
        let tell = s("tell")
            .filter(|t| ["sent", "headers", "extra"].contains(t) && context.has_permission("webRequest"))
            .map(String::from);
        Ok(Ask {
            url,
            method,
            headers,
            body,
            mode,
            rules,
            tell,
            store,
            xhr,
        })
    }

    async fn run(self: Rc<Self>, mut ask: Ask) {
        let manager = ask.store.as_ref().and_then(|s| s.cookie_manager());
        let mut redirected = false;
        for _ in 0..20 {
            if self.ended.get() {
                return;
            }
            let mut headers = ask.headers.clone();
            if !ask.rules.is_empty() {
                apply(&header_changes(&ask.rules, &ask.url, &ask.method), &mut headers);
            }
            // The cookies for a granted address (only one reaches here).
            headers.retain(|(n, _)| !n.eq_ignore_ascii_case("cookie"));
            if let Some(manager) = &manager {
                let now = glib::DateTime::now_utc().map(|d| d.to_unix()).unwrap_or(0);
                let jar = cookies_at(manager, ask.url.as_str()).await.unwrap_or_default();
                let line: Vec<String> = jar
                    .iter()
                    .filter(|c| sends(&Kept::of(c), &ask.url, now))
                    .map(|c| {
                        let mut c = c.clone();
                        format!(
                            "{}={}",
                            c.name().unwrap_or_default(),
                            c.value().unwrap_or_default()
                        )
                    })
                    .collect();
                if !line.is_empty() {
                    headers.push(("Cookie".into(), line.join("; ")));
                }
            }
            if self.ended.get() {
                return;
            }
            self.tell_sent(&ask, &headers);
            let Ok(message) = soup::Message::new(&ask.method, ask.url.as_str()) else {
                return self.fail();
            };
            message.add_flags(soup::MessageFlags::NO_REDIRECT);
            if let Some(h) = message.request_headers() {
                for (n, v) in &headers {
                    h.append(n, v);
                }
            }
            if let Some(body) = &ask.body {
                let kind = headers
                    .iter()
                    .find(|(n, _)| n.eq_ignore_ascii_case("content-type"))
                    .map(|(_, v)| v.clone());
                message.set_request_body_from_bytes(kind.as_deref(), Some(&glib::Bytes::from(body.as_slice())));
            }
            let stream = match self.session.send_future(&message, glib::Priority::DEFAULT).await {
                Ok(s) => s,
                Err(_) => return self.fail(),
            };
            if self.ended.get() {
                return;
            }
            if let Some(manager) = &manager {
                keep(&message, &ask.url, manager).await;
            }
            let status = message.status_code();
            let location = message
                .response_headers()
                .and_then(|h| h.one("Location"))
                .and_then(|l| ask.url.join(&l).ok());
            if let (true, Some(next)) = ((300..400).contains(&status) && status != 304, location) {
                // "manual" and "error" stop here: the redirect itself is the
                // answer (an opaque one, as Chrome gives), or a failure.
                if ask.mode != "follow" {
                    if ask.mode == "manual" {
                        self.post(json!({"head": {"opaqueRedirect": true, "url": ask.url.as_str()}}));
                        return self.end();
                    }
                    return self.fail();
                }
                // Only on to an address it is granted too.
                let Some(context) = controller::shared().context(&self.extension) else {
                    return self.fail();
                };
                if !granted_with(next.as_str(), &context, !ask.xhr)
                    || (ask.xhr && !allows_embedded_xhr(&next, Some(&ask.url)))
                {
                    return self.fail();
                }
                let to_get = status == 303 && ask.method != "HEAD"
                    || matches!(status, 301 | 302) && ask.method == "POST";
                if to_get {
                    ask.method = "GET".into();
                    ask.body = None;
                    ask.headers.retain(|(n, _)| {
                        !n.eq_ignore_ascii_case("content-type") && !n.eq_ignore_ascii_case("content-language")
                    });
                }
                ask.headers = hop(&ask.headers, &ask.url, &next);
                ask.url = next;
                redirected = true;
                continue;
            }
            let mut out: Vec<Value> = Vec::new();
            if let Some(h) = message.response_headers() {
                h.foreach(|n, v| {
                    // Set-Cookie is the browser's; the body arrives decoded.
                    let lower = n.to_lowercase();
                    if !["set-cookie", "set-cookie2", "content-encoding", "content-length"].contains(&lower.as_str()) {
                        out.push(json!([n, v]));
                    }
                });
            }
            self.post(json!({"head": {
                "status": status,
                "statusText": message.reason_phrase().map(|r| r.to_string()).unwrap_or_default(),
                "headers": out,
                "url": ask.url.as_str(),
                "redirected": redirected,
            }}));
            loop {
                if self.ended.get() {
                    return;
                }
                match stream.read_bytes_future(64 * 1024, glib::Priority::DEFAULT).await {
                    Ok(chunk) if chunk.is_empty() => {
                        self.post(json!({"end": true}));
                        return self.end();
                    }
                    Ok(chunk) => self.post(json!({"chunk": glib::base64_encode(&chunk).as_str()})),
                    Err(_) => return self.fail(),
                }
            }
        }
        // Too many redirects.
        self.fail();
    }

    /// The request as it goes out, to the shim that asked: Chrome tells an
    /// extension's webRequest listeners of its own requests. The Cookie
    /// header only when asked for with "extraHeaders".
    fn tell_sent(&self, ask: &Ask, headers: &[(String, String)]) {
        let Some(tell) = ask.tell.as_deref() else { return };
        let list: Vec<Value> = if tell == "sent" {
            Vec::new()
        } else {
            headers
                .iter()
                .filter(|(n, _)| tell == "extra" || !n.eq_ignore_ascii_case("cookie"))
                .map(|(n, v)| json!([n, v]))
                .collect()
        };
        self.post(json!({"sent": {"url": ask.url.as_str(), "method": ask.method, "headers": list}}));
    }

    fn pass(&self) {
        self.post(json!({"pass": true}));
        self.end();
    }

    fn fail(&self) {
        self.post(json!({"failed": true}));
        self.end();
    }

    fn end(&self) {
        if self.ended.replace(true) {
            return;
        }
        self.session.abort();
        OPEN.with(|o| o.borrow_mut().retain(|e| !std::ptr::eq(Rc::as_ptr(e), self)));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn u(s: &str) -> url::Url {
        url::Url::parse(s).unwrap()
    }

    /// ExtensionFetchTests.swift: an embedded panel's XHR (#2336).
    #[test]
    fn embedded_xhr_schemes_and_downgrades() {
        let u = |a: &str| url::Url::parse(a).unwrap();
        let (tls, local) = (u("https://api.example.test/account"), u("http://127.0.0.1:8080/account"));
        assert!(allows_embedded_xhr(&tls, None));
        assert!(allows_embedded_xhr(&local, None));
        assert!(allows_embedded_xhr(&tls, Some(&local)));
        assert!(!allows_embedded_xhr(&local, Some(&tls)));
        for address in ["http://api.example.test/", "http://localhost.example.test/",
                        "https://fixture@api.example.test/", "file:///account", "data:text/plain,account"] {
            assert!(!allows_embedded_xhr(&u(address), None), "{address}");
        }
    }

    #[test]
    fn loopback_however_it_is_written() {
        for h in ["localhost", "a.localhost", "LOCALHOST.", "127.0.0.1", "127.1", "2130706433", "0.0.0.0", "0x7f.1", "[::1]", "::", "::ffff:127.0.0.9"] {
            assert!(loopback_host(h), "{h}");
        }
        for h in ["example.com", "128.0.0.1", "10.0.0.1", "::2", "::ffff:10.0.0.1", "localhost.com", "127.0.0.1.example"] {
            assert!(!loopback_host(h), "{h}");
        }
    }

    #[test]
    fn an_app_port_counts_only_when_named_outright() {
        let manifest = json!({"host_permissions": ["http://localhost:41595/*"], "optional_host_permissions": ["http://localhost:1/*"]});
        assert!(declares(&u("http://localhost:41595/api"), &manifest));
        assert!(!declares(&u("http://localhost:41596/api"), &manifest));
        assert!(!declares(&u("https://localhost:41595/api"), &manifest));
        assert!(!declares(&u("http://localhost:1/"), &manifest));
        let any = json!({"permissions": ["*://[::1]:*/"]});
        assert!(declares(&u("https://[::1]:9/x"), &any));
    }

    #[test]
    fn cookies_go_by_domain_path_secure_and_expiry() {
        let k = |d: &str, p: &str, secure: bool, expires: Option<i64>| Kept {
            name: "a".into(),
            domain: d.into(),
            path: p.into(),
            secure,
            expires,
        };
        let url = u("https://news.example.com/docs/page");
        assert!(sends(&k(".example.com", "/", false, None), &url, 100));
        assert!(!sends(&k("example.com", "/", false, None), &url, 100));
        assert!(sends(&k("news.example.com", "/docs", false, None), &url, 100));
        assert!(!sends(&k("news.example.com", "/doc", false, None), &url, 100));
        assert!(!sends(&k(".example.com", "/", false, Some(50)), &url, 100));
        assert!(!sends(&k(".example.com", "/", true, None), &u("http://news.example.com/"), 100));
        assert!(path_matches("/docs/", "/docs/"));
        assert!(path_matches("/docs/x", "/docs/"));
    }

    #[test]
    fn a_response_sets_only_what_a_browser_takes() {
        let set = |name: &str, domain: &str, path: &str, secure: bool, named: bool| Incoming {
            cookie: Kept { name: name.into(), domain: domain.into(), path: path.into(), secure, expires: None },
            named_domain: named,
        };
        let suffix = |d: &str| ["com", "co.uk", "github.io"].contains(&d);
        let s: Option<&dyn Fn(&str) -> bool> = Some(&suffix);
        let url = u("https://app.example.com/");
        assert!(accepts(&set("a", "app.example.com", "/", false, false), &url, &[], s));
        assert!(accepts(&set("a", ".example.com", "/", false, true), &url, &[], s));
        assert!(!accepts(&set("a", ".google.com", "/", false, true), &url, &[], s));
        assert!(!accepts(&set("a", ".com", "/", false, true), &u("https://example.com/"), &[], s));
        // No list: a named domain only as the host itself.
        assert!(!accepts(&set("a", ".example.com", "/", false, true), &url, &[], None));
        assert!(!accepts(&set("a", "app.example.com", "/", true, false), &u("http://app.example.com/"), &[], s));
        assert!(!accepts(&set("__Host-a", "app.example.com", "/x", true, false), &url, &[], s));
        assert!(accepts(&set("__Host-a", "app.example.com", "/", true, false), &url, &[], s));
        assert!(!accepts(&set("__Secure-a", "app.example.com", "/", false, false), &url, &[], s));
        assert!(!accepts(&set("a", "127.0.0.1", "/", false, true), &u("http://127.0.0.1/"), &[], s));
        let old = Kept { name: "a".into(), domain: ".example.com".into(), path: "/".into(), secure: true, expires: None };
        assert!(!accepts(&set("a", "app.example.com", "/", false, false), &u("http://app.example.com/"), &[old], s));
        assert_eq!(line_attributes("a=b; Path=/; Partitioned"), (true, false));
        assert_eq!(line_attributes("a=b; Domain=example.com"), (false, true));
        assert_eq!(line_attributes("a=b; Domain="), (false, false));
    }

    #[test]
    fn header_rules_in_chromes_order() {
        let rules = vec![
            json!({"id": 1, "priority": 1, "action": {"type": "modifyHeaders", "requestHeaders": [
                {"header": "X-A", "operation": "set", "value": "low"},
                {"header": "Cookie", "operation": "set", "value": "x"},
                {"header": "X-Bad", "operation": "set", "value": "a\r\nb"}]},
              "condition": {"requestDomains": ["example.com"]}}),
            json!({"id": 2, "priority": 5, "action": {"type": "modifyHeaders", "requestHeaders": [
                {"header": "X-A", "operation": "set", "value": "high"},
                {"header": "X-L", "operation": "append", "value": "1"}]},
              "condition": {"urlFilter": "||example.com/api"}}),
            json!({"id": 3, "priority": 4, "action": {"type": "modifyHeaders", "requestHeaders": [
                {"header": "X-L", "operation": "append", "value": "2"}]}, "condition": {}}),
            json!({"id": 4, "priority": 9, "action": {"type": "modifyHeaders", "requestHeaders": [
                {"header": "X-T", "operation": "set", "value": "t"}]}, "condition": {"resourceTypes": ["main_frame"]}}),
        ];
        let changes = header_changes(&rules, &u("https://api.example.com/api/x"), "GET");
        let names: Vec<String> = changes.iter().map(|c| format!("{} {} {:?}", c.operation, c.name, c.value)).collect();
        assert_eq!(names, vec![
            "set X-A Some(\"high\")".to_string(),
            "append X-L Some(\"1\")".into(),
            "append X-L Some(\"2\")".into(),
        ]);
        let mut headers = vec![("x-a".to_string(), "page".to_string())];
        apply(&changes, &mut headers);
        assert_eq!(headers, vec![("X-A".into(), "high".into()), ("X-L".into(), "1, 2".into())]);
        // An allow rule at a higher priority cancels them.
        let mut with_allow = rules.clone();
        with_allow.push(json!({"id": 9, "priority": 6, "action": {"type": "allow"}, "condition": {}}));
        assert!(header_changes(&with_allow, &u("https://api.example.com/api/x"), "GET").is_empty());
        // A local app's Origin is its own.
        let local = vec![json!({"id": 1, "action": {"type": "modifyHeaders", "requestHeaders": [
            {"header": "Origin", "operation": "remove"}]}, "condition": {}})];
        assert!(header_changes(&local, &u("http://localhost:9/"), "GET").is_empty());
    }

    #[test]
    fn url_filters_without_regular_expressions() {
        assert!(url_filter_matches("||example.com^", "https://news.example.com/x", false));
        assert!(!url_filter_matches("||example.com^", "https://notexample.com/x", false));
        assert!(url_filter_matches("|https://a.org/", "https://a.org/path", false));
        assert!(!url_filter_matches("|http://a.org/", "https://a.org/path", false));
        assert!(url_filter_matches("/ads/*.js|", "https://a.org/ads/x.js", false));
        assert!(!url_filter_matches("/ads/*.js|", "https://a.org/ads/x.js?1", false));
        assert!(url_filter_matches("API", "https://a.org/api", false));
        assert!(!url_filter_matches("API", "https://a.org/api", true));
        assert!(url_filter_matches("a.org^", "https://a.org", false));
        let c = json!({"regexFilter": "^https://a\\.org/(x|y)$"});
        assert!(rule_matches(c.as_object().unwrap(), &u("https://a.org/y"), "GET"));
        let back = json!({"regexFilter": "(a)\\1"});
        assert!(!rule_matches(back.as_object().unwrap(), &u("https://a.org/aa"), "GET"));
    }

    #[test]
    fn what_the_page_may_send_and_what_follows_a_hop() {
        assert!(allowed_method("PATCH"));
        assert!(!allowed_method("TRACE"));
        assert!(!allowed_method("GE T"));
        assert!(sendable("Authorization"));
        assert!(!sendable("Cookie"));
        assert!(!sendable("Sec-Fetch-Mode"));
        assert!(!sendable("X-A\r\nCookie"));
        let headers = vec![
            ("Authorization".to_string(), "t".to_string()),
            ("Accept".to_string(), "*/*".to_string()),
            ("Origin".to_string(), "chrome-extension://abc".to_string()),
        ];
        assert_eq!(hop(&headers, &u("https://a.org/"), &u("https://a.org/b")), headers);
        assert_eq!(
            hop(&headers, &u("https://a.org/"), &u("https://b.org/")),
            vec![("Accept".to_string(), "*/*".to_string()), ("Origin".to_string(), "null".to_string())]
        );
        assert_eq!(only(&[1, 1, 1]), Some(&1));
        assert_eq!(only(&[1, 2]), None);
        assert_eq!(only::<i32>(&[]), None);
    }
}
