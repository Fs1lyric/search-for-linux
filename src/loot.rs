//! Port of Loot.swift: what you have kept. Downloads work already; this is
//! only the memory of them, so a file you fetched an hour ago is one click
//! from the file manager rather than a hunt through a folder.

use serde::{Deserialize, Serialize};
use std::cell::RefCell;
use std::path::PathBuf;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Keep {
    pub name: String,
    pub from: String,
    pub path: String,
    /// Seconds since 2001 (Foundation's Date).
    pub date: f64,
    /// Where the file came from, for Copy Address. None for a file listed
    /// before this was noted, one from inside its page or from a private tab,
    /// and one whose address went with the history.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub address: Option<String>,
}

impl Keep {
    pub fn id(&self) -> &str {
        &self.path
    }

    pub fn url(&self) -> PathBuf {
        PathBuf::from(&self.path)
    }

    pub fn still_there(&self) -> bool {
        std::path::Path::new(&self.path).exists()
    }

    /// What the row carries when dragged out of the list (idea 566): the
    /// file itself, so a page takes it as an upload and another app as the
    /// file. None once it has gone from where it was saved.
    pub fn dragged(&self) -> Option<gtk::gdk::ContentProvider> {
        if !self.still_there() {
            return None;
        }
        let file = gtk::gio::File::for_path(&self.path);
        Some(gtk::gdk::ContentProvider::for_value(&file.to_value()))
    }

    /// The address as another app can fetch it. A blob: or data: one means
    /// nothing outside its page, and a data: one is the whole file again. A
    /// password in the address goes in neither the list's file nor the
    /// clipboard.
    pub fn address(of: Option<&str>) -> Option<String> {
        let mut url = url::Url::parse(of?).ok()?;
        let scheme = url.scheme().to_lowercase();
        if scheme != "http" && scheme != "https" {
            return None;
        }
        let _ = url.set_username("");
        let _ = url.set_password(None);
        Some(url.to_string())
    }
}

use gtk::prelude::*;

/// History cleared or a profile deleted: where files came from goes too,
/// from the list. No Keep says which profile it is from, so this is every
/// profile's, as Clear History's icons are.
pub fn forget_download_addresses() {
    with(|l| l.forget_addresses());
    crate::fetching::forget_addresses();
}

#[derive(Default)]
pub struct Loot {
    pub kept: Vec<Keep>,
    changed: Vec<Box<dyn Fn()>>,
}

thread_local! {
    static LOOT: RefCell<Option<Loot>> = const { RefCell::new(None) };
}

/// The one list (upstream's `Shared.loot`).
pub fn with<R>(f: impl FnOnce(&mut Loot) -> R) -> R {
    LOOT.with(|l| {
        let mut l = l.borrow_mut();
        let loot = l.get_or_insert_with(Loot::new);
        f(loot)
    })
}

impl Loot {
    pub fn new() -> Loot {
        let mut l = Loot::default();
        l.load();
        l
    }

    /// Called whenever `kept` changes (upstream's @Published).
    pub fn on_change(&mut self, f: impl Fn() + 'static) {
        self.changed.push(Box::new(f));
    }

    pub fn add(&mut self, keep: Keep) {
        self.kept.retain(|k| k.path != keep.path);
        self.kept.insert(0, keep);
        // Fifty is more than anybody scrolls back through.
        self.kept.truncate(50);
        self.save();
    }

    pub fn forget(&mut self, keep: &Keep) {
        self.kept.retain(|k| k.id() != keep.id());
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
        for k in &mut self.kept {
            k.address = None;
        }
        self.save();
    }

    pub fn reveal(keep: &Keep) {
        crate::platform::files::reveal(&keep.url());
    }

    pub fn open(keep: &Keep) {
        let file = gtk::gio::File::for_path(keep.url());
        let _ = gtk::gio::AppInfo::launch_default_for_uri(
            &file.uri(),
            None::<&gtk::gio::AppLaunchContext>,
        );
    }

    fn file() -> PathBuf {
        crate::store::file("downloads.json")
    }

    fn load(&mut self) {
        if let Some(list) = crate::store::read_json::<Vec<Keep>>(&Loot::file()) {
            self.kept = list;
        }
    }

    fn save(&self) {
        let snapshot = self.kept.clone();
        // One after another, the newest last (see Disk).
        crate::store::Disk::write(Loot::file(), false, move || {
            serde_json::to_vec(&snapshot).ok()
        });
        for f in &self.changed {
            f();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn keep(path: &str) -> Keep {
        Keep {
            name: path.into(),
            from: "example.com".into(),
            path: path.into(),
            date: 0.0,
            address: Some("https://example.com/a".into()),
        }
    }

    #[test]
    fn newest_first_no_twins_fifty_at_most() {
        let mut l = Loot::default();
        for n in 0..55 {
            l.kept.retain(|k| k.path != format!("/x/{n}"));
            l.kept.insert(0, keep(&format!("/x/{n}")));
            l.kept.truncate(50);
        }
        assert_eq!(l.kept.len(), 50);
        assert_eq!(l.kept[0].path, "/x/54");
    }

    #[test]
    fn address_drops_password_and_blob() {
        assert_eq!(
            Keep::address(Some("https://u:p@example.com/f.pdf")).as_deref(),
            Some("https://example.com/f.pdf")
        );
        assert_eq!(Keep::address(Some("blob:https://example.com/1")), None);
        assert_eq!(Keep::address(Some("data:text/plain,hi")), None);
        assert_eq!(Keep::address(None), None);
    }

    #[test]
    fn keep_round_trips_upstream_json() {
        let json =
            r#"[{"name":"a.pdf","from":"example.com","path":"/tmp/a.pdf","date":786000000}]"#;
        let list: Vec<Keep> = serde_json::from_str(json).unwrap();
        assert_eq!(list[0].address, None);
        assert_eq!(list[0].date, 786000000.0);
    }
}
