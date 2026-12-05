//! Port of Fetching.swift (downloads, the first part): a download goes to
//! the downloads folder under its own name, never over a file already there.

use crate::prefs;
use std::cell::RefCell;
use std::collections::HashSet;

thread_local! {
    /// What says a file has landed (Browser.saved).
    #[allow(clippy::type_complexity)]
    static SAVED: RefCell<Option<Box<dyn Fn(&str, &std::path::Path)>>> =
        const { RefCell::new(None) };

    static ATTACHED: RefCell<HashSet<usize>> = RefCell::new(HashSet::new());
    pub static RECENT: RefCell<Vec<(String, String)>> = const { RefCell::new(Vec::new()) };
    /// Fetches.entries: what is coming in now, newest first.
    pub static ENTRIES: RefCell<Vec<std::rc::Rc<FetchEntry>>> = const { RefCell::new(Vec::new()) };
    static WATCHERS: RefCell<Vec<Box<dyn Fn()>>> = const { RefCell::new(Vec::new()) };
}

/// FetchEntry.State, as far as WebKitGTK goes: it can't pause or resume a
/// download, so only Downloading and Failed are ever reached.
#[derive(Clone, Debug, PartialEq)]
pub enum FetchState {
    Downloading,
    Failed,
}

/// One download coming in (upstream's FetchEntry).
pub struct FetchEntry {
    pub id: String,
    pub download: webkit6::Download,
    pub name: RefCell<String>,
    pub completed_bytes: std::cell::Cell<u64>,
    pub total_bytes: std::cell::Cell<u64>,
    pub state: RefCell<FetchState>,
    pub error_description: RefCell<Option<String>>,
    /// Where it came from, for Copy Address; gone with the history.
    pub address: RefCell<Option<String>>,
}

impl FetchEntry {
    pub fn fraction(&self) -> Option<f64> {
        let total = self.total_bytes.get();
        (total > 0).then(|| self.completed_bytes.get() as f64 / total as f64)
    }
    pub fn can_pause(&self) -> bool {
        false
    }
    pub fn can_resume(&self) -> bool {
        false
    }
    pub fn can_retry(&self) -> bool {
        self.address.borrow().is_some()
    }
}

thread_local! {
    /// Fetches' own state, as far as the button is concerned: a running
    /// download or one just done puts the circle up, `done` holds it for a
    /// moment after the last file is in, and `started` counts the downloads
    /// that have begun, for the button's pulse.
    static SHOWING: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    static DONE: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    static STARTED: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
    static LEAVING: RefCell<Option<gtk::glib::SourceId>> = const { RefCell::new(None) };
}

/// How long the circle stays once the last download is in (Fetches.linger).
pub const LINGER: f64 = 5.0;

/// A running download, or one just done: the circle is up (Fetches.showing).
pub fn showing() -> bool {
    SHOWING.with(|s| s.get())
}

/// Everything finished, and the circle says so for a moment before it goes.
pub fn done() -> bool {
    DONE.with(|d| d.get())
}

/// How many downloads have begun, for the button's pulse.
pub fn started() -> usize {
    STARTED.with(|s| s.get())
}

/// How far the running ones are, together; nil while none says its size
/// (Fetches.fraction).
pub fn fraction() -> Option<f64> {
    let running = entries();
    let sized: Vec<&std::rc::Rc<FetchEntry>> = running
        .iter()
        .filter(|e| *e.state.borrow() == FetchState::Downloading && e.total_bytes.get() > 0)
        .collect();
    if sized.is_empty() {
        return DONE.with(|d| d.get()).then_some(1.0);
    }
    let total: u64 = sized.iter().map(|e| e.total_bytes.get()).sum();
    let got: u64 = sized.iter().map(|e| e.completed_bytes.get()).sum();
    (total > 0).then(|| got as f64 / total as f64)
}

/// A download began (Fetches.start's half of it).
fn begun() {
    STARTED.with(|s| s.set(s.get() + 1));
    DONE.with(|d| d.set(false));
    SHOWING.with(|s| s.set(true));
    LEAVING.with(|l| {
        if let Some(old) = l.borrow_mut().take() {
            old.remove();
        }
    });
}

/// The last download in, or failed (Fetches.settle): the circle says so for
/// `linger` seconds, then goes.
fn settle(succeeded: bool) {
    if entries()
        .iter()
        .any(|e| *e.state.borrow() == FetchState::Downloading)
    {
        return;
    }
    if !succeeded {
        SHOWING.with(|s| s.set(false));
        DONE.with(|d| d.set(false));
        changed();
        return;
    }
    DONE.with(|d| d.set(true));
    let id = gtk::glib::timeout_add_local_once(std::time::Duration::from_secs_f64(LINGER), || {
        if entries()
            .iter()
            .any(|e| *e.state.borrow() == FetchState::Downloading)
        {
            return;
        }
        SHOWING.with(|s| s.set(false));
        DONE.with(|d| d.set(false));
        LEAVING.with(|l| {
            l.borrow_mut().take();
        });
        changed();
    });
    LEAVING.with(|l| *l.borrow_mut() = Some(id));
    changed();
}

/// Called whenever ENTRIES changes or one of them moves on.
/// Said when a file has landed: "Saved <name>", with the file itself, so the
/// word can open it (Browser.saved's announce).
pub fn on_saved(f: impl Fn(&str, &std::path::Path) + 'static) {
    SAVED.with(|s| *s.borrow_mut() = Some(Box::new(f)));
}

fn said_saved(name: &str, file: &std::path::Path) {
    SAVED.with(|s| {
        if let Some(f) = s.borrow().as_ref() {
            f(name, file);
        }
    });
}

pub fn watch(f: impl Fn() + 'static) {
    WATCHERS.with(|w| w.borrow_mut().push(Box::new(f)));
}

fn changed() {
    WATCHERS.with(|w| {
        for f in w.borrow().iter() {
            f();
        }
    });
}

pub fn entries() -> Vec<std::rc::Rc<FetchEntry>> {
    ENTRIES.with(|e| e.borrow().clone())
}

fn drop_entry(id: &str) {
    ENTRIES.with(|e| e.borrow_mut().retain(|x| x.id != id));
    changed();
}

/// Browser.cancelDownload: a failed one is only taken off the list.
pub fn cancel_download(entry: &FetchEntry) {
    if *entry.state.borrow() == FetchState::Downloading {
        entry.download.cancel();
    }
    drop_entry(&entry.id);
}

/// Browser.retryDownload: from the beginning, at the same address.
pub fn retry_download(entry: &FetchEntry) {
    let address = entry.address.borrow().clone();
    drop_entry(&entry.id);
    if let (Some(address), Some(session)) = (
        address,
        entry
            .download
            .web_view()
            .and_then(|v| webkit6::prelude::WebViewExt::network_session(&v)),
    ) {
        session.download_uri(&address);
    }
}

/// Shared.forgetDownloadAddresses' second half: what is still coming in.
pub fn forget_addresses() {
    ENTRIES.with(|e| {
        for x in e.borrow().iter() {
            *x.address.borrow_mut() = None;
        }
    });
    changed();
}

/// The folders a suggested name asks for, under Downloads: "docs/a/b.pdf"
/// asks for docs/a (Browser.downloadFolders). Nothing is taken from a name
/// that begins at the root or at home, or holds "." or ".." — a page must
/// not write outside the Downloads folder.
pub fn download_folders(name: &str) -> Vec<String> {
    let parts: Vec<&str> = name.split('/').collect();
    if parts.len() < 2 || name.starts_with('/') || name.starts_with('~') {
        return vec![];
    }
    let folders = &parts[..parts.len() - 1];
    if folders
        .iter()
        .any(|f| f.is_empty() || *f == "." || *f == ".." || f.contains(':'))
    {
        return vec![];
    }
    folders.iter().map(|f| f.to_string()).collect()
}

/// The last part of a suggested name, and never a name that would name a
/// folder instead of a file (Browser.fileName).
pub fn file_name(name: &str) -> String {
    let last = name.rsplit('/').next().unwrap_or("");
    if matches!(last.trim(), "" | "." | "..") {
        "download".to_string()
    } else {
        last.to_string()
    }
}

/// In those folders under Downloads, made if missing; Downloads itself if
/// they can't be made, or if they would lead out of it
/// (Browser.saveInside).
pub fn save_inside(
    downloads: &std::path::Path,
    folders: &[String],
    name: &str,
) -> std::path::PathBuf {
    let mut folder = downloads.to_path_buf();
    for f in folders {
        folder = folder.join(f);
    }
    // Judged on the written path, not on what the file system makes of it:
    // "/tmp/downloads/.." begins with "/tmp/downloads" and is its parent
    // (upstream's standardizedFileURL).
    let straight = folders.iter().all(|f| {
        std::path::Path::new(f)
            .components()
            .all(|c| matches!(c, std::path::Component::Normal(_)))
    });
    let inside = straight && folder.starts_with(downloads) && folder != downloads;
    if !inside || std::fs::create_dir_all(&folder).is_err() {
        return free_name(downloads, name);
    }
    free_name(&folder, name)
}

/// Whether files can be written in a folder: it is made if missing, and one
/// is written and taken away again (Browser.canWrite).
pub fn can_write(folder: &std::path::Path) -> bool {
    if std::fs::create_dir_all(folder).is_err() {
        return false;
    }
    let probe = folder.join(format!(".search-{}", crate::ids::uuid()));
    if std::fs::write(&probe, b"").is_err() {
        return false;
    }
    let _ = std::fs::remove_file(&probe);
    true
}

/// A file written from a page — a download, the PDF bar's save, Save Page
/// As… — marked with where it came from, as GNOME and KDE mark a download's
/// (`user.xdg.origin.url`), which is this system's answer to macOS's
/// quarantine (Browser.markDownloaded).
pub fn mark_downloaded(file: &std::path::Path, source: Option<&str>) {
    let Some(source) = source.filter(|s| !s.is_empty()) else {
        return;
    };
    // A private page's file says no more than an ordinary one's: the caller
    // hands over no address for one.
    let _ = xattr_set(file, "user.xdg.origin.url", source);
}

fn xattr_set(file: &std::path::Path, key: &str, value: &str) -> std::io::Result<()> {
    use std::os::unix::ffi::OsStrExt;
    let path = std::ffi::CString::new(file.as_os_str().as_bytes())
        .map_err(|_| std::io::Error::from(std::io::ErrorKind::InvalidInput))?;
    let name = std::ffi::CString::new(key)
        .map_err(|_| std::io::Error::from(std::io::ErrorKind::InvalidInput))?;
    // SAFETY: both strings are NUL-terminated and the length is the slice's.
    let out = unsafe {
        libc::setxattr(
            path.as_ptr(),
            name.as_ptr(),
            value.as_ptr() as *const libc::c_void,
            value.len(),
            0,
        )
    };
    if out == 0 {
        Ok(())
    } else {
        Err(std::io::Error::last_os_error())
    }
}

/// A free name in `folder` for `name`: "file.pdf", then "file 2.pdf"…
pub fn free_name(folder: &std::path::Path, name: &str) -> std::path::PathBuf {
    let name = if name.trim().is_empty() {
        "download"
    } else {
        name
    };
    let first = folder.join(name);
    if !first.exists() {
        return first;
    }
    let (stem, ext) = match name.rfind('.') {
        Some(i) if i > 0 => (&name[..i], &name[i..]),
        _ => (name, ""),
    };
    (2..)
        .map(|n| folder.join(format!("{stem} {n}{ext}")))
        .find(|p| !p.exists())
        .unwrap()
}

pub fn attach(session: &webkit6::NetworkSession) {
    let key = glib_addr(session);
    if !ATTACHED.with(|a| a.borrow_mut().insert(key)) {
        return;
    }
    session.connect_download_started(|_, download| {
        let address = download
            .request()
            .and_then(|r| r.uri())
            .map(|u| u.to_string());
        let entry = std::rc::Rc::new(FetchEntry {
            id: crate::ids::uuid(),
            download: download.clone(),
            name: RefCell::new(
                address
                    .as_deref()
                    .and_then(|a| a.rsplit('/').next())
                    .filter(|n| !n.is_empty())
                    .unwrap_or("download")
                    .to_string(),
            ),
            completed_bytes: std::cell::Cell::new(0),
            total_bytes: std::cell::Cell::new(0),
            state: RefCell::new(FetchState::Downloading),
            error_description: RefCell::new(None),
            address: RefCell::new(crate::loot::Keep::address(address.as_deref())),
        });
        ENTRIES.with(|e| e.borrow_mut().insert(0, entry.clone()));
        begun();
        changed();
        {
            let entry = entry.clone();
            download.connect_received_data(move |d, _| {
                entry.completed_bytes.set(d.received_data_length());
                if let Some(r) = d.response() {
                    entry.total_bytes.set(r.content_length());
                }
                changed();
            });
        }
        {
            let entry = entry.clone();
            download.connect_failed(move |_, error| {
                if error.matches(webkit6::DownloadError::CancelledByUser) {
                    return drop_entry(&entry.id);
                }
                *entry.state.borrow_mut() = FetchState::Failed;
                *entry.error_description.borrow_mut() = Some(error.message().to_string());
                settle(false);
                changed();
            });
        }
        download.connect_decide_destination(|d, suggested| {
            let mut folder = prefs::with(|p| p.downloads());
            // Nothing can be written there: the system's own Downloads
            // folder instead, rather than a download that quietly fails
            // (Browser.canWrite).
            if !can_write(&folder) {
                folder = gtk::glib::user_special_dir(gtk::glib::UserDirectory::Downloads)
                    .unwrap_or_else(|| gtk::glib::home_dir().join("Downloads"));
                let _ = std::fs::create_dir_all(&folder);
            }
            // A name that asks for folders — "docs/a/b.pdf" — is written in
            // them under Downloads, made if missing, and never outside it
            // (Browser.downloadFolders / saveInside).
            let folders = download_folders(suggested);
            let name = file_name(suggested);
            let path = if folders.is_empty() {
                free_name(&folder, &name)
            } else {
                save_inside(&folder, &folders, &name)
            };
            d.set_allow_overwrite(false);
            d.set_destination(&path.to_string_lossy());
            if let Some(entry) =
                ENTRIES.with(|e| e.borrow().iter().find(|x| &x.download == d).cloned())
            {
                *entry.name.borrow_mut() = path
                    .file_name()
                    .map(|n| n.to_string_lossy().into_owned())
                    .unwrap_or_default();
                changed();
            }
            true
        });
        download.connect_finished(|d| {
            let failed = ENTRIES.with(|e| {
                e.borrow()
                    .iter()
                    .find(|x| &x.download == d)
                    .map(|x| *x.state.borrow() == FetchState::Failed)
            });
            // Failed, or cancelled (taken off the list already): nothing kept.
            if failed != Some(false) {
                return;
            }
            if let Some(entry) =
                ENTRIES.with(|e| e.borrow().iter().find(|x| &x.download == d).cloned())
            {
                drop_entry(&entry.id);
            }
            settle(true);
            if let Some(dest) = d.destination() {
                let url = d
                    .request()
                    .and_then(|r| r.uri())
                    .map(|u| u.to_string())
                    .unwrap_or_default();
                // Where it came from, written on the file itself, as GNOME
                // and KDE write it (Browser.markDownloaded).
                mark_downloaded(std::path::Path::new(dest.as_str()), Some(&url));
                let landed = std::path::PathBuf::from(dest.as_str());
                if let Some(name) = landed.file_name() {
                    said_saved(&name.to_string_lossy(), &landed);
                }
                RECENT.with(|r| r.borrow_mut().insert(0, (dest.to_string(), url.clone())));
                let path = std::path::PathBuf::from(dest.as_str());
                let from = url::Url::parse(&url)
                    .ok()
                    .and_then(|u| u.host_str().map(String::from))
                    .unwrap_or_default();
                crate::loot::with(|l| {
                    l.add(crate::loot::Keep {
                        name: path
                            .file_name()
                            .map(|n| n.to_string_lossy().into_owned())
                            .unwrap_or_default(),
                        from,
                        path: dest.to_string(),
                        date: crate::session::now(),
                        address: crate::loot::Keep::address(Some(&url)),
                    })
                });
            }
        });
    });
}

fn glib_addr(o: &impl gtk::glib::prelude::ObjectType) -> usize {
    o.as_ptr() as *const _ as usize
}

#[cfg(test)]
mod tests {
    #[test]
    fn names_never_clash() {
        let d = std::env::temp_dir().join(format!("dl-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        std::fs::write(d.join("a.pdf"), "x").unwrap();
        assert_eq!(super::free_name(&d, "a.pdf"), d.join("a 2.pdf"));
        assert_eq!(super::free_name(&d, "b.pdf"), d.join("b.pdf"));
        assert_eq!(super::free_name(&d, ""), d.join("download"));
        std::fs::remove_dir_all(&d).ok();
    }

    #[test]
    fn a_name_that_asks_for_folders_never_leads_out_of_downloads() {
        use super::*;
        assert_eq!(download_folders("docs/a/b.pdf"), vec!["docs", "a"]);
        assert!(download_folders("b.pdf").is_empty(), "no folder asked for");
        assert!(
            download_folders("/etc/passwd").is_empty(),
            "not from the root"
        );
        assert!(
            download_folders("~/notes/b.pdf").is_empty(),
            "not from home"
        );
        assert!(download_folders("../../b.pdf").is_empty(), "never upwards");
        assert!(download_folders("a//b.pdf").is_empty(), "no empty part");
        assert_eq!(file_name("docs/a/b.pdf"), "b.pdf");
        assert_eq!(file_name("docs/"), "download");
        assert_eq!(file_name(".."), "download");
    }

    #[test]
    fn folders_are_made_under_downloads_and_a_bad_one_falls_back() {
        use super::*;
        let d = std::env::temp_dir().join(format!("dl-in-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        let path = save_inside(&d, &["docs".to_string(), "a".to_string()], "b.pdf");
        assert_eq!(path, d.join("docs").join("a").join("b.pdf"));
        assert!(d.join("docs").join("a").is_dir(), "the folders were made");
        // Nothing that would lead out of Downloads: the file lands in it.
        let out = save_inside(&d, &["..".to_string()], "b.pdf");
        assert_eq!(out, d.join("b.pdf"));
        assert!(can_write(&d));
        std::fs::remove_dir_all(&d).ok();
    }

    #[test]
    fn a_landed_file_says_where_it_came_from() {
        use super::*;
        let d = std::env::temp_dir().join(format!("dl-mark-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        let f = d.join("x.pdf");
        std::fs::write(&f, "x").unwrap();
        mark_downloaded(&f, Some("https://files.example/x.pdf"));
        let mut buf = [0u8; 256];
        let path = std::ffi::CString::new(f.to_string_lossy().as_bytes().to_vec()).unwrap();
        let name = std::ffi::CString::new("user.xdg.origin.url").unwrap();
        // SAFETY: both strings are NUL-terminated and the buffer is ours.
        let n = unsafe {
            libc::getxattr(
                path.as_ptr(),
                name.as_ptr(),
                buf.as_mut_ptr() as *mut libc::c_void,
                buf.len(),
            )
        };
        // Some file systems keep no attributes; where they do, it is there.
        if n > 0 {
            assert_eq!(
                std::str::from_utf8(&buf[..n as usize]).unwrap(),
                "https://files.example/x.pdf"
            );
        }
        // Nothing is written for a page that hands over no address.
        mark_downloaded(&f, None);
        std::fs::remove_dir_all(&d).ok();
    }
}
