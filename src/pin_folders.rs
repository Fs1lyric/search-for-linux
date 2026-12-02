//! Port of PinFolders.swift: folders among the pinned rows, as in Arc's
//! pinned list. A folder holds pinned rows and other folders, folds and
//! opens, and is the space's own. Only rows go in one (a square never does,
//! nor a pin every space shows), and only while Pinned rows and Folders in
//! pinned rows are both on are they drawn.
//!
//! Which folder a pin is in is the pin's own (PinDef.folder, in pins.json);
//! the folders themselves are kept in pin-folders.json, by space.
//!
//! Inside a folder, or at the top of the rows, the folders come first, in
//! their order, then the pins, in theirs. A live folder (LiveFolders.swift)
//! is filled from a web feed: it holds the feed's posts, never a pin.

use crate::pins::PinDef;
use serde::{Deserialize, Deserializer, Serialize};
use std::cell::RefCell;
use std::collections::{BTreeMap, HashMap, HashSet};

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct PinFolder {
    pub id: String,
    pub name: String,
    /// The folder that holds this one; nil at the top of the rows.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub parent: Option<String>,
    pub collapsed: bool,
    /// A live folder's feed.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub feed: Option<String>,
    /// A live folder's posts as last fetched.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub items: Option<Vec<FeedItem>>,
}

/// One post of a live folder's feed: opened as a bookmark is, never a pin.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct FeedItem {
    pub id: String,
    pub title: String,
    pub link: String,
}

impl PinFolder {
    pub fn new(id: &str, name: &str, parent: Option<&str>) -> PinFolder {
        PinFolder {
            id: id.into(),
            name: name.into(),
            parent: parent.map(String::from),
            collapsed: false,
            feed: None,
            items: None,
        }
    }

    pub fn is_live(&self) -> bool {
        self.feed.is_some()
    }
}

/// Leniently, as TabGroup: a folder saved without its folded state is an
/// open one, and a parent that doesn't read is the top.
impl<'de> Deserialize<'de> for PinFolder {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        let v = serde_json::Value::deserialize(d)?;
        let id = v
            .get("id")
            .and_then(|x| x.as_str())
            .ok_or_else(|| serde::de::Error::custom("id"))?
            .to_string();
        let name = v
            .get("name")
            .and_then(|x| x.as_str())
            .ok_or_else(|| serde::de::Error::custom("name"))?
            .to_string();
        let parent = v
            .get("parent")
            .and_then(|x| x.as_str())
            .filter(|p| crate::ids::is_uuid(p))
            .map(String::from);
        let collapsed = v
            .get("collapsed")
            .and_then(|x| x.as_bool())
            .unwrap_or(false);
        let feed = v.get("feed").and_then(|x| x.as_str()).map(String::from);
        let items = if feed.is_some() {
            v.get("items")
                .and_then(|x| serde_json::from_value(x.clone()).ok())
        } else {
            None
        };
        Ok(PinFolder {
            id,
            name,
            parent,
            collapsed,
            feed,
            items,
        })
    }
}

/// A folder, in a folder, in a folder: no deeper.
pub const MAX_DEPTH: usize = 3;

/// One line of the pinned rows: a folder's heading or a pin, with how far
/// in it is set (0 at the top).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Line {
    Folder(PinFolder, usize),
    Pin(String, usize),
    /// A live folder's post.
    Item(FeedItem, String, usize),
}

/// The folders as they can be trusted: a parent that is gone, or a folder
/// that would hold itself, puts the folder at the top; one deeper than
/// MAX_DEPTH goes into the deepest folder above it that may hold it.
pub fn sanitized(folders: &[PinFolder]) -> Vec<PinFolder> {
    let mut seen = HashSet::new();
    let mut out: Vec<PinFolder> = folders
        .iter()
        .filter(|f| seen.insert(f.id.clone()))
        .cloned()
        .collect();
    let ids: HashSet<String> = out.iter().map(|f| f.id.clone()).collect();
    let live: HashSet<String> = out
        .iter()
        .filter(|f| f.is_live())
        .map(|f| f.id.clone())
        .collect();
    for f in out.iter_mut() {
        if let Some(p) = &f.parent
            && (!ids.contains(p) || *p == f.id || live.contains(p))
        {
            f.parent = None;
        }
    }
    // Cycles: walk up from each; a folder met twice is cut loose there.
    for i in 0..out.len() {
        let mut visited: HashSet<String> = [out[i].id.clone()].into();
        let mut current = out[i].parent.clone();
        while let Some(id) = current {
            let Some(at) = out.iter().position(|f| f.id == id) else {
                break;
            };
            if !visited.insert(id) {
                out[i].parent = None;
                break;
            }
            current = out[at].parent.clone();
        }
    }
    // Too deep: up to the ancestor at MAX_DEPTH - 1.
    for i in 0..out.len() {
        let mut chain = ancestors(&out[i].id, &out);
        while chain.len() >= MAX_DEPTH {
            chain.remove(0);
            out[i].parent = chain.first().cloned();
        }
    }
    out
}

/// The folders above one, nearest first.
pub fn ancestors(id: &str, folders: &[PinFolder]) -> Vec<String> {
    let mut chain: Vec<String> = vec![];
    let mut current = folders
        .iter()
        .find(|f| f.id == id)
        .and_then(|f| f.parent.clone());
    while let Some(parent) = current {
        if chain.contains(&parent) {
            break;
        }
        let Some(found) = folders.iter().find(|f| f.id == parent) else {
            break;
        };
        chain.push(parent);
        current = found.parent.clone();
    }
    chain
}

/// 1 for a folder at the top, 2 for one inside it, and so on.
pub fn depth(id: &str, folders: &[PinFolder]) -> usize {
    ancestors(id, folders).len() + 1
}

/// How many levels a folder and what it holds take: 1 for one holding none.
pub fn height(id: &str, folders: &[PinFolder]) -> usize {
    let mut best = 1;
    let mut stack = vec![(id.to_string(), 1)];
    let mut seen = HashSet::new();
    while let Some((current, level)) = stack.pop() {
        if !seen.insert(current.clone()) {
            continue;
        }
        best = best.max(level);
        for child in folders
            .iter()
            .filter(|c| c.parent.as_deref() == Some(current.as_str()))
        {
            stack.push((child.id.clone(), level + 1));
        }
    }
    best
}

/// Whether a folder may go into another (nil: the top), staying within
/// MAX_DEPTH and never inside itself.
pub fn can_move(id: &str, parent: Option<&str>, folders: &[PinFolder]) -> bool {
    let Some(parent) = parent else { return true };
    if is_live(Some(parent), folders) {
        return false;
    }
    if parent == id || ancestors(parent, folders).iter().any(|a| a == id) {
        return false;
    }
    depth(parent, folders) + height(id, folders) <= MAX_DEPTH
}

/// Whether a new folder may be made inside `parent`.
pub fn can_make(parent: Option<&str>, folders: &[PinFolder]) -> bool {
    let Some(parent) = parent else { return true };
    folders.iter().any(|f| f.id == parent)
        && !is_live(Some(parent), folders)
        && depth(parent, folders) < MAX_DEPTH
}

/// Whether a folder is a live one: no pin and no folder goes in it.
pub fn is_live(id: Option<&str>, folders: &[PinFolder]) -> bool {
    let Some(id) = id else { return false };
    folders.iter().any(|f| f.id == id && f.is_live())
}

/// A folder taken away: what it held, folders and pins, goes up into the
/// folder that held it.
pub fn removing(id: &str, folders: &[PinFolder], pins: &[PinDef]) -> (Vec<PinFolder>, Vec<PinDef>) {
    let Some(gone) = folders.iter().find(|f| f.id == id).cloned() else {
        return (folders.to_vec(), pins.to_vec());
    };
    let kept = folders
        .iter()
        .filter(|f| f.id != id)
        .map(|f| {
            let mut f = f.clone();
            if f.parent.as_deref() == Some(id) {
                f.parent = gone.parent.clone();
            }
            f
        })
        .collect();
    let moved = pins
        .iter()
        .map(|p| {
            let mut p = p.clone();
            if p.folder.as_deref() == Some(id) {
                p.folder = gone.parent.clone();
            }
            p
        })
        .collect();
    (kept, moved)
}

/// The pinned rows as drawn: from the top, each level's folders, each
/// followed by what it holds unless it is folded, then that level's pins. A
/// pin whose folder is gone is at the top. `showing`: a pin drawn even inside
/// a folded folder, as Arc keeps the page you are on in sight.
pub fn lines(
    pins: &[(String, Option<String>)],
    folders: &[PinFolder],
    showing: Option<&str>,
) -> Vec<Line> {
    let folders = sanitized(folders);
    // A pin can't be in a live folder: one that says it is, is at the top.
    let ids: HashSet<String> = folders
        .iter()
        .filter(|f| !f.is_live())
        .map(|f| f.id.clone())
        .collect();
    let home = |folder: &Option<String>| folder.clone().filter(|f| ids.contains(f));
    let mut out = vec![];
    fn walk(
        parent: Option<&str>,
        depth: usize,
        folded: bool,
        folders: &[PinFolder],
        pins: &[(String, Option<String>)],
        home: &dyn Fn(&Option<String>) -> Option<String>,
        showing: Option<&str>,
        out: &mut Vec<Line>,
    ) {
        for folder in folders.iter().filter(|f| f.parent.as_deref() == parent) {
            if !folded {
                out.push(Line::Folder(folder.clone(), depth));
            }
            if folder.is_live() {
                if !folded && !folder.collapsed {
                    for item in folder.items.clone().unwrap_or_default() {
                        out.push(Line::Item(item, folder.id.clone(), depth + 1));
                    }
                }
                continue;
            }
            walk(
                Some(&folder.id),
                depth + 1,
                folded || folder.collapsed,
                folders,
                pins,
                home,
                showing,
                out,
            );
        }
        for (id, folder) in pins {
            if home(folder).as_deref() == parent && (!folded || Some(id.as_str()) == showing) {
                out.push(Line::Pin(id.clone(), depth));
            }
        }
    }
    walk(None, 0, false, &folders, pins, &home, showing, &mut out);
    out
}

/// The pins in the order the lines draw them, for a row whose order on disk
/// should match what is seen.
pub fn ordered(pins: &[PinDef], folders: &[PinFolder]) -> Vec<PinDef> {
    let by_id: HashMap<&str, &PinDef> = pins.iter().map(|p| (p.id.as_str(), p)).collect();
    let pairs: Vec<(String, Option<String>)> = pins
        .iter()
        .map(|p| (p.id.clone(), p.folder.clone()))
        .collect();
    ordered_ids(&pairs, folders)
        .iter()
        .filter_map(|id| by_id.get(id.as_str()).map(|p| (*p).clone()))
        .collect()
}

/// The same, by id: every pin, each once, folded folders opened.
pub fn ordered_ids(pins: &[(String, Option<String>)], folders: &[PinFolder]) -> Vec<String> {
    let open: Vec<PinFolder> = folders
        .iter()
        .map(|f| {
            let mut f = f.clone();
            f.collapsed = false;
            f
        })
        .collect();
    lines(pins, &open, None)
        .into_iter()
        .filter_map(|l| match l {
            Line::Pin(id, _) => Some(id),
            _ => None,
        })
        .collect()
}

/// Where a pinned row carried among the folders goes: into `folder` (nil:
/// the top), beside `anchor` (before it, or after), or with no anchor at the
/// end of that folder's pins.
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct Place {
    pub folder: Option<String>,
    pub anchor: Option<String>,
    pub after: bool,
}

/// A line drawn, from its top to its foot.
#[derive(Clone, Debug)]
pub struct Drawn {
    pub line: Line,
    pub top: f64,
    pub foot: f64,
}

/// The place for a pin let go at `y`. Over a folder's heading: into it. Over
/// another pin: beside it, in its folder, before it in its upper half, after
/// it in its lower. Over a live folder or one of its posts, between lines:
/// nil. Above every line: first at the top; below them all: last at the top.
pub fn place(
    y: f64,
    lines: &[Drawn],
    pin_folder: &HashMap<String, Option<String>>,
    carrying: &str,
) -> Option<Place> {
    let (first, last) = (lines.first()?, lines.last()?);
    if y < first.top {
        let top = lines.iter().find_map(|l| match &l.line {
            Line::Pin(id, 0) if id != carrying => Some(id.clone()),
            _ => None,
        });
        return Some(Place {
            folder: None,
            anchor: top,
            after: false,
        });
    }
    if y > last.foot {
        return Some(Place::default());
    }
    let hit = lines.iter().find(|l| {
        !matches!(&l.line, Line::Pin(id, _) if id == carrying) && y >= l.top && y <= l.foot
    })?;
    match &hit.line {
        Line::Folder(f, _) => (!f.is_live()).then(|| Place {
            folder: Some(f.id.clone()),
            ..Default::default()
        }),
        Line::Pin(id, _) => Some(Place {
            folder: pin_folder.get(id).cloned().flatten(),
            anchor: Some(id.clone()),
            after: y > (hit.top + hit.foot) / 2.0,
        }),
        Line::Item(..) => None,
    }
}

/// Where a folder carried by its heading goes: into `parent` (nil: the top),
/// before the folder `before` there, or with none after that level's others.
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct FolderPlace {
    pub parent: Option<String>,
    pub before: Option<String>,
}

/// The place for the folder `carrying` let go at `y`, as `place` works one
/// out for a pin. Over another folder's heading: before it in the heading's
/// upper third, into it below (a live folder: before it only). Over a pin:
/// in that pin's folder. Over itself, anything inside it, between lines, or
/// where it would go too deep: nil.
pub fn folder_place(
    y: f64,
    lines: &[Drawn],
    folders: &[PinFolder],
    pin_folder: &HashMap<String, Option<String>>,
    carrying: &str,
) -> Option<FolderPlace> {
    let folders = sanitized(folders);
    let lines: Vec<&Drawn> = lines
        .iter()
        .filter(|l| !matches!(&l.line, Line::Folder(f, _) if f.id == carrying))
        .collect();
    if !folders.iter().any(|f| f.id == carrying) {
        return None;
    }
    let (first, last) = (lines.first()?, lines.last()?);
    let inside = |id: Option<&str>| match id {
        None => false,
        Some(id) => id == carrying || ancestors(id, &folders).iter().any(|a| a == carrying),
    };
    let fits = |p: FolderPlace| can_move(carrying, p.parent.as_deref(), &folders).then_some(p);
    if y < first.top {
        return fits(FolderPlace {
            parent: None,
            before: folders
                .iter()
                .find(|f| f.parent.is_none() && f.id != carrying)
                .map(|f| f.id.clone()),
        });
    }
    if y > last.foot {
        return fits(FolderPlace::default());
    }
    let hit = lines.iter().find(|l| y >= l.top && y <= l.foot)?;
    match &hit.line {
        Line::Folder(f, _) => {
            if inside(Some(&f.id)) {
                return None;
            }
            if f.is_live() || y < hit.top + (hit.foot - hit.top) / 3.0 {
                return fits(FolderPlace {
                    parent: f.parent.clone(),
                    before: Some(f.id.clone()),
                });
            }
            fits(FolderPlace {
                parent: Some(f.id.clone()),
                before: None,
            })
        }
        Line::Pin(id, _) => {
            let parent = pin_folder.get(id).cloned().flatten();
            if inside(parent.as_deref()) {
                return None;
            }
            fits(FolderPlace {
                parent,
                before: None,
            })
        }
        Line::Item(..) => None,
    }
}

/// The folders with `id` moved to `place`.
pub fn moving(id: &str, place: &FolderPlace, folders: &[PinFolder]) -> Vec<PinFolder> {
    let mut folders = folders.to_vec();
    let Some(index) = folders.iter().position(|f| f.id == id) else {
        return folders;
    };
    if place.before.as_deref() == Some(id) {
        return folders;
    }
    let mut folder = folders.remove(index);
    folder.parent = place.parent.clone();
    if let Some(at) = place
        .before
        .as_ref()
        .and_then(|b| folders.iter().position(|f| &f.id == b))
    {
        folders.insert(at, folder);
    } else {
        let at = folders
            .iter()
            .rposition(|f| f.parent == place.parent)
            .map(|i| i + 1)
            .unwrap_or(folders.len());
        folders.insert(at, folder);
    }
    folders
}

/// The folders less any not in `keeping` that hold no pin, directly or in a
/// folder inside.
pub fn without_empty(
    folders: &[PinFolder],
    keeping: &HashSet<String>,
    pins: &[PinDef],
) -> Vec<PinFolder> {
    let holding: HashSet<String> = pins.iter().filter_map(|p| p.folder.clone()).collect();
    let mut full = HashSet::new();
    for id in holding {
        if folders.iter().any(|f| f.id == id) {
            full.extend(ancestors(&id, folders));
            full.insert(id);
        }
    }
    folders
        .iter()
        .filter(|f| keeping.contains(&f.id) || full.contains(&f.id) || f.is_live())
        .cloned()
        .collect()
}

// MARK: - pin-folders.json

#[derive(Default)]
struct State {
    by_space: BTreeMap<String, Vec<PinFolder>>,
    loaded: bool,
}

thread_local! {
    static STATE: RefCell<State> = RefCell::new(State::default());
}

fn file() -> std::path::PathBuf {
    crate::store::file("pin-folders.json")
}

fn load(s: &mut State) {
    if s.loaded {
        return;
    }
    s.loaded = true;
    if let Ok(data) = std::fs::read(file()) {
        s.by_space = decode(&data);
    }
}

pub fn folders(space: &str) -> Vec<PinFolder> {
    STATE.with(|s| {
        let mut s = s.borrow_mut();
        load(&mut s);
        s.by_space.get(space).cloned().unwrap_or_default()
    })
}

/// PinFolders.bySpace: every space's folders.
pub fn by_space() -> BTreeMap<String, Vec<PinFolder>> {
    STATE.with(|s| {
        let mut s = s.borrow_mut();
        load(&mut s);
        s.by_space.clone()
    })
}

/// A space's folders as they now are. True when they changed.
pub fn set(space: &str, folders: &[PinFolder]) -> bool {
    STATE.with(|s| {
        let mut s = s.borrow_mut();
        load(&mut s);
        let folders = sanitized(folders);
        if s.by_space.get(space).cloned().unwrap_or_default() == folders {
            return false;
        }
        if folders.is_empty() {
            s.by_space.remove(space);
        } else {
            s.by_space.insert(space.to_string(), folders);
        }
        let all = s.by_space.clone();
        crate::store::Disk::write(file(), false, move || encode(&all));
        true
    })
}

/// A space deleted: its folders go with it.
pub fn forget(space: &str) {
    STATE.with(|s| {
        let mut s = s.borrow_mut();
        load(&mut s);
        if s.by_space.remove(space).is_some() {
            let all = s.by_space.clone();
            crate::store::Disk::write(file(), false, move || encode(&all));
        }
    })
}

/// Leniently: a space whose list won't read is a space with no folders,
/// never a file that loses every other space's.
pub fn decode(data: &[u8]) -> BTreeMap<String, Vec<PinFolder>> {
    let Ok(serde_json::Value::Object(top)) = serde_json::from_slice(data) else {
        return BTreeMap::new();
    };
    let mut out = BTreeMap::new();
    for (key, value) in top {
        if !crate::ids::is_uuid(&key) && key != crate::session::FIRST_SPACE {
            continue;
        }
        if let Ok(folders) = serde_json::from_value::<Vec<PinFolder>>(value)
            && !folders.is_empty()
        {
            out.insert(key, folders);
        }
    }
    out
}

pub fn encode(by_space: &BTreeMap<String, Vec<PinFolder>>) -> Option<Vec<u8>> {
    let out: BTreeMap<&String, &Vec<PinFolder>> =
        by_space.iter().filter(|(_, f)| !f.is_empty()).collect();
    serde_json::to_vec(&out).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn id() -> String {
        crate::ids::uuid()
    }

    fn def(letter: &str, folder: Option<&str>) -> PinDef {
        PinDef {
            id: id(),
            letter: letter.into(),
            home: format!("https://{}.example/", letter.to_lowercase()),
            title: letter.into(),
            name: None,
            listed: Some(true),
            folder: folder.map(String::from),
            pair: None,
            titled: None,
        }
    }

    fn folder(name: &str, parent: Option<&str>) -> PinFolder {
        PinFolder::new(&id(), name, parent)
    }

    fn pairs(d: &[&PinDef]) -> Vec<(String, Option<String>)> {
        d.iter().map(|p| (p.id.clone(), p.folder.clone())).collect()
    }

    #[test]
    fn a_pin_in_no_folder_is_written_as_it_always_was() {
        let v = serde_json::to_value(def("A", None)).unwrap();
        assert!(v.get("folder").is_none());
    }

    #[test]
    fn a_folder_saved_without_its_state_is_open_at_the_top() {
        let i = id();
        let json = format!(r#"{{"id":"{i}","name":"Work","parent":"not an id"}}"#);
        let read: PinFolder = serde_json::from_str(&json).unwrap();
        assert_eq!(read, PinFolder::new(&i, "Work", None));
    }

    #[test]
    fn a_space_whose_folders_dont_read_loses_no_other_space() {
        let (good, bad) = (id(), id());
        let work = folder("Work", None);
        let mut by = BTreeMap::new();
        by.insert(good.clone(), vec![work.clone()]);
        let mut top: serde_json::Map<String, serde_json::Value> =
            serde_json::from_slice(&encode(&by).unwrap()).unwrap();
        top.insert(bad, serde_json::json!([{"name": 3}]));
        top.insert("not a space".into(), serde_json::json!([]));
        let read = decode(&serde_json::to_vec(&top).unwrap());
        assert_eq!(read.len(), 1);
        assert_eq!(read[&good], vec![work]);
    }

    #[test]
    fn folders_come_first_then_pins_each_folder_followed_by_what_it_holds() {
        let work = folder("Work", None);
        let docs = folder("Docs", Some(&work.id));
        let (a, b, c) = (
            def("A", None),
            def("B", Some(&work.id)),
            def("C", Some(&docs.id)),
        );
        let l = lines(&pairs(&[&a, &b, &c]), &[work.clone(), docs.clone()], None);
        assert_eq!(
            l,
            vec![
                Line::Folder(work, 0),
                Line::Folder(docs, 1),
                Line::Pin(c.id, 2),
                Line::Pin(b.id, 1),
                Line::Pin(a.id, 0),
            ]
        );
    }

    #[test]
    fn a_folded_folder_hides_what_it_holds_but_the_page_you_are_on() {
        let mut work = folder("Work", None);
        work.collapsed = true;
        let (b, c) = (def("B", Some(&work.id)), def("C", Some(&work.id)));
        let l = lines(&pairs(&[&b, &c]), &[work.clone()], Some(&c.id));
        assert_eq!(l, vec![Line::Folder(work, 0), Line::Pin(c.id, 1)]);
    }

    #[test]
    fn no_deeper_than_three() {
        let a = folder("A", None);
        let b = folder("B", Some(&a.id));
        let c = folder("C", Some(&b.id));
        let d = folder("D", Some(&c.id));
        let s = sanitized(&[a.clone(), b.clone(), c.clone(), d.clone()]);
        assert_eq!(s[3].parent.as_deref(), Some(b.id.as_str()));
        assert!(!can_make(Some(&c.id), &[a.clone(), b.clone(), c.clone()]));
        assert!(can_make(Some(&b.id), &[a.clone(), b.clone(), c.clone()]));
        assert!(!can_move(&a.id, Some(&c.id), &[a.clone(), b, c.clone()]));
    }

    #[test]
    fn cycles_are_cut_loose() {
        let (x, y) = (id(), id());
        let a = PinFolder::new(&x, "A", Some(&y));
        let b = PinFolder::new(&y, "B", Some(&x));
        let s = sanitized(&[a, b]);
        assert!(s.iter().any(|f| f.parent.is_none()));
    }

    #[test]
    fn removing_a_folder_moves_what_it_held_up() {
        let work = folder("Work", None);
        let docs = folder("Docs", Some(&work.id));
        let b = def("B", Some(&docs.id));
        let (f, p) = removing(&docs.id, &[work.clone(), docs.clone()], &[b]);
        assert_eq!(f, vec![work.clone()]);
        assert_eq!(p[0].folder.as_deref(), Some(work.id.as_str()));
    }

    #[test]
    fn a_pin_let_go_over_a_folder_goes_in() {
        let work = folder("Work", None);
        let a = def("A", None);
        let carried = def("Z", None);
        let drawn = vec![
            Drawn {
                line: Line::Folder(work.clone(), 0),
                top: 0.0,
                foot: 30.0,
            },
            Drawn {
                line: Line::Pin(a.id.clone(), 0),
                top: 30.0,
                foot: 60.0,
            },
        ];
        let pf: HashMap<String, Option<String>> = [(a.id.clone(), None)].into();
        assert_eq!(
            place(10.0, &drawn, &pf, &carried.id).unwrap().folder,
            Some(work.id)
        );
        let p = place(50.0, &drawn, &pf, &carried.id).unwrap();
        assert_eq!(p.anchor, Some(a.id));
        assert!(p.after);
        assert_eq!(
            place(100.0, &drawn, &pf, &carried.id),
            Some(Place::default())
        );
    }

    #[test]
    fn moving_a_folder_before_another() {
        let (a, b) = (folder("A", None), folder("B", None));
        let moved = moving(
            &b.id,
            &FolderPlace {
                parent: None,
                before: Some(a.id.clone()),
            },
            &[a.clone(), b.clone()],
        );
        assert_eq!(moved, vec![b, a]);
    }
}
