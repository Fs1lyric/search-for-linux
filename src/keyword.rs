//! Port of Keyword.swift.
//!
//! A shortcut typed before the words: "yt cats" goes straight to YouTube's
//! search, whatever the default engine is.

use crate::engine;
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Keyword {
    pub id: String,
    pub keyword: String,
    pub template: String,
}

const MARK: &str = "SEARCHWORDSGOHERE";

impl Keyword {
    pub fn new(keyword: &str, template: &str) -> Keyword {
        Keyword {
            id: crate::ids::uuid(),
            keyword: keyword.into(),
            template: template.into(),
        }
    }

    pub fn name(&self) -> String {
        engine::bare_host(&self.template).unwrap_or_else(|| self.template.clone())
    }

    fn matches(&self, typed: &str) -> Option<String> {
        let word = self.keyword.trim();
        let space = typed.find(' ')?;
        if word.is_empty() || typed[..space].to_lowercase() != word.to_lowercase() {
            return None;
        }
        let rest = typed[space + 1..].trim();
        (!rest.is_empty()).then(|| rest.to_string())
    }

    /// The first keyword in the list that `typed` names, and the words to search it with.
    pub fn find<'a>(typed: &str, keywords: &'a [Keyword]) -> Option<(&'a Keyword, String)> {
        keywords
            .iter()
            .filter(|k| accepts(&k.template))
            .find_map(|k| k.matches(typed).map(|rest| (k, rest)))
    }
}

/// http or https, one site whatever is searched for, and a single %s in the
/// path, query or fragment.
pub fn accepts(template: &str) -> bool {
    let t = template.trim();
    if !engine::accepts(t) || t.matches("%s").count() != 1 {
        return false;
    }
    let Ok(u) = url::Url::parse(&t.replace("%s", MARK)) else {
        return false;
    };
    u.path().contains(MARK)
        || u.query().is_some_and(|q| q.contains(MARK))
        || u.fragment().is_some_and(|f| f.contains(MARK))
}

/// Why `word` and `template` can't be saved alongside `keywords` yet.
pub fn problem(word: &str, template: &str, keywords: &[Keyword]) -> Option<String> {
    let word = word.trim();
    if word.is_empty() {
        return Some("A word to type first, like yt".into());
    }
    if word.chars().any(char::is_whitespace) {
        return Some("One word, with no spaces in it".into());
    }
    if let Some(taken) = keywords
        .iter()
        .find(|k| k.keyword.to_lowercase() == word.to_lowercase())
    {
        return Some(format!(
            "{} already goes to {}",
            taken.keyword,
            taken.name()
        ));
    }
    if !accepts(template) {
        return Some("An http or https address with %s once, where the words go".into());
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keyword_sends_the_rest() {
        let ks = vec![Keyword::new(
            "yt",
            "https://www.youtube.com/results?search_query=%s",
        )];
        let (k, rest) = Keyword::find("YT cute cats", &ks).unwrap();
        assert_eq!(k.keyword, "yt");
        assert_eq!(rest, "cute cats");
        assert!(Keyword::find("yt", &ks).is_none());
        assert!(Keyword::find("yt   ", &ks).is_none());
        assert!(Keyword::find("ytx cats", &ks).is_none());
    }

    #[test]
    fn only_safe_templates() {
        assert!(accepts("https://example.com/search?q=%s"));
        assert!(!accepts("https://%s.example.com/"));
        assert!(!accepts("https://example.com/%s/%s"));
        let ks = vec![Keyword::new(
            "yt",
            "https://www.youtube.com/results?search_query=%s",
        )];
        assert_eq!(
            problem("YT", "https://x.com/?q=%s", &ks).unwrap(),
            "yt already goes to youtube.com"
        );
        assert!(problem("w", "https://en.wikipedia.org/w/index.php?search=%s", &ks).is_none());
    }
}
