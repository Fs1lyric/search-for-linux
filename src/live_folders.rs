//! Port of LiveFolders.swift: live folders, as Arc's: a pin folder filled
//! from a web feed (a blog's RSS, a GitHub repository's releases.atom or
//! commits.atom) rather than by hand. It holds the feed's latest posts, each
//! a line that opens its page in a new tab as a bookmark would; never a pin,
//! never carried in or out.
//!
//! Only where pin folders are (Settings › Spaces & Pins › Folders in pinned
//! rows, with Pinned rows): with the switch off nothing is fetched.
//!
//! Fetched when made, a little after launch, every half hour while Search
//! runs, and on Refresh in the folder's menu. Each fetch is a plain request
//! on a session of its own that keeps nothing: no cookies sent or taken, no
//! sign-in of any space, no cache, and it gives up past a timeout or 2 MB.
//! One that fails keeps the posts the folder had; its heading says so in its
//! tooltip and nothing else.
//!
//! The feed's address and its posts are kept with the folder in
//! pin-folders.json (PinFolder.feed, .items).

use crate::pin_folders::{FeedItem, PinFolder};
use regex::Regex;
use std::cell::{Cell, RefCell};
use std::collections::{HashMap, HashSet};
use std::sync::LazyLock;

/// Arc keeps a live folder short; a column 260 points wide wants it so.
pub const MOST: usize = 12;
pub const EVERY: u32 = 30 * 60;

thread_local! {
    /// Folders whose last fetch failed: their tooltip says so.
    static FAILED: RefCell<HashSet<String>> = RefCell::new(HashSet::new());
    /// Folders being fetched now: a second Refresh waits for the first.
    static FETCHING: RefCell<HashSet<String>> = RefCell::new(HashSet::new());
    static STARTED: Cell<bool> = const { Cell::new(false) };
}

pub fn failed(id: &str) -> bool {
    FAILED.with(|f| f.borrow().contains(id))
}

/// At launch: a first fetch once the windows are up, then every half hour.
pub fn start() {
    if STARTED.with(|s| s.replace(true)) {
        return;
    }
    gtk::glib::timeout_add_seconds_local(EVERY, || {
        refresh_all();
        gtk::glib::ControlFlow::Continue
    });
    gtk::glib::timeout_add_seconds_local_once(5, refresh_all);
}

/// Every live folder of every space, while the switch is on.
pub fn refresh_all() {
    if !crate::browser_pin_folders::shows_pin_folders() {
        return;
    }
    for (space, folders) in crate::pin_folders::by_space() {
        for folder in folders.iter().filter(|f| f.is_live()) {
            refresh(&folder.id, &space);
        }
    }
}

pub fn is_fetching(id: &str) -> bool {
    FETCHING.with(|f| f.borrow().contains(id))
}

pub fn refresh(id: &str, space: &str) {
    let Some(feed) = crate::pin_folders::folders(space)
        .into_iter()
        .find(|f| f.id == id)
        .and_then(|f| f.feed)
    else {
        return;
    };
    if !FETCHING.with(|f| f.borrow_mut().insert(id.to_string())) {
        return;
    }
    let (id, space) = (id.to_string(), space.to_string());
    load(&feed, move |result| {
        FETCHING.with(|f| f.borrow_mut().remove(&id));
        // The folder as it is now, renamed or moved meanwhile: only its
        // posts change.
        let mut folders = crate::pin_folders::folders(&space);
        let Some(index) = folders.iter().position(|f| f.id == id) else {
            return;
        };
        match result {
            Ok(read) => {
                FAILED.with(|f| f.borrow_mut().remove(&id));
                let old = folders[index].items.clone().unwrap_or_default();
                folders[index].items = Some(keeping_ids(read.items, &old));
            }
            Err(_) => {
                FAILED.with(|f| f.borrow_mut().insert(id.clone()));
            }
        }
        crate::pin_folders::set(&space, &folders);
        for w in crate::windows::all() {
            w.browser.tell(crate::browser::Event::Tabs);
        }
    });
}

/// New Live Folder: the address asked for, a feed found there, and a folder
/// made with its name and posts. Nothing is made for an address with no
/// feed; it says so.
pub fn ask(browser: &crate::browser::BrowserRef, parent: Option<&str>) {
    let Some(win) = crate::windows::front() else {
        return;
    };
    let window = win.window.clone();
    let (browser, parent) = (browser.clone(), parent.map(String::from));
    let parent_window = window.clone();
    crate::dialogs::ask_name(
        &parent_window,
        "New Live Folder",
        "A feed’s address, or a site’s that has one. Its latest posts fill the folder, kept fresh every half hour.",
        "https://example.com/feed.xml",
        "Add",
        move |text| {
            let Some(url) = address(text) else {
                crate::dialogs::tell(
                    &window,
                    "That isn’t a web address",
                    "A feed’s address starts with https:// or http://.",
                );
                return;
            };
            let (browser, parent, window) = (browser.clone(), parent.clone(), window.clone());
            let asked = url.clone();
            load(&url, move |result| match result {
                Ok(read) => {
                    browser.new_live_folder(read, parent.as_deref());
                }
                Err(problem) => {
                    crate::dialogs::tell(&window, "No feed found", &problem.said(&asked));
                }
            });
        },
    );
}

/// A folder deleted: nothing more to say about it.
pub fn forget(id: &str) {
    FAILED.with(|f| f.borrow_mut().remove(id));
}

impl crate::browser::Browser {
    /// A live folder made from a feed read, inside `parent` if one may be
    /// made there, else at the top.
    pub fn new_live_folder(&self, read: Read, parent: Option<&str>) -> String {
        let mut folders = self.pin_folders();
        let parent = parent.filter(|p| crate::pin_folders::can_make(Some(p), &folders));
        let mut made = PinFolder::new(
            &crate::ids::uuid(),
            &read.title.chars().take(200).collect::<String>(),
            parent,
        );
        made.feed = Some(read.feed);
        made.items = Some(read.items);
        let id = made.id.clone();
        folders.push(made);
        crate::pin_folders::set(&self.space.borrow(), &folders);
        self.tell(crate::browser::Event::Tabs);
        id
    }

    /// A post picked: its page in a new tab in front, as a bookmark opened in
    /// a new tab. The folder's line stays a line, not a pin.
    pub fn open_feed_item(&self, item: &FeedItem) {
        self.open(Some(&item.link), false);
    }
}

// MARK: - Feed

/// What a feed said: its name, its address (the one found, when a page's was
/// given), and its latest posts, at most MOST.
#[derive(Clone, Debug, PartialEq)]
pub struct Read {
    pub title: String,
    pub feed: String,
    pub items: Vec<FeedItem>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Problem {
    Network,
    TooBig,
    NotAFeed,
}

fn host_or_all(url: &str) -> String {
    url::Url::parse(url)
        .ok()
        .and_then(|u| u.host_str().map(String::from))
        .unwrap_or_else(|| url.to_string())
}

impl Problem {
    pub fn said(&self, url: &str) -> String {
        match self {
            Problem::Network => format!("{} couldn’t be reached.", host_or_all(url)),
            Problem::TooBig => format!("What {} sent is too large to be a feed.", host_or_all(url)),
            Problem::NotAFeed => {
                format!("There’s no RSS or Atom feed at {url}, nor one that page points to.")
            }
        }
    }
}

pub const MAX_BYTES: usize = 2_000_000;

/// What was typed, as an address: a bare `example.com/feed` is https.
pub fn address(text: &str) -> Option<String> {
    let text = text.trim();
    if text.is_empty() || text.contains(' ') {
        return None;
    }
    let full = if text.contains("://") {
        text.to_string()
    } else {
        format!("https://{text}")
    };
    let url = url::Url::parse(&full).ok()?;
    let scheme = url.scheme().to_lowercase();
    if (scheme != "https" && scheme != "http") || url.host_str().is_none_or(str::is_empty) {
        return None;
    }
    Some(full)
}

/// The feed at `url`, or, for a page, the feed the page points to.
pub fn load(url: &str, done: impl FnOnce(Result<Read, Problem>) + 'static) {
    let url = url.to_string();
    gtk::glib::MainContext::default().spawn_local(async move {
        let result = match fetch(&url).await {
            Err(p) => Err(p),
            Ok(data) => match parse(&data, &url) {
                Some(read) => Ok(read),
                None => match discover(&data, &url).filter(|f| *f != url) {
                    None => Err(Problem::NotAFeed),
                    Some(found) => match fetch(&found).await {
                        Err(p) => Err(p),
                        Ok(data) => parse(&data, &found).ok_or(Problem::NotAFeed),
                    },
                },
            },
        };
        done(result);
    });
}

/// A plain request on a session of its own that keeps nothing and sends no
/// sign-in: no cookie jar, no cache, a timeout.
async fn fetch(url: &str) -> Result<Vec<u8>, Problem> {
    use gtk::gio::prelude::*;
    use soup::prelude::*;
    let scheme = url.split(':').next().unwrap_or("").to_lowercase();
    if scheme != "https" && scheme != "http" {
        return Err(Problem::NotAFeed);
    }
    let Ok(message) = soup::Message::new("GET", url) else {
        return Err(Problem::NotAFeed);
    };
    if let Some(headers) = message.request_headers() {
        headers.append(
            "Accept",
            "application/rss+xml, application/atom+xml, application/xml;q=0.9, text/xml;q=0.9, text/html;q=0.5, */*;q=0.1",
        );
    }
    let session = soup::Session::new();
    session.set_timeout(30);
    let stream = session
        .send_future(&message, gtk::glib::Priority::DEFAULT)
        .await
        .map_err(|_| Problem::Network)?;
    let status = message.status_code();
    if !(200..300).contains(&status) {
        return Err(Problem::Network);
    }
    if message
        .response_headers()
        .map(|h| h.content_length())
        .is_some_and(|l| l as usize > MAX_BYTES)
    {
        return Err(Problem::TooBig);
    }
    let mut data = Vec::new();
    loop {
        let chunk = stream
            .read_bytes_future(64 * 1024, gtk::glib::Priority::DEFAULT)
            .await
            .map_err(|_| Problem::Network)?;
        if chunk.is_empty() {
            break;
        }
        data.extend_from_slice(&chunk);
        if data.len() > MAX_BYTES {
            return Err(Problem::TooBig);
        }
    }
    Ok(data)
}

/// A refetch's posts wearing the ids they already had, by link, so the
/// column doesn't draw the same post anew and an unchanged feed changes
/// nothing on disk.
pub fn keeping_ids(fresh: Vec<FeedItem>, old: &[FeedItem]) -> Vec<FeedItem> {
    let mut ids: HashMap<&str, &str> = HashMap::new();
    for o in old {
        ids.entry(o.link.as_str()).or_insert(o.id.as_str());
    }
    fresh
        .into_iter()
        .map(|mut item| {
            if let Some(id) = ids.get(item.link.as_str()) {
                item.id = id.to_string();
            }
            item
        })
        .collect()
}

// MARK: - reading

/// RSS 2.0 (and 1.0) or Atom; None for anything else, a web page among them.
/// A feed that breaks off part way keeps the posts read before.
pub fn parse(data: &[u8], url: &str) -> Option<Read> {
    let mut reader = FeedReader::new(url);
    reader.run(data);
    if !reader.is_feed {
        return None;
    }
    let mut seen = HashSet::new();
    let items: Vec<FeedItem> = reader
        .items
        .into_iter()
        .filter(|i| seen.insert(i.link.clone()))
        .take(MOST)
        .collect();
    let title = clean(reader.title.as_deref().unwrap_or(""), false);
    Some(Read {
        title: if title.is_empty() {
            url::Url::parse(url)
                .ok()
                .and_then(|u| u.host_str().map(String::from))
                .unwrap_or_else(|| "Live Folder".into())
        } else {
            title
        },
        feed: url.to_string(),
        items,
    })
}

static LINK_TAG: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)<link\b[^>]*>").unwrap());
static ATTRIBUTE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r#"([A-Za-z_:][-A-Za-z0-9_:.]*)\s*=\s*(?:"([^"]*)"|'([^']*)'|([^\s"'>]+))"#).unwrap()
});
static MARKUP: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"<[^>]*>").unwrap());
static ENTITY: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"&(#[xX][0-9A-Fa-f]{1,6}|#[0-9]{1,7}|[A-Za-z]{2,8});").unwrap());

/// A page's own feed: the first `<link rel="alternate">` of an RSS or Atom
/// type in it, against the page's address.
pub fn discover(data: &[u8], page: &str) -> Option<String> {
    let data = &data[..data.len().min(MAX_BYTES)];
    let html = match std::str::from_utf8(data) {
        Ok(s) => s.to_string(),
        Err(_) => data.iter().map(|&b| b as char).collect(),
    };
    let base = url::Url::parse(page).ok()?;
    for tag in LINK_TAG.find_iter(&html) {
        let attributes = attributes(tag.as_str());
        let rel = attributes
            .get("rel")
            .map(|r| r.to_lowercase())
            .unwrap_or_default();
        let kind = attributes
            .get("type")
            .map(|t| t.to_lowercase())
            .unwrap_or_default();
        if !rel.split(' ').any(|r| r == "alternate")
            || (kind != "application/rss+xml" && kind != "application/atom+xml")
        {
            continue;
        }
        let Some(href) = attributes.get("href").map(|h| decode(h)) else {
            continue;
        };
        let Ok(url) = base.join(href.trim()) else {
            continue;
        };
        if url.scheme() == "https" || url.scheme() == "http" {
            return Some(url.to_string());
        }
    }
    None
}

/// A tag's attributes, names lowercased, quoted either way or not.
fn attributes(tag: &str) -> HashMap<String, String> {
    let mut out = HashMap::new();
    for c in ATTRIBUTE.captures_iter(tag) {
        let value = c
            .get(2)
            .or(c.get(3))
            .or(c.get(4))
            .map(|m| m.as_str())
            .unwrap_or("");
        out.insert(c[1].to_lowercase(), value.to_string());
    }
    out
}

/// A title as a line: tags taken out of one sent as HTML, entities a feed
/// escaped twice read, and the spaces made one.
pub fn clean(text: &str, html: bool) -> String {
    let mut text = text.to_string();
    if html {
        text = MARKUP.replace_all(&text, "").into_owned();
    }
    text = decode(&text);
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// The entities a title carries most: &amp; and friends, and numbers.
pub fn decode(text: &str) -> String {
    if !text.contains('&') {
        return text.to_string();
    }
    let named = |n: &str| -> Option<&'static str> {
        Some(match n {
            "amp" => "&",
            "lt" => "<",
            "gt" => ">",
            "quot" => "\"",
            "apos" => "'",
            "nbsp" => " ",
            "#39" => "'",
            "hellip" => "…",
            "mdash" => "—",
            "ndash" => "–",
            "rsquo" => "’",
            "lsquo" => "‘",
            "rdquo" => "”",
            "ldquo" => "“",
            _ => return None,
        })
    };
    ENTITY
        .replace_all(text, |c: &regex::Captures| {
            let name = &c[1];
            if let Some(known) = named(name).or_else(|| named(&name.to_lowercase())) {
                return known.to_string();
            }
            let number = if let Some(hex) = name.strip_prefix("#x").or(name.strip_prefix("#X")) {
                u32::from_str_radix(hex, 16).ok()
            } else if let Some(dec) = name.strip_prefix('#') {
                dec.parse().ok()
            } else {
                None
            };
            number
                .and_then(char::from_u32)
                .map(String::from)
                .unwrap_or_else(|| c[0].to_string())
        })
        .into_owned()
}

/// The XML reader for RSS and Atom: the feed's title, and each post's title
/// and link. Text is taken from the title, link and guid directly in a
/// channel, feed, item or entry, so a post's source or media title is not.
struct FeedReader {
    base: Option<url::Url>,
    is_feed: bool,
    title: Option<String>,
    items: Vec<FeedItem>,
    path: Vec<String>,
    in_post: bool,
    post_title: Option<String>,
    post_html: bool,
    post_link: Option<String>,
    post_guid: Option<String>,
    guid_is_link: bool,
    /// The element whose text is being gathered, and how deep it started.
    gathering: Option<(String, usize)>,
    text: String,
    title_html: bool,
}

impl FeedReader {
    fn new(base: &str) -> FeedReader {
        FeedReader {
            base: url::Url::parse(base).ok(),
            is_feed: false,
            title: None,
            items: Vec::new(),
            path: Vec::new(),
            in_post: false,
            post_title: None,
            post_html: false,
            post_link: None,
            post_guid: None,
            guid_is_link: true,
            gathering: None,
            text: String::new(),
            title_html: false,
        }
    }

    fn local(name: &str) -> String {
        name.rsplit(':').next().unwrap_or(name).to_lowercase()
    }

    fn run(&mut self, data: &[u8]) {
        use quick_xml::events::Event;
        let mut reader = quick_xml::Reader::from_reader(data);
        reader.config_mut().trim_text(false);
        let mut buf = Vec::new();
        loop {
            match reader.read_event_into(&mut buf) {
                Ok(Event::Start(e)) => {
                    let attrs = Self::attrs(&e);
                    self.start(&Self::local(e.name().into_inner()), &attrs);
                }
                Ok(Event::Empty(e)) => {
                    let attrs = Self::attrs(&e);
                    let name = Self::local(e.name().into_inner());
                    self.start(&name, &attrs);
                    if self.end(&name) {
                        return;
                    }
                }
                Ok(Event::End(e)) => {
                    if self.end(&Self::local(e.name().into_inner())) {
                        return;
                    }
                }
                Ok(Event::Text(t)) => {
                    if self.gathering.is_some() {
                        let s: &str = t.as_ref();
                        match quick_xml::escape::unescape(s) {
                            Ok(u) => self.text += &u,
                            Err(_) => return,
                        }
                    }
                }
                Ok(Event::GeneralRef(r)) => {
                    if self.gathering.is_some() {
                        let name: &str = r.as_ref();
                        let s = format!("&{name};");
                        match quick_xml::escape::unescape(&s) {
                            Ok(u) => self.text += &u,
                            // XMLParser stops at an entity XML doesn't know.
                            Err(_) => return,
                        }
                    }
                }
                Ok(Event::CData(c)) => {
                    if self.gathering.is_some() {
                        {
                            let c: &str = c.as_ref();
                            self.text += c;
                        }
                    }
                }
                Ok(Event::Eof) | Err(_) => return,
                Ok(_) => {}
            }
            buf.clear();
        }
    }

    fn attrs(e: &quick_xml::events::BytesStart) -> HashMap<String, String> {
        e.attributes()
            .flatten()
            .map(|a| {
                let key = a.key.into_inner().to_string();
                let value = a
                    .unescape_value()
                    .map(|v| v.into_owned())
                    .unwrap_or_default();
                (key, value)
            })
            .collect()
    }

    fn start(&mut self, name: &str, attributes: &HashMap<String, String>) {
        let parent = self.path.last().cloned();
        let parent = parent.as_deref();
        self.path.push(name.to_string());
        if self.path.len() == 1 {
            self.is_feed = ["rss", "feed", "rdf"].contains(&name);
        }
        if !self.is_feed || self.gathering.is_some() {
            return;
        }
        match name {
            "item" | "entry" => {
                self.in_post = true;
                self.post_title = None;
                self.post_link = None;
                self.post_guid = None;
                self.post_html = false;
                self.guid_is_link = true;
            }
            "title" if matches!(parent, Some("item" | "entry" | "channel" | "feed")) => {
                self.gathering = Some((name.into(), self.path.len()));
                self.text.clear();
                self.title_html = matches!(
                    attributes.get("type").map(|t| t.to_lowercase()).as_deref(),
                    Some("html" | "xhtml")
                );
            }
            "link" if self.in_post && matches!(parent, Some("item" | "entry")) => {
                if let Some(href) = attributes.get("href") {
                    // Atom: the page is the alternate link, or one with no rel.
                    let rel = attributes
                        .get("rel")
                        .map(|r| r.to_lowercase())
                        .unwrap_or_else(|| "alternate".into());
                    if rel == "alternate" && self.post_link.is_none() {
                        self.post_link = Some(href.clone());
                    }
                } else {
                    self.gathering = Some((name.into(), self.path.len()));
                    self.text.clear();
                }
            }
            "guid" if self.in_post && parent == Some("item") => {
                self.guid_is_link = attributes
                    .get("isPermaLink")
                    .map(|v| v.to_lowercase())
                    .as_deref()
                    != Some("false");
                self.gathering = Some((name.into(), self.path.len()));
                self.text.clear();
            }
            _ => {}
        }
    }

    /// True once enough is read: the rest of a long feed goes unread.
    fn end(&mut self, name: &str) -> bool {
        let depth = self.path.len();
        let result = self.ended(name, depth);
        self.path.pop();
        result
    }

    fn ended(&mut self, name: &str, depth: usize) -> bool {
        if let Some((g, d)) = &self.gathering {
            if *d == depth && g == name {
                self.gathering = None;
                let value = self.text.trim().to_string();
                match name {
                    "title" => {
                        if self.in_post {
                            self.post_title = Some(value);
                            self.post_html = self.title_html;
                        } else if self.title.is_none() {
                            self.title = Some(value);
                        }
                    }
                    "link" => {
                        if self.post_link.is_none() && !value.is_empty() {
                            self.post_link = Some(value);
                        }
                    }
                    "guid" => self.post_guid = Some(value),
                    _ => {}
                }
                return false;
            }
        }
        if !(name == "item" || name == "entry") || !self.in_post {
            return false;
        }
        self.in_post = false;
        let raw = self.post_link.clone().or_else(|| {
            if self.guid_is_link {
                self.post_guid.clone()
            } else {
                None
            }
        });
        let Some(raw) = raw else { return false };
        let link = match &self.base {
            Some(b) => b.join(raw.trim()),
            None => url::Url::parse(raw.trim()),
        };
        let Ok(link) = link else { return false };
        if link.scheme() != "https" && link.scheme() != "http" {
            return false;
        }
        let mut said = clean(self.post_title.as_deref().unwrap_or(""), self.post_html);
        // No title: where it goes, as a bookmark with none reads.
        if said.is_empty() {
            let path = link.path();
            said = format!(
                "{}{}",
                link.host_str().unwrap_or(""),
                if path == "/" { "" } else { path }
            );
        }
        self.items.push(FeedItem {
            id: crate::ids::uuid(),
            title: said.chars().take(300).collect(),
            link: link.to_string(),
        });
        // Enough, with room for repeats: the rest of a long feed goes unread.
        self.items.len() >= MOST * 2
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const BASE: &str = "https://blog.example/feeds/main.xml";

    fn read(xml: &str) -> Read {
        parse(xml.as_bytes(), BASE).expect("a feed")
    }

    fn titles(r: &Read) -> Vec<&str> {
        r.items.iter().map(|i| i.title.as_str()).collect()
    }

    #[test]
    fn rss_reads_titles_links_and_the_feeds_name() {
        let r = read(
            r#"<?xml version="1.0" encoding="UTF-8"?>
        <rss version="2.0"><channel>
          <title>A Blog</title><link>https://blog.example/</link>
          <item><title>First post</title><link>https://blog.example/1</link></item>
          <item><title>Second post</title><link>https://blog.example/2</link></item>
        </channel></rss>"#,
        );
        assert_eq!(r.title, "A Blog");
        assert_eq!(r.feed, BASE);
        assert_eq!(titles(&r), ["First post", "Second post"]);
        let links: Vec<_> = r.items.iter().map(|i| i.link.as_str()).collect();
        assert_eq!(links, ["https://blog.example/1", "https://blog.example/2"]);
    }

    #[test]
    fn cdata_and_entities_read_as_text() {
        let r = read(
            "<rss version=\"2.0\"><channel><title>Tom &amp; Jerry&#8217;s</title>
          <item><title><![CDATA[Cats <b>&</b> dogs]]></title><link>https://x.example/a</link></item>
          <item><title>Fish &amp;amp; chips &#x2014; again</title><link>https://x.example/b</link></item>
          <item><title>  spread
              over lines  </title><link>https://x.example/c</link></item>
        </channel></rss>",
        );
        assert_eq!(r.title, "Tom & Jerry’s");
        assert_eq!(
            titles(&r),
            [
                "Cats <b>&</b> dogs",
                "Fish & chips — again",
                "spread over lines"
            ]
        );
    }

    #[test]
    fn a_post_with_no_title_is_called_where_it_goes_and_one_with_no_link_is_left_out() {
        let r = read(
            r#"<rss version="2.0"><channel><title>T</title>
          <item><link>https://x.example/notes/7</link></item>
          <item><title>Nowhere</title></item>
          <item><title>By guid</title><guid>https://x.example/g</guid></item>
          <item><title>Not a link</title><guid isPermaLink="false">tag:x,1</guid></item>
        </channel></rss>"#,
        );
        assert_eq!(titles(&r), ["x.example/notes/7", "By guid"]);
    }

    #[test]
    fn relative_links_are_read_against_the_feed_and_only_web_ones_kept() {
        let r = read(
            r#"<rss version="2.0"><channel><title>T</title>
          <item><title>Root</title><link>/posts/1</link></item>
          <item><title>Beside</title><link>two.html</link></item>
          <item><title>Script</title><link>javascript:alert(1)</link></item>
        </channel></rss>"#,
        );
        let links: Vec<_> = r.items.iter().map(|i| i.link.as_str()).collect();
        assert_eq!(
            links,
            [
                "https://blog.example/posts/1",
                "https://blog.example/feeds/two.html"
            ]
        );
    }

    #[test]
    fn atom_reads_the_alternate_link_and_html_titles() {
        let r = read(
            r#"<?xml version="1.0" encoding="utf-8"?>
        <feed xmlns="http://www.w3.org/2005/Atom">
          <title type="text">Releases from owner/repo</title>
          <link rel="self" href="https://github.com/owner/repo/releases.atom"/>
          <entry>
            <title type="html">v1.2 &lt;em&gt;stable&lt;/em&gt;</title>
            <link rel="self" href="https://api.example/entries/1"/>
            <link rel="alternate" type="text/html" href="/owner/repo/releases/tag/v1.2"/>
            <source><title>Not this one</title></source>
          </entry>
          <entry><title>No rel</title><link href="https://x.example/norel"/></entry>
          <entry><title>Only self</title><link rel="self" href="https://x.example/self"/></entry>
        </feed>"#,
        );
        assert_eq!(r.title, "Releases from owner/repo");
        assert_eq!(titles(&r), ["v1.2 stable", "No rel"]);
        assert_eq!(
            r.items[0].link,
            "https://blog.example/owner/repo/releases/tag/v1.2"
        );
    }

    #[test]
    fn rss1_is_a_feed_too() {
        let r = read(
            r#"<rdf:RDF xmlns:rdf="http://www.w3.org/1999/02/22-rdf-syntax-ns#" xmlns="http://purl.org/rss/1.0/">
          <channel><title>Old School</title></channel>
          <item><title>One</title><link>https://x.example/1</link></item>
        </rdf:RDF>"#,
        );
        assert_eq!(r.title, "Old School");
        assert_eq!(titles(&r), ["One"]);
    }

    #[test]
    fn a_feed_with_no_name_is_called_by_its_site() {
        let r = read(
            r#"<rss version="2.0"><channel><item><title>A</title><link>https://x.example/a</link></item></channel></rss>"#,
        );
        assert_eq!(r.title, "blog.example");
    }

    #[test]
    fn at_most_twelve_and_no_repeats() {
        let items: String = (1..=30)
            .map(|n| {
                format!(
                    "<item><title>P{n}</title><link>https://x.example/{}</link></item>",
                    if n == 2 { 1 } else { n }
                )
            })
            .collect();
        let r = read(&format!(
            "<rss version=\"2.0\"><channel><title>T</title>{items}</channel></rss>"
        ));
        assert_eq!(r.items.len(), MOST);
        assert_eq!(titles(&r)[..2], ["P1", "P3"]);
    }

    #[test]
    fn a_page_or_broken_xml_is_no_feed_but_keeps_what_was_read() {
        assert!(
            parse(
                b"<!doctype html><html><head><title>x</title></head></html>",
                BASE
            )
            .is_none()
        );
        assert!(parse(b"not xml at all", BASE).is_none());
        let broken = read(
            "<rss version=\"2.0\"><channel><title>T</title><item><title>Kept</title><link>https://x.example/k</link></item><item><title>Bad &nbsp; entity",
        );
        assert_eq!(titles(&broken), ["Kept"]);
    }

    #[test]
    fn a_pages_feed_is_found_from_its_alternate_link() {
        let page = "https://site.example/blog/";
        let html = r#"<!doctype html><html><head>
        <link rel="stylesheet" href="/s.css">
        <link rel="alternate" type="application/json" href="/feed.json">
        <LINK REL='alternate' TYPE='application/atom+xml' TITLE='Atom' HREF='atom.xml?a=1&amp;b=2'>
        <link rel="alternate" type="application/rss+xml" href="/rss.xml">
        </head></html>"#;
        assert_eq!(
            discover(html.as_bytes(), page).as_deref(),
            Some("https://site.example/blog/atom.xml?a=1&b=2")
        );
        assert_eq!(
            discover(
                b"<html><link rel=alternate type=application/rss+xml href=\"javascript:x\"></html>",
                page
            ),
            None
        );
        assert_eq!(discover(b"<html><head></head></html>", page), None);
    }

    #[test]
    fn what_is_typed_is_a_web_address_or_nothing() {
        assert_eq!(
            address("example.com/feed").as_deref(),
            Some("https://example.com/feed")
        );
        assert_eq!(
            address("  http://example.com/rss  ").as_deref(),
            Some("http://example.com/rss")
        );
        assert_eq!(address("file:///etc/passwd"), None);
        assert_eq!(address("javascript:alert(1)"), None);
        assert_eq!(address("two words"), None);
        assert_eq!(address(""), None);
    }

    #[test]
    fn a_refetch_keeps_each_posts_id_by_link() {
        let item = |id: &str, t: &str, l: &str| FeedItem {
            id: id.into(),
            title: t.into(),
            link: l.into(),
        };
        let old = vec![item("1", "A", "https://x.example/a")];
        let fresh = vec![
            item("2", "B", "https://x.example/b"),
            item("3", "A", "https://x.example/a"),
        ];
        let kept = keeping_ids(fresh.clone(), &old);
        assert_eq!(kept[1], old[0]);
        assert_eq!(kept[0], fresh[0]);
    }
}
