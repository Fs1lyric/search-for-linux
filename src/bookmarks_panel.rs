//! Port of Bookmarks.swift's BookmarksPanel and BookmarkOutline: the
//! bookmarks manager as a panel of its own, drawn with Plate's pieces
//! rather than as an HTML page — the field across the top, the tree of
//! folders and sites in a card, and the foot that says how many there are
//! and brings more in.
//!
//! Owed: the foot's File… (Browser.importFile has no Linux counterpart
//! yet: nothing picks a file to bring in), New Folder…, and dragging rows
//! to put them in order (BookmarkOutline's Aim and spring).
//!
//! What a search finds is flat, each hit with the folders it is in, and
//! Show takes it back to the tree with the way down to it open.

use crate::bookmarks::{self, Bookmark};
use crate::plate;
use gtk::prelude::*;
use std::cell::RefCell;
use std::rc::Rc;

/// Every line that shows, the folders in `expanded` open, in order
/// (BookmarkOutline.lines).
pub fn lines(
    nodes: &[Bookmark],
    expanded: &std::collections::HashSet<String>,
    depth: usize,
    out: &mut Vec<(Bookmark, usize, bool, bool)>,
) {
    for node in nodes {
        let is_open = node.is_folder() && expanded.contains(&node.id);
        out.push((node.clone(), depth, is_open, false));
        if !is_open {
            continue;
        }
        match node.children.as_ref() {
            Some(kids) if !kids.is_empty() => lines(kids, expanded, depth + 1, out),
            // The "Empty" line under an open folder holding nothing.
            _ => out.push((node.clone(), depth, true, true)),
        }
    }
}

/// The way down to a node, so a hit found by searching can be shown where
/// it lives (Bookmarks.path(to:)).
pub fn path_to(nodes: &[Bookmark], id: &str) -> Option<Vec<String>> {
    for node in nodes {
        if node.id == id {
            return Some(vec![node.id.clone()]);
        }
        if let Some(kids) = node.children.as_ref()
            && let Some(mut under) = path_to(kids, id)
        {
            under.insert(0, node.id.clone());
            return Some(under);
        }
    }
    None
}

/// `search://bookmarks` in its tab: the panel, not a page.
pub fn panel(browser: &crate::browser::BrowserRef) -> gtk::Widget {
    let plate = Rc::new(plate::Plate::new("Bookmarks", 600, true, || {}));
    let column = gtk::Box::new(gtk::Orientation::Vertical, 14);
    let hunt = plate::hunt("Search bookmarks");
    column.append(&hunt);
    let held = gtk::ScrolledWindow::new();
    held.set_policy(gtk::PolicyType::Never, gtk::PolicyType::Automatic);
    held.set_min_content_height(440);
    held.set_max_content_height(440);
    held.set_propagate_natural_height(true);
    let list = gtk::Box::new(gtk::Orientation::Vertical, 0);
    held.set_child(Some(&list));
    column.append(&held);
    plate.content.append(&column);

    // The foot: where to bring bookmarks in from, a new folder, and how
    // many there are.
    let count = plate::foot_text("", false);
    let bring = plate::foot_text("Bring in from", true);
    plate.foot.append(&bring);
    {
        let b = browser.clone();
        plate.foot.append(&plate::pill("Bring in…", false, move || {
            b.open(Some("search://import"), false);
        }));
    }
    let spring = gtk::Box::new(gtk::Orientation::Horizontal, 0);
    spring.set_hexpand(true);
    plate.foot.append(&spring);
    plate.foot.append(&count);
    plate.show_foot();

    let expanded: Rc<RefCell<std::collections::HashSet<String>>> =
        Rc::new(RefCell::new(std::collections::HashSet::new()));
    let query = Rc::new(RefCell::new(String::new()));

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
        let (list, count, expanded, query, browser, hunt) = (
            list.clone(),
            count.clone(),
            expanded.clone(),
            query.clone(),
            browser.clone(),
            hunt.clone(),
        );
        let redraw = redraw.clone();
        Rc::new(move || {
            while let Some(c) = list.first_child() {
                list.remove(&c);
            }
            let (roots, total) = bookmarks::with(|b| (b.roots.clone(), b.count()));
            count.set_text(&if total == 1 {
                "1 bookmark".to_string()
            } else {
                format!("{total} bookmarks")
            });
            let text = query.borrow().clone();
            if roots.is_empty() {
                let card = plate::card();
                card.append(&plate::nothing(
                    "Nothing kept yet. Add this page with Ctrl+Shift+B, or bring yours in below.",
                ));
                list.append(&card);
                return;
            }
            if !text.is_empty() {
                // What the search finds, flat, each with the folders it is
                // in. Nothing here is dragged (BookmarksPanel.found).
                let hits = bookmarks::with(|b| b.matches(&text));
                let card = plate::card();
                if hits.is_empty() {
                    card.append(&plate::nothing("Nothing matches."));
                } else {
                    for (i, (node, path)) in hits.iter().enumerate() {
                        if i > 0 {
                            card.append(&plate::rule(Some(40)));
                        }
                        card.append(&found_row(
                            node,
                            path,
                            &browser,
                            &expanded,
                            &query,
                            &hunt,
                            redraw.clone(),
                        ));
                    }
                }
                list.append(&card);
                return;
            }
            let mut shown = vec![];
            lines(&roots, &expanded.borrow(), 0, &mut shown);
            let card = plate::card();
            for (node, depth, is_open, empty) in shown {
                card.append(&row(
                    &node,
                    depth,
                    is_open,
                    empty,
                    &browser,
                    &expanded,
                    redraw.clone(),
                ));
            }
            list.append(&card);
        })
    };
    *draw.borrow_mut() = Some(paint.clone());

    {
        let (query, redraw) = (query.clone(), redraw.clone());
        hunt.connect_search_changed(move |e| {
            *query.borrow_mut() = e.text().to_string();
            redraw();
        });
    }
    // Return in the field: the first site found (BookmarksPanel.openFirst).
    {
        let (query, browser) = (query.clone(), browser.clone());
        hunt.connect_activate(move |_| {
            let text = query.borrow().clone();
            let first = bookmarks::with(|b| {
                b.matches(&text)
                    .into_iter()
                    .find_map(|(node, _)| node.url.clone())
            });
            if let Some(url) = first {
                open_bookmark(&browser, &url, false);
            }
        });
    }
    paint();
    plate.root.clone().upcast()
}

/// Browser.openBookmark: from the Bookmarks tab the bookmark opens in it,
/// as Chrome's manager does; held, it opens in a tab of its own.
fn open_bookmark(browser: &crate::browser::BrowserRef, url: &str, in_new_tab: bool) {
    let here = browser.active();
    let in_place = !in_new_tab
        && here.as_ref().is_some_and(|t| {
            t.pin.borrow().is_none()
                && (t.is_blank()
                    || t.page()
                        .is_some_and(|p| p.kind == crate::internal_pages::Kind::Bookmarks))
        });
    match (in_place, here) {
        (true, Some(t)) => {
            t.go(url);
            browser.end_editing();
        }
        _ => {
            browser.open(Some(url), false);
        }
    }
}

/// One line of the outline: a folder that opens in place, or a bookmark
/// that opens out to a page (BookmarkOutline.Row).
fn row(
    node: &Bookmark,
    depth: usize,
    is_open: bool,
    empty: bool,
    browser: &crate::browser::BrowserRef,
    expanded: &Rc<RefCell<std::collections::HashSet<String>>>,
    redraw: impl Fn() + Clone + 'static,
) -> gtk::Widget {
    let b = gtk::Box::new(gtk::Orientation::Horizontal, 8);
    b.add_css_class("bookmark-row");
    b.set_margin_start(6 + depth as i32 * 16);
    b.set_margin_end(6);
    if empty {
        let none = gtk::Label::new(Some("Empty"));
        none.add_css_class("bookmark-empty");
        none.set_xalign(0.0);
        b.set_margin_start(6 + (depth as i32 + 1) * 16);
        b.append(&none);
        return b.upcast();
    }
    if node.is_folder() {
        let arrow = gtk::Image::from_icon_name(if is_open {
            "pan-down-symbolic"
        } else {
            "pan-end-symbolic"
        });
        arrow.add_css_class("bookmark-arrow");
        arrow.set_pixel_size(9);
        b.append(&arrow);
        let folder = gtk::Image::from_icon_name("folder-symbolic");
        folder.set_pixel_size(12);
        b.append(&folder);
    } else {
        let gap = gtk::Box::new(gtk::Orientation::Horizontal, 0);
        gap.set_size_request(10, -1);
        b.append(&gap);
        let letter = gtk::Label::new(Some(&crate::tab::monogram_for(node.url.as_deref())));
        letter.add_css_class("offer-mark");
        letter.set_size_request(15, 15);
        b.append(&letter);
    }
    // One without a name reads as its address, a shade lighter.
    let name = gtk::Label::new(Some(&node.label()));
    name.add_css_class("bookmark-name");
    if node.title.trim().is_empty() {
        name.add_css_class("unnamed");
    }
    name.set_xalign(0.0);
    name.set_hexpand(true);
    name.set_ellipsize(gtk::pango::EllipsizeMode::End);
    b.append(&name);
    if let Some(kids) = node.children.as_ref().filter(|k| !k.is_empty()) {
        let n = gtk::Label::new(Some(&bookmarks::count(kids).to_string()));
        n.add_css_class("bookmark-count");
        b.append(&n);
    }

    let click = gtk::GestureClick::new();
    click.set_button(0);
    let (id, url, folder) = (node.id.clone(), node.url.clone(), node.is_folder());
    let (br, exp, again) = (browser.clone(), expanded.clone(), redraw.clone());
    click.connect_released(move |g, _, _, _| match (g.current_button(), folder) {
        // A folder opens in place; a bookmark opens out to a page, and
        // the middle button opens it in a tab of its own.
        (1, true) => {
            let mut e = exp.borrow_mut();
            if !e.remove(&id) {
                e.insert(id.clone());
            }
            drop(e);
            again();
        }
        (1, false) => {
            if let Some(u) = url.as_ref() {
                open_bookmark(&br, u, false);
            }
        }
        (2, false) => {
            if let Some(u) = url.as_ref() {
                open_bookmark(&br, u, true);
            }
        }
        _ => {}
    });
    b.add_controller(click);

    // The row's menu: open, rename and remove (BookmarkMenu).
    let menu = gtk::gio::Menu::new();
    if !node.is_folder() {
        menu.append(Some("Open in New Tab"), Some("bookmark.open-new"));
    }
    menu.append(Some("Rename…"), Some("bookmark.rename"));
    menu.append(Some("Remove"), Some("bookmark.remove"));
    let group = gtk::gio::SimpleActionGroup::new();
    {
        let (br, url) = (browser.clone(), node.url.clone());
        let a = gtk::gio::SimpleAction::new("open-new", None);
        a.connect_activate(move |_, _| {
            if let Some(u) = url.as_ref() {
                open_bookmark(&br, u, true);
            }
        });
        group.add_action(&a);
    }
    {
        let (id, title, again) = (node.id.clone(), node.label(), redraw.clone());
        let a = gtk::gio::SimpleAction::new("rename", None);
        a.connect_activate(move |_, _| {
            let Some(win) = crate::windows::front() else {
                return;
            };
            let (id, again) = (id.clone(), again.clone());
            crate::dialogs::ask_name(
                &win.window,
                "Rename",
                &title,
                "Name",
                "Rename",
                move |name| {
                    bookmarks::with(|b| b.rename(&id, name));
                    again();
                },
            );
        });
        group.add_action(&a);
    }
    {
        let (id, again) = (node.id.clone(), redraw.clone());
        let a = gtk::gio::SimpleAction::new("remove", None);
        a.connect_activate(move |_, _| {
            bookmarks::with(|b| b.remove(&id));
            again();
        });
        group.add_action(&a);
    }
    b.insert_action_group("bookmark", Some(&group));
    let pop = gtk::PopoverMenu::from_model(Some(&menu));
    pop.set_parent(&b);
    pop.set_has_arrow(false);
    let right = gtk::GestureClick::new();
    right.set_button(3);
    right.connect_pressed(move |_, _, _, _| pop.popup());
    b.add_controller(right);
    b.upcast()
}

/// One line of what was found: its title, then where it is
/// (BookmarksPanel.Found). Show takes it back to the tree, opened down to
/// it.
#[allow(clippy::too_many_arguments)]
fn found_row(
    node: &Bookmark,
    path: &[String],
    browser: &crate::browser::BrowserRef,
    expanded: &Rc<RefCell<std::collections::HashSet<String>>>,
    query: &Rc<RefCell<String>>,
    hunt: &gtk::SearchEntry,
    redraw: impl Fn() + Clone + 'static,
) -> gtk::Widget {
    let b = gtk::Box::new(gtk::Orientation::Horizontal, 8);
    b.add_css_class("bookmark-row");
    b.set_margin_start(6);
    b.set_margin_end(6);
    let letter = gtk::Label::new(Some(&crate::tab::monogram_for(node.url.as_deref())));
    letter.add_css_class("offer-mark");
    letter.set_size_request(15, 15);
    b.append(&letter);
    let text = gtk::Box::new(gtk::Orientation::Vertical, 1);
    text.set_hexpand(true);
    let name = gtk::Label::new(Some(&node.label()));
    name.add_css_class("bookmark-name");
    name.set_xalign(0.0);
    name.set_ellipsize(gtk::pango::EllipsizeMode::End);
    text.append(&name);
    if !path.is_empty() {
        let where_it_is = gtk::Label::new(Some(&path.join(" › ")));
        where_it_is.add_css_class("bookmark-path");
        where_it_is.set_xalign(0.0);
        where_it_is.set_ellipsize(gtk::pango::EllipsizeMode::End);
        text.append(&where_it_is);
    }
    b.append(&text);
    // A folder is shown in the tree instead of opened.
    if let Some(url) = node.url.clone() {
        let br = browser.clone();
        b.append(&plate::pill("Open", false, move || {
            open_bookmark(&br, &url, false);
        }));
    }
    {
        let (id, exp, query, hunt, again) = (
            node.id.clone(),
            expanded.clone(),
            query.clone(),
            hunt.clone(),
            redraw.clone(),
        );
        let folder = node.is_folder();
        b.append(&plate::pill("Show", false, move || {
            let way = bookmarks::with(|b| path_to(&b.roots, &id)).unwrap_or_default();
            let mut e = exp.borrow_mut();
            for step in way {
                e.insert(step);
            }
            if folder {
                e.insert(id.clone());
            }
            drop(e);
            query.borrow_mut().clear();
            hunt.set_text("");
            again();
        }));
    }
    b.upcast()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tree() -> Vec<Bookmark> {
        let inner = Bookmark::folder("Inner", vec![Bookmark::site("Deep", "https://deep.test/")]);
        let empty = Bookmark::folder("Empty", vec![]);
        vec![
            Bookmark::site("Top", "https://top.test/"),
            Bookmark::folder("Outer", vec![inner, empty]),
        ]
    }

    #[test]
    fn a_closed_folder_hides_what_is_in_it_and_an_open_empty_one_says_so() {
        // BookmarkOutline.lines: the folders in `expanded` open, in order.
        let roots = tree();
        let mut shut = vec![];
        lines(&roots, &Default::default(), 0, &mut shut);
        assert_eq!(shut.len(), 2);

        let mut open = std::collections::HashSet::new();
        open.insert(roots[1].id.clone());
        let mut rows = vec![];
        lines(&roots, &open, 0, &mut rows);
        // Top, Outer, then its two folders at a depth of one.
        assert_eq!(rows.len(), 4);
        assert_eq!(rows[2].1, 1);
        assert!(!rows[2].3);

        // The empty one, opened, has its "Empty" line under it.
        let empty = roots[1].children.as_ref().unwrap()[1].id.clone();
        open.insert(empty);
        let mut rows = vec![];
        lines(&roots, &open, 0, &mut rows);
        assert_eq!(rows.len(), 5);
        assert!(rows[4].3);
    }

    #[test]
    fn the_way_down_to_a_bookmark_is_every_folder_over_it() {
        let roots = tree();
        let deep = roots[1].children.as_ref().unwrap()[0]
            .children
            .as_ref()
            .unwrap()[0]
            .id
            .clone();
        let way = path_to(&roots, &deep).unwrap();
        assert_eq!(way.len(), 3);
        assert_eq!(way[0], roots[1].id);
        assert_eq!(way[2], deep);
        assert!(path_to(&roots, "nothing").is_none());
    }
}
