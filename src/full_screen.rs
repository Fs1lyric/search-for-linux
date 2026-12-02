//! A page's own full screen, on Linux.
//!
//! On a Mac, a video or a page that asks for full screen is lent to WebKit's
//! own full-screen window, in a Space of its own, and the browser's window is
//! left behind (see FullScreenReturn.swift, which has no counterpart here).
//! WebKitGTK has no window of its own: it fills the page's view and puts the
//! browser's window into full screen, chrome and all — so the strip of tabs
//! or the column stayed across a full-screen video.
//!
//! So the window is made the page's while it lasts, which is what upstream's
//! window does in App.swift's `immersing`: the column and the strip go, the
//! page has the screen, and everything comes back on leaving. The window
//! itself is left to WebKitGTK, which fullscreens and unfullscreens it.

use gtk::prelude::*;
use std::cell::RefCell;

thread_local! {
    /// The windows with a page filling the screen, by their address: a
    /// window is one of a few, and a page leaves full screen as it entered.
    static IMMERSED: RefCell<Vec<usize>> = const { RefCell::new(Vec::new()) };
    static WATCHERS: RefCell<Vec<Box<dyn Fn()>>> = RefCell::new(Vec::new());
}

fn key(window: &impl IsA<gtk::Window>) -> usize {
    window.as_ref().as_ptr() as usize
}

/// Is this window's page filling the screen?
pub fn immersed(window: &impl IsA<gtk::Window>) -> bool {
    let k = key(window);
    IMMERSED.with(|i| i.borrow().contains(&k))
}

/// Called when a page enters or leaves full screen, so a window can place
/// its chrome again (windows.rs's `place`).
pub fn when_it_changes(watcher: impl Fn() + 'static) {
    WATCHERS.with(|w| w.borrow_mut().push(Box::new(watcher)));
}

fn tell() {
    WATCHERS.with(|w| {
        for watcher in w.borrow().iter() {
            watcher();
        }
    });
}

/// Every page says when it goes full screen and when it comes back. The
/// signals are let through (`Proceed::Propagate`), so WebKitGTK still puts
/// the window into full screen itself and takes it out again.
pub fn watch(view: &webkit6::WebView) {
    use webkit6::prelude::*;
    view.connect_enter_fullscreen(|view| {
        if let Some(window) = view.root().and_downcast::<gtk::Window>() {
            let k = key(&window);
            IMMERSED.with(|i| {
                let mut i = i.borrow_mut();
                if !i.contains(&k) {
                    i.push(k);
                }
            });
            tell();
        }
        false
    });
    view.connect_leave_fullscreen(|view| {
        if let Some(window) = view.root().and_downcast::<gtk::Window>() {
            let k = key(&window);
            IMMERSED.with(|i| i.borrow_mut().retain(|&o| o != k));
            tell();
        }
        false
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_window_is_itself_again_on_leaving() {
        crate::move_picked::tests::on_webkit(|| {
            let window = gtk::Window::new();
            assert!(!immersed(&window), "nothing is full screen to start with");
            let k = key(&window);
            IMMERSED.with(|i| i.borrow_mut().push(k));
            assert!(immersed(&window));
            // Another window is not taken for it.
            let other = gtk::Window::new();
            assert!(!immersed(&other));
            IMMERSED.with(|i| i.borrow_mut().retain(|&o| o != k));
            assert!(!immersed(&window));
        });
    }

    /// The watchers are told, so the chrome is placed again.
    #[test]
    fn the_watchers_hear_it() {
        crate::move_picked::tests::on_webkit(|| {
            let heard = std::rc::Rc::new(std::cell::Cell::new(0));
            let count = heard.clone();
            when_it_changes(move || count.set(count.get() + 1));
            tell();
            assert!(heard.get() >= 1);
        });
    }
}
