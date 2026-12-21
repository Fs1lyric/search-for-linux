//! Port of Curtain.swift: hide anything, for good.
//!
//! ⇧⌘H, then click a cookie banner, a newsletter overlay, a rail of "related"
//! nonsense — it goes, and it is still gone on that site next time, before the
//! page has drawn a single frame. What is hidden is kept per site in
//! `hidden.json`, upstream's file; the picker and the sheets are upstream's
//! scripts (assets/js/Curtain.*.js).

use crate::session;
use serde::{Deserialize, Serialize};
use std::cell::RefCell;
use std::collections::BTreeMap;

pub const SHEETS: &str = include_str!("../assets/js/Curtain.sheets.js");
const MARKS: &str = include_str!("../assets/js/Curtain.marks.js");
const PICKER: &str = include_str!("../assets/js/Curtain.picker.js");
const ESCAPED: &str = include_str!("../assets/js/Curtain.escaped.js");

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Veil {
    pub selector: String,
    pub label: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub note: Option<String>,
    pub date: f64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub print: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub family: Option<String>,
}

impl Veil {
    pub fn key(&self) -> String {
        let mut hash: u32 = 2_166_136_261;
        for b in format!("{}\n{}", self.selector, self.print.as_deref().unwrap_or("")).bytes() {
            hash = (hash ^ b as u32).wrapping_mul(16_777_619);
        }
        format!("v{}", radix36(hash))
    }

    pub fn target(&self) -> String {
        match self.print {
            None => self.selector.clone(),
            Some(_) => format!("[data-office-veiled~=\"{}\"]", self.key()),
        }
    }

    pub fn rule(&self) -> String {
        let Some(print) = &self.print else {
            return rule(&self.selector);
        };
        // Swift's JSONEncoder: keys in no set order; upstream's guard reads
        // them by name, so any order serves.
        let guarded = serde_json::json!({"k": self.key(), "s": self.selector, "p": print, "f": self.family.clone().unwrap_or_default()});
        format!("/*office-guard {}*/\n{}", guarded, rule(&self.target()))
    }
}

fn radix36(mut n: u32) -> String {
    if n == 0 {
        return "0".into();
    }
    let digits = b"0123456789abcdefghijklmnopqrstuvwxyz";
    let mut out = vec![];
    while n > 0 {
        out.push(digits[(n % 36) as usize]);
        n /= 36;
    }
    out.reverse();
    String::from_utf8(out).unwrap()
}

pub fn rule(selector: &str) -> String {
    format!(
        ":is({selector}):not(#office-veiled):not(#office-veiled):not(#office-veiled) {{ display: none !important; }}"
    )
}

/// A page's host as Curtain keys it: lower case, without www.
pub fn host(url: Option<&str>) -> Option<String> {
    let u = url::Url::parse(url?).ok()?;
    let h = u.host_str()?.to_lowercase();
    Some(h.strip_prefix("www.").map(String::from).unwrap_or(h))
}

#[derive(Default)]
pub struct Curtain {
    pub by_host: BTreeMap<String, Vec<Veil>>,
    file: std::path::PathBuf,
}

impl Curtain {
    pub fn at(file: std::path::PathBuf) -> Curtain {
        let by_host = std::fs::read(&file)
            .ok()
            .and_then(|d| serde_json::from_slice(&d).ok())
            .unwrap_or_default();
        Curtain { by_host, file }
    }

    pub fn veils(&self, host: Option<&str>) -> Vec<Veil> {
        host.and_then(|h| self.by_host.get(h).cloned())
            .unwrap_or_default()
    }

    pub fn hide(&mut self, veil: Veil, host: &str) {
        let list = self.by_host.entry(host.to_string()).or_default();
        if list.iter().any(|v| v.selector == veil.selector) {
            return;
        }
        list.push(veil);
        self.save();
    }

    pub fn restore(&mut self, selector: &str, host: &str) {
        if let Some(l) = self.by_host.get_mut(host) {
            l.retain(|v| v.selector != selector);
            if l.is_empty() {
                self.by_host.remove(host);
            }
        }
        self.save();
    }

    pub fn undo(&mut self, host: &str) -> Option<Veil> {
        let list = self.by_host.get_mut(host)?;
        let last = list.pop();
        if list.is_empty() {
            self.by_host.remove(host);
        }
        self.save();
        last
    }

    pub fn restore_all(&mut self, host: &str) {
        self.by_host.remove(host);
        self.save();
    }

    pub fn css(&self, host: Option<&str>, spared: Option<&str>) -> String {
        self.veils(host)
            .iter()
            .filter(|v| Some(v.selector.as_str()) != spared)
            .map(Veil::rule)
            .collect::<Vec<_>>()
            .join("\n")
    }

    fn save(&self) {
        let snapshot = self.by_host.clone();
        crate::store::Disk::write(self.file.clone(), false, move || {
            serde_json::to_vec(&snapshot).ok()
        });
    }
}

thread_local! {
    static SHARED: RefCell<Option<Curtain>> = const { RefCell::new(None) };
}

pub fn with<R>(f: impl FnOnce(&mut Curtain) -> R) -> R {
    SHARED.with(|c| {
        f(c.borrow_mut()
            .get_or_insert_with(|| Curtain::at(crate::store::file("hidden.json"))))
    })
}

/// The hidden things' stylesheet, put on before the first frame.
pub fn style(css: &str) -> String {
    let escaped = css
        .replace('\\', "\\\\")
        .replace('`', "\\`")
        .replace('$', "\\$");
    ESCAPED
        .replace("{{sheets}}", SHEETS)
        .replace("{{marks}}", MARKS)
        .replace("{{escaped}}", &escaped)
}

/// The picker (⇧⌘H), armed on every page and off until asked for.
pub fn picker() -> String {
    PICKER
        .replace("{{sheets}}", SHEETS)
        .replace("{{marks}}", MARKS)
}

/// What the picker said (VeilRelay): a veil picked, or picking over.
pub enum Said {
    Picked(Veil),
    Ended,
    Trouble(String),
}

pub fn read_message(body: &serde_json::Value) -> Option<Said> {
    if let Some(t) = body.get("trouble").and_then(|t| t.as_str()) {
        return Some(Said::Trouble(t.to_string()));
    }
    if body.get("off").and_then(|o| o.as_bool()) == Some(true) {
        return Some(Said::Ended);
    }
    let selector = body.get("selector")?.as_str()?.to_string();
    let s = |k: &str| body.get(k).and_then(|v| v.as_str()).map(String::from);
    Some(Said::Picked(Veil {
        label: s("label").unwrap_or_else(|| selector.clone()),
        note: Some(s("note").unwrap_or_default()),
        date: session::now(),
        print: s("print").filter(|p| !p.is_empty()),
        family: s("family").filter(|f| !f.is_empty()),
        selector,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn veil(sel: &str, print: Option<&str>) -> Veil {
        Veil {
            selector: sel.into(),
            label: sel.into(),
            note: None,
            date: 0.0,
            print: print.map(String::from),
            family: None,
        }
    }

    #[test]
    fn rules_and_keys() {
        assert_eq!(
            veil(".x", None).rule(),
            ":is(.x):not(#office-veiled):not(#office-veiled):not(#office-veiled) { display: none !important; }"
        );
        let v = veil(".x", Some("p1"));
        assert!(v.key().starts_with('v'));
        assert_eq!(v.target(), format!("[data-office-veiled~=\"{}\"]", v.key()));
        assert!(v.rule().starts_with("/*office-guard {"));
        assert_eq!(radix36(35), "z");
        assert_eq!(radix36(36), "10");
    }

    #[test]
    fn hidden_per_site_and_undone() {
        let f = std::env::temp_dir().join(format!("hidden-{}.json", crate::ids::uuid()));
        let mut c = Curtain::at(f);
        c.hide(veil(".banner", None), "a.com");
        c.hide(veil(".banner", None), "a.com");
        c.hide(veil(".rail", None), "a.com");
        assert_eq!(c.veils(Some("a.com")).len(), 2);
        assert!(c.css(Some("a.com"), Some(".rail")).contains(".banner"));
        assert!(!c.css(Some("a.com"), Some(".rail")).contains(".rail"));
        assert_eq!(c.undo("a.com").unwrap().selector, ".rail");
        c.restore_all("a.com");
        assert!(c.veils(Some("a.com")).is_empty());
        assert_eq!(
            host(Some("https://www.Example.com/x")).as_deref(),
            Some("example.com")
        );
    }

    #[test]
    fn scripts_have_no_holes() {
        assert!(!picker().contains("{{"));
        assert!(!style(".a{}").contains("{{"));
        assert!(style("a`b$c").contains("a\\`b\\$c"));
    }
}
