//! Port of Profiles.swift's switcher: ProfileBadge, ProfileMenu.
//!
//! The profile this window is in, as a letter in a circle beside the
//! space's icons, only once there is more than one profile. A click opens
//! the list; choosing another brings its window, as in Chrome.
//!
//! Port differences:
//! - The badge is a GtkButton with a CSS circle, not a SwiftUI Button: its
//!   hovering look is `:hover` in the stylesheet, not a `@State`.
//! - `ProfileMenu.show` pops the menu up at the pointer; a GtkPopoverMenu
//!   hangs from the badge instead, which is where the pointer is.
//! - ProfileList (Settings › Spaces & Pins: each profile with its spaces,
//!   arrows to move it, Open, Rename… and Delete…) waits on Part 4's
//!   native Settings, as space_routes' own list does. Everything it calls
//!   is ported: profiles::move_by, open, rename, delete, spaces_of.

use gtk::prelude::*;

/// Its width in the row across the top.
pub const WIDTH: i32 = 26;

/// The badge for a window, or none while there is only one profile.
pub fn badge(browser: &crate::browser::BrowserRef) -> Option<gtk::Widget> {
    if !crate::profiles::with(|p| p.several()) {
        return None;
    }
    let name = crate::profiles::with(|p| p.profile(&browser.profile).name);
    let letter = name
        .chars()
        .next()
        .map(|c| c.to_uppercase().to_string())
        .unwrap_or_default();
    let label = gtk::Label::new(Some(&letter));
    label.add_css_class("profile-letter");
    let button = gtk::Button::new();
    button.set_child(Some(&label));
    button.add_css_class("profile-badge");
    button.add_css_class("flat");
    button.set_size_request(WIDTH, WIDTH);
    button.set_tooltip_text(Some(&name));
    let b = browser.clone();
    let holder = button.clone();
    button.connect_clicked(move |_| show(&b, &holder));
    Some(button.upcast())
}

/// ProfileMenu.items(for:): every profile, the window's own ticked, then
/// New Profile….
pub fn items(browser: &crate::browser::BrowserRef) -> gtk::gio::Menu {
    let menu = gtk::gio::Menu::new();
    let list = gtk::gio::Menu::new();
    for profile in crate::profiles::with(|p| p.list()) {
        // A tick on the one this window is in: GMenu has no state on a
        // plain item, so the name carries it, as the column's own menus do.
        let title = if profile.id == browser.profile {
            format!("✓ {}", profile.name)
        } else {
            profile.name.clone()
        };
        let item = gtk::gio::MenuItem::new(Some(&title), None);
        item.set_action_and_target_value(
            Some("win.profile-open"),
            Some(&profile.id.to_variant()),
        );
        list.append_item(&item);
    }
    menu.append_section(None, &list);
    let last = gtk::gio::Menu::new();
    last.append(Some("New Profile…"), Some("win.profile-new"));
    menu.append_section(None, &last);
    menu
}

/// ProfileMenu.show(for:): the list under the badge.
pub fn show(browser: &crate::browser::BrowserRef, at: &impl IsA<gtk::Widget>) {
    let pop = gtk::PopoverMenu::from_model(Some(&items(browser)));
    pop.set_parent(at);
    pop.set_has_arrow(false);
    pop.connect_closed(|p| {
        let p = p.clone();
        gtk::glib::idle_add_local_once(move || p.unparent());
    });
    pop.popup();
}

/// ProfileMenu.askNew: its name, then a window of its own.
pub fn ask_new(window: &gtk::ApplicationWindow) {
    let detail = if crate::one_window::on() {
        "A separate set of spaces with its own sign-ins, history and bookmarks."
    } else {
        "A separate set of spaces with its own sign-ins, history and bookmarks, in a window of its own."
    };
    let title = format!("New Profile\n{detail}");
    crate::dialogs::ask_text(window, &title, "", move |name| {
        let name = name.trim();
        if name.is_empty() {
            return;
        }
        let made = crate::profiles::add(name, None);
        crate::profiles::open(&made.id);
    });
}

#[cfg(test)]
mod tests {
    /// With one profile there is no badge; with two it wears the first
    /// letter of the window's profile, and its menu holds every profile
    /// and New Profile….
    #[test]
    fn the_badge_and_its_menu() {
        crate::move_picked::tests::on_webkit(|| {
            let browser = crate::browser::Browser::new("test-profile-badge");
            if !crate::profiles::with(|p| p.several()) {
                assert!(super::badge(&browser).is_none(), "one profile, no badge");
            }
            let made = crate::profiles::add("Work", None);
            struct Tidy(String);
            impl Drop for Tidy {
                fn drop(&mut self) {
                    crate::profiles::delete(&self.0);
                }
            }
            let _tidy = Tidy(made.id.clone());

            assert!(super::badge(&browser).is_some(), "two profiles, a badge");
            let menu = super::items(&browser);
            use gtk::prelude::*;
            let count = crate::profiles::with(|p| p.list()).len();
            let names: Vec<String> = (0..menu.n_items())
                .flat_map(|section| {
                    let model = menu
                        .item_link(section, gtk::gio::MENU_LINK_SECTION)
                        .expect("a section");
                    (0..model.n_items())
                        .filter_map(|i| {
                            model
                                .item_attribute_value(i, "label", None)
                                .map(|v| v.str().unwrap_or_default().to_string())
                        })
                        .collect::<Vec<_>>()
                })
                .collect();
            assert_eq!(names.len(), count + 1, "every profile, then New Profile…");
            assert_eq!(names.last().map(String::as_str), Some("New Profile…"));
            assert!(
                names.iter().any(|n| n.starts_with('✓')),
                "the window's own is ticked"
            );
            assert!(names.iter().any(|n| n.contains("Work")));
        });
    }
}
