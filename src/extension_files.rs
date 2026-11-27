//! Port of ExtensionFiles.swift: replaces an extension folder without removing
//! the installed copy first. `renamex_np` (RENAME_EXCL / RENAME_SWAP) is Linux's
//! `renameat2` (RENAME_NOREPLACE / RENAME_EXCHANGE).

use std::ffi::CString;
use std::io;
use std::os::unix::ffi::OsStrExt;
use std::path::Path;

/// On success, an existing target is atomically swapped onto `staged`;
/// callers own cleaning up that old folder after releasing its consumers.
pub fn replace(staged: &Path, target: &Path) -> io::Result<()> {
    if let Some(error) = rename_error(staged, target, libc::RENAME_NOREPLACE) {
        if error != libc::EEXIST {
            return Err(replacement_error(error, staged, target));
        }
        if let Some(error) = rename_error(staged, target, libc::RENAME_EXCHANGE) {
            return Err(replacement_error(error, staged, target));
        }
    }
    Ok(())
}

/// A None result means the rename worked. On failure, errno is read before
/// doing anything else so the error describes the syscall that failed.
fn rename_error(staged: &Path, target: &Path, flags: libc::c_uint) -> Option<i32> {
    let (Ok(source), Ok(destination)) = (
        CString::new(staged.as_os_str().as_bytes()),
        CString::new(target.as_os_str().as_bytes()),
    ) else {
        return Some(libc::EINVAL);
    };
    // SAFETY: both paths are valid NUL-terminated strings for the call.
    let done = unsafe {
        libc::renameat2(
            libc::AT_FDCWD,
            source.as_ptr(),
            libc::AT_FDCWD,
            destination.as_ptr(),
            flags,
        )
    };
    if done == 0 {
        return None;
    }
    Some(
        io::Error::last_os_error()
            .raw_os_error()
            .unwrap_or(libc::EIO),
    )
}

fn replacement_error(code: i32, staged: &Path, target: &Path) -> io::Error {
    let posix = io::Error::from_raw_os_error(code);
    io::Error::new(
        posix.kind(),
        format!(
            "Couldn't replace extension at {}: {} (staged at {})",
            target.display(),
            posix,
            staged.display()
        ),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_new_folder_is_moved_and_an_old_one_swapped() {
        let root = std::env::temp_dir().join(format!("sfl-extfiles-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(root.join("staged")).unwrap();
        std::fs::write(root.join("staged/a"), "new").unwrap();
        replace(&root.join("staged"), &root.join("target")).unwrap();
        assert_eq!(
            std::fs::read_to_string(root.join("target/a")).unwrap(),
            "new"
        );
        std::fs::create_dir_all(root.join("staged2")).unwrap();
        std::fs::write(root.join("staged2/a"), "newer").unwrap();
        replace(&root.join("staged2"), &root.join("target")).unwrap();
        assert_eq!(
            std::fs::read_to_string(root.join("target/a")).unwrap(),
            "newer"
        );
        // The old copy is left at the staged path for the caller to clean up.
        assert_eq!(
            std::fs::read_to_string(root.join("staged2/a")).unwrap(),
            "new"
        );
        let _ = std::fs::remove_dir_all(&root);
    }
}
