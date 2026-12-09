//! Port of Recall.swift (the native panels): When, HistoryPanel and
//! DownloadsPanel. Everywhere you have been, and everything you have kept.
//! Two lists in the same white-and-hairline panel as the rest, and in both
//! cases the point is as much being able to remove a line as to read one.
//! (Recall.swift's other pieces, the page recall itself, are Part 2's.)

use crate::plate;
use gtk::glib;
use gtk::prelude::*;
use std::cell::{Cell, RefCell};
use std::rc::Rc;

pub mod when {
    //! Upstream's `When`: how a date is said in these lists.
    use gtk::glib;

    pub fn local(t2001: f64) -> Option<glib::DateTime> {
        glib::DateTime::from_unix_local((t2001 + crate::session::REFERENCE).floor() as i64).ok()
    }

    /// "5 min. ago", as RelativeDateTimeFormatter's abbreviated style.
    pub fn said(t2001: f64) -> String {
        said_at(t2001, crate::session::now())
    }

    pub fn said_at(t2001: f64, now: f64) -> String {
        let ago = (now - t2001).max(0.0);
        let n = |unit: f64| (ago / unit).floor() as i64;
        if ago < 1.0 {
            "now".into()
        } else if ago < 60.0 {
            format!("{} sec. ago", n(1.0))
        } else if ago < 3600.0 {
            format!("{} min. ago", n(60.0))
        } else if ago < 86_400.0 {
            format!("{} hr. ago", n(3600.0))
        } else if ago < 7.0 * 86_400.0 {
            let d = n(86_400.0);
            format!("{d} day{} ago", if d == 1 { "" } else { "s" })
        } else if ago < 30.0 * 86_400.0 {
            format!("{} wk. ago", n(7.0 * 86_400.0))
        } else if ago < 365.0 * 86_400.0 {
            format!("{} mo. ago", n(30.0 * 86_400.0))
        } else {
            format!("{} yr. ago", n(365.0 * 86_400.0))
        }
    }

    /// The time of day. Once a list is grouped by day, that is all a row needs.
    pub fn clock(t2001: f64) -> String {
        local(t2001)
            .and_then(|d| d.format("%H:%M").ok())
            .map(|s| s.to_string())
            .unwrap_or_default()
    }

    pub fn day(t2001: f64) -> String {
        let (Some(day), Ok(today)) = (local(t2001), glib::DateTime::now_local()) else {
            return String::new();
        };
        let same = |a: &glib::DateTime, b: &glib::DateTime| a.ymd() == b.ymd();
        if same(&day, &today) {
            return "Today".into();
        }
        if today.add_days(-1).is_ok_and(|y| same(&day, &y)) {
            return "Yesterday".into();
        }
        day.format("%-d %B")
            .map(|s| s.to_string())
            .unwrap_or_default()
    }

    pub fn start_of_day(t2001: f64) -> Option<(i32, i32, i32)> {
        local(t2001).map(|d| d.ymd())
    }
}

fn clear(b: &gtk::Box) {
    while let Some(c) = b.first_child() {
        b.remove(&c);
    }
}

fn spacer() -> gtk::Box {
    let s = gtk::Box::new(gtk::Orientation::Horizontal, 0);
    s.set_hexpand(true);
    s
}

/// A row that shows its quick actions only under the pointer, and puts its
/// resting text back when the pointer leaves.
fn hover_swap(row: &gtk::Box, rest: Option<&gtk::Widget>, hovered: &[gtk::Widget]) {
    for h in hovered {
        h.set_visible(false);
    }
    let motion = gtk::EventControllerMotion::new();
    let (rest2, hovered2, row2) = (rest.cloned(), hovered.to_vec(), row.clone());
    motion.connect_enter(move |_, _, _| {
        row2.add_css_class("hovering");
        if let Some(r) = &rest2 {
            r.set_visible(false);
        }
        for h in &hovered2 {
            h.set_visible(true);
        }
    });
    let (rest3, hovered3, row3) = (rest.cloned(), hovered.to_vec(), row.clone());
    motion.connect_leave(move |_| {
        row3.remove_css_class("hovering");
        if let Some(r) = &rest3 {
            r.set_visible(true);
        }
        for h in &hovered3 {
            h.set_visible(false);
        }
    });
    row.add_controller(motion);
}

fn copy_address_menu(row: &gtk::Box, address: Option<String>) {
    let Some(address) = address else { return };
    let click = gtk::GestureClick::new();
    click.set_button(3);
    let row2 = row.clone();
    click.connect_pressed(move |_, _, x, y| {
        let menu = gtk::gio::Menu::new();
        menu.append(Some("Copy Address"), Some("recall.copy"));
        let group = gtk::gio::SimpleActionGroup::new();
        let a = gtk::gio::SimpleAction::new("copy", None);
        let address = address.clone();
        a.connect_activate(move |_, _| {
            if let Some(d) = gtk::gdk::Display::default() {
                d.clipboard().set_text(&address);
            }
        });
        group.add_action(&a);
        row2.insert_action_group("recall", Some(&group));
        let pop = gtk::PopoverMenu::from_model(Some(&menu));
        pop.set_parent(&row2);
        pop.set_has_arrow(false);
        pop.set_pointing_to(Some(&gtk::gdk::Rectangle::new(x as i32, y as i32, 1, 1)));
        pop.connect_closed(|p| p.unparent());
        pop.popup();
    });
    row.add_controller(click);
}

fn words(title: &str, detail: &str, faint: bool, middle: bool) -> gtk::Box {
    let words = gtk::Box::new(gtk::Orientation::Vertical, 2);
    words.set_hexpand(true);
    words.set_valign(gtk::Align::Center);
    let t = gtk::Label::new(Some(title));
    t.set_xalign(0.0);
    t.set_ellipsize(if middle {
        gtk::pango::EllipsizeMode::Middle
    } else {
        gtk::pango::EllipsizeMode::End
    });
    t.add_css_class(if faint { "plate-faint" } else { "plate-ink" });
    let d = gtk::Label::new(Some(detail));
    d.set_xalign(0.0);
    d.set_ellipsize(gtk::pango::EllipsizeMode::Middle);
    d.add_css_class("plate-detail");
    words.append(&t);
    words.append(&d);
    words
}

fn icon(name: &str, faint: bool) -> gtk::Image {
    let i = gtk::Image::from_icon_name(name);
    i.set_pixel_size(14);
    i.set_size_request(18, -1);
    i.add_css_class(if faint { "plate-faint" } else { "plate-muted" });
    i
}

// MARK: - History

/// One line of the list: a day's name, or a page under it.
pub enum Listed {
    Day(String),
    Trace {
        trace: crate::history::Trace,
        first: bool,
        last: bool,
    },
}

/// The list as drawn: each day's name, then its pages, newest day first.
pub fn lines(traces: &[crate::history::Trace]) -> Vec<Listed> {
    let mut days: Vec<((i32, i32, i32), Vec<&crate::history::Trace>)> = Vec::new();
    for t in traces {
        let key = when::start_of_day(t.last).unwrap_or((0, 0, 0));
        match days.iter_mut().find(|(k, _)| *k == key) {
            Some((_, v)) => v.push(t),
            None => days.push((key, vec![t])),
        }
    }
    days.sort_by(|a, b| b.0.cmp(&a.0));
    let mut made = Vec::new();
    for (_, mut rows) in days {
        rows.sort_by(|a, b| b.last.total_cmp(&a.last));
        made.push(Listed::Day(when::day(rows[0].last)));
        let n = rows.len();
        for (index, trace) in rows.into_iter().enumerate() {
            made.push(Listed::Trace {
                trace: trace.clone(),
                first: index == 0,
                last: index == n - 1,
            });
        }
    }
    made
}

/// Which history a Clear… takes: (space, name). None but in a window whose
/// spaces keep histories apart; the port keeps one history until
/// Spaces.history comes (Part 1), so there is nothing to choose between.
pub fn history_scopes(_browser: &crate::browser::BrowserRef) -> Vec<(String, String)> {
    Vec::new()
}

/// Browser.clearHistory(in:): everywhere you have been, and what lists it.
pub fn clear_history(_space: Option<&str>) {
    crate::history::with(|h| h.forget_all());
    // The tabs Search closed by itself are pages you have been to.
    crate::archive::Archive::of(crate::archive::PERSONAL)
        .borrow_mut()
        .clear();
    // The sites' icons are a list of where you have been, too, and so are
    // the searches learned from sites visited (SiteSearch.swift).
    crate::icons::with(|f| f.forget_all());
    crate::site_search::forget();
    crate::loot::forget_download_addresses();
}

fn sessions() -> Vec<webkit6::NetworkSession> {
    let mut ids: Vec<String> = crate::spaces::read().into_iter().map(|s| s.id).collect();
    if ids.is_empty() {
        ids.push(crate::session::FIRST_SPACE.into());
    }
    ids.iter().map(|id| crate::web::session(id)).collect()
}

/// Browser.clearSites: every cookie and sign-in this profile's spaces keep.
pub fn clear_sites() {
    for s in sessions() {
        if let Some(data) = s.website_data_manager() {
            data.clear(
                webkit6::WebsiteDataTypes::ALL,
                glib::TimeSpan(0),
                None::<&gtk::gio::Cancellable>,
                |_| {},
            );
        }
    }
}

/// Browser.clearCache: only what was fetched to draw pages, not what
/// identifies you: the HTTP caches and the copies service workers keep.
pub fn clear_cache() {
    let types = webkit6::WebsiteDataTypes::DISK_CACHE
        | webkit6::WebsiteDataTypes::MEMORY_CACHE
        | webkit6::WebsiteDataTypes::OFFLINE_APPLICATION_CACHE
        | webkit6::WebsiteDataTypes::DOM_CACHE;
    for s in sessions() {
        if let Some(data) = s.website_data_manager() {
            data.clear(
                types,
                glib::TimeSpan(0),
                None::<&gtk::gio::Cancellable>,
                |_| {},
            );
        }
    }
}

thread_local! {
    /// History › Clear Browsing Data… asked for the next history panel to
    /// open on its sweeps (Browser.clearBrowsingData).
    static CLEARING_NEXT: Cell<bool> = const { Cell::new(false) };
}

/// The next history panel opens showing the sweeps.
pub fn clearing_next() {
    CLEARING_NEXT.with(|c| c.set(true));
}

pub fn history_panel(browser: &crate::browser::BrowserRef) -> gtk::Widget {
    let plate = Rc::new(plate::Plate::new("History", 600, true, || {}));
    let column = gtk::Box::new(gtk::Orientation::Vertical, 14);
    let hunt = plate::hunt("Search everywhere you have been");
    column.append(&hunt);
    let list = gtk::Box::new(gtk::Orientation::Vertical, 0);
    column.append(&list);
    plate.content.append(&column);

    // The foot: the count and Clear…, or the three sweeps.
    let counted = gtk::Box::new(gtk::Orientation::Horizontal, 0);
    counted.set_hexpand(true);
    let count = plate::foot_text("", false);
    counted.append(&count);
    counted.append(&spacer());
    let sweeps = gtk::Box::new(gtk::Orientation::Vertical, 10);
    sweeps.set_hexpand(true);
    // Opened by History › Clear Browsing Data… rather than by its own tab:
    // the sweeps are up from the first frame (Browser.recallMode .clearing).
    let asked = CLEARING_NEXT.with(|c| c.replace(false));
    let clearing = Rc::new(Cell::new(asked));
    // One gives way to the other on settle, the count fading out as the
    // sweeps fade in and the panel's height following (HistoryPanel's
    // `.animation(Motion.settle, value: clearing)`, the sweeps'
    // `.transition(.opacity)`).
    let foot = gtk::Stack::new();
    foot.set_hexpand(true);
    foot.set_hhomogeneous(false);
    foot.set_vhomogeneous(false);
    foot.set_interpolate_size(true);
    foot.set_transition_type(gtk::StackTransitionType::Crossfade);
    foot.add_named(&counted, Some("history"));
    foot.add_named(&sweeps, Some("clearing"));
    foot.set_visible_child_name(if asked { "clearing" } else { "history" });
    let show: Rc<dyn Fn(bool)> = {
        let foot = foot.clone();
        Rc::new(move |clearing: bool| {
            let light = crate::design::motion::light();
            let secs = crate::design::motion::settle(light).unwrap_or(0.0);
            foot.set_transition_duration((secs * 1000.0).round() as u32);
            foot.set_visible_child_name(if clearing { "clearing" } else { "history" });
        })
    };
    {
        let (show, clearing) = (show.clone(), clearing.clone());
        counted
            .clone()
            .append(&plate::pill("Clear…", false, move || {
                clearing.set(true);
                show(true);
            }));
    }
    plate.foot.append(&foot);
    plate.show_foot();

    let draw: Rc<RefCell<Option<Rc<dyn Fn()>>>> = Rc::new(RefCell::new(None));
    let redraw = {
        let draw = draw.clone();
        move || {
            if let Some(d) = draw.borrow().clone() {
                d()
            }
        }
    };

    // Three separate things, worded so nobody has to guess which one signs
    // them out of their bank.
    {
        let card = plate::card();
        let back = {
            let (show, clearing) = (show.clone(), clearing.clone());
            move || {
                clearing.set(false);
                show(false);
            }
        };
        let scopes = history_scopes(browser);
        let history_detail = "Everywhere you have been";
        let clear_history_pill = {
            let (back, redraw) = (back.clone(), redraw.clone());
            plate::pill("Clear", false, move || {
                clear_history(None);
                redraw();
                back();
            })
        };
        let _ = scopes;
        card.append(&plate::line(
            "History",
            Some(history_detail),
            Some(clear_history_pill.upcast_ref()),
        ));
        card.append(&plate::rule(None));
        card.append(&plate::line(
            "Cookies and sign-ins",
            Some("Signs you out of every site"),
            Some(plate::pill("Sign out of everything", false, clear_sites).upcast_ref()),
        ));
        card.append(&plate::rule(None));
        card.append(&plate::line(
            "Cache",
            Some("Only what was fetched to draw pages"),
            Some(plate::pill("Clear", false, clear_cache).upcast_ref()),
        ));
        sweeps.append(&card);
        let foot = gtk::Box::new(gtk::Orientation::Horizontal, 0);
        foot.append(&spacer());
        foot.append(&plate::pill("Back", false, back));
        sweeps.append(&foot);
    }

    let paint: Rc<dyn Fn()> = {
        let (list, hunt, count, browser) =
            (list.clone(), hunt.clone(), count.clone(), browser.clone());
        let redraw: Rc<dyn Fn()> = Rc::new(redraw.clone());
        Rc::new(move || {
            clear(&list);
            let typed = hunt.text().to_string();
            let traces = crate::history::with(|h| h.everything(&typed));
            count.set_text(&if traces.len() == 1 {
                "1 page".to_string()
            } else {
                format!("{} pages", traces.len())
            });
            if traces.is_empty() {
                let card = plate::card();
                card.append(&plate::nothing(if typed.is_empty() {
                    "Nothing yet."
                } else {
                    "Nothing matches."
                }));
                list.append(&card);
                return;
            }
            let mut card: Option<gtk::Box> = None;
            let mut first_day = true;
            // Drawn a screenful at a time would be upstream's LazyVStack; two
            // thousand rows is the most History lists here.
            for line in lines(&traces).into_iter().take(2000) {
                match line {
                    Listed::Day(day) => {
                        let c = plate::caption(&day);
                        c.set_margin_top(if first_day { 0 } else { 14 });
                        c.set_margin_bottom(6);
                        first_day = false;
                        list.append(&c);
                        let k = plate::card();
                        list.append(&k);
                        card = Some(k);
                    }
                    Listed::Trace { trace, first, .. } => {
                        let Some(k) = &card else { continue };
                        if !first {
                            k.append(&plate::rule(None));
                        }
                        k.append(&history_row(&browser, &trace, redraw.clone()));
                    }
                }
            }
        })
    };
    *draw.borrow_mut() = Some(paint.clone());
    paint();
    hunt.connect_search_changed({
        let paint = paint.clone();
        move |_| paint()
    });
    unsafe { plate.root.set_data("draw", paint) };
    hunt.grab_focus();
    plate.root.clone().upcast()
}

/// One line. A title, where it came from, and when: the three things you
/// scan for, in the order you scan them.
fn history_row(
    browser: &crate::browser::BrowserRef,
    trace: &crate::history::Trace,
    refresh: Rc<dyn Fn()>,
) -> gtk::Widget {
    let row = gtk::Box::new(gtk::Orientation::Horizontal, 12);
    row.add_css_class("plate-row");
    let letter = gtk::Label::new(Some(
        &trace
            .address
            .chars()
            .next()
            .map(|c| c.to_uppercase().to_string())
            .unwrap_or_else(|| "•".into()),
    ));
    letter.add_css_class("mark-letter");
    letter.set_size_request(16, 16);
    letter.set_valign(gtk::Align::Center);
    row.append(&letter);
    let site = crate::address::without_www(&trace.address);
    let title = if trace.title.is_empty() {
        site.clone()
    } else {
        trace.title.clone()
    };
    row.append(&words(&title, &site, false, false));
    let clock = gtk::Label::new(Some(&when::clock(trace.last)));
    clock.add_css_class("plate-detail");
    clock.add_css_class("numeric");
    row.append(&clock);
    let key = trace.key.clone();
    let remove = plate::quick("Remove", move || {
        crate::history::with(|h| h.forget(&key));
        let refresh = refresh.clone();
        glib::idle_add_local_once(move || refresh());
    });
    remove.add_css_class("destructive");
    row.append(&remove);
    hover_swap(&row, Some(clock.upcast_ref()), &[remove.upcast()]);
    let click = gtk::GestureClick::new();
    let (browser, url) = (browser.clone(), trace.url.clone());
    click.connect_released(move |_, _, _, _| {
        // In this tab, as Chrome's history does: Back returns here.
        let tab = browser
            .page_tab(crate::internal_pages::Kind::History)
            .or_else(|| browser.active());
        if let Some(t) = tab {
            t.go(&url);
        }
    });
    row.add_controller(click);
    row.upcast()
}

// MARK: - Downloads

/// The downloads list: in its tab (the plate), or `compact` under the
/// downloads button or in the side panel, with its own title line and
/// cross instead of the plate's.
pub fn downloads_panel(compact: bool, close: Option<Rc<dyn Fn()>>) -> gtk::Widget {
    let list = gtk::Box::new(gtk::Orientation::Vertical, 10);
    let root: gtk::Widget;
    let foot_words: Option<gtk::Label>;
    let clear_pill = plate::pill("Clear list", false, || {
        crate::loot::with(|l| l.forget_all())
    });
    let foot_line = gtk::Box::new(gtk::Orientation::Vertical, 0);
    if compact {
        let column = gtk::Box::new(gtk::Orientation::Vertical, 0);
        column.add_css_class("downloads-card");
        let head = gtk::Box::new(gtk::Orientation::Horizontal, 8);
        head.set_margin_start(12);
        head.set_margin_end(12);
        head.set_margin_top(8);
        head.set_margin_bottom(8);
        let title = gtk::Label::new(Some("Downloads"));
        title.add_css_class("downloads-title");
        head.append(&title);
        head.append(&spacer());
        let folder = gtk::Button::from_icon_name("folder-symbolic");
        folder.add_css_class("door");
        folder.set_tooltip_text(Some("Open the Downloads Folder"));
        folder.connect_clicked(|_| {
            let f = gtk::gio::File::for_path(crate::prefs::with(|p| p.downloads()));
            let _ = gtk::gio::AppInfo::launch_default_for_uri(
                &f.uri(),
                None::<&gtk::gio::AppLaunchContext>,
            );
        });
        head.append(&folder);
        if let Some(close) = close.clone() {
            let x = gtk::Button::from_icon_name("window-close-symbolic");
            x.add_css_class("door");
            x.set_tooltip_text(Some("Close"));
            x.connect_clicked(move |_| close());
            head.append(&x);
        }
        column.append(&head);
        column.append(&gtk::Separator::new(gtk::Orientation::Horizontal));
        let scroll = gtk::ScrolledWindow::new();
        scroll.set_hscrollbar_policy(gtk::PolicyType::Never);
        scroll.set_propagate_natural_height(true);
        scroll.set_vexpand(true);
        list.set_margin_start(12);
        list.set_margin_end(12);
        list.set_margin_top(12);
        list.set_margin_bottom(12);
        scroll.set_child(Some(&list));
        column.append(&scroll);
        foot_line.append(&gtk::Separator::new(gtk::Orientation::Horizontal));
        let foot = gtk::Box::new(gtk::Orientation::Horizontal, 0);
        foot.set_margin_start(12);
        foot.set_margin_end(12);
        foot.set_margin_top(8);
        foot.set_margin_bottom(8);
        foot.append(&spacer());
        foot.append(&clear_pill);
        foot_line.append(&foot);
        column.append(&foot_line);
        foot_words = None;
        root = column.upcast();
    } else {
        let plate = plate::Plate::new("Downloads", 560, true, move || {
            if let Some(c) = &close {
                c()
            }
        });
        plate.content.append(&list);
        let words = plate::foot_text("", false);
        plate.foot.append(&words);
        plate.foot.append(&spacer());
        plate.foot.append(&clear_pill);
        plate.show_foot();
        foot_words = Some(words);
        root = plate.root.clone().upcast();
    }

    let paint: Rc<dyn Fn()> = {
        let (list, clear_pill, foot_line) = (list.clone(), clear_pill.clone(), foot_line.clone());
        Rc::new(move || {
            clear(&list);
            let entries = crate::fetching::entries();
            let kept = crate::loot::with(|l| l.kept.clone());
            clear_pill.set_visible(!kept.is_empty());
            if compact {
                foot_line.set_visible(!kept.is_empty());
            }
            if let Some(w) = &foot_words {
                let folder = crate::prefs::with(|p| p.downloads());
                w.set_text(&if kept.is_empty() {
                    format!(
                        "Files land in {}",
                        folder
                            .file_name()
                            .map(|n| n.to_string_lossy().into_owned())
                            .unwrap_or_default()
                    )
                } else {
                    "Clearing the list leaves the files where they are".to_string()
                });
            }
            if entries.is_empty() && kept.is_empty() {
                let card = plate::card();
                card.append(&plate::nothing("Nothing downloaded yet."));
                list.append(&card);
                return;
            }
            if !entries.is_empty() {
                let group = gtk::Box::new(gtk::Orientation::Vertical, 6);
                group.append(&plate::caption("Current downloads"));
                let card = plate::card();
                for (i, e) in entries.iter().enumerate() {
                    if i > 0 {
                        card.append(&plate::rule(Some(0)));
                    }
                    card.append(&fetch_row(e));
                }
                group.append(&card);
                list.append(&group);
            }
            if !kept.is_empty() {
                let group = gtk::Box::new(gtk::Orientation::Vertical, 6);
                group.append(&plate::caption("Completed"));
                let card = plate::card();
                for (i, k) in kept.iter().enumerate() {
                    if i > 0 {
                        card.append(&plate::rule(Some(0)));
                    }
                    card.append(&kept_row(k));
                }
                group.append(&card);
                list.append(&group);
            }
        })
    };
    paint();
    // The list changing while the panel is up: drawn again, next turn.
    let pending = Rc::new(Cell::new(false));
    let weak = Rc::downgrade(&paint);
    let soon = move || {
        if pending.replace(true) {
            return;
        }
        let (weak, pending) = (weak.clone(), pending.clone());
        glib::idle_add_local_once(move || {
            pending.set(false);
            if let Some(p) = weak.upgrade() {
                p()
            }
        });
    };
    crate::loot::with({
        let soon = soon.clone();
        |l| l.on_change(soon)
    });
    crate::fetching::watch(soon);
    unsafe { root.set_data("draw", paint) };
    root
}

fn bytes(n: u64) -> String {
    glib::format_size(n).to_string()
}

fn fetch_row(entry: &Rc<crate::fetching::FetchEntry>) -> gtk::Widget {
    use crate::fetching::FetchState;
    let row = gtk::Box::new(gtk::Orientation::Horizontal, 12);
    row.add_css_class("plate-row");
    let failed = *entry.state.borrow() == FetchState::Failed;
    let i = icon(
        if failed {
            "dialog-error-symbolic"
        } else {
            "folder-download-symbolic"
        },
        false,
    );
    i.set_valign(gtk::Align::Start);
    i.set_margin_top(1);
    row.append(&i);
    let column = gtk::Box::new(gtk::Orientation::Vertical, 4);
    column.set_hexpand(true);
    let name = gtk::Label::new(Some(&entry.name.borrow()));
    name.set_xalign(0.0);
    name.set_ellipsize(gtk::pango::EllipsizeMode::Middle);
    name.add_css_class("plate-ink");
    column.append(&name);
    let status = gtk::Box::new(gtk::Orientation::Horizontal, 7);
    if let Some(fraction) = entry.fraction() {
        // Grey, as the ring in the chrome is.
        let bar = gtk::ProgressBar::new();
        bar.set_fraction(fraction.clamp(0.0, 1.0));
        bar.set_size_request(68, 3);
        bar.set_valign(gtk::Align::Center);
        bar.add_css_class("download-bar");
        status.append(&bar);
    }
    let received = bytes(entry.completed_bytes.get());
    let amount = if entry.total_bytes.get() > 0 {
        format!("{received} of {}", bytes(entry.total_bytes.get()))
    } else {
        format!("{received} downloaded")
    };
    let state = if failed { "Failed" } else { "Downloading" };
    let said = gtk::Label::new(Some(&format!("{state} · {amount}")));
    said.add_css_class("plate-detail");
    said.add_css_class("numeric");
    said.set_ellipsize(gtk::pango::EllipsizeMode::End);
    status.append(&said);
    column.append(&status);
    if failed {
        let why = gtk::Label::new(Some(
            entry
                .error_description
                .borrow()
                .as_deref()
                .unwrap_or("The download failed."),
        ));
        why.set_xalign(0.0);
        why.set_wrap(true);
        why.set_selectable(true);
        why.add_css_class("plate-detail");
        column.append(&why);
    }
    // Beside the text, the buttons left it a few letters wide; under it,
    // the name and status read whole.
    let controls = gtk::Box::new(gtk::Orientation::Horizontal, 4);
    controls.set_margin_top(4);
    let e = entry.clone();
    if failed {
        if entry.can_retry() {
            let e2 = entry.clone();
            let retry = plate::quick("Retry", move || crate::fetching::retry_download(&e2));
            retry.set_tooltip_text(Some("Start the download again from the beginning"));
            controls.append(&retry);
        }
        controls.append(&plate::quick("Remove", move || {
            crate::fetching::cancel_download(&e)
        }));
    } else {
        controls.append(&plate::quick("Cancel", move || {
            crate::fetching::cancel_download(&e)
        }));
    }
    column.append(&controls);
    row.append(&column);
    copy_address_menu(&row, entry.address.borrow().clone());
    row.upcast()
}

fn kept_row(keep: &crate::loot::Keep) -> gtk::Widget {
    let there = keep.still_there();
    let row = gtk::Box::new(gtk::Orientation::Horizontal, 12);
    row.add_css_class("plate-row");
    row.append(&icon(
        if there {
            "text-x-generic-symbolic"
        } else {
            "action-unavailable-symbolic"
        },
        !there,
    ));
    let detail = if keep.from.is_empty() {
        when::said(keep.date)
    } else {
        format!("{} · {}", keep.from, when::said(keep.date))
    };
    row.append(&words(&keep.name, &detail, !there, true));
    let mut hovered: Vec<gtk::Widget> = Vec::new();
    if there {
        let k = keep.clone();
        let show = plate::quick("Show in Files", move || crate::loot::Loot::reveal(&k));
        row.append(&show);
        hovered.push(show.upcast());
    }
    let k = keep.clone();
    let remove = plate::quick("Remove", move || crate::loot::with(|l| l.forget(&k)));
    remove.add_css_class("destructive");
    row.append(&remove);
    hovered.push(remove.upcast());
    hover_swap(&row, None, &hovered);
    copy_address_menu(&row, keep.address.clone());
    if there {
        // The drag starts only once the pointer moves, so a click still
        // opens the file.
        let drag = gtk::DragSource::new();
        let k = keep.clone();
        drag.connect_prepare(move |_, _, _| k.dragged());
        row.add_controller(drag);
        let click = gtk::GestureClick::new();
        let k = keep.clone();
        click.connect_released(move |_, _, _, _| crate::loot::Loot::open(&k));
        row.add_controller(click);
    }
    row.upcast()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn said_reads_as_abbreviated_relative_time() {
        assert_eq!(when::said_at(100.0, 100.5), "now");
        assert_eq!(when::said_at(0.0, 30.0), "30 sec. ago");
        assert_eq!(when::said_at(0.0, 300.0), "5 min. ago");
        assert_eq!(when::said_at(0.0, 7200.0), "2 hr. ago");
        assert_eq!(when::said_at(0.0, 86_400.0), "1 day ago");
        assert_eq!(when::said_at(0.0, 3.0 * 86_400.0), "3 days ago");
    }

    #[test]
    fn lines_group_by_day_newest_first() {
        let t = |key: &str, last: f64| crate::history::Trace {
            key: key.into(),
            address: format!("{key}.example"),
            title: String::new(),
            url: format!("https://{key}.example/"),
            last,
            count: 1,
        };
        let day = 86_400.0;
        let base = 800_000_000.0;
        let traces = vec![t("a", base), t("b", base + 60.0), t("c", base - 3.0 * day)];
        let made = lines(&traces);
        let shape: Vec<String> = made
            .iter()
            .map(|l| match l {
                Listed::Day(_) => "day".into(),
                Listed::Trace { trace, first, last } => {
                    format!("{}{}{}", trace.key, *first as u8, *last as u8)
                }
            })
            .collect();
        assert_eq!(shape, ["day", "b10", "a01", "day", "c11"]);
    }
}
