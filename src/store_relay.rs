//! Port of StoreRelay.swift: the Chrome Web Store, made to work for this
//! browser.
//!
//! The store sees a browser that isn't Chrome and says so: a banner asking
//! to "Switch to Chrome", and an "Add to Chrome" button that stays grey.
//! Search installs from the store on its own (Extensions.install, through
//! Crx), so on the store's pages the banner goes and the grey button is
//! replaced by an "Add to Search" one — the button people already look
//! for, rather than a bar at the bottom of the window they would have to
//! notice. What gets installed is read from the tab's own address, never
//! from anything the page says; the page only asks, and the usual
//! confirmation still stands between the asking and the installing.
//!
//! The page script is upstream's, verbatim
//! (assets/js/StoreRelay.script.js). `window.webkit.messageHandlers` is
//! WebKitGTK's too, so it talks the same way.
//!
//! `add` asks `extensions::install_from_store`, which is where the Crx
//! download and the confirmation live.

use crate::browser::BrowserRef;
use crate::tab::TabRef;

/// What the page calls to reach us.
pub const NAME: &str = "officeStore";

pub const SCRIPT: &str = include_str!("../assets/js/StoreRelay.script.js");

/// Where "Chrome Web Store…" goes: its extensions, not its themes
/// (Browser.webStore).
pub const WEB_STORE: &str = "https://chromewebstore.google.com/category/extensions";

/// Whether a page is the store's (StoreOffer.isStorePage, as much of it as
/// this file needs).
pub fn is_store_page(url: &str) -> bool {
    crate::curtain::host(Some(url)).as_deref() == Some("chromewebstore.google.com")
}

/// The extension a store page is showing (Crx.storeID): the 32 letters at
/// the end of a /detail/ address.
pub fn store_id(url: &str) -> Option<String> {
    let rest = url.split_once("/detail/")?.1;
    let last = rest.split(['/', '?', '#']).find(|p| {
        p.len() == 32
            && p.chars()
                .all(|c| c.is_ascii_lowercase() && c <= 'p' && c >= 'a')
    })?;
    Some(last.to_string())
}

/// What a store page says: its "Add to Search" pressed, or the button put
/// in place on the page for this extension.
pub enum Said {
    Add,
    Placed(String),
}

pub fn read_message(body: &serde_json::Value) -> Option<Said> {
    if body.get("add").is_some() {
        return Some(Said::Add);
    }
    body.get("placed")
        .and_then(|p| p.as_str())
        .map(|p| Said::Placed(p.to_string()))
}

/// Tells a store page what is installed and what is on its way, so its
/// button can say "Added to Search" or "Adding…" (Tab.tellStore).
pub fn tell(tab: &TabRef, installed: &[String], busy: &[String]) {
    let list = |ids: &[String]| serde_json::to_string(ids).unwrap_or_else(|_| "[]".into());
    tab.in_search(&format!(
        "window.__officeStore && window.__officeStore.state({{ installed: {}, busy: {} }})",
        list(installed),
        list(busy)
    ));
}

impl crate::browser::Browser {
    /// The page's "Add to Search" was pressed: the extension this tab is
    /// showing (Browser.addFromStore).
    pub fn add_from_store(self: &std::rc::Rc<Self>, tab: &TabRef) {
        let Some(id) = tab.address().as_deref().and_then(store_id) else {
            return;
        };
        // Downloaded, checked, and asked about before anything is added.
        crate::extensions::install_from_store(&id, true);
        self.tell_store(tab);
    }

    /// Tells this tab's store page what is installed and what is on its
    /// way (Browser.tellStore).
    pub fn tell_store(&self, tab: &TabRef) {
        let Some(url) = tab.address() else { return };
        if !is_store_page(&url) {
            return;
        }
        let installed: Vec<String> = crate::extensions::installed()
            .into_iter()
            .map(|i| i.id)
            .collect();
        tell(tab, &installed, &crate::extensions::busy());
    }
}

/// Browser.followStore: every store page told again whenever what is
/// installed or on its way changes.
pub fn follow(browser: &BrowserRef) {
    let weak = std::rc::Rc::downgrade(browser);
    crate::extensions::watch(move || {
        let Some(browser) = weak.upgrade() else {
            return;
        };
        for tab in browser.tabs.borrow().iter() {
            if tab.built().is_some() {
                browser.tell_store(tab);
            }
        }
    });
    for tab in browser.tabs.borrow().iter() {
        if tab.built().is_some() {
            browser.tell_store(tab);
        }
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_store_page_is_known_by_its_host_and_its_extension_by_its_address() {
        assert!(super::is_store_page(
            "https://chromewebstore.google.com/detail/ublock-origin/cjpalhdlnbpafiamejdnhcphjbkeiagm"
        ));
        assert!(!super::is_store_page("https://example.org/detail/x"));
        assert_eq!(
            super::store_id(
                "https://chromewebstore.google.com/detail/ublock-origin/cjpalhdlnbpafiamejdnhcphjbkeiagm"
            )
            .as_deref(),
            Some("cjpalhdlnbpafiamejdnhcphjbkeiagm")
        );
        // The name in the middle is skipped, and a page that shows no
        // extension has none.
        assert_eq!(
            super::store_id(
                "https://chromewebstore.google.com/detail/cjpalhdlnbpafiamejdnhcphjbkeiagm?hl=en"
            )
            .as_deref(),
            Some("cjpalhdlnbpafiamejdnhcphjbkeiagm")
        );
        assert_eq!(
            super::store_id("https://chromewebstore.google.com/category/extensions"),
            None
        );
    }

    /// The page is told in the shape its own script reads.
    #[test]
    fn what_a_store_page_is_told() {
        let list = serde_json::to_string(&["a".to_string()]).unwrap();
        assert_eq!(list, "[\"a\"]");
        assert!(super::SCRIPT.contains("window.__officeStore"));
        assert!(super::SCRIPT.contains("messageHandlers.officeStore"));
    }
}
