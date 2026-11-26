//! Port of Side.swift (the column of tabs down the side), with the pin
//! squares from Pins.swift and the row's mark from Icons.swift (`Mark`).

use crate::browser::{BrowserRef, Event};
use crate::prefs;
use crate::tab::{Change, TabRef};
use gtk::prelude::*;
use gtk::{gdk, glib};
use std::cell::RefCell;
use std::rc::Rc;

/// Gap between rows (SideBar.gap).
pub const GAP: i32 = 2;
/// A pin square's side (Pins: 34 points, letter 12, corners 9).
pub const PIN_TILE: i32 = 34;

pub fn row_height() -> i32 {
    if prefs::with(|p| p.roomy_tabs()) { 36 } else { 28 }
}

pub fn title_size() -> f64 {
    if prefs::with(|p| p.roomy_tabs()) { 14.0 } else { 12.5 }
}

/// A site's mark: its icon, or its letter on a faint square (Icons.swift's
/// `Mark`): corners 22% of the side, the letter at 56%.
pub fn mark(tab: &TabRef, size: i32) -> gtk::Widget {
    let show_icons = prefs::with(|p| p.glyph()) == prefs::Glyph::Icons;
    if let (true, Some(icon)) = (show_icons, tab.icon.borrow().clone()) {
        let pic = gtk::Picture::for_paintable(&icon);
        pic.set_size_request(size, size);
        pic.set_can_shrink(true);
        pic.set_content_fit(gtk::ContentFit::Contain);
        pic.add_css_class("mark-icon");
        let frame = gtk::Box::new(gtk::Orientation::Horizontal, 0);
        frame.set_size_request(size, size);
        frame.set_valign(gtk::Align::Center);
        frame.append(&pic);
        return frame.upcast();
    }
    let letter = gtk::Label::new(Some(&tab.monogram()));
    letter.add_css_class("mark-letter");
    letter.set_size_request(size, size);
    letter.set_valign(gtk::Align::Center);
    letter.set_halign(gtk::Align::Center);
    let attrs = gtk::pango::AttrList::new();
    let mut font = gtk::pango::FontDescription::new();
    font.set_absolute_size(size as f64 * 0.56 * gtk::pango::SCALE as f64);
    font.set_weight(gtk::pango::Weight::Medium);
    attrs.insert(gtk::pango::AttrFontDesc::new(&font));
    letter.set_attributes(Some(&attrs));
    letter.upcast()
}

pub struct Side {
    pub root: gtk::Box,
    pins: gtk::FlowBox,
    list: gtk::Box,
    browser: BrowserRef,
    rows: RefCell<Vec<(String, gtk::Widget)>>,
}

impl Side {
    pub fn new(browser: &BrowserRef) -> Rc<Side> {
        let root = gtk::Box::new(gtk::Orientation::Vertical, 0);
        root.add_css_class("side");
        root.set_size_request(crate::design::metrics::SIDE_MIN as i32, -1);

        // The band at the top: back, forward and reload, and room to drag
        // the window by.
        let band = gtk::Box::new(gtk::Orientation::Horizontal, 2);
        band.add_css_class("side-band");
        band.set_size_request(-1, crate::design::metrics::strip(false, true) as i32);
        let helm = crate::stage::helm(browser);
        band.append(&helm);
        let handle = gtk::WindowHandle::new();
        handle.set_child(Some(&band));
        root.append(&handle);

        let pins = gtk::FlowBox::new();
        pins.add_css_class("pins");
        pins.set_selection_mode(gtk::SelectionMode::None);
        pins.set_homogeneous(true);
        pins.set_min_children_per_line(4);
        pins.set_max_children_per_line(12);
        pins.set_column_spacing(10);
        pins.set_row_spacing(10);
        root.append(&pins);

        let list = gtk::Box::new(gtk::Orientation::Vertical, GAP);
        list.add_css_class("side-list");
        let scroller = gtk::ScrolledWindow::new();
        scroller.set_policy(gtk::PolicyType::Never, gtk::PolicyType::Automatic);
        scroller.set_vexpand(true);
        scroller.set_child(Some(&list));
        root.append(&scroller);

        // The foot: Settings.
        let foot = gtk::Box::new(gtk::Orientation::Horizontal, 0);
        foot.add_css_class("side-foot");
        let settings = crate::stage::door("emblem-system-symbolic", "Settings");
        settings.set_action_name(Some("win.settings"));
        foot.append(&settings);
        root.append(&foot);

        let side = Rc::new(Side { root, pins, list, browser: browser.clone(), rows: RefCell::new(vec![]) });
        let weak = Rc::downgrade(&side);
        browser.watch(move |_, e| {
            let Some(s) = weak.upgrade() else { return };
            match e {
                Event::Tabs | Event::Active => s.rebuild(),
                Event::Tab(id, Change::Title | Change::Icon | Change::Pin | Change::Address | Change::Built) => s.refresh(id),
                Event::Tab(id, Change::Loading) if s.spinning(id) => s.refresh(id),
                _ => {}
            }
        });
        side.rebuild();
        side
    }

    fn rebuild(&self) {
        while let Some(c) = self.pins.first_child() {
            self.pins.remove(&c);
        }
        while let Some(c) = self.list.first_child() {
            self.list.remove(&c);
        }
        let mut rows = vec![];
        let active = self.browser.active().map(|t| t.id.clone());
        let pins = self.browser.pins();
        self.pins.set_visible(!pins.is_empty());
        for t in pins {
            let w = self.pin(&t, active.as_deref() == Some(t.id.as_str()));
            self.pins.append(&w);
            rows.push((t.id.clone(), w));
        }
        for t in self.browser.ordinary() {
            let w = self.row(&t, active.as_deref() == Some(t.id.as_str()));
            self.list.append(&w);
            rows.push((t.id.clone(), w));
        }
        self.list.append(&self.new_tab_row());
        *self.rows.borrow_mut() = rows;
    }

    /// Whether a row's spinner no longer says what the tab is doing.
    fn spinning(&self, id: &str) -> bool {
        let Some(t) = self.browser.tab(id) else { return false };
        let shown = self.rows.borrow().iter().find(|(r, _)| r == id).map(|(_, w)| {
            let mut c = w.first_child();
            let mut spinning = false;
            while let Some(x) = c {
                if x.is::<gtk::Spinner>() {
                    spinning = true;
                }
                c = x.next_sibling();
            }
            spinning
        });
        shown.is_some_and(|s| s != t.loading.get())
    }

    fn refresh(&self, _id: &str) {
        self.rebuild();
    }

    fn pin(&self, tab: &TabRef, live: bool) -> gtk::Widget {
        let b = gtk::Button::new();
        b.add_css_class("pin");
        if live {
            b.add_css_class("live");
        }
        b.set_size_request(PIN_TILE, PIN_TILE);
        b.set_tooltip_text(Some(&tab.label()));
        let show_icons = prefs::with(|p| p.glyph()) == prefs::Glyph::Icons;
        if let (true, Some(_)) = (show_icons, tab.icon.borrow().as_ref()) {
            b.set_child(Some(&mark(tab, 16)));
        } else {
            let l = gtk::Label::new(Some(&tab.pin.borrow().clone().unwrap_or_else(|| tab.monogram())));
            l.add_css_class("pin-letter");
            b.set_child(Some(&l));
        }
        let browser = self.browser.clone();
        let id = tab.id.clone();
        b.connect_clicked(move |_| browser.select(&id));
        self.menu(&b, tab);
        b.upcast()
    }

    fn row(&self, tab: &TabRef, live: bool) -> gtk::Widget {
        let row = gtk::Box::new(gtk::Orientation::Horizontal, 8);
        row.add_css_class("tab-row");
        if live {
            row.add_css_class("live");
        }
        if tab.asleep() && !live && prefs::with(|p| p.dims_sleeping_tabs()) {
            row.add_css_class("dim");
        }
        row.set_size_request(-1, row_height());
        if !tab.is_blank() {
            row.append(&mark(tab, if prefs::with(|p| p.roomy_tabs()) { 17 } else { 15 }));
        }
        let title = gtk::Label::new(Some(&tab.label()));
        title.set_xalign(0.0);
        title.set_hexpand(true);
        title.set_ellipsize(gtk::pango::EllipsizeMode::End);
        title.add_css_class("tab-title");
        row.append(&title);
        if tab.loading.get() {
            let spin = gtk::Spinner::new();
            spin.set_spinning(true);
            spin.set_size_request(12, 12);
            row.append(&spin);
        }
        let close = gtk::Button::from_icon_name("window-close-symbolic");
        close.add_css_class("tab-close");
        close.set_valign(gtk::Align::Center);
        let browser = self.browser.clone();
        let id = tab.id.clone();
        close.connect_clicked(move |_| browser.close(&id));
        row.append(&close);

        let click = gtk::GestureClick::new();
        click.set_button(0);
        let browser = self.browser.clone();
        let id = tab.id.clone();
        click.connect_released(move |g, _, _, _| match g.current_button() {
            2 => browser.close(&id),
            1 => browser.select(&id),
            _ => {}
        });
        row.add_controller(click);
        self.menu(&row, tab);
        self.drag(&row, tab);
        row.upcast()
    }

    fn new_tab_row(&self) -> gtk::Widget {
        let row = gtk::Box::new(gtk::Orientation::Horizontal, 8);
        row.add_css_class("tab-row");
        row.add_css_class("new-tab");
        row.set_size_request(-1, row_height());
        let plus = gtk::Label::new(Some("+"));
        plus.set_size_request(15, 15);
        plus.add_css_class("plus");
        row.append(&plus);
        let l = gtk::Label::new(Some("New tab"));
        l.set_xalign(0.0);
        l.add_css_class("tab-title");
        row.append(&l);
        let click = gtk::GestureClick::new();
        let browser = self.browser.clone();
        click.connect_released(move |_, _, _, _| browser.new_tab());
        row.add_controller(click);
        row.upcast()
    }

    /// The tab's menu, on a right click.
    fn menu(&self, w: &impl IsA<gtk::Widget>, tab: &TabRef) {
        let click = gtk::GestureClick::new();
        click.set_button(3);
        let browser = self.browser.clone();
        let id = tab.id.clone();
        let pinned = tab.pin.borrow().is_some();
        let muted = tab.muted.get();
        let w2 = w.as_ref().clone();
        click.connect_pressed(move |_, _, x, y| {
            let menu = gtk::gio::Menu::new();
            menu.append(Some(if pinned { "Unpin Tab" } else { "Pin Tab" }), Some(&format!("win.tab-pin::{id}")));
            menu.append(Some("Duplicate Tab"), Some(&format!("win.tab-duplicate::{id}")));
            menu.append(Some(if muted { "Unmute Tab" } else { "Mute Tab" }), Some(&format!("win.tab-mute::{id}")));
            menu.append(Some("Rename Tab…"), Some(&format!("win.tab-rename::{id}")));
            menu.append(Some("Copy Address"), Some(&format!("win.tab-copy::{id}")));
            let closing = gtk::gio::Menu::new();
            closing.append(Some(if pinned { "Put Tab Away" } else { "Close Tab" }), Some(&format!("win.tab-close::{id}")));
            closing.append(Some("Close Other Tabs"), Some(&format!("win.tab-close-others::{id}")));
            closing.append(Some("Close Tabs Below"), Some(&format!("win.tab-close-below::{id}")));
            menu.append_section(None, &closing);
            let pop = gtk::PopoverMenu::from_model(Some(&menu));
            pop.set_parent(&w2);
            pop.set_has_arrow(false);
            pop.set_pointing_to(Some(&gdk::Rectangle::new(x as i32, y as i32, 1, 1)));
            pop.connect_closed(|p| {
                let p = p.clone();
                glib::idle_add_local_once(move || p.unparent());
            });
            pop.popup();
            let _ = &browser;
        });
        w.as_ref().add_controller(click);
    }

    /// A row dragged up or down the list moves its tab there.
    fn drag(&self, w: &gtk::Box, tab: &TabRef) {
        let source = gtk::DragSource::new();
        source.set_actions(gdk::DragAction::MOVE);
        let id = tab.id.clone();
        source.connect_prepare(move |_, _, _| Some(gdk::ContentProvider::for_value(&id.to_value())));
        w.add_controller(source);
        let target = gtk::DropTarget::new(glib::Type::STRING, gdk::DragAction::MOVE);
        let browser = self.browser.clone();
        let onto = tab.id.clone();
        target.connect_drop(move |_, v, _, _| {
            let Ok(moved) = v.get::<String>() else { return false };
            if moved == onto {
                return false;
            }
            if let Some(to) = browser.index(&onto) {
                browser.move_tab(&moved, to);
            }
            true
        });
        w.add_controller(target);
    }
}
