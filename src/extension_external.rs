//! Port of ExtensionExternal.swift: websites messaging an extension that
//! lists them (#496).
//!
//! A manifest can list websites under `externally_connectable`, and those
//! pages can message the extension. claude.ai sends Claude in Chrome its
//! sign-in this way, via chrome.runtime.sendMessage(extensionId, …). WebKit
//! already handles the messaging: it adds `browser.runtime` to the page's
//! main world and delivers a listed page's messages to
//! runtime.onMessageExternal, with the page's origin and URL as the sender
//! (unlisted pages get an empty reply). It just doesn't expose it as
//! `chrome`, which is what pages written for Chrome call.
//!
//! WebKit adds `browser` to every page once any extension is loaded, so we
//! can't simply alias it: `chrome` on every site would make every site think
//! this is Chrome. Only pages a loaded extension lists (matched with Chrome's
//! pattern rules) get `chrome.runtime`, with the same two calls and Chrome's
//! callbacks as well as promises, and only if the page has no `chrome` of
//! its own. The list is re-read on every page load.
//!
//! Messages to an extension that is missing, or doesn't list the page, fail
//! like Chrome ("Receiving end does not exist") instead of going to WebKit,
//! which replies with nothing. claude.ai's sign-in tries Anthropic's own
//! Claude in Chrome build first and treats any reply except an error as
//! success, so an empty reply meant it never tried the real one and spun
//! forever.
//!
//! Linux: the engine (`platform::web_extension`) provides the page world's
//! `browser.runtime`. Until it does, the script finds nothing and leaves the
//! page alone, as upstream does on a WebKit without it.

use std::collections::{BTreeMap, BTreeSet};

const SCRIPT: &str = include_str!("../assets/js/ExtensionExternal.script.js");

/// `externally_connectable` patterns of every loaded extension, keyed by
/// extension ID, keeping only the patterns Chrome accepts.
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

/// Chrome rejects all-sites patterns (`*://*/*`) and wildcards over a whole
/// TLD (`*.com`). Here a wildcard needs a domain containing a dot, which
/// errs on the strict side where Chrome checks the public suffix list.
/// Google sites are excluded too: their sign-in and reCAPTCHA block
/// browsers that show a partial `chrome` with a non-Chrome name, which is
/// why Search keeps its names out of pages. Nothing that needs this is
/// hosted there.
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

/// Script to inject into the page's main world before its own scripts.
/// None when no loaded extension lists anything.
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
