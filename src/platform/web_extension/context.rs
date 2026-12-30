//! WKWebExtensionContext: one loaded extension — its id, the origin its pages
//! are served from, what it was granted, the tabs it has been told about, and
//! its background content.

use super::manifest::{Background, WebExtension};
use super::match_pattern::MatchPattern;
use super::permissions::{PermissionStatus, Permissions};
use std::cell::{Cell, RefCell};
use std::collections::{HashMap, HashSet};
use std::rc::Rc;

/// WKWebExtensionTab: what the browser tells the engine about one tab. Search's
/// own adapter is `extensions::ExtensionTab`.
pub trait Tab {
    /// WebKit's unique identity for the tab; Search's tab id.
    fn id(&self) -> String;
    /// The window it is in, as `windows.getAll()` numbers them; None outside a row.
    fn window_id(&self) -> Option<i64>;
    fn index_in_window(&self) -> Option<usize>;
    fn url(&self) -> Option<String>;
    fn title(&self) -> Option<String>;
    fn is_loading_complete(&self) -> bool;
    fn is_selected(&self) -> bool;
    fn is_pinned(&self) -> bool;
    fn is_playing_audio(&self) -> bool;
    fn is_muted(&self) -> bool;
    fn is_private(&self) -> bool;
    fn zoom_factor(&self) -> f64;
    fn size(&self) -> (f64, f64);
    /// Its page, when it has one built (never one made to ask).
    fn web_view(&self) -> Option<webkit6::WebView>;
    fn load_url(&self, url: &str) -> Result<(), String>;
    fn reload(&self, from_origin: bool);
    fn go_back(&self);
    fn go_forward(&self);
    fn activate(&self);
    fn close(&self);
    fn set_pinned(&self, pinned: bool);
    fn set_muted(&self, muted: bool);
    fn set_zoom_factor(&self, factor: f64);
}

/// WKWebExtensionWindow.
pub trait Window {
    fn id(&self) -> i64;
    fn tabs(&self) -> Vec<Rc<dyn Tab>>;
    fn active_tab(&self) -> Option<Rc<dyn Tab>>;
    /// "normal" or "popup".
    fn window_type(&self) -> &'static str;
    /// "normal", "minimized", "maximized" or "fullscreen".
    fn state(&self) -> &'static str;
    fn is_private(&self) -> bool;
    /// left, top, width, height, as windows.getAll() gives them.
    fn frame(&self) -> (f64, f64, f64, f64);
    fn screen_frame(&self) -> (f64, f64, f64, f64);
    fn focus(&self);
    fn close(&self) -> Result<(), String>;
    fn set_frame(&self, frame: (f64, f64, f64, f64));
}

/// One of the extension's own pages, as the engine tracks them: so a message
/// reaches every one, and clients.matchAll() can list them.
#[derive(Clone)]
pub struct Page {
    pub view: webkit6::WebView,
    /// "background", "popup", "tab", "options", "sidepanel" or "offscreen".
    pub kind: &'static str,
    pub path: String,
}

/// An error an API call answers with, as Chrome words them.
#[derive(Debug, Clone)]
pub struct Refused(pub String);

impl std::fmt::Display for Refused {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}", self.0)
    }
}

impl std::error::Error for Refused {}

pub struct Context {
    pub web_extension: WebExtension,
    /// The extension's id: `uniqueIdentifier` in WebKit, which Search sets to
    /// the Chrome Web Store id so its pages have Chrome's own addresses.
    pub unique_identifier: String,
    pub permissions: RefCell<Permissions>,
    /// Private tabs are kept from an extension until it is let in
    /// (Settings › Extensions).
    pub has_access_to_private_data: Cell<bool>,
    pub is_loaded: Cell<bool>,
    pub is_inspectable: Cell<bool>,
    /// The tabs the engine has been told about, by Search's tab id.
    pub open_tabs: RefCell<Vec<String>>,
    /// Its pages, the background one first.
    pub pages: RefCell<Vec<Page>>,
    /// What went wrong in it, as Settings › Extensions shows it.
    pub errors: RefCell<Vec<String>>,
    /// The action's state, by tab id and then for the whole extension
    /// (`None`): title, badge text, badge colour, icon path, popup, enabled.
    pub action: RefCell<HashMap<Option<String>, ActionState>>,
    /// runtime.connect ports now open, by their number.
    pub ports: RefCell<HashMap<i64, Port>>,
    pub next_port: Cell<i64>,
    /// The alarms chrome.alarms keeps, by name.
    pub alarms: RefCell<HashMap<String, Alarm>>,
    /// Content scripts registered at runtime (scripting.registerContentScripts).
    pub registered_scripts: RefCell<Vec<super::manifest::ContentScript>>,
    /// Which rulesets of declarative_net_request are on.
    pub rulesets: RefCell<HashSet<String>>,
    /// Where it may run (ExtensionSiteAccess): `None`, every site it was
    /// granted; otherwise only these hosts, each with its subdomains or not.
    /// A grant outside them is kept but not in force, so going back to
    /// every site brings it back.
    pub sites: RefCell<Option<Vec<(String, bool)>>>,
}

#[derive(Debug, Clone, Default)]
pub struct ActionState {
    pub title: Option<String>,
    pub badge_text: Option<String>,
    pub badge_colour: Option<String>,
    pub icon: Option<String>,
    pub popup: Option<String>,
    pub enabled: Option<bool>,
}

#[derive(Debug, Clone)]
pub struct Port {
    pub name: String,
    /// Where it came from and where it goes: page kind, or a tab's id.
    pub from: String,
    pub to: String,
}

#[derive(Debug, Clone)]
pub struct Alarm {
    pub name: String,
    /// When it next goes off, in seconds since the epoch.
    pub when: f64,
    /// Minutes between repeats, if it repeats.
    pub period_in_minutes: Option<f64>,
}

impl Context {
    pub fn new(extension: WebExtension, id: &str) -> Context {
        Context {
            web_extension: extension,
            unique_identifier: id.to_string(),
            permissions: RefCell::new(Permissions::default()),
            has_access_to_private_data: Cell::new(false),
            is_loaded: Cell::new(false),
            is_inspectable: Cell::new(false),
            open_tabs: RefCell::new(Vec::new()),
            pages: RefCell::new(Vec::new()),
            errors: RefCell::new(Vec::new()),
            action: RefCell::new(HashMap::new()),
            ports: RefCell::new(HashMap::new()),
            next_port: Cell::new(1),
            alarms: RefCell::new(HashMap::new()),
            registered_scripts: RefCell::new(Vec::new()),
            rulesets: RefCell::new(HashSet::new()),
            sites: RefCell::new(None),
        }
    }

    /// chrome-extension://<id>/
    pub fn base_url(&self) -> String {
        format!(
            "{}://{}/",
            crate::extensions::SCHEME,
            self.unique_identifier
        )
    }

    pub fn url_for(&self, path: &str) -> String {
        format!("{}{}", self.base_url(), path.trim_start_matches('/'))
    }

    /// Whether an address is one of this extension's own pages.
    pub fn owns(&self, url: &str) -> bool {
        url::Url::parse(url).is_ok_and(|u| {
            (u.scheme() == crate::extensions::SCHEME
                || u.scheme() == crate::extensions::FORMER_SCHEME)
                && u.host_str() == Some(self.unique_identifier.as_str())
        })
    }

    pub fn folder(&self) -> std::path::PathBuf {
        self.web_extension.folder.clone()
    }

    // MARK: - permissions

    pub fn permission_status(&self, permission: &str) -> PermissionStatus {
        self.permissions.borrow().status(permission)
    }

    pub fn set_permission_status(
        &self,
        permission: &str,
        status: PermissionStatus,
        until: Option<f64>,
    ) {
        self.permissions
            .borrow_mut()
            .set_status(permission, status, until);
    }

    pub fn has_permission(&self, permission: &str) -> bool {
        self.permissions.borrow().has(permission)
    }

    /// WebKit's hasAccess(to:), with the extension's own pages always its own.
    pub fn has_access(&self, url: &str) -> bool {
        self.owns(url) || (self.permissions.borrow().has_access(url) && self.may_run_on(url))
    }

    /// Whether "Runs on" lets it onto this address at all.
    pub fn may_run_on(&self, url: &str) -> bool {
        match self.sites.borrow().as_ref() {
            None => true,
            Some(sites) => crate::extension_site_access::SiteAccess::site_of(url)
                .is_some_and(|host| crate::extension_site_access::within(sites, &host)),
        }
    }

    /// Patterns as far as "Runs on" lets them reach: as they are for every
    /// site, otherwise narrowed to its hosts.
    pub fn narrowed(&self, patterns: &[String]) -> Vec<String> {
        match self.sites.borrow().as_ref() {
            None => patterns.to_vec(),
            Some(sites) => crate::extension_site_access::narrow_all(patterns, sites),
        }
    }

    pub fn granted_permission_match_patterns(&self) -> Vec<String> {
        self.permissions.borrow().granted_pattern_list()
    }

    pub fn denied_permission_match_patterns(&self) -> Vec<String> {
        let mut out: Vec<String> = self
            .permissions
            .borrow()
            .denied_patterns
            .keys()
            .cloned()
            .collect();
        out.sort();
        out
    }

    pub fn set_permission_match_pattern_status(
        &self,
        pattern: &str,
        status: PermissionStatus,
        until: Option<f64>,
    ) {
        self.permissions
            .borrow_mut()
            .set_pattern_status(pattern, status, until);
    }

    /// The patterns in force: what was granted, as patterns.
    pub fn current_permission_match_patterns(&self) -> Vec<MatchPattern> {
        self.narrowed(&self.granted_permission_match_patterns())
            .iter()
            .filter_map(|p| MatchPattern::parse(p))
            .collect()
    }

    /// Everything the manifest asked for, granted at install, as WebKit does
    /// once the person has said yes to the extension itself.
    pub fn grant_requested(&self) {
        let mut p = self.permissions.borrow_mut();
        for name in self.web_extension.requested_permissions() {
            p.set_status(&name, PermissionStatus::GrantedExplicitly, None);
        }
        for pattern in self.web_extension.requested_match_patterns() {
            p.set_pattern_status(&pattern, PermissionStatus::GrantedExplicitly, None);
        }
    }

    // MARK: - the row

    pub fn did_open_tab(&self, id: &str) {
        let mut tabs = self.open_tabs.borrow_mut();
        if !tabs.iter().any(|t| t == id) {
            tabs.push(id.to_string());
        }
    }

    pub fn did_close_tab(&self, id: &str) {
        self.open_tabs.borrow_mut().retain(|t| t != id);
    }

    pub fn knows_tab(&self, id: &str) -> bool {
        self.open_tabs.borrow().iter().any(|t| t == id)
    }

    // MARK: - its pages

    pub fn add_page(&self, view: &webkit6::WebView, kind: &'static str, path: &str) {
        self.pages.borrow_mut().push(Page {
            view: view.clone(),
            kind,
            path: path.to_string(),
        });
    }

    pub fn forget_page(&self, view: &webkit6::WebView) {
        super::controller::shared().detach_page(view);
        self.pages.borrow_mut().retain(|p| p.view != *view);
    }

    pub fn background_page(&self) -> Option<Page> {
        self.pages
            .borrow()
            .iter()
            .find(|p| p.kind == "background")
            .cloned()
    }

    pub fn has_background_content(&self) -> bool {
        self.web_extension.has_background_content()
    }

    /// The page the engine makes for background content, as WebKit generates
    /// one for a service worker: the scripts in a document of the
    /// extension's own origin, with the runtime and the shim before them.
    pub fn background_html(&self) -> Option<String> {
        let background = self.web_extension.background()?;
        let scripts: Vec<String> = match &background {
            Background::Worker { script, module } => {
                vec![format!(
                    "<script src=\"/{}\"{}></script>",
                    script.trim_start_matches('/'),
                    if *module { " type=\"module\"" } else { "" }
                )]
            }
            Background::Scripts { scripts, .. } => scripts
                .iter()
                .map(|s| format!("<script src=\"/{}\"></script>", s.trim_start_matches('/')))
                .collect(),
            // Its own page is loaded as written, not generated.
            Background::Page { .. } => return None,
        };
        Some(format!(
            "<!doctype html>\n<html><head><meta charset=\"utf-8\">\n<script src=\"/{}\"></script>\n<script src=\"/{}\"></script>\n</head><body>\n{}\n</body></html>\n",
            super::controller::RUNTIME_FILE,
            crate::extension_shims::FILE,
            scripts.join("\n")
        ))
    }

    /// Where background content is loaded from: its own page, or the one made.
    pub fn background_path(&self) -> Option<String> {
        match self.web_extension.background()? {
            Background::Page { page, .. } => Some(page),
            _ => Some(super::controller::BACKGROUND_PAGE.to_string()),
        }
    }

    pub fn note_error(&self, text: &str) {
        self.errors.borrow_mut().push(text.to_string());
    }

    /// The action as it stands for one tab: what was set for it over what
    /// was set for the extension, as Chrome layers them.
    pub fn action_state(&self, tab: Option<&str>) -> ActionState {
        let action = self.action.borrow();
        let all = action.get(&None).cloned().unwrap_or_default();
        let mine = tab
            .and_then(|t| action.get(&Some(t.to_string())))
            .cloned()
            .unwrap_or_default();
        ActionState {
            title: mine.title.or(all.title),
            badge_text: mine.badge_text.or(all.badge_text),
            badge_colour: mine.badge_colour.or(all.badge_colour),
            icon: mine.icon.or(all.icon),
            popup: mine.popup.or(all.popup),
            enabled: mine.enabled.or(all.enabled),
        }
    }

    pub fn set_action(&self, tab: Option<&str>, f: impl FnOnce(&mut ActionState)) {
        let mut action = self.action.borrow_mut();
        let entry = action.entry(tab.map(String::from)).or_default();
        f(entry);
    }

    /// The title the button carries now: what was set, else the manifest's.
    pub fn action_title(&self, tab: Option<&str>) -> String {
        self.action_state(tab)
            .title
            .unwrap_or_else(|| self.web_extension.action_title())
    }

    pub fn popup_path(&self, tab: Option<&str>) -> Option<String> {
        self.action_state(tab)
            .popup
            .filter(|p| !p.is_empty())
            .or_else(|| self.web_extension.default_popup())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn context() -> Context {
        let root = std::env::temp_dir().join(format!("sfl-context-{}", crate::ids::uuid()));
        std::fs::create_dir_all(&root).unwrap();
        std::fs::write(
            root.join("manifest.json"),
            json!({"manifest_version": 3, "name": "A", "version": "1",
                   "permissions": ["tabs"], "host_permissions": ["https://a.com/*"],
                   "action": {"default_title": "Press me"},
                   "background": {"service_worker": "bg.js"}})
            .to_string(),
        )
        .unwrap();
        let e = WebExtension::load(&root).unwrap();
        Context::new(e, "abcdefghijklmnopabcdefghijklmnop")
    }

    #[test]
    fn its_own_pages_are_always_its_own() {
        let c = context();
        assert_eq!(
            c.base_url(),
            "chrome-extension://abcdefghijklmnopabcdefghijklmnop/"
        );
        assert!(c.owns(&c.url_for("popup.html")));
        assert!(c.owns("webkit-extension://abcdefghijklmnopabcdefghijklmnop/p.html"));
        assert!(!c.owns("chrome-extension://other/p.html"));
        assert!(c.has_access(&c.url_for("p.html")), "before any grant");
        assert!(!c.has_access("https://a.com/"));
        c.grant_requested();
        assert!(c.has_permission("tabs"));
        assert!(c.has_access("https://a.com/"));
        assert!(!c.has_access("https://b.com/"));
    }

    #[test]
    fn a_tabs_action_state_lies_over_the_extensions() {
        let c = context();
        assert_eq!(c.action_title(None), "Press me");
        c.set_action(None, |a| a.badge_text = Some("3".into()));
        c.set_action(Some("t1"), |a| a.title = Some("Just here".into()));
        assert_eq!(c.action_title(Some("t1")), "Just here");
        assert_eq!(c.action_title(Some("t2")), "Press me");
        assert_eq!(c.action_state(Some("t1")).badge_text.as_deref(), Some("3"));
    }

    #[test]
    fn background_content_is_a_page_the_engine_writes() {
        let c = context();
        let html = c.background_html().unwrap();
        assert!(html.contains("<script src=\"/bg.js\"></script>"), "{html}");
        assert!(html.contains(super::super::controller::RUNTIME_FILE));
        assert!(html.contains(crate::extension_shims::FILE));
        assert_eq!(
            c.background_path().as_deref(),
            Some(super::super::controller::BACKGROUND_PAGE)
        );
        let _ = std::fs::remove_dir_all(&c.web_extension.folder);
    }

    #[test]
    fn tabs_are_remembered_as_the_engine_is_told() {
        let c = context();
        c.did_open_tab("t1");
        c.did_open_tab("t1");
        c.did_open_tab("t2");
        assert_eq!(*c.open_tabs.borrow(), vec!["t1".to_string(), "t2".into()]);
        c.did_close_tab("t1");
        assert!(!c.knows_tab("t1"));
        assert!(c.knows_tab("t2"));
    }
}
