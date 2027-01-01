//! WKWebExtensionController: the loaded extensions, chrome-extension:// served
//! from their packages, their content scripts put on every tab, and the calls
//! their pages, workers and content scripts make.

use super::context::{Context, Page, Tab, Window};
use super::manifest::{ContentScript, WebExtension};
use super::match_pattern::MatchPattern;
use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;
use webkit6::javascriptcore;

/// The engine's own script, which stands in for the `chrome` object WebKit
/// puts in an extension's pages, worker and content scripts. Served from the
/// extension's own origin so its pages' Content Security Policy allows it.
pub const RUNTIME_FILE: &str = "search-runtime.js";
/// The page the engine generates for background content, as WebKit does for
/// a service worker (Chrome calls its own `_generated_background_page.html`).
pub const BACKGROUND_PAGE: &str = "_generated_background_page.html";
/// The handler an extension's own code reaches the engine through. Registered
/// in the extension's world on a content script's tab, and in the page world
/// on the extension's own pages.
pub const CHANNEL: &str = "searchExtension";
/// Where messages from the engine arrive in a page: a function the runtime
/// script puts there.
pub const DELIVERY: &str = "__searchExtensionDeliver";

/// The engine's script, kept beside the app.
pub fn runtime_script() -> &'static str {
    include_str!("../../../assets/extension-runtime/runtime.js")
}

pub struct Controller {
    /// The loaded extensions, by id.
    pub contexts: RefCell<HashMap<String, Rc<Context>>>,
    /// Each extension's own world, so its content scripts don't share the
    /// page's globals (WebKit makes one per extension).
    pub worlds: RefCell<HashMap<String, String>>,
    /// The content managers the engine has put its handler and scripts on,
    /// each with what the engine itself put there: only those come off when
    /// the set changes, so Search's own page scripts stay.
    managers: RefCell<Vec<Attached>>,
    /// What answers the browser's side of a call (Extensions.swift sets it).
    pub answer: RefCell<Option<Rc<dyn Fn(&str, &str, serde_json::Value, Caller, Reply)>>>,
    /// A tab's page, by Search's id (Extensions.swift sets it): for a call
    /// from an extension's page shown in a tab.
    pub tab_view: RefCell<Option<Rc<dyn Fn(&str) -> Option<webkit6::WebView>>>>,
    /// Each extension's secret for the run, which only its content scripts'
    /// runtime carries: a site in the same tab can reach the handler, but
    /// can't speak for an extension without it.
    secrets: RefCell<HashMap<String, String>>,
    /// The browser's windows, in the order extensions see them.
    pub windows: RefCell<Vec<Rc<dyn Window>>>,
}

/// Whose content manager a call came through.
#[derive(Clone, Debug, PartialEq)]
pub enum Owner {
    /// A tab, by Search's id: the call is from one of its content scripts.
    Tab(String),
    /// One of an extension's own pages.
    Page(webkit6::WebView),
    None,
}

/// Who made a call: the tab or page, and the frame inside it.
#[derive(Clone, Debug)]
pub struct Caller {
    pub owner: Owner,
    /// The frame's own token (runtime.js), so a message skips its sender.
    pub frame: String,
    pub url: String,
    pub top: bool,
}

/// One content manager, as the engine has dressed it.
struct Attached {
    manager: webkit6::UserContentManager,
    owner: Owner,
    /// An extension's own page (background, popup, options): its page world
    /// gets the handler. Never a tab's, or any site could call the APIs.
    page_world: bool,
    scripts: Vec<webkit6::UserScript>,
    sheets: Vec<webkit6::UserStyleSheet>,
    /// The worlds the handler is registered in already (WebKit refuses a
    /// second registration of one name in one world).
    worlds: std::collections::HashSet<String>,
}

/// Where an API call's answer goes: a page's reply, or a dropped one.
pub enum Reply {
    Script(webkit6::ScriptMessageReply, javascriptcore::Context),
    /// A call made from Rust (a test, or the browser's own side).
    Watcher(Box<dyn FnOnce(Result<serde_json::Value, String>)>),
}

impl Reply {
    pub fn value(self, value: serde_json::Value) {
        match self {
            Reply::Script(reply, context) => {
                let result = javascriptcore::Value::from_json(&context, &value.to_string());
                reply.return_value(&result);
            }
            Reply::Watcher(f) => f(Ok(value)),
        }
    }

    pub fn error(self, message: &str) {
        match self {
            Reply::Script(reply, _) => reply.return_error_message(message),
            Reply::Watcher(f) => f(Err(message.to_string())),
        }
    }
}

thread_local! {
    static SHARED: RefCell<Option<Rc<Controller>>> = const { RefCell::new(None) };
}

/// The one controller, made on first use (Extensions.shared's).
pub fn shared() -> Rc<Controller> {
    SHARED.with(|s| {
        if let Some(c) = s.borrow().as_ref() {
            return c.clone();
        }
        let made = Rc::new(Controller {
            contexts: RefCell::new(HashMap::new()),
            worlds: RefCell::new(HashMap::new()),
            managers: RefCell::new(Vec::new()),
            answer: RefCell::new(None),
            tab_view: RefCell::new(None),
            secrets: RefCell::new(HashMap::new()),
            windows: RefCell::new(Vec::new()),
        });
        *s.borrow_mut() = Some(made.clone());
        made.register_scheme();
        made
    })
}

impl Controller {
    /// An extension loaded: its context is kept, its content scripts go on
    /// every tab, and its background content starts.
    pub fn load(&self, context: Rc<Context>) -> Result<(), String> {
        let id = context.unique_identifier.clone();
        if self.contexts.borrow().contains_key(&id) {
            return Err("That extension is already loaded.".into());
        }
        self.worlds
            .borrow_mut()
            .insert(id.clone(), format!("search-extension-{id}"));
        context.is_loaded.set(true);
        self.contexts
            .borrow_mut()
            .insert(id.clone(), context.clone());
        super::storage::forget_session(&id);
        crate::extension_sandbox::attach(&id, &context.web_extension.manifest);
        self.put_scripts_on_all();
        Ok(())
    }

    pub fn unload(&self, id: &str) -> bool {
        let Some(context) = self.contexts.borrow_mut().remove(id) else {
            return false;
        };
        context.is_loaded.set(false);
        // A copy: ending a page's process may tell its handler at once,
        // and that handler takes the page off this list.
        let pages = context.pages.borrow().clone();
        for page in pages.iter() {
            use webkit6::prelude::*;
            context.forget_page(&page.view);
            page.view.terminate_web_process();
            if let Some(parent) = page.view.parent() {
                if let Ok(box_) = parent.downcast::<gtk::Box>() {
                    box_.remove(&page.view);
                }
            }
        }
        self.worlds.borrow_mut().remove(id);
        crate::extension_sandbox::detach(id);
        super::storage::forget_session(id);
        self.put_scripts_on_all();
        true
    }

    /// The extension's secret for this run, made the first time it is asked.
    pub fn secret(&self, id: &str) -> String {
        self.secrets
            .borrow_mut()
            .entry(id.to_string())
            .or_insert_with(|| format!("{}{}", crate::ids::uuid(), crate::ids::uuid()))
            .clone()
    }

    pub fn context(&self, id: &str) -> Option<Rc<Context>> {
        self.contexts.borrow().get(id).cloned()
    }

    pub fn context_for(&self, url: &str) -> Option<Rc<Context>> {
        let host = url::Url::parse(url).ok()?.host_str()?.to_string();
        self.context(&host)
    }

    pub fn loaded(&self) -> Vec<Rc<Context>> {
        let mut out: Vec<Rc<Context>> = self.contexts.borrow().values().cloned().collect();
        out.sort_by(|a, b| a.unique_identifier.cmp(&b.unique_identifier));
        out
    }

    pub fn world(&self, id: &str) -> String {
        self.worlds
            .borrow()
            .get(id)
            .cloned()
            .unwrap_or_else(|| format!("search-extension-{id}"))
    }

    // MARK: - the pages, served

    fn register_scheme(&self) {
        // Search's own context, not WebContext::default(): every page is
        // made in it (see web::context), so a scheme registered on the
        // default one is never asked.
        let ctx = crate::web::context();
        use webkit6::prelude::*;
        for scheme in [crate::extensions::SCHEME, crate::extensions::FORMER_SCHEME] {
            ctx.register_uri_scheme(scheme, |request| {
                let Some(uri) = request.uri() else { return };
                match shared().serve(&crate::extensions::current(&uri)) {
                    Some((body, kind)) => {
                        let bytes = gtk::glib::Bytes::from_owned(body);
                        let stream = gtk::gio::MemoryInputStream::from_bytes(&bytes);
                        let response = webkit6::URISchemeResponse::new(&stream, bytes.len() as i64);
                        response.set_status(200, None);
                        response.set_content_type(&kind);
                        let headers = soup::MessageHeaders::new(soup::MessageHeadersType::Response);
                        headers.append("Content-Type", &kind);
                        headers.append("Access-Control-Allow-Origin", "*");
                        headers.append("X-Content-Type-Options", "nosniff");
                        response.set_http_headers(headers);
                        request.finish_with_response(&response);
                    }
                    None => {
                        let mut error = gtk::glib::Error::new(
                            gtk::gio::IOErrorEnum::NotFound,
                            "No such file in the extension",
                        );
                        request.finish_error(&mut error);
                    }
                }
            });
            if let Some(sec) = ctx.security_manager() {
                sec.register_uri_scheme_as_secure(scheme);
                sec.register_uri_scheme_as_cors_enabled(scheme);
            }
        }
    }

    /// One file of an extension's package, by its address — or the engine's
    /// own two: the runtime script and the generated background page.
    pub fn serve(&self, uri: &str) -> Option<(Vec<u8>, String)> {
        let url = url::Url::parse(uri).ok()?;
        let id = url.host_str()?;
        let context = self.context(id)?;
        let path = percent_encoding::percent_decode_str(url.path())
            .decode_utf8()
            .ok()?;
        let name = path.trim_start_matches('/');
        if name == RUNTIME_FILE {
            let script = runtime_for(&context, false);
            return Some((script.into_bytes(), "text/javascript; charset=utf-8".into()));
        }
        if name == BACKGROUND_PAGE {
            return Some((context.background_html()?.into_bytes(), "text/html".into()));
        }
        if name == crate::extension_shims::FILE || name == crate::extension_shims::CONTENT_FILE {
            let script = crate::extension_shims::script_for(
                &context.web_extension.folder,
                name == crate::extension_shims::CONTENT_FILE,
            );
            return Some((script.into_bytes(), "text/javascript; charset=utf-8".into()));
        }
        let file = crate::extension_shims::inside(name, &context.web_extension.folder)?;
        let body = std::fs::read(&file).ok()?;
        let ext = file
            .extension()
            .map(|e| e.to_string_lossy().to_lowercase())
            .unwrap_or_default();
        let kind = if ext == "js" || ext == "mjs" {
            "text/javascript; charset=utf-8".to_string()
        } else {
            crate::extension_sandbox::mime_type(&file)
        };
        // An extension's page carries the engine's runtime and upstream's shim
        // before anything of its own, as WebKit's injected APIs would be there.
        if kind == "text/html" {
            if let Ok(html) = String::from_utf8(body.clone()) {
                return Some((with_runtime(&html).into_bytes(), kind));
            }
        }
        Some((body, kind))
    }

    // MARK: - content scripts

    /// Every loaded extension's content scripts, put on this tab's manager,
    /// with the handler its scripts reach the engine through (in each
    /// extension's own world only).
    pub fn attach(&self, manager: &webkit6::UserContentManager, tab: &str) {
        self.attach_as(manager, Owner::Tab(tab.to_string()));
    }

    /// An extension's own page: the same, and the handler in the page world.
    pub fn attach_page(&self, manager: &webkit6::UserContentManager, view: &webkit6::WebView) {
        self.attach_as(manager, Owner::Page(view.clone()));
    }

    fn attach_as(&self, manager: &webkit6::UserContentManager, owner: Owner) {
        let page_world = matches!(owner, Owner::Page(_));
        use webkit6::prelude::*;
        if self.managers.borrow().iter().any(|m| m.manager == *manager) {
            return;
        }
        self.managers.borrow_mut().push(Attached {
            manager: manager.clone(),
            owner,
            page_world,
            scripts: Vec::new(),
            sheets: Vec::new(),
            worlds: Default::default(),
        });
        manager.connect_script_message_with_reply_received(
            Some(CHANNEL),
            |manager, value: &javascriptcore::Value, reply: &webkit6::ScriptMessageReply| {
                let Some(context) = value.context() else {
                    reply.return_error_message("The extension message has no JavaScript context");
                    return true;
                };
                let text = value.to_json(0).map(|s| s.to_string()).unwrap_or_default();
                let me = shared();
                let owner = me.owner_of(manager);
                if matches!(owner, Owner::None) {
                    reply.return_error_message("That extension page has closed");
                    return true;
                }
                // WebKit serializes the reply in the context it used for the message.
                me.called(&text, owner, Reply::Script(reply.clone(), context));
                true
            },
        );
        // The page world too: an extension's own page may be shown in a
        // tab. A call from there must come from that page (see `called`).
        manager.register_script_message_handler_with_reply(CHANNEL, None);
        let at = self.managers.borrow().len() - 1;
        self.put_scripts(at);
    }

    /// Release a dedicated page's bridge. An extension page shown in an
    /// ordinary tab still uses that tab's manager on its next navigation.
    pub fn detach_page(&self, view: &webkit6::WebView) {
        use webkit6::prelude::*;
        let index = self.managers.borrow().iter().position(|entry| {
            matches!(&entry.owner, Owner::Page(owner) if owner == view)
        });
        if let Some(index) = index {
            let attached = self.managers.borrow_mut().remove(index);
            attached.manager.unregister_script_message_handler(CHANNEL, None);
        }
    }

    fn owner_of(&self, manager: &webkit6::UserContentManager) -> Owner {
        self.managers
            .borrow()
            .iter()
            .find(|m| m.manager == *manager)
            .map(|m| m.owner.clone())
            .unwrap_or(Owner::None)
    }

    /// The content manager of a tab, if the engine is on it.
    pub fn tab_attached(&self, tab: &str) -> bool {
        self.managers
            .borrow()
            .iter()
            .any(|m| m.owner == Owner::Tab(tab.to_string()))
    }

    fn put_scripts_on_all(&self) {
        // A manager only the engine still holds belongs to a tab gone.
        {
            use gtk::glib::prelude::ObjectExt;
            self.managers
                .borrow_mut()
                .retain(|m| m.manager.ref_count() > 1);
        }
        // The count taken first: a borrow in the loop's head lasts the loop.
        let count = self.managers.borrow().len();
        for at in 0..count {
            self.put_scripts(at);
        }
    }

    /// The scripts as they stand now: the engine's old ones off first, as
    /// WebKit replaces an extension's whole set when it loads or unloads.
    /// An extension page's own manager carries none: its page has the APIs
    /// already, and a content script matching chrome-extension:// is none.
    fn put_scripts(&self, at: usize) {
        use webkit6::prelude::*;
        let mut managers = self.managers.borrow_mut();
        let Some(attached) = managers.get_mut(at) else {
            return;
        };
        let manager = attached.manager.clone();
        for script in attached.scripts.drain(..) {
            manager.remove_script(&script);
        }
        for sheet in attached.sheets.drain(..) {
            manager.remove_style_sheet(&sheet);
        }
        if attached.page_world {
            return;
        }
        for context in self.loaded() {
            let world = self.world(&context.unique_identifier);
            if attached.worlds.insert(world.clone()) {
                manager.register_script_message_handler_with_reply(CHANNEL, Some(&world));
            }
            let mut scripts = context.web_extension.content_scripts();
            scripts.extend(context.registered_scripts.borrow().iter().cloned());
            for script in scripts {
                for user in self.user_scripts(&context, &script, &world) {
                    manager.add_script(&user);
                    attached.scripts.push(user);
                }
                for sheet in self.style_sheets(&context, &script) {
                    manager.add_style_sheet(&sheet);
                    attached.sheets.push(sheet);
                }
            }
        }
    }

    /// Content scripts registered or taken off at runtime
    /// (scripting.registerContentScripts): every tab's set again.
    pub fn scripts_changed(&self) {
        self.put_scripts_on_all();
    }

    /// Where a script goes: its matches, as far as "Runs on" lets the
    /// extension reach (ExtensionSiteAccess), and never its exclusions.
    fn allow_list(&self, context: &Context, script: &ContentScript) -> (Vec<String>, Vec<String>) {
        let patterns = |list: &[String]| -> Vec<String> {
            list.iter()
                .filter_map(|p| MatchPattern::parse(p))
                .flat_map(|m| m.webkit_patterns())
                .collect()
        };
        (
            patterns(&context.narrowed(&script.matches)),
            patterns(&script.exclude_matches),
        )
    }

    fn user_scripts(
        &self,
        context: &Context,
        script: &ContentScript,
        world: &str,
    ) -> Vec<webkit6::UserScript> {
        let (allow, block) = self.allow_list(context, script);
        if allow.is_empty() || script.js.is_empty() {
            return Vec::new();
        }
        let allow: Vec<&str> = allow.iter().map(String::as_str).collect();
        let block: Vec<&str> = block.iter().map(String::as_str).collect();
        let frames = if script.all_frames {
            webkit6::UserContentInjectedFrames::AllFrames
        } else {
            webkit6::UserContentInjectedFrames::TopFrame
        };
        let when = if script.run_at == "document_start" {
            webkit6::UserScriptInjectionTime::Start
        } else {
            webkit6::UserScriptInjectionTime::End
        };
        let mut out = Vec::new();
        // The runtime first, so the script finds `chrome` where WebKit's
        // own content scripts would. A MAIN-world script gets the page's
        // own world and no APIs, as Chrome gives it none.
        let isolated = script.world != "MAIN";
        let mut source = String::new();
        if isolated {
            source.push_str(&runtime_for(context, true));
            source.push('\n');
            source.push_str(&crate::extension_shims::script_for(
                &context.web_extension.folder,
                true,
            ));
            source.push('\n');
        }
        for name in &script.js {
            let Some(file) = crate::extension_shims::inside(name, &context.web_extension.folder)
            else {
                continue;
            };
            let Ok(text) = std::fs::read_to_string(&file) else {
                continue;
            };
            source.push_str(&text);
            source.push_str("\n;\n");
        }
        let script = if isolated {
            webkit6::UserScript::for_world(&source, frames, when, world, &allow, &block)
        } else {
            webkit6::UserScript::new(&source, frames, when, &allow, &block)
        };
        out.push(script);
        out
    }

    fn style_sheets(
        &self,
        context: &Context,
        script: &ContentScript,
    ) -> Vec<webkit6::UserStyleSheet> {
        let (allow, block) = self.allow_list(context, script);
        if allow.is_empty() {
            return Vec::new();
        }
        let allow: Vec<&str> = allow.iter().map(String::as_str).collect();
        let block: Vec<&str> = block.iter().map(String::as_str).collect();
        let frames = if script.all_frames {
            webkit6::UserContentInjectedFrames::AllFrames
        } else {
            webkit6::UserContentInjectedFrames::TopFrame
        };
        script
            .css
            .iter()
            .filter_map(|name| {
                let file = crate::extension_shims::inside(name, &context.web_extension.folder)?;
                let text = std::fs::read_to_string(file).ok()?;
                Some(webkit6::UserStyleSheet::new(
                    &text,
                    frames,
                    webkit6::UserStyleLevel::Author,
                    &allow,
                    &block,
                ))
            })
            .collect()
    }

    // MARK: - calls

    /// A call from an extension's page, worker or content script:
    /// `{"id": "…", "api": "tabs.query", "args": […]}`.
    pub fn called(&self, text: &str, owner: Owner, reply: Reply) {
        let Ok(body) = serde_json::from_str::<serde_json::Value>(text) else {
            reply.error("That isn't a Search extension message");
            return;
        };
        let (Some(id), Some(api)) = (
            body.get("id").and_then(|v| v.as_str()),
            body.get("api").and_then(|v| v.as_str()),
        ) else {
            reply.error("That isn't a Search extension message");
            return;
        };
        let args = body
            .get("args")
            .cloned()
            .unwrap_or(serde_json::Value::Array(Vec::new()));
        let Some(context) = self.context(id) else {
            reply.error("That extension isn't loaded");
            return;
        };
        // A page of one extension speaks only for that extension.
        let mut owner = owner;
        if let Owner::Page(view) = &owner {
            use webkit6::prelude::*;
            if !view.uri().is_some_and(|u| context.owns(&current_url(&u))) {
                reply.error("That page isn't this extension's");
                return;
            }
        }
        // From a tab: its content script (which knows the secret), or the
        // extension's own page shown in the tab. Anything else is the site.
        if let Owner::Tab(tab) = &owner {
            let secret = body.get("secret").and_then(|v| v.as_str());
            if secret.is_none() || secret != Some(self.secret(id).as_str()) {
                use webkit6::prelude::*;
                let resolve = self.tab_view.borrow().clone();
                let view = resolve.and_then(|r| r(tab));
                match view {
                    Some(view) if view.uri().is_some_and(|u| context.owns(&current_url(&u))) => {
                        if !context.pages.borrow().iter().any(|p| p.view == view) {
                            let path = view
                                .uri()
                                .and_then(|u| url::Url::parse(&u).ok())
                                .map(|u| u.path().trim_start_matches('/').to_string())
                                .unwrap_or_default();
                            context.add_page(&view, "tab", &path);
                        }
                        owner = Owner::Page(view);
                    }
                    _ => {
                        reply.error("That page isn't this extension's");
                        return;
                    }
                }
            }
        }
        let caller = Caller {
            owner,
            frame: body
                .get("frame")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .to_string(),
            url: body
                .get("url")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .to_string(),
            top: body.get("top").and_then(|v| v.as_bool()).unwrap_or(true),
        };
        let answer = self.answer.borrow().clone();
        match answer {
            Some(answer) => answer(id, api, args, caller, reply),
            None => reply.error(&format!("{api} isn't something Search answers")),
        }
    }

    /// A message to every page of an extension, as WebKit delivers an event.
    pub fn deliver(&self, id: &str, event: &str, payload: &serde_json::Value) {
        let Some(context) = self.context(id) else {
            return;
        };
        let js = format!(
            "if (typeof {DELIVERY} === 'function') {DELIVERY}({}, {});",
            serde_json::to_string(event).unwrap_or_default(),
            payload
        );
        for page in context.pages.borrow().iter() {
            run_js(&page.view, &js);
        }
    }

    /// The same, in a tab's content scripts of that extension.
    pub fn deliver_to_tab(
        &self,
        id: &str,
        tab: &dyn Tab,
        event: &str,
        payload: &serde_json::Value,
    ) {
        let Some(view) = tab.web_view() else { return };
        let js = format!(
            "if (typeof {DELIVERY} === 'function') {DELIVERY}({}, {});",
            serde_json::to_string(event).unwrap_or_default(),
            payload
        );
        run_js_in_world(&view, &js, Some(&self.world(id)));
    }

    pub fn pages(&self, id: &str) -> Vec<Page> {
        self.context(id)
            .map(|c| c.pages.borrow().clone())
            .unwrap_or_default()
    }
}

/// The runtime as one page or content script gets it: its extension's id,
/// manifest and messages set around the engine's script, so
/// i18n.getMessage can answer at once as Chrome's does.
pub fn runtime_for(context: &Context, content: bool) -> String {
    let messages =
        serde_json::to_string(&context.web_extension.messages).unwrap_or_else(|_| "{}".into());
    format!(
        "(function(){{const __searchExtensionID={};const __searchExtensionManifest={};const __searchExtensionTable={};{}\n{}\n}})();",
        serde_json::to_string(&context.unique_identifier).unwrap_or_default(),
        serde_json::to_string(&context.web_extension.manifest).unwrap_or_default(),
        messages,
        if content {
            format!(
                "const __searchExtensionContent=true;const __searchExtensionSecret={};",
                serde_json::to_string(&shared().secret(&context.unique_identifier))
                    .unwrap_or_default()
            )
        } else {
            String::new()
        },
        runtime_script()
    )
}

/// `<script>` for the engine's runtime and upstream's shim, put in a page's
/// head before anything of its own.
pub fn with_runtime(html: &str) -> String {
    let tags = format!(
        "<script src=\"/{}\"></script><script src=\"/{}\"></script>",
        RUNTIME_FILE,
        crate::extension_shims::FILE
    );
    let lower = html.to_lowercase();
    // After <head>, or before the first script, or at the start.
    if let Some(at) = lower.find("<head>") {
        let at = at + 6;
        return format!("{}{}{}", &html[..at], tags, &html[at..]);
    }
    if let Some(at) = lower.find("<head ") {
        if let Some(close) = lower[at..].find('>') {
            let at = at + close + 1;
            return format!("{}{}{}", &html[..at], tags, &html[at..]);
        }
    }
    if let Some(at) = lower.find("<script") {
        return format!("{}{}{}", &html[..at], tags, &html[at..]);
    }
    format!("{tags}{html}")
}

fn current_url(url: &str) -> String {
    crate::extensions::current(url)
}

pub fn run_js(view: &webkit6::WebView, js: &str) {
    run_js_in_world(view, js, None);
}

pub fn run_js_in_world(view: &webkit6::WebView, js: &str, world: Option<&str>) {
    use webkit6::prelude::*;
    // (script, world, source address): the world second.
    view.evaluate_javascript(js, world, None, None::<&gtk::gio::Cancellable>, |_| {});
}

/// What the browser's side is told a page is: upstream's ExtensionTab needs
/// one of these for every view an extension's call came from.
pub fn kind_of(context: &Context, view: &webkit6::WebView) -> Option<&'static str> {
    context
        .pages
        .borrow()
        .iter()
        .find(|p| p.view == *view)
        .map(|p| p.kind)
}

/// A context's extension, loaded from a folder.
pub fn extension(folder: &std::path::Path) -> Result<WebExtension, super::LoadError> {
    WebExtension::load(folder)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_pages_own_scripts_come_after_the_runtimes() {
        let html =
            with_runtime("<!doctype html><html><head><title>x</title></head><body></body></html>");
        let runtime = html.find(RUNTIME_FILE).unwrap();
        let title = html.find("<title>").unwrap();
        assert!(runtime < title, "{html}");
        let no_head = with_runtime("<script src=\"own.js\"></script>");
        assert!(no_head.find(RUNTIME_FILE).unwrap() < no_head.find("own.js").unwrap());
        assert!(with_runtime("<p>x</p>").starts_with("<script"));
        let attrs = with_runtime("<html><head lang=\"en\"><script src=\"own.js\"></script></head>");
        assert!(
            attrs.find(RUNTIME_FILE).unwrap() < attrs.find("own.js").unwrap(),
            "{attrs}"
        );
    }
}
