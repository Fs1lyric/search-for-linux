//! Port of ExtensionProxy.swift: chrome.proxy.settings, acted on.
//!
//! An extension that sets the browser's proxy (Tailchrome, a VPN's, a proxy
//! switcher) used to be told the call isn't supported. Now a value Search
//! can follow is kept and followed, and one it can't is refused when set.
//!
//! Upstream points every store at a relay on 127.0.0.1 that reads the
//! extension's rules for each connection, because a WebKit data store on a
//! Mac takes only one fixed HTTP CONNECT or SOCKS5 proxy. WebKitGTK's
//! network session takes a default proxy, one per scheme, and a list of
//! hosts that go direct, which is what fixed_servers says, so the port
//! hands the rules to the sessions (`Plan`) and needs no relay. Unlike the
//! relay, a session knows each request's scheme, so with both an http and
//! an https proxy set, an https address on another port goes through the
//! https one rather than being refused.
//!
//! The proxy set in Settings › Privacy wins over an extension's, and the
//! extension is told the setting is "not_controllable". Among extensions,
//! the last installed of those that set one is in control, as in Chrome.
//! This computer itself stays direct unless the bypass list says
//! "<-loopback>". Private tabs go through an extension's proxy only when
//! that extension is let into them; otherwise they get no network while
//! it holds the proxy, as upstream's relay turns them away.
//!
//! A video call is not carried: WebRTC sends its own traffic over UDP.

use serde_json::{Map, Value, json};
use std::path::{Path, PathBuf};

/// One way out for a connection, as a PAC result or fixed_servers names it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ProxyRoute {
    Direct,
    Http(String, u16),
    Socks5(String, u16),
}

impl ProxyRoute {
    /// A PAC script's answer: "PROXY a:1; SOCKS5 b:2; DIRECT". Entries
    /// Search can't follow (HTTPS, QUIC, SOCKS4 proxies) are left out, so
    /// the next one is tried. An answer with nothing usable in it is no way
    /// out at all, not direct.
    pub fn parse_pac(answer: &str) -> Vec<ProxyRoute> {
        answer
            .split(';')
            .filter_map(|item| {
                let words: Vec<&str> = item.split([' ', '\t']).filter(|w| !w.is_empty()).collect();
                let kind = words.first()?.to_uppercase();
                if kind == "DIRECT" {
                    return Some(ProxyRoute::Direct);
                }
                let default = if kind.starts_with("SOCKS") { 1080 } else { 80 };
                let (host, port) = Self::host_port(words.get(1)?, default)?;
                match kind.as_str() {
                    "PROXY" | "HTTP" => Some(ProxyRoute::Http(host, port)),
                    "SOCKS" | "SOCKS5" => Some(ProxyRoute::Socks5(host, port)),
                    _ => None,
                }
            })
            .collect()
    }

    /// "host:port", "[::1]:8080" or a bare host.
    pub fn host_port(text: &str, default_port: u16) -> Option<(String, u16)> {
        let mut host = text.to_string();
        let mut port = default_port;
        if let Some(rest) = host.strip_prefix('[') {
            let close = rest.find(']')?;
            let after = &rest[close + 1..];
            if let Some(p) = after.strip_prefix(':') {
                port = p.parse::<u16>().ok().filter(|p| *p > 0)?;
            } else if !after.is_empty() {
                return None;
            }
            host = rest[..close].to_string();
        } else if let Some(colon) = host.rfind(':') {
            if host.find(':') == Some(colon) {
                port = host[colon + 1..].parse::<u16>().ok().filter(|p| *p > 0)?;
                host.truncate(colon);
            }
        }
        Self::usable(&host).then_some((host, port))
    }

    /// A host is a name or an address, nothing else: no space, slash or @,
    /// and no longer than a name can be.
    pub fn usable(host: &str) -> bool {
        !host.is_empty() && host.len() <= 255 && !host.chars().any(|c| c.is_whitespace() || c == '/' || c == '@')
    }

    /// "host", "host:8080" or "[::1]:8080".
    pub fn authority(host: &str, port: u16) -> String {
        if host.contains(':') {
            format!("[{host}]:{port}")
        } else {
            format!("{host}:{port}")
        }
    }

    /// The proxy URI a network session is given; none for direct.
    pub fn uri(&self) -> Option<String> {
        match self {
            ProxyRoute::Direct => None,
            ProxyRoute::Http(h, p) => Some(format!("http://{}", Self::authority(h, *p))),
            ProxyRoute::Socks5(h, p) => Some(format!("socks5://{}", Self::authority(h, *p))),
        }
    }
}

/// What an extension set with chrome.proxy.settings.set.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Rules {
    Direct,
    Fixed {
        single: Option<ProxyRoute>,
        http: Option<ProxyRoute>,
        https: Option<ProxyRoute>,
        fallback: Option<ProxyRoute>,
        bypass: Vec<String>,
    },
}

impl Rules {
    /// Refuses a value Search can't act on, so the extension hears so at
    /// once instead of believing it is in control; `None` for "system".
    pub fn read(value: Option<&Value>) -> Result<Option<Rules>, String> {
        let Some(Value::Object(value)) = value else {
            return Ok(None);
        };
        match value.get("mode").and_then(Value::as_str).unwrap_or("") {
            "system" | "auto_detect" => Ok(None),
            "direct" => Ok(Some(Rules::Direct)),
            "fixed_servers" => {
                let empty = Map::new();
                let rules = value.get("rules").and_then(Value::as_object).unwrap_or(&empty);
                let server = |key: &str| -> Option<ProxyRoute> {
                    let entry = rules.get(key)?.as_object()?;
                    let host = entry.get("host")?.as_str().filter(|h| !h.is_empty())?;
                    let scheme = entry.get("scheme").and_then(Value::as_str).unwrap_or("http").to_lowercase();
                    // A port outside 1–65535 is refused, never clamped to
                    // another one; a host is a name or an address.
                    let given = match entry.get("port") {
                        None => None,
                        Some(p) => Some(p.as_i64().unwrap_or(-1)),
                    };
                    if let Some(given) = given {
                        if !(1..=65535).contains(&given) {
                            return None;
                        }
                    }
                    if !ProxyRoute::usable(host) {
                        return None;
                    }
                    match scheme.as_str() {
                        "http" => Some(ProxyRoute::Http(host.into(), given.unwrap_or(80) as u16)),
                        "socks5" => Some(ProxyRoute::Socks5(host.into(), given.unwrap_or(1080) as u16)),
                        _ => None,
                    }
                };
                let keys = ["singleProxy", "proxyForHttp", "proxyForHttps", "fallbackProxy"];
                let named: Vec<&str> = keys.iter().copied().filter(|k| rules.contains_key(*k)).collect();
                let (single, http, https, fallback) =
                    (server(keys[0]), server(keys[1]), server(keys[2]), server(keys[3]));
                if named.is_empty() || [&single, &http, &https, &fallback].iter().all(|s| s.is_none()) {
                    return Err("Search can use an HTTP or SOCKS5 proxy, and none was given.".into());
                }
                // Any one named that can't be followed is refused too,
                // rather than its connections quietly taking another way out.
                if let Some(bad) = named.iter().find(|k| server(k).is_none()) {
                    return Err(format!(
                        "Search can't use the proxy given for {bad}: an HTTP or SOCKS5 server with a port from 1 to 65535."
                    ));
                }
                let bypass = rules
                    .get("bypassList")
                    .and_then(Value::as_array)
                    .map(|a| a.iter().filter_map(Value::as_str).map(String::from).collect())
                    .unwrap_or_default();
                Ok(Some(Rules::Fixed { single, http, https, fallback, bypass }))
            }
            // Not followed yet: refused, so the extension knows to set
            // fixed_servers instead of believing it is in control.
            "pac_script" => Err("Search doesn't run PAC scripts yet.".into()),
            _ => Err("Unknown proxy mode.".into()),
        }
    }

    /// Checks a value chrome.proxy.settings.set is given, before it is kept.
    pub fn check_when_set(value: Option<&Value>) -> Result<(), String> {
        Self::read(value).map(|_| ())
    }

    /// The ways out for one address, in the order to try them.
    pub fn routes(&self, url: &str, host: &str) -> Vec<ProxyRoute> {
        match self {
            Rules::Direct => vec![ProxyRoute::Direct],
            Rules::Fixed { single, http, https, fallback, bypass } => {
                if bypassed(host, bypass) {
                    return vec![ProxyRoute::Direct];
                }
                if let Some(single) = single {
                    return vec![single.clone()];
                }
                let plain = http.clone().or_else(|| fallback.clone());
                let secure = https.clone().or_else(|| fallback.clone());
                if plain == secure {
                    return vec![plain.unwrap_or(ProxyRoute::Direct)];
                }
                // The scheme is never guessed into direct: when only one way
                // is set, it is taken for both.
                let (Some(plain), Some(secure)) = (plain.clone(), secure.clone()) else {
                    return vec![plain.or(secure).unwrap_or(ProxyRoute::Direct)];
                };
                if url.starts_with("http:") { vec![plain] } else { vec![secure] }
            }
        }
    }
}

/// A fixed_servers bypass list: "<local>" for plain names, a CIDR block, or
/// a host with * wildcards; a scheme or port on an entry is ignored rather
/// than making it match nothing. This computer itself stays direct unless
/// the list says "<-loopback>".
pub fn bypassed(raw_host: &str, list: &[String]) -> bool {
    let host = raw_host.to_lowercase();
    let host = host.trim_matches(['[', ']']);
    let strict = list.iter().any(|e| e.trim().eq_ignore_ascii_case("<-loopback>"));
    if !strict && loopback(host) {
        return true;
    }
    for raw in list {
        let mut entry = raw.trim().to_lowercase();
        if entry == "<local>" {
            if !host.contains('.') && !host.contains(':') {
                return true;
            }
            continue;
        }
        if entry == "<-loopback>" {
            continue;
        }
        if let Some(at) = entry.find("://") {
            entry = entry[at + 3..].to_string();
        }
        if entry.contains('/') {
            if let Some(block) = Cidr::parse(&entry) {
                if block.contains(host) {
                    return true;
                }
                continue;
            }
        }
        entry = strip_port(&entry);
        if entry.starts_with('.') {
            entry = format!("*{entry}");
        }
        if glob(&entry, host) {
            return true;
        }
        // "*.example.com" counts the domain itself too, as Chrome does.
        if entry.strip_prefix("*.").is_some_and(|d| d == host) {
            return true;
        }
    }
    false
}

fn strip_port(entry: &str) -> String {
    let mut entry = entry.to_string();
    if let Some(colon) = entry.rfind(':') {
        if entry.find(':') == Some(colon) {
            entry.truncate(colon);
        }
    }
    entry.trim_matches(['[', ']']).to_string()
}

/// localhost, a name under .localhost, 127.0.0.0/8 or ::1.
pub fn loopback(host: &str) -> bool {
    host == "localhost"
        || host.ends_with(".localhost")
        || Cidr::parse("127.0.0.0/8").is_some_and(|c| c.contains(host))
        || Cidr::parse("::1/128").is_some_and(|c| c.contains(host))
}

/// Shell-style * and ? against a whole string.
pub fn glob(pattern: &str, text: &str) -> bool {
    let (p, t): (Vec<char>, Vec<char>) = (pattern.chars().collect(), text.chars().collect());
    let (mut pi, mut ti, mut star, mut mark) = (0usize, 0usize, None::<usize>, 0usize);
    while ti < t.len() {
        if pi < p.len() && (p[pi] == '?' || p[pi] == t[ti]) {
            pi += 1;
            ti += 1;
        } else if pi < p.len() && p[pi] == '*' {
            star = Some(pi);
            mark = ti;
            pi += 1;
        } else if let Some(s) = star {
            pi = s + 1;
            mark += 1;
            ti = mark;
        } else {
            return false;
        }
    }
    while pi < p.len() && p[pi] == '*' {
        pi += 1;
    }
    pi == p.len()
}

/// An address block, v4 or v6.
pub struct Cidr {
    bytes: Vec<u8>,
    bits: usize,
}

impl Cidr {
    pub fn parse(text: &str) -> Option<Cidr> {
        let (address, bits) = text.split_once('/')?;
        let bits: usize = bits.parse().ok()?;
        let bytes = Self::address(address)?;
        (bits <= bytes.len() * 8).then_some(Cidr { bytes, bits })
    }

    fn address(text: &str) -> Option<Vec<u8>> {
        let bare = text.trim_matches(['[', ']']);
        match bare.parse::<std::net::IpAddr>().ok()? {
            std::net::IpAddr::V4(a) => Some(a.octets().to_vec()),
            std::net::IpAddr::V6(a) => Some(a.octets().to_vec()),
        }
    }

    pub fn contains(&self, host: &str) -> bool {
        let Some(other) = Self::address(host) else { return false };
        if other.len() != self.bytes.len() {
            return false;
        }
        let mut left = self.bits;
        for (a, b) in self.bytes.iter().zip(&other) {
            if left == 0 {
                break;
            }
            let mask: u8 = if left >= 8 { 0xff } else { !(0xffu8 >> left) };
            if a & mask != b & mask {
                return false;
            }
            left = left.saturating_sub(8);
        }
        true
    }
}

// MARK: - what a network session is given

/// The rules as WebKitGTK's proxy settings say them.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Plan {
    /// None: everything direct.
    pub default: Option<String>,
    /// Per scheme ("http", "https"), where the two differ.
    pub schemes: Vec<(String, String)>,
    /// Hosts that go direct, as GLib's proxy resolver reads them.
    pub ignore: Vec<String>,
}

impl Plan {
    pub fn of(rules: &Rules) -> Plan {
        match rules {
            Rules::Direct => Plan { default: None, schemes: Vec::new(), ignore: Vec::new() },
            Rules::Fixed { single, http, https, fallback, bypass } => {
                let ignore = ignore_hosts(bypass);
                if let Some(single) = single {
                    return Plan { default: single.uri(), schemes: Vec::new(), ignore };
                }
                let plain = http.clone().or_else(|| fallback.clone());
                let secure = https.clone().or_else(|| fallback.clone());
                // Only one set: taken for both, never direct (see routes).
                let only = if plain.is_none() || secure.is_none() || plain == secure {
                    plain.clone().or(secure.clone())
                } else {
                    None
                };
                if let Some(only) = only {
                    return Plan { default: only.uri(), schemes: Vec::new(), ignore };
                }
                let mut schemes = Vec::new();
                if let Some(uri) = plain.and_then(|r| r.uri()) {
                    schemes.push(("http".to_string(), uri));
                }
                if let Some(uri) = secure.and_then(|r| r.uri()) {
                    schemes.push(("https".to_string(), uri.clone()));
                    schemes.push(("wss".to_string(), uri));
                }
                // Anything else takes the fallback, or the https way.
                let default = fallback
                    .as_ref()
                    .and_then(ProxyRoute::uri)
                    .or_else(|| https.as_ref().and_then(ProxyRoute::uri));
                Plan { default, schemes, ignore }
            }
        }
    }
}

/// A bypass list as GLib reads one. GLib can't say "<local>" (plain names),
/// so those go through the proxy rather than around it; and GLib's
/// "example.com" also takes in its subdomains, a little more than Chrome's.
pub fn ignore_hosts(list: &[String]) -> Vec<String> {
    let mut out = Vec::new();
    let strict = list.iter().any(|e| e.trim().eq_ignore_ascii_case("<-loopback>"));
    if !strict {
        out.extend(["localhost", "*.localhost", "127.0.0.0/8", "::1"].map(String::from));
    }
    for raw in list {
        let mut entry = raw.trim().to_lowercase();
        if entry == "<local>" || entry == "<-loopback>" || entry.is_empty() {
            continue;
        }
        if let Some(at) = entry.find("://") {
            entry = entry[at + 3..].to_string();
        }
        if !(entry.contains('/') && Cidr::parse(&entry).is_some()) {
            entry = strip_port(&entry);
        }
        if entry.starts_with('.') {
            entry = format!("*{entry}");
        }
        if !out.contains(&entry) {
            out.push(entry);
        }
    }
    out
}

// MARK: - chrome.privacy and chrome.proxy, kept per extension

/// What each extension set, kept across launches as Chrome keeps it, beside
/// its storage so removing it takes them too.
fn settings_file(id: &str) -> PathBuf {
    crate::platform::web_extension::storage::folder(id).join("settings.json")
}

pub fn settings_in(file: &Path) -> Map<String, Value> {
    std::fs::read(file)
        .ok()
        .and_then(|d| serde_json::from_slice(&d).ok())
        .unwrap_or_default()
}

pub fn settings_for(id: &str) -> Map<String, Value> {
    settings_in(&settings_file(id))
}

fn set_settings(id: &str, settings: &Map<String, Value>) {
    let file = settings_file(id);
    if settings.is_empty() {
        let _ = std::fs::remove_file(file);
        return;
    }
    if let Some(parent) = file.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    let _ = std::fs::write(file, Value::Object(settings.clone()).to_string());
}

/// "setting.get:<name>", "setting.set:<name>", "setting.clear:<name>".
pub fn setting(id: &str, api: &str, details: &Value) -> Result<Value, String> {
    let Some((verb, name)) = api.split_once(':') else {
        return Ok(Value::Null);
    };
    let mut mine = settings_for(id);
    match verb {
        "setting.set" => {
            // A proxy Search can't follow is refused now, as Chrome refuses
            // a malformed one, rather than taken and never used.
            if name == "proxy.settings" {
                Rules::check_when_set(details.get("value"))?;
            }
            mine.insert(name.into(), details.get("value").cloned().unwrap_or(Value::Null));
        }
        "setting.clear" => {
            mine.remove(name);
        }
        _ => {
            let value = mine.get(name).cloned().unwrap_or_else(|| default_setting(name));
            return Ok(json!({
                "value": value,
                "levelOfControl": level_of_control(name, mine.contains_key(name), id),
            }));
        }
    }
    set_settings(id, &mine);
    if name == "proxy.settings" {
        extensions_changed();
    }
    Ok(Value::Null)
}

fn default_setting(name: &str) -> Value {
    match name {
        "privacy.services.passwordSavingEnabled" => json!(true),
        "proxy.settings" => json!({"mode": "system"}),
        _ => Value::Null,
    }
}

/// Whose a setting is, as Chrome says it. The proxy can be held by someone
/// else: the proxy typed into Settings, or the extension installed last of
/// those that set one.
fn level_of_control(name: &str, set: bool, id: &str) -> &'static str {
    if name == "proxy.settings" {
        if crate::proxy::value().mode != crate::proxy::Mode::System {
            return "not_controllable";
        }
        if controller().is_some_and(|holder| holder != id) {
            return "controlled_by_other_extensions";
        }
    }
    if set { "controlled_by_this_extension" } else { "controllable_by_this_extension" }
}

// MARK: - who holds the proxy

/// Whether "proxy" was among what its user said yes to. One added before
/// Search asked has its setting kept, and not followed until asked.
pub fn allowed(item: &crate::extensions::Installed) -> bool {
    item.permissions.iter().any(|p| p == ALLOWED)
}

/// Written into an extension's permissions when its user said yes to its
/// proxy, at install or when asked.
pub const ALLOWED: &str = "search:proxy";

/// The extension, on, installed last of those that set a proxy Search can
/// follow, as Chrome gives the proxy to the most recently installed.
pub fn controller() -> Option<String> {
    holder_among(&crate::extensions::installed(), settings_for)
}

pub fn holder_among(
    installed: &[crate::extensions::Installed],
    settings: impl Fn(&str) -> Map<String, Value>,
) -> Option<String> {
    installed
        .iter()
        .rev()
        .find(|item| {
            item.enabled
                && allowed(item)
                && settings(&item.id)
                    .get("proxy.settings")
                    .is_some_and(|set| matches!(Rules::read(Some(set)), Ok(Some(_))))
        })
        .map(|item| item.id.clone())
}

fn declined_file() -> PathBuf {
    crate::extensions::folder().join("proxy-declined.json")
}

pub fn declined_in(id: &str, file: &Path) -> bool {
    crate::store::read_json::<Vec<String>>(file).unwrap_or_default().iter().any(|d| d == id)
}

pub fn decline_in(id: &str, file: &Path) {
    let mut ids = crate::store::read_json::<Vec<String>>(file).unwrap_or_default();
    if !ids.iter().any(|d| d == id) {
        ids.push(id.into());
    }
    if let Some(parent) = file.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    let _ = std::fs::write(file, serde_json::to_vec(&ids).unwrap_or_default());
}

/// A removed extension, added again, is asked at install like any other.
pub fn forget_declined_in(id: &str, file: &Path) {
    let ids: Vec<String> = crate::store::read_json::<Vec<String>>(file)
        .unwrap_or_default()
        .into_iter()
        .filter(|d| d != id)
        .collect();
    if ids.is_empty() {
        let _ = std::fs::remove_file(file);
    } else {
        let _ = std::fs::write(file, serde_json::to_vec(&ids).unwrap_or_default());
    }
}

pub fn forget(id: &str) {
    forget_declined_in(id, &declined_file());
}

thread_local! {
    /// Being asked now, so a second change doesn't ask twice.
    static ASKING: std::cell::RefCell<std::collections::HashSet<String>> = Default::default();
}

/// Asks about an extension that set a proxy before Search asked about it.
fn ask_about_proxy() {
    for item in crate::extensions::installed() {
        let waiting = item.enabled
            && !allowed(&item)
            && !ASKING.with(|a| a.borrow().contains(&item.id))
            && !declined_in(&item.id, &declined_file())
            && settings_for(&item.id)
                .get("proxy.settings")
                .is_some_and(|set| matches!(Rules::read(Some(set)), Ok(Some(_))));
        if !waiting {
            continue;
        }
        ASKING.with(|a| a.borrow_mut().insert(item.id.clone()));
        let id = item.id.clone();
        crate::extensions::ask(
            &format!("Let “{}” send what you browse through a proxy?", item.name),
            "It set a proxy before Search asked about this. Whoever runs that proxy can see which sites you visit, and anything not encrypted. Video calls go around it: WebRTC sends its own traffic, so a call can still show a site your address.\n\nUntil you allow it, Search doesn't use its proxy.",
            "Allow",
            move |yes| {
                ASKING.with(|a| a.borrow_mut().remove(&id));
                if yes {
                    crate::extensions::allow_proxy(&id);
                    extensions_changed();
                } else {
                    decline_in(&id, &declined_file());
                }
            },
        );
    }
}

/// When an extension sets or clears the proxy, is turned on or off, or goes.
pub fn extensions_changed() {
    ask_about_proxy();
    let held = controller().and_then(|id| {
        let set = settings_for(&id).get("proxy.settings").cloned();
        let rules = Rules::read(set.as_ref()).ok().flatten()?;
        Some(crate::proxy::Held {
            plan: Plan::of(&rules),
            private: crate::extensions::private_allowed(&id),
        })
    });
    crate::proxy::set_extension(held);
}

#[cfg(test)]
mod tests {
    //! ExtensionProxyTests.swift: the rules (the relay's tests have no
    //! counterpart; the sessions follow the rules themselves).
    use super::*;

    fn read(v: Value) -> Result<Option<Rules>, String> {
        Rules::read(Some(&v))
    }

    fn h(host: &str, port: u16) -> ProxyRoute {
        ProxyRoute::Http(host.into(), port)
    }

    fn s5(host: &str, port: u16) -> ProxyRoute {
        ProxyRoute::Socks5(host.into(), port)
    }

    #[test]
    fn pac_answers_are_read_in_order_and_what_cant_be_followed_is_skipped() {
        assert_eq!(
            ProxyRoute::parse_pac("PROXY 127.0.0.1:8080; SOCKS5 proxy.example:1080; DIRECT"),
            vec![h("127.0.0.1", 8080), s5("proxy.example", 1080), ProxyRoute::Direct]
        );
        assert_eq!(ProxyRoute::parse_pac("HTTPS secure.example:443; PROXY [::1]:3128"), vec![h("::1", 3128)]);
        assert_eq!(ProxyRoute::parse_pac("SOCKS socks.example"), vec![s5("socks.example", 1080)]);
        assert_eq!(ProxyRoute::parse_pac("QUIC q.example:443"), vec![], "nothing usable is no way out, not direct");
        assert_eq!(ProxyRoute::parse_pac("PROXY bad:port"), vec![]);
    }

    #[test]
    fn system_and_auto_detect_leave_the_proxy_to_search() {
        assert_eq!(read(json!({"mode": "system"})), Ok(None));
        assert_eq!(read(json!({"mode": "auto_detect"})), Ok(None));
        assert_eq!(Rules::read(None), Ok(None));
    }

    #[test]
    fn what_cant_be_followed_is_refused_when_set() {
        assert!(read(json!({"mode": "pac_script", "pacScript": {"url": "https://example.com/proxy.pac"}})).is_err());
        let pac = read(json!({"mode": "pac_script", "pacScript": {"data": "function FindProxyForURL() { return \"DIRECT\"; }"}}));
        assert!(pac.unwrap_err().contains("PAC"), "no PAC script is run yet");
        assert!(read(json!({"mode": "fixed_servers", "rules": {"singleProxy": {"scheme": "quic", "host": "q"}}})).is_err());
        assert!(read(json!({"mode": "fixed_servers", "rules": {}})).is_err());
        assert!(read(json!({"mode": "nonsense"})).is_err());
        // A port out of range is refused, never clamped to another.
        for port in [0, -1, 70000] {
            assert!(read(json!({"mode": "fixed_servers", "rules": {"singleProxy": {"host": "p.example", "port": port}}})).is_err(), "{port}");
        }
        assert!(read(json!({"mode": "fixed_servers", "rules": {"singleProxy": {"host": "p.example", "port": "80"}}})).is_err());
        assert!(read(json!({"mode": "fixed_servers", "rules": {"singleProxy": {"host": "a b@c/d", "port": 80}}})).is_err());
        // One usable and one not: refused, not half followed.
        assert!(read(json!({"mode": "fixed_servers", "rules": {
            "proxyForHttp": {"host": "h.example", "port": 3128},
            "proxyForHttps": {"scheme": "https", "host": "s.example", "port": 443}}})).is_err());
    }

    #[test]
    fn fixed_servers_is_kept_when_set_now_that_search_routes_it() {
        let fixed = json!({"mode": "fixed_servers", "rules": {"singleProxy": {"host": "p.example", "port": 8080}}});
        assert!(Rules::check_when_set(Some(&fixed)).is_ok());
        for mode in ["system", "auto_detect", "direct"] {
            assert!(Rules::check_when_set(Some(&json!({"mode": mode}))).is_ok(), "{mode}");
        }
        assert!(Rules::check_when_set(None).is_ok());
        assert!(Rules::check_when_set(Some(&json!({"mode": "pac_script", "pacScript": {"data": "x"}}))).is_err());
        assert!(Rules::check_when_set(Some(&json!({"mode": "fixed_servers", "rules": {"singleProxy": {"host": "p.example", "port": 0}}}))).is_err());
    }

    #[test]
    fn fixed_servers_with_bypass_list() {
        let rules = read(json!({"mode": "fixed_servers", "rules": {
            "proxyForHttps": {"scheme": "socks5", "host": "s.example", "port": 1081},
            "proxyForHttp": {"host": "h.example", "port": 3128},
            "bypassList": ["<local>", "*.corp.example", "10.0.0.0/8", "intranet.example:8080"],
        }})).unwrap().unwrap();
        assert_eq!(rules.routes("https://news.example/", "news.example"), vec![s5("s.example", 1081)]);
        assert_eq!(rules.routes("http://news.example/", "news.example"), vec![h("h.example", 3128)]);
        for host in ["printer", "a.corp.example", "corp.example", "10.1.2.3", "intranet.example"] {
            assert_eq!(rules.routes(&format!("https://{host}/"), host), vec![ProxyRoute::Direct], "{host}");
        }
        assert_eq!(rules.routes("https://11.1.2.3/", "11.1.2.3"), vec![s5("s.example", 1081)]);
        let plan = Plan::of(&rules);
        assert_eq!(plan.schemes[0], ("http".to_string(), "http://h.example:3128".to_string()));
        assert_eq!(plan.schemes[1], ("https".to_string(), "socks5://s.example:1081".to_string()));
        for entry in ["*.corp.example", "10.0.0.0/8", "intranet.example", "localhost", "127.0.0.0/8"] {
            assert!(plan.ignore.iter().any(|e| e == entry), "{entry} in {:?}", plan.ignore);
        }
        assert!(!plan.ignore.iter().any(|e| e == "<local>"));
    }

    #[test]
    fn the_scheme_is_never_guessed_into_direct() {
        let only_http = read(json!({"mode": "fixed_servers", "rules": {"proxyForHttp": {"host": "h.example", "port": 3128}}})).unwrap().unwrap();
        for url in ["http://site.example/", "https://site.example/", "https://site.example:8080/"] {
            assert_eq!(only_http.routes(url, "site.example"), vec![h("h.example", 3128)], "{url}");
        }
        assert_eq!(Plan::of(&only_http).default.as_deref(), Some("http://h.example:3128"));
        assert!(Plan::of(&only_http).schemes.is_empty());
        let both = read(json!({"mode": "fixed_servers", "rules": {
            "proxyForHttp": {"host": "h.example", "port": 3128},
            "proxyForHttps": {"scheme": "socks5", "host": "s.example", "port": 1080}}})).unwrap().unwrap();
        assert_eq!(both.routes("http://site.example/", "site.example"), vec![h("h.example", 3128)]);
        assert_eq!(both.routes("https://site.example/", "site.example"), vec![s5("s.example", 1080)]);
        // A session knows the scheme, so another port isn't refused here.
        assert_eq!(both.routes("https://site.example:8080/", "site.example"), vec![s5("s.example", 1080)]);
    }

    #[test]
    fn this_computer_stays_direct() {
        let rules = read(json!({"mode": "fixed_servers", "rules": {"singleProxy": {"host": "p.example", "port": 8080}}})).unwrap().unwrap();
        for host in ["localhost", "app.localhost", "127.0.0.1", "127.9.8.7", "::1"] {
            assert_eq!(rules.routes(&format!("https://{host}/"), host), vec![ProxyRoute::Direct], "{host}");
        }
        assert_eq!(rules.routes("https://localhost.example/", "localhost.example"), vec![h("p.example", 8080)]);
        let strict = read(json!({"mode": "fixed_servers", "rules": {
            "singleProxy": {"host": "p.example", "port": 8080}, "bypassList": ["<-loopback>"]}})).unwrap().unwrap();
        assert_eq!(strict.routes("https://localhost/", "localhost"), vec![h("p.example", 8080)]);
        assert!(!Plan::of(&strict).ignore.iter().any(|e| e == "localhost"));
    }

    fn item(id: &str, permissions: &[&str], enabled: bool) -> crate::extensions::Installed {
        serde_json::from_value(json!({"id": id, "name": id, "version": "1", "enabled": enabled,
            "fromStore": true, "permissions": permissions})).unwrap()
    }

    /// An extension's proxy is followed only once its user was told about
    /// it: "proxy" among what they said yes to.
    #[test]
    fn a_proxy_is_followed_only_once_it_was_allowed() {
        assert!(!allowed(&item("a", &["proxy", "<all_urls>"], true)));
        assert!(allowed(&item("b", &["proxy", ALLOWED], true)));
    }

    /// The last installed of those that set one it can follow, on and allowed.
    #[test]
    fn the_last_installed_that_set_one_holds_the_proxy() {
        let fixed = json!({"mode": "fixed_servers", "rules": {"singleProxy": {"host": "p.example", "port": 8080}}});
        let list = vec![
            item("first", &[ALLOWED], true),
            item("second", &[ALLOWED], true),
            item("off", &[ALLOWED], false),
            item("unasked", &["proxy"], true),
        ];
        let settings = |_: &str| -> Map<String, Value> {
            let mut m = Map::new();
            m.insert("proxy.settings".into(), fixed.clone());
            m
        };
        assert_eq!(holder_among(&list, settings).as_deref(), Some("second"));
        let system_only = |id: &str| -> Map<String, Value> {
            let mut m = Map::new();
            m.insert("proxy.settings".into(), if id == "first" { fixed.clone() } else { json!({"mode": "system"}) });
            m
        };
        assert_eq!(holder_among(&list, system_only).as_deref(), Some("first"));
    }

    /// A no is kept, so the extension isn't asked at every launch, until it
    /// is removed.
    #[test]
    fn a_no_is_kept_until_the_extension_is_removed() {
        let file = std::env::temp_dir().join(format!("proxy-declined-{}.json", crate::ids::uuid()));
        assert!(!declined_in("a", &file));
        decline_in("a", &file);
        decline_in("a", &file);
        assert!(declined_in("a", &file));
        assert!(!declined_in("b", &file));
        forget_declined_in("a", &file);
        assert!(!declined_in("a", &file));
        assert!(!file.exists());
    }

    #[test]
    fn globs_and_blocks() {
        assert!(glob("*.example.com", "a.b.example.com"));
        assert!(!glob("*.example.com", "example.com"));
        assert!(glob("h?st", "host"));
        assert!(Cidr::parse("10.0.0.0/8").unwrap().contains("10.200.1.1"));
        assert!(!Cidr::parse("10.0.0.0/8").unwrap().contains("11.0.0.1"));
        assert!(Cidr::parse("fd00::/8").unwrap().contains("fd12::1"));
        assert!(Cidr::parse("10.0.0.0/33").is_none());
    }
}
