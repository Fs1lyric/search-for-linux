//! Port of Pins.swift: what makes a pin a pin, kept apart from the tab that
//! shows it: its letter, its name, the page it was pinned at, its place among
//! the pins. Per space, as the pins always were, in pins.json.
//!
//! Beside the spaces' pins, the ones every space shows first, while spaces
//! are in use: Arc's favourites, above every space. pins.json keeps them
//! under "shared"; another profile's under "shared:<id>".
//!
//! Upstream shares pins between windows too; this port has one window, so
//! that half (the change notice to the others) has no one to tell.

use serde::{Deserialize, Serialize};
use std::cell::RefCell;
use std::collections::{BTreeMap, HashSet};

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PinDef {
    pub id: String,
    pub letter: String,
    /// The page it was pinned at (see Browser.goHome).
    pub home: String,
    pub title: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    /// A row, not a square (see Tab.listed). Nil rather than false, so a
    /// pins file with no rows in it is written as it always was.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub listed: Option<bool>,
    /// The folder among the pinned rows that holds it (PinFolders.swift).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub folder: Option<String>,
    /// The Split View it was pinned in, with the other pins that share it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pair: Option<String>,
    /// The title is the pin's own (Tab.pinTitle).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub titled: Option<bool>,
}

/// Where pins.json keeps the shared pins, beside the spaces' ids.
pub const SHARED_KEY: &str = "shared";
/// Profiles.swift's Personal: the shared list under plain "shared".
pub const PERSONAL: &str = "personal";

#[derive(Default)]
struct State {
    by_space: BTreeMap<String, Vec<PinDef>>,
    shared_by: BTreeMap<String, Vec<PinDef>>,
    loaded: bool,
}

thread_local! {
    static STATE: RefCell<State> = RefCell::new(State::default());
}

fn file() -> std::path::PathBuf {
    crate::store::file("pins.json")
}

fn load(s: &mut State) {
    if s.loaded {
        return;
    }
    s.loaded = true;
    if let Ok(data) = std::fs::read(file()) {
        if let Some((by_space, _)) = decode(&data) {
            s.by_space = by_space;
            s.shared_by = shared_lists(&data);
            return;
        }
    }
    // Before there is a pins.json, the pins are the sessions' own.
    for space in crate::spaces::read() {
        let defs: Vec<PinDef> = crate::session::read(&space.id)
            .tabs
            .iter()
            .filter_map(|e| {
                let letter = e.pin.clone()?;
                Some(PinDef {
                    id: e.pin_id.clone().unwrap_or_else(crate::ids::uuid),
                    letter,
                    home: e.home.clone().unwrap_or_else(|| e.url.clone()),
                    title: e.title.clone(),
                    name: e.name.clone(),
                    listed: None,
                    folder: None,
                    pair: None,
                    titled: None,
                })
            })
            .collect();
        if !defs.is_empty() {
            s.by_space.insert(space.id.clone(), defs);
        }
    }
    save(s);
}

fn save(s: &State) {
    let personal = s.shared_by.get(PERSONAL).cloned().unwrap_or_default();
    let others: BTreeMap<String, Vec<PinDef>> = s
        .shared_by
        .iter()
        .filter(|(k, _)| k.as_str() != PERSONAL)
        .map(|(k, v)| (k.clone(), v.clone()))
        .collect();
    let by_space = s.by_space.clone();
    crate::store::Disk::write(file(), false, move || encode(&by_space, &personal, &others));
}

/// A space's pins, in their order.
pub fn defs(space: &str) -> Vec<PinDef> {
    STATE.with(|s| {
        let mut s = s.borrow_mut();
        load(&mut s);
        s.by_space.get(space).cloned().unwrap_or_default()
    })
}

/// The pins every space of a profile shows, in their order.
pub fn shared(profile: &str) -> Vec<PinDef> {
    STATE.with(|s| {
        let mut s = s.borrow_mut();
        load(&mut s);
        s.shared_by.get(profile).cloned().unwrap_or_default()
    })
}

/// A space's pins as they now are, kept and written when they differ.
pub fn set(space: &str, defs: Vec<PinDef>) {
    STATE.with(|s| {
        let mut s = s.borrow_mut();
        load(&mut s);
        if s.by_space.get(space).cloned().unwrap_or_default() == defs {
            return;
        }
        if defs.is_empty() {
            s.by_space.remove(space);
        } else {
            s.by_space.insert(space.to_string(), defs);
        }
        save(&s);
    })
}

/// The shared pins as they now are. True when they changed.
pub fn set_shared(profile: &str, defs: Vec<PinDef>) -> bool {
    STATE.with(|s| {
        let mut s = s.borrow_mut();
        load(&mut s);
        if s.shared_by.get(profile).cloned().unwrap_or_default() == defs {
            return false;
        }
        if defs.is_empty() {
            s.shared_by.remove(profile);
        } else {
            s.shared_by.insert(profile.to_string(), defs);
        }
        save(&s);
        true
    })
}

/// A space deleted: its pins go with it.
pub fn forget(space: &str) {
    STATE.with(|s| {
        let mut s = s.borrow_mut();
        load(&mut s);
        if s.by_space.remove(space).is_some() {
            save(&s);
        }
    })
}

/// A profile deleted: the pins its spaces all showed go with it.
pub fn forget_shared(profile: &str) {
    STATE.with(|s| {
        let mut s = s.borrow_mut();
        load(&mut s);
        if s.shared_by.remove(profile).is_some() {
            save(&s);
        }
    })
}

// MARK: - the two lists, worked out

pub type Lists = (Vec<PinDef>, Vec<PinDef>);

/// A space's own pin, shown by every space from now on: at the end of the
/// shared ones.
pub fn share(id: &str, own: &[PinDef], shared: &[PinDef]) -> Lists {
    let Some(mut pin) = own.iter().find(|p| p.id == id).cloned() else {
        return (own.to_vec(), shared.to_vec());
    };
    // Folders are a space's own: a pin every space shows is in none.
    pin.folder = None;
    let mut s = shared.to_vec();
    s.push(pin);
    (own.iter().filter(|p| p.id != id).cloned().collect(), s)
}

/// A shared pin kept by one space only: first among its own.
pub fn unshare(id: &str, own: &[PinDef], shared: &[PinDef]) -> Lists {
    let Some(pin) = shared.iter().find(|p| p.id == id).cloned() else {
        return (own.to_vec(), shared.to_vec());
    };
    let mut o = vec![pin];
    o.extend(own.iter().cloned());
    (o, shared.iter().filter(|p| p.id != id).cloned().collect())
}

/// A row's pins, as the row has them, into the space's own and the shared
/// ones, each in the row's order.
pub fn split(defs: &[PinDef], shared: &HashSet<String>) -> Lists {
    (
        defs.iter()
            .filter(|d| !shared.contains(&d.id))
            .cloned()
            .collect(),
        defs.iter()
            .filter(|d| shared.contains(&d.id))
            .cloned()
            .collect(),
    )
}

/// What a space's row holds: the shared pins, then its own, while the
/// shared ones show; its own alone otherwise.
pub fn row(own: &[PinDef], shared: &[PinDef], showing: bool) -> Vec<PinDef> {
    if !showing {
        return own.to_vec();
    }
    let ids: HashSet<&str> = shared.iter().map(|p| p.id.as_str()).collect();
    shared
        .iter()
        .cloned()
        .chain(own.iter().filter(|p| !ids.contains(p.id.as_str())).cloned())
        .collect()
}

/// What a row's shared pins say the shared list now is: nothing while they
/// don't show, and nothing from a row that holds none: a row not yet given
/// them, the switch just turned on, must not wipe them.
pub fn shared_to_write(row_shared: &[PinDef], showing: bool) -> Option<Vec<PinDef>> {
    (showing && !row_shared.is_empty()).then(|| row_shared.to_vec())
}

pub fn decode(data: &[u8]) -> Option<(BTreeMap<String, Vec<PinDef>>, Vec<PinDef>)> {
    let saved: BTreeMap<String, Vec<PinDef>> = serde_json::from_slice(data).ok()?;
    let shared = saved.get(SHARED_KEY).cloned().unwrap_or_default();
    let by_space = saved
        .into_iter()
        .filter(|(k, _)| k != SHARED_KEY && !k.starts_with("shared:"))
        .collect();
    Some((by_space, shared))
}

/// Every profile's shared pins, Personal's under "shared".
pub fn shared_lists(data: &[u8]) -> BTreeMap<String, Vec<PinDef>> {
    let Ok(saved) = serde_json::from_slice::<BTreeMap<String, Vec<PinDef>>>(data) else {
        return BTreeMap::new();
    };
    let mut out = BTreeMap::new();
    for (key, defs) in saved {
        if defs.is_empty() {
            continue;
        }
        if key == SHARED_KEY {
            out.insert(PERSONAL.to_string(), defs);
        } else if let Some(id) = key.strip_prefix("shared:") {
            out.insert(id.to_string(), defs);
        }
    }
    out
}

/// No shared pins, no "shared" key: the file stays what it was for anyone
/// who never turns them on.
pub fn encode(
    by_space: &BTreeMap<String, Vec<PinDef>>,
    shared: &[PinDef],
    others: &BTreeMap<String, Vec<PinDef>>,
) -> Option<Vec<u8>> {
    let mut out: BTreeMap<String, Vec<PinDef>> = by_space.clone();
    if !shared.is_empty() {
        out.insert(SHARED_KEY.into(), shared.to_vec());
    }
    for (profile, defs) in others {
        if !defs.is_empty() {
            out.insert(format!("shared:{profile}"), defs.clone());
        }
    }
    serde_json::to_vec(&out).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn def(letter: &str, listed: Option<bool>) -> PinDef {
        PinDef {
            id: crate::ids::uuid(),
            letter: letter.into(),
            home: format!("https://{}.example/", letter.to_lowercase()),
            title: letter.into(),
            name: None,
            listed,
            folder: None,
            pair: None,
            titled: None,
        }
    }

    #[test]
    fn sharing_moves_a_pin_to_the_end_of_the_shared_ones() {
        let (a, b, m) = (def("A", None), def("B", None), def("M", None));
        let (own, shared) = share(&a.id, &[a.clone(), b.clone()], &[m.clone()]);
        assert_eq!(own, vec![b]);
        assert_eq!(shared, vec![m, a]);
    }

    #[test]
    fn unsharing_moves_a_pin_to_the_start_of_the_spaces_own() {
        let (a, m, n) = (def("A", None), def("M", None), def("N", None));
        let (own, shared) = unshare(&m.id, &[a.clone()], &[m.clone(), n.clone()]);
        assert_eq!(own, vec![m, a]);
        assert_eq!(shared, vec![n]);
    }

    #[test]
    fn an_unknown_pin_changes_nothing() {
        let (a, m) = (def("A", None), def("M", None));
        let x = crate::ids::uuid();
        assert_eq!(
            share(&x, &[a.clone()], &[m.clone()]),
            (vec![a.clone()], vec![m.clone()])
        );
        assert_eq!(unshare(&x, &[a.clone()], &[m.clone()]), (vec![a], vec![m]));
    }

    #[test]
    fn splitting_a_row_keeps_each_list_in_row_order() {
        let (a, m, b, n) = (
            def("A", None),
            def("M", None),
            def("B", None),
            def("N", None),
        );
        let ids: HashSet<String> = [m.id.clone(), n.id.clone()].into();
        let (own, shared) = split(&[a.clone(), m.clone(), b.clone(), n.clone()], &ids);
        assert_eq!(own, vec![a, b]);
        assert_eq!(shared, vec![m, n]);
    }

    #[test]
    fn a_row_is_the_shared_pins_then_the_spaces_own() {
        let (a, m) = (def("A", None), def("M", None));
        assert_eq!(
            row(&[a.clone()], &[m.clone()], true),
            vec![m.clone(), a.clone()]
        );
        assert_eq!(row(&[a.clone()], &[m], false), vec![a]);
    }

    #[test]
    fn shared_to_write_never_wipes() {
        let (m, n) = (def("M", None), def("N", None));
        assert_eq!(
            shared_to_write(&[n.clone(), m.clone()], true),
            Some(vec![n, m])
        );
        assert_eq!(shared_to_write(&[], true), None);
        assert_eq!(shared_to_write(&[def("M", None)], false), None);
    }

    #[test]
    fn a_file_with_shared_pins_reads_both_lists() {
        let json = r#"{"S1": [{"id": "x", "letter": "A", "home": "https://a.example/", "title": "A"}],
            "shared": [{"id": "y", "letter": "M", "home": "https://m.example/", "title": "M"}]}"#;
        let (by_space, shared) = decode(json.as_bytes()).unwrap();
        assert_eq!(by_space["S1"][0].letter, "A");
        assert_eq!(shared[0].letter, "M");
        assert_eq!(by_space.len(), 1);
    }

    #[test]
    fn a_file_from_before_has_no_shared_pins() {
        let json =
            r#"{"S1": [{"id": "x", "letter": "A", "home": "https://a.example/", "title": "A"}]}"#;
        let (by_space, shared) = decode(json.as_bytes()).unwrap();
        assert!(shared.is_empty());
        assert_eq!(by_space["S1"].len(), 1);
    }

    #[test]
    fn writing_and_reading_back_keeps_both_lists() {
        let (a, m) = (def("A", Some(true)), def("M", None));
        let mut by = BTreeMap::new();
        by.insert("S1".to_string(), vec![a.clone()]);
        let data = encode(&by, &[m.clone()], &BTreeMap::new()).unwrap();
        let (by_space, shared) = decode(&data).unwrap();
        assert_eq!(by_space["S1"], vec![a]);
        assert_eq!(shared, vec![m]);
    }

    #[test]
    fn no_shared_pins_writes_no_shared_key() {
        let mut by = BTreeMap::new();
        by.insert("S1".to_string(), vec![def("A", None)]);
        let data = encode(&by, &[], &BTreeMap::new()).unwrap();
        let v: serde_json::Value = serde_json::from_slice(&data).unwrap();
        assert!(v.get("shared").is_none());
    }
}
