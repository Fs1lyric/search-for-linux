//! Port of PopUnders.swift (#2025): on some streaming and download sites the
//! first click anywhere opens an ad for another site in a new tab. It comes
//! with a real click, so the pop-up rule lets it through.
//!
//! So the question is asked where every new tab is made (the view's `create`
//! signal, windows.rs), of what was pressed: a tab for another site, opened by
//! a press of the mouse that wasn't on a link to that site, is refused and
//! shows in the tab's sign as a refused pop-up does (blocked_popups.rs). The
//! link under the press comes from PopupGesture's relay, in Search's world.
//!
//! Left alone: a window opened with a size (sign in with Google, payment and
//! share windows); anything on the page's own site; the site of the link that
//! was pressed; a key or a menu item; a page you allowed pop-ups from. On
//! wherever Block Ads and Trackers is, and off where it is paused.
//!
//! WebKitGTK says whether the window was given a size only once the new view
//! is ready to show (its window properties), after the tab is made: so the
//! tab is made, and closed again at `ready-to-show` when it is refused.

/// Whether pop-unders are refused on this page: the blocker is on, and not
/// paused for the page's site.
pub fn on(page: Option<&str>) -> bool {
    let host = page
        .and_then(|p| url::Url::parse(p).ok())
        .and_then(|u| u.host_str().map(str::to_string));
    crate::shield::enabled() && !crate::shield::is_paused(host.as_deref())
}

/// Whether a new tab a page asks for on a press of the mouse is a pop-under:
/// a web page on another site than the page's, the asking frame's and the
/// pressed link's, in a window with no size.
pub fn refuses(
    target: Option<&str>,
    page: Option<&str>,
    frame_scheme: &str,
    frame_host: &str,
    link: Option<&str>,
    sized: bool,
) -> bool {
    use crate::blocked_popups::{openable, site, site_of};
    if sized {
        return false;
    }
    let Some(target_site) = site_of(openable(target).as_deref()) else {
        return false;
    };
    let own = [site_of(page), site(frame_scheme, frame_host), site_of(link)];
    !own.contains(&Some(target_site))
}

/// Whether the window WebKit made was given a size or had its toolbars
/// hidden, as a sign-in or share window is (Browser's `popup`).
pub fn sized(view: &webkit6::WebView) -> bool {
    use webkit6::prelude::*;
    let Some(p) = view.window_properties() else {
        return false;
    };
    let g = p.geometry();
    g.width() > 0 || g.height() > 0 || !p.is_toolbar_visible()
}

#[cfg(test)]
mod tests {
    /// What PopUnders refuses: another site's page in a window with no size,
    /// not the page's site, the frame's or the pressed link's.
    #[test]
    fn pop_unders_refuse_only_another_sites_unsized_tab() {
        let refuses = |target: &str, link: Option<&str>, frame: &str, sized: bool| {
            super::refuses(
                Some(target),
                Some("https://www.video.example/watch"),
                "https",
                frame,
                link,
                sized,
            )
        };
        assert!(refuses("https://worncalmy.cfd/x", None, "video.example", false));
        assert!(!refuses("https://cdn.video.example/more", None, "video.example", false));
        assert!(!refuses("https://other.example/x", Some("https://www.other.example/x"), "video.example", false));
        assert!(!refuses("https://accounts.google.com/o/oauth2", None, "video.example", true));
        assert!(!refuses("https://player.example/x", None, "player.example", false));
        assert!(!refuses("about:blank", None, "video.example", false));
    }
}
