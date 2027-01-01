//! The browser's answers to extension API calls: upstream's
//! WKWebExtensionController delegate (Extensions.swift 2092–2340) and the
//! adapters under it (2342–2600), plus everything WebKit itself answers on a
//! Mac and WebKitGTK doesn't: storage, messages, ports, tabs, windows, the
//! action, scripting, alarms, permissions, cookies, offscreen documents.
//!
//! Each call arrives as `controller::Controller::called` read it: the
//! extension's id, the API's name, its arguments, and who called (a tab's
//! content script or one of the extension's own pages).
//!
//! Chrome numbers tabs and windows; Search names them with ids. The numbers
//! here are handed out once per id and kept for the run.

use crate::browser::BrowserRef;
use crate::platform::web_extension::controller::{self, Caller, Owner, Reply};
use crate::platform::web_extension::storage::{self, Area};
use crate::platform::web_extension::{Context, MatchPattern};
use crate::tab::TabRef;
use serde_json::{Map, Value, json};
use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::rc::Rc;
use webkit6::prelude::*;

// MARK: - numbers for tabs and windows

thread_local! {
    static TAB_NUMBERS: RefCell<HashMap<String, i64>> = RefCell::new(HashMap::new());
    static WINDOW_NUMBERS: RefCell<Vec<(std::rc::Weak<crate::browser::Browser>, i64)>> = const { RefCell::new(Vec::new()) };
    static NEXT_NUMBER: Cell<i64> = const { Cell::new(1) };
    static PENDING: RefCell<HashMap<u64, Pending>> = RefCell::new(HashMap::new());
    static NEXT_REPLY: Cell<u64> = const { Cell::new(1) };
    static PORTS: RefCell<HashMap<i64, Line>> = RefCell::new(HashMap::new());
    static NEXT_PORT: Cell<i64> = const { Cell::new(1) };
    static ALARMS: RefCell<HashMap<(String, String), gtk::glib::SourceId>> = RefCell::new(HashMap::new());
    static MENUS: RefCell<HashMap<String, Vec<Value>>> = RefCell::new(HashMap::new());
    static FOCUSED: Cell<i64> = const { Cell::new(-1) };
}

fn next_number() -> i64 {
    NEXT_NUMBER.with(|n| {
        let v = n.get();
        n.set(v + 1);
        v
    })
}

/// The number Chrome would show for this tab.
pub fn tab_number(id: &str) -> i64 {
    TAB_NUMBERS.with(|t| {
        if let Some(n) = t.borrow().get(id) {
            return *n;
        }
        let n = next_number();
        t.borrow_mut().insert(id.to_string(), n);
        n
    })
}

pub fn tab_id(number: i64) -> Option<String> {
    TAB_NUMBERS.with(|t| {
        t.borrow()
            .iter()
            .find(|(_, n)| **n == number)
            .map(|(id, _)| id.clone())
    })
}

pub fn window_number(browser: &BrowserRef) -> i64 {
    WINDOW_NUMBERS.with(|w| {
        let mut w = w.borrow_mut();
        w.retain(|(b, _)| b.strong_count() > 0);
        if let Some((_, n)) = w
            .iter()
            .find(|(b, _)| b.upgrade().is_some_and(|b| Rc::ptr_eq(&b, browser)))
        {
            return *n;
        }
        let n = next_number();
        w.push((Rc::downgrade(browser), n));
        n
    })
}

/// Every window's browser, the one in front first.
pub fn browsers() -> Vec<BrowserRef> {
    let mut out: Vec<BrowserRef> = Vec::new();
    if let Some(front) = crate::windows::front() {
        out.push(front.browser.clone());
    }
    for w in crate::windows::all() {
        if !out.iter().any(|b| Rc::ptr_eq(b, &w.browser)) {
            out.push(w.browser.clone());
        }
    }
    out
}

fn browser_by_number(number: i64) -> Option<BrowserRef> {
    browsers().into_iter().find(|b| window_number(b) == number)
}

/// A tab anywhere, with the window it is in.
pub fn find_tab(id: &str) -> Option<(BrowserRef, TabRef)> {
    for browser in browsers() {
        let found = browser.tab(id);
        if let Some(tab) = found {
            return Some((browser, tab));
        }
    }
    None
}

fn tab_by_number(number: i64) -> Option<(BrowserRef, TabRef)> {
    find_tab(&tab_id(number)?)
}

// MARK: - what extensions are told about a tab

fn may_see(context: &Context, url: Option<&str>) -> bool {
    context.has_permission("tabs")
        || context.has_permission("activeTab")
        || url.is_some_and(|u| context.has_access(u))
}

pub fn tab_json(context: &Context, browser: &BrowserRef, tab: &TabRef) -> Value {
    let url = tab.address();
    let mut out = json!({
        "id": tab_number(&tab.id),
        "index": browser.index(&tab.id).unwrap_or(0),
        "windowId": window_number(browser),
        "active": browser.active().is_some_and(|a| a.id == tab.id),
        "highlighted": browser.active().is_some_and(|a| a.id == tab.id),
        "selected": browser.active().is_some_and(|a| a.id == tab.id),
        "pinned": tab.pin.borrow().is_some(),
        "audible": tab.noisy.get(),
        "discarded": tab.built().is_none(),
        "autoDiscardable": true,
        "mutedInfo": {"muted": tab.muted.get()},
        "incognito": tab.shy,
        "status": if tab.loading.get() { "loading" } else { "complete" },
        "groupId": -1,
        "frozen": false,
        "lastAccessed": tab.touched.get() * 1000.0,
    });
    if let Some(view) = tab.built() {
        out["width"] = json!(view.width());
        out["height"] = json!(view.height());
    }
    if may_see(context, url.as_deref()) {
        out["url"] = json!(url.clone().unwrap_or_default());
        out["pendingUrl"] = Value::Null;
        out["title"] = json!(tab.title());
        if let Some(u) = url.as_deref().and_then(|u| url::Url::parse(u).ok()) {
            out["favIconUrl"] = json!(format!(
                "{}://{}/favicon.ico",
                u.scheme(),
                u.host_str().unwrap_or("")
            ));
        }
    }
    out
}

fn window_json(context: &Context, browser: &BrowserRef, populate: bool) -> Value {
    let number = window_number(browser);
    let front = crate::windows::front().is_some_and(|w| Rc::ptr_eq(&w.browser, browser));
    let (width, height) = browser_size(browser);
    let mut out = json!({
        "id": number,
        "focused": front,
        "top": 0, "left": 0, "width": width, "height": height,
        "incognito": false,
        "type": "normal",
        "state": "normal",
        "alwaysOnTop": false,
    });
    if populate {
        let tabs: Vec<Value> = browser
            .tabs
            .borrow()
            .iter()
            .map(|t| tab_json(context, browser, t))
            .collect();
        out["tabs"] = Value::Array(tabs);
    }
    out
}

fn browser_size(browser: &BrowserRef) -> (i32, i32) {
    crate::windows::all()
        .into_iter()
        .find(|w| Rc::ptr_eq(&w.browser, browser))
        .map(|w| (w.window.width(), w.window.height()))
        .unwrap_or((1200, 800))
}

/// The tab a call is about: the caller's own, when it is a content script.
fn caller_tab(caller: &Caller) -> Option<(BrowserRef, TabRef)> {
    match &caller.owner {
        Owner::Tab(id) => find_tab(id),
        _ => None,
    }
}

fn front_browser() -> Option<BrowserRef> {
    browsers().into_iter().next()
}

/// `sender`, as runtime.onMessage's listeners get it.
fn sender_json(context: &Context, caller: &Caller) -> Value {
    let mut out = json!({"id": context.unique_identifier, "origin": origin_of(&caller.url)});
    if !caller.url.is_empty() {
        out["url"] = json!(caller.url);
    }
    if let Some((browser, tab)) = caller_tab(caller) {
        out["tab"] = tab_json(context, &browser, &tab);
        out["frameId"] = json!(if caller.top { 0 } else { 1 });
        out["documentLifecycle"] = json!("active");
    }
    out
}

fn origin_of(url: &str) -> String {
    url::Url::parse(url)
        .map(|u| u.origin().ascii_serialization())
        .unwrap_or_default()
}

// MARK: - answering

/// Set as the controller's answer when extensions start.
pub fn install() {
    let controller = controller::shared();
    *controller.answer.borrow_mut() = Some(Rc::new(answer));
    *controller.tab_view.borrow_mut() = Some(Rc::new(|id: &str| {
        find_tab(id).and_then(|(_, t)| t.built())
    }));
}

fn arg(args: &Value, at: usize) -> Value {
    args.get(at).cloned().unwrap_or(Value::Null)
}

fn ok(reply: Reply) {
    reply.value(Value::Null);
}

pub fn answer(id: &str, api: &str, args: Value, caller: Caller, reply: Reply) {
    let Some(context) = controller::shared().context(id) else {
        reply.error("That extension isn't loaded");
        return;
    };
    let (family, call) = api.split_once('.').unwrap_or((api, ""));
    match family {
        "runtime" => runtime(&context, call, args, caller, reply),
        "ports" => ports(&context, call, args, caller, reply),
        "native" => native(&context, call, args, reply),
        "storage" => storage_call(&context, call, args, caller, reply),
        "i18n" => match call {
            "getAcceptLanguages" => reply.value(json!([
                crate::platform::web_extension::manifest::ui_language(),
                "en"
            ])),
            "detectLanguage" => reply.value(json!({"isReliable": false, "languages": []})),
            "getMessage" => {
                let name = arg(&args, 0).as_str().unwrap_or("").to_string();
                let subs: Vec<String> = arg(&args, 1)
                    .as_array()
                    .map(|a| {
                        a.iter()
                            .map(|v| {
                                v.as_str()
                                    .map(String::from)
                                    .unwrap_or_else(|| v.to_string())
                            })
                            .collect()
                    })
                    .unwrap_or_default();
                reply.value(json!(context.web_extension.message(&name, &subs)));
            }
            _ => unsupported(api, reply),
        },
        "extension" => match call {
            "isAllowedIncognitoAccess" => {
                reply.value(json!(context.has_access_to_private_data.get()))
            }
            "isAllowedFileSchemeAccess" => reply.value(json!(false)),
            _ => unsupported(api, reply),
        },
        "tabs" => tabs(&context, call, args, caller, reply),
        "windows" => windows(&context, call, args, caller, reply),
        "action" | "browserAction" | "pageAction" => action(&context, call, args, caller, reply),
        "permissions" => permissions(&context, call, args, reply),
        "alarms" => alarms(&context, call, args, reply),
        "scripting" => scripting(&context, call, args, caller, reply),
        "declarativeNetRequest" => crate::extension_dnr::answer(&context, call, args, reply),
        "webNavigation" => match call {
            "getFrame" | "getAllFrames" => {
                let details = arg(&args, 0);
                let tab = details
                    .get("tabId")
                    .and_then(Value::as_i64)
                    .and_then(tab_by_number);
                let url = tab
                    .as_ref()
                    .and_then(|(_, t)| t.address())
                    .unwrap_or_default();
                let frame = json!({"frameId": 0, "parentFrameId": -1, "url": url, "errorOccurred": false, "documentLifecycle": "active", "frameType": "outermost_frame"});
                if call == "getFrame" {
                    reply.value(if tab.is_some() { frame } else { Value::Null });
                } else {
                    reply.value(if tab.is_some() {
                        json!([frame])
                    } else {
                        Value::Null
                    });
                }
            }
            _ => unsupported(api, reply),
        },
        "webRequest" => ok(reply),
        "cookies" => cookies(&context, call, args, reply),
        "contextMenus" | "menus" => menus(&context, call, args, reply),
        "commands" => match call {
            "getAll" => {
                let list: Vec<Value> = context
                    .web_extension
                    .manifest
                    .get("commands")
                    .and_then(Value::as_object)
                    .map(|m| {
                        m.iter()
                            .map(|(name, c)| json!({"name": name, "description": c.get("description").cloned().unwrap_or(json!("")), "shortcut": ""}))
                            .collect()
                    })
                    .unwrap_or_default();
                reply.value(Value::Array(list));
            }
            _ => unsupported(api, reply),
        },
        "idle" => match call {
            "queryState" => reply.value(json!("active")),
            "getAutoLockDelay" => reply.value(json!(0)),
            _ => ok(reply),
        },
        "management" => management(&context, call, reply),
        "tabGroups" => match call {
            "query" => reply.value(json!([])),
            _ => unsupported(api, reply),
        },
        "notifications" => notifications(&context, call, args, reply),
        "offscreen" => offscreen(&context, call, args, reply),
        "sidePanel" => match call {
            "getOptions" => reply.value(json!({"enabled": false})),
            "getPanelBehavior" => reply.value(json!({"openPanelOnActionClick": false})),
            "open" => reply.error("Search on Linux doesn't show extension side panels yet"),
            _ => ok(reply),
        },
        "omnibox" => ok(reply),
        "events" => ok(reply),
        "debug" => {
            let text = arg(&args, 0).as_str().unwrap_or("").to_string();
            eprintln!("Extension {}: {text}", context.web_extension.display_name());
            context.note_error(&text);
            crate::extensions::changed();
            ok(reply);
        }
        _ => unsupported(api, reply),
    }
}

fn unsupported(api: &str, reply: Reply) {
    reply.error(&format!("{api} isn't supported in Search on Linux yet"));
}

// MARK: - runtime

fn runtime(context: &Rc<Context>, call: &str, args: Value, caller: Caller, reply: Reply) {
    match call {
        "ready" => ok(reply),
        "getPlatformInfo" => {
            reply.value(json!({"os": "linux", "arch": "x86-64", "nacl_arch": "x86-64"}))
        }
        "sendMessage" => {
            let target = arg(&args, 0);
            let message = arg(&args, 1);
            if target
                .as_str()
                .is_some_and(|t| t != context.unique_identifier)
            {
                // To another extension: its onMessageExternal.
                let other = target
                    .as_str()
                    .and_then(|t| controller::shared().context(t));
                let Some(other) = other else {
                    reply.error("Could not establish connection. Receiving end does not exist.");
                    return;
                };
                let sender = sender_json(context, &caller);
                send_to_pages(
                    &other,
                    "runtime.onMessageExternal",
                    message,
                    sender,
                    &caller.frame,
                    reply,
                );
                return;
            }
            let sender = sender_json(context, &caller);
            send_to_pages(
                context,
                "runtime.onMessage",
                message,
                sender,
                &caller.frame,
                reply,
            );
        }
        "respond" => {
            let token = arg(&args, 0).as_u64().unwrap_or(0);
            let value = arg(&args, 1);
            let fine = arg(&args, 2).as_bool().unwrap_or(true);
            let error = arg(&args, 3).as_str().map(String::from);
            responded(
                token,
                if fine {
                    Ok(value)
                } else {
                    Err(error.unwrap_or_default())
                },
            );
            ok(reply);
        }
        "openOptionsPage" => match crate::extensions::open_options(&context.unique_identifier) {
            true => ok(reply),
            false => reply.error("Could not create an options page."),
        },
        "reload" => {
            ok(reply);
            let id = context.unique_identifier.clone();
            gtk::glib::idle_add_local_once(move || crate::extensions::reload(&id));
        }
        "requestUpdateCheck" => reply.value(json!({"status": "no_update"})),
        "setUninstallURL" => ok(reply),
        "restart" => ok(reply),
        "getContexts" => {
            let list: Vec<Value> = context
                .pages
                .borrow()
                .iter()
                .map(|p| {
                    let kind = match p.kind {
                        "background" => "BACKGROUND",
                        "popup" => "POPUP",
                        "offscreen" => "OFFSCREEN_DOCUMENT",
                        "sidepanel" => "SIDE_PANEL",
                        _ => "TAB",
                    };
                    json!({"contextType": kind, "documentUrl": p.view.uri().map(|u| u.to_string()).unwrap_or_default(),
                           "tabId": -1, "windowId": -1, "frameId": 0, "incognito": false,
                           "contextId": format!("{:p}", p.view.as_ptr()), "documentOrigin": context.base_url().trim_end_matches('/')})
                })
                .collect();
            reply.value(Value::Array(list));
        }
        "getPackageDirectoryEntry" => reply.error("getPackageDirectoryEntry isn't supported"),
        _ => unsupported(&format!("runtime.{call}"), reply),
    }
}

/// A message waiting for its first answer.
struct Pending {
    reply: Option<Reply>,
    /// How many places may still answer.
    waiting: usize,
    /// Whether any place had a listener at all.
    heard: bool,
}

fn new_pending(reply: Reply, waiting: usize) -> u64 {
    let token = NEXT_REPLY.with(|n| {
        let v = n.get();
        n.set(v + 1);
        v
    });
    PENDING.with(|p| {
        p.borrow_mut().insert(
            token,
            Pending {
                reply: Some(reply),
                waiting,
                heard: false,
            },
        );
    });
    // Chrome waits as long as the other end keeps the channel; five minutes
    // here, so a listener that never answers doesn't hold the call forever.
    gtk::glib::timeout_add_local_once(std::time::Duration::from_secs(300), move || {
        responded(token, Ok(Value::Null));
    });
    token
}

fn responded(token: u64, answer: Result<Value, String>) {
    let reply = PENDING.with(|p| {
        p.borrow_mut()
            .remove(&token)
            .and_then(|mut p| p.reply.take())
    });
    if let Some(reply) = reply {
        match answer {
            Ok(v) => reply.value(v),
            Err(e) => reply.error(&e),
        }
    }
}

/// One place told: whether it will answer.
fn place_said(token: u64, will_answer: bool) {
    let done = PENDING.with(|p| {
        let mut p = p.borrow_mut();
        let Some(pending) = p.get_mut(&token) else {
            return None;
        };
        if will_answer {
            pending.heard = true;
            return None;
        }
        pending.waiting = pending.waiting.saturating_sub(1);
        if pending.waiting == 0 && !pending.heard {
            return p.remove(&token);
        }
        None
    });
    if let Some(mut pending) = done {
        if let Some(reply) = pending.reply.take() {
            reply.error("Could not establish connection. Receiving end does not exist.");
        }
    }
}

fn delivery_js(event: &str, message: &Value, sender: &Value, token: u64, from: &str) -> String {
    format!(
        "(typeof {d} === 'function') ? ({d}({e}, {{message: {m}, sender: {s}, reply: {t}, from: {f}}}) ? 1 : 0) : 0",
        d = controller::DELIVERY,
        e = serde_json::to_string(event).unwrap_or_default(),
        m = message,
        s = sender,
        t = token,
        f = serde_json::to_string(from).unwrap_or_default(),
    )
}

fn deliver_counted(view: &webkit6::WebView, js: &str, world: Option<&str>, token: u64) {
    view.evaluate_javascript(
        js,
        world,
        None,
        None::<&gtk::gio::Cancellable>,
        move |result| {
            let will = result.ok().map(|v| v.to_int32() == 1).unwrap_or(false);
            place_said(token, will);
        },
    );
}

/// runtime.sendMessage: to every page of the extension but the sender.
fn send_to_pages(
    context: &Rc<Context>,
    event: &str,
    message: Value,
    sender: Value,
    from: &str,
    reply: Reply,
) {
    let pages = context.pages.borrow().clone();
    if pages.is_empty() {
        reply.error("Could not establish connection. Receiving end does not exist.");
        return;
    }
    let token = new_pending(reply, pages.len());
    let js = delivery_js(event, &message, &sender, token, from);
    for page in pages {
        deliver_counted(&page.view, &js, None, token);
    }
}

/// tabs.sendMessage: to the tab's content scripts of the extension.
fn send_to_tab(context: &Rc<Context>, tab: &TabRef, message: Value, sender: Value, reply: Reply) {
    let Some(view) = tab.built() else {
        reply.error("Could not establish connection. Receiving end does not exist.");
        return;
    };
    let token = new_pending(reply, 1);
    let js = delivery_js("runtime.onMessage", &message, &sender, token, "");
    let world = controller::shared().world(&context.unique_identifier);
    deliver_counted(&view, &js, Some(&world), token);
}

// MARK: - ports

/// One runtime.connect line: the opener, and the ends it reached.
struct Line {
    extension: String,
    opener: End,
    others: Vec<End>,
    native: Option<Rc<crate::platform::web_extension::MessagePort>>,
}

#[derive(Clone)]
struct End {
    view: webkit6::WebView,
    world: Option<String>,
    /// The key that end's runtime knows the port by.
    key: String,
}

fn end_of(caller: &Caller, context: &Context, key: &str) -> Option<End> {
    match &caller.owner {
        Owner::Tab(id) => {
            let (_, tab) = find_tab(id)?;
            Some(End {
                view: tab.built()?,
                world: Some(controller::shared().world(&context.unique_identifier)),
                key: key.to_string(),
            })
        }
        Owner::Page(view) => Some(End {
            view: view.clone(),
            world: None,
            key: key.to_string(),
        }),
        Owner::None => None,
    }
}

fn port_event(end: &End, kind: &str, value: &Value) {
    let js = format!(
        "if (typeof __searchExtensionPortEvent === 'function') __searchExtensionPortEvent({}, {}, {});",
        serde_json::to_string(&end.key).unwrap_or_default(),
        serde_json::to_string(kind).unwrap_or_default(),
        value
    );
    controller::run_js_in_world(&end.view, &js, end.world.as_deref());
}

fn open_port_at(end: &End, number: i64, name: &str, sender: &Value) {
    let js = format!(
        "if (typeof __searchExtensionPort === 'function') __searchExtensionPort({}, {}, {});",
        number,
        serde_json::to_string(name).unwrap_or_default(),
        sender
    );
    controller::run_js_in_world(&end.view, &js, end.world.as_deref());
}

fn ports(context: &Rc<Context>, call: &str, args: Value, caller: Caller, reply: Reply) {
    match call {
        "connect" => {
            let target = arg(&args, 0)
                .as_str()
                .unwrap_or(&context.unique_identifier)
                .to_string();
            let name = arg(&args, 1).as_str().unwrap_or("").to_string();
            let key = arg(&args, 3).as_str().unwrap_or("").to_string();
            let Some(opener) = end_of(&caller, context, &key) else {
                reply.error("Could not establish connection. Receiving end does not exist.");
                return;
            };
            let number = NEXT_PORT.with(|n| {
                let v = n.get();
                n.set(v + 1);
                v
            });
            // runtime.connectNative: a native host at the other end.
            if let Some(app) = name.strip_prefix("native:") {
                let to_page = opener.clone();
                let close_end = opener.clone();
                let port = crate::platform::web_extension::MessagePort::new(
                    app,
                    &context.unique_identifier,
                    move |message| port_event(&to_page, "message", message),
                    move || {
                        port_event(&close_end, "disconnect", &Value::Null);
                        PORTS.with(|p| p.borrow_mut().remove(&number));
                    },
                );
                if let Err(why) =
                    crate::extension_native::connect(port.clone(), &context.unique_identifier)
                {
                    reply.error(&why);
                    return;
                }
                PORTS.with(|p| {
                    p.borrow_mut().insert(
                        number,
                        Line {
                            extension: context.unique_identifier.clone(),
                            opener,
                            others: Vec::new(),
                            native: Some(port),
                        },
                    )
                });
                reply.value(json!(number));
                return;
            }
            let Some(other) = controller::shared().context(&target) else {
                reply.error("Could not establish connection. Receiving end does not exist.");
                return;
            };
            let sender = sender_json(context, &caller);
            // From a content script: the extension's pages. From a page: its
            // other pages.
            let others: Vec<End> = other
                .pages
                .borrow()
                .iter()
                .filter(|p| !matches!(&caller.owner, Owner::Page(v) if *v == p.view))
                .map(|p| End {
                    view: p.view.clone(),
                    world: None,
                    key: number.to_string(),
                })
                .collect();
            if others.is_empty() {
                reply.error("Could not establish connection. Receiving end does not exist.");
                return;
            }
            for end in &others {
                open_port_at(end, number, &name, &sender);
            }
            PORTS.with(|p| {
                p.borrow_mut().insert(
                    number,
                    Line {
                        extension: context.unique_identifier.clone(),
                        opener,
                        others,
                        native: None,
                    },
                )
            });
            reply.value(json!(number));
        }
        "connectTab" => {
            // tabs.connect: the tab's content scripts are the other end.
            let tab = arg(&args, 0).as_i64().and_then(tab_by_number);
            let name = arg(&args, 1).as_str().unwrap_or("").to_string();
            let key = arg(&args, 2).as_str().unwrap_or("").to_string();
            let (Some((_, tab)), Some(opener)) = (tab, end_of(&caller, context, &key)) else {
                reply.error("Could not establish connection. Receiving end does not exist.");
                return;
            };
            let Some(view) = tab.built() else {
                reply.error("Could not establish connection. Receiving end does not exist.");
                return;
            };
            let number = NEXT_PORT.with(|n| {
                let v = n.get();
                n.set(v + 1);
                v
            });
            let end = End {
                view,
                world: Some(controller::shared().world(&context.unique_identifier)),
                key: number.to_string(),
            };
            let sender = json!({"id": context.unique_identifier, "origin": context.base_url().trim_end_matches('/')});
            open_port_at(&end, number, &name, &sender);
            PORTS.with(|p| {
                p.borrow_mut().insert(
                    number,
                    Line {
                        extension: context.unique_identifier.clone(),
                        opener,
                        others: vec![end],
                        native: None,
                    },
                )
            });
            reply.value(json!(number));
        }
        "post" => {
            let number = arg(&args, 0).as_i64().unwrap_or(0);
            let value = arg(&args, 1);
            let from_view = match &caller.owner {
                Owner::Page(v) => Some(v.clone()),
                Owner::Tab(id) => find_tab(id).and_then(|(_, t)| t.built()),
                Owner::None => None,
            };
            let line = PORTS.with(|p| {
                p.borrow().get(&number).map(|l| {
                    (
                        l.opener.clone(),
                        l.others.clone(),
                        l.native.clone(),
                        l.extension.clone(),
                    )
                })
            });
            let Some((opener, others, native, extension)) = line else {
                reply.error("Attempting to use a disconnected port object");
                return;
            };
            if extension != context.unique_identifier {
                reply.error("That port isn't this extension's");
                return;
            }
            if let Some(port) = native {
                port.received(&value);
            } else if from_view.as_ref() == Some(&opener.view) {
                for end in &others {
                    port_event(end, "message", &value);
                }
            } else {
                port_event(&opener, "message", &value);
            }
            ok(reply);
        }
        "disconnect" => {
            let number = arg(&args, 0).as_i64().unwrap_or(0);
            let line = PORTS.with(|p| p.borrow_mut().remove(&number));
            if let Some(line) = line {
                if let Some(port) = line.native {
                    port.did_disconnect();
                }
                let from_view = match &caller.owner {
                    Owner::Page(v) => Some(v.clone()),
                    Owner::Tab(id) => find_tab(id).and_then(|(_, t)| t.built()),
                    Owner::None => None,
                };
                if from_view.as_ref() != Some(&line.opener.view) {
                    port_event(&line.opener, "disconnect", &Value::Null);
                }
                for end in &line.others {
                    if from_view.as_ref() != Some(&end.view) {
                        port_event(end, "disconnect", &Value::Null);
                    }
                }
            }
            ok(reply);
        }
        _ => unsupported(&format!("ports.{call}"), reply),
    }
}

/// An extension unloaded: its lines closed.
pub fn forget(id: &str) {
    let gone: Vec<Line> = PORTS.with(|p| {
        let mut p = p.borrow_mut();
        let numbers: Vec<i64> = p
            .iter()
            .filter(|(_, l)| l.extension == id)
            .map(|(n, _)| *n)
            .collect();
        numbers.into_iter().filter_map(|n| p.remove(&n)).collect()
    });
    for line in gone {
        if let Some(port) = line.native {
            port.did_disconnect();
        }
    }
    ALARMS.with(|a| {
        let mut a = a.borrow_mut();
        let keys: Vec<(String, String)> = a.keys().filter(|(e, _)| e == id).cloned().collect();
        for k in keys {
            if let Some(source) = a.remove(&k) {
                source.remove();
            }
        }
    });
    MENUS.with(|m| m.borrow_mut().remove(id));
    STORAGE_ACCESS.with(|levels| {
        levels.borrow_mut().remove(id);
    });
}

// MARK: - native messaging

fn native(context: &Rc<Context>, call: &str, args: Value, reply: Reply) {
    if call != "send" {
        unsupported(&format!("native.{call}"), reply);
        return;
    }
    let app = arg(&args, 0).as_str().unwrap_or("").to_string();
    let message = arg(&args, 1);
    // Upstream's shim asks the browser itself as the "search" app.
    if app == "search" {
        shim_answer(context, message, reply);
        return;
    }
    let answered: Rc<RefCell<Option<Reply>>> = Rc::new(RefCell::new(Some(reply)));
    let first = answered.clone();
    let closed = answered.clone();
    let port_slot: Rc<RefCell<Option<Rc<crate::platform::web_extension::MessagePort>>>> =
        Rc::new(RefCell::new(None));
    let slot = port_slot.clone();
    let port = crate::platform::web_extension::MessagePort::new(
        &app,
        &context.unique_identifier,
        move |message| {
            if let Some(reply) = first.borrow_mut().take() {
                reply.value(message.clone());
            }
            if let Some(port) = slot.borrow_mut().take() {
                port.disconnect();
            }
        },
        move || {
            if let Some(reply) = closed.borrow_mut().take() {
                reply.error("Native host has exited.");
            }
        },
    );
    *port_slot.borrow_mut() = Some(port.clone());
    if let Err(why) = crate::extension_native::connect(port.clone(), &context.unique_identifier) {
        if let Some(reply) = answered.borrow_mut().take() {
            reply.error(&why);
        }
        return;
    }
    port.received(&message);
}

/// What upstream's shim asks of "search": the namespaces WebKit lacks. Of
/// those, Search on Linux answers what has a home here.
fn shim_answer(context: &Rc<Context>, message: Value, reply: Reply) {
    let api = message
        .get("api")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string();
    let args = message.get("args").cloned().unwrap_or(json!([]));
    let wrap = |v: Value| json!({"value": v});
    match api.as_str() {
        "management.getSelf" => reply.value(wrap(self_info(context))),
        "power.requestKeepAwake" | "power.releaseKeepAwake" => reply.value(wrap(Value::Null)),
        "idle.queryState" => reply.value(wrap(json!("active"))),
        "tabGroups.query" => reply.value(wrap(json!([]))),
        "sessions.getRecentlyClosed" | "sessions.getDevices" | "topSites.get" => {
            reply.value(wrap(json!([])))
        }
        "downloads.search" | "history.search" | "bookmarks.search" | "bookmarks.getRecent" => {
            reply.value(wrap(json!([])))
        }
        "bookmarks.getTree" => reply.value(wrap(json!([{"id": "0", "title": "", "children": []}]))),
        // desktopCapture.chooseDesktopMedia from the worker: a stream id for
        // one of its pages to hand to getUserMedia (ExtensionCapture).
        "capture.grant" => {
            let context = context.clone();
            gtk::glib::MainContext::default().spawn_local(async move {
                let token = crate::extension_capture::grant(context).await;
                reply.value(json!({"value": token}));
            });
        }
        "offscreen.hasDocument" => reply.value(wrap(json!(
            context.pages.borrow().iter().any(|p| p.kind == "offscreen")
        ))),
        _ => {
            let _ = args;
            reply.value(json!({"error": format!("{api} isn't supported in Search on Linux yet")}));
        }
    }
}

fn self_info(context: &Context) -> Value {
    let e = &context.web_extension;
    json!({
        "id": context.unique_identifier,
        "name": e.display_name(),
        "shortName": e.display_short_name(),
        "description": e.display_description(),
        "version": e.version(),
        "versionName": e.display_version(),
        "mayDisable": true,
        "enabled": true,
        "type": "extension",
        "installType": "normal",
        "offlineEnabled": false,
        "optionsUrl": e.options_page().map(|p| context.url_for(&p)).unwrap_or_default(),
        "permissions": context.permissions.borrow().granted_names().into_iter().collect::<Vec<_>>(),
        "hostPermissions": context.granted_permission_match_patterns(),
        "icons": [],
    })
}

fn management(context: &Rc<Context>, call: &str, reply: Reply) {
    match call {
        "getSelf" => reply.value(self_info(context)),
        "getAll" => {
            let list: Vec<Value> = controller::shared()
                .loaded()
                .iter()
                .map(|c| self_info(c))
                .collect();
            reply.value(Value::Array(list));
        }
        "uninstallSelf" => {
            ok(reply);
            let id = context.unique_identifier.clone();
            gtk::glib::idle_add_local_once(move || crate::extensions::remove(&id));
        }
        _ => unsupported(&format!("management.{call}"), reply),
    }
}

// MARK: - storage

fn storage_call(context: &Rc<Context>, call: &str, args: Value, caller: Caller, reply: Reply) {
    let (area_name, method) = call.split_once('.').unwrap_or((call, ""));
    let Some(area) = Area::named(area_name) else {
        unsupported(&format!("storage.{call}"), reply);
        return;
    };
    let id = &context.unique_identifier;
    let untrusted = !matches!(caller.owner, Owner::Page(_));
    if method == "setAccessLevel" && untrusted {
        reply.error("Context cannot set the storage access level");
        return;
    }
    if untrusted && !storage_open(id, area) {
        reply.error("Access to storage is not allowed from this context.");
        return;
    }
    let keys_of = |v: &Value| -> Vec<String> {
        match v {
            Value::String(s) => vec![s.clone()],
            Value::Array(a) => a
                .iter()
                .filter_map(|k| k.as_str().map(String::from))
                .collect(),
            _ => Vec::new(),
        }
    };
    let changed = |changes: storage::Changes| {
        if changes.is_empty() {
            return;
        }
        let payload = json!([Value::Object(changes.clone()), area.name()]);
        let only = json!([Value::Object(changes)]);
        for c in [context.clone()] {
            controller::shared().deliver(&c.unique_identifier, "storage.onChanged", &payload);
            controller::shared().deliver(
                &c.unique_identifier,
                &format!("storage.{}.onChanged", area.name()),
                &only,
            );
            if !storage_open(&c.unique_identifier, area) {
                continue;
            }
            for browser in browsers() {
                for tab in browser.tabs.borrow().iter() {
                    if let Some(view) = tab.built() {
                        let world = controller::shared().world(&c.unique_identifier);
                        let js = format!(
                            "if (typeof {d} === 'function') {{ {d}('storage.onChanged', {p}); {d}({e}, {o}); }}",
                            d = controller::DELIVERY,
                            p = payload,
                            e = serde_json::to_string(&format!(
                                "storage.{}.onChanged",
                                area.name()
                            ))
                            .unwrap_or_default(),
                            o = only
                        );
                        controller::run_js_in_world(&view, &js, Some(&world));
                    }
                }
            }
        }
    };
    match method {
        "get" => {
            let keys = arg(&args, 0);
            let keys = if keys.is_null() { None } else { Some(&keys) };
            reply.value(Value::Object(storage::get(id, area, keys)));
        }
        "getKeys" => {
            let all = storage::get(id, area, None);
            reply.value(json!(all.keys().cloned().collect::<Vec<_>>()));
        }
        "getBytesInUse" => {
            let keys = arg(&args, 0);
            let list = keys_of(&keys);
            let keys = if keys.is_null() {
                None
            } else {
                Some(list.as_slice())
            };
            reply.value(json!(storage::bytes_in_use(id, area, keys)));
        }
        "set" => {
            if area == Area::Managed {
                reply.error("This is a read-only store.");
                return;
            }
            let values = arg(&args, 0);
            let Some(values) = values.as_object() else {
                reply.error("storage.set wants an object");
                return;
            };
            match storage::set(id, area, values) {
                Ok(changes) => {
                    ok(reply);
                    changed(changes);
                }
                Err(e) => reply.error(&e),
            }
        }
        "remove" => match storage::remove(id, area, &keys_of(&arg(&args, 0))) {
            Ok(changes) => {
                ok(reply);
                changed(changes);
            }
            Err(e) => reply.error(&e),
        },
        "clear" => match storage::clear(id, area) {
            Ok(changes) => {
                ok(reply);
                changed(changes);
            }
            Err(e) => reply.error(&e),
        },
        "setAccessLevel" => {
            let options = arg(&args, 0);
            let level = options.get("accessLevel").and_then(Value::as_str);
            match level {
                Some("TRUSTED_CONTEXTS") => match set_storage_open(id, area, false) {
                    Ok(()) => ok(reply),
                    Err(error) => reply.error(&error),
                },
                Some("TRUSTED_AND_UNTRUSTED_CONTEXTS") => match set_storage_open(id, area, true) {
                    Ok(()) => ok(reply),
                    Err(error) => reply.error(&error),
                },
                _ => reply.error("Invalid storage access level"),
            }
        }
        _ => unsupported(&format!("storage.{call}"), reply),
    }
}

thread_local! {
    static STORAGE_ACCESS: RefCell<HashMap<String, Result<HashMap<Area, bool>, String>>> = RefCell::new(HashMap::new());
}

fn storage_open(id: &str, area: Area) -> bool {
    STORAGE_ACCESS.with(|levels| {
        let mut levels = levels.borrow_mut();
        levels
            .entry(id.to_string())
            .or_insert_with(|| storage::read_access_levels(id))
            .as_ref()
            .map(|areas| areas.get(&area).copied().unwrap_or(area != Area::Session))
            .unwrap_or(false)
    })
}

fn set_storage_open(id: &str, area: Area, open: bool) -> Result<(), String> {
    STORAGE_ACCESS.with(|levels| {
        let mut levels = levels.borrow_mut();
        let mut next = levels
            .entry(id.to_string())
            .or_insert_with(|| storage::read_access_levels(id))
            .clone()?;
        next.insert(area, open);
        if let Err(error) = storage::write_access_levels(id, &next) {
            levels.remove(id);
            return Err(error);
        }
        levels.insert(id.to_string(), Ok(next));
        Ok(())
    })
}

// MARK: - tabs

fn query_matches(
    context: &Context,
    browser: &BrowserRef,
    tab: &TabRef,
    q: &Value,
    caller_window: Option<i64>,
) -> bool {
    let active = browser.active().is_some_and(|a| a.id == tab.id);
    let window = window_number(browser);
    let front = front_browser().is_some_and(|b| Rc::ptr_eq(&b, browser));
    let check_bool = |key: &str, have: bool| {
        q.get(key)
            .and_then(Value::as_bool)
            .is_none_or(|want| want == have)
    };
    if !check_bool("active", active)
        || !check_bool("highlighted", active)
        || !check_bool("pinned", tab.pin.borrow().is_some())
        || !check_bool("audible", tab.noisy.get())
        || !check_bool("muted", tab.muted.get())
        || !check_bool("discarded", tab.built().is_none())
        || !check_bool(
            "currentWindow",
            Some(window) == caller_window.or_else(|| front_browser().map(|b| window_number(&b))),
        )
        || !check_bool("lastFocusedWindow", front)
    {
        return false;
    }
    if let Some(id) = q.get("windowId").and_then(Value::as_i64) {
        // -2 is WINDOW_ID_CURRENT.
        let want = if id == -2 {
            caller_window.unwrap_or(window)
        } else {
            id
        };
        if want != window {
            return false;
        }
    }
    if let Some(index) = q.get("index").and_then(Value::as_u64) {
        if browser.index(&tab.id) != Some(index as usize) {
            return false;
        }
    }
    if let Some(status) = q.get("status").and_then(Value::as_str) {
        let have = if tab.loading.get() {
            "loading"
        } else {
            "complete"
        };
        if status != have {
            return false;
        }
    }
    if q.get("url").is_some_and(|u| !u.is_null()) {
        let patterns: Vec<String> = match q.get("url") {
            Some(Value::String(s)) => vec![s.clone()],
            Some(Value::Array(a)) => a
                .iter()
                .filter_map(|v| v.as_str().map(String::from))
                .collect(),
            _ => Vec::new(),
        };
        let url = tab.address().unwrap_or_default();
        if !may_see(context, Some(&url)) {
            return false;
        }
        if !patterns
            .iter()
            .any(|p| MatchPattern::parse(p).is_some_and(|m| m.matches_url(&url)))
        {
            return false;
        }
    }
    if let Some(title) = q.get("title").and_then(Value::as_str) {
        if !may_see(context, tab.address().as_deref()) || !glob(title, &tab.title()) {
            return false;
        }
    }
    true
}

/// tabs.query's title: `*` matches anything.
fn glob(pattern: &str, text: &str) -> bool {
    let parts: Vec<&str> = pattern.split('*').collect();
    if parts.len() == 1 {
        return pattern == text;
    }
    let mut at = 0;
    for (i, part) in parts.iter().enumerate() {
        if part.is_empty() {
            continue;
        }
        match text[at..].find(part) {
            Some(found) if i > 0 || found == 0 => at += found + part.len(),
            _ => return false,
        }
    }
    parts.last().is_some_and(|l| l.is_empty()) || text.ends_with(parts.last().unwrap_or(&""))
}

fn caller_window(caller: &Caller) -> Option<i64> {
    caller_tab(caller).map(|(b, _)| window_number(&b))
}

fn tab_from_args(args: &Value, at: usize, caller: &Caller) -> Option<(BrowserRef, TabRef)> {
    match args.get(at).and_then(Value::as_i64) {
        Some(n) => tab_by_number(n),
        None => caller_tab(caller).or_else(|| {
            let b = front_browser()?;
            let t = b.active()?;
            Some((b, t))
        }),
    }
}

fn may_open(url: &str) -> bool {
    let lower = url.to_lowercase();
    !(lower.starts_with("javascript:")
        || lower.starts_with("file:")
        || lower.starts_with("data:text/html"))
}

fn tabs(context: &Rc<Context>, call: &str, args: Value, caller: Caller, reply: Reply) {
    match call {
        "get" => match arg(&args, 0).as_i64().and_then(tab_by_number) {
            Some((b, t)) => reply.value(tab_json(context, &b, &t)),
            None => reply.error(&format!("No tab with id: {}.", arg(&args, 0))),
        },
        "getCurrent" => match caller_tab(&caller) {
            Some((b, t)) => reply.value(tab_json(context, &b, &t)),
            None => reply.value(Value::Null),
        },
        "query" => {
            let q = arg(&args, 0);
            let window = caller_window(&caller);
            let mut out = Vec::new();
            for browser in browsers() {
                for tab in browser.tabs.borrow().iter() {
                    if tab.shy && !context.has_access_to_private_data.get() {
                        continue;
                    }
                    if query_matches(context, &browser, tab, &q, window) {
                        out.push(tab_json(context, &browser, tab));
                    }
                }
            }
            reply.value(Value::Array(out));
        }
        "create" => {
            let props = arg(&args, 0);
            let browser = props
                .get("windowId")
                .and_then(Value::as_i64)
                .and_then(browser_by_number)
                .or_else(front_browser);
            let Some(browser) = browser else {
                reply.error("No window to open a tab in");
                return;
            };
            let url = props.get("url").and_then(Value::as_str).map(|u| {
                if u.contains(':') {
                    u.to_string()
                } else {
                    context.url_for(u)
                }
            });
            if url.as_deref().is_some_and(|u| !may_open(u)) {
                reply.error("Cannot navigate to that address");
                return;
            }
            let behind = props.get("active").and_then(Value::as_bool) == Some(false);
            let tab = browser.open(url.as_deref(), behind);
            reply.value(tab_json(context, &browser, &tab));
        }
        "duplicate" => match arg(&args, 0).as_i64().and_then(tab_by_number) {
            Some((b, t)) => {
                let made = b.open(t.address().as_deref(), false);
                reply.value(tab_json(context, &b, &made));
            }
            None => reply.error("No tab with that id"),
        },
        "update" => {
            // update(tabId?, props)
            let (target, props) = if args.get(0).is_some_and(Value::is_object) {
                (tab_from_args(&json!([]), 0, &caller), arg(&args, 0))
            } else {
                (tab_from_args(&args, 0, &caller), arg(&args, 1))
            };
            let Some((browser, tab)) = target else {
                reply.error("No tab with that id");
                return;
            };
            if let Some(url) = props.get("url").and_then(Value::as_str) {
                let url = if url.contains(':') {
                    url.to_string()
                } else {
                    context.url_for(url)
                };
                if !may_open(&url) {
                    reply.error("Cannot navigate to that address");
                    return;
                }
                tab.go(&url);
            }
            if props.get("active").and_then(Value::as_bool) == Some(true)
                || props.get("highlighted").and_then(Value::as_bool) == Some(true)
            {
                browser.select(&tab.id);
            }
            if let Some(muted) = props.get("muted").and_then(Value::as_bool) {
                tab.set_muted(muted);
            }
            if let Some(pinned) = props.get("pinned").and_then(Value::as_bool) {
                if pinned != tab.pin.borrow().is_some() {
                    if pinned {
                        browser.pin(&tab, true);
                    }
                }
            }
            reply.value(tab_json(context, &browser, &tab));
        }
        "remove" => {
            let numbers: Vec<i64> = match arg(&args, 0) {
                Value::Array(a) => a.iter().filter_map(Value::as_i64).collect(),
                v => v.as_i64().into_iter().collect(),
            };
            for n in numbers {
                if let Some((b, t)) = tab_by_number(n) {
                    b.close(&t.id);
                }
            }
            ok(reply);
        }
        "reload" => {
            if let Some((_, t)) = tab_from_args(&args, 0, &caller) {
                t.reload();
            }
            ok(reply);
        }
        "goBack" | "goForward" => {
            if let Some(view) = tab_from_args(&args, 0, &caller).and_then(|(_, t)| t.built()) {
                if call == "goBack" {
                    view.go_back();
                } else {
                    view.go_forward();
                }
            }
            ok(reply);
        }
        "sendMessage" => {
            let Some((_, tab)) = arg(&args, 0).as_i64().and_then(tab_by_number) else {
                reply.error("Could not establish connection. Receiving end does not exist.");
                return;
            };
            let sender = json!({"id": context.unique_identifier, "origin": context.base_url().trim_end_matches('/')});
            send_to_tab(context, &tab, arg(&args, 1), sender, reply);
        }
        "connect" => reply.error("tabs.connect: use the port the runtime returns"),
        "captureVisibleTab" => capture(context, args, reply),
        "detectLanguage" => reply.value(json!("und")),
        "getZoom" => {
            let zoom = tab_from_args(&args, 0, &caller)
                .and_then(|(_, t)| t.built())
                .map(|v| v.zoom_level())
                .unwrap_or(1.0);
            reply.value(json!(zoom));
        }
        "setZoom" => {
            let (target, factor) = if args.get(1).is_some() {
                (tab_from_args(&args, 0, &caller), arg(&args, 1).as_f64())
            } else {
                (
                    tab_from_args(&json!([]), 0, &caller),
                    arg(&args, 0).as_f64(),
                )
            };
            if let (Some(view), Some(f)) = (target.and_then(|(_, t)| t.built()), factor) {
                view.set_zoom_level(if f <= 0.0 { 1.0 } else { f });
            }
            ok(reply);
        }
        "getZoomSettings" => reply
            .value(json!({"mode": "automatic", "scope": "per-origin", "defaultZoomFactor": 1.0})),
        "setZoomSettings" | "discard" | "highlight" | "move" | "ungroup" => ok(reply),
        "group" => reply.value(json!(-1)),
        "executeScript" | "insertCSS" | "removeCSS" => {
            // MV2's: (tabId?, details) with code or file.
            let (target, details) = if args.get(0).is_some_and(Value::is_object) {
                (tab_from_args(&json!([]), 0, &caller), arg(&args, 0))
            } else {
                (tab_from_args(&args, 0, &caller), arg(&args, 1))
            };
            let Some((_, tab)) = target else {
                reply.error("No tab with that id");
                return;
            };
            let mut injection = json!({"target": {"tabId": tab_number(&tab.id), "allFrames": details.get("allFrames").cloned().unwrap_or(json!(false))}});
            if let Some(code) = details.get("code") {
                injection[if call == "executeScript" {
                    "code"
                } else {
                    "css"
                }] = code.clone();
            }
            if let Some(file) = details.get("file").and_then(Value::as_str) {
                injection["files"] = json!([file]);
            }
            let scripting_call = call;
            if scripting_call == "executeScript" {
                execute(context, injection, caller, reply, true);
            } else {
                css(context, scripting_call, injection, reply);
            }
        }
        _ => unsupported(&format!("tabs.{call}"), reply),
    }
}

fn capture(context: &Rc<Context>, args: Value, reply: Reply) {
    let browser = arg(&args, 0)
        .as_i64()
        .and_then(browser_by_number)
        .or_else(front_browser);
    let Some(tab) = browser.and_then(|b| b.active()) else {
        reply.error("No tab to capture");
        return;
    };
    // Chrome's rule: host access to the page, or activeTab after a press.
    let url = tab.address().unwrap_or_default();
    if !context.has_access(&url) {
        reply.error("Either the '<all_urls>' or 'activeTab' permission is required.");
        return;
    }
    let Some(view) = tab.built() else {
        reply.error("No tab to capture");
        return;
    };
    let options = if args.get(0).is_some_and(Value::is_object) {
        arg(&args, 0)
    } else {
        arg(&args, 1)
    };
    let jpeg = options.get("format").and_then(Value::as_str) == Some("jpeg");
    view.snapshot(
        webkit6::SnapshotRegion::Visible,
        webkit6::SnapshotOptions::NONE,
        None::<&gtk::gio::Cancellable>,
        move |shot| match shot {
            Ok(texture) => {
                let bytes = texture.save_to_png_bytes();
                let data = gtk::glib::base64_encode(&bytes);
                let _ = jpeg; // PNG either way: GDK saves PNG and TIFF only.
                reply.value(json!(format!("data:image/png;base64,{data}")));
            }
            Err(e) => reply.error(&format!("Couldn't capture the tab: {e}")),
        },
    );
}

// MARK: - windows

fn windows(context: &Rc<Context>, call: &str, args: Value, caller: Caller, reply: Reply) {
    let populate = |at: usize| {
        arg(&args, at)
            .get("populate")
            .and_then(Value::as_bool)
            .unwrap_or(false)
    };
    match call {
        "get" => match arg(&args, 0)
            .as_i64()
            .and_then(|n| {
                if n == -2 {
                    caller_window(&caller).or_else(|| front_browser().map(|b| window_number(&b)))
                } else {
                    Some(n)
                }
            })
            .and_then(browser_by_number)
        {
            Some(b) => reply.value(window_json(context, &b, populate(1))),
            None => reply.error(&format!("No window with id: {}.", arg(&args, 0))),
        },
        "getCurrent" => {
            let b = caller_tab(&caller).map(|(b, _)| b).or_else(front_browser);
            match b {
                Some(b) => reply.value(window_json(context, &b, populate(0))),
                None => reply.error("No current window"),
            }
        }
        "getLastFocused" => match front_browser() {
            Some(b) => reply.value(window_json(context, &b, populate(0))),
            None => reply.error("No last-focused window"),
        },
        "getAll" => {
            let list: Vec<Value> = browsers()
                .iter()
                .map(|b| window_json(context, b, populate(0)))
                .collect();
            reply.value(Value::Array(list));
        }
        "create" => {
            // A new window is a new tab in the front one: Search keeps its
            // windows for spaces, and popups from extensions open as tabs.
            let props = arg(&args, 0);
            let url = match props.get("url") {
                Some(Value::String(s)) => Some(s.clone()),
                Some(Value::Array(a)) => a.first().and_then(|v| v.as_str()).map(String::from),
                _ => None,
            }
            .map(|u| {
                if u.contains(':') {
                    u
                } else {
                    context.url_for(&u)
                }
            });
            let Some(browser) = front_browser() else {
                reply.error("No window");
                return;
            };
            if url.as_deref().is_some_and(|u| !may_open(u)) {
                reply.error("Cannot navigate to that address");
                return;
            }
            let tab = browser.open(
                url.as_deref(),
                props.get("focused").and_then(Value::as_bool) == Some(false),
            );
            let mut out = window_json(context, &browser, false);
            out["tabs"] = json!([tab_json(context, &browser, &tab)]);
            reply.value(out);
        }
        "update" => {
            let b = arg(&args, 0).as_i64().and_then(browser_by_number);
            if let Some(b) = &b {
                if arg(&args, 1).get("focused").and_then(Value::as_bool) == Some(true) {
                    if let Some(w) = crate::windows::all()
                        .into_iter()
                        .find(|w| Rc::ptr_eq(&w.browser, b))
                    {
                        w.window.present();
                    }
                }
            }
            match b {
                Some(b) => reply.value(window_json(context, &b, false)),
                None => reply.error("No window with that id"),
            }
        }
        "remove" => {
            if let Some(b) = arg(&args, 0).as_i64().and_then(browser_by_number) {
                if let Some(w) = crate::windows::all()
                    .into_iter()
                    .find(|w| Rc::ptr_eq(&w.browser, &b))
                {
                    w.window.close();
                }
            }
            ok(reply);
        }
        _ => unsupported(&format!("windows.{call}"), reply),
    }
}

/// The window in front changed: windows.onFocusChanged.
pub fn focus_changed() {
    let now = front_browser().map(|b| window_number(&b)).unwrap_or(-1);
    if FOCUSED.with(|f| f.replace(now)) == now {
        return;
    }
    for c in controller::shared().loaded() {
        controller::shared().deliver(
            &c.unique_identifier,
            "windows.onFocusChanged",
            &json!([now]),
        );
    }
}

// MARK: - the action

fn action_tab(args: &Value, at: usize) -> Option<String> {
    args.get(at)
        .and_then(|d| d.get("tabId"))
        .and_then(Value::as_i64)
        .and_then(tab_id)
}

fn action(context: &Rc<Context>, call: &str, args: Value, _caller: Caller, reply: Reply) {
    let details = arg(&args, 0);
    let tab = action_tab(&args, 0);
    let tab = tab.as_deref();
    let state = context.action_state(tab);
    let colour = |v: &Value| -> Option<String> {
        match v {
            Value::String(s) => Some(s.clone()),
            Value::Array(a) if a.len() >= 3 => Some(format!(
                "rgba({},{},{},{})",
                a[0].as_u64().unwrap_or(0),
                a[1].as_u64().unwrap_or(0),
                a[2].as_u64().unwrap_or(0),
                a.get(3).and_then(Value::as_f64).unwrap_or(255.0) / 255.0
            )),
            _ => None,
        }
    };
    let mut changed = true;
    match call {
        "setTitle" => context.set_action(tab, |a| {
            a.title = details
                .get("title")
                .and_then(Value::as_str)
                .map(String::from)
        }),
        "setBadgeText" => context.set_action(tab, |a| {
            a.badge_text = details
                .get("text")
                .and_then(Value::as_str)
                .map(String::from)
        }),
        "setBadgeBackgroundColor" => {
            let c = details.get("color").and_then(colour);
            context.set_action(tab, |a| a.badge_colour = c);
        }
        "setBadgeTextColor" => {}
        "setPopup" => context.set_action(tab, |a| {
            a.popup = details
                .get("popup")
                .and_then(Value::as_str)
                .map(String::from)
        }),
        "setIcon" => {
            let path = match details.get("path") {
                Some(Value::String(s)) => Some(s.clone()),
                Some(Value::Object(m)) => best_icon(m),
                _ => None,
            };
            if path.is_some() {
                context.set_action(tab, |a| a.icon = path);
            } else if let Some(Value::Object(m)) = details.get("imageData") {
                // ImageData by size, written to the extension's own data as a PNG.
                if let Some(file) =
                    crate::extensions::image_data_icon(&context.unique_identifier, m)
                {
                    context.set_action(tab, |a| a.icon = Some(file));
                }
            }
        }
        "enable" | "disable" => {
            let tab = args.get(0).and_then(Value::as_i64).and_then(tab_id);
            context.set_action(tab.as_deref(), |a| a.enabled = Some(call == "enable"));
        }
        _ => changed = false,
    }
    if changed {
        crate::extensions::buttons_changed();
        ok(reply);
        return;
    }
    match call {
        "getTitle" => reply.value(json!(context.action_title(tab))),
        "getBadgeText" => reply.value(json!(state.badge_text.unwrap_or_default())),
        "getBadgeBackgroundColor" => reply.value(json!([0, 0, 0, 0])),
        "getBadgeTextColor" => reply.value(json!([255, 255, 255, 255])),
        "getPopup" => reply.value(json!(
            context
                .popup_path(tab)
                .map(|p| context.url_for(&p))
                .unwrap_or_default()
        )),
        "isEnabled" => reply.value(json!(state.enabled.unwrap_or(true))),
        "getUserSettings" => reply.value(
            json!({"isOnToolbar": crate::extensions::is_pinned(&context.unique_identifier)}),
        ),
        "openPopup" => {
            if crate::extensions::open_popup(&context.unique_identifier) {
                ok(reply);
            } else {
                reply.error("Could not find an active browser window.");
            }
        }
        _ => unsupported(&format!("action.{call}"), reply),
    }
}

/// The path of the largest icon at most 32 points, or the largest.
fn best_icon(m: &Map<String, Value>) -> Option<String> {
    let mut sizes: Vec<(u32, String)> = m
        .iter()
        .filter_map(|(k, v)| Some((k.parse().ok()?, v.as_str()?.to_string())))
        .collect();
    sizes.sort();
    sizes
        .iter()
        .rev()
        .find(|(s, _)| *s <= 32)
        .or(sizes.last())
        .map(|(_, p)| p.clone())
}

// MARK: - permissions

fn permissions(context: &Rc<Context>, call: &str, args: Value, reply: Reply) {
    let asked = arg(&args, 0);
    let names: Vec<String> = asked
        .get("permissions")
        .and_then(Value::as_array)
        .map(|a| {
            a.iter()
                .filter_map(|v| v.as_str().map(String::from))
                .collect()
        })
        .unwrap_or_default();
    let origins: Vec<String> = asked
        .get("origins")
        .and_then(Value::as_array)
        .map(|a| {
            a.iter()
                .filter_map(|v| v.as_str().map(String::from))
                .collect()
        })
        .unwrap_or_default();
    match call {
        "getAll" => reply.value(json!({
            "permissions": context.permissions.borrow().granted_names().into_iter().collect::<Vec<_>>(),
            "origins": context.granted_permission_match_patterns(),
        })),
        "contains" => {
            let all = names.iter().all(|n| context.has_permission(n))
                && origins.iter().all(|o| {
                    let granted = context.current_permission_match_patterns();
                    MatchPattern::parse(o).is_some_and(|want| granted.iter().any(|g| g.matches_pattern(&want)))
                });
            reply.value(json!(all));
        }
        "request" => {
            // Only what the manifest lists as optional may be asked for.
            let optional = context.web_extension.optional_permissions();
            let optional_hosts = context.web_extension.optional_match_patterns();
            let required = context.web_extension.requested_permissions();
            let required_hosts = context.web_extension.requested_match_patterns();
            let allowed = names.iter().all(|n| optional.contains(n) || required.contains(n))
                && origins.iter().all(|o| optional_hosts.contains(o) || required_hosts.contains(o) || optional_hosts.iter().any(|h| h == "<all_urls>"));
            if !allowed {
                reply.error("Only permissions specified in the manifest may be requested.");
                return;
            }
            let id = context.unique_identifier.clone();
            let c = context.clone();
            let (asked_names, asked_origins) = (names.clone(), origins.clone());
            crate::extensions::ask_more(&id, &asked_names, &asked_origins, move |granted| {
                if granted {
                    use crate::platform::web_extension::PermissionStatus;
                    for n in &names {
                        c.set_permission_status(n, PermissionStatus::GrantedExplicitly, None);
                    }
                    for o in &origins {
                        c.set_permission_match_pattern_status(o, PermissionStatus::GrantedExplicitly, None);
                    }
                    crate::extensions::save_grants(&c);
                    controller::shared().deliver(&c.unique_identifier, "permissions.onAdded", &json!([{"permissions": names, "origins": origins}]));
                }
                reply.value(json!(granted));
            });
        }
        "remove" => {
            use crate::platform::web_extension::PermissionStatus;
            for n in &names {
                context.set_permission_status(n, PermissionStatus::Unknown, None);
            }
            for o in &origins {
                context.set_permission_match_pattern_status(o, PermissionStatus::Unknown, None);
            }
            crate::extensions::save_grants(context);
            controller::shared().deliver(&context.unique_identifier, "permissions.onRemoved", &json!([{"permissions": names, "origins": origins}]));
            reply.value(json!(true));
        }
        _ => unsupported(&format!("permissions.{call}"), reply),
    }
}

// MARK: - alarms

fn now_ms() -> f64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs_f64() * 1000.0)
        .unwrap_or(0.0)
}

fn alarm_json(a: &crate::platform::web_extension::context::Alarm) -> Value {
    let mut out = json!({"name": a.name, "scheduledTime": a.when * 1000.0});
    if let Some(p) = a.period_in_minutes {
        out["periodInMinutes"] = json!(p);
    }
    out
}

fn arm(context: &Rc<Context>, name: &str) {
    let id = context.unique_identifier.clone();
    let key = (id.clone(), name.to_string());
    if let Some(old) = ALARMS.with(|a| a.borrow_mut().remove(&key)) {
        old.remove();
    }
    let Some(alarm) = context.alarms.borrow().get(name).cloned() else {
        return;
    };
    let wait = ((alarm.when * 1000.0 - now_ms()).max(0.0)) as u64;
    let n = name.to_string();
    let source =
        gtk::glib::timeout_add_local_once(std::time::Duration::from_millis(wait), move || {
            ALARMS.with(|a| a.borrow_mut().remove(&(id.clone(), n.clone())));
            let Some(context) = controller::shared().context(&id) else {
                return;
            };
            let fired = context.alarms.borrow().get(&n).cloned();
            let Some(mut fired) = fired else { return };
            controller::shared().deliver(&id, "alarms.onAlarm", &json!([alarm_json(&fired)]));
            match fired.period_in_minutes {
                Some(p) => {
                    fired.when = now_ms() / 1000.0 + p * 60.0;
                    context.alarms.borrow_mut().insert(n.clone(), fired);
                    arm(&context, &n);
                }
                None => {
                    context.alarms.borrow_mut().remove(&n);
                }
            }
        });
    ALARMS.with(|a| a.borrow_mut().insert(key, source));
}

fn alarms(context: &Rc<Context>, call: &str, args: Value, reply: Reply) {
    // create(name?, info), get(name?), clear(name?)
    let (name, info) = match (args.get(0), args.get(1)) {
        (Some(Value::String(n)), Some(info)) => (n.clone(), info.clone()),
        (Some(Value::String(n)), None) => (n.clone(), Value::Null),
        (Some(info @ Value::Object(_)), _) => (String::new(), info.clone()),
        _ => (String::new(), Value::Null),
    };
    match call {
        "create" => {
            let now = now_ms() / 1000.0;
            let period = info.get("periodInMinutes").and_then(Value::as_f64);
            let when = info
                .get("when")
                .and_then(Value::as_f64)
                .map(|w| w / 1000.0)
                .or_else(|| {
                    info.get("delayInMinutes")
                        .and_then(Value::as_f64)
                        .map(|d| now + d.max(0.5 / 60.0) * 60.0)
                })
                .or(period.map(|p| now + p * 60.0))
                .unwrap_or(now);
            context.alarms.borrow_mut().insert(
                name.clone(),
                crate::platform::web_extension::context::Alarm {
                    name: name.clone(),
                    when,
                    period_in_minutes: period,
                },
            );
            arm(context, &name);
            ok(reply);
        }
        "get" => reply.value(
            context
                .alarms
                .borrow()
                .get(&name)
                .map(alarm_json)
                .unwrap_or(Value::Null),
        ),
        "getAll" => reply.value(Value::Array(
            context.alarms.borrow().values().map(alarm_json).collect(),
        )),
        "clear" => {
            let had = context.alarms.borrow_mut().remove(&name).is_some();
            if let Some(s) = ALARMS.with(|a| {
                a.borrow_mut()
                    .remove(&(context.unique_identifier.clone(), name))
            }) {
                s.remove();
            }
            reply.value(json!(had));
        }
        "clearAll" => {
            let names: Vec<String> = context.alarms.borrow().keys().cloned().collect();
            context.alarms.borrow_mut().clear();
            for n in names {
                if let Some(s) = ALARMS.with(|a| {
                    a.borrow_mut()
                        .remove(&(context.unique_identifier.clone(), n))
                }) {
                    s.remove();
                }
            }
            reply.value(json!(true));
        }
        _ => unsupported(&format!("alarms.{call}"), reply),
    }
}

// MARK: - scripting

fn target_tab(injection: &Value) -> Option<(BrowserRef, TabRef)> {
    injection
        .get("target")
        .and_then(|t| t.get("tabId"))
        .and_then(Value::as_i64)
        .and_then(tab_by_number)
}

fn scripting(context: &Rc<Context>, call: &str, args: Value, caller: Caller, reply: Reply) {
    let first = arg(&args, 0);
    match call {
        "executeScript" => execute(context, first, caller, reply, false),
        "insertCSS" | "removeCSS" => css(context, call, first, reply),
        "registerContentScripts" => {
            let list = first.as_array().cloned().unwrap_or_default();
            {
                let mut scripts = context.registered_scripts.borrow_mut();
                for s in &list {
                    let made = crate::platform::web_extension::ContentScript::from_value(s);
                    if made.id.is_some() && scripts.iter().any(|old| old.id == made.id) {
                        drop(scripts);
                        reply.error(&format!(
                            "Duplicate script ID '{}'",
                            made.id.unwrap_or_default()
                        ));
                        return;
                    }
                    scripts.push(made);
                }
            }
            crate::extensions::save_registered(context, &list, false);
            controller::shared().scripts_changed();
            ok(reply);
        }
        "updateContentScripts" => {
            let list = first.as_array().cloned().unwrap_or_default();
            {
                let mut scripts = context.registered_scripts.borrow_mut();
                for s in &list {
                    let made = crate::platform::web_extension::ContentScript::from_value(s);
                    if let Some(old) = scripts.iter_mut().find(|o| o.id == made.id) {
                        *old = made;
                    }
                }
            }
            crate::extensions::save_registered(context, &list, false);
            controller::shared().scripts_changed();
            ok(reply);
        }
        "getRegisteredContentScripts" => {
            let ids: Option<Vec<String>> = first.get("ids").and_then(Value::as_array).map(|a| {
                a.iter()
                    .filter_map(|v| v.as_str().map(String::from))
                    .collect()
            });
            let list: Vec<Value> = crate::extensions::registered(&context.unique_identifier)
                .into_iter()
                .filter(|s| {
                    let id = s.get("id").and_then(Value::as_str).unwrap_or("");
                    ids.as_ref().is_none_or(|ids| ids.iter().any(|i| i == id))
                })
                .collect();
            reply.value(Value::Array(list));
        }
        "unregisterContentScripts" => {
            let ids: Option<Vec<String>> = first.get("ids").and_then(Value::as_array).map(|a| {
                a.iter()
                    .filter_map(|v| v.as_str().map(String::from))
                    .collect()
            });
            context
                .registered_scripts
                .borrow_mut()
                .retain(|s| match &ids {
                    Some(ids) => !ids.iter().any(|i| Some(i) == s.id.as_ref()),
                    None => false,
                });
            crate::extensions::unregister(context, ids.as_deref());
            controller::shared().scripts_changed();
            ok(reply);
        }
        _ => unsupported(&format!("scripting.{call}"), reply),
    }
}

/// scripting.executeScript (and MV2's tabs.executeScript, `legacy`, which
/// answers with the results alone).
fn execute(context: &Rc<Context>, injection: Value, _caller: Caller, reply: Reply, legacy: bool) {
    let Some((_, tab)) = target_tab(&injection) else {
        reply.error("No tab with that id");
        return;
    };
    let Some(view) = tab.built() else {
        reply.error("The tab isn't loaded");
        return;
    };
    let url = tab.address().unwrap_or_default();
    if !context.has_access(&url) && !context.has_permission("activeTab") {
        reply.error(&format!("Cannot access contents of url \"{url}\". Extension manifest must request permission to access this host."));
        return;
    }
    let main = injection.get("world").and_then(Value::as_str) == Some("MAIN");
    let world = if main {
        None
    } else {
        Some(controller::shared().world(&context.unique_identifier))
    };
    let mut body = String::new();
    if !main {
        body.push_str(&controller::runtime_for(context, true));
        body.push('\n');
    }
    let mut code = String::new();
    if let Some(func) = injection.get("func").and_then(Value::as_str) {
        let args = injection.get("args").cloned().unwrap_or(json!([]));
        code = format!("return await ({func}).apply(null, {args});");
    } else if let Some(text) = injection.get("code").and_then(Value::as_str) {
        code = format!(
            "return (0, eval)({});",
            serde_json::to_string(text).unwrap_or_default()
        );
    } else if let Some(files) = injection.get("files").and_then(Value::as_array) {
        let mut all = String::new();
        for f in files.iter().filter_map(Value::as_str) {
            let Some(file) = crate::extension_shims::inside(f, &context.web_extension.folder)
            else {
                reply.error(&format!("Could not load file: '{f}'."));
                return;
            };
            all.push_str(&std::fs::read_to_string(file).unwrap_or_default());
            all.push_str("\n;\n");
        }
        code = format!(
            "return (0, eval)({});",
            serde_json::to_string(&all).unwrap_or_default()
        );
    }
    // The runtime is set up first, then the function's own body.
    let script = format!("{body}\n{code}");
    view.call_async_javascript_function(
        &script,
        None,
        world.as_deref(),
        None,
        None::<&gtk::gio::Cancellable>,
        move |result| {
            let value = match result {
                Ok(v) => {
                    if v.is_undefined() || v.is_null() {
                        Value::Null
                    } else {
                        v.to_json(0)
                            .and_then(|s| serde_json::from_str(s.as_str()).ok())
                            .unwrap_or(Value::Null)
                    }
                }
                Err(e) => {
                    reply.error(&e.to_string());
                    return;
                }
            };
            if legacy {
                reply.value(json!([value]));
            } else {
                reply.value(json!([{"frameId": 0, "result": value, "documentId": ""}]));
            }
        },
    );
}

fn css(context: &Rc<Context>, call: &str, injection: Value, reply: Reply) {
    let Some((_, tab)) = target_tab(&injection) else {
        reply.error("No tab with that id");
        return;
    };
    let Some(view) = tab.built() else {
        reply.error("The tab isn't loaded");
        return;
    };
    let url = tab.address().unwrap_or_default();
    if !context.has_access(&url) && !context.has_permission("activeTab") {
        reply.error(&format!("Cannot access contents of url \"{url}\"."));
        return;
    }
    let mut text = injection
        .get("css")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string();
    if let Some(files) = injection.get("files").and_then(Value::as_array) {
        for f in files.iter().filter_map(Value::as_str) {
            if let Some(file) = crate::extension_shims::inside(f, &context.web_extension.folder) {
                text.push_str(&std::fs::read_to_string(file).unwrap_or_default());
                text.push('\n');
            }
        }
    }
    // Each sheet marked with a hash of its text, so removeCSS finds it.
    use sha2::Digest;
    let mark = crate::crx::letters(
        &sha2::Sha256::digest(format!("{}{}", context.unique_identifier, text).as_bytes())[..8],
    );
    let js = if call == "insertCSS" {
        format!(
            "(function(){{const s=document.createElement('style');s.dataset.searchExtension={m};s.textContent={t};(document.head||document.documentElement).appendChild(s);}})();",
            m = serde_json::to_string(&mark).unwrap_or_default(),
            t = serde_json::to_string(&text).unwrap_or_default()
        )
    } else {
        format!(
            "document.querySelectorAll('style[data-search-extension=\"{mark}\"]').forEach(s=>s.remove());"
        )
    };
    controller::run_js_in_world(
        &view,
        &js,
        Some(&controller::shared().world(&context.unique_identifier)),
    );
    ok(reply);
}

// MARK: - cookies

fn cookies(context: &Rc<Context>, call: &str, args: Value, reply: Reply) {
    let details = arg(&args, 0);
    let space = crate::spaces::read()
        .first()
        .map(|s| s.id.clone())
        .unwrap_or_default();
    let session = crate::web::session(&space);
    let Some(manager) = session.cookie_manager() else {
        reply.error("No cookie store");
        return;
    };
    let url = details
        .get("url")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string();
    if call != "getAllCookieStores" && !url.is_empty() && !context.has_access(&url) {
        reply.error(&format!(
            "No host permissions for cookies at url: \"{url}\"."
        ));
        return;
    }
    let to_json = |c: &soup::Cookie| -> Value {
        let mut c = c.clone();
        let domain = c.domain().map(|d| d.to_string()).unwrap_or_default();
        json!({
            "name": c.name().map(|s| s.to_string()).unwrap_or_default(),
            "value": c.value().map(|s| s.to_string()).unwrap_or_default(),
            "domain": domain,
            "hostOnly": !domain.starts_with('.'),
            "path": c.path().map(|s| s.to_string()).unwrap_or_default(),
            "secure": c.is_secure(),
            "httpOnly": c.is_http_only(),
            "sameSite": "unspecified",
            "session": c.expires().is_none(),
            "expirationDate": c.expires().map(|e| e.to_unix() as f64),
            "storeId": "0",
        })
    };
    match call {
        "getAllCookieStores" => {
            let tabs: Vec<i64> = browsers()
                .iter()
                .flat_map(|b| {
                    b.tabs
                        .borrow()
                        .iter()
                        .filter(|t| !t.shy)
                        .map(|t| tab_number(&t.id))
                        .collect::<Vec<_>>()
                })
                .collect();
            reply.value(json!([{"id": "0", "tabIds": tabs}]));
        }
        "get" | "getAll" => {
            let name = details
                .get("name")
                .and_then(Value::as_str)
                .map(String::from);
            let domain = details
                .get("domain")
                .and_then(Value::as_str)
                .map(|d| d.trim_start_matches('.').to_lowercase());
            let c = context.clone();
            let done = move |list: Vec<soup::Cookie>| {
                let out: Vec<Value> = list
                    .iter()
                    .filter(|ck| {
                        let mut ck = (*ck).clone();
                        let d = ck
                            .domain()
                            .map(|d| d.trim_start_matches('.').to_lowercase())
                            .unwrap_or_default();
                        name.as_ref()
                            .is_none_or(|n| ck.name().as_deref() == Some(n.as_str()))
                            && domain
                                .as_ref()
                                .is_none_or(|want| d == *want || d.ends_with(&format!(".{want}")))
                            && c.has_access(&format!("https://{d}/"))
                    })
                    .map(to_json)
                    .collect();
                out
            };
            let single = call == "get";
            if url.is_empty() {
                manager.all_cookies(None::<&gtk::gio::Cancellable>, move |r| {
                    let list = done(r.unwrap_or_default());
                    reply.value(if single {
                        list.into_iter().next().unwrap_or(Value::Null)
                    } else {
                        Value::Array(list)
                    });
                });
            } else {
                manager.cookies(&url, None::<&gtk::gio::Cancellable>, move |r| {
                    let list = done(r.unwrap_or_default());
                    reply.value(if single {
                        list.into_iter().next().unwrap_or(Value::Null)
                    } else {
                        Value::Array(list)
                    });
                });
            }
        }
        "set" => {
            let Ok(parsed) = url::Url::parse(&url) else {
                reply.error("Invalid url");
                return;
            };
            let name = details.get("name").and_then(Value::as_str).unwrap_or("");
            let value = details.get("value").and_then(Value::as_str).unwrap_or("");
            let domain = details
                .get("domain")
                .and_then(Value::as_str)
                .map(String::from)
                .unwrap_or_else(|| parsed.host_str().unwrap_or("").to_string());
            let path = details.get("path").and_then(Value::as_str).unwrap_or("/");
            let max_age = details
                .get("expirationDate")
                .and_then(Value::as_f64)
                .map(|e| (e - now_ms() / 1000.0).max(0.0) as i32)
                .unwrap_or(-1);
            let mut cookie = soup::Cookie::new(name, value, &domain, path, max_age);
            cookie.set_secure(
                details
                    .get("secure")
                    .and_then(Value::as_bool)
                    .unwrap_or(parsed.scheme() == "https"),
            );
            cookie.set_http_only(
                details
                    .get("httpOnly")
                    .and_then(Value::as_bool)
                    .unwrap_or(false),
            );
            let made = to_json(&cookie);
            manager.add_cookie(
                &mut cookie,
                None::<&gtk::gio::Cancellable>,
                move |r| match r {
                    Ok(()) => reply.value(made),
                    Err(e) => reply.error(&e.to_string()),
                },
            );
        }
        "remove" => {
            let name = details
                .get("name")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string();
            let m = manager.clone();
            let u = url.clone();
            manager.cookies(&url, None::<&gtk::gio::Cancellable>, move |r| {
                let list = r.unwrap_or_default();
                for mut c in list {
                    if c.name().as_deref() == Some(name.as_str()) {
                        m.delete_cookie(&mut c, None::<&gtk::gio::Cancellable>, |_| {});
                    }
                }
                reply.value(json!({"name": name, "url": u, "storeId": "0"}));
            });
        }
        _ => unsupported(&format!("cookies.{call}"), reply),
    }
}

// MARK: - context menus

fn menus(context: &Rc<Context>, call: &str, args: Value, reply: Reply) {
    let id = context.unique_identifier.clone();
    match call {
        "create" => {
            let mut item = arg(&args, 0);
            let made = item
                .get("id")
                .and_then(Value::as_str)
                .map(String::from)
                .unwrap_or_else(crate::ids::uuid);
            item["id"] = json!(made);
            MENUS.with(|m| m.borrow_mut().entry(id).or_default().push(item));
            reply.value(json!(made));
        }
        "update" => {
            let which = arg(&args, 0);
            let props = arg(&args, 1);
            MENUS.with(|m| {
                if let Some(list) = m.borrow_mut().get_mut(&id) {
                    for item in list.iter_mut().filter(|i| i.get("id") == Some(&which)) {
                        if let (Some(item), Some(props)) = (item.as_object_mut(), props.as_object())
                        {
                            for (k, v) in props {
                                item.insert(k.clone(), v.clone());
                            }
                        }
                    }
                }
            });
            ok(reply);
        }
        "remove" => {
            let which = arg(&args, 0);
            MENUS.with(|m| {
                if let Some(list) = m.borrow_mut().get_mut(&id) {
                    list.retain(|i| i.get("id") != Some(&which));
                }
            });
            ok(reply);
        }
        "removeAll" => {
            MENUS.with(|m| m.borrow_mut().remove(&id));
            ok(reply);
        }
        _ => unsupported(&format!("contextMenus.{call}"), reply),
    }
}

/// An extension's context menu items for a page: (extension, item id, title).
pub fn menu_items(contexts: &[&str]) -> Vec<(String, String, String)> {
    MENUS.with(|m| {
        let mut out = Vec::new();
        for (ext, items) in m.borrow().iter() {
            for item in items {
                let kinds: Vec<String> = item
                    .get("contexts")
                    .and_then(Value::as_array)
                    .map(|a| {
                        a.iter()
                            .filter_map(|v| v.as_str().map(String::from))
                            .collect()
                    })
                    .unwrap_or_else(|| vec!["page".into()]);
                if item.get("type").and_then(Value::as_str) == Some("separator")
                    || item.get("visible") == Some(&json!(false))
                {
                    continue;
                }
                if kinds
                    .iter()
                    .any(|k| k == "all" || contexts.contains(&k.as_str()))
                {
                    out.push((
                        ext.clone(),
                        item.get("id")
                            .and_then(Value::as_str)
                            .unwrap_or("")
                            .to_string(),
                        item.get("title")
                            .and_then(Value::as_str)
                            .unwrap_or("")
                            .to_string(),
                    ));
                }
            }
        }
        out
    })
}

/// One of those items picked: contextMenus.onClicked in the extension.
pub fn menu_clicked(
    extension: &str,
    item: &str,
    browser: &BrowserRef,
    tab: &TabRef,
    link: Option<&str>,
    selection: Option<&str>,
) {
    let Some(context) = controller::shared().context(extension) else {
        return;
    };
    let mut info = json!({"menuItemId": item, "editable": false, "pageUrl": tab.address().unwrap_or_default(), "frameId": 0});
    if let Some(l) = link {
        info["linkUrl"] = json!(l);
    }
    if let Some(s) = selection {
        info["selectionText"] = json!(s);
    }
    let tab = tab_json(&context, browser, tab);
    controller::shared().deliver(extension, "contextMenus.onClicked", &json!([info, tab]));
}

// MARK: - notifications

fn notifications(context: &Rc<Context>, call: &str, args: Value, reply: Reply) {
    match call {
        "create" => {
            let (id, options) = match (args.get(0), args.get(1)) {
                (Some(Value::String(id)), Some(o)) => (id.clone(), o.clone()),
                (Some(o @ Value::Object(_)), _) => (crate::ids::uuid(), o.clone()),
                _ => (crate::ids::uuid(), Value::Null),
            };
            let title = options
                .get("title")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string();
            let body = options
                .get("message")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string();
            if let Some(app) = gtk::gio::Application::default() {
                let n = gtk::gio::Notification::new(&title);
                n.set_body(Some(&body));
                app.send_notification(Some(&format!("ext-{}-{id}", context.unique_identifier)), &n);
            }
            reply.value(json!(id));
        }
        "clear" => {
            let id = arg(&args, 0).as_str().unwrap_or("").to_string();
            if let Some(app) = gtk::gio::Application::default() {
                app.withdraw_notification(&format!("ext-{}-{id}", context.unique_identifier));
            }
            reply.value(json!(true));
        }
        "update" => reply.value(json!(true)),
        "getAll" => reply.value(json!({})),
        "getPermissionLevel" => reply.value(json!("granted")),
        _ => unsupported(&format!("notifications.{call}"), reply),
    }
}

// MARK: - offscreen documents

fn offscreen(context: &Rc<Context>, call: &str, args: Value, reply: Reply) {
    let has = context.pages.borrow().iter().any(|p| p.kind == "offscreen");
    match call {
        "createDocument" => {
            if has {
                reply.error("Only a single offscreen document may be created.");
                return;
            }
            let Some(url) = arg(&args, 0)
                .get("url")
                .and_then(Value::as_str)
                .map(String::from)
            else {
                reply.error("offscreen.createDocument wants a url");
                return;
            };
            let path = url
                .strip_prefix(&context.base_url())
                .map(String::from)
                .unwrap_or(url.trim_start_matches('/').to_string());
            crate::extensions::open_page(context, "offscreen", &path);
            ok(reply);
        }
        "closeDocument" => {
            let pages: Vec<_> = context
                .pages
                .borrow()
                .iter()
                .filter(|p| p.kind == "offscreen")
                .cloned()
                .collect();
            if pages.is_empty() {
                reply.error("No current offscreen document.");
                return;
            }
            for p in pages {
                crate::extensions::close_page(context, &p.view);
            }
            ok(reply);
        }
        "hasDocument" => reply.value(json!(has)),
        _ => unsupported(&format!("offscreen.{call}"), reply),
    }
}

// MARK: - the browser tells extensions

/// What a tab did, as tabs.onUpdated says it.
pub fn tab_updated(browser: &BrowserRef, tab: &TabRef, change: &crate::tab::Change) {
    use crate::tab::Change;
    // A tab that showed an extension's page and has moved on: that page is gone.
    if matches!(change, Change::Address) {
        if let Some(view) = tab.built() {
            let now = tab.address().unwrap_or_default();
            for c in controller::shared().loaded() {
                if !c.owns(&crate::extensions::current(&now))
                    && c.pages.borrow().iter().any(|p| p.view == view)
                {
                    c.forget_page(&view);
                }
            }
        }
    }
    for c in controller::shared().loaded() {
        if tab.shy && !c.has_access_to_private_data.get() {
            continue;
        }
        let mut info = Map::new();
        match change {
            Change::Address if may_see(&c, tab.address().as_deref()) => {
                info.insert("url".into(), json!(tab.address().unwrap_or_default()));
            }
            Change::Title if may_see(&c, tab.address().as_deref()) => {
                info.insert("title".into(), json!(tab.title()));
            }
            Change::Loading => {
                info.insert(
                    "status".into(),
                    json!(if tab.loading.get() {
                        "loading"
                    } else {
                        "complete"
                    }),
                );
            }
            Change::Pin => {
                info.insert("pinned".into(), json!(tab.pin.borrow().is_some()));
            }
            Change::Playing => {
                info.insert("audible".into(), json!(tab.noisy.get()));
            }
            _ => {}
        }
        if info.is_empty() {
            continue;
        }
        let number = tab_number(&tab.id);
        let whole = tab_json(&c, browser, tab);
        controller::shared().deliver(
            &c.unique_identifier,
            "tabs.onUpdated",
            &json!([number, Value::Object(info.clone()), whole]),
        );
        if info.get("status") == Some(&json!("complete")) {
            let url = tab.address().unwrap_or_default();
            let nav = json!([{"tabId": number, "frameId": 0, "parentFrameId": -1, "url": url, "timeStamp": now_ms(), "processId": -1}]);
            controller::shared().deliver(
                &c.unique_identifier,
                "webNavigation.onDOMContentLoaded",
                &nav,
            );
            controller::shared().deliver(&c.unique_identifier, "webNavigation.onCompleted", &nav);
        }
        if info.contains_key("url") {
            let nav = json!([{"tabId": number, "frameId": 0, "parentFrameId": -1, "url": tab.address().unwrap_or_default(),
                              "timeStamp": now_ms(), "processId": -1, "transitionType": "link", "transitionQualifiers": []}]);
            controller::shared().deliver(&c.unique_identifier, "webNavigation.onCommitted", &nav);
        }
    }
}

pub fn tab_activated(browser: &BrowserRef, tab: &TabRef) {
    let info = json!([{"tabId": tab_number(&tab.id), "windowId": window_number(browser)}]);
    for c in controller::shared().loaded() {
        controller::shared().deliver(&c.unique_identifier, "tabs.onActivated", &info);
    }
}

pub fn tab_created(browser: &BrowserRef, tab: &TabRef) {
    for c in controller::shared().loaded() {
        if tab.shy && !c.has_access_to_private_data.get() {
            continue;
        }
        controller::shared().deliver(
            &c.unique_identifier,
            "tabs.onCreated",
            &json!([tab_json(&c, browser, tab)]),
        );
    }
}

pub fn tab_removed(browser: &BrowserRef, id: &str) {
    let number = tab_number(id);
    let info = json!([number, {"windowId": window_number(browser), "isWindowClosing": false}]);
    for c in controller::shared().loaded() {
        controller::shared().deliver(&c.unique_identifier, "tabs.onRemoved", &info);
    }
}

/// The action was pressed with no popup: action.onClicked, with the tab.
pub fn action_clicked(id: &str, browser: &BrowserRef) {
    let Some(context) = controller::shared().context(id) else {
        return;
    };
    let Some(tab) = browser.active() else { return };
    let json = tab_json(&context, browser, &tab);
    controller::shared().deliver(id, "action.onClicked", &json!([json.clone()]));
    controller::shared().deliver(id, "browserAction.onClicked", &json!([json]));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tab_numbers_are_kept_for_the_run() {
        let a = tab_number("tab-a-for-numbers");
        let b = tab_number("tab-b-for-numbers");
        assert_ne!(a, b);
        assert_eq!(tab_number("tab-a-for-numbers"), a);
        assert_eq!(tab_id(b).as_deref(), Some("tab-b-for-numbers"));
        assert_eq!(tab_id(-99), None);
    }

    #[test]
    fn titles_match_as_chrome_globs_them() {
        assert!(glob("*", "anything"));
        assert!(glob("Inbox*", "Inbox (3)"));
        assert!(glob("*mail*", "Gmail - Inbox"));
        assert!(!glob("Inbox*", "My Inbox"));
        assert!(glob("exact", "exact"));
        assert!(!glob("exact", "exactly"));
        assert!(glob("*.pdf", "report.pdf"));
        assert!(!glob("*.pdf", "report.pdf.html"));
    }

    #[test]
    fn the_largest_icon_up_to_32_is_used() {
        let m: Map<String, Value> =
            serde_json::from_value(json!({"16": "a.png", "32": "b.png", "128": "c.png"})).unwrap();
        assert_eq!(best_icon(&m).as_deref(), Some("b.png"));
        let m: Map<String, Value> = serde_json::from_value(json!({"48": "c.png"})).unwrap();
        assert_eq!(best_icon(&m).as_deref(), Some("c.png"));
    }

    #[test]
    fn scripts_and_files_can_only_open_safe_addresses() {
        assert!(may_open("https://example.com/"));
        assert!(may_open("chrome-extension://abc/page.html"));
        assert!(!may_open("javascript:alert(1)"));
        assert!(!may_open("file:///etc/passwd"));
    }

    #[test]
    fn a_message_delivery_carries_its_reply_token() {
        let js = delivery_js(
            "runtime.onMessage",
            &json!({"a": 1}),
            &json!({"id": "x"}),
            7,
            "f1",
        );
        assert!(js.contains("reply: 7"), "{js}");
        assert!(js.contains("from: \"f1\""), "{js}");
        assert!(js.contains(controller::DELIVERY));
    }
}
