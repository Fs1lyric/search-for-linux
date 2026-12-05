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
    /// Renamed to nothing: the bars and the lists show its icon alone, as
    /// Chrome's and Safari's do (Bookmark.unnamed).
    pub fn unnamed(&self) -> bool {
        !self.is_folder() && self.title.trim().is_empty()
    }
    /// The site it is on, for its mark and its letter (Bookmark.host).
    pub fn host(&self) -> Option<String> {
        let url = self.url.as_deref()?;
        url::Url::parse(url)
            .ok()
            .and_then(|u| {
                u.host_str()
                    .map(|h| h.trim_start_matches("www.").to_string())
            })
            .filter(|h| !h.is_empty())
    }
    /// What its icon is looked up by (Bookmark.address).
    pub fn address(&self) -> Option<&str> {
        self.url.as_deref()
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

    /// Every folder in the tree, each with how deep it sits
    /// (Bookmarks.folders).
    pub fn folders(nodes: &[Bookmark], depth: usize) -> Vec<(Bookmark, usize)> {
        nodes
            .iter()
            .filter(|n| n.is_folder())
            .flat_map(|n| {
                let mut out = vec![(n.clone(), depth)];
                out.extend(Bookmarks::folders(
                    n.children.as_deref().unwrap_or_default(),
                    depth + 1,
                ));
                out
            })
            .collect()
    }

    /// Whether `node` is `folder` or lies anywhere inside it
    /// (Bookmarks.holds): a folder can't be moved into itself or into one
    /// of its own.
    pub fn holds(folder: &str, node: &Bookmark) -> bool {
        if node.id == folder {
            return true;
        }
        node.children
            .as_deref()
            .unwrap_or_default()
            .iter()
            .any(|k| Bookmarks::holds(folder, k))
    }

    /// The folders a bookmark sits in, outermost first (Bookmarks.path(to:)).
    pub fn path(&self, id: &str) -> Option<Vec<Bookmark>> {
        fn walk(nodes: &[Bookmark], id: &str, above: Vec<Bookmark>) -> Option<Vec<Bookmark>> {
            for node in nodes {
                if node.id == id {
                    return Some(above);
                }
                if let Some(kids) = node.children.as_deref() {
                    let mut deeper = above.clone();
                    deeper.push(node.clone());
                    if let Some(found) = walk(kids, id, deeper) {
                        return Some(found);
                    }
                }
            }
            None
        }
        walk(&self.roots, id, vec![])
    }

    /// The folder `id` sits in, nil at the top level (Bookmarks.parent(of:)).
    pub fn parent(&self, id: &str) -> Option<String> {
        self.path(id)?.last().map(|f| f.id.clone())
    }

    fn first(&self, test: impl Fn(&Bookmark) -> bool) -> Option<Bookmark> {
        fn walk(nodes: &[Bookmark], test: &dyn Fn(&Bookmark) -> bool) -> Option<Bookmark> {
            for node in nodes {
                if test(node) {
                    return Some(node.clone());
                }
                if let Some(found) = node.children.as_deref().and_then(|kids| walk(kids, test)) {
                    return Some(found);
                }
            }
            None
        }
        walk(&self.roots, &test)
    }

    /// The bookmark kept for a page, wherever it is filed
    /// (Bookmarks.bookmark(for:)).
    pub fn bookmark_for(&self, url: &str) -> Option<Bookmark> {
        self.first(|n| n.url.as_deref() == Some(url))
    }

    pub fn bookmark(&self, id: &str) -> Option<Bookmark> {
        self.first(|n| n.id == id)
    }

    /// Named after its file, which is the profile's (Bookmarks.lastFolderKey).
    fn last_folder_key(&self) -> String {
        format!(
            "bookmarks.lastFolder.{}",
            self.file
                .file_name()
                .map(|n| n.to_string_lossy().to_string())
                .unwrap_or_default()
        )
    }

    /// The folder picked last on a card: the next page bookmarked goes
    /// there too (Bookmarks.lastFolder). A folder gone since counts as none.
    pub fn last_folder(&self) -> Option<String> {
        let id = crate::store::settings().string(&self.last_folder_key())?;
        self.bookmark(&id).filter(|b| b.is_folder()).map(|b| b.id)
    }

    pub fn set_last_folder(&self, folder: Option<&str>) {
        let key = self.last_folder_key();
        match folder {
            Some(id) => crate::store::settings().set(&key, id),
            None => crate::store::settings().remove(&key),
        }
    }

    /// Filed in `folder` (the top level for nil) from its card, and the next
    /// page bookmarked goes there too (Bookmarks.file).
    pub fn file(&mut self, id: &str, folder: Option<&str>) {
        self.move_into(id, folder);
        self.set_last_folder(folder);
    }

    /// A bookmark or folder out of where it is and into `folder`, at its end
    /// (Bookmarks.move(_:into:)). A folder is never moved into itself.
    pub fn move_into(&mut self, id: &str, folder: Option<&str>) {
        if Some(id) == folder {
            return;
        }
        if let Some(target) = folder
            && self
                .path(target)
                .is_some_and(|above| above.iter().any(|f| f.id == id))
        {
            return;
        }
        let Some(node) = self.bookmark(id) else {
            return;
        };
        if self.parent(id).as_deref() == folder {
            return;
        }
        self.remove(id);
        self.insert(node, folder);
    }

    /// A node into a folder (the top level for nil), at its end
    /// (Bookmarks.insert). A folder that isn't there takes it at the top.
    pub fn insert(&mut self, node: Bookmark, folder: Option<&str>) -> Bookmark {
        fn place(nodes: &mut Vec<Bookmark>, node: &Bookmark, folder: &str) -> bool {
            for at in nodes.iter_mut() {
                if at.id == folder && at.is_folder() {
                    at.children.get_or_insert_with(Vec::new).push(node.clone());
                    return true;
                }
                if let Some(kids) = at.children.as_mut()
                    && place(kids, node, folder)
                {
                    return true;
                }
            }
            false
        }
        let placed = folder.is_some_and(|f| place(&mut self.roots, &node, f));
        if !placed {
            self.roots.push(node.clone());
        }
        self.save();
        node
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

    /// A new title or address for one that is kept (Bookmarks.update):
    /// chrome.bookmarks.update, and Edit Address… in the right-click menu.
    /// A folder's address is never set.
    pub fn update(&mut self, id: &str, title: Option<&str>, url: Option<&str>) {
        fn walk(nodes: &mut [Bookmark], id: &str, title: Option<&str>, url: Option<&str>) -> bool {
            for node in nodes.iter_mut() {
                if node.id == id {
                    if let Some(title) = title {
                        node.title = title.to_string();
                    }
                    if let Some(url) = url
                        && !node.is_folder()
                    {
                        node.url = Some(url.to_string());
                    }
                    return true;
                }
                if let Some(kids) = node.children.as_mut()
                    && walk(kids, id, title, url)
                {
                    return true;
                }
            }
            false
        }
        if walk(&mut self.roots, id, title, url) {
            self.save();
        }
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
