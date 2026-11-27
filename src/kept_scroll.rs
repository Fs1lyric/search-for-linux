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

pub const SCRIPT: &str = include_str!("../assets/js/KeptScroll.script.js");

#[cfg(test)]
mod tests {
    #[test]
    fn script_is_upstreams() {
        assert!(super::SCRIPT.contains("history.scrollRestoration === 'manual'"));
        assert!(super::SCRIPT.contains("addEventListener('pageshow'"));
    }
}
