//! Port of Inspector.swift: the Web Inspector — WebKit's own, on the tab in
//! front, from the View menu and its keys, as from Inspect Element in a
//! page's right-click menu. The keys are Chrome's and Arc's: Alt+Ctrl+I for
//! the inspector, Alt+Ctrl+J for the console, Alt+Ctrl+C to pick an element
//! on the page.
//!
//! Upstream reaches the inspector through names outside WebKit's public
//! framework, each checked before it is used. WebKitGTK has a public
//! inspector instead (WebKitWebInspector): `show`, `close`, `is_attached`,
//! `closed`. What it has no call for is left undone rather than faked:
//!
//! - `showConsole` and `toggleElementSelection` have no WebKitGTK call.
//!   Alt+Ctrl+J and Alt+Ctrl+C open the inspector, as upstream's do, and
//!   leave the tab and the picking to the inspector's own keys.
//! - The coat (Chrome's colors, Keep the Web Inspector dark) cannot go on:
//!   the inspector's page is a WebKitWebViewBase, not a WebKitWebView, so
//!   nothing can be run in it and it takes no stylesheet from outside.
//!   Upstream's stylesheet is kept beside this file (assets/css) against
//!   the day WebKitGTK opens that page, and the two switches say so in
//!   Settings.
//!
//! `isVisible` has no call either: a show is noted here and WebKitGTK's
//! `closed` takes it off again.

use gtk::prelude::*;
use webkit6::prelude::*;

/// Upstream's `skin`, copied as it is — unused until WebKitGTK gives a way
/// into the inspector's own page (see the file's note).
pub const SKIN: &str = include_str!("../assets/css/Inspector.skin.css");

thread_local! {
    /// Which inspectors are up.
    static OPEN: std::cell::RefCell<Vec<webkit6::WebInspector>> =
        const { std::cell::RefCell::new(Vec::new()) };
}

fn is_visible(inspector: &webkit6::WebInspector) -> bool {
    OPEN.with(|o| o.borrow().iter().any(|i| i == inspector))
}

fn note_open(inspector: &webkit6::WebInspector) {
    if is_visible(inspector) {
        return;
    }
    OPEN.with(|o| o.borrow_mut().push(inspector.clone()));
    let mine = inspector.clone();
    inspector.connect_closed(move |_| {
        OPEN.with(|o| o.borrow_mut().retain(|i| *i != mine));
    });
}

/// The inspector of the tab in front — none for a blank tab, which has no
/// page to look at.
fn of_front(browser: &crate::browser::BrowserRef) -> Option<webkit6::WebInspector> {
    let tab = browser.active()?;
    if !tab.is_web() {
        return None;
    }
    tab.built()?.inspector()
}

/// Alt+Ctrl+I: the inspector, or put away if it is up (upstream's ⌥⌘I,
/// `toggleWebInspector`).
pub fn toggle(browser: &crate::browser::BrowserRef) {
    let Some(inspector) = of_front(browser) else {
        return;
    };
    if is_visible(&inspector) {
        inspector.close();
        OPEN.with(|o| o.borrow_mut().retain(|i| *i != inspector));
    } else {
        show(&inspector);
    }
}

/// Alt+Ctrl+J: the inspector, which opens where it was last (⌥⌘J,
/// `showWebConsole`; WebKitGTK has no call for its console tab).
pub fn show_console(browser: &crate::browser::BrowserRef) {
    if let Some(inspector) = of_front(browser) {
        show(&inspector);
    }
}

/// Alt+Ctrl+C: the inspector, where the picking is its own ⇧C (⌥⌘C,
/// `inspectWebElement`; WebKitGTK has no call for element selection).
pub fn inspect_element(browser: &crate::browser::BrowserRef) {
    if let Some(inspector) = of_front(browser) {
        show(&inspector);
    }
}

fn show(inspector: &webkit6::WebInspector) {
    inspector.show();
    note_open(inspector);
}

/// The page's own Inspect Element: WebKit opens the inspector itself, and
/// this only notes that it is up (upstream's `dressInspector` puts the coat
/// on here).
pub fn opened_by_the_page(web: &webkit6::WebView) {
    if let Some(inspector) = web.inspector() {
        note_open(&inspector);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Upstream's stylesheet is kept whole, for the day the inspector's
    /// page can be reached.
    #[test]
    fn the_skin_is_upstreams() {
        assert!(SKIN.contains("--search-accent: #0b57d0;"));
        assert!(SKIN.contains("@media (prefers-color-scheme: dark) {"));
        assert!(SKIN.contains("box-shadow: inset 0 -2px 0 var(--search-accent) !important;"));
        // Upstream wraps it in a JavaScript template string.
        assert!(!SKIN.contains('`'));
    }
}
