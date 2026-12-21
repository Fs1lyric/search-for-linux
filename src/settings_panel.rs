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

thread_local! {
    /// Each panel's Find a setting field, for ⌘F (Browser.settingsFind).
    static FIELDS: RefCell<Vec<gtk::glib::WeakRef<gtk::SearchEntry>>> = const { RefCell::new(Vec::new()) };
}

/// ⌘F on the Settings tab: its Find a setting field takes the keys. False
/// if no panel is on screen.
pub fn focus_find(stage: &gtk::Overlay) -> bool {
    FIELDS.with(|f| {
        let mut f = f.borrow_mut();
        f.retain(|w| w.upgrade().is_some());
        match f
            .iter()
            .filter_map(|w| w.upgrade())
            .find(|e| e.is_mapped() && e.root() == stage.root())
        {
            Some(e) => {
                e.grab_focus();
                true
            }
            None => false,
        }
    })
}

/// How long a row found and opened stays lit (Settings.swift: 1.4 s, then
/// Motion.quick back to clear).
const LIT_MS: u64 = 1400;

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
    // SettingsPanel.rail, and the rail's own padding of 8.
    nav.set_size_request(196, -1);
    let held = gtk::ScrolledWindow::new();
    held.set_policy(gtk::PolicyType::Never, gtk::PolicyType::Automatic);
    held.set_hexpand(true);
    held.set_vexpand(true);
    let body = gtk::Box::new(gtk::Orientation::Vertical, 0);
    held.set_child(Some(&body));
    // Upstream draws the chosen page's white as one rounded rect that
    // slides to the row you pick (PageRow's `matchedGeometryEffect`), not a
    // background that turns on in one row and off in another.
    let white = crate::chosen::Chosen::around(&nav, "settings-chosen");
    // The rail's own wash goes on the holder: the rows are drawn over the
    // white, so a background on them would hide it.
    white.holder.add_css_class("settings-rail");
    root.append(&white.holder);
    root.append(&held);

    // The rail's head: its title, then Find a setting (Settings.swift
    // `pages`, FindField). Escape empties it.
    let title = gtk::Label::new(Some("Settings"));
    title.add_css_class("settings-rail-title");
    title.set_xalign(0.0);
    nav.append(&title);
    let field = plate::hunt("Find a setting");
    field.add_css_class("settings-find");
    field.set_margin_bottom(10);
    field.connect_stop_search(|e| e.set_text(""));
    let find = gtk::Overlay::new();
    find.set_child(Some(&field));
    let hint = gtk::Label::new(Some("⌘F"));
    hint.set_halign(gtk::Align::End);
    hint.set_margin_end(9);
    hint.set_margin_bottom(10);
    hint.set_can_target(false);
    hint.add_css_class("plate-detail");
    find.add_overlay(&hint);
    field.connect_changed(move |e| hint.set_visible(e.text().is_empty()));
    nav.append(&find);
    FIELDS.with(|f| f.borrow_mut().push(field.downgrade()));
    let query: Rc<RefCell<String>> = Rc::new(RefCell::new(String::new()));
    // The row found and opened, lit for a moment.
    let lit: Rc<RefCell<Option<String>>> = Rc::new(RefCell::new(None));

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
    // Each rail row's count of rows found, while finding.
    let counts: Rc<RefCell<Vec<(String, gtk::Label)>>> = Rc::new(RefCell::new(vec![]));
    // Where the white stands, and how it gets there: the row's own place in
    // the rail, read after GTK has laid the rail out. None while finding.
    let place: Rc<dyn Fn()> = {
        let (white, buttons, showing) = (white.clone(), buttons.clone(), showing.clone());
        let query = query.clone();
        Rc::new(move || {
            if !query.borrow().trim().is_empty() {
                white.none();
                return;
            }
            let here = showing.borrow().clone();
            match buttons.borrow().iter().find(|(id, _)| *id == here) {
                Some((_, button)) => white.at(button, crate::design::motion::rail_curve()),
                None => white.none(),
            }
        })
    };
    for (id, title) in &pages {
        // PageRow: the page's icon, then its title, 9 apart and leading,
        // not a word in the middle of the rail.
        let b = gtk::Button::new();
        b.add_css_class("settings-page");
        let row = gtk::Box::new(gtk::Orientation::Horizontal, 9);
        let icon = gtk::Image::from_icon_name(
            settings::Page::named(id).map_or("emblem-system-symbolic", |p| p.icon()),
        );
        icon.set_pixel_size(16);
        icon.add_css_class("settings-page-icon");
        row.append(&icon);
        let label = gtk::Label::new(Some(title));
        label.set_xalign(0.0);
        label.set_ellipsize(gtk::pango::EllipsizeMode::End);
        label.add_css_class("settings-page-title");
        label.set_hexpand(true);
        row.append(&label);
        // While finding: how many rows of this page match.
        let count = gtk::Label::new(None);
        count.add_css_class("settings-count");
        count.set_visible(false);
        row.append(&count);
        counts.borrow_mut().push((id.clone(), count));
        b.set_child(Some(&row));
        let (chosen, showing, redraw) = (id.clone(), showing.clone(), redraw.clone());
        let (browser, root) = (browser.clone(), root.clone());
        let slide = place.clone();
        let (query, field) = (query.clone(), field.clone());
        b.connect_clicked(move |_| {
            *showing.borrow_mut() = chosen.clone();
            // Picked while finding: the field empties, and the page is
            // drawn as that does.
            if !query.borrow().is_empty() {
                query.borrow_mut().clear();
                field.set_text("");
            }
            redraw();
            slide();
            // Where it is now, said in the address as well as on screen
            // (Browser.settingsMoved): the field reads
            // `search://settings/privacy`, and the tab comes back on that
            // section next time rather than on the first one. The url the
            // stage keeps against the drawn panel moves with it, so the
            // panel that moved itself is not thrown away and drawn again.
            let url = crate::internal_pages::InternalPage::new(
                crate::internal_pages::Kind::Settings,
                Some(&chosen),
            )
            .url();
            // The stage holds the panel in a ScrolledWindow, through a
            // Viewport: each of them carries the url (stage.rs `stale`).
            let mut at = Some(root.clone().upcast::<gtk::Widget>());
            while let Some(w) = at {
                w.set_widget_name(&url);
                if w.is::<gtk::ScrolledWindow>() {
                    break;
                }
                at = w.parent();
            }
            if let Some(tab) = browser.page_tab(crate::internal_pages::Kind::Settings) {
                tab.moved_to(&url);
            }
            browser.save_soon();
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
        let (query, counts, lit, held) = (query.clone(), counts.clone(), lit.clone(), held.clone());
        let redraw = redraw.clone();
        Rc::new(move || {
            let here = showing.borrow().clone();
            let typed = query.borrow().trim().to_string();
            let hits = if typed.is_empty() {
                Vec::new()
            } else {
                settings::find(&typed)
            };
            let per_page = settings::counts(&hits);
            for (id, b) in buttons.borrow().iter() {
                if *id == here && typed.is_empty() {
                    b.add_css_class("on");
                } else {
                    b.remove_css_class("on");
                }
                let n = per_page.get(id).copied().unwrap_or(0);
                b.set_opacity(if !typed.is_empty() && n == 0 {
                    0.4
                } else {
                    1.0
                });
            }
            for (id, label) in counts.borrow().iter() {
                let n = per_page.get(id).copied().unwrap_or(0);
                label.set_text(&n.to_string());
                label.set_visible(!typed.is_empty() && n > 0);
            }
            while let Some(c) = body.first_child() {
                body.remove(&c);
            }
            if !typed.is_empty() {
                body.append(&results(&hits, &browser, &buttons, &lit, redraw.clone()));
                return;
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
                    let l = line(row, &browser, redraw.clone());
                    if lit.borrow().as_deref() == Some(row.id.as_str()) {
                        light(&l, &held);
                        *lit.borrow_mut() = None;
                    }
                    card.append(&l);
                    // Under "Block ads and trackers": the sites it's off
                    // for and your own filters (ShieldSettings).
                    if row.id == "shield" {
                        crate::shield_settings::under(&card, redraw.clone());
                    }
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
            // Settings › Extensions: adding one, and the installed list
            // (ExtensionsUI.swift).
            if here == "extensions" {
                column.append(&crate::extensions_ui::section(&browser));
            }
            let tail = gtk::Box::new(gtk::Orientation::Vertical, 0);
            tail.set_size_request(-1, 100);
            column.append(&tail);
            body.append(&column);
        })
    };
    *draw.borrow_mut() = Some(paint.clone());
    paint();
    {
        let (query, redraw, place) = (query.clone(), redraw.clone(), place.clone());
        field.connect_changed(move |e| {
            let text = e.text().to_string();
            if *query.borrow() == text {
                return;
            }
            *query.borrow_mut() = text;
            redraw();
            place();
        });
    }
    {
        // Nothing is laid out until the rail is on screen, so the white takes
        // its first place there rather than here.
        let place = place.clone();
        nav.connect_map(move |nav| {
            let (place, nav) = (place.clone(), nav.clone());
            gtk::glib::idle_add_local_once(move || {
                let _ = &nav;
                place();
            });
        });
    }
    root.upcast()
}

// Settings.swift:416–422. SettingsIndex.find already orders by page and group.
fn result_groups(hits: &[settings::Hit]) -> (Vec<Vec<&settings::Hit>>, Vec<&settings::Hit>) {
    let (found, always): (Vec<&settings::Hit>, Vec<&settings::Hit>) =
        hits.iter().partition(|h| !h.note);
    let mut groups: Vec<Vec<&settings::Hit>> = Vec::new();
    for h in found {
        match groups.last_mut() {
            Some(g) if g[0].group == h.group => g.push(h),
            _ => groups.push(vec![h]),
        }
    }
    (groups, always)
}

/// What the find field found (Settings.swift `results`): under a head
/// naming the page and the group, the rows themselves, switches and all;
/// what is always on and has nothing to set after them, apart.
fn results(
    hits: &[settings::Hit],
    browser: &crate::browser::BrowserRef,
    buttons: &Rc<RefCell<Vec<(String, gtk::Button)>>>,
    lit: &Rc<RefCell<Option<String>>>,
    redraw: impl Fn() + Clone + 'static,
) -> gtk::Box {
    let column = gtk::Box::new(gtk::Orientation::Vertical, 0);
    column.add_css_class("settings-body");
    column.set_halign(gtk::Align::Center);
    column.set_width_request(640);
    column.set_margin_top(44);
    if hits.is_empty() {
        let card = plate::card();
        card.append(&plate::line(
            "No setting called that. Try other words, like dark, tabs or video",
            None,
            None,
        ));
        column.append(&card);
    }
    let (groups, always) = result_groups(hits);
    let mut first = true;
    for group in groups {
        let lead = group[0];
        let words = format!(
            "{}  ›  {}",
            settings::page_title_of(&lead.page),
            lead.group_title
        )
        .to_uppercase();
        let head = gtk::Button::new();
        head.add_css_class("settings-found-head");
        let row = gtk::Box::new(gtk::Orientation::Horizontal, 6);
        let l = gtk::Label::new(Some(&words));
        l.set_xalign(0.0);
        row.append(&l);
        let arrow = gtk::Label::new(Some("→"));
        arrow.add_css_class("settings-found-arrow");
        row.append(&arrow);
        head.set_child(Some(&row));
        head.set_halign(gtk::Align::Start);
        head.set_tooltip_text(Some(&format!(
            "Open {} at {}",
            settings::page_title_of(&lead.page),
            lead.group_title
        )));
        head.set_margin_top(if first { 0 } else { 18 });
        head.set_margin_bottom(8);
        first = false;
        let (page, light_id) = (
            lead.page.clone(),
            (!lead.find_only).then(|| lead.id.clone()),
        );
        let (buttons, lit) = (buttons.clone(), lit.clone());
        head.connect_clicked(move |_| {
            *lit.borrow_mut() = light_id.clone();
            if let Some((_, b)) = buttons.borrow().iter().find(|(id, _)| *id == page) {
                b.emit_clicked();
            }
        });
        column.append(&head);
        let card = plate::card();
        for (i, h) in group.iter().enumerate() {
            if i > 0 {
                card.append(&plate::rule(None));
            }
            card.append(&line(&h.row, browser, redraw.clone()));
        }
        column.append(&card);
    }
    if !always.is_empty() {
        let caption = plate::caption("ALWAYS ON, NOTHING TO SET");
        caption.set_margin_top(18);
        caption.set_margin_bottom(8);
        column.append(&caption);
        let card = plate::card();
        for (i, h) in always.iter().enumerate() {
            if i > 0 {
                card.append(&plate::rule(None));
            }
            card.append(&plate::line(
                &h.row.title,
                Some(&h.row.detail).filter(|d| !d.is_empty()).map(|x| &**x),
                None,
            ));
        }
        column.append(&card);
    }
    let tail = gtk::Box::new(gtk::Orientation::Vertical, 0);
    tail.set_size_request(-1, 100);
    column.append(&tail);
    column
}

/// The row found and opened: lit, scrolled to, and back to clear after a
/// moment on Motion.quick (the CSS transition on `.plate-line`).
fn light(row: &gtk::Box, held: &gtk::ScrolledWindow) {
    row.add_css_class("lit");
    let held = held.clone();
    row.add_tick_callback(move |r, _| {
        if r.height() == 0 {
            return gtk::glib::ControlFlow::Continue;
        }
        let Some(inside) = held.child() else {
            return gtk::glib::ControlFlow::Break;
        };
        if let Some(p) = r.compute_point(&inside, &gtk::graphene::Point::zero()) {
            let adj = held.vadjustment();
            let want = (f64::from(p.y()) - adj.page_size() / 3.0).max(0.0);
            adj.set_value(want.min(adj.upper() - adj.page_size()));
        }
        gtk::glib::ControlFlow::Break
    });
    let r = row.downgrade();
    gtk::glib::timeout_add_local_once(std::time::Duration::from_millis(LIT_MS), move || {
        if let Some(r) = r.upgrade() {
            r.remove_css_class("lit");
        }
    });
}

/// The ⓘ beside a row's title and what it opens under the row's line,
/// fading in and out on Motion.quick (SettingRow's `more`).
fn more(line: &gtk::Box, title: &str, more: &str) {
    let Some(words) = line
        .first_child()
        .and_then(|w| w.downcast::<gtk::Box>().ok())
    else {
        return;
    };
    let Some(t) = words.first_child() else { return };
    words.remove(&t);
    let top = gtk::Box::new(gtk::Orientation::Horizontal, 5);
    top.append(&t);
    let info = gtk::Button::from_icon_name("help-about-symbolic");
    info.add_css_class("settings-more");
    info.set_valign(gtk::Align::Center);
    info.set_tooltip_text(Some(more));
    info.update_property(&[gtk::accessible::Property::Label(&format!(
        "More about {title}"
    ))]);
    top.append(&info);
    words.prepend(&top);
    let text = gtk::Label::new(Some(more));
    text.set_xalign(0.0);
    text.set_wrap(true);
    text.set_max_width_chars(1);
    text.add_css_class("plate-detail");
    text.set_margin_top(3);
    text.set_visible(false);
    words.append(&text);
    info.connect_clicked(move |b| {
        let open = !b.has_css_class("open");
        if open {
            b.add_css_class("open");
        } else {
            b.remove_css_class("open");
        }
        crate::motion_run::fade_visible(&text, open, crate::design::motion::quick_curve());
    });
}

/// The page a rail row stands for, read off the row itself: its button
/// holds an icon and a label rather than a label of its own.
pub fn rail_title(button: &gtk::Button) -> Option<String> {
    let mut child = button.child()?.first_child();
    while let Some(widget) = child {
        if let Some(label) = widget.downcast_ref::<gtk::Label>() {
            return Some(label.text().to_string());
        }
        child = widget.next_sibling();
    }
    None
}

// Settings.swift:1393–1505, Pictures and LayoutPicture.
fn picture(title: &str, on: bool, pick: impl Fn() + 'static) -> gtk::Button {
    let button = gtk::Button::new();
    button.add_css_class("setting-picture");
    let stack = gtk::Box::new(gtk::Orientation::Vertical, 6);
    let miniature = gtk::Fixed::new();
    miniature.set_size_request(76, 50);
    miniature.set_halign(gtk::Align::Center);
    miniature.add_css_class("miniature");
    if on {
        button.add_css_class("picked");
    }
    button.update_state(&[gtk::accessible::State::Selected(Some(on))]);
    let block = |x: i32, y: i32, w, h, class| {
        let rect = gtk::Box::new(gtk::Orientation::Horizontal, 0);
        rect.set_size_request(w, h);
        rect.add_css_class(class);
        miniature.put(&rect, x as f64, y as f64);
    };
    let (x, y, width) = match title {
        "Top" => (5, 13, 66),
        "Right" => (5, 5, 44),
        "Icons only" => (17, 5, 54),
        _ => (27, 5, 44),
    };
    let card = matches!(title, "As a card" | "Edge to edge");
    if title == "Edge to edge" {
        block(0, 0, 76, 50, "paper");
        block(22, 0, 1, 50, "text-line");
    } else {
        block(x, y, width, 45 - y, "paper");
    }
    if !card {
        for (i, w) in [22, 30, 26].into_iter().enumerate() {
            block(x + 5, y + 5 + i as i32 * 5, w, 3, "text-line");
        }
    }
    for i in 0..3 {
        let class = if i == 0 { "lit-tab" } else { "tab-mark" };
        if !card && title != "Right" {
            let (x, y) = if title == "Icons only" {
                (7, 5 + i * 4)
            } else {
                (5 + i * 4, 5)
            };
            block(x, y, 3, 3, "tab-mark");
        }
        match title {
            "As a card" | "Edge to edge" => {
                block(5, 8 + i * 7, if i == 2 { 11 } else { 15 }, 4, class)
            }
            "Top" => block(20 + i * 17, 5, if i == 2 { 10 } else { 14 }, 4, class),
            "Icons only" => block(6, 19 + i * 9, 6, 6, class),
            _ => block(
                if title == "Right" { 53 } else { 5 },
                11 + i * 7,
                if i == 2 { 12 } else { 16 },
                4,
                class,
            ),
        }
    }
    stack.append(&miniature);
    stack.append(&gtk::Label::new(Some(title)));
    button.set_child(Some(&stack));
    button.connect_clicked(move |_| pick());
    button
}

// Settings.swift:1624–1636. The ticks say shown, the stored keys say hidden.
fn ticks(items: &[(&str, &'static str)]) -> gtk::Widget {
    let ticks = gtk::Box::new(gtk::Orientation::Horizontal, 14);
    for &(title, key) in items {
        let tick = gtk::CheckButton::with_label(title);
        tick.set_active(!prefs::with(|p| p.bool_by_key(key).unwrap_or(false)));
        tick.connect_toggled(move |b| {
            prefs::with(|p| p.set_bool_by_key(key, !b.is_active()));
        });
        ticks.append(&tick);
    }
    ticks.upcast()
}

/// One row: its title, what it says under, and the switch, menu or button
/// at the end.
fn line(
    row: &settings::Row,
    browser: &crate::browser::BrowserRef,
    redraw: impl Fn() + Clone + 'static,
) -> gtk::Box {
    let control: Option<gtk::Widget> = if row.id == "tabs.layout" {
        use settings::TabsLayout::*;
        let pictures = gtk::Box::new(gtk::Orientation::Horizontal, 14);
        for (layout, title) in [
            (Top, "Top"),
            (Left, "Left"),
            (Right, "Right"),
            (Icons, "Icons only"),
        ] {
            let again = redraw.clone();
            pictures.append(&picture(
                title,
                settings::tabs_layout() == layout,
                move || {
                    settings::set_tabs_layout(layout);
                    again();
                },
            ));
        }
        return wide_line(row, pictures.upcast(), None);
    } else if row.id == "layout.cards" {
        let pictures = gtk::Box::new(gtk::Orientation::Horizontal, 14);
        for (card, title) in [(true, "As a card"), (false, "Edge to edge")] {
            let again = redraw.clone();
            pictures.append(&picture(
                title,
                prefs::with(|p| p.cards()) == card,
                move || {
                    prefs::with(|p| p.set_cards(card));
                    again();
                },
            ));
        }
        return wide_line(row, pictures.upcast(), None);
    } else if row.id == "helm.shown" {
        return wide_line(
            row,
            ticks(&[
                ("Back", "helm.back.hidden"),
                ("Forward", "helm.forward.hidden"),
                ("Reload", "helm.reload.hidden"),
            ]),
            None,
        );
    } else if row.id == "foot.shown" {
        return wide_line(
            row,
            ticks(&[
                ("Extensions", "foot.extensions.hidden"),
                ("Bookmarks", "foot.bookmarks.hidden"),
                ("Profile", "foot.profile.hidden"),
            ]),
            None,
        );
    } else if row.id == "arc.setup" {
        let undo = settings::like_arc_undoable();
        if !undo && settings::looks_like_arc() {
            Some(plate::foot_text("Set up", true).upcast())
        } else {
            let action = gtk::Button::with_label(if undo { "Undo" } else { "Set Up" });
            let browser = browser.clone();
            action.connect_clicked(move |_| {
                // Each changed preference travels through the same chrome watchers.
                if undo {
                    settings::like_arc_undo();
                    browser.announce("Put back as it was");
                } else {
                    let changes = settings::like_arc_set_up();
                    browser.announce(&settings::like_arc_said(&changes));
                }
                redraw();
            });
            Some(action.upcast())
        }
    } else if row.switch {
        match prefs::with(|p| p.bool_by_key(&row.id)) {
            Some(on) => {
                // Upstream's own Switch: an ink capsule whose knob settles
                // across (Settings.swift's `Switch`).
                let key = row.id.clone();
                let s = crate::switch::switch(on, move |on| {
                    prefs::with(|p| p.set_bool_by_key(&key, on));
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
    } else if let Some(seg) = settings::segmented_of(&row.id) {
        // Upstream draws these as its own Segmented, whose white slides to
        // the word you pick (Settings.swift's `case "glyph"`,
        // `"address.width"`, `"tabs.sleep"`, `"float.own"`).
        let titles: Vec<String> = seg.options.iter().map(|(_, t)| t.clone()).collect();
        let raws: Vec<String> = seg.options.iter().map(|(r, _)| r.clone()).collect();
        let again = redraw.clone();
        let id = row.id.clone();
        let control = crate::segmented::segmented(
            &format!("settings.{}", row.id),
            &titles,
            seg.now,
            seg.wide,
            move |i| {
                let Some(raw) = raws.get(i) else { return };
                settings::set_segmented(&id, raw);
                again();
            },
        );
        if seg.wide {
            return wide_line(row, control, seg.note.as_deref());
        }
        Some(control)
    } else if let Some(said) = settings::one_sided(&row.id) {
        // The Mac's other side went with it (DROPPED.md): say which side
        // this is rather than offer a choice of one.
        Some(plate::foot_text(said, true).upcast())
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
    let l = plate::line(
        &row.title,
        Some(&row.detail).filter(|d| !d.is_empty()).map(|x| &**x),
        control.as_ref(),
    );
    if let Some(m) = row.more.as_deref() {
        more(&l, &row.title, m);
    }
    l
}

/// A row whose control has the width to itself (upstream's `wide`): the
/// control under the words, at most 340 across, and its line under that.
fn wide_line(row: &settings::Row, control: gtk::Widget, note: Option<&str>) -> gtk::Box {
    let line = plate::line(
        &row.title,
        Some(&row.detail).filter(|d| !d.is_empty()).map(|x| &**x),
        None,
    );
    if let Some(m) = row.more.as_deref() {
        more(&line, &row.title, m);
    }
    if let Some(words) = line
        .first_child()
        .and_then(|w| w.downcast::<gtk::Box>().ok())
    {
        let under = gtk::Box::new(gtk::Orientation::Vertical, 7);
        under.set_margin_top(7);
        control.set_size_request(340, -1);
        control.set_halign(gtk::Align::Start);
        under.append(&control);
        if let Some(note) = note {
            let l = plate::foot_text(note, false);
            l.set_xalign(0.0);
            under.append(&l);
        }
        words.append(&under);
    }
    line
}

#[cfg(test)]
mod tests {
    #[test]
    fn result_groups_preserve_index_order_and_separate_notes() {
        for query in [" \t", "tabs", "a"] {
            let hits = crate::settings::find(query);
            let (groups, notes) = super::result_groups(&hits);
            let ids = groups.iter().flatten().map(|h| &h.id).collect::<Vec<_>>();
            assert_eq!(
                ids,
                hits.iter()
                    .filter(|h| !h.note)
                    .map(|h| &h.id)
                    .collect::<Vec<_>>()
            );
            assert_eq!(notes.len(), hits.iter().filter(|h| h.note).count());
            assert!(
                groups
                    .iter()
                    .all(|g| !g.is_empty() && g.iter().all(|h| h.group == g[0].group))
            );
            assert!(groups.windows(2).all(|w| w[0][0].group != w[1][0].group));
            if query.trim().is_empty() {
                assert!(groups.is_empty() && notes.is_empty());
            }
        }
    }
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

#[cfg(test)]
mod section_navigation_tests {
    #[test]
    fn chrome_controls_are_present() {
        crate::move_picked::tests::on_webkit(|| {
            let browser = crate::browser::Browser::new("test-controls");
            for (id, count) in [
                ("tabs.layout", 4),
                ("layout.cards", 2),
                ("helm.shown", 3),
                ("foot.shown", 3),
                ("arc.setup", 1),
            ] {
                let row = settings::Row {
                    id: id.into(),
                    title: id.into(),
                    detail: String::new(),
                    switch: false,
                    more: None,
                };
                let widget = line(&row, &browser, || {});
                fn controls(w: &gtk::Widget) -> usize {
                    if w.is::<gtk::Button>() || w.is::<gtk::CheckButton>() {
                        return 1;
                    }
                    let mut n = 0;
                    let mut child = w.first_child();
                    while let Some(c) = child {
                        n += controls(&c);
                        child = c.next_sibling();
                    }
                    n
                }
                assert_eq!(controls(widget.upcast_ref()), count, "{id}");
            }
        });
    }
    use super::*;

    #[test]
    fn choosing_a_section_updates_the_settings_tab_and_session_entry() {
        crate::move_picked::tests::on_webkit(|| {
            use crate::internal_pages::{InternalPage, Kind};

            let browser = crate::browser::Browser::new("test-settings-section");
            let tab = browser.show_page(&InternalPage::new(Kind::Settings, Some("general")));
            let panel = panel(&browser, Some(Page::General));
            // The rail is an overlay now — the white that slides under the
            // rows is its child, the rows are over it.
            let nav = panel.first_child().unwrap().last_child().unwrap();
            let title = nav.first_child().unwrap();
            assert_eq!(
                title.downcast_ref::<gtk::Label>().unwrap().text(),
                "Settings"
            );
            let find = title
                .next_sibling()
                .unwrap()
                .downcast::<gtk::Overlay>()
                .unwrap();
            assert!(find.child().unwrap().is::<gtk::SearchEntry>());
            let mut child = find.next_sibling();
            while let Some(widget) = child {
                let button = widget.clone().downcast::<gtk::Button>().unwrap();
                if rail_title(&button).as_deref() == Some(Page::Privacy.title()) {
                    button.emit_clicked();
                    assert_eq!(tab.address().as_deref(), Some("search://settings/privacy"));
                    let restored =
                        crate::tab::Tab::from_entry(&tab.entry(), "test-settings-section");
                    assert_eq!(
                        restored.page(),
                        Some(InternalPage::new(Kind::Settings, Some("privacy")))
                    );
                    return;
                }
                child = widget.next_sibling();
            }
            panic!("Privacy section is missing");
        });
    }
}
