//! Port of RecordingIndicator.swift: "● example.com is sharing your screen
//! — Stop", a small pill of Search's own, floating at the foot of the
//! screen for as long as anything records — the screen, a window, the
//! camera or the microphone — with its own Stop. It never takes the keys or
//! the focus from what you are doing. A tab whose page is recording wears a
//! dot in the row.
//!
//! What differs from upstream, and why:
//!
//!  - **What is recording is WebKitGTK's to say, not an extension's.**
//!    Upstream's lines come from ExtensionCapture (B13), the only thing that
//!    records on a Mac copy; here each page says for itself, through
//!    `WebKitWebView`'s `camera-capture-state`, `microphone-capture-state`
//!    and `display-capture-state`. So the pill works for a website sharing
//!    its screen today, which is upstream's `dismissible` line, and an
//!    extension's line joins it when B13 lands: `update` takes lines from
//!    anywhere.
//!  - **Stop really stops it.** Setting a capture state back to `None` ends
//!    the capture in WebKitGTK, so Stop needs no `onStop` hook from
//!    whatever started it — upstream has to ask the extension.
//!  - **The lending half (phase 2) is not ported.** Upstream lends an
//!    extension's offscreen document to the pill as a 2×2 point view,
//!    because WebKit won't start a capture from a page nobody sees.
//!    WebKitGTK has no offscreen documents (they come with B13, if at all),
//!    so there is nothing to lend and nothing waiting on it. In DROPPED.md.
//!  - **Where the pill sits is the compositor's to say.** A Mac panel can
//!    name its level (`.statusBar`), join every Space and sit at the foot of
//!    the screen. A Wayland client can do none of that: GTK4 has no
//!    always-on-top and no way to place a window on the screen. So the pill
//!    is an undecorated window that never takes the focus, and the dot in
//!    the row is what makes a recording findable whatever the compositor
//!    does with it.

use gtk::prelude::*;
use std::cell::RefCell;
use std::collections::BTreeMap;
use std::rc::Rc;

/// One line of the pill: who is recording, and what.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Line {
    pub id: String,
    /// The site, or the extension's name.
    pub name: String,
    /// "is sharing your screen", "is using your camera and microphone"…
    pub what: String,
    /// A website sharing its screen: its line can be closed with ✕. An
    /// extension's recording can't be, so it is never out of sight.
    pub dismissible: bool,
}

/// What `what` says for a page, from the three capture states. None when
/// nothing of it is recording.
pub fn what(camera: bool, microphone: bool, display: bool) -> Option<String> {
    let said = match (display, camera, microphone) {
        (true, _, _) => "is sharing your screen",
        (false, true, true) => "is using your camera and microphone",
        (false, true, false) => "is using your camera",
        (false, false, true) => "is using your microphone",
        (false, false, false) => return None,
    };
    Some(said.to_string())
}

thread_local! {
    static LINES: RefCell<Vec<Line>> = const { RefCell::new(Vec::new()) };
    /// Lines whose ✕ was pressed, with what they said then. Only the pill is
    /// hidden: nothing stops recording. A line that goes away (the share
    /// ended) is forgotten here, so the next share shows again, and one that
    /// says something new (what it records changed) shows again too.
    static DISMISSED: RefCell<BTreeMap<String, String>> =
        const { RefCell::new(BTreeMap::new()) };
    /// What Stop does, by line id.
    static STOPS: RefCell<BTreeMap<String, Box<dyn Fn()>>> =
        const { RefCell::new(BTreeMap::new()) };
    static PILL: RefCell<Option<gtk::Window>> = const { RefCell::new(None) };
}

/// The lines as they are now: the pill is shown when there are any and gone
/// when there are none.
pub fn update(lines: Vec<Line>) {
    let same = LINES.with(|l| *l.borrow() == lines);
    if !same {
        LINES.with(|l| *l.borrow_mut() = lines.clone());
    }
    // A line that went away is forgotten, so the next share shows again.
    DISMISSED.with(|d| {
        d.borrow_mut()
            .retain(|id, what| lines.iter().any(|l| &l.id == id && &l.what == what));
    });
    settle();
}

/// Every line, closed with ✕ or not: what another part replaces its own
/// lines among (extension_capture's).
pub fn lines() -> Vec<Line> {
    LINES.with(|l| l.borrow().clone())
}

/// The lines the pill shows now: those not closed with ✕.
pub fn shown() -> Vec<Line> {
    let dismissed = DISMISSED.with(|d| d.borrow().clone());
    LINES.with(|l| showing(&l.borrow(), &dismissed))
}

/// Which lines are left once `dismissed` has had its say, apart from the
/// thread's own state so it can be tested.
pub fn showing(lines: &[Line], dismissed: &BTreeMap<String, String>) -> Vec<Line> {
    lines
        .iter()
        .filter(|line| dismissed.get(&line.id) != Some(&line.what))
        .cloned()
        .collect()
}

/// A line's ✕: the pill stops showing it. The share itself goes on.
pub fn dismiss(id: &str) {
    let line = LINES.with(|l| {
        l.borrow()
            .iter()
            .find(|x| x.id == id && x.dismissible)
            .cloned()
    });
    let Some(line) = line else { return };
    DISMISSED.with(|d| {
        d.borrow_mut().insert(line.id, line.what);
    });
    settle();
}

/// A line's Stop.
pub fn stop(id: &str) {
    STOPS.with(|s| {
        if let Some(f) = s.borrow().get(id) {
            f()
        }
    });
}

/// What Stop should do for a line, said by whatever is recording.
pub fn on_stop(id: &str, f: impl Fn() + 'static) {
    STOPS.with(|s| {
        s.borrow_mut().insert(id.to_string(), Box::new(f));
    });
}

/// Up while anything records, down otherwise. A test run keeps it off every
/// screen, whatever it would show: its model is what is tested here.
fn settle() {
    let lines = shown();
    if lines.is_empty() {
        PILL.with(|p| {
            if let Some(w) = p.borrow_mut().take() {
                w.close();
            }
        });
        return;
    }
    if crate::store::testing() {
        return;
    }
    let window = PILL.with(|p| {
        if let Some(w) = p.borrow().clone() {
            return w;
        }
        let made = pill();
        *p.borrow_mut() = Some(made.clone());
        made
    });
    window.set_child(Some(&rows(&lines)));
    if !window.is_visible() {
        window.present();
    }
}

/// The pill's own window: undecorated, never the focus, as small as what it
/// says.
fn pill() -> gtk::Window {
    let w = gtk::Window::builder()
        .decorated(false)
        .resizable(false)
        .can_focus(false)
        .focusable(false)
        .title("Recording")
        .build();
    w.add_css_class("search");
    w.add_css_class("recording-pill");
    w
}

/// What the pill draws: a line per thing recording, each with Stop.
fn rows(lines: &[Line]) -> gtk::Widget {
    let column = gtk::Box::new(gtk::Orientation::Vertical, 4);
    column.set_margin_top(7);
    column.set_margin_bottom(7);
    column.set_margin_start(14);
    column.set_margin_end(7);
    for line in lines {
        let row = gtk::Box::new(gtk::Orientation::Horizontal, 8);
        // The pill's one colour: a recording is known at a glance by its red
        // dot, as in Chrome and Loom.
        let dot = gtk::DrawingArea::new();
        dot.set_size_request(7, 7);
        dot.set_valign(gtk::Align::Center);
        dot.add_css_class("recording-dot");
        dot.set_draw_func(|_, cr, w, h| {
            let r = (w.min(h) as f64) / 2.0;
            cr.set_source_rgb(1.0, 0.27, 0.23);
            cr.arc(
                w as f64 / 2.0,
                h as f64 / 2.0,
                r,
                0.0,
                std::f64::consts::TAU,
            );
            let _ = cr.fill();
        });
        row.append(&dot);
        let said = gtk::Label::new(None);
        said.set_markup(&format!(
            "<b>{}</b> {}",
            glib_escape(&line.name),
            glib_escape(&line.what)
        ));
        said.set_ellipsize(gtk::pango::EllipsizeMode::End);
        row.append(&said);
        let gap = gtk::Box::new(gtk::Orientation::Horizontal, 0);
        gap.set_hexpand(true);
        gap.set_size_request(12, -1);
        row.append(&gap);
        let stop_it = gtk::Button::with_label("Stop");
        stop_it.add_css_class("plain-button");
        stop_it.set_tooltip_text(Some(&format!("Stop {}", line.name)));
        let id = line.id.clone();
        stop_it.connect_clicked(move |_| stop(&id));
        row.append(&stop_it);
        if line.dismissible {
            let hide = gtk::Button::from_icon_name("window-close-symbolic");
            hide.add_css_class("flat");
            hide.set_tooltip_text(Some("Hide this"));
            let id = line.id.clone();
            hide.connect_clicked(move |_| dismiss(&id));
            row.append(&hide);
        }
        column.append(&row);
    }
    column.upcast()
}

fn glib_escape(text: &str) -> String {
    gtk::glib::markup_escape_text(text).to_string()
}

/// Set on a page as it is made: what it records is a line of the pill, and
/// a dot on its tab.
pub fn watch(view: &webkit6::WebView, tab: &Rc<crate::tab::Tab>) {
    let look = {
        let tab = Rc::downgrade(tab);
        move |v: &webkit6::WebView| {
            let Some(tab) = tab.upgrade() else { return };
            look_at(v, &tab);
        }
    };
    for property in [
        "camera-capture-state",
        "microphone-capture-state",
        "display-capture-state",
    ] {
        let look = look.clone();
        view.connect_notify_local(Some(property), move |v, _| look(v));
    }
}

/// Whether anything of a page is recording, and what it is called.
fn look_at(view: &webkit6::WebView, tab: &Rc<crate::tab::Tab>) {
    use webkit6::prelude::*;
    let on = |s: webkit6::MediaCaptureState| s != webkit6::MediaCaptureState::None;
    let (camera, microphone, display) = (
        on(view.camera_capture_state()),
        on(view.microphone_capture_state()),
        on(view.display_capture_state()),
    );
    let said = what(camera, microphone, display);
    tab.recording.set(said.is_some());
    tab.tell(crate::tab::Change::Look);
    let id = format!("tab|{}", tab.id);
    let mut lines: Vec<Line> =
        LINES.with(|l| l.borrow().iter().filter(|x| x.id != id).cloned().collect());
    if let Some(what) = said {
        let name = tab
            .page_address()
            .as_deref()
            .map(crate::site_notifications::said)
            .unwrap_or_else(|| "This page".into());
        // A website's line can be closed with ✕, as upstream's is.
        lines.push(Line {
            id: id.clone(),
            name,
            what,
            dismissible: true,
        });
        let view = view.clone();
        on_stop(&id, move || {
            view.set_camera_capture_state(webkit6::MediaCaptureState::None);
            view.set_microphone_capture_state(webkit6::MediaCaptureState::None);
            view.set_display_capture_state(webkit6::MediaCaptureState::None);
        });
    } else {
        STOPS.with(|s| {
            s.borrow_mut().remove(&id);
        });
    }
    update(lines);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn line(id: &str, what: &str, dismissible: bool) -> Line {
        Line {
            id: id.into(),
            name: "example.com".into(),
            what: what.into(),
            dismissible,
        }
    }

    #[test]
    fn what_each_recording_says() {
        assert_eq!(what(false, false, false), None);
        assert_eq!(what(true, false, false).unwrap(), "is using your camera");
        assert_eq!(
            what(false, true, false).unwrap(),
            "is using your microphone"
        );
        assert_eq!(
            what(true, true, false).unwrap(),
            "is using your camera and microphone"
        );
        // The screen is said on its own, whatever else is on with it: it is
        // the one worth saying.
        assert_eq!(what(true, true, true).unwrap(), "is sharing your screen");
        assert_eq!(what(false, false, true).unwrap(), "is sharing your screen");
    }

    #[test]
    fn a_closed_line_stops_showing() {
        let lines = vec![line("a", "is sharing your screen", true)];
        let mut dismissed = BTreeMap::new();
        assert_eq!(showing(&lines, &dismissed).len(), 1);
        dismissed.insert("a".to_string(), "is sharing your screen".to_string());
        assert!(showing(&lines, &dismissed).is_empty());
    }

    #[test]
    fn a_line_that_says_something_new_shows_again() {
        let dismissed = BTreeMap::from([("a".to_string(), "is using your camera".to_string())]);
        // What it records changed: it is not the line that was closed.
        let lines = vec![line("a", "is sharing your screen", true)];
        assert_eq!(showing(&lines, &dismissed).len(), 1);
    }

    #[test]
    fn the_share_ending_forgets_the_close() {
        update(vec![line("a", "is sharing your screen", true)]);
        dismiss("a");
        assert!(shown().is_empty());
        // The share ended…
        update(Vec::new());
        // …and the next one shows, though nobody took the close back.
        update(vec![line("a", "is sharing your screen", true)]);
        assert_eq!(shown().len(), 1);
        update(Vec::new());
    }

    #[test]
    fn an_extension_line_can_never_be_hidden() {
        update(vec![line("ext|loom", "is recording your screen", false)]);
        dismiss("ext|loom");
        assert_eq!(shown().len(), 1, "an extension's line has no ✕");
        update(Vec::new());
    }

    #[test]
    fn stop_runs_what_was_said_for_that_line() {
        let ran = Rc::new(std::cell::Cell::new(0));
        let mine = ran.clone();
        on_stop("a", move || mine.set(mine.get() + 1));
        stop("a");
        assert_eq!(ran.get(), 1);
        // Another line's Stop is not this one's.
        stop("b");
        assert_eq!(ran.get(), 1);
    }
}
