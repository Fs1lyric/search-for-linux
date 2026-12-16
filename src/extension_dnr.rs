//! declarativeNetRequest, carried out by WebKit's content blockers.
//!
//! On a Mac, WebKit turns an extension's DNR rules into a content rule list
//! itself. WebKitGTK has the content blockers (UserContentFilterStore) and
//! no DNR, so the rules are translated here: the static rulesets switched
//! on, the dynamic rules (kept on disk) and the session rules (kept for the
//! run), sorted so that a higher priority wins and an allow beats a block of
//! the same priority, as Chrome orders them — a later "ignore-previous-rules"
//! undoes what came before it.
//!
//! What WebKit's filters can't say is left out rather than guessed at:
//! redirects, header changes, alternation in a regular expression, and a
//! block that spares some request domains (it would block them too).

use crate::platform::web_extension::Context;
use crate::platform::web_extension::controller::Reply;
use serde_json::{Value, json};
use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::rc::Rc;
use webkit6::prelude::*;

/// WebKit refuses a list longer than this.
const MOST_RULES: usize = 150_000;
/// What getAvailableStaticRuleCount answers: Chrome's global allowance.
const STATIC_ALLOWANCE: usize = 300_000;

thread_local! {
    /// The compiled filter of each extension, put on every tab.
    static FILTERS: RefCell<HashMap<String, webkit6::UserContentFilter>> = RefCell::new(HashMap::new());
    static SESSION: RefCell<HashMap<String, Vec<Value>>> = RefCell::new(HashMap::new());
    static MANAGERS: RefCell<Vec<gtk::glib::WeakRef<webkit6::UserContentManager>>> = const { RefCell::new(Vec::new()) };
}

fn identifier(id: &str) -> String {
    format!("search-extension-{id}")
}

fn store() -> webkit6::UserContentFilterStore {
    let path = crate::extensions::folder().join(".content-filters");
    let _ = std::fs::create_dir_all(&path);
    webkit6::UserContentFilterStore::new(&path.to_string_lossy())
}

fn dynamic_file(id: &str) -> PathBuf {
    crate::platform::web_extension::storage::folder(id).join("dnr-dynamic.json")
}

fn rulesets_file(id: &str) -> PathBuf {
    crate::platform::web_extension::storage::folder(id).join("dnr-rulesets.json")
}

fn disabled_file(id: &str) -> PathBuf {
    crate::platform::web_extension::storage::folder(id).join("dnr-disabled.json")
}

fn read_list(path: &PathBuf) -> Option<Value> {
    serde_json::from_slice(&std::fs::read(path).ok()?).ok()
}

fn write_list(path: &PathBuf, v: &Value) {
    if let Some(parent) = path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    let _ = std::fs::write(path, serde_json::to_vec(v).unwrap_or_default());
}

/// The manifest's rulesets: (id, enabled by default, path).
pub fn rule_resources(context: &Context) -> Vec<(String, bool, String)> {
    context
        .web_extension
        .manifest
        .get("declarative_net_request")
        .and_then(|d| d.get("rule_resources"))
        .and_then(Value::as_array)
        .map(|a| {
            a.iter()
                .filter_map(|r| {
                    Some((
                        r.get("id")?.as_str()?.to_string(),
                        r.get("enabled").and_then(Value::as_bool).unwrap_or(false),
                        r.get("path")?.as_str()?.to_string(),
                    ))
                })
                .collect()
        })
        .unwrap_or_default()
}

/// The rulesets switched on: as the extension last chose, else the manifest's.
pub fn enabled_rulesets(context: &Context) -> Vec<String> {
    let id = &context.unique_identifier;
    match read_list(&rulesets_file(id)).and_then(|v| v.as_array().cloned()) {
        Some(list) => list
            .iter()
            .filter_map(|v| v.as_str().map(String::from))
            .collect(),
        None => rule_resources(context)
            .into_iter()
            .filter(|(_, on, _)| *on)
            .map(|(id, _, _)| id)
            .collect(),
    }
}

fn dynamic_rules(id: &str) -> Vec<Value> {
    read_list(&dynamic_file(id))
        .and_then(|v| v.as_array().cloned())
        .unwrap_or_default()
}

fn session_rules(id: &str) -> Vec<Value> {
    SESSION.with(|s| s.borrow().get(id).cloned().unwrap_or_default())
}

fn disabled_ids(id: &str) -> HashMap<String, HashSet<i64>> {
    read_list(&disabled_file(id))
        .and_then(|v| serde_json::from_value(v).ok())
        .unwrap_or_default()
}

/// Every rule in force, from every source.
fn all_rules(context: &Context) -> Vec<Value> {
    let id = &context.unique_identifier;
    let on = enabled_rulesets(context);
    let disabled = disabled_ids(id);
    let mut out = Vec::new();
    for (set, _, path) in rule_resources(context) {
        if !on.contains(&set) {
            continue;
        }
        let Some(file) = crate::extension_shims::inside(&path, &context.web_extension.folder)
        else {
            continue;
        };
        let Some(Value::Array(rules)) = read_list(&file) else {
            continue;
        };
        let off = disabled.get(&set);
        out.extend(rules.into_iter().filter(|r| {
            let rid = r.get("id").and_then(Value::as_i64).unwrap_or(0);
            off.is_none_or(|o| !o.contains(&rid))
        }));
    }
    out.extend(dynamic_rules(id));
    out.extend(session_rules(id));
    out
}

// MARK: - the translation

/// A urlFilter, in Chrome's syntax, as the regular expression subset WebKit's
/// filters read.
pub fn url_filter_regex(filter: &str) -> String {
    let mut rest = filter;
    let mut out = String::new();
    if let Some(r) = rest.strip_prefix("||") {
        out.push_str("^[a-z][a-z0-9.+-]*:(//)?([^/?#]*\\.)?");
        rest = r;
    } else if let Some(r) = rest.strip_prefix('|') {
        out.push('^');
        rest = r;
    }
    let (body, end) = match rest.strip_suffix('|') {
        Some(b) => (b, true),
        None => (rest, false),
    };
    for c in body.chars() {
        match c {
            '*' => out.push_str(".*"),
            // A separator: anything but a letter, digit or one of _-.%
            '^' => out.push_str("[^a-zA-Z0-9_.%-]"),
            '.' | '+' | '?' | '(' | ')' | '[' | ']' | '{' | '}' | '\\' | '$' | '|' => {
                out.push('\\');
                out.push(c);
            }
            _ => out.push(c),
        }
    }
    if end {
        out.push('$');
    }
    if out.is_empty() {
        out.push_str(".*");
    }
    out
}

/// Whether WebKit's filters can read a regular expression: no alternation,
/// no counted repeats, no lookaround, no backreferences.
pub fn regex_supported(regex: &str) -> bool {
    let mut escaped = false;
    for c in regex.chars() {
        if escaped {
            if c.is_ascii_digit() || "bBdDsSwW".contains(c) {
                return false;
            }
            escaped = false;
            continue;
        }
        match c {
            '\\' => escaped = true,
            '|' | '{' => return false,
            _ => {}
        }
    }
    !regex.contains("(?") && !regex.is_empty()
}

fn strings(v: Option<&Value>) -> Vec<String> {
    v.and_then(Value::as_array)
        .map(|a| {
            a.iter()
                .filter_map(|x| x.as_str().map(String::from))
                .collect()
        })
        .unwrap_or_default()
}

fn webkit_types(types: &[String]) -> (Vec<&'static str>, bool, bool) {
    // (resource types, includes the top frame, includes subframes)
    let mut out: Vec<&'static str> = Vec::new();
    let (mut top, mut sub) = (false, false);
    for t in types {
        let w: &[&'static str] = match t.as_str() {
            "main_frame" => {
                top = true;
                &["document"]
            }
            "sub_frame" => {
                sub = true;
                &["document"]
            }
            "stylesheet" => &["style-sheet"],
            "script" => &["script"],
            "image" => &["image", "svg-document"],
            "font" => &["font"],
            "xmlhttprequest" => &["raw", "fetch"],
            "ping" | "csp_report" => &["ping"],
            "media" => &["media"],
            "websocket" => &["websocket"],
            "object" | "other" | "webtransport" | "webbundle" => &["other"],
            _ => &[],
        };
        for x in w {
            if !out.contains(x) {
                out.push(x);
            }
        }
    }
    (out, top, sub)
}

const EVERY_TYPE: [&str; 12] = [
    "main_frame",
    "sub_frame",
    "stylesheet",
    "script",
    "image",
    "font",
    "object",
    "xmlhttprequest",
    "ping",
    "media",
    "websocket",
    "other",
];

/// One DNR rule as WebKit rules (none if it can't be said).
pub fn translate(rule: &Value) -> Vec<Value> {
    let action = rule
        .get("action")
        .and_then(|a| a.get("type"))
        .and_then(Value::as_str)
        .unwrap_or("");
    let webkit_action = match action {
        "block" => json!({"type": "block"}),
        "allow" | "allowAllRequests" => json!({"type": "ignore-previous-rules"}),
        "upgradeScheme" => json!({"type": "make-https"}),
        _ => return Vec::new(),
    };
    let c = rule.get("condition").cloned().unwrap_or(json!({}));
    // A block that spares some request domains or initiators can't be said.
    if action == "block"
        && c.get("excludedRequestDomains")
            .is_some_and(|v| v.as_array().is_some_and(|a| !a.is_empty()))
    {
        return Vec::new();
    }
    let mut filters: Vec<String> = Vec::new();
    if let Some(regex) = c.get("regexFilter").and_then(Value::as_str) {
        if !regex_supported(regex) {
            return Vec::new();
        }
        filters.push(regex.to_string());
    } else {
        let base = c
            .get("urlFilter")
            .and_then(Value::as_str)
            .map(url_filter_regex);
        let domains = strings(c.get("requestDomains"));
        if domains.is_empty() {
            filters.push(base.unwrap_or_else(|| ".*".into()));
        } else {
            for d in domains.iter().take(64) {
                let d = url_filter_regex(&d.to_lowercase())
                    .trim_start_matches('^')
                    .to_string();
                let host = format!("^[a-z][a-z0-9.+-]*://([^/?#]*\\.)?{d}[/:?#]");
                filters.push(match &base {
                    // The domain first, then what the filter asks anywhere after.
                    Some(b) if b != ".*" => format!("{host}.*{}", b.trim_start_matches('^')),
                    _ => host,
                });
            }
        }
    }
    let mut trigger = serde_json::Map::new();
    let case = c
        .get("isUrlFilterCaseSensitive")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    if case {
        trigger.insert("url-filter-is-case-sensitive".into(), json!(true));
    }
    // Initiators are the page's domain in WebKit's terms.
    let initiators = strings(c.get("initiatorDomains").or_else(|| c.get("domains")));
    let excluded = strings(
        c.get("excludedInitiatorDomains")
            .or_else(|| c.get("excludedDomains")),
    );
    if !initiators.is_empty() {
        trigger.insert(
            "if-domain".into(),
            json!(
                initiators
                    .iter()
                    .map(|d| format!("*{}", d.to_lowercase()))
                    .collect::<Vec<_>>()
            ),
        );
    } else if !excluded.is_empty() {
        trigger.insert(
            "unless-domain".into(),
            json!(
                excluded
                    .iter()
                    .map(|d| format!("*{}", d.to_lowercase()))
                    .collect::<Vec<_>>()
            ),
        );
    }
    match c.get("domainType").and_then(Value::as_str) {
        Some("firstParty") => {
            trigger.insert("load-type".into(), json!(["first-party"]));
        }
        Some("thirdParty") => {
            trigger.insert("load-type".into(), json!(["third-party"]));
        }
        _ => {}
    }
    // Chrome's default: every type but the top frame.
    let mut types = strings(c.get("resourceTypes"));
    if types.is_empty() {
        let excluded_types = strings(c.get("excludedResourceTypes"));
        types = EVERY_TYPE
            .iter()
            .filter(|t| **t != "main_frame" || action == "allowAllRequests")
            .filter(|t| !excluded_types.iter().any(|e| e == **t))
            .map(|t| t.to_string())
            .collect();
    }
    let (wtypes, top, sub) = webkit_types(&types);
    let mut out = Vec::new();
    for filter in filters {
        if action == "allowAllRequests" {
            // The page itself and everything it loads.
            let mut t = trigger.clone();
            t.insert("url-filter".into(), json!(".*"));
            t.insert("if-top-url".into(), json!([filter.clone()]));
            out.push(json!({"trigger": Value::Object(t), "action": webkit_action.clone()}));
            continue;
        }
        let mut t = trigger.clone();
        t.insert("url-filter".into(), json!(filter));
        let others: Vec<&str> = wtypes
            .iter()
            .copied()
            .filter(|x| *x != "document")
            .collect();
        // Documents need the frame they load in said; the rest go in one rule.
        if top != sub && wtypes.contains(&"document") {
            let mut d = t.clone();
            d.insert("resource-type".into(), json!(["document"]));
            d.insert(
                "load-context".into(),
                json!([if top { "top-frame" } else { "child-frame" }]),
            );
            out.push(json!({"trigger": Value::Object(d), "action": webkit_action.clone()}));
            if !others.is_empty() {
                t.insert("resource-type".into(), json!(others));
                out.push(json!({"trigger": Value::Object(t), "action": webkit_action.clone()}));
            }
        } else {
            if !wtypes.is_empty() {
                t.insert("resource-type".into(), json!(wtypes));
            }
            out.push(json!({"trigger": Value::Object(t), "action": webkit_action.clone()}));
        }
    }
    out
}

/// Every rule, in the order WebKit should read them.
pub fn webkit_list(rules: &[Value]) -> Vec<Value> {
    let rank = |r: &Value| -> (i64, u8) {
        let priority = r.get("priority").and_then(Value::as_i64).unwrap_or(1);
        let kind = match r
            .get("action")
            .and_then(|a| a.get("type"))
            .and_then(Value::as_str)
        {
            Some("allow") | Some("allowAllRequests") => 2,
            Some("upgradeScheme") => 1,
            _ => 0,
        };
        (priority, kind)
    };
    let mut sorted: Vec<&Value> = rules.iter().collect();
    sorted.sort_by_key(|r| rank(r));
    let mut out = Vec::new();
    for r in sorted {
        out.extend(translate(r));
        if out.len() >= MOST_RULES {
            out.truncate(MOST_RULES);
            break;
        }
    }
    out
}

// MARK: - on the tabs

/// A tab's manager: every extension's filter on it, now and as they change.
pub fn attach(manager: &webkit6::UserContentManager) {
    MANAGERS.with(|m| {
        let mut m = m.borrow_mut();
        m.retain(|w| w.upgrade().is_some());
        m.push(manager.downgrade());
    });
    FILTERS.with(|f| {
        for filter in f.borrow().values() {
            manager.add_filter(filter);
        }
    });
}

fn managers() -> Vec<webkit6::UserContentManager> {
    MANAGERS.with(|m| m.borrow().iter().filter_map(|w| w.upgrade()).collect())
}

/// The extension's rules compiled again and put on every tab.
pub fn apply(context: &Rc<Context>) {
    let id = context.unique_identifier.clone();
    let rules = all_rules(context);
    let list = webkit_list(&rules);
    remove_filter(&id);
    if list.is_empty() {
        return;
    }
    let source = serde_json::to_vec(&list).unwrap_or_default();
    let bytes = gtk::glib::Bytes::from_owned(source);
    let name = identifier(&id);
    store().save(
        &name,
        &bytes,
        None::<&gtk::gio::Cancellable>,
        move |made| match made {
            Ok(filter) => {
                // Still loaded? It may have gone while WebKit compiled.
                if crate::platform::web_extension::controller::shared()
                    .context(&id)
                    .is_none()
                {
                    return;
                }
                remove_filter(&id);
                for m in managers() {
                    m.add_filter(&filter);
                }
                FILTERS.with(|f| f.borrow_mut().insert(id.clone(), filter));
            }
            Err(e) => {
                eprintln!("Extension {id}: its network rules didn't compile: {e}");
                if let Some(c) = crate::platform::web_extension::controller::shared().context(&id) {
                    c.note_error(&format!("Its network rules didn't compile: {e}"));
                }
            }
        },
    );
}

/// Its filter off every tab (unloaded or disabled).
pub fn remove_filter(id: &str) {
    let name = identifier(id);
    if FILTERS.with(|f| f.borrow_mut().remove(id)).is_some() {
        for m in managers() {
            m.remove_filter_by_id(&name);
        }
    }
}

/// Removed for good: its rules on disk too.
pub fn forget(id: &str) {
    remove_filter(id);
    SESSION.with(|s| s.borrow_mut().remove(id));
    store().remove(&identifier(id), None::<&gtk::gio::Cancellable>, |_| {});
}

// MARK: - the API

fn update(list: Vec<Value>, options: &Value) -> Result<Vec<Value>, String> {
    let remove: HashSet<i64> = options
        .get("removeRuleIds")
        .and_then(Value::as_array)
        .map(|a| a.iter().filter_map(Value::as_i64).collect())
        .unwrap_or_default();
    let add = options
        .get("addRules")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    let mut out: Vec<Value> = list
        .into_iter()
        .filter(|r| !remove.contains(&r.get("id").and_then(Value::as_i64).unwrap_or(0)))
        .collect();
    for rule in add {
        let Some(rid) = rule.get("id").and_then(Value::as_i64) else {
            return Err("Rule with id must be an integer".into());
        };
        if out
            .iter()
            .any(|r| r.get("id").and_then(Value::as_i64) == Some(rid))
        {
            return Err(format!("Rule with id {rid} does not have a unique ID."));
        }
        out.push(rule);
    }
    Ok(out)
}

fn filter_ids(list: Vec<Value>, options: &Value) -> Vec<Value> {
    match options.get("ruleIds").and_then(Value::as_array) {
        Some(ids) => list
            .into_iter()
            .filter(|r| ids.contains(r.get("id").unwrap_or(&Value::Null)))
            .collect(),
        None => list,
    }
}

pub fn answer(context: &Rc<Context>, call: &str, args: Value, reply: Reply) {
    let id = context.unique_identifier.clone();
    let first = args.get(0).cloned().unwrap_or(Value::Null);
    match call {
        "getEnabledRulesets" => reply.value(json!(enabled_rulesets(context))),
        "updateEnabledRulesets" => {
            let known: Vec<String> = rule_resources(context)
                .into_iter()
                .map(|(i, _, _)| i)
                .collect();
            let disable = strings(first.get("disableRulesetIds"));
            let enable = strings(first.get("enableRulesetIds"));
            if let Some(bad) = enable
                .iter()
                .chain(disable.iter())
                .find(|s| !known.contains(s))
            {
                reply.error(&format!("Invalid ruleset id: {bad}."));
                return;
            }
            let mut on = enabled_rulesets(context);
            on.retain(|s| !disable.contains(s));
            for s in enable {
                if !on.contains(&s) {
                    on.push(s);
                }
            }
            write_list(&rulesets_file(&id), &json!(on));
            apply(context);
            reply.value(Value::Null);
        }
        "getDynamicRules" => reply.value(Value::Array(filter_ids(dynamic_rules(&id), &first))),
        "updateDynamicRules" => match update(dynamic_rules(&id), &first) {
            Ok(list) => {
                write_list(&dynamic_file(&id), &Value::Array(list));
                apply(context);
                reply.value(Value::Null);
            }
            Err(e) => reply.error(&e),
        },
        "getSessionRules" => reply.value(Value::Array(filter_ids(session_rules(&id), &first))),
        "updateSessionRules" => match update(session_rules(&id), &first) {
            Ok(list) => {
                SESSION.with(|s| s.borrow_mut().insert(id.clone(), list));
                apply(context);
                reply.value(Value::Null);
            }
            Err(e) => reply.error(&e),
        },
        "updateStaticRules" => {
            let set = first
                .get("rulesetId")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string();
            let mut disabled = disabled_ids(&id);
            let entry = disabled.entry(set).or_default();
            for n in first
                .get("disableRuleIds")
                .and_then(Value::as_array)
                .into_iter()
                .flatten()
                .filter_map(Value::as_i64)
            {
                entry.insert(n);
            }
            for n in first
                .get("enableRuleIds")
                .and_then(Value::as_array)
                .into_iter()
                .flatten()
                .filter_map(Value::as_i64)
            {
                entry.remove(&n);
            }
            write_list(
                &disabled_file(&id),
                &serde_json::to_value(&disabled).unwrap_or_default(),
            );
            apply(context);
            reply.value(Value::Null);
        }
        "getDisabledRuleIds" => {
            let set = first.get("rulesetId").and_then(Value::as_str).unwrap_or("");
            let list: Vec<i64> = disabled_ids(&id)
                .get(set)
                .map(|s| s.iter().copied().collect())
                .unwrap_or_default();
            reply.value(json!(list));
        }
        "getAvailableStaticRuleCount" => {
            let used = all_rules(context).len();
            reply.value(json!(STATIC_ALLOWANCE.saturating_sub(used)));
        }
        "isRegexSupported" => {
            let regex = first.get("regex").and_then(Value::as_str).unwrap_or("");
            if regex_supported(regex) {
                reply.value(json!({"isSupported": true}));
            } else {
                reply.value(json!({"isSupported": false, "reason": "syntaxError"}));
            }
        }
        "getMatchedRules" => reply.value(json!({"rulesMatchedInfo": []})),
        "testMatchOutcome" => reply.value(json!({"matchedRules": []})),
        "setExtensionActionOptions" => reply.value(Value::Null),
        _ => reply.error(&format!(
            "declarativeNetRequest.{call} isn't supported in Search on Linux yet"
        )),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rule(v: Value) -> Value {
        v
    }

    #[test]
    fn url_filters_become_webkit_regexes() {
        assert_eq!(
            url_filter_regex("||ads.example.com^"),
            "^[a-z][a-z0-9.+-]*:(//)?([^/?#]*\\.)?ads\\.example\\.com[^a-zA-Z0-9_.%-]"
        );
        assert_eq!(url_filter_regex("|https://a.com/x|"), "^https://a\\.com/x$");
        assert_eq!(url_filter_regex("/banner/*.gif"), "/banner/.*\\.gif");
        assert_eq!(url_filter_regex(""), ".*");
    }

    #[test]
    fn a_block_rule_says_its_types() {
        let out = translate(&rule(json!({"id": 1, "action": {"type": "block"},
            "condition": {"urlFilter": "||ads.com^", "resourceTypes": ["script", "image"]}})));
        assert_eq!(out.len(), 1);
        assert_eq!(out[0]["action"]["type"], "block");
        assert_eq!(
            out[0]["trigger"]["resource-type"],
            json!(["script", "image", "svg-document"])
        );
    }

    #[test]
    fn no_types_means_all_but_the_page_itself() {
        let out = translate(
            &json!({"id": 1, "action": {"type": "block"}, "condition": {"urlFilter": "tracker"}}),
        );
        // A subframe document gets its own rule with its load context.
        assert!(
            out.iter()
                .any(|r| r["trigger"]["load-context"] == json!(["child-frame"])),
            "{out:?}"
        );
        assert!(
            !out.iter()
                .any(|r| r["trigger"]["load-context"] == json!(["top-frame"]))
        );
    }

    #[test]
    fn allows_come_after_blocks_of_their_priority() {
        let list = webkit_list(&[
            json!({"id": 1, "priority": 1, "action": {"type": "allow"}, "condition": {"urlFilter": "a.com", "resourceTypes": ["script"]}}),
            json!({"id": 2, "priority": 1, "action": {"type": "block"}, "condition": {"urlFilter": "a.com", "resourceTypes": ["script"]}}),
            json!({"id": 3, "priority": 2, "action": {"type": "block"}, "condition": {"urlFilter": "b.com", "resourceTypes": ["script"]}}),
        ]);
        let kinds: Vec<&str> = list
            .iter()
            .map(|r| r["action"]["type"].as_str().unwrap())
            .collect();
        assert_eq!(kinds, ["block", "ignore-previous-rules", "block"]);
    }

    #[test]
    fn what_webkit_cant_say_is_left_out() {
        assert!(translate(&json!({"id": 1, "action": {"type": "redirect", "redirect": {"url": "https://x"}}, "condition": {}})).is_empty());
        assert!(
            translate(
                &json!({"id": 1, "action": {"type": "block"}, "condition": {"regexFilter": "a|b"}})
            )
            .is_empty()
        );
        assert!(translate(&json!({"id": 1, "action": {"type": "block"}, "condition": {"urlFilter": "x", "excludedRequestDomains": ["a.com"]}})).is_empty());
    }

    #[test]
    fn request_domains_anchor_the_host() {
        let out = translate(
            &json!({"id": 1, "action": {"type": "block"}, "condition": {"requestDomains": ["ads.net"], "resourceTypes": ["image"]}}),
        );
        let f = out[0]["trigger"]["url-filter"].as_str().unwrap();
        assert!(f.starts_with("^[a-z]"), "{f}");
        assert!(f.contains("ads\\.net[/:?#]"), "{f}");
    }

    #[test]
    fn initiators_become_page_domains() {
        let out = translate(&json!({"id": 1, "action": {"type": "block"},
            "condition": {"urlFilter": "x", "initiatorDomains": ["news.com"], "resourceTypes": ["script"], "domainType": "thirdParty"}}));
        assert_eq!(out[0]["trigger"]["if-domain"], json!(["*news.com"]));
        assert_eq!(out[0]["trigger"]["load-type"], json!(["third-party"]));
    }

    #[test]
    fn allow_all_requests_frees_the_page() {
        let out = translate(&json!({"id": 1, "action": {"type": "allowAllRequests"},
            "condition": {"urlFilter": "||safe.com^", "resourceTypes": ["main_frame"]}}));
        assert_eq!(out[0]["action"]["type"], "ignore-previous-rules");
        assert!(out[0]["trigger"]["if-top-url"].is_array());
    }

    #[test]
    fn regexes_webkit_reads() {
        assert!(regex_supported("^https://[a-z]+\\.ads\\.com/"));
        assert!(!regex_supported("a|b"));
        assert!(!regex_supported("a{2}"));
        assert!(!regex_supported("\\d+"));
        assert!(!regex_supported("(?:x)"));
    }

    #[test]
    fn rule_updates_keep_ids_unique() {
        let list = update(vec![json!({"id": 1})], &json!({"addRules": [{"id": 2}]})).unwrap();
        assert_eq!(list.len(), 2);
        assert!(update(list.clone(), &json!({"addRules": [{"id": 2}]})).is_err());
        let list = update(list, &json!({"removeRuleIds": [1]})).unwrap();
        assert_eq!(list, vec![json!({"id": 2})]);
    }
}
