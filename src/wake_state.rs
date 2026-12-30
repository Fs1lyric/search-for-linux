#![forbid(unsafe_code)]

use std::sync::atomic::{AtomicUsize, Ordering};
use webkit6::glib;
use webkit6::prelude::*;

const MAX_TAB_BYTES: usize = 512 * 1024;
const MAX_TOTAL_BYTES: usize = 8 * 1024 * 1024;
static RETAINED_BYTES: AtomicUsize = AtomicUsize::new(0);

#[derive(Clone, Copy)]
enum WakeLoad {
    AwaitingStart,
    Started,
    Committed,
    Failed,
}

/// A suspended tab's WebKit history, kept only in memory and bound to the
/// original network session. Dropping it releases its share of the budget.
pub(super) struct WakeState {
    bytes: glib::Bytes,
    session: glib::WeakRef<webkit6::NetworkSession>,
    space: String,
    uri: String,
    scroll: Option<(f64, f64)>,
    load: WakeLoad,
}

impl WakeState {
    pub(super) fn capture(
        view: &webkit6::WebView,
        space: &str,
        uri: &str,
        scroll: Option<(f64, f64)>,
    ) -> Option<Self> {
        let network_session = view.network_session()?;
        let history = view.back_forward_list()?;
        let current = history.current_item()?;
        // Do not try to replay a client-side route that the live view never
        // fetched. Fragments can share the fetched document.
        let fetched = view.main_resource()?.uri()?;
        if network_session.is_ephemeral()
            || current.uri().as_deref() != Some(uri)
            || fetched.split('#').next() != uri.split('#').next()
            || scroll.is_some_and(|(x, y)| !x.is_finite() || !y.is_finite())
            || !std::iter::once(current)
                .chain(history.back_list())
                .chain(history.forward_list())
                .all(|item| {
                    item.uri().is_some_and(|uri| replayable_uri(&uri))
                        && item.original_uri().is_some_and(|uri| replayable_uri(&uri))
                })
        {
            return None;
        }

        let bytes = view.session_state()?.serialize()?;
        let len = bytes.len();
        if len == 0 || len > MAX_TAB_BYTES {
            return None;
        }
        RETAINED_BYTES
            .fetch_update(Ordering::Relaxed, Ordering::Relaxed, |used| {
                (used + len <= MAX_TOTAL_BYTES).then_some(used + len)
            })
            .ok()?;
        Some(Self {
            bytes,
            session: network_session.downgrade(),
            space: space.to_owned(),
            uri: uri.to_owned(),
            scroll,
            load: WakeLoad::AwaitingStart,
        })
    }

    pub(super) fn belongs_to(&self, view: &webkit6::WebView, space: &str, uri: &str) -> bool {
        self.space == space
            && self.uri == uri
            && self
                .session
                .upgrade()
                .is_some_and(|session| view.network_session().as_ref() == Some(&session))
    }

    /// The binding imports the list without starting navigation.
    pub(super) fn restore_history(
        &self,
        view: &webkit6::WebView,
    ) -> Option<webkit6::BackForwardListItem> {
        let state = webkit6::WebViewSessionState::new(&self.bytes);
        view.restore_session_state(&state);
        view.back_forward_list()?
            .current_item()
            .filter(|item| item.uri().as_deref() == Some(self.uri.as_str()))
    }

    /// Retry the restored GET history item instead of reloading the blank view.
    pub(super) fn retry_item(
        &mut self,
        view: &webkit6::WebView,
    ) -> Option<webkit6::BackForwardListItem> {
        if !matches!(self.load, WakeLoad::Failed) {
            return None;
        }
        let item = view
            .back_forward_list()?
            .current_item()
            .filter(|item| item.uri().as_deref() == Some(self.uri.as_str()))?;
        self.load = WakeLoad::AwaitingStart;
        Some(item)
    }

    pub(super) fn load_changed(
        &mut self,
        view: &webkit6::WebView,
        event: webkit6::LoadEvent,
        failed: bool,
    ) -> bool {
        match (event, self.load) {
            (webkit6::LoadEvent::Started, WakeLoad::AwaitingStart) => {
                self.load = WakeLoad::Started;
                false
            }
            (webkit6::LoadEvent::Started, _) => true,
            (webkit6::LoadEvent::Committed, WakeLoad::Started)
                if view.uri().as_deref() == Some(self.uri.as_str()) =>
            {
                self.load = WakeLoad::Committed;
                false
            }
            (webkit6::LoadEvent::Finished, WakeLoad::Started | WakeLoad::Committed) if failed => {
                self.load = WakeLoad::Failed;
                false
            }
            (webkit6::LoadEvent::Finished, WakeLoad::Committed) => {
                if !failed && let Some(offset) = self.scroll {
                    crate::kept_scroll::after_wake(view, &self.uri, offset);
                }
                true
            }
            (webkit6::LoadEvent::Committed | webkit6::LoadEvent::Finished, _) => true,
            _ => false,
        }
    }
}

impl Drop for WakeState {
    fn drop(&mut self) {
        RETAINED_BYTES.fetch_sub(self.bytes.len(), Ordering::Relaxed);
    }
}

fn replayable_uri(uri: &str) -> bool {
    url::Url::parse(uri).is_ok_and(|url| {
        matches!(url.scheme(), "http" | "https")
            && url.username().is_empty()
            && url.password().is_none()
    })
}
