//! `WKWebExtension.MessagePort`: the browser's side of a port an extension
//! opened to a native app (`runtime.connectNative`). Messages from the
//! extension go to `message_handler`; its disconnect goes to
//! `disconnect_handler`. The controller creates one per native port and
//! passes it to whatever handles that app name.

use serde_json::Value;
use std::cell::{Cell, RefCell};
use std::rc::Rc;

type Handler = Box<dyn Fn(&Value)>;

pub struct MessagePort {
    pub application_identifier: String,
    /// ID of the extension that opened the port, set by WebKit, so it
    /// can't be spoofed by a page or another extension.
    pub extension_id: String,
    send: Box<dyn Fn(&Value)>,
    close: Box<dyn Fn()>,
    disconnected: Cell<bool>,
    pub message_handler: RefCell<Option<Handler>>,
    pub disconnect_handler: RefCell<Option<Box<dyn Fn()>>>,
}

impl MessagePort {
    pub fn new(
        application_identifier: &str,
        extension_id: &str,
        send: impl Fn(&Value) + 'static,
        close: impl Fn() + 'static,
    ) -> Rc<MessagePort> {
        Rc::new(MessagePort {
            application_identifier: application_identifier.to_string(),
            extension_id: extension_id.to_string(),
            send: Box::new(send),
            close: Box::new(close),
            disconnected: Cell::new(false),
            message_handler: RefCell::new(None),
            disconnect_handler: RefCell::new(None),
        })
    }

    pub fn is_disconnected(&self) -> bool {
        self.disconnected.get()
    }

    pub fn send_message(&self, message: &Value) {
        if !self.is_disconnected() {
            (self.send)(message);
        }
    }

    /// Disconnects from the browser side and notifies the extension.
    pub fn disconnect(&self) {
        if self.disconnected.replace(true) {
            return;
        }
        (self.close)();
    }

    /// Called with each message the extension posts.
    pub fn received(&self, message: &Value) {
        if let Some(handler) = self.message_handler.borrow().as_ref() {
            handler(message);
        }
    }

    /// Called when the extension disconnects.
    pub fn did_disconnect(&self) {
        if self.disconnected.replace(true) {
            return;
        }
        let handler = self.disconnect_handler.borrow_mut().take();
        if let Some(handler) = handler {
            handler();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nothing_is_sent_once_either_end_let_go() {
        let sent = Rc::new(Cell::new(0));
        let s = sent.clone();
        let port = MessagePort::new("search.socket", "abc", move |_| s.set(s.get() + 1), || {});
        let told = Rc::new(Cell::new(false));
        let t = told.clone();
        *port.disconnect_handler.borrow_mut() = Some(Box::new(move || t.set(true)));
        port.send_message(&Value::Null);
        port.did_disconnect();
        port.send_message(&Value::Null);
        assert_eq!(sent.get(), 1);
        assert!(told.get() && port.is_disconnected());
    }
}
