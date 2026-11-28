//! Port of SidePanel.swift: the side panel, beside the page on the side away
//! from the column (on the right with the tabs across the top), closed until
//! something asks for it, as wide as you last left it. With the page as a
//! card it is a card of its own; edge to edge, it meets the page at a
//! hairline.
//!
//! What lives in it is an extension's panel (chrome.sidePanel) — not until
//! B13 ports extensions, so asking for one answers NoPanel and the caller
//! opens the page as a tab, as upstream does without a panel — or a website
//! (idea 365): Claude or ChatGPT kept beside the page without an extension,
//! an ordinary page of the window's space, signed in where that space's tabs
//! are, never a private tab's; its address is on the panel's own line, since
//! it stays beside every tab. Links it opens in a new window go to a tab. Or
//! Downloads, the same list as its tab.

use crate::browser::{Browser, BrowserRef, Event};
use crate::tab::TabRef;
use gtk::glib;
use gtk::prelude::*;
use std::cell::RefCell;
use std::rc::Rc;
use webkit6::prelude::*;

#[derive(Clone, Debug, PartialEq)]
pub enum SidePanelContent {
    /// An extension's panel page. `tab`: the tab it was opened for, when the
    /// extension named one; None: the window's.
    Page {
        extension_id: String,
        url: String,
        tab: Option<String>,
    },
    /// A website, in the space the window was in when it opened.
    Site { url: String, space: String },
    /// Downloads, beside every page.
    Downloads,
}

/// What came of asking for the panel (SidePanelAnswer).
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum SidePanelAnswer {
    Taken,
    NoPanel,
    NotHere,
}

/// The sites offered in View › Side Panel, as they are typed: a short list,
/// plus whatever page you are on.
pub const OFFERED: [(&str, &str); 4] = [
    ("Claude", "https://claude.ai/new"),
    ("ChatGPT", "https://chatgpt.com/"),
    ("Gemini", "https://gemini.google.com/app"),
    ("Perplexity", "https://www.perplexity.ai/"),
];

/// Only the web: never a file, a script or an extension's page.
pub fn allowed(url: Option<&str>) -> bool {
    url.and_then(|u| u.split_once(':'))
        .map(|(scheme, _)| scheme.to_lowercase())
        .is_some_and(|s| s == "https" || s == "http")
}

/// Preferences.sidePanelWidths / sidePanelStart.
pub const WIDTHS: (f64, f64) = (300.0, 640.0);
pub const START: f64 = 380.0;

/// The decision itself, away from a window: a private page on screen and an
/// extension not let into private tabs hold its panel back.
pub fn holds_panel(shy: bool, let_in: bool) -> bool {
    shy && !let_in
}

/// One window's panel page (SidePanelPages' Page) and the address it last
/// arrived at (SitePanelDelegate.arrived).
struct Page {
    web: webkit6::WebView,
    arrived: Rc<RefCell<Option<String>>>,
}

thread_local! {
    /// Each window's panel page, by its browser.
    static PAGES: RefCell<Vec<(usize, Page)>> = const { RefCell::new(Vec::new()) };
}

fn key(browser: &Browser) -> usize {
    browser as *const Browser as usize
}

/// SidePanelPages.web(in:).
pub fn web(browser: &Browser) -> Option<webkit6::WebView> {
    PAGES.with(|p| {
        p.borrow()
            .iter()
            .find(|(k, _)| *k == key(browser))
            .map(|(_, pg)| pg.web.clone())
    })
}

/// SidePanelPages.siteArrived(in:): where the site's page is now.
pub fn site_arrived(browser: &Browser) -> Option<String> {
    PAGES.with(|p| {
        p.borrow()
            .iter()
            .find(|(k, _)| *k == key(browser))
            .and_then(|(_, pg)| pg.arrived.borrow().clone())
    })
}

/// SidePanelPages.drop(in:): the page let go.
pub fn drop_page(browser: &Browser) {
    let gone = PAGES.with(|p| {
        let mut p = p.borrow_mut();
        let i = p.iter().position(|(k, _)| *k == key(browser))?;
        Some(p.remove(i).1)
    });
    if let Some(page) = gone {
        page.web.terminate_web_process();
        if let Some(parent) = page.web.parent().and_downcast::<gtk::Box>() {
            parent.remove(&page.web);
        }
    }
}

/// SidePanelPages.loadSite: the site in a page of its own, signed in where
/// the window's tabs in `space` are.
fn load_site(url: &str, space: &str, browser: &BrowserRef) {
    drop_page(browser);
    let content = webkit6::UserContentManager::new();
    let web = crate::web::view(false, space, &content);
    if let Some(s) = WebViewExt::settings(&web) {
        s.set_javascript_can_open_windows_automatically(false);
    }
    let arrived = Rc::new(RefCell::new(None));
    // Where it has come to, for the panel's line and Open in a Tab.
    let (a, b) = (arrived.clone(), Rc::downgrade(browser));
    web.connect_uri_notify(move |w| {
        *a.borrow_mut() = w.uri().map(|u| u.to_string());
        if let Some(b) = b.upgrade() {
            b.tell(Event::SidePanel);
        }
    });
    // Links it opens in a new window go to a tab.
    let b = Rc::downgrade(browser);
    web.connect_create(move |_, action| {
        let url = action
            .clone()
            .request()
            .and_then(|r| r.uri())
            .map(|u| u.to_string());
        if let (Some(b), Some(url)) = (b.upgrade(), url) {
            b.open(Some(&url), false);
        }
        None
    });
    web.load_uri(url);
    PAGES.with(|p| p.borrow_mut().push((key(browser), Page { web, arrived })));
}

impl Browser {
    /// An extension's panel page in this window's side panel: none until
    /// extensions are ported (B13), so the caller opens it as a tab.
    pub fn show_side_panel(
        &self,
        _extension_id: &str,
        _url: &str,
        _tab: Option<&str>,
    ) -> SidePanelAnswer {
        SidePanelAnswer::NoPanel
    }

    /// A website in this window's side panel, signed in as this space's tabs
    /// are. The same site again closes it, as a second press on an
    /// extension's button does.
    pub fn show_site_in_panel(&self, url: &str) -> bool {
        let Some(me) = self.me().upgrade() else {
            return false;
        };
        if !allowed(Some(url)) {
            return false;
        }
        let host = |u: &str| {
            url::Url::parse(u)
                .ok()
                .and_then(|u| u.host_str().map(str::to_string))
        };
        if self.side_panel_shown.get()
            && matches!(
                *self.side_panel.borrow(),
                Some(SidePanelContent::Site { .. })
            )
            && site_arrived(self).and_then(|a| host(&a)) == host(url)
        {
            self.close_side_panel();
            return true;
        }
        let space = self.space.borrow().clone();
        load_site(url, &space, &me);
        *self.side_panel.borrow_mut() = Some(SidePanelContent::Site {
            url: url.to_string(),
            space,
        });
        self.side_panel_shown.set(true);
        crate::prefs::with(|p| p.set_panel_site(url));
        self.tell(Event::SidePanel);
        true
    }

    /// View › Side Panel › Show Side Panel: the site last there, or Claude,
    /// and closing whatever is there.
    pub fn toggle_site_panel(&self) {
        if self.side_panel_shown.get() {
            return self.close_side_panel();
        }
        let last = Some(crate::prefs::with(|p| p.panel_site())).filter(|u| allowed(Some(u)));
        self.show_site_in_panel(&last.unwrap_or_else(|| OFFERED[0].1.to_string()));
    }

    /// Downloads in the side panel; again, and it goes. Whatever page was
    /// there is let go, as another site replacing it would be.
    pub fn toggle_downloads_panel(&self, closes: bool) {
        if self.side_panel_shown.get()
            && *self.side_panel.borrow() == Some(SidePanelContent::Downloads)
        {
            if closes {
                self.close_side_panel();
            }
            return;
        }
        drop_page(self);
        *self.side_panel.borrow_mut() = Some(SidePanelContent::Downloads);
        self.side_panel_shown.set(true);
        self.tell(Event::SidePanel);
    }

    /// The tab's page into the side panel, from the tab's menu. Not a
    /// private tab's: the panel is signed in as the space is.
    pub fn open_in_side_panel(&self, tab: &TabRef) {
        if tab.shy {
            return;
        }
        let Some(url) = tab.address() else { return };
        self.show_site_in_panel(&url);
    }

    /// The site in the panel, as a tab of its own, and the panel closed.
    pub fn site_panel_to_tab(&self) {
        let Some(SidePanelContent::Site { url: first, .. }) = self.side_panel.borrow().clone()
        else {
            return;
        };
        let url = site_arrived(self).unwrap_or(first);
        self.close_side_panel();
        self.open(Some(&url), false);
    }

    /// The window went to another space: the site comes again, signed in as
    /// that space is.
    pub fn site_panel_follows_space(&self) {
        let Some(SidePanelContent::Site { url: first, space }) = self.side_panel.borrow().clone()
        else {
            return;
        };
        let now = self.space.borrow().clone();
        if space == now {
            return;
        }
        let Some(me) = self.me().upgrade() else {
            return;
        };
        let url = site_arrived(self).unwrap_or(first);
        load_site(&url, &now, &me);
        *self.side_panel.borrow_mut() = Some(SidePanelContent::Site { url, space: now });
        self.tell(Event::SidePanel);
    }

    /// Closed: the page is let go, as Chrome does.
    pub fn close_side_panel(&self) {
        drop_page(self);
        self.side_panel_shown.set(false);
        *self.side_panel.borrow_mut() = None;
        self.tell(Event::SidePanel);
    }
}

// MARK: - the panel beside the page

/// SidePanelBeside: the panel on the side away from the column, its edge a
/// handle: dragged, the panel is wider or narrower, kept within reason and
/// remembered; double-clicked, back to where it starts.
pub struct Beside {
    pub root: gtk::Box,
    edge: gtk::Box,
    holder: gtk::Box,
    browser: BrowserRef,
}

impl Beside {
    pub fn new(browser: &BrowserRef) -> Rc<Beside> {
        let root = gtk::Box::new(gtk::Orientation::Horizontal, 0);
        root.add_css_class("side-panel-beside");
        root.set_visible(false);
        // As wide as asked, the page taking the rest: the page inside asks
        // to expand, which must not reach the window.
        root.set_hexpand(false);
        let edge = gtk::Box::new(gtk::Orientation::Vertical, 0);
        edge.add_css_class("side-panel-edge");
        edge.set_size_request(crate::design::metrics::CARD_GAP as i32, -1);
        edge.set_cursor_from_name(Some("ew-resize"));
        let pill = gtk::Box::new(gtk::Orientation::Vertical, 0);
        pill.add_css_class("edge-grip");
        pill.set_valign(gtk::Align::Center);
        pill.set_vexpand(true);
        pill.set_halign(gtk::Align::Center);
        edge.append(&pill);
        let holder = gtk::Box::new(gtk::Orientation::Vertical, 0);
        holder.add_css_class("side-panel");
        holder.set_overflow(gtk::Overflow::Hidden);
        holder.set_hexpand(false);
        let me = Rc::new(Beside {
            root,
            edge,
            holder,
            browser: browser.clone(),
        });
        me.handle();
        let weak = Rc::downgrade(&me);
        browser.watch(move |b, e| {
            let Some(me) = weak.upgrade() else { return };
            match e {
                Event::SidePanel => me.draw(),
                Event::Space => b.site_panel_follows_space(),
                _ => {}
            }
        });
        me.place();
        me
    }

    /// On the side away from the column: the column on its right puts the
    /// panel on the page's left.
    pub fn place(&self) {
        while let Some(c) = self.root.first_child() {
            self.root.remove(&c);
        }
        let on_left = crate::prefs::with(|p| p.sidebar())
            && crate::prefs::with(|p| p.side_position()) == crate::prefs::SidebarPosition::Right;
        if on_left {
            self.root.append(&self.holder);
            self.root.append(&self.edge);
        } else {
            self.root.append(&self.edge);
            self.root.append(&self.holder);
        }
        self.holder
            .set_size_request(crate::prefs::with(|p| p.side_panel_width()) as i32, -1);
    }

    fn on_left(&self) -> bool {
        self.root.first_child().as_ref() == Some(self.holder.upcast_ref())
    }

    fn handle(self: &Rc<Self>) {
        let drag = gtk::GestureDrag::new();
        let start = Rc::new(std::cell::Cell::new(0.0));
        let (s, w) = (start.clone(), Rc::downgrade(self));
        drag.connect_drag_begin(move |_, _, _| {
            if w.upgrade().is_some() {
                s.set(crate::prefs::with(|p| p.side_panel_width()));
            }
        });
        let (s, w) = (start.clone(), Rc::downgrade(self));
        drag.connect_drag_update(move |_, dx, _| {
            let Some(me) = w.upgrade() else { return };
            let wanted = s.get() + if me.on_left() { dx } else { -dx };
            let live = wanted.clamp(WIDTHS.0, WIDTHS.1);
            me.holder.set_size_request(live as i32, -1);
        });
        let w = Rc::downgrade(self);
        drag.connect_drag_end(move |_, _, _| {
            let Some(me) = w.upgrade() else { return };
            let (kept, _) = me.holder.size_request();
            crate::prefs::with(|p| p.set_side_panel_width(kept as f64));
        });
        self.edge.add_controller(drag);
        // Double-click: back to where it starts.
        let twice = gtk::GestureClick::new();
        let w = Rc::downgrade(self);
        twice.connect_pressed(move |_, n, _, _| {
            if n == 2
                && let Some(me) = w.upgrade()
            {
                crate::prefs::with(|p| p.set_side_panel_width(START));
                me.holder.set_size_request(START as i32, -1);
            }
        });
        self.edge.add_controller(twice);
    }

    /// SidePanelView: what is in it.
    fn draw(&self) {
        while let Some(c) = self.holder.first_child() {
            self.holder.remove(&c);
        }
        let b = &self.browser;
        let shown = b.side_panel_shown.get();
        self.root.set_visible(shown);
        if !shown {
            return;
        }
        match b.side_panel.borrow().clone() {
            Some(SidePanelContent::Site { .. }) => {
                self.holder.append(&site_line(b));
                self.holder
                    .append(&gtk::Separator::new(gtk::Orientation::Horizontal));
                if let Some(web) = web(b) {
                    if let Some(p) = web.parent().and_downcast::<gtk::Box>() {
                        p.remove(&web);
                    }
                    self.holder.append(&web);
                }
            }
            Some(SidePanelContent::Downloads) => {
                // The same list as its tab, as tall as the panel.
                let line = panel_line("Downloads", b, false);
                self.holder.append(&line);
                self.holder
                    .append(&gtk::Separator::new(gtk::Orientation::Horizontal));
                let content = webkit6::UserContentManager::new();
                let web = crate::web::view(false, &b.space.borrow(), &content);
                web.load_uri(
                    &crate::internal_pages::InternalPage::new(
                        crate::internal_pages::Kind::Downloads,
                        None,
                    )
                    .url(),
                );
                self.holder.append(&web);
            }
            Some(SidePanelContent::Page { .. }) | None => {}
        }
    }
}

/// SiteLine.Seen.name: the host without www., and "(not secure)" for http.
pub fn seen_name(url: Option<&str>) -> String {
    let Some(u) = url.and_then(|u| url::Url::parse(u).ok()) else {
        return String::new();
    };
    let Some(host) = u.host_str() else {
        return String::new();
    };
    let host = host.strip_prefix("www.").unwrap_or(host);
    format!(
        "{host}{}",
        if u.scheme() == "http" {
            " (not secure)"
        } else {
            ""
        }
    )
}

/// A website's line above it in the panel: where it is, since it stays
/// beside every tab, then into a tab of its own, and close.
fn site_line(browser: &BrowserRef) -> gtk::Widget {
    panel_line(&seen_name(site_arrived(browser).as_deref()), browser, true)
}

fn panel_line(name: &str, browser: &BrowserRef, to_tab: bool) -> gtk::Widget {
    let line = gtk::Box::new(gtk::Orientation::Horizontal, 8);
    line.add_css_class("side-panel-line");
    let l = gtk::Label::new(Some(name));
    l.add_css_class("side-panel-name");
    l.set_ellipsize(gtk::pango::EllipsizeMode::Middle);
    l.set_xalign(0.0);
    l.set_hexpand(true);
    line.append(&l);
    if to_tab {
        let open = crate::stage::door("window-new-symbolic", "Open in a Tab");
        let b = browser.clone();
        open.connect_clicked(move |_| b.site_panel_to_tab());
        line.append(&open);
    }
    let close = crate::stage::door("window-close-symbolic", "Close");
    let b = browser.clone();
    close.connect_clicked(move |_| b.close_side_panel());
    line.append(&close);
    line.upcast()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_web() {
        assert!(allowed(Some("https://claude.ai/new")));
        assert!(allowed(Some("http://example.com/")));
        assert!(!allowed(Some("file:///etc/passwd")));
        assert!(!allowed(Some("javascript:alert(1)")));
        assert!(!allowed(Some("search://downloads")));
        assert!(!allowed(None));
    }

    /// SidePanelPrivacyTests: a private page on screen holds back the panel
    /// of an extension not let into private tabs, and nothing else.
    #[test]
    fn holds_panel_only_for_a_private_page_and_a_shut_out_extension() {
        assert!(holds_panel(true, false));
        assert!(!holds_panel(true, true));
        assert!(!holds_panel(false, false));
        assert!(!holds_panel(false, true));
    }

    #[test]
    fn the_line_names_the_site() {
        assert_eq!(seen_name(Some("https://www.claude.ai/new")), "claude.ai");
        assert_eq!(
            seen_name(Some("http://example.com/")),
            "example.com (not secure)"
        );
        assert_eq!(seen_name(None), "");
    }

    #[test]
    fn widths_within_reason() {
        assert_eq!(WIDTHS, (300.0, 640.0));
        assert_eq!(START, 380.0);
        assert_eq!(OFFERED[0], ("Claude", "https://claude.ai/new"));
    }
}
