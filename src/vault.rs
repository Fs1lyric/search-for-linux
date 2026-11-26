//! Port of Vault.swift: passwords, in the system's keyring.
//!
//! Upstream keeps each sign-in as an internet password in the macOS keychain,
//! labelled "Search" (or "Search (<world>)" for a test world), the time it was
//! last used in its comment and http in its protocol for a site without TLS.
//! Here each is a Secret Service item under the schema
//! `app.searchbrowser.Search.Password` with the same facts as attributes:
//! server, account, label, used (seconds since 1970) and clear.

use libsecret::prelude::*;
use std::collections::{BTreeSet, HashMap};

pub const SCHEMA: &str = "app.searchbrowser.Search.Password";

#[derive(Clone, Debug, PartialEq)]
pub struct Login {
    pub host: String,
    pub user: String,
    pub password: String,
    pub used: Option<f64>,
    pub clear: bool,
}

/// A sign-in without its secret, for lists.
#[derive(Clone, Debug, PartialEq)]
pub struct Kept {
    pub host: String,
    pub user: String,
    pub used: Option<f64>,
    pub clear: bool,
}

impl Kept {
    pub fn id(&self) -> String {
        format!("{}\u{1}{}", self.host, self.user)
    }
}

fn label() -> String {
    crate::store::world()
        .map(|w| format!("Search ({w})"))
        .unwrap_or_else(|| "Search".into())
}

fn schema() -> libsecret::Schema {
    use libsecret::SchemaAttributeType::String as S;
    libsecret::Schema::new(
        SCHEMA,
        libsecret::SchemaFlags::NONE,
        HashMap::from([
            ("server", S),
            ("account", S),
            ("label", S),
            ("used", S),
            ("clear", S),
        ]),
    )
}

/// The registrable part of a host (Vault.registrable): the last two labels,
/// or three under a two-letter country code with a short second-level name
/// (example.co.uk).
pub fn registrable(host: &str) -> String {
    let h = host.to_lowercase();
    let suffix = |s: &str| {
        let labels: Vec<&str> = s.split('.').collect();
        labels.len() == 1 || (labels.len() == 2 && labels[1].len() == 2 && labels[0].len() <= 3)
    };
    crate::registrable::domain(&h, Some(&suffix))
}

/// Whether a sign-in kept for `server` is offered on `host`: the same host,
/// or (wide) the same registrable domain.
pub fn belongs(server: &str, host: &str, wide: bool, domain: Option<&str>) -> bool {
    server == host
        || (wide
            && registrable(server)
                == domain
                    .map(String::from)
                    .unwrap_or_else(|| registrable(host)))
}

/// A test run keeps its sign-ins in a file of its own, never in the
/// keyring of the person using this computer (Store's one rule).
fn test_file() -> Option<std::path::PathBuf> {
    crate::store::testing().then(|| crate::store::file("test-vault.json"))
}

type Row = HashMap<String, String>;

fn test_rows() -> Vec<Row> {
    test_file()
        .and_then(|f| std::fs::read(f).ok())
        .and_then(|d| serde_json::from_slice(&d).ok())
        .unwrap_or_default()
}

fn test_write(rows: &[Row]) {
    if let Some(f) = test_file() {
        let _ = std::fs::create_dir_all(f.parent().unwrap());
        let _ = std::fs::write(f, serde_json::to_vec(rows).unwrap_or_default());
    }
}

fn rows(extra: &[(&str, &str)]) -> Vec<(HashMap<String, String>, ())> {
    if test_file().is_some() {
        return test_rows()
            .into_iter()
            .filter(|r| {
                extra
                    .iter()
                    .all(|(k, v)| r.get(*k).map(String::as_str) == Some(*v))
            })
            .map(|r| (r, ()))
            .collect();
    }
    let l = label();
    let mut attrs: HashMap<&str, &str> = HashMap::from([("label", l.as_str())]);
    for (k, v) in extra {
        attrs.insert(k, v);
    }
    match libsecret::password_search_sync(
        Some(&schema()),
        attrs,
        libsecret::SearchFlags::ALL | libsecret::SearchFlags::UNLOCK,
        gtk::gio::Cancellable::NONE,
    ) {
        Ok(items) => items.into_iter().map(|i| (i.attributes(), ())).collect(),
        Err(e) => {
            eprintln!("Vault: keyring list failed ({})", e.message());
            vec![]
        }
    }
}

fn kept_from(attrs: &HashMap<String, String>) -> Option<Kept> {
    Some(Kept {
        host: attrs.get("server")?.clone(),
        user: attrs.get("account").cloned().unwrap_or_default(),
        used: attrs.get("used").and_then(|u| u.parse().ok()),
        clear: attrs.get("clear").is_some_and(|c| c == "1"),
    })
}

pub fn kept_for(host: &str) -> Vec<Kept> {
    rows(&[("server", host)])
        .iter()
        .filter_map(|(a, _)| kept_from(a))
        .collect()
}

/// This host's sign-ins first, then its domain's, the newest first in each.
pub fn kept_matching(host: &str, wide: bool) -> Vec<Kept> {
    let domain = registrable(host);
    let newest = |a: &Kept, b: &Kept| b.used.unwrap_or(0.0).total_cmp(&a.used.unwrap_or(0.0));
    let mut exact = kept_for(host);
    exact.sort_by(newest);
    let mut wider: Vec<Kept> = if !wide {
        vec![]
    } else {
        rows(&[])
            .iter()
            .filter_map(|(a, _)| kept_from(a))
            .filter(|k| k.host != host && belongs(&k.host, host, true, Some(&domain)))
            .collect()
    };
    wider.sort_by(newest);
    exact.extend(wider);
    exact
}

pub fn all() -> Vec<Kept> {
    let mut v: Vec<Kept> = rows(&[]).iter().filter_map(|(a, _)| kept_from(a)).collect();
    v.sort_by(|a, b| a.host.cmp(&b.host).then(a.user.cmp(&b.user)));
    v
}

pub fn secret(host: &str, user: &str) -> Option<String> {
    if test_file().is_some() {
        return test_rows()
            .into_iter()
            .find(|r| {
                r.get("server").map(String::as_str) == Some(host)
                    && r.get("account").map(String::as_str) == Some(user)
            })
            .and_then(|r| r.get("secret").cloned());
    }
    let l = label();
    let attrs = HashMap::from([("label", l.as_str()), ("server", host), ("account", user)]);
    libsecret::password_lookup_sync(Some(&schema()), attrs, gtk::gio::Cancellable::NONE)
        .ok()
        .flatten()
        .map(|s| s.to_string())
}

pub fn login(kept: &Kept) -> Option<Login> {
    let password = secret(&kept.host, &kept.user)?;
    Some(Login {
        host: kept.host.clone(),
        user: kept.user.clone(),
        password,
        used: kept.used,
        clear: kept.clear,
    })
}

/// Saves (or updates) a sign-in. Nothing without a host and a password.
pub fn save(host: &str, user: &str, password: &str, used: Option<f64>, clear: bool) -> bool {
    if host.is_empty() || password.is_empty() {
        return false;
    }
    // An item's attributes are its identity in the Secret Service: the old
    // one goes first, so a changed "used" doesn't leave two.
    forget(host, user);
    let l = label();
    let used = used.map(|u| format!("{u}")).unwrap_or_default();
    let mut attrs = HashMap::from([
        ("label", l.as_str()),
        ("server", host),
        ("account", user),
        ("clear", if clear { "1" } else { "0" }),
    ]);
    if !used.is_empty() {
        attrs.insert("used", used.as_str());
    }
    if test_file().is_some() {
        let mut rows = test_rows();
        let mut r: Row = attrs
            .iter()
            .map(|(k, v)| (k.to_string(), v.to_string()))
            .collect();
        r.insert("secret".into(), password.into());
        rows.push(r);
        test_write(&rows);
        return true;
    }
    let shown = if user.is_empty() {
        host.to_string()
    } else {
        format!("{user} — {host}")
    };
    libsecret::password_store_sync(
        Some(&schema()),
        attrs,
        Some(libsecret::COLLECTION_DEFAULT),
        &format!("{l}: {shown}"),
        password,
        gtk::gio::Cancellable::NONE,
    )
    .map_err(|e| eprintln!("Vault: keyring save failed ({})", e.message()))
    .is_ok()
}

pub fn now_1970() -> f64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs_f64())
        .unwrap_or(0.0)
}

/// A sign-in was just used: its time moves to now.
pub fn touch(login: &Login) {
    save(
        &login.host,
        &login.user,
        &login.password,
        Some(now_1970()),
        login.clear,
    );
}

pub fn forget(host: &str, user: &str) -> bool {
    if test_file().is_some() {
        let mut rows = test_rows();
        let before = rows.len();
        rows.retain(|r| {
            !(r.get("server").map(String::as_str) == Some(host)
                && r.get("account").map(String::as_str) == Some(user))
        });
        test_write(&rows);
        return rows.len() != before;
    }
    let l = label();
    let attrs = HashMap::from([("label", l.as_str()), ("server", host), ("account", user)]);
    libsecret::password_clear_sync(Some(&schema()), attrs, gtk::gio::Cancellable::NONE).is_ok()
}

const NEVER_KEY: &str = "passwords.never";

pub fn never() -> BTreeSet<String> {
    crate::store::settings()
        .strings(NEVER_KEY)
        .into_iter()
        .collect()
}

/// "Never for this site": the offer to save isn't made there again.
pub fn set_never(host: &str) {
    let mut n = never();
    n.insert(host.to_string());
    crate::store::settings().set(NEVER_KEY, n.into_iter().collect::<Vec<_>>());
}

pub fn is_never(host: &str) -> bool {
    let n = never();
    n.contains(host) || n.contains(&registrable(host))
}

/// A host as typed in a CSV's url column: an address's host, or the text.
pub fn host_of(text: &str) -> String {
    let t = text.trim();
    url::Url::parse(t)
        .ok()
        .and_then(|u| u.host_str().map(|h| h.to_lowercase()))
        .or_else(|| {
            url::Url::parse(&format!("https://{t}"))
                .ok()
                .and_then(|u| u.host_str().map(|h| h.to_lowercase()))
        })
        .unwrap_or_else(|| t.to_lowercase())
}

/// A CSV of passwords (Chrome's, Firefox's, Safari's, Bitwarden's): its
/// url, username and password columns, by any of the names they go by.
pub fn take_csv(text: &str) -> (usize, usize) {
    let rows = parse_csv(text);
    let Some(header) = rows.first() else {
        return (0, 0);
    };
    let header: Vec<String> = header.iter().map(|h| h.trim().to_lowercase()).collect();
    let column = |names: &[&str]| header.iter().position(|h| names.contains(&h.as_str()));
    let (Some(url), Some(pass)) = (
        column(&["url", "website", "login_uri", "origin", "hostname"]),
        column(&["password", "login_password"]),
    ) else {
        return (0, rows.len().saturating_sub(1));
    };
    let user = column(&["username", "user", "login_username", "email", "login"]);
    let (mut kept, mut skipped) = (0, 0);
    for row in rows.iter().skip(1) {
        let host = row.get(url).map(|u| host_of(u)).unwrap_or_default();
        let password = row.get(pass).cloned().unwrap_or_default();
        let name = user.and_then(|u| row.get(u)).cloned().unwrap_or_default();
        let clear = row
            .get(url)
            .is_some_and(|u| u.trim().starts_with("http://"));
        if !host.is_empty() && !password.is_empty() && save(&host, &name, &password, None, clear) {
            kept += 1;
        } else {
            skipped += 1;
        }
    }
    (kept, skipped)
}

pub fn parse_csv(text: &str) -> Vec<Vec<String>> {
    let mut rows = vec![];
    let mut row = vec![];
    let mut field = String::new();
    let mut quoted = false;
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        if quoted {
            if c == '"' {
                if chars.peek() == Some(&'"') {
                    field.push('"');
                    chars.next();
                } else {
                    quoted = false;
                }
            } else {
                field.push(c);
            }
            continue;
        }
        match c {
            '"' => quoted = true,
            ',' => row.push(std::mem::take(&mut field)),
            '\r' => {}
            '\n' => {
                row.push(std::mem::take(&mut field));
                if !(row.len() == 1 && row[0].is_empty()) {
                    rows.push(std::mem::take(&mut row));
                }
                row.clear();
            }
            _ => field.push(c),
        }
    }
    if !field.is_empty() || !row.is_empty() {
        row.push(field);
        rows.push(row);
    }
    rows
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn domains_and_belonging() {
        assert_eq!(registrable("accounts.google.com"), "google.com");
        assert_eq!(registrable("www.bbc.co.uk"), "bbc.co.uk");
        assert!(belongs("login.example.com", "example.com", true, None));
        assert!(!belongs("login.example.com", "example.com", false, None));
        assert!(!belongs("evil.com", "example.com", true, None));
    }

    #[test]
    fn a_test_run_keeps_its_own() {
        assert!(save("t.example", "me", "pw1", None, false));
        assert!(save("t.example", "me", "pw2", Some(5.0), false));
        assert_eq!(secret("t.example", "me").as_deref(), Some("pw2"));
        assert_eq!(kept_for("t.example").len(), 1);
        assert!(
            kept_matching("login.t.example", true)
                .iter()
                .any(|k| k.user == "me")
        );
        assert!(forget("t.example", "me"));
        assert!(kept_for("t.example").is_empty());
    }

    #[test]
    fn csv_reads_quotes_and_commas() {
        let rows =
            parse_csv("name,url,username,password\n\"A, Inc\",https://a.com/login,me,\"p\"\"w\"\n");
        assert_eq!(rows[1], vec!["A, Inc", "https://a.com/login", "me", "p\"w"]);
        assert_eq!(host_of("https://A.com/login"), "a.com");
        assert_eq!(host_of("b.org"), "b.org");
    }
}
