//! Port of Icons.swift: a site's own icon, for the tabs that wear one.
//!
//! Each icon is kept as a small PNG next to the history (icons/), with an
//! index of which page wore which (icons/pages.json). A tab brought back from
//! yesterday's session has its icon before it has a page; a page never opened
//! has its site's nearest page's.
//!
//! Linux: WebKitGTK hands a page's icon over itself (WebView.favicon), so the
//! asking and fetching half of upstream's Favicons (the probe script, rank,
//! download, the SVG drawer) has nothing to do here. An icon is kept under
//! the hash of its pixels rather than of its address, which WebKitGTK
//! doesn't say: pages wearing the same file still share one copy.

#![forbid(unsafe_code)]

use gtk::prelude::*;
use serde::{Deserialize, Serialize};
use std::cell::RefCell;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::PathBuf;
use std::sync::OnceLock;

/// More pages than this and the ones seen longest ago are forgotten.
const MOST: usize = 4000;

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
pub struct Page {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub light: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dark: Option<String>,
    pub seen: f64,
}

type Pages = BTreeMap<String, BTreeMap<String, Page>>;

#[derive(Default)]
pub struct Favicons {
    pages: Pages,
    loaded: bool,
    memory: HashMap<String, gtk::gdk::Texture>,
    absent: HashSet<String>,
    dropped: HashSet<String>,
}

thread_local! {
    static SHARED: RefCell<Favicons> = RefCell::new(Favicons::default());
}

pub fn with<R>(f: impl FnOnce(&mut Favicons) -> R) -> R {
    SHARED.with(|s| f(&mut s.borrow_mut()))
}

fn folder() -> PathBuf {
    crate::store::folder().join("icons")
}

fn index() -> PathBuf {
    folder().join("pages.json")
}

fn file(ident: &str) -> PathBuf {
    folder().join(format!("{ident}.png"))
}

/// Whether the chrome is dark right now: a site's dark icon is kept apart
/// from its light one, so switching looks switches icons.
fn dark() -> bool {
    crate::style::dark()
}

/// Which site an address is, for its icon: its host, and its port when it
/// names one (localhost:3000 and localhost:4321 are two projects). The port
/// a scheme has anyway doesn't count.
pub fn site(url: &str) -> Option<String> {
    let u = url::Url::parse(url).ok()?;
    let host = u.host_str()?.to_lowercase();
    if host.is_empty() {
        return None;
    }
    match u.port() {
        Some(p) => Some(format!("{host}:{p}")),
        None => Some(host),
    }
}

/// Which page of its site an address is: its path. The query and the
/// fragment are left off: a query can carry a token, which the index is no
/// place for.
pub fn page(url: &str) -> String {
    match url::Url::parse(url) {
        Ok(u) if !u.path().is_empty() => u.path().to_string(),
        _ => "/".into(),
    }
}

fn segments(page: &str) -> Vec<&str> {
    page.split('/').filter(|s| !s.is_empty()).collect()
}

fn ident(bytes: &[u8]) -> String {
    gtk::glib::compute_checksum_for_data(gtk::glib::ChecksumType::Sha256, bytes)
        .map(|s| s[..32].to_string())
        .unwrap_or_default()
}

fn now() -> f64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs_f64())
        .unwrap_or(0.0)
}

/// The page of `kept` whose icon `url`'s page should wear: its own, or the
/// page sharing the most of its path, an app's other page before anything
/// else on its host. A host whose pages don't agree on one icon is several
/// apps, and a page of another one is no guide: the letter is truer.
pub fn nearest<'a>(
    kept: &'a BTreeMap<String, Page>,
    page: Option<&str>,
    dark: bool,
) -> Vec<&'a Page> {
    let wears = |p: &Page| {
        if dark {
            p.dark.clone().or(p.light.clone())
        } else {
            p.light.clone().or(p.dark.clone())
        }
    };
    if let Some(exact) = page.and_then(|p| kept.get(p))
        && wears(exact).is_some()
    {
        return vec![exact];
    }
    let Some(page) = page else {
        let mut all: Vec<&Page> = kept.values().collect();
        all.sort_by(|a, b| b.seen.total_cmp(&a.seen));
        return all;
    };
    let mine = segments(page);
    let shared = |other: &str| {
        mine.iter()
            .zip(segments(other))
            .take_while(|(a, b)| *a == b)
            .count()
    };
    let agreed = kept
        .values()
        .filter_map(wears)
        .collect::<HashSet<_>>()
        .len()
        <= 1;
    let mut scored: Vec<(usize, bool, &Page)> =
        kept.iter().map(|(k, v)| (shared(k), k == "/", v)).collect();
    scored.sort_by(|a, b| {
        if a.0 != b.0 {
            b.0.cmp(&a.0)
        } else {
            b.2.seen.total_cmp(&a.2.seen)
        }
    });
    scored
        .into_iter()
        .filter(|(s, root, _)| *s > 0 || *root || agreed)
        .map(|(_, _, p)| p)
        .collect()
}

/// Estimate the decoded pixel storage referenced by one cache entry.
fn texture_bytes(texture: &gtk::gdk::Texture) -> Option<u64> {
    use gtk::gdk::MemoryFormat::*;
    let bytes_per_pixel = match texture.format() {
        B8g8r8a8Premultiplied
        | A8r8g8b8Premultiplied
        | R8g8b8a8Premultiplied
        | B8g8r8a8
        | A8r8g8b8
        | R8g8b8a8
        | A8b8g8r8
        | R8g8b8
        | B8g8r8 => 4,
        // Formats with a wider component type can reach four f32 channels.
        _ => 16,
    };
    u64::try_from(texture.width())
        .ok()?
        .checked_mul(u64::try_from(texture.height()).ok()?)?
        .checked_mul(bytes_per_pixel)
}

impl Favicons {
    fn report_lab_cache(&self) {
        static ENABLED: OnceLock<bool> = OnceLock::new();
        if !ENABLED.get_or_init(|| std::env::var("SEARCH_LAB").as_deref() == Ok("1")) {
            return;
        }
        let bytes = self.memory.values().try_fold(0_u64, |sum, texture| {
            sum.checked_add(texture_bytes(texture)?)
        });
        let bytes = bytes.map_or_else(|| "overflow".to_owned(), |bytes| bytes.to_string());
        eprintln!(
            "lab icon_cache textures={} absent_keys={} decoded_pixel_bytes_est={bytes}",
            self.memory.len(),
            self.absent.len(),
        );
    }

    fn load(&mut self) {
        if self.loaded {
            return;
        }
        self.loaded = true;
        if let Some(p) = crate::store::read_json::<Pages>(&index()) {
            self.pages = p;
        }
    }

    fn save(&mut self) {
        let gone = self.prune();
        let json = serde_json::to_vec(&self.pages).unwrap_or_default();
        let _ = std::fs::create_dir_all(folder());
        crate::store::Disk::write(index(), false, move || Some(json));
        for ident in gone {
            let _ = std::fs::remove_file(file(&ident));
        }
        self.report_lab_cache();
    }

    fn prune(&mut self) -> HashSet<String> {
        let count: usize = self.pages.values().map(|s| s.len()).sum();
        if count > MOST {
            let mut all: Vec<(String, String, f64)> = vec![];
            for (site, kept) in &self.pages {
                for (path, page) in kept {
                    all.push((site.clone(), path.clone(), page.seen));
                }
            }
            all.sort_by(|a, b| a.2.total_cmp(&b.2));
            for (site, path, _) in all.into_iter().take(count - MOST * 3 / 4) {
                if let Some(kept) = self.pages.get_mut(&site) {
                    if let Some(p) = kept.remove(&path) {
                        self.dropped.extend(p.light.into_iter().chain(p.dark));
                    }
                    if kept.is_empty() {
                        self.pages.remove(&site);
                    }
                }
            }
        }
        if self.dropped.is_empty() {
            return HashSet::new();
        }
        let worn: HashSet<String> = self
            .pages
            .values()
            .flat_map(|s| s.values())
            .flat_map(|p| p.light.iter().chain(p.dark.iter()).cloned())
            .collect();
        let gone: HashSet<String> = self.dropped.difference(&worn).cloned().collect();
        self.dropped.clear();
        for i in &gone {
            self.memory.remove(i);
            self.absent.insert(i.clone());
        }
        gone
    }

    /// Clear History: every icon kept on disk goes. The tabs open now keep
    /// theirs until they are closed.
    pub fn forget_all(&mut self) {
        let _ = std::fs::remove_dir_all(folder());
        self.pages.clear();
        self.memory.clear();
        self.dropped.clear();
        self.absent.clear();
        self.loaded = true;
        self.report_lab_cache();
    }

    /// One address forgotten from History: its page goes from the index, and
    /// its icon from disk once no page wears it.
    pub fn forget(&mut self, url: &str) {
        let Some(site) = site(url) else { return };
        self.load();
        let page = page(url);
        let Some(kept) = self.pages.get_mut(&site) else {
            return;
        };
        let Some(gone) = kept.remove(&page) else {
            return;
        };
        if kept.is_empty() {
            self.pages.remove(&site);
        }
        self.dropped.extend(gone.light.into_iter().chain(gone.dark));
        self.save();
    }

    /// The icon an address wears, from what is already known, and nothing
    /// fetched: the one its page wore, or failing that the one the nearest
    /// page of the same site did. In the dark, the dark one when there is one.
    pub fn cached(&mut self, url: Option<&str>) -> Option<gtk::gdk::Texture> {
        let url = url?;
        let site = site(url)?;
        let page = page(url);
        self.lookup(&site, Some(&page))
    }

    /// A site's icon, when there is no page to go by.
    pub fn cached_site(&mut self, site: &str) -> Option<gtk::gdk::Texture> {
        self.lookup(&site.to_lowercase(), None)
    }

    fn lookup(&mut self, site: &str, page: Option<&str>) -> Option<gtk::gdk::Texture> {
        self.load();
        let other = match site.strip_prefix("www.") {
            Some(s) => s.to_string(),
            None => format!("www.{site}"),
        };
        let dark = dark();
        for s in [site.to_string(), other] {
            let candidates: Vec<Page> = match self.pages.get(&s) {
                Some(kept) => nearest(kept, page, dark).into_iter().cloned().collect(),
                None => continue,
            };
            for p in candidates {
                if let Some(t) = self.image(&p, dark) {
                    return Some(t);
                }
            }
        }
        None
    }

    fn image(&mut self, page: &Page, dark: bool) -> Option<gtk::gdk::Texture> {
        if dark && let Some(t) = page.dark.clone().and_then(|i| self.known(&i)) {
            return Some(t);
        }
        page.light.clone().and_then(|i| self.known(&i))
    }

    fn known(&mut self, ident: &str) -> Option<gtk::gdk::Texture> {
        if let Some(t) = self.memory.get(ident) {
            return Some(t.clone());
        }
        // An icon with no file on disk is looked for there once, not on
        // every line of every list that shows it.
        if self.absent.contains(ident) {
            return None;
        }
        match gtk::gdk::Texture::from_filename(file(ident)) {
            Ok(t) => {
                self.memory.insert(ident.to_string(), t.clone());
                self.report_lab_cache();
                Some(t)
            }
            Err(_) => {
                self.absent.insert(ident.to_string());
                self.report_lab_cache();
                None
            }
        }
    }

    /// The icon a page just showed (WebView.favicon), kept for the next time.
    /// A private tab's (`shy`) is never written down.
    pub fn wear(&mut self, url: &str, icon: &gtk::gdk::Texture, shy: bool) {
        if shy {
            return;
        }
        let Some(site) = site(url) else { return };
        let scheme = url.split(':').next().unwrap_or("").to_ascii_lowercase();
        if scheme != "http" && scheme != "https" {
            return;
        }
        self.load();
        let png = icon.save_to_png_bytes();
        let ident = ident(&png);
        let path = file(&ident);
        if !self.memory.contains_key(&ident) && !path.exists() {
            let _ = std::fs::create_dir_all(folder());
            let _ = std::fs::write(&path, &png);
        }
        self.memory.insert(ident.clone(), icon.clone());
        self.absent.remove(&ident);
        let dark = dark();
        let entry = self
            .pages
            .entry(site)
            .or_default()
            .entry(page(url))
            .or_default();
        let before = if dark {
            entry.dark.replace(ident.clone())
        } else {
            entry.light.replace(ident.clone())
        };
        entry.seen = now();
        if let Some(b) = before.filter(|b| *b != ident) {
            self.dropped.insert(b);
        }
        self.save();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn site_keeps_a_port_it_names() {
        assert_eq!(
            site("http://localhost:3000/x").as_deref(),
            Some("localhost:3000")
        );
        assert_eq!(
            site("https://Example.com:443/").as_deref(),
            Some("example.com")
        );
        assert_eq!(
            site("http://example.com:80/").as_deref(),
            Some("example.com")
        );
        assert_eq!(site("about:blank"), None);
    }

    #[test]
    fn page_leaves_off_query_and_fragment() {
        assert_eq!(page("https://a.com/b/c?token=1#x"), "/b/c");
        assert_eq!(page("https://a.com"), "/");
    }

    fn p(light: &str, seen: f64) -> Page {
        Page {
            light: Some(light.into()),
            dark: None,
            seen,
        }
    }

    #[test]
    fn nearest_prefers_the_same_app() {
        let mut kept = BTreeMap::new();
        kept.insert("/".to_string(), p("home", 1.0));
        kept.insert("/mail/inbox".to_string(), p("mail", 2.0));
        kept.insert("/drive/x".to_string(), p("drive", 3.0));
        let got = nearest(&kept, Some("/mail/sent"), false);
        assert_eq!(got[0].light.as_deref(), Some("mail"));
        // Disagreeing pages: only those sharing the path, or the root.
        assert!(got.iter().all(|g| g.light.as_deref() != Some("drive")));
    }

    #[test]
    fn nearest_takes_anything_when_the_site_agrees() {
        let mut kept = BTreeMap::new();
        kept.insert("/a".to_string(), p("one", 1.0));
        kept.insert("/b".to_string(), p("one", 2.0));
        assert_eq!(nearest(&kept, Some("/c"), false).len(), 2);
    }
}
