//! Port of ExtensionReturnNavigation.swift.
//!
//! The source of an extension return cannot be inferred from the view's url:
//! during a server redirect that property already contains the destination.
//! Keep native navigation provenance for a redirect from a still-blank tab.
//!
//! Linux: WebKitGTK's policy decision doesn't expose the source frame or its
//! security origin, so the caller builds [`Action`] from what it has: the
//! request, whether it targets the top frame, and the tab's current document
//! as the source. A WKNavigation becomes a number the caller assigns to each
//! navigation it starts.

/// What upstream reads off a WKNavigationAction.
#[derive(Debug, Clone, Default)]
pub struct Action {
    /// The target frame is the main frame.
    pub main_frame: bool,
    pub url: Option<String>,
    pub method: Option<String>,
    pub has_body: bool,
    /// The source frame is the main frame.
    pub source_main_frame: bool,
    /// The source frame's security origin: protocol, host, port (0: none).
    pub source_protocol: String,
    pub source_host: String,
    pub source_port: u16,
    /// The source frame's document address.
    pub source_document: Option<String>,
}

#[derive(Debug, Default)]
pub struct ExtensionReturnNavigation {
    navigation: Option<u64>,
    server_origin: Option<String>,
    candidate: Option<String>,
    /// Last http(s) URL this tab navigated to, used for rule redirects.
    requested: Option<String>,
    pub revision: u64,
}

impl ExtensionReturnNavigation {
    pub fn new() -> Self {
        Self::default()
    }

    /// A declarativeNetRequest rule redirected the page from a site to one
    /// of the extension's files. WebKit cancels the site navigation and
    /// starts a new one to the file, with no page left to identify the
    /// site. So the source is the URL this tab was just sent to, read once,
    /// before anything else, and only for WebKit's rule redirect
    /// (see Browser.routeRuleRedirect).
    pub fn rule_source(&mut self, action: &Action) -> Option<String> {
        let requested = self.requested.take();
        if !action.main_frame {
            return None;
        }
        requested
    }

    /// Returns the document's native HTTPS origin for ordinary navigations.
    /// An opaque blank document needs a subsequent server-redirect callback.
    pub fn source(&mut self, action: &Action) -> Option<String> {
        if !action.main_frame {
            return None;
        }
        self.revision = self.revision.wrapping_add(1);
        self.candidate = None;
        self.requested = web_origin(action.url.as_deref());
        if !action.source_main_frame
            || action.method.as_deref().unwrap_or("GET") != "GET"
            || action.has_body
        {
            return None;
        }
        if action.source_protocol.eq_ignore_ascii_case("https") && !action.source_host.is_empty() {
            let port = if action.source_port > 0 {
                format!(":{}", action.source_port)
            } else {
                String::new()
            };
            return Some(format!("https://{}{port}/", action.source_host));
        }
        let document = action.source_document.as_deref();
        if action.source_protocol.is_empty()
            && action.source_host.is_empty()
            && (document.is_none() || document == Some("about:blank"))
        {
            if let Some(target) = &action.url {
                let scheme = target.split(':').next().unwrap_or("").to_lowercase();
                if scheme == "chrome-extension" || scheme == "webkit-extension" {
                    self.candidate = Some(target.clone());
                }
            }
        }
        None
    }

    pub fn started(&mut self, navigation: u64, url: Option<&str>) {
        self.navigation = Some(navigation);
        self.server_origin = https_origin(url);
        self.candidate = None;
    }

    /// Called only by the main-frame server-redirect callback, for the same
    /// provisional navigation. Never infer a redirect from an error, a
    /// Referer header, the address bar, or a previously visited page.
    pub fn redirected(&mut self, navigation: u64, url: Option<&str>) -> Option<(String, String)> {
        if self.navigation != Some(navigation) {
            return None;
        }
        let source = self.server_origin.take();
        self.server_origin = https_origin(url);
        let candidate = self.candidate.take();
        let url = url?;
        if candidate.as_deref() != Some(url) {
            return None;
        }
        Some((url.to_string(), source?))
    }

    pub fn finished(&mut self, navigation: Option<u64>) {
        if self.navigation != navigation {
            return;
        }
        self.navigation = None;
        self.server_origin = None;
        self.candidate = None;
    }
}

fn origin_of(url: Option<&str>, schemes: &[&str]) -> Option<String> {
    let url = url::Url::parse(url?).ok()?;
    if !schemes.contains(&url.scheme()) {
        return None;
    }
    let host = url.host_str().filter(|h| !h.is_empty())?;
    if !url.username().is_empty() || url.password().is_some() {
        return None;
    }
    let port = url.port().map(|p| format!(":{p}")).unwrap_or_default();
    Some(format!("{}://{host}{port}/", url.scheme()))
}

/// Origin of an http(s) URL. Only used by rule_source.
fn web_origin(url: Option<&str>) -> Option<String> {
    origin_of(url, &["http", "https"])
}

fn https_origin(url: Option<&str>) -> Option<String> {
    origin_of(url, &["https"])
}

#[cfg(test)]
mod tests {
    use super::*;

    fn blank_to(url: &str) -> Action {
        Action {
            main_frame: true,
            url: Some(url.into()),
            source_main_frame: true,
            source_document: Some("about:blank".into()),
            ..Default::default()
        }
    }

    #[test]
    fn an_https_page_is_its_own_source() {
        let mut nav = ExtensionReturnNavigation::new();
        let action = Action {
            main_frame: true,
            url: Some("chrome-extension://abc/done.html".into()),
            source_main_frame: true,
            source_protocol: "https".into(),
            source_host: "example.com".into(),
            source_port: 8443,
            ..Default::default()
        };
        assert_eq!(
            nav.source(&action).as_deref(),
            Some("https://example.com:8443/")
        );
        let post = Action {
            method: Some("POST".into()),
            ..action
        };
        assert_eq!(nav.source(&post), None);
    }

    #[test]
    fn a_blank_tab_takes_its_source_from_the_server_redirect_only() {
        let mut nav = ExtensionReturnNavigation::new();
        let target = "chrome-extension://abc/done.html";
        assert_eq!(nav.source(&blank_to(target)), None);
        nav.started(1, Some("https://sign.in/start"));
        // A redirect for a different navigation is ignored.
        assert_eq!(nav.redirected(2, Some(target)), None);
        assert_eq!(
            nav.redirected(1, Some(target)),
            None,
            "the candidate went when the navigation started"
        );
        nav.source(&blank_to(target));
        let _ = nav.redirected(1, Some("https://sign.in/next"));
        assert_eq!(nav.redirected(1, Some(target)), None, "one redirect only");
        // The redirect's policy decision targets the file, so the source is
        // the https page the navigation was on.
        nav.started(3, Some("https://sign.in/start"));
        nav.source(&blank_to(target));
        assert_eq!(
            nav.redirected(3, Some(target)),
            Some((target.to_string(), "https://sign.in/".to_string()))
        );
        nav.finished(Some(3));
        assert_eq!(nav.redirected(3, Some(target)), None);
    }

    #[test]
    fn a_rule_source_is_read_once_for_the_main_frame() {
        let mut nav = ExtensionReturnNavigation::new();
        nav.source(&blank_to("https://user:pw@example.com/"));
        assert_eq!(
            nav.rule_source(&blank_to("x")),
            None,
            "no site with a password"
        );
        nav.source(&blank_to("http://example.com:8080/a?b"));
        assert_eq!(
            nav.rule_source(&blank_to("x")).as_deref(),
            Some("http://example.com:8080/")
        );
        assert_eq!(nav.rule_source(&blank_to("x")), None, "read once");
    }
}
