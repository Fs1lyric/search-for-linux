//! Port of History.swift: where you have been, and what the field offers
//! from it.
//!
//! The file is upstream's `history.json`: a list of visits, each with its
//! address, identity key, title, count and last time (seconds since 2001).

use crate::{address, fuzzy, session, store};
use serde::{Deserialize, Serialize};
use std::cell::RefCell;
use std::collections::{HashMap, HashSet};

pub const MOST_VISITS: i64 = 1_000_000_000;
pub const CAP: usize = 2_000;
pub const SLACK: usize = 250;
const FADING: f64 = 30.0 * 86_400.0;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
struct Visit {
    url: String,
    key: String,
    title: String,
    count: i64,
    last: f64,
}

#[derive(Clone, Debug)]
struct PageText {
    address: String,
    searchable: String,
    host: String,
    homepage: bool,
    findable: String,
    trail: Vec<String>,
    weight: f64,
}

/// What the field offers under what is typed.
#[derive(Clone, Debug, PartialEq)]
pub struct Suggestion {
    pub key: String,
    pub title: String,
    pub url: String,
    pub kind: Kind,
    pub tab: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Kind {
    Open,
    Visited,
    Bookmark,
    Known,
    Search,
    Suggested,
    Searched,
    Elsewhere,
    Command(crate::address_commands::AddressCommand),
}

impl Kind {
    pub fn is_place(&self) -> bool {
        matches!(
            self,
            Kind::Open
                | Kind::Visited
                | Kind::Bookmark
                | Kind::Known
                | Kind::Searched
                | Kind::Elsewhere
        )
    }
}

impl Suggestion {
    /// Whether this row may be picked while typing, for Settings › Browsing ›
    /// Return takes the top suggestion (Suggestion.canBePickedWhileTyping):
    /// only a place, only with no grey ending after the caret, and never
    /// when what is typed is itself an address — that goes where it says.
    pub fn can_be_picked_while_typing(&self, typed: &str, ending: Option<&str>) -> bool {
        ending.is_none() && self.kind.is_place() && crate::address::url(typed).is_none()
    }
}

/// A row of the History panel.
#[derive(Clone, Debug, PartialEq)]
pub struct Trace {
    pub key: String,
    pub address: String,
    pub title: String,
    pub url: String,
    pub last: f64,
    pub count: i64,
}

pub struct History {
    file: std::path::PathBuf,
    visits: HashMap<String, Visit>,
    page_text: HashMap<String, PageText>,
    weights: HashMap<String, f64>,
    visited_hosts: HashSet<String>,
    epoch: f64,
}

/// A page's identity: scheme and host lower-cased, no user, password or
/// fragment, an empty path as "/".
pub fn identity(url: &str) -> String {
    let Ok(mut u) = url::Url::parse(url) else {
        return url.to_string();
    };
    let _ = u.set_username("");
    let _ = u.set_password(None);
    u.set_fragment(None);
    u.to_string()
}

/// The address without a user or password in it.
pub fn kept(url: &str) -> Option<String> {
    let mut u = url::Url::parse(url).ok()?;
    if u.username().is_empty() && u.password().is_none() {
        return Some(url.to_string());
    }
    let _ = u.set_username("");
    let _ = u.set_password(None);
    Some(u.to_string())
}

fn is_web(url: &str) -> bool {
    url::Url::parse(url).is_ok_and(|u| matches!(u.scheme(), "http" | "https"))
}

pub fn stripped(a: &str) -> String {
    let mut t = a.trim().to_lowercase();
    for s in ["https://", "http://"] {
        if let Some(r) = t.strip_prefix(s) {
            t = r.to_string();
        }
    }
    if let Some(r) = t.strip_prefix("www.") {
        t = r.to_string();
    }
    t
}

fn trail(searchable: &str) -> Vec<String> {
    let own = searchable.strip_suffix('/').unwrap_or(searchable);
    let path_end = own.find(['?', '#']).unwrap_or(own.len());
    let path = &own[..path_end];
    let mut t: Vec<String> = path
        .char_indices()
        .filter(|(_, c)| *c == '/')
        .map(|(i, _)| path[..i].to_string())
        .collect();
    if path_end < own.len() {
        t.push(path.to_string());
    }
    t.push(own.to_string());
    t
}

fn search_text(title: &str, searchable: &str) -> String {
    format!("{} {}", title.to_lowercase(), searchable)
}

fn page_text(url: &str, title: &str) -> PageText {
    let mut shown = url.to_string();
    if let Ok(mut u) = url::Url::parse(url) {
        u.set_fragment(None);
        shown = u.to_string();
    }
    let addr = address::editable(&shown);
    let searchable = stripped(&addr);
    let parsed = url::Url::parse(&shown).ok();
    let host = parsed
        .as_ref()
        .and_then(|u| u.host_str())
        .unwrap_or("")
        .to_lowercase();
    let bare = host.strip_prefix("www.").unwrap_or(&host).to_string();
    let path = parsed
        .as_ref()
        .map(|u| u.path().to_string())
        .unwrap_or_default();
    PageText {
        address: addr,
        findable: search_text(title, &searchable),
        trail: trail(&searchable),
        searchable,
        host: bare,
        homepage: path.is_empty() || path == "/",
        weight: 0.0,
    }
}

fn homepage(url: &str) -> Option<String> {
    let mut u = url::Url::parse(url).ok()?;
    let _ = u.set_username("");
    let _ = u.set_password(None);
    u.set_path("/");
    u.set_query(None);
    u.set_fragment(None);
    Some(u.to_string())
}

fn score(v: &Visit, now: f64) -> f64 {
    let days = ((now - v.last) / 86_400.0).max(0.0);
    v.count as f64 * (-days / 30.0).exp()
}

fn holds(words: &[Vec<u8>], findable: &str) -> bool {
    words
        .iter()
        .all(|w| fuzzy::contains(findable.as_bytes(), w))
}

fn fit(needle: &[u8], words: &[Vec<u8>], address: &str, findable: &str) -> Option<f64> {
    let text = address.as_bytes();
    if text.starts_with(needle) {
        return Some(4.0);
    }
    let end = text
        .iter()
        .position(|b| matches!(b, b'/' | b'?' | b'#'))
        .unwrap_or(text.len());
    if fuzzy::starts_word(needle, &text[..end]) {
        return Some(3.0);
    }
    if needle.len() < 3 {
        return None;
    }
    Some(
        if words
            .iter()
            .all(|w| fuzzy::starts_word(w, findable.as_bytes()))
        {
            2.0
        } else {
            1.0
        },
    )
}

impl History {
    pub fn at(file: std::path::PathBuf) -> History {
        let mut h = History {
            file,
            visits: HashMap::new(),
            page_text: HashMap::new(),
            weights: HashMap::new(),
            visited_hosts: HashSet::new(),
            epoch: session::now(),
        };
        h.load();
        h
    }

    fn load(&mut self) {
        let Ok(data) = std::fs::read(&self.file) else {
            return;
        };
        let Ok(list) = serde_json::from_slice::<Vec<Visit>>(&data) else {
            store::quarantine(&self.file);
            return;
        };
        for mut v in list {
            v.count = v.count.clamp(0, MOST_VISITS);
            if let Some(clean) = kept(&v.url) {
                v.url = clean;
            }
            v.key = identity(&v.url);
            match self.visits.get_mut(&v.key) {
                Some(old) => {
                    old.count = (old.count + v.count).min(MOST_VISITS);
                    if v.last > old.last {
                        old.last = v.last;
                        old.url = v.url.clone();
                    }
                    if old.title.is_empty() {
                        old.title = v.title.clone();
                    }
                }
                None => {
                    self.visits.insert(v.key.clone(), v);
                }
            }
        }
        let all: Vec<Visit> = self.visits.values().cloned().collect();
        for v in all {
            self.remember(&v);
        }
    }

    fn weight(&self, v: &Visit) -> f64 {
        v.count as f64 * ((v.last - self.epoch) / FADING).exp()
    }

    fn credit(&mut self, text: &PageText, by: f64) {
        for p in &text.trail {
            let had = *self.weights.get(p).unwrap_or(&0.0);
            let now = had + by;
            if now > had * 1e-9 {
                self.weights.insert(p.clone(), now);
            } else {
                self.weights.remove(p);
            }
        }
    }

    fn remember(&mut self, v: &Visit) {
        let mut text = page_text(&v.url, &v.title);
        text.weight = self.weight(v);
        if let Some(old) = self.page_text.get(&v.key).cloned() {
            self.credit(&old, -old.weight);
        }
        self.credit(&text.clone(), text.weight);
        if !text.host.is_empty() {
            self.visited_hosts.insert(text.host.clone());
        }
        self.page_text.insert(v.key.clone(), text);
    }

    /// A page was visited.
    pub fn record(&mut self, url: &str, title: &str) {
        if !is_web(url) {
            return;
        }
        let Some(url) = kept(url) else { return };
        let key = identity(&url);
        if key.is_empty() {
            return;
        }
        let now = session::now();
        if !page_text(&url, "").homepage
            && let Some(home_url) = homepage(&url)
        {
            let root = identity(&home_url);
            let mut home = self.visits.get(&root).cloned().unwrap_or(Visit {
                url: home_url.clone(),
                key: root.clone(),
                title: String::new(),
                count: 0,
                last: now,
            });
            home.count = (home.count + 1).min(MOST_VISITS);
            home.last = now;
            self.visits.insert(root, home.clone());
            self.remember(&home);
        }
        let seen = match self.visits.get(&key).cloned() {
            Some(mut s) => {
                s.count = (s.count + 1).min(MOST_VISITS);
                s.last = now;
                s.url = url.clone();
                if !title.is_empty() {
                    s.title = title.to_string();
                }
                s
            }
            None => Visit {
                url: url.clone(),
                key: key.clone(),
                title: title.to_string(),
                count: 1,
                last: now,
            },
        };
        self.visits.insert(key, seen.clone());
        self.remember(&seen);
        self.prune();
        self.save();
    }

    /// A visit brought in from another browser: its count and time kept,
    /// never fewer than are here already.
    pub fn take(&mut self, url: &str, title: &str, count: i64, last: f64) {
        if !is_web(url) {
            return;
        }
        let Some(url) = kept(url) else { return };
        let key = identity(&url);
        let v = match self.visits.get(&key).cloned() {
            Some(mut s) => {
                s.count = s.count.max(count).min(MOST_VISITS);
                if last > s.last {
                    s.last = last;
                }
                if s.title.is_empty() {
                    s.title = title.to_string();
                }
                s
            }
            None => Visit {
                url: url.clone(),
                key: key.clone(),
                title: title.to_string(),
                count: count.clamp(0, MOST_VISITS),
                last,
            },
        };
        self.visits.insert(key, v.clone());
        self.remember(&v);
    }

    /// After a bring-over: pruned once and written once.
    pub fn settle(&mut self) {
        self.prune();
        self.save();
    }

    /// A page's title arrived after its visit was recorded.
    pub fn retitle(&mut self, url: &str, title: &str) {
        let key = identity(url);
        let Some(v) = self.visits.get_mut(&key) else {
            return;
        };
        if title.is_empty() || v.title == title {
            return;
        }
        v.title = title.to_string();
        if let Some(text) = self.page_text.get_mut(&key) {
            // A title changes the terms, not the URL or its visit weight.
            text.findable = search_text(title, &text.searchable);
        } else {
            let visit = v.clone();
            self.remember(&visit);
        }
        self.save();
    }

    fn prune(&mut self) {
        if self.visits.len() <= CAP + SLACK {
            return;
        }
        let now = session::now();
        let mut by_last: Vec<&Visit> = self.visits.values().collect();
        by_last.sort_by(|a, b| b.last.total_cmp(&a.last));
        let mut kept: HashSet<String> = by_last.iter().take(SLACK).map(|v| v.key.clone()).collect();
        let mut rest: Vec<&Visit> = self
            .visits
            .values()
            .filter(|v| !kept.contains(&v.key))
            .collect();
        rest.sort_by(|a, b| score(b, now).total_cmp(&score(a, now)));
        kept.extend(rest.iter().take(CAP - SLACK).map(|v| v.key.clone()));
        let dropped: Vec<String> = self
            .visits
            .keys()
            .filter(|k| !kept.contains(*k))
            .cloned()
            .collect();
        self.visits.retain(|k, _| kept.contains(k));
        for k in dropped {
            if let Some(old) = self.page_text.remove(&k) {
                self.credit(&old, -old.weight);
            }
        }
        self.visited_hosts = self
            .page_text
            .values()
            .map(|t| t.host.clone())
            .filter(|h| !h.is_empty())
            .collect();
    }

    fn save(&self) {
        let list: Vec<Visit> = self.visits.values().cloned().collect();
        store::Disk::write(self.file.clone(), false, move || {
            serde_json::to_vec(&list).ok()
        });
    }

    /// Everything: forgets every visit.
    pub fn forget_all(&mut self) {
        self.visits.clear();
        self.page_text.clear();
        self.weights.clear();
        self.visited_hosts.clear();
        self.save();
    }

    pub fn forget(&mut self, key: &str) {
        self.visits.remove(key);
        if let Some(old) = self.page_text.remove(key) {
            self.credit(&old, -old.weight);
        }
        self.save();
    }

    /// The eight newest pages, for the empty field.
    pub fn recent(&self) -> Vec<Trace> {
        let mut v: Vec<&Visit> = self
            .visits
            .values()
            .filter(|v| {
                !(v.title.is_empty() && self.page_text.get(&v.key).is_some_and(|t| t.homepage))
            })
            .collect();
        v.sort_by(|a, b| b.last.total_cmp(&a.last));
        v.into_iter().take(8).map(|v| self.trace(v)).collect()
    }

    fn trace(&self, v: &Visit) -> Trace {
        Trace {
            key: v.key.clone(),
            address: self
                .page_text
                .get(&v.key)
                .map(|t| t.address.clone())
                .unwrap_or_else(|| v.key.clone()),
            title: v.title.clone(),
            url: v.url.clone(),
            last: v.last,
            count: v.count,
        }
    }

    /// The History panel's rows, newest first, matching what is typed.
    pub fn everything(&self, typed: &str) -> Vec<Trace> {
        let needle = typed.trim().to_lowercase();
        let mut v: Vec<&Visit> = self
            .visits
            .values()
            .filter(|v| {
                needle.is_empty()
                    || self
                        .page_text
                        .get(&v.key)
                        .is_some_and(|t| t.findable.contains(&needle))
            })
            .collect();
        v.sort_by(|a, b| b.last.total_cmp(&a.last));
        v.into_iter().map(|v| self.trace(v)).collect()
    }

    /// Pages that fit what is typed, best first.
    pub fn suggestions(&self, typed: &str, limit: usize) -> Vec<Suggestion> {
        let needle = stripped(typed);
        if needle.is_empty() {
            return vec![];
        }
        let bytes = needle.as_bytes().to_vec();
        let words: Vec<Vec<u8>> = needle
            .split_whitespace()
            .map(|w| w.as_bytes().to_vec())
            .collect();
        let fade = (-(session::now() - self.epoch) / FADING).exp();
        let mut best: Vec<(Suggestion, f64)> = vec![];
        let ahead = |score: f64, key: &str, other: &(Suggestion, f64)| {
            if score == other.1 {
                key.len() < other.0.key.len()
            } else {
                score > other.1
            }
        };
        let offer = |s: Suggestion, score: f64, best: &mut Vec<(Suggestion, f64)>| {
            if best.len() == limit && best.last().is_some_and(|l| !ahead(score, &s.key, l)) {
                return;
            }
            if best.iter().any(|b| b.0.key == s.key) {
                return;
            }
            let at = best
                .iter()
                .position(|o| ahead(score, &s.key, o))
                .unwrap_or(best.len());
            best.insert(at, (s, score));
            best.truncate(limit);
        };
        let visited = |v: &Visit, t: &PageText, fit: f64| {
            let popularity = (t
                .trail
                .last()
                .and_then(|k| self.weights.get(k))
                .copied()
                .unwrap_or(0.0)
                * fade)
                .max(0.0);
            (
                Suggestion {
                    key: t.address.clone(),
                    title: v.title.clone(),
                    url: v.url.clone(),
                    kind: Kind::Visited,
                    tab: None,
                },
                fit * (2.0 + popularity).ln(),
            )
        };
        for (key, t) in &self.page_text {
            if !holds(&words, &t.findable) {
                continue;
            }
            let (Some(f), Some(v)) = (
                fit(&bytes, &words, &t.searchable, &t.findable),
                self.visits.get(key),
            ) else {
                continue;
            };
            let (s, sc) = visited(v, t, f);
            offer(s, sc, &mut best);
        }
        if best.len() < limit && needle.chars().count() >= 3 {
            for (key, t) in &self.page_text {
                if fuzzy::matches(&words, &t.findable) != Some(0) {
                    continue;
                }
                if let Some(v) = self.visits.get(key) {
                    let (s, sc) = visited(v, t, 1.0);
                    offer(s, sc, &mut best);
                }
            }
        }
        best.into_iter().map(|b| b.0).collect()
    }

    /// How often each site has been visited, for site search to weigh one
    /// against another (SiteSearch.match): every page on its host and the
    /// host's subdomains, or under its path for one like google.com/maps —
    /// so a site counts at least as often as any part of it.
    pub fn visits(&self, sites: &[String]) -> HashMap<String, i64> {
        let wanted: Vec<(String, String, String)> = sites
            .iter()
            .map(|site| {
                let lower = site.to_lowercase();
                let bare = lower.strip_prefix("www.").unwrap_or(&lower).to_string();
                let host = bare.split('/').next().unwrap_or(&bare).to_string();
                let path = bare[host.len()..].to_string();
                (site.clone(), host, path)
            })
            .collect();
        let mut counts: HashMap<String, i64> = HashMap::new();
        for visit in self.visits.values() {
            let Some(text) = self.page_text.get(&visit.key) else {
                continue;
            };
            for (site, host, path) in &wanted {
                if !(text.host == *host || text.host.ends_with(&format!(".{host}"))) {
                    continue;
                }
                if !path.is_empty() {
                    let under = format!("{host}{path}");
                    if !text.searchable.starts_with(&under) {
                        continue;
                    }
                    let rest = &text.searchable[under.len()..];
                    if !rest.chars().next().is_none_or(|c| "/?#".contains(c)) {
                        continue;
                    }
                }
                let c = counts.entry(site.clone()).or_insert(0);
                *c = (*c + visit.count).min(MOST_VISITS);
            }
        }
        counts
    }

    /// The rest of an address the first suggestion would finish what is
    /// typed with, shown after the caret.
    pub fn completion(typed: &str, options: &[Suggestion]) -> Option<String> {
        if typed.is_empty() {
            return None;
        }
        let single = typed.chars().count() == 1;
        if single && options.first().is_some_and(|o| o.kind != Kind::Visited) {
            return None;
        }
        let take = if single { 1 } else { options.len() };
        for option in options.iter().take(take) {
            let mut endings = vec![(option.key.clone(), identity(&option.url))];
            if option.key.to_lowercase().starts_with("www.")
                && let Ok(mut u) = url::Url::parse(&option.url)
                && let Some(h) = u
                    .host_str()
                    .map(String::from)
                    .filter(|h| h.to_lowercase().starts_with("www."))
            {
                let _ = u.set_host(Some(&h[4..]));
                endings.push((option.key[4..].to_string(), identity(u.as_str())));
            }
            for (key, target) in endings {
                if key.len() < typed.len() || !key.is_char_boundary(typed.len()) {
                    continue;
                }
                if single && key.contains(['/', '?', '#']) {
                    continue;
                }
                if !key[..typed.len()].eq_ignore_ascii_case(typed) {
                    continue;
                }
                let rest = &key[typed.len()..];
                let Some(done) = address::url(&format!("{typed}{rest}")) else {
                    continue;
                };
                if identity(&done) != target {
                    continue;
                }
                return (!rest.is_empty()).then(|| rest.to_string());
            }
        }
        None
    }
}

thread_local! {
    /// One history per profile, read on first use (Profiles.histories).
    static SHARED: RefCell<HashMap<String, History>> = RefCell::new(HashMap::new());
}

/// Profiles.history(_:): a profile's history. Personal's is history.json,
/// as it always was; another's is a file of its own.
pub fn of<R>(profile: &str, f: impl FnOnce(&mut History) -> R) -> R {
    let name = if profile == crate::profiles::PERSONAL_ID {
        "history.json".to_string()
    } else {
        format!("history-{profile}.json")
    };
    SHARED.with(|h| {
        let mut h = h.borrow_mut();
        let h = h
            .entry(profile.to_string())
            .or_insert_with(|| History::at(store::file(&name)));
        f(h)
    })
}

/// The history of the window in front's profile, read on first use.
pub fn with<R>(f: impl FnOnce(&mut History) -> R) -> R {
    of(&crate::profiles::here(), f)
}

/// Quitting: every history made so far, written now
/// (Profiles.flushHistories).
pub fn flush_all() {
    SHARED.with(|h| {
        for history in h.borrow_mut().values_mut() {
            history.settle();
        }
    });
}

/// Its profile deleted: the history goes with it (History.retire).
pub fn retire(profile: &str) {
    let gone = SHARED.with(|h| h.borrow_mut().remove(profile));
    if let Some(mut gone) = gone {
        gone.forget_all();
    }
}

pub fn visit(url: &str, title: Option<&str>) {
    with(|h| h.record(url, title.unwrap_or("")));
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fresh() -> History {
        let p = std::env::temp_dir().join(format!(
            "hist-{}-{}.json",
            std::process::id(),
            crate::ids::uuid()
        ));
        History::at(p)
    }

    #[test]
    fn identity_drops_what_does_not_matter() {
        assert_eq!(
            identity("HTTPS://User:pw@Example.COM#top"),
            "https://example.com/"
        );
        assert_eq!(
            kept("https://me:pw@a.com/x").as_deref(),
            Some("https://a.com/x")
        );
        assert_eq!(stripped(" https://www.GitHub.com/x"), "github.com/x");
    }

    #[test]
    fn trails() {
        assert_eq!(
            trail("github.com/a/b"),
            vec!["github.com", "github.com/a", "github.com/a/b"]
        );
        assert_eq!(
            trail("a.com/x?q=1"),
            vec!["a.com", "a.com/x", "a.com/x?q=1"]
        );
    }

    #[test]
    fn visits_are_suggested_and_completed() {
        let mut h = fresh();
        h.record(
            "https://github.com/driceroland/Search",
            "driceroland/Search",
        );
        h.record("https://www.youtube.com/watch?v=1", "A video");
        let s = h.suggestions("git", 5);
        assert!(s.iter().any(|x| x.key == "github.com"), "{s:?}");
        assert!(
            s.iter()
                .any(|x| x.key.starts_with("github.com/driceroland"))
        );
        assert_eq!(History::completion("git", &s).as_deref(), Some("hub.com"));
        assert!(
            h.suggestions("githb", 5)
                .iter()
                .any(|x| x.key == "github.com"),
            "a slip still finds it"
        );
        assert!(h.suggestions("zzzz", 5).is_empty());
        assert_eq!(
            h.recent().len(),
            2,
            "homepages without titles stay out of recent"
        );
    }

    #[test]
    fn file_round_trips() {
        let mut h = fresh();
        h.record("https://a.com/x", "X");
        let file = h.file.clone();
        h.save();
        store::Disk::drain();
        let back = History::at(file.clone());
        assert_eq!(back.visits.len(), 2);
        std::fs::remove_file(file).ok();
    }

    #[test]
    fn a_site_counts_every_page_on_it_and_under_its_path() {
        // History.visits(to:): the host, its subdomains, and for a site with
        // a path, only what is under that path.
        let mut h = fresh();
        h.record("https://www.reddit.com/r/rust", "Rust");
        h.record("https://old.reddit.com/r/linux", "Linux");
        h.record("https://google.com/maps/place/x", "Maps");
        h.record("https://google.com/search?q=x", "Search");
        let counts = h.visits(&[
            "reddit.com".to_string(),
            "google.com/maps".to_string(),
            "example.com".to_string(),
        ]);
        // Two pages, and the homepage each visit also records.
        assert_eq!(counts.get("reddit.com"), Some(&4));
        assert_eq!(counts.get("google.com/maps"), Some(&1));
        assert_eq!(counts.get("example.com"), None);
    }

    fn offer(kind: Kind, url: &str) -> Suggestion {
        Suggestion {
            key: url.to_string(),
            title: String::new(),
            url: url.to_string(),
            kind,
            tab: None,
        }
    }

    #[test]
    fn only_a_place_with_no_ending_is_picked_while_typing() {
        let place = offer(Kind::Visited, "https://example.com/");
        assert!(place.can_be_picked_while_typing("exa", None));
        // A grey ending after the caret already says where Return goes.
        assert!(!place.can_be_picked_while_typing("exa", Some("mple.com")));
        // An address typed out goes where it says.
        assert!(!place.can_be_picked_while_typing("https://other.test/", None));
        // A search on top is what Return does anyway; a command keeps Return.
        assert!(!offer(Kind::Search, "https://g.test/?q=a").can_be_picked_while_typing("a", None));
        assert!(
            !offer(Kind::Suggested, "https://g.test/?q=a").can_be_picked_while_typing("a", None)
        );
    }
}
