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
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub gradient: Option<serde_json::Value>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub strength: Option<serde_json::Value>,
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

/// The list, the first space first-found kept once; never empty.
pub fn read() -> Vec<Space> {
    let saved: Vec<Space> = crate::store::read_json(&file()).unwrap_or_default();
    if saved.is_empty() {
        return vec![Space::first()];
    }
    let mut found_home = false;
    let mut spaces: Vec<Space> = saved
        .into_iter()
        .filter_map(|mut s| {
            if s.is_first() {
                if found_home {
                    return None;
                }
                found_home = true;
                s.profile = None;
            }
            Some(s)
        })
        .collect();
    if !found_home {
        spaces.insert(0, Space::first());
    }
    spaces
}

pub fn write(spaces: &[Space]) {
    let s = spaces.to_vec();
    crate::store::Disk::write(file(), false, move || serde_json::to_vec(&s).ok());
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
        if *self.space.borrow() == id || !self.spaces().iter().any(|s| s.id == id) {
            return;
        }
        self.end_editing();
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
        self.tell(Event::Space);
    }

    /// ⌃1…⌃9 (Settings › Spaces › Spaces on number keys) or a step along.
    pub fn switch_space_index(&self, index: usize) {
        if let Some(s) = self.spaces().get(index) {
            self.switch_space(&s.id.clone());
        }
    }

    pub fn step_space(&self, by: isize) {
        let spaces = self.spaces();
        let here = spaces
            .iter()
            .position(|s| s.id == *self.space.borrow())
            .unwrap_or(0) as isize;
        let n = spaces.len() as isize;
        if n < 2 {
            return;
        }
        let next = ((here + by) % n + n) % n;
        self.switch_space(&spaces[next as usize].id.clone());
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
        self.edit_space(id, |s| s.colour = colour.clamp(0, 5));
    }

    fn edit_space(&self, id: &str, f: impl FnOnce(&mut Space)) {
        if let Some(s) = self.space_list.borrow_mut().iter_mut().find(|s| s.id == id) {
            f(s);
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

/// Making a space turns spaces on (upstream's usesSpaces).
fn prefs_on_spaces() {
    crate::prefs::with(|p| p.set_uses_spaces(true));
}

#[cfg(test)]
mod tests {
    use super::*;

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
}
