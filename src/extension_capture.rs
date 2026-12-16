//! Port of ExtensionCapture.swift: screen recording for extensions (#218):
//! Loom, Screencastify, Awesome Screenshot and the like.
//!
//! Chrome hands an extension a stream id from its own picker
//! (desktopCapture.chooseDesktopMedia) and the stream for it from
//! getUserMedia. The engine has neither. What it has is getDisplayMedia,
//! whose picker is the desktop's own (xdg-desktop-portal on Linux). So
//! Search stands in between. An extension's page asks over the
//! `searchCapture` channel (the shim, copied verbatim); Search asks you,
//! once per extension, whether it may record; brings the page on screen;
//! and calls getDisplayMedia in that page itself, which WebKit counts as a
//! click. The desktop's picker follows, every time. The stream stays in the
//! page and is handed over as the answer to the extension's getUserMedia.
//!
//! While an extension records, the pill says so and stops it
//! (recording_indicator.rs).
//!
//! Linux: the channel is registered only on extension pages' own content
//! managers (`page_view`), and a message is answered only when the page's
//! address is the extension's own: WebKitGTK says nothing of the frame a
//! message came from, and the shim only offers the channel at the top.
//! WebKitGTK asks about display capture through `permission-request`; the
//! answer there is yes only while Search's own call is under way in that
//! page. Offscreen documents aren't lent to the pill (the lending half of
//! ExtensionOffscreen is dropped, DROPPED.md), so "lend" is a plain yes.

use crate::platform::web_extension::{Context, controller};
use gtk::glib;
use serde_json::{Value, json};
use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::rc::Rc;
use std::time::{Duration, Instant};
use webkit6::javascriptcore;
use webkit6::prelude::*;

/// The name the pages post to (window.webkit.messageHandlers).
pub const CHANNEL: &str = "searchCapture";

// MARK: - asking, once per extension

pub fn key(id: &str) -> String {
    format!("extensions.capture.{id}")
}

pub fn allowed(id: &str) -> bool {
    crate::store::settings().bool(&key(id))
}

/// The extensions you let record, for Settings › Extensions.
pub fn allowed_ids() -> Vec<String> {
    let mut ids: Vec<String> = crate::store::settings()
        .keys()
        .into_iter()
        .filter_map(|k| k.strip_prefix("extensions.capture.").map(String::from))
        .filter(|id| allowed(id))
        .collect();
    ids.sort();
    ids
}

/// Taken back: asked again the next time it wants to record. Also what an
/// extension's removal runs: what it records stops, and its ids go.
pub fn forget(id: &str) {
    crate::store::settings().remove(&key(id));
    REFUSED.with(|r| r.borrow_mut().remove(id));
    stop(id);
    GRANTS.with(|g| g.borrow_mut().retain(|_, grant| grant.extension != id));
    crate::extensions_manager::changed();
}

/// It may record: it says so in its manifest, or was given it since.
pub fn declares(context: &Context) -> bool {
    context
        .web_extension
        .requested_permissions()
        .iter()
        .any(|p| p == "desktopCapture")
        || context.has_permission("desktopCapture")
}

struct Grant {
    extension: String,
    made: Instant,
}

thread_local! {
    /// Refused once, not asked again until Search starts afresh: an
    /// extension can't wear you down with the question.
    static REFUSED: RefCell<HashSet<String>> = RefCell::new(HashSet::new());
    /// When each extension's button was last pressed.
    static PRESSED: RefCell<HashMap<String, Instant>> = RefCell::new(HashMap::new());
    /// Stream ids handed out: good once, for a minute, for that extension.
    static GRANTS: RefCell<HashMap<String, Grant>> = RefCell::new(HashMap::new());
    /// Pages where Search's own getDisplayMedia call is under way.
    static IN_FLIGHT: RefCell<Vec<glib::WeakRef<webkit6::WebView>>> = const { RefCell::new(Vec::new()) };
    /// Extension pages watched for what they record, by extension.
    static WATCHED: RefCell<Vec<(String, glib::WeakRef<webkit6::WebView>)>> = const { RefCell::new(Vec::new()) };
    /// What the bench reads: the last request and its answer.
    static LAST: RefCell<Value> = const { RefCell::new(Value::Null) };
}

/// Its button was pressed (extensions_ui::press).
pub fn pressed(id: &str) {
    PRESSED.with(|p| p.borrow_mut().insert(id.to_string(), Instant::now()));
}

/// Yes from you now, or before and you have just used this extension —
/// its button within the last minute. Otherwise it is asked again: a
/// remembered yes never lets an extension take the screen on its own.
pub fn may_skip_asking(remembered: bool, pressed_ago: Option<Duration>) -> bool {
    remembered && pressed_ago.is_some_and(|d| d < Duration::from_secs(60))
}

async fn consent(context: &Context) -> bool {
    let id = context.unique_identifier.clone();
    let ago = PRESSED.with(|p| p.borrow().get(&id).map(|t| t.elapsed()));
    if may_skip_asking(allowed(&id), ago) {
        return true;
    }
    if REFUSED.with(|r| r.borrow().contains(&id)) {
        return false;
    }
    let (tx, rx) = futures_channel::oneshot::channel();
    let name = context.web_extension.display_name();
    crate::extensions_manager::ask(
        &format!("Let “{name}” record your screen?"),
        "Your desktop then asks which screen or window to share. It's asked again whenever the extension wants to record without you just using it.",
        "Allow",
        move |yes| {
            let _ = tx.send(yes);
        },
    );
    if !rx.await.unwrap_or(false) {
        REFUSED.with(|r| r.borrow_mut().insert(id));
        return false;
    }
    crate::store::settings().set(&key(&id), true);
    crate::extensions_manager::changed();
    true
}

/// A stream id: 32 hex digits from the system's randomness.
fn token() -> Option<String> {
    let mut bytes = [0u8; 16];
    std::fs::File::open("/dev/urandom")
        .and_then(|mut f| std::io::Read::read_exact(&mut f, &mut bytes))
        .ok()?;
    Some(bytes.iter().map(|b| format!("{b:02x}")).collect())
}

/// From the extension's worker, which has no page to record in: the id is
/// given now, and the recording starts when one of its pages hands it to
/// getUserMedia (`consume`). Empty when refused.
pub async fn grant(context: Rc<Context>) -> String {
    if !declares(&context) || !consent(&context).await {
        return String::new();
    }
    let Some(token) = token() else { return String::new() };
    GRANTS.with(|g| {
        let mut g = g.borrow_mut();
        g.retain(|_, grant| grant.made.elapsed() < Duration::from_secs(60));
        g.insert(
            token.clone(),
            Grant {
                extension: context.unique_identifier.clone(),
                made: Instant::now(),
            },
        );
    });
    token
}

/// An id given to this extension within the minute, taken (good once).
fn consume(token: &str, id: &str) -> bool {
    GRANTS.with(|g| {
        let mut g = g.borrow_mut();
        match g.remove(token) {
            Some(grant) => grant.extension == id && grant.made.elapsed() < Duration::from_secs(60),
            None => false,
        }
    })
}

// MARK: - the channel

/// Set on each of an extension's pages as it is made (page_view): the
/// channel, the answer to WebKit's question about display capture, and the
/// pill's watch on what it records.
pub fn attach(content: &webkit6::UserContentManager, view: &webkit6::WebView, context: &Rc<Context>) {
    if let Some(settings) = WebViewExt::settings(view) {
        settings.set_enable_media_stream(true);
        if crate::store::testing() {
            // WebKit's pretend screen, camera and microphone, so a test run
            // records with no hardware and no portal. Never outside one.
            settings.set_enable_mock_capture_devices(true);
        }
    }
    content.register_script_message_handler_with_reply(CHANNEL, None);
    let id = context.unique_identifier.clone();
    let page = view.downgrade();
    content.connect_script_message_with_reply_received(
        Some(CHANNEL),
        move |_, value: &javascriptcore::Value, reply: &webkit6::ScriptMessageReply| {
            let text = value.to_json(0).map(|s| s.to_string()).unwrap_or_default();
            let body: Value = serde_json::from_str(&text).unwrap_or(Value::Null);
            let reply = reply.clone();
            let answer = move |v: Value| {
                let js = javascriptcore::Context::new();
                reply.return_value(&javascriptcore::Value::from_json(&js, &v.to_string()));
            };
            let (Some(view), Some(context)) = (page.upgrade(), controller::shared().context(&id)) else {
                answer(json!({"error": "NotAllowedError", "message": "Not allowed here"}));
                return true;
            };
            // Only one of its own pages, as it is now.
            if !view.uri().is_some_and(|u| context.owns(&u)) {
                answer(json!({"error": "NotAllowedError", "message": "Not allowed here"}));
                return true;
            }
            glib::MainContext::default().spawn_local(async move {
                let op = body.get("op").and_then(Value::as_str).unwrap_or("").to_string();
                let said = take(&op, &body, &context, &view).await;
                LAST.with(|l| *l.borrow_mut() = json!({"op": op, "answer": said.clone()}));
                answer(said);
            });
            true
        },
    );
    let page = view.downgrade();
    view.connect_permission_request(move |_, request| {
        let Some(media) = request.downcast_ref::<webkit6::UserMediaPermissionRequest>() else {
            return false;
        };
        let display = unsafe {
            use gtk::glib::translate::ToGlibPtr;
            webkit6::ffi::webkit_user_media_permission_is_for_display_device(media.to_glib_none().0) != 0
        };
        if !display {
            return false;
        }
        // Yes only while Search's own call is under way in this page: no
        // for anything else, however the extension got hold of
        // getDisplayMedia.
        let ours = page.upgrade().is_some_and(|v| in_flight(&v));
        if ours {
            request.allow();
        } else {
            request.deny();
        }
        true
    });
    watch(view, &context.unique_identifier);
}

fn in_flight(view: &webkit6::WebView) -> bool {
    IN_FLIGHT.with(|f| f.borrow().iter().any(|w| w.upgrade().as_ref() == Some(view)))
}

/// One request from a page, answered.
async fn take(op: &str, body: &Value, context: &Rc<Context>, view: &webkit6::WebView) -> Value {
    if op == "lend" {
        return json!({"ok": true});
    }
    if !declares(context) && op != "display" {
        return json!({"error": "NotAllowedError", "message": "It didn't ask to record your screen"});
    }
    let video = body.get("video").cloned().unwrap_or(Value::Bool(true));
    match op {
        // chooseDesktopMedia from a page, or its own getDisplayMedia: asked,
        // and recorded right away in that page.
        "choose" | "display" => {
            let Some(token) = token() else {
                return json!({"error": "NotAllowedError", "message": "Permission denied"});
            };
            if !consent(context).await {
                return json!({"error": "NotAllowedError", "message": "Permission denied"});
            }
            record(view, &token, &video, context).await
        }
        // An id the worker was given, handed to getUserMedia in a page.
        "consume" => {
            let token = body.get("token").and_then(Value::as_str).unwrap_or("");
            if !consume(token, &context.unique_identifier) {
                return json!({"error": "NotAllowedError", "message": "Invalid state"});
            }
            record(view, token, &video, context).await
        }
        _ => json!({"error": "NotSupportedError", "message": "Unknown request"}),
    }
}

/// The page on screen, then getDisplayMedia called in it by Search.
async fn record(view: &webkit6::WebView, token: &str, video: &Value, context: &Rc<Context>) -> Value {
    bring_forward(view);
    IN_FLIGHT.with(|f| f.borrow_mut().push(view.downgrade()));
    let answer = force(view, token, video).await;
    IN_FLIGHT.with(|f| f.borrow_mut().retain(|w| w.upgrade().is_some_and(|v| v != *view)));
    if answer.get("ok") == Some(&Value::Bool(true)) {
        watch(view, &context.unique_identifier);
        return json!({"ok": true, "token": token});
    }
    answer
}

async fn force(view: &webkit6::WebView, token: &str, video: &Value) -> Value {
    let args = glib::VariantDict::new(None);
    args.insert("token", token);
    args.insert("video", video.to_string());
    let (tx, rx) = futures_channel::oneshot::channel();
    // Called by the app, so WebKit counts it as a click: the page's own
    // getDisplayMedia, kept by the shim before any of the extension's code
    // ran, is called at once, before any await.
    view.call_async_javascript_function(
        "return await globalThis[Symbol.for('search.capture')](token, JSON.parse(video));",
        Some(&args.end()),
        None,
        None,
        gtk::gio::Cancellable::NONE,
        move |r| {
            let said = match r {
                Ok(v) => v
                    .to_json(0)
                    .and_then(|s| serde_json::from_str::<Value>(&s).ok())
                    .unwrap_or_else(|| json!({"error": "AbortError", "message": "No answer"})),
                Err(e) => json!({"error": "AbortError", "message": e.to_string()}),
            };
            let _ = tx.send(said);
        },
    );
    rx.await
        .unwrap_or_else(|_| json!({"error": "AbortError", "message": "No answer"}))
}

/// WebKit won't start a recording in a page that isn't on screen: a page in
/// a tab is brought forward. Never in a test run.
fn bring_forward(view: &webkit6::WebView) {
    if crate::store::testing() {
        return;
    }
    for browser in crate::extension_api::browsers() {
        let found = browser
            .tabs
            .borrow()
            .iter()
            .find(|t| t.built().as_ref() == Some(view))
            .map(|t| t.id.clone());
        if let Some(id) = found {
            browser.select(&id);
            if let Some(w) = crate::windows::all().into_iter().find(|w| Rc::ptr_eq(&w.browser, &browser)) {
                w.window.present();
            }
            return;
        }
    }
}

// MARK: - what is recording

/// One extension's captures, in words.
pub fn what(screen: bool, camera: bool, microphone: bool) -> Option<&'static str> {
    Some(match (screen, camera, microphone) {
        (true, _, _) => "is recording your screen",
        (false, true, true) => "is using your camera and microphone",
        (false, true, false) => "is using your camera",
        (false, false, true) => "is using your microphone",
        (false, false, false) => return None,
    })
}

/// A page of an extension's, watched for as long as it lasts: whatever the
/// extension's own code does, the pill says what it records.
fn watch(view: &webkit6::WebView, id: &str) {
    let known = WATCHED.with(|w| {
        let mut w = w.borrow_mut();
        w.retain(|(_, v)| v.upgrade().is_some());
        if w.iter().any(|(_, v)| v.upgrade().as_ref() == Some(view)) {
            return true;
        }
        w.push((id.to_string(), view.downgrade()));
        false
    });
    if known {
        return;
    }
    for property in ["camera-capture-state", "microphone-capture-state", "display-capture-state"] {
        view.connect_notify_local(Some(property), |_, _| changed());
    }
    view.connect_destroy(|_| {
        glib::idle_add_local_once(changed);
    });
}

fn line_id(id: &str) -> String {
    format!("extension|{id}")
}

/// The pill's extension lines, made again from what the watched pages
/// record; the tabs' own lines are left as they are.
fn changed() {
    use crate::recording_indicator::{self as pill, Line};
    let on = |s: webkit6::MediaCaptureState| s != webkit6::MediaCaptureState::None;
    let mut by: HashMap<String, (bool, bool, bool)> = HashMap::new();
    WATCHED.with(|w| {
        let mut w = w.borrow_mut();
        w.retain(|(_, v)| v.upgrade().is_some());
        for (id, v) in w.iter() {
            let Some(v) = v.upgrade() else { continue };
            let entry = by.entry(id.clone()).or_default();
            entry.0 |= on(v.display_capture_state());
            entry.1 |= on(v.camera_capture_state());
            entry.2 |= on(v.microphone_capture_state());
        }
    });
    let mut lines: Vec<Line> = pill::lines()
        .into_iter()
        .filter(|l| !l.id.starts_with("extension|"))
        .collect();
    let mut mine: Vec<Line> = Vec::new();
    for (id, (screen, camera, microphone)) in by {
        let Some(said) = what(screen, camera, microphone) else { continue };
        let name = controller::shared()
            .context(&id)
            .map(|c| c.web_extension.display_name())
            .unwrap_or_else(|| "An extension".into());
        let i = id.clone();
        pill::on_stop(&line_id(&id), move || stop(&i));
        mine.push(Line {
            id: line_id(&id),
            name,
            what: said.to_string(),
            dismissible: false,
        });
    }
    mine.sort_by(|a, b| a.name.cmp(&b.name));
    lines.extend(mine);
    pill::update(lines);
}

/// Stop: everything the extension is capturing ends, and its pages see
/// their tracks end.
pub fn stop(id: &str) {
    let views: Vec<webkit6::WebView> = WATCHED.with(|w| {
        w.borrow()
            .iter()
            .filter(|(i, _)| i == id)
            .filter_map(|(_, v)| v.upgrade())
            .collect()
    });
    for v in views {
        v.set_display_capture_state(webkit6::MediaCaptureState::None);
        v.set_camera_capture_state(webkit6::MediaCaptureState::None);
        v.set_microphone_capture_state(webkit6::MediaCaptureState::None);
    }
}

/// What the bench sees.
pub fn state() -> Value {
    json!({
        "grants": GRANTS.with(|g| g.borrow().len()),
        "last": LAST.with(|l| l.borrow().clone()),
        "allowed": allowed_ids(),
        "watching": WATCHED.with(|w| w.borrow().iter().filter(|(_, v)| v.upgrade().is_some()).count()),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_remembered_yes_needs_a_fresh_press() {
        assert!(may_skip_asking(true, Some(Duration::from_secs(5))));
        assert!(!may_skip_asking(true, Some(Duration::from_secs(61))));
        assert!(!may_skip_asking(true, None));
        assert!(!may_skip_asking(false, Some(Duration::from_secs(1))));
    }

    #[test]
    fn a_stream_id_is_good_once_for_its_own_extension() {
        GRANTS.with(|g| {
            g.borrow_mut().insert("t1".into(), Grant { extension: "abc".into(), made: Instant::now() });
            g.borrow_mut().insert("t2".into(), Grant { extension: "abc".into(), made: Instant::now() });
        });
        assert!(consume("t1", "abc"));
        assert!(!consume("t1", "abc"));
        assert!(!consume("t2", "other"));
        // Tried by another extension, it is gone for its own too.
        assert!(!consume("t2", "abc"));
        assert!(!consume("nope", "abc"));
    }

    #[test]
    fn tokens_are_long_and_fresh() {
        let (a, b) = (token().unwrap(), token().unwrap());
        assert_eq!(a.len(), 32);
        assert!(a.chars().all(|c| c.is_ascii_hexdigit()));
        assert_ne!(a, b);
    }

    #[test]
    fn what_an_extension_records_in_words() {
        assert_eq!(what(true, true, true), Some("is recording your screen"));
        assert_eq!(what(false, true, true), Some("is using your camera and microphone"));
        assert_eq!(what(false, false, true), Some("is using your microphone"));
        assert_eq!(what(false, false, false), None);
    }
}
