//! Port of Import.swift's Chromium half: what a Chromium browser on this
//! computer holds — its bookmarks, where it has been, its extensions and
//! its saved passwords — read from its own files, each through a copy so
//! the browser's own is left as it was.
//!
//! Two things are Linux's rather than the Mac's, and both are in the shape
//! of the file, not the port:
//!
//!  - **Where they keep it.** `~/Library/Application Support` is `~/.config`
//!    here, and a browser installed as a Flatpak keeps the same folders under
//!    `~/.var/app/<id>/config`. Each source names every folder it is known by.
//!  - **The key.** There is no keychain: Chromium on Linux puts one word in
//!    the Secret Service (the same keyring `vault.rs` uses), under the
//!    browser's own `application` attribute, and seals each password with
//!    AES-128-CBC under a key stretched from it. A blob marked `v11` was
//!    sealed with that word; one marked `v10` with the word "peanuts", which
//!    is what Chromium uses when there is no keyring to ask — a password kept
//!    that way is barely kept at all, and it still comes over. **The stretch
//!    is one round here, where the Mac does 1,003** (Chromium's own
//!    `kEncryptionIterations`), and getting that wrong decrypts nothing.
//!
//! Upstream's "is the app installed" check is `/Applications`; here a source
//! is on this computer when one of its folders is.

use crate::bookmarks::Bookmark;
use crate::import::Place;
use serde_json::Value;
use std::path::{Path, PathBuf};

/// A Chromium browser, as upstream's Chromium.Source has it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Source {
    pub name: &'static str,
    /// Every folder it is known by, under $HOME, the first that is there
    /// winning. A Flatpak's is the same folder under ~/.var/app/<id>/config.
    pub folders: &'static [&'static str],
    /// What it calls itself in the Secret Service (`application`).
    pub application: &'static str,
    /// Some keep their passwords behind a key Search can't read. Their
    /// bookmarks, history and extensions still belong in the list.
    pub imports_passwords: bool,
}

/// The browsers that run on Linux. Upstream's list without the Mac-only
/// ones (Dia, Arc, Safari, Orion, ego lite, Island, Sidekick, Ardia, Yab,
/// Opera GX), and with the folder names Linux builds use.
pub const KNOWN: &[Source] = &[
    Source {
        name: "Chrome",
        folders: &[
            ".config/google-chrome",
            ".var/app/com.google.Chrome/config/google-chrome",
        ],
        application: "chrome",
        imports_passwords: true,
    },
    Source {
        name: "Chromium",
        folders: &[
            ".config/chromium",
            ".var/app/org.chromium.Chromium/config/chromium",
            ".var/app/io.github.ungoogled_software.ungoogled_chromium/config/chromium",
        ],
        application: "chromium",
        imports_passwords: true,
    },
    Source {
        name: "Brave",
        folders: &[
            ".config/BraveSoftware/Brave-Browser",
            ".var/app/com.brave.Browser/config/BraveSoftware/Brave-Browser",
        ],
        application: "brave",
        imports_passwords: true,
    },
    Source {
        name: "Edge",
        folders: &[
            ".config/microsoft-edge",
            ".var/app/com.microsoft.Edge/config/microsoft-edge",
        ],
        application: "chrome",
        imports_passwords: true,
    },
    Source {
        name: "Vivaldi",
        folders: &[
            ".config/vivaldi",
            ".var/app/com.vivaldi.Vivaldi/config/vivaldi",
        ],
        application: "vivaldi",
        imports_passwords: true,
    },
    Source {
        name: "Helium",
        folders: &[
            ".config/net.imput.helium",
            ".config/helium",
            ".var/app/net.imput.helium/config/net.imput.helium",
        ],
        application: "helium",
        imports_passwords: true,
    },
    Source {
        name: "Thorium",
        folders: &[".config/thorium"],
        application: "thorium",
        imports_passwords: true,
    },
    // Chrome's other channels keep their own data and share Chrome's word.
    Source {
        name: "Chrome Beta",
        folders: &[".config/google-chrome-beta"],
        application: "chrome",
        imports_passwords: true,
    },
    Source {
        name: "Chrome Dev",
        folders: &[".config/google-chrome-unstable"],
        application: "chrome",
        imports_passwords: true,
    },
    // Opera keeps its one profile in its own folder, not in one inside it.
    Source {
        name: "Opera",
        folders: &[".config/opera", ".var/app/com.opera.Opera/config/opera"],
        application: "opera",
        imports_passwords: true,
    },
    // Yandex keeps its passwords in a store of its own, behind a second
    // key: its bookmarks, history and open tabs still come.
    Source {
        name: "Yandex",
        folders: &[".config/yandex-browser"],
        application: "",
        imports_passwords: false,
    },
];

/// What went wrong, as upstream's Chromium.Trouble has it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Trouble {
    NoPassphrase,
    Unreadable,
}

/// The passwords of one profile, or of all of them.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Found {
    pub logins: Vec<crate::vault::Login>,
    /// Sites the other browser was told never to ask about.
    pub never: Vec<String>,
    /// Passwords left behind for having no site to go with.
    pub skipped: usize,
    /// Passwords that were there and didn't decrypt with the key the
    /// keyring handed over: said, not passed over in silence.
    pub undecrypted: usize,
}

/// How much there is to bring from a profile (ImportSource.Preview).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Preview {
    pub bookmarks: usize,
    pub places: usize,
    pub passwords: usize,
    pub extensions: Vec<String>,
}

/// Where browsers keep their data: $HOME. A test run reads made-up
/// profiles from its own folder instead, never a real browser's
/// (Chromium.base).
pub fn base() -> PathBuf {
    if crate::store::testing() {
        return crate::store::folder().join("Import");
    }
    PathBuf::from(std::env::var_os("HOME").unwrap_or_default())
}

impl Source {
    /// The folder this browser's profiles are in, the first of its names
    /// that is there (or the first of all, for a message about what isn't).
    pub fn root(&self) -> PathBuf {
        let base = base();
        self.folders
            .iter()
            .map(|f| base.join(f))
            .find(|p| p.is_dir())
            .unwrap_or_else(|| base.join(self.folders[0]))
    }

    /// Whether this browser is on this computer at all: upstream asks
    /// /Applications, here one of its folders being there says so.
    pub fn installed(&self) -> bool {
        let base = base();
        self.folders.iter().any(|f| base.join(f).is_dir())
    }

    /// Every profile: a folder holding passwords, bookmarks, history or
    /// extensions. Most keep one folder per profile ("Default",
    /// "Profile 1"); Opera keeps its only profile in the browser's folder.
    pub fn profiles(&self) -> Vec<PathBuf> {
        let root = self.root();
        let Ok(root) = root.canonicalize() else {
            return vec![];
        };
        let mut inside: Vec<PathBuf> = std::fs::read_dir(&root)
            .map(|d| {
                d.flatten()
                    .map(|e| e.path())
                    .filter(|p| {
                        p.is_dir()
                            && !p
                                .file_name()
                                .is_some_and(|n| n.to_string_lossy().starts_with('.'))
                    })
                    .collect()
            })
            .unwrap_or_default();
        inside.sort();
        let mut out = vec![];
        for folder in std::iter::once(root.clone()).chain(inside) {
            if !inside_of(&folder, &root) {
                continue;
            }
            if ["Login Data", "Bookmarks", "History", "Extensions"]
                .iter()
                .any(|n| self.file(n, Some(&folder)).is_some_and(|p| p.exists()))
            {
                out.push(folder);
            }
        }
        out
    }

    /// The profiles to read: the one whose folder is named, or every one
    /// when None, which is "All profiles".
    pub fn profiles_only(&self, only: Option<&str>) -> Vec<PathBuf> {
        let all = self.profiles();
        match only {
            None => all,
            Some(name) => all
                .into_iter()
                .filter(|p| p.file_name().is_some_and(|n| n == name))
                .collect(),
        }
    }

    /// Resolve before reading: a profile or file link cannot leave the
    /// browser's own folder, whether it was found or picked.
    pub fn file(&self, name: &str, folder: Option<&Path>) -> Option<PathBuf> {
        let root = self.root().canonicalize().ok()?;
        let path = folder.unwrap_or(&root).join(name);
        let real = path.canonicalize().unwrap_or(path);
        inside_of(&real, &root).then_some(real)
    }

    /// At most 64 MB of JSON from one of its files.
    pub fn data(&self, name: &str, folder: Option<&Path>) -> Option<Value> {
        let file = self.file(name, folder)?;
        let size = std::fs::metadata(&file).ok()?.len();
        if size > LIMIT {
            return None;
        }
        serde_json::from_slice(&std::fs::read(file).ok()?).ok()
    }

    /// Every profile's passwords files, or the one profile's. A browser
    /// signed in to an account without sync keeps the passwords it saves
    /// for that account in a second file beside the first, same shape and
    /// same key; read alone, the first can be nearly empty.
    pub fn password_files(&self, only: Option<&str>) -> Vec<PathBuf> {
        if !self.imports_passwords {
            return vec![];
        }
        self.profiles_only(only)
            .iter()
            .flat_map(|p| {
                ["Login Data", "Login Data For Account"]
                    .iter()
                    .filter_map(|n| self.file(n, Some(p)))
                    .collect::<Vec<_>>()
            })
            .filter(|p| p.exists())
            .collect()
    }

    /// What the browser says of its profiles in "Local State", beside them:
    /// the name each folder goes by ("Work", "Person 1"), and the folder
    /// used last.
    pub fn local_state(&self) -> (Vec<(String, String)>, Vec<String>) {
        let Some(top) = self.data("Local State", None) else {
            return (vec![], vec![]);
        };
        let Some(profile) = top.get("profile") else {
            return (vec![], vec![]);
        };
        let mut names: Vec<(String, String)> = vec![];
        if let Some(cache) = profile.get("info_cache").and_then(|c| c.as_object()) {
            for (folder, info) in cache {
                if let Some(name) = info.get("name").and_then(|n| n.as_str())
                    && !name.is_empty()
                {
                    names.push((folder.clone(), name.to_string()));
                }
            }
        }
        names.sort();
        let mut last: Vec<String> = profile
            .get("last_used")
            .and_then(|l| l.as_str())
            .map(|l| vec![l.to_string()])
            .unwrap_or_default();
        last.extend(
            profile
                .get("last_active_profiles")
                .and_then(|l| l.as_array())
                .into_iter()
                .flatten()
                .filter_map(|v| v.as_str().map(String::from)),
        );
        (names, last)
    }
}

const LIMIT: u64 = 64 << 20;

/// Whether `path` is the folder itself or something under it.
fn inside_of(path: &Path, root: &Path) -> bool {
    path == root || path.starts_with(root)
}

/// Only the browsers on this computer with something to read.
pub fn installed() -> Vec<Source> {
    KNOWN
        .iter()
        .copied()
        .filter(|s| !s.profiles().is_empty())
        .collect()
}

// MARK: - what they kept

/// The other browser's bookmarks: the bar first, then anything filed
/// elsewhere, folders and all. Chromium keeps them as one JSON file.
pub fn bookmarks(source: &Source, profile: Option<&str>) -> Vec<Bookmark> {
    bookmark_read(source, profile).0
}

/// The same, and whether every profile asked for read cleanly: false when
/// there was no profile to read, or a Bookmarks file there didn't read. A
/// profile with no Bookmarks file has none — Chromium writes it with the
/// first — and reads cleanly.
pub fn bookmark_read(source: &Source, profile: Option<&str>) -> (Vec<Bookmark>, bool) {
    let mut out: Vec<Bookmark> = vec![];
    let profiles = source.profiles_only(profile);
    let mut complete = !profiles.is_empty();
    for folder in profiles {
        let Some(marks) = source.file("Bookmarks", Some(&folder)) else {
            complete = false;
            continue;
        };
        if !marks.exists() {
            continue;
        }
        let Some(roots) = source
            .data("Bookmarks", Some(&folder))
            .and_then(|top| top.get("roots").cloned())
        else {
            complete = false;
            continue;
        };
        if let Some(bar) = roots.get("bookmark_bar") {
            out.extend(nodes(bar.get("children")));
        }
        for key in ["other", "synced"] {
            if let Some(more) = roots.get(key) {
                let kids = nodes(more.get("children"));
                if !kids.is_empty() {
                    out.push(Bookmark::folder(
                        if key == "other" { "Other" } else { "Mobile" },
                        kids,
                    ));
                }
            }
        }
    }
    (out, complete)
}

fn nodes(raw: Option<&Value>) -> Vec<Bookmark> {
    raw.and_then(|r| r.as_array())
        .into_iter()
        .flatten()
        .filter_map(|entry| {
            let name = entry.get("name").and_then(|n| n.as_str()).unwrap_or("");
            match entry.get("type").and_then(|t| t.as_str()) {
                Some("folder") => Some(Bookmark::folder(name, nodes(entry.get("children")))),
                Some("url") => {
                    let text = entry.get("url").and_then(|u| u.as_str())?;
                    let url = url::Url::parse(text).ok()?;
                    (url.scheme() == "http" || url.scheme() == "https")
                        .then(|| Bookmark::site(name, text))
                }
                _ => None,
            }
        })
        .collect()
}

// MARK: - where they have been

/// The other browser's history — what it takes to finish an address on the
/// first day. Same file rules as the passwords: a copy, read once.
pub fn places(source: &Source, profile: Option<&str>, limit: usize) -> Vec<Place> {
    let mut out: Vec<Place> = vec![];
    for folder in source.profiles_only(profile) {
        let Some(history) = source.file("History", Some(&folder)) else {
            continue;
        };
        if !history.exists() {
            continue;
        }
        out.extend(place_rows(&history, limit));
    }
    out.sort_by(|a, b| b.last.total_cmp(&a.last));
    out.truncate(limit);
    out
}

fn place_rows(file: &Path, limit: usize) -> Vec<Place> {
    let Some(db) = crate::import::read_only_copy(file) else {
        return vec![];
    };
    let sql = format!(
        "select url, coalesce(title,''), visit_count, last_visit_time from urls \
         where hidden = 0 and visit_count > 0 order by last_visit_time desc limit {limit}"
    );
    let Ok(mut st) = db.prepare(&sql) else {
        return vec![];
    };
    st.query_map([], |r| {
        Ok((
            r.get::<_, String>(0)?,
            r.get::<_, String>(1)?,
            r.get::<_, i64>(2)?,
            r.get::<_, i64>(3)?,
        ))
    })
    .map(|rows| {
        rows.flatten()
            .filter(|(url, ..)| url.starts_with("http://") || url.starts_with("https://"))
            .map(|(url, title, count, stamp)| Place {
                url,
                title,
                count: count.max(1),
                last: chromium_time(stamp),
            })
            .collect()
    })
    .unwrap_or_default()
}

/// Microseconds since 1601, Chromium's idea of a date, as seconds since
/// 2001, which is what Place and the history keep (Foundation's Date).
/// Nothing kept: now.
pub fn chromium_time(stamp: i64) -> f64 {
    if stamp > 0 {
        stamp as f64 / 1_000_000.0 - 11_644_473_600.0 - crate::session::REFERENCE
    } else {
        crate::session::now()
    }
}

// MARK: - counting, before anything is brought

/// How much there is to bring from one profile, or all of them, read from
/// the files alone: no key is asked for and nothing is decrypted, so it
/// never prompts.
pub fn preview(source: &Source, profile: Option<&str>, limit: usize) -> Preview {
    let places = source
        .profiles_only(profile)
        .iter()
        .filter_map(|f| source.file("History", Some(f)))
        .map(|h| {
            count(
                "select count(*) from urls where hidden = 0 and visit_count > 0 \
                 and (url like 'http:%' or url like 'https:%')",
                &h,
            )
        })
        .sum::<usize>();
    let passwords = source
        .password_files(profile)
        .iter()
        .map(|f| {
            count(
                "select count(*) from logins where blacklisted_by_user = 0 \
                 and length(password_value) > 0",
                f,
            )
        })
        .sum();
    Preview {
        bookmarks: crate::bookmarks::count(&bookmarks(source, profile)),
        places: places.min(limit),
        passwords,
        extensions: extensions(source, profile),
    }
}

/// One number from a copy of a SQLite file; nothing for a file that isn't
/// there or won't answer.
pub fn count(sql: &str, file: &Path) -> usize {
    if !file.exists() {
        return 0;
    }
    let Some(db) = crate::import::read_only_copy(file) else {
        return 0;
    };
    db.query_row(sql, [], |r| r.get::<_, i64>(0))
        .map(|n| n as usize)
        .unwrap_or(0)
}

/// The extensions a profile has from the Chrome Web Store, by id, to be
/// installed fresh from the store — never copied from here. Only ones the
/// person added from the store count, not ones built in, loaded unpacked,
/// put there by a policy or by the browser itself, nor themes.
pub fn extensions(source: &Source, profile: Option<&str>) -> Vec<String> {
    let mut out: Vec<String> = vec![];
    for folder in source.profiles_only(profile) {
        let mut settings: serde_json::Map<String, Value> = serde_json::Map::new();
        for name in ["Preferences", "Secure Preferences"] {
            let Some(all) = source
                .data(name, Some(&folder))
                .and_then(|top| top.get("extensions")?.get("settings").cloned())
                .and_then(|s| s.as_object().cloned())
            else {
                continue;
            };
            for (id, entry) in all {
                match settings.get_mut(&id) {
                    // What was read first stands, as upstream's merge has it.
                    Some(Value::Object(kept)) => {
                        if let Some(more) = entry.as_object() {
                            for (k, v) in more {
                                kept.entry(k.clone()).or_insert_with(|| v.clone());
                            }
                        }
                    }
                    _ => {
                        settings.insert(id, entry);
                    }
                }
            }
        }
        let mut ids: Vec<String> = if settings.is_empty() {
            let Some(folder) = source.file("Extensions", Some(&folder)) else {
                continue;
            };
            std::fs::read_dir(folder)
                .map(|d| {
                    d.flatten()
                        .map(|e| e.file_name().to_string_lossy().to_string())
                        .collect()
                })
                .unwrap_or_default()
        } else {
            settings
                .iter()
                .filter(|(_, entry)| wanted_extension(entry))
                .map(|(id, _)| id.clone())
                .collect()
        };
        ids.sort();
        for id in ids {
            if store_id(&id) && !out.contains(&id) {
                out.push(id);
            }
        }
    }
    out
}

fn wanted_extension(entry: &Value) -> bool {
    let int = |k: &str| entry.get(k).and_then(|v| v.as_i64());
    let flag = |k: &str| entry.get(k).and_then(|v| v.as_bool());
    // Location 1 is Chromium's "internal": added by the person.
    if int("location") != Some(1) && flag("from_webstore") != Some(true) {
        return false;
    }
    if flag("was_installed_by_default") == Some(true) || flag("was_installed_by_oem") == Some(true)
    {
        return false;
    }
    let manifest = entry.get("manifest");
    if manifest.and_then(|m| m.get("theme")).is_some() {
        return false;
    }
    // From another store, Edge's say: not the Chrome Web Store's to give.
    if let Some(update) = manifest
        .and_then(|m| m.get("update_url"))
        .and_then(|u| u.as_str())
    {
        let host = url::Url::parse(update)
            .ok()
            .and_then(|u| u.host_str().map(|h| h.to_lowercase()))
            .unwrap_or_default();
        if host != "google.com" && !host.ends_with(".google.com") {
            return false;
        }
    }
    true
}

/// Thirty-two letters from a to p: the shape of a store extension's id.
fn store_id(text: &str) -> bool {
    text.len() == 32 && text.chars().all(|c| ('a'..='p').contains(&c))
}

// MARK: - the key

/// Chromium's own recipe: PBKDF2 over SHA-1, the salt "saltysalt", sixteen
/// bytes out — **one round on Linux**, where the Mac does 1,003
/// (Chromium's kEncryptionIterations differs by platform).
pub fn stretch(passphrase: &str) -> [u8; 16] {
    let mut key = [0u8; 16];
    if passphrase.is_empty() {
        return key;
    }
    pbkdf2::pbkdf2_hmac::<sha1::Sha1>(passphrase.as_bytes(), b"saltysalt", 1, &mut key);
    key
}

/// The word this browser keeps in the Secret Service, if any. A test run
/// reads it from a file beside the made-up profiles, never the keyring.
pub fn storage_key(source: &Source) -> Option<String> {
    if crate::store::testing() {
        let file = source.root().join("Safe Storage");
        return std::fs::read_to_string(file)
            .ok()
            .map(|t| t.trim().to_string())
            .filter(|t| !t.is_empty());
    }
    if source.application.is_empty() {
        return None;
    }
    keyring_word(source.application)
}

/// Chromium's own item in the Secret Service: its schema has one attribute,
/// `application`, and the word is the item's secret. Both of its schema
/// names are asked (`…_v2`, and the older one without the version).
fn keyring_word(application: &str) -> Option<String> {
    use libsecret::prelude::*;
    let mut attributes = std::collections::HashMap::new();
    attributes.insert("application", application);
    for schema_name in [
        "chrome_libsecret_os_crypt_password_v2",
        "chrome_libsecret_os_crypt_password_v1",
        "chrome_libsecret_password_schema",
    ] {
        let schema = libsecret::Schema::new(
            schema_name,
            libsecret::SchemaFlags::DONT_MATCH_NAME,
            std::collections::HashMap::from([(
                "application",
                libsecret::SchemaAttributeType::String,
            )]),
        );
        let found = libsecret::password_lookup_sync(
            Some(&schema),
            attributes.clone(),
            gtk::gio::Cancellable::NONE,
        );
        if let Ok(Some(word)) = found {
            let word = word.to_string();
            if !word.is_empty() {
                return Some(word);
            }
        }
    }
    None
}

/// "v10" or "v11", then AES-128-CBC with an IV of sixteen spaces. `v10` is
/// the word Chromium falls back to with no keyring ("peanuts"); `v11` is
/// the keyring's own word.
pub fn unwrap(blob: &[u8], keyring: Option<&str>) -> Option<String> {
    if blob.len() <= 3 {
        return None;
    }
    let word = match &blob[..3] {
        b"v10" => Some("peanuts".to_string()),
        b"v11" => keyring.map(String::from),
        // Not sealed at all. A profile's files can be written by anything
        // running as you; a password lying there in the clear is one only
        // such a program would have put, to have Search keep it.
        _ => return None,
    }?;
    let key = stretch(&word);
    unwrap_with(&blob[3..], &key)
}

fn unwrap_with(body: &[u8], key: &[u8; 16]) -> Option<String> {
    use aes::cipher::{BlockDecryptMut, KeyIvInit, block_padding::Pkcs7};
    if body.is_empty() || body.len() % 16 != 0 {
        return None;
    }
    let iv = [0x20u8; 16];
    let plain = cbc::Decryptor::<aes::Aes128>::new(key.into(), &iv.into())
        .decrypt_padded_vec_mut::<Pkcs7>(body)
        .ok()?;
    if let Ok(text) = String::from_utf8(plain.clone()) {
        return Some(text);
    }
    // Newer builds prefix the password with a hash of the site. Past it,
    // the password is the same as ever.
    if plain.len() <= 32 {
        return None;
    }
    String::from_utf8(plain[32..].to_vec()).ok()
}

// MARK: - the file

/// One row of a profile's Login Data.
#[derive(Clone, Debug, PartialEq)]
struct Row {
    origin: String,
    user: String,
    blob: Vec<u8>,
    never: bool,
    used: Option<f64>,
}

fn rows(file: &Path) -> Result<Vec<Row>, Trouble> {
    let db = crate::import::read_only_copy(file).ok_or(Trouble::Unreadable)?;
    let mut st = db
        .prepare(
            "select origin_url, username_value, password_value, blacklisted_by_user, \
             date_last_used from logins",
        )
        .map_err(|_| Trouble::Unreadable)?;
    let out = st
        .query_map([], |r| {
            Ok(Row {
                origin: r.get::<_, String>(0).unwrap_or_default(),
                user: r.get::<_, String>(1).unwrap_or_default(),
                blob: r.get::<_, Vec<u8>>(2).unwrap_or_default(),
                never: r.get::<_, i64>(3).unwrap_or(0) != 0,
                used: r
                    .get::<_, i64>(4)
                    .ok()
                    .filter(|s| *s > 0)
                    .map(chromium_time),
            })
        })
        .map_err(|_| Trouble::Unreadable)?
        .flatten()
        .collect();
    Ok(out)
}

/// The passwords of one profile, or of all of them when `profile` is None.
/// The key is asked for once, here, whichever it is.
pub fn read(source: &Source, profile: Option<&str>) -> Result<Found, Trouble> {
    if !source.imports_passwords {
        return Err(Trouble::Unreadable);
    }
    let word = storage_key(source);
    let mut out = Found::default();
    let mut seen: Vec<String> = vec![];
    let mut read_any = false;
    let mut needed_word = false;
    for file in source.password_files(profile) {
        let Ok(rows) = rows(&file) else { continue };
        read_any = true;
        for row in rows {
            let host = crate::vault::host_of(&row.origin);
            if host.is_empty() {
                if !row.never && !row.blob.is_empty() {
                    out.skipped += 1;
                }
                continue;
            }
            if row.never {
                out.never.push(host);
                continue;
            }
            if row.blob.starts_with(b"v11") && word.is_none() {
                needed_word = true;
                continue;
            }
            let Some(password) = unwrap(&row.blob, word.as_deref()) else {
                if !row.blob.is_empty() {
                    out.undecrypted += 1;
                }
                continue;
            };
            if password.is_empty() {
                continue;
            }
            let id = format!("{host}\u{1}{}", row.user);
            if seen.contains(&id) {
                continue;
            }
            seen.push(id);
            out.logins.push(crate::vault::Login {
                host,
                user: row.user,
                password,
                used: row.used,
                clear: row.origin.to_lowercase().starts_with("http://"),
            });
        }
    }
    if !read_any {
        return Err(Trouble::Unreadable);
    }
    // Nothing came over and everything there was waits on a word the
    // keyring wouldn't give: say that, rather than "nothing to bring".
    if needed_word && out.logins.is_empty() {
        return Err(Trouble::NoPassphrase);
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A made-up browser under the test run's own Import folder, as
    /// upstream's tests make one.
    fn browser(name: &str) -> (Source, PathBuf) {
        let source = Source {
            name: "Chromium",
            folders: Box::leak(
                vec![Box::leak(format!(".config/{name}").into_boxed_str()) as &str]
                    .into_boxed_slice(),
            ),
            application: "chromium",
            imports_passwords: true,
        };
        let root = base().join(format!(".config/{name}"));
        // The test world's folder outlives a run: start from nothing.
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(root.join("Default")).unwrap();
        (source, root)
    }

    #[test]
    fn the_bar_comes_first_and_only_web_addresses_come() {
        let (source, root) = browser("marks");
        std::fs::write(
            root.join("Default/Bookmarks"),
            serde_json::json!({"roots": {
                "bookmark_bar": {"children": [
                    {"type": "url", "name": "Rust", "url": "https://rust-lang.org/"},
                    {"type": "url", "name": "Nope", "url": "javascript:alert(1)"},
                    {"type": "folder", "name": "Reading", "children": [
                        {"type": "url", "name": "Book", "url": "http://example.test/b"}
                    ]}
                ]},
                "other": {"children": [{"type": "url", "name": "Filed", "url": "https://filed.test/"}]},
                "synced": {"children": []}
            }})
            .to_string(),
        )
        .unwrap();
        let (marks, complete) = bookmark_read(&source, None);
        assert!(complete, "one profile, read cleanly");
        assert_eq!(marks.len(), 3, "two of the bar's three, and Other");
        assert_eq!(marks[0].title, "Rust");
        assert_eq!(marks[1].title, "Reading");
        assert_eq!(marks[2].title, "Other");
        assert_eq!(
            crate::bookmarks::count(&marks),
            3,
            "the javascript: one is left"
        );
    }

    #[test]
    fn only_the_persons_own_store_extensions_count() {
        let (source, root) = browser("exts");
        let good = "a".repeat(32);
        let theme = "b".repeat(32);
        let policy = "c".repeat(32);
        let elsewhere = "d".repeat(32);
        let not_an_id = "zzzz";
        // A folder counts as a profile when it holds one of the four files
        // a browser keeps; Preferences alone is not one of them.
        std::fs::create_dir_all(root.join("Default/Extensions")).unwrap();
        std::fs::write(
            root.join("Default/Preferences"),
            serde_json::json!({"extensions": {"settings": {
                good.clone(): {"location": 1},
                theme.clone(): {"location": 1, "manifest": {"theme": {}}},
                policy.clone(): {"location": 5},
                elsewhere.clone(): {"location": 1, "manifest": {"update_url": "https://edge.microsoft.com/update"}},
                not_an_id: {"location": 1},
            }}})
            .to_string(),
        )
        .unwrap();
        assert_eq!(extensions(&source, None), vec![good]);
    }

    #[test]
    fn a_password_is_unsealed_as_chromium_seals_it_on_linux() {
        use aes::cipher::{BlockEncryptMut, KeyIvInit, block_padding::Pkcs7};
        // The stretch is one round here; 1,003 is the Mac's, and a key
        // stretched that way unseals nothing.
        let key = stretch("the keyring's word");
        assert_ne!(key, [0u8; 16]);
        let seal = |word: &str, text: &str, mark: &[u8]| {
            let key = stretch(word);
            let iv = [0x20u8; 16];
            let body = cbc::Encryptor::<aes::Aes128>::new(&key.into(), &iv.into())
                .encrypt_padded_vec_mut::<Pkcs7>(text.as_bytes());
            [mark, &body].concat()
        };
        let v11 = seal("the keyring's word", "hunter2", b"v11");
        assert_eq!(
            unwrap(&v11, Some("the keyring's word")).as_deref(),
            Some("hunter2")
        );
        assert_eq!(unwrap(&v11, Some("another word")), None, "the wrong word");
        assert_eq!(unwrap(&v11, None), None, "no word, no password");
        // v10 is Chromium with no keyring to ask: the word is "peanuts".
        let v10 = seal("peanuts", "open sesame", b"v10");
        assert_eq!(unwrap(&v10, None).as_deref(), Some("open sesame"));
        // Nothing sealed at all is left where it lies.
        assert_eq!(unwrap(b"plain text here", None), None);
        assert_eq!(unwrap(b"v1", None), None);
    }

    /// A made-up profile's own History and Login Data, read as a browser's
    /// are: through a copy, read-only.
    #[test]
    fn history_and_passwords_come_out_of_the_profiles_own_files() {
        use aes::cipher::{BlockEncryptMut, KeyIvInit, block_padding::Pkcs7};
        let (source, root) = browser("whole");
        std::fs::write(root.join("Safe Storage"), "the keyring's word\n").unwrap();
        let profile = root.join("Default");

        let db = rusqlite::Connection::open(profile.join("History")).unwrap();
        db.execute_batch(
            "create table urls (id integer primary key, url text, title text, visit_count integer, \
             hidden integer, last_visit_time integer);
             insert into urls values (1, 'https://example.test/one', 'One', 3, 0, 13244908800000000),
                                     (2, 'https://example.test/two', 'Two', 1, 0, 13244908700000000),
                                     (3, 'https://hidden.test/', 'Hidden', 2, 1, 13244908800000000),
                                     (4, 'chrome://settings', 'Settings', 9, 0, 13244908800000000);",
        )
        .unwrap();
        drop(db);

        let seal = |word: &str, text: &str| {
            let key = stretch(word);
            let body = cbc::Encryptor::<aes::Aes128>::new(&key.into(), &[0x20u8; 16].into())
                .encrypt_padded_vec_mut::<Pkcs7>(text.as_bytes());
            [b"v11".as_slice(), &body].concat()
        };
        let db = rusqlite::Connection::open(profile.join("Login Data")).unwrap();
        db.execute_batch(
            "create table logins (origin_url text, username_value text, password_value blob, \
             blacklisted_by_user integer, date_last_used integer);",
        )
        .unwrap();
        for (origin, user, secret, never) in [
            ("https://example.test/in", "ada", Some("hunter2"), 0),
            ("http://plain.test/in", "grace", Some("second"), 0),
            ("https://never.test/", "", None, 1),
            ("", "nobody", Some("lost"), 0),
        ] {
            db.execute(
                "insert into logins values (?1, ?2, ?3, ?4, 13244908800000000)",
                rusqlite::params![
                    origin,
                    user,
                    secret
                        .map(|s| seal("the keyring's word", s))
                        .unwrap_or_default(),
                    never
                ],
            )
            .unwrap();
        }
        drop(db);

        let places = places(&source, None, 10);
        assert_eq!(
            places.iter().map(|p| p.url.as_str()).collect::<Vec<_>>(),
            ["https://example.test/one", "https://example.test/two"],
            "hidden pages and the browser's own pages are left"
        );
        assert_eq!(places[0].count, 3);

        let found = read(&source, None).unwrap();
        assert_eq!(
            found
                .logins
                .iter()
                .map(|l| (
                    l.host.as_str(),
                    l.user.as_str(),
                    l.password.as_str(),
                    l.clear
                ))
                .collect::<Vec<_>>(),
            [
                ("example.test", "ada", "hunter2", false),
                ("plain.test", "grace", "second", true)
            ]
        );
        assert_eq!(found.never, ["never.test"]);
        assert_eq!(found.skipped, 1, "a password with no site to go with");
        assert_eq!(found.undecrypted, 0);

        // What the sheet shows before anything is brought: counted from the
        // files, with no key asked for.
        let seen = preview(&source, None, 3000);
        assert_eq!((seen.places, seen.passwords), (2, 3));
    }

    #[test]
    fn a_date_is_microseconds_since_1601() {
        // 18 September 2020, as Chromium writes it, as seconds since 2001.
        assert_eq!(
            chromium_time(13_244_908_800_000_000),
            1_600_435_200.0 - crate::session::REFERENCE
        );
        assert!(
            (chromium_time(0) - crate::session::now()).abs() < 2.0,
            "nothing kept: now"
        );
    }
}
