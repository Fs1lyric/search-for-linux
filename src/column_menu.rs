//! Port of ColumnMenu.swift: a right-click on the column where there is no
//! tab, pin or button of its own to answer it (the space under the tabs, the
//! band at the top, the foot round its buttons), as Arc's sidebar answers
//! one: a new tab, what is on the clipboard, and the column's own settings.
//! Right-clicks on a tab, a pin, a group or a folder keep their own menus.
//!
//! New Folder and New Live Folder come with PinFolders and LiveFolders.

use gtk::prelude::*;

/// An address on the clipboard, if that is what it holds: a link, or a name
/// with a dot and no spaces. Words to search for are not offered.
pub fn pasted(text: &str) -> Option<String> {
    let text = text.trim();
    if text.is_empty() || text.chars().count() >= 4096 || text.chars().any(char::is_whitespace) {
        return None;
    }
    if let Ok(u) = url::Url::parse(text)
        && matches!(u.scheme(), "http" | "https")
        && u.host_str().is_some_and(|h| !h.is_empty())
    {
        return Some(u.to_string());
    }
    if !text.contains('.') || text.starts_with('.') || text.ends_with('.') {
        return None;
    }
    let u = url::Url::parse(&format!("https://{text}")).ok()?;
    if !u.host_str()?.contains('.') {
        return None;
    }
    Some(u.to_string())
}

/// The menu, for `browser`'s column, with Paste and Go when the clipboard
/// holds an address (`pasted`).
pub fn make(pasted: Option<&str>) -> gtk::gio::Menu {
    let menu = gtk::gio::Menu::new();
    let first = gtk::gio::Menu::new();
    first.append(Some("New Tab"), Some("win.new-tab"));
    if crate::browser_pin_folders::shows_pin_folders() {
        first.append(Some("New Folder"), Some("win.pin-folder-new-top"));
        first.append(Some("New Live Folder…"), Some("win.live-folder-new-top"));
    }
    menu.append_section(None, &first);
    if let Some(url) = pasted {
        let paste = gtk::gio::Menu::new();
        let item = gtk::gio::MenuItem::new(Some("Paste and Go"), None);
        item.set_action_and_target_value(Some("win.open-url"), Some(&url.to_variant()));
        paste.append_item(&item);
        menu.append_section(None, &paste);
    }
    let last = gtk::gio::Menu::new();
    last.append(Some("Hide Sidebar"), Some("win.toggle-sidebar"));
    last.append(Some("Sidebar Settings…"), Some("win.settings-tabs"));
    menu.append_section(None, &last);
    menu
}

/// Hangs the menu on `on`: a right-click there reads the clipboard, then
/// opens the menu where the pointer is. Clicks a child answers itself (a
/// tab's own menu) never get here, being claimed first.
pub fn attach(on: &impl IsA<gtk::Widget>) {
    let on = on.as_ref().clone();
    let click = gtk::GestureClick::new();
    click.set_button(gtk::gdk::BUTTON_SECONDARY);
    let w = on.clone();
    click.connect_pressed(move |g, _, x, y| {
        g.set_state(gtk::EventSequenceState::Claimed);
        let w = w.clone();
        w.clipboard()
            .read_text_async(gtk::gio::Cancellable::NONE, move |text| {
                let text = text
                    .ok()
                    .flatten()
                    .map(|t| t.to_string())
                    .unwrap_or_default();
                let menu = make(pasted(&text).as_deref());
                let pop = gtk::PopoverMenu::from_model(Some(&menu));
                pop.set_parent(&w);
                pop.set_has_arrow(false);
                pop.set_pointing_to(Some(&gtk::gdk::Rectangle::new(x as i32, y as i32, 1, 1)));
                pop.connect_closed(|p| {
                    let p = p.clone();
                    gtk::glib::idle_add_local_once(move || p.unparent());
                });
                pop.popup();
            });
    });
    on.add_controller(click);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn links_and_dotted_names_are_addresses() {
        assert_eq!(
            pasted("https://a.com/x").as_deref(),
            Some("https://a.com/x")
        );
        assert_eq!(
            pasted("  example.com \n").as_deref(),
            Some("https://example.com/")
        );
        assert_eq!(
            pasted("news.ycombinator.com/item?id=1").as_deref(),
            Some("https://news.ycombinator.com/item?id=1")
        );
    }

    #[test]
    fn words_are_not() {
        for t in [
            "",
            "hello world",
            "hello",
            ".com",
            "a.",
            "ftp://a.com",
            "file:///x",
        ] {
            assert_eq!(pasted(t), None, "{t}");
        }
    }
}
