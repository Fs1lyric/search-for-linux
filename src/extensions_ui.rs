//! ExtensionsUI.swift and ExtensionPopup.swift: Settings › Extensions (add
//! from the Chrome Web Store, a .crx file or a folder; the installed list
//! with its switches), the extensions door at the foot of the column with a
//! button for each pinned extension, and the popup an action opens.

use crate::browser::BrowserRef;
use crate::extensions::{self, Installed};
use crate::plate;
use crate::platform::web_extension::Context;
use crate::platform::web_extension::controller;
use gtk::prelude::*;
use std::cell::RefCell;
use std::rc::Rc;
use webkit6::prelude::*;

/// Chrome's limits on a popup's size.
const POPUP_MOST: (i32, i32) = (800, 600);
const POPUP_LEAST: (i32, i32) = (25, 25);

// MARK: - Settings › Extensions

/// The page's own content, under its title: kept up to date as the list
/// changes.
pub fn section(browser: &BrowserRef) -> gtk::Widget {
    let holder = gtk::Box::new(gtk::Orientation::Vertical, 0);
    holder.add_css_class("extensions-section");
    fill(&holder, browser);
    let weak = holder.downgrade();
    let b = Rc::downgrade(browser);
    extensions::watch(move || {
        let (Some(holder), Some(browser)) = (weak.upgrade(), b.upgrade()) else {
            return;
        };
        fill(&holder, &browser);
    });
    holder.upcast()
}

fn fill(holder: &gtk::Box, browser: &BrowserRef) {
    while let Some(c) = holder.first_child() {
        holder.remove(&c);
    }
    let caption = plate::caption("Add an Extension");
    caption.set_margin_top(18);
    caption.set_margin_bottom(8);
    holder.append(&caption);
    holder.append(&adder(browser));

    let list = extensions::installed();
    let caption = plate::caption(&if list.is_empty() {
        "Installed".to_string()
    } else {
        format!("Installed ({})", list.len())
    });
    caption.set_margin_top(18);
    caption.set_margin_bottom(8);
    holder.append(&caption);
    let card = plate::card();
    if list.is_empty() {
        let none = plate::nothing(
            "No extensions yet. Add one from the Chrome Web Store, a .crx file, or a folder.",
        );
        none.set_margin_top(14);
        none.set_margin_bottom(14);
        none.set_margin_start(14);
        card.append(&none);
    }
    let busy = extensions::busy();
    for (i, item) in list.iter().enumerate() {
        if i > 0 {
            card.append(&plate::rule(None));
        }
        card.append(&row(item, busy.contains(&item.id)));
    }
    for id in busy.iter().filter(|b| !list.iter().any(|i| &i.id == *b)) {
        card.append(&plate::rule(None));
        card.append(&plate::line("Adding…", Some(id), None));
    }
    holder.append(&card);
}

fn adder(browser: &BrowserRef) -> gtk::Widget {
    let card = plate::card();
    let field = gtk::Entry::new();
    field.set_placeholder_text(Some("Chrome Web Store link or extension id"));
    field.set_hexpand(true);
    field.add_css_class("extensions-field");
    let add = {
        let field = field.clone();
        move || {
            let text = field.text().to_string();
            if text.trim().is_empty() {
                return;
            }
            match extensions::install_from_text(&text, true) {
                Ok(()) => field.set_text(""),
                Err(why) => {
                    if let Some(b) = crate::extension_api::browsers().into_iter().next() {
                        b.announce(&why);
                    }
                }
            }
        }
    };
    let add = Rc::new(add);
    let a = add.clone();
    field.connect_activate(move |_| a());
    let a = add.clone();
    let button = plate::pill("Add", true, move || a());
    let top = gtk::Box::new(gtk::Orientation::Horizontal, 10);
    top.set_margin_top(12);
    top.set_margin_bottom(12);
    top.set_margin_start(14);
    top.set_margin_end(14);
    top.append(&field);
    top.append(&button);
    card.append(&top);
    card.append(&plate::rule(None));

    let more = gtk::Box::new(gtk::Orientation::Horizontal, 8);
    more.set_margin_top(10);
    more.set_margin_bottom(10);
    more.set_margin_start(14);
    more.set_margin_end(14);
    let b = browser.clone();
    more.append(&plate::quick("Open the Chrome Web Store", move || {
        b.open(Some(crate::store_relay::WEB_STORE), false);
    }));
    more.append(&plate::quick("Add a .crx File…", || pick_crx()));
    more.append(&plate::quick("Load an Unpacked Folder…", || {
        pick_folder()
    }));
    card.append(&more);
    card.upcast()
}

fn pick_folder() {
    let dialog = gtk::FileDialog::builder()
        .title("Load an Unpacked Extension")
        .modal(true)
        .build();
    let parent = crate::windows::front().map(|w| w.window.clone());
    dialog.select_folder(parent.as_ref(), None::<&gtk::gio::Cancellable>, |r| {
        if let Some(path) = r.ok().and_then(|f| f.path()) {
            if let Err(why) = extensions::install_folder(&path, true) {
                say(&why);
            }
        }
    });
}

fn pick_crx() {
    let filter = gtk::FileFilter::new();
    filter.set_name(Some("Chrome extensions"));
    filter.add_pattern("*.crx");
    let filters = gtk::gio::ListStore::new::<gtk::FileFilter>();
    filters.append(&filter);
    let dialog = gtk::FileDialog::builder()
        .title("Add a .crx File")
        .modal(true)
        .filters(&filters)
        .build();
    let parent = crate::windows::front().map(|w| w.window.clone());
    dialog.open(parent.as_ref(), None::<&gtk::gio::Cancellable>, |r| {
        if let Some(path) = r.ok().and_then(|f| f.path()) {
            if let Err(why) = extensions::install_crx_file(&path, true) {
                say(&why);
            }
        }
    });
}

fn say(text: &str) {
    if let Some(b) = crate::extension_api::browsers().into_iter().next() {
        b.announce(text);
    }
}

fn icon_for(item: &Installed, size: i32) -> gtk::Image {
    let context = controller::shared().context(&item.id);
    let file = context
        .as_ref()
        .and_then(|c| extensions::action_icon_file(c, None))
        .or_else(|| {
            let e = crate::platform::web_extension::WebExtension::load(&extensions::folder_for(
                &item.id,
            ))
            .ok()?;
            let rel = e.icon(48).or_else(|| e.action_icon(32))?;
            crate::extension_shims::inside(&rel.to_string_lossy(), &e.folder)
        });
    let image = match file.and_then(|f| gtk::gdk::Texture::from_filename(f).ok()) {
        Some(t) => gtk::Image::from_paintable(Some(&t)),
        None => gtk::Image::from_icon_name("application-x-addon-symbolic"),
    };
    image.set_pixel_size(size);
    image
}

fn row(item: &Installed, busy: bool) -> gtk::Widget {
    let context = controller::shared().context(&item.id);
    let mut detail = format!("Version {}", item.version);
    if let Some(c) = &context {
        let d = c.web_extension.display_description();
        if !d.is_empty() {
            detail.push_str(" · ");
            detail.push_str(&d);
        }
    }
    if item.source.is_some() {
        detail.push_str(" · Loaded from a folder");
    }
    if busy {
        detail.push_str(" · Working…");
    }
    let switch = gtk::Switch::new();
    switch.set_active(item.enabled);
    let id = item.id.clone();
    switch.connect_state_set(move |_, on| {
        let id = id.clone();
        // After the switch has moved: the list redraws under it.
        gtk::glib::idle_add_local_once(move || extensions::set_enabled(&id, on));
        gtk::glib::Propagation::Proceed
    });
    let line = plate::line(&item.name, Some(&detail), Some(switch.upcast_ref()));
    line.prepend(&icon_for(item, 28));

    let all = gtk::Box::new(gtk::Orientation::Vertical, 0);
    all.append(&line);
    if let Some(c) = &context {
        let errors = c.errors.borrow();
        if let Some(last) = errors.last() {
            let e = gtk::Label::new(Some(&format!("Error: {last}")));
            e.set_xalign(0.0);
            e.set_wrap(true);
            e.set_lines(2);
            e.set_ellipsize(gtk::pango::EllipsizeMode::End);
            e.add_css_class("plate-detail");
            e.add_css_class("error");
            e.set_margin_start(14 + 28 + 16);
            e.set_margin_end(14);
            e.set_margin_bottom(4);
            all.append(&e);
        }
    }
    if let Some(c) = &context {
        if crate::extension_site_access::asks_for_sites(c) {
            all.append(&runs_on(item));
        }
    }
    if crate::extension_capture::allowed(&item.id) {
        let i = item.id.clone();
        let line = plate::line(
            "May record your screen",
            Some("Asked again if it wants to without you just using it"),
            Some(plate::quick("Take Back", move || crate::extension_capture::forget(&i)).upcast_ref()),
        );
        line.set_margin_start(14 + 28 + 2);
        all.append(&line);
    }
    let actions = gtk::Box::new(gtk::Orientation::Horizontal, 4);
    actions.set_margin_start(14 + 28 + 10);
    actions.set_margin_bottom(10);
    let id = item.id.clone();
    if context
        .as_ref()
        .is_some_and(|c| c.web_extension.options_page().is_some())
    {
        let i = id.clone();
        actions.append(&plate::quick("Options", move || {
            extensions::open_options(&i);
        }));
    }
    if context
        .as_ref()
        .is_some_and(|c| c.web_extension.has_action())
    {
        let pinned = item.pinned == Some(true);
        let i = id.clone();
        actions.append(&plate::quick(
            if pinned { "Unpin" } else { "Pin to the Column" },
            move || extensions::set_pinned(&i, !pinned),
        ));
    }
    let private = extensions::private_allowed(&id);
    let i = id.clone();
    actions.append(&plate::quick(
        if private {
            "Keep from Private Tabs"
        } else {
            "Allow in Private Tabs"
        },
        move || extensions::set_private(&i, !private),
    ));
    if item.source.is_some() || item.enabled {
        let i = id.clone();
        actions.append(&plate::quick("Reload", move || extensions::reload(&i)));
    }
    let i = id.clone();
    let name = item.name.clone();
    actions.append(&plate::quick("Remove", move || {
        let i = i.clone();
        extensions::ask(
            &format!("Remove “{name}”?"),
            "Its settings and the data it kept go with it.",
            "Remove",
            move |yes| {
                if yes {
                    extensions::remove(&i);
                }
            },
        );
    }));
    all.append(&actions);
    all.upcast()
}

/// "Runs on" (ExtensionSiteAccess): every site it asked for, the sites
/// named here, or only where its button is pressed.
fn runs_on(item: &Installed) -> gtk::Widget {
    use crate::extension_site_access::{self as sa, Mode, SiteAccess};
    let access = sa::site_access(&item.id);
    let column = gtk::Box::new(gtk::Orientation::Vertical, 4);
    column.set_margin_start(14 + 28 + 2);
    column.set_margin_end(14);
    column.set_margin_bottom(6);
    let titles: Vec<&str> = Mode::EVERY.iter().map(|m| m.title()).collect();
    let pick = gtk::DropDown::from_strings(&titles);
    pick.set_selected(Mode::EVERY.iter().position(|m| *m == access.mode).unwrap_or(0) as u32);
    let id = item.id.clone();
    pick.connect_selected_notify(move |d| {
        let Some(mode) = Mode::EVERY.get(d.selected() as usize).copied() else { return };
        let mut now = sa::site_access(&id);
        if now.mode == mode {
            return;
        }
        now.mode = mode;
        let id = id.clone();
        gtk::glib::idle_add_local_once(move || sa::set_site_access(&id, &now));
    });
    let detail = if SiteAccess::needs_every_site(&item.name, &serde_json::Map::new()) && access.restricted() {
        "It fills in sign-ins: it can only do that on the sites it runs on"
    } else {
        "Where it may read and change pages"
    };
    column.append(&plate::line("Runs on", Some(detail), Some(pick.upcast_ref())));
    if access.mode == Mode::Some {
        for host in &access.hosts {
            let id = item.id.clone();
            let h = host.clone();
            let line = plate::line(
                host,
                None,
                Some(plate::quick("Remove", move || {
                    let now = sa::site_access(&id).removing(&h);
                    sa::set_site_access(&id, &now);
                }).upcast_ref()),
            );
            column.append(&line);
        }
        let entry = gtk::Entry::new();
        entry.set_placeholder_text(Some("Add a site, like example.com"));
        entry.set_hexpand(true);
        let id = item.id.clone();
        entry.connect_activate(move |e| {
            let Some(host) = SiteAccess::host(&e.text()) else {
                e.add_css_class("error");
                return;
            };
            let now = sa::site_access(&id).adding(&host);
            let id = id.clone();
            gtk::glib::idle_add_local_once(move || sa::set_site_access(&id, &now));
        });
        column.append(&entry);
    }
    column.upcast()
}

// MARK: - the door and the pinned buttons

/// Each window's buttons, so action.openPopup finds the front one's.
struct Doors {
    browser: std::rc::Weak<crate::browser::Browser>,
    door: gtk::glib::WeakRef<gtk::Button>,
    pinned: gtk::glib::WeakRef<gtk::Box>,
}

thread_local! {
    static DOORS: RefCell<Vec<Doors>> = const { RefCell::new(Vec::new()) };
}

/// The extensions door at the foot of the column, with the pinned
/// extensions' own buttons before it.
pub fn door(browser: &BrowserRef) -> gtk::Widget {
    let holder = gtk::Box::new(gtk::Orientation::Horizontal, 2);
    holder.add_css_class("extension-doors");
    let pinned = gtk::Box::new(gtk::Orientation::Horizontal, 2);
    holder.append(&pinned);
    let button = crate::stage::door("application-x-addon-symbolic", "Extensions");
    holder.append(&button);
    crate::stage::door_visibility(&holder, "foot.extensions.hidden");

    let pop = gtk::Popover::new();
    pop.add_css_class("extensions-pop");
    pop.set_parent(&button);
    pop.set_position(gtk::PositionType::Top);
    let b = Rc::downgrade(browser);
    let (p, anchor) = (pop.clone(), button.clone());
    button.connect_clicked(move |_| {
        let Some(browser) = b.upgrade() else { return };
        p.set_child(Some(&door_list(&browser, &p, &anchor)));
        p.popup();
    });

    let draw_pinned = {
        let (pinned, b) = (pinned.downgrade(), Rc::downgrade(browser));
        move || {
            let (Some(pinned), Some(browser)) = (pinned.upgrade(), b.upgrade()) else {
                return;
            };
            while let Some(c) = pinned.first_child() {
                pinned.remove(&c);
            }
            for item in extensions::installed()
                .iter()
                .filter(|i| i.enabled && i.pinned == Some(true))
            {
                let Some(context) = controller::shared().context(&item.id) else {
                    continue;
                };
                if !context.web_extension.has_action() {
                    continue;
                }
                pinned.append(&action_button(&browser, &context));
            }
        }
    };
    draw_pinned();
    extensions::watch_buttons(draw_pinned);
    DOORS.with(|d| {
        let mut d = d.borrow_mut();
        d.retain(|x| x.browser.strong_count() > 0 && x.door.upgrade().is_some());
        d.push(Doors {
            browser: Rc::downgrade(browser),
            door: button.downgrade(),
            pinned: pinned.downgrade(),
        });
    });
    extensions::set_popup_opener(|id| {
        let Some(context) = controller::shared().context(id) else {
            return false;
        };
        let front = crate::extension_api::browsers().into_iter().next();
        let found = DOORS.with(|d| {
            d.borrow()
                .iter()
                .find(|x| {
                    x.browser
                        .upgrade()
                        .zip(front.clone())
                        .is_some_and(|(a, b)| Rc::ptr_eq(&a, &b))
                })
                .and_then(|x| Some((x.browser.upgrade()?, x.door.upgrade()?, x.pinned.upgrade())))
        });
        let Some((browser, door, pinned)) = found else {
            return false;
        };
        let anchor: gtk::Widget = pinned
            .and_then(|p| {
                let mut c = p.first_child();
                while let Some(w) = c {
                    if w.widget_name() == id {
                        return Some(w);
                    }
                    c = w.next_sibling();
                }
                None
            })
            .unwrap_or_else(|| door.upcast());
        open_popup(&browser, &context, &anchor)
    });
    holder.upcast()
}

/// A pinned extension's button: its icon, with its badge over it.
fn action_button(browser: &BrowserRef, context: &Rc<Context>) -> gtk::Widget {
    let tab = browser.active().map(|t| t.id.clone());
    let state = context.action_state(tab.as_deref());
    let button = gtk::Button::new();
    button.add_css_class("door");
    button.add_css_class("extension-button");
    button.set_widget_name(&context.unique_identifier);
    button.set_size_request(26, 26);
    button.set_valign(gtk::Align::Center);
    button.set_tooltip_text(Some(&context.action_title(tab.as_deref())));
    let overlay = gtk::Overlay::new();
    let image = match extensions::action_icon_file(context, tab.as_deref())
        .and_then(|f| gtk::gdk::Texture::from_filename(f).ok())
    {
        Some(t) => gtk::Image::from_paintable(Some(&t)),
        None => gtk::Image::from_icon_name("application-x-addon-symbolic"),
    };
    image.set_pixel_size(16);
    overlay.set_child(Some(&image));
    if let Some(text) = state.badge_text.filter(|t| !t.is_empty()) {
        let badge = gtk::Label::new(Some(&text));
        badge.add_css_class("extension-badge");
        badge.set_halign(gtk::Align::End);
        badge.set_valign(gtk::Align::End);
        overlay.add_overlay(&badge);
    }
    button.set_child(Some(&overlay));
    if state.enabled == Some(false) {
        button.set_sensitive(false);
    }
    let (b, id) = (Rc::downgrade(browser), context.unique_identifier.clone());
    button.connect_clicked(move |me| {
        let Some(browser) = b.upgrade() else { return };
        press(&browser, &id, me.upcast_ref());
    });
    // A right-click: where it runs (ExtensionSiteAccess), as Chrome's
    // menu on an extension's button has it.
    let right = gtk::GestureClick::new();
    right.set_button(3);
    let (b, id) = (Rc::downgrade(browser), context.unique_identifier.clone());
    right.connect_pressed(move |g, _, _, _| {
        let (Some(browser), Some(anchor)) = (b.upgrade(), g.widget()) else { return };
        site_menu(&browser, &id, &anchor);
    });
    button.add_controller(right);
    button.upcast()
}

/// "Run on This Site" and the three ways it may run, over its button.
fn site_menu(browser: &BrowserRef, id: &str, anchor: &gtk::Widget) {
    use crate::extension_site_access::{self as sa, Mode};
    let pop = gtk::Popover::new();
    pop.set_parent(anchor);
    pop.set_position(gtk::PositionType::Right);
    let list = gtk::Box::new(gtk::Orientation::Vertical, 2);
    let access = sa::site_access(id);
    if access.restricted() && !sa::runs_here(id, browser) {
        let (b, i, p) = (Rc::downgrade(browser), id.to_string(), pop.downgrade());
        let here = gtk::Button::with_label("Run on This Site");
        here.add_css_class("flat");
        here.connect_clicked(move |_| {
            if let Some(browser) = b.upgrade() {
                sa::run_here(&i, &browser);
            }
            if let Some(p) = p.upgrade() {
                p.popdown();
            }
        });
        list.append(&here);
    }
    for mode in Mode::EVERY {
        let title = if mode == access.mode {
            format!("✓ {}", mode.title())
        } else {
            format!("   {}", mode.title())
        };
        let item = gtk::Button::with_label(&title);
        item.add_css_class("flat");
        if let Some(l) = item.child().and_then(|c| c.downcast::<gtk::Label>().ok()) {
            l.set_xalign(0.0);
        }
        let (i, p) = (id.to_string(), pop.downgrade());
        item.connect_clicked(move |_| {
            let mut now = sa::site_access(&i);
            now.mode = mode;
            sa::set_site_access(&i, &now);
            if let Some(p) = p.upgrade() {
                p.popdown();
            }
        });
        list.append(&item);
    }
    pop.set_child(Some(&list));
    pop.connect_closed(|p| {
        let p = p.clone();
        gtk::glib::idle_add_local_once(move || p.unparent());
    });
    pop.popup();
}

/// The door's list: each extension, pressed from here; and the way to
/// Settings › Extensions.
fn door_list(browser: &BrowserRef, pop: &gtk::Popover, anchor: &gtk::Button) -> gtk::Widget {
    let list = gtk::Box::new(gtk::Orientation::Vertical, 2);
    list.set_margin_top(6);
    list.set_margin_bottom(6);
    list.set_margin_start(6);
    list.set_margin_end(6);
    list.set_size_request(260, -1);
    let items: Vec<Installed> = extensions::installed()
        .into_iter()
        .filter(|i| i.enabled)
        .collect();
    if items.is_empty() {
        let none = plate::nothing("No extensions on");
        none.set_margin_start(8);
        none.set_margin_top(6);
        none.set_margin_bottom(6);
        list.append(&none);
    }
    for item in items {
        let line = gtk::Box::new(gtk::Orientation::Horizontal, 8);
        let go = gtk::Button::new();
        go.add_css_class("flat");
        go.set_hexpand(true);
        let inner = gtk::Box::new(gtk::Orientation::Horizontal, 8);
        inner.append(&icon_for(&item, 16));
        let name = gtk::Label::new(Some(&item.name));
        name.set_xalign(0.0);
        name.set_hexpand(true);
        name.set_ellipsize(gtk::pango::EllipsizeMode::End);
        inner.append(&name);
        if let Some(c) = controller::shared().context(&item.id) {
            let tab = browser.active().map(|t| t.id.clone());
            if let Some(text) = c
                .action_state(tab.as_deref())
                .badge_text
                .filter(|t| !t.is_empty())
            {
                let badge = gtk::Label::new(Some(&text));
                badge.add_css_class("extension-badge");
                inner.append(&badge);
            }
        }
        go.set_child(Some(&inner));
        let (b, id, p, a) = (
            Rc::downgrade(browser),
            item.id.clone(),
            pop.clone(),
            anchor.clone(),
        );
        go.connect_clicked(move |_| {
            let Some(browser) = b.upgrade() else { return };
            p.popdown();
            let (id, a) = (id.clone(), a.clone());
            // After the list is down, so the popup has the door to itself.
            gtk::glib::idle_add_local_once(move || press(&browser, &id, a.upcast_ref()));
        });
        line.append(&go);
        let pinned = item.pinned == Some(true);
        let pin = gtk::Button::from_icon_name(if pinned {
            "view-pin-symbolic"
        } else {
            "pin-symbolic"
        });
        pin.add_css_class("flat");
        pin.set_tooltip_text(Some(if pinned { "Unpin" } else { "Pin to the column" }));
        let (id, p) = (item.id.clone(), pop.clone());
        pin.connect_clicked(move |_| {
            extensions::set_pinned(&id, !pinned);
            p.popdown();
        });
        line.append(&pin);
        list.append(&line);
    }
    list.append(&gtk::Separator::new(gtk::Orientation::Horizontal));
    let manage = gtk::Button::with_label("Manage Extensions…");
    manage.add_css_class("flat");
    let (b, p) = (Rc::downgrade(browser), pop.clone());
    manage.connect_clicked(move |_| {
        p.popdown();
        if let Some(b) = b.upgrade() {
            b.open(Some("search://settings/extensions"), false);
        }
    });
    list.append(&manage);
    list.upcast()
}

// MARK: - pressing an action

/// The action pressed (Extensions.press): activeTab granted for the page in
/// front, then its popup, or action.onClicked when it has none.
pub fn press(browser: &BrowserRef, id: &str, anchor: &gtk::Widget) {
    let Some(context) = controller::shared().context(id) else {
        return;
    };
    let tab = browser.active();
    crate::extension_capture::pressed(id);
    // "Runs on" isn't every site: the press gives it this tab's site
    // (ExtensionSiteAccess's on click).
    if let Some((tab_id, url)) = tab.as_ref().and_then(|t| t.address().map(|u| (t.id.clone(), u))) {
        crate::extension_site_access::grant_click(&context, &tab_id, &url);
    }
    if context
        .web_extension
        .requested_permissions()
        .iter()
        .any(|p| p == "activeTab")
    {
        if let Some(url) = tab
            .as_ref()
            .and_then(|t| t.address())
            .and_then(|u| url::Url::parse(&u).ok())
        {
            if matches!(url.scheme(), "http" | "https") {
                let pattern = format!("{}://{}/*", url.scheme(), url.host_str().unwrap_or(""));
                context.set_permission_match_pattern_status(
                    &pattern,
                    crate::platform::web_extension::PermissionStatus::GrantedImplicitly,
                    None,
                );
            }
        }
    }
    if !open_popup(browser, &context, anchor) {
        crate::extension_api::action_clicked(id, browser);
    }
}

thread_local! {
    static OPEN_POPUP: RefCell<Option<gtk::glib::WeakRef<gtk::Popover>>> = const { RefCell::new(None) };
}

/// The action's popup in a popover at `anchor`, sized to its page as
/// Chrome sizes one. False when it has no popup.
pub fn open_popup(browser: &BrowserRef, context: &Rc<Context>, anchor: &gtk::Widget) -> bool {
    let tab = browser.active().map(|t| t.id.clone());
    let Some(path) = context.popup_path(tab.as_deref()) else {
        return false;
    };
    // One popup at a time.
    if let Some(old) = OPEN_POPUP
        .with(|p| p.borrow_mut().take())
        .and_then(|w| w.upgrade())
    {
        old.popdown();
    }
    crate::extension_fetch::popup_opened(&context.unique_identifier, browser);
    let view = extensions::page_view(context, "popup", &path);
    view.set_size_request(360, 200);
    let pop = gtk::Popover::new();
    pop.add_css_class("extension-popup");
    pop.set_has_arrow(true);
    pop.set_parent(anchor);
    pop.set_position(gtk::PositionType::Right);
    pop.set_child(Some(&view));
    let measure = {
        let v = view.downgrade();
        move || {
            let Some(view) = v.upgrade() else { return };
            let v2 = view.downgrade();
            view.evaluate_javascript(
                "JSON.stringify([Math.max(document.documentElement.scrollWidth, document.body ? document.body.scrollWidth : 0), Math.max(document.documentElement.scrollHeight, document.body ? document.body.scrollHeight : 0)])",
                None,
                None,
                None::<&gtk::gio::Cancellable>,
                move |r| {
                    let Some(view) = v2.upgrade() else { return };
                    let Ok(v) = r else { return };
                    let Some(text) = v.to_str().as_str().parse::<String>().ok() else { return };
                    let Ok(size) = serde_json::from_str::<(i32, i32)>(&text) else { return };
                    let w = size.0.clamp(POPUP_LEAST.0, POPUP_MOST.0);
                    let h = size.1.clamp(POPUP_LEAST.1, POPUP_MOST.1);
                    view.set_size_request(w, h);
                },
            );
        }
    };
    let m = measure.clone();
    view.connect_load_changed(move |_, event| {
        if event == webkit6::LoadEvent::Finished {
            m();
            let again = m.clone();
            gtk::glib::timeout_add_local_once(std::time::Duration::from_millis(400), move || {
                again()
            });
        }
    });
    // window.close() in the popup closes it, as Chrome's does.
    let p = pop.downgrade();
    view.connect_close(move |_| {
        if let Some(p) = p.upgrade() {
            p.popdown();
        }
    });
    let (c, v) = (context.clone(), view.clone());
    pop.connect_closed(move |pop| {
        extensions::close_page(&c, &v);
        let pop = pop.clone();
        gtk::glib::idle_add_local_once(move || pop.unparent());
    });
    pop.popup();
    OPEN_POPUP.with(|p| *p.borrow_mut() = Some(pop.downgrade()));
    true
}
