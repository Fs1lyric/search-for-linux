//! Port of ExtensionShims.swift: the Chrome APIs the engine lacks, filled in
//! by a script every extension page, worker and content script carries. The
//! script itself is copied verbatim (assets/js/ExtensionShims.script.js).
//!
//! Upstream puts the shim into a package by rewriting it: the worker's own
//! file, and the manifest's content_scripts entries. Here the engine
//! (platform::web_extension) builds both itself — it writes the background
//! page and assembles each content script — so it puts the shim in directly,
//! and `prepare` only does what is left: the pages' policy held to Chrome's
//! minimum, the rules the engine would misread taken out, a page's module
//! scripts chained, a worker that is a link made a copy.

use serde_json::Value;
use sha2::{Digest, Sha256};
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

pub const FILE: &str = "search-shim.js";
/// What content scripts carry instead: the shim up to the point where a
/// content script's run of it returns, so the same code with nothing
/// after it. A frame parses whatever its content scripts carry, every
/// time it loads, once for each entry that names it; the whole shim is
/// 230 KB, almost all of it for the worker and the extension's pages,
/// and a content script never runs a line of that part (see content_shim).
pub const CONTENT_FILE: &str = "search-shim-content.js";
pub const CONTENT_END: &str = "/* Search: a content script's shim ends here */";
/// Search's passkey patch, put first in every script an extension runs in
/// a page's own world (see Passkeys.swift, and `first` in the script).
pub const PASSKEYS: &str = "search-passkeys.js";
/// The first line of a worker that already carries the shim.
pub const MARKER: &str = "/* Search: Chrome APIs WebKit lacks, filled in (ExtensionShims.swift) */";
pub const ENDER: &str = "/* Search: end of shim */";

/// Written beside a prepared extension: which shim it carries. The same
/// one needs nothing redone, which matters at launch — preparing reads
/// every script and page an extension ships.
pub const STAMP: &str = ".search-shim";
/// Raised when `prepare` changes what it does to a package, so that
/// extensions prepared before are prepared again.
const PREPARATION: &str = "10";

/// The script, as upstream wrote it.
pub fn script() -> &'static str {
    static FILLED: std::sync::OnceLock<String> = std::sync::OnceLock::new();
    FILLED.get_or_init(|| {
        include_str!("../assets/js/ExtensionShims.script.js")
            .replace("{{storageGuard}}", STORAGE_GUARD)
            .replace("{{guardFile}}", GUARD_FILE)
            .replace("{{guardMark}}", GUARD_MARK)
            // Panels for Developer Tools Full, which the port never took
            // (DROPPED.md, ExtensionDevtools).
            .replace("{{ExtensionDevtools.shim}}", "")
    })
}

/// Written after the passkey patch upstream, before every script an
/// extension runs in a page's own world: WebKit has no
/// requestIdleCallback (bug 287681), Chrome gives every page one, and the
/// isolated worlds' fallback in the shim never reaches this world. Video
/// Speed Controller's page script hands each DOM change to it (#2442).
pub const PAGE_IDLE: &str = include_str!("../assets/js/ExtensionShims.pageIdle.js");
/// A define on localStorage that would crash the page's process, mended
/// (Fabric's clipper reloaded every page in a loop): in content scripts
/// through the shim, and before a file executeScript runs in an isolated
/// world through the guard file.
pub const STORAGE_GUARD: &str = include_str!("../assets/js/ExtensionShims.storageGuard.js");
/// Put before a file an extension injects with scripting.executeScript
/// in its isolated world, where no shim runs: only the storage guard.
pub const GUARD_FILE: &str = "search-guard.js";
/// What the guard file leaves as its result, by which its entries are
/// told from the extension's own in what executeScript answers.
pub const GUARD_MARK: &str = "__search-guard__";

pub fn version() -> String {
    let hash = Sha256::digest(format!("{}{PAGE_IDLE}{PREPARATION}", script()).as_bytes());
    let letters: String = hash[..8].iter().map(|b| format!("{b:02x}")).collect();
    if crate::store::testing() {
        format!("{letters}-test")
    } else {
        letters
    }
}

/// Chrome's least for a Manifest V3 extension's own pages, whatever its
/// manifest asks: scripts only from the package, WebAssembly allowed.
pub const MINIMUM_PAGES_POLICY: &str = "script-src 'self' 'wasm-unsafe-eval'; object-src 'self'";

/// A Manifest V3 manifest with its pages' policy held to that minimum,
/// as Chrome holds it. A manifest's policy that names no script-src
/// restricts no script. A policy already within the minimum is left alone;
/// any other gets the minimum beside it, as a second policy a page has to
/// satisfy as well, as Chrome adds its own.
pub fn holding_pages_policy(manifest: &Value) -> Value {
    if manifest.get("manifest_version").and_then(Value::as_i64) != Some(3) {
        return manifest.clone();
    }
    let held = |policy: &str| -> String {
        if policy.ends_with(&format!(", {MINIMUM_PAGES_POLICY}")) || within_minimum(policy) {
            return policy.to_string();
        }
        let given = policy.trim();
        if given.is_empty() {
            MINIMUM_PAGES_POLICY.to_string()
        } else {
            format!("{given}, {MINIMUM_PAGES_POLICY}")
        }
    };
    let mut manifest = manifest.clone();
    match manifest.get("content_security_policy").cloned() {
        Some(Value::String(policy)) => {
            manifest["content_security_policy"] = Value::String(held(&policy));
        }
        Some(Value::Object(mut policies)) => {
            if let Some(Value::String(policy)) = policies.get("extension_pages").cloned() {
                policies.insert("extension_pages".into(), Value::String(held(&policy)));
                manifest["content_security_policy"] = Value::Object(policies);
            }
        }
        _ => {}
    }
    manifest
}

/// One policy, with a script-src, whose script directives allow only
/// what Chrome's minimum does, or a local server, as Chrome lets a
/// package in development.
pub fn within_minimum(policy: &str) -> bool {
    if policy.contains(',') {
        return false;
    }
    let scripts = [
        "script-src",
        "script-src-elem",
        "script-src-attr",
        "worker-src",
        "object-src",
    ];
    let allowed = [
        "'self'",
        "'wasm-unsafe-eval'",
        "'none'",
        "'inline-speculation-rules'",
    ];
    let local = |word: &str| -> bool {
        let rest = word
            .strip_prefix("https://")
            .or_else(|| word.strip_prefix("http://"))
            .unwrap_or("");
        let rest = rest.trim_end_matches('/');
        let (host, port) = match rest.split_once(':') {
            Some((h, p)) => (h, Some(p)),
            None => (rest, None),
        };
        (host == "localhost" || host == "127.0.0.1")
            && port.is_none_or(|p| {
                p == "*" || (!p.is_empty() && p.bytes().all(|b| b.is_ascii_digit()))
            })
    };
    let directives: Vec<Vec<String>> = policy
        .split(';')
        .map(|d| d.split_whitespace().map(str::to_lowercase).collect())
        .collect();
    if !directives
        .iter()
        .any(|w| w.first().map(String::as_str) == Some("script-src"))
    {
        return false;
    }
    directives.iter().all(|words| {
        let Some(name) = words.first() else {
            return true;
        };
        if !scripts.contains(&name.as_str()) {
            return true;
        }
        words[1..]
            .iter()
            .all(|w| allowed.contains(&w.as_str()) || local(w))
    })
}

// MARK: - request rules the engine would misread

/// A redirect or header rule with a pattern (`regexFilter`) beside a
/// list of sites (`requestDomains`). WebKit drops the list from such a
/// rule and carries it out on every address the pattern matches. Since
/// Search grants "declarativeNetRequestWithHostAccess" with
/// "declarativeNetRequest" (Norma's block page), such redirects were
/// carried out, and uBlock Origin Lite's strict blocking — `^https?://.*`
/// beside thousands of named sites, to its warning page — took every
/// page ~30 s after launch, leaving the tab blank (#709). Such a rule
/// is left out: nothing is rewritten into something the extension
/// didn't write, and nothing acts beyond what it named. A block or an
/// allow of that shape is left as it reads, as before. The shim
/// leaves out the same rules added while the extension runs (`misread`).
///
/// Spotify's own names, exactly.
pub const OWN_AUDIO_SITES: [&str; 2] = ["open.spotify.com", "spotify.com"];

/// uBlock Origin Lite's Spotify audio-ad rules: a redirect or block of
/// `media` from Spotify's own pages on an /audio/ path. WebKit's player
/// loads every segment of the song itself as `media` from those same
/// paths, so each went to a second of silence and the player stayed greyed
/// out (#1892). Rules on the ad servers themselves are kept.
pub fn takes_own_audio(rule: &Value) -> bool {
    let kind = rule.get("action").and_then(|a| a.get("type")).and_then(Value::as_str);
    if !matches!(kind, Some("redirect" | "block")) {
        return false;
    }
    let Some(condition) = rule.get("condition") else { return false };
    let only_media = condition
        .get("resourceTypes")
        .and_then(Value::as_array)
        .is_some_and(|t| t.len() == 1 && t[0] == "media");
    let sites = condition.get("initiatorDomains").and_then(Value::as_array);
    let spotify = sites.is_some_and(|s| {
        !s.is_empty() && s.iter().all(|d| d.as_str().is_some_and(|d| OWN_AUDIO_SITES.contains(&d)))
    });
    let pattern = condition
        .get("urlFilter")
        .and_then(Value::as_str)
        .or_else(|| condition.get("regexFilter").and_then(Value::as_str))
        .unwrap_or("");
    only_media && spotify && pattern.contains("/audio/")
}

/// A rule that hangs on a response's headers (`responseHeaders`,
/// `excludedResponseHeaders`), whatever it does: there is no such
/// condition, so the rest would be carried out on every request it
/// matches — uBlock Origin Lite's block of a site's own `.bundle.js`
/// when the server answers with an anti-adblock header took every
/// webpack bundle GitLab serves, and its pages stayed empty.
pub fn misread_by_webkit(rule: &Value) -> bool {
    let Some(condition) = rule.get("condition") else {
        return false;
    };
    if condition.get("responseHeaders").is_some()
        || condition.get("excludedResponseHeaders").is_some()
    {
        return true;
    }
    if takes_own_audio(rule) {
        return true;
    }
    if !condition.get("regexFilter").is_some_and(Value::is_string)
        || condition.get("requestDomains").is_none()
    {
        return false;
    }
    let kind = rule
        .get("action")
        .and_then(|a| a.get("type"))
        .and_then(Value::as_str);
    kind == Some("redirect") || kind == Some("modifyHeaders")
}

/// The rulesets a manifest declares, without the rules the engine would
/// misread. Only ever takes rules out; a ruleset with none is left as
/// it is, so preparing again changes nothing.
pub fn drop_misread_rules(manifest: &Value, folder: &Path) {
    let Some(resources) = manifest
        .get("declarative_net_request")
        .and_then(|d| d.get("rule_resources"))
        .and_then(Value::as_array)
    else {
        return;
    };
    for resource in resources {
        // Only a file with the words in it is read as rules: a blocker
        // ships tens of megabytes of them.
        let Some(name) = resource.get("path").and_then(Value::as_str) else {
            continue;
        };
        let Some(path) = inside(name, folder) else {
            continue;
        };
        let Ok(data) = std::fs::read(&path) else {
            continue;
        };
        let text = String::from_utf8_lossy(&data);
        let worth = text.contains("ResponseHeaders")
            || text.contains("responseHeaders")
            || OWN_AUDIO_SITES.iter().any(|site| text.contains(site))
            || (text.contains("regexFilter") && text.contains("requestDomains"));
        if !worth {
            continue;
        }
        let Ok(Value::Array(rules)) = serde_json::from_slice::<Value>(&data) else {
            continue;
        };
        let kept: Vec<Value> = rules
            .iter()
            .filter(|r| !misread_by_webkit(r))
            .cloned()
            .collect();
        if kept.len() == rules.len() {
            continue;
        }
        if let Ok(written) = serde_json::to_vec(&Value::Array(kept)) {
            let _ = std::fs::write(&path, written);
        }
    }
}

/// A path a package names, resolved and kept inside the folder it came
/// in: `..` in a manifest is not a way out of the package. Nor is a
/// symbolic link, which a folder install keeps as it is: the worker is
/// read through it and written back over it as a regular file, so a
/// link to a file elsewhere would put that file's bytes in the package.
/// A folder on the way that is a link is caught by where it resolves.
pub fn inside(name: &str, folder: &Path) -> Option<PathBuf> {
    let mut path = folder.to_path_buf();
    for part in name.trim_matches('/').split('/') {
        match part {
            "" | "." => {}
            ".." => {
                path.pop();
            }
            p => path.push(p),
        }
    }
    let base = folder.to_string_lossy().trim_end_matches('/').to_string();
    if !path.to_string_lossy().starts_with(&format!("{base}/")) {
        return None;
    }
    if std::fs::symlink_metadata(&path).is_ok_and(|m| m.file_type().is_symlink()) {
        return None;
    }
    let real_folder = std::fs::canonicalize(folder).ok()?;
    let real = std::fs::canonicalize(&path).unwrap_or_else(|_| path.clone());
    if !real
        .to_string_lossy()
        .starts_with(&format!("{}/", real_folder.to_string_lossy()))
    {
        return None;
    }
    Some(path)
}

/// Every .js file in a package, walked as upstream's enumerator does.
fn scripts_in(folder: &Path) -> Vec<PathBuf> {
    let mut out = Vec::new();
    fn walk(dir: &Path, out: &mut Vec<PathBuf>) {
        let Ok(entries) = std::fs::read_dir(dir) else {
            return;
        };
        for e in entries.flatten() {
            let path = e.path();
            match e.file_type() {
                Ok(k) if k.is_dir() => walk(&path, out),
                Ok(k) if k.is_file() => out.push(path),
                _ => {}
            }
        }
    }
    walk(folder, &mut out);
    out.retain(|p| p.extension().is_some_and(|e| e == "js"));
    out.sort();
    out
}

/// `.chrome.tabs.onUpdated` and the like: the API and the event.
fn events_in(text: &str) -> Vec<String> {
    let bytes = text.as_bytes();
    let mut out = Vec::new();
    let mut i = 0usize;
    while let Some(at) = text[i..].find(".on") {
        let start = i + at;
        i = start + 3;
        // `.name.onEvent`: the letters before the dot, and On… after it.
        let before = text[..start].as_bytes();
        let mut head = before.len();
        while head > 0 && before[head - 1].is_ascii_alphabetic() {
            head -= 1;
        }
        if head == 0 || before[head - 1] != b'.' || head == before.len() {
            continue;
        }
        let api = &text[head..start];
        let mut tail = i;
        if tail >= bytes.len() || !bytes[tail].is_ascii_uppercase() {
            continue;
        }
        while tail < bytes.len() && bytes[tail].is_ascii_alphabetic() {
            tail += 1;
        }
        // `\b` at the end: not part of a longer word.
        if tail < bytes.len() && (bytes[tail] == b'_' || bytes[tail].is_ascii_digit()) {
            continue;
        }
        out.push(format!("{api}.{}", &text[start + 1..tail]));
        i = tail;
    }
    out
}

/// The shim as this extension gets it: with the events its code mentions
/// — `chrome.tabs.onUpdated`, `e.runtime.onInstalled` — so its worker
/// can take their listeners late (see the end of the script).
pub fn shim(folder: &Path, worker_generation: u32) -> String {
    let mut found: BTreeSet<String> = BTreeSet::new();
    // Whether its own scripts ask for getBackgroundPage: only then does
    // its worker need `window` to be a name it can read (see the script).
    let mut names_window = false;
    let mut shipped: Vec<String> = Vec::new();
    let base = folder.to_string_lossy().trim_end_matches('/').len();
    for path in scripts_in(folder) {
        let name = path
            .file_name()
            .map(|n| n.to_string_lossy().to_string())
            .unwrap_or_default();
        let text = std::fs::read_to_string(&path);
        // And the scripts it ships, so its worker can be told at once that
        // one isn't there (see importScripts in the script).
        let empty = text.as_deref().unwrap_or("x").trim().is_empty();
        let inner = path.to_string_lossy()[base..].to_string();
        shipped.push(if empty { format!("-{inner}") } else { inner });
        let Ok(mut text) = text else { continue };
        if name == FILE {
            continue;
        }
        // Not the shim's own words, in a worker that already carries it.
        if text.starts_with(MARKER) {
            if let Some(end) = text.find(ENDER) {
                text = text[end + ENDER.len()..].to_string();
            }
        }
        if name != CONTENT_FILE && text.contains("getBackgroundPage") {
            names_window = true;
        }
        found.extend(events_in(&text));
    }
    shipped.sort();
    let list = serde_json::to_string(&found.into_iter().collect::<Vec<_>>())
        .unwrap_or_else(|_| "[]".into());
    let shipped = serde_json::to_string(&shipped).unwrap_or_else(|_| "[]".into());
    script()
        .replace("__SEARCH_EVENTS__", &list)
        .replace("__SEARCH_SCRIPTS__", &shipped)
        .replace("__SEARCH_CHROME__", crate::crx::CHROME_VERSION)
        .replace(
            "__SEARCH_VERBOSE__",
            if crate::store::testing() {
                "true"
            } else {
                "false"
            },
        )
        .replace(
            "__SEARCH_NAMES_WINDOW__",
            if names_window { "yes" } else { "no" },
        )
        .replace(
            "__SEARCH_WORKER_GENERATION__",
            &worker_generation.to_string(),
        )
}

/// The shim as a content script runs it: everything up to the `return`
/// that ends a content script's run, then the function closed. Nothing
/// after that point is declared before it (no function declarations to
/// hoist; the names after it are only ever read after it), so a content
/// script does exactly what it did with the whole file. Without the
/// mark, the whole shim, as before.
///
/// A frame often gets it more than once, from each entry that carries
/// it (uBlock Origin Lite registers two for every frame); every copy
/// after the first returns at its first check. Asked before the
/// function rather than inside it, that check spares those copies
/// compiling the function at all: it is only read, not built.
pub fn content_shim(full: &str) -> String {
    match full.find(CONTENT_END) {
        Some(end) => format!("if (!globalThis.__searchShim) {}}})();\n", &full[..end]),
        None => full.to_string(),
    }
}

/// What the engine serves at /search-shim.js and /search-shim-content.js.
pub fn script_for(folder: &Path, content: bool) -> String {
    let full = shim(folder, 0);
    if content { content_shim(&full) } else { full }
}

/// A worker that is a link to another file of its own package
/// (StopTheMadness ships `background-143.js` → `background.js`) is made
/// a copy of that file, so it can carry the shim. A link that leads out
/// of the package is left as it is, and so left alone.
fn unlink(name: &str, folder: &Path) {
    let mut path = folder.to_path_buf();
    for part in name.trim_matches('/').split('/') {
        match part {
            "" | "." => {}
            ".." => {
                path.pop();
            }
            p => path.push(p),
        }
    }
    let base = folder.to_string_lossy().trim_end_matches('/').to_string();
    if !path.to_string_lossy().starts_with(&format!("{base}/")) {
        return;
    }
    if !std::fs::symlink_metadata(&path).is_ok_and(|m| m.file_type().is_symlink()) {
        return;
    }
    let Ok(root) = std::fs::canonicalize(folder) else {
        return;
    };
    let root = root.to_string_lossy().to_string();
    let Some(parent) = path.parent().and_then(|p| std::fs::canonicalize(p).ok()) else {
        return;
    };
    let parent = parent.to_string_lossy().to_string();
    let Ok(target) = std::fs::canonicalize(&path) else {
        return;
    };
    if !(parent == root || parent.starts_with(&format!("{root}/")))
        || !target.to_string_lossy().starts_with(&format!("{root}/"))
        || !std::fs::metadata(&target).is_ok_and(|m| m.is_file())
    {
        return;
    }
    let Ok(data) = std::fs::read(&target) else {
        return;
    };
    let _ = std::fs::remove_file(&path);
    let _ = std::fs::write(&path, data);
}

/// `fresh`: a package just unpacked or copied in. What only Search writes
/// beside an extension — which permissions it added, which shim it
/// carries — is Search's to say, never the package's: anything by those
/// names that came inside it goes before a word of it is read.
pub fn prepare(
    folder: &Path,
    fresh: bool,
    worker_generation: u32,
) -> Result<(), crate::crx::Refused> {
    if fresh {
        for name in [STAMP, ".search-added"] {
            let _ = std::fs::remove_file(folder.join(name));
        }
    }
    let stamp = folder.join(STAMP);
    let revision = format!("{}-worker-{worker_generation}", version());
    if std::fs::read_to_string(&stamp).ok().as_deref() == Some(revision.as_str()) {
        return Ok(());
    }
    let manifest_path = folder.join("manifest.json");
    let mut manifest: Value = std::fs::read(&manifest_path)
        .ok()
        .and_then(|d| serde_json::from_slice(&d).ok())
        .ok_or(crate::crx::Refused::Unpack)?;
    if !manifest.is_object() {
        return Err(crate::crx::Refused::Unpack);
    }

    // A worker that is a link is made a copy, so the engine reads a file.
    if let Some(script) = manifest
        .get("background")
        .and_then(|b| b.get("service_worker"))
        .and_then(Value::as_str)
    {
        unlink(script, folder);
    }

    // Native messaging is how the shim reaches the browser; user scripts
    // are carried out through registered content scripts, which need
    // scripting. What is added is written down, so the extension is
    // described by what it asked for, not by what Search gave it.
    let asked: Vec<String> = manifest
        .get("permissions")
        .and_then(Value::as_array)
        .map(|a| {
            a.iter()
                .filter_map(Value::as_str)
                .map(String::from)
                .collect()
        })
        .unwrap_or_default();
    let mut added: Vec<String> = std::fs::read(folder.join(".search-added"))
        .ok()
        .and_then(|d| serde_json::from_slice(&d).ok())
        .unwrap_or_default();
    let mut permissions = asked.clone();
    let mut needed = vec!["nativeMessaging".to_string()];
    if asked.iter().any(|p| p == "userScripts") {
        needed.push("scripting".into());
    }
    for name in needed {
        if !asked.contains(&name) {
            permissions.push(name.clone());
            added.push(name);
        }
    }
    manifest["permissions"] = serde_json::to_value(&permissions).unwrap_or(Value::Null);
    added.sort();
    added.dedup();
    if let Ok(data) = serde_json::to_vec(&added) {
        let _ = std::fs::write(folder.join(".search-added"), data);
    }

    let _ = std::fs::write(
        folder.join(GUARD_FILE),
        format!("{STORAGE_GUARD}\"{GUARD_MARK}\";\n"),
    );

    manifest = holding_pages_policy(&manifest);
    drop_misread_rules(&manifest, folder);

    let written = serde_json::to_vec_pretty(&manifest).map_err(|_| crate::crx::Refused::Unpack)?;
    std::fs::write(&manifest_path, written).map_err(|_| crate::crx::Refused::Unpack)?;
    let _ = std::fs::write(&stamp, &revision);
    Ok(())
}

/// The manifest's declarativeNetRequest rules handed to the shim for the
/// extension's own fetches (#2022: Hide My Email signed you out of iCloud):
/// a ruleset's request-header rules and the allow rules beside them, only
/// from a ruleset with at least one, only from a file inside the package.
pub fn static_header_rules(manifest: &Value, folder: &Path) -> serde_json::Map<String, Value> {
    let mut sets = serde_json::Map::new();
    let Some(resources) = manifest
        .get("declarative_net_request")
        .and_then(|d| d.get("rule_resources"))
        .and_then(Value::as_array)
    else {
        return sets;
    };
    for resource in resources {
        let (Some(set), Some(name)) = (
            resource.get("id").and_then(Value::as_str),
            resource.get("path").and_then(Value::as_str),
        ) else {
            continue;
        };
        let Some(file) = inside(name, folder) else { continue };
        let Ok(data) = std::fs::read_to_string(&file) else { continue };
        if !data.contains("requestHeaders") {
            continue;
        }
        let Ok(Value::Array(rules)) = serde_json::from_str::<Value>(&data) else { continue };
        let mut kept = Vec::new();
        let mut headers = false;
        for rule in rules {
            let action = rule.get("action");
            match action.and_then(|a| a.get("type")).and_then(Value::as_str) {
                Some("modifyHeaders") if action.and_then(|a| a.get("requestHeaders")).is_some_and(Value::is_array) => {
                    headers = true;
                    kept.push(rule);
                }
                Some("allow") => kept.push(rule),
                _ => {}
            }
        }
        if headers {
            sets.insert(set.to_string(), Value::Array(kept));
        }
    }
    sets
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    /// ExtensionStaticHeaderRulesTests.swift (#2022).
    #[test]
    fn only_header_and_allow_rules_of_sets_with_header_rules() {
        let root = folder();
        std::fs::write(root.join("rules.json"), json!([
            {"id": 1, "action": {"type": "modifyHeaders", "requestHeaders": [{"header": "Origin", "operation": "set", "value": "https://www.icloud.com"}]},
             "condition": {"requestDomains": ["icloud.com"]}},
            {"id": 2, "action": {"type": "allow"}, "condition": {"urlFilter": "skip"}, "priority": 2},
            {"id": 3, "action": {"type": "block"}, "condition": {"urlFilter": "ads"}},
            {"id": 4, "action": {"type": "modifyHeaders", "responseHeaders": [{"header": "X", "operation": "remove"}]}, "condition": {}},
        ]).to_string()).unwrap();
        std::fs::write(root.join("block.json"), json!([
            {"id": 1, "action": {"type": "block"}, "condition": {"urlFilter": "ads"}},
            {"id": 2, "action": {"type": "allow"}, "condition": {"urlFilter": "ok"}},
        ]).to_string()).unwrap();
        let manifest = json!({"declarative_net_request": {"rule_resources": [
            {"id": "headers", "enabled": true, "path": "rules.json"},
            {"id": "blocking", "enabled": true, "path": "/block.json"},
        ]}});
        let sets = static_header_rules(&manifest, &root);
        assert_eq!(sets.keys().collect::<Vec<_>>(), vec!["headers"], "a ruleset without request-header rules is left out");
        let ids: Vec<i64> = sets["headers"].as_array().unwrap().iter().filter_map(|r| r["id"].as_i64()).collect();
        assert_eq!(ids, vec![1, 2], "the header rule and the allow rule only");
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn a_ruleset_outside_the_folder_is_not_read() {
        let parent = folder();
        let root = parent.join("ext");
        std::fs::create_dir_all(&root).unwrap();
        let rule = json!([{"id": 1, "action": {"type": "modifyHeaders", "requestHeaders": [{"header": "Referer", "operation": "set", "value": "x"}]}, "condition": {}}]);
        std::fs::write(parent.join("outside.json"), rule.to_string()).unwrap();
        std::os::unix::fs::symlink(parent.join("outside.json"), root.join("link.json")).unwrap();
        let manifest = json!({"declarative_net_request": {"rule_resources": [
            {"id": "up", "path": "../outside.json"},
            {"id": "link", "path": "link.json"},
        ]}});
        assert!(static_header_rules(&manifest, &root).is_empty());
        let _ = std::fs::remove_dir_all(&parent);
    }

    #[test]
    fn no_rulesets_no_rules() {
        assert!(static_header_rules(&json!({}), Path::new("/nonexistent")).is_empty());
        assert!(static_header_rules(&json!({"declarative_net_request": {"rule_resources": "x"}}), Path::new("/nonexistent")).is_empty());
    }

    fn folder() -> PathBuf {
        let root = std::env::temp_dir().join(format!("sfl-shims-{}", crate::ids::uuid()));
        std::fs::create_dir_all(&root).unwrap();
        root
    }

    /// The shim carries no unfilled `{{placeholder}}`: the storage guard,
    /// the guard file and its mark are written in (#2442's catch-up).
    #[test]
    fn the_shim_is_filled_in() {
        let s = script();
        assert!(!s.contains("{{"), "an unfilled placeholder is left in the shim");
        assert!(s.contains(GUARD_FILE));
        assert!(s.contains(GUARD_MARK));
        assert!(s.contains("__searchStorageGuard"));
    }

    /// A prepared package has the guard file that executeScript puts before
    /// an isolated world's files, ending in the mark its entries are told by.
    #[test]
    fn prepare_writes_the_guard_file() {
        let root = folder();
        std::fs::write(root.join("manifest.json"), r#"{"manifest_version":3,"name":"x","version":"1"}"#).unwrap();
        prepare(&root, true, 0).unwrap();
        let guard = std::fs::read_to_string(root.join(GUARD_FILE)).unwrap();
        assert!(guard.contains("__searchStorageGuard"));
        assert!(guard.trim_end().ends_with(&format!("\"{GUARD_MARK}\";")));
        let _ = std::fs::remove_dir_all(&root);
    }

    /// A page-world script gets requestIdleCallback first (#2442): WebKit
    /// has none, Chrome gives every page one.
    #[test]
    fn the_page_world_gets_idle_callbacks() {
        assert!(PAGE_IDLE.contains("window.requestIdleCallback = function"));
        assert!(PAGE_IDLE.contains("cancelIdleCallback"));
    }

    /// ExtensionRuleRedirectTests.swift: Spotify's own audio as `media` (#1892).
    #[test]
    fn spotify_own_audio_as_media_is_misread() {
        let rule = |kind: &str, condition: Value| json!({"id": 1, "action": {"type": kind}, "condition": condition});
        assert!(misread_by_webkit(&rule("redirect", json!({"initiatorDomains": ["open.spotify.com"], "resourceTypes": ["media"], "urlFilter": "||scdn.co/audio/"}))));
        assert!(misread_by_webkit(&rule("redirect", json!({"initiatorDomains": ["open.spotify.com"], "resourceTypes": ["media"], "urlFilter": "||spotifycdn.com/audio/"}))));
        assert!(misread_by_webkit(&rule("block", json!({"initiatorDomains": ["spotify.com"], "resourceTypes": ["media"], "urlFilter": "||akamaized.net/audio/"}))));
        assert!(!misread_by_webkit(&rule("redirect", json!({"initiatorDomains": ["open.spotify.com"], "requestDomains": ["2mdn.net", "adstudio-assets.scdn.co"], "resourceTypes": ["media"]}))));
        assert!(!misread_by_webkit(&rule("redirect", json!({"initiatorDomains": ["open.spotify.com"], "resourceTypes": ["media"], "urlFilter": "||scdn.co/mp3-ad/"}))));
        assert!(!misread_by_webkit(&rule("redirect", json!({"initiatorDomains": ["polsatsport.pl"], "resourceTypes": ["media"], "urlFilter": "||cdn.example/audio/"}))));
        assert!(!misread_by_webkit(&rule("block", json!({"initiatorDomains": ["open.spotify.com"], "resourceTypes": ["media", "xmlhttprequest"], "urlFilter": "||scdn.co/audio/"}))));
        assert!(!misread_by_webkit(&rule("block", json!({"urlFilter": "||spotify.com/gabo-receiver-service/v3/events"}))));
        // Exact names only, every listed site Spotify's.
        let on = |sites: Value| json!({"resourceTypes": ["media"], "urlFilter": "||scdn.co/audio/", "initiatorDomains": sites});
        assert!(!misread_by_webkit(&rule("redirect", on(json!(["evil-open.spotify.com"])))));
        assert!(!misread_by_webkit(&rule("redirect", on(json!(["notspotify.com"])))));
        assert!(!misread_by_webkit(&rule("redirect", on(json!(["sub.open.spotify.com"])))));
        assert!(misread_by_webkit(&rule("redirect", on(json!(["spotify.com", "open.spotify.com"])))));
        assert!(!misread_by_webkit(&rule("redirect", on(json!(["open.spotify.com", "deezer.com"])))));
    }

    #[test]
    fn nothing_reaches_outside_the_package() {
        let root = folder();
        std::fs::create_dir_all(root.join("lib")).unwrap();
        std::fs::write(root.join("lib/a.js"), "").unwrap();
        std::fs::write(root.join("../sfl-shims-outside.txt"), "").unwrap();
        std::os::unix::fs::symlink(root.join("../sfl-shims-outside.txt"), root.join("link.txt"))
            .unwrap();
        assert!(inside("lib/a.js", &root).is_some());
        assert!(inside("/lib/a.js", &root).is_some());
        assert!(inside("../sfl-shims-outside.txt", &root).is_none());
        assert!(inside("lib/../../sfl-shims-outside.txt", &root).is_none());
        assert!(inside("link.txt", &root).is_none());
        let _ = std::fs::remove_dir_all(&root);
    }

    /// ExtensionMisreadRulesTests.swift: request rules WebKit would carry out
    /// beyond the sites they name (#709).
    #[test]
    fn pattern_beside_sites_is_misread_only_for_redirects_and_headers() {
        let rule = |kind: &str, condition: Value| json!({"id": 1, "action": {"type": kind}, "condition": condition});
        let strict = json!({"regexFilter": "^https?://.*", "requestDomains": ["bad.example"], "resourceTypes": ["main_frame"]});
        assert!(misread_by_webkit(&rule("redirect", strict.clone())));
        assert!(misread_by_webkit(&rule("modifyHeaders", strict.clone())));
        // Blocks and allows: left as they read, as before.
        assert!(!misread_by_webkit(&rule("block", strict.clone())));
        assert!(!misread_by_webkit(&rule("allow", strict)));
        // Norma's shape (sites, no pattern) and a precise pattern: kept.
        assert!(!misread_by_webkit(&rule(
            "redirect",
            json!({"requestDomains": ["instagram.com"], "resourceTypes": ["main_frame"]})
        )));
        assert!(!misread_by_webkit(&rule(
            "redirect",
            json!({"regexFilter": "^https?://bad\\.example/", "resourceTypes": ["main_frame"]})
        )));
        assert!(!misread_by_webkit(&rule(
            "redirect",
            json!({"urlFilter": "||bad.example^", "requestDomains": ["bad.example"]})
        )));
        assert!(!misread_by_webkit(&json!({"id": 2})));
    }

    #[test]
    fn rule_on_response_headers_is_misread_whatever_it_does() {
        let rule = |kind: &str, condition: Value| json!({"id": 1, "action": {"type": kind}, "condition": condition});
        let bundles = json!({"urlFilter": ".bundle.js|", "domainType": "firstParty", "resourceTypes": ["script"],
                             "responseHeaders": [{"header": "x-aabc-fp-host", "values": ["*.*.*"]}]});
        assert!(misread_by_webkit(&rule("block", bundles)));
        assert!(misread_by_webkit(&rule(
            "allow",
            json!({"urlFilter": "||a.example^", "excludedResponseHeaders": [{"header": "x-a"}]})
        )));
        assert!(!misread_by_webkit(&rule(
            "block",
            json!({"urlFilter": ".bundle.js|", "domainType": "firstParty"})
        )));
    }

    #[test]
    fn rulesets_lose_only_misread_rules() {
        let root = folder();
        let rules = json!([
            {"id": 1, "action": {"type": "redirect", "redirect": {"extensionPath": "/strictblock.html"}},
             "condition": {"regexFilter": "^https?://.*", "requestDomains": ["bad.example"], "resourceTypes": ["main_frame"]}},
            {"id": 2, "action": {"type": "block"}, "condition": {"urlFilter": "||ads.example^"}},
        ]);
        let clean =
            json!([{"id": 3, "action": {"type": "block"}, "condition": {"urlFilter": "/ad.js"}}]);
        std::fs::write(root.join("a.json"), serde_json::to_vec(&rules).unwrap()).unwrap();
        let untouched = serde_json::to_vec(&clean).unwrap();
        std::fs::write(root.join("b.json"), &untouched).unwrap();
        let manifest = json!({"declarative_net_request": {"rule_resources": [
            {"id": "a", "enabled": true, "path": "a.json"}, {"id": "b", "enabled": true, "path": "/b.json"},
            {"id": "c", "enabled": true, "path": "../outside.json"},
        ]}});
        drop_misread_rules(&manifest, &root);
        let a: Vec<Value> =
            serde_json::from_slice(&std::fs::read(root.join("a.json")).unwrap()).unwrap();
        assert_eq!(
            a.iter()
                .filter_map(|r| r.get("id").and_then(Value::as_i64))
                .collect::<Vec<_>>(),
            vec![2]
        );
        assert_eq!(std::fs::read(root.join("b.json")).unwrap(), untouched);
        // Again: nothing more to take out.
        drop_misread_rules(&manifest, &root);
        let again: Vec<Value> =
            serde_json::from_slice(&std::fs::read(root.join("a.json")).unwrap()).unwrap();
        assert_eq!(again.len(), 1);
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn a_ruleset_with_only_header_rules_is_read() {
        let root = folder();
        let rules = json!([
            {"id": 1, "action": {"type": "block"}, "condition": {
                "urlFilter": ".bundle.js|", "responseHeaders": [{"header": "x-aabc-fp-host", "values": ["*.*.*"]}]}},
            {"id": 2, "action": {"type": "block"}, "condition": {"urlFilter": "||ads.example^"}},
        ]);
        std::fs::write(root.join("a.json"), serde_json::to_vec(&rules).unwrap()).unwrap();
        let manifest = json!({"declarative_net_request": {"rule_resources": [{"id": "a", "enabled": true, "path": "a.json"}]}});
        drop_misread_rules(&manifest, &root);
        let a: Vec<Value> =
            serde_json::from_slice(&std::fs::read(root.join("a.json")).unwrap()).unwrap();
        assert_eq!(
            a.iter()
                .filter_map(|r| r.get("id").and_then(Value::as_i64))
                .collect::<Vec<_>>(),
            vec![2]
        );
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn a_pages_policy_is_held_to_chromes_minimum() {
        let held = |m: Value| holding_pages_policy(&m)["content_security_policy"].clone();
        assert_eq!(
            held(
                json!({"manifest_version": 3, "content_security_policy": {"extension_pages": "script-src 'self' https://cdn.example.com"}})
            ),
            json!({"extension_pages": format!("script-src 'self' https://cdn.example.com, {MINIMUM_PAGES_POLICY}")})
        );
        // Already within it: left alone.
        let within = "script-src 'self' 'wasm-unsafe-eval'; object-src 'self'";
        assert_eq!(
            held(
                json!({"manifest_version": 3, "content_security_policy": {"extension_pages": within}})
            ),
            json!({"extension_pages": within})
        );
        assert!(within_minimum("script-src 'self' http://localhost:8080/"));
        assert!(!within_minimum("object-src 'self'"), "no script-src");
        assert!(!within_minimum("script-src 'self' 'unsafe-eval'"));
        // Manifest V2 has a mode of its own.
        let two = json!({"manifest_version": 2, "content_security_policy": "script-src 'self'"});
        assert_eq!(holding_pages_policy(&two), two);
    }

    #[test]
    fn the_shim_carries_the_events_and_scripts_a_package_names() {
        let root = folder();
        std::fs::write(
            root.join("bg.js"),
            "chrome.tabs.onUpdated.addListener(f); e.runtime.onInstalled.addListener(g);",
        )
        .unwrap();
        std::fs::write(root.join("empty.js"), "  \n").unwrap();
        let text = shim(&root, 3);
        assert!(
            text.contains("\"runtime.onInstalled\""),
            "events are listed"
        );
        assert!(text.contains("\"tabs.onUpdated\""));
        assert!(text.contains("\"/bg.js\""), "scripts are listed");
        assert!(text.contains("\"-/empty.js\""), "an empty one is marked");
        assert!(text.contains(crate::crx::CHROME_VERSION));
        assert!(!text.contains("__SEARCH_EVENTS__"));
        assert!(!text.contains("__SEARCH_WORKER_GENERATION__"));
        // A content script's copy stops at the mark and closes the function.
        let content = content_shim(&text);
        assert!(content.len() < text.len());
        assert!(content.starts_with("if (!globalThis.__searchShim) "));
        assert!(content.ends_with("})();\n"));
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn preparing_twice_changes_nothing() {
        let root = folder();
        std::fs::write(
            root.join("manifest.json"),
            json!({"manifest_version": 3, "name": "A", "version": "1", "permissions": ["tabs", "userScripts"]}).to_string(),
        )
        .unwrap();
        prepare(&root, true, 0).unwrap();
        let once = std::fs::read_to_string(root.join("manifest.json")).unwrap();
        let manifest: Value = serde_json::from_str(&once).unwrap();
        let permissions: Vec<&str> = manifest["permissions"]
            .as_array()
            .unwrap()
            .iter()
            .filter_map(Value::as_str)
            .collect();
        assert!(permissions.contains(&"nativeMessaging") && permissions.contains(&"scripting"));
        assert!(
            manifest.get("content_security_policy").is_none(),
            "a manifest that names none keeps none"
        );
        let added: Vec<String> =
            serde_json::from_slice(&std::fs::read(root.join(".search-added")).unwrap()).unwrap();
        assert_eq!(
            added,
            vec!["nativeMessaging".to_string(), "scripting".into()]
        );
        prepare(&root, false, 0).unwrap();
        assert_eq!(
            std::fs::read_to_string(root.join("manifest.json")).unwrap(),
            once
        );
        let _ = std::fs::remove_dir_all(&root);
    }
}
