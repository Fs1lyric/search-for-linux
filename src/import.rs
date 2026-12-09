//! Port of Import.swift's Mozilla half and ImportZen.swift: bring things
//! over from Firefox and Zen. Its Chromium half is import_chromium.rs.
//!
//! History and bookmarks live in places.sqlite in each profile; saved logins
//! in logins.json, sealed by the key in key4.db (opened through NSS, the
//! library those browsers seal them with, as upstream decrypts them itself;
//! a profile with a Primary Password is left for a CSV). Zen's pins and its
//! Essentials come from zen-sessions.jsonlz4 (Mozilla's "mozLz40\0", the
//! size, one raw LZ4 block). Every file is read from a copy, so the
//! browser's own stays as it was.

use serde_json::Value;
use std::path::{Path, PathBuf};

#[derive(Clone, Debug, PartialEq)]
pub struct Source {
    pub name: &'static str,
    /// Where profiles.ini is, under $HOME.
    pub folders: &'static [&'static str],
}

pub const SOURCES: [Source; 3] = [
    Source {
        name: "Zen",
        folders: &[".config/zen", ".zen", ".var/app/app.zen_browser.zen/.zen"],
    },
    Source {
        name: "Firefox",
        folders: &[
            ".mozilla/firefox",
            ".config/mozilla/firefox",
            ".var/app/org.mozilla.firefox/.mozilla/firefox",
        ],
    },
    Source {
        name: "LibreWolf",
        folders: &[
            ".librewolf",
            ".var/app/io.gitlab.librewolf-community/.librewolf",
        ],
    },
];

impl Source {
    /// Every profile folder with a places.sqlite, the one in use first.
    /// A test run reads made-up profiles from its own folder instead,
    /// never a real browser's (Chromium.base, which Mozilla's share).
    pub fn profiles(&self) -> Vec<PathBuf> {
        let home = crate::import_chromium::base();
        let mut out = vec![];
        for f in self.folders {
            let root = home.join(f);
            let ini = std::fs::read_to_string(root.join("profiles.ini")).unwrap_or_default();
            let default = default_profile(&ini);
            let Ok(entries) = std::fs::read_dir(&root) else {
                continue;
            };
            let mut found: Vec<PathBuf> = entries
                .flatten()
                .map(|e| e.path())
                .filter(|p| p.join("places.sqlite").is_file())
                .collect();
            found.sort_by_key(|p| {
                std::cmp::Reverse(
                    std::fs::metadata(p.join("places.sqlite"))
                        .and_then(|m| m.modified())
                        .ok(),
                )
            });
            if let Some(d) = default
                && let Some(i) = found.iter().position(|p| p.ends_with(&d))
            {
                let p = found.remove(i);
                found.insert(0, p);
            }
            out.extend(found);
        }
        out.dedup();
        out
    }
}

/// The profile profiles.ini (or installs.ini) says is in use.
pub fn default_profile(ini: &str) -> Option<String> {
    let mut path = None;
    let mut default = false;
    let mut install_default = None;
    for line in ini.lines() {
        let line = line.trim();
        if line.starts_with('[') {
            if default && path.is_some() {
                return path;
            }
            default = false;
            path = None;
        } else if let Some(p) = line.strip_prefix("Path=") {
            path = Some(p.to_string());
        } else if line == "Default=1" {
            default = true;
        } else if let Some(d) = line.strip_prefix("Default=")
            && d != "0"
            && d != "1"
        {
            install_default.get_or_insert(d.to_string());
        }
    }
    install_default.or(if default { path } else { None })
}

/// Mozilla's LZ4 file: "mozLz40\0", four bytes of size, one raw block.
pub fn moz_lz4(data: &[u8]) -> Option<Vec<u8>> {
    const MAGIC: &[u8] = b"mozLz40\0";
    const LIMIT: usize = 160 << 20;
    if data.len() < 12 || &data[..8] != MAGIC {
        return None;
    }
    let size = u32::from_le_bytes(data[8..12].try_into().ok()?) as usize;
    if size > LIMIT {
        return None;
    }
    lz4_flex::block::decompress(&data[12..], size).ok()
}

fn copy_of(file: &Path) -> Option<tempfile_like::Copy> {
    tempfile_like::Copy::of(file)
}

/// A copy of another browser's SQLite file, open read-only, the copy kept
/// alive as long as the connection reads from it (upstream's Snapshot).
pub struct Reading {
    db: rusqlite::Connection,
    _copy: tempfile_like::Copy,
}

impl std::ops::Deref for Reading {
    type Target = rusqlite::Connection;
    fn deref(&self) -> &rusqlite::Connection {
        &self.db
    }
}

pub fn read_only_copy(file: &Path) -> Option<Reading> {
    let copy = copy_of(file)?;
    let db = rusqlite::Connection::open_with_flags(
        &copy.file,
        rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY,
    )
    .ok()?;
    Some(Reading { db, _copy: copy })
}

mod tempfile_like {
    //! A file copied aside (with its -wal), and removed when done with.
    use std::path::{Path, PathBuf};
    pub struct Copy {
        pub file: PathBuf,
        dir: PathBuf,
    }
    impl Copy {
        pub fn of(file: &Path) -> Option<Copy> {
            let dir = std::env::temp_dir().join(format!("search-import-{}", crate::ids::uuid()));
            std::fs::create_dir_all(&dir).ok()?;
            let name = file.file_name()?;
            std::fs::copy(file, dir.join(name)).ok()?;
            for side in ["-wal", "-shm"] {
                let s = PathBuf::from(format!("{}{side}", file.display()));
                if s.is_file() {
                    let _ =
                        std::fs::copy(&s, dir.join(format!("{}{side}", name.to_string_lossy())));
                }
            }
            Some(Copy {
                file: dir.join(name),
                dir,
            })
        }
    }
    impl Drop for Copy {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.dir);
        }
    }
}

fn web(url: &str) -> bool {
    url.starts_with("http://") || url.starts_with("https://")
}

/// History: address, title, visits, last visit (seconds since 1970).
pub fn history(profile: &Path) -> Vec<(String, String, i64, f64)> {
    let Some(copy) = copy_of(&profile.join("places.sqlite")) else {
        return vec![];
    };
    let Ok(db) = rusqlite::Connection::open_with_flags(
        &copy.file,
        rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY,
    ) else {
        return vec![];
    };
    let Ok(mut st) = db.prepare("select url, coalesce(title,''), visit_count, coalesce(last_visit_date,0) from moz_places where hidden = 0 and visit_count > 0 order by last_visit_date desc limit 20000") else { return vec![] };
    st.query_map([], |r| {
        Ok((
            r.get::<_, String>(0)?,
            r.get::<_, String>(1)?,
            r.get::<_, i64>(2)?,
            r.get::<_, i64>(3)? as f64 / 1_000_000.0,
        ))
    })
    .map(|rows| rows.flatten().filter(|r| web(&r.0)).collect())
    .unwrap_or_default()
}

/// Bookmarks: (folder path, title, address).
pub fn bookmarks(profile: &Path) -> Vec<(Vec<String>, String, String)> {
    let Some(copy) = copy_of(&profile.join("places.sqlite")) else {
        return vec![];
    };
    let Ok(db) = rusqlite::Connection::open_with_flags(
        &copy.file,
        rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY,
    ) else {
        return vec![];
    };
    let Ok(mut st) = db.prepare("select b.id, b.parent, b.type, coalesce(b.title,''), coalesce(p.url,'') from moz_bookmarks b left join moz_places p on p.id = b.fk order by b.parent, b.position") else { return vec![] };
    let rows: Vec<(i64, i64, i64, String, String)> = st
        .query_map([], |r| {
            Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?))
        })
        .map(|rows| rows.flatten().collect())
        .unwrap_or_default();
    let folders: std::collections::HashMap<i64, (i64, String)> = rows
        .iter()
        .filter(|r| r.2 == 2)
        .map(|r| (r.0, (r.1, r.3.clone())))
        .collect();
    let path = |mut at: i64| {
        let mut p = vec![];
        let mut guard = 0;
        while let Some((parent, name)) = folders.get(&at) {
            if *parent == 0 || guard > 64 {
                break;
            }
            if !name.is_empty() && *parent != 1 {
                p.push(name.clone());
            }
            at = *parent;
            guard += 1;
        }
        p.reverse();
        p
    };
    rows.iter()
        .filter(|r| r.2 == 1 && web(&r.4))
        .map(|r| (path(r.1), r.3.clone(), r.4.clone()))
        .collect()
}

/// Zen's pins and Essentials, from its session file: (title, address,
/// essential). Glances, empty tabs and live-folder items are left behind.
pub fn zen_pins(profile: &Path) -> Vec<(String, String, bool)> {
    let mut files = vec![profile.join("zen-sessions.jsonlz4")];
    if let Ok(e) = std::fs::read_dir(profile.join("zen-sessions-backup")) {
        let mut b: Vec<PathBuf> = e.flatten().map(|e| e.path()).collect();
        b.sort();
        b.reverse();
        files.extend(b);
    }
    for f in files {
        let Some(top) = std::fs::read(&f)
            .ok()
            .and_then(|d| moz_lz4(&d))
            .and_then(|d| serde_json::from_slice::<Value>(&d).ok())
        else {
            continue;
        };
        let pins = parse_zen(&top);
        if !pins.is_empty() {
            return pins;
        }
    }
    vec![]
}

fn truthy(v: Option<&Value>) -> bool {
    match v {
        Some(Value::Bool(b)) => *b,
        Some(Value::String(s)) => s == "true",
        Some(Value::Number(n)) => n.as_i64().unwrap_or(0) != 0,
        _ => false,
    }
}

pub fn parse_zen(top: &Value) -> Vec<(String, String, bool)> {
    let mut out: Vec<(String, String, bool)> = vec![];
    for tab in top
        .get("tabs")
        .and_then(|t| t.as_array())
        .into_iter()
        .flatten()
    {
        let essential = truthy(tab.get("zenEssential"));
        if !(tab.get("pinned").and_then(|p| p.as_bool()) == Some(true) || essential)
            || truthy(tab.get("zenIsGlance"))
            || truthy(tab.get("zenIsEmpty"))
        {
            continue;
        }
        if tab
            .get("zenLiveFolderItemId")
            .and_then(|v| v.as_str())
            .is_some_and(|s| !s.is_empty())
        {
            continue;
        }
        let entries: Vec<&Value> = tab
            .get("entries")
            .and_then(|e| e.as_array())
            .map(|a| a.iter().collect())
            .unwrap_or_default();
        let index = tab
            .get("index")
            .and_then(|i| i.as_i64())
            .map(|i| (i.clamp(1, entries.len().max(1) as i64) - 1) as usize)
            .unwrap_or(entries.len().saturating_sub(1));
        let current = entries.get(index);
        let initial = tab
            .get("_zenPinnedInitialState")
            .and_then(|s| s.get("entry"));
        let url = initial
            .and_then(|i| i.get("url"))
            .and_then(|u| u.as_str())
            .filter(|u| web(u))
            .or_else(|| {
                current
                    .and_then(|c| c.get("url"))
                    .and_then(|u| u.as_str())
                    .filter(|u| web(u))
            });
        let Some(url) = url else { continue };
        let named = |v: Option<&Value>| {
            v.and_then(|t| t.as_str())
                .map(str::trim)
                .filter(|t| !t.is_empty())
                .map(String::from)
        };
        let title = named(tab.get("zenStaticLabel"))
            .or_else(|| named(initial.and_then(|i| i.get("title"))))
            .or_else(|| named(current.and_then(|c| c.get("title"))))
            .unwrap_or_else(|| crate::address::pretty(url));
        if out.iter().any(|o| o.1 == url) || out.len() >= 5000 {
            continue;
        }
        out.push((title, url.to_string(), essential));
    }
    out
}

/// Brings everything over from the first browser that has a profile, into
/// `browser`: history, passwords, and (Zen) its pins and Essentials as pins.
pub fn bring_over(
    browser: &crate::browser::Browser,
    with_passwords: bool,
) -> Option<(String, Brought)> {
    let (source, profile) = SOURCES
        .iter()
        .find_map(|s| s.profiles().into_iter().next().map(|p| (s.name, p)))?;
    let mut b = Brought::default();
    let visits = history(&profile);
    crate::history::with(|h| {
        for (url, title, count, last) in &visits {
            h.take(url, title, *count, last - crate::session::REFERENCE);
        }
        h.settle();
    });
    b.history = visits.len();
    b.bookmarks = crate::bookmarks::with(|m| {
        m.take(crate::bookmarks::tree(bookmarks(&profile)), source)
            .0
    });
    // A test run's vault is a plain file: real passwords never go there.
    if with_passwords && !crate::store::testing() {
        match passwords(&profile) {
            Ok((kept, _)) => b.passwords = kept,
            Err(e) => b.trouble.push(e),
        }
    }
    if source == "Zen" {
        let have: Vec<String> = browser
            .pins()
            .iter()
            .filter_map(|t| t.home.borrow().clone())
            .collect();
        for (title, url, _) in zen_pins(&profile) {
            if have.contains(&url) {
                continue;
            }
            browser.add_pin(&url, &title);
            b.pins += 1;
        }
    }
    Some((source.to_string(), b))
}

// MARK: - passwords

/// A login as logins.json keeps it, its name and password still sealed.
#[derive(Clone, Debug, PartialEq)]
pub struct Sealed {
    pub host: String,
    pub user: String,
    pub password: String,
}

pub fn sealed_logins(json: &str) -> Vec<Sealed> {
    let Ok(v) = serde_json::from_str::<Value>(json) else {
        return vec![];
    };
    v.get("logins")
        .and_then(|l| l.as_array())
        .into_iter()
        .flatten()
        .filter_map(|l| {
            let host = crate::vault::host_of(l.get("hostname")?.as_str()?);
            Some(Sealed {
                host,
                user: l.get("encryptedUsername")?.as_str()?.into(),
                password: l.get("encryptedPassword")?.as_str()?.into(),
            })
        })
        .collect()
}

pub fn never_hosts(json: &str) -> Vec<String> {
    serde_json::from_str::<Value>(json)
        .ok()
        .and_then(|v| v.get("disabledHosts").and_then(|d| d.as_array()).cloned())
        .unwrap_or_default()
        .iter()
        .filter_map(|h| h.as_str().map(crate::vault::host_of))
        .collect()
}

fn base64(text: &str) -> Option<Vec<u8>> {
    let mut out = vec![];
    let (mut acc, mut bits) = (0u32, 0);
    for c in text
        .bytes()
        .filter(|c| !c.is_ascii_whitespace() && *c != b'=')
    {
        let v = match c {
            b'A'..=b'Z' => c - b'A',
            b'a'..=b'z' => c - b'a' + 26,
            b'0'..=b'9' => c - b'0' + 52,
            b'+' => 62,
            b'/' => 63,
            _ => return None,
        } as u32;
        acc = (acc << 6) | v;
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push((acc >> bits) as u8);
            acc &= (1 << bits) - 1;
        }
    }
    Some(out)
}

#[repr(C)]
struct SecItem {
    kind: u32,
    data: *mut u8,
    len: u32,
}

/// The profile's key store, opened with NSS. Only a profile without a
/// Primary Password opens.
pub struct Nss {
    lib: libloading::Library,
}

impl Nss {
    pub fn open(profile: &Path) -> Result<Nss, String> {
        let candidates = [
            "libnss3.so",
            "/usr/lib/libnss3.so",
            "/opt/zen-browser-bin/libnss3.so",
            "/usr/lib/firefox/libnss3.so",
        ];
        let lib = candidates
            .iter()
            .find_map(|p| unsafe { libloading::Library::new(*p).ok() })
            .ok_or("NSS (libnss3) isn't installed")?;
        let dir = std::ffi::CString::new(format!("sql:{}", profile.display()))
            .map_err(|e| e.to_string())?;
        unsafe {
            let init: libloading::Symbol<unsafe extern "C" fn(*const std::os::raw::c_char) -> i32> =
                lib.get(b"NSS_Init").map_err(|e| e.to_string())?;
            if init(dir.as_ptr()) != 0 {
                return Err("couldn't open the profile's key store".into());
            }
            let slot_fn: libloading::Symbol<unsafe extern "C" fn() -> *mut std::ffi::c_void> = lib
                .get(b"PK11_GetInternalKeySlot")
                .map_err(|e| e.to_string())?;
            let check: libloading::Symbol<
                unsafe extern "C" fn(*mut std::ffi::c_void, *const std::os::raw::c_char) -> i32,
            > = lib
                .get(b"PK11_CheckUserPassword")
                .map_err(|e| e.to_string())?;
            let free_slot: libloading::Symbol<unsafe extern "C" fn(*mut std::ffi::c_void)> =
                lib.get(b"PK11_FreeSlot").map_err(|e| e.to_string())?;
            let slot = slot_fn();
            if slot.is_null() {
                return Err("no key slot in the profile".into());
            }
            let empty = std::ffi::CString::new("").unwrap();
            let ok = check(slot, empty.as_ptr()) == 0;
            free_slot(slot);
            if !ok {
                return Err("This profile has a Primary Password. Export the passwords to a CSV from that browser and bring that in.".into());
            }
        }
        Ok(Nss { lib })
    }

    pub fn open_sealed(&self, sealed: &str) -> Option<String> {
        let mut raw = base64(sealed)?;
        let mut input = SecItem {
            kind: 0,
            data: raw.as_mut_ptr(),
            len: raw.len() as u32,
        };
        let mut output = SecItem {
            kind: 0,
            data: std::ptr::null_mut(),
            len: 0,
        };
        unsafe {
            let dec: libloading::Symbol<
                unsafe extern "C" fn(*mut SecItem, *mut SecItem, *mut std::ffi::c_void) -> i32,
            > = self.lib.get(b"PK11SDR_Decrypt").ok()?;
            let free: libloading::Symbol<unsafe extern "C" fn(*mut SecItem, i32)> =
                self.lib.get(b"SECITEM_ZfreeItem").ok()?;
            if dec(&mut input, &mut output, std::ptr::null_mut()) != 0 || output.data.is_null() {
                return None;
            }
            let text = String::from_utf8_lossy(std::slice::from_raw_parts(
                output.data,
                output.len as usize,
            ))
            .to_string();
            free(&mut output, 0);
            Some(text)
        }
    }
}

impl Drop for Nss {
    fn drop(&mut self) {
        unsafe {
            if let Ok(shut) = self
                .lib
                .get::<unsafe extern "C" fn() -> i32>(b"NSS_Shutdown")
            {
                shut();
            }
        }
    }
}

/// What a bring-over brought.
#[derive(Debug, Default, Clone)]
pub struct Brought {
    pub history: usize,
    pub bookmarks: usize,
    pub passwords: usize,
    pub pins: usize,
    pub trouble: Vec<String>,
}

/// Saved logins: opened and put in the vault; the sites marked never, kept.
pub fn passwords(profile: &Path) -> Result<(usize, usize), String> {
    let json = std::fs::read_to_string(profile.join("logins.json"))
        .map_err(|_| "no saved passwords".to_string())?;
    let sealed = sealed_logins(&json);
    if sealed.is_empty() {
        return Ok((0, 0));
    }
    let nss = Nss::open(profile)?;
    let (mut kept, mut skipped) = (0, 0);
    for s in sealed {
        match (nss.open_sealed(&s.user), nss.open_sealed(&s.password)) {
            (Some(u), Some(p)) if crate::vault::save(&s.host, &u, &p, None, false) => kept += 1,
            _ => skipped += 1,
        }
    }
    for h in never_hosts(&json) {
        crate::vault::set_never(&h);
    }
    // A Passwords panel open behind the sheet shows them at once
    // (Browser.relist).
    crate::passwords_panel::relist();
    Ok((kept, skipped))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn profiles_ini() {
        let ini = "[Install4F96D1932A9F858E]\nDefault=l0vehg9v.Default (release)\nLocked=1\n\n[Profile0]\nName=x\nPath=other\nDefault=1\n";
        assert_eq!(
            default_profile(ini).as_deref(),
            Some("l0vehg9v.Default (release)")
        );
        assert_eq!(
            default_profile("[Profile0]\nPath=abc\nDefault=1\n").as_deref(),
            Some("abc")
        );
    }

    #[test]
    fn moz_lz4_round_trip() {
        let text = br#"{"tabs":[]}"#;
        let mut file = b"mozLz40\0".to_vec();
        file.extend((text.len() as u32).to_le_bytes());
        file.extend(lz4_flex::block::compress(text));
        assert_eq!(moz_lz4(&file).unwrap(), text);
        assert!(moz_lz4(b"nope").is_none());
    }

    #[test]
    fn zen_pins_and_essentials() {
        let top: Value = serde_json::from_str(r#"{"tabs":[
            {"pinned":true,"entries":[{"url":"https://a.com/x","title":"A now"}],"index":1,"_zenPinnedInitialState":{"entry":{"url":"https://a.com/","title":"A"}}},
            {"zenEssential":"true","entries":[{"url":"https://mail.com/","title":"Mail"}]},
            {"pinned":true,"zenIsGlance":true,"entries":[{"url":"https://g.com/"}]},
            {"pinned":false,"entries":[{"url":"https://open.com/"}]},
            {"pinned":true,"entries":[{"url":"about:blank"}]}]}"#).unwrap();
        assert_eq!(
            parse_zen(&top),
            vec![
                ("A".into(), "https://a.com/".into(), false),
                ("Mail".into(), "https://mail.com/".into(), true)
            ]
        );
    }

    #[test]
    fn logins_file() {
        let j = r#"{"logins":[{"hostname":"https://A.com","encryptedUsername":"MDI=","encryptedPassword":"MDM="}],"disabledHosts":["https://b.com"]}"#;
        assert_eq!(
            sealed_logins(j),
            vec![Sealed {
                host: "a.com".into(),
                user: "MDI=".into(),
                password: "MDM=".into()
            }]
        );
        assert_eq!(never_hosts(j), vec!["b.com"]);
        assert_eq!(base64("aGk=").unwrap(), b"hi");
    }
}

/// Chromium.Place (Import.swift): a page from another browser's history.
/// `last` is seconds since 2001, as Foundation's Date.
#[derive(Clone, Debug, PartialEq)]
pub struct Place {
    pub url: String,
    pub title: String,
    pub count: i64,
    pub last: f64,
}
