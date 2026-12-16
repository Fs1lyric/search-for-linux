//! From Extensions.swift: Chrome extensions, on WebKitGTK — the installed
//! list, installing (Chrome Web Store, a .crx file, a folder), loading each
//! into the engine, enabling, removing, reloading, pinning, the extension's
//! own pages (background, popup, options, offscreen), and every tab and
//! window wired to the engine.
//!
//! Upstream's engine is Apple's WKWebExtension. WebKitGTK has none, so the
//! engine's half lives in `platform::web_extension` (manifest, the
//! chrome-extension:// scheme, background pages, content scripts, messaging,
//! storage), and what is here is the browser's half of the contract — which
//! tabs exist and which one is in front, what a new tab or a popup means in
//! this window, who is asked for a permission and how — plus the Chrome Web
//! Store install (crx.rs) and the APIs the engine doesn't have, filled in
//! (extension_shims.rs, extension_native.rs, extension_socket.rs).

pub use crate::extensions_manager::*;
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

/// One installed extension, as the list in Settings shows it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Installed {
    /// The Chrome Web Store id, or for one loaded from a folder the id
    /// Chrome would give it ("local-…" in lists written before that).
    pub id: String,
    pub name: String,
    pub version: String,
    pub enabled: bool,
    pub from_store: bool,
    /// The permissions it was installed with, so an update that asks for more
    /// is asked about rather than slipped through.
    pub permissions: Vec<String>,
    /// Kept in the row beside the menu rather than only in it. Optional, so
    /// a list written before there was pinning still reads.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pinned: Option<bool>,
    /// For one loaded from a folder: where that folder is, so Reload can
    /// bring the author's latest edits in. Kept with its links resolved:
    /// the path its id was worked out from.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source: Option<String>,
    /// For one added from Settings › Extensions › From Safari apps (dropped
    /// on Linux with SafariApps): kept so a list written on a Mac reads.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub from_app: Option<String>,
    /// A store update waiting for an OK to more access (or a different
    /// description of it): its version. Shown in Settings › Extensions until
    /// it is taken in, so one held can't go unseen (idea 1147).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub held_update: Option<String>,
}

impl Installed {
    /// Whether Reload may copy from `source` under this id: a link put on
    /// the way since would bring in another folder, which has another id.
    /// "local-…" ids came from no path, and reload as they always did.
    pub fn source_keeps_id(&self) -> bool {
        match &self.source {
            Some(source) if !self.from_store && !self.id.starts_with("local-") => {
                crate::crx::unpacked_id(Path::new(source)) == self.id
            }
            _ => true,
        }
    }
}

pub fn folder() -> PathBuf {
    crate::store::folder().join("Extensions")
}

/// An extension's pages are served from chrome-extension://<id>/, the
/// address they have in Chrome — Search uses the same ids. Servers allow
/// their own extension in by that origin (Raindrop's refuses any other),
/// and sites look for an extension at it. WebKit's own
/// webkit-extension:// is what Search used before; addresses kept from
/// then are read as the new ones.
pub const SCHEME: &str = "chrome-extension";
pub const FORMER_SCHEME: &str = "webkit-extension";

pub fn current(url: &str) -> String {
    match url.strip_prefix(&format!("{FORMER_SCHEME}:")) {
        Some(rest) => format!("{SCHEME}:{rest}"),
        None => url.to_string(),
    }
}

fn list() -> PathBuf {
    folder().join("installed.json")
}

pub fn folder_for(id: &str) -> PathBuf {
    folder().join(id)
}

fn staging_folder(id: &str) -> PathBuf {
    folder().join(format!(".staging-{id}-{}", crate::ids::uuid()))
}

/// One loaded from a folder is copied in links and all, and both the
/// runtime, serving its files, and the shim, rewriting its pages, go where a
/// link points. So a link stays only if what it names is there and inside the
/// package; one leading anywhere else, or nowhere, is taken out. (A
/// package from the store with any link in it is refused whole: see
/// Crx.) Errs if one couldn't be taken out.
pub fn unlink_outside(root: &Path) -> std::io::Result<()> {
    let Ok(base) = std::fs::canonicalize(root) else {
        return Ok(());
    };
    let inside = format!("{}/", base.to_string_lossy());
    fn walk(dir: &Path, inside: &str) -> std::io::Result<()> {
        let Ok(entries) = std::fs::read_dir(dir) else {
            return Ok(());
        };
        for e in entries.flatten() {
            let path = e.path();
            let Ok(kind) = e.file_type() else { continue };
            if kind.is_symlink() {
                let kept = std::fs::canonicalize(&path)
                    .is_ok_and(|real| real.to_string_lossy().starts_with(inside));
                if !kept {
                    std::fs::remove_file(&path)?;
                }
            } else if kind.is_dir() {
                walk(&path, inside)?;
            }
        }
        Ok(())
    }
    walk(root, &inside)
}

/// The installed list, as saved.
/// installed.json: the list of installed extensions, read at launch and
/// written on every change. One that is there but doesn't read is set aside
/// as installed.unreadable-<stamp>.json (store::quarantine, as bookmarks do)
/// before anything is saved: read as empty and written over at the next
/// change, it took every extension with it, and nothing on the disk said
/// which they had been. If it can't be set aside, it isn't written over.
pub mod installed_list {
    use super::Installed;
    use std::path::Path;

    /// The extensions the file lists, and whether it may be written over.
    /// No file (the first launch): none, and it may.
    pub fn read(file: &Path) -> (Vec<Installed>, bool) {
        if !file.exists() {
            return (Vec::new(), true);
        }
        if let Some(items) = std::fs::read(file)
            .ok()
            .and_then(|d| serde_json::from_slice::<Vec<Installed>>(&d).ok())
        {
            return (items, true);
        }
        eprintln!("Extensions: installed.json didn't read; set aside");
        crate::store::quarantine(file);
        (Vec::new(), !file.exists())
    }

    pub fn write(items: &[Installed], file: &Path, writable: bool) {
        if !writable {
            eprintln!(
                "Extensions: installed.json didn't read and couldn't be set aside; not written over"
            );
            return;
        }
        if let Some(parent) = file.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        let Ok(data) = serde_json::to_vec(items) else {
            return;
        };
        let staged = file.with_extension("json.saving");
        if std::fs::write(&staged, data).is_ok() {
            let _ = std::fs::rename(&staged, file);
        }
    }
}

thread_local! {
    /// False when installed.json was there but didn't read and couldn't be
    /// set aside: nothing is written over it then (see installed_list).
    static LIST_WRITABLE: std::cell::Cell<bool> = const { std::cell::Cell::new(true) };
}

pub fn read_installed() -> Vec<Installed> {
    let (items, writable) = installed_list::read(&list());
    LIST_WRITABLE.with(|w| w.set(writable));
    items
}

pub fn write_installed(installed: &[Installed]) {
    installed_list::write(installed, &list(), LIST_WRITABLE.with(|w| w.get()));
}

#[cfg(test)]
mod tests {
    use super::*;

    /// InstalledListGuardTests.swift: installed.json that doesn't read is
    /// set aside, never written over.
    mod installed_list_guard {
        use super::super::installed_list;
        use super::super::Installed;
        use std::path::PathBuf;

        fn folder() -> PathBuf {
            let dir = std::env::temp_dir().join(format!("installed-guard-{}", crate::ids::uuid()));
            std::fs::create_dir_all(&dir).unwrap();
            dir
        }

        fn one() -> Installed {
            serde_json::from_value(serde_json::json!({
                "id": "abcdefghijklmnopabcdefghijklmnop", "name": "One", "version": "1.0",
                "enabled": true, "fromStore": true, "permissions": ["storage"]
            }))
            .unwrap()
        }

        fn decoded(file: &std::path::Path) -> Vec<Installed> {
            serde_json::from_slice(&std::fs::read(file).unwrap()).unwrap()
        }

        #[test]
        fn unreadable_list_is_set_aside_and_survives_the_next_save() {
            let dir = folder();
            let file = dir.join("installed.json");
            let bad = br#"[{"id":"abcdefghijklmnopabcdefghijklmnop","name":"One","#;
            std::fs::write(&file, bad).unwrap();
            let (items, writable) = installed_list::read(&file);
            assert!(items.is_empty());
            installed_list::write(&[one()], &file, writable);
            let aside = std::fs::read_dir(&dir)
                .unwrap()
                .filter_map(|e| e.ok())
                .map(|e| e.file_name().to_string_lossy().into_owned())
                .find(|n| n.starts_with("installed.unreadable-") && n.ends_with(".json"))
                .expect("set aside");
            assert_eq!(std::fs::read(dir.join(aside)).unwrap(), bad);
            assert_eq!(decoded(&file), vec![one()]);
            let _ = std::fs::remove_dir_all(&dir);
        }

        #[test]
        fn list_that_cant_be_set_aside_is_not_written_over() {
            use std::os::unix::fs::PermissionsExt;
            let dir = folder();
            let file = dir.join("installed.json");
            std::fs::write(&file, b"not json").unwrap();
            // A folder that takes no rename: the file can't be moved aside.
            std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o555)).unwrap();
            let (items, writable) = installed_list::read(&file);
            let root = std::fs::write(dir.join("probe"), b"").is_ok();
            assert!(items.is_empty());
            if !root {
                assert!(!writable);
            }
            installed_list::write(&[], &file, writable);
            if !root {
                assert_eq!(std::fs::read(&file).unwrap(), b"not json");
            }
            std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o755)).unwrap();
            let _ = std::fs::remove_dir_all(&dir);
        }

        #[test]
        fn first_launch_with_no_file_starts_empty_and_writes() {
            let dir = folder();
            let file = dir.join("Extensions/installed.json");
            let (items, writable) = installed_list::read(&file);
            assert!(items.is_empty());
            assert!(writable);
            installed_list::write(&[one()], &file, writable);
            assert_eq!(decoded(&file), vec![one()]);
            let names: Vec<_> = std::fs::read_dir(file.parent().unwrap())
                .unwrap()
                .map(|e| e.unwrap().file_name())
                .collect();
            assert_eq!(names, vec![std::ffi::OsString::from("installed.json")]);
            let _ = std::fs::remove_dir_all(&dir);
        }

        #[test]
        fn readable_list_reads_as_is() {
            let dir = folder();
            let file = dir.join("installed.json");
            std::fs::write(&file, serde_json::to_vec(&[one()]).unwrap()).unwrap();
            let (items, writable) = installed_list::read(&file);
            assert_eq!(items, vec![one()]);
            assert!(writable);
            let _ = std::fs::remove_dir_all(&dir);
        }
    }

    #[test]
    fn former_addresses_are_read_as_new_ones() {
        assert_eq!(
            current("webkit-extension://abc/p.html"),
            "chrome-extension://abc/p.html"
        );
        assert_eq!(current("https://a.com/"), "https://a.com/");
    }

    #[test]
    fn installed_lists_read_as_upstream_wrote_them() {
        let text = r#"[{"id":"abc","name":"A","version":"1","enabled":true,"fromStore":true,"permissions":["tabs"],"pinned":true}]"#;
        let list: Vec<Installed> = serde_json::from_str(text).unwrap();
        assert_eq!(list[0].pinned, Some(true));
        assert!(list[0].from_store);
        assert!(
            serde_json::to_string(&list)
                .unwrap()
                .contains("\"fromStore\":true")
        );
    }

    #[test]
    fn links_out_of_a_package_are_taken_out() {
        let root = std::env::temp_dir().join(format!("sfl-unlink-{}", crate::ids::uuid()));
        std::fs::create_dir_all(root.join("pkg/sub")).unwrap();
        std::fs::write(root.join("pkg/a.js"), "").unwrap();
        std::fs::write(root.join("secret"), "").unwrap();
        std::os::unix::fs::symlink(root.join("pkg/a.js"), root.join("pkg/sub/in.js")).unwrap();
        std::os::unix::fs::symlink(root.join("secret"), root.join("pkg/out")).unwrap();
        std::os::unix::fs::symlink(root.join("nowhere"), root.join("pkg/dangling")).unwrap();
        unlink_outside(&root.join("pkg")).unwrap();
        assert!(root.join("pkg/sub/in.js").exists());
        assert!(std::fs::symlink_metadata(root.join("pkg/out")).is_err());
        assert!(std::fs::symlink_metadata(root.join("pkg/dangling")).is_err());
        let _ = std::fs::remove_dir_all(&root);
    }
}
