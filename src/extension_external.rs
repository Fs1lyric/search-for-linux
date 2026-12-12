//! Port of ExtensionExternal.swift: a website talking to an extension that
//! lists it (#496).
//!
//! An extension's manifest can name websites under `externally_connectable`,
//! and those pages may send it messages: claude.ai hands Claude in Chrome its
//! sign-in that way, with chrome.runtime.sendMessage(extensionId, …). WebKit
//! already does the work: it puts a `browser.runtime` in the page's own world,
//! and what a listed page sends reaches the extension's
//! runtime.onMessageExternal with the page's origin and address as the sender
//! (a page that isn't listed is answered with nothing). What it doesn't do is
//! name it `chrome`, the name every page written for Chrome calls.
//!
//! WebKit gives every page that `browser` once any extension is loaded, so the
//! name can't simply follow it: a `chrome` on every site would tell them all
//! this is Chrome. Only a page some loaded extension lists, by the same rules
//! as Chrome's match patterns, gets `chrome.runtime` — the same two calls,
//! with Chrome's callbacks as well as promises — and only if it has no
//! `chrome` of its own. The list is read again for every page that loads.
//!
//! A message for an extension that isn't there, or doesn't list the page,
//! fails as in Chrome ("Receiving end does not exist") instead of going to
//! WebKit, which answers it with nothing. claude.ai's sign-in tries Anthropic's
//! own build of Claude in Chrome first and takes any answer but a refusal for
//! done: given nothing, it never asked the real one and spun for good.
//!
//! Linux: the page world's `browser.runtime` is the engine's to give
//! (`platform::web_extension`); until it does, the script finds none and
//! leaves the page alone, as upstream's does on a WebKit without it.

use std::collections::{BTreeMap, BTreeSet};

const SCRIPT: &str = include_str!("../assets/js/ExtensionExternal.script.js");

/// The `externally_connectable` patterns of every extension loaded now,
/// those Chrome would take and no others, by the extension's id.
pub fn listings() -> BTreeMap<String, Vec<String>> {
    let mut found = BTreeMap::new();
    for context in crate::platform::web_extension::controller::shared().loaded() {
        let patterns: BTreeSet<String> = context
            .web_extension
            .manifest
            .get("externally_connectable")
            .and_then(|l| l.get("matches"))
            .and_then(|m| m.as_array())
            .map(|m| {
                m.iter()
                    .filter_map(|p| p.as_str())
                    .filter(|p| allowed(p))
                    .map(String::from)
                    .collect()
            })
            .unwrap_or_default();
        if !patterns.is_empty() {
            found.insert(
                context.unique_identifier.clone(),
                patterns.into_iter().collect(),
            );
        }
    }
    found
}

/// Chrome refuses a pattern for every site (`*://*/*`) and a wildcard
/// over a whole top-level domain (`*.com`): a wildcard needs a domain
/// with a dot in it, which fails closed where Chrome reads the public
/// suffix list. Google's sites are left out too: a page there with a
/// partial `chrome` and a non-Chrome name is what its sign-in and
/// reCAPTCHA look for to turn a browser away, the reason Search keeps its
/// own names out of pages (and nothing that needs this lives there).
pub fn allowed(pattern: &str) -> bool {
    let Some(start) = pattern.find("://") else {
        return false;
    };
    let scheme = &pattern[..start];
    if !["*", "http", "https"].contains(&scheme) {
        return false;
    }
    let rest = &pattern[start + 3..];
    let raw_host: String = rest.chars().take_while(|c| *c != '/').collect();
    if !rest[raw_host.len()..].starts_with('/') {
        return false;
    }
    let mut host = raw_host.to_lowercase();
    if let Some(colon) = host.rfind(':') {
        if !host.ends_with(']') {
            host.truncate(colon);
        }
    }
    if host == "*" || host.is_empty() {
        return false;
    }
    if let Some(base) = host.strip_prefix("*.") {
        if !base.contains('.') || base.contains('*') {
            return false;
        }
    } else if host.contains('*') {
        return false;
    }
    let labels: Vec<&str> = host.split('.').collect();
    !labels[..labels.len() - 1].contains(&"google")
}

/// For the page about to load, in its own world before any of its
/// scripts; None with nothing listed anywhere.
pub fn script() -> Option<String> {
    script_for(&listings())
}

pub fn script_for(found: &BTreeMap<String, Vec<String>>) -> Option<String> {
    if found.is_empty() {
        return None;
    }
    let list = serde_json::to_string(found).ok()?;
    Some(SCRIPT.replace("__LIST__", &list))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn chrome_refuses_every_site_and_whole_top_level_domains() {
        for ok in [
            "https://claude.ai/*",
            "*://*.example.com/*",
            "http://localhost:3000/*",
            "https://[::1]/*",
        ] {
            assert!(allowed(ok), "{ok}");
        }
        for bad in [
            "*://*/*",
            "https://*.com/*",
            "https://a*.example.com/*",
            "ftp://example.com/*",
            "https://example.com",
            "<all_urls>",
            "https://accounts.google.com/*",
            "https://*.google.co.uk/*",
        ] {
            assert!(!allowed(bad), "{bad}");
        }
    }

    #[test]
    fn nothing_listed_puts_nothing_in_pages() {
        assert_eq!(script_for(&BTreeMap::new()), None);
        let mut found = BTreeMap::new();
        found.insert("abc".to_string(), vec!["https://claude.ai/*".to_string()]);
        let script = script_for(&found).unwrap();
        assert!(
            script
                .trim_end()
                .ends_with(r#"})({"abc":["https://claude.ai/*"]});"#),
            "{script}"
        );
        assert!(script.starts_with("(function (listings) {"));
    }
}
