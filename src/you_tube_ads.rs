//! Port of YouTubeAds.swift: YouTube's ads taken out of what the page reads,
//! and the few that get through skipped. The scripts are upstream's own
//! (assets/js/YouTubeAds.*.js, copied by upstream-map/js_extract.py).

use serde_json::{Value, json};

pub const HOSTS: [&str; 6] = [
    "youtube.com",
    "www.youtube.com",
    "m.youtube.com",
    "music.youtube.com",
    "youtube-nocookie.com",
    "www.youtube-nocookie.com",
];

pub const PATHS: [&str; 6] = [
    "/api/stats/ads",
    "/pagead/",
    "/ptracking",
    "/get_midroll_info",
    "/youtubei/v1/player/ad_break",
    "/pcs/activeview",
];

pub const STAND_IN_PATTERN: &str = r"/^https?:\/\/(?:googleads\.g\.doubleclick\.net\/pagead\/id|(?:[^\/]+\.)?youtube\.com(?:\/api\/stats\/ads|\/pagead\/|\/ptracking|\/api\/stats\/qoe\?.*adformat=))/";

const PAGE: &str = include_str!("../assets/js/YouTubeAds.page.js");
const SKIPPER: &str = include_str!("../assets/js/YouTubeAds.skipper.js");

pub fn hosts_this_run() -> Vec<String> {
    let mut h: Vec<String> = HOSTS.iter().map(|s| s.to_string()).collect();
    if crate::store::testing() {
        h.extend(crate::store::settings().strings("test.youtubeHosts"));
    }
    h
}

pub fn host_list(hosts: &[String]) -> String {
    serde_json::to_string(hosts).unwrap_or_else(|_| "[]".into())
}

pub fn filter(path: &str) -> String {
    format!(
        r"^https?://([^/]+\.)?youtube\.com{}",
        path.replace('.', r"\.")
    )
}

/// The page-world script (strips ad fields from what YouTube parses).
pub fn page(hosts: &[String]) -> String {
    PAGE.replace("{{hostList(hosts)}}", &host_list(hosts))
        .replace("{{standInPattern}}", STAND_IN_PATTERN)
}

/// Search's own-world script (skips an ad that still plays).
pub fn skipper(hosts: &[String]) -> String {
    SKIPPER.replace("{{hostList(hosts)}}", &host_list(hosts))
}

/// The scripts for a page, unless the shield is off there.
pub fn scripts(site: Option<&str>) -> Vec<webkit6::UserScript> {
    if !crate::shield::enabled() || crate::shield::is_paused(site) {
        return vec![];
    }
    let hosts = hosts_this_run();
    vec![
        webkit6::UserScript::new(
            &page(&hosts),
            webkit6::UserContentInjectedFrames::AllFrames,
            webkit6::UserScriptInjectionTime::Start,
            &[],
            &[],
        ),
        webkit6::UserScript::for_world(
            &skipper(&hosts),
            webkit6::UserContentInjectedFrames::AllFrames,
            webkit6::UserScriptInjectionTime::Start,
            crate::web::WORLD,
            &[],
            &[],
        ),
    ]
}

pub fn rules() -> Vec<Value> {
    let mut rules: Vec<Value> = PATHS
        .iter()
        .map(|p| json!({"trigger": {"url-filter": filter(p)}, "action": {"type": "block"}}))
        .collect();
    rules.push(json!({"trigger": {"url-filter": r"^https?://([^/]+\.)?youtube\.com/api/stats/qoe\?.*adformat="}, "action": {"type": "block"}}));
    let youtube = ["*youtube.com", "*youtube-nocookie.com"];
    for f in [
        r"^https?://([^/]+\.)?google\.com/pagead/",
        r"^https?://imasdk\.googleapis\.com/",
    ] {
        rules.push(json!({"trigger": {"url-filter": f, "if-domain": youtube}, "action": {"type": "block"}}));
    }
    rules.push(json!({"trigger": {"url-filter": r"^https?://static\.doubleclick\.net/instream/ad_status\.js", "if-domain": youtube}, "action": {"type": "ignore-previous-rules"}}));
    rules
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scripts_are_filled_in() {
        let h = vec!["youtube.com".to_string()];
        let p = page(&h);
        assert!(!p.contains("{{"), "every hole filled");
        assert!(p.contains(r#"["youtube.com"]"#));
        assert!(!skipper(&h).contains("{{"));
        assert_eq!(
            filter("/pagead/"),
            r"^https?://([^/]+\.)?youtube\.com/pagead/"
        );
        assert_eq!(rules().len(), 10);
    }
}
