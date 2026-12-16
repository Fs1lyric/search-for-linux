//! Port of Tab.swift's `willOpenMenu` shaping of a page's own right-click
//! menu: the link items this app has in place of WebKit's window ones, Copy
//! Clean Link, and the search item named for your engine.
//!
//! WebKitGTK hands the whole menu over with each item's stock action, which
//! is what upstream reads off WebKit's item identifiers.

use crate::browser::BrowserRef;
use crate::tab::TabRef;
use webkit6::prelude::*;

/// Shapes the menu a right-click over a page or a link opens. `false` is
/// returned so WebKitGTK still shows it.
pub fn shape(
    browser: &BrowserRef,
    tab: &TabRef,
    menu: &webkit6::ContextMenu,
    hit: &webkit6::HitTestResult,
) {
    let link = hit.link_uri().map(|u| u.to_string());
    shape_link(browser, tab, menu, link.as_deref());
    shape_clean(browser, tab, menu, link.as_deref());
    shape_search(browser, tab, menu, hit.context_is_selection());
    shape_extensions(browser, tab, menu, hit, link.as_deref());
}

/// Extensions' own items (contextMenus.create), under a separator, each
/// telling its extension contextMenus.onClicked.
fn shape_extensions(
    browser: &BrowserRef,
    tab: &TabRef,
    menu: &webkit6::ContextMenu,
    hit: &webkit6::HitTestResult,
    link: Option<&str>,
) {
    let mut kinds = vec!["page"];
    if link.is_some() {
        kinds.push("link");
    }
    if hit.context_is_selection() {
        kinds.push("selection");
    }
    if hit.context_is_image() {
        kinds.push("image");
    }
    if hit.context_is_editable() {
        kinds.push("editable");
    }
    let items = crate::extension_api::menu_items(&kinds);
    if items.is_empty() {
        return;
    }
    menu.append(&webkit6::ContextMenuItem::new_separator());
    for (n, (ext, id, title)) in items.into_iter().enumerate() {
        let (b, t, link) = (browser.clone(), tab.clone(), link.map(String::from));
        let name = format!("page-extension-{n}");
        let action = gtk::gio::SimpleAction::new(&name, None);
        action.connect_activate(move |_, _| {
            let Some(view) = t.built() else { return };
            let (b, t, link, ext, id) =
                (b.clone(), t.clone(), link.clone(), ext.clone(), id.clone());
            view.evaluate_javascript(
                "window.getSelection ? String(window.getSelection()) : ''",
                Some(crate::web::WORLD),
                None,
                gtk::gio::Cancellable::NONE,
                move |r| {
                    let words = r.ok().map(|v| v.to_str().to_string()).unwrap_or_default();
                    let words = Some(words.trim().to_string()).filter(|w| !w.is_empty());
                    crate::extension_api::menu_clicked(
                        &ext,
                        &id,
                        &b,
                        &t,
                        link.as_deref(),
                        words.as_deref(),
                    );
                },
            );
        });
        menu.append(&webkit6::ContextMenuItem::from_gaction(
            &action,
            &title.replace("%s", "…"),
            None,
        ));
    }
}

/// WebKit's Open Link does just what a click on the link does, and in the
/// top place it was what a hand used to Chrome or Firefox chose for Open
/// Link in New Tab — and the page it was on went. It goes. Its "new window"
/// item becomes Open Link in New Tab, which stays behind this page as a
/// ⌃-click's does, and under it: Open Link in Split View, and Open Link in
/// Private Tab, which a private page never needs.
fn shape_link(browser: &BrowserRef, tab: &TabRef, menu: &webkit6::ContextMenu, link: Option<&str>) {
    let Some(link) = link else { return };
    for item in menu.items() {
        if item.stock_action() == webkit6::ContextMenuAction::OpenLink {
            menu.remove(&item);
        }
    }
    let Some(window) = menu
        .items()
        .into_iter()
        .find(|i| i.stock_action() == webkit6::ContextMenuAction::OpenLinkInNewWindow)
    else {
        return;
    };
    let at = menu.items().iter().position(|i| i == &window).unwrap_or(0) as i32;
    menu.remove(&window);
    let mut items = vec![act("Open Link in New Tab", {
        let (b, url) = (browser.clone(), link.to_string());
        move || {
            b.open(Some(&url), true);
        }
    })];
    if browser.tab(&tab.id).is_some() {
        items.push(act("Open Link in Split View", {
            let (b, id, url) = (browser.clone(), tab.id.clone(), link.to_string());
            move || b.open_link_beside(&url, &id)
        }));
    }
    // Not on a private page, where Open Link in New Tab is private already.
    if !tab.shy {
        items.push(act("Open Link in Private Tab", {
            let (b, url) = (browser.clone(), link.to_string());
            move || b.open_shy(&url)
        }));
    }
    for (n, item) in items.iter().enumerate() {
        menu.insert(item, at + n as i32);
    }
}

/// Copy Clean Link: under WebKit's Copy Link, the same link without its
/// tracking parameters. On the page itself, under Reload, and only when the
/// page's own address has some, as Safari does.
fn shape_clean(
    browser: &BrowserRef,
    tab: &TabRef,
    menu: &webkit6::ContextMenu,
    link: Option<&str>,
) {
    let _ = browser;
    let copy = menu
        .items()
        .into_iter()
        .find(|i| i.stock_action() == webkit6::ContextMenuAction::CopyLinkToClipboard);
    if let (Some(copy), Some(link)) = (copy, link) {
        let at = menu.items().iter().position(|i| i == &copy).unwrap_or(0) as i32;
        menu.insert(&clean_item(link), at + 1);
        return;
    }
    let Some(page) = tab.page_address() else {
        return;
    };
    if crate::clean_link::clean(&page) == page {
        return;
    }
    let Some(reload) = menu
        .items()
        .into_iter()
        .find(|i| i.stock_action() == webkit6::ContextMenuAction::Reload)
    else {
        return;
    };
    let at = menu.items().iter().position(|i| i == &reload).unwrap_or(0) as i32;
    menu.insert(&clean_item(&page), at + 1);
}

fn clean_item(url: &str) -> webkit6::ContextMenuItem {
    let clean = crate::clean_link::clean(url);
    act("Copy Clean Link", move || {
        if let Some(d) = gtk::gdk::Display::default() {
            d.clipboard().set_text(&clean);
        }
    })
}

/// Words selected on the page, searched with the engine the field would use
/// ("Search with DuckDuckGo"), as upstream names WebKit's own item.
/// WebKitGTK has no such item of its own, so the whole of it is this app's:
/// the page is asked what is selected, and the words go to a new tab.
fn shape_search(browser: &BrowserRef, tab: &TabRef, menu: &webkit6::ContextMenu, selected: bool) {
    if !selected {
        return;
    }
    let name = crate::prefs::with(|p| {
        crate::engine::Engine::from_raw(&p.engine_raw())
            .unwrap_or_default()
            .name(&p.custom_engine())
    });
    let (b, t) = (browser.clone(), tab.clone());
    menu.append(&webkit6::ContextMenuItem::new_separator());
    menu.append(&act(&format!("Search with {name}"), move || {
        let Some(view) = t.built() else { return };
        let b = b.clone();
        view.evaluate_javascript(
            "window.getSelection ? String(window.getSelection()) : ''",
            Some(crate::web::WORLD),
            None,
            gtk::gio::Cancellable::NONE,
            move |r| {
                let words = r
                    .ok()
                    .and_then(|v| v.to_str().parse::<String>().ok())
                    .unwrap_or_default();
                let words = words.trim().to_string();
                if words.is_empty() {
                    return;
                }
                if let Some(url) = b.search_url(&words) {
                    b.open(Some(&url), false);
                }
            },
        );
    }));
}

fn act(title: &str, run: impl Fn() + 'static) -> webkit6::ContextMenuItem {
    let name = format!("page-{}", title.to_lowercase().replace(' ', "-"));
    let action = gtk::gio::SimpleAction::new(&name, None);
    action.connect_activate(move |_, _| run());
    webkit6::ContextMenuItem::from_gaction(&action, title, None)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The menu over a link: WebKit's Open Link goes, its "new window" item
    /// becomes Open Link in New Tab, and Split View and Private Tab come
    /// under it (Tab.willOpenMenu).
    #[test]
    fn a_links_menu_is_this_apps() {
        crate::move_picked::tests::on_webkit(|| {
            let b = crate::browser::Browser::new("test-page-menu");
            let t = crate::tab::Tab::new(false, "test-page-menu");
            t.restore("https://page.example/?utm_source=x", "Page", None);
            b.tabs.borrow_mut().push(t.clone());
            b.set_active_for_test(&t.id);
            let menu = webkit6::ContextMenu::new();
            menu.append(&webkit6::ContextMenuItem::from_stock_action(
                webkit6::ContextMenuAction::OpenLink,
            ));
            menu.append(&webkit6::ContextMenuItem::from_stock_action(
                webkit6::ContextMenuAction::OpenLinkInNewWindow,
            ));
            menu.append(&webkit6::ContextMenuItem::from_stock_action(
                webkit6::ContextMenuAction::CopyLinkToClipboard,
            ));
            shape_link(&b, &t, &menu, Some("https://linked.example/"));
            shape_clean(&b, &t, &menu, Some("https://linked.example/?utm_source=x"));
            let titles: Vec<String> = menu
                .items()
                .iter()
                .filter_map(|i| i.gaction().map(|a| a.name().to_string()))
                .collect();
            let said = titles.join(" | ");
            assert!(said.contains("page-open-link-in-new-tab"), "{said}");
            assert!(said.contains("page-open-link-in-split-view"), "{said}");
            assert!(said.contains("page-open-link-in-private-tab"), "{said}");
            assert!(said.contains("page-copy-clean-link"), "{said}");
            assert!(
                menu.items()
                    .iter()
                    .all(|i| i.stock_action() != webkit6::ContextMenuAction::OpenLink),
                "WebKit's Open Link is gone: it took the page you were on"
            );
        });
    }

    /// A private page needs no Open Link in Private Tab, and a page whose
    /// own address has nothing to clean gets no Copy Clean Link.
    #[test]
    fn a_private_page_and_a_clean_address_are_left_alone() {
        crate::move_picked::tests::on_webkit(|| {
            let b = crate::browser::Browser::new("test-page-menu-2");
            let shy = crate::tab::Tab::new(true, "test-page-menu-2");
            shy.restore("https://clean.example/", "Clean", None);
            b.tabs.borrow_mut().push(shy.clone());
            b.set_active_for_test(&shy.id);
            let menu = webkit6::ContextMenu::new();
            menu.append(&webkit6::ContextMenuItem::from_stock_action(
                webkit6::ContextMenuAction::OpenLinkInNewWindow,
            ));
            menu.append(&webkit6::ContextMenuItem::from_stock_action(
                webkit6::ContextMenuAction::Reload,
            ));
            shape_link(&b, &shy, &menu, Some("https://linked.example/"));
            shape_clean(&b, &shy, &menu, None);
            let said: Vec<String> = menu
                .items()
                .iter()
                .filter_map(|i| i.gaction().map(|a| a.name().to_string()))
                .collect();
            let said = said.join(" | ");
            assert!(!said.contains("private-tab"), "{said}");
            assert!(!said.contains("clean-link"), "{said}");
        });
    }
}
