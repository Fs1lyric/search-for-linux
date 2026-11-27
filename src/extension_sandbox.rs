//! Port of ExtensionSandbox.swift: the pages an extension's manifest lists under
//! "sandbox", served as Chrome serves them: apart from the extension's origin,
//! without its APIs or storage, and allowed to eval, Manifest V3's one way to
//! run code given as text. Zotero Connector runs its translators so (#1236).
//! The shim points the extension's frames on such a page here.
//!
//! WebKitGTK takes a scheme handler on the web context, not on each view's
//! configuration, so `attach` records the extension's sandbox and one handler
//! for the scheme serves whichever extension the address names.

use serde_json::Value;
use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;

pub const SCHEME: &str = "chrome-extension-sandbox";
/// Chrome's for sandbox pages, as WebKit reads it: an opaque origin, and
/// no script-src, the directive WebKit's extension modes strip
/// 'unsafe-eval' and 'unsafe-inline' from, so eval and inline script are
/// left to the page's own policy. No fetching: the extension's view lets
/// its pages read the sites it was granted, cookies and all, and code a
/// sandbox page is given must not do that itself. (A frame it navigates
/// elsewhere has the reach of any site the extension frames.)
pub const POLICY: &str = "sandbox allow-scripts allow-forms allow-popups allow-modals; script-src-elem 'self' 'unsafe-inline'; script-src-attr 'unsafe-inline'; connect-src 'none'; child-src 'self'";

#[derive(Debug, Clone)]
pub struct ExtensionSandbox {
    pub id: String,
    pub folder: PathBuf,
    pub pages: HashSet<String>,
}

thread_local! {
    static SANDBOXES: RefCell<HashMap<String, ExtensionSandbox>> = RefCell::new(HashMap::new());
    static REGISTERED: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// What `serve` answers: headers and body.
pub struct Served {
    pub headers: Vec<(String, String)>,
    pub body: Vec<u8>,
}

impl Served {
    pub fn header(&self, name: &str) -> Option<&str> {
        self.headers
            .iter()
            .find(|(n, _)| n.eq_ignore_ascii_case(name))
            .map(|(_, v)| v.as_str())
    }
}

/// Put on each view Search makes for the extension's pages (a tab, a
/// popup, the side panel, an offscreen document).
pub fn attach(id: &str, manifest: &Value) {
    let Some(pages) = sandbox_pages(manifest) else {
        return;
    };
    if pages.is_empty() {
        return;
    }
    let sandbox = ExtensionSandbox {
        id: id.to_string(),
        folder: crate::extensions::folder_for(id),
        pages,
    };
    SANDBOXES.with(|s| s.borrow_mut().insert(id.to_string(), sandbox));
    register();
}

/// Forgotten when the extension is unloaded.
pub fn detach(id: &str) {
    SANDBOXES.with(|s| s.borrow_mut().remove(id));
}

fn register() {
    if REGISTERED.with(|r| r.replace(true)) {
        return;
    }
    let Some(ctx) = webkit6::WebContext::default() else {
        return;
    };
    use webkit6::prelude::*;
    ctx.register_uri_scheme(SCHEME, |request| {
        let url = request.uri().and_then(|u| url::Url::parse(&u).ok());
        let document = request
            .web_view()
            .and_then(|v| v.uri())
            .and_then(|u| url::Url::parse(&u).ok());
        let served = url.as_ref().and_then(|url| {
            let id = url.host_str()?.to_string();
            SANDBOXES.with(|s| {
                s.borrow()
                    .get(&id)
                    .and_then(|sb| sb.serve(url, document.as_ref()))
            })
        });
        let Some(served) = served else {
            let error = gtk::glib::Error::new(gtk::gio::IOErrorEnum::NotFound, "fileDoesNotExist");
            request.finish_error(&mut error.clone());
            return;
        };
        let bytes = gtk::glib::Bytes::from_owned(served.body);
        let stream = gtk::gio::MemoryInputStream::from_bytes(&bytes);
        let response = webkit6::URISchemeResponse::new(&stream, bytes.len() as i64);
        response.set_status(200, None);
        if let Some(t) = served.headers.iter().find(|(n, _)| n == "Content-Type") {
            response.set_content_type(&t.1);
        }
        let headers = soup::MessageHeaders::new(soup::MessageHeadersType::Response);
        for (name, value) in &served.headers {
            headers.append(name, value);
        }
        response.set_http_headers(headers);
        request.finish_with_response(&response);
    });
}

/// A Manifest V3 extension whose pages' policy has nothing the two modes
/// read differently: every directive they restrict allows only the
/// package and WebAssembly, as Chrome requires; one policy, not several
/// split by commas. WebKit's default policy qualifies.
pub fn may_leave_eval_to_frames(manifest: &Value) -> bool {
    if manifest.get("manifest_version").and_then(Value::as_i64) != Some(3) {
        return false;
    }
    let Some(given) = manifest.get("content_security_policy") else {
        return true;
    };
    // One string, as Manifest V2 wrote it, is one WebKit may read either way.
    let Some(policies) = given.as_object() else {
        return false;
    };
    let Some(pages_policy) = policies.get("extension_pages") else {
        return true;
    };
    let Some(text) = pages_policy.as_str() else {
        return false;
    };
    if text.contains(',') {
        return false;
    }
    let scripts = [
        "script-src",
        "script-src-elem",
        "script-src-attr",
        "worker-src",
        "object-src",
        "default-src",
    ];
    let allowed = ["'self'", "'wasm-unsafe-eval'", "'none'"];
    text.split(';').all(|directive| {
        let words: Vec<String> = directive
            .split_whitespace()
            .map(str::to_lowercase)
            .collect();
        let Some(name) = words.first() else {
            return true;
        };
        if !scripts.contains(&name.as_str()) {
            return true;
        }
        words[1..].iter().all(|w| allowed.contains(&w.as_str()))
    })
}

/// The manifest's sandbox pages, as paths inside the package.
pub fn sandbox_pages(manifest: &Value) -> Option<HashSet<String>> {
    let pages = manifest.get("sandbox")?.get("pages")?.as_array()?;
    Some(
        pages
            .iter()
            .filter_map(Value::as_str)
            .map(|p| p.trim_matches('/').to_string())
            .filter(|p| !p.is_empty())
            .collect(),
    )
}

/// A MIME type for a file in a package, from its extension.
pub fn mime_type(path: &std::path::Path) -> String {
    let ext = path
        .extension()
        .map(|e| e.to_string_lossy().to_lowercase())
        .unwrap_or_default();
    match ext.as_str() {
        "html" | "htm" => "text/html".into(),
        "css" => "text/css".into(),
        "json" => "application/json".into(),
        "png" => "image/png".into(),
        "svg" => "image/svg+xml".into(),
        "wasm" => "application/wasm".into(),
        _ => {
            let (guess, _) = gtk::gio::content_type_guess(Some(path), None);
            gtk::gio::content_type_get_mime_type(&guess)
                .map(|m| m.to_string())
                .unwrap_or_else(|| "application/octet-stream".into())
        }
    }
}

impl ExtensionSandbox {
    /// One of the extension's files, asked for by one of its own pages; an
    /// HTML page only if the manifest lists it. Only the top document is
    /// known, so a website one of its pages frames can load the package's
    /// files from here (not read them: no CORS); never another extension's.
    pub fn serve(&self, url: &url::Url, document: Option<&url::Url>) -> Option<Served> {
        let document = document?;
        if url.scheme() != SCHEME
            || url.host_str() != Some(self.id.as_str())
            || document.scheme() != crate::extensions::SCHEME
            || document.host_str() != Some(self.id.as_str())
        {
            return None;
        }
        let path = percent_encoding::percent_decode_str(url.path())
            .decode_utf8()
            .ok()?;
        let file = crate::extension_shims::inside(&path, &self.folder)?;
        let mut body = std::fs::read(&file).ok()?;
        let ext = file
            .extension()
            .map(|e| e.to_string_lossy().to_lowercase())
            .unwrap_or_default();
        let script = ext == "js" || ext == "mjs";
        let kind = if script {
            "text/javascript; charset=utf-8".to_string()
        } else {
            mime_type(&file)
        };
        if kind == "text/html" {
            let base = self.folder.to_string_lossy().trim_end_matches('/').len() + 1;
            let inner = file.to_string_lossy()[base..].to_string();
            if !self.pages.contains(&inner) {
                return None;
            }
            // A sandbox page has no extension APIs for Search's shim to fill in.
            if let Ok(html) = String::from_utf8(body.clone()) {
                let tag = format!(
                    "<script src=\"/{}\"></script>",
                    crate::extension_shims::FILE
                );
                body = html.replace(&tag, "").into_bytes();
            }
        }
        Some(Served {
            headers: vec![
                ("Content-Type".into(), kind),
                ("Content-Security-Policy".into(), POLICY.into()),
                ("X-Content-Type-Options".into(), "nosniff".into()),
            ],
            body,
        })
    }
}

#[cfg(test)]
mod tests {
    //! ExtensionSandboxTests.swift: what ExtensionSandbox serves, to whom, and
    //! which extensions may have eval left to each frame's policy.
    use super::*;
    use serde_json::json;

    struct World {
        root: PathBuf,
        sandbox: ExtensionSandbox,
    }
    impl Drop for World {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.root);
        }
    }
    fn world() -> World {
        let root = std::env::temp_dir().join(format!("sandbox-tests-{}", crate::ids::uuid()));
        let folder = root.join("abc");
        std::fs::create_dir_all(folder.join("lib")).unwrap();
        std::fs::write(
            folder.join("sb.html"),
            r#"<script src="/search-shim.js"></script><title>sb</title>"#,
        )
        .unwrap();
        std::fs::write(folder.join("page.html"), "<title>page</title>").unwrap();
        std::fs::write(folder.join("lib/run.js"), "eval('1')").unwrap();
        std::fs::write(root.join("outside.txt"), "secret").unwrap();
        std::os::unix::fs::symlink(root.join("outside.txt"), folder.join("link.txt")).unwrap();
        let sandbox = ExtensionSandbox {
            id: "abc".into(),
            folder,
            pages: ["sb.html".to_string()].into_iter().collect(),
        };
        World { root, sandbox }
    }
    fn page() -> Option<url::Url> {
        url::Url::parse("chrome-extension://abc/page.html").ok()
    }
    fn served(w: &World, address: &str, document: Option<url::Url>) -> Option<Served> {
        url::Url::parse(address)
            .ok()
            .and_then(|u| w.sandbox.serve(&u, document.as_ref()))
    }

    #[test]
    fn its_sandbox_page_and_files_are_served_with_chromes_policy() {
        let w = world();
        let html = served(&w, "chrome-extension-sandbox://abc/sb.html?role=x", page()).unwrap();
        assert_eq!(html.header("Content-Security-Policy"), Some(POLICY));
        assert_eq!(
            html.header("Content-Type"),
            Some("text/html"),
            "its own <meta charset> decides"
        );
        assert_eq!(
            String::from_utf8(html.body.clone()).unwrap(),
            "<title>sb</title>",
            "without Search's shim"
        );
        let script = served(&w, "chrome-extension-sandbox://abc/lib/run.js", page()).unwrap();
        assert_eq!(
            script.header("Content-Type"),
            Some("text/javascript; charset=utf-8")
        );
        assert_eq!(script.header("Content-Security-Policy"), Some(POLICY));
    }

    #[test]
    fn nothing_else_is_served() {
        let w = world();
        let u = |s: &str| url::Url::parse(s).ok();
        assert!(
            served(&w, "chrome-extension-sandbox://abc/page.html", page()).is_none(),
            "a page the manifest doesn't list"
        );
        assert!(
            served(
                &w,
                "chrome-extension-sandbox://abc/sb.html",
                u("chrome-extension://other/page.html")
            )
            .is_none(),
            "another extension's page"
        );
        assert!(
            served(
                &w,
                "chrome-extension-sandbox://abc/sb.html",
                u("https://example.com/")
            )
            .is_none(),
            "a website"
        );
        assert!(served(&w, "chrome-extension-sandbox://abc/sb.html", None).is_none());
        assert!(
            served(
                &w,
                "chrome-extension-sandbox://other/sb.html",
                u("chrome-extension://other/page.html")
            )
            .is_none(),
            "another extension's files"
        );
        assert!(served(&w, "chrome-extension://abc/sb.html", page()).is_none());
        for way in [
            "/../outside.txt",
            "/%2e%2e/outside.txt",
            "/lib/../../outside.txt",
            "/link.txt",
            "/missing.js",
        ] {
            assert!(
                served(&w, &format!("chrome-extension-sandbox://abc{way}"), page()).is_none(),
                "{way}"
            );
        }
    }

    #[test]
    fn sandbox_pages_are_read_as_paths_in_the_package() {
        let want: HashSet<String> = ["sb.html", "a/b.html"]
            .iter()
            .map(|s| s.to_string())
            .collect();
        assert_eq!(
            sandbox_pages(&json!({"sandbox": {"pages": ["/sb.html", "a/b.html", ""]}})),
            Some(want)
        );
        assert_eq!(sandbox_pages(&json!({"name": "x"})), None);
        assert_eq!(
            sandbox_pages(&json!({"sandbox": {"pages": "sb.html"}})),
            None,
            "a list, as Chrome takes it"
        );
    }

    #[test]
    fn eval_is_left_to_frames_only_where_the_extensions_own_pages_stay_strict() {
        let may = |csp: Option<Value>, version: i64| {
            let mut m = json!({"manifest_version": version});
            if let Some(csp) = csp {
                m["content_security_policy"] = csp;
            }
            may_leave_eval_to_frames(&m)
        };
        assert!(may(None, 3), "WebKit's own policy");
        assert!(may(
            Some(json!({"sandbox": "sandbox allow-scripts; script-src 'self' 'unsafe-eval'"})),
            3
        ));
        assert!(
            may(
                Some(json!({"extension_pages": "script-src 'self'; object-src 'self'"})),
                3
            ),
            "Zotero Connector's"
        );
        assert!(may(
            Some(
                json!({"extension_pages": "script-src 'self' 'wasm-unsafe-eval'; img-src https:"})
            ),
            3
        ));
        for loose in [
            "script-src 'self' 'unsafe-eval'",
            "script-src 'self' 'unsafe-inline'",
            "script-src 'self' https://cdn.example.com",
            "script-src 'self'; script-src-elem 'self' https://cdn.example.com",
            "script-src 'self'; script-src-attr 'unsafe-inline'",
            "script-src 'self'; worker-src https:",
            "script-src 'self'; object-src *",
            "img-src *, script-src 'self' 'unsafe-eval'",
            "default-src *",
        ] {
            assert!(!may(Some(json!({"extension_pages": loose})), 3), "{loose}");
        }
        assert!(
            !may(Some(json!("script-src 'self'")), 3),
            "one string, as Manifest V2 writes it"
        );
        assert!(!may(None, 2), "Manifest V2 has a mode of its own");
    }
}
