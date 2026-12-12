//! Port of SpaceRoutes.swift: send links to a space (idea 255; #595, #721):
//! links to chosen sites open in their space, with its sign-ins, as Arc's Air
//! Traffic Control does. After @AdityaAmitK's #596 and #722, made smaller.
//!
//! Off unless turned on in Settings › Spaces & Pins, and only with spaces on.
//! A rule is a site, its subdomains with it, and a space; the most specific
//! site wins. It sends:
//!
//! - a link from another app (Search as the computer's browser);
//! - a link a page opens in a new tab — a target="_blank" click, Ctrl-click,
//!   the middle button, Open Link in New Tab — from a page in another space.
//!
//! The tab opens in that space, and the window that has it, or this one
//! switched to it, comes to it. A link followed in its own tab, an address
//! typed, a private tab's links, a window the page sizes ("Sign in with…",
//! which needs its opener) and anything that isn't http or https stay where
//! they are. So does a link whose rule names a space that has gone: the rule
//! is passed over, and the link opens as it always did.
//!
//! Everything else, if chosen: a web link from another app that no rule
//! names opens in that one space, the way Arc sends everything else to one.
//! Only links from other apps: a page's new-tab links with no rule stay in
//! its space, or every link a page opened would leave it. A small window or
//! the panel asking which space, if on, still comes first for those.

use crate::browser::{Browser, BrowserRef};
use crate::spaces::Space;
use std::collections::HashMap;
use std::rc::Rc;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SpaceRoute {
    /// A host, lowercased, without www.: "notion.so".
    pub site: String,
    pub space: String,
}

impl SpaceRoute {
    pub fn new(site: &str, space: &str) -> SpaceRoute {
        SpaceRoute {
            site: site.to_string(),
            space: space.to_string(),
        }
    }

    pub fn id(&self) -> &str {
        &self.site
    }

    /// As it is kept in the settings: a plain dictionary.
    pub fn plist(&self) -> serde_json::Value {
        serde_json::json!({ "site": self.site, "space": self.space })
    }

    pub fn from_plist(plist: &serde_json::Value) -> Option<SpaceRoute> {
        let entry = plist.as_object()?;
        let site = site(entry.get("site")?.as_str()?)?;
        let space = entry.get("space")?.as_str()?;
        if !is_uuid(space) {
            return None;
        }
        Some(SpaceRoute {
            site,
            space: space.to_string(),
        })
    }
}

/// UUID(uuidString:): 8-4-4-4-12 hex digits.
fn is_uuid(s: &str) -> bool {
    let parts: Vec<&str> = s.split('-').collect();
    parts.len() == 5
        && parts
            .iter()
            .zip([8, 4, 4, 4, 12])
            .all(|(p, n)| p.len() == n && p.chars().all(|c| c.is_ascii_hexdigit()))
}

pub const KEY: &str = "spaces.links";
pub const RULES_KEY: &str = "spaces.links.rules";
pub const OTHER_KEY: &str = "spaces.links.other";

// MARK: - sites

/// What was typed, as the site a rule keeps: "https://www.Notion.so/x",
/// "notion.so" and "*.notion.so" are all "notion.so". None for anything
/// that isn't a host.
pub fn site(typed: &str) -> Option<String> {
    let mut text = typed.trim().to_lowercase();
    if text.starts_with("*.") {
        text.drain(..2);
    }
    if text.is_empty() {
        return None;
    }
    if !text.contains("://") {
        text = format!("https://{text}");
    }
    let url = url::Url::parse(&text).ok()?;
    let host = url.host_str().filter(|h| !h.is_empty())?;
    clean(host)
}

/// The site of a web address; None for anything but http and https.
pub fn site_of(url: &str) -> Option<String> {
    let url = url::Url::parse(url).ok()?;
    if !["http", "https"].contains(&url.scheme().to_lowercase().as_str()) {
        return None;
    }
    clean(&url.host_str()?.to_lowercase())
}

fn clean(host: &str) -> Option<String> {
    let mut host = host.trim_matches(|c| c == '[' || c == ']').to_string();
    if host.ends_with('.') {
        host.pop();
    }
    if host.starts_with("www.") && host[4..].contains('.') {
        host.drain(..4);
    }
    if host.is_empty()
        || host.chars().count() > 253
        || !host
            .chars()
            .all(|c| c.is_alphanumeric() || c == '-' || c == '.' || c == ':')
    {
        return None;
    }
    // An IPv6 address as it is; a name has no empty label, and one with
    // no dot is only ever localhost.
    if host.contains(':') {
        return Some(host);
    }
    if !host.split('.').all(|l| !l.is_empty()) || !(host.contains('.') || host == "localhost") {
        return None;
    }
    Some(host)
}

// MARK: - matching

/// The rule for an address: the one whose site is its host or a domain of
/// it, the longest such site when more than one is.
pub fn match_route<'a>(url: &str, routes: &'a [SpaceRoute]) -> Option<&'a SpaceRoute> {
    let host = site_of(url)?;
    routes
        .iter()
        .filter(|r| {
            host == r.site || (!host.contains(':') && host.ends_with(&format!(".{}", r.site)))
        })
        .max_by_key(|r| r.site.chars().count())
}

/// The space a rule sends an address to: only while the setting and spaces
/// are both on, and only a space that is still there.
pub fn space_for<'a>(
    url: &str,
    routes: &[SpaceRoute],
    on: bool,
    spaces: &'a HashMap<String, Space>,
) -> Option<&'a Space> {
    if !on {
        return None;
    }
    spaces.get(&match_route(url, routes)?.space)
}

/// The spaces there are, by id (Spaces.known).
fn known() -> HashMap<String, Space> {
    crate::spaces::read()
        .into_iter()
        .map(|s| (s.id.clone(), s))
        .collect()
}

fn on() -> bool {
    crate::prefs::with(|p| p.uses_spaces() && p.sends_links_to_spaces())
}

pub fn space_for_url(url: &str) -> Option<Space> {
    let routes = crate::prefs::with(|p| p.space_routes());
    space_for(url, &routes, on(), &known()).cloned()
}

/// The space a link from another app is sent to: its rule's, else the one
/// chosen for everything else, if it is a web link and that space is still
/// there.
pub fn space_for_outside<'a>(
    url: &str,
    routes: &[SpaceRoute],
    other: Option<&str>,
    on: bool,
    spaces: &'a HashMap<String, Space>,
) -> Option<&'a Space> {
    if !on || site_of(url).is_none() {
        return None;
    }
    space_for(url, routes, on, spaces).or_else(|| other.and_then(|o| spaces.get(o)))
}

pub fn space_for_outside_url(url: &str) -> Option<Space> {
    let (routes, other) = crate::prefs::with(|p| (p.space_routes(), p.space_for_other_links()));
    space_for_outside(url, &routes, other.as_deref(), on(), &known()).cloned()
}

/// One site to one space, in place of any rule the site had.
pub fn set(site: &str, space: &str) {
    crate::prefs::with(|p| {
        let mut routes = p.space_routes();
        match routes.iter_mut().find(|r| r.site == site) {
            Some(r) => r.space = space.to_string(),
            None => routes.push(SpaceRoute::new(site, space)),
        }
        p.set_space_routes(&routes);
    });
}

pub fn remove(site: &str) {
    crate::prefs::with(|p| {
        let mut routes = p.space_routes();
        routes.retain(|r| r.site != site);
        p.set_space_routes(&routes);
    });
}

// MARK: - windows

/// The window that is to show `space`: one on screen already in it, the one
/// in front first; otherwise `source`, or a window of the space's profile,
/// switched to it. None if it couldn't be.
pub fn window_for(space: &Space, source: &BrowserRef) -> Option<BrowserRef> {
    let mut windows: Vec<BrowserRef> = crate::windows::front()
        .map(|w| w.browser.clone())
        .into_iter()
        .collect();
    windows.extend(
        crate::windows::all()
            .iter()
            .rev()
            .map(|w| w.browser.clone()),
    );
    window_among(space, source, &windows)
}

/// As `window_for`, from `windows`, the one in front first.
pub fn window_among(
    space: &Space,
    source: &BrowserRef,
    windows: &[BrowserRef],
) -> Option<BrowserRef> {
    if let Some(shown) = windows.iter().find(|b| *b.space.borrow() == space.id) {
        return Some(shown.clone());
    }
    let window = if space.profile_id() == source.profile {
        source.clone()
    } else {
        crate::profiles::open(&space.profile_id())?
    };
    if !crate::prefs::with(|p| p.uses_spaces()) {
        return None;
    }
    window.switch_space(&space.id);
    // With profiles in one window, the switch can bring that profile's
    // window into this one's place (see OneWindow.swift).
    std::iter::once(window)
        .chain(
            crate::windows::all()
                .iter()
                .rev()
                .map(|w| w.browser.clone()),
        )
        .find(|b| *b.space.borrow() == space.id)
}

/// The spaces a rule can name, with the profile's name before each once
/// there is more than one profile.
pub fn choices() -> Vec<(String, String)> {
    let several = crate::profiles::with(|p| p.several());
    crate::spaces::read()
        .into_iter()
        .map(|s| {
            let name = if several {
                format!(
                    "{} › {}",
                    crate::profiles::with(|p| p.profile(&s.profile_id()).name),
                    s.name
                )
            } else {
                s.name.clone()
            };
            (s.id, name)
        })
        .collect()
}

impl Browser {
    /// For a link from another app: the window a rule, or the space for
    /// everything else, sends it to, already in its space. None to open it
    /// as always.
    pub fn routed(self: &Rc<Self>, url: &str) -> Option<BrowserRef> {
        let space = space_for_outside_url(url)?;
        if space.id == *self.space.borrow() {
            return None;
        }
        window_for(&space, self)
    }

    /// A link a page opens in a new tab, opened in front in the space a rule
    /// sends it to. False when no rule sends it out of the page's space.
    pub fn send_to_space(self: &Rc<Self>, url: &str, source: Option<&crate::tab::TabRef>) -> bool {
        let Some(source) = source else { return false };
        if source.shy {
            return false;
        }
        let Some(space) = space_for_url(url) else {
            return false;
        };
        // A small window's page is in the space chosen for it, if one was.
        let here = self
            .parked
            .borrow()
            .iter()
            .find(|(_, (tabs, _))| tabs.iter().any(|t| Rc::ptr_eq(t, source)))
            .map(|(k, _)| k.clone())
            .or_else(|| little_chosen_space(&source.id))
            .unwrap_or_else(|| self.space.borrow().clone());
        if space.id == here {
            return false;
        }
        let Some(target) = window_for(&space, self) else {
            return false;
        };
        target.open(Some(url), false);
        if !Rc::ptr_eq(&target, self) {
            crate::windows::show(&target);
        }
        true
    }
}

/// LittleWindow.holding(id)?.chosenSpace, until Little.swift is ported.
fn little_chosen_space(_tab: &str) -> Option<String> {
    None
}

/// Settings › Spaces & Pins, under Send links to a space: each site and its
/// space, a line to add one, and where everything else from other apps goes.
/// (SwiftUI's SpaceRouteList as GTK rows, for the native Settings.)
pub fn route_list() -> gtk::Box {
    use crate::plate;
    use gtk::prelude::*;
    let list = gtk::Box::new(gtk::Orientation::Vertical, 0);
    let fill: Rc<dyn Fn(&gtk::Box)> = Rc::new(|_| {});
    let fill = Rc::new(std::cell::RefCell::new(fill));
    let f2 = fill.clone();
    *fill.borrow_mut() = Rc::new(move |list: &gtk::Box| {
        while let Some(c) = list.first_child() {
            list.remove(&c);
        }
        let choices = choices();
        for route in crate::prefs::with(|p| p.space_routes()) {
            list.append(&plate::rule(None));
            let detail = choices
                .iter()
                .find(|c| c.0 == route.space)
                .map(|c| format!("Opens in {}", c.1))
                .unwrap_or_else(|| "Its space is gone, so links open as usual".into());
            let site = route.site.clone();
            let again = f2.clone();
            let l = list.clone();
            let remove_pill = plate::pill("Remove", false, move || {
                remove(&site);
                (again.borrow())(&l);
            });
            list.append(&plate::line(
                &route.site,
                Some(&detail),
                Some(remove_pill.upcast_ref()),
            ));
        }
        list.append(&plate::rule(None));
        let add_row = gtk::Box::new(gtk::Orientation::Horizontal, 10);
        add_row.set_margin_start(14);
        add_row.set_margin_end(14);
        add_row.set_margin_top(9);
        add_row.set_margin_bottom(9);
        let typed = gtk::Entry::builder()
            .placeholder_text("notion.so")
            .hexpand(true)
            .build();
        typed.add_css_class("plate-field");
        let names: Vec<&str> = choices.iter().map(|c| c.1.as_str()).collect();
        let picker = gtk::DropDown::from_strings(&names);
        let add = plate::pill("Add", false, || {});
        add.set_sensitive(false);
        add.set_opacity(0.5);
        let a = add.clone();
        typed.connect_changed(move |t| {
            let ok = site(&t.text()).is_some();
            a.set_sensitive(ok);
            a.set_opacity(if ok { 1.0 } else { 0.5 });
        });
        let ids: Vec<String> = choices.iter().map(|c| c.0.clone()).collect();
        let do_add = {
            let (typed, picker, again, l) =
                (typed.clone(), picker.clone(), f2.clone(), list.clone());
            Rc::new(move || {
                let (Some(s), Some(space)) =
                    (site(&typed.text()), ids.get(picker.selected() as usize))
                else {
                    return;
                };
                set(&s, space);
                typed.set_text("");
                (again.borrow())(&l);
            })
        };
        let d = do_add.clone();
        typed.connect_activate(move |_| d());
        add.connect_clicked(move |_| do_add());
        add_row.append(&typed);
        add_row.append(&picker);
        add_row.append(&add);
        list.append(&add_row);
        list.append(&plate::rule(None));
        // A deleted space shows as Current space, which is where links go then.
        let mut other_names = vec!["Current space".to_string()];
        other_names.extend(choices.iter().map(|c| c.1.clone()));
        let refs: Vec<&str> = other_names.iter().map(|s| s.as_str()).collect();
        let other = gtk::DropDown::from_strings(&refs);
        let now = crate::prefs::with(|p| p.space_for_other_links());
        let at = now
            .and_then(|id| choices.iter().position(|c| c.0 == id))
            .map(|i| i + 1)
            .unwrap_or(0);
        other.set_selected(at as u32);
        let ids: Vec<String> = choices.iter().map(|c| c.0.clone()).collect();
        other.connect_selected_notify(move |d| {
            let pick = (d.selected() as usize)
                .checked_sub(1)
                .and_then(|i| ids.get(i).cloned());
            crate::prefs::with(|p| p.set_space_for_other_links(pick.as_deref()));
        });
        list.append(&plate::line(
            "Everything else",
            Some("Default space for links that match no site"),
            Some(other.upcast_ref()),
        ));
    });
    (fill.borrow())(&list);
    list
}

#[cfg(test)]
mod tests {
    use super::*;

    fn space(name: &str, id: &str) -> Space {
        Space {
            id: id.into(),
            name: name.into(),
            ..Space::first()
        }
    }
    const WORK: &str = "6B7C4C1E-0000-4000-8000-0000000000A1";
    const HOME: &str = "6B7C4C1E-0000-4000-8000-0000000000B2";
    fn spaces() -> HashMap<String, Space> {
        [
            (WORK.into(), space("Work", WORK)),
            (HOME.into(), space("Home", HOME)),
        ]
        .into()
    }
    fn gone() -> String {
        "6B7C4C1E-0000-4000-8000-0000000000FF".into()
    }

    #[test]
    fn sites_as_typed() {
        assert_eq!(site("notion.so").as_deref(), Some("notion.so"));
        assert_eq!(
            site("  https://www.Notion.so/page?x=1 ").as_deref(),
            Some("notion.so")
        );
        assert_eq!(site("*.notion.so").as_deref(), Some("notion.so"));
        assert_eq!(site("Docs.Google.com.").as_deref(), Some("docs.google.com"));
        assert_eq!(site("localhost:3000").as_deref(), Some("localhost"));
        assert_eq!(site("127.0.0.1").as_deref(), Some("127.0.0.1"));
        assert_eq!(
            site("www.com").as_deref(),
            Some("www.com"),
            "www. is only dropped before a domain"
        );
        for nothing in ["", "   ", "notion", "a..b", "not a site", "https://"] {
            assert_eq!(site(nothing), None, "{nothing}");
        }
    }

    #[test]
    fn site_of_an_address_is_web_only() {
        assert_eq!(
            site_of("https://www.figma.com/file/1").as_deref(),
            Some("figma.com")
        );
        assert_eq!(site_of("mailto:me@figma.com"), None);
        assert_eq!(site_of("file:///tmp/a.html"), None);
        assert_eq!(site_of("search://settings"), None);
    }

    #[test]
    fn subdomains_match_and_the_most_specific_wins() {
        let routes = [
            SpaceRoute::new("google.com", HOME),
            SpaceRoute::new("docs.google.com", WORK),
        ];
        let m = |u: &str| match_route(u, &routes).map(|r| r.space.clone());
        assert_eq!(m("https://google.com/").as_deref(), Some(HOME));
        assert_eq!(m("https://mail.google.com/x").as_deref(), Some(HOME));
        assert_eq!(m("https://docs.google.com/d/1").as_deref(), Some(WORK));
        assert_eq!(m("http://a.docs.google.com:8080/").as_deref(), Some(WORK));
        assert_eq!(m("https://www.google.com/").as_deref(), Some(HOME));
        assert_eq!(
            m("https://notgoogle.com/"),
            None,
            "a suffix is not a subdomain"
        );
        assert_eq!(m("https://google.com.evil.example/"), None);
        assert_eq!(m("ftp://google.com/"), None);
    }

    #[test]
    fn local_hosts_match_exactly() {
        let routes = [
            SpaceRoute::new("localhost", WORK),
            SpaceRoute::new("127.0.0.1", HOME),
        ];
        let m = |u: &str| match_route(u, &routes).map(|r| r.space.clone());
        assert_eq!(m("http://localhost:5173/").as_deref(), Some(WORK));
        assert_eq!(m("http://127.0.0.1:8000/").as_deref(), Some(HOME));
        assert_eq!(m("http://[::1]:8000/"), None);
    }

    #[test]
    fn off_spaces_off_and_gone_spaces_send_nothing() {
        let routes = [
            SpaceRoute::new("figma.com", WORK),
            SpaceRoute::new("gone.example", &gone()),
        ];
        let s = spaces();
        let link = "https://www.figma.com/file/1";
        assert_eq!(
            space_for(link, &routes, true, &s).map(|s| s.name.as_str()),
            Some("Work")
        );
        assert!(space_for(link, &routes, false, &s).is_none());
        assert!(
            space_for("https://gone.example/", &routes, true, &s).is_none(),
            "a rule whose space has gone is passed over"
        );
        assert!(space_for("https://other.example/", &routes, true, &s).is_none());
    }

    #[test]
    fn everything_else_from_other_apps_goes_to_the_chosen_space() {
        let routes = [SpaceRoute::new("figma.com", WORK)];
        let s = spaces();
        let outside = |u: &str, other: Option<&str>, on: bool| {
            space_for_outside(u, &routes, other, on, &s).map(|s| s.name.clone())
        };
        assert_eq!(
            outside("https://figma.com/file/1", Some(HOME), true).as_deref(),
            Some("Work"),
            "a rule still wins"
        );
        assert_eq!(
            outside("https://example.com/", Some(HOME), true).as_deref(),
            Some("Home")
        );
        assert_eq!(
            outside("https://example.com/", None, true),
            None,
            "none chosen: the current space, as before"
        );
        assert_eq!(outside("https://example.com/", Some(HOME), false), None);
        assert_eq!(
            outside("https://example.com/", Some(&gone()), true),
            None,
            "a space that has gone is passed over"
        );
        assert_eq!(
            outside("mailto:me@example.com", Some(HOME), true),
            None,
            "web links only"
        );
        assert!(
            space_for("https://example.com/", &routes, true, &s).is_none(),
            "a page's new-tab links with no rule stay in its space"
        );
    }

    #[test]
    fn kept_as_plain_settings() {
        let route = SpaceRoute::new("figma.com", WORK);
        assert_eq!(SpaceRoute::from_plist(&route.plist()), Some(route));
        assert_eq!(
            SpaceRoute::from_plist(&serde_json::json!({"site": "figma.com"})),
            None
        );
        assert_eq!(
            SpaceRoute::from_plist(&serde_json::json!({"site": "not a site", "space": WORK})),
            None
        );
        assert_eq!(
            SpaceRoute::from_plist(&serde_json::json!("figma.com")),
            None
        );
    }

    #[test]
    fn off_by_default_findable_and_kept_between_runs() {
        let store = crate::store::settings();
        let keys = [KEY, RULES_KEY, OTHER_KEY];
        let saved: Vec<_> = keys.iter().map(|k| (*k, store.object(k))).collect();
        for k in keys {
            store.remove(k);
        }
        let prefs = crate::prefs::Preferences::new(store);
        assert!(!prefs.sends_links_to_spaces());
        assert!(prefs.space_routes().is_empty());
        prefs.set_space_routes(&[SpaceRoute::new("figma.com", WORK)]);
        assert_eq!(
            crate::prefs::Preferences::new(store).space_routes(),
            prefs.space_routes()
        );
        assert_eq!(prefs.space_for_other_links(), None);
        prefs.set_space_for_other_links(Some(HOME));
        assert_eq!(
            crate::prefs::Preferences::new(store)
                .space_for_other_links()
                .as_deref(),
            Some(HOME)
        );
        // SettingsIndex.find's words ("send links", "air traffic control", …)
        // come with Part 4's SettingsIndex port.
        for (k, v) in saved {
            match v {
                Some(v) => store.set(k, v),
                None => store.remove(k),
            }
        }
    }
}
