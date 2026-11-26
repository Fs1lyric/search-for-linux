//! Port of Engine.swift: where a search goes.

use percent_encoding::{AsciiSet, NON_ALPHANUMERIC, utf8_percent_encode};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Engine {
    Google,
    Duckduckgo,
    Bing,
    Ecosia,
    Startpage,
    Kagi,
    Brave,
    Qwant,
    Custom,
}

/// Everything but A–Z a–z 0–9 - . _ ~ is escaped.
const UNRESERVED: &AsciiSet = &NON_ALPHANUMERIC
    .remove(b'-')
    .remove(b'.')
    .remove(b'_')
    .remove(b'~');
const MARK: &str = "SEARCHWORDSGOHERE";

impl Default for Engine {
    fn default() -> Self {
        Engine::STANDARD
    }
}

impl Engine {
    pub const STANDARD: Engine = Engine::Google;
    pub const ALL: [Engine; 9] = [
        Engine::Google,
        Engine::Duckduckgo,
        Engine::Bing,
        Engine::Ecosia,
        Engine::Startpage,
        Engine::Kagi,
        Engine::Brave,
        Engine::Qwant,
        Engine::Custom,
    ];

    pub fn raw(self) -> &'static str {
        match self {
            Engine::Google => "google",
            Engine::Duckduckgo => "duckduckgo",
            Engine::Bing => "bing",
            Engine::Ecosia => "ecosia",
            Engine::Startpage => "startpage",
            Engine::Kagi => "kagi",
            Engine::Brave => "brave",
            Engine::Qwant => "qwant",
            Engine::Custom => "custom",
        }
    }
    pub fn from_raw(s: &str) -> Option<Engine> {
        Engine::ALL.into_iter().find(|e| e.raw() == s)
    }

    pub fn title(self) -> &'static str {
        match self {
            Engine::Google => "Google",
            Engine::Duckduckgo => "DuckDuckGo",
            Engine::Bing => "Bing",
            Engine::Ecosia => "Ecosia",
            Engine::Startpage => "Startpage",
            Engine::Kagi => "Kagi",
            Engine::Brave => "Brave Search",
            Engine::Qwant => "Qwant",
            Engine::Custom => "Custom",
        }
    }

    pub fn template(self, custom: &str) -> String {
        match self {
            Engine::Google => "https://www.google.com/search?q=%s".into(),
            Engine::Duckduckgo => "https://duckduckgo.com/?q=%s".into(),
            Engine::Bing => "https://www.bing.com/search?q=%s".into(),
            Engine::Ecosia => "https://www.ecosia.org/search?q=%s".into(),
            Engine::Startpage => "https://www.startpage.com/sp/search?query=%s".into(),
            Engine::Kagi => "https://kagi.com/search?q=%s".into(),
            Engine::Brave => "https://search.brave.com/search?q=%s".into(),
            Engine::Qwant => "https://www.qwant.com/?q=%s".into(),
            Engine::Custom => {
                let w = written(custom);
                if accepts(&w) {
                    w
                } else {
                    Engine::STANDARD.template("")
                }
            }
        }
    }

    pub fn name(self, custom: &str) -> String {
        if self != Engine::Custom {
            return self.title().into();
        }
        bare_host(&written(custom)).unwrap_or_else(|| Engine::STANDARD.title().into())
    }
}

/// A custom engine's address as people bring it: with {searchTerms}, or
/// without its https://.
pub fn written(template: &str) -> String {
    let mut text = template.trim().replace("{searchTerms}", "%s");
    if !text.is_empty() && !text.contains("://") {
        text = format!("https://{text}");
    }
    text
}

pub fn accepts(template: &str) -> bool {
    host(template).is_some()
}

/// A template's host, with any leading "www." dropped.
pub fn bare_host(template: &str) -> Option<String> {
    let h = host(template)?;
    Some(h.strip_prefix("www.").map(String::from).unwrap_or(h))
}

pub fn url(text: &str, template: &str) -> Option<String> {
    let words = text.trim();
    if words.is_empty() {
        return None;
    }
    let escaped = utf8_percent_encode(words, UNRESERVED).to_string();
    let base = template.replace("%s", MARK);
    url::Url::parse(&base).ok()?;
    let out = base.replace(MARK, &escaped);
    url::Url::parse(&out).ok().map(|_| out)
}

fn host(template: &str) -> Option<String> {
    let t = template.trim();
    if !t.contains("%s") {
        return None;
    }
    let a = url::Url::parse(&t.replace("%s", "a")).ok()?;
    let b = url::Url::parse(&t.replace("%s", "b")).ok()?;
    if !matches!(a.scheme(), "http" | "https") {
        return None;
    }
    let h = a.host_str()?;
    if h.is_empty() || Some(h) != b.host_str() {
        return None;
    }
    Some(h.to_lowercase())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn searches_are_escaped() {
        assert_eq!(
            url("cats & dogs", &Engine::Google.template("")).as_deref(),
            Some("https://www.google.com/search?q=cats%20%26%20dogs")
        );
        assert!(url("  ", &Engine::Google.template("")).is_none());
    }

    #[test]
    fn custom_engines_as_people_bring_them() {
        assert_eq!(
            written("search.example.com/?q={searchTerms}"),
            "https://search.example.com/?q=%s"
        );
        assert_eq!(Engine::Custom.name("www.example.com/?q=%s"), "example.com");
        assert_eq!(
            Engine::Custom.template("nonsense"),
            Engine::Google.template("")
        );
        assert!(!accepts("https://%s.example.com/"));
        assert!(!accepts("ftp://example.com/?q=%s"));
    }
}
