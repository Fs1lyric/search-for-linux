//! Port of Proxy.swift: Settings › Privacy › Proxy, off unless turned on.
//!
//! An HTTP CONNECT or SOCKS5 proxy that everything Search fetches goes
//! through, pages and the browser's own requests alike. A proxy that only
//! covered pages would be worse than none, since the address of every site
//! you open would still be read by whoever you were avoiding, through a
//! favicon or a search suggestion.
//!
//! So the configuration is kept in one place and stamped on both halves:
//! each `webkit6::NetworkSession` as it is made (pages), and every
//! `soup::Session` Search makes itself (favicons, Copy Image, suggestions,
//! site search descriptions). This computer and .local names are left
//! direct, or a proxy would cut you off from them. A router or NAS reached
//! by its address (192.168.…) goes through the proxy like any other address.
//!
//! Three things differ from upstream, all of them the platform:
//!
//!  - **The proxy is a URI, not an `NWEndpoint`.** WebKitGTK takes
//!    `WebKitNetworkProxySettings` (a default proxy URI and a list of hosts
//!    to leave direct) and libsoup takes a `GProxyResolver`; both are built
//!    from the same string, `http://` or `socks5://`, so the two halves
//!    cannot drift apart.
//!  - **A user name and password ride in that URI**, percent-encoded, which
//!    is how GLib's proxy code is told them. Upstream's `applyCredential`
//!    has no counterpart.
//!  - **`allowFailover = false` has no setter**, and needs none: a custom
//!    proxy that can't be reached fails the load here, it is not quietly
//!    sent direct. Upstream turns failover off to get the same behaviour.
//!
//! The password is the one secret here. It lives in the keyring under
//! Search's own item, as `vault.rs` keeps sign-ins, is read only when a
//! proxy with a user name is set, and is deleted when the proxy is turned
//! off. A test run keeps it in a file of its own and leaves the real keyring
//! alone (Store's one rule).

use gtk::gio;
use gtk::glib;
use gtk::prelude::*;
use serde::{Deserialize, Serialize};
use std::cell::RefCell;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum Mode {
    #[default]
    System,
    Http,
    Socks5,
}

impl Mode {
    pub const ALL: [Mode; 3] = [Mode::System, Mode::Http, Mode::Socks5];

    pub fn id(self) -> &'static str {
        match self {
            Mode::System => "system",
            Mode::Http => "http",
            Mode::Socks5 => "socks5",
        }
    }

    pub fn from_id(id: &str) -> Mode {
        match id {
            "http" => Mode::Http,
            "socks5" => Mode::Socks5,
            _ => Mode::System,
        }
    }

    /// What the picker says. Upstream names the first "Off, or the Mac's
    /// own"; here the system's own proxy is the desktop's.
    pub fn title(self) -> &'static str {
        match self {
            Mode::System => "Off, or the desktop's own",
            Mode::Http => "HTTP",
            Mode::Socks5 => "SOCKS5",
        }
    }

    /// The scheme of the proxy's URI.
    fn scheme(self) -> &'static str {
        match self {
            Mode::Socks5 => "socks5",
            _ => "http",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct Value {
    #[serde(default)]
    pub mode: Mode,
    #[serde(default)]
    pub host: String,
    #[serde(default)]
    pub port: String,
    #[serde(default)]
    pub username: String,
}

/// Kept direct whatever the proxy says: this computer and .local (mDNS)
/// names. A proxy that swallowed these would leave a local server or a
/// .local name unreachable while it was on, which looks like the browser
/// being broken rather than the proxy working.
///
/// The same four strings serve both halves: a bare name in
/// `GSimpleProxyResolver`'s ignore list matches that host and anything under
/// it, so "local" covers `printer.local`, as upstream's `excludedDomains`
/// does.
pub const DIRECT: [&str; 4] = ["localhost", "127.0.0.1", "::1", "local"];

/// The settings key the value is kept under, as upstream's.
const KEY: &str = "network.proxy";

impl Value {
    /// The host as typed, in the form a URI wants. An IPv6 address is
    /// written in brackets in an address bar but bare here, and a port
    /// smuggled into this field ("localhost:8080") used to pass every check
    /// and then resolve to nothing at all, so a colon is refused unless what
    /// it is part of really is an IPv6 address.
    pub fn bare(&self) -> Option<String> {
        let mut text = self.host.trim().to_string();
        if text.starts_with('[') && text.ends_with(']') {
            text = text[1..text.len() - 1].to_string();
        }
        if text.is_empty()
            || text.chars().any(char::is_whitespace)
            || text.contains("://")
            || text.contains('/')
            || text.contains('@')
        {
            return None;
        }
        if text.contains(':') && text.parse::<std::net::Ipv6Addr>().is_err() {
            return None;
        }
        Some(text)
    }

    /// What Settings says under the fields, or nil when it is ready to save.
    pub fn validation(&self) -> Option<String> {
        if self.mode == Mode::System {
            return None;
        }
        if self.bare().is_none() {
            return Some(
                "Enter a host name or IP address on its own, without a scheme, a port or a path."
                    .into(),
            );
        }
        match self.port.parse::<u16>() {
            Ok(n) if n > 0 => None,
            _ => Some("Enter a port from 1 to 65535.".into()),
        }
    }

    /// Nil when nothing should be proxied, which is also what a half-filled
    /// setting gives: a proxy is either whole and used, or absent.
    ///
    /// Upstream's `configuration(password:)`, as a URI: the user name and
    /// password are percent-encoded into it, since that is the only way
    /// GLib's proxy code is told them.
    pub fn uri(&self, password: &str) -> Option<String> {
        if self.mode == Mode::System || self.validation().is_some() {
            return None;
        }
        let host = self.bare()?;
        let port: u16 = self.port.parse().ok()?;
        let host = if host.parse::<std::net::Ipv6Addr>().is_ok() {
            format!("[{host}]")
        } else {
            host
        };
        let credential = if self.username.is_empty() {
            String::new()
        } else {
            let user = encoded(&self.username);
            if password.is_empty() {
                format!("{user}@")
            } else {
                format!("{user}:{}@", encoded(password))
            }
        };
        Some(format!(
            "{}://{credential}{host}:{port}",
            self.mode.scheme()
        ))
    }
}

/// Percent-encoded for a URI's userinfo: everything but the unreserved set,
/// so a password with an @ or a colon in it still names one proxy.
fn encoded(text: &str) -> String {
    const KEEP: &percent_encoding::AsciiSet = &percent_encoding::NON_ALPHANUMERIC
        .remove(b'-')
        .remove(b'.')
        .remove(b'_')
        .remove(b'~');
    percent_encoding::utf8_percent_encode(text, KEEP).to_string()
}

/// The proxy password, in the keyring under Search's own item, as
/// `vault.rs` keeps a sign-in: never in the settings file, a log line or an
/// error. A test run keeps it in a file of its own.
pub mod secret {
    use std::collections::HashMap;

    pub const SCHEMA: &str = "app.searchbrowser.Search.Proxy";
    const ACCOUNT: &str = "global";

    fn schema() -> libsecret::Schema {
        libsecret::Schema::new(
            SCHEMA,
            libsecret::SchemaFlags::NONE,
            HashMap::from([("account", libsecret::SchemaAttributeType::String)]),
        )
    }

    fn attributes() -> HashMap<&'static str, &'static str> {
        HashMap::from([("account", ACCOUNT)])
    }

    fn label() -> String {
        match crate::store::world() {
            Some(w) => format!("Search ({w}) — proxy password"),
            None => "Search — proxy password".to_string(),
        }
    }

    /// A test run's, in a file of its own beside the test vault.
    fn test_file() -> Option<std::path::PathBuf> {
        crate::store::testing().then(|| crate::store::file("test-proxy.json"))
    }

    /// Read only when a proxy with a user name is set, so a browser with no
    /// proxy never touches the keyring at launch.
    pub fn read() -> String {
        if let Some(f) = test_file() {
            return std::fs::read_to_string(f).unwrap_or_default();
        }
        libsecret::password_lookup_sync(Some(&schema()), attributes(), gtk::gio::Cancellable::NONE)
            .ok()
            .flatten()
            .map(|s| s.to_string())
            .unwrap_or_default()
    }

    pub fn write(password: &str) -> Result<(), String> {
        if password.is_empty() {
            forget();
            return Ok(());
        }
        if let Some(f) = test_file() {
            let _ = std::fs::create_dir_all(f.parent().unwrap());
            return std::fs::write(f, password).map_err(|e| e.to_string());
        }
        libsecret::password_store_sync(
            Some(&schema()),
            attributes(),
            Some(libsecret::COLLECTION_DEFAULT),
            &label(),
            password,
            gtk::gio::Cancellable::NONE,
        )
        .map_err(|e| format!("The proxy password couldn't be kept in the keyring ({e})."))
    }

    /// Gone when the proxy is turned off, so nothing is left behind for a
    /// setting that is no longer there.
    pub fn forget() {
        if let Some(f) = test_file() {
            let _ = std::fs::remove_file(f);
            return;
        }
        let _ = libsecret::password_clear_sync(
            Some(&schema()),
            attributes(),
            gtk::gio::Cancellable::NONE,
        );
    }
}

// What the proxy is, for the requests Search makes itself (upstream's
// `ProxyNetwork`). One resolver, made again when the proxy changes, and a
// generation bumped with it: a change of password alone leaves a URI
// describing itself exactly as before to everything but the resolver, so
// sessions are kept against the number rather than against the string.
thread_local! {
    static CURRENT: RefCell<Option<String>> = const { RefCell::new(None) };
    static RESOLVER: RefCell<Option<gio::SimpleProxyResolver>> = const { RefCell::new(None) };
    static GENERATION: std::cell::Cell<u64> = const { std::cell::Cell::new(0) };
    static KEPT: RefCell<std::collections::HashMap<String, (u64, soup::Session)>> =
        RefCell::new(std::collections::HashMap::new());
}

fn keep(uri: Option<String>) {
    CURRENT.with(|c| *c.borrow_mut() = uri.clone());
    remake_resolver();
}

/// The resolver Search's own fetches use: Settings' proxy, else the one an
/// extension holds (ExtensionProxy), else none (the desktop's own).
fn remake_resolver() {
    let uri = CURRENT.with(|c| c.borrow().clone());
    let held = EXTENSION.with(|e| e.borrow().clone());
    RESOLVER.with(|r| {
        *r.borrow_mut() = match (uri, held) {
            (Some(uri), _) => Some(simple(Some(&uri), &DIRECT.map(String::from), &[])),
            (None, Some(held)) => Some(simple(
                Some(held.plan.default.as_deref().unwrap_or("direct://")),
                &held.plan.ignore,
                &held.plan.schemes,
            )),
            (None, None) => None,
        };
    });
    GENERATION.with(|g| g.set(g.get() + 1));
}

fn simple(default: Option<&str>, ignore: &[String], schemes: &[(String, String)]) -> gio::SimpleProxyResolver {
    let ignore: Vec<&str> = ignore.iter().map(String::as_str).collect();
    let resolver = gio::SimpleProxyResolver::new(default, ignore.as_slice())
        .downcast::<gio::SimpleProxyResolver>()
        .expect("a SimpleProxyResolver");
    for (scheme, uri) in schemes {
        resolver.set_uri_proxy(scheme, uri);
    }
    resolver
}

/// The proxy an extension holds (ExtensionProxy): what the sessions are
/// given, and whether private tabs may go through it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Held {
    pub plan: crate::extension_proxy::Plan,
    pub private: bool,
}

thread_local! {
    static EXTENSION: RefCell<Option<Held>> = const { RefCell::new(None) };
}

/// An extension took the proxy, changed it, or let it go. Settings' proxy
/// still wins where one is typed in.
pub fn set_extension(held: Option<Held>) {
    if EXTENSION.with(|e| *e.borrow() == held) {
        return;
    }
    EXTENSION.with(|e| *e.borrow_mut() = held);
    remake_resolver();
    let uri = uri();
    SESSIONS.with(|s| {
        for session in s.borrow().iter().filter_map(|w| w.upgrade()) {
            put(&session, uri.as_deref());
        }
    });
}

/// A port nothing listens on: a private tab's way out while an extension
/// not let into private tabs holds the proxy, as upstream's relay turns
/// those away rather than letting them go around it.
const REFUSING: &str = "http://127.0.0.1:1";

/// The proxy URI in force, for the bench and for what is stamped.
pub fn uri() -> Option<String> {
    CURRENT.with(|c| c.borrow().clone())
}

/// Bumped whenever what a session would be made with changes.
pub fn generation() -> u64 {
    GENERATION.with(|g| g.get())
}

/// Stamped on a session Search fetches with. WebKit's own requests go
/// through the network sessions instead (`attach`).
pub fn stamp(session: &soup::Session) {
    use soup::prelude::*;
    // With no proxy the session is left as libsoup makes it: the desktop's
    // own settings, which is upstream's `.system` mode.
    RESOLVER.with(|r| {
        if let Some(resolver) = r.borrow().as_ref() {
            session.set_proxy_resolver(Some(resolver));
        }
    });
}

/// A session Search keeps for one purpose, by name. A `soup::Session` holds
/// the resolver it was given, so one made once and kept would go on fetching
/// directly for the rest of the run after a proxy was turned on. These are
/// made again, once, the first time they are asked for after the proxy
/// changed.
pub fn kept(purpose: &str, make: impl FnOnce() -> soup::Session) -> soup::Session {
    let mark = generation();
    if let Some(had) = KEPT.with(|k| {
        k.borrow()
            .get(purpose)
            .filter(|(m, _)| *m == mark)
            .map(|(_, s)| s.clone())
    }) {
        return had;
    }
    let session = make();
    stamp(&session);
    KEPT.with(|k| {
        k.borrow_mut()
            .insert(purpose.to_string(), (mark, session.clone()))
    });
    session
}

// Settings' side of it, and what the network sessions are given (upstream's
// `BrowserProxy`).
thread_local! {
    static VALUE: RefCell<Option<Value>> = const { RefCell::new(None) };
    static PASSWORD: RefCell<String> = const { RefCell::new(String::new()) };
    /// Every session the proxy has been put on. A private tab's is nobody
    /// else's, so these are held weakly, as upstream's NSHashTable is.
    static SESSIONS: RefCell<Vec<glib::WeakRef<webkit6::NetworkSession>>> =
        const { RefCell::new(Vec::new()) };
}

/// The proxy as it is now, read from the settings the first time it is
/// asked for. The keyring is asked only for a proxy that names a user.
pub fn value() -> Value {
    if let Some(v) = VALUE.with(|v| v.borrow().clone()) {
        return v;
    }
    let value: Value = crate::store::settings().get(KEY).unwrap_or_default();
    let password = if value.mode != Mode::System && !value.username.is_empty() {
        secret::read()
    } else {
        String::new()
    };
    VALUE.with(|v| *v.borrow_mut() = Some(value.clone()));
    PASSWORD.with(|p| *p.borrow_mut() = password.clone());
    keep(value.uri(&password));
    value
}

pub fn saved_password() -> String {
    value();
    PASSWORD.with(|p| p.borrow().clone())
}

/// Called where a network session is made, not where one is read.
///
/// With no proxy a session is left as WebKitGTK makes it, following the
/// desktop's own settings, which is upstream's `.system` mode: saying
/// `NoProxy` instead would cut off a person whose desktop proxy is how they
/// reach the network at all. `save` still reaches every session attached
/// here.
pub fn attach(session: &webkit6::NetworkSession) {
    // Read first, so the settings and the keyring are consulted once and
    // `uri` below answers for them.
    value();
    SESSIONS.with(|s| {
        let mut all = s.borrow_mut();
        all.retain(|w| w.upgrade().is_some());
        if all
            .iter()
            .any(|w| w.upgrade().is_some_and(|had| &had == session))
        {
            return;
        }
        let weak = glib::WeakRef::new();
        weak.set(Some(session));
        all.push(weak);
    });
    let uri = uri();
    if uri.is_some() || EXTENSION.with(|e| e.borrow().is_some()) {
        put(session, uri.as_deref());
    }
}

fn put(session: &webkit6::NetworkSession, uri: Option<&str>) {
    if let Some(uri) = uri {
        let settings = webkit6::NetworkProxySettings::new(Some(uri), &DIRECT);
        session.set_proxy_settings(webkit6::NetworkProxyMode::Custom, Some(&settings));
        return;
    }
    let Some(held) = EXTENSION.with(|e| e.borrow().clone()) else {
        session.set_proxy_settings(webkit6::NetworkProxyMode::Default, None);
        return;
    };
    if session.is_ephemeral() && !held.private {
        let settings = webkit6::NetworkProxySettings::new(Some(REFUSING), &[]);
        session.set_proxy_settings(webkit6::NetworkProxyMode::Custom, Some(&settings));
        return;
    }
    let plan = &held.plan;
    if plan.default.is_none() && plan.schemes.is_empty() {
        session.set_proxy_settings(webkit6::NetworkProxyMode::NoProxy, None);
        return;
    }
    let ignore: Vec<&str> = plan.ignore.iter().map(String::as_str).collect();
    let mut settings = webkit6::NetworkProxySettings::new(plan.default.as_deref(), ignore.as_slice());
    for (scheme, uri) in &plan.schemes {
        settings.add_proxy_for_scheme(scheme, uri);
    }
    session.set_proxy_settings(webkit6::NetworkProxyMode::Custom, Some(&settings));
}

/// Settings' Apply. The secret first: a keyring that refuses leaves the
/// proxy as it was rather than running with a password it cannot keep.
pub fn save(proposed: &Value, password: &str) -> Result<(), String> {
    if let Some(message) = proposed.validation() {
        return Err(message);
    }
    let kept = if proposed.mode == Mode::System || proposed.username.is_empty() {
        String::new()
    } else {
        password.to_string()
    };
    if proposed.mode == Mode::System {
        secret::forget();
    } else {
        secret::write(&kept)?;
    }
    crate::store::settings().set_codable(KEY, proposed);
    VALUE.with(|v| *v.borrow_mut() = Some(proposed.clone()));
    PASSWORD.with(|p| *p.borrow_mut() = kept.clone());
    let uri = proposed.uri(&kept);
    keep(uri.clone());
    SESSIONS.with(|s| {
        let mut all = s.borrow_mut();
        all.retain(|w| w.upgrade().is_some());
        for weak in all.iter() {
            if let Some(session) = weak.upgrade() {
                put(&session, uri.as_deref());
            }
        }
    });
    Ok(())
}

/// What Settings › Privacy says under the switch: what actually goes through
/// the proxy, and that a password reaches a proxy in the clear. Upstream's
/// own words, with the Mac's parts said for a Linux desktop.
pub const NOTE: &str = "What Search fetches goes through it: pages, favicons, search suggestions, \
copied pictures and extensions. A video call is the exception: WebRTC sends its own traffic over \
UDP, which a proxy tunnel doesn't carry, so a call can still show a site your address. This \
computer and .local names stay direct, so a local server still opens; a router or NAS reached by \
its address goes through the proxy. A proxy that can't be reached fails rather than going direct.";

pub const OFF_NOTE: &str = "Off: Search follows the desktop's own network settings.";

/// The line under the fields for the mode chosen.
pub fn mode_note(mode: Mode) -> &'static str {
    match mode {
        Mode::Http => {
            "HTTP proxies are reached with CONNECT, so the proxy has to allow tunnelling."
        }
        _ => "SOCKS5, as an SSH tunnel or a local client offers.",
    }
}

pub const CREDENTIAL_NOTE: &str = "The user name and password are sent to the proxy as they are, \
which anyone between this computer and the proxy can read. For a proxy that isn't on this \
computer or your own network, prefer one that needs no password. The password itself is kept in \
the keyring, and removed when the proxy is turned off.";

/// What Apply says once it has saved.
pub fn applied(mode: Mode) -> &'static str {
    if mode == Mode::System {
        "Proxy turned off."
    } else {
        "Proxy applied. Reload a page to fetch it through the proxy."
    }
}

/// Settings › Privacy › Proxy, as the Settings page draws it (upstream's
/// `ProxySettings` view). Built on the pane in #510 (@standby2025), with the
/// review's two lines kept: what actually goes through it, and that a
/// password reaches a proxy in the clear.
///
/// Upstream's is a SwiftUI pane; Settings is an HTML page here
/// (settings.rs), so the fields are the page's own and Apply sends one
/// message (`proxy-apply`) rather than writing each key as it is typed: a
/// proxy half-typed must not be put on the network sessions.
pub fn html() -> String {
    let value = value();
    let password = saved_password();
    let on = value.mode != Mode::System;
    let options = Mode::ALL
        .iter()
        .map(|m| {
            format!(
                "<option value={id}{sel}>{title}</option>",
                id = m.id(),
                sel = if *m == value.mode { " selected" } else { "" },
                title = crate::settings::escaped(m.title())
            )
        })
        .collect::<String>();
    let field = |id: &str, place: &str, text: &str, secret: bool| {
        format!(
            r#"<div class=row id=proxy-{id}-row><div class=words><div class=title>{place}</div></div><input id=proxy-{id} type={kind} value="{text}"></div>"#,
            place = crate::settings::escaped(place),
            text = crate::settings::escaped(text),
            kind = if secret { "password" } else { "text" }
        )
    };
    format!(
        r#"<h3>Proxy</h3><div class=card>
<div class=row><div class=words><div class=title>Send everything through a proxy</div><div class=detail id=proxy-note>{note}</div></div><select id=proxy-mode>{options}</select></div>
<div id=proxy-fields{hidden}>
{host}{port}{user}{pass}
<div class=row><div class=words><div class=detail id=proxy-mode-note>{mode_note}</div></div></div>
<div class=row><div class=words><div class=detail id=proxy-credential-note{credential_hidden}>{credential}</div></div></div>
</div>
<div class=row><div class=words><div class=detail id=proxy-message></div></div><button id=proxy-apply>Apply</button></div>
</div>"#,
        note = crate::settings::escaped(if on { NOTE } else { OFF_NOTE }),
        hidden = if on { "" } else { " class=hidden" },
        mode_note = crate::settings::escaped(mode_note(value.mode)),
        credential = crate::settings::escaped(CREDENTIAL_NOTE),
        credential_hidden = if value.username.is_empty() {
            " class=hidden"
        } else {
            ""
        },
        host = field("host", "Host, such as 127.0.0.1", &value.host, false),
        port = field("port", "Port, such as 7890", &value.port, false),
        user = field(
            "username",
            "User name, if the proxy asks for one",
            &value.username,
            false
        ),
        pass = field(
            "password",
            "Password, if the proxy asks for one",
            &password,
            true
        ),
    )
}

/// The page's own script for the card above: the fields appear with a mode
/// chosen, the credential line with a user name typed, and Apply sends the
/// lot in one message.
pub const SCRIPT: &str = r#"
(()=>{const g=i=>document.getElementById('proxy-'+i);if(!g('apply'))return;
const look=()=>{const on=g('mode').value!=='system';g('fields').classList.toggle('hidden',!on);
g('credential-note').classList.toggle('hidden',!g('username').value);};
g('mode').addEventListener('change',look);g('username').addEventListener('input',look);
g('apply').addEventListener('click',()=>{g('message').textContent='…';
tell('proxy-apply',{mode:g('mode').value,host:g('host').value,port:g('port').value,
username:g('username').value,password:g('password').value});});look();})();
"#;

/// Apply, from the page: the value saved, or what went wrong. The answer is
/// a line of script, as the Settings page takes it (settings.rs `told`).
pub fn apply(message: &serde_json::Value) -> Option<String> {
    let text = |name: &str| {
        message
            .get(name)
            .and_then(|v| v.as_str())
            .unwrap_or_default()
            .to_string()
    };
    let proposed = Value {
        mode: Mode::from_id(&text("mode")),
        host: text("host"),
        port: text("port"),
        username: text("username"),
    };
    let said = match save(&proposed, &text("password")) {
        Ok(()) => applied(proposed.mode).to_string(),
        Err(message) => message,
    };
    Some(format!(
        "document.getElementById('proxy-message').textContent={};",
        serde_json::to_string(&said).unwrap_or_else(|_| "''".into())
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(mode: Mode, host: &str, port: &str) -> Value {
        Value {
            mode,
            host: host.into(),
            port: port.into(),
            username: String::new(),
        }
    }

    #[test]
    fn a_host_on_its_own() {
        assert_eq!(
            at(Mode::Http, "127.0.0.1", "7890").bare().as_deref(),
            Some("127.0.0.1")
        );
        assert_eq!(
            at(Mode::Http, " proxy.example.com ", "80")
                .bare()
                .as_deref(),
            Some("proxy.example.com")
        );
        // Brackets come off an IPv6 address, which is bare here.
        assert_eq!(at(Mode::Http, "[::1]", "80").bare().as_deref(), Some("::1"));
        assert_eq!(at(Mode::Http, "::1", "80").bare().as_deref(), Some("::1"));
    }

    #[test]
    fn a_host_that_is_more_than_a_host() {
        for host in [
            "",
            "   ",
            "localhost:8080",
            "http://proxy",
            "proxy/path",
            "user@proxy",
            "two hosts",
        ] {
            assert!(at(Mode::Http, host, "80").bare().is_none(), "{host}");
        }
    }

    #[test]
    fn the_system_mode_is_always_ready() {
        let mut value = at(Mode::System, "", "");
        assert!(value.validation().is_none());
        assert!(value.uri("").is_none());
        // Even with a half-filled proxy behind it.
        value.host = "nonsense:::".into();
        assert!(value.validation().is_none());
    }

    #[test]
    fn what_settings_says_under_the_fields() {
        assert!(
            at(Mode::Http, "", "7890")
                .validation()
                .unwrap()
                .contains("host name")
        );
        assert!(
            at(Mode::Http, "proxy", "")
                .validation()
                .unwrap()
                .contains("1 to 65535")
        );
        assert!(
            at(Mode::Http, "proxy", "0")
                .validation()
                .unwrap()
                .contains("1 to 65535")
        );
        assert!(
            at(Mode::Http, "proxy", "99999")
                .validation()
                .unwrap()
                .contains("1 to 65535")
        );
        assert!(at(Mode::Socks5, "proxy", "1080").validation().is_none());
    }

    #[test]
    fn the_uri_each_mode_makes() {
        assert_eq!(
            at(Mode::Http, "127.0.0.1", "7890").uri(""),
            Some("http://127.0.0.1:7890".into())
        );
        assert_eq!(
            at(Mode::Socks5, "127.0.0.1", "1080").uri(""),
            Some("socks5://127.0.0.1:1080".into())
        );
        // An IPv6 address goes back into brackets for the URI.
        assert_eq!(
            at(Mode::Http, "::1", "7890").uri(""),
            Some("http://[::1]:7890".into())
        );
        // A half-filled proxy is no proxy at all.
        assert!(at(Mode::Http, "proxy", "").uri("").is_none());
    }

    #[test]
    fn a_user_name_and_password_ride_in_the_uri() {
        let value = Value {
            mode: Mode::Http,
            host: "proxy.example.com".into(),
            port: "8080".into(),
            username: "me@work".into(),
        };
        assert_eq!(
            value.uri("p@ss:word/"),
            Some("http://me%40work:p%40ss%3Aword%2F@proxy.example.com:8080".into())
        );
        // A user name with no password still names itself.
        assert_eq!(
            value.uri(""),
            Some("http://me%40work@proxy.example.com:8080".into())
        );
    }

    #[test]
    fn this_computer_is_left_direct() {
        assert!(DIRECT.contains(&"localhost"));
        assert!(DIRECT.contains(&"127.0.0.1"));
        assert!(DIRECT.contains(&"::1"));
        // "local" covers printer.local, as a bare name in the ignore list
        // matches that host and anything under it.
        assert!(DIRECT.contains(&"local"));
    }

    #[test]
    fn a_mode_survives_its_id() {
        for mode in Mode::ALL {
            assert_eq!(Mode::from_id(mode.id()), mode);
            assert!(!mode.title().is_empty());
        }
        assert_eq!(Mode::from_id("nonsense"), Mode::System);
    }
}
