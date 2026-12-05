//! Settings as a native window's worth of widgets rather than an HTML
//! page: upstream draws Settings in AppKit, and the page was a stand-in
//! (PLAN.md's rework list). The rows are the same rows — settings.rs reads
//! upstream's own SettingsIndex — only drawn with Plate's pieces: the list
//! of pages down the side, each page's groups as cards, a switch, a menu or
//! a button at the end of a row.
//!
//! Drawn in its tab, so `search://settings` costs no web process: the
//! "lighter" note's measurement, an HTML stand-in page costing a process
//! and about 32 MB.

use crate::plate;
use crate::prefs;
use crate::settings::{self, Page};
use gtk::prelude::*;
use std::cell::RefCell;
use std::rc::Rc;

/// `search://settings`, and `search://settings/privacy` opening on that
/// page.
pub fn panel(browser: &crate::browser::BrowserRef, page: Option<Page>) -> gtk::Widget {
    let root = gtk::Box::new(gtk::Orientation::Horizontal, 0);
    root.add_css_class("settings");
    root.set_hexpand(true);
    root.set_vexpand(true);

    // The pages down the side, as upstream's own list has them.
    let nav = gtk::Box::new(gtk::Orientation::Vertical, 2);
    nav.add_css_class("settings-nav");
    nav.set_size_request(190, -1);
    let held = gtk::ScrolledWindow::new();
    held.set_policy(gtk::PolicyType::Never, gtk::PolicyType::Automatic);
    held.set_hexpand(true);
    held.set_vexpand(true);
    let body = gtk::Box::new(gtk::Orientation::Vertical, 0);
    held.set_child(Some(&body));
    root.append(&nav);
    root.append(&held);

    let pages = settings::pages_with_rows();
    let showing: Rc<RefCell<String>> = Rc::new(RefCell::new(
        page.map(|p| p.raw().to_string())
            .filter(|r| pages.iter().any(|(id, _)| id == r))
            .or_else(|| pages.first().map(|(id, _)| id.clone()))
            .unwrap_or_default(),
    ));

    let draw: Rc<RefCell<Option<Rc<dyn Fn()>>>> = Rc::new(RefCell::new(None));
    let redraw = {
        let draw = draw.clone();
        move || {
            if let Some(d) = draw.borrow().clone() {
                d()
            }
        }
    };

    let buttons: Rc<RefCell<Vec<(String, gtk::Button)>>> = Rc::new(RefCell::new(vec![]));
    for (id, title) in &pages {
        let b = gtk::Button::with_label(title);
        b.add_css_class("settings-page");
        let (chosen, showing, redraw) = (id.clone(), showing.clone(), redraw.clone());
        b.connect_clicked(move |_| {
            *showing.borrow_mut() = chosen.clone();
            redraw();
        });
        nav.append(&b);
        buttons.borrow_mut().push((id.clone(), b));
    }

    let paint: Rc<dyn Fn()> = {
        let (body, showing, buttons, browser) = (
            body.clone(),
            showing.clone(),
            buttons.clone(),
            browser.clone(),
        );
        let redraw = redraw.clone();
        Rc::new(move || {
            let here = showing.borrow().clone();
            for (id, b) in buttons.borrow().iter() {
                if *id == here {
                    b.add_css_class("on");
                } else {
                    b.remove_css_class("on");
                }
            }
            while let Some(c) = body.first_child() {
                body.remove(&c);
            }
            let column = gtk::Box::new(gtk::Orientation::Vertical, 0);
            column.add_css_class("settings-body");
            column.set_halign(gtk::Align::Center);
            column.set_width_request(640);
            let head = gtk::Label::new(Some(&settings::page_title_of(&here)));
            head.add_css_class("plate-page-title");
            head.set_xalign(0.0);
            head.set_margin_top(44);
            head.set_margin_bottom(14);
            column.append(&head);
            for (group, rows) in settings::rows_of(&here) {
                let caption = plate::caption(&group);
                caption.set_margin_top(18);
                caption.set_margin_bottom(8);
                column.append(&caption);
                let card = plate::card();
                for (i, row) in rows.iter().enumerate() {
                    if i > 0 {
                        card.append(&plate::rule(None));
                    }
                    card.append(&line(row, &browser, redraw.clone()));
                }
                // Settings › Themes: upstream makes ThemesPage the
                // control of the themes page's own row (Settings.swift's
                // `control`), so it sits in that row's card.
                if here == "themes" {
                    card.append(&plate::rule(None));
                    let page = crate::themes_page::view();
                    page.set_margin_top(14);
                    page.set_margin_bottom(14);
                    page.set_margin_start(14);
                    page.set_margin_end(14);
                    card.append(&page);
                }
                // Settings › Privacy: the sites allowed to open pop-ups,
                // each with a way to take it back (PopupSiteList).
                if group == "Permissions" {
                    for site in prefs::with(|p| p.popup_sites()) {
                        let (s, again) = (site.clone(), redraw.clone());
                        let remove = plate::pill("Remove", false, move || {
                            let mut sites = prefs::with(|p| p.popup_sites());
                            sites.remove(&s);
                            prefs::with(|p| p.set_popup_sites(&sites));
                            again();
                        });
                        card.append(&plate::rule(None));
                        card.append(&plate::line(
                            &site,
                            Some("Can open pop-ups without a click"),
                            Some(remove.upcast_ref()),
                        ));
                    }
                }
                column.append(&card);
            }
            let tail = gtk::Box::new(gtk::Orientation::Vertical, 0);
            tail.set_size_request(-1, 100);
            column.append(&tail);
            body.append(&column);
        })
    };
    *draw.borrow_mut() = Some(paint.clone());
    paint();
    root.upcast()
}

/// One row: its title, what it says under, and the switch, menu or button
/// at the end.
fn line(
    row: &settings::Row,
    browser: &crate::browser::BrowserRef,
    redraw: impl Fn() + Clone + 'static,
) -> gtk::Box {
    let control: Option<gtk::Widget> = if row.switch {
        match prefs::with(|p| p.bool_by_key(&row.id)) {
            Some(on) => {
                let s = gtk::Switch::new();
                s.set_active(on);
                s.set_valign(gtk::Align::Center);
                let key = row.id.clone();
                s.connect_state_set(move |_, on| {
                    prefs::with(|p| p.set_bool_by_key(&key, on));
                    gtk::glib::Propagation::Proceed
                });
                Some(s.upcast())
            }
            // A switch whose setting has no Linux side yet says so rather
            // than pretending to work.
            None => {
                let l = plate::foot_text("Not on Linux yet", true);
                Some(l.upcast())
            }
        }
    } else if row.id == "news.updates" || row.id == "news.iphone" {
        // Settings › About › News by email, and the iPhone beta
        // (OptIn.swift's OptInSettingsField).
        let b = browser.clone();
        Some(crate::opt_in::settings_field(
            row.id == "news.iphone",
            move |url| {
                b.open(Some(url), false);
            },
        ))
    } else if let Some((key, options)) = settings::choice_of(&row.id) {
        let now = crate::store::settings().string(&key).unwrap_or_default();
        let list = gtk::StringList::new(&[]);
        let mut picked = 0u32;
        for (i, (raw, title)) in options.iter().enumerate() {
            list.append(title);
            if *raw == now {
                picked = i as u32;
            }
        }
        let menu = gtk::DropDown::new(Some(list), gtk::Expression::NONE);
        menu.set_selected(picked);
        menu.set_valign(gtk::Align::Center);
        let raws: Vec<String> = options.iter().map(|(r, _)| r.clone()).collect();
        let again = redraw.clone();
        menu.connect_selected_notify(move |m| {
            let Some(raw) = raws.get(m.selected() as usize) else {
                return;
            };
            settings::told(&format!(
                r#"{{"key":{},"value":{}}}"#,
                serde_json::to_string(&key).unwrap_or_default(),
                serde_json::to_string(raw).unwrap_or_default()
            ));
            again();
        });
        Some(menu.upcast())
    } else {
        settings::button_of(&row.id).map(|(label, action)| {
            let (action, b) = (action.to_string(), browser.clone());
            plate::pill(label, false, move || {
                let _ = &b;
                settings::run_action(&action);
            })
            .upcast()
        })
    };
    plate::line(
        &row.title,
        Some(&row.detail).filter(|d| !d.is_empty()).map(|x| &**x),
        control.as_ref(),
    )
}

#[cfg(test)]
mod tests {
    #[test]
    fn every_page_with_rows_is_offered_and_each_has_its_groups() {
        // The same index the page was drawn from, read as rows instead.
        let pages = crate::settings::pages_with_rows();
        assert!(pages.iter().any(|(_, t)| t == "General"));
        assert!(pages.iter().any(|(_, t)| t == "Privacy"));
        let privacy = crate::settings::rows_of("privacy");
        assert!(!privacy.is_empty());
        assert!(privacy.iter().all(|(_, rows)| !rows.is_empty()));
        // A row carries what the page drew: a title, its line, and whether
        // it is a switch.
        let all: Vec<_> = privacy.iter().flat_map(|(_, r)| r.clone()).collect();
        assert!(all.iter().any(|r| r.switch));
        assert!(all.iter().all(|r| !r.title.is_empty()));
    }
}
