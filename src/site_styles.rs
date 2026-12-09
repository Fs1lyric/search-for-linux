//! Port of SiteStyles.swift (SiteStyles, StylePanel, SiteStylesControl): your
//! own style for a site, as Arc's Boosts are: CSS you write, put on every page
//! of that site. CSS only — Search never runs script you type into a page.
//!
//! Off until Settings › Browsing › Pages › Your own style for a site. Then
//! View › Edit Site Style… writes the site you're on, and what you type is on
//! the page as you type it. Kept by site the way hidden elements are (no
//! www.), in styles.json beside hidden.json, and put in the same way: a
//! stylesheet before the page has drawn, so nothing is seen changing. Turning
//! the setting off takes every style off the pages and keeps them all.

use crate::browser::BrowserRef;
use crate::plate;
use gtk::prelude::*;
use std::cell::{Cell, RefCell};
use std::collections::BTreeMap;
use std::rc::{Rc, Weak};
use webkit6::prelude::*;

/// The element the sheet lives in, apart from the one that hides things.
pub const ELEMENT: &str = "office-style";

const APPLY: &str = include_str!("../assets/js/SiteStyles.apply.js");

pub struct SiteStyles {
    /// Settings › Browsing › Pages. Off, pages get nothing at all.
    pub on: bool,
    by_host: BTreeMap<String, String>,
    file: std::path::PathBuf,
}

impl SiteStyles {
    pub fn at(file: std::path::PathBuf) -> SiteStyles {
        let by_host = std::fs::read(&file)
            .ok()
            .and_then(|d| serde_json::from_slice(&d).ok())
            .unwrap_or_default();
        SiteStyles {
            on: crate::prefs::with(|p| p.sites_styles()),
            by_host,
            file,
        }
    }

    /// What a page of this site is to wear: nothing while the setting is off.
    pub fn css(&self, host: Option<&str>) -> Option<String> {
        if !self.on {
            return None;
        }
        let css = self.by_host.get(host?)?;
        if css.is_empty() {
            return None;
        }
        Some(css.clone())
    }

    /// What was written for a site, on or off.
    pub fn written(&self, host: &str) -> String {
        self.by_host.get(host).cloned().unwrap_or_default()
    }

    pub fn hosts(&self) -> Vec<String> {
        self.by_host.keys().cloned().collect()
    }

    /// Nothing but whitespace is no style at all, and the site is forgotten.
    pub fn set(&mut self, css: &str, host: &str) -> bool {
        let kept = if css.trim().is_empty() {
            None
        } else {
            Some(css.to_string())
        };
        if self.by_host.get(host).cloned() == kept {
            return false;
        }
        match kept {
            Some(k) => self.by_host.insert(host.to_string(), k),
            None => self.by_host.remove(host),
        };
        self.save();
        true
    }

    pub fn remove(&mut self, host: &str) -> bool {
        self.set("", host)
    }

    /// Typing writes a few times a second. Upstream waits 0.4s for the
    /// keys to stop; Disk's queue keeps only the newest write for a file,
    /// so the one that lands is the last one typed either way (as
    /// curtain.rs saves hidden.json).
    fn save(&self) {
        self.write_now();
    }

    pub fn write_now(&self) {
        let snapshot = self.by_host.clone();
        crate::store::Disk::write(self.file.clone(), false, move || {
            serde_json::to_vec(&snapshot).ok()
        });
    }
}

thread_local! {
    static SHARED: RefCell<Option<SiteStyles>> = const { RefCell::new(None) };
}

pub fn with<R>(f: impl FnOnce(&mut SiteStyles) -> R) -> R {
    SHARED.with(|s| {
        f(s.borrow_mut()
            .get_or_insert_with(|| SiteStyles::at(crate::store::file("styles.json"))))
    })
}

/// The same host hidden elements and dark pages are kept by: no www., and
/// only for a website.
pub fn host(url: Option<&str>) -> Option<String> {
    crate::curtain::host(url)
}

/// Settings' switch, followed: the styles stay, the pages lose them.
pub fn follow() {
    crate::prefs::watch(|k| {
        if k == "sites.styles" {
            let on = crate::prefs::with(|p| p.sites_styles());
            if with(|s| std::mem::replace(&mut s.on, on)) != on {
                restyle(None);
            }
        }
    });
}

/// A site's style as it now stands, into the next page and the page up now of
/// every tab on that site; `host` nil, every tab (Browser.restyle).
pub fn restyle(host: Option<&str>) {
    let on = with(|s| s.on);
    for w in crate::windows::all() {
        if !on {
            w.style.close();
        }
        let b = &w.browser;
        let mut tabs = b.tabs.borrow().clone();
        for (parked, _) in b.parked.borrow().values() {
            tabs.extend(parked.iter().cloned());
        }
        // Upstream also restyles the peek tab; Peek keeps its own tab to
        // itself here, as Browser.reveil (hidden.rs) leaves it too.
        for tab in tabs {
            let here = self::host(tab.page_address().as_deref());
            if host.is_some() && here.as_deref() != host {
                continue;
            }
            tab.rearm();
            live_on(&tab, &with(|s| s.css(here.as_deref())).unwrap_or_default());
        }
    }
}

// MARK: - into the page

/// Puts the sheet in, or empties it (upstream's `apply`, verbatim).
fn apply() -> String {
    APPLY.replace("{{element}}", ELEMENT)
}

/// For a page about to load: the sheet as a string the script can't be
/// broken out of, whatever quotes, backticks or `${` it holds.
pub fn script(css: &str) -> String {
    format!("({})({});", apply(), literal(css))
}

/// For the page up now, where the CSS travels as an argument and is never
/// part of the source (see Tab.callInSearch).
pub fn live_on(tab: &Rc<crate::tab::Tab>, css: &str) {
    let Some(view) = tab.built() else { return };
    let args = gtk::glib::VariantDict::new(None);
    args.insert("css", css);
    view.call_async_javascript_function(
        &format!("({})(css);", apply()),
        Some(&args.end()),
        Some(crate::web::WORLD),
        None,
        gtk::gio::Cancellable::NONE,
        |_| {},
    );
}

/// A JavaScript string literal: JSON's, with the two line separators and `<`
/// spelled out as well.
pub fn literal(text: &str) -> String {
    let Ok(json) = serde_json::to_string(text) else {
        return "\"\"".into();
    };
    json.replace('\u{2028}', "\\u2028")
        .replace('\u{2029}', "\\u2029")
        .replace('<', "\\u003c")
}

// MARK: - the panel

const MARGIN: f64 = 14.0;

/// What it opens at the first time, and the least it is made.
pub const FIRST: (f64, f64) = (420.0, 220.0);
pub const LEAST: (f64, f64) = (340.0, 120.0);

/// The card's width and the editor's height, as last left.
pub fn kept_size() -> (f64, f64) {
    let store = crate::store::settings();
    let width = store.double("sitestyle.width");
    let height = store.double("sitestyle.height");
    if width <= 0.0 || height <= 0.0 {
        return FIRST;
    }
    (width.max(LEAST.0), height.max(LEAST.1))
}

pub fn keep(size: (f64, f64)) {
    let store = crate::store::settings();
    store.set("sitestyle.width", size.0);
    store.set("sitestyle.height", size.1);
}

fn strip() -> f64 {
    crate::design::metrics::strip(
        crate::prefs::with(|p| p.compact_strip()),
        crate::prefs::with(|p| p.sidebar()),
    )
}

/// The most it may take: the window, less the margins round the card, its
/// title and its foot.
pub fn most(room: (f64, f64), strip: f64) -> (f64, f64) {
    if room.0 <= 0.0 || room.1 <= 0.0 {
        return (1200.0, 900.0);
    }
    (
        LEAST.0.max(room.0 - 28.0),
        LEAST.1.max(room.1 - strip - 8.0 - 14.0 - 150.0),
    )
}

/// `from` pulled by `moved` at the corner under the card's left edge: left
/// and down make it larger.
pub fn pulled(from: (f64, f64), moved: (f64, f64), room: (f64, f64), strip: f64) -> (f64, f64) {
    let most = most(room, strip);
    (
        (from.0 - moved.0).max(LEAST.0).min(most.0),
        (from.1 + moved.1).max(LEAST.1).min(most.1),
    )
}

/// View › Edit Site Style…: the CSS for the site in front, on the page as you
/// type. Done closes it; there is nothing to save, it already is. Its bottom
/// corner, away from the corner it hangs from, makes it larger or smaller,
/// the editor taking the room; the size is kept for next time.
pub struct Style {
    /// The panel's place in the stage: the trailing edge, under the strip.
    /// (Upstream's `.padding(.top: strip + 8, .trailing: 14)` overlay.)
    pub root: gtk::Box,
    browser: BrowserRef,
    /// The site whose style is being written (Browser.styling).
    pub styling: RefCell<Option<String>>,
    size: Cell<(f64, f64)>,
    start: Cell<Option<(f64, f64)>>,
    panel: RefCell<Option<gtk::Widget>>,
    /// The last key's work, so a half-typed rule isn't sent on each letter.
    pending: Cell<Option<gtk::glib::SourceId>>,
    me: RefCell<Weak<Style>>,
}

pub type StyleRef = Rc<Style>;

impl Style {
    pub fn new(browser: &BrowserRef) -> StyleRef {
        let root = gtk::Box::new(gtk::Orientation::Vertical, 0);
        root.set_halign(gtk::Align::End);
        root.set_valign(gtk::Align::Start);
        root.set_margin_end(MARGIN as i32);
        root.set_can_target(true);
        root.set_visible(false);
        let s = Rc::new(Style {
            root,
            browser: browser.clone(),
            styling: RefCell::new(None),
            size: Cell::new(kept_size()),
            start: Cell::new(None),
            panel: RefCell::new(None),
            pending: Cell::new(None),
            me: RefCell::new(Weak::new()),
        });
        *s.me.borrow_mut() = Rc::downgrade(&s);
        // The tab in front changed: what you were writing is put away
        // (Browser.activeID's didSet).
        let me = Rc::downgrade(&s);
        browser.watch(move |_, e| {
            if let Some(s) = me.upgrade()
                && matches!(e, crate::browser::Event::Active)
            {
                s.close();
            }
        });
        s
    }

    /// View › Edit Site Style…. Not from a private tab, which writes nothing
    /// down; a style written elsewhere is still worn there, as hidden
    /// elements are (Browser.editSiteStyle).
    pub fn toggle(self: &Rc<Self>) {
        if self.styling.borrow().is_some() {
            self.close();
            return;
        }
        if !crate::prefs::with(|p| p.sites_styles()) {
            return;
        }
        let Some(tab) = self.browser.active() else {
            return;
        };
        if !tab.is_web() || tab.shy {
            return;
        }
        let Some(host) = host(tab.address().as_deref()) else {
            return;
        };
        if tab.picking.get() {
            tab.stop_picking();
        }
        *self.styling.borrow_mut() = Some(host);
        self.size.set(kept_size());
        self.rebuild();
        // The page stays in view behind it: the dim fades up and the panel
        // grows from its top corner (App.swift's styling overlay).
        crate::motion_run::fade_visible(&self.root, true, crate::design::motion::settle_curve());
        if let Some(panel) = self.panel.borrow().as_ref() {
            crate::motion_run::show_scaled(
                panel,
                true,
                0.97,
                crate::motion_run::Anchor::TopTrailing,
                crate::design::motion::settle_curve(),
            );
        }
    }

    pub fn close(&self) {
        if self.styling.borrow().is_none() {
            return;
        }
        if let Some(id) = self.pending.take() {
            id.remove();
        }
        *self.styling.borrow_mut() = None;
        let root = self.root.clone();
        let panel = self.panel.clone();
        crate::motion_run::fade_out_then(
            &self.root,
            crate::design::motion::settle_curve(),
            move || {
                if let Some(p) = panel.borrow_mut().take() {
                    root.remove(&p);
                }
            },
        );
    }

    /// StylePanel's body.
    fn rebuild(self: &Rc<Self>) {
        if let Some(p) = self.panel.borrow_mut().take() {
            self.root.remove(&p);
        }
        let Some(host) = self.styling.borrow().clone() else {
            return;
        };
        let me = self.me.borrow().clone();
        let shown = self.shown();
        let close = {
            let me = me.clone();
            move || {
                if let Some(s) = me.upgrade() {
                    s.done();
                }
            }
        };
        let p = plate::Plate::new(&host, shown.0 as i32, false, close);
        p.root.add_css_class("style-panel");
        let col = gtk::Box::new(gtk::Orientation::Vertical, 6);
        col.append(&plate::caption("CSS for every page of this site"));
        let text = gtk::TextView::new();
        text.add_css_class("style-editor");
        text.set_monospace(true);
        text.set_wrap_mode(gtk::WrapMode::WordChar);
        text.set_top_margin(8);
        text.set_bottom_margin(8);
        text.set_left_margin(8);
        text.set_right_margin(8);
        text.buffer().set_text(&with(|s| s.written(&host)));
        let scroll = gtk::ScrolledWindow::new();
        scroll.set_policy(gtk::PolicyType::Never, gtk::PolicyType::Automatic);
        scroll.set_child(Some(&text));
        scroll.set_height_request(shown.1 as i32);
        scroll.add_css_class("style-editor-box");
        col.append(&scroll);
        p.content.append(&col);
        // A moment after the last key, so a half-typed rule isn't sent to
        // every open page of the site on each letter.
        let m = me.clone();
        text.buffer().connect_changed(move |buffer| {
            let Some(s) = m.upgrade() else { return };
            let now = buffer
                .text(&buffer.start_iter(), &buffer.end_iter(), false)
                .to_string();
            if let Some(id) = s.pending.take() {
                id.remove();
            }
            let m = s.me.borrow().clone();
            s.pending.set(Some(gtk::glib::timeout_add_local_once(
                std::time::Duration::from_millis(250),
                move || {
                    if let Some(s) = m.upgrade() {
                        s.pending.set(None);
                        s.write(&now);
                    }
                },
            )));
        });
        let m = me.clone();
        let done = plate::pill("Done", true, move || {
            if let Some(s) = m.upgrade() {
                s.done();
            }
        });
        p.foot.append(&done);
        // Clear is there only while something is written, as it is upstream.
        let buffer = text.buffer();
        let b = buffer.clone();
        let clear = plate::pill("Clear", false, move || b.set_text(""));
        clear.set_visible(buffer.char_count() > 0);
        p.foot.append(&clear);
        buffer.connect_changed(move |b| clear.set_visible(b.char_count() > 0));
        let spacer = gtk::Box::new(gtk::Orientation::Horizontal, 0);
        spacer.set_hexpand(true);
        p.foot.append(&spacer);
        p.foot.append(&self.corner());
        p.show_foot();
        p.root.set_halign(gtk::Align::Fill);
        p.root.set_valign(gtk::Align::Start);
        let w: gtk::Widget = p.root.upcast();
        self.root.append(&w);
        *self.panel.borrow_mut() = Some(w);
        self.place();
        text.grab_focus();
    }

    /// The corner that resizes it: a small mark; a double-click puts it back
    /// to its first size.
    fn corner(self: &Rc<Self>) -> gtk::Widget {
        let mark = gtk::Image::from_icon_name("view-fullscreen-symbolic");
        mark.add_css_class("style-corner");
        mark.set_pixel_size(10);
        mark.set_tooltip_text(Some("Drag to resize"));
        let hold = gtk::Box::new(gtk::Orientation::Horizontal, 0);
        hold.set_size_request(22, 22);
        hold.set_halign(gtk::Align::End);
        hold.append(&mark);
        let drag = gtk::GestureDrag::new();
        let me = self.me.borrow().clone();
        drag.connect_drag_update(move |_, dx, dy| {
            let Some(s) = me.upgrade() else { return };
            let from = s.start.get().unwrap_or(s.size.get());
            if s.start.get().is_none() {
                s.start.set(Some(from));
            }
            s.size.set(pulled(from, (dx, dy), s.room(), strip()));
            s.resize();
        });
        let me = self.me.borrow().clone();
        drag.connect_drag_end(move |_, _, _| {
            if let Some(s) = me.upgrade() {
                s.start.set(None);
                keep(s.size.get());
            }
        });
        hold.add_controller(drag);
        let twice = gtk::GestureClick::new();
        twice.set_button(gtk::gdk::BUTTON_PRIMARY);
        let me = self.me.borrow().clone();
        twice.connect_pressed(move |_, presses, _, _| {
            if presses == 2
                && let Some(s) = me.upgrade()
            {
                s.size.set(FIRST);
                keep(FIRST);
                s.resize();
            }
        });
        hold.add_controller(twice);
        hold.upcast()
    }

    /// Done: what is written is already kept; the panel goes.
    fn done(&self) {
        if let Some(id) = self.pending.take() {
            id.remove();
        }
        self.close();
    }

    /// What was typed, kept and worn by every page of the site.
    fn write(&self, css: &str) {
        let Some(host) = self.styling.borrow().clone() else {
            return;
        };
        if with(|s| s.set(css, &host)) {
            restyle(Some(&host));
        }
    }

    /// The window's content, which the panel sits in a corner of
    /// (Browser.window.contentView.bounds): the overlay it was added to,
    /// since the panel's own box is only as wide as the panel.
    fn room(&self) -> (f64, f64) {
        let in_ = self
            .root
            .parent()
            .unwrap_or_else(|| self.root.clone().upcast());
        (in_.width() as f64, in_.height() as f64)
    }

    /// The size it is drawn at: no larger than the window leaves room for.
    fn shown(&self) -> (f64, f64) {
        let most = most(self.room(), strip());
        let size = self.size.get();
        (size.0.min(most.0), size.1.min(most.1))
    }

    /// The card and its editor at the size now pulled to.
    fn resize(&self) {
        let Some(p) = self.panel.borrow().clone() else {
            return;
        };
        let shown = self.shown();
        p.set_width_request(shown.0 as i32);
        if let Some(scroll) = find_editor_box(&p) {
            scroll.set_height_request(shown.1 as i32);
        }
        self.place();
    }

    /// Its corner, under the strip, at the window's trailing edge.
    fn place(&self) {
        self.root.set_margin_top((strip() + 8.0) as i32);
    }
}

/// The editor's scroller inside the card, to give the pulled height to.
fn find_editor_box(root: &gtk::Widget) -> Option<gtk::ScrolledWindow> {
    if let Some(s) = root.downcast_ref::<gtk::ScrolledWindow>()
        && s.has_css_class("style-editor-box")
    {
        return Some(s.clone());
    }
    let mut child = root.first_child();
    while let Some(c) = child {
        if let Some(found) = find_editor_box(&c) {
            return Some(found);
        }
        child = c.next_sibling();
    }
    None
}

/// SiteStylesControl's menu: the sites that have a style, each to take off
/// for good. Their styles are kept while the switch is off.
pub fn sites_line() -> Option<String> {
    sites_line_for(with(|s| s.hosts().len()))
}

pub fn sites_line_for(sites: usize) -> Option<String> {
    match sites {
        0 => None,
        1 => Some("1 site".into()),
        n => Some(format!("{n} sites")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn file() -> std::path::PathBuf {
        std::env::temp_dir().join(format!("styles-{}.json", crate::ids::uuid()))
    }

    #[test]
    fn kept_by_site_and_forgotten_when_emptied() {
        let f = file();
        let mut s = SiteStyles::at(f.clone());
        s.on = true;
        assert!(s.set("body{color:red}", "a.com"));
        assert!(
            !s.set("body{color:red}", "a.com"),
            "the same again is nothing"
        );
        assert_eq!(s.css(Some("a.com")).as_deref(), Some("body{color:red}"));
        assert_eq!(s.written("a.com"), "body{color:red}");
        assert_eq!(s.css(Some("b.com")), None);
        s.set("x{}", "b.com");
        assert_eq!(s.hosts(), ["a.com", "b.com"]);
        // Off: the pages get nothing, the styles stay.
        s.on = false;
        assert_eq!(s.css(Some("a.com")), None);
        assert_eq!(s.written("a.com"), "body{color:red}");
        s.on = true;
        // Whitespace is no style at all.
        assert!(s.set("  \n ", "a.com"));
        assert_eq!(s.css(Some("a.com")), None);
        assert_eq!(s.hosts(), ["b.com"]);
        assert!(s.remove("b.com"));
        assert!(s.hosts().is_empty());
        let _ = std::fs::remove_file(f);
    }

    #[test]
    fn written_to_its_file_and_read_again() {
        let f = file();
        let mut s = SiteStyles::at(f.clone());
        s.on = true;
        s.set("p{}", "a.com");
        s.write_now();
        // Disk::write has its own thread.
        let t = std::time::Instant::now();
        while t.elapsed().as_millis() < 2000 && !f.exists() {
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        let again = SiteStyles::at(f.clone());
        assert_eq!(again.written("a.com"), "p{}");
        let _ = std::fs::remove_file(f);
    }

    #[test]
    fn the_sheet_cant_be_broken_out_of() {
        assert_eq!(literal("a\"b"), "\"a\\\"b\"");
        assert!(literal("</style>").contains("\\u003c"));
        // A backtick is nothing inside a double-quoted string, as upstream's
        // JSON literal leaves it.
        assert_eq!(literal("`${x}`"), "\"`${x}`\"");
        assert_eq!(literal("\u{2028}"), "\"\\u2028\"");
        let s = script("body{content:'</style>'}");
        assert!(s.starts_with("(function (css) {"));
        assert!(!s.contains("</style>"));
        assert!(!apply().contains("{{"));
        assert!(apply().contains("office-style"));
    }

    #[test]
    fn pulled_and_held_inside_the_window() {
        let room = (1000.0, 700.0);
        let strip = 52.0;
        let most = most(room, strip);
        assert_eq!(most, (972.0, 476.0));
        // Left and down make it larger.
        assert_eq!(pulled(FIRST, (-40.0, 30.0), room, strip), (460.0, 250.0));
        assert_eq!(pulled(FIRST, (500.0, 0.0), room, strip).0, LEAST.0);
        assert_eq!(pulled(FIRST, (0.0, -500.0), room, strip).1, LEAST.1);
        assert_eq!(pulled(FIRST, (-5000.0, 5000.0), room, strip), most);
        // No room known yet: as much as any window could give.
        assert_eq!(super::most((0.0, 0.0), strip), (1200.0, 900.0));
    }

    #[test]
    fn how_many_sites_have_one() {
        assert_eq!(sites_line_for(0), None);
        assert_eq!(sites_line_for(1).as_deref(), Some("1 site"));
        assert_eq!(sites_line_for(7).as_deref(), Some("7 sites"));
    }
}
