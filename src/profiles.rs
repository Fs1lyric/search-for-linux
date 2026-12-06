//! Port of Profiles.swift: whole separate browsers in one app, as in Chrome,
//! Safari and Arc. A profile holds its own spaces (and so their tabs, pins
//! and groups), its own cookies, sign-ins and site storage, its own history
//! and its own bookmarks. A window belongs to one profile for its whole
//! life, as in Chrome and Safari: its column shows that profile's spaces and
//! nothing of any other's — not their dots, not ⌃1–⌃9, not ⌃Tab, not Move to
//! Space, not the history the field offers. With Settings › Profiles in one
//! window on, the windows of several profiles take turns in one place
//! instead, and the space's menu, ⌃1–⌃9 and the swipe reach every profile's
//! spaces (see OneWindow.swift); each window still holds its own profile's
//! alone.
//!
//! There is always one, "Personal": everything there was before profiles,
//! left where it was — the same store, files and spaces — so nobody's data
//! moves. Until a second one is made in Settings › Tabs › Profiles, nothing
//! about profiles shows anywhere.
//!
//! Shared by every profile, on purpose: the settings, the extensions, the
//! passwords in the keyring, downloads, and the icons of sites. Never synced
//! anywhere.

use crate::browser::BrowserRef;
use crate::spaces::Space;
use serde::{Deserialize, Serialize};
use std::cell::RefCell;

pub const PERSONAL_ID: &str = "00000000-0000-0000-0000-0000000000A1";

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Profile {
    pub id: String,
    pub name: String,
    /// Its first space: what a window of the profile shows with spaces off.
    /// Any space can be deleted while the profile keeps another; the home's
    /// going makes the next one in the order the home (Personal's too, kept
    /// in profiles.json; an older Search reads the first back).
    pub home: String,
}

impl Profile {
    pub fn is_personal(&self) -> bool {
        self.id == PERSONAL_ID
    }
    pub fn personal() -> Profile {
        Profile {
            id: PERSONAL_ID.into(),
            name: "Personal".into(),
            home: crate::session::FIRST_SPACE.into(),
        }
    }
}

/// A new UUID string, as UUID().uuidString writes it.
pub fn new_id() -> String {
    let mut b = [0u8; 16];
    if std::fs::File::open("/dev/urandom")
        .and_then(|mut f| std::io::Read::read_exact(&mut f, &mut b))
        .is_err()
    {
        let n = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        b = n.to_le_bytes();
    }
    b[6] = (b[6] & 0x0f) | 0x40;
    b[8] = (b[8] & 0x3f) | 0x80;
    let h: String = b.iter().map(|x| format!("{x:02X}")).collect();
    format!(
        "{}-{}-{}-{}-{}",
        &h[0..8],
        &h[8..12],
        &h[12..16],
        &h[16..20],
        &h[20..32]
    )
}

pub struct Profiles {
    /// Every profile, in the order the user put them: Personal first unless
    /// moved (see move_by). The order is profiles.json's own.
    list: Vec<Profile>,
    watchers: Vec<Box<dyn Fn()>>,
}

thread_local! {
    static SHARED: RefCell<Option<Profiles>> = const { RefCell::new(None) };
}

/// Profiles.shared.
pub fn with<R>(f: impl FnOnce(&mut Profiles) -> R) -> R {
    SHARED.with(|p| {
        let mut p = p.borrow_mut();
        let p = p.get_or_insert_with(|| Profiles {
            list: Profiles::read(),
            watchers: Vec::new(),
        });
        f(p)
    })
}

/// Told whenever the list changes (@Published list).
pub fn watch(f: impl Fn() + 'static) {
    with(|p| p.watchers.push(Box::new(f)));
}

fn changed() {
    // Called outside `with`, so a watcher may read the list.
    let watchers = with(|p| std::mem::take(&mut p.watchers));
    for w in &watchers {
        w();
    }
    with(|p| {
        let mut later = std::mem::take(&mut p.watchers);
        p.watchers = watchers;
        p.watchers.append(&mut later);
    });
}

impl Profiles {
    pub fn list(&self) -> Vec<Profile> {
        self.list.clone()
    }

    /// More than one: only then does anything about profiles show.
    pub fn several(&self) -> bool {
        self.list.len() > 1
    }

    pub fn profile(&self, id: &str) -> Profile {
        self.list
            .iter()
            .find(|p| p.id == id)
            .cloned()
            .unwrap_or_else(Profile::personal)
    }

    // MARK: - the file

    fn file() -> std::path::PathBuf {
        crate::store::file("profiles.json")
    }

    pub fn read() -> Vec<Profile> {
        let saved: Vec<Profile> = crate::store::read_json(&Self::file()).unwrap_or_default();
        let personal = saved
            .iter()
            .find(|p| p.is_personal())
            .map(|p| Profile {
                id: PERSONAL_ID.into(),
                name: p.name.clone(),
                home: p.home.clone(),
            })
            .unwrap_or_else(Profile::personal);
        let others: Vec<Profile> = saved.iter().filter(|p| !p.is_personal()).cloned().collect();
        // Where Personal stands in the file is where it was moved to; a file
        // without it (only ever written by hand) has it first.
        let Some(at) = saved.iter().position(|p| p.is_personal()) else {
            let mut list = vec![personal];
            list.extend(others);
            return list;
        };
        let mut list = others;
        let before = saved[..at].iter().filter(|p| !p.is_personal()).count();
        list.insert(before.min(list.len()), personal);
        list
    }

    fn write(&self) {
        let snapshot = self.list.clone();
        // A list with only Personal, named as it always was, is no file at all.
        if snapshot.len() == 1 && snapshot[0] == Profile::personal() {
            crate::store::Disk::remove(Self::file());
            return;
        }
        crate::store::Disk::write(Self::file(), false, move || {
            serde_json::to_vec(&snapshot).ok()
        });
    }

    // MARK: - making, renaming, deleting

    /// A new profile and its first space, which shares the profile's own
    /// store: signed out of everything, with nothing in its history.
    /// `home`: the space it starts with, for one made by an import.
    pub fn add(&mut self, name: &str, home: Option<Space>) -> Profile {
        let id = new_id();
        let mut space = home.unwrap_or_else(|| Space {
            id: new_id(),
            name: name.to_string(),
            colour: 0,
            icon: Some("house".into()),
            ..Space::first()
        });
        space.profile = Some(id.clone());
        space.shares_sign_ins = Some(true);
        let made = Profile {
            id,
            name: name.to_string(),
            home: space.id.clone(),
        };
        self.list.push(made.clone());
        self.write();
        let mut all = crate::spaces::read();
        all.push(space);
        // Written now: a window of the profile may open on its first space
        // in the same turn (Profiles.go, the Profile menu).
        crate::spaces::write_now(&all);
        made
    }

    pub fn rename(&mut self, id: &str, name: &str) {
        let name = name.trim();
        let Some(at) = self.list.iter().position(|p| p.id == id) else {
            return;
        };
        if name.is_empty() {
            return;
        }
        self.list[at].name = name.to_string();
        self.write();
    }

    /// One place to the left (-1) or right (1), with its spaces: the order
    /// of the space's menu, ⌃1–⌃9 and the swipe with profiles in one window.
    pub fn move_by(&mut self, id: &str, step: isize) {
        let Some(at) = self.list.iter().position(|p| p.id == id) else {
            return;
        };
        let to = at as isize + step;
        if to < 0 || to as usize >= self.list.len() {
            return;
        }
        self.list.swap(at, to as usize);
        self.write();
    }

    /// A profile deleted: its windows go, then its spaces, their sessions,
    /// pins and stores, its history, bookmarks and archive, and its files.
    /// Personal can't go.
    pub fn delete(&mut self, id: &str) {
        if id == PERSONAL_ID || !self.list.iter().any(|p| p.id == id) {
            return;
        }
        // Never left without a window: one of Personal's first, if no other
        // profile has one open.
        let windows = crate::windows::all();
        if windows.iter().any(|w| w.browser.profile == id)
            && !windows.iter().any(|w| w.browser.profile != id)
        {
            open(PERSONAL_ID);
        }
        for w in crate::windows::all() {
            if w.browser.profile == id {
                gtk::prelude::GtkWindowExt::close(&w.window);
            }
        }
        crate::one_window::tidy();
        let all = crate::spaces::read();
        let gone: Vec<Space> = all
            .iter()
            .filter(|s| s.profile_id() == id)
            .cloned()
            .collect();
        crate::spaces::write(
            &all.iter()
                .filter(|s| s.profile_id() != id)
                .cloned()
                .collect::<Vec<_>>(),
        );
        for space in &gone {
            crate::session::erase(&space.id);
            crate::pins::forget(&space.id);
            // A space with sign-ins of its own has a store of its own.
            if space.shares_sign_ins != Some(true) {
                crate::spaces::erase_store(&space.id);
            }
        }
        crate::pins::forget_shared(id);
        crate::spaces::erase_store(id);
        crate::history::retire(id);
        crate::bookmarks::retire(id);
        crate::archive::Archive::forget(id);
        // Never opened this run: their files go all the same.
        for name in [format!("history-{id}.json"), format!("bookmarks-{id}.json")] {
            crate::store::Disk::remove(crate::store::file(&name));
        }
        crate::store::settings().remove(&format!("space.current.{id}"));
        self.list.retain(|p| p.id != id);
        self.write();
    }

    /// Its home deleted: the space that takes its place.
    pub fn rehome(&mut self, id: &str, space: &str) {
        let Some(at) = self.list.iter().position(|p| p.id == id) else {
            return;
        };
        if self.list[at].home == space {
            return;
        }
        self.list[at].home = space.to_string();
        self.write();
    }
}

/// Profiles.shared.add, telling the watchers.
pub fn add(name: &str, home: Option<Space>) -> Profile {
    let made = with(|p| p.add(name, home));
    changed();
    made
}

pub fn rename(id: &str, name: &str) {
    with(|p| p.rename(id, name));
    changed();
}

pub fn move_by(id: &str, step: isize) {
    with(|p| p.move_by(id, step));
    changed();
}

/// Profiles.shared.delete, telling the watchers.
pub fn delete(id: &str) {
    with(|p| p.delete(id));
    changed();
}

pub fn rehome(id: &str, space: &str) {
    with(|p| p.rehome(id, space));
    changed();
}

// MARK: - Browsers.open(profile:)

/// A window of this profile: the one already open in front, or a new one at
/// the space it was last in, its tabs read back from the profile's own files
/// when no window of it is open.
/// With profiles in one window, the profile's window takes the place of the
/// one in front instead (see one_window.rs).
pub fn open(id: &str) -> Option<BrowserRef> {
    if crate::one_window::on()
        && let Some(here) = crate::windows::front().map(|w| w.browser.clone())
        && here.profile != id
    {
        return Some(crate::one_window::join_profile(id, &here));
    }
    if let Some(open) = crate::windows::all()
        .iter()
        .rev()
        .find(|w| w.browser.profile == id)
    {
        gtk::prelude::GtkWindowExt::present(&open.window);
        return Some(open.browser.clone());
    }
    let app = gtk::gio::Application::default()?
        .downcast::<gtk::Application>()
        .ok()?;
    let w = crate::windows::open_in(&app, &last_space(id));
    gtk::prelude::GtkWindowExt::present(&w.window);
    Some(w.browser.clone())
}

/// The profile whose window is in front, for the histories, bookmarks and
/// stores that go by profile. Personal's with no window (a test, a script).
pub fn here() -> String {
    crate::windows::front()
        .map(|w| w.browser.profile.clone())
        .unwrap_or_else(|| PERSONAL_ID.to_string())
}

/// The spaces a profile holds, for Settings (Profiles.spaces(of:)).
pub fn spaces_of(id: &str) -> Vec<Space> {
    crate::spaces::read_profile(id)
}

/// Profile 1–9 (Settings › Shortcuts): the Nth in the profiles' order, as
/// File › Profile would bring it. Nothing past the last (#1437).
pub fn go(index: usize, from: &BrowserRef) {
    let Some(profile) = with(|p| p.list()).get(index).map(|p| p.id.clone()) else {
        return;
    };
    if profile == from.profile || !with(|p| p.several()) {
        return;
    }
    open(&profile);
}

/// Next Profile and Previous Profile: the one after or before this
/// window's, round from the last to the first (#1437).
pub fn step(step: isize, from: &BrowserRef) {
    let list = with(|p| p.list());
    if !with(|p| p.several()) {
        return;
    }
    let Some(at) = list.iter().position(|p| p.id == from.profile) else {
        return;
    };
    let count = list.len() as isize;
    let to = ((at as isize + step) % count + count) % count;
    go(to as usize, from);
}

/// The space a profile's window was last in, or its home.
pub fn last_space(id: &str) -> String {
    crate::store::settings()
        .string(&format!("space.current.{id}"))
        .filter(|last| {
            crate::spaces::read()
                .iter()
                .any(|s| &s.id == last && s.profile_id() == id)
        })
        .unwrap_or_else(|| with(|p| p.profile(id).home))
}

use gtk::prelude::Cast;

#[cfg(test)]
mod tests {
    use super::*;

    /// Writes the shared profiles.json, so it runs on the webkit-tests
    /// thread, where every other test that touches a profile already runs
    /// (profile_badge's badge test calls `profiles::add`). Off that thread
    /// the two raced and this one failed about one run in ten.
    #[test]
    fn personal_is_first_without_a_file_and_kept_where_moved() {
        crate::move_picked::tests::on_webkit(|| {
            let other = Profile {
                id: new_id(),
                name: "Work".into(),
                home: new_id(),
            };
            let file = Profiles::file();
            // Writes queued by other tests go to the disk thread, and one
            // landing in the middle of this test would clobber the bytes it
            // puts there itself: everything asked for so far is written
            // first, and again before each read below.
            crate::store::Disk::drain();
            let saved = std::fs::read(&file).ok();
            std::fs::create_dir_all(file.parent().unwrap()).unwrap();
            std::fs::write(&file, serde_json::to_vec(&[other.clone()]).unwrap()).unwrap();
            crate::store::Disk::drain();
            assert_eq!(
                Profiles::read()
                    .iter()
                    .map(|p| p.id.clone())
                    .collect::<Vec<_>>(),
                [PERSONAL_ID.to_string(), other.id.clone()]
            );
            let mut renamed = Profile::personal();
            renamed.name = "Me".into();
            std::fs::write(
                &file,
                serde_json::to_vec(&[other.clone(), renamed]).unwrap(),
            )
            .unwrap();
            crate::store::Disk::drain();
            let read = Profiles::read();
            assert_eq!(read[1].id, PERSONAL_ID);
            assert_eq!(read[1].name, "Me");
            match saved {
                Some(b) => std::fs::write(&file, b).unwrap(),
                None => {
                    let _ = std::fs::remove_file(&file);
                }
            }
        });
    }

    #[test]
    fn ids_look_like_uuids() {
        let id = new_id();
        assert_eq!(id.len(), 36);
        assert_ne!(id, new_id());
    }
}
