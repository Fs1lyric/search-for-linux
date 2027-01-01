//! Port of KeptScroll.swift: back to a page that keeps its own scroll comes
//! back where you left it.
//!
//! A page can tell the browser it will put its scroll back itself
//! (history.scrollRestoration = 'manual'). GitHub's issue and pull request
//! pages do. In Chrome that page comes back from the back-forward cache where
//! it was left; WebKit brings the same page back at the very top.
//!
//! So, in Search's world and only for the main frame: a page going into the
//! cache in manual mode leaves its position here, and when it comes back out
//! still at the very top, it goes back there. The page's own pageshow handlers
//! run after this one, so a page that does scroll itself somewhere has the
//! last word. The script is upstream's own (assets/js/KeptScroll.script.js).

#![forbid(unsafe_code)]

use webkit6::prelude::*;

pub const SCRIPT: &str = include_str!("../assets/js/KeptScroll.script.js");

/// Restore a suspended document's auto scroll only if WebKit and the page
/// have left it at the origin. The check in the page also covers navigation
/// between the GTK load event and JavaScript execution.
pub(crate) fn after_wake(view: &webkit6::WebView, uri: &str, (x, y): (f64, f64)) {
    if (x == 0.0 && y == 0.0) || view.uri().as_deref() != Some(uri) {
        return;
    }
    let Ok(uri) = serde_json::to_string(uri) else {
        return;
    };
    let script = format!(
        "if (location.href === {uri} && history.scrollRestoration === 'auto' \
        && window.scrollX === 0 && window.scrollY === 0) {{ \
            window.scrollTo({{left: {x}, top: {y}, behavior: 'instant'}}); \
        }}"
    );
    view.evaluate_javascript(
        &script,
        Some(crate::web::WORLD),
        None,
        gtk::gio::Cancellable::NONE,
        |_| {},
    );
}

#[cfg(test)]
mod tests {
    #[test]
    fn script_is_upstreams() {
        assert!(super::SCRIPT.contains("history.scrollRestoration === 'manual'"));
        assert!(super::SCRIPT.contains("addEventListener('pageshow'"));
    }
}
