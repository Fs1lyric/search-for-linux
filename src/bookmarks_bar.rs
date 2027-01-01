//! Port of BookmarksBar.swift: the bookmarks bar, the top of the bookmarks
//! in a thin row above the page, as Chrome and Safari have one; the same
//! bar at the top of the column (SideBookmarks); and the menu a right-click
//! on a bookmark or a folder offers in both (BookmarkActions).
//!
//! A folder opens as a menu. What the row can't hold goes into a `»` at its
//! end, a menu of the rest (idea 958): the row once scrolled sideways with
//! nothing to show it did, and only a trackpad could scroll it.
//!
//! Off unless asked for — Settings › Tabs, or ⇧⌘B's menu — since the page
//! gives up a strip of its height to it. It goes when a page takes the
//! whole screen.
//!
//! Icons only (idea 980), also off unless asked for: every bookmark as its
//! icon alone, its name on hover, as Edge's "Show icons only" does, rather
//! than emptying each one's name. Folders keep their names: every folder
//! has the same icon, so a row of them would be a row of guesses.
//!
//! Three things differ from upstream, all GTK:
//!
//!  - **What fits is measured, not laid out and hidden.** Upstream draws
//!    every item, measures each with `onGeometryChange` and fades the ones
//!    past the fit to nothing. Here each item is measured with
//!    `measure()` before the row is filled, so only what fits is built;
//!    `fit` itself is upstream's, and so are its sums.
//!  - **A folder's menu is a GtkPopoverMenu**, not upstream's shared
//!    `BookmarkMenu` NSMenu.
//!  - **Hover is CSS.** `.bookmarks-bar-item:hover` draws what upstream's
//!    `hovering` state does.

use crate::bookmarks::{self, Bookmark, Bookmarks};
use crate::browser::{Browser, BrowserRef, Event};
use gtk::prelude::*;
use std::cell::OnceCell;
use std::rc::Rc;

/// The bar's height, the space between two on it, and the air at its ends.
pub const HEIGHT: i32 = 30;
pub const GAP: f64 = 2.0;
pub const AIR: f64 = 10.0;
/// The `»` at the end, and the space before it.
pub const MORE: f64 = 22.0 + 4.0;

impl Browser {
    /// The bar above the page asked for, for the tab on screen: with
    /// Settings › Show the bookmarks bar only on new tabs, only while that
    /// tab is a new one (idea 1082). Browser.bookmarksBarForTab.
    pub fn bookmarks_bar_for_tab(&self) -> bool {
        crate::prefs::with(|p| {
            p.bookmarks_bar()
                && (!p.bookmarks_new_tab_only()
                    || self.active().map(|t| t.is_blank()).unwrap_or(true))
        })
    }
}

/// How many, from the first, the bar holds in `room`, given their widths:
/// all of them if they fit, or as many as fit beside the `»`
/// (BookmarksBar.fit).
pub fn fit(widths: &[f64], room: f64) -> usize {
    let open = room - 2.0 * AIR;
    let all: f64 = widths.iter().sum::<f64>() + GAP * (widths.len().saturating_sub(1)) as f64;
    if all <= open {
        return widths.len();
    }
    let mut end = 0.0;
    for (index, width) in widths.iter().enumerate() {
        end += if index == 0 { 0.0 } else { GAP } + width;
        if end > open - MORE {
            return index;
        }
    }
    widths.len()
}

/// Its icon alone: renamed to nothing, or every bookmark with icons only.
/// A folder keeps its name (BookmarksBar.Item.bare).
pub fn bare(node: &Bookmark, icons_only: bool) -> bool {
    node.unnamed() || (icons_only && !node.is_folder())
}

/// What hovering it says: with icons only its name (or, without one, its
/// address); otherwise its address, as before (BookmarksBar.Item.tip).
pub fn tip(node: &Bookmark, icons_only: bool) -> String {
    if icons_only && !node.is_folder() {
        node.label()
    } else {
        node.url.clone().unwrap_or_else(|| node.title.clone())
    }
}

/// How tall SideBookmarks is drawn, for the column's sums, which can't wait
/// for a measurement (SideBookmarks.height).
///
/// Nothing here calls it yet: GTK measures the column itself, where
/// upstream's SideBar.rowsEnd has to add the rows up before they are drawn.
/// It is kept, with upstream's own test, for when the column needs the sum
/// (a drop's target row, as SideBar works it out).
#[allow(dead_code)]
pub fn side_height(count: usize, row: f64) -> f64 {
    /// The line under them, and the air either side of it.
    const LINE: f64 = 1.0 + 2.0 * 6.0;
    if count == 0 {
        0.0
    } else {
        count as f64 * row + (count - 1) as f64 * GAP + LINE
    }
}

// MARK: - the bar above the page

/// The bar: the top of the bookmarks in a thin row above the page. Drawn
/// again whenever the bookmarks, the tab on screen or its own settings
/// change, and away altogether unless it is asked for (BookmarksBar.body).
pub fn bar(browser: &BrowserRef) -> gtk::Widget {
    let root = gtk::Box::new(gtk::Orientation::Horizontal, 0);
    root.add_css_class("bookmarks-bar");
    root.set_size_request(-1, HEIGHT);
    let row = gtk::Box::new(gtk::Orientation::Horizontal, GAP as i32);
    row.set_margin_start(AIR as i32);
    row.set_hexpand(true);
    row.set_valign(gtk::Align::Center);
    root.append(&row);
    let more = gtk::MenuButton::new();
    more.add_css_class("bookmarks-bar-more");
    more.add_css_class("flat");
    more.set_has_frame(false);
    // Upstream's chevron.right.2, which Adwaita has no icon for.
    let chevrons = gtk::Label::new(Some("\u{00bb}"));
    chevrons.add_css_class("bookmarks-bar-chevrons");
    more.set_child(Some(&chevrons));
    more.set_tooltip_text(Some("More bookmarks"));
    more.set_valign(gtk::Align::Center);
    more.set_margin_end((AIR - 4.0) as i32);
    root.append(&more);

    // The bar's own right-click menu (BookmarksBar's contextMenu).
    let menu = gtk::gio::Menu::new();
    menu.append(Some("New Folder…"), Some("bar.new-folder"));
    let look = gtk::gio::Menu::new();
    look.append(Some("Show Icons Only"), Some("bar.icons-only"));
    look.append(Some("Show Bookmarks…"), Some("bar.manage"));
    look.append(Some("Hide Bookmarks Bar"), Some("bar.hide"));
    menu.append_section(None, &look);
    let group = gtk::gio::SimpleActionGroup::new();
    let new_folder = gtk::gio::SimpleAction::new("new-folder", None);
    let b = browser.clone();
    new_folder.connect_activate(move |_, _| {
        let b = b.clone();
        ask_new_folder(None, move || b.tell(Event::Bookmarks));
    });
    group.add_action(&new_folder);
    let icons = gtk::gio::SimpleAction::new_stateful(
        "icons-only",
        None,
        &crate::prefs::with(|p| p.bookmarks_icons_only()).to_variant(),
    );
    icons.connect_activate(|a, _| {
        let on = !crate::prefs::with(|p| p.bookmarks_icons_only());
        crate::prefs::with(|p| p.set_bookmarks_icons_only(on));
        a.set_state(&on.to_variant());
    });
    group.add_action(&icons);
    let manage = gtk::gio::SimpleAction::new("manage", None);
    let b = browser.clone();
    manage.connect_activate(move |_, _| {
        b.open(Some("search://bookmarks"), false);
    });
    group.add_action(&manage);
    let hide = gtk::gio::SimpleAction::new("hide", None);
    hide.connect_activate(|_, _| crate::prefs::with(|p| p.set_bookmarks_bar(false)));
    group.add_action(&hide);
    root.insert_action_group("bar", Some(&group));
    let pop = gtk::PopoverMenu::from_model(Some(&menu));
    pop.set_parent(&root);
    pop.set_has_arrow(false);
    let right = gtk::GestureClick::new();
    right.set_button(3);
    let held = pop.clone();
    right.connect_pressed(move |_, _, x, y| {
        held.set_pointing_to(Some(&gtk::gdk::Rectangle::new(x as i32, y as i32, 1, 1)));
        held.popup();
    });
    root.add_controller(right);

    // Settings.swift:686–690. Keep the departing contents until their room
    // has closed. The same Room and curve drive the top tab strip.
    let room = Rc::new(crate::page_hold::Room::new(&root));
    let fill = {
        let room = room.clone();
        let (root, row, more) = (root.clone(), row.clone(), more.clone());
        move |browser: &BrowserRef, glide: bool| {
            // It goes with the tabs when they fold away (Ctrl+S) and when a
            // page takes the whole screen, and it isn't drawn twice when
            // it has moved into the column.
            let shown = browser.bookmarks_bar_for_tab()
                && !crate::prefs::with(|p| p.side_bookmarks())
                && !crate::store::settings().bool(crate::fold::KEY)
                && !crate::windows::of(browser)
                    .is_some_and(|w| crate::full_screen::immersed(&w.window));
            if glide {
                crate::windows::glide_strip(
                    &room,
                    root.upcast_ref(),
                    shown,
                    crate::design::motion::glide_curve(),
                    || {},
                );
                if !shown {
                    return;
                }
            } else if room.fraction().is_none() {
                root.set_visible(shown);
            } else if !shown {
                return;
            }
            while let Some(child) = row.first_child() {
                row.remove(&child);
            }
            if !shown {
                more.set_visible(false);
                return;
            }
            let roots = bookmarks::with(|m| m.roots.clone());
            let icons_only = crate::prefs::with(|p| p.bookmarks_icons_only());
            let available = f64::from(root.width());
            if available <= 0.0 {
                // The first frame-clock allocation will size the bar.
                more.set_visible(!roots.is_empty());
                return;
            }
            // Measure only through the first item that cannot fit even
            // without the overflow button. Everything after it belongs in
            // the menu and needs no button, gesture controller or favicon.
            let mut items = Vec::new();
            let mut widths = Vec::new();
            let mut total = 0.0;
            for node in &roots {
                let widget = item(browser, node, icons_only);
                let width = f64::from(widget.measure(gtk::Orientation::Horizontal, -1).1);
                total += width;
                if !items.is_empty() {
                    total += GAP;
                }
                items.push(widget);
                widths.push(width);
                if total > available - 2.0 * AIR {
                    break;
                }
            }
            let holds = fit(&widths, available);
            for widget in items.iter().take(holds) {
                row.append(widget);
            }
            let hidden = &roots[holds..];
            more.set_visible(!hidden.is_empty());
            if !hidden.is_empty() {
                more.set_popover(Some(&rest(browser, hidden)));
            }
        }
    };
    fill(browser, false);

    let weak = Rc::downgrade(browser);
    let again = fill.clone();
    browser.watch(move |_, e| {
        let Some(browser) = weak.upgrade() else {
            return;
        };
        if matches!(
            e,
            Event::Bookmarks
                | Event::Active
                | Event::Tabs
                | Event::Tab(_, crate::tab::Change::Address)
        ) {
            again(&browser, false);
        }
    });
    let weak = Rc::downgrade(browser);
    let again = fill.clone();
    crate::prefs::watch(move |key| {
        let Some(browser) = weak.upgrade() else {
            return;
        };
        if key.starts_with("bookmarks.") || key == "sidebar" || key == crate::fold::KEY {
            again(&browser, key == "bookmarks.side");
        }
    });
    // What fits changes with the bar's own width — the window resized, the
    // column pulled wider, the side panel opened (upstream's
    // onGeometryChange on `room`). GTK4 gives a widget no signal for its
    // allocation changing, and the first fill runs before the bar has been
    // given one at all, so the width is watched on the frame clock: one
    // integer compared per frame while the bar is on screen, and the row
    // filled again only when it actually moved.
    let weak = Rc::downgrade(browser);
    let again = fill.clone();
    let last = std::cell::Cell::new(-1);
    root.add_tick_callback(move |root, _| {
        let Some(browser) = weak.upgrade() else {
            return gtk::glib::ControlFlow::Break;
        };
        if root.is_visible() && root.width() != last.get() {
            last.set(root.width());
            again(&browser, false);
        }
        gtk::glib::ControlFlow::Continue
    });
    let weak = Rc::downgrade(browser);
    crate::full_screen::when_it_changes(move || {
        if let Some(browser) = weak.upgrade() {
            fill(&browser, false);
        }
    });
    room.root.clone().upcast()
}

/// One on the bar: a folder with its name and a chevron, or a bookmark with
/// its icon and its name — its icon alone when it is renamed to nothing or
/// with icons only (BookmarksBar.Item).
fn item(browser: &BrowserRef, node: &Bookmark, icons_only: bool) -> gtk::Widget {
    let bare = bare(node, icons_only);
    let one = gtk::Box::new(gtk::Orientation::Horizontal, 6);
    one.add_css_class("bookmarks-bar-item");
    one.set_valign(gtk::Align::Center);
    one.set_size_request(if bare { 22 } else { -1 }, 22);
    if !bare {
        one.set_margin_start(8);
        one.set_margin_end(8);
    }
    if node.is_folder() {
        let folder = gtk::Image::from_icon_name("folder-symbolic");
        folder.set_pixel_size(11);
        one.append(&folder);
    } else {
        one.append(&mark(node, 13));
    }
    if !bare {
        let name = gtk::Label::new(Some(&node.title));
        name.add_css_class("bookmarks-bar-name");
        name.set_xalign(0.0);
        name.set_ellipsize(gtk::pango::EllipsizeMode::End);
        name.set_max_width_chars(20);
        one.append(&name);
    }
    if node.is_folder() {
        let down = gtk::Image::from_icon_name("pan-down-symbolic");
        down.set_pixel_size(8);
        down.add_css_class("bookmarks-bar-chevron");
        one.append(&down);
    }
    one.set_tooltip_text(Some(&tip(node, icons_only)));

    let folder_menu: Option<gtk::PopoverMenu> = if node.is_folder() {
        let pop = inside(browser, node);
        pop.set_parent(&one);
        Some(pop)
    } else {
        None
    };
    let click = gtk::GestureClick::new();
    click.set_button(0);
    let (b, n) = (browser.clone(), node.clone());
    let held = folder_menu.clone();
    click.connect_released(move |g, _, _, _| {
        let command = g
            .current_event_state()
            .contains(gtk::gdk::ModifierType::CONTROL_MASK);
        match (g.current_button(), n.is_folder()) {
            // A folder opens its menu; with ⌘, or a middle-click, its
            // bookmarks each open in a tab (idea 959).
            (1, true) if !command => {
                if let Some(pop) = held.as_ref() {
                    pop.popup();
                }
            }
            (1, true) | (2, true) => b.open_all(&n),
            // A bookmark opens; a middle-click opens it in a tab behind.
            (1, false) => {
                if let Some(url) = n.url.as_deref() {
                    b.open_bookmark(url, command);
                }
            }
            (2, false) => {
                if let Some(url) = n.url.as_deref() {
                    b.pick_bookmark(url, true);
                }
            }
            _ => {}
        }
    });
    one.add_controller(click);

    let (b, n) = (browser.clone(), node.clone());
    let menu = actions(browser, node, move || b.tell(Event::Bookmarks));
    menu.set_parent(&one);
    let _ = n;
    let right = gtk::GestureClick::new();
    right.set_button(3);
    right.connect_pressed(move |_, _, _, _| menu.popup());
    one.add_controller(right);
    one.upcast()
}

/// A bookmark's icon, or its letter when there is none, as the tabs show
/// them (Mark).
fn mark(node: &Bookmark, size: i32) -> gtk::Widget {
    if let Some(icon) = crate::icons::with(|f| f.cached(node.address())) {
        let pic = gtk::Image::from_paintable(Some(&icon));
        pic.set_pixel_size(size);
        pic.add_css_class("mark-icon");
        let frame = gtk::Box::new(gtk::Orientation::Horizontal, 0);
        frame.set_size_request(size, size);
        frame.set_valign(gtk::Align::Center);
        frame.append(&pic);
        return frame.upcast();
    }
    let letter = gtk::Label::new(Some(&crate::tab::monogram_for(node.address())));
    letter.add_css_class("mark-letter");
    letter.set_size_request(size, size);
    letter.set_valign(gtk::Align::Center);
    letter.set_halign(gtk::Align::Center);
    letter.upcast()
}

/// A folder's menu: what is in it, folders inside it as submenus
/// (BookmarkMenu.popUp(node)).
fn inside(browser: &BrowserRef, node: &Bookmark) -> gtk::PopoverMenu {
    let group = gtk::gio::SimpleActionGroup::new();
    let open = gtk::gio::SimpleAction::new("open", Some(&String::static_variant_type()));
    let b = browser.clone();
    open.connect_activate(move |_, which| {
        if let Some(url) = which.and_then(|w| w.str().map(str::to_string)) {
            b.open_bookmark(&url, false);
        }
    });
    group.add_action(&open);
    let menu = branch(node.children.as_deref().unwrap_or_default());
    let pop = gtk::PopoverMenu::from_model(Some(&menu));
    pop.insert_action_group("in", Some(&group));
    pop.set_has_arrow(false);
    pop
}

/// A folder's rows, in order, its own folders as submenus.
fn branch(nodes: &[Bookmark]) -> gtk::gio::Menu {
    let menu = gtk::gio::Menu::new();
    if nodes.is_empty() {
        let none = gtk::gio::MenuItem::new(Some("Empty"), None);
        menu.append_item(&none);
        return menu;
    }
    for node in nodes {
        match node.url.as_deref() {
            Some(url) => menu.append(
                Some(&node.label()),
                Some(&format!("in.open::{}", url.replace(':', "\\:"))),
            ),
            None => {
                menu.append_submenu(
                    Some(&node.label()),
                    &branch(node.children.as_deref().unwrap_or_default()),
                );
            }
        }
    }
    menu
}

/// The `»`'s menu: exactly the ones the bar had no room for, in order, as
/// upstream's BookmarkMenu.popUp(hidden, title: "More Bookmarks") does.
fn rest(browser: &BrowserRef, hidden: &[Bookmark]) -> gtk::PopoverMenu {
    let folder = Bookmark::folder("More Bookmarks", hidden.to_vec());
    inside(browser, &folder)
}

// MARK: - SideBookmarks, the same bar at the top of the column

/// The bookmarks bar at the top of the column (Settings › Appearance › Tabs
/// › Show the bookmarks bar in the sidebar): a row for each bookmark and
/// folder on the bar, and a line under them. A bookmark opens as it does
/// from the bar; a folder opens as the bar's menu. With icons only, each is
/// a tile, its name the tooltip (SideBookmarks).
///
/// Upstream takes `compact` from the column's own layout; here the rows read
/// it as they are built, so a column switched to icons only redraws into
/// tiles without being rebuilt.
pub fn side_bookmarks(browser: &BrowserRef) -> gtk::Widget {
    let root = gtk::Box::new(gtk::Orientation::Vertical, 0);
    root.add_css_class("side-bookmarks");
    let rows = gtk::Box::new(gtk::Orientation::Vertical, GAP as i32);
    root.append(&rows);
    let rule = gtk::Separator::new(gtk::Orientation::Horizontal);
    rule.add_css_class("side-bookmarks-line");
    rule.set_margin_top(6);
    rule.set_margin_bottom(6);
    root.append(&rule);

    // Settings.swift:686–690. Keep the departing contents until their room
    // has closed. The same Room and curve drive the top tab strip.
    let room = Rc::new(crate::page_hold::Room::new(&root));
    let fill = {
        let room = room.clone();
        let (root, rows, rule) = (root.clone(), rows.clone(), rule.clone());
        move |browser: &BrowserRef, glide: bool| {
            let shown = crate::prefs::with(|p| p.side_bookmarks());
            if glide {
                crate::windows::glide_strip(
                    &room,
                    root.upcast_ref(),
                    shown,
                    crate::design::motion::glide_curve(),
                    || {},
                );
                if !shown {
                    return;
                }
            } else if room.fraction().is_none() {
                root.set_visible(shown);
            } else if !shown {
                return;
            }
            while let Some(child) = rows.first_child() {
                rows.remove(&child);
            }
            if !shown {
                return;
            }
            let compact = crate::browser_tab_edit::icon_column();
            rows.set_halign(if compact {
                gtk::Align::Center
            } else {
                gtk::Align::Fill
            });
            // As wide as the column's own lines (KeepLine).
            rule.set_margin_start(if compact { 8 } else { 10 });
            rule.set_margin_end(if compact { 8 } else { 10 });
            for node in bookmarks::with(|m| m.roots.clone()) {
                rows.append(&side_row(browser, &node, compact));
            }
        }
    };
    fill(browser, false);
    let weak = Rc::downgrade(browser);
    let again = fill.clone();
    browser.watch(move |_, e| {
        let Some(browser) = weak.upgrade() else {
            return;
        };
        if matches!(e, Event::Bookmarks) {
            again(&browser, false);
        }
    });
    let weak = Rc::downgrade(browser);
    crate::prefs::watch(move |key| {
        let Some(browser) = weak.upgrade() else {
            return;
        };
        if key.starts_with("bookmarks.") || key.starts_with("sidebar") || key.starts_with("tabs.") {
            fill(&browser, key == "bookmarks.side");
        }
    });
    room.root.clone().upcast()
}

/// One row of the column's bar: a tile with icons only, else the mark, the
/// name and a chevron for a folder (SideBookmarks.Row).
fn side_row(browser: &BrowserRef, node: &Bookmark, compact: bool) -> gtk::Widget {
    let title = if node.unnamed() {
        node.host().unwrap_or_else(|| node.title.clone())
    } else {
        node.title.clone()
    };
    let row = gtk::Box::new(gtk::Orientation::Horizontal, 8);
    row.add_css_class("side-bookmark");
    let size = if compact { 16 } else { 15 };
    let glyph: gtk::Widget = if node.is_folder() {
        let folder = gtk::Image::from_icon_name("folder-symbolic");
        folder.set_pixel_size(if compact { 12 } else { 11 });
        folder.upcast()
    } else {
        mark(node, size)
    };
    if compact {
        let tile = crate::design::metrics::ICON_TILE as i32;
        row.set_size_request(tile, tile);
        row.set_halign(gtk::Align::Center);
        glyph.set_halign(gtk::Align::Center);
        glyph.set_hexpand(true);
        row.append(&glyph);
    } else {
        glyph.set_size_request(15, -1);
        row.append(&glyph);
        let name = gtk::Label::new(Some(&title));
        name.add_css_class("side-bookmark-name");
        name.set_xalign(0.0);
        name.set_hexpand(true);
        name.set_ellipsize(gtk::pango::EllipsizeMode::End);
        row.append(&name);
        if node.is_folder() {
            // Opens as a menu, as on the bar: not a folder that folds open
            // in place, as the pinned ones do.
            let next = gtk::Image::from_icon_name("pan-end-symbolic");
            next.set_pixel_size(8);
            row.append(&next);
        }
        row.set_margin_start(10);
        row.set_margin_end(10);
        row.set_size_request(-1, crate::side::row_height());
    }
    row.set_tooltip_text(Some(&if compact {
        title
    } else {
        node.url.clone().unwrap_or_else(|| node.title.clone())
    }));

    let folder_menu: Option<gtk::PopoverMenu> = if node.is_folder() {
        let pop = inside(browser, node);
        pop.set_parent(&row);
        Some(pop)
    } else {
        None
    };
    let click = gtk::GestureClick::new();
    click.set_button(0);
    let (b, n) = (browser.clone(), node.clone());
    let held = folder_menu;
    click.connect_released(move |g, _, _, _| {
        let command = g
            .current_event_state()
            .contains(gtk::gdk::ModifierType::CONTROL_MASK);
        match (g.current_button(), n.is_folder()) {
            (1, true) if !command => {
                if let Some(pop) = held.as_ref() {
                    pop.popup();
                }
            }
            (1, true) | (2, true) => b.open_all(&n),
            (1, false) => {
                if let Some(url) = n.url.as_deref() {
                    b.open_bookmark(url, command);
                }
            }
            (2, false) => {
                if let Some(url) = n.url.as_deref() {
                    b.pick_bookmark(url, true);
                }
            }
            _ => {}
        }
    });
    row.add_controller(click);
    // A sidebar can contain the entire library. Build a context menu only
    // for a bookmark whose menu the user opens.
    let (browser, node) = (browser.clone(), node.clone());
    let menu = OnceCell::new();
    let right = gtk::GestureClick::new();
    right.set_button(3);
    right.connect_pressed(move |click, _, _, _| {
        let Some(row) = click.widget() else {
            return;
        };
        menu.get_or_init(|| {
            let updated = browser.clone();
            let menu = actions(&browser, &node, move || updated.tell(Event::Bookmarks));
            menu.set_parent(&row);
            menu
        })
        .popup();
    });
    row.add_controller(right);
    row.upcast()
}

// MARK: - what the bar's menus open (Browser's openers)

impl Browser {
    /// Browser.pickBookmark: a bookmark picked from the bar or one of its
    /// menus, in a tab of its own with a middle-click or ⌘, in front
    /// otherwise.
    pub fn pick_bookmark(self: &Rc<Self>, url: &str, in_new_tab: bool) {
        if in_new_tab {
            self.open(Some(url), true);
        } else {
            self.open_bookmark(url, false);
        }
    }

    /// Browser.openAll: every bookmark in a folder, each in a tab of its
    /// own, the folders inside it left alone — a middle-click on the bar's
    /// folder, or Open All in New Tabs (idea 959).
    pub fn open_all(self: &Rc<Self>, node: &Bookmark) {
        for url in node
            .children
            .as_deref()
            .unwrap_or_default()
            .iter()
            .filter_map(|k| k.url.clone())
        {
            self.open(Some(&url), true);
        }
    }

    /// Browser.openInNewWindow: a window of its own for them, the first in
    /// its tab and the rest behind it. Nothing opens for nothing.
    pub fn open_in_new_window(self: &Rc<Self>, urls: &[String]) {
        if urls.is_empty() {
            return;
        }
        let Some(app) = gtk::gio::Application::default().and_downcast::<gtk::Application>() else {
            return;
        };
        let window = crate::windows::open_in(&app, &self.space.borrow());
        for (i, url) in urls.iter().enumerate() {
            window.browser.open(Some(url), i > 0);
        }
        // The empty tab a new window starts with goes once the pages are in
        // (upstream's `for blank in fresh.tabs where blank.isBlank`).
        let blanks: Vec<_> = window
            .browser
            .tabs
            .borrow()
            .iter()
            .filter(|t| t.is_blank() && t.pin.borrow().is_none())
            .cloned()
            .collect();
        for blank in blanks {
            window.browser.close(&blank.id);
        }
    }

    /// Browser.openShy: in a tab that keeps nothing, in front.
    pub fn open_shy(self: &Rc<Self>, url: &str) {
        self.new_shy_tab();
        if let Some(tab) = self.active() {
            tab.go(url);
        }
        self.editing.set(false);
        self.typed.borrow_mut().clear();
        self.tell(Event::Field);
    }

    /// Browser.openInTabGroup: every bookmark in a folder in one named
    /// group. A group named already doesn't wait for a name, as a group made
    /// by hand does.
    pub fn open_in_tab_group(self: &Rc<Self>, urls: &[String], named: &str) {
        if urls.is_empty() || !crate::browser_tab_groups::uses_tab_groups() {
            return;
        }
        let mut group: Option<String> = None;
        for url in urls {
            let tab = self.open(Some(url), true);
            match group.as_deref() {
                Some(id) => self.move_to_group(&tab, Some(id)),
                None => {
                    let id = self.add_tab_group(&tab);
                    self.rename_tab_group(&id, named);
                    group = Some(id);
                }
            }
        }
        // Named already: nothing waits for a name to be typed.
        *self.editing_group.borrow_mut() = None;
        self.groups_changed();
    }

    /// Browser.openInSplit: the page beside the one on screen.
    pub fn open_bookmark_in_split(self: &Rc<Self>, url: &str) {
        let tab = self.open(Some(url), true);
        self.open_in_split(&tab.id);
    }
}

// MARK: - BookmarkActions, the menu a right-click offers

/// What a right-click on a bookmark or a folder offers, on the bar above the
/// page and in the column alike (BookmarkActions).
pub fn actions(
    browser: &BrowserRef,
    node: &Bookmark,
    after: impl Fn() + Clone + 'static,
) -> gtk::PopoverMenu {
    let menu = gtk::gio::Menu::new();
    let group = gtk::gio::SimpleActionGroup::new();
    let act = |name: &str, f: Box<dyn Fn()>| {
        let a = gtk::gio::SimpleAction::new(name, None);
        a.connect_activate(move |_, _| f());
        group.add_action(&a);
    };

    if node.is_folder() {
        let urls = bookmarks::urls(node.children.as_deref().unwrap_or_default());
        let open = gtk::gio::Menu::new();
        open.append(Some("Open All in New Tabs"), Some("bookmark.open-all"));
        open.append(Some("Open All in New Window"), Some("bookmark.open-window"));
        if crate::browser_tab_groups::uses_tab_groups() {
            open.append(Some("Open All in Tab Group"), Some("bookmark.open-group"));
        }
        menu.append_section(None, &open);
        let (b, n) = (browser.clone(), node.clone());
        act("open-all", Box::new(move || b.open_all(&n)));
        let (b, u) = (browser.clone(), urls.clone());
        act("open-window", Box::new(move || b.open_in_new_window(&u)));
        let (b, u, name) = (browser.clone(), urls, node.title.clone());
        act(
            "open-group",
            Box::new(move || b.open_in_tab_group(&u, &name)),
        );

        let edit = gtk::gio::Menu::new();
        edit.append(Some("Rename…"), Some("bookmark.rename"));
        edit.append(Some("New Folder Inside…"), Some("bookmark.new-folder"));
        menu.append_section(None, &edit);
        let (id, again) = (node.id.clone(), after.clone());
        act(
            "new-folder",
            Box::new(move || ask_new_folder(Some(&id), again.clone())),
        );
    } else {
        let url = node.url.clone().unwrap_or_default();
        let open = gtk::gio::Menu::new();
        open.append(Some("Open in New Tab"), Some("bookmark.open-new"));
        open.append(Some("Open in New Window"), Some("bookmark.open-window"));
        // prefs.splitView is always on upstream, so Open in Split View is
        // always offered (see address_commands).
        open.append(Some("Open in Split View"), Some("bookmark.open-split"));
        open.append(Some("Open in Private Tab"), Some("bookmark.open-shy"));
        menu.append_section(None, &open);
        let (b, u) = (browser.clone(), url.clone());
        act("open-new", Box::new(move || b.pick_bookmark(&u, true)));
        let (b, u) = (browser.clone(), vec![url.clone()]);
        act("open-window", Box::new(move || b.open_in_new_window(&u)));
        let (b, u) = (browser.clone(), url.clone());
        act("open-split", Box::new(move || b.open_bookmark_in_split(&u)));
        let (b, u) = (browser.clone(), url.clone());
        act("open-shy", Box::new(move || b.open_shy(&u)));

        let edit = gtk::gio::Menu::new();
        edit.append(Some("Rename…"), Some("bookmark.rename"));
        edit.append(Some("Edit Address…"), Some("bookmark.address"));
        edit.append(Some("Copy Link"), Some("bookmark.copy"));
        menu.append_section(None, &edit);
        let (id, again) = (node.id.clone(), after.clone());
        act("address", Box::new(move || ask_address(&id, again.clone())));
        let u = url;
        act(
            "copy",
            Box::new(move || {
                if let Some(d) = gtk::gdk::Display::default() {
                    d.clipboard().set_text(&u);
                }
            }),
        );
    }

    let (id, title, again) = (node.id.clone(), node.label(), after.clone());
    act(
        "rename",
        Box::new(move || ask_rename(&id, &title, again.clone())),
    );

    // Move to: every folder but this one and the ones inside it.
    let targets: Vec<(Bookmark, usize)> = bookmarks::with(|m| Bookmarks::folders(&m.roots, 0))
        .into_iter()
        .filter(|(f, _)| !Bookmarks::holds(&f.id, node))
        .collect();
    let last = gtk::gio::Menu::new();
    if !targets.is_empty() {
        let into = gtk::gio::Menu::new();
        for (folder, depth) in &targets {
            into.append(
                Some(&format!("{}{}", "   ".repeat(*depth), folder.title)),
                Some(&format!("bookmark.move::{}", folder.id)),
            );
        }
        last.append_submenu(Some("Move to"), &into);
        let (id, again) = (node.id.clone(), after.clone());
        let move_to = gtk::gio::SimpleAction::new("move", Some(&String::static_variant_type()));
        move_to.connect_activate(move |_, which| {
            let Some(folder) = which.and_then(|w| w.str().map(str::to_string)) else {
                return;
            };
            bookmarks::with(|m| m.move_into(&id, Some(&folder)));
            again();
        });
        group.add_action(&move_to);
    }
    last.append(Some("Remove"), Some("bookmark.remove"));
    menu.append_section(None, &last);
    let (id, again) = (node.id.clone(), after.clone());
    act(
        "remove",
        Box::new(move || {
            bookmarks::with(|m| m.remove(&id));
            again();
        }),
    );

    let pop = gtk::PopoverMenu::from_model(Some(&menu));
    pop.insert_action_group("bookmark", Some(&group));
    pop.set_has_arrow(false);
    pop
}

/// Bookmarks.askRename, .askAddress, .askNewFolder: the one field each
/// wants, in the port's own ask_name sheet (Dialogs.swift).
fn ask_rename(id: &str, title: &str, after: impl Fn() + 'static) {
    let Some(win) = crate::windows::front() else {
        return;
    };
    let id = id.to_string();
    crate::dialogs::ask_name(
        &win.window,
        "Rename",
        title,
        "Name",
        "Rename",
        move |name| {
            bookmarks::with(|m| m.rename(&id, name));
            after();
        },
    );
}

fn ask_address(id: &str, after: impl Fn() + 'static) {
    let Some(win) = crate::windows::front() else {
        return;
    };
    let was = bookmarks::with(|m| m.bookmark(id))
        .and_then(|b| b.url)
        .unwrap_or_default();
    let id = id.to_string();
    crate::dialogs::ask_name(
        &win.window,
        "Edit Address",
        &was,
        "Address",
        "Save",
        move |typed| {
            // An address it can't open leaves the bookmark as it was,
            // rather than keeping words as a URL.
            let Some(url) = crate::address::url(typed) else {
                return;
            };
            bookmarks::with(|m| m.update(&id, None, Some(&url)));
            after();
        },
    );
}

fn ask_new_folder(inside: Option<&str>, after: impl Fn() + 'static) {
    let Some(win) = crate::windows::front() else {
        return;
    };
    let inside = inside.map(str::to_string);
    crate::dialogs::ask_name(
        &win.window,
        "New Folder",
        "",
        "Name",
        "Create",
        move |name| {
            let name = if name.trim().is_empty() {
                "New Folder"
            } else {
                name.trim()
            };
            bookmarks::with(|m| {
                m.insert(Bookmark::folder(name, vec![]), inside.as_deref());
            });
            after();
        },
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    fn site(title: &str, url: &str) -> Bookmark {
        Bookmark::site(title, url)
    }

    /// BookmarksBar.fit: all of them when they fit, and as many as fit
    /// beside the `»` when they don't (idea 958).
    #[test]
    fn what_the_bar_holds_and_what_goes_into_the_more_menu() {
        // Three narrow ones in a wide bar: all of them, no ».
        let widths = vec![80.0, 80.0, 80.0];
        assert_eq!(fit(&widths, 600.0), 3);
        // Exactly the room they need, air and gaps and all: still all.
        let snug = widths.iter().sum::<f64>() + 2.0 * GAP + 2.0 * AIR;
        assert_eq!(fit(&widths, snug), 3);
        // A hair less: the » comes in and takes its own room with it, so
        // fewer fit than the overflow of one width would suggest.
        assert_eq!(fit(&widths, snug - 1.0), 2);
        // No room for even the first beside the »: none are shown, and all
        // of them are in the menu.
        assert_eq!(fit(&widths, 2.0 * AIR + MORE + 10.0), 0);
        // Nothing to fit.
        assert_eq!(fit(&[], 600.0), 0);
    }

    /// BookmarksBar.Item.bare and .tip: a bookmark renamed to nothing is its
    /// icon alone with its address on hover; with icons only every bookmark
    /// is, with its name on hover (idea 980). A folder keeps its name.
    #[test]
    fn icons_only_leaves_the_folders_named() {
        let named = site("Example", "https://example.com/");
        let unnamed = site("  ", "https://nameless.test/");
        let folder = Bookmark::folder("Reading", vec![]);

        assert!(!bare(&named, false));
        assert!(bare(&unnamed, false), "renamed to nothing: its icon alone");
        assert!(bare(&named, true), "icons only");
        assert!(!bare(&folder, true), "a folder keeps its name");

        assert_eq!(tip(&named, false), "https://example.com/");
        assert_eq!(tip(&named, true), "Example", "icons only: its name");
        assert_eq!(
            tip(&unnamed, true),
            "nameless.test",
            "with no name, its address"
        );
        assert_eq!(tip(&folder, true), "Reading");
    }

    /// SideBookmarksTests.testHeightAddsUpRowsGapsAndTheLine.
    #[test]
    fn the_columns_bar_adds_up_rows_gaps_and_the_line() {
        assert_eq!(side_height(0, 28.0), 0.0);
        assert_eq!(side_height(1, 28.0), 28.0 + 13.0);
        assert_eq!(side_height(4, 28.0), 4.0 * 28.0 + 3.0 * 2.0 + 13.0);
        assert_eq!(side_height(2, 32.0), 2.0 * 32.0 + 2.0 + 13.0);
    }

    /// SideBookmarksTests.testOffUnlessAskedForAndOnlyDownASide and
    /// .testOnlyWithTheBarShown: Prefs.sideBookmarks is off unless asked
    /// for, needs the tabs down a side, and needs the bar shown at all — the
    /// switch under a hidden bar does nothing.
    #[test]
    fn the_bar_in_the_column_is_off_unless_asked_for_and_only_down_a_side() {
        crate::prefs::with(|p| {
            let (bar, side, sidebar) = (p.bookmarks_bar(), p.bookmarks_in_sidebar(), p.sidebar());
            p.set_sidebar(true);
            p.set_bookmarks_bar(true);
            p.set_bookmarks_in_sidebar(false);
            assert!(!p.side_bookmarks(), "off unless asked for");
            p.set_bookmarks_in_sidebar(true);
            assert!(p.side_bookmarks());
            p.set_bookmarks_bar(false);
            assert!(
                !p.side_bookmarks(),
                "the bar hidden is hidden in the column too"
            );
            p.set_bookmarks_bar(true);
            p.set_sidebar(false);
            assert!(
                !p.side_bookmarks(),
                "with the tabs across the top the bar stays above the page"
            );
            // Turned off, the bar above the page comes back as it was
            // (testTheBarAboveThePageKeepsItsOwnSwitch).
            p.set_bookmarks_in_sidebar(false);
            assert!(p.bookmarks_bar());
            p.set_bookmarks_bar(bar);
            p.set_bookmarks_in_sidebar(side);
            p.set_sidebar(sidebar);
        });
    }

    /// BookmarksBarMenuTests.testOpenInPrivateTabIsPrivateAndInFront: Open
    /// in Private Tab keeps nothing, and lands in front.
    #[test]
    fn open_in_private_tab_is_private_and_in_front() {
        crate::move_picked::tests::on_webkit(|| {
            let b = Browser::new("test-bar-shy");
            let before = b.tabs.borrow().len();
            b.open_shy("https://example.com/a");
            assert_eq!(b.tabs.borrow().len(), before + 1);
            let tab = b.active().expect("a tab in front");
            assert!(tab.shy, "Open in Private Tab keeps nothing");
            assert!(!b.editing.get());
            b.close_all();
        });
    }

    /// BookmarksBarMenuTests.testOpenAllInTabGroupNamesTheGroupAfterTheFolder:
    /// one group, named after the folder, and it doesn't wait for a name.
    /// Nothing opens for an empty folder.
    #[test]
    fn open_all_in_tab_group_names_the_group_after_the_folder() {
        crate::move_picked::tests::on_webkit(|| {
            let b = Browser::new("test-bar-group");
            let none = b.tabs.borrow().len();
            b.open_in_tab_group(&[], "Nothing");
            assert_eq!(b.tabs.borrow().len(), none, "nothing opens for nothing");

            let urls: Vec<String> = (1..=3)
                .map(|i| format!("https://example.com/{i}"))
                .collect();
            b.open_in_tab_group(&urls, "Reading");
            let group = b
                .tab_groups
                .borrow()
                .iter()
                .find(|g| g.name == "Reading")
                .cloned();
            let group = group.expect("a group named after the folder");
            assert!(
                b.editing_group.borrow().is_none(),
                "a group named already doesn't wait for a name"
            );
            assert_eq!(b.tabs_in(Some(&group.id)).len(), 3);
            b.close_all();
        });
    }

    /// Browser.openAll: every bookmark in the folder, each in its own tab;
    /// the folders inside it are left alone (idea 959).
    #[test]
    fn open_all_takes_the_bookmarks_and_leaves_the_folders() {
        crate::move_picked::tests::on_webkit(|| {
            let b = Browser::new("test-bar-open-all");
            let before = b.tabs.borrow().len();
            let folder = Bookmark::folder(
                "Mixed",
                vec![
                    site("One", "https://one.test/"),
                    Bookmark::folder("Deeper", vec![site("Deep", "https://deep.test/")]),
                    site("Two", "https://two.test/"),
                ],
            );
            b.open_all(&folder);
            assert_eq!(
                b.tabs.borrow().len(),
                before + 2,
                "the two bookmarks, not what is in the folder inside it"
            );
            b.close_all();
        });
    }

    /// Bookmarks.holds: a folder is never offered as somewhere to move
    /// itself, or anything it already holds.
    #[test]
    fn a_folder_never_moves_into_itself_or_its_own() {
        let inner = Bookmark::folder("Inner", vec![site("a", "https://a.test/")]);
        let (inner_id, deep_id) = (
            inner.id.clone(),
            inner.children.as_ref().unwrap()[0].id.clone(),
        );
        let outer = Bookmark::folder("Outer", vec![inner]);
        assert!(Bookmarks::holds(&outer.id, &outer), "itself");
        assert!(Bookmarks::holds(&inner_id, &outer), "a folder inside it");
        assert!(Bookmarks::holds(&deep_id, &outer), "a bookmark inside that");
        let other = Bookmark::folder("Other", vec![]);
        assert!(!Bookmarks::holds(&other.id, &outer));
    }
}
