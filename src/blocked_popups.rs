//! Port of BlockedPopups.swift: a window a page asked for and didn't get,
//! as Safari shows it (idea 354).
//!
//! A page may open a window only for a click or a key pressed just before
//! (popup_gesture.rs). Refused, it used to vanish without a word, and a
//! site that opens its answers in a window some seconds after the click
//! simply did nothing. Now the tab keeps the last few refused, and a small
//! sign beside its title says so. A click on the sign offers each one, to
//! open in a tab of its own as if you had clicked its link, and Always
//! Allow for the site.
//!
//! What Always Allow changes, and nothing else: on that site's own pages —
//! the page itself, or a frame of the same site in it — window.open, a
//! target=_blank link and a form posted to a new window open a tab without
//! a click just before, as they would with one, opener and all. A frame of
//! another site on the page (an advertisement) still needs its own click;
//! WebKit's sandbox still refuses a sandboxed frame without allow-popups;
//! one click still makes one tab. Nothing opens by itself from the sign.

use crate::browser::Browser;
use crate::tab::TabRef;
use gtk::prelude::*;
use std::collections::BTreeSet;

/// One refused window: where WebKit said it would go, if anywhere.
#[derive(Clone, Debug, PartialEq)]
pub struct BlockedPopup {
    pub id: String,
    pub url: Option<String>,
}

/// How many a tab keeps, newest last.
pub const KEPT: usize = 5;

/// The address a refused window may be opened at from the sign: a web page,
/// nothing else. javascript:, data:, blob:, file: and about: are never
/// opened — run outside the page that made them, they are either nothing
/// (about:blank, written into by its opener) or a way in.
pub fn openable(url: Option<&str>) -> Option<String> {
    let u = url::Url::parse(url?).ok()?;
    if !["http", "https"].contains(&u.scheme()) {
        return None;
    }
    let host = u.host_str()?;
    if host.is_empty() {
        return None;
    }
    Some(u.to_string())
}

/// The site a page is on, for the allow list: its registrable domain
/// (hark.com for app.hark.com), for web pages only.
pub fn site_of(url: Option<&str>) -> Option<String> {
    let u = url::Url::parse(url?).ok()?;
    site(u.scheme(), u.host_str().unwrap_or(""))
}

pub fn site(scheme: &str, host: &str) -> Option<String> {
    let host = host
        .to_lowercase()
        .trim_matches(|c| c == '[' || c == ']' || c == '.')
        .to_string();
    if !["http", "https"].contains(&scheme.to_lowercase().as_str()) || host.is_empty() {
        return None;
    }
    Some(crate::vault::registrable(&host))
}

/// Whether a window asked for with no click just before opens anyway: the
/// tab's page is on a site you allowed, and the frame asking is that page
/// or a frame of the same site. An opaque (sandboxed) frame has no site and
/// never qualifies.
pub fn allows(
    sites: &BTreeSet<String>,
    top: Option<&str>,
    frame_scheme: &str,
    frame_host: &str,
) -> bool {
    let Some(top) = site_of(top) else {
        return false;
    };
    if !sites.contains(&top) {
        return false;
    }
    site(frame_scheme, frame_host) == Some(top)
}

/// A refused window joins the tab's list: once per address, the oldest
/// going past `KEPT`. An advertisement asking ten times a second is one
/// line, and the tab isn't redrawn for each time.
pub fn noting(url: Option<&str>, list: &[BlockedPopup]) -> Option<Vec<BlockedPopup>> {
    let url = url.filter(|u| !u.is_empty()).map(str::to_string);
    if list.iter().any(|p| p.url == url) {
        return None;
    }
    let mut list = list.to_vec();
    list.push(BlockedPopup {
        id: crate::ids::uuid(),
        url,
    });
    if list.len() > KEPT {
        list.drain(..list.len() - KEPT);
    }
    Some(list)
}

/// The address as the menu shows it: the host without www, then the path
/// (the line cuts its middle when it's long).
pub fn label(url: &str) -> String {
    let Ok(u) = url::Url::parse(url) else {
        return url.chars().take(300).collect();
    };
    let mut rest = u.path().to_string();
    if let Some(query) = u.query().filter(|q| !q.is_empty()) {
        rest += "?";
        rest += query;
    }
    if rest == "/" {
        rest = String::new();
    }
    let host = u.host_str().unwrap_or("");
    let host = host.strip_prefix("www.").unwrap_or(host);
    format!("{host}{rest}").chars().take(300).collect()
}

// MARK: - the tab and the browser

impl crate::tab::Tab {
    pub fn note_blocked(&self, url: Option<&str>) {
        let list = noting(url, &self.blocked_popups.borrow());
        if let Some(list) = list {
            *self.blocked_popups.borrow_mut() = list;
            self.changed(crate::tab::Change::Look);
        }
    }
}

impl Browser {
    /// Whether a window this tab's page asks for with no click just before
    /// opens all the same (see the top of this file).
    pub fn popups_allowed(
        &self,
        tab: &TabRef,
        frame_scheme: &str,
        frame_host: &str,
        top: Option<&str>,
    ) -> bool {
        let mut sites: BTreeSet<String> = crate::prefs::with(|p| p.popup_sites());
        sites.extend(tab.popup_sites.borrow().iter().cloned());
        allows(&sites, top, frame_scheme, frame_host)
    }

    /// Open from the sign: a tab of its own beside this one, in front, as a
    /// clicked link would. A new page at the address WebKit gave, not the
    /// window the page asked for: it has no opener and the page can't reach
    /// into it. From a private tab, a private tab.
    pub fn open_blocked(&self, popup: &BlockedPopup, tab: &TabRef) -> Option<TabRef> {
        tab.blocked_popups.borrow_mut().retain(|p| p.id != popup.id);
        tab.changed(crate::tab::Change::Look);
        let url = openable(popup.url.as_deref())?;
        let opened = crate::tab::Tab::new(tab.shy, &self.space.borrow());
        self.adopt_tab(&opened);
        let at = self
            .index(&tab.id)
            .map(|i| i + 1)
            .unwrap_or_else(|| self.tabs.borrow().len());
        self.tabs.borrow_mut().insert(at, opened.clone());
        opened.go(&url);
        self.tell(crate::browser::Event::Tabs);
        self.select(&opened.id);
        Some(opened)
    }

    /// Always Allow for the site the tab is on. Kept in Settings › Privacy;
    /// from a private tab, only for that tab, until it closes, and written
    /// nowhere. What was refused is put away: the next one opens.
    pub fn allow_popups(&self, tab: &TabRef) {
        let Some(site) = site_of(tab.page_address().as_deref()) else {
            return;
        };
        if tab.shy {
            tab.popup_sites.borrow_mut().insert(site);
        } else {
            let mut sites: BTreeSet<String> = crate::prefs::with(|p| p.popup_sites());
            sites.insert(site);
            crate::prefs::with(|p| p.set_popup_sites(&sites));
        }
        tab.blocked_popups.borrow_mut().clear();
        tab.changed(crate::tab::Change::Look);
    }
}

// MARK: - the sign and its menu

/// The sign beside a tab's title while its page has had a window refused:
/// quiet, the size of the other marks there, and gone with the page.
/// `place` keeps the column's sign and the strip's apart, each arriving once.
pub fn sign(
    place: &'static str,
    browser: &std::rc::Rc<Browser>,
    tab: &TabRef,
) -> Option<gtk::Widget> {
    if tab.blocked_popups.borrow().is_empty() {
        crate::motion_run::arrived(place, &tab.id, false);
        return None;
    }
    let count = tab.blocked_popups.borrow().len();
    let button = gtk::MenuButton::new();
    button.add_css_class("popup-sign");
    button.set_has_frame(false);
    button.set_valign(gtk::Align::Center);
    button.set_size_request(17, 15);
    button.set_icon_name("window-restore-symbolic");
    let said = if count == 1 {
        "Pop-up blocked".to_string()
    } else {
        format!("{count} pop-ups blocked")
    };
    button.set_tooltip_text(Some(&said));
    button.update_property(&[gtk::accessible::Property::Label("Pop-up blocked")]);
    let menu = gtk::Popover::new();
    menu.add_css_class("popup-menu");
    menu.set_child(Some(&blocked_menu(browser, tab, &menu)));
    button.set_popover(Some(&menu));
    // The first refusal brings the sign in from half its size as it fades
    // in, on quick (BlockedPopupsSign's `.transition(.scale(scale: 0.5)
    // .combined(with: .opacity))`); the tab's row is drawn again after, and
    // there it simply stands.
    if crate::motion_run::arrived(place, &tab.id, true) {
        button.set_visible(false);
        crate::motion_run::show_scaled(
            &button,
            true,
            0.5,
            crate::motion_run::Anchor::Center,
            crate::design::motion::quick_curve(),
        );
    }
    Some(button.upcast())
}

/// What the sign offers: each refused window to open, newest first, and
/// Always Allow for the site.
fn blocked_menu(browser: &std::rc::Rc<Browser>, tab: &TabRef, menu: &gtk::Popover) -> gtk::Widget {
    let root = gtk::Box::new(gtk::Orientation::Vertical, 0);
    root.set_size_request(290, -1);
    let blocked = tab.blocked_popups.borrow().clone();
    let heading = gtk::Label::new(Some(&if blocked.len() == 1 {
        "Pop-up blocked".to_string()
    } else {
        format!("{} pop-ups blocked", blocked.len())
    }));
    heading.add_css_class("popup-menu-heading");
    heading.set_xalign(0.0);
    root.append(&heading);
    let openables: Vec<(BlockedPopup, String)> = blocked
        .iter()
        .rev()
        .filter_map(|p| openable(p.url.as_deref()).map(|u| (p.clone(), u)))
        .collect();
    if !openables.is_empty() {
        let list = gtk::Box::new(gtk::Orientation::Vertical, 1);
        list.add_css_class("popup-menu-list");
        for (popup, url) in openables {
            let item = row(
                "document-send-symbolic",
                &format!("Open {}", label(&url)),
                1,
            );
            item.set_tooltip_text(Some(&url));
            let b = browser.clone();
            let t = tab.clone();
            let m = menu.clone();
            let click = gtk::GestureClick::new();
            click.connect_released(move |_, _, _, _| {
                b.open_blocked(&popup, &t);
                m.popdown();
            });
            item.add_controller(click);
            list.append(&item);
        }
        root.append(&list);
    }
    if let Some(site) = site_of(tab.page_address().as_deref()) {
        root.append(&gtk::Separator::new(gtk::Orientation::Horizontal));
        let item = row(
            "object-select-symbolic",
            &if tab.shy {
                format!("Allow Pop-ups from {site} in This Tab")
            } else {
                format!("Always Allow Pop-ups from {site}")
            },
            2,
        );
        item.set_tooltip_text(Some(if tab.shy {
            "Only until this private tab closes"
        } else {
            "Settings › Privacy lists the sites you allow"
        }));
        let b = browser.clone();
        let t = tab.clone();
        let m = menu.clone();
        let click = gtk::GestureClick::new();
        click.connect_released(move |_, _, _, _| {
            b.allow_popups(&t);
            m.popdown();
        });
        item.add_controller(click);
        let around = gtk::Box::new(gtk::Orientation::Vertical, 0);
        around.add_css_class("popup-menu-list");
        around.append(&item);
        root.append(&around);
    }
    root.upcast()
}

fn row(symbol: &str, title: &str, lines: i32) -> gtk::Box {
    let item = gtk::Box::new(gtk::Orientation::Horizontal, 8);
    item.add_css_class("popup-menu-item");
    let icon = gtk::Image::from_icon_name(symbol);
    icon.set_pixel_size(11);
    icon.set_size_request(14, -1);
    item.append(&icon);
    let label = gtk::Label::new(Some(title));
    label.set_xalign(0.0);
    label.set_hexpand(true);
    label.set_lines(lines);
    label.set_wrap(lines > 1);
    label.set_ellipsize(gtk::pango::EllipsizeMode::Middle);
    item.append(&label);
    item
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_web_addresses_can_be_opened() {
        assert!(openable(Some("https://hark.com/a?b=1")).is_some());
        assert!(openable(Some("http://127.0.0.1:8080/x")).is_some());
        for refused in [
            "javascript:alert(1)",
            "data:text/html,hi",
            "blob:https://hark.com/1234",
            "file:///etc/hosts",
            "about:blank",
            "about:srcdoc",
            "ftp://example.com/",
            "https://",
        ] {
            assert!(openable(Some(refused)).is_none(), "{refused}");
        }
        assert!(openable(None).is_none());
    }

    #[test]
    fn site_is_the_registrable_domain_of_a_web_page() {
        assert_eq!(
            site_of(Some("https://app.hark.com/chat")).as_deref(),
            Some("hark.com")
        );
        assert_eq!(
            site_of(Some("https://www.bbc.co.uk/")).as_deref(),
            Some("bbc.co.uk")
        );
        assert_eq!(
            site_of(Some("http://127.0.0.1:9000/")).as_deref(),
            Some("127.0.0.1")
        );
        assert_eq!(site_of(Some("file:///home/x/a.html")), None);
        assert_eq!(site_of(Some("about:blank")), None);
        assert_eq!(site("https", ""), None);
    }

    #[test]
    fn allowed_site_only_for_its_own_page_and_same_site_frames() {
        let sites: BTreeSet<String> = ["hark.com".to_string()].into();
        let top = Some("https://app.hark.com/chat");
        assert!(allows(&sites, top, "https", "app.hark.com"));
        assert!(allows(&sites, top, "https", "cdn.hark.com"));
        // A frame of another site on the allowed page: still needs a click.
        assert!(!allows(&sites, top, "https", "ads.example.net"));
        assert!(!allows(&sites, top, "https", "hark.com.evil.net"));
        // A sandboxed frame's opaque origin has no host.
        assert!(!allows(&sites, top, "", ""));
        // The allowed site's frame on a page of another site.
        assert!(!allows(
            &sites,
            Some("https://example.com"),
            "https",
            "hark.com"
        ));
        assert!(!allows(&BTreeSet::new(), top, "https", "app.hark.com"));
        assert!(!allows(&sites, None, "https", "app.hark.com"));
    }

    #[test]
    fn list_keeps_a_few_once_per_address() {
        let mut list: Vec<BlockedPopup> = Vec::new();
        for n in 1..=7 {
            if let Some(l) = noting(Some(&format!("https://a.com/{n}")), &list) {
                list = l;
            }
        }
        let tails: Vec<String> = list
            .iter()
            .map(|p| {
                p.url
                    .clone()
                    .unwrap()
                    .rsplit('/')
                    .next()
                    .unwrap()
                    .to_string()
            })
            .collect();
        assert_eq!(tails, ["3", "4", "5", "6", "7"]);
        assert!(noting(Some("https://a.com/7"), &list).is_none());
        // A window with no address (window.open() to write into) is noted once.
        let blank = noting(None, &[]).unwrap();
        assert_eq!(blank.len(), 1);
        assert_eq!(blank[0].url, None);
        assert!(noting(Some(""), &blank).is_none());
    }

    #[test]
    fn spent_only_after_the_interaction_had_its_window() {
        use crate::popup_gesture::PopupGesture;
        let mut g = PopupGesture::default();
        assert!(!g.spent(1.0));
        g.record(Some("https://a.com:443"), "click", 1.0);
        assert!(!g.spent(2.0));
        assert!(g.take(Some("https://a.com:443"), true, 2.0));
        assert!(g.spent(3.0));
        assert!(!g.spent(7.0));
        let mut claimed = PopupGesture::default();
        claimed.record(Some("https://a.com:443"), "click", 1.0);
        assert_eq!(claimed.claim(1.5), None);
        assert!(claimed.spent(2.0));
    }

    /// #1243: the middle button grants one window as any press does, and
    /// says it goes behind; the next press of another kind says otherwise.
    #[test]
    fn middle_press_grants_one_window_behind() {
        use crate::popup_gesture::PopupGesture;
        let mut g = PopupGesture::default();
        g.record(Some("https://a.com:443"), "middle", 1.0);
        assert!(g.middle);
        assert!(g.take(Some("https://a.com:443"), true, 1.2));
        assert!(!g.take(Some("https://a.com:443"), true, 1.3));
        g.record(Some("https://a.com:443"), "input", 2.0);
        assert!(!g.middle);
        g.record(Some("https://a.com:443"), "middle", 3.0);
        g.record(Some("https://a.com:443"), "click", 3.1);
        assert!(g.middle);
    }

    #[test]
    fn the_menu_says_the_host_without_www_and_the_path() {
        assert_eq!(
            label("https://www.hark.com/answer/1?x=2"),
            "hark.com/answer/1?x=2"
        );
        assert_eq!(label("https://hark.com/"), "hark.com");
    }
}
