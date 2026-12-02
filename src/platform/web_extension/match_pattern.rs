//! WKWebExtension.MatchPattern: Chrome's match patterns (`*://*.example.com/*`,
//! `<all_urls>`), matched against addresses, and written as WebKitGTK's
//! UserScript allow-list wants them.

use std::fmt;

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct MatchPattern {
    pub scheme: String,
    pub host: String,
    pub path: String,
    all_urls: bool,
}

/// Schemes `*` stands for, and `<all_urls>` covers (with the extension scheme).
const WEB: [&str; 2] = ["http", "https"];
const ALL: [&str; 6] = ["http", "https", "file", "ftp", "ws", "wss"];

impl MatchPattern {
    pub fn all_urls() -> MatchPattern {
        MatchPattern {
            scheme: "*".into(),
            host: "*".into(),
            path: "/*".into(),
            all_urls: true,
        }
    }

    pub fn all_hosts_and_schemes() -> MatchPattern {
        MatchPattern {
            scheme: "*".into(),
            host: "*".into(),
            path: "/*".into(),
            all_urls: false,
        }
    }

    pub fn parse(text: &str) -> Option<MatchPattern> {
        if text == "<all_urls>" {
            return Some(Self::all_urls());
        }
        let (scheme, rest) = text.split_once("://")?;
        let scheme = scheme.to_lowercase();
        if scheme != "*" && !ALL.contains(&scheme.as_str()) && scheme != crate::extensions::SCHEME {
            return None;
        }
        let (host, path) = match rest.find('/') {
            Some(at) => (&rest[..at], &rest[at..]),
            None => return None,
        };
        let host = host.to_lowercase();
        if scheme != "file" && host.is_empty() {
            return None;
        }
        // A * in the host only as all of it or its first label.
        if host != "*" && host[host.strip_prefix("*.").map_or(0, |_| 2)..].contains('*') {
            return None;
        }
        // A port is ignored, as Chrome does.
        let host = match host.rfind(':') {
            Some(at) if !host.ends_with(']') => host[..at].to_string(),
            _ => host,
        };
        Some(MatchPattern {
            scheme,
            host,
            path: path.to_string(),
            all_urls: false,
        })
    }

    pub fn matches_all_urls(&self) -> bool {
        self.all_urls
    }

    /// Every site, whatever the scheme: `<all_urls>`, `*://*/*`.
    pub fn matches_all_hosts(&self) -> bool {
        self.host == "*" && self.path == "/*"
    }

    pub fn matches_url(&self, url: &str) -> bool {
        let Ok(u) = url::Url::parse(url) else {
            return false;
        };
        let scheme = u.scheme();
        let ok_scheme = if self.all_urls {
            ALL.contains(&scheme)
        } else if self.scheme == "*" {
            WEB.contains(&scheme) || scheme == "ws" || scheme == "wss"
        } else {
            self.scheme == scheme
        };
        if !ok_scheme {
            return false;
        }
        if scheme != "file" {
            let host = u.host_str().unwrap_or("").to_lowercase();
            let host = host.trim_start_matches('[').trim_end_matches(']');
            let pattern_host = self.host.trim_start_matches('[').trim_end_matches(']');
            let ok_host = if pattern_host == "*" {
                true
            } else if let Some(base) = pattern_host.strip_prefix("*.") {
                host == base || host.ends_with(&format!(".{base}"))
            } else {
                host == pattern_host
            };
            if !ok_host {
                return false;
            }
        }
        let mut path = u.path().to_string();
        if let Some(q) = u.query() {
            path.push('?');
            path.push_str(q);
        }
        crate::extension_redirect_policy::wildcard(&path, &self.path)
    }

    /// Whether every address this one matches, `other` matches too.
    pub fn matches_pattern(&self, other: &MatchPattern) -> bool {
        if self.all_urls {
            return true;
        }
        if other.all_urls {
            return self.matches_all_hosts() && self.scheme == "*";
        }
        let scheme_ok = self.scheme == other.scheme
            || (self.scheme == "*" && WEB.contains(&other.scheme.as_str()));
        let host_ok = self.host == "*"
            || self.host == other.host
            || self
                .host
                .strip_prefix("*.")
                .is_some_and(|b| other.host == b || other.host.ends_with(&format!(".{b}")));
        scheme_ok && host_ok && crate::extension_redirect_policy::wildcard(&other.path, &self.path)
    }

    /// As WebKitGTK's UserScript and UserStyleSheet allow-lists take them
    /// (which know no `<all_urls>`).
    pub fn webkit_patterns(&self) -> Vec<String> {
        if self.all_urls {
            return vec!["*://*/*".into(), "file:///*".into()];
        }
        vec![self.to_string()]
    }
}

impl fmt::Display for MatchPattern {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if self.all_urls {
            return write!(f, "<all_urls>");
        }
        write!(f, "{}://{}{}", self.scheme, self.host, self.path)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn patterns_match_as_chrome_reads_them() {
        let p = MatchPattern::parse("*://*.example.com/*").unwrap();
        assert!(p.matches_url("https://example.com/"));
        assert!(p.matches_url("http://a.b.example.com/x?y"));
        assert!(!p.matches_url("https://example.org/"));
        assert!(!p.matches_url("file:///etc/hosts"));
        let all = MatchPattern::parse("<all_urls>").unwrap();
        assert!(all.matches_url("file:///etc/hosts"));
        assert!(!all.matches_url("chrome-extension://abc/x.html"));
        let path = MatchPattern::parse("https://a.com/foo*").unwrap();
        assert!(path.matches_url("https://a.com/foobar"));
        assert!(!path.matches_url("https://a.com/bar"));
        assert!(MatchPattern::parse("https://a.*.com/").is_none());
        assert!(MatchPattern::parse("https://a.com").is_none());
        assert_eq!(
            MatchPattern::parse("https://a.com:8080/*").unwrap().host,
            "a.com"
        );
    }

    #[test]
    fn a_wider_pattern_covers_a_narrower() {
        let wide = MatchPattern::parse("https://*/*").unwrap();
        assert!(wide.matches_pattern(&MatchPattern::parse("https://a.com/x").unwrap()));
        assert!(
            !MatchPattern::parse("https://a.com/*")
                .unwrap()
                .matches_pattern(&wide)
        );
        assert_eq!(
            MatchPattern::all_urls().webkit_patterns(),
            vec!["*://*/*", "file:///*"]
        );
    }
}
