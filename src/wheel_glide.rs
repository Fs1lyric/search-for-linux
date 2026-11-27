//! Port of WheelGlide.swift: a mouse wheel's notches, glided.
//!
//! Upstream takes each notch from the page and hands it back as small steps
//! in points, eased over about a sixth of a second, because WebKit on the Mac
//! moves the whole notch in one frame. WebKitGTK eases a wheel's notches
//! itself when its smooth scrolling is on (WebKitSettings
//! enable-smooth-scrolling, the same ScrollAnimator), and leaves a touchpad's
//! scroll, which comes in points, alone; so the switch is that setting, set
//! on every page as it is built (web.rs) and on the pages already up when it
//! changes.

use webkit6::prelude::*;

/// Settings › Keyboard & Mouse › Smooth scrolling with a mouse wheel.
pub fn on() -> bool {
    crate::prefs::with(|p| p.wheel_glides())
}

/// One page's view told.
pub fn apply(view: &webkit6::WebView, on: bool) {
    if let Some(s) = WebViewExt::settings(view) {
        s.set_enable_smooth_scrolling(on);
    }
}

/// The pages already up follow the switch.
pub fn follow() {
    crate::prefs::watch(|k| {
        if k != "wheel.smooth" {
            return;
        }
        let on = on();
        for w in crate::windows::all() {
            let b = &w.browser;
            let mut tabs = b.tabs.borrow().clone();
            for (parked, _) in b.parked.borrow().values() {
                tabs.extend(parked.iter().cloned());
            }
            for tab in tabs {
                if let Some(v) = tab.built() {
                    apply(&v, on);
                }
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn on_by_default() {
        assert_eq!(
            crate::prefs::Preferences::bool_default("wheel.smooth"),
            Some(true)
        );
    }

    #[test]
    fn a_page_follows_the_switch() {
        crate::move_picked::tests::on_webkit(|| {
            let v = webkit6::WebView::builder()
                .settings(&crate::web::settings(false))
                .build();
            apply(&v, false);
            assert!(!WebViewExt::settings(&v).unwrap().enables_smooth_scrolling());
            apply(&v, true);
            assert!(WebViewExt::settings(&v).unwrap().enables_smooth_scrolling());
        });
    }
}
