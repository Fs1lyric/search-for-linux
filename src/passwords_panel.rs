//! Port of Passwords.swift's PasswordsPanel: every password kept, by site,
//! in the same plate as the rest rather than as an HTML page. A site opens
//! to its accounts; an account's password is dots until Show, and goes back
//! to dots fifteen seconds later.
//!
//! Not portable as upstream has it: `Vault.prove` is LocalAuthentication —
//! the Mac asking who you are before a password is shown. There is no such
//! thing to call on Linux here (polkit would be the way in), so Show reads
//! the secret from the Secret Service straight away, which is the same
//! keyring the rest of the vault uses. Said here rather than quietly left
//! out.

use crate::plate;
use crate::vault::{self, Kept};
use gtk::prelude::*;
use std::cell::{Cell, RefCell};
use std::rc::Rc;

thread_local! {
    /// Every open Passwords panel's redraw, so a password kept or dropped
    /// anywhere else shows up in the list at once (Browser.relist).
    static PAINTERS: RefCell<Vec<std::rc::Weak<dyn Fn()>>> = const { RefCell::new(Vec::new()) };
}

/// The list again, after something was kept, changed or forgotten
/// (Browser.relist). Nothing happens when no panel is open.
pub fn relist() {
    let live: Vec<Rc<dyn Fn()>> = PAINTERS.with(|p| {
        p.borrow_mut().retain(|w| w.strong_count() > 0);
        p.borrow().iter().filter_map(|w| w.upgrade()).collect()
    });
    for paint in live {
        paint();
    }
}

/// The sites the list shows, each with its accounts, under what is typed
/// in the field (Browser.shownSites).
pub fn shown_sites(all: &[Kept], hunting: &str) -> Vec<(String, Vec<Kept>)> {
    let needle = hunting.trim().to_lowercase();
    let mut sites: Vec<(String, Vec<Kept>)> = vec![];
    for k in all {
        if !needle.is_empty()
            && !k.host.to_lowercase().contains(&needle)
            && !k.user.to_lowercase().contains(&needle)
        {
            continue;
        }
        match sites.iter_mut().find(|(host, _)| *host == k.host) {
            Some((_, logins)) => logins.push(k.clone()),
            None => sites.push((k.host.clone(), vec![k.clone()])),
        }
    }
    sites.sort_by(|a, b| a.0.cmp(&b.0));
    sites
}

/// `search://passwords` in its tab.
pub fn panel(browser: &crate::browser::BrowserRef) -> gtk::Widget {
    let plate = Rc::new(plate::Plate::new("Passwords", 620, true, || {}));
    let column = gtk::Box::new(gtk::Orientation::Vertical, 14);
    let head = gtk::Box::new(gtk::Orientation::Horizontal, 10);
    let hunt = plate::hunt("Search sites and accounts");
    hunt.set_hexpand(true);
    head.append(&hunt);
    let adding = Rc::new(Cell::new(false));
    let add = plate::pill("Add", true, || {});
    head.append(&add);
    column.append(&head);
    let form = gtk::Box::new(gtk::Orientation::Vertical, 0);
    form.set_visible(false);
    column.append(&form);
    let held = gtk::ScrolledWindow::new();
    held.set_policy(gtk::PolicyType::Never, gtk::PolicyType::Automatic);
    held.set_min_content_height(400);
    held.set_max_content_height(400);
    held.set_propagate_natural_height(true);
    let list = gtk::Box::new(gtk::Orientation::Vertical, 0);
    held.set_child(Some(&list));
    column.append(&held);
    plate.content.append(&column);

    // The foot: where to bring passwords in from, what the list shows, and
    // how many there are.
    let foot = gtk::Box::new(gtk::Orientation::Vertical, 10);
    foot.set_hexpand(true);
    let line = gtk::Box::new(gtk::Orientation::Horizontal, 8);
    line.append(&plate::foot_text("Bring in from", true));
    {
        let b = browser.clone();
        line.append(&plate::pill("Bring in…", false, move || {
            b.open(Some("search://import"), false);
        }));
    }
    {
        let b = browser.clone();
        line.append(&plate::pill("File…", false, move || {
            crate::import_panel::choose_file(&b, || {});
        }));
    }
    let spring = gtk::Box::new(gtk::Orientation::Horizontal, 0);
    spring.set_hexpand(true);
    line.append(&spring);
    let remove_shown = plate::pill("Remove All…", false, || {});
    line.append(&remove_shown);
    let count = plate::foot_text("", false);
    line.append(&count);
    foot.append(&line);
    let keyring = plate::foot_text("Everything lands in your own keyring, under Search.", true);
    keyring.set_xalign(0.0);
    keyring.set_halign(gtk::Align::Start);
    foot.append(&keyring);
    plate.foot.append(&foot);
    plate.show_foot();

    let open: Rc<RefCell<Option<String>>> = Rc::new(RefCell::new(None));
    let hunting = Rc::new(RefCell::new(String::new()));
    let draw: Rc<RefCell<Option<Rc<dyn Fn()>>>> = Rc::new(RefCell::new(None));
    let redraw = {
        let draw = draw.clone();
        move || {
            if let Some(d) = draw.borrow().clone() {
                d()
            }
        }
    };

    let paint: Rc<dyn Fn()> = {
        let (list, count, open, hunting, remove_shown) = (
            list.clone(),
            count.clone(),
            open.clone(),
            hunting.clone(),
            remove_shown.clone(),
        );
        let redraw = redraw.clone();
        Rc::new(move || {
            while let Some(c) = list.first_child() {
                list.remove(&c);
            }
            let all = vault::all();
            count.set_text(&if all.len() == 1 {
                "1 password".to_string()
            } else {
                format!("{} passwords", all.len())
            });
            let text = hunting.borrow().clone();
            let sites = shown_sites(&all, &text);
            let shown: usize = sites.iter().map(|(_, l)| l.len()).sum();
            remove_shown.set_visible(shown > 0);
            remove_shown.set_label(&if text.trim().is_empty() {
                "Remove All…".to_string()
            } else {
                format!("Remove {shown}…")
            });
            let card = plate::card();
            if sites.is_empty() {
                card.append(&plate::nothing(if all.is_empty() {
                    "Nothing kept yet. Sign in somewhere and say yes, or bring yours in below."
                } else {
                    "Nothing matches."
                }));
                list.append(&card);
                return;
            }
            for (i, (host, logins)) in sites.iter().enumerate() {
                if i > 0 {
                    card.append(&plate::rule(None));
                }
                card.append(&site_row(
                    host,
                    logins,
                    open.borrow().as_deref() == Some(host.as_str()),
                    &open,
                    redraw.clone(),
                ));
            }
            list.append(&card);
        })
    };
    *draw.borrow_mut() = Some(paint.clone());
    PAINTERS.with(|p| p.borrow_mut().push(Rc::downgrade(&paint)));

    {
        let (hunting, redraw) = (hunting.clone(), redraw.clone());
        hunt.connect_search_changed(move |e| {
            *hunting.borrow_mut() = e.text().to_string();
            redraw();
        });
    }
    // What the list shows, all of it or what the search leaves: never more
    // than can be seen (Browser.forgetShown).
    {
        let (hunting, redraw) = (hunting.clone(), redraw.clone());
        remove_shown.connect_clicked(move |_| {
            for (_, logins) in shown_sites(&vault::all(), &hunting.borrow()) {
                for k in logins {
                    vault::forget(&k.host, &k.user);
                }
            }
            redraw();
        });
    }
    {
        let (adding, form, redraw) = (adding.clone(), form.clone(), redraw.clone());
        let add_button = add.clone();
        add.connect_clicked(move |_| {
            let on = !adding.get();
            adding.set(on);
            add_button.set_label(if on { "Cancel" } else { "Add" });
            while let Some(c) = form.first_child() {
                form.remove(&c);
            }
            form.set_visible(on);
            if on {
                let (adding, f, again) = (adding.clone(), form.clone(), redraw.clone());
                let b = add_button.clone();
                form.append(&add_form(move || {
                    adding.set(false);
                    b.set_label("Add");
                    f.set_visible(false);
                    again();
                }));
            }
        });
    }
    paint();
    plate.root.clone().upcast()
}

/// A site, and under it its accounts once opened (PasswordsPanel.Site).
fn site_row(
    host: &str,
    logins: &[Kept],
    open: bool,
    opened: &Rc<RefCell<Option<String>>>,
    redraw: impl Fn() + Clone + 'static,
) -> gtk::Widget {
    let b = gtk::Box::new(gtk::Orientation::Vertical, 0);
    let line = gtk::Box::new(gtk::Orientation::Horizontal, 10);
    line.add_css_class("password-site");
    if open {
        line.add_css_class("open");
    }
    let letter = gtk::Label::new(Some(
        &host
            .chars()
            .next()
            .map(|c| c.to_uppercase().to_string())
            .unwrap_or_else(|| "•".into()),
    ));
    letter.add_css_class("offer-mark");
    letter.set_size_request(16, 16);
    line.append(&letter);
    let name = gtk::Label::new(Some(host));
    name.add_css_class("password-host");
    line.append(&name);
    if logins.len() > 1 {
        line.append(&plate::foot_text(
            &format!("{} accounts", logins.len()),
            true,
        ));
    } else if let Some(only) = logins.first().filter(|l| !l.user.is_empty() && !open) {
        line.append(&plate::foot_text(&only.user, true));
    }
    let spring = gtk::Box::new(gtk::Orientation::Horizontal, 0);
    spring.set_hexpand(true);
    line.append(&spring);
    let arrow = gtk::Image::from_icon_name(if open {
        "pan-down-symbolic"
    } else {
        "pan-end-symbolic"
    });
    arrow.set_pixel_size(9);
    line.append(&arrow);
    let click = gtk::GestureClick::new();
    let (h, opened, again) = (host.to_string(), opened.clone(), redraw.clone());
    click.connect_released(move |_, _, _, _| {
        let mut o = opened.borrow_mut();
        *o = if o.as_deref() == Some(h.as_str()) {
            None
        } else {
            Some(h.clone())
        };
        drop(o);
        again();
    });
    line.add_controller(click);
    b.append(&line);
    if open {
        let under = gtk::Box::new(gtk::Orientation::Vertical, 0);
        under.set_margin_start(30);
        under.set_margin_end(6);
        under.set_margin_top(4);
        under.set_margin_bottom(4);
        for login in logins {
            under.append(&account_row(login, redraw.clone()));
        }
        b.append(&under);
    }
    b.upcast()
}

/// One account: the name, the password as dots, and the three things to do
/// with it (PasswordsPanel.Account).
fn account_row(login: &Kept, redraw: impl Fn() + Clone + 'static) -> gtk::Widget {
    let b = gtk::Box::new(gtk::Orientation::Horizontal, 10);
    b.add_css_class("password-account");
    let user = gtk::Label::new(Some(if login.user.is_empty() {
        "No username"
    } else {
        &login.user
    }));
    user.add_css_class("password-user");
    if login.user.is_empty() {
        user.add_css_class("faint");
    }
    user.set_xalign(0.0);
    user.set_size_request(120, -1);
    user.set_ellipsize(gtk::pango::EllipsizeMode::Middle);
    user.set_selectable(true);
    b.append(&user);
    // Ten dots whatever it is: a count that changed with the password told
    // anyone looking over a shoulder how long it was.
    let secret = gtk::Label::new(Some(&"•".repeat(10)));
    secret.add_css_class("password-secret");
    secret.set_selectable(true);
    b.append(&secret);
    let spring = gtk::Box::new(gtk::Orientation::Horizontal, 0);
    spring.set_hexpand(true);
    b.append(&spring);

    let shown = Rc::new(Cell::new(false));
    let hide: Rc<RefCell<Option<gtk::glib::SourceId>>> = Rc::new(RefCell::new(None));
    let show = plate::quick("Show", || {});
    {
        let (k, secret, shown, hide) = (login.clone(), secret.clone(), shown.clone(), hide.clone());
        let button = show.clone();
        show.connect_clicked(move |_| {
            if let Some(id) = hide.borrow_mut().take() {
                id.remove();
            }
            if shown.replace(false) {
                secret.set_text(&"•".repeat(10));
                secret.remove_css_class("clear");
                button.set_label("Show");
                return;
            }
            let Some(password) = vault::secret(&k.host, &k.user) else {
                return;
            };
            secret.set_text(&password);
            secret.add_css_class("clear");
            shown.set(true);
            button.set_label("Hide");
            // Long enough to read or type across, and not a minute more.
            let (secret, shown, button, hide2) =
                (secret.clone(), shown.clone(), button.clone(), hide.clone());
            *hide.borrow_mut() = Some(gtk::glib::timeout_add_seconds_local_once(15, move || {
                shown.set(false);
                secret.set_text(&"•".repeat(10));
                secret.remove_css_class("clear");
                button.set_label("Show");
                hide2.borrow_mut().take();
            }));
        });
    }
    b.append(&show);
    {
        let k = login.clone();
        b.append(&plate::quick("Copy", move || {
            if let Some(password) = vault::secret(&k.host, &k.user)
                && let Some(d) = gtk::gdk::Display::default()
            {
                d.clipboard().set_text(&password);
            }
        }));
    }
    {
        let (k, again) = (login.clone(), redraw.clone());
        let remove = plate::quick("Remove", move || {
            vault::forget(&k.host, &k.user);
            again();
        });
        remove.add_css_class("warn");
        b.append(&remove);
    }
    b.upcast()
}

/// Typing one in by hand: the site, the name, the password, and Save
/// (PasswordsPanel.AddForm).
fn add_form(done: impl Fn() + Clone + 'static) -> gtk::Widget {
    let card = plate::card();
    let b = gtk::Box::new(gtk::Orientation::Vertical, 8);
    b.set_margin_top(14);
    b.set_margin_bottom(14);
    b.set_margin_start(14);
    b.set_margin_end(14);
    let top = gtk::Box::new(gtk::Orientation::Horizontal, 8);
    let site = gtk::Entry::new();
    site.set_placeholder_text(Some("Site"));
    site.set_hexpand(true);
    site.add_css_class("password-field");
    let user = gtk::Entry::new();
    user.set_placeholder_text(Some("Username"));
    user.set_hexpand(true);
    user.add_css_class("password-field");
    top.append(&site);
    top.append(&user);
    b.append(&top);
    let row = gtk::Box::new(gtk::Orientation::Horizontal, 8);
    let password = gtk::PasswordEntry::new();
    password.set_placeholder_text(Some("Password"));
    password.set_hexpand(true);
    password.add_css_class("password-field");
    row.append(&password);
    let keep = {
        let (site, user, password, done) =
            (site.clone(), user.clone(), password.clone(), done.clone());
        move || {
            let host = vault::host_of(&site.text());
            let secret = password.text().to_string();
            if host.is_empty() || secret.is_empty() {
                return;
            }
            vault::save(&host, user.text().trim(), &secret, None, false);
            done();
        }
    };
    {
        let keep = keep.clone();
        password.connect_activate(move |_| keep());
    }
    row.append(&plate::pill("Save", true, keep));
    b.append(&row);
    card.append(&b);
    card.upcast()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn kept(host: &str, user: &str) -> Kept {
        Kept {
            host: host.to_string(),
            user: user.to_string(),
            used: None,
            clear: false,
        }
    }

    #[test]
    fn the_list_is_by_site_and_the_field_leaves_only_what_matches() {
        // Browser.shownSites: a site's accounts under it, the search
        // reading both the site and the name.
        let all = vec![
            kept("example.com", "me@example.com"),
            kept("example.com", "other"),
            kept("bank.test", "me"),
        ];
        let sites = shown_sites(&all, "");
        assert_eq!(sites.len(), 2);
        assert_eq!(sites[0].0, "bank.test");
        assert_eq!(sites[1].1.len(), 2);

        // By site.
        assert_eq!(shown_sites(&all, "bank").len(), 1);
        // By name, and only that one account of the site.
        let by_name = shown_sites(&all, "other");
        assert_eq!(by_name.len(), 1);
        assert_eq!(by_name[0].1.len(), 1);
        assert!(shown_sites(&all, "nothing").is_empty());
    }
}
