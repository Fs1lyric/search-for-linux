//! Port of Bookmarks.swift: bookmarks, a tree of sites and folders kept in
//! upstream's bookmarks.json (id, title, url for a site, children for a folder).

use serde::{Deserialize, Serialize};
use std::cell::RefCell;
use std::collections::{HashMap, HashSet};

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Bookmark {
    #[serde(default = "crate::ids::uuid")]
    pub id: String,
    pub title: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub url: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub children: Option<Vec<Bookmark>>,
}

impl Bookmark {
    pub fn site(title: &str, url: &str) -> Bookmark {
        Bookmark {
            id: crate::ids::uuid(),
            title: title.into(),
            url: Some(url.into()),
            children: None,
        }
    }
    pub fn folder(title: &str, children: Vec<Bookmark>) -> Bookmark {
        Bookmark {
            id: crate::ids::uuid(),
            title: title.into(),
            url: None,
            children: Some(children),
        }
    }
    pub fn is_folder(&self) -> bool {
        self.url.is_none()
    }
    /// What a row says: its title, else its address without the scheme.
    pub fn label(&self) -> String {
        let t = self.title.trim();
        if !t.is_empty() {
            return t.to_string();
        }
        self.url
            .as_deref()
            .map(crate::address::pretty)
            .unwrap_or_else(|| "Untitled".into())
    }
}

pub const TOP_KEY: &str = "bookmarks.top";

pub struct Bookmarks {
    pub roots: Vec<Bookmark>,
    file: std::path::PathBuf,
}

pub fn count(nodes: &[Bookmark]) -> usize {
    nodes
        .iter()
        .map(|n| {
            if n.is_folder() {
                count(n.children.as_deref().unwrap_or_default())
            } else {
                1
            }
        })
        .sum()
}

pub fn urls(nodes: &[Bookmark]) -> Vec<String> {
    nodes
        .iter()
        .flat_map(|n| {
            if n.is_folder() {
                urls(n.children.as_deref().unwrap_or_default())
            } else {
                n.url.clone().into_iter().collect()
            }
        })
        .collect()
}

/// Folders with the same name are one folder; a page already there isn't
/// added again.
fn merge(
    incoming: Vec<Bookmark>,
    nodes: &mut Vec<Bookmark>,
    added: &mut usize,
    already: &mut usize,
) {
    let mut folders: HashMap<String, usize> = HashMap::new();
    for (i, n) in nodes.iter().enumerate() {
        if n.is_folder() {
            folders.entry(n.title.clone()).or_insert(i);
        }
    }
    let mut pages: HashSet<String> = nodes.iter().filter_map(|n| n.url.clone()).collect();
    for node in incoming {
        if node.is_folder() {
            if let Some(&at) = folders.get(&node.title) {
                let mut kids = nodes[at].children.take().unwrap_or_default();
                merge(node.children.unwrap_or_default(), &mut kids, added, already);
                nodes[at].children = Some(kids);
            } else {
                folders.insert(node.title.clone(), nodes.len());
                *added += count(std::slice::from_ref(&node));
                nodes.push(node);
            }
        } else if let Some(u) = node.url.clone() {
            if pages.insert(u) {
                nodes.push(node);
                *added += 1;
            } else {
                *already += 1;
            }
        }
    }
}

impl Bookmarks {
    pub fn at(file: std::path::PathBuf) -> Bookmarks {
        let roots = crate::store::read_json(&file).unwrap_or_default();
        Bookmarks { roots, file }
    }

    pub fn count(&self) -> usize {
        count(&self.roots)
    }

    /// The sites of the top-level folder called Home, for a blank tab's
    /// grid (HomeGrid.swift): sixteen at most, four to a row.
    pub fn home_sites(&self) -> Vec<Bookmark> {
        self.roots
            .iter()
            .find(|n| n.is_folder() && n.title.trim().eq_ignore_ascii_case("Home"))
            .map(|home| {
                home.children
                    .clone()
                    .unwrap_or_default()
                    .into_iter()
                    .filter(|n| !n.is_folder() && n.url.is_some())
                    .take(16)
                    .collect()
            })
            .unwrap_or_default()
    }

    pub fn contains(&self, url: &str) -> bool {
        urls(&self.roots).iter().any(|u| u == url)
    }

    /// ⌘D: the page, at the top level, once.
    pub fn add(&mut self, url: &str, title: &str) -> Option<Bookmark> {
        if self.contains(url) {
            return None;
        }
        let b = Bookmark::site(title, url);
        self.roots.push(b.clone());
        self.save();
        Some(b)
    }

    /// A bookmark or folder renamed in place (BookmarkMenu's Rename).
    pub fn rename(&mut self, id: &str, name: &str) {
        fn walk(nodes: &mut [Bookmark], id: &str, name: &str) -> bool {
            for node in nodes.iter_mut() {
                if node.id == id {
                    node.title = name.trim().to_string();
                    return true;
                }
                if let Some(kids) = node.children.as_mut()
                    && walk(kids, id, name)
                {
                    return true;
                }
            }
            false
        }
        if walk(&mut self.roots, id, name) {
            self.save();
        }
    }

    pub fn remove(&mut self, id: &str) {
        fn prune(id: &str, nodes: Vec<Bookmark>) -> Vec<Bookmark> {
            nodes
                .into_iter()
                .filter(|n| n.id != id)
                .map(|mut n| {
                    n.children = n.children.map(|c| prune(id, c));
                    n
                })
                .collect()
        }
        self.roots = prune(id, std::mem::take(&mut self.roots));
        self.save();
    }

    pub fn remove_url(&mut self, url: &str) {
        let ids: Vec<String> = self
            .find(|b| b.url.as_deref() == Some(url))
            .into_iter()
            .map(|b| b.id)
            .collect();
        for id in ids {
            self.remove(&id);
        }
    }

    fn find(&self, test: impl Fn(&Bookmark) -> bool) -> Vec<Bookmark> {
        fn walk(nodes: &[Bookmark], test: &dyn Fn(&Bookmark) -> bool, out: &mut Vec<Bookmark>) {
            for n in nodes {
                if test(n) {
                    out.push(n.clone());
                }
                walk(n.children.as_deref().unwrap_or_default(), test, out);
            }
        }
        let mut out = vec![];
        walk(&self.roots, &test, &mut out);
        out
    }

    /// Sites whose title or address hold every word typed, with their folders.
    pub fn matches(&self, text: &str) -> Vec<(Bookmark, Vec<String>)> {
        let words: Vec<String> = text
            .to_lowercase()
            .split_whitespace()
            .map(String::from)
            .collect();
        if words.is_empty() {
            return vec![];
        }
        fn walk(
            nodes: &[Bookmark],
            path: Vec<String>,
            words: &[String],
            out: &mut Vec<(Bookmark, Vec<String>)>,
        ) {
            for n in nodes {
                if n.is_folder() {
                    let mut p = path.clone();
                    p.push(n.title.clone());
                    walk(n.children.as_deref().unwrap_or_default(), p, words, out);
                } else {
                    let hay = format!(
                        "{} {}",
                        n.title.to_lowercase(),
                        n.url
                            .as_deref()
                            .map(crate::history::stripped)
                            .unwrap_or_default()
                    );
                    if words.iter().all(|w| hay.contains(w.as_str())) {
                        out.push((n.clone(), path.clone()));
                    }
                }
            }
        }
        let mut out = vec![];
        walk(&self.roots, vec![], &words, &mut out);
        out
    }

    /// Bookmarks brought over from another browser: into the top level the
    /// first time (or when most of them are already there), else into a
    /// folder named for that browser.
    pub fn take(&mut self, nodes: Vec<Bookmark>, from: &str) -> (usize, usize) {
        if nodes.is_empty() {
            return (0, 0);
        }
        let (mut added, mut already) = (0, 0);
        let settings = crate::store::settings();
        if self.roots.is_empty() {
            added = count(&nodes);
            self.roots = nodes;
            settings.set(TOP_KEY, from);
        } else if self.into_top(&nodes, from) {
            let mut roots = std::mem::take(&mut self.roots);
            merge(nodes, &mut roots, &mut added, &mut already);
            self.roots = roots;
        } else {
            let at = self
                .roots
                .iter()
                .position(|r| r.is_folder() && r.title == from);
            let mut kids = at
                .and_then(|i| self.roots[i].children.take())
                .unwrap_or_default();
            merge(nodes, &mut kids, &mut added, &mut already);
            match at {
                Some(i) => self.roots[i].children = Some(kids),
                None => self.roots.push(Bookmark::folder(from, kids)),
            }
        }
        self.save();
        (added, already)
    }

    fn into_top(&self, nodes: &[Bookmark], from: &str) -> bool {
        let s = crate::store::settings();
        if let Some(top) = s.string(TOP_KEY) {
            return top == from;
        }
        let theirs = urls(nodes);
        if theirs.is_empty() {
            return false;
        }
        let ours: HashSet<String> = urls(&self.roots).into_iter().collect();
        let shared = theirs.iter().filter(|u| ours.contains(*u)).count();
        if shared * 2 < theirs.len() {
            return false;
        }
        s.set(TOP_KEY, from);
        true
    }

    fn save(&self) {
        let roots = self.roots.clone();
        crate::store::Disk::write(self.file.clone(), false, move || {
            serde_json::to_vec(&roots).ok()
        });
    }
}

/// A flat list of (folder path, title, url) as a tree of folders.
pub fn tree(flat: Vec<(Vec<String>, String, String)>) -> Vec<Bookmark> {
    let mut roots: Vec<Bookmark> = vec![];
    for (path, title, url) in flat {
        let mut level = &mut roots;
        for name in path {
            let at = match level.iter().position(|n| n.is_folder() && n.title == name) {
                Some(i) => i,
                None => {
                    level.push(Bookmark::folder(&name, vec![]));
                    level.len() - 1
                }
            };
            level = level[at].children.get_or_insert_with(Vec::new);
        }
        level.push(Bookmark::site(&title, &url));
    }
    roots
}

thread_local! {
    /// One list per profile, read on first use (Profiles.bookmarkLists).
    static SHARED: RefCell<std::collections::HashMap<String, Bookmarks>> =
        RefCell::new(std::collections::HashMap::new());
}

/// Profiles.bookmarks(_:): a profile's bookmarks. Personal's is
/// bookmarks.json; another's is a file of its own.
pub fn of<R>(profile: &str, f: impl FnOnce(&mut Bookmarks) -> R) -> R {
    let name = if profile == crate::profiles::PERSONAL_ID {
        "bookmarks.json".to_string()
    } else {
        format!("bookmarks-{profile}.json")
    };
    SHARED.with(|b| {
        let mut b = b.borrow_mut();
        f(b.entry(profile.to_string())
            .or_insert_with(|| Bookmarks::at(crate::store::file(&name))))
    })
}

/// The bookmarks of the window in front's profile.
pub fn with<R>(f: impl FnOnce(&mut Bookmarks) -> R) -> R {
    of(&crate::profiles::here(), f)
}

/// Its profile deleted: the list goes with it (Bookmarks.retire).
pub fn retire(profile: &str) {
    SHARED.with(|b| b.borrow_mut().remove(profile));
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fresh() -> Bookmarks {
        Bookmarks {
            roots: vec![],
            file: std::env::temp_dir().join(format!("bm-{}.json", crate::ids::uuid())),
        }
    }

    #[test]
    fn add_once_and_find() {
        let mut b = fresh();
        assert!(b.add("https://a.com/", "Alpha").is_some());
        assert!(b.add("https://a.com/", "Alpha").is_none());
        assert_eq!(b.matches("alp")[0].0.title, "Alpha");
        b.remove_url("https://a.com/");
        assert_eq!(b.count(), 0);
    }

    #[test]
    fn flat_lists_become_folders_and_merge() {
        let t = tree(vec![
            (vec!["Work".into()], "Mail".into(), "https://m.com/".into()),
            (vec![], "News".into(), "https://n.com/".into()),
            (vec!["Work".into()], "Docs".into(), "https://d.com/".into()),
        ]);
        assert_eq!(t.len(), 2);
        assert_eq!(t[0].children.as_ref().unwrap().len(), 2);
        let mut b = fresh();
        assert_eq!(b.take(t.clone(), "Zen").0, 3);
        let mut more = t;
        more[0]
            .children
            .as_mut()
            .unwrap()
            .push(Bookmark::site("New", "https://new.com/"));
        let (added, already) = b.take(more, "Zen");
        assert_eq!((added, already), (1, 3));
        assert_eq!(b.count(), 4);
    }
}
