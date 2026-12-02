//! Port of Links.swift: links from elsewhere. A click in Thunderbird, in
//! Slack, in a PDF: the desktop hands the address to whichever app owns
//! http (the .desktop file says Search does), and this is how Search takes it.
//!
//! Addresses can arrive before the window has been built, so they wait here
//! until the browser says it is ready for them.
//!
//! Linux: macOS's Apple Events become GApplication's `open` signal (and the
//! command line); NSWorkspace's default-browser calls become `xdg-settings`.
//! Little, LinkChooser, Mail and SpaceRoutes hand-offs come with their ports.

use crate::browser::BrowserRef;
use gtk::prelude::*;
use std::cell::RefCell;

thread_local! {
    /// Set while the panel itself hands over the link it was asked about.
    static ASKED: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    /// Where an address goes once there is somewhere for it to go.
    static DELIVER: RefCell<Option<BrowserRef>> = const { RefCell::new(None) };
    /// Addresses that arrived first.
    static WAITING: RefCell<Vec<String>> = const { RefCell::new(Vec::new()) };
    static ASKING_TO_QUIT: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// Whether the app has finished launching: a link that comes before then is
/// what launched it.
static LAUNCHED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

pub fn launched() -> bool {
    LAUNCHED.load(std::sync::atomic::Ordering::Relaxed)
}

pub fn set_launched() {
    LAUNCHED.store(true, std::sync::atomic::Ordering::Relaxed);
}

/// Only the user's Quit command asks. `then(true)` quits.
/// (NSAlert.runModal has no GTK twin: the answer comes back through `then`.)
pub fn should_quit(parent: Option<&gtk::Window>, then: impl FnOnce(bool) + 'static) {
    if ASKING_TO_QUIT.get() {
        return then(false);
    }
    if !crate::prefs::with(|p| p.confirms_quit()) {
        return then(true);
    }
    ASKING_TO_QUIT.set(true);
    let alert = gtk::AlertDialog::builder()
        .message("Quit Search?")
        .detail("Your windows and tabs will close.")
        .buttons(["Quit", "Cancel"])
        // Making Cancel the Return default; Escape cancels too.
        .default_button(1)
        .cancel_button(1)
        .modal(true)
        .build();
    alert.choose(parent, gtk::gio::Cancellable::NONE, move |answer| {
        ASKING_TO_QUIT.set(false);
        then(matches!(answer, Ok(0)));
    });
}

/// The nearest thing to a crash reporter a browser with no server can have:
/// nothing is sent anywhere, but one line, appended to crash.log, so it
/// survives the crash that is about to end the process.
pub fn watch_for_trouble() {
    let before = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        let line = format!(
            "{} — panic: {}\n{}\n\n",
            glib_now(),
            info,
            std::backtrace::Backtrace::force_capture()
        );
        let file = crate::store::file("crash.log");
        let _ = std::fs::create_dir_all(crate::store::folder());
        use std::io::Write;
        if let Ok(mut f) = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(&file)
        {
            let _ = f.write_all(line.as_bytes());
        }
        before(info);
    }));
}

fn glib_now() -> String {
    gtk::glib::DateTime::now_local()
        .and_then(|d| d.format("%Y-%m-%d %H:%M:%S %z"))
        .map(|s| s.to_string())
        .unwrap_or_default()
}

/// Whether a link came while the app was hidden, or behind another app: it
/// is so now, or stopped being so less than a second ago.
pub fn came_while(now: bool, ended_ago: Option<f64>) -> bool {
    now || ended_ago.unwrap_or(f64::INFINITY) < 1.0
}

/// The browser, once it has a window. Anything that came earlier is handed
/// over now: the first page into the blank tab already there, the others
/// behind it, a few frames apart, in the order they came.
pub fn hand(browser: &BrowserRef) {
    // Only the first window's arrival starts the delivery.
    if DELIVER.with(|d| d.borrow().is_some()) {
        return;
    }
    DELIVER.with(|d| *d.borrow_mut() = Some(browser.clone()));
    let early: Vec<String> = WAITING.with(|w| std::mem::take(&mut *w.borrow_mut()));
    let Some(first) = early.first().cloned() else {
        return;
    };
    let b = browser.clone();
    once_shown(move || {
        arrive_in(&b.routed(&first).unwrap_or_else(|| b.clone()), &first);
        for (n, url) in early.into_iter().skip(1).enumerate() {
            let b = b.clone();
            gtk::glib::timeout_add_local_once(
                std::time::Duration::from_millis(150 * (n as u64 + 1)),
                move || {
                    // One a rule sends to a space opens there, in front.
                    match b.routed(&url) {
                        Some(routed) => {
                            routed.open(Some(&url), false);
                        }
                        None => {
                            b.open(Some(&url), true);
                        }
                    }
                },
            );
        }
    });
}

/// The window is gone: links wait again until the next one says it's ready.
pub fn window_closed(browser: &BrowserRef) {
    DELIVER.with(|d| {
        let mut d = d.borrow_mut();
        if d.as_ref().is_some_and(|x| std::rc::Rc::ptr_eq(x, browser)) {
            *d = None;
        }
    });
}

/// Runs once the window is actually showing, one turn of the main loop
/// after that. Gives up waiting after a second or so and runs anyway.
pub fn once_shown(then: impl FnOnce() + 'static) {
    fn attempt(then: Box<dyn FnOnce()>, tries: u32) {
        let shown = gtk::Window::list_toplevels().iter().any(|w| w.is_mapped());
        if shown || tries > 40 {
            gtk::glib::idle_add_local_once(then);
        } else {
            gtk::glib::timeout_add_local_once(std::time::Duration::from_millis(30), move || {
                attempt(then, tries + 1)
            });
        }
    }
    attempt(Box::new(then), 0);
}

/// In a tab of `browser`: the blank tab you're on takes it, otherwise a new
/// tab in front.
fn arrive_in(browser: &BrowserRef, url: &str) {
    // An email link, with a webmail chosen: its compose page in a tab, and
    // with none chosen, the app that takes email links (Webmail.swift).
    if crate::webmail::took(browser, url) {
        return;
    }
    // On in Settings › General, a link from another app opens in a small
    // window of its own, in front of the app it came from; the browser's
    // window stays where it was (Little.swift).
    if crate::prefs::with(|p| p.little_links()) {
        return open_little(url, browser);
    }
    match browser.active() {
        Some(tab) if tab.is_blank() => tab.go(url),
        _ => {
            browser.open(Some(url), false);
        }
    }
}

/// Links.openLittle: the address in a small window, for the space a rule
/// chose for it (space_routes.rs) or the window's own.
pub fn open_little(url: &str, browser: &BrowserRef) {
    let space = browser.space.borrow().clone();
    crate::little::show_url(url, browser, true, Some(&space));
}

/// What another app may hand over: a web address, an email link, or a page
/// on this computer as an address (Python's webbrowser hands file://).
pub fn takes(url: &str) -> bool {
    let scheme = url
        .split_once(':')
        .map(|(s, _)| s.to_ascii_lowercase())
        .unwrap_or_default();
    scheme.starts_with("http") || scheme == "mailto" || scheme == "file"
}

/// An address from outside the window: into the window that's there, or
/// kept until there is one.
pub fn take(url: &str) {
    if !takes(url) {
        return;
    }
    // For whoever turned on asking which space (link_chooser_panel.rs):
    // the panel asks first.
    if !ASKED.with(|a| a.get()) && crate::link_chooser_panel::asks_space(url) {
        crate::link_chooser_panel::shared().ask(url, None, None);
        return;
    }
    let delivered = DELIVER.with(|d| {
        d.borrow().as_ref().map(|front| {
            // Or the window, in its space, a rule of Settings › Spaces & Pins
            // › Send links to a space sends it to (see space_routes.rs).
            let browser = front.routed(url).unwrap_or_else(|| front.clone());
            arrive_in(&browser, url);
            if !std::rc::Rc::ptr_eq(&browser, front) {
                crate::windows::show(&browser);
            }
            true
        })
    });
    if delivered.is_none() {
        WAITING.with(|w| w.borrow_mut().push(url.to_string()));
    }
}

/// ⌘⇧F, the Help menu and the About page: a draft that already knows what
/// build this is. The person still reads it and sends it themselves.
pub fn feedback_address() -> String {
    let version = env!("CARGO_PKG_VERSION");
    let os = std::fs::read_to_string("/etc/os-release")
        .ok()
        .and_then(|t| {
            t.lines().find_map(|l| {
                l.strip_prefix("PRETTY_NAME=")
                    .map(|v| v.trim_matches('"').to_string())
            })
        })
        .unwrap_or_else(|| "Linux".into());
    let subject = format!("Search feedback — {version} (linux)");
    let body = format!("\n\n—\nSearch {version}, {os}");
    format!(
        "mailto:hello@searchbrowser.app?subject={}&body={}",
        gtk::glib::Uri::escape_string(&subject, None, false),
        gtk::glib::Uri::escape_string(&body, None, false)
    )
}

pub fn write_feedback() {
    // Written in the webmail, for whoever chose one (Webmail.swift).
    if let Some(front) = crate::windows::front()
        && crate::webmail::took(&front.browser, &feedback_address())
    {
        return;
    }
    // A test run opens no other app.
    if crate::store::testing() {
        return;
    }
    let _ = gtk::gio::AppInfo::launch_default_for_uri(
        &feedback_address(),
        gtk::gio::AppLaunchContext::NONE,
    );
}

// MARK: - being the browser

/// True when this app is where links from other apps go.
pub fn is_default() -> bool {
    std::process::Command::new("xdg-settings")
        .args(["get", "default-web-browser"])
        .output()
        .ok()
        .map(|o| String::from_utf8_lossy(&o.stdout).trim() == desktop_file())
        .unwrap_or(false)
}

fn desktop_file() -> String {
    format!("{}.desktop", crate::app::APP_ID)
}

/// Asks the desktop to send http and https here. The answer arrives through
/// `done`, on the main thread.
pub fn become_default(done: impl FnOnce(bool) + 'static) {
    let file = desktop_file();
    let worked = std::process::Command::new("xdg-settings")
        .args(["set", "default-web-browser", &file])
        .status()
        .map(|s| s.success())
        .unwrap_or(false);
    gtk::glib::idle_add_local_once(move || done(worked));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn takes_web_mail_and_files() {
        assert!(takes("https://example.com"));
        assert!(takes("HTTP://example.com"));
        assert!(takes("mailto:a@b.c"));
        assert!(takes("file:///tmp/x.html"));
        assert!(!takes("javascript:alert(1)"));
        assert!(!takes("ftp://x"));
    }

    #[test]
    fn came_while_now_or_a_moment_ago() {
        assert!(came_while(true, None));
        assert!(came_while(false, Some(0.5)));
        assert!(!came_while(false, Some(1.5)));
        assert!(!came_while(false, None));
    }

    #[test]
    fn feedback_names_the_build() {
        let a = feedback_address();
        assert!(a.starts_with("mailto:hello@searchbrowser.app?subject="));
        assert!(a.contains(env!("CARGO_PKG_VERSION")));
    }
}

/// The link the space panel was asked about, in the window now on that
/// space (Links.open(_:in:little:)).
pub fn take_asked(url: &str) {
    ASKED.with(|a| a.set(true));
    take(url);
    ASKED.with(|a| a.set(false));
}
