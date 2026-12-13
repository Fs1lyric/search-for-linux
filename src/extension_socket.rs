//! Port of ExtensionSocket.swift: a WebSocket for an extension's worker.
//!
//! WebKit runs an extension's service worker on its web process's main
//! thread. A WebSocket opened in the worker blocks that thread while it waits
//! for the main thread to set up the channel, so it deadlocks and every page
//! of the extension freezes. 1Password opens one right after sign-in: the
//! account never got added and the popup stopped responding.
//!
//! So the browser opens the socket instead and relays frames over a native
//! port: text as-is, binary as base64. Origin and User-Agent match Chrome's.
//!
//! Linux: libsoup's WebsocketConnection replaces URLSessionWebSocketTask.
//! The session is cached like upstream's URLSession (proxy::kept) and has no
//! cookie jar, cache or saved credentials. The shim (copied verbatim) always
//! routes worker sockets here, whatever engine runs the worker, so without
//! this end they never open.

use crate::platform::web_extension::MessagePort;
use serde_json::{Value, json};
use std::cell::{Cell, RefCell};
use std::rc::Rc;

/// Native app name the shim connects to for sockets.
pub const NAME: &str = "search.socket";

/// Shared session for all sockets, extensions and profiles. Rebuilt when
/// the proxy changes, because a session keeps the resolver it was created
/// with. Stores no cookies, cache or credentials.
fn session() -> soup::Session {
    crate::proxy::kept("extension-socket", || {
        let session = soup::Session::new();
        crate::proxy::stamp(&session);
        session
    })
}

thread_local! {
    /// Kept alive from when the port opens until either side disconnects.
    static OPEN: RefCell<Vec<Rc<Connection>>> = const { RefCell::new(Vec::new()) };
}

pub fn connect(port: Rc<MessagePort>, extension_id: &str) {
    let connection = Connection::new(
        port,
        &format!("{}://{extension_id}", crate::extensions::SCHEME),
    );
    OPEN.with(|o| o.borrow_mut().push(connection));
}

pub struct Connection {
    port: Rc<MessagePort>,
    origin: String,
    task: RefCell<Option<soup::WebsocketConnection>>,
    starting: Cell<bool>,
    ended: Cell<bool>,
}

impl Connection {
    fn new(port: Rc<MessagePort>, origin: &str) -> Rc<Connection> {
        let connection = Rc::new(Connection {
            port: port.clone(),
            origin: origin.to_string(),
            task: RefCell::new(None),
            starting: Cell::new(false),
            ended: Cell::new(false),
        });
        let weak = Rc::downgrade(&connection);
        *port.message_handler.borrow_mut() = Some(Box::new(move |message| {
            if let Some(c) = weak.upgrade() {
                c.take(message);
            }
        }));
        let weak = Rc::downgrade(&connection);
        *port.disconnect_handler.borrow_mut() = Some(Box::new(move || {
            if let Some(c) = weak.upgrade() {
                c.end(false);
            }
        }));
        // Ports opened during worker startup are often dropped. The shim
        // treats this message as confirmation the port is live.
        connection.post(json!({ "ready": true }));
        connection
    }

    fn take(self: &Rc<Self>, message: &Value) {
        let Some(message) = message.as_object() else {
            return;
        };
        // The shim pings every native port with "here?" before sending
        // (see ExtensionNative). Answer it so the socket isn't stalled.
        if let Some(word) = message.get("__searchNative") {
            if word.as_str() == Some("here?") {
                self.post(json!({ "__searchNative": "here" }));
            }
            return;
        }
        if let Some(address) = message.get("open").and_then(|v| v.as_str()) {
            // Resend "ready": the one sent when the port opened is often
            // lost. The worker repeats "open" until it gets a reply, so
            // repeats are answered but don't start a second socket.
            self.post(json!({ "ready": true }));
            if self.task.borrow().is_some() || self.starting.get() || self.ended.get() {
                return;
            }
            let protocols: Vec<String> = message
                .get("protocols")
                .and_then(|v| v.as_array())
                .map(|a| {
                    a.iter()
                        .filter_map(|p| p.as_str().map(String::from))
                        .collect()
                })
                .unwrap_or_default();
            let user_agent = message.get("userAgent").and_then(|v| v.as_str());
            self.start(address, &protocols, user_agent);
        } else if let Some(text) = message.get("send").and_then(|v| v.as_str()) {
            if let Some(task) = self.task.borrow().as_ref() {
                task.send_text(text);
            }
        } else if let Some(encoded) = message.get("sendBinary").and_then(|v| v.as_str()) {
            let data = gtk::glib::base64_decode(encoded);
            if let Some(task) = self.task.borrow().as_ref() {
                send_binary(task, &data);
            }
        } else if message.contains_key("close") {
            let code = message
                .get("close")
                .and_then(|v| v.as_u64())
                .and_then(|c| u16::try_from(c).ok())
                .unwrap_or(1000);
            let reason = message.get("reason").and_then(|v| v.as_str());
            // Closed before the socket opened. A WebSocket closed while
            // connecting fails, so report failure and never start it.
            let task = self.task.borrow().clone();
            match task {
                Some(task) => task.close(code, reason),
                None => self.fail(),
            }
        }
    }

    fn start(self: &Rc<Self>, address: &str, protocols: &[String], user_agent: Option<&str>) {
        let scheme_ok = url::Url::parse(address)
            .map(|u| u.scheme() == "ws" || u.scheme() == "wss")
            .unwrap_or(false);
        let message = if scheme_ok {
            soup::Message::new("GET", address).ok()
        } else {
            None
        };
        let Some(message) = message else {
            self.fail();
            return;
        };
        if let Some(user_agent) = user_agent {
            if let Some(headers) = message.request_headers() {
                headers.replace("User-Agent", user_agent);
            }
        }
        self.starting.set(true);
        let protocols: Vec<&str> = protocols.iter().map(String::as_str).collect();
        let weak = Rc::downgrade(self);
        use soup::prelude::*;
        session().websocket_connect_async(
            &message,
            Some(&self.origin),
            &protocols,
            gtk::glib::Priority::DEFAULT,
            gtk::gio::Cancellable::NONE,
            move |result| {
                let Some(this) = weak.upgrade() else {
                    return;
                };
                this.starting.set(false);
                match result {
                    Ok(task) if !this.ended.get() => this.opened(task),
                    Ok(task) => task.close(1001, None),
                    Err(_) => {
                        if !this.ended.get() {
                            this.fail();
                        }
                    }
                }
            },
        );
    }

    /// Relays frames until the socket ends, then reports how it closed.
    fn opened(self: &Rc<Self>, task: soup::WebsocketConnection) {
        let weak = Rc::downgrade(self);
        task.connect_message(move |_, kind, bytes| {
            let Some(this) = weak.upgrade() else {
                return;
            };
            if this.ended.get() {
                return;
            }
            if kind == soup::WebsocketDataType::Text.into_glib() {
                this.post(json!({ "text": String::from_utf8_lossy(bytes) }));
            } else {
                this.post(json!({ "binary": gtk::glib::base64_encode(bytes).as_str() }));
            }
        });
        let weak = Rc::downgrade(self);
        task.connect_closed(move |task| {
            let Some(this) = weak.upgrade() else {
                return;
            };
            if this.ended.get() {
                return;
            }
            let code = task.close_code();
            if code == 0 {
                // No close frame: report 1005 as a clean close, like
                // upstream does for a task that finished without error.
                this.post(json!({ "closed": 1005, "reason": "", "clean": true }));
            } else {
                let reason = task.close_data().map(|d| d.to_string()).unwrap_or_default();
                this.post(json!({ "closed": code, "reason": reason, "clean": true }));
            }
            this.end(true);
        });
        let weak = Rc::downgrade(self);
        task.connect_error(move |_, _| {
            if let Some(this) = weak.upgrade() {
                if !this.ended.get() {
                    this.fail();
                }
            }
        });
        let chosen = task.protocol().map(|p| p.to_string()).unwrap_or_default();
        *self.task.borrow_mut() = Some(task);
        self.post(json!({ "opened": chosen }));
    }

    fn post(&self, message: Value) {
        if self.port.is_disconnected() {
            return;
        }
        self.port.send_message(&message);
    }

    fn fail(self: &Rc<Self>) {
        self.post(json!({ "failed": true }));
        self.post(json!({ "closed": 1006, "reason": "", "clean": false }));
        self.end(true);
    }

    fn end(self: &Rc<Self>, telling_port: bool) {
        if self.ended.replace(true) {
            return;
        }
        if let Some(task) = self.task.borrow_mut().take() {
            if task.state() == soup::WebsocketState::Open {
                task.close(1001, None);
            }
        }
        if telling_port && !self.port.is_disconnected() {
            self.port.disconnect();
        }
        OPEN.with(|o| o.borrow_mut().retain(|c| !Rc::ptr_eq(c, self)));
    }
}

/// soup3's Rust binding only wraps `send_text`, so binary goes through FFI.
fn send_binary(task: &soup::WebsocketConnection, data: &[u8]) {
    use gtk::glib::translate::ToGlibPtr;
    unsafe {
        soup::ffi::soup_websocket_connection_send_binary(
            task.to_glib_none().0,
            data.as_ptr() as *const _,
            data.len(),
        );
    }
}

use gtk::glib::translate::IntoGlib;
