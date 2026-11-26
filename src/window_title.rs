//! Port of WindowTitle.swift.
//!
//! The window's name: never drawn, since the title bar is hidden, but read by
//! the desktop (task switchers, the dock). It is named for the page in front;
//! a private tab only as one, since its page is nobody else's business.

/// What the window is called for a page: the name you gave the tab, else the
/// page's own, else the app's.
pub fn name(page: &str, private: bool) -> String {
    if private {
        return "Private Tab".into();
    }
    let trimmed = page.trim();
    if trimmed.is_empty() {
        "Search".into()
    } else {
        trimmed.into()
    }
}

/// Names the window for the tab in front, if it changed.
pub fn set(
    window: &impl gtk::prelude::GtkWindowExt,
    tab_name: Option<&str>,
    tab_title: &str,
    private: bool,
) {
    let title = name(tab_name.unwrap_or(tab_title), private);
    if window.title().as_deref() != Some(title.as_str()) {
        window.set_title(Some(&title));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn window_is_named_for_its_page() {
        assert_eq!(name("Example Domain", false), "Example Domain");
        assert_eq!(name("  Example Domain \n", false), "Example Domain");
    }

    #[test]
    fn window_without_a_page_title_is_named_for_the_app() {
        assert_eq!(name("", false), "Search");
        assert_eq!(name("   ", false), "Search");
    }

    #[test]
    fn private_tab_never_gives_its_page_away() {
        assert_eq!(name("Something personal", true), "Private Tab");
    }
}
