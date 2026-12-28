//! Port of PageDrafts.swift: only a frame with a hand-edited field registers;
//! the only thing Search asks that document for is whether it still holds a
//! draft. The script is upstream's own (assets/js/PageDrafts.script.js).
//!
//! WebKitGTK's messages do not identify their frame. Keep a registration
//! until the next document instead of clearing it based on a main-frame answer.

#![forbid(unsafe_code)]

use std::cell::RefCell;
use std::collections::HashMap;
use webkit6::prelude::*;

pub const NAME: &str = "officeDrafts";
pub const SCRIPT: &str = concat!(
    include_str!("../assets/js/PageDrafts.script.js"),
    r#"
;(() => {
    let lastKey = -Infinity;
    let edited = false;
    const register = () => {
        if (edited) return;
        edited = true;
        window.webkit.messageHandlers.officeDrafts.postMessage(true);
    };
    for (const type of ['beforeinput', 'input', 'change']) {
        document.addEventListener(type, event => {
            if (event.isTrusted) register();
        }, true);
    }
    document.addEventListener('keydown', event => {
        if (event.isTrusted) lastKey = performance.now();
    }, true);
    addEventListener('pageshow', event => {
        if (event.persisted && edited) {
            window.webkit.messageHandlers.officeDrafts.postMessage(true);
        }
    });
    globalThis.__searchSleepBusy = () => edited || performance.now() - lastKey < 5000;
})();
"#
);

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
        set_frames(tab, frames(tab).saturating_add(1));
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

/// Success carries a document timing marker and optional scroll offsets.
/// The probe exports no input values, storage keys, or page content.
const SLEEP_PROBE: &str = r#"
(() => {
    const pending = [window];
    let inspected = 0;
    try {
        while (pending.length) {
            const frame = pending.pop();
            if (++inspected > 64 || frame.document.readyState !== 'complete' ||
                typeof frame.__searchSleepBusy !== 'function' || frame.__searchSleepBusy() ||
                frame.sessionStorage.length || frame.document.pictureInPictureElement ||
                frame.document.fullscreenElement) return false;
            for (const medium of frame.document.querySelectorAll('audio, video')) {
                if (!medium.paused && !medium.ended) return false;
                if (medium.webkitPresentationMode === 'picture-in-picture') return false;
            }
            if (inspected + pending.length + frame.length > 64) return false;
            for (let i = 0; i < frame.length; i++) pending.push(frame.frames[i]);
        }
        const documentStart = performance.timeOrigin;
        if (history.scrollRestoration === 'manual') return [documentStart];
        if (history.scrollRestoration !== 'auto') return false;
        return [documentStart, scrollX, scrollY];
    } catch (_) {
        return false;
    }
})()
"#;

pub(crate) enum SleepProbe {
    Ready {
        document: f64,
        scroll: Option<(f64, f64)>,
    },
    Protected,
    Unavailable,
}

pub(crate) fn probe_sleep(
    web: &webkit6::WebView,
    cancellable: &gtk::gio::Cancellable,
    done: impl FnOnce(SleepProbe) + 'static,
) {
    use serde_json::Value;
    web.evaluate_javascript(
        SLEEP_PROBE,
        Some(crate::web::WORLD),
        None,
        Some(cancellable),
        move |result| {
            let Some(value) = result
                .ok()
                .and_then(|value| value.to_json(0))
                .and_then(|json| serde_json::from_str(json.as_str()).ok())
            else {
                return done(SleepProbe::Unavailable);
            };
            done(match value {
                Value::Bool(false) => SleepProbe::Protected,
                Value::Array(values) => read_sleep_probe(&values),
                _ => SleepProbe::Unavailable,
            });
        },
    );
}

fn read_sleep_probe(values: &[serde_json::Value]) -> SleepProbe {
    let number = |value: &serde_json::Value| value.as_f64().filter(|value| value.is_finite());
    let [start, offsets @ ..] = values else {
        return SleepProbe::Unavailable;
    };
    let Some(document) = number(start) else {
        return SleepProbe::Unavailable;
    };
    let scroll = match offsets {
        [] => None,
        [x, y] => match (number(x), number(y)) {
            (Some(x), Some(y)) => Some((x, y)),
            _ => return SleepProbe::Unavailable,
        },
        _ => return SleepProbe::Unavailable,
    };
    SleepProbe::Ready { document, scroll }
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
}
