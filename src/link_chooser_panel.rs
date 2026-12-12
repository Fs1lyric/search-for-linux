//! Port of LinkChooserPanel.swift: ask which space a link from another app
//! opens in (#1175). A panel where the Launcher's field stands, the links
//! waiting to be asked about, the keys, and the choice opened in that space;
//! or, with nothing opened, Search left as the link found it. What it lists
//! and remembers is link_chooser.rs's.
//!
//! The Mac's parts with nothing under them on Linux are left out: the app
//! the link came from isn't named (no Apple event sender), so the title is
//! "Open a link"; and nothing hands the keyboard back to that app or hides
//! Search again (Wayland lets no app bring another forward).

use crate::link_chooser::{self as chooser, Queue, Row};
use gtk::prelude::*;
use gtk::{gdk, glib};
use std::cell::{Cell, RefCell};
use std::rc::Rc;

/// LauncherPanel.margin: room round the card for its shadow.
const MARGIN: i32 = 32;

pub struct LinkChooserPanel {
    panel: gtk::Window,
    title: gtk::Label,
    address: gtk::Label,
    gone_label: gtk::Label,
    list: gtk::Box,
    scroll: gtk::ScrolledWindow,
    caption: gtk::Label,
    always_row: gtk::Box,
    always_switch: gtk::Switch,
    always_label: gtk::Label,
    /// Every space of every profile, as the Spaces menu lists them.
    rows: RefCell<Vec<Row>>,
    /// The row Return opens.
    marked: Cell<usize>,
    /// Only while Send links to a space is on, and for a link with a site.
    always_shown: Cell<bool>,
    /// The site Always makes a rule for, as SpaceRoutes keeps one.
    site: RefCell<Option<String>>,
    /// The space chosen went while the link waited.
    gone: Cell<bool>,
    queue: RefCell<Queue>,
    row_widgets: RefCell<Vec<gtk::Box>>,
}

thread_local! {
    static SHARED: RefCell<Option<Rc<LinkChooserPanel>>> = const { RefCell::new(None) };
}

pub fn shared() -> Rc<LinkChooserPanel> {
    SHARED.with(|s| {
        s.borrow_mut()
            .get_or_insert_with(LinkChooserPanel::new)
            .clone()
    })
}

/// SpaceRoutes.site(of:): the site of a web address; none for anything but
/// http and https. (Part 1 ports SpaceRoutes; the same rule until then.)
pub fn site_of(url: &str) -> Option<String> {
    let (scheme, rest) = url.split_once("://")?;
    if !matches!(scheme.to_ascii_lowercase().as_str(), "http" | "https") {
        return None;
    }
    let authority = rest.split(['/', '?', '#']).next()?;
    let host = authority.rsplit('@').next()?;
    let host = if host.starts_with('[') {
        host.split(']').next()?.to_string() + "]"
    } else {
        host.split(':').next()?.to_string()
    };
    let mut host = host.trim_matches(|c| c == '[' || c == ']').to_lowercase();
    if host.ends_with('.') {
        host.pop();
    }
    if host.starts_with("www.") && host[4..].contains('.') {
        host = host[4..].to_string();
    }
    if host.is_empty()
        || host.len() > 253
        || !host
            .chars()
            .all(|c| c.is_alphanumeric() || c == '-' || c == '.' || c == ':')
    {
        return None;
    }
    Some(host)
}

/// SpaceRoutes.set: the site's links to that space from now on.
fn route(site: &str, space: &str) {
    let key = "spaces.routes";
    let mut routes: Vec<serde_json::Value> = crate::store::settings().get(key).unwrap_or_default();
    match routes
        .iter_mut()
        .find(|r| r.get("site").and_then(|s| s.as_str()) == Some(site))
    {
        Some(r) => r["space"] = space.into(),
        None => routes.push(serde_json::json!({"site": site, "space": space})),
    }
    crate::prefs::with(|p| p.set_raw(key, serde_json::Value::Array(routes)));
}

/// A row for every space of every profile, in the Spaces menu's order. One
/// profile until Profiles is ported (Part 1).
pub fn all_rows() -> Vec<Row> {
    chooser::rows(&[("personal".into(), "Personal".into())], |_| {
        crate::spaces::read()
    })
}

/// Links.asksSpace: asking is on, spaces are used, it's a web address, and
/// there is more than one space to choose.
pub fn asks_space(url: &str) -> bool {
    let scheme = url.split(':').next().unwrap_or("").to_ascii_lowercase();
    crate::prefs::with(|p| p.asks_space_for_links())
        && matches!(scheme.as_str(), "http" | "https")
        && all_rows().len() > 1
}

impl LinkChooserPanel {
    fn new() -> Rc<LinkChooserPanel> {
        let panel = gtk::Window::builder()
            .title("Open a link")
            .decorated(false)
            .resizable(false)
            .build();
        if let Some(app) = gtk::gio::Application::default().and_downcast::<gtk::Application>() {
            panel.set_application(Some(&app));
        }
        panel.add_css_class("search");
        panel.add_css_class("launcher");
        let card = gtk::Box::new(gtk::Orientation::Vertical, 0);
        card.add_css_class("link-chooser");
        card.set_size_request(360, -1);
        card.set_margin_top(MARGIN);
        card.set_margin_bottom(MARGIN);
        card.set_margin_start(MARGIN);
        card.set_margin_end(MARGIN);
        let heading = gtk::Box::new(gtk::Orientation::Vertical, 2);
        heading.add_css_class("link-chooser-heading");
        let title = gtk::Label::new(None);
        title.add_css_class("link-chooser-title");
        title.set_xalign(0.0);
        let address = gtk::Label::new(None);
        address.add_css_class("link-chooser-address");
        address.set_xalign(0.0);
        address.set_ellipsize(gtk::pango::EllipsizeMode::Middle);
        let gone_label = gtk::Label::new(Some("That space is gone. Choose another."));
        gone_label.add_css_class("link-chooser-gone");
        gone_label.set_xalign(0.0);
        gone_label.set_visible(false);
        heading.append(&title);
        heading.append(&address);
        heading.append(&gone_label);
        card.append(&heading);
        let list = gtk::Box::new(gtk::Orientation::Vertical, 0);
        let scroll = gtk::ScrolledWindow::new();
        scroll.set_policy(gtk::PolicyType::Never, gtk::PolicyType::Automatic);
        scroll.set_propagate_natural_height(true);
        scroll.set_child(Some(&list));
        card.append(&scroll);
        let foot = gtk::Box::new(gtk::Orientation::Vertical, 8);
        foot.add_css_class("link-chooser-foot");
        let always_row = gtk::Box::new(gtk::Orientation::Horizontal, 8);
        let always_switch = gtk::Switch::new();
        always_switch.set_valign(gtk::Align::Center);
        let always_label = gtk::Label::new(None);
        always_label.set_ellipsize(gtk::pango::EllipsizeMode::Middle);
        always_label.add_css_class("link-chooser-always");
        always_row.append(&always_switch);
        always_row.append(&always_label);
        let caption = gtk::Label::new(None);
        caption.add_css_class("link-chooser-keys");
        caption.set_xalign(0.0);
        foot.append(&always_row);
        foot.append(&caption);
        card.append(&foot);
        panel.set_child(Some(&card));
        let p = Rc::new(LinkChooserPanel {
            panel,
            title,
            address,
            gone_label,
            list,
            scroll,
            caption,
            always_row,
            always_switch,
            always_label,
            rows: RefCell::new(vec![]),
            marked: Cell::new(0),
            always_shown: Cell::new(false),
            site: RefCell::new(None),
            gone: Cell::new(false),
            queue: RefCell::new(Queue::default()),
            row_widgets: RefCell::new(vec![]),
        });
        // Its keys, as the Launcher's.
        let keys = gtk::EventControllerKey::new();
        keys.set_propagation_phase(gtk::PropagationPhase::Capture);
        let me = Rc::downgrade(&p);
        keys.connect_key_pressed(move |c, key, code, m| {
            let Some(p) = me.upgrade() else {
                return glib::Propagation::Proceed;
            };
            p.key(c, key, code, m);
            glib::Propagation::Stop
        });
        p.panel.add_controller(keys);
        // A click beside the card, in the panel, is a click outside it.
        let click = gtk::GestureClick::new();
        let me = Rc::downgrade(&p);
        let card2 = card.clone();
        click.connect_pressed(move |_, _, x, y| {
            let Some(p) = me.upgrade() else { return };
            let inside = card2
                .compute_bounds(&p.panel)
                .is_some_and(|b| b.contains_point(&gtk::graphene::Point::new(x as f32, y as f32)));
            if !inside {
                p.next();
            }
        });
        p.panel.add_controller(click);
        // Focus gone to another window: a click elsewhere.
        let me = Rc::downgrade(&p);
        p.panel.connect_is_active_notify(move |w| {
            if let Some(p) = me.upgrade()
                && !w.is_active()
                && w.is_visible()
                && p.link().is_some()
            {
                p.next();
            }
        });
        p
    }

    /// The link asked about now; none while none waits.
    pub fn link(&self) -> Option<String> {
        self.queue.borrow().current().map(|c| c.0.clone())
    }

    /// The links that came after it.
    pub fn queued(&self) -> usize {
        self.queue.borrow().behind()
    }

    pub fn ask(&self, url: &str, sender: Option<&str>, pid: Option<i32>) {
        let waiting = self.link().is_some();
        self.queue.borrow_mut().add(url, sender, pid);
        if !waiting {
            return self.start();
        }
        if !self.panel.is_visible() {
            self.present();
        }
    }

    /// A key pressed on the panel. Held down, only an arrow goes on.
    fn key(&self, c: &gtk::EventControllerKey, key: gdk::Key, _code: u32, m: gdk::ModifierType) {
        let held = m
            & (gdk::ModifierType::CONTROL_MASK
                | gdk::ModifierType::ALT_MASK
                | gdk::ModifierType::SHIFT_MASK
                | gdk::ModifierType::SUPER_MASK);
        let _ = c;
        // Ctrl+W, the way ⌘W closes it.
        if held == gdk::ModifierType::CONTROL_MASK && key.to_lower() == gdk::Key::w {
            return self.cancel();
        }
        if !held.is_empty() {
            return;
        }
        if let Some(d) = chooser::digit(key) {
            let row = chooser::row_for_digit(d, &self.rows.borrow()).cloned();
            if let Some(row) = row {
                self.open(&row);
            }
            return;
        }
        match key {
            gdk::Key::Return | gdk::Key::KP_Enter => self.choose(self.marked.get()),
            gdk::Key::Down => self.mark(1),
            gdk::Key::Up => self.mark(-1),
            gdk::Key::space => {
                if self.always_shown.get() {
                    self.always_switch
                        .set_active(!self.always_switch.is_active());
                }
            }
            gdk::Key::Escape => self.cancel(),
            _ => {}
        }
    }

    /// A row clicked, or the marked one on Return.
    pub fn choose(&self, index: usize) {
        let row = self.rows.borrow().get(index).cloned();
        if let Some(row) = row {
            self.open(&row);
        }
    }

    /// The link goes unopened, and the next one is asked about: Esc, Ctrl+W,
    /// or a click beside the panel.
    pub fn cancel(&self) {
        if self.link().is_none() {
            return;
        }
        self.next();
    }

    /// The link at the head of the queue, with the rows as they are now.
    fn start(&self) {
        let Some((url, sender, _)) = self.queue.borrow().current().cloned() else {
            return;
        };
        let known: std::collections::HashSet<String> =
            crate::spaces::read().into_iter().map(|s| s.id).collect();
        let saved = chooser::choices();
        let pruned = chooser::pruned(&saved, &known);
        if pruned != saved {
            chooser::set_choices(&pruned);
        }
        self.title.set_text(&chooser::title(sender.as_deref()));
        self.address.set_text(&crate::address::pretty(&url));
        let site = site_of(&url);
        self.always_shown
            .set(crate::prefs::with(|p| p.sends_links_to_spaces()) && site.is_some());
        *self.site.borrow_mut() = site;
        self.always_switch.set_active(false);
        self.gone.set(false);
        self.list_spaces();
        self.present();
    }

    /// The rows, and the mark where this site went last, else on the space
    /// in front.
    fn list_spaces(&self) {
        *self.rows.borrow_mut() = all_rows();
        let front = crate::windows::front().map(|w| w.browser.space());
        self.marked.set(chooser::preselected(
            self.site.borrow().as_deref(),
            &self.rows.borrow(),
            &chooser::choices(),
            front.as_ref().map(|s| s.id.as_str()),
        ));
        self.draw();
    }

    /// The arrows reach every row, those with no number too.
    fn mark(&self, step: isize) {
        let n = self.rows.borrow().len();
        if n == 0 {
            return;
        }
        let m = (self.marked.get() as isize + step).clamp(0, n as isize - 1) as usize;
        self.marked.set(m);
        self.draw_marks();
    }

    /// The next link, or, with none left, the panel goes.
    fn next(&self) {
        self.queue.borrow_mut().finish_current();
        if self.queue.borrow().current().is_none() {
            self.panel.set_visible(false);
        } else {
            self.start();
        }
    }

    fn present(&self) {
        if !crate::links::launched() {
            return;
        }
        self.panel.present();
    }

    /// With Always on, a tab, as the rule will open the site's links from
    /// now on; otherwise where links from other apps open. Remembered only
    /// once it opened.
    fn open(&self, row: &Row) {
        let Some(url) = self.link() else { return };
        if !open_in(&url, &row.space) {
            return self.lost();
        }
        self.remember(&row.space);
        self.next();
    }

    /// Always on, while it is offered.
    fn makes_rule(&self) -> bool {
        self.always_switch.is_active() && self.always_shown.get()
    }

    /// Where the site went, for the mark next time; with Always, its rule.
    fn remember(&self, space: &str) {
        let Some(site) = self.site.borrow().clone() else {
            return;
        };
        chooser::set_choices(&chooser::remembered(&chooser::choices(), &site, space));
        if self.makes_rule() {
            route(&site, space);
        }
    }

    /// Never opened somewhere else instead: the panel says the space is gone,
    /// lists the spaces there are now, and keeps the link.
    fn lost(&self) {
        self.gone.set(true);
        self.list_spaces();
    }

    /// LinkChooserView: the heading, every space, the switch and the keys.
    fn draw(&self) {
        self.gone_label.set_visible(self.gone.get());
        while let Some(c) = self.list.first_child() {
            self.list.remove(&c);
        }
        let mut widgets = vec![];
        let rows = self.rows.borrow().clone();
        let several = rows.iter().any(|r| r.profile != rows[0].profile);
        for (index, row) in rows.iter().enumerate() {
            if several && (index == 0 || rows[index - 1].profile != row.profile) {
                let c = crate::plate::caption(&row.profile);
                c.set_margin_start(10);
                c.set_margin_top(8);
                c.set_margin_bottom(3);
                self.list.append(&c);
            }
            let w = space_row(row);
            let click = gtk::GestureClick::new();
            click.connect_released(move |_, _, _, _| shared().choose(index));
            w.add_controller(click);
            self.list.append(&w);
            widgets.push(w);
        }
        *self.row_widgets.borrow_mut() = widgets;
        let site = self.site.borrow().clone();
        self.always_row
            .set_visible(self.always_shown.get() && site.is_some());
        self.always_label.set_text(&format!(
            "Always open {} links here",
            site.as_deref().unwrap_or("")
        ));
        self.caption.set_text(if self.always_shown.get() {
            "1–0 or Return opens · Space: Always · Esc cancels"
        } else {
            "1–0 or Return opens · Esc cancels"
        });
        // Past the foot of the screen the rows scroll.
        let room = WidgetExt::display(&self.panel)
            .monitors()
            .item(0)
            .and_downcast::<gdk::Monitor>()
            .map(|m| m.geometry().height() - 260)
            .unwrap_or(600);
        self.scroll.set_max_content_height(room.max(120));
        self.draw_marks();
    }

    fn draw_marks(&self) {
        let marked = self.marked.get();
        for (i, w) in self.row_widgets.borrow().iter().enumerate() {
            if i == marked {
                w.add_css_class("marked");
                // The marked one kept in sight.
                let (s, w2) = (self.scroll.clone(), w.clone());
                glib::idle_add_local_once(move || {
                    if let Some(b) = w2.compute_bounds(&s) {
                        let adj = s.vadjustment();
                        let (top, bottom) = (b.y() as f64, (b.y() + b.height()) as f64);
                        if top < 0.0 {
                            adj.set_value(adj.value() + top);
                        } else if bottom > adj.page_size() {
                            adj.set_value(adj.value() + bottom - adj.page_size());
                        }
                    }
                });
            } else {
                w.remove_css_class("marked");
            }
        }
    }
}

/// A space as the Launcher draws a row: its icon on its colour's wash, the
/// name, and the digit that opens the link there.
fn space_row(row: &Row) -> gtk::Box {
    let b = gtk::Box::new(gtk::Orientation::Horizontal, 10);
    b.add_css_class("link-chooser-row");
    let dot = gtk::Image::from_icon_name(crate::spaces::gtk_icon(&row.symbol));
    dot.add_css_class("link-chooser-dot");
    if let Some((r, g, bl)) = row.tint {
        let css = gtk::CssProvider::new();
        let rgb = format!(
            "rgb({},{},{})",
            (r * 255.0) as u8,
            (g * 255.0) as u8,
            (bl * 255.0) as u8
        );
        css.load_from_string(&format!(
            "image {{ color: {rgb}; background: alpha({rgb}, 0.14); }}"
        ));
        #[allow(deprecated)]
        dot.style_context()
            .add_provider(&css, gtk::STYLE_PROVIDER_PRIORITY_APPLICATION);
    }
    b.append(&dot);
    let name = gtk::Label::new(Some(&row.name));
    name.add_css_class("link-chooser-name");
    name.set_xalign(0.0);
    name.set_hexpand(true);
    name.set_ellipsize(gtk::pango::EllipsizeMode::End);
    b.append(&name);
    if let Some(d) = row.digit {
        let digit = gtk::Label::new(Some(&d.to_string()));
        digit.add_css_class("link-chooser-digit");
        b.append(&digit);
    }
    let hover = gtk::EventControllerMotion::new();
    let (b1, b2) = (b.clone(), b.clone());
    hover.connect_enter(move |_, _, _| b1.add_css_class("hovering"));
    hover.connect_leave(move |_| b2.remove_css_class("hovering"));
    b.add_controller(hover);
    b
}

/// Links.open(_:in:little:): the link in a tab of a window showing that
/// space — one already at it, the one in front first; only with none there
/// does the window in front move to it.
fn open_in(url: &str, space: &str) -> bool {
    let Some(space) = crate::spaces::read().into_iter().find(|s| s.id == space) else {
        return false;
    };
    let Some(front) = crate::windows::front() else {
        return false;
    };
    let mut windows = vec![front.browser.clone()];
    windows.extend(crate::windows::all().iter().rev().map(|w| w.browser.clone()));
    let Some(browser) = window_showing(&space, &front.browser, &windows) else {
        return false;
    };
    crate::links::arrive_at(&browser, url);
    crate::windows::show(&browser);
    true
}

/// Browsers.window(showing:): none while spaces are off, even for a space
/// a window shows.
fn window_showing(
    space: &crate::spaces::Space,
    source: &crate::browser::BrowserRef,
    windows: &[crate::browser::BrowserRef],
) -> Option<crate::browser::BrowserRef> {
    if !crate::prefs::with(|p| p.uses_spaces()) {
        return None;
    }
    crate::space_routes::window_among(space, source, windows)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A space chosen for a link: a window already at it takes the link,
    /// and the window in front stays where it is (Browsers.window(showing:)
    /// through SpaceRoutes.window).
    #[test]
    fn a_window_already_at_the_space_takes_the_link() {
        crate::move_picked::tests::on_webkit(|| {
            let front = crate::browser::Browser::new("test-chooser-front");
            let there = crate::browser::Browser::new("test-chooser-there");
            let space = crate::spaces::Space {
                id: "test-chooser-there".into(),
                ..crate::spaces::Space::first()
            };
            let was = crate::prefs::with(|p| p.uses_spaces());
            crate::prefs::with(|p| p.set_uses_spaces(true));
            let got = window_showing(&space, &front, &[front.clone(), there.clone()]);
            crate::prefs::with(|p| p.set_uses_spaces(was));
            assert!(got.is_some_and(|b| std::rc::Rc::ptr_eq(&b, &there)));
            assert_eq!(*front.space.borrow(), "test-chooser-front", "the front window didn't move");
        });
    }

    #[test]
    fn site_of_a_web_address() {
        assert_eq!(
            site_of("https://www.github.com/x").as_deref(),
            Some("github.com")
        );
        assert_eq!(
            site_of("http://Example.ORG.:8080/").as_deref(),
            Some("example.org")
        );
        assert_eq!(site_of("https://www.com/").as_deref(), Some("www.com"));
        assert_eq!(site_of("mailto:a@b.c"), None);
        assert_eq!(site_of("file:///tmp/x"), None);
    }
}
