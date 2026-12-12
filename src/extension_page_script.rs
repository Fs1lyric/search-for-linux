//! Port of ExtensionPageScript.swift: a script of an extension's own, run in
//! a page whose Content Security Policy refused it.
//!
//! In Chrome, a <script src="chrome-extension://<id>/file.js"> that a content
//! script puts in a page loads whatever the page's policy says: the
//! extension's own files are outside it. WebKit holds them to the page's
//! policy, and YouTube's script-src names no extension — Language Reactor's
//! and Ambient light's scripts never ran there, and nothing of theirs showed.
//!
//! The content script's shim notices its own script element refused and asks
//! here, through a message handler that exists only in that extension's
//! content-script world ("searchPageScript", in WebExtension-<id>): neither
//! the page, nor the extension's own pages, nor another extension can reach
//! it. Run only if
//! - the tab isn't on its way to another address, and the frame's document
//!   is an http(s) page the extension has been granted;
//! - the extension may run scripts there: it has `scripting`, or a content
//!   script of its manifest is for that page;
//! - the file is its own, a file inside its folder named by a normalized path
//!   (no "." or ".." part, links resolved) that its manifest's
//!   web_accessible_resources list for that page;
//!
//! then, in one evaluation in the page's own world, without a user gesture:
//! first a check that the document there is still the one at that address
//! (else nothing runs), then document.currentScript set to the element (the
//! page's own descriptor put back in a microtask), then the file. Nothing
//! else: no inline code, no other extension's file, no frame. Every refusal
//! goes to the extension's error list.
//!
//! Linux: WebKitGTK's script message names neither the frame nor the page it
//! came from, so the handler is put on each tab's own UserContentManager
//! (one per tab here) with that tab's view, and the page's address is the
//! one the shim sends. The evaluation runs in the tab's top frame and its
//! first line holds it to that address, so a subframe's request, or one
//! naming another page, runs nothing — upstream's `isMainFrame` check, made
//! where WebKitGTK can make it. Upstream's sign-in hold (`tab.held`) has no
//! counterpart here yet.

use crate::platform::web_extension::{MatchPattern, controller};
use serde_json::Value;
use std::cell::RefCell;
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use webkit6::javascriptcore;

pub const HANDLER_NAME: &str = "searchPageScript";

thread_local! {
    /// Tokens already run, per extension: a request asked twice runs once.
    static RAN: RefCell<HashSet<String>> = RefCell::new(HashSet::new());
}

#[derive(Debug, Clone, PartialEq)]
pub struct Refused(pub String);

impl std::fmt::Display for Refused {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

fn refused<T>(why: &str) -> Result<T, Refused> {
    Err(Refused(why.to_string()))
}

// MARK: - what may run

/// The path as a list of decoded parts: no empty, "." or ".." part, no
/// NUL, no backslash. None if it isn't one.
pub fn normalized(path: &str) -> Option<String> {
    let decoded = percent_encoding::percent_decode_str(path)
        .decode_utf8()
        .ok()?
        .into_owned();
    let mut parts: Vec<&str> = decoded.split('/').collect();
    if parts.first() == Some(&"") {
        parts.remove(0);
    }
    if parts.is_empty()
        || parts.iter().any(|p| {
            p.is_empty() || *p == "." || *p == ".." || p.contains('\0') || p.contains('\\')
        })
    {
        return None;
    }
    Some(parts.join("/"))
}

/// Whether a manifest's web_accessible_resources let a page at `page`
/// load `path` (normalized, relative). MV2's list of globs is for every
/// page; MV3's entries each name the pages they are for.
pub fn accessible(path: &str, page: &str, manifest: &Value) -> bool {
    let entries = manifest
        .get("web_accessible_resources")
        .and_then(|v| v.as_array())
        .cloned()
        .unwrap_or_default();
    for entry in &entries {
        if let Some(glob) = entry.as_str() {
            if glob_matches(glob, path) {
                return true;
            }
            continue;
        }
        let Some(resources) = entry.get("resources").and_then(|v| v.as_array()) else {
            continue;
        };
        if !resources
            .iter()
            .filter_map(|r| r.as_str())
            .any(|r| glob_matches(r, path))
        {
            continue;
        }
        if patterns(entry.get("matches"), page) {
            return true;
        }
    }
    false
}

fn web_scheme(page: &str) -> bool {
    url::Url::parse(page)
        .map(|u| u.scheme() == "http" || u.scheme() == "https")
        .unwrap_or(false)
}

/// Whether any of these match patterns takes the page.
pub fn patterns(list: Option<&Value>, page: &str) -> bool {
    let list = list.and_then(|v| v.as_array()).cloned().unwrap_or_default();
    for string in list.iter().filter_map(|s| s.as_str()) {
        if string == "<all_urls>" && web_scheme(page) {
            return true;
        }
        if MatchPattern::parse(string).is_some_and(|p| p.matches_url(page)) {
            return true;
        }
    }
    false
}

/// May the extension put a script in this page at all: with `scripting`,
/// or by a content script its manifest names for the page.
pub fn may_script(page: &str, manifest: &Value, has_scripting: bool) -> bool {
    if has_scripting {
        return true;
    }
    let entries = manifest
        .get("content_scripts")
        .and_then(|v| v.as_array())
        .cloned()
        .unwrap_or_default();
    entries
        .iter()
        .any(|e| patterns(e.get("matches"), page) && !patterns(e.get("exclude_matches"), page))
}

/// Chrome's resource glob: `*` stands for anything, `/` included.
pub fn glob_matches(glob: &str, path: &str) -> bool {
    let trimmed = glob.strip_prefix('/').unwrap_or(glob);
    let pattern = format!(
        "^{}$",
        trimmed
            .split('*')
            .map(regex::escape)
            .collect::<Vec<_>>()
            .join(".*")
    );
    regex::Regex::new(&pattern).is_ok_and(|r| r.is_match(path))
}

/// The file a normalized path names inside the extension's folder,
/// still inside once links are resolved, and a file.
pub fn file(relative: &str, folder: &Path) -> Option<PathBuf> {
    let url = relative
        .split('/')
        .fold(folder.to_path_buf(), |p, part| p.join(part));
    let base = std::fs::canonicalize(folder).ok()?;
    let real = std::fs::canonicalize(url).ok()?;
    let inside = format!("{}/", base.to_string_lossy());
    if !real.to_string_lossy().starts_with(&inside) || !real.is_file() {
        return None;
    }
    Some(real)
}

/// The address as `location.origin + location.pathname +
/// location.search` reads it — what the evaluation's first line checks,
/// with nothing of the page's (no String method it could replace).
/// None for one that can't be put so; then nothing runs.
pub fn page_address(page: &str) -> Option<String> {
    let url = url::Url::parse(page).ok()?;
    let scheme = url.scheme();
    if scheme != "http" && scheme != "https" {
        return None;
    }
    let host = url.host_str()?.to_lowercase();
    if host.is_empty() {
        return None;
    }
    // The url crate drops a scheme's own port already, as location does.
    let port = url.port().map(|p| format!(":{p}")).unwrap_or_default();
    let path = if url.path().is_empty() {
        "/"
    } else {
        url.path()
    };
    let query = url
        .query()
        .filter(|q| !q.is_empty())
        .map(|q| format!("?{q}"))
        .unwrap_or_default();
    Some(format!("{scheme}://{host}{port}{path}{query}"))
}

/// The address without its fragment.
pub fn without_fragment(page: &str) -> String {
    match url::Url::parse(page) {
        Ok(mut url) => {
            url.set_fragment(None);
            url.to_string()
        }
        Err(_) => page.to_string(),
    }
}

pub const MOVED_MARKER: &str = "search: the page has moved on";

/// What is evaluated: the check, the element, then the file. A source
/// that starts in strict mode keeps it: its "use strict" goes first.
pub fn evaluation(source: &str, expected: &str, token: &str) -> String {
    let strict = regex::Regex::new(
        r#"^\s*(?:(?://[^\n]*\n|/\*[\s\S]*?\*/)\s*)*(?:"use strict"|'use strict')"#,
    )
    .is_ok_and(|r| r.is_match(source));
    let quoted = serde_json::to_string(expected).unwrap_or_else(|_| "\"\"".into());
    let name = format!("search-page-script-{token}");
    format!(
        "{}(() => {{
  if (location.origin + location.pathname + location.search !== {quoted}) throw \"{MOVED_MARKER}\";
  let element = null;
  const take = (event) => {{ element = event.target; }};
  document.addEventListener(\"{name}\", take, true);
  document.dispatchEvent(new Event(\"{name}-ask\"));
  document.removeEventListener(\"{name}\", take, true);
  const saved = Object.getOwnPropertyDescriptor(document, \"currentScript\");
  queueMicrotask(() => {{
    try {{ if (saved) Object.defineProperty(document, \"currentScript\", saved); else delete document.currentScript; }} catch (e) {{}}
  }});
  if (element instanceof HTMLScriptElement && element.isConnected) {{
    try {{ Object.defineProperty(document, \"currentScript\", {{ configurable: true, get: () => element }}); }} catch (e) {{}}
  }}
}})();
{source}
;void 0",
        if strict { "\"use strict\";" } else { "" }
    )
}

// MARK: - the handler

/// One per extension and tab, in the extension's content-script world
/// (attached beside ExtensionWorkerRecovery's).
pub fn attach(manager: &webkit6::UserContentManager, id: &str, view: &webkit6::WebView) {
    use webkit6::prelude::*;
    let world = controller::shared().world(id);
    manager.register_script_message_handler_with_reply(HANDLER_NAME, Some(&world));
    let id = id.to_string();
    let view = view.downgrade();
    manager.connect_script_message_with_reply_received(
        Some(HANDLER_NAME),
        move |_, value: &javascriptcore::Value, reply: &webkit6::ScriptMessageReply| {
            let text = value.to_json(0).map(|s| s.to_string()).unwrap_or_default();
            let body: Value = serde_json::from_str(&text).unwrap_or(Value::Null);
            let field = |k: &str| {
                body.get(k)
                    .and_then(|v| v.as_str())
                    .unwrap_or("")
                    .to_string()
            };
            let (path, token, page) = (field("path"), field("token"), field("page"));
            let answer = |ran: bool| {
                let json = serde_json::json!({ "ran": ran }).to_string();
                let context = javascriptcore::Context::new();
                reply.return_value(&javascriptcore::Value::from_json(&context, &json));
            };
            let Some(view) = view.upgrade() else {
                answer(false);
                return true;
            };
            match run(&path, &token, &page, &view, &id) {
                Ok(ran) => answer(ran),
                Err(why) => {
                    note_error(
                        &id,
                        &format!(
                            "page script {} not run — {why}",
                            path.chars().take(200).collect::<String>()
                        ),
                    );
                    answer(false);
                }
            }
            true
        },
    );
}

pub fn detach(manager: &webkit6::UserContentManager, id: &str) {
    let world = controller::shared().world(id);
    manager.unregister_script_message_handler(HANDLER_NAME, Some(&world));
}

fn note_error(id: &str, text: &str) {
    if let Some(context) = controller::shared().context(id) {
        context.note_error(text);
    }
}

// MARK: - running it

pub fn run(
    path: &str,
    token: &str,
    page: &str,
    web: &webkit6::WebView,
    id: &str,
) -> Result<bool, Refused> {
    use webkit6::prelude::*;
    let Some(context) = controller::shared().context(id) else {
        return refused("the extension isn't loaded");
    };
    let tab = crate::windows::all()
        .iter()
        .flat_map(|w| w.browser.tabs.borrow().clone())
        .find(|t| t.built().as_ref() == Some(web));
    let Some(tab) = tab else {
        return refused("not asked from a tab");
    };
    if tab.shy && !context.has_permission("privateData") {
        return refused("it isn't let into private tabs");
    }
    // The document the content script is in. A tab still loading (content
    // scripts run while it does) must be loading that same document, not
    // another address it is on its way to; and the check the evaluation
    // starts with holds it to that document as it runs, whatever has
    // happened since.
    if !web_scheme(page) {
        return refused("the frame isn't showing a web page");
    }
    let shown = web.uri().map(|u| u.to_string());
    if shown.as_deref().map(without_fragment) != Some(without_fragment(page)) {
        return refused(if web.is_loading() {
            "the tab is on its way to another page"
        } else {
            "the frame isn't the page the tab shows"
        });
    }
    if !regex::Regex::new("^[0-9a-f]{32}$").is_ok_and(|r| r.is_match(token)) {
        return refused("malformed request");
    }
    let key = format!("{id}:{token}");
    if RAN.with(|r| r.borrow().contains(&key)) {
        return Ok(true);
    }
    if !context.has_access(page) {
        return refused("the extension hasn't been granted this site");
    }
    let manifest = context.web_extension.manifest.clone();
    if !may_script(page, &manifest, context.has_permission("scripting")) {
        return refused("it has neither scripting nor a content script for this site");
    }
    let Some(relative) = normalized(path) else {
        return refused("not a plain path");
    };
    if !accessible(&relative, page, &manifest) {
        return refused("not among the manifest's web_accessible_resources for this site");
    }
    let Some(source) =
        file(&relative, &context.folder()).and_then(|f| std::fs::read_to_string(f).ok())
    else {
        return refused("no such file in the extension");
    };
    RAN.with(|r| {
        let mut r = r.borrow_mut();
        r.insert(key.clone());
        if r.len() > 1000 {
            r.clear();
        }
    });
    let Some(expected) = page_address(page) else {
        return refused("the page's address can't be checked");
    };
    let script = evaluation(&source, &expected, token);
    let address = format!("{}://{id}/{relative}", crate::extensions::SCHEME);
    // Without a user gesture: WebKitGTK's evaluate_javascript gives none,
    // so a page can't open windows or play sound as though you had clicked.
    // The check refused it: another document is there now. Anything else
    // the script threw is the script's own, as a loaded script that throws
    // still fires load.
    web.evaluate_javascript(
        &script,
        None,
        Some(&address),
        gtk::gio::Cancellable::NONE,
        move |result| {
            if let Err(error) = result {
                if error.message().contains(MOVED_MARKER) {
                    RAN.with(|r| r.borrow_mut().remove(&key));
                }
            }
        },
    );
    Ok(true)
}

#[cfg(test)]
mod tests {
    //! ExtensionPageScriptTests.swift: which path, for which page, and what runs.
    use super::*;
    use serde_json::json;

    const PAGE: &str = "https://www.youtube.com/watch?v=1";

    fn manifest() -> Value {
        json!({
            "web_accessible_resources": [
                {"resources": ["page.js", "scripts/*.js"], "matches": ["https://www.youtube.com/*"]},
                {"resources": ["other.js"], "matches": ["https://example.com/*"]},
            ],
            "content_scripts": [{"matches": ["https://www.youtube.com/*"], "exclude_matches": ["https://www.youtube.com/embed/*"], "js": ["c.js"]}],
        })
    }

    #[test]
    fn paths_are_decoded_and_plain() {
        assert_eq!(normalized("/page.js").as_deref(), Some("page.js"));
        assert_eq!(
            normalized("/%70age.js").as_deref(),
            Some("page.js"),
            "matched as decoded"
        );
        assert_eq!(normalized("/scripts/a.js").as_deref(), Some("scripts/a.js"));
        for bad in [
            "/../page.js",
            "/scripts/../page.js",
            "/./page.js",
            "/scripts//a.js",
            "/%2e%2e/page.js",
            "/a%00.js",
            "/a\\b.js",
            "/",
        ] {
            assert_eq!(normalized(bad), None, "{bad}");
        }
    }

    #[test]
    fn web_accessible_for_that_page() {
        let m = manifest();
        let ok = |path: &str| normalized(path).is_some_and(|p| accessible(&p, PAGE, &m));
        assert!(ok("/page.js"));
        assert!(ok("/%70age.js"));
        assert!(ok("/scripts/x.js"));
        assert!(!ok("/other.js"), "web-accessible to another site only");
        assert!(!ok("/hidden.js"));
        assert!(!ok("/scripts/../hidden.js"));
    }

    #[test]
    fn may_script_that_page() {
        let m = manifest();
        assert!(may_script(PAGE, &m, false), "a content script for the page");
        assert!(
            !may_script("https://www.youtube.com/embed/1", &m, false),
            "excluded"
        );
        assert!(!may_script("https://example.com/", &m, false));
        assert!(may_script("https://example.com/", &m, true));
    }

    /// One evaluation: the check on the document first, then the element,
    /// then the file; a strict file stays strict.
    #[test]
    fn evaluation_checks_first_and_keeps_strict() {
        let token = "a".repeat(32);
        let plain = evaluation("var x = 1;", "https://www.youtube.com/watch?v=1", &token);
        assert!(plain.starts_with("(() => {\n  if (location.origin + location.pathname + location.search !== \"https://www.youtube.com/watch?v=1\") throw \""), "{plain}");
        assert!(plain.contains("queueMicrotask"));
        assert!(plain.ends_with("var x = 1;\n;void 0"));
        let strict = evaluation("/* hi */\n'use strict'; var y;", "https://a.b/", &token);
        assert!(strict.starts_with("\"use strict\";(() => {"), "{strict}");
        let quoted = evaluation("", "https://a.b/?q=\"</script>\\", &token);
        assert!(
            quoted.contains(r#"!== "https://a.b/?q=\"</script>\\")"#),
            "{quoted}"
        );
    }

    /// The address the evaluation checks, as location reads it.
    #[test]
    fn page_address_as_location_reads_it() {
        assert_eq!(
            page_address("https://www.youtube.com/watch?v=1#t=3").as_deref(),
            Some("https://www.youtube.com/watch?v=1")
        );
        assert_eq!(
            page_address("HTTPS://WWW.Example.com").as_deref(),
            Some("https://www.example.com/")
        );
        assert_eq!(
            page_address("http://127.0.0.1:8080/a%20b?x=%41").as_deref(),
            Some("http://127.0.0.1:8080/a%20b?x=%41")
        );
        assert_eq!(
            page_address("https://a.example:443/p?").as_deref(),
            Some("https://a.example/p")
        );
        assert_eq!(page_address("file:///etc/hosts"), None);
    }
}
