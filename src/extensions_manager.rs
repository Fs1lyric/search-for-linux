//! Extensions.swift's `Extensions` class (60–2090): what is installed and
//! loaded, and every way that changes. Kept beside `extensions.rs`, which has
//! the Installed record, the folders and the scheme, so neither file is one
//! long scroll.

use crate::browser::{BrowserRef, Event};
use crate::extensions::{Installed, folder, folder_for, read_installed, write_installed};
use crate::platform::web_extension::controller;
use crate::platform::web_extension::{Context, PermissionStatus, WebExtension};
use serde_json::{Value, json};
use std::cell::RefCell;
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use webkit6::prelude::*;

thread_local! {
    static INSTALLED: RefCell<Option<Vec<Installed>>> = const { RefCell::new(None) };
    static WATCHERS: RefCell<Vec<Rc<dyn Fn()>>> = const { RefCell::new(Vec::new()) };
    static BUTTON_WATCHERS: RefCell<Vec<Rc<dyn Fn()>>> = const { RefCell::new(Vec::new()) };
    static BUSY: RefCell<HashSet<String>> = RefCell::new(HashSet::new());
    static STARTED: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    /// Options windows open, by extension.
    static OPTIONS: RefCell<Vec<(String, gtk::glib::WeakRef<gtk::Window>)>> = const { RefCell::new(Vec::new()) };
}

/// The installed list, as it stands.
pub fn installed() -> Vec<Installed> {
    INSTALLED.with(|i| {
        let mut i = i.borrow_mut();
        if i.is_none() {
            *i = Some(read_installed());
        }
        i.clone().unwrap_or_default()
    })
}

fn keep(list: Vec<Installed>) {
    write_installed(&list);
    INSTALLED.with(|i| *i.borrow_mut() = Some(list));
    changed();
}

fn edit(id: &str, f: impl FnOnce(&mut Installed)) {
    let mut list = installed();
    if let Some(item) = list.iter_mut().find(|i| i.id == id) {
        f(item);
    }
    keep(list);
}

/// Something about the list changed: Settings › Extensions and the door redraw.
pub fn changed() {
    let watchers = WATCHERS.with(|w| w.borrow().clone());
    for w in watchers {
        w();
    }
    buttons_changed();
}

pub fn watch(f: impl Fn() + 'static) {
    WATCHERS.with(|w| w.borrow_mut().push(Rc::new(f)));
}

/// An action's look changed (badge, title, icon): the buttons redraw.
pub fn buttons_changed() {
    let watchers = BUTTON_WATCHERS.with(|w| w.borrow().clone());
    for w in watchers {
        w();
    }
}

pub fn watch_buttons(f: impl Fn() + 'static) {
    BUTTON_WATCHERS.with(|w| w.borrow_mut().push(Rc::new(f)));
}

pub fn busy() -> Vec<String> {
    BUSY.with(|b| b.borrow().iter().cloned().collect())
}

fn set_busy(id: &str, on: bool) {
    BUSY.with(|b| {
        if on {
            b.borrow_mut().insert(id.to_string());
        } else {
            b.borrow_mut().remove(id);
        }
    });
    changed();
}

// MARK: - starting

/// At launch: the engine's answers set, and every enabled extension loaded.
pub fn start() {
    if STARTED.with(|s| s.replace(true)) {
        return;
    }
    crate::extension_api::install();
    let _ = controller::shared();
    for item in installed() {
        if item.enabled {
            if let Err(why) = load(&item, false) {
                eprintln!("Extension {} didn't load: {why}", item.name);
            }
        }
    }
    // An extension that held the proxy at quit holds it again, as in Chrome.
    crate::extension_proxy::extensions_changed();
}

/// A tab's content manager: the engine's scripts and handler on it, and the
/// extensions' network rules.
pub fn attach_tab(manager: &webkit6::UserContentManager, tab: &str) {
    controller::shared().attach(manager, tab);
    crate::extension_dnr::attach(manager);
}

/// A window: its tabs' comings and goings told to the extensions.
pub fn follow(browser: &BrowserRef) {
    let known: Rc<RefCell<Vec<String>>> = Rc::new(RefCell::new(
        browser.tabs.borrow().iter().map(|t| t.id.clone()).collect(),
    ));
    let weak = Rc::downgrade(browser);
    browser.watch(move |_, e| {
        let Some(browser) = weak.upgrade() else {
            return;
        };
        if controller::shared().loaded().is_empty() {
            *known.borrow_mut() = browser.tabs.borrow().iter().map(|t| t.id.clone()).collect();
            return;
        }
        match e {
            Event::Tabs => {
                let now: Vec<String> = browser.tabs.borrow().iter().map(|t| t.id.clone()).collect();
                let before = known.borrow().clone();
                for id in now.iter().filter(|id| !before.contains(id)) {
                    if let Some(tab) = browser.tab(id) {
                        crate::extension_api::tab_created(&browser, &tab);
                    }
                }
                for id in before.iter().filter(|id| !now.contains(id)) {
                    crate::extension_api::tab_removed(&browser, id);
                    crate::extension_site_access::left_site(id, None);
                }
                *known.borrow_mut() = now;
            }
            Event::Active => {
                if let Some(tab) = browser.active() {
                    crate::extension_api::tab_activated(&browser, &tab);
                }
                crate::extension_api::focus_changed();
                buttons_changed();
            }
            Event::Tab(id, change) => {
                if let Some(tab) = browser.tab(id) {
                    if matches!(change, crate::tab::Change::Address) {
                        crate::extension_site_access::left_site(id, tab.address().as_deref());
                    }
                    crate::extension_api::tab_updated(&browser, &tab, change);
                }
            }
            _ => {}
        }
    });
    crate::store_relay::follow(browser);
}

// MARK: - loading

/// Whether the engine can run it at all (Extensions.cantDo).
pub fn cant_do(extension: &WebExtension) -> Option<String> {
    if extension.manifest_version() < 2 || extension.manifest_version() > 3 {
        return Some(format!(
            "Manifest version {} isn't one Chrome runs",
            extension.manifest_version()
        ));
    }
    if extension.manifest.get("theme").is_some()
        && extension.manifest.get("background").is_none()
        && extension.content_scripts().is_empty()
    {
        return Some("Themes aren't extensions Search can use".into());
    }
    None
}

/// One installed extension into the engine: prepared, loaded, its grants
/// put back, its background started, its network rules on.
pub fn load(item: &Installed, fresh: bool) -> Result<(), String> {
    let at = folder_for(&item.id);
    if !at.join("manifest.json").exists() {
        return Err("Its files are missing".into());
    }
    crate::extension_shims::prepare(&at, fresh, 0).map_err(|e| e.to_string())?;
    let extension = WebExtension::load(&at).map_err(|e| e.to_string())?;
    if let Some(why) = cant_do(&extension) {
        return Err(why);
    }
    let context = Rc::new(Context::new(extension, &item.id));
    put_back_grants(&context, item);
    crate::extension_site_access::put_in_force(&context);
    context
        .has_access_to_private_data
        .set(private_allowed(&item.id));
    for script in registered_scripts(&item.id) {
        context.registered_scripts.borrow_mut().push(script);
    }
    let controller = controller::shared();
    controller.load(context.clone())?;
    start_background(&context);
    crate::extension_dnr::apply(&context);
    let reason = if fresh { "install" } else { "" };
    if !reason.is_empty() {
        let id = item.id.clone();
        // Once the background has had a moment to add its listeners.
        gtk::glib::timeout_add_local_once(std::time::Duration::from_millis(1500), move || {
            controller::shared().deliver(
                &id,
                "runtime.onInstalled",
                &json!([{"reason": "install"}]),
            );
        });
    } else {
        let id = item.id.clone();
        gtk::glib::timeout_add_local_once(std::time::Duration::from_millis(1500), move || {
            controller::shared().deliver(&id, "runtime.onStartup", &json!([]));
        });
    }
    buttons_changed();
    Ok(())
}

pub fn unload(id: &str) {
    crate::extension_api::forget(id);
    crate::extension_dnr::remove_filter(id);
    crate::extension_native::stop_worker_hosts(id);
    OPTIONS.with(|o| {
        o.borrow_mut().retain(|(e, w)| {
            if e == id {
                if let Some(w) = w.upgrade() {
                    w.close();
                }
                false
            } else {
                true
            }
        })
    });
    controller::shared().unload(id);
    buttons_changed();
}

/// The grants an extension had: the permissions it was installed with
/// (its manifest's, as it was OK'd), plus those it asked for since.
fn put_back_grants(context: &Context, item: &Installed) {
    let wanted = context.web_extension.requested_permissions();
    let hosts = context.web_extension.requested_match_patterns();
    // What was OK'd at install: everything it asked for then. An update
    // asking for more is held (held_update) before it gets here.
    for name in wanted
        .iter()
        .filter(|n| item.permissions.is_empty() || item.permissions.contains(n))
    {
        context.set_permission_status(name, PermissionStatus::GrantedExplicitly, None);
    }
    for pattern in hosts
        .iter()
        .filter(|p| item.permissions.is_empty() || item.permissions.contains(p))
    {
        context.set_permission_match_pattern_status(
            pattern,
            PermissionStatus::GrantedExplicitly,
            None,
        );
    }
    // Content scripts run where their matches say: Chrome grants those too.
    for script in context.web_extension.content_scripts() {
        for pattern in script.matches {
            context.set_permission_match_pattern_status(
                &pattern,
                PermissionStatus::GrantedExplicitly,
                None,
            );
        }
    }
    // What it was given since through permissions.request, as far as the
    // manifest still names it optional (ExtensionOptionalGrants).
    let every_site = !crate::extension_site_access::site_access(&context.unique_identifier).restricted();
    crate::extension_optional_grants::restore(
        context,
        every_site,
        &crate::extension_optional_grants::file(&context.unique_identifier),
    );
}

/// What permissions.request granted or permissions.remove gave back,
/// written down for the next launch (ExtensionOptionalGrants).
pub fn note_grants(context: &Context, permissions: &[String], origins: &[String], granted: bool) {
    crate::extension_optional_grants::changed(
        context,
        permissions,
        origins,
        granted,
        &crate::extension_optional_grants::file(&context.unique_identifier),
    );
}

fn private_file() -> PathBuf {
    folder().join("private.json")
}

pub fn private_allowed(id: &str) -> bool {
    crate::store::read_json::<Vec<String>>(&private_file())
        .unwrap_or_default()
        .iter()
        .any(|i| i == id)
}

pub fn set_private(id: &str, on: bool) {
    let mut list = crate::store::read_json::<Vec<String>>(&private_file()).unwrap_or_default();
    list.retain(|i| i != id);
    if on {
        list.push(id.to_string());
    }
    let _ = std::fs::create_dir_all(folder());
    let _ = std::fs::write(
        private_file(),
        serde_json::to_vec(&list).unwrap_or_default(),
    );
    if let Some(c) = controller::shared().context(id) {
        c.has_access_to_private_data.set(on);
    }
    crate::extension_proxy::extensions_changed();
    changed();
}

// MARK: - registered content scripts

fn registered_file(id: &str) -> PathBuf {
    crate::platform::web_extension::storage::folder(id).join("registered-scripts.json")
}

/// What scripting.registerContentScripts was given, as given.
pub fn registered(id: &str) -> Vec<Value> {
    crate::store::read_json::<Vec<Value>>(&registered_file(id)).unwrap_or_default()
}

fn registered_scripts(id: &str) -> Vec<crate::platform::web_extension::ContentScript> {
    registered(id)
        .iter()
        .filter(|v| v.get("persistAcrossSessions").and_then(Value::as_bool) != Some(false))
        .map(crate::platform::web_extension::ContentScript::from_value)
        .collect()
}

pub fn save_registered(context: &Context, list: &[Value], replace: bool) {
    let id = &context.unique_identifier;
    let mut kept = if replace { Vec::new() } else { registered(id) };
    for v in list {
        let vid = v.get("id").cloned();
        match kept.iter_mut().find(|k| k.get("id") == vid.as_ref()) {
            Some(old) => {
                if let (Some(old), Some(new)) = (old.as_object_mut(), v.as_object()) {
                    for (k, val) in new {
                        old.insert(k.clone(), val.clone());
                    }
                }
            }
            None => kept.push(v.clone()),
        }
    }
    write_registered(id, &kept);
}

pub fn unregister(context: &Context, ids: Option<&[String]>) {
    let id = &context.unique_identifier;
    let kept: Vec<Value> = match ids {
        Some(ids) => registered(id)
            .into_iter()
            .filter(|v| {
                !v.get("id")
                    .and_then(Value::as_str)
                    .is_some_and(|i| ids.iter().any(|x| x == i))
            })
            .collect(),
        None => Vec::new(),
    };
    write_registered(id, &kept);
}

fn write_registered(id: &str, list: &[Value]) {
    let file = registered_file(id);
    if let Some(parent) = file.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    let _ = std::fs::write(file, serde_json::to_vec(list).unwrap_or_default());
}

// MARK: - its own pages

/// A page of the extension in a view of its own: the handler in its page
/// world, the network session of the first space, the hosts it was granted
/// let past CORS.
pub fn page_view(context: &Rc<Context>, kind: &'static str, path: &str) -> webkit6::WebView {
    let content = webkit6::UserContentManager::new();
    let space = crate::spaces::read()
        .first()
        .map(|s| s.id.clone())
        .unwrap_or_default();
    let view: webkit6::WebView = gtk::glib::Object::builder()
        .property("web-context", crate::web::context())
        .property("network-session", crate::web::session(&space))
        .property("user-content-manager", &content)
        .build();
    if let Some(settings) = webkit6::prelude::WebViewExt::settings(&view) {
        settings.set_enable_developer_extras(true);
        settings.set_javascript_can_open_windows_automatically(false);
    }
    controller::shared().attach_page(&content, &view);
    // Recording from its pages (ExtensionCapture).
    crate::extension_capture::attach(&content, &view, context);
    let allow: Vec<String> = context
        .current_permission_match_patterns()
        .iter()
        .flat_map(|p| p.webkit_patterns())
        .collect();
    let allow: Vec<&str> = allow.iter().map(String::as_str).collect();
    if !allow.is_empty() {
        view.set_cors_allowlist(&allow);
    }
    context.add_page(&view, kind, path);
    // Links an extension page opens go to a tab, as Chrome's do.
    view.connect_decide_policy(|_, decision, kind| {
        if kind == webkit6::PolicyDecisionType::NewWindowAction {
            if let Some(nav) = decision.downcast_ref::<webkit6::NavigationPolicyDecision>() {
                if let Some(uri) = nav
                    .navigation_action()
                    .and_then(|a| a.request())
                    .and_then(|r| r.uri())
                {
                    if let Some(b) = crate::extension_api::browsers().into_iter().next() {
                        b.open(Some(uri.as_str()), false);
                    }
                }
            }
            decision.ignore();
            return true;
        }
        false
    });
    let url = context.url_for(path);
    view.load_uri(&url);
    view
}

/// A page with no window: background and offscreen documents.
pub fn open_page(context: &Rc<Context>, kind: &'static str, path: &str) -> webkit6::WebView {
    let view = page_view(context, kind, path);
    // A web view off screen still runs its page; it is kept by the context.
    let id = context.unique_identifier.clone();
    view.connect_web_process_terminated(move |view, why| {
        eprintln!("Extension {id}: a {kind} page's process ended ({why:?})");
        let Some(context) = controller::shared().context(&id) else {
            return;
        };
        if kind == "background" {
            context.forget_page(view);
            let c = context.clone();
            gtk::glib::timeout_add_local_once(std::time::Duration::from_secs(1), move || {
                if c.is_loaded.get() && c.background_page().is_none() {
                    start_background(&c);
                }
            });
        }
    });
    view
}

pub fn close_page(context: &Rc<Context>, view: &webkit6::WebView) {
    context.forget_page(view);
    view.terminate_web_process();
}

fn start_background(context: &Rc<Context>) {
    if !context.has_background_content() || context.background_page().is_some() {
        return;
    }
    let Some(path) = context.background_path() else {
        return;
    };
    open_page(context, "background", &path);
}

/// The options page, in a window of its own (Chrome's embedded options).
pub fn open_options(id: &str) -> bool {
    let Some(context) = controller::shared().context(id) else {
        return false;
    };
    let Some(path) = context.web_extension.options_page() else {
        return false;
    };
    let open_in_tab = context
        .web_extension
        .manifest
        .get("options_ui")
        .and_then(|o| o.get("open_in_tab"))
        .and_then(Value::as_bool)
        .unwrap_or(context.web_extension.manifest.get("options_page").is_some());
    let existing = OPTIONS.with(|o| {
        o.borrow()
            .iter()
            .find(|(e, w)| e == id && w.upgrade().is_some())
            .and_then(|(_, w)| w.upgrade())
    });
    if let Some(w) = existing {
        w.present();
        return true;
    }
    let window = gtk::Window::new();
    window.set_title(Some(&format!(
        "{} — Options",
        context.web_extension.display_name()
    )));
    window.set_default_size(
        if open_in_tab { 1000 } else { 720 },
        if open_in_tab { 760 } else { 560 },
    );
    if let Some(front) = crate::windows::front() {
        window.set_transient_for(Some(&front.window));
    }
    let view = page_view(&context, if open_in_tab { "tab" } else { "options" }, &path);
    view.set_vexpand(true);
    view.set_hexpand(true);
    window.set_child(Some(&view));
    let c = context.clone();
    window.connect_close_request(move |_| {
        close_page(&c, &view);
        gtk::glib::Propagation::Proceed
    });
    window.present();
    OPTIONS.with(|o| o.borrow_mut().push((id.to_string(), window.downgrade())));
    true
}

// MARK: - installing

/// What the user typed or pasted: a store link or an id.
pub fn install_from_text(text: &str, confirm: bool) -> Result<(), String> {
    let Some(id) = crate::crx::id(text.trim()) else {
        return Err(crate::crx::Refused::NotAnId.to_string());
    };
    install_from_store(&id, confirm);
    Ok(())
}

/// From the Chrome Web Store, by id: downloaded, checked, unpacked, asked
/// about, loaded.
pub fn install_from_store(id: &str, confirm: bool) {
    if BUSY.with(|b| b.borrow().contains(id)) {
        return;
    }
    set_busy(id, true);
    let id = id.to_string();
    crate::crx::fetch(&id.clone(), move |got| {
        let result = got
            .and_then(|crx| crate::crx::verified_zip(&crx, &id))
            .and_then(|zip| {
                let staging = staging(&id);
                crate::crx::unpack(&zip, &staging).map(|_| staging)
            });
        match result {
            Ok(staging) => take_in(&id, &staging, true, None, confirm, |r| report(r)),
            Err(e) => {
                set_busy(&id, false);
                report(Err(e.to_string()));
            }
        }
    });
}

/// A .crx file from disk.
pub fn install_crx_file(path: &Path, confirm: bool) -> Result<(), String> {
    let bytes = std::fs::read(path).map_err(|e| format!("Couldn't read it: {e}"))?;
    let id = crate::crx::id_of(&bytes).ok_or_else(|| crate::crx::Refused::NotCrx.to_string())?;
    let zip = crate::crx::verified_zip(&bytes, &id).map_err(|e| e.to_string())?;
    let staging = staging(&id);
    crate::crx::unpack(&zip, &staging).map_err(|e| e.to_string())?;
    set_busy(&id, true);
    take_in(&id, &staging, false, None, confirm, |r| report(r));
    Ok(())
}

/// A folder of an unpacked extension (Load Unpacked).
pub fn install_folder(source: &Path, confirm: bool) -> Result<(), String> {
    if !source.join("manifest.json").exists() {
        return Err("That folder has no manifest.json".into());
    }
    let source = std::fs::canonicalize(source).map_err(|e| e.to_string())?;
    let id = crate::crx::unpacked_id(&source);
    let staging = staging(&id);
    copy_tree(&source, &staging).map_err(|e| format!("Couldn't copy it: {e}"))?;
    crate::extensions::unlink_outside(&staging).map_err(|e| e.to_string())?;
    set_busy(&id, true);
    take_in(
        &id,
        &staging,
        false,
        Some(source.to_string_lossy().to_string()),
        confirm,
        |r| report(r),
    );
    Ok(())
}

fn staging(id: &str) -> PathBuf {
    let s = folder().join(format!(".staging-{id}-{}", crate::ids::uuid()));
    let _ = std::fs::create_dir_all(folder());
    s
}

fn copy_tree(from: &Path, to: &Path) -> std::io::Result<()> {
    std::fs::create_dir_all(to)?;
    for e in std::fs::read_dir(from)? {
        let e = e?;
        let kind = e.file_type()?;
        let target = to.join(e.file_name());
        if e.file_name().to_string_lossy().starts_with('.') && e.file_name() != ".well-known" {
            continue;
        }
        if kind.is_symlink() {
            let link = std::fs::read_link(e.path())?;
            std::os::unix::fs::symlink(link, &target)?;
        } else if kind.is_dir() {
            copy_tree(&e.path(), &target)?;
        } else {
            std::fs::copy(e.path(), &target)?;
        }
    }
    Ok(())
}

/// What happened, said at the window's foot.
fn report(result: Result<String, String>) {
    let said = match result {
        Ok(name) => format!("Added {name}"),
        Err(why) => format!("Couldn't add the extension: {why}"),
    };
    eprintln!("Extensions: {said}");
    if let Some(b) = crate::extension_api::browsers().into_iter().next() {
        b.announce(&said);
    }
}

/// A package unpacked to `staging`: read, asked about, moved in, loaded.
fn take_in(
    id: &str,
    staging: &Path,
    from_store: bool,
    source: Option<String>,
    confirm: bool,
    done: impl FnOnce(Result<String, String>) + 'static,
) {
    let found = match WebExtension::load(staging) {
        Ok(e) => e,
        Err(e) => {
            let _ = std::fs::remove_dir_all(staging);
            set_busy(id, false);
            done(Err(e.to_string()));
            return;
        }
    };
    if let Some(why) = cant_do(&found) {
        let _ = std::fs::remove_dir_all(staging);
        set_busy(id, false);
        done(Err(why));
        return;
    }
    let name = found.display_name();
    let version = found.version();
    let mut wants = found.requested_permissions();
    wants.extend(found.requested_match_patterns());
    // Saying yes to an extension that asks for "proxy" is saying yes to its
    // proxy being followed. One added before Search asked keeps not having
    // it through an update: the proxy question alone gives it (unasked).
    if wants.iter().any(|w| w == "proxy") {
        wants.push(crate::extension_proxy::ALLOWED.to_string());
    }
    let had = installed().into_iter().find(|i| i.id == id).map(|i| i.permissions);
    let wants = unasked(wants, had.as_deref());
    let described = describe(&found);
    let id = id.to_string();
    let staging = staging.to_path_buf();
    let updating = installed().iter().any(|i| i.id == id);
    let go = move |yes: bool| {
        if !yes {
            let _ = std::fs::remove_dir_all(&staging);
            set_busy(&id, false);
            done(Err("Not added".into()));
            return;
        }
        if updating {
            unload(&id);
        }
        let target = folder_for(&id);
        let _ = std::fs::remove_dir_all(&target);
        if let Err(e) = std::fs::rename(&staging, &target) {
            let _ = std::fs::remove_dir_all(&staging);
            set_busy(&id, false);
            done(Err(format!("Couldn't put it in place: {e}")));
            return;
        }
        let mut list = installed();
        let old = list.iter().find(|i| i.id == id).cloned();
        list.retain(|i| i.id != id);
        let item = Installed {
            id: id.clone(),
            name: name.clone(),
            version,
            enabled: true,
            from_store,
            permissions: wants,
            pinned: old.as_ref().and_then(|o| o.pinned),
            source,
            from_app: None,
            held_update: None,
        };
        list.push(item.clone());
        keep(list);
        set_busy(&id, false);
        match load(&item, true) {
            Ok(()) => done(Ok(name)),
            Err(why) => done(Err(why)),
        }
    };
    if !confirm {
        go(true);
        return;
    }
    let heading = if updating {
        format!("Update “{}”?", found.display_name())
    } else {
        format!("Add “{}”?", found.display_name())
    };
    let detail = if described.is_empty() {
        "It asks for no special access.".to_string()
    } else {
        format!("It can:\n• {}", described.join("\n• "))
    };
    ask(
        &heading,
        &detail,
        if updating { "Update" } else { "Add Extension" },
        go,
    );
}

/// What it may do, in words (Extensions.describe).
pub fn describe(found: &WebExtension) -> Vec<String> {
    let mut out = Vec::new();
    let hosts = found.requested_match_patterns();
    let mut sites: Vec<String> = found
        .content_scripts()
        .into_iter()
        .flat_map(|s| s.matches)
        .collect();
    sites.extend(hosts);
    sites.sort();
    sites.dedup();
    if sites.iter().any(|s| {
        s == "<all_urls>"
            || s.starts_with("*://*/")
            || s.starts_with("http://*/")
            || s.starts_with("https://*/")
    }) {
        out.push("Read and change all your data on all websites".into());
    } else if !sites.is_empty() {
        let names: Vec<String> = sites
            .iter()
            .filter_map(|s| {
                s.split("://").nth(1).map(|r| {
                    r.split('/')
                        .next()
                        .unwrap_or("")
                        .trim_start_matches("*.")
                        .to_string()
                })
            })
            .filter(|h| !h.is_empty())
            .collect::<std::collections::BTreeSet<_>>()
            .into_iter()
            .collect();
        if !names.is_empty() {
            out.push(format!("Read and change your data on {}", names.join(", ")));
        }
    }
    let perms = found.requested_permissions();
    let say = [
        ("tabs", "Read your browsing history"),
        ("history", "Read and change your browsing history"),
        ("bookmarks", "Read and change your bookmarks"),
        ("cookies", "Read and change cookies on sites it can reach"),
        ("downloads", "Manage your downloads"),
        ("nativeMessaging", "Talk to programs on this computer"),
        ("declarativeNetRequest", "Block content on any page"),
        (
            "declarativeNetRequestWithHostAccess",
            "Block content on pages it can reach",
        ),
        ("clipboardRead", "Read what you copy"),
        ("management", "Manage your other extensions"),
        ("privacy", "Change your privacy settings"),
        ("proxy", "Change how Search connects to the internet"),
        ("notifications", "Show notifications"),
        ("geolocation", "Know where you are"),
    ];
    for (p, words) in say {
        if perms.iter().any(|x| x == p) {
            out.push(words.into());
        }
    }
    out
}

/// A question in the front window, answered with a choice of two.
pub fn ask(heading: &str, detail: &str, yes: &str, then: impl FnOnce(bool) + 'static) {
    let dialog = gtk::AlertDialog::builder()
        .modal(true)
        .message(heading)
        .detail(detail)
        .buttons(["Cancel", yes])
        .cancel_button(0)
        .default_button(1)
        .build();
    let parent = crate::windows::front().map(|w| w.window.clone());
    dialog.choose(parent.as_ref(), None::<&gtk::gio::Cancellable>, move |r| {
        then(matches!(r, Ok(1)));
    });
}

/// permissions.request: asked of the user.
pub fn ask_more(id: &str, names: &[String], origins: &[String], then: impl FnOnce(bool) + 'static) {
    let Some(context) = controller::shared().context(id) else {
        then(false);
        return;
    };
    // Already held: no question.
    let held = names.iter().all(|n| context.has_permission(n))
        && origins
            .iter()
            .all(|o| context.granted_permission_match_patterns().contains(o));
    if held {
        then(true);
        return;
    }
    let mut lines: Vec<String> = names.to_vec();
    lines.extend(origins.iter().cloned());
    ask(
        &format!(
            "“{}” wants more access",
            context.web_extension.display_name()
        ),
        &format!("It asks for:\n• {}", lines.join("\n• ")),
        "Allow",
        then,
    );
}

// MARK: - the list's actions

/// What an install or update is kept with. The proxy is asked about on its
/// own (extension_proxy), so one added before Search asked isn't asking for
/// more for having it, and isn't given it by saying yes to something else.
pub fn unasked(wants: Vec<String>, had: Option<&[String]>) -> Vec<String> {
    let allowed = crate::extension_proxy::ALLOWED;
    match had {
        Some(had) if !had.iter().any(|p| p == allowed) => wants.into_iter().filter(|w| w != allowed).collect(),
        _ => wants,
    }
}

/// The yes to the proxy question, kept with what it was allowed.
pub fn allow_proxy(id: &str) {
    let allowed = crate::extension_proxy::ALLOWED;
    if installed().iter().any(|i| i.id == id && !i.permissions.iter().any(|p| p == allowed)) {
        edit(id, |i| {
            i.permissions.push(allowed.to_string());
            i.permissions.sort();
        });
    }
}

pub fn set_enabled(id: &str, on: bool) {
    edit(id, |i| i.enabled = on);
    if on {
        if let Some(item) = installed().into_iter().find(|i| i.id == id) {
            if let Err(why) = load(&item, false) {
                report(Err(why));
            }
        }
    } else {
        unload(id);
    }
    crate::extension_proxy::extensions_changed();
    changed();
}

pub fn remove(id: &str) {
    unload(id);
    crate::extension_dnr::forget(id);
    crate::extension_site_access::SiteAccess::forget(id);
    crate::extension_capture::forget(id);
    crate::extension_proxy::forget(id);
    crate::platform::web_extension::storage::forget(id);
    let _ = std::fs::remove_dir_all(folder_for(id));
    let _ = std::fs::remove_dir_all(crate::platform::web_extension::storage::folder(id));
    let mut list = installed();
    list.retain(|i| i.id != id);
    keep(list);
}

/// Reload: one from a folder copies the folder in again first.
pub fn reload(id: &str) {
    let Some(item) = installed().into_iter().find(|i| i.id == id) else {
        return;
    };
    if let (Some(source), true) = (&item.source, item.source_keeps_id()) {
        let staging = staging(id);
        if copy_tree(Path::new(source), &staging).is_ok()
            && crate::extensions::unlink_outside(&staging).is_ok()
        {
            unload(id);
            let target = folder_for(id);
            let _ = std::fs::remove_dir_all(&target);
            let _ = std::fs::rename(&staging, &target);
        } else {
            let _ = std::fs::remove_dir_all(&staging);
        }
    } else {
        unload(id);
    }
    if item.enabled {
        if controller::shared().context(id).is_some() {
            unload(id);
        }
        if let Err(why) = load(&item, true) {
            report(Err(why));
        }
    }
    changed();
}

pub fn set_pinned(id: &str, on: bool) {
    edit(id, |i| i.pinned = Some(on));
}

pub fn is_pinned(id: &str) -> bool {
    installed()
        .iter()
        .any(|i| i.id == id && i.pinned == Some(true))
}

// MARK: - the action's button

/// The front window's anchor for a popup: set by the door.
type Opener = Rc<dyn Fn(&str) -> bool>;
thread_local! {
    static POPUP_OPENER: RefCell<Option<Opener>> = const { RefCell::new(None) };
}

pub fn set_popup_opener(f: impl Fn(&str) -> bool + 'static) {
    POPUP_OPENER.with(|p| *p.borrow_mut() = Some(Rc::new(f)));
}

/// action.openPopup: the popup at the extension's button in the front window.
pub fn open_popup(id: &str) -> bool {
    let opener = POPUP_OPENER.with(|p| p.borrow().clone());
    opener.is_some_and(|o| o(id))
}

/// An action's icon from ImageData, written as a PNG the button can show.
pub fn image_data_icon(id: &str, sizes: &serde_json::Map<String, Value>) -> Option<String> {
    let (_, data) = sizes
        .iter()
        .filter_map(|(k, v)| Some((k.parse::<u32>().ok()?, v)))
        .filter(|(k, _)| *k <= 32)
        .max_by_key(|(k, _)| *k)
        .or_else(|| {
            sizes
                .iter()
                .filter_map(|(k, v)| Some((k.parse::<u32>().ok()?, v)))
                .max_by_key(|(k, _)| *k)
        })?;
    let width = data.get("width")?.as_u64()? as i32;
    let height = data.get("height")?.as_u64()? as i32;
    let pixels = data.get("data")?;
    let count = (width * height * 4) as usize;
    let mut bytes = vec![0u8; count];
    match pixels {
        Value::Object(m) => {
            for (k, v) in m {
                if let (Ok(i), Some(b)) = (k.parse::<usize>(), v.as_u64()) {
                    if i < count {
                        bytes[i] = b as u8;
                    }
                }
            }
        }
        Value::Array(a) => {
            for (i, v) in a.iter().enumerate().take(count) {
                bytes[i] = v.as_u64().unwrap_or(0) as u8;
            }
        }
        _ => return None,
    }
    let texture = gtk::gdk::MemoryTexture::new(
        width,
        height,
        gtk::gdk::MemoryFormat::R8g8b8a8,
        &gtk::glib::Bytes::from_owned(bytes),
        (width * 4) as usize,
    );
    let file = crate::platform::web_extension::storage::folder(id)
        .join(format!("action-icon-{}.png", crate::ids::uuid()));
    if let Some(parent) = file.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    use gtk::gdk::prelude::TextureExt;
    texture.save_to_png(&file).ok()?;
    Some(format!("{IMAGE_PREFIX}{}", file.to_string_lossy()))
}

/// An action icon made from ImageData: a file outside the package.
pub const IMAGE_PREFIX: &str = "search-image:";

/// The file an action's icon is, for one tab or the extension as a whole.
pub fn action_icon_file(context: &Context, tab: Option<&str>) -> Option<PathBuf> {
    let state = context.action_state(tab);
    if let Some(icon) = state.icon {
        if let Some(abs) = icon.strip_prefix(IMAGE_PREFIX) {
            return Some(PathBuf::from(abs));
        }
        if let Some(p) = crate::extension_shims::inside(&icon, &context.web_extension.folder) {
            return Some(p);
        }
    }
    let rel = context
        .web_extension
        .action_icon(32)
        .or_else(|| context.web_extension.icon(32))?;
    crate::extension_shims::inside(&rel.to_string_lossy(), &context.web_extension.folder)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn package(manifest: Value) -> PathBuf {
        let root = std::env::temp_dir().join(format!("sfl-ext-{}", crate::ids::uuid()));
        std::fs::create_dir_all(&root).unwrap();
        std::fs::write(root.join("manifest.json"), manifest.to_string()).unwrap();
        root
    }

    #[test]
    fn what_an_extension_may_do_is_said_in_words() {
        let root = package(json!({"manifest_version": 3, "name": "A", "version": "1",
            "permissions": ["tabs", "declarativeNetRequest"], "host_permissions": ["<all_urls>"]}));
        let e = WebExtension::load(&root).unwrap();
        let said = describe(&e);
        assert!(said.iter().any(|s| s.contains("all websites")), "{said:?}");
        assert!(
            said.iter().any(|s| s.contains("browsing history")),
            "{said:?}"
        );
        assert!(said.iter().any(|s| s.contains("Block content")), "{said:?}");
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn a_few_sites_are_named() {
        let root = package(json!({"manifest_version": 3, "name": "A", "version": "1",
            "content_scripts": [{"matches": ["https://*.github.com/*"], "js": ["a.js"]}]}));
        let e = WebExtension::load(&root).unwrap();
        assert_eq!(
            describe(&e),
            vec!["Read and change your data on github.com".to_string()]
        );
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn themes_and_unknown_manifests_are_turned_away() {
        let root = package(
            json!({"manifest_version": 3, "name": "T", "version": "1", "theme": {"colors": {}}}),
        );
        assert!(cant_do(&WebExtension::load(&root).unwrap()).is_some());
        let _ = std::fs::remove_dir_all(root);
        let root = package(json!({"manifest_version": 3, "name": "A", "version": "1"}));
        assert!(cant_do(&WebExtension::load(&root).unwrap()).is_none());
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn a_folder_is_copied_without_its_hidden_files() {
        let root = package(json!({"manifest_version": 3, "name": "A", "version": "1"}));
        std::fs::create_dir_all(root.join(".git")).unwrap();
        std::fs::write(root.join(".git/HEAD"), "x").unwrap();
        std::fs::create_dir_all(root.join("js")).unwrap();
        std::fs::write(root.join("js/a.js"), "1").unwrap();
        let to = std::env::temp_dir().join(format!("sfl-copy-{}", crate::ids::uuid()));
        copy_tree(&root, &to).unwrap();
        assert!(to.join("manifest.json").exists());
        assert!(to.join("js/a.js").exists());
        assert!(!to.join(".git").exists());
        let _ = std::fs::remove_dir_all(root);
        let _ = std::fs::remove_dir_all(to);
    }
}
