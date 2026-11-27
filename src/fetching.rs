//! Port of Fetching.swift (downloads, the first part): a download goes to
//! the downloads folder under its own name, never over a file already there.

use crate::prefs;
use std::cell::RefCell;
use std::collections::HashSet;

thread_local! {
    static ATTACHED: RefCell<HashSet<usize>> = RefCell::new(HashSet::new());
    pub static RECENT: RefCell<Vec<(String, String)>> = const { RefCell::new(Vec::new()) };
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
        download.connect_decide_destination(|d, suggested| {
            let folder = prefs::with(|p| p.downloads());
            let _ = std::fs::create_dir_all(&folder);
            let path = free_name(&folder, suggested);
            d.set_allow_overwrite(false);
            d.set_destination(&path.to_string_lossy());
            true
        });
        download.connect_finished(|d| {
            if let Some(dest) = d.destination() {
                let url = d
                    .request()
                    .and_then(|r| r.uri())
                    .map(|u| u.to_string())
                    .unwrap_or_default();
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
}
