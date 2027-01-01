//! Port of Dusk.swift and DuskColours.swift: light pages darkened while
//! Search is dark (Settings › Appearance › Darken pages), each site's own
//! choice kept (`dusk.sites`). The page side is upstream's script and colour
//! engine (assets/js/Dusk.script.js, DuskColours.engine.js). The GTK port
//! defers visual recalculation while WebKit reports the document hidden.

use std::cell::RefCell;
use std::collections::HashMap;

const SCRIPT: &str = include_str!("../assets/js/Dusk.script.js");
const ENGINE: &str = include_str!("../assets/js/DuskColours.engine.js");
pub const SLOT: &str = "/*COLOURS*/";
pub const NAME: &str = "officeDusk";
pub const LET_GO: &str = "window.__officeDusk && window.__officeDusk.update({ on: false })";

thread_local! {
    /// What each site turned out to be when looked at: dark already, or not.
    static SEEN: RefCell<HashMap<String, bool>> = RefCell::new(HashMap::new());
    /// ⌥⇧⌘D: every page as its site made it, until pressed again or Search
    /// quits (Dusk.paused). Never written down, as upstream's isn't.
    static PAUSED: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// Whether the darkening is paused for this run.
pub fn paused() -> bool {
    PAUSED.with(|p| p.get())
}

/// Pauses the darkening, or lets it back on; says which it now is.
pub fn pause(on: bool) -> bool {
    PAUSED.with(|p| p.set(on));
    on
}

pub fn sites() -> HashMap<String, bool> {
    crate::store::settings()
        .get("dusk.sites")
        .unwrap_or_default()
}

pub fn active() -> bool {
    crate::prefs::with(|p| p.darkens_pages())
}

pub fn frame_is_dark() -> bool {
    crate::style::dark()
}

pub fn saw(host: &str, dark: bool) {
    SEEN.with(|s| s.borrow_mut().insert(host.to_string(), dark));
}

fn seen(host: &str) -> Option<bool> {
    SEEN.with(|s| s.borrow().get(host).copied())
}

pub fn wanted(host: Option<&str>) -> bool {
    let Some(host) = host else { return false };
    if paused() || !active() || !frame_is_dark() {
        return false;
    }
    match sites().get(host) {
        Some(c) => *c,
        None => seen(host) == Some(false),
    }
}

/// ⇧⌘D: this site darkened, or not, from now on; back to Search's own
/// judgement when the choice matches what it measured.
pub fn choose(darkened: bool, host: &str) {
    let mut s = sites();
    let measured = seen(host).map(|d| !d);
    if Some(darkened) == measured {
        s.remove(host);
    } else {
        s.insert(host.to_string(), darkened);
    }
    crate::store::settings().set_codable("dusk.sites", &s);
}

pub fn filters(host: &str) -> bool {
    host != "docs.google.com"
}

fn config(host: &str) -> String {
    let mode = crate::store::settings()
        .string("dusk.mode")
        .unwrap_or_else(|| "colours".into());
    serde_json::json!({
        "on": true, "host": host, "mode": mode, "filter": filters(host),
        "choice": sites().get(host).copied(), "known": seen(host),
    })
    .to_string()
}

/// The page's script, or none: on with Search dark, unless the site said no.
pub fn script(host: Option<&str>) -> Option<String> {
    let host = host?;
    if !active() || !frame_is_dark() || sites().get(host) == Some(&false) {
        return None;
    }
    let whole = SCRIPT.replace(SLOT, ENGINE);
    Some(format!("({whole})({});", config(host)))
}

#[cfg(test)]
mod tests {
    #[test]
    fn the_engine_goes_in_its_slot() {
        assert!(super::SCRIPT.contains(super::SLOT));
        assert!(super::filters("example.com") && !super::filters("docs.google.com"));
    }
}
