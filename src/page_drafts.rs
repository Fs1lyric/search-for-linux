//! Port of PageDrafts.swift: only a frame with a hand-edited field registers;
//! the only thing Search asks that document for is whether it still holds a
//! draft. The script is upstream's own (assets/js/PageDrafts.script.js).
//!
//! WebKitGTK's script messages carry no frame, and it can only run a script in
//! the main frame, so upstream's list of frames (WKFrameInfo) is a count of
//! registrations here, and only the main frame is asked. A "no" from it takes
//! back the one registration it could have made; any other frame that
//! registered keeps the tab holding something typed until the next document.

use std::cell::RefCell;
use std::collections::HashMap;
use webkit6::prelude::*;

pub const NAME: &str = "officeDrafts";
pub const SCRIPT: &str = include_str!("../assets/js/PageDrafts.script.js");

thread_local! {
    /// Each tab's frames that registered (upstream's PageView.draftFrames).
    static FRAMES: RefCell<HashMap<String, usize>> = RefCell::new(HashMap::new());
}

pub fn frames(tab: &str) -> usize {
    FRAMES.with(|f| f.borrow().get(tab).copied().unwrap_or(0))
}

fn set_frames(tab: &str, n: usize) {
    FRAMES.with(|f| {
        if n == 0 {
            f.borrow_mut().remove(tab);
        } else {
            f.borrow_mut().insert(tab.to_string(), n);
        }
    });
}

/// userContentController(_:didReceive:): a frame with a draft registers.
pub fn received(tab: &str, body: &serde_json::Value) {
    if body.as_bool() == Some(true) {
        set_frames(tab, frames(tab) + 1);
    }
}

/// Tab.didCommit / a new view: the next document starts with none.
pub fn committed(tab: &str) {
    set_frames(tab, 0);
}

/// The handler on a tab's content, listened to.
pub fn hear(tab: &crate::tab::TabRef) {
    tab.content
        .register_script_message_handler(NAME, Some(crate::web::WORLD));
    let id = tab.id.clone();
    tab.content
        .connect_script_message_received(Some(NAME), move |_, value| {
            let body = value
                .to_json(0)
                .and_then(|s| serde_json::from_str(s.as_str()).ok())
                .unwrap_or(serde_json::Value::Null);
            received(&id, &body);
        });
}

/// Whether the page still holds something typed.
pub fn unsaved(tab: &str, web: Option<&webkit6::WebView>, done: impl FnOnce(bool) + 'static) {
    let Some(web) = web.filter(|_| frames(tab) > 0) else {
        return done(false);
    };
    let id = tab.to_string();
    web.evaluate_javascript(
        "!!globalThis.__officeDrafts?.()",
        Some(crate::web::WORLD),
        None,
        gtk::gio::Cancellable::NONE,
        move |result| {
            let cleared = match &result {
                Ok(answer) => !answer.to_boolean(),
                Err(e) => is_gone(e),
            };
            if cleared {
                set_frames(&id, frames(&id).saturating_sub(1));
            }
            // A frame first edited while the main frame answered counts too.
            done(frames(&id) > 0);
        },
    );
}

/// The process or view went away under the question (upstream's
/// webContentProcessTerminated, webViewInvalidated).
fn is_gone(e: &gtk::glib::Error) -> bool {
    e.message().contains("terminated") || e.message().contains("destroyed")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn script_is_upstreams() {
        assert!(SCRIPT.contains("window.webkit.messageHandlers.officeDrafts.postMessage(true)"));
        assert!(SCRIPT.contains("globalThis.__officeDrafts = () =>"));
    }

    #[test]
    fn registrations_count_until_the_next_document() {
        let t = "drafts-test";
        assert_eq!(frames(t), 0);
        received(t, &serde_json::json!(false));
        assert_eq!(frames(t), 0, "Only true registers");
        received(t, &serde_json::json!(true));
        received(t, &serde_json::json!(true));
        assert_eq!(frames(t), 2);
        committed(t);
        assert_eq!(frames(t), 0);
    }

    #[test]
    fn no_frames_no_question() {
        let said = std::rc::Rc::new(std::cell::Cell::new(None));
        let s = said.clone();
        unsaved("nobody", None, move |u| s.set(Some(u)));
        assert_eq!(said.get(), Some(false));
    }
}
