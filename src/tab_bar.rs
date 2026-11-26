//! Port of TabBar.swift: the tabs across the top, when they aren't down the
//! side. "The only chrome there is": the helm, the pins as squares, then the
//! titles, the live one in a grey pill, and + at the end. A 30-point band in
//! a 52-point strip (36 with Settings › Appearance › Shorter tab bar).

use crate::browser::{BrowserRef, Event};
use crate::design::metrics;
use crate::prefs;
use crate::tab::{Change, TabRef};
use gtk::prelude::*;
use std::rc::Rc;

pub const BAND: i32 = 30;

pub struct TabBar {
    pub root: gtk::WindowHandle,
    row: gtk::Box,
    browser: BrowserRef,
}

impl TabBar {
    pub fn new(browser: &BrowserRef) -> Rc<TabBar> {
        let strip = gtk::Box::new(gtk::Orientation::Horizontal, metrics::TAB_GAP as i32);
        strip.add_css_class("tab-bar");
        let compact = prefs::with(|p| p.compact_strip());
        strip.set_size_request(-1, metrics::strip(compact, false) as i32);
        strip.append(&crate::lights::controls());
        strip.append(&crate::stage::helm(browser));
        let line = crate::address_line::new(browser, BAND, true);
        line.set_valign(gtk::Align::Center);
        line.set_margin_start(8);
        strip.append(&line);
        let row = gtk::Box::new(gtk::Orientation::Horizontal, metrics::TAB_GAP as i32);
        row.set_hexpand(true);
        row.set_margin_start(8);
        row.set_margin_end(8);
        row.set_valign(gtk::Align::Center);
        strip.append(&row);
        strip.append(&crate::lights::end_controls());
        let root = gtk::WindowHandle::new();
        root.set_child(Some(&strip));
        let bar = Rc::new(TabBar {
            root,
            row,
            browser: browser.clone(),
        });
        let w = Rc::downgrade(&bar);
        browser.watch(move |_, e| {
            if let Some(b) = w.upgrade() {
                if matches!(
                    e,
                    Event::Tabs
                        | Event::Active
                        | Event::Space
                        | Event::Tab(
                            _,
                            Change::Title | Change::Icon | Change::Pin | Change::Built
                        )
                ) {
                    b.rebuild();
                }
            }
        });
        bar.rebuild();
        bar
    }

    fn rebuild(&self) {
        while let Some(c) = self.row.first_child() {
            self.row.remove(&c);
        }
        let active = self.browser.active().map(|t| t.id.clone());
        for t in self.browser.pins() {
            self.row
                .append(&self.pin(&t, active.as_deref() == Some(t.id.as_str())));
        }
        // Each tab 186 wide, shrinking together to fit, never under 36.
        let tabs = self.browser.ordinary();
        let pins = self.browser.pins().len() as f64;
        let spring = gtk::Box::new(gtk::Orientation::Horizontal, 0);
        let _ = &spring;
        let room = (self.root.width().max(900) as f64)
            - metrics::HELM
            - 16.0
            - pins * (metrics::PIN_WIDTH + metrics::TAB_GAP)
            - metrics::PLUS_WIDTH;
        let each = if tabs.is_empty() {
            metrics::TAB_WIDTH
        } else {
            (room / tabs.len() as f64 - metrics::TAB_GAP)
                .clamp(metrics::TAB_MIN_WIDTH, metrics::TAB_WIDTH)
        };
        for t in tabs {
            let w = self.tab(&t, active.as_deref() == Some(t.id.as_str()));
            w.set_size_request(each as i32, BAND);
            // A title's expand would spread to its tab: tabs keep their width.
            w.set_hexpand(false);
            self.row.append(&w);
        }
        let plus = crate::stage::door("list-add-symbolic", "New Tab");
        plus.set_halign(gtk::Align::Start);
        plus.set_action_name(Some("win.new-tab"));
        plus.set_size_request(metrics::PLUS_WIDTH as i32, BAND);
        self.row.append(&plus);
    }

    fn pin(&self, t: &TabRef, live: bool) -> gtk::Widget {
        let b = gtk::Button::new();
        b.add_css_class("strip-pin");
        if live {
            b.add_css_class("live");
        }
        b.set_size_request(metrics::PIN_WIDTH as i32, BAND);
        b.set_child(Some(&crate::side::mark(t, metrics::TAB_MARK as i32)));
        b.set_tooltip_text(Some(&t.label()));
        let (br, id) = (self.browser.clone(), t.id.clone());
        b.connect_clicked(move |_| br.select(&id));
        b.upcast()
    }

    fn tab(&self, t: &TabRef, live: bool) -> gtk::Widget {
        let b = gtk::Box::new(gtk::Orientation::Horizontal, metrics::TAB_SPACING as i32);
        b.add_css_class("strip-tab");
        if live {
            b.add_css_class("live");
        }

        if !t.is_blank() {
            b.append(&crate::side::mark(t, metrics::TAB_MARK as i32));
        }
        let title = gtk::Label::new(Some(&t.label()));
        title.add_css_class("tab-title");
        title.set_ellipsize(gtk::pango::EllipsizeMode::End);
        title.set_xalign(0.0);
        title.set_hexpand(true);
        title.set_width_chars(1);
        // Where there is room for the site beside its lock and port; a
        // warning however little room there is (TabBar's rest).
        let rest = if live && !self.browser.editing.get() {
            crate::at_rest::AtRest::said(
                t.rest_address().as_deref(),
                crate::prefs::with(|p| p.shows_address()),
            )
        } else {
            None
        };
        b.append(&crate::at_rest::title_at_rest(&title, rest, false, &b));
        let close = gtk::Button::from_icon_name("window-close-symbolic");
        close.add_css_class("tab-close");
        close.set_valign(gtk::Align::Center);
        let (br, id) = (self.browser.clone(), t.id.clone());
        close.connect_clicked(move |_| br.close(&id));
        b.append(&close);
        let click = gtk::GestureClick::new();
        click.set_button(0);
        let (br, id) = (self.browser.clone(), t.id.clone());
        click.connect_released(move |g, _, _, _| match g.current_button() {
            2 => br.close(&id),
            1 => br.select(&id),
            _ => {}
        });
        b.add_controller(click);
        b.upcast()
    }
}
