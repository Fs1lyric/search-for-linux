//! Port of CustomFilters.swift: your own filters, typed in Settings or from
//! HTTPS filter lists, compiled into extra WebKit rule lists beside Shield's
//! own (#1747). Off until turned on.
//!
//! Lists are downloaded at most once a day, kept in "Shield Filters" under
//! the data folder, and compiled from that cache first, so a slow
//! subscription never holds up the rules already here. What was compiled is
//! remembered (`shield.customLists`): at the next launch the same inputs
//! restore the same compiled lists without converting anything again, and
//! the first page waits for them as it waits for Shield's own.

use crate::filter_responses::FilterResponses;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::cell::RefCell;
use std::collections::{BTreeMap, HashMap};
use std::path::PathBuf;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

pub const IDENTIFIER_PREFIX: &str = "office-shield-custom-";
const MANIFEST_KEY: &str = "shield.customLists";
const DAY: f64 = 24.0 * 60.0 * 60.0;
const SIZE_LIMIT: usize = 50_000_000;

#[derive(Default)]
struct State {
    loaded: bool,
    enabled: bool,
    my_filters: String,
    lists: Vec<String>,
    rule_count: usize,
    skipped_count: usize,
    trouble: Option<String>,
    list_trouble: BTreeMap<String, String>,
    last_updated: BTreeMap<String, SystemTime>,
    refreshing: bool,
    compiling: bool,
    attempts: BTreeMap<String, f64>,
    compilation: bool,
    startup_manifest: Option<Manifest>,
    installed: HashMap<String, webkit6::UserContentFilter>,
    revision: u64,
    refresh: bool,
    /// Raised when the filters are turned off: a download under way stops.
    refresh_gen: u64,
    next_refresh: Option<gtk::glib::SourceId>,
    watchers: Vec<std::rc::Rc<dyn Fn()>>,
}

thread_local! {
    static STATE: RefCell<State> = RefCell::new(State::default());
}

fn with<R>(f: impl FnOnce(&mut State) -> R) -> R {
    STATE.with(|s| {
        let mut s = s.borrow_mut();
        if !s.loaded {
            s.loaded = true;
            let settings = crate::store::settings();
            s.enabled = settings.bool_or("shield.custom", false);
            s.my_filters = settings.string("shield.myFilters").unwrap_or_default();
            s.lists = settings
                .strings("shield.lists")
                .into_iter()
                .filter(|l| subscription_url(l).is_some())
                .collect();
            s.attempts = settings
                .object("shield.listAttempts")
                .and_then(|v| serde_json::from_value(v).ok())
                .unwrap_or_default();
        }
        f(&mut s)
    })
}

/// What Settings shows: read with this, told of changes with `watch`.
pub struct Status {
    pub enabled: bool,
    pub my_filters: String,
    pub lists: Vec<String>,
    pub rule_count: usize,
    pub skipped_count: usize,
    pub trouble: Option<String>,
    pub list_trouble: BTreeMap<String, String>,
    pub last_updated: BTreeMap<String, SystemTime>,
    pub refreshing: bool,
    pub compiling: bool,
}

pub fn status() -> Status {
    with(|s| Status {
        enabled: s.enabled,
        my_filters: s.my_filters.clone(),
        lists: s.lists.clone(),
        rule_count: s.rule_count,
        skipped_count: s.skipped_count,
        trouble: s.trouble.clone(),
        list_trouble: s.list_trouble.clone(),
        last_updated: s.last_updated.clone(),
        refreshing: s.refreshing,
        compiling: s.compiling,
    })
}

/// Told after anything Settings shows has changed.
pub fn watch(f: impl Fn() + 'static) {
    with(|s| s.watchers.push(std::rc::Rc::new(f)));
}

fn changed() {
    let watchers = with(|s| s.watchers.clone());
    for w in watchers {
        w();
    }
}

fn now() -> f64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs_f64()).unwrap_or(0.0)
}

fn cache() -> PathBuf {
    crate::store::file("Shield Filters")
}

fn hash(data: &[u8]) -> String {
    Sha256::digest(data).iter().map(|b| format!("{b:02x}")).collect()
}

fn cache_file(list: &str) -> PathBuf {
    cache().join(hash(list.as_bytes()))
}

fn cached_date(list: &str) -> Option<SystemTime> {
    std::fs::metadata(cache_file(list)).and_then(|m| m.modified()).ok()
}

/// At launch, after Shield's own list is asked for.
pub fn start() {
    if !with(|s| s.enabled) {
        return;
    }
    let lists = with(|s| s.lists.clone());
    let dates: Vec<(String, Option<SystemTime>)> = lists.iter().map(|l| (l.clone(), cached_date(l))).collect();
    with(|s| {
        for (l, d) in dates {
            match d {
                Some(d) => s.last_updated.insert(l, d),
                None => s.last_updated.remove(&l),
            };
        }
    });
    let fingerprint = inputs().1;
    let manifest = crate::store::settings()
        .object(MANIFEST_KEY)
        .and_then(|v| serde_json::from_value::<Manifest>(v).ok())
        .filter(|m| m.fingerprint == fingerprint);
    let restoring = manifest.is_some();
    with(|s| s.startup_manifest = manifest);
    if restoring {
        crate::shield::set_restoring_custom_filters(true);
    }
    compile();
    if !restoring {
        update(false);
    }
}

pub fn set_enabled(value: bool) {
    if with(|s| s.enabled) == value {
        return;
    }
    with(|s| s.enabled = value);
    crate::store::settings().set("shield.custom", value);
    if value {
        start();
    } else {
        with(|s| {
            s.revision += 1;
            if let Some(id) = s.next_refresh.take() {
                id.remove();
            }
            s.refresh_gen += 1;
            s.refresh = false;
            s.refreshing = false;
            s.compiling = false;
            s.installed.clear();
        });
        crate::shield::set_custom_list(vec![], FilterResponses::default());
        finish_startup_lookup();
    }
    changed();
}

pub fn save(text: &str) {
    if with(|s| s.my_filters == text) {
        return;
    }
    with(|s| s.my_filters = text.to_string());
    crate::store::settings().set("shield.myFilters", text);
    compile();
    changed();
}

/// An HTTPS list's address as it is kept: lower-case scheme and host, no
/// fragment, no default port, a path of at least "/". Nothing else.
pub fn subscription_url(text: &str) -> Option<String> {
    let value = text.trim();
    let mut u = url::Url::parse(value).ok()?;
    if u.scheme() != "https" || u.host_str().is_none_or(str::is_empty) || !u.username().is_empty() || u.password().is_some() {
        return None;
    }
    // A scheme-relative "https:///file" parses with the path's first part as
    // the host: refuse what didn't name one after the slashes.
    if value.to_lowercase().starts_with("https:///") {
        return None;
    }
    u.set_fragment(None);
    Some(u.to_string())
}

pub fn add(urls: &[String]) {
    let new: Vec<String> = with(|s| {
        let mut seen: std::collections::HashSet<String> = s.lists.iter().cloned().collect();
        urls.iter()
            .filter_map(|u| subscription_url(u))
            .filter(|u| seen.insert(u.clone()))
            .collect()
    });
    if new.is_empty() {
        return;
    }
    let lists = with(|s| {
        s.lists.extend(new);
        s.lists.clone()
    });
    crate::store::settings().set("shield.lists", lists);
    compile();
    update(false);
    changed();
}

pub fn remove(list: &str) {
    let Some(lists) = with(|s| {
        let i = s.lists.iter().position(|l| l == list)?;
        s.lists.remove(i);
        s.attempts.remove(list);
        s.list_trouble.remove(list);
        s.last_updated.remove(list);
        Some(s.lists.clone())
    }) else {
        return;
    };
    crate::store::settings().set("shield.lists", lists);
    save_attempts();
    let _ = std::fs::remove_file(cache_file(list));
    compile();
    schedule_refresh();
    changed();
}

pub fn update_now() {
    update(true);
}

fn save_attempts() {
    let attempts = with(|s| s.attempts.clone());
    crate::store::settings().set("shield.listAttempts", serde_json::to_value(attempts).unwrap_or_default());
}

fn update(force: bool) {
    let due: Vec<String> = with(|s| {
        if !s.enabled || s.refresh {
            return vec![];
        }
        let cutoff = now() - DAY;
        s.lists
            .iter()
            .filter(|l| force || s.attempts.get(*l).copied().unwrap_or(0.0) <= cutoff)
            .cloned()
            .collect()
    });
    if due.is_empty() {
        schedule_refresh();
        return;
    }
    let generation = with(|s| {
        if let Some(id) = s.next_refresh.take() {
            id.remove();
        }
        s.refreshing = true;
        s.refresh = true;
        s.refresh_gen
    });
    changed();
    gtk::glib::MainContext::default().spawn_local(async move {
        let cancelled = move || with(|s| !s.enabled || s.refresh_gen != generation);
        let mut fetched = false;
        for list in due {
            if cancelled() {
                return;
            }
            if !with(|s| s.lists.contains(&list)) {
                continue;
            }
            let Some(url) = subscription_url(&list) else { continue };
            with(|s| s.attempts.insert(list.clone(), now()));
            save_attempts();
            let result = download(&url).await.and_then(|data| {
                if std::str::from_utf8(&data).is_err() {
                    return Err("The list isn't UTF-8 text".to_string());
                }
                std::fs::create_dir_all(cache()).map_err(|e| e.to_string())?;
                let file = cache_file(&list);
                let part = file.with_extension("part");
                std::fs::write(&part, &data)
                    .and_then(|_| std::fs::rename(&part, &file))
                    .map_err(|e| e.to_string())
            });
            if cancelled() {
                return;
            }
            if !with(|s| s.lists.contains(&list)) {
                continue;
            }
            match result {
                Ok(()) => {
                    fetched = true;
                    let date = cached_date(&list);
                    with(|s| {
                        if let Some(d) = date {
                            s.last_updated.insert(list.clone(), d);
                        }
                        s.list_trouble.remove(&list);
                    });
                }
                Err(e) => {
                    with(|s| s.list_trouble.insert(list.clone(), e));
                }
            }
            changed();
        }
        if fetched {
            compile();
        }
        with(|s| {
            s.refresh = false;
            s.refreshing = false;
        });
        schedule_refresh();
        changed();
    });
}

fn schedule_refresh() {
    let earliest = with(|s| {
        if let Some(id) = s.next_refresh.take() {
            id.remove();
        }
        if !s.enabled || s.refresh {
            return None;
        }
        s.lists
            .iter()
            .map(|l| s.attempts.get(l).copied().unwrap_or(0.0))
            .min_by(f64::total_cmp)
    });
    let Some(earliest) = earliest else { return };
    let seconds = (earliest + DAY - now()).clamp(0.0, DAY);
    let id = gtk::glib::timeout_add_local_once(Duration::from_secs_f64(seconds), || {
        with(|s| s.next_refresh = None);
        update(false);
    });
    with(|s| s.next_refresh = Some(id));
}

/// The list over HTTPS, nothing else: no cookies, redirects only to another
/// HTTPS list address, 50 MB at most, and through the proxy Search uses.
async fn download(url: &str) -> Result<Vec<u8>, String> {
    use soup::prelude::*;
    let session = soup::Session::new();
    session.set_timeout(60);
    session.set_idle_timeout(15);
    crate::proxy::stamp(&session);
    let mut address = url.to_string();
    for _ in 0..10 {
        let message = soup::Message::new("GET", &address).map_err(|e| e.to_string())?;
        message.set_flags(soup::MessageFlags::NO_REDIRECT);
        let stream = session
            .send_future(&message, gtk::glib::Priority::DEFAULT)
            .await
            .map_err(|e| e.message().to_string())?;
        let status = message.status_code();
        if (300..400).contains(&status) {
            let next = message
                .response_headers()
                .and_then(|h| h.one("Location"))
                .and_then(|l| url::Url::parse(&address).ok()?.join(&l).ok())
                .and_then(|u| subscription_url(u.as_str()));
            match next {
                Some(n) => {
                    address = n;
                    continue;
                }
                None => return Err("The server refused the HTTPS download".into()),
            }
        }
        if !(200..300).contains(&status) {
            return Err("The server refused the HTTPS download".into());
        }
        if message
            .response_headers()
            .map(|h| h.content_length())
            .is_some_and(|l| l as usize > SIZE_LIMIT)
        {
            return Err("Filter lists can be up to 50 MB".into());
        }
        let mut data = Vec::new();
        loop {
            let chunk = stream
                .read_bytes_future(256 * 1024, gtk::glib::Priority::DEFAULT)
                .await
                .map_err(|e| e.message().to_string())?;
            if chunk.is_empty() {
                return Ok(data);
            }
            data.extend_from_slice(&chunk);
            if data.len() > SIZE_LIMIT {
                return Err("Filter lists can be up to 50 MB".into());
            }
        }
    }
    Err("The server refused the HTTPS download".into())
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
struct Subscription {
    url: String,
    modified: Option<f64>,
    size: Option<u64>,
    file_number: Option<u64>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
struct Fingerprint {
    /// Bumped when conversion changes so an old WebKit list is rebuilt.
    format: u32,
    text_hash: String,
    subscriptions: Vec<Subscription>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
struct Manifest {
    fingerprint: Fingerprint,
    identifiers: Vec<String>,
    count: usize,
    skipped: usize,
    responses: FilterResponses,
}

fn inputs() -> (Vec<PathBuf>, Fingerprint) {
    use std::os::unix::fs::MetadataExt;
    let (lists, text) = with(|s| (s.lists.clone(), s.my_filters.clone()));
    let files: Vec<PathBuf> = lists.iter().map(|l| cache_file(l)).collect();
    let subscriptions = lists
        .iter()
        .zip(&files)
        .map(|(url, file)| {
            let m = std::fs::metadata(file).ok();
            Subscription {
                url: url.clone(),
                modified: m
                    .as_ref()
                    .and_then(|m| m.modified().ok())
                    .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
                    .map(|d| d.as_secs_f64()),
                size: m.as_ref().map(|m| m.len()),
                file_number: m.as_ref().map(|m| m.ino()),
            }
        })
        .collect();
    (files, Fingerprint { format: 4, text_hash: hash(text.as_bytes()), subscriptions })
}

async fn restore(manifest: &Manifest) -> Option<Vec<webkit6::UserContentFilter>> {
    let unique: std::collections::HashSet<&String> = manifest.identifiers.iter().collect();
    if unique.len() != manifest.identifiers.len() {
        return None;
    }
    let store = crate::shield::store();
    let mut lists = Vec::new();
    for id in &manifest.identifiers {
        if !id.starts_with(IDENTIFIER_PREFIX) {
            return None;
        }
        lists.push(store.load_future(id).await.ok()?);
    }
    Some(lists)
}

fn finish_startup_lookup() {
    if with(|s| s.startup_manifest.take()).is_none() {
        return;
    }
    crate::shield::set_restoring_custom_filters(false);
    if with(|s| s.enabled) {
        update(false);
    }
}

fn install(lists: Vec<webkit6::UserContentFilter>, count: usize, skipped: usize, responses: FilterResponses) {
    with(|s| {
        s.installed = lists
            .iter()
            .map(|l| (l.identifier().map(|g| g.to_string()).unwrap_or_default(), l.clone()))
            .collect();
        s.rule_count = count;
        s.skipped_count = skipped;
        s.trouble = None;
    });
    crate::shield::set_custom_list(lists, responses);
    changed();
}

struct Chunk {
    json: String,
    identifier: String,
}

struct Prepared {
    count: usize,
    skipped: usize,
    responses: FilterResponses,
    chunks: Vec<Chunk>,
}

/// Off the main thread: every text read and converted, each chunk named by
/// the hash of its rules, so an unchanged chunk is only looked up.
fn prepare(text: String, files: Vec<PathBuf>) -> Prepared {
    let mut texts = vec![text];
    texts.extend(files.iter().filter_map(|f| std::fs::read_to_string(f).ok()));
    let result = crate::filter_rules::convert(&texts.join("\n"));
    let chunks = result
        .chunks
        .iter()
        .enumerate()
        .map(|(i, rules)| {
            // serde_json's maps keep their keys sorted, as .sortedKeys.
            let json = serde_json::to_string(rules).unwrap_or_else(|_| "[]".into());
            let identifier = format!("{IDENTIFIER_PREFIX}{}-{}", hash(json.as_bytes()), i + 1);
            Chunk { json, identifier }
        })
        .collect();
    Prepared { count: result.count, skipped: result.skipped, responses: result.responses, chunks }
}

fn compile() {
    let start = with(|s| {
        if !s.enabled {
            return false;
        }
        s.revision += 1;
        // One compile at a time, so an obsolete job cannot remove the
        // identifiers just written by a newer job.
        !std::mem::replace(&mut s.compilation, true)
    });
    if !start {
        return;
    }
    gtk::glib::MainContext::default().spawn_local(async {
        'prepare: while with(|s| s.enabled) {
            let current = with(|s| s.revision);
            let text = with(|s| s.my_filters.clone());
            let (files, fingerprint) = inputs();
            if let Some(manifest) = with(|s| s.startup_manifest.clone()) {
                let restored = if manifest.fingerprint == fingerprint { restore(&manifest).await } else { None };
                if current != with(|s| s.revision) {
                    continue;
                }
                let found = restored.is_some();
                if let Some(lists) = restored {
                    install(lists, manifest.count, manifest.skipped, manifest.responses.clone());
                }
                finish_startup_lookup();
                if current != with(|s| s.revision) {
                    continue;
                }
                if found {
                    break;
                }
            }
            with(|s| s.compiling = true);
            changed();
            let prepared = gtk::gio::spawn_blocking(move || prepare(text, files))
                .await
                .expect("preparing filters");
            if current != with(|s| s.revision) {
                continue;
            }
            let mut lists = Vec::new();
            let mut failed = None;
            for chunk in &prepared.chunks {
                match compiled_list(chunk).await {
                    Ok(l) => lists.push(l),
                    Err(e) => {
                        failed = Some(e);
                        break;
                    }
                }
                if current != with(|s| s.revision) {
                    continue 'prepare;
                }
            }
            if let Some(e) = failed {
                if current != with(|s| s.revision) {
                    continue;
                }
                with(|s| s.trouble = Some(e));
                changed();
                break;
            }
            // The last working set stays installed until every new chunk is
            // ready, including the copies of the exceptions.
            let identifiers: Vec<String> = prepared.chunks.iter().map(|c| c.identifier.clone()).collect();
            let manifest = Manifest {
                fingerprint,
                identifiers: identifiers.clone(),
                count: prepared.count,
                skipped: prepared.skipped,
                responses: prepared.responses.clone(),
            };
            install(lists, prepared.count, prepared.skipped, prepared.responses);
            crate::store::settings().set(MANIFEST_KEY, serde_json::to_value(&manifest).unwrap_or_default());
            remove_old(&identifiers);
            if current == with(|s| s.revision) {
                break;
            }
        }
        with(|s| {
            s.compilation = false;
            s.compiling = false;
        });
        changed();
    });
}

/// Compiled lists of your own filters no longer in use go from the store;
/// Shield's own and other users' are left alone.
fn remove_old(keep: &[String]) {
    let dir = crate::store::cache_folder().join("ContentFilters");
    let Ok(entries) = std::fs::read_dir(&dir) else { return };
    let store = crate::shield::store();
    for e in entries.flatten() {
        let name = e.file_name().to_string_lossy().to_string();
        if let Some(old) = name.strip_prefix("ContentRuleList-")
            && old.starts_with(IDENTIFIER_PREFIX)
            && !keep.iter().any(|k| k == old)
        {
            store.remove(old, gtk::gio::Cancellable::NONE, |_| {});
        }
    }
}

async fn compiled_list(chunk: &Chunk) -> Result<webkit6::UserContentFilter, String> {
    if let Some(current) = with(|s| s.installed.get(&chunk.identifier).cloned()) {
        return Ok(current);
    }
    let store = crate::shield::store();
    if let Ok(found) = store.load_future(&chunk.identifier).await {
        return Ok(found);
    }
    let bytes = gtk::glib::Bytes::from(chunk.json.as_bytes());
    store
        .save_future(&chunk.identifier, &bytes)
        .await
        .map_err(|e| e.message().to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_accepts_https_subscription_urls() {
        assert_eq!(
            subscription_url(" HTTPS://EXAMPLE.COM:443/a?b=1#part ").as_deref(),
            Some("https://example.com/a?b=1")
        );
        for value in [
            "http://example.com/",
            "file:///filters",
            "https:///file",
            "https://name:pass@example.com/",
            "example.com",
        ] {
            assert_eq!(subscription_url(value), None, "{value}");
        }
        assert_eq!(subscription_url("https://example.com").as_deref(), Some("https://example.com/"));
    }

    #[test]
    fn chunks_are_named_by_their_rules() {
        let a = prepare("||ads.example^\n##.ad".into(), vec![]);
        let b = prepare("||ads.example^\n##.ad".into(), vec![]);
        assert_eq!(a.count, 2);
        assert_eq!(a.chunks.len(), 1);
        assert_eq!(a.chunks[0].identifier, b.chunks[0].identifier);
        assert!(a.chunks[0].identifier.starts_with(IDENTIFIER_PREFIX));
        assert!(a.chunks[0].identifier.ends_with("-1"));
        let c = prepare("||other.example^".into(), vec![]);
        assert_ne!(a.chunks[0].identifier, c.chunks[0].identifier);
        assert!(prepare(String::new(), vec![]).chunks.is_empty());
    }
}
