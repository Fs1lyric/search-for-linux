//! What becomes of a page's main response: shown, or sent to Downloads
//! (Browser.swift's decidePolicyFor navigationResponse,
//! `canShowMIMEType ? .allow : .download`).
//!
//! Not upstream: WebKitGTK says it can't show a response with no type at
//! all, which WKWebView sniffs and shows. YouTube's home page, answered
//! from cache or a service worker without a Content-Type, went to
//! Downloads as "download 3" behind a white "Frame load interrupted"
//! page. A response with no type, or a page's own types, stays in the tab.

/// Whether a main-frame response goes to Downloads, given its MIME type
/// and whether WebKit says it can show it.
pub fn downloads(mime: &str, supported: bool) -> bool {
    if supported {
        return false;
    }
    let mime = mime.trim().to_ascii_lowercase();
    let essence = mime.split(';').next().unwrap_or("").trim();
    if essence.is_empty() {
        return false;
    }
    !matches!(
        essence,
        "text/html" | "application/xhtml+xml" | "text/xml" | "application/xml" | "text/plain"
    )
}

#[cfg(test)]
mod tests {
    use super::downloads;

    #[test]
    fn a_type_webkit_shows_stays_in_the_tab() {
        assert!(!downloads("image/png", true));
    }

    #[test]
    fn a_file_webkit_cannot_show_goes_to_downloads() {
        assert!(downloads("application/zip", false));
        assert!(downloads("application/octet-stream", false));
    }

    #[test]
    fn a_response_with_no_type_stays_in_the_tab() {
        assert!(!downloads("", false));
        assert!(!downloads("  ", false));
    }

    #[test]
    fn a_page_is_never_saved_as_a_download() {
        assert!(!downloads("text/html", false));
        assert!(!downloads("TEXT/HTML; charset=utf-8", false));
        assert!(!downloads("application/xhtml+xml", false));
    }
}
