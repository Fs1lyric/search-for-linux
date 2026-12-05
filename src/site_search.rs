//! Port of SiteSearch.swift: search a site from the address field, as in Arc
//! (Settings › General): type the start of a site's name — "red", "yout",
//! "chat" — and the list offers "Search Reddit"; Tab puts the site in the
//! field as a small chip, and what is typed after it goes to that site's
//! search. A short list of popular sites comes built in; a site you have been
//! to that says where its search is (OpenSearch, as Chrome reads it) joins it
//! by itself. Your own words ("yt cats", Settings › General › Site shortcuts)
//! go on working as before, whether this is on or off.

use crate::history::Trace;
use crate::keyword::{self, Keyword};
use serde::{Deserialize, Serialize};
use std::cell::RefCell;
use std::collections::{HashMap, HashSet};

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SearchSite {
    pub name: String,
    /// The site, without its www.
    pub host: String,
    /// Where the words go: http or https, %s once (see Keyword.accepts).
    pub template: String,
    /// Other beginnings that name it: "yt" for YouTube, "so" for Stack Overflow.
    #[serde(default)]
    pub aliases: Vec<String>,
}

impl SearchSite {
    pub fn new(name: &str, host: &str, template: &str, aliases: &[&str]) -> SearchSite {
        SearchSite {
            name: name.into(),
            host: host.into(),
            template: template.into(),
            aliases: aliases.iter().map(|a| a.to_string()).collect(),
        }
    }
    pub fn id(&self) -> &str {
        &self.host
    }
    pub fn url(&self, words: &str) -> Option<String> {
        crate::engine::url(words, &self.template)
    }
}

/// The system's first language, two or three letters.
fn language() -> String {
    let lang = gtk::glib::language_names()
        .first()
        .map(|l| l.to_string())
        .unwrap_or_default();
    let code: String = lang
        .split(['_', '.', '@', '-'])
        .next()
        .unwrap_or("")
        .to_lowercase();
    if !code.is_empty()
        && code.len() <= 3
        && code.chars().all(|c| c.is_ascii_alphabetic())
        && code != "c"
    {
        code
    } else {
        "en".into()
    }
}

/// The region of the system's locale (LANG's "fr_FR" → "FR").
fn region() -> Option<String> {
    let lang = std::env::var("LC_ALL")
        .ok()
        .filter(|v| !v.is_empty())
        .or_else(|| std::env::var("LANG").ok())?;
    let r = lang.split('.').next()?.split('_').nth(1)?.to_uppercase();
    Some(r)
}

/// Amazon's own shop for the system's region.
fn amazon() -> &'static str {
    match region().as_deref() {
        Some("FR") => "amazon.fr",
        Some("DE") | Some("AT") => "amazon.de",
        Some("GB") | Some("IE") => "amazon.co.uk",
        Some("IT") => "amazon.it",
        Some("ES") => "amazon.es",
        Some("NL") => "amazon.nl",
        Some("BE") => "amazon.com.be",
        Some("JP") => "amazon.co.jp",
        Some("CA") => "amazon.ca",
        Some("AU") => "amazon.com.au",
        Some("IN") => "amazon.in",
        Some("BR") => "amazon.com.br",
        Some("MX") => "amazon.com.mx",
        _ => "amazon.com",
    }
}

thread_local! {
    /// Made once: the field reads the list for every row on every key.
    static MADE: Vec<SearchSite> = {
        let amazon = amazon();
        vec![
            SearchSite::new("Google", "google.com", "https://www.google.com/search?q=%s", &[]),
            SearchSite::new("Reddit", "reddit.com", "https://www.reddit.com/search/?q=%s", &[]),
            SearchSite::new("YouTube", "youtube.com", "https://www.youtube.com/results?search_query=%s", &["yt"]),
            SearchSite::new("X", "x.com", "https://x.com/search?q=%s", &["twitter"]),
            SearchSite::new("ChatGPT", "chatgpt.com", "https://chatgpt.com/?q=%s", &["gpt", "openai"]),
            SearchSite::new("Claude", "claude.ai", "https://claude.ai/new?q=%s", &[]),
            SearchSite::new("Perplexity", "perplexity.ai", "https://www.perplexity.ai/search?q=%s", &[]),
            SearchSite::new("Wikipedia", "wikipedia.org", &format!("https://{}.wikipedia.org/w/index.php?search=%s", language()), &["wiki"]),
            SearchSite::new("GitHub", "github.com", "https://github.com/search?q=%s", &["gh"]),
            SearchSite::new("Stack Overflow", "stackoverflow.com", "https://stackoverflow.com/search?q=%s", &["so"]),
            SearchSite::new("MDN", "developer.mozilla.org", "https://developer.mozilla.org/search?q=%s", &[]),
            SearchSite::new("Amazon", amazon, &format!("https://www.{amazon}/s?k=%s"), &[]),
            SearchSite::new("Google Maps", "google.com/maps", "https://www.google.com/maps/search/%s", &["maps"]),
            SearchSite::new("IMDb", "imdb.com", "https://www.imdb.com/find/?q=%s", &[]),
            SearchSite::new("Spotify", "open.spotify.com", "https://open.spotify.com/search/%s", &[]),
            SearchSite::new("Figma Community", "figma.com/community", "https://www.figma.com/community/search?resource_type=mixed&sort_by=relevancy&query=%s", &[]),
        ]
    };
    static LOADED: RefCell<Option<Vec<SearchSite>>> = const { RefCell::new(None) };
}

/// Checked by hand on 28 Sep 2026 upstream, each opened with a word to find.
pub fn built_in() -> Vec<SearchSite> {
    MADE.with(|m| m.clone())
}

struct Found {
    site: SearchSite,
    length: usize,
    whole: bool,
    built_in: bool,
}

/// The site the words typed so far begin the name of, if any, two letters at
/// least. A built-in one by the start of its name, its address or one of its
/// other names; a site shortcut from Settings by its keyword; a learned one by
/// the start of its address only — never by the name it gives itself, which
/// could be anyone's ("Google", a bank's). Words with a space in them name
/// only a site whose name has one: "google m" is Google Maps, "red panda"
/// nothing.
///
/// Which, when several begin that way: one the words name whole ("google",
/// "yt"); else the one with the shortest name they begin — a built-in one
/// before a learned one, and at a tie the one you go to most. A site you go to
/// far more often still wins over a shorter name (`visits`). `learned_too`:
/// the sites learned from visits are Personal's.
pub fn find(
    typed: &str,
    learned_too: bool,
    keywords: &[Keyword],
    visits: &dyn Fn(&[SearchSite]) -> HashMap<String, i64>,
) -> Option<SearchSite> {
    let word = typed
        .to_lowercase()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ");
    if word.chars().count() < 2 || word.contains('/') {
        return None;
    }
    let spaced = word.contains(' ');
    let names = |site: &SearchSite| -> Vec<String> {
        if spaced {
            return if site.name.contains(' ') {
                vec![site.name.to_lowercase()]
            } else {
                vec![]
            };
        }
        let host = site
            .host
            .strip_prefix("www.")
            .unwrap_or(&site.host)
            .to_string();
        let mut v = vec![site.name.to_lowercase().replace(' ', ""), host];
        v.extend(site.aliases.iter().cloned());
        v
    };
    let fit = |site: &SearchSite| -> Option<(usize, bool)> {
        let fits: Vec<String> = names(site)
            .into_iter()
            .filter(|n| n.starts_with(&word))
            .collect();
        let length = fits.iter().map(|f| f.chars().count()).min()?;
        Some((length, fits.contains(&word)))
    };
    let mut found: Vec<Found> = vec![];
    for site in built_in() {
        if let Some((length, whole)) = fit(&site) {
            found.push(Found {
                site,
                length,
                whole,
                built_in: true,
            });
        }
    }
    for k in keywords.iter().filter(|k| keyword::accepts(&k.template)) {
        let key = k.keyword.trim().to_lowercase();
        let host = k.name();
        let name = host
            .split('.')
            .next()
            .map(|f| {
                let mut c = f.chars();
                c.next()
                    .map(|x| x.to_uppercase().collect::<String>() + &c.as_str().to_lowercase())
                    .unwrap_or_default()
            })
            .unwrap_or_else(|| key.clone());
        let site = SearchSite {
            name,
            host,
            template: k.template.clone(),
            aliases: vec![key],
        };
        if let Some((length, whole)) = fit(&site) {
            found.push(Found {
                site,
                length,
                whole,
                built_in: true,
            });
        }
    }
    if learned_too && !spaced {
        for site in learned().into_iter().filter(|s| s.host.starts_with(&word)) {
            let label = site
                .host
                .split('.')
                .next()
                .unwrap_or(&site.host)
                .to_string();
            // Measured by its whole address, so a built-in name as short
            // stays first; named whole by it or by its first part.
            let whole = word == site.host || word == label;
            let length = site.host.chars().count();
            found.push(Found {
                site,
                length,
                whole,
                built_in: false,
            });
        }
    }
    if found.len() <= 1 {
        return found.pop().map(|f| f.site);
    }
    let any_whole = found.iter().any(|f| f.whole);
    let pool: Vec<&Found> = found.iter().filter(|f| !any_whole || f.whole).collect();
    // History is read only when it has something to decide.
    let sites: Vec<SearchSite> = pool.iter().map(|f| f.site.clone()).collect();
    let seen = visits(&sites);
    let count = |f: &Found| seen.get(&f.site.host).copied().unwrap_or(0);
    let mut ranked = pool.clone();
    ranked.sort_by(|a, b| {
        if a.built_in != b.built_in {
            return b.built_in.cmp(&a.built_in);
        }
        if a.length != b.length {
            return a.length.cmp(&b.length);
        }
        count(b).cmp(&count(a))
    });
    let first = ranked.first()?;
    // Ten visits at least, and three times the other's: a habit, not a page
    // seen once. Never over a site the words name whole.
    if !any_whole
        && let Some(busiest) = ranked.iter().max_by_key(|f| count(f))
        && count(busiest) >= 10
        && count(busiest) >= 3 * count(first)
    {
        return Some(busiest.site.clone());
    }
    Some(first.site.clone())
}

// MARK: - what was searched there before

/// The words a search page of this site was asked, read back out of its
/// address, or none when the address isn't one of the site's searches.
pub fn words(url: &str, site: &SearchSite) -> Option<String> {
    let w = Shape::new(&site.template)?.words(url)?;
    let w = w.trim();
    if w.is_empty() || w.chars().count() > 200 || w.contains(['\n', '\r']) {
        return None;
    }
    Some(w.to_string())
}

/// The words this site was searched for before, newest first and each once,
/// read back out of the search pages in the history. Nothing is asked of
/// anyone.
pub fn past_searches(site: &SearchSite, traces: &[Trace], most: usize) -> Vec<String> {
    let Some(shape) = Shape::new(&site.template) else {
        return vec![];
    };
    let mut seen = HashSet::new();
    let mut out = vec![];
    for t in traces {
        let Some(w) = shape.words(&t.url) else {
            continue;
        };
        let clean = w.trim();
        if clean.is_empty()
            || clean.chars().count() > 200
            || clean.contains(['\n', '\r'])
            || !seen.insert(clean.to_lowercase())
        {
            continue;
        }
        out.push(clean.to_string());
        if out.len() == most {
            break;
        }
    }
    out
}

/// Where a template puts the words, to find them again in an address.
struct Shape {
    host: String,
    path: String,
    /// The query item that holds them, or none when the path ends with them.
    item: Option<String>,
}

fn decode(s: &str) -> String {
    percent_encoding::percent_decode_str(s)
        .decode_utf8_lossy()
        .into_owned()
}

impl Shape {
    fn new(template: &str) -> Option<Shape> {
        let u = url::Url::parse(&template.replace("%s", "SEARCHWORDS")).ok()?;
        let host = u.host_str()?.to_lowercase();
        let host = host.strip_prefix("www.").map(String::from).unwrap_or(host);
        let path = decode(u.path());
        if let Some((name, _)) = u.query_pairs().find(|(_, v)| v == "SEARCHWORDS") {
            return Some(Shape {
                host,
                path,
                item: Some(name.into_owned()),
            });
        }
        let stem = path.strip_suffix("SEARCHWORDS")?.to_string();
        Some(Shape {
            host,
            path: stem,
            item: None,
        })
    }

    fn words(&self, url: &str) -> Option<String> {
        let u = url::Url::parse(url).ok()?;
        let host = u.host_str()?.to_lowercase();
        let host = host.strip_prefix("www.").unwrap_or(&host);
        if host != self.host {
            return None;
        }
        let path = decode(u.path());
        if let Some(item) = &self.item {
            if !(path == self.path
                || path == format!("{}/", self.path)
                || self.path == format!("{path}/"))
            {
                return None;
            }
            // A form's own submit writes spaces as +.
            let q = u.query()?;
            return q.split('&').find_map(|p| {
                let (n, v) = p.split_once('=').unwrap_or((p, ""));
                (decode(n) == *item).then(|| decode(&v.replace('+', " ")))
            });
        }
        let rest = path.strip_prefix(&self.path)?;
        if rest.is_empty() || rest.contains('/') {
            return None;
        }
        Some(rest.to_string())
    }
}

// MARK: - learned from sites you visit (OpenSearch)

fn file() -> std::path::PathBuf {
    crate::store::file("search-sites.json")
}

/// Never more than this many: the oldest go first.
pub const MOST: usize = 40;

pub fn learned() -> Vec<SearchSite> {
    if let Some(l) = LOADED.with(|l| l.borrow().clone()) {
        return l;
    }
    let read: Vec<SearchSite> = crate::store::read_json(&file()).unwrap_or_default();
    // Named by their address, whatever an earlier build wrote.
    let kept: Vec<SearchSite> = read
        .into_iter()
        .filter(|s| keyword::accepts(&s.template) && same_site(&s.template, &s.host))
        .map(|s| SearchSite {
            name: s.host.clone(),
            host: s.host,
            template: s.template,
            aliases: vec![],
        })
        .collect();
    LOADED.with(|l| *l.borrow_mut() = Some(kept.clone()));
    kept
}

/// What a page's `<link rel="search">` asks, in Search's own world: the
/// description's address, only on the page's own site and over https.
pub const LOOKUP: &str = r#"
    (function () {
      var link = document.querySelector('link[rel~="search"][type="application/opensearchdescription+xml"][href]');
      return link ? link.href : null;
    })();
    "#;

fn registrable(host: &str) -> String {
    crate::registrable::domain(host, Some(&crate::registrable::system_suffix))
}

/// A site's own home page, open in an ordinary tab, has said where its search
/// is: the description is read from that site — https only, 64 KB at most,
/// without the browser's cookies — and the site joins the list. Nothing is
/// ever fetched for a site not visited, in the background or from a private
/// tab (see Browser, where this is called).
pub fn learn(page: &str, description: &str) {
    use soup::prelude::*;
    let (Ok(p), Ok(d)) = (url::Url::parse(page), url::Url::parse(description)) else {
        return;
    };
    if p.scheme() != "https" || d.scheme() != "https" {
        return;
    }
    let Some(host) = site_host(page) else { return };
    if !same_site(description, &host)
        || built_in()
            .iter()
            .any(|b| registrable(&bare(&b.host)) == registrable(&host))
        || learned().iter().any(|l| l.host == host)
    {
        return;
    }
    let Ok(message) = soup::Message::new("GET", description) else {
        return;
    };
    // Redirected only within the site: nothing is read from one not visited.
    message.add_flags(soup::MessageFlags::NO_REDIRECT);
    let session = soup::Session::new();
    session.set_timeout(10);
    crate::proxy::stamp(&session);
    let m2 = message.clone();
    session.clone().send_and_read_async(
        &message,
        gtk::glib::Priority::DEFAULT,
        None::<&soup::gio::Cancellable>,
        move |res| {
            let _keep = &session;
            let Ok(data) = res else { return };
            if data.len() > 64 * 1024 || m2.status() != soup::Status::Ok {
                return;
            }
            if let Some((_, template)) = open_search::parse(&data) {
                adopt(&host, &template);
            }
        },
    );
}

/// A learned site kept: named by its address, the only name it can't choose
/// for itself, so the row and the chip say where the words go.
pub fn adopt(host: &str, template: &str) {
    if !keyword::accepts(template)
        || !same_site(template, host)
        || learned().iter().any(|l| l.host == host)
    {
        return;
    }
    let mut list = learned();
    list.push(SearchSite {
        name: host.into(),
        host: host.into(),
        template: template.into(),
        aliases: vec![],
    });
    if list.len() > MOST {
        list.drain(..list.len() - MOST);
    }
    LOADED.with(|l| *l.borrow_mut() = Some(list.clone()));
    crate::store::Disk::write(file(), false, move || serde_json::to_vec(&list).ok());
}

/// Forgotten, all of them: with the history (Browser.clearHistory).
#[allow(dead_code)]
pub fn forget() {
    LOADED.with(|l| *l.borrow_mut() = Some(vec![]));
    crate::store::Disk::remove(file());
}

fn bare(host: &str) -> String {
    let first = host.split('/').next().unwrap_or(host);
    first.strip_prefix("www.").unwrap_or(first).to_string()
}

/// An address's host, without its www — a template's with its %s filled.
fn site_host(address: &str) -> Option<String> {
    let u = url::Url::parse(&address.replace("%s", "x")).ok()?;
    if !matches!(u.scheme(), "http" | "https") {
        return None;
    }
    let host = u.host_str()?.to_lowercase();
    if host.is_empty() {
        return None;
    }
    Some(host.strip_prefix("www.").map(String::from).unwrap_or(host))
}

/// `address` is on the same site as `host` — the same registrable domain, as
/// the public suffix list has it, so foo.github.io can't name github.io.
pub fn same_site(address: &str, host: &str) -> bool {
    let Some(other) = site_host(address) else {
        return false;
    };
    let mine = bare(host);
    other == mine || registrable(&other) == registrable(&mine)
}

/// An OpenSearch description: its short name, and the address its HTML
/// results come from, with the words as %s. Anything it asks for besides the
/// words — a page number, a language — is left out if optional, and the
/// description refused if not.
pub mod open_search {
    use quick_xml::events::Event;

    pub fn parse(data: &[u8]) -> Option<(String, String)> {
        let mut reader = quick_xml::Reader::from_reader(data);
        let (mut name, mut template, mut in_name) = (String::new(), None::<String>, false);
        let mut buf = vec![];
        loop {
            match reader.read_event_into(&mut buf) {
                Ok(Event::Start(e)) | Ok(Event::Empty(e)) => {
                    let local = e.local_name().into_inner().to_string();
                    if local == "ShortName" {
                        in_name = true;
                    }
                    if local == "Url" && template.is_none() {
                        let attr = |k: &str| {
                            e.attributes()
                                .flatten()
                                .find(|a| a.key.local_name().into_inner() == k)
                                .and_then(|a| a.unescape_value().ok().map(|v| v.into_owned()))
                        };
                        let kind = attr("type").unwrap_or_default().to_lowercase();
                        let method = attr("method")
                            .unwrap_or_else(|| "get".into())
                            .to_lowercase();
                        if kind == "text/html" && method == "get" {
                            template = attr("template");
                        }
                    }
                }
                Ok(Event::Text(t)) if in_name => name += t.as_ref(),
                Ok(Event::End(e)) => {
                    if e.local_name().into_inner() == "ShortName" {
                        in_name = false;
                    }
                }
                Ok(Event::Eof) => break,
                Err(_) => return None,
                _ => {}
            }
            buf.clear();
        }
        let mut template = template?.replace("{searchTerms}", "%s");
        // Optional parameters, {name?}, go; any other left means a value this
        // can't supply.
        while let Some(start) = template.find('{') {
            let Some(len) = template[start..].find('}') else {
                break;
            };
            let inner = &template[start + 1..start + len];
            if !inner.ends_with('?') || inner.contains('{') {
                break;
            }
            template.replace_range(start..start + len + 1, "");
        }
        if template.contains('{') || template.matches("%s").count() != 1 {
            return None;
        }
        Some((name, template))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn trace(a: &str) -> Trace {
        Trace {
            key: a.into(),
            address: a.into(),
            title: String::new(),
            url: a.into(),
            last: 0.0,
            count: 1,
        }
    }
    fn none(_: &[SearchSite]) -> HashMap<String, i64> {
        HashMap::new()
    }

    #[test]
    fn keyword_site_shortcut_can_be_offered_by_its_keyword() {
        let k = Keyword::new("grk", "https://grok.com/?q=%s");
        let site = find("gr", false, &[k.clone()], &none).unwrap();
        assert_eq!(site.name, "Grok");
        assert_eq!(site.host, "grok.com");
        assert_eq!(site.template, k.template);
        assert_eq!(site.aliases, ["grk"]);
    }

    #[test]
    fn past_searches_are_read_back_from_history() {
        let reddit = SearchSite::new(
            "Reddit",
            "reddit.com",
            "https://www.reddit.com/search/?q=%s",
            &[],
        );
        let traces: Vec<Trace> = [
            "https://www.reddit.com/search/?q=naruto%20ending&type=link",
            "https://reddit.com/search?q=naruto+vs+one+piece",
            "https://www.reddit.com/r/Naruto/search/?q=naruto%20art",
            "https://www.reddit.com/search/?q=Naruto%20ending",
            "https://www.reddit.com/search/?q=boruto",
            "https://evil.example/search/?q=naruto%20elsewhere",
            "https://www.reddit.com/search/?q=naruto",
        ]
        .iter()
        .map(|a| trace(a))
        .collect();
        assert_eq!(
            past_searches(&reddit, &traces, 50),
            ["naruto ending", "naruto vs one piece", "boruto", "naruto"]
        );
        let google = SearchSite::new(
            "Google",
            "google.com",
            "https://www.google.com/search?q=%s",
            &[],
        );
        assert_eq!(
            words(
                "https://www.google.com/search?q=naruto+shippuden&sca_esv=1",
                &google
            )
            .as_deref(),
            Some("naruto shippuden")
        );
        assert!(words("https://www.reddit.com/r/Naruto/", &reddit).is_none());
        let spotify = SearchSite::new(
            "Spotify",
            "open.spotify.com",
            "https://open.spotify.com/search/%s",
            &[],
        );
        assert_eq!(
            past_searches(
                &spotify,
                &[
                    trace("https://open.spotify.com/search/daft%20punk"),
                    trace("https://open.spotify.com/search/daft%20punk/albums")
                ],
                50
            ),
            ["daft punk"]
        );
    }

    #[test]
    fn the_shortest_name_and_whole_names_win() {
        assert_eq!(find("goo", false, &[], &none).unwrap().name, "Google");
        assert_eq!(
            find("google m", false, &[], &none).unwrap().name,
            "Google Maps"
        );
        assert_eq!(find("yt", false, &[], &none).unwrap().name, "YouTube");
        assert!(find("red panda", false, &[], &none).is_none());
        assert!(find("r", false, &[], &none).is_none());
        assert_eq!(find("maps", false, &[], &none).unwrap().name, "Google Maps");
    }

    #[test]
    fn open_search_descriptions_are_read() {
        let xml = br#"<?xml version="1.0"?><OpenSearchDescription xmlns="http://a9.com/-/spec/opensearch/1.1/"><ShortName>Docs</ShortName><Url type="application/x-suggestions+json" template="https://docs.example/s?q={searchTerms}"/><Url type="text/html" method="get" template="https://docs.example/find?q={searchTerms}&amp;p={startPage?}"/></OpenSearchDescription>"#;
        assert_eq!(
            open_search::parse(xml),
            Some(("Docs".into(), "https://docs.example/find?q=%s&p=".into()))
        );
        let needs = br#"<OpenSearchDescription><Url type="text/html" template="https://x.example/?q={searchTerms}&amp;l={language}"/></OpenSearchDescription>"#;
        assert!(
            open_search::parse(needs).is_none(),
            "a value it can't supply"
        );
    }

    #[test]
    fn same_site_by_registrable_domain() {
        assert!(same_site(
            "https://www.docs.example.com/?q=%s",
            "example.com"
        ));
        assert!(!same_site(
            "https://evil.github.io/?q=%s",
            "victim.github.io"
        ));
        assert!(!same_site("ftp://example.com/%s", "example.com"));
    }
}
