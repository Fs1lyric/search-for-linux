//! Port of ShieldSettings.swift: under "Block ads and trackers" in Settings,
//! the sites it's off for and your own filters (#1747).

use crate::plate;
use gtk::prelude::*;
use std::cell::RefCell;

thread_local! {
    /// The page showing this section now, drawn again as downloads and
    /// compiling move on; a page no longer shown is let go.
    static SHOWN: RefCell<Option<(gtk::glib::WeakRef<gtk::Box>, std::rc::Rc<dyn Fn()>)>> = const { RefCell::new(None) };
    static WATCHING: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    /// What is typed in My filters and not saved yet, kept across redraws.
    static DRAFT: RefCell<Option<String>> = const { RefCell::new(None) };
}

fn follow(card: &gtk::Box, redraw: std::rc::Rc<dyn Fn()>) {
    SHOWN.with(|s| *s.borrow_mut() = Some((card.downgrade(), redraw)));
    if WATCHING.with(|w| w.replace(true)) {
        return;
    }
    crate::custom_filters::watch(|| {
        let live = SHOWN.with(|s| {
            s.borrow()
                .as_ref()
                .filter(|(card, _)| card.upgrade().is_some_and(|c| c.is_mapped()))
                .map(|(_, r)| r.clone())
        });
        if let Some(redraw) = live {
            // After the change has settled, not inside it.
            gtk::glib::idle_add_local_once(move || redraw());
        }
    });
}

/// The rows under the shield's own, in its card. `redraw` draws the page
/// again after a change that alters the rows.
pub fn under(card: &gtk::Box, redraw: impl Fn() + Clone + 'static) {
    follow(card, std::rc::Rc::new(redraw.clone()));
    if let Some(trouble) = crate::shield::trouble() {
        card.append(&plate::rule(None));
        let again = plate::pill("Try again", false, || crate::shield::compile());
        card.append(&plate::line(
            &trouble,
            Some("Nothing is being blocked until this clears. Try again, or restart Search"),
            Some(again.upcast_ref()),
        ));
    }
    card.append(&plate::rule(None));
    card.append(&plate::line(
        "Sites it's off for",
        Some("Includes subdomains. Open pages change when reloaded."),
        Some(adder("example.com", 145, |text| {
            let host = crate::shield::normalized_host(text)?;
            (!crate::shield::paused().contains(&host)).then_some(host)
        }, {
            let again = redraw.clone();
            move |host| {
                crate::shield::pause(&host, true);
                again();
            }
        })
        .upcast_ref()),
    ));
    for host in crate::shield::paused() {
        card.append(&plate::rule(None));
        let (h, again) = (host.clone(), redraw.clone());
        let remove = plate::pill("Remove", false, move || {
            crate::shield::pause(&h, false);
            again();
        });
        remove.update_property(&[gtk::accessible::Property::Label(&format!(
            "Remove {host} from sites Shield is off for"
        ))]);
        card.append(&plate::line(&host, None, Some(remove.upcast_ref())));
    }
    card.append(&plate::rule(None));
    let status = crate::custom_filters::status();
    let switch = gtk::Switch::new();
    switch.set_active(status.enabled);
    switch.set_valign(gtk::Align::Center);
    switch.update_property(&[gtk::accessible::Property::Label("Use my own filters")]);
    {
        let again = redraw.clone();
        switch.connect_state_set(move |_, on| {
            crate::custom_filters::set_enabled(on);
            again();
            gtk::glib::Propagation::Proceed
        });
    }
    card.append(&plate::line(
        "Use my own filters",
        Some("Add rules and filter lists in uBlock Origin or Adblock Plus syntax."),
        Some(switch.upcast_ref()),
    ));
    if status.enabled {
        custom(card, &status, redraw);
    }
}

/// A field and its Add, the Add only live while the field holds something
/// new (`accept`); Enter adds as well.
fn adder(
    prompt: &str,
    width: i32,
    accept: impl Fn(&str) -> Option<String> + Clone + 'static,
    add: impl Fn(String) + Clone + 'static,
) -> gtk::Box {
    let row = gtk::Box::new(gtk::Orientation::Horizontal, 8);
    let field = gtk::Entry::new();
    field.set_placeholder_text(Some(prompt));
    field.set_width_request(width);
    let button = gtk::Button::with_label("Add");
    button.add_css_class("plate-pill");
    button.set_sensitive(false);
    {
        let (b, accept) = (button.clone(), accept.clone());
        field.connect_changed(move |f| b.set_sensitive(accept(&f.text()).is_some()));
    }
    let go = {
        let (f, accept, add) = (field.clone(), accept.clone(), add.clone());
        move || {
            if let Some(v) = accept(&f.text()) {
                f.set_text("");
                add(v);
            }
        }
    };
    {
        let go = go.clone();
        field.connect_activate(move |_| go());
    }
    button.connect_clicked(move |_| go());
    row.append(&field);
    row.append(&button);
    row
}

fn custom(card: &gtk::Box, status: &crate::custom_filters::Status, redraw: impl Fn() + Clone + 'static) {
    card.append(&plate::rule(None));
    let block = gtk::Box::new(gtk::Orientation::Vertical, 8);
    block.set_margin_start(14);
    block.set_margin_end(14);
    block.set_margin_top(11);
    block.set_margin_bottom(11);
    let head = gtk::Box::new(gtk::Orientation::Horizontal, 0);
    let title = gtk::Label::new(Some("My filters"));
    title.set_xalign(0.0);
    title.set_hexpand(true);
    head.append(&title);
    let text = gtk::TextView::new();
    text.set_monospace(true);
    text.set_wrap_mode(gtk::WrapMode::None);
    let draft = DRAFT.with(|d| d.borrow().clone()).unwrap_or_else(|| status.my_filters.clone());
    text.buffer().set_text(&draft);
    text.update_property(&[gtk::accessible::Property::Label("My filters")]);
    let save = gtk::Button::with_label("Save");
    save.add_css_class("plate-pill");
    save.set_sensitive(draft != status.my_filters);
    {
        let s = save.clone();
        text.buffer().connect_changed(move |b| {
            let now = b.text(&b.start_iter(), &b.end_iter(), false).to_string();
            let saved = crate::custom_filters::status().my_filters;
            s.set_sensitive(now != saved);
            DRAFT.with(|d| *d.borrow_mut() = (now != saved).then_some(now));
        });
    }
    {
        let (t, s) = (text.clone(), save.clone());
        save.connect_clicked(move |_| {
            let b = t.buffer();
            DRAFT.with(|d| d.borrow_mut().take());
            crate::custom_filters::save(&b.text(&b.start_iter(), &b.end_iter(), false));
            s.set_sensitive(false);
        });
    }
    head.append(&save);
    block.append(&head);
    let scroll = gtk::ScrolledWindow::new();
    scroll.set_min_content_height(100);
    scroll.set_child(Some(&text));
    scroll.add_css_class("plate-field");
    block.append(&scroll);
    let note = gtk::Label::new(Some(
        "Enter one filter per line. Exceptions apply to custom filters only. Use Sites it's off for to turn off all Shield blocking for a site.",
    ));
    note.set_wrap(true);
    note.set_xalign(0.0);
    note.add_css_class("dim-label");
    block.append(&note);
    card.append(&block);

    card.append(&plate::rule(None));
    card.append(&plate::line(
        "Filter subscriptions",
        Some("Add an HTTPS filter list URL."),
        Some(adder("https://example.com/filters.txt", 160, |text| {
            let url = crate::custom_filters::subscription_url(text)?;
            (!crate::custom_filters::status().lists.contains(&url)).then_some(url)
        }, {
            let again = redraw.clone();
            move |url| {
                crate::custom_filters::add(&[url]);
                again();
            }
        })
        .upcast_ref()),
    ));
    for list in &status.lists {
        card.append(&plate::rule(None));
        let (l, again) = (list.clone(), redraw.clone());
        let remove = plate::pill("Remove", false, move || {
            crate::custom_filters::remove(&l);
            again();
        });
        remove.update_property(&[gtk::accessible::Property::Label(&format!("Remove subscription {list}"))]);
        card.append(&plate::line(list, list_status(status, list).as_deref(), Some(remove.upcast_ref())));
    }
    card.append(&plate::rule(None));
    let update = plate::pill("Update now", false, crate::custom_filters::update_now);
    update.set_sensitive(!status.lists.is_empty() && !status.refreshing);
    let detail = status.trouble.clone().or_else(|| {
        if status.refreshing {
            Some("Updating subscriptions…".into())
        } else if status.compiling {
            Some("Preparing filters, this can take a few minutes…".into())
        } else {
            None
        }
    });
    let counts = plate::line(
        &format!("{} rules, {} skipped", status.rule_count, status.skipped_count),
        detail.as_deref(),
        Some(update.upcast_ref()),
    );
    card.append(&counts);
}

fn list_status(status: &crate::custom_filters::Status, list: &str) -> Option<String> {
    let date = status.last_updated.get(list).map(|t| {
        let secs = t
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_secs() as i64)
            .unwrap_or(0);
        gtk::glib::DateTime::from_unix_local(secs)
            .and_then(|d| d.format("%e %b %Y, %H:%M"))
            .map(|s| s.trim().to_string())
            .unwrap_or_default()
    });
    match (status.list_trouble.get(list), date) {
        (Some(trouble), Some(date)) => Some(format!("{trouble}. Last updated {date}")),
        (Some(trouble), None) => Some(trouble.clone()),
        (None, date) => date.map(|d| format!("Last updated {d}")),
    }
}
