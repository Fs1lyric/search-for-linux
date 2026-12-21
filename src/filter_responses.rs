//! Port of FilterResponses.swift: what your own filters' `redirect=` and
//! `redirect-rule=` say, as far as it is safe to say it.
//!
//! A redirect supplies a block. A redirect-rule only supplies a response for
//! an existing block. Neither lets a list supply code or a destination: the
//! only answers are the empty noop resources, given in the page (fetch and
//! XMLHttpRequest wrapped at document start) to same-origin requests on the
//! sites the rule is scoped to (shield.rs installs the script, #2473).

use crate::filter_rules::{self, Rule};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet, HashMap};

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
struct Resource {
    mime: String,
    body: String,
}

impl Resource {
    fn named(name: &str) -> Option<Resource> {
        let mime = match name {
            "noop.json" | "noopjson" => "application/json",
            "noop.txt" | "nooptext" => "text/plain",
            "noop.js" | "noopjs" | "abp-resource:blank-js" => "application/javascript",
            "noop.css" => "text/css",
            "noop.html" | "noopframe" => "text/html",
            _ => return None,
        };
        Some(Resource {
            mime: mime.into(),
            body: if mime == "application/json" { "{}".into() } else { String::new() },
        })
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
struct Target {
    patterns: Vec<String>,
    sensitive: bool,
    resource: Resource,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct FilterResponses {
    targets: BTreeMap<String, Vec<Target>>,
    common_exceptions: BTreeSet<String>,
    exceptions: BTreeMap<String, BTreeSet<String>>,
}

struct Directive {
    sites: BTreeSet<String>,
    target: Target,
    block: Option<String>,
}

#[derive(Default)]
pub struct Builder {
    directives: HashMap<String, Directive>,
    installed: BTreeSet<String>,
    conditional_rules: HashMap<String, Vec<String>>,
    exceptions: Vec<(String, Rule)>,
    site_count: usize,
}

fn matches(domain: &str, host: &str) -> bool {
    host == domain || host.ends_with(&format!(".{domain}"))
}

fn strings(v: &Rule) -> Option<Vec<String>> {
    v.as_array()
        .map(|a| a.iter().filter_map(|s| s.as_str().map(str::to_string)).collect())
}

/// The longest run, the first of equals (Swift's max(by:)).
fn longest<'a>(parts: impl Iterator<Item = &'a str>) -> String {
    let mut best: Option<&str> = None;
    for p in parts.filter(|p| !p.is_empty()) {
        if best.is_none_or(|b| b.chars().count() < p.chars().count()) {
            best = Some(p);
        }
    }
    best.map(str::to_lowercase).unwrap_or_default()
}

impl Builder {
    pub fn allow(&mut self, line: &str, trigger: &Rule) {
        if strings(&trigger["resource-type"]).is_some_and(|t| !t.iter().any(|x| x == "fetch")) {
            return;
        }
        let (pattern, _) = filter_rules::network_parts(&line[2..]);
        self.exceptions.push((pattern.to_string(), trigger.clone()));
    }

    pub fn consider(&mut self, line: &str) {
        if line.len() > 1024 || !line.contains("redirect") || self.directives.contains_key(line) {
            return;
        }
        let (pattern, options) = filter_rules::network_parts(line);
        let mut resource: Option<Resource> = None;
        let mut conditional = false;
        let mut domains: Option<BTreeSet<String>> = None;
        let mut sensitive = false;
        for option in &options {
            match option.as_str() {
                "xhr" | "xmlhttprequest" | "1p" | "~third-party" | "important" => {}
                "match-case" => sensitive = true,
                value if value.starts_with("domain=") => {
                    let hosts: Vec<&str> = value[7..].split('|').collect();
                    if domains.is_some() || !hosts.iter().all(|h| filter_rules::valid_domain(h)) {
                        return;
                    }
                    domains = Some(hosts.into_iter().map(str::to_string).collect());
                }
                value if value.starts_with("redirect=") || value.starts_with("redirect-rule=") => {
                    let name = value.split_once('=').map(|(_, n)| n).unwrap_or("");
                    if resource.is_some() {
                        return;
                    }
                    let Some(known) = Resource::named(name) else { return };
                    resource = Some(known);
                    conditional = value.starts_with("redirect-rule=");
                }
                _ => return,
            }
        }
        // Only the converter's generated patterns. No subscription regex,
        // wildcard host or unbounded sequence of wildcards.
        let Some(resource) = resource else { return };
        if (pattern.starts_with('/') && pattern.ends_with('/')) || pattern.matches('*').count() > 1 {
            return;
        }
        let Some(patterns) = filter_rules::patterns(pattern, false) else { return };
        let sites: BTreeSet<String> = if let Some(rest) = pattern.strip_prefix("||") {
            let host: String = rest.chars().take_while(|c| !"/^:|".contains(*c)).collect();
            if !filter_rules::valid_domain(&host) || !host.contains('.') {
                return;
            }
            let destination = host.to_lowercase();
            match &domains {
                // Intersect the page and destination scopes. Only
                // same-origin requests can use a local response.
                Some(domains) => domains
                    .iter()
                    .filter_map(|site| {
                        if matches(site, &destination) {
                            Some(destination.clone())
                        } else if matches(&destination, site) {
                            Some(site.clone())
                        } else {
                            None
                        }
                    })
                    .collect(),
                None => [destination].into(),
            }
        } else {
            match domains {
                Some(d) if pattern.starts_with('/') && pattern.len() > 1 && !pattern.contains('*') => d,
                _ => return,
            }
        };
        if sites.is_empty() || self.site_count + sites.len() > 256 {
            return;
        }
        self.site_count += sites.len();
        let target = Target { patterns, sensitive, resource };
        let scope = sites.iter().cloned().collect::<Vec<_>>().join("|");
        let scoped = format!("{pattern}$xhr,domain={scope}{}", if sensitive { ",match-case" } else { "" });
        let block = (!conditional).then(|| format!("{scoped},1p"));
        if conditional {
            self.conditional_rules.entry(pattern.to_string()).or_default().push(line.to_string());
        }
        self.directives.insert(line.to_string(), Directive { sites, target, block });
    }

    pub fn block_for(&self, line: &str) -> String {
        self.directives
            .get(line)
            .and_then(|d| d.block.clone())
            .unwrap_or_else(|| line.to_string())
    }

    /// Called only for rules actually admitted to a chunk, including when an
    /// ordinary block comes after its redirect-rule.
    pub fn installed(&mut self, line: &str, pattern: &str, rules: &[Rule]) {
        if self.directives.get(line).is_some_and(|d| d.block.is_some()) {
            self.installed.insert(line.to_string());
        }
        // Compare the actual WebKit trigger. Option order, XHR aliases and
        // additional resource types do not change the coverage.
        let Some(candidates) = self.conditional_rules.get(pattern) else { return };
        let Some(trigger) = rules.first().map(|r| &r["trigger"]) else { return };
        if strings(&trigger["resource-type"]).is_some_and(|t| !t.iter().any(|x| x == "fetch"))
            || strings(&trigger["load-type"]).is_some_and(|t| t.iter().any(|x| x == "third-party"))
            || trigger.get("unless-domain").is_some()
        {
            return;
        }
        let domains = strings(&trigger["if-domain"]);
        let case_sensitive = trigger["url-filter-is-case-sensitive"].as_bool() == Some(true);
        for candidate in candidates.clone() {
            let Some(rule) = self.directives.get(&candidate) else { continue };
            if !rule.target.sensitive && case_sensitive {
                continue;
            }
            if let Some(domains) = &domains
                && !rule
                    .sites
                    .iter()
                    .all(|host| domains.iter().any(|d| matches(d.trim_start_matches('*'), host)))
            {
                continue;
            }
            self.installed.insert(candidate);
        }
    }

    pub fn finish(self) -> (FilterResponses, usize) {
        let mut result = FilterResponses::default();
        let mut answered = 0;
        for line in &self.installed {
            let Some(directive) = self.directives.get(line) else { continue };
            if directive.block.is_none() {
                answered += 1;
            }
            for site in &directive.sites {
                result.targets.entry(site.clone()).or_default().push(directive.target.clone());
            }
        }
        for (pattern, trigger) in &self.exceptions {
            if result.targets.is_empty() {
                break;
            }
            result.except(pattern, trigger);
        }
        (result, answered)
    }
}

impl FilterResponses {
    /// Leave possible exceptions to WebKit. A necessary substring is enough
    /// to rule one out. A false positive here just keeps the native behavior.
    fn except(&mut self, filter: &str, trigger: &Rule) {
        let include = strings(&trigger["if-domain"]);
        let exclude = strings(&trigger["unless-domain"]);
        let mut pattern = filter;
        let mut domain: Option<String> = None;
        if let Some(rest) = pattern.strip_prefix("||") {
            pattern = rest;
            let host: String = pattern.chars().take_while(|c| !"/^*|:".contains(*c)).collect();
            if pattern[host.len()..].chars().next().is_some_and(|e| "/^:".contains(e)) {
                domain = Some(host.to_lowercase());
                pattern = &pattern[host.len()..];
            }
        }
        let literal = if filter.starts_with('/') && filter.ends_with('/') && filter.len() > 2 {
            // FilterRules admits only simple atoms without alternation.
            // Discard classes, escapes and optional atoms before picking a
            // required run. Never run a subscription regex in the page.
            thread_local! {
                static NOISE: regex::Regex = regex::Regex::new(r"\\.|\[[^\]]*\]|.[*?]").expect("noise");
            }
            let plain = NOISE.with(|n| n.replace_all(&filter[1..filter.len() - 1], " ").into_owned());
            longest(plain.split(|c: char| !c.is_alphanumeric()))
        } else {
            longest(pattern.split(|c: char| "*^|".contains(c)))
        };
        let unusable = literal.is_empty() || literal == "/" || literal.len() > 512;
        // Most lists have the same unscoped exceptions on every site. Keep
        // one copy in memory and in the startup manifest.
        if domain.is_none() && include.is_none() && exclude.is_none() {
            if unusable || self.common_exceptions.len() >= 256 {
                *self = FilterResponses::default();
            } else {
                self.common_exceptions.insert(literal);
            }
            return;
        }
        let hosts: Vec<String> = self.targets.keys().cloned().collect();
        for host in hosts {
            let overlaps = |site: &str| matches(site, &host) || matches(&host, site);
            if domain.as_deref().is_some_and(|d| !overlaps(d))
                || include.as_ref().is_some_and(|i| !i.iter().any(|d| overlaps(d.trim_start_matches('*'))))
                || exclude.as_ref().is_some_and(|e| e.iter().any(|d| matches(d.trim_start_matches('*'), &host)))
            {
                continue;
            }
            if unusable || self.exceptions.get(&host).is_some_and(|e| e.len() >= 256) {
                self.targets.remove(&host);
                self.exceptions.remove(&host);
            } else {
                self.exceptions.entry(host).or_default().insert(literal.clone());
            }
        }
    }

    pub fn is_empty(&self) -> bool {
        self.targets.is_empty()
    }

    /// The page script for a page on `host`, if a rule answers there.
    pub fn script(&self, host: &str) -> Option<String> {
        if self.targets.is_empty() || !filter_rules::valid_domain(host) {
            return None;
        }
        let mut scopes: Vec<&str> = Vec::new();
        let mut suffix = host;
        while !suffix.is_empty() {
            if self.targets.contains_key(suffix) {
                scopes.push(suffix);
            }
            match suffix.find('.') {
                Some(dot) => suffix = &suffix[dot + 1..],
                None => break,
            }
        }
        if scopes.is_empty() {
            return None;
        }
        let rules: Vec<&Target> = scopes.iter().flat_map(|s| self.targets[*s].iter()).collect();
        let mut allow: BTreeSet<&String> = self.common_exceptions.iter().collect();
        for s in &scopes {
            if let Some(e) = self.exceptions.get(*s) {
                allow.extend(e.iter());
            }
        }
        let data = serde_json::to_string(&rules).ok()?;
        let excluded = serde_json::to_string(&allow).ok()?;
        Some(SCRIPT.replace("{{host}}", host).replace("{{rules}}", &data).replace("{{allow}}", &excluded))
    }
}

const SCRIPT: &str = r#"(() => {
  if (location.hostname !== '{{host}}' || !/^https?:$/.test(location.protocol) || window !== top) return;
  const rules = {{rules}};
  const allow = {{allow}};
  for (const rule of rules) {
    rule.patterns = rule.patterns.map(p => new RegExp(p, rule.sensitive ? '' : 'i'));
  }
  let active = true;
  addEventListener('pagehide', () => { active = false; }, { once: true });
  addEventListener('search-disable-filter-responses', () => { active = false; }, { once: true });

  function match(input) {
    if (!active || (typeof input !== 'string' && !(input instanceof URL))) return;
    let url;
    try { url = new URL(input, document.baseURI); } catch { return; }
    if (url.protocol !== location.protocol || url.origin !== location.origin || url.username || url.password) return;
    url.hash = '';
    let resource;
    for (const rule of rules) {
      if (!rule.patterns.some(p => p.test(url.href))) continue;
      if (resource && resource.mime !== rule.resource.mime) return;
      resource = rule.resource;
    }
    if (!resource) return;
    const urls = (location.href + ' ' + url.href).toLowerCase();
    if (!allow.some(literal => urls.includes(literal))) return resource;
  }

  const original = window.fetch;
  window.fetch = function fetch(input, init) {
    const resource = match(input instanceof Request ? input.url : input);
    if (!resource) return Reflect.apply(original, this, arguments);
    let request;
    try { request = new Request(input, init); } catch (error) { return Promise.reject(error); }
    if (request.signal.aborted) return Promise.reject(request.signal.reason);
    const body = request.method === 'HEAD' ? null : resource.body;
    return Promise.resolve(new Response(body, {headers: {'Content-Type': resource.mime}}));
  };

  // Let WebKit handle XHR parsing, cancellation, events and CSP.
  const open = XMLHttpRequest.prototype.open;
  XMLHttpRequest.prototype.open = function(method, url, ...rest) {
    const resource = match(url);
    if (!resource || rest.length > 1) return Reflect.apply(open, this, arguments);
    const local = 'data:' + resource.mime + ',' + encodeURIComponent(resource.body);
    return Reflect.apply(open, this, [method, local, ...rest]);
  };
})();
"#;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::filter_rules::convert;
    use serde_json::json;

    const RULES: &str = "||alpha.example/events/$xhr,redirect=noopjson
||alpha.example/events/
/record?kind=sample$xmlhttprequest
/record?kind=sample$redirect=noopjson,domain=alpha.example|beta.example,xmlhttprequest
@@||alpha.example/events/keep$xhr
@@||other.example/events/
@@/record?kind=sample$domain=beta.example
@@||alpha.example/account$document";

    #[test]
    fn only_supported_scoped_rules_qualify() {
        let result = convert(RULES);
        assert_eq!(result.skipped, 0);
        let r = result.responses;
        assert!(r.script("alpha.example").is_some());
        assert!(r.script("beta.example").is_some());
        assert!(r.script("notalpha.example").is_none());
        assert!(r.script("other.example").is_none());
        for text in [
            "||alpha.example/events/",
            "||alpha.example/events/$xhr,redirect=https://other.example",
            "||alpha.example/events/$script,redirect=noopjs",
            "||alpha.example/events/$xhr,redirect=noopjson,redirect=nooptext",
            "||alpha.example/a*b*c$xhr,redirect=noopjson",
            "||alpha.example/events/$image\n||alpha.example/events/$xhr,redirect-rule=noopjson",
            "||alpha.example/events/$xhr,redirect-rule=noopjson",
            "/record*send\n/record*send$xhr,redirect=noopjson,domain=alpha.example",
            "/record\n/record$xhr,redirect=noopjson",
            "/record\n/record$xhr,redirect=noopjson,domain=alpha.example,third-party",
            "/record\n/record$xhr,redirect=noopjson,domain=alpha.example|~beta.example",
        ] {
            assert!(convert(text).responses.script("alpha.example").is_none(), "{text}");
        }
    }

    #[test]
    fn redirect_supplies_a_block_and_conditional_redirect_needs_one() {
        let direct = convert("||alpha.example/events/$redirect=noop.json");
        assert_eq!(direct.count, 1);
        assert_eq!(direct.skipped, 0);
        let rule = &direct.chunks[0][0];
        let trigger = &rule["trigger"];
        assert_eq!(trigger["resource-type"], json!(["fetch", "raw"]));
        assert_eq!(trigger["load-type"], json!(["first-party"]));
        assert_eq!(trigger["if-domain"], json!(["*alpha.example"]));
        assert_eq!(rule["action"], json!({"type": "block"}));
        assert!(direct.responses.script("sub.alpha.example").is_some());
        let conditional = "||alpha.example/events/$xhr,redirect-rule=nooptext";
        let block = "||alpha.example/events/$xmlhttprequest";
        for input in [format!("{conditional}\n{block}"), format!("{block}\n{conditional}")] {
            let r = convert(&input);
            assert_eq!(r.count, 1);
            assert_eq!(r.skipped, 0);
            assert!(r.responses.script("alpha.example").is_some());
        }
        let scoped = "||alpha.example/events/$domain=alpha.example,xmlhttprequest,1p";
        assert!(convert(&format!("{scoped}\n{conditional}")).responses.script("alpha.example").is_some());
        for narrower in ["3p", "image", "match-case", "domain=beta.example"] {
            let r = convert(&format!("||alpha.example/events/${narrower}\n{conditional}"));
            assert!(r.responses.script("alpha.example").is_none(), "{narrower}");
        }
        let alone = convert(conditional);
        assert!(alone.chunks.is_empty());
        assert_eq!(alone.skipped, 1);
        assert!(alone.responses.script("alpha.example").is_none());
    }

    #[test]
    fn exceptions_can_exclude_one_site_or_the_whole_pair() {
        let pair = "/log$xhr,redirect=noopjson,domain=alpha.example|beta.example\n/log$xhr";
        let allow = convert(&format!("{pair}\n@@||alpha.example^$document")).responses;
        assert!(allow.script("alpha.example").is_none());
        assert!(allow.script("beta.example").is_some());
        let both = convert(&format!("{pair}\n@@/^[a-z]+:/$xhr"));
        assert!(both.responses.script("alpha.example").is_none());
        assert!(both.responses.script("beta.example").is_none());
        assert_eq!(both.skipped, 0);
    }

    /// The resources each name answers with, and a conflict answering none
    /// (upstream runs these in a page; tests/ does that half here).
    #[test]
    fn resources_by_name_and_the_script_filled_in() {
        let r = convert(
            "||alpha.example/api/*/result^$xhr,redirect=noopjson\n||alpha.example/note|$xhr,redirect=noop.txt,match-case\n||alpha.example/lib$xhr,redirect=noopjs\n||alpha.example/style$xhr,redirect=noop.css\n||alpha.example/frame$xhr,redirect=noopframe\n||alpha.example/conflict$xhr,redirect=nooptext\n||alpha.example/conflict$xhr,redirect=noopjson\n@@||alpha.example/api/keep/$xhr",
        );
        assert_eq!(r.skipped, 0);
        let s = r.responses.script("sub.alpha.example").unwrap();
        assert!(!s.contains("{{"));
        assert!(s.contains("location.hostname !== 'sub.alpha.example'"));
        for mime in ["application/json", "text/plain", "application/javascript", "text/css", "text/html"] {
            assert!(s.contains(mime), "{mime}");
        }
        assert!(s.contains(r#""/api/keep/""#), "the exception's literal is allowed: {s}");
        // The manifest keeps it across a restart.
        let back: FilterResponses = serde_json::from_str(&serde_json::to_string(&r.responses).unwrap()).unwrap();
        assert_eq!(back, r.responses);
    }
}
