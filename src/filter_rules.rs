//! Port of FilterRules.swift: your own filters, in uBlock Origin or Adblock
//! Plus syntax, turned into WebKit content rules (the JSON WebKitGTK's
//! UserContentFilterStore compiles, as Safari's does).
//!
//! What WebKit can't say is skipped and counted: procedural cosmetics,
//! scriptlets, $csp, $removeparam, alternation in a regex. Rules go into
//! chunks of at most 150,000, eight at most; every chunk carries all the
//! exceptions, because an exception only resets what comes before it in its
//! own list.

use crate::filter_responses::{Builder, FilterResponses};
use serde_json::{Map, Value, json};

pub type Rule = Value;

const CHUNK_LIMIT: usize = 150_000;
const MAX_CHUNKS: usize = 8;
const SELECTORS_PER_RULE: usize = 1_000;

fn resource_types(option: &str) -> Option<&'static [&'static str]> {
    Some(match option {
        "script" => &["script"],
        "image" => &["image"],
        "stylesheet" => &["style-sheet"],
        "font" => &["font"],
        "media" => &["media"],
        "xmlhttprequest" | "xhr" => &["raw", "fetch"],
        "subdocument" => &["child-document"],
        "popup" => &["popup"],
        "websocket" => &["websocket"],
        "other" => &["other"],
        "ping" => &["ping"],
        _ => return None,
    })
}

/// Order matters because an exception resets everything before it in the
/// custom list. Cosmetic exceptions run before network blocks.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Kind {
    Generic = 0,
    GenericException,
    Site,
    CosmeticException,
    Block,
    Exception,
}

const KINDS: [Kind; 6] = [
    Kind::Generic,
    Kind::GenericException,
    Kind::Site,
    Kind::CosmeticException,
    Kind::Block,
    Kind::Exception,
];

impl Kind {
    fn is_exception(self) -> bool {
        matches!(self, Kind::GenericException | Kind::CosmeticException | Kind::Exception)
    }
}

pub struct Converted {
    pub chunks: Vec<Vec<Rule>>,
    pub count: usize,
    pub skipped: usize,
    pub responses: FilterResponses,
}

pub fn convert(text: &str) -> Converted {
    let mut responses = Builder::default();
    let has_responses = text.contains("redirect=") || text.contains("redirect-rule=");
    let mut groups: Vec<Vec<Rule>> = vec![Vec::new(); KINDS.len()];
    let mut generic: Vec<String> = Vec::new();
    let mut count = 0usize;
    let mut skipped = 0usize;
    let lines: Vec<&str> = text
        .split(['\n', '\r', '\u{0b}', '\u{0c}', '\u{85}', '\u{2028}', '\u{2029}'])
        .filter(|l| !l.is_empty())
        .collect();

    // Reserve room for every exception in each chunk before adding any
    // blocking rules. Keep at least one slot for a blocking rule.
    let mut exceptions = 0usize;
    for raw in &lines {
        let line = raw.trim_matches(|c: char| c.is_whitespace());
        if !line.starts_with("@@") {
            if has_responses && line.contains('$') {
                responses.consider(line);
            }
            continue;
        }
        let admitted = if !is_unsupported_cosmetic(line) && !line.contains("##") {
            network(line).filter(|(_, rules, _)| rules.len() < CHUNK_LIMIT - exceptions)
        } else {
            None
        };
        match admitted {
            Some((kind, rules, _)) => {
                exceptions += rules.len();
                if has_responses
                    && kind == Kind::Exception
                    && let Some(trigger) = rules.first().map(|r| r["trigger"].clone())
                {
                    responses.allow(line, &trigger);
                }
                groups[kind as usize].extend(rules);
            }
            None => skipped += 1,
        }
    }

    let capacity = CHUNK_LIMIT - exceptions;
    let limit = capacity * MAX_CHUNKS;
    for raw in &lines {
        let line = raw.trim_matches(|c: char| c.is_whitespace());
        if line.is_empty()
            || line.starts_with('!')
            || line.starts_with("@@")
            || (line.starts_with('[') && line.to_lowercase().starts_with("[adblock"))
        {
            continue;
        }
        if !(count < limit || (!generic.is_empty() && generic.len() < SELECTORS_PER_RULE)) {
            skipped += 1;
            continue;
        }
        if is_unsupported_cosmetic(line) {
            skipped += 1;
        } else if let Some(at) = line.find("##") {
            let sites = &line[..at];
            let selector = line[at + 2..].trim_matches(|c: char| c.is_whitespace());
            if !supported_selector(selector) {
                skipped += 1;
                continue;
            }
            if sites.is_empty() {
                if generic.len() == SELECTORS_PER_RULE {
                    groups[Kind::Generic as usize].push(cosmetic(&generic.join(", "), Map::new()));
                    generic.clear();
                }
                if generic.is_empty() {
                    count += 1;
                }
                generic.push(selector.to_string());
            } else if count < limit
                && let Some(domains) = domains(sites, ',')
            {
                groups[Kind::Site as usize].push(cosmetic(selector, domains));
                count += 1;
            } else {
                skipped += 1;
            }
        } else {
            let blocked = if has_responses { responses.block_for(line) } else { line.to_string() };
            match network(&blocked).filter(|(_, rules, _)| rules.len() <= limit.saturating_sub(count)) {
                Some((kind, rules, pattern)) => {
                    count += rules.len();
                    if has_responses {
                        responses.installed(line, &pattern, &rules);
                    }
                    groups[kind as usize].extend(rules);
                }
                None => skipped += 1,
            }
        }
    }
    if !generic.is_empty() {
        groups[Kind::Generic as usize].push(cosmetic(&generic.join(", "), Map::new()));
    }
    if count + exceptions == 0 {
        return Converted { chunks: vec![], count: 0, skipped, responses: FilterResponses::default() };
    }

    let chunk_count = 1.max(count.div_ceil(capacity));
    let mut offsets = vec![0usize; groups.len()];
    let chunks = (0..chunk_count)
        .map(|_| {
            let mut available = capacity;
            let mut chunk: Vec<Rule> = Vec::new();
            for kind in KINDS {
                let index = kind as usize;
                if kind.is_exception() {
                    chunk.extend(groups[index].iter().cloned());
                } else {
                    let start = offsets[index];
                    let end = groups[index].len().min(start + available);
                    chunk.extend(groups[index][start..end].iter().cloned());
                    offsets[index] = end;
                    available -= end - start;
                }
            }
            chunk
        })
        .collect();
    let (installed, answered) = responses.finish();
    Converted { chunks, count: count + exceptions, skipped: skipped - answered, responses: installed }
}

fn is_unsupported_cosmetic(line: &str) -> bool {
    ["#@#", "#?#", "#$#", "#%#", "#@?#", "#@$#", "#@%#"]
        .iter()
        .any(|m| line.contains(m))
}

fn supported_selector(selector: &str) -> bool {
    const UNSUPPORTED: [&str; 12] = [
        ":has-text(", ":contains(", ":matches-", ":upward(", ":xpath(", ":min-text-length(",
        ":watch-attr(", ":remove(", ":style(", ":nth-ancestor(", ":contains-", ":-abp-",
    ];
    let lower = selector.to_lowercase();
    !selector.is_empty()
        && !selector.starts_with("+js")
        && !selector.starts_with('^')
        && !UNSUPPORTED.iter().any(|u| lower.contains(u))
}

fn cosmetic(selector: &str, domains: Map<String, Value>) -> Rule {
    let mut trigger = domains;
    trigger.insert("url-filter".into(), json!(".*"));
    json!({"trigger": trigger, "action": {"type": "css-display-none", "selector": selector}})
}

fn domains(text: &str, separator: char) -> Option<Map<String, Value>> {
    let mut includes: Vec<String> = Vec::new();
    let mut excludes: Vec<String> = Vec::new();
    for item in text.to_lowercase().split(separator) {
        let (negated, host) = match item.strip_prefix('~') {
            Some(h) => (true, h),
            None => (false, item),
        };
        if !valid_domain(host) {
            return None;
        }
        // WebKit's "*" means the domain and its subdomains.
        if negated {
            excludes.push(format!("*{host}"));
        } else {
            includes.push(format!("*{host}"));
        }
    }
    if !includes.is_empty() && !excludes.is_empty() {
        return None;
    }
    let mut m = Map::new();
    if includes.is_empty() {
        m.insert("unless-domain".into(), json!(excludes));
    } else {
        m.insert("if-domain".into(), json!(includes));
    }
    Some(m)
}

pub fn valid_domain(host: &str) -> bool {
    !host.is_empty()
        && !host.starts_with('.')
        && !host.ends_with('.')
        && !host.contains("..")
        && host
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || ".-_".contains(c))
}

/// A filter's pattern and its `$` options, lowercased; a `/regex/`'s own
/// dollar signs stay in the pattern.
pub fn network_parts(filter: &str) -> (&str, Vec<String>) {
    let split_from = if filter.starts_with('/') {
        filter.rfind('/').map(|i| i + 1).unwrap_or(0)
    } else {
        0
    };
    match filter[split_from..].find('$').map(|i| i + split_from) {
        Some(at) => (
            &filter[..at],
            filter[at + 1..].to_lowercase().split(',').map(str::to_string).collect(),
        ),
        None => (filter, vec![]),
    }
}

fn network(line: &str) -> Option<(Kind, Vec<Rule>, String)> {
    let exception = line.starts_with("@@");
    let filter = if exception { &line[2..] } else { line };
    let (pattern, options) = network_parts(filter);
    let patterns = patterns(pattern, exception)?;

    let mut trigger = Map::new();
    let mut types: std::collections::BTreeSet<&str> = Default::default();
    let mut scope: Option<Kind> = None;
    for option in &options {
        match option.as_str() {
            "third-party" | "3p" => {
                if trigger.contains_key("load-type") {
                    return None;
                }
                trigger.insert("load-type".into(), json!(["third-party"]));
            }
            "~third-party" | "1p" => {
                if trigger.contains_key("load-type") {
                    return None;
                }
                trigger.insert("load-type".into(), json!(["first-party"]));
            }
            "match-case" => {
                trigger.insert("url-filter-is-case-sensitive".into(), json!(true));
            }
            "important" => {}
            "document" | "elemhide" | "generichide" => {
                if !exception || scope.is_some() {
                    return None;
                }
                scope = Some(match option.as_str() {
                    "document" => Kind::Exception,
                    "elemhide" => Kind::CosmeticException,
                    _ => Kind::GenericException,
                });
            }
            value if value.starts_with("domain=") => {
                if trigger.contains_key("if-domain") || trigger.contains_key("unless-domain") {
                    return None;
                }
                for (k, v) in domains(&value[7..], '|')? {
                    trigger.entry(k).or_insert(v);
                }
            }
            other => types.extend(resource_types(other)?.iter().copied()),
        }
    }

    let action = json!({"type": if exception { "ignore-previous-rules" } else { "block" }});
    if let Some(scope) = scope {
        // WebKit accepts only one top-level URL/domain condition.
        if !types.is_empty()
            || trigger.contains_key("if-domain")
            || trigger.contains_key("unless-domain")
            || trigger.contains_key("load-type")
        {
            return None;
        }
        if trigger.remove("url-filter-is-case-sensitive").is_some() {
            trigger.insert("top-url-filter-is-case-sensitive".into(), json!(true));
        }
        trigger.insert("url-filter".into(), json!(".*"));
        trigger.insert("if-top-url".into(), json!(patterns));
        return Some((scope, vec![json!({"trigger": trigger, "action": action})], pattern.to_string()));
    }
    if !types.is_empty() {
        trigger.insert("resource-type".into(), json!(types.into_iter().collect::<Vec<_>>()));
    }
    let rules = patterns
        .into_iter()
        .map(|p| {
            let mut m = trigger.clone();
            m.insert("url-filter".into(), json!(p));
            json!({"trigger": m, "action": action.clone()})
        })
        .collect();
    Some((if exception { Kind::Exception } else { Kind::Block }, rules, pattern.to_string()))
}

/// The WebKit url-filter regexes for one filter pattern.
pub fn patterns(filter: &str, exception: bool) -> Option<Vec<String>> {
    if filter.is_empty() || !filter.bytes().all(|b| (32..=126).contains(&b)) {
        return None;
    }
    if filter.len() > 2 && filter.starts_with('/') && filter.ends_with('/') {
        let regex = &filter[1..filter.len() - 1];
        return supported_regex(regex).then(|| vec![regex.to_string()]);
    }
    let mut rest = filter;
    let mut prefix = "";
    let mut host_length = 0;
    let mut domain_only = false;
    if let Some(after) = rest.strip_prefix("||") {
        rest = after;
        let host: String = rest
            .chars()
            .take_while(|c| c.is_ascii_alphanumeric() || ".-_*".contains(*c))
            .collect();
        if !host.chars().any(|c| c.is_ascii_alphanumeric()) || !valid_domain(&host.replace('*', "x")) {
            return None;
        }
        host_length = host.len();
        // A block for a whole domain (`||host^`) takes a short pattern:
        // with ~1M of them WebKit compiles and matches the long one far
        // slower. An exception keeps the exact pattern, so it never lets
        // `allowed:x@tracker` through.
        domain_only = &rest[host_length..] == "^";
        prefix = if domain_only && !exception {
            "^[a-z]+://([^/?#]*[.@])?"
        } else {
            r"^[a-z][a-z0-9+.\-]*://([^/?#@]+@)?([^/:?#@]+\.)?"
        };
    } else if let Some(after) = rest.strip_prefix('|') {
        rest = after;
        prefix = "^";
    }
    let anchored_end = rest.ends_with('|');
    if anchored_end {
        rest = &rest[..rest.len() - 1];
    }
    if rest.is_empty() || rest.contains('|') {
        return None;
    }
    let trailing_separator = rest.ends_with('^');
    if trailing_separator {
        rest = &rest[..rest.len() - 1];
    }
    if !rest.chars().any(|c| c != '*' && c != '^') {
        return None;
    }
    let separator = r"[^A-Za-z0-9_.%\-]";
    let mut pattern = prefix.to_string();
    let mut wildcard = false;
    for (offset, character) in rest.chars().enumerate() {
        match character {
            '*' => {
                if !wildcard {
                    pattern += if offset < host_length { "[^/:?#@]*" } else { ".*" };
                }
            }
            '^' => pattern += separator,
            c => {
                if r"\.[]{}()+?$".contains(c) {
                    pattern.push('\\');
                }
                pattern.push(c);
            }
        }
        wildcard = character == '*';
    }
    let end = if anchored_end { "$" } else { "" };
    if domain_only {
        // An exception requires the path boundary even after a port, so
        // credentials cannot match.
        return Some(vec![pattern + if exception { "(:[0-9]+)?[/?#]" } else { "[/:]" }]);
    }
    // WebKit has no alternation. Other trailing separators match a boundary
    // character or the end of the URL.
    Some(if trailing_separator {
        vec![format!("{pattern}{separator}{end}"), pattern + "$"]
    } else {
        vec![pattern + end]
    })
}

/// A conservative subset: literal escapes, simple character classes and
/// quantifiers, and anchors at the ends only.
fn supported_regex(regex: &str) -> bool {
    thread_local! {
        static SUBSET: regex::Regex = {
            let atom = r"(?:\\[\\./\[\]{}()*+?$^\-|]|[^\[\]\\(){}|^$*+?]|\[\^?(?:[A-Za-z0-9_.:/?=&%#@]|-)+\])";
            regex::Regex::new(&format!(r"^\^?(?:{atom}[?+*]?)+\$?$")).expect("subset")
        };
    }
    regex.len() <= 512
        && SUBSET.with(|s| s.is_match(regex))
        && regex::Regex::new(regex).is_ok_and(|e| !e.is_match(""))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn single(input: &str) -> (Vec<Rule>, usize) {
        let r = convert(input);
        assert_eq!(r.chunks.len(), 1);
        (r.chunks.into_iter().next().unwrap_or_default(), r.skipped)
    }

    fn filters(rules: &[Rule]) -> Vec<regex::Regex> {
        rules
            .iter()
            .map(|r| regex::Regex::new(r["trigger"]["url-filter"].as_str().unwrap()).unwrap())
            .collect()
    }

    fn matches(patterns: &[regex::Regex], url: &str) -> bool {
        patterns.iter().any(|p| p.is_match(url))
    }

    fn action(rule: &Rule) -> &str {
        rule["action"]["type"].as_str().unwrap_or("")
    }

    #[test]
    fn domain_anchor_only_matches_the_host_and_its_subdomains() {
        let (rules, skipped) = single("||ads.example.com^");
        assert_eq!(skipped, 0);
        assert_eq!(rules.len(), 1);
        let p = filters(&rules);
        for url in [
            "https://ads.example.com/x",
            "https://sub.ads.example.com/",
            "http://ads.example.com/",
            "https://ads.example.com:8443/x",
            "wss://ads.example.com/socket",
        ] {
            assert!(matches(&p, url), "{url}");
        }
        for url in [
            "https://notads.example.com/",
            "https://ads.example.com.evil.test/",
            "https://example.com/ads.example.com/x",
            "https://ads.example.com@evil.test/",
        ] {
            assert!(!matches(&p, url), "{url}");
        }
        // A colon after the host pattern counts as a boundary even inside userinfo.
        assert!(matches(&p, "https://ads.example.com:123@evil.test/"));
        for url in [
            "https://user@ads.example.com/",
            "https://user:pw@sub.ads.example.com:8443/x",
            "https://a.b@ads.example.com/",
        ] {
            assert!(matches(&p, url), "credentials before the host must not hide it: {url}");
        }
        for url in [
            "https://user@notads.example.com/",
            "https://ads.example.com.evil.test@x.test/",
            "https://evil.test/?u=.ads.example.com/",
            "https://evil.test/@ads.example.com/",
        ] {
            assert!(!matches(&p, url), "{url}");
        }
    }

    #[test]
    fn domain_only_exception_never_reaches_into_credentials() {
        let (rules, _) = single("@@||good.example.com^");
        assert_eq!(rules.len(), 1);
        let p = filters(&rules);
        for url in [
            "https://good.example.com/",
            "https://sub.good.example.com:8443/x",
            "https://user@good.example.com/",
        ] {
            assert!(matches(&p, url), "{url}");
        }
        for url in [
            "https://good.example.com:123@tracker.test/",
            "https://good.example.com@tracker.test/",
            "https://notgood.example.com/",
            "https://good.example.com.tracker.test/",
        ] {
            assert!(!matches(&p, url), "{url}");
        }
    }

    #[test]
    fn domain_anchor_with_path_keeps_the_long_prefix() {
        let (rules, skipped) = single("||ads.example.com/path");
        assert_eq!(skipped, 0);
        assert_eq!(rules.len(), 1);
        assert_eq!(
            rules[0]["trigger"]["url-filter"],
            r"^[a-z][a-z0-9+.\-]*://([^/?#@]+@)?([^/:?#@]+\.)?ads\.example\.com/path"
        );
    }

    #[test]
    fn domain_only_pattern_is_short_and_has_no_alternation() {
        let (rules, skipped) = single("||ads.example.com^");
        assert_eq!(skipped, 0);
        let p = rules[0]["trigger"]["url-filter"].as_str().unwrap();
        assert!(!p.contains('|'));
        assert!(p.len() < 60);
    }

    #[test]
    fn network_options_and_exception_ordering() {
        let (rules, skipped) = single(
            "@@||example.com^$document\n@@safe.js$script\nblocked.js$third-party,script,match-case\nother$1p,xhr,important",
        );
        assert_eq!(skipped, 0);
        assert_eq!(
            rules.iter().map(action).collect::<Vec<_>>(),
            ["block", "block", "ignore-previous-rules", "ignore-previous-rules"]
        );
        let block = &rules[0]["trigger"];
        assert_eq!(block["load-type"], json!(["third-party"]));
        assert_eq!(block["resource-type"], json!(["script"]));
        assert_eq!(block["url-filter-is-case-sensitive"], json!(true));
        assert_eq!(rules[1]["trigger"]["load-type"], json!(["first-party"]));
        assert_eq!(rules[1]["trigger"]["resource-type"], json!(["fetch", "raw"]));
        let document = &rules[2]["trigger"];
        assert_eq!(document["url-filter"], ".*");
        let top: Vec<regex::Regex> = document["if-top-url"]
            .as_array()
            .unwrap()
            .iter()
            .map(|p| regex::Regex::new(p.as_str().unwrap()).unwrap())
            .collect();
        assert!(matches(&top, "https://www.example.com/"));
    }

    #[test]
    fn network_domain_options_and_cosmetics() {
        let (rules, skipped) = single(
            "resource$domain=example.com|news.test\nanother$domain=~example.com\n##.generic\n##.also-generic\na.com,b.com##.site\n~a.com##.outside",
        );
        assert_eq!(skipped, 0);
        assert_eq!(rules.len(), 5);
        assert_eq!(rules[0]["action"], json!({"type": "css-display-none", "selector": ".generic, .also-generic"}));
        assert_eq!(rules[1]["trigger"]["if-domain"], json!(["*a.com", "*b.com"]));
        assert_eq!(rules[2]["trigger"]["unless-domain"], json!(["*a.com"]));
        assert_eq!(rules[3]["trigger"]["if-domain"], json!(["*example.com", "*news.test"]));
        assert_eq!(rules[4]["trigger"]["unless-domain"], json!(["*example.com"]));
    }

    #[test]
    fn cosmetic_exceptions_run_before_network_rules() {
        let (rules, skipped) = single(
            "@@||site.test^$elemhide\n@@||site.test^$generichide\nsite.test##.site\n##.generic\nads.js",
        );
        assert_eq!(skipped, 0);
        assert_eq!(
            rules.iter().map(action).collect::<Vec<_>>(),
            ["css-display-none", "ignore-previous-rules", "css-display-none", "ignore-previous-rules", "block"]
        );
        assert!(rules[1]["trigger"].get("if-top-url").is_some());
        assert!(rules[3]["trigger"].get("if-top-url").is_some());
    }

    #[test]
    fn anchors_separators_wildcards_and_safe_regex() {
        let (rules, skipped) = single("|https://example.com/ads^*pixel.js|\n/asset[0-9]+\\.png$/");
        assert_eq!(skipped, 0);
        let p = filters(&rules);
        assert!(matches(&p[..1], "https://example.com/ads/a/pixel.js"));
        assert!(!matches(&p[..1], "https://example.com/adstuff/pixel.js"));
        assert!(!matches(&p[..1], "https://example.com/ads/a/pixel.js?x"));
        assert!(matches(&p[1..2], "https://example.com/asset20.png"));
    }

    #[test]
    fn comments_and_unsupported_lines() {
        let r = convert(
            "[Adblock Plus 2.0]\n! A comment\n\nsupported\na.com##+js(something)\na.com#?#.procedural\na.com##p:has-text(Example)\na.com##^script\na.com#@#.slot\nthing$redirect=noop\nthing$csp=none\nthing$removeparam=x\nthing$header=x\nthing$domain=a.com|~b.com\n/x|y/\n/x{4}/\n/\\d+/\n/\\btrack/\ncafé",
        );
        assert_eq!(r.chunks.len(), 1);
        assert_eq!(r.chunks[0].len(), 1);
        assert_eq!(r.skipped, 15);
    }

    #[test]
    fn overall_cap_counts_rules_beyond_eight_chunks_as_skipped() {
        let input = "@@allowed.js\n".repeat(149_999) + &"pixel.js\n".repeat(10);
        let r = convert(&input);
        assert_eq!(r.chunks.iter().map(Vec::len).collect::<Vec<_>>(), vec![150_000; 8]);
        assert_eq!(r.count, 150_007);
        assert_eq!(r.skipped, 2);
    }

    #[test]
    fn large_input_splits_into_chunks_with_the_same_exceptions() {
        let input = "##.generic\n@@||generic.invalid^$generichide\nsite.invalid##.specific\n@@||elements.invalid^$elemhide\n@@safe.js$script\n@@||document.invalid^$document\n".to_string()
            + &"||ads.example.invalid^\n".repeat(150_001);
        let r = convert(&input);
        assert_eq!(r.skipped, 0);
        assert_eq!(r.count, 150_007);
        assert_eq!(r.chunks.iter().map(Vec::len).collect::<Vec<_>>(), [150_000, 11]);
        let signatures: Vec<Vec<Value>> = r
            .chunks
            .iter()
            .map(|c| {
                c.iter()
                    .filter(|r| action(r) == "ignore-previous-rules")
                    .map(|r| {
                        r["trigger"]["if-top-url"]
                            .get(0)
                            .cloned()
                            .unwrap_or_else(|| r["trigger"]["url-filter"].clone())
                    })
                    .collect()
            })
            .collect();
        assert_eq!(signatures.iter().map(Vec::len).collect::<Vec<_>>(), [4, 4]);
        assert_eq!(signatures[0], signatures[1]);
        assert_eq!(
            r.chunks[0][..5].iter().map(action).collect::<Vec<_>>(),
            ["css-display-none", "ignore-previous-rules", "css-display-none", "ignore-previous-rules", "block"]
        );
        assert_eq!(
            r.chunks[1][..3].iter().map(action).collect::<Vec<_>>(),
            ["ignore-previous-rules", "ignore-previous-rules", "block"]
        );
    }

    /// The EasyList-like rules upstream compiles in WebKit (that half runs
    /// in tests/ with a real store): here, that none is skipped.
    #[test]
    fn easy_list_like_rules_convert_whole() {
        let (_, skipped) = single(
            "[Adblock Plus 2.0]\n||ads.example.com^$third-party,script,image\n|https://example.com/ads^*pixel.js|\n|https://example.com/slot^\n/asset[0-9]+\\.png$/\n/ping.js$xmlhttprequest,media,font,stylesheet,subdocument,popup,websocket,other,ping\npixel$domain=news.test|shop.test\npixel$domain=~news.test\n##.ads\n##div[data-ad]\nnews.test##.sponsor\n~shop.test##.promoted\n@@||news.test^$generichide\n@@||other.test^$elemhide\n@@||example.com^$document\n@@|https://ads.example.com/allowed.js|$script",
        );
        assert_eq!(skipped, 0);
    }
}
