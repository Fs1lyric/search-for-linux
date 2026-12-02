//! Port of Loot.swift: what you have kept.
//!
//! Downloads work already (Fetching.swift); this is only the memory of them,
//! so a file fetched an hour ago is one click from the file manager rather
//! than a hunt through a folder.

use crate::store::{self, Disk};
use serde::{Deserialize, Serialize};
use std::cell::RefCell;
use std::rc::Rc;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Keep {
    pub name: String,
    pub from: String,
    pub path: String,
    pub date: f64,
    /// Where the file came from, for Copy Address. None for a file listed
    /// before this was noted, one from inside its page or from a private tab,
    /// and one whose address went with the history.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub address: Option<String>,
}

impl Keep {
    /// Upstream's `id`.
    pub fn id(&self) -> &str {
        &self.path
    }

    pub fn still_there(&self) -> bool {
        std::path::Path::new(&self.path).exists()
    }

    /// The address as another app can fetch it. A blob: or data: one means
    /// nothing outside its page, and a data: one is the whole file again. A
    /// password in the address goes in neither the list's file nor the
    /// clipboard.
    pub fn address(of: Option<&str>) -> Option<String> {
        let mut url = url::Url::parse(of?).ok()?;
        if !matches!(url.scheme(), "http" | "https") {
            return None;
        }
        url.set_username("").ok()?;
        url.set_password(None).ok()?;
        Some(url.to_string())
    }
}

/// Fifty is more than anybody scrolls back through.
const MOST: usize = 50;

#[derive(Default)]
pub struct Loot {
    kept: Vec<Keep>,
}

thread_local! {
    static LOOT: Rc<RefCell<Loot>> = Rc::new(RefCell::new(Loot::loaded()));
}

/// The one list, as upstream's `Shared.loot`.
pub fn shared() -> Rc<RefCell<Loot>> {
    LOOT.with(|l| l.clone())
}

impl Loot {
    fn file() -> std::path::PathBuf {
        store::file("downloads.json")
    }

    fn loaded() -> Loot {
        let kept = std::fs::read(Loot::file())
            .ok()
            .and_then(|data| serde_json::from_slice::<Vec<Keep>>(&data).ok())
            .unwrap_or_default();
        Loot { kept }
    }

    pub fn kept(&self) -> &[Keep] {
        &self.kept
    }

    pub fn add(&mut self, keep: Keep) {
        self.kept.retain(|k| k.path != keep.path);
        self.kept.insert(0, keep);
        if self.kept.len() > MOST {
            self.kept.truncate(MOST);
        }
        self.save();
    }

    pub fn forget(&mut self, id: &str) {
        self.kept.retain(|k| k.id() != id);
        self.save();
    }

    /// Only the list is emptied. Files you asked for are yours, and deleting
    /// them is the file manager's business, not a browser's.
    pub fn forget_all(&mut self) {
        self.kept.clear();
        self.save();
    }

    /// History cleared: the addresses are a list of where you have been, and
    /// can carry a signed link. The files stay listed.
    pub fn forget_addresses(&mut self) {
        if !self.kept.iter().any(|k| k.address.is_some()) {
            return;
        }
        for keep in &mut self.kept {
            keep.address = None;
        }
        self.save();
    }

    /// The file in the file manager, with it picked out
    /// (NSWorkspace.activateFileViewerSelecting).
    pub fn reveal(&self, keep: &Keep) {
        crate::platform::files::show_in_files(std::path::Path::new(&keep.path));
    }

    /// The file in whatever opens it (NSWorkspace.open).
    pub fn open(&self, keep: &Keep) {
        use gtk::gio::prelude::*;
        let _ = gtk::gio::AppInfo::launch_default_for_uri(
            &gtk::gio::File::for_path(&keep.path).uri(),
            gtk::gio::AppLaunchContext::NONE,
        );
    }

    fn save(&self) {
        let snapshot = self.kept.clone();
        // One after another, the newest last (see Disk).
        Disk::write(Loot::file(), false, move || {
            serde_json::to_vec(&snapshot).ok()
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn keep(path: &str) -> Keep {
        Keep {
            name: path.rsplit('/').next().unwrap_or(path).to_string(),
            from: "example.com".into(),
            path: path.into(),
            date: crate::session::now(),
            address: Some("https://example.com/f.pdf".into()),
        }
    }

    #[test]
    fn the_newest_is_first_and_a_path_is_listed_once() {
        let mut loot = Loot {
            kept: vec![keep("/tmp/a")],
        };
        loot.add(keep("/tmp/b"));
        loot.add(keep("/tmp/a"));
        assert_eq!(
            loot.kept()
                .iter()
                .map(|k| k.path.as_str())
                .collect::<Vec<_>>(),
            ["/tmp/a", "/tmp/b"]
        );
    }

    #[test]
    fn fifty_at_most() {
        let mut loot = Loot::default();
        for n in 0..60 {
            loot.add(keep(&format!("/tmp/{n}")));
        }
        assert_eq!(loot.kept().len(), MOST);
        assert_eq!(loot.kept()[0].path, "/tmp/59", "the newest is kept");
    }

    #[test]
    fn forgetting_one_and_all() {
        let mut loot = Loot {
            kept: vec![keep("/tmp/a"), keep("/tmp/b")],
        };
        loot.forget("/tmp/a");
        assert_eq!(loot.kept().len(), 1);
        loot.forget_all();
        assert!(loot.kept().is_empty());
    }

    #[test]
    fn addresses_go_with_the_history() {
        let mut loot = Loot {
            kept: vec![keep("/tmp/a")],
        };
        loot.forget_addresses();
        assert!(loot.kept()[0].address.is_none());
        assert_eq!(loot.kept()[0].path, "/tmp/a", "the file stays listed");
    }

    /// A password in the address goes nowhere, and only http(s) is an address
    /// another app can fetch.
    #[test]
    fn an_address_without_its_sign_in() {
        assert_eq!(
            Keep::address(Some("https://me:secret@example.com/f.pdf?a=1")).as_deref(),
            Some("https://example.com/f.pdf?a=1")
        );
        assert_eq!(
            Keep::address(Some("http://example.com/f.pdf")).as_deref(),
            Some("http://example.com/f.pdf")
        );
        assert_eq!(Keep::address(Some("blob:https://example.com/x")), None);
        assert_eq!(Keep::address(Some("data:text/plain,hello")), None);
        assert_eq!(Keep::address(Some("file:///tmp/f.pdf")), None);
        assert_eq!(Keep::address(None), None);
    }
}
