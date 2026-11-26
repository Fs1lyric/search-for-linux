//! Port of Address.swift.
//!
//! What you type has to be a place. This either hands back an address or hands
//! back nothing — and nothing is worth saying out loud, because the alternative
//! is a browser that silently does something else with your keystrokes.
//!
//! Addresses are kept as the string they were written as, the way Foundation's
//! URL keeps `absoluteString`; `url::Url` only checks that they parse.

use crate::internal_pages::SCHEME as INTERNAL;

/// Schemes the window can show itself.
const OURS: [&str; 6] = ["http", "https", "file", "about", "data", INTERNAL];

fn parses(s: &str) -> bool {
    url::Url::parse(s).is_ok()
}

/// An address typed for another app (vnc://, ssh://, slack://): written with a
/// scheme the window can't show, that some app other than Search opens.
pub fn other_app(typed: &str, opener: impl Fn(&str) -> Option<String>) -> Option<String> {
    let text = typed.trim();
    if text.is_empty() || text.contains(' ') {
        return None;
    }
    let split = text.find("://")?;
    let scheme = text[..split].to_lowercase();
    if OURS.contains(&scheme.as_str())
        || ["javascript", "blob", "search"].contains(&scheme.as_str())
    {
        return None;
    }
    if !scheme.chars().next().is_some_and(|c| c.is_alphabetic())
        || !scheme
            .chars()
            .all(|c| c.is_alphanumeric() || "+-.".contains(c))
        || !parses(text)
    {
        return None;
    }
    let app = opener(text)?;
    if app == crate::app::APP_ID || app == format!("{}.desktop", crate::app::APP_ID) {
        return None;
    }
    Some(text.to_string())
}

/// The desktop's handler for an address's scheme, by desktop file id.
pub fn system_opener(url: &str) -> Option<String> {
    use gtk::gio::prelude::*;
    let scheme = url.split("://").next()?;
    gtk::gio::AppInfo::default_for_uri_scheme(scheme)
        .and_then(|a| a.id())
        .map(|s| s.to_string())
}

/// Only committed navigation checks the disk; suggestions and dropped text never do.
pub fn file(typed: &str) -> Option<String> {
    let text = typed.trim();
    if !((text.starts_with('/') && !text.starts_with("//")) || text.starts_with("~/")) {
        return None;
    }
    let path = if let Some(rest) = text.strip_prefix("~/") {
        format!("{}/{}", std::env::var("HOME").unwrap_or_default(), rest)
    } else {
        text.to_string()
    };
    let meta = std::fs::symlink_metadata(&path).ok()?;
    if !meta.file_type().is_file() {
        return None;
    }
    url::Url::from_file_path(&path).ok().map(|u| u.to_string())
}

pub fn url(typed: &str) -> Option<String> {
    let text = typed.trim();
    if text.is_empty() || text.contains(' ') {
        return None;
    }
    // Written with a scheme, it is taken at its word.
    if let Some(split) = text.find("://") {
        let scheme = text[..split].to_lowercase();
        if !OURS.contains(&scheme.as_str()) {
            return None;
        }
        return parses(text).then(|| text.to_string());
    }
    let lower = text.to_lowercase();
    if lower.starts_with("about:") || lower.starts_with("data:") {
        return parses(text).then(|| text.to_string());
    }
    // Everything else has to look like a host before it gets a scheme.
    let head: &str = &text[..text.find(['/', '?', '#']).unwrap_or(text.len())];
    if head.contains('@') {
        return None; // an email address
    }
    if head.starts_with("[::1]") {
        let u = format!("http://{text}");
        return parses(&u).then_some(u);
    }
    let host = head.split(':').next().unwrap_or(head).to_lowercase();
    if !looks_like_host(&host) {
        return None;
    }
    // A local server almost never has a certificate.
    let local = host == "localhost"
        || host.ends_with(".localhost")
        || host.ends_with(".local")
        || host == "127.0.0.1"
        || host == "0.0.0.0"
        || private_range(&host);
    let u = format!("{}{}", if local { "http://" } else { "https://" }, text);
    parses(&u).then_some(u)
}

/// The private ranges, where Docker and many offices put their machines.
fn private_range(host: &str) -> bool {
    let parts: Vec<&str> = host.split('.').collect();
    let octets: Vec<u8> = parts.iter().filter_map(|p| p.parse().ok()).collect();
    if parts.len() != 4 || octets.len() != 4 {
        return false;
    }
    octets[0] == 10
        || (octets[0] == 192 && octets[1] == 168)
        || (octets[0] == 172 && (16..=31).contains(&octets[1]))
}

/// Dev servers print 0.0.0.0 as the address to open; WebKit refuses it, so it
/// is opened as localhost, the same server.
pub fn reachable(url: &str) -> Option<String> {
    let mut u = url::Url::parse(url).ok()?;
    if u.host_str() != Some("0.0.0.0") || !matches!(u.scheme(), "http" | "https") {
        return None;
    }
    u.set_host(Some("localhost")).ok()?;
    Some(u.to_string())
}

fn looks_like_host(host: &str) -> bool {
    if host == "localhost" {
        return true;
    }
    let labels: Vec<&str> = host.split('.').collect();
    if labels.len() == 4 && labels.iter().all(|n| n.parse::<u8>().is_ok()) {
        return true;
    }
    if labels.len() < 2 {
        return false;
    }
    let ok = labels.iter().all(|l| {
        !l.is_empty()
            && !l.starts_with('-')
            && !l.ends_with('-')
            && l.chars().all(|c| c.is_alphanumeric() || c == '-')
    });
    if !ok {
        return false;
    }
    let tld = labels[labels.len() - 1];
    tld.chars().count() >= 2 && tld.chars().all(|c| c.is_alphabetic())
}

/// A page's address as the field shows it for editing: something that, sent
/// as it is, goes back to the same page.
pub fn editable(page: &str) -> String {
    let full = page;
    let Ok(u) = url::Url::parse(page) else {
        return full.to_string();
    };
    let scheme = u.scheme();
    if !full.to_lowercase().starts_with(&format!("{scheme}://")) {
        return full.to_string();
    }
    let short = &full[scheme.len() + 3..];
    let mut candidates = vec![short.to_string()];
    if u.path() == "/" && u.query().is_none() && u.fragment().is_none() && short.ends_with('/') {
        candidates.insert(0, short[..short.len() - 1].to_string());
    }
    for c in candidates {
        let Some(back) = url(&c) else { continue };
        if back == full || format!("{back}/") == full {
            return c;
        }
    }
    full.to_string()
}

/// An address as a row shows it: without a leading www.
pub fn without_www(address: &str) -> String {
    if address.to_lowercase().starts_with("www.") {
        address[4..].to_string()
    } else {
        address.to_string()
    }
}

/// What the tab says before the page has told us its title.
pub fn pretty(url: &str) -> String {
    let Ok(u) = url::Url::parse(url) else {
        return url.to_string();
    };
    let Some(host) = u.host_str() else {
        return url.to_string();
    };
    let bare = host.strip_prefix("www.").unwrap_or(host);
    let path = u.path();
    if path.is_empty() || path == "/" {
        bare.to_string()
    } else {
        format!("{bare}{path}")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn existing_paths_keep_their_literal_names() {
        let folder = std::env::temp_dir().join(format!("addr-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        for name in ["report.pdf", "résumé #1? 100%.html"] {
            let f = folder.join(name);
            std::fs::write(&f, "local file").unwrap();
            let p = f.to_string_lossy().to_string();
            let u = file(&format!(" {p}\n")).expect(name);
            assert!(
                url(&p).is_none(),
                "suggestions and text drops must not resolve paths"
            );
            let parsed = url::Url::parse(&u).unwrap();
            assert_eq!(parsed.scheme(), "file");
            assert_eq!(parsed.to_file_path().unwrap(), f);
            assert!(parsed.query().is_none() && parsed.fragment().is_none());
            assert_eq!(url(&u).as_deref(), Some(u.as_str()));
        }
        assert!(file(&folder.to_string_lossy()).is_none());
        assert!(file(&folder.join("missing.pdf").to_string_lossy()).is_none());
        std::fs::remove_dir_all(&folder).ok();
    }

    #[test]
    fn only_regular_files_are_accepted() {
        let folder = std::env::temp_dir().join(format!("addr2-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let f = folder.join("regular.txt");
        std::fs::write(&f, "text").unwrap();
        let link = folder.join("link");
        std::os::unix::fs::symlink(&f, &link).unwrap();
        for p in [
            folder.clone(),
            link.clone(),
            "/dev/zero".into(),
            folder.join("missing"),
        ] {
            assert!(file(&p.to_string_lossy()).is_none(), "{p:?}");
        }
        assert!(file(&format!("/{}", f.display())).is_none());
        std::fs::remove_dir_all(&folder).ok();
    }

    #[test]
    fn addresses_and_search_phrases_keep_their_meaning() {
        assert_eq!(url("example.com").as_deref(), Some("https://example.com"));
        assert_eq!(
            url("localhost:3000/test").as_deref(),
            Some("http://localhost:3000/test")
        );
        assert_eq!(
            url("https://example.com/a?q=b#c").as_deref(),
            Some("https://example.com/a?q=b#c")
        );
        for t in [
            "",
            "two words",
            "./report.pdf",
            "person@example.com",
            "javascript:alert(1)",
        ] {
            assert!(url(t).is_none(), "{t}");
            assert!(file(t).is_none(), "{t}");
        }
    }

    #[test]
    fn local_hostnames_ignore_case() {
        for a in [
            "LOCALHOST:3000/Status?item=ABC#Top",
            "Dev.LocalHost:3000/Dashboard",
            "Printer.LOCAL:8080/Status",
        ] {
            assert_eq!(url(a), Some(format!("http://{a}")));
        }
        assert_eq!(
            url("https://LOCALHOST:3000").as_deref(),
            Some("https://LOCALHOST:3000")
        );
        assert_eq!(
            url("Example.COM/Status").as_deref(),
            Some("https://Example.COM/Status")
        );
    }

    #[test]
    fn another_apps_scheme_typed_goes_to_that_app() {
        let an_app = |_: &str| Some("org.remmina.Remmina.desktop".to_string());
        assert_eq!(
            other_app("vnc://192.168.1.20", an_app).as_deref(),
            Some("vnc://192.168.1.20")
        );
        assert_eq!(
            other_app(" ssh://me@box.local ", an_app).as_deref(),
            Some("ssh://me@box.local")
        );
        assert!(other_app("vnc://host", |_| None).is_none());
        for mine in [
            "https://example.com",
            "http://a.b",
            "file:///tmp",
            "search://settings",
            "javascript://x%0Aalert(1)",
            "about://blank",
        ] {
            assert!(other_app(mine, an_app).is_none(), "{mine}");
        }
        assert!(other_app("vnc host", an_app).is_none());
        assert!(other_app("what is vnc://", an_app).is_none());
        assert!(other_app("1abc://x", an_app).is_none());
        assert!(url("vnc://192.168.1.20").is_none());
    }

    #[test]
    fn private_ranges_and_versions() {
        assert_eq!(url("192.168.1.1").as_deref(), Some("http://192.168.1.1"));
        assert_eq!(url("10.io").as_deref(), Some("https://10.io"));
        assert!(url("1.2.3").is_none());
        assert!(url("todo").is_none());
        assert_eq!(
            reachable("http://0.0.0.0:5173/").as_deref(),
            Some("http://localhost:5173/")
        );
    }

    #[test]
    fn editable_and_pretty() {
        assert_eq!(editable("https://example.com/"), "example.com");
        assert_eq!(editable("http://example.com/"), "http://example.com/");
        assert_eq!(editable("https://example.com/a?b=1"), "example.com/a?b=1");
        assert_eq!(editable("http://localhost:3000/"), "localhost:3000");
        assert_eq!(pretty("https://www.example.com/"), "example.com");
        assert_eq!(pretty("https://www.example.com/docs"), "example.com/docs");
        assert_eq!(without_www("www.a.com"), "a.com");
    }
}
