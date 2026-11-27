//! Port of ExtensionShims.swift: the Chrome extension APIs the runtime lacks,
//! filled in by a script every extension page, worker and content script
//! carries. The script itself is copied verbatim (assets/extension-shims/).

use std::path::{Path, PathBuf};

pub const FILE: &str = "search-shim.js";
/// What content scripts carry instead: the shim up to the point where a
/// content script's run of it returns, so the same code with nothing
/// after it. A frame parses whatever its content scripts carry, every
/// time it loads, once for each entry that names it; the whole shim is
/// 230 KB, almost all of it for the worker and the extension's pages,
/// and a content script never runs a line of that part (see content_shim).
pub const CONTENT_FILE: &str = "search-shim-content.js";
pub const CONTENT_END: &str = "/* Search: a content script's shim ends here */";
/// Search's passkey patch, put first in every script an extension runs in
/// a page's own world (see Passkeys.swift, and `first` in the script).
pub const PASSKEYS: &str = "search-passkeys.js";
/// The first line of a worker that already carries the shim.
pub const MARKER: &str = "/* Search: Chrome APIs WebKit lacks, filled in (ExtensionShims.swift) */";
pub const ENDER: &str = "/* Search: end of shim */";

/// A file inside `folder` by its name in the package, never one a link or a
/// `..` takes outside it.
pub fn inside(name: &str, folder: &Path) -> Option<PathBuf> {
    let trimmed = name.trim_matches('/');
    let mut path = folder.to_path_buf();
    for part in trimmed.split('/') {
        match part {
            "" | "." => {}
            ".." => {
                path.pop();
            }
            p => path.push(p),
        }
    }
    let base = folder.to_string_lossy().trim_end_matches('/').to_string();
    if !path.to_string_lossy().starts_with(&format!("{base}/")) {
        return None;
    }
    if std::fs::symlink_metadata(&path).is_ok_and(|m| m.file_type().is_symlink()) {
        return None;
    }
    let real_folder = std::fs::canonicalize(folder).ok()?;
    let real = std::fs::canonicalize(&path).unwrap_or_else(|_| path.clone());
    if !real
        .to_string_lossy()
        .starts_with(&format!("{}/", real_folder.to_string_lossy()))
    {
        return None;
    }
    Some(path)
}
