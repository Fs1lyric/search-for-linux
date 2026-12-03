//! Port of Bookmarks.swift's BookmarkDoor, BookmarkCard and
//! BookmarksDropdown: the bookmarks button at the foot of the column, the
//! list that hangs off it, and the card ⇧⌘B opens to name a page just kept
//! and file it in a folder.
//!
//! The button fills when the page you are on is kept and empties when it
//! isn't, so it says at a glance whether this page is a bookmark.
//!
//! Each change on the card is kept as it is made, as upstream's is: Done,
//! Return, Escape and a click elsewhere all only close it.

use crate::bookmarks::{self, Bookmark};
use crate::browser::{BrowserRef, Event};
use gtk::prelude::*;
use std::cell::RefCell;
use std::collections::HashSet;
use std::rc::Rc;

const WIDTH: i32 = 280;
/// A row and the gap under it (BookmarkOutline.Row), for the list's height.
const LINE: i32 = 26;
const MOST: i32 = 360;

/// The button, with its popover: the list, or the card for one bookmark.
pub fn door(browser: &BrowserRef) -> gtk::Widget {
    let button = crate::stage::door("bookmark-new-symbolic", "Bookmarks");
    button.set_visible(!crate::prefs::with(|p| p.hides_bookmarks_door()));
    let pop = gtk::Popover::new();
    pop.add_css_class("bookmark-pop");
    pop.set_parent(&button);
    pop.set_position(gtk::PositionType::Top);
    let b = browser.clone();
    button.connect_clicked(move |_| b.toggle_bookmarks());
    // Put away by a click elsewhere or Escape: the browser hears of it, so
    // the next click on the button opens it again.
    let b = browser.clone();
    pop.connect_closed(move |_| b.close_bookmarks());

    let shown = |browser: &BrowserRef, button: &gtk::Button, pop: &gtk::Popover| {
        button.set_visible(!crate::prefs::with(|p| p.hides_bookmarks_door()));
        set_kept(button, browser.page_kept());
        if !browser.bookmarks_open() {
            pop.popdown();
            return;
        }
        let child: gtk::Widget = match browser.bookmark_card() {
            Some(id) => card(browser, &id),
            None => dropdown(browser),
        };
        pop.set_child(Some(&child));
        pop.popup();
    };
    set_kept(&button, browser.page_kept());
    let weak = Rc::downgrade(browser);
    let held = (button.clone(), pop.clone());
    browser.watch(move |b, e| {
        let Some(browser) = weak.upgrade() else {
            return;
        };
        let _ = b;
        match e {
            Event::Bookmarks => shown(&browser, &held.0, &held.1),
            Event::Active | Event::Tabs | Event::Tab(_, crate::tab::Change::Address) => {
                held.0
                    .set_visible(!crate::prefs::with(|p| p.hides_bookmarks_door()));
                set_kept(&held.0, browser.page_kept());
            }
            _ => {}
        }
    });
    button.upcast()
}

/// Filled when this page is kept, hollow when it isn't.
fn set_kept(button: &gtk::Button, kept: bool) {
    button.set_icon_name(if kept {
        "user-bookmarks-symbolic"
    } else {
        "bookmark-new-symbolic"
    });
}

/// What ⇧⌘B opens off the button: the page just kept, or kept before, with
/// its name to change and a folder to file it in (BookmarkCard).
fn card(browser: &BrowserRef, id: &str) -> gtk::Widget {
    let card = gtk::Box::new(gtk::Orientation::Vertical, 12);
    card.add_css_class("bookmark-card");
    card.set_size_request(WIDTH, -1);
    card.set_margin_top(14);
    card.set_margin_bottom(14);
    card.set_margin_start(14);
    card.set_margin_end(14);
    let heading = gtk::Label::new(Some("Bookmarked"));
    heading.add_css_class("bookmark-card-heading");
    heading.set_xalign(0.0);
    card.append(&heading);

    let lines = gtk::Box::new(gtk::Orientation::Vertical, 8);
    let name = gtk::Entry::new();
    name.set_hexpand(true);
    let kept = bookmarks::with(|m| m.bookmark(id));
    name.set_text(&kept.as_ref().map(|b| b.title.clone()).unwrap_or_default());
    // Emptied, the field shows what the lists will read.
    if let Some(url) = kept.as_ref().and_then(|b| b.url.clone()) {
        name.set_placeholder_text(Some(&crate::address::pretty(&url)));
    }
    let which = id.to_string();
    name.connect_changed(move |e| rename(&which, &e.text()));
    let b = browser.clone();
    name.connect_activate(move |_| b.close_bookmarks());
    lines.append(&line("Name", &name.clone().upcast()));

    let folder = gtk::MenuButton::new();
    folder.add_css_class("bookmark-folder");
    folder.set_hexpand(true);
    let here = bookmarks::with(|m| m.path(id))
        .and_then(|p| p.last().map(|f| f.title.clone()))
        .unwrap_or_else(|| "Top Level".into());
    folder.set_label(&here);
    folder.set_popover(Some(&folders(browser, id, &folder)));
    lines.append(&line("Folder", &folder.clone().upcast()));
    card.append(&lines);

    let feet = gtk::Box::new(gtk::Orientation::Horizontal, 8);
    let remove = gtk::Button::with_label("Remove");
    remove.add_css_class("bookmark-remove");
    let b = browser.clone();
    let which = id.to_string();
    remove.connect_clicked(move |_| {
        b.close_bookmarks();
        bookmarks::with(|m| m.remove(&which));
        b.tell(Event::Bookmarks);
    });
    feet.append(&remove);
    let room = gtk::Box::new(gtk::Orientation::Horizontal, 0);
    room.set_hexpand(true);
    feet.append(&room);
    let done = gtk::Button::with_label("Done");
    done.add_css_class("suggested-action");
    let b = browser.clone();
    done.connect_clicked(move |_| b.close_bookmarks());
    feet.append(&done);
    card.append(&feet);
    // The popover takes the keyboard after this, and gives it to the first
    // button it finds unless told otherwise.
    name.grab_focus();
    card.upcast()
}

/// An empty name is kept as empty: the lists then show the bookmark's icon
/// alone, as Chrome's and Safari's do (BookmarkCard.rename).
pub fn rename(id: &str, typed: &str) {
    let name = typed.trim();
    if bookmarks::with(|m| m.bookmark(id))
        .map(|b| b.title)
        .as_deref()
        == Some(name)
    {
        return;
    }
    bookmarks::with(|m| m.rename(id, name));
}

/// Where it is filed, and every other folder to file it in.
fn folders(browser: &BrowserRef, id: &str, button: &gtk::MenuButton) -> gtk::Popover {
    let list = gtk::Box::new(gtk::Orientation::Vertical, 1);
    list.set_margin_top(6);
    list.set_margin_bottom(6);
    list.set_margin_start(6);
    list.set_margin_end(6);
    let pop = gtk::Popover::new();
    pop.set_child(Some(&list));
    let mut rows: Vec<(String, Option<String>)> = vec![("Top Level".to_string(), None)];
    rows.extend(
        bookmarks::with(|m| crate::bookmarks::Bookmarks::folders(&m.roots, 0))
            .into_iter()
            .filter(|(f, _)| f.id != id)
            .map(|(f, depth)| (format!("{}{}", "   ".repeat(depth), f.title), Some(f.id))),
    );
    for (title, folder) in rows {
        let row = gtk::Button::with_label(&title);
        row.add_css_class("flat");
        row.set_halign(gtk::Align::Fill);
        if let Some(label) = row.child().and_downcast::<gtk::Label>() {
            label.set_xalign(0.0);
        }
        let which = id.to_string();
        let b = browser.clone();
        let pop = pop.clone();
        let button = button.clone();
        let shown = title.trim().to_string();
        row.connect_clicked(move |_| {
            bookmarks::with(|m| m.file(&which, folder.as_deref()));
            button.set_label(&shown);
            pop.popdown();
            b.tell(Event::Bookmarks);
        });
        list.append(&row);
    }
    pop
}

fn line(name: &str, control: &gtk::Widget) -> gtk::Widget {
    let row = gtk::Box::new(gtk::Orientation::Horizontal, 10);
    let label = gtk::Label::new(Some(name));
    label.add_css_class("bookmark-card-label");
    label.set_xalign(0.0);
    label.set_size_request(42, -1);
    row.append(&label);
    row.append(control);
    row.upcast()
}

/// The button's dropdown: the tree, and the two things that aren't in it
/// (BookmarksDropdown).
fn dropdown(browser: &BrowserRef) -> gtk::Widget {
    let box_ = gtk::Box::new(gtk::Orientation::Vertical, 0);
    box_.add_css_class("bookmark-dropdown");
    box_.set_size_request(WIDTH, -1);
    let roots = bookmarks::with(|m| m.roots.clone());
    if roots.is_empty() {
        let empty = gtk::Label::new(Some("No bookmarks yet"));
        empty.add_css_class("muted");
        empty.set_margin_top(14);
        empty.set_margin_bottom(14);
        box_.append(&empty);
    } else {
        let open: Rc<RefCell<HashSet<String>>> = Rc::new(RefCell::new(opening(&roots)));
        let scroll = gtk::ScrolledWindow::new();
        scroll.set_policy(gtk::PolicyType::Never, gtk::PolicyType::Automatic);
        scroll.set_min_content_height(list_height(&roots, &open.borrow()));
        let tree = gtk::Box::new(gtk::Orientation::Vertical, 1);
        tree.set_margin_top(6);
        tree.set_margin_bottom(6);
        tree.set_margin_start(6);
        tree.set_margin_end(6);
        fill(browser, &tree, &roots, &open);
        scroll.set_child(Some(&tree));
        box_.append(&scroll);
    }
    box_.append(&gtk::Separator::new(gtk::Orientation::Horizontal));
    let feet = gtk::Box::new(gtk::Orientation::Vertical, 1);
    feet.set_margin_top(6);
    feet.set_margin_bottom(6);
    feet.set_margin_start(6);
    feet.set_margin_end(6);
    let kept = browser.page_kept();
    let add = foot(if kept {
        "Edit This Bookmark…"
    } else {
        "Add This Page"
    });
    let b = browser.clone();
    add.connect_clicked(move |_| {
        b.close_bookmarks();
        b.bookmark_current();
    });
    feet.append(&add);
    let manage = foot("Manage Bookmarks…");
    let b = browser.clone();
    manage.connect_clicked(move |_| {
        b.close_bookmarks();
        b.open(Some("search://bookmarks"), false);
    });
    feet.append(&manage);
    box_.append(&feet);
    box_.upcast()
}

fn foot(title: &str) -> gtk::Button {
    let row = gtk::Button::with_label(title);
    row.add_css_class("flat");
    row.add_css_class("bookmark-foot");
    if let Some(label) = row.child().and_downcast::<gtk::Label>() {
        label.set_xalign(0.0);
    }
    row
}

/// The rows of the tree, the folders in `open` unfolded.
fn fill(
    browser: &BrowserRef,
    tree: &gtk::Box,
    roots: &[Bookmark],
    open: &Rc<RefCell<HashSet<String>>>,
) {
    let mut rows = vec![];
    crate::bookmarks_panel::lines(roots, &open.borrow(), 0, &mut rows);
    for (node, depth, is_open, empty) in rows {
        if empty {
            let label = gtk::Label::new(Some("Empty"));
            label.add_css_class("muted");
            label.set_xalign(0.0);
            label.set_margin_start(12 * (depth as i32 + 1));
            tree.append(&label);
            continue;
        }
        let title = if node.is_folder() {
            format!("{} {}", if is_open { "▾" } else { "▸" }, node.label())
        } else {
            node.label()
        };
        let row = gtk::Button::with_label(&title);
        row.add_css_class("flat");
        row.add_css_class("bookmark-row");
        row.set_margin_start(12 * depth as i32);
        if let Some(label) = row.child().and_downcast::<gtk::Label>() {
            label.set_xalign(0.0);
            label.set_ellipsize(gtk::pango::EllipsizeMode::End);
        }
        let b = browser.clone();
        let open = open.clone();
        let url = node.url.clone();
        let id = node.id.clone();
        row.connect_clicked(move |_| match url.as_deref() {
            Some(url) => {
                b.close_bookmarks();
                b.open_bookmark(url, false);
            }
            None => {
                let mut o = open.borrow_mut();
                if !o.remove(&id) {
                    o.insert(id.clone());
                }
                drop(o);
                b.tell(Event::Bookmarks);
            }
        });
        tree.append(&row);
    }
}

/// Open as the list opens (BookmarksDropdown.opening): a top level that is
/// one folder and nothing else, as bringing bookmarks in from another
/// browser often leaves.
pub fn opening(roots: &[Bookmark]) -> HashSet<String> {
    match roots {
        [only] if only.is_folder() => HashSet::from([only.id.clone()]),
        _ => HashSet::new(),
    }
}

/// The list as tall as the rows it shows, up to 360 points
/// (BookmarksDropdown.listHeight).
pub fn list_height(roots: &[Bookmark], open: &HashSet<String>) -> i32 {
    let mut rows = vec![];
    crate::bookmarks_panel::lines(roots, open, 0, &mut rows);
    MOST.min(rows.len() as i32 * LINE + 12)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn site(title: &str, url: &str) -> Bookmark {
        Bookmark::site(title, url)
    }

    #[test]
    fn one_folder_at_the_top_opens_with_the_list() {
        let one = Bookmark::folder("Imported from Chrome", vec![site("a", "https://a.test/")]);
        let id = one.id.clone();
        assert_eq!(opening(&[one]), HashSet::from([id]));
        // Two roots, or one site: nothing opens.
        assert!(opening(&[site("a", "https://a.test/")]).is_empty());
        assert!(
            opening(&[
                Bookmark::folder("One", vec![]),
                Bookmark::folder("Two", vec![])
            ])
            .is_empty()
        );
    }

    #[test]
    fn the_list_is_as_tall_as_the_rows_it_shows_up_to_the_most() {
        let roots: Vec<Bookmark> = (0..3)
            .map(|i| site(&format!("a{i}"), &format!("https://a{i}.test/")))
            .collect();
        assert_eq!(list_height(&roots, &HashSet::new()), 3 * LINE + 12);
        let many: Vec<Bookmark> = (0..100)
            .map(|i| site(&format!("b{i}"), &format!("https://b{i}.test/")))
            .collect();
        assert_eq!(list_height(&many, &HashSet::new()), MOST);
        // A folder opening makes it taller, as the popover follows it.
        let folder = Bookmark::folder("F", vec![site("in", "https://in.test/")]);
        let open = HashSet::from([folder.id.clone()]);
        let shut = HashSet::new();
        assert!(list_height(&[folder.clone()], &open) > list_height(&[folder], &shut));
    }
}
