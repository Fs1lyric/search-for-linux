//! Port of ExtensionNative.swift — Chrome native messaging hosts.
#[cfg(test)]
mod tests;

use gio::glib;
use serde_json::{Value, json};
use std::path::PathBuf;

fn origin(id: &str) -> String {
    format!("chrome-extension://{id}/")
}

// ExtensionNative.swift 63–108. Linux Chromium profiles and /etc replace
// macOS Application Support. Keep the probe first and Vivaldi/Opera last.
fn folders() -> Vec<PathBuf> {
    let mut dirs = Vec::new();
    if crate::store::testing() {
        dirs.push(crate::store::folder().join("NativeMessagingHosts"));
    }
    let profile = |browser: &str| {
        glib::user_config_dir()
            .join(browser)
            .join("NativeMessagingHosts")
    };
    dirs.extend(
        [
            "google-chrome",
            "chromium",
            "microsoft-edge",
            "BraveSoftware/Brave-Browser",
            "google-chrome-for-testing",
        ]
        .map(profile),
    );
    dirs.extend(
        [
            "/etc/opt/chrome/native-messaging-hosts",
            "/etc/chromium/native-messaging-hosts",
            "/etc/opt/edge/native-messaging-hosts",
            "/etc/opt/chrome_for_testing/native-messaging-hosts",
        ]
        .map(PathBuf::from),
    );
    dirs.extend(["vivaldi", "opera"].map(profile));
    dirs
}

fn host_in(name: &str, id: &str, dirs: &[PathBuf]) -> Result<PathBuf, String> {
    if !name.split('.').all(|part| {
        !part.is_empty()
            && part
                .bytes()
                .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == b'_')
    }) {
        return Err("Invalid native messaging host name".into());
    }
    const MISSING: &str = "Specified native messaging host not found.";
    for dir in dirs {
        let Ok(bytes) = std::fs::read(dir.join(format!("{name}.json"))) else {
            continue;
        };
        let Ok(manifest) = serde_json::from_slice::<Value>(&bytes) else {
            continue;
        };
        let Some(path) = manifest["path"].as_str() else {
            continue;
        };
        let allowed = manifest["allowed_origins"].as_array();
        if !allowed.is_some_and(|a| {
            a.iter().all(Value::is_string) && a.contains(&Value::String(origin(id)))
        }) {
            return Err("Access to the specified native messaging host is forbidden.".into());
        }
        let program = dir.join(path);
        let path =
            std::ffi::CString::new(program.as_os_str().as_encoded_bytes()).map_err(|_| MISSING)?;
        // SAFETY: path is NUL-terminated and lives through access().
        if unsafe { libc::access(path.as_ptr(), libc::X_OK) } != 0 {
            return Err(MISSING.into());
        }
        return Ok(program);
    }
    Err(MISSING.into())
}
