//! Port of PinFolderViews.swift: a folder's heading among the pinned rows:
//! a chevron, the folder where a tab's icon is, and its name as a tab's
//! title, set in 14 by each level. A click folds or opens it; its menu
//! renames, folds, makes a folder inside, moves it, deletes it. And a live
//! folder's post, set in under its heading.

use crate::browser::BrowserRef;
use crate::pin_folders::{self, FeedItem, PinFolder};
use gtk::prelude::*;

/// Set in by each level, as a group's tabs are under its name.
pub const INDENT: i32 = 14;

/// The folders as a menu lists them: each one's name set in by its depth.
pub fn entries(folders: &[PinFolder]) -> Vec<(PinFolder, String)> {
    let mut out = vec![];
    fn walk(
        parent: Option<&str>,
        depth: usize,
        all: &[PinFolder],
        out: &mut Vec<(PinFolder, String)>,
    ) {
        for f in all
            .iter()
            .filter(|f| f.parent.as_deref() == parent && !f.is_live())
        {
            out.push((f.clone(), format!("{}{}", "    ".repeat(depth), f.name)));
            walk(Some(&f.id), depth + 1, all, out);
        }
    }
    walk(None, 0, &pin_folders::sanitized(folders), &mut out);
    out
}

pub fn heading(browser: &BrowserRef, folder: &PinFolder, depth: usize, height: i32) -> gtk::Widget {
    let row = gtk::Box::new(gtk::Orientation::Horizontal, 6);
    row.add_css_class("tab-row");
    row.add_css_class("pin-folder");
    row.set_size_request(-1, height);
    row.set_margin_start(depth as i32 * INDENT);
    let chevron = gtk::Image::from_icon_name(if folder.collapsed {
        "pan-end-symbolic"
    } else {
        "pan-down-symbolic"
    });
    chevron.set_pixel_size(10);
    row.append(&chevron);
    let glyph = gtk::Image::from_icon_name(if folder.is_live() {
        "network-wireless-symbolic"
    } else if folder.collapsed {
        "folder-symbolic"
    } else {
        "folder-open-symbolic"
    });
    glyph.set_pixel_size(13);
    row.append(&glyph);
    let name = gtk::Label::new(Some(&folder.name));
    name.add_css_class("tab-title");
    name.add_css_class("pin-folder-name");
    name.set_ellipsize(gtk::pango::EllipsizeMode::End);
    name.set_xalign(0.0);
    name.set_hexpand(true);
    row.append(&name);
    // A live folder's feed, or that its last fetch failed: nothing louder.
    let tip = match &folder.feed {
        None => folder.name.clone(),
        Some(_) if crate::live_folders::failed(&folder.id) => "Couldn’t refresh".to_string(),
        Some(feed) => url::Url::parse(feed)
            .ok()
            .and_then(|u| u.host_str().map(String::from))
            .unwrap_or_else(|| feed.clone()),
    };
    row.set_tooltip_text(Some(&tip));
    row.update_property(&[gtk::accessible::Property::Label(&folder.name)]);

    let click = gtk::GestureClick::new();
    let b = browser.clone();
    let id = folder.id.clone();
    click.connect_released(move |_, _, _, _| b.toggle_pin_folder(&id));
    row.add_controller(click);

    let menu_click = gtk::GestureClick::new();
    menu_click.set_button(gtk::gdk::BUTTON_SECONDARY);
    let b = browser.clone();
    let f = folder.clone();
    let w = row.clone();
    menu_click.connect_pressed(move |g, _, x, y| {
        g.set_state(gtk::EventSequenceState::Claimed);
        let pop = gtk::PopoverMenu::from_model(Some(&menu(&b, &f)));
        pop.set_parent(&w);
        pop.set_has_arrow(false);
        pop.set_pointing_to(Some(&gtk::gdk::Rectangle::new(x as i32, y as i32, 1, 1)));
        pop.connect_closed(|p| {
            let p = p.clone();
            gtk::glib::idle_add_local_once(move || p.unparent());
        });
        pop.popup();
    });
    row.add_controller(menu_click);
    row.upcast()
}

fn item(label: &str, action: &str, arg: &str) -> gtk::gio::MenuItem {
    let i = gtk::gio::MenuItem::new(Some(label), None);
    i.set_action_and_target_value(Some(action), Some(&arg.to_variant()));
    i
}

fn menu(browser: &BrowserRef, folder: &PinFolder) -> gtk::gio::Menu {
    let folders = browser.pin_folders();
    let m = gtk::gio::Menu::new();
    let top = gtk::gio::Menu::new();
    top.append_item(&item("Rename Folder", "win.pin-folder-rename", &folder.id));
    top.append_item(&item(
        if folder.collapsed {
            "Expand Folder"
        } else {
            "Collapse Folder"
        },
        "win.pin-folder-toggle",
        &folder.id,
    ));
    if folder.is_live() {
        top.append_item(&item("Refresh", "win.live-folder-refresh", &folder.id));
    } else if pin_folders::can_make(Some(&folder.id), &folders) {
        top.append_item(&item(
            "New Folder Inside",
            "win.pin-folder-new-in",
            &folder.id,
        ));
        top.append_item(&item(
            "New Live Folder Inside…",
            "win.live-folder-new-in",
            &folder.id,
        ));
    }
    let to = gtk::gio::Menu::new();
    if folder.parent.is_some() {
        to.append_item(&item(
            "Top of Pinned Rows",
            "win.pin-folder-move",
            &format!("{}|", folder.id),
        ));
    }
    for (other, title) in entries(&folders) {
        if other.id == folder.id
            || folder.parent.as_deref() == Some(other.id.as_str())
            || !pin_folders::can_move(&folder.id, Some(&other.id), &folders)
        {
            continue;
        }
        to.append_item(&item(
            &title,
            "win.pin-folder-move",
            &format!("{}|{}", folder.id, other.id),
        ));
    }
    top.append_submenu(Some("Move Folder To"), &to);
    m.append_section(None, &top);
    let last = gtk::gio::Menu::new();
    last.append_item(&item("Delete Folder", "win.pin-folder-delete", &folder.id));
    m.append_section(None, &last);
    m
}

/// One post of a live folder: its title, set in under the heading, opened
/// as a bookmark is.
pub fn post(browser: &BrowserRef, it: &FeedItem, depth: usize, height: i32) -> gtk::Widget {
    let row = gtk::Box::new(gtk::Orientation::Horizontal, 8);
    row.add_css_class("tab-row");
    row.set_size_request(-1, height);
    row.set_margin_start(depth as i32 * INDENT);
    let doc = gtk::Image::from_icon_name("text-x-generic-symbolic");
    doc.set_pixel_size(13);
    row.append(&doc);
    let t = gtk::Label::new(Some(&it.title));
    t.add_css_class("tab-title");
    t.set_ellipsize(gtk::pango::EllipsizeMode::End);
    t.set_xalign(0.0);
    t.set_hexpand(true);
    row.append(&t);
    row.set_tooltip_text(Some(&it.link));
    let click = gtk::GestureClick::new();
    let b = browser.clone();
    let link = it.link.clone();
    let it2 = it.clone();
    click.connect_released(move |_, _, _, _| {
        let _ = &link;
        b.open_feed_item(&it2);
    });
    row.add_controller(click);
    row.upcast()
}
