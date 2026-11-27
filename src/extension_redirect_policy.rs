//! Port of ExtensionRedirectPolicy.swift: a website may return only to an
//! extension page its manifest exposes. Unsupported declarations are refused,
//! never made more permissive.

use serde_json::Value;

/// A declarativeNetRequest redirect to an extension's own file arrives
/// with its `?` and `#` escaped into the path: WebKit sets the rule's
/// extensionPath as a path, where Chrome reads "/blocked.html#site" as a
/// file and a fragment. The first escaped one is put back as Chrome
/// reads it, so the page gets its query and fragment and the file is
/// the one the extension ships. Anything else is left as it is.
pub fn rule_target(target: &url::Url) -> url::Url {
    if target.query().is_some() || target.fragment().is_some() {
        return target.clone();
    }
    let path = target.path().to_string();
    let lower = path.to_lowercase();
    let query = lower.find("%3f");
    let fragment = lower.find("%23");
    let first = match (query, fragment) {
        (Some(q), Some(f)) => q.min(f),
        (Some(q), None) => q,
        (None, Some(f)) => f,
        (None, None) => return target.clone(),
    };
    let rest = &path[first + 3..];
    let mut out = target.clone();
    out.set_path(&path[..first]);
    if Some(first) == query {
        if let Some(hash) = rest.to_lowercase().find("%23") {
            out.set_query(Some(&rest[..hash]));
            out.set_fragment(Some(&rest[hash + 3..]));
        } else {
            out.set_query(Some(rest));
        }
    } else {
        out.set_fragment(Some(rest));
    }
    out
}

fn has_control(s: &str) -> bool {
    s.chars().any(|c| c.is_control())
}

/// `from_rule`: an extension's own declarativeNetRequest rule sent the
/// tab there, not the site, and Chrome's rule then applies to plain
/// http sites too: the file has to be exposed to the site, by scheme.
pub fn allows(
    target: &url::Url,
    source_origin: &url::Url,
    manifest: &Value,
    from_rule: bool,
) -> bool {
    let source_scheme = source_origin.scheme().to_lowercase();
    if target.scheme().to_lowercase() != "chrome-extension"
        || target.host_str().is_none_or(|h| h.is_empty())
        || !target.username().is_empty()
        || target.password().is_some()
        || target.port().is_some()
        || !(source_scheme == "https" || (from_rule && source_scheme == "http"))
        || source_origin.host_str().is_none_or(|h| h.is_empty())
        || !source_origin.username().is_empty()
        || source_origin.password().is_some()
    {
        return false;
    }

    // Fail closed on encodings with inconsistent path interpretations.
    let encoded = target.path();
    let lower = encoded.to_lowercase();
    if !encoded.starts_with('/') || lower.contains("%2f") || lower.contains("%5c") {
        return false;
    }
    let Ok(decoded) = percent_encoding::percent_decode_str(encoded).decode_utf8() else {
        return false;
    };
    if decoded.contains('\\') || decoded.contains('%') || has_control(&decoded) {
        return false;
    }
    let path = &decoded[1..];
    if path.is_empty()
        || path
            .split('/')
            .any(|p| p == "." || p == ".." || p.is_empty())
    {
        return false;
    }

    let version = manifest.get("manifest_version").and_then(Value::as_i64);
    // MV2 lists resources, without MV3's per-origin declarations.
    if version == Some(2) {
        if let Some(resources) = manifest
            .get("web_accessible_resources")
            .and_then(Value::as_array)
        {
            if resources.iter().all(Value::is_string) {
                return resources
                    .iter()
                    .filter_map(Value::as_str)
                    .any(|r| resource(path, r));
            }
        }
    }

    let (Some(3), Some(rules)) = (
        version,
        manifest
            .get("web_accessible_resources")
            .and_then(Value::as_array),
    ) else {
        return false;
    };
    if !rules.iter().all(Value::is_object) {
        return false;
    }
    rules.iter().any(|rule| {
        // Dynamic extension origins need separate handling; refuse them
        // here, but for the extension's own rule's redirect. A dynamic
        // URL keeps a site from probing for the file; a rule's redirect
        // is the extension's doing (the runtime marks it, a page can't), the
        // site's page is gone, and Chrome shows the file: uBlock Origin
        // Lite's strictblock.html, its warning for a known-bad site,
        // left the tab blank instead (#709).
        if let Some(dynamic) = rule.get("use_dynamic_url") {
            match dynamic.as_bool() {
                Some(enabled) if !enabled || from_rule => {}
                _ => return false,
            }
        }
        let Some(resources) = strings(rule.get("resources")) else {
            return false;
        };
        let Some(origins) = strings(rule.get("matches")) else {
            return false;
        };
        if !resources.iter().any(|r| resource(path, r)) {
            return false;
        }
        origins.iter().any(|o| origin(source_origin, o))
    })
}

fn strings(v: Option<&Value>) -> Option<Vec<&str>> {
    let a = v?.as_array()?;
    a.iter().map(Value::as_str).collect()
}

fn resource(path: &str, pattern: &str) -> bool {
    // Only the '*' wildcard. Other regex metacharacters stay literal.
    if pattern.is_empty() || pattern.contains('\\') || pattern.contains('%') || has_control(pattern)
    {
        return false;
    }
    let clean = pattern.strip_prefix('/').unwrap_or(pattern);
    if clean
        .split('/')
        .any(|p| p == "." || p == ".." || p.is_empty())
    {
        return false;
    }
    wildcard(path, clean)
}

/// `\A` + pieces joined by `.*` + `\z`.
pub fn wildcard(text: &str, pattern: &str) -> bool {
    let pieces: Vec<&str> = pattern.split('*').collect();
    if pieces.len() == 1 {
        return text == pattern;
    }
    let (first, last) = (pieces[0], pieces[pieces.len() - 1]);
    if !text.starts_with(first) || text.len() < first.len() + last.len() || !text.ends_with(last) {
        return false;
    }
    let mut rest = &text[first.len()..text.len() - last.len()];
    for piece in &pieces[1..pieces.len() - 1] {
        match rest.find(piece) {
            Some(at) => rest = &rest[at + piece.len()..],
            None => return false,
        }
    }
    true
}

fn origin(source: &url::Url, pattern: &str) -> bool {
    // HTTPS callers, and http ones only for a rule's redirect (see
    // allows()). MV3 origin patterns have a /* path. Unsupported
    // syntax is deliberately rejected.
    if pattern == "<all_urls>" {
        return true;
    }
    let (Some(separator), Some(host)) = (pattern.find("://"), source.host_str()) else {
        return false;
    };
    let host = host.to_lowercase();
    let scheme = pattern[..separator].to_lowercase();
    if scheme != source.scheme().to_lowercase() && scheme != "*" {
        return false;
    }
    let remainder = &pattern[separator + 3..];
    let Some(slash) = remainder.find('/') else {
        return false;
    };
    if &remainder[slash..] != "/*" {
        return false;
    }
    let allowed = remainder[..slash].to_lowercase();
    if allowed.is_empty()
        || allowed.contains(':')
        || allowed.contains('@')
        || allowed.contains('%')
        || allowed.contains('\\')
    {
        return false;
    }
    if allowed == "*" {
        return true;
    }
    if let Some(suffix) = allowed.strip_prefix("*.") {
        if suffix.is_empty() || suffix.contains('*') {
            return false;
        }
        return host == suffix || host.ends_with(&format!(".{suffix}"));
    }
    !allowed.contains('*') && host == allowed
}

#[cfg(test)]
mod tests {
    //! ExtensionRuleRedirectTests.swift: a declarativeNetRequest redirect to an
    //! extension's own page (Norma's block page): the target the runtime hands
    //! over, and who may go there.
    use super::*;
    use serde_json::json;

    const BASE: &str = "chrome-extension://offmcbeojiklcpoccgcjapoofafkhjje";
    fn u(s: &str) -> url::Url {
        url::Url::parse(s).unwrap()
    }
    fn manifest() -> Value {
        json!({"manifest_version": 3, "web_accessible_resources": [{"resources": ["blocked.html"], "matches": ["<all_urls>"]}]})
    }

    #[test]
    fn escaped_fragment_and_query_come_back_as_chrome_reads_them() {
        let target = |p: &str| rule_target(&u(&format!("{BASE}{p}"))).to_string();
        assert_eq!(
            target("/blocked.html%23instagram.com"),
            format!("{BASE}/blocked.html#instagram.com")
        );
        assert_eq!(
            target("/blocked.html%3Fsite=x%23top"),
            format!("{BASE}/blocked.html?site=x#top")
        );
        assert_eq!(
            target("/blocked.html%23a%3Fb"),
            format!("{BASE}/blocked.html#a%3Fb")
        );
        assert_eq!(target("/blocked.html"), format!("{BASE}/blocked.html"));
        // Already a query or fragment: left alone.
        assert_eq!(
            target("/blocked.html?x=%23"),
            format!("{BASE}/blocked.html?x=%23")
        );
    }

    #[test]
    fn rule_redirect_reaches_only_exposed_files() {
        let blocked = rule_target(&u(&format!("{BASE}/blocked.html%23instagram.com")));
        let https = u("https://www.instagram.com/");
        let http = u("http://example.com/");
        assert!(allows(&blocked, &https, &manifest(), true));
        assert!(allows(&blocked, &http, &manifest(), true));
        // A site's own return to an extension page stays HTTPS only.
        assert!(!allows(&blocked, &http, &manifest(), false));
        // A file the extension doesn't expose, or a way out of its folder.
        // ("/../blocked.html" is upstream's third: a WHATWG parser, WebKit's
        // and the url crate's alike, has already made it "/blocked.html".)
        for path in ["/options.html", "/blocked.html%2F..%2Fsecret.html"] {
            let other = rule_target(&u(&format!("{BASE}{path}")));
            assert!(!allows(&other, &https, &manifest(), true), "{path}");
        }
        // Exposed to https sites only: not to an http one, even by a rule.
        let https_only = json!({"manifest_version": 3, "web_accessible_resources": [{"resources": ["blocked.html"], "matches": ["https://*/*"]}]});
        assert!(allows(&blocked, &https, &https_only, true));
        assert!(!allows(&blocked, &http, &https_only, true));
    }

    /// The scheme of a web_accessible_resources origin is matched as
    /// written: an http pattern never lets an https site's own return in,
    /// and "*" covers both for a rule's redirect.
    #[test]
    fn origin_schemes_match_as_written() {
        let blocked = u(&format!("{BASE}/blocked.html"));
        let https = u("https://example.com/");
        let http = u("http://example.com/");
        let exposed = |m: &str| json!({"manifest_version": 3, "web_accessible_resources": [{"resources": ["blocked.html"], "matches": [m]}]});
        assert!(!allows(
            &blocked,
            &https,
            &exposed("http://example.com/*"),
            false
        ));
        assert!(!allows(
            &blocked,
            &https,
            &exposed("http://example.com/*"),
            true
        ));
        assert!(allows(
            &blocked,
            &http,
            &exposed("http://example.com/*"),
            true
        ));
        assert!(allows(&blocked, &http, &exposed("*://example.com/*"), true));
        assert!(!allows(
            &blocked,
            &http,
            &exposed("*://example.com/*"),
            false
        ));
        // Never a file: or other scheme as the site.
        for odd in ["file:///etc/", "data:text/html,x", "javascript:x"] {
            assert!(
                !allows(&blocked, &u(odd), &exposed("<all_urls>"), true),
                "{odd}"
            );
        }
        // Only an extension page is a target.
        for odd in [
            "javascript:alert(1)",
            "data:text/html,x",
            "file:///etc/hosts",
            "https://example.com/blocked.html",
        ] {
            assert!(
                !allows(&u(odd), &https, &exposed("<all_urls>"), true),
                "{odd}"
            );
        }
    }

    /// A file exposed with a dynamic URL (uBlock Origin Lite's
    /// strictblock.html): a site's own return never reaches it, the
    /// extension's own rule does, as in Chrome (#709).
    #[test]
    fn dynamic_url_files_only_by_a_rule() {
        let page = u(&format!("{BASE}/strictblock.html"));
        let https = u("https://example.com/");
        let dynamic = json!({"manifest_version": 3, "web_accessible_resources": [{"resources": ["/strictblock.html"], "matches": ["<all_urls>"], "use_dynamic_url": true}]});
        assert!(!allows(&page, &https, &dynamic, false));
        assert!(allows(&page, &https, &dynamic, true));
        // Still only the file it names, and never an odd value.
        assert!(!allows(
            &u(&format!("{BASE}/options.html")),
            &https,
            &dynamic,
            true
        ));
        let odd = json!({"manifest_version": 3, "web_accessible_resources": [{"resources": ["/strictblock.html"], "matches": ["<all_urls>"], "use_dynamic_url": "yes"}]});
        assert!(!allows(&page, &https, &odd, true));
    }
}
