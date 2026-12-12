//! Port of Spaces.swift: spaces, each its own row of tabs and pins, its
//! colour and icon, signed in with the others or not.
//!
//! Upstream's spaces.json: id, name, colour (0 none, 1 blue, 2 green,
//! 3 orange, 4 red, 5 violet), icon (an SF Symbol name), sharesSignIns. The
//! first space (…0001) keeps the plain session.json.

use crate::browser::{Browser, Event};
use crate::session::{self, FIRST_SPACE};
use crate::tab::TabRef;
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Space {
    pub id: String,
    pub name: String,
    pub colour: i64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub icon: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub shares_sign_ins: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub downloads: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub profile: Option<String>,
    /// Two or three colours in the colour's place (SpaceGradient.swift).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub gradient: Option<crate::space_gradient::SpaceGradient>,
    /// How strongly it washes the chrome: none is Subtle.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub strength: Option<crate::space_gradient::SpaceStrength>,
}

impl Space {
    pub fn first() -> Space {
        Space {
            id: FIRST_SPACE.into(),
            name: "Personal".into(),
            colour: 0,
            icon: None,
            shares_sign_ins: None,
            downloads: None,
            profile: None,
            gradient: None,
            strength: None,
        }
    }
    /// The profile it belongs to: Personal unless it says otherwise.
    pub fn profile_id(&self) -> String {
        self.profile
            .clone()
            .unwrap_or_else(|| crate::profiles::PERSONAL_ID.to_string())
    }
    pub fn is_first(&self) -> bool {
        self.id == FIRST_SPACE
    }
    /// Its icon: the one chosen, if Search knows it, else a house for the
    /// first space and a briefcase for the rest.
    pub fn symbol(&self) -> &str {
        match self.icon.as_deref() {
            Some(i) if ICONS.contains(&i) => i,
            _ if self.is_first() => "house",
            _ => "briefcase",
        }
    }
    /// A space with a store of its own: any but the first that was made
    /// signed out of the others.
    pub fn owns_store(&self) -> bool {
        !self.is_first() && self.shares_sign_ins == Some(false)
    }
}

pub const COLOURS: [(f64, f64, f64); 6] = [
    (0.45, 0.47, 0.52),
    (0.26, 0.52, 0.96),
    (0.20, 0.66, 0.45),
    (0.96, 0.62, 0.20),
    (0.90, 0.33, 0.40),
    (0.62, 0.40, 0.90),
];
pub const COLOUR_NAMES: [&str; 6] = ["None", "Blue", "Green", "Orange", "Red", "Violet"];
pub const WASH_LIGHT: f64 = 0.07;
pub const WASH_DARK: f64 = 0.11;

/// A space's colour as CSS (Space.tint), none for a space without one.
pub fn tint_css(colour: i64) -> Option<String> {
    let (r, g, b) = *COLOURS.get(usize::try_from(colour).ok().filter(|c| *c > 0)?)?;
    Some(format!(
        "rgb({},{},{})",
        (r * 255.0).round(),
        (g * 255.0).round(),
        (b * 255.0).round()
    ))
}

/// How much of a space's colour the chrome behind the tabs wears.
pub fn wash(colour: i64, dark: bool) -> Option<f64> {
    (colour > 0 && (colour as usize) < COLOURS.len()).then_some(if dark {
        WASH_DARK
    } else {
        WASH_LIGHT
    })
}

pub const ICONS: [&str; 24] = [
    "briefcase",
    "building.2",
    "desktopcomputer",
    "laptopcomputer",
    "chevron.left.forwardslash.chevron.right",
    "terminal",
    "sparkles",
    "brain.head.profile",
    "lightbulb",
    "gamecontroller",
    "beach.umbrella",
    "cup.and.saucer",
    "music.note",
    "film",
    "paintpalette",
    "camera",
    "house",
    "book",
    "graduationcap",
    "cart",
    "airplane",
    "dumbbell",
    "leaf",
    "heart",
];
pub const ICON_NAMES: [&str; 24] = [
    "Work", "Office", "Desktop", "Laptop", "Code", "Terminal", "AI", "Thinking", "Ideas", "Games",
    "Leisure", "Café", "Music", "Film", "Art", "Photos", "Home", "Reading", "Studies", "Shopping",
    "Travel", "Sport", "Nature", "Personal",
];

/// The desktop's nearest icon for an SF Symbol upstream names.
pub fn gtk_icon(symbol: &str) -> &'static str {
    match symbol {
        "briefcase" | "building.2" => "folder-symbolic",
        "desktopcomputer" | "laptopcomputer" => "computer-symbolic",
        "chevron.left.forwardslash.chevron.right" | "terminal" => "utilities-terminal-symbolic",
        "sparkles" | "brain.head.profile" | "lightbulb" => "starred-symbolic",
        "gamecontroller" => "input-gaming-symbolic",
        "music.note" => "audio-x-generic-symbolic",
        "film" => "video-x-generic-symbolic",
        "paintpalette" => "applications-graphics-symbolic",
        "camera" => "camera-photo-symbolic",
        "house" => "go-home-symbolic",
        "book" | "graduationcap" => "accessories-dictionary-symbolic",
        "cart" => "emblem-shared-symbolic",
        "airplane" => "airplane-mode-symbolic",
        "heart" => "emblem-favorite-symbolic",
        _ => "view-grid-symbolic",
    }
}

fn file() -> std::path::PathBuf {
    crate::store::file("spaces.json")
}

/// Every space of every profile, in the order the user arranged them — made
/// on the spot if there is no list yet. The first space is the profile's
/// home, not necessarily the leftmost one: it can be moved.
pub fn read() -> Vec<Space> {
    let saved: Vec<Space> = crate::store::read_json(&file()).unwrap_or_default();
    if saved.is_empty() {
        return vec![Space::first()];
    }
    let mut found_home = false;
    let mut spaces: Vec<Space> = saved
        .clone()
        .into_iter()
        .filter_map(|mut s| {
            if s.is_first() {
                // Keep the old reader's repair of a damaged list, without
                // moving the first home entry away from its chosen place.
                if found_home {
                    return None;
                }
                found_home = true;
                s.profile = None;
            }
            Some(s)
        })
        .collect();
    // The first space is the store and session there were before spaces. A
    // file without it still has to leave that home reachable, once the
    // profile's other spaces are restored — unless it was deleted, and
    // Personal's home is another space of the list now.
    let home = home_of(crate::profiles::PERSONAL_ID, None);
    if !spaces.iter().any(|s| s.is_first())
        && (home == FIRST_SPACE || !spaces.iter().any(|s| s.id == home))
    {
        spaces.insert(0, Space::first());
    }
    if keeps_order(&saved) {
        return spaces;
    }
    let (first, rest): (Vec<Space>, Vec<Space>) = spaces.into_iter().partition(|s| s.is_first());
    first.into_iter().chain(rest).collect()
}

/// One profile's spaces in their saved order: what a window of that profile
/// shows, and all it shows.
pub fn read_profile(profile: &str) -> Vec<Space> {
    let saved: Vec<Space> = crate::store::read_json(&file()).unwrap_or_default();
    let mine: Vec<Space> = read()
        .into_iter()
        .filter(|s| s.profile_id() == profile)
        .collect();
    if keeps_order(&saved) {
        return mine;
    }
    let home = home_of(profile, mine.first().map(|s| s.id.clone()));
    let (home_space, rest): (Vec<Space>, Vec<Space>) = mine.into_iter().partition(|s| s.id == home);
    home_space.into_iter().chain(rest).collect()
}

/// Whether a spaces.json carries the user's order. A move made now marks it.
/// A move made by an older Search is also recognised: within each profile's
/// block, its home away from the front could only have been written by that
/// move. Older untouched files still read home first.
fn keeps_order(spaces: &[Space]) -> bool {
    if crate::store::settings().bool("spaces.orderKept") {
        return true;
    }
    let profiles: std::collections::BTreeSet<String> =
        spaces.iter().map(|s| s.profile_id()).collect();
    for profile in profiles {
        let block: Vec<&Space> = spaces
            .iter()
            .filter(|s| s.profile_id() == profile)
            .collect();
        let Some(first) = block.first() else { continue };
        let home = home_of(&profile, Some(first.id.clone()));
        if first.id != home {
            return true;
        }
    }
    false
}

/// A profile's home as profiles.json has it: for Personal the first space,
/// unless that was deleted (see Browser.deleteSpace).
pub fn home_of(profile: &str, other: Option<String>) -> String {
    crate::profiles::Profiles::read()
        .into_iter()
        .find(|p| p.id == profile)
        .map(|p| p.home)
        .unwrap_or_else(|| {
            if profile == crate::profiles::PERSONAL_ID {
                FIRST_SPACE.to_string()
            } else {
                other.unwrap_or_else(|| FIRST_SPACE.to_string())
            }
        })
}

/// The whole list, every profile's spaces.
pub fn write(spaces: &[Space]) {
    let s = spaces.to_vec();
    crate::store::Disk::write(file(), false, move || serde_json::to_vec(&s).ok());
}

/// Written where the call is made, for a space another step reads back at
/// once — a profile's first space, with its window opening next.
pub fn write_now(spaces: &[Space]) {
    let s = spaces.to_vec();
    crate::store::Disk::write(file(), true, move || serde_json::to_vec(&s).ok());
}

/// Spaces.eraseStore: a space's (or a profile's) own store taken off
/// disk — its cookies, sign-ins and caches, under its own folder.
pub fn erase_store(id: &str) {
    for folder in [
        crate::store::websites_folder().join(id),
        crate::store::cache_folder().join("WebKit").join(id),
    ] {
        let _ = std::fs::remove_dir_all(folder);
    }
}

/// One profile's spaces as a window now has them, in their order: the other
/// profiles' are kept as the file has them.
pub fn write_profile(spaces: &[Space], profile: &str) {
    let personal = profile == crate::profiles::PERSONAL_ID;
    let mine: Vec<Space> = spaces
        .iter()
        .cloned()
        .map(|mut s| {
            s.profile = if personal {
                None
            } else {
                Some(profile.to_string())
            };
            s
        })
        .collect();
    let others: Vec<Space> = read()
        .into_iter()
        .filter(|s| s.profile_id() != profile)
        .collect();
    write(&others.into_iter().chain(mine).collect::<Vec<Space>>());
}

impl Browser {
    pub fn spaces(&self) -> Vec<Space> {
        self.space_list.borrow().clone()
    }

    pub fn space(&self) -> Space {
        let id = self.space.borrow().clone();
        self.spaces()
            .into_iter()
            .find(|s| s.id == id)
            .unwrap_or_else(Space::first)
    }

    /// Into another space: this one's tabs put aside as they are, that one's
    /// back where they were (or read from its session the first time).
    pub fn switch_space(&self, id: &str) {
        // Here now, or somewhere else after all: the wash goes by the
        // space on screen again (Browser.switchSpace).
        if self.space_heading.borrow_mut().take().is_some() {
            crate::space_gradient::repaint_soon();
        }
        if *self.space.borrow() == id || !self.spaces().iter().any(|s| s.id == id) {
            return;
        }
        self.end_editing();
        // A video playing in the space being left keeps playing, in a window
        // of its own (Browser.leavingSpace).
        crate::windows::space_float_leaving();
        self.save_now();
        let here = self.space.borrow().clone();
        let active = self.active().map(|t| t.id.clone());
        let leaving: Vec<TabRef> = std::mem::take(&mut *self.tabs.borrow_mut());
        self.parked.borrow_mut().insert(here, (leaving, active));
        *self.space.borrow_mut() = id.to_string();
        crate::store::settings().set("space.current", id);
        let back = self.parked.borrow_mut().remove(id);
        match back {
            Some((tabs, active)) if !tabs.is_empty() => {
                // The shared pins may have changed while it was parked.
                let tabs = self.reconcile_pins(tabs, id);
                *self.tabs.borrow_mut() = tabs;
                self.tell(Event::Tabs);
                match active {
                    Some(a) => self.select(&a),
                    None => self.clear_active(),
                }
            }
            _ => {
                self.clear_active();
                self.restore_session();
                self.tell(Event::Tabs);
            }
        }
        // The floating page belongs to the space arrived in: its video goes
        // back into it (Browser.returnSpaceVideo).
        crate::windows::space_video_returning();
        // The field, over the space arrived in: empty, and holding the keys,
        // so typing goes to it rather than to the page left behind
        // (Spaces.switchSpace's editing / typed / askFocus).
        self.editing.set(self.active().is_none_or(|t| t.is_blank()));
        self.typed.borrow_mut().clear();
        // A row read from its file just now may hold tabs whose time ran out
        // while it wasn't in memory (Closing.swift).
        self.close_left_alone();
        self.ask_focus();
        // The space's name said as you arrive, where nothing else on screen
        // says it: a button per space names them all, and the icon beside
        // the helm has a dot of its own (Spaces.switchSpace's announce).
        let named = crate::prefs::with(|p| p.space_buttons() || p.doors_up()) || self.folded.get();
        if named && let Some(space) = self.spaces().into_iter().find(|s| s.id == id) {
            if let Some(me) = self.me.borrow().upgrade() {
                me.announce(&space.name);
            }
        }
        self.tell(Event::Space);
    }

    /// The page in front of space `id`, put on the stage now (pageAhead),
    /// before the column has taken the space: woken if it sleeps, as the
    /// space would wake it. Not a page of a pair: that one comes with the
    /// space (Spaces.showAhead).
    pub fn show_ahead(&self, id: &str) {
        // Back to this space's own, on a swipe brought back short.
        if *self.space.borrow() == id {
            if self.page_ahead.borrow_mut().take().is_some() {
                self.tell(Event::Active);
            }
            return;
        }
        let front = {
            let parked = self.parked.borrow();
            let Some((row, active)) = parked.get(id) else {
                return;
            };
            active
                .as_ref()
                .and_then(|a| row.iter().find(|t| &t.id == a))
                .or_else(|| row.iter().find(|t| t.pin.borrow().is_none()))
                .cloned()
        };
        let Some(front) = front else { return };
        if self.splits.borrow().iter().any(|s| s.contains(&front.id)) {
            return;
        }
        front.revive();
        *self.page_ahead.borrow_mut() = Some(front);
        self.tell(Event::Active);
    }

    /// ⌃1…⌃9 (Settings › Spaces › Spaces on number keys) or a step along.
    pub fn switch_space_index(&self, index: usize) {
        // With profiles in one window, ⌃1–⌃9 count through every
        // profile's spaces, profile by profile (OneWindow.everySpace).
        if self.merges() {
            if let Some(s) = self.every_space().get(index) {
                let id = s.id.clone();
                if let Some(me) = self.me.borrow().upgrade() {
                    crate::one_window::join_space(&id, &me);
                }
            }
            return;
        }
        if let Some(s) = self.spaces().get(index) {
            self.go_to_space(&s.id.clone());
        }
    }

    /// Next Space and Previous Space: the space after or before the one
    /// on screen, in the menu's order, every profile's with profiles in one
    /// window. Stops at the ends, as the swipe does (Browser.stepSpace).
    pub fn step_space(&self, by: isize) {
        if !crate::prefs::with(|p| p.uses_spaces()) {
            return;
        }
        let list = if self.merges() {
            self.every_space()
        } else {
            self.spaces()
        };
        let shown = self
            .space_coming
            .borrow()
            .clone()
            .unwrap_or_else(|| self.space.borrow().clone());
        let Some(here) = list.iter().position(|s| s.id == shown) else {
            return;
        };
        if let Some(next) = stepped(list.len(), here, by) {
            self.switch_space_index(next);
        }
    }

    /// ⌃1–⌃9 and the space's menu: the space's rows sliding in, and the
    /// column taking it once they stand still (SpaceSwipe.bring), its
    /// colour coming with the press. With Reduce Motion, while a space is
    /// being made, or in a window not on screen (whose frames never come),
    /// the space at once (Browser.goToSpace).
    pub fn go_to_space(&self, id: &str) {
        let Some(me) = self.me.borrow().upgrade() else {
            return self.switch_space(id);
        };
        let shown = self
            .space_coming
            .borrow()
            .clone()
            .unwrap_or_else(|| self.space.borrow().clone());
        let spaces = self.spaces();
        let to = spaces.iter().position(|s| s.id == id);
        let here = spaces.iter().position(|s| s.id == shown);
        let on_screen =
            crate::windows::of(&me).is_some_and(|w| gtk::prelude::WidgetExt::is_mapped(&w.window));
        let can_glide = crate::prefs::with(|p| p.uses_spaces())
            && !self.making_space.get()
            && !crate::design::motion::reduced()
            && on_screen;
        let swipe = crate::space_swipe::shared();
        let Some(step) = go_step(to, here, can_glide) else {
            swipe.land(&me);
            return self.switch_space(id);
        };
        swipe.start(&me);
        // Its colour from the press, while its rows are on their way.
        if self.space_heading.borrow().as_deref() != Some(id) {
            *self.space_heading.borrow_mut() = Some(id.to_string());
            crate::space_gradient::heading_moved();
        }
        swipe.bring(&me, id, step);
    }

    /// The first icon no space wears yet.
    pub fn free_icon(&self) -> String {
        let used: Vec<String> = self
            .spaces()
            .iter()
            .map(|s| s.symbol().to_string())
            .collect();
        ICONS
            .iter()
            .find(|i| !used.contains(&i.to_string()))
            .unwrap_or(&"briefcase")
            .to_string()
    }

    pub fn add_space(&self, name: &str, shares_sign_ins: bool) -> Space {
        let made = Space {
            id: crate::ids::uuid(),
            name: name.to_string(),
            colour: 0,
            icon: Some(self.free_icon()),
            shares_sign_ins: Some(shares_sign_ins),
            ..Space::first()
        };
        self.space_list.borrow_mut().push(made.clone());
        write(&self.spaces());
        prefs_on_spaces();
        self.switch_space(&made.id);
        made
    }

    pub fn rename_space(&self, id: &str, name: &str) {
        self.edit_space(id, |s| s.name = name.to_string());
    }
    pub fn set_space_icon(&self, id: &str, icon: &str) {
        self.edit_space(id, |s| s.icon = Some(icon.to_string()));
    }
    pub fn set_space_colour(&self, id: &str, colour: i64) {
        if !(0..COLOURS.len() as i64).contains(&colour) {
            return;
        }
        self.edit_space(id, |s| {
            s.colour = colour;
            // A colour picked is the colour wanted: the gradient goes.
            s.gradient = None;
        });
    }

    /// The space's gradient, or none to go back to its colour. One that
    /// can't be drawn (fewer than two colours) is none.
    pub fn set_space_gradient(
        &self,
        id: &str,
        gradient: Option<crate::space_gradient::SpaceGradient>,
    ) {
        let gradient = gradient.filter(|g| g.usable());
        if self
            .spaces()
            .iter()
            .find(|s| s.id == id)
            .map(|s| &s.gradient)
            == Some(&gradient)
        {
            return;
        }
        self.edit_space(id, |s| s.gradient = gradient);
    }

    /// How strongly the space's colour or gradient washes the chrome.
    /// Subtle is kept as none, so the space reads and writes as before.
    pub fn set_space_strength(&self, id: &str, strength: crate::space_gradient::SpaceStrength) {
        let kept = (strength != crate::space_gradient::SpaceStrength::Subtle).then_some(strength);
        if self
            .spaces()
            .iter()
            .find(|s| s.id == id)
            .map(|s| s.strength)
            == Some(kept)
        {
            return;
        }
        self.edit_space(id, |s| s.strength = kept);
    }

    fn edit_space(&self, id: &str, f: impl FnOnce(&mut Space)) {
        let mut changed = false;
        if let Some(s) = self.space_list.borrow_mut().iter_mut().find(|s| s.id == id) {
            f(s);
            changed = true;
        }
        if !changed {
            return;
        }
        write(&self.spaces());
        self.tell(Event::Space);
    }

    /// The first space can't go; another goes with its tabs and session.
    pub fn delete_space(&self, id: &str) {
        if id == FIRST_SPACE {
            return;
        }
        if *self.space.borrow() == id {
            self.switch_space(FIRST_SPACE);
        }
        self.parked.borrow_mut().remove(id);
        self.space_list.borrow_mut().retain(|s| s.id != id);
        session::erase(id);
        write(&self.spaces());
        self.tell(Event::Space);
    }
}

/// Which way space `to` comes in from the one on screen, `here`: from the
/// right when it lies further along. None for at once: the same space, one
/// not in the row, or no glide (Browser.goToSpace's guard).
fn go_step(to: Option<usize>, here: Option<usize>, can_glide: bool) -> Option<i32> {
    let (to, here) = (to?, here?);
    if !can_glide || to == here {
        return None;
    }
    Some(if to > here { 1 } else { -1 })
}

/// The index a step along a row of `count` reaches from `here`, or None
/// past either end.
fn stepped(count: usize, here: usize, by: isize) -> Option<usize> {
    let next = here as isize + by;
    (0..count as isize).contains(&next).then_some(next as usize)
}

/// Making a space turns spaces on (upstream's usesSpaces).
fn prefs_on_spaces() {
    crate::prefs::with(|p| p.set_uses_spaces(true));
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Spaces.showAhead: the parked space's front page, on the stage
    /// before the column takes the space; none for this space, for one
    /// never parked, or for a page of a pair.
    #[test]
    fn the_page_ahead_is_the_parked_spaces_front() {
        crate::move_picked::tests::on_webkit(|| {
            let world = "test-page-ahead";
            let b = crate::browser::Browser::new(world);
            let here = b.space.borrow().clone();
            let (one, two) = (
                crate::tab::Tab::new(false, world),
                crate::tab::Tab::new(false, world),
            );
            one.restore("https://example.invalid/1", "One", None);
            two.restore("https://example.invalid/2", "Two", None);
            b.parked.borrow_mut().insert(
                "away".into(),
                (vec![one.clone(), two.clone()], Some(two.id.clone())),
            );
            b.show_ahead("away");
            assert_eq!(
                b.page_ahead.borrow().as_ref().map(|t| t.id.clone()),
                Some(two.id.clone())
            );
            b.show_ahead(&here);
            assert!(b.page_ahead.borrow().is_none(), "back to its own");
            b.show_ahead("never-parked");
            assert!(b.page_ahead.borrow().is_none());
            b.splits.borrow_mut().push(crate::split::TabSplit::new(
                vec![one.id.clone(), two.id.clone()],
                None,
            ));
            b.show_ahead("away");
            assert!(
                b.page_ahead.borrow().is_none(),
                "a pair comes with its space"
            );
        });
    }

    #[test]
    fn records_and_icons() {
        let s: Space = serde_json::from_str(
            r#"{"id":"A","name":"Work","colour":1,"icon":"terminal","sharesSignIns":false}"#,
        )
        .unwrap();
        assert_eq!(s.symbol(), "terminal");
        assert!(s.owns_store());
        assert_eq!(Space::first().symbol(), "house");
        assert!(!Space::first().owns_store());
        assert_eq!(wash(0, false), None);
        assert_eq!(wash(2, true), Some(WASH_DARK));
        assert_eq!(ICONS.len(), ICON_NAMES.len());
        let out = serde_json::to_string(&s).unwrap();
        assert!(out.contains(r#""sharesSignIns":false"#));
    }

    #[test]
    fn going_to_a_space_slides_the_way_it_lies() {
        // Further along: from the right; before: from the left.
        assert_eq!(go_step(Some(3), Some(1), true), Some(1));
        assert_eq!(go_step(Some(0), Some(2), true), Some(-1));
        // The one on screen, one not found, or no glide: at once.
        assert_eq!(go_step(Some(1), Some(1), true), None);
        assert_eq!(go_step(None, Some(1), true), None);
        assert_eq!(go_step(Some(2), None, true), None);
        assert_eq!(go_step(Some(2), Some(0), false), None);
    }

    #[test]
    fn a_step_along_stops_at_the_ends() {
        // Next Space / Previous Space don't wrap (Browser.stepSpace).
        assert_eq!(stepped(3, 1, 1), Some(2));
        assert_eq!(stepped(3, 2, 1), None);
        assert_eq!(stepped(3, 0, -1), None);
        assert_eq!(stepped(3, 2, -1), Some(1));
    }
}
