//! Port of ExtensionSocket.swift: a WebSocket for an extension's worker.
//!
//! WebKit runs an extension's service worker on the main thread of its web
//! process, and a worker's WebSocket waits there, synchronously, for the main
//! thread to set up its channel: the worker waits on itself, for ever, and
//! every page of the extension freezes with it. 1Password opens one the moment
//! a sign-in succeeds — the account was never added, the popup stopped
//! answering, and nothing was offered on any page again.
//!
//! So in a worker the shim's WebSocket is made here instead, and its frames
//! carried over a native port: text as it is, binary as base64. The Origin
//! and the user agent are the ones Chrome would send.
//!
//! Linux: URLSession's web socket task is libsoup's WebsocketConnection, on
//! a session kept as upstream keeps its URLSession (proxy::kept), with no
//! cookie jar, cache or saved sign-ins. The shim (copied verbatim) sends a
//! worker's sockets here whatever engine runs the worker, so this end is
//! needed for them to open at all.

use crate::platform::web_extension::MessagePort;
use serde_json::{Value, json};
use std::cell::{Cell, RefCell};
use std::rc::Rc;

/// The native application the shim connects to for a socket.
pub const NAME: &str = "search.socket";

/// One session for every socket. Made again when the proxy changes: a
/// session holds the resolver it was born with. Nothing kept between
/// sockets: no cookies, no cache, no saved sign-ins. One session serves
/// every extension and profile.
fn session() -> soup::Session {
    crate::proxy::kept("extension-socket", || {
        let session = soup::Session::new();
        crate::proxy::stamp(&session);
        session
    })
}

thread_local! {
    /// Held from the port's opening until either end lets go.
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
        // A port a worker opens in its first moments is often lost; the
        // shim takes this for the sign that this one arrived.
        connection.post(json!({ "ready": true }));
        connection
    }

    fn take(self: &Rc<Self>, message: &Value) {
        let Some(message) = message.as_object() else {
            return;
        };
        // The worker's shim asks every port to an app whether it has
        // arrived before sending on it (see ExtensionNative): this one
        // answers too, so the socket is never held waiting.
        if let Some(word) = message.get("__searchNative") {
            if word.as_str() == Some("here?") {
                self.post(json!({ "__searchNative": "here" }));
            }
            return;
        }
        if let Some(address) = message.get("open").and_then(|v| v.as_str()) {
            // Said again now that the worker is surely listening: the
            // first one, sent as the port opened, is often lost. The
            // worker says "open" until it hears back, so a repeat is
            // only answered.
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
            // Closed before the opening arrived: a WebSocket closed while
            // connecting fails, and this one is never started.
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

    /// Frames as they come, until the socket ends; how it ended is said
    /// when it closes.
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
                // Closed with no close frame: 1005 clean, as upstream says
                // for a task that completed without an error.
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

/// soup3's Rust binding has `send_text` only.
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
