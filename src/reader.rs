//! Port of Reader.swift: ⇧⌘R strips a page down to the article.
//!
//! Upstream's scripts and sheet, verbatim (assets/js/Reader.*): `script`
//! finds the article and presents it in the page itself, under the sheet.

const PRESENT: &str = include_str!("../assets/js/Reader.present.js");
const SCRIPT: &str = include_str!("../assets/js/Reader.script.js");
pub const SHEET: &str = include_str!("../assets/js/Reader.sheet.css");

/// `present` and the article finder, as one function body.
pub fn script() -> String {
    format!("{PRESENT}{SCRIPT}")
}

/// The article's look: light, dark, or the window's (Settings › Browsing ›
/// Reading mode follows the window, on unless turned off).
pub fn look() -> crate::design::Look {
    let s = crate::store::settings();
    if !s.bool_or("reader.follows", true) {
        return crate::design::Look::Light;
    }
    s.string("reader.look")
        .and_then(|l| crate::design::Look::from_raw(&l))
        .unwrap_or(crate::design::Look::System)
}

pub fn apply(look: crate::design::Look) -> String {
    match look {
        crate::design::Look::System => {
            "document.documentElement.removeAttribute('data-office-look');".into()
        }
        l => format!(
            "document.documentElement.setAttribute('data-office-look','{}');",
            l.raw()
        ),
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn the_sheet_and_script_are_whole() {
        assert!(super::SHEET.contains("#office-reader"));
        assert!(super::script().contains("function present("));
        assert!(!super::script().contains("{{"));
    }
}
