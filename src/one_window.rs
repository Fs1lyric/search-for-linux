//! Port of OneWindow.swift: profiles in one window (idea 419; #726, #459)
//! — off unless turned on in Settings › Spaces & Pins, and only with more
//! than one profile.
//!
//! A window still belongs to one profile for its whole life
//! (profiles.rs): its pages never end up under another profile's sign-ins.
//! So choosing a space of another profile doesn't change the window's
//! profile. That profile's window takes this one's place instead, and this
//! one is tucked away, kept as it is, its pages loaded: coming back is
//! instant and nothing reloads. Together they are one merged window: one
//! of them on screen, the others tucked behind it, as if there were one.
//!
//! Closing the one on screen closes the merged window. Turned off, the
//! tucked windows come out as windows of their own.
//!
//! Every profile's spaces are listed, profile by profile, in the space's
//! menu; ⌃1–⌃9 count through them in that order; and a swipe past the
//! window's first or last space goes on to the profile before or after
//! (see swipe.rs).
//!
//! Port differences, all of them AppKit window mechanics a Wayland app
//! does not have:
//! - **No frame handed over.** `place`/`swap` put the new window at the
//!   old one's frame, on the old one's desktop, in its full screen. GTK4
//!   cannot read or set a window's place, and the compositor owns the
//!   workspace, so the window coming in is simply presented and the one
//!   going out is hidden. The size is handed over, which GTK can do.
//! - **No full-screen dance.** `FullScreenTurn`, `onActiveSpace` and
//!   `joiningActiveSpace` go with it: there is no window ordering, no
//!   collection behaviour and no macOS Space to join. A window that was
//!   full screen hands that on by asking the compositor for full screen.
//! - **No Window menu or Mission Control**, so nothing is excluded from
//!   them; a tucked window is hidden, which is what keeps it out of the
//!   compositor's own switcher.
//! - **No `isPopup`**, so `merges` is `on` alone: the port has no popup
//!   window yet (BlockedPopups is Part 3). Put the test back in `merges`
//!   when it lands.
//! - **The fold isn't handed over.** `bring` passes on `folded` and
//!   `peeking`, which keep a column that was out on the edge out in the
//!   window coming in. The port keeps one Fold for the app (windows.rs's
//!   `FOLD`), not one per window, so there is nothing to hand it to; it
//!   comes with per-window folds.
//! - Upstream's OneWindowFullScreenTests play the full-screen order-out
//!   with stand-in NSWindows. Nothing of it is ported: there is no
//!   order-out, no window ordering and no macOS Space to keep, so the
//!   whole file goes with `swap`, `onActiveSpace` and
//!   `joiningActiveSpace` (DROPPED.md).

use crate::browser::BrowserRef;
use crate::spaces::Space;
use gtk::prelude::*;

/// Turned on, with more than one profile to put in it.
pub fn on() -> bool {
    crate::prefs::with(|p| p.profiles_in_one_window()) && crate::profiles::with(|p| p.several())
}

/// The other windows of its merged window.
pub fn siblings(browser: &BrowserRef) -> Vec<BrowserRef> {
    let Some(id) = browser.merge_id.borrow().clone() else {
        return vec![];
    };
    crate::windows::all()
        .into_iter()
        .map(|w| w.browser.clone())
        .filter(|b| !std::rc::Rc::ptr_eq(b, browser) && *b.merge_id.borrow() == Some(id.clone()))
        .collect()
}

/// The one of its merged window that isn't tucked: on screen, or closed
/// and kept. None for a window of its own.
pub fn head(browser: &BrowserRef) -> Option<BrowserRef> {
    browser.merge_id.borrow().as_ref()?;
    std::iter::once(browser.clone())
        .chain(siblings(browser))
        .find(|b| !b.tucked.get())
}

/// Every merged window as it should be: exactly one of it untucked, and a
/// window left on its own no longer merged.
pub fn tidy() {
    let mut seen: Vec<String> = vec![];
    for window in crate::windows::all() {
        let browser = window.browser.clone();
        let Some(id) = browser.merge_id.borrow().clone() else {
            continue;
        };
        if seen.contains(&id) {
            continue;
        }
        seen.push(id);
        let group: Vec<BrowserRef> = std::iter::once(browser.clone())
            .chain(siblings(&browser))
            .collect();
        if group.len() == 1 {
            *browser.merge_id.borrow_mut() = None;
            if browser.tucked.get() {
                untuck(&browser);
            }
            continue;
        }
        if !group.iter().any(|b| !b.tucked.get())
            && let Some(first) = group.first()
        {
            untuck(first);
        }
    }
}

/// Profiles in one window turned off: the tucked windows come out
/// (Browsers.unmerge). Turned on with one profile it does nothing, as
/// `on` says.
pub fn watch() {
    crate::prefs::watch(|key| {
        if key == "profiles.oneWindow" && !on() {
            unmerge();
        }
    });
}

/// The one on screen closed closes its merged window: the tucked ones go
/// with it (OneWindow's "closing the one on screen").
pub fn closing(browser: &BrowserRef) {
    if browser.merge_id.borrow().is_none() || browser.tucked.get() {
        return;
    }
    for other in siblings(browser) {
        *other.merge_id.borrow_mut() = None;
        if let Some(w) = crate::windows::of(&other) {
            w.window.close();
        }
    }
    *browser.merge_id.borrow_mut() = None;
}

/// Back on screen as a window of its own, where it was.
pub fn untuck(browser: &BrowserRef) {
    browser.tucked.set(false);
    let Some(window) = crate::windows::of(browser) else {
        return;
    };
    window.window.set_visible(true);
    window.window.present();
}

impl crate::browser::Browser {
    /// Profiles in one window, in a window it applies to.
    pub fn merges(&self) -> bool {
        on()
    }

    /// Every space this window can go to, in order: its profile's, and
    /// with profiles in one window every profile's, profile by profile.
    pub fn every_space(&self) -> Vec<Space> {
        if !self.merges() {
            return self.spaces();
        }
        crate::profiles::with(|p| p.list())
            .into_iter()
            .flat_map(|profile| {
                if profile.id == self.profile {
                    self.spaces()
                } else {
                    crate::spaces::read_profile(&profile.id)
                }
            })
            .collect()
    }

    /// With profiles in one window, the profile before this window's (-1)
    /// or after it (1), in the order of the list; none at either end.
    pub fn profile_beyond(&self, step: isize) -> Option<String> {
        if !self.merges() {
            return None;
        }
        let list = crate::profiles::with(|p| p.list());
        let at = list.iter().position(|p| p.id == self.profile)? as isize;
        let next = at + step;
        if next < 0 {
            return None;
        }
        list.get(next as usize).map(|p| p.id.clone())
    }

    /// Past this window's first space, the profile before's last; past its
    /// last, the next profile's first.
    pub fn space_beyond(&self, step: isize) -> Option<String> {
        let profile = self.profile_beyond(step)?;
        let theirs = crate::spaces::read_profile(&profile);
        if step > 0 {
            theirs.first().map(|s| s.id.clone())
        } else {
            theirs.last().map(|s| s.id.clone())
        }
    }

    /// Whether a swipe draws the page after the one at `at`: a space of
    /// its own, or past the last the card for a new one — unless another
    /// profile's spaces come next.
    pub fn draws_page(&self, at: usize, making_space: bool) -> bool {
        let count = self.spaces().len();
        at < count && (at + 1 < count || making_space || self.profile_beyond(1).is_none())
    }
}

// MARK: - Browsers

/// A space of another profile chosen in `current`: that profile's window
/// takes its place, at that space (Browsers.join(space:from:)).
pub fn join_space(id: &str, current: &BrowserRef) {
    let profile = crate::spaces::read()
        .into_iter()
        .find(|s| s.id == id)
        .map(|s| s.profile_id())
        .unwrap_or_else(|| crate::profiles::PERSONAL_ID.to_string());
    if profile == current.profile {
        current.switch_space(id);
        return;
    }
    let next = sibling(current, &profile, id);
    bring(&next, current);
    if crate::prefs::with(|p| p.uses_spaces()) {
        next.switch_space(id);
    }
}

/// Another profile chosen in `current` (its badge, the Profile menu): its
/// window takes this one's place, at the space it was last in
/// (Browsers.join(profile:from:)).
pub fn join_profile(id: &str, current: &BrowserRef) -> BrowserRef {
    if let Some(there) = siblings(current).into_iter().find(|b| b.profile == id) {
        bring(&there, current);
        return there;
    }
    let next = sibling(current, id, &crate::profiles::last_space(id));
    bring(&next, current);
    next
}

/// The window of `profile` in `current`'s merged window: the one already
/// there, a window of that profile standing on its own (it joins), or a
/// new one, made out of sight at `space`.
pub fn sibling(current: &BrowserRef, profile: &str, space: &str) -> BrowserRef {
    let group = current
        .merge_id
        .borrow()
        .clone()
        .unwrap_or_else(crate::ids::uuid);
    *current.merge_id.borrow_mut() = Some(group.clone());
    if let Some(there) = siblings(current).into_iter().find(|b| b.profile == profile) {
        return there;
    }
    let alone = crate::windows::all()
        .into_iter()
        .filter(|w| {
            w.browser.profile == profile
                && w.browser.merge_id.borrow().is_none()
                && !w.window.is_fullscreen()
        })
        .map(|w| w.browser.clone())
        .next_back();
    if let Some(alone) = alone {
        *alone.merge_id.borrow_mut() = Some(group);
        return alone;
    }
    let made = make_window(profile, space);
    *made.merge_id.borrow_mut() = Some(group);
    made.tucked.set(true);
    if let Some(w) = crate::windows::of(&made) {
        w.window.set_visible(false);
    }
    made
}

/// A window of `profile` at `space`, made out of sight
/// (Browsers.open(made, frame:)).
fn make_window(profile: &str, space: &str) -> BrowserRef {
    let app = gtk::gio::Application::default()
        .and_then(|a| {
            use gtk::prelude::Cast;
            a.downcast::<gtk::Application>().ok()
        })
        .expect("the app");
    // A window belongs to one profile for its whole life: the one whose
    // space it opens at (Browser::new reads it from the space).
    let made = crate::windows::open_in(&app, space);
    debug_assert_eq!(made.browser.profile, profile);
    made.browser.clone()
}

/// `next` takes `current`'s place: its size, the column folded or not;
/// `current` goes out of sight, kept as it is (Browsers.bring).
pub fn bring(next: &BrowserRef, current: &BrowserRef) {
    if std::rc::Rc::ptr_eq(next, current) {
        return;
    }
    next.tucked.set(false);
    current.tucked.set(true);
    let old = crate::windows::of(current);
    let new = crate::windows::of(next);
    if let (Some(old), Some(new)) = (&old, &new) {
        // The size is handed over; where the window stands is the
        // compositor's (see the note at the top).
        new.window
            .set_default_size(old.window.width(), old.window.height());
        if old.window.is_fullscreen() {
            new.window.fullscreen();
        }
        new.window.set_visible(true);
        new.window.present();
        old.window.set_visible(false);
    }
    crate::store::settings().set("space.current", next.space.borrow().clone());
    next.save_soon();
}

/// Profiles in one window turned off: every tucked window comes out as a
/// window of its own (Browsers.unmerge).
pub fn unmerge() {
    for window in crate::windows::all() {
        let browser = window.browser.clone();
        if browser.merge_id.borrow().is_none() {
            continue;
        }
        *browser.merge_id.borrow_mut() = None;
        if !browser.tucked.get() {
            browser.tucked.set(false);
            continue;
        }
        untuck(&browser);
    }
}

#[cfg(test)]
mod tests {
    /// With one profile there is nothing to merge, whatever the switch
    /// says (OneWindow.on).
    #[test]
    fn one_profile_is_never_one_window() {
        // On the one test thread, so the two tests that turn this setting
        // on and off don't meet in the shared test world.
        crate::move_picked::tests::on_webkit(|| {
            let was = crate::prefs::with(|p| p.profiles_in_one_window());
            crate::prefs::with(|p| p.set_profiles_in_one_window(true));
            let several = crate::profiles::with(|p| p.several());
            assert_eq!(super::on(), several, "on only with more than one profile");
            crate::prefs::with(|p| p.set_profiles_in_one_window(false));
            assert!(!super::on());
            crate::prefs::with(|p| p.set_profiles_in_one_window(was));
        });
    }

    /// OneWindowTests.testOffByDefaultAndFindable, the half that can run:
    /// the switch is off until it is turned on. Its other half asks
    /// SettingsIndex.find for the row, which waits on Part 4's Settings
    /// rebuild — the row itself is in assets/settings.json already, with
    /// upstream's words and its "profiles" parent.
    #[test]
    fn off_by_default() {
        crate::move_picked::tests::on_webkit(off_by_default_now);
    }

    fn off_by_default_now() {
        let saved = crate::store::settings().object("profiles.oneWindow");
        crate::store::settings().remove("profiles.oneWindow");
        assert!(!crate::prefs::with(|p| p.profiles_in_one_window()));
        if let Some(saved) = saved.and_then(|v| v.as_bool()) {
            crate::store::settings().set("profiles.oneWindow", saved);
        }
    }

    /// ProfilesTests.testSettingsProfileMovesPersistAndChangeMergedSpaceOrder,
    /// the everySpace half: with profiles in one window a window lists
    /// every profile's spaces, profile by profile, in the profiles' own
    /// order — so moving a profile moves its spaces with it.
    #[test]
    fn every_space_follows_the_profiles_order() {
        crate::move_picked::tests::on_webkit(|| {
            let was = crate::prefs::with(|p| p.profiles_in_one_window());
            let made = crate::profiles::add("Ordered profile", None);
            let mut second = crate::spaces::Space::first();
            second.id = crate::ids::uuid();
            second.name = "Second".into();
            second.profile = Some(made.id.clone());
            let mut all = crate::spaces::read();
            all.push(second);
            crate::spaces::write(&all);
            crate::prefs::with(|p| p.set_profiles_in_one_window(true));
            let browser = crate::browser::Browser::new("test-one-window");

            // Whatever the checks below say, the profile and its spaces
            // go again: the test world is shared with the other tests and
            // with headless runs.
            struct Tidy {
                profile: String,
                was: bool,
            }
            impl Drop for Tidy {
                fn drop(&mut self) {
                    crate::prefs::with(|p| p.set_profiles_in_one_window(self.was));
                    crate::profiles::delete(&self.profile);
                }
            }
            let _tidy = Tidy {
                profile: made.id.clone(),
                was,
            };

            let before: Vec<String> = crate::profiles::with(|p| p.list())
                .into_iter()
                .map(|p| p.id)
                .collect();
            crate::profiles::move_by(&made.id, -1);
            let mut expected = before.clone();
            let last = expected.len() - 1;
            expected.swap(last, last - 1);
            let now: Vec<String> = crate::profiles::with(|p| p.list())
                .into_iter()
                .map(|p| p.id)
                .collect();
            assert_eq!(now, expected, "the move is kept");

            // The saves above are on the disk thread's queue: one landing
            // between the two readings below made them differ.
            crate::store::Disk::drain();
            let wanted: Vec<String> = expected
                .iter()
                .flat_map(|p| crate::spaces::read_profile(p))
                .map(|s| s.id)
                .collect();
            let said: Vec<String> = browser.every_space().into_iter().map(|s| s.id).collect();
            assert_eq!(said, wanted, "every profile's spaces, profile by profile");
        });
    }

    /// A window of its own lists only its own profile's spaces, and knows
    /// of no profile beyond (Browser.everySpace / profileBeyond guards).
    #[test]
    fn on_its_own_it_knows_only_its_own() {
        crate::move_picked::tests::on_webkit(|| {
            let was = crate::prefs::with(|p| p.profiles_in_one_window());
            crate::prefs::with(|p| p.set_profiles_in_one_window(false));
            let browser = crate::browser::Browser::new("test-one-window-alone");
            assert!(!browser.merges());
            assert_eq!(
                browser.every_space().len(),
                browser.spaces().len(),
                "its own profile's spaces"
            );
            assert_eq!(browser.profile_beyond(1), None);
            assert_eq!(browser.profile_beyond(-1), None);
            assert_eq!(browser.space_beyond(1), None);
            crate::prefs::with(|p| p.set_profiles_in_one_window(was));
        });
    }

    /// Past the window's last space a swipe draws the card for a new one,
    /// unless another profile's spaces come next — then it draws the page
    /// of the next profile's first space (Browser.drawsPage).
    #[test]
    fn past_the_last_space_another_profile_comes_first() {
        crate::move_picked::tests::on_webkit(|| {
            let was = crate::prefs::with(|p| p.profiles_in_one_window());
            crate::prefs::with(|p| p.set_profiles_in_one_window(false));
            let browser = crate::browser::Browser::new("test-one-window-draws");
            let last = browser.spaces().len() - 1;
            assert!(
                browser.draws_page(last, false),
                "on its own, the card for a new space"
            );
            assert!(!browser.draws_page(last + 1, false), "nothing past it");
            assert!(browser.draws_page(last, true), "the card being made");
            crate::prefs::with(|p| p.set_profiles_in_one_window(was));
        });
    }

    // Nothing of `tidy`, `closing`, `bring` or `unmerge` is tested here:
    // every one of them walks the windows open, and a test world has none
    // (a Browser is made without a window). They are checked headless, a
    // second profile made and the switch turned on, with `profile:` and
    // the Profile commands.
}
