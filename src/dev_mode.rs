//! Port of DevMode.swift: Developer Mode, site by site — the page's whole
//! address and a slim bar of the tools you reach for while building a site:
//! the Web Inspector, a reload that skips the cache, and a cache kept off
//! for the site's reloads.
//!
//! On by itself for a site on this machine — localhost, 127.0.0.1, [::1],
//! and names ending in .localhost or .test — unless Settings › About ›
//! Developer says otherwise; turned on or off for any site from its site
//! card or with ⇧⌥⌘I, and remembered for that site. Nothing changes for any
//! other site: someone who never runs a local server never sees it.
//!
//! The bar floats over the page's bottom corner, as the link bubble does,
//! rather than taking a line of the window: the page keeps its size, which
//! is what a developer is looking at. × turns it off for the site.

use crate::browser::BrowserRef;
use gtk::prelude::*;
use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet};

/// The settings key for the choices made site by site.
pub const SITES_KEY: &str = "developer.sites";

thread_local! {
    /// The same for private tabs, which remember nothing: for as long as
    /// Search runs.
    static SHY: RefCell<BTreeMap<String, bool>> = RefCell::new(BTreeMap::new());
    /// Sites whose reloads skip the cache, until Search quits: a switch you
    /// flip while working, not a setting to find again weeks later.
    static CACHE_OFF: RefCell<BTreeSet<String>> = RefCell::new(BTreeSet::new());
    static WATCHERS: RefCell<Vec<Box<dyn Fn()>>> = RefCell::new(Vec::new());
}

fn sites() -> BTreeMap<String, bool> {
    crate::store::settings().get(SITES_KEY).unwrap_or_default()
}

fn write(sites: &BTreeMap<String, bool>) {
    if sites.is_empty() {
        crate::store::settings().remove(SITES_KEY);
    } else {
        crate::store::settings().set_codable(SITES_KEY, sites);
    }
}

/// Settings › About › Developer: whether a site on this machine turns it
/// on by itself.
pub fn local() -> bool {
    crate::prefs::with(|p| p.developer_local())
}

/// The host as kept: lowercased, without IPv6's brackets. Only http(s)
/// pages have one.
pub fn host(url: Option<&str>) -> Option<String> {
    let url = url::Url::parse(url?).ok()?;
    if !matches!(url.scheme(), "http" | "https") {
        return None;
    }
    let mut host = url.host_str()?.to_lowercase();
    if host.is_empty() {
        return None;
    }
    if host.starts_with('[') && host.ends_with(']') {
        host = host[1..host.len() - 1].to_string();
    }
    Some(host)
}

/// A name or address that only ever means this machine, or one a developer
/// gave a site of their own: localhost and its subdomains, the loopback
/// addresses, and .test, which is never a real site (RFC 6761).
pub fn is_local(host: &str) -> bool {
    let mut host = host.to_lowercase();
    if host.starts_with('[') && host.ends_with(']') {
        host = host[1..host.len() - 1].to_string();
    }
    if host.ends_with('.') {
        host.pop();
    }
    if host == "localhost" || host == "::1" || host == "0.0.0.0" {
        return true;
    }
    if host.ends_with(".localhost") || host.ends_with(".test") {
        return true;
    }
    // 127.0.0.0/8, written out in full.
    let parts: Vec<&str> = host.split('.').collect();
    parts.len() == 4
        && parts[0] == "127"
        && parts
            .iter()
            .all(|p| !p.is_empty() && p.len() <= 3 && p.parse::<u8>().is_ok())
}

/// Whether the page at `url` is in Developer Mode.
pub fn is_on(url: Option<&str>, shy: bool) -> bool {
    let Some(host) = host(url) else { return false };
    if shy && let Some(chosen) = SHY.with(|s| s.borrow().get(&host).copied()) {
        return chosen;
    }
    if let Some(chosen) = sites().get(&host) {
        return *chosen;
    }
    local() && is_local(&host)
}

pub fn is_on_tab(tab: &crate::tab::Tab) -> bool {
    is_on(tab.page_address().as_deref(), tab.shy)
}

/// Turned on or off for the site at `url`. Back to what it would be by
/// itself, nothing is kept.
pub fn set(on: bool, url: Option<&str>, shy: bool) {
    let Some(host) = host(url) else { return };
    let by_itself = local() && is_local(&host);
    if shy {
        SHY.with(|s| s.borrow_mut().insert(host, on));
        tell();
        return;
    }
    let mut sites = sites();
    if on == by_itself {
        sites.remove(&host);
    } else {
        sites.insert(host, on);
    }
    write(&sites);
    tell();
}

pub fn toggle(tab: &crate::tab::Tab) {
    set(!is_on_tab(tab), tab.page_address().as_deref(), tab.shy);
}

/// Whether reloads of the site at `url` skip the cache.
pub fn skips_cache(url: Option<&str>) -> bool {
    let Some(host) = host(url) else { return false };
    CACHE_OFF.with(|c| c.borrow().contains(&host))
}

pub fn set_skips_cache(on: bool, url: Option<&str>) {
    let Some(host) = host(url) else { return };
    CACHE_OFF.with(|c| {
        let mut c = c.borrow_mut();
        if on {
            c.insert(host);
        } else {
            c.remove(&host);
        }
    });
    tell();
}

/// The bar follows every change, as upstream's @Published does.
pub fn when_it_changes(watcher: impl Fn() + 'static) {
    WATCHERS.with(|w| w.borrow_mut().push(Box::new(watcher)));
}

fn tell() {
    WATCHERS.with(|w| {
        for watcher in w.borrow().iter() {
            watcher();
        }
    });
}

/// ⇧⌥⌘I, and the site card's switch: Developer Mode for the site in front.
pub fn toggle_front(browser: &BrowserRef) {
    if let Some(tab) = browser.active()
        && host(tab.page_address().as_deref()).is_some()
    {
        toggle(&tab);
    }
}

/// The bar, over the page's bottom corner while its site is in Developer
/// Mode: the whole address, then the tools.
pub fn bar(browser: &BrowserRef) -> gtk::Widget {
    let holder = gtk::Box::new(gtk::Orientation::Horizontal, 2);
    holder.add_css_class("dev-bar");
    holder.set_halign(gtk::Align::End);
    holder.set_valign(gtk::Align::End);
    holder.set_margin_bottom(10);
    holder.set_margin_end(10);
    holder.set_visible(false);
    let b = browser.clone();
    let h = holder.clone();
    let fill = move || {
        while let Some(c) = h.first_child() {
            h.remove(&c);
        }
        let Some(tab) = b.active().filter(|t| is_on_tab(t)) else {
            h.set_visible(false);
            return;
        };
        let Some(url) = tab.page_address() else {
            h.set_visible(false);
            return;
        };
        let sign = gtk::Image::from_icon_name("utilities-terminal-symbolic");
        sign.add_css_class("dev-sign");
        sign.set_tooltip_text(Some("Developer Mode"));
        h.append(&sign);
        // The whole address, selectable to copy a part of it.
        let line = gtk::Label::new(Some(&url));
        line.add_css_class("dev-address");
        line.set_selectable(true);
        line.set_ellipsize(gtk::pango::EllipsizeMode::Middle);
        line.set_max_width_chars(60);
        h.append(&line);
        h.append(&gtk::Separator::new(gtk::Orientation::Vertical));
        h.append(&tool(
            "applications-engineering-symbolic",
            "Web Inspector",
            Some("view.inspector"),
            false,
            {
                let b = b.clone();
                move || {
                    if let Some(w) = crate::windows::of(&b) {
                        let _ = WidgetExt::activate_action(&w.window, "win.inspect", None);
                    }
                }
            },
        ));
        h.append(&tool(
            "view-refresh-symbolic",
            "Reload Ignoring Cache",
            Some("view.reloadOrigin"),
            false,
            {
                let b = b.clone();
                move || {
                    if let Some(w) = crate::windows::of(&b) {
                        let _ = WidgetExt::activate_action(&w.window, "win.reload-hard", None);
                    }
                }
            },
        ));
        let no_cache = skips_cache(Some(&url));
        h.append(&tool(
            "drive-harddisk-symbolic",
            if no_cache {
                "Cache Off for This Site's Reloads — Turn On"
            } else {
                "Turn Cache Off for This Site's Reloads"
            },
            None,
            no_cache,
            {
                let url = url.clone();
                move || set_skips_cache(!no_cache, Some(&url))
            },
        ));
        h.append(&tool(
            "window-close-symbolic",
            "Turn Off Developer Mode for This Site",
            Some("view.developerMode"),
            false,
            {
                let url = url.clone();
                let shy = tab.shy;
                move || set(false, Some(&url), shy)
            },
        ));
        h.set_visible(true);
    };
    fill();
    let again = std::rc::Rc::new(fill);
    let a = again.clone();
    when_it_changes(move || a());
    let a = again.clone();
    browser.watch(move |_, e| {
        use crate::browser::Event;
        use crate::tab::Change;
        if matches!(
            e,
            Event::Active | Event::Tabs | Event::Tab(_, Change::Address | Change::Built)
        ) {
            a();
        }
    });
    holder.upcast()
}

fn tool(
    icon: &str,
    help: &str,
    keys: Option<&str>,
    on: bool,
    act: impl Fn() + 'static,
) -> gtk::Button {
    let button = gtk::Button::from_icon_name(icon);
    button.add_css_class("dev-tool");
    if on {
        button.add_css_class("on");
    }
    let said = keys
        .and_then(|id| crate::shortcuts::with(|s| s.display(id)))
        .map(|k| format!("{help} ({k})"))
        .unwrap_or_else(|| help.to_string());
    button.set_tooltip_text(Some(&said));
    button.update_property(&[gtk::accessible::Property::Label(help)]);
    button.connect_clicked(move |_| act());
    button
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Only this machine's names and addresses turn it on by themselves.
    #[test]
    fn what_counts_as_local() {
        for host in [
            "localhost",
            "LOCALHOST.",
            "api.localhost",
            "shop.test",
            "127.0.0.1",
            "127.1.2.3",
            "::1",
            "[::1]",
            "0.0.0.0",
        ] {
            assert!(is_local(host), "{host} is this machine");
        }
        for host in [
            "example.com",
            "localhost.example.com",
            "test",
            "127.0.0.256",
            "127.0.0",
            "1270.0.0.1",
            "mytest",
        ] {
            assert!(!is_local(host), "{host} is not");
        }
    }

    /// The host as kept: lowercased, no brackets, http(s) only.
    #[test]
    fn the_host_as_kept() {
        assert_eq!(
            host(Some("https://Example.COM/a")).as_deref(),
            Some("example.com")
        );
        assert_eq!(host(Some("http://[::1]:8080/")).as_deref(), Some("::1"));
        assert_eq!(host(Some("file:///tmp/x.html")), None);
        assert_eq!(host(Some("search://downloads")), None);
        assert_eq!(host(None), None);
    }

    /// Local sites are on by themselves; a choice by hand wins, and a
    /// choice that matches what it would be anyway is not kept.
    #[test]
    fn a_choice_by_hand_wins_and_only_it_is_kept() {
        crate::move_picked::tests::on_webkit(|| {
            let was = crate::prefs::with(|p| p.developer_local());
            crate::prefs::with(|p| p.set_developer_local(true));
            write(&BTreeMap::new());
            assert!(is_on(Some("http://localhost:3000/"), false));
            assert!(!is_on(Some("https://example.com/"), false));
            // Turned off for a local site: kept, since it differs.
            set(false, Some("http://localhost:3000/"), false);
            assert!(!is_on(Some("http://localhost:3000/"), false));
            assert_eq!(sites().get("localhost"), Some(&false));
            // Back on, which is what it would be anyway: nothing is kept.
            set(true, Some("http://localhost:3000/"), false);
            assert!(sites().get("localhost").is_none());
            assert!(is_on(Some("http://localhost:3000/"), false));
            // Turned on for an ordinary site: kept.
            set(true, Some("https://example.com/"), false);
            assert!(is_on(Some("https://example.com/"), false));
            assert_eq!(sites().get("example.com"), Some(&true));
            write(&BTreeMap::new());
            crate::prefs::with(|p| p.set_developer_local(was));
        });
    }

    /// A private tab's choice is kept in memory only.
    #[test]
    fn a_private_tabs_choice_is_never_written() {
        crate::move_picked::tests::on_webkit(|| {
            write(&BTreeMap::new());
            SHY.with(|s| s.borrow_mut().clear());
            set(true, Some("https://shy.example/"), true);
            assert!(is_on(Some("https://shy.example/"), true));
            assert!(
                !is_on(Some("https://shy.example/"), false),
                "not for an ordinary tab"
            );
            assert!(sites().is_empty(), "nothing on disk");
            SHY.with(|s| s.borrow_mut().clear());
        });
    }

    /// The cache switch is this run's, by site.
    #[test]
    fn the_cache_switch_is_by_site() {
        CACHE_OFF.with(|c| c.borrow_mut().clear());
        assert!(!skips_cache(Some("http://localhost/")));
        set_skips_cache(true, Some("http://localhost/"));
        assert!(skips_cache(Some("http://localhost:9000/other")));
        assert!(!skips_cache(Some("https://example.com/")));
        set_skips_cache(false, Some("http://localhost/"));
        assert!(!skips_cache(Some("http://localhost/")));
    }
}
