//! Port of Store.swift.
//!
//! Where everything this browser keeps is kept.
//!
//! One place, and one rule: a run started for testing never touches the folder
//! or the settings of the browser somebody is actually using. Sharing them once
//! cost a person their pinned tabs, which is not a mistake worth being able to
//! make twice.
//!
//! On Linux: data in `$XDG_DATA_HOME/search` (or `search (<world>)`), settings
//! in `$XDG_CONFIG_HOME/search/settings.json` — the stand-in for UserDefaults.

use serde_json::{Map, Value};
use std::cell::Cell;
use std::collections::HashMap;
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Sender, channel};
use std::sync::{Mutex, OnceLock};

/// A run is a test run if it says so (`SEARCH_PROBE`), or if it is run
/// straight out of the build folder rather than from an installed app.
pub fn testing() -> bool {
    std::env::var_os("SEARCH_PROBE").is_some() || from_build_folder()
}

fn from_build_folder() -> bool {
    static V: OnceLock<bool> = OnceLock::new();
    *V.get_or_init(|| {
        std::env::current_exe()
            .map(|p| p.to_string_lossy().contains("/target/"))
            .unwrap_or(false)
    })
}

/// Which test world a test run lives in. Nil for the browser somebody is using.
pub fn world() -> Option<String> {
    static W: OnceLock<Option<String>> = OnceLock::new();
    W.get_or_init(|| world_for(testing(), std::env::var("SEARCH_PROBE").ok().as_deref()))
        .clone()
}

pub fn world_for(testing: bool, asked: Option<&str>) -> Option<String> {
    if !testing {
        return None;
    }
    let asked: String = asked
        .unwrap_or("")
        .to_lowercase()
        .chars()
        .filter(|c| (c.is_ascii() && c.is_ascii_alphanumeric()) || *c == '-')
        .collect();
    Some(if asked.is_empty() || asked == "1" || asked == "test" {
        "test".into()
    } else {
        asked
    })
}

/// A test run there to be weighed and timed rather than driven.
pub fn measuring() -> bool {
    testing() && std::env::var_os("SEARCH_MEASURE").is_some()
}

/// The fixed identifier of a test world's WebKit stores: 1 for websites,
/// 2 for extensions (FNV-1a of the world's name, as upstream).
pub fn probe_store(world: Option<&str>, kind: u32) -> String {
    let mut hash: u32 = 0;
    if let Some(w) = world.filter(|w| *w != "test") {
        hash = 2_166_136_261;
        for b in w.bytes() {
            hash = (hash ^ b as u32).wrapping_mul(16_777_619);
        }
    }
    format!(
        "5E4C{:04X}-{:04X}-4000-8000-{:012X}",
        hash >> 16,
        hash & 0xFFFF,
        kind
    )
}

fn xdg(var: &str, fallback: &str) -> PathBuf {
    std::env::var_os(var)
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .unwrap_or_else(|| {
            PathBuf::from(std::env::var_os("HOME").unwrap_or_default()).join(fallback)
        })
}

fn world_dir_name() -> String {
    world()
        .map(|w| format!("search ({w})"))
        .unwrap_or_else(|| "search".into())
}

/// Where the session, pins, history and the rest live.
pub fn folder() -> PathBuf {
    static F: OnceLock<PathBuf> = OnceLock::new();
    F.get_or_init(|| xdg("XDG_DATA_HOME", ".local/share").join(world_dir_name()))
        .clone()
}

/// WebKit's own data (cookies, caches, local storage) for websites.
pub fn websites_folder() -> PathBuf {
    folder().join("WebKit")
}

pub fn cache_folder() -> PathBuf {
    xdg("XDG_CACHE_HOME", ".cache").join(world_dir_name())
}

pub fn file(name: &str) -> PathBuf {
    folder().join(name)
}

/// A file that didn't decode is set aside rather than overwritten the next
/// time something is saved over it.
pub fn quarantine(file: &Path) {
    if !file.exists() {
        return;
    }
    let stamp = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let stem = file
        .file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_default();
    let aside = file.with_file_name(format!("{stem}.unreadable-{stamp}.json"));
    let _ = std::fs::rename(file, aside);
}

/// Reads a JSON file into `T`; a file that exists but doesn't decode is
/// quarantined and `None` comes back.
pub fn read_json<T: serde::de::DeserializeOwned>(file: &Path) -> Option<T> {
    let data = std::fs::read(file).ok()?;
    match serde_json::from_slice(&data) {
        Ok(v) => Some(v),
        Err(_) => {
            quarantine(file);
            None
        }
    }
}

// MARK: - Settings (UserDefaults)

/// Settings live apart too: a test that changes what the tabs wear or where
/// the tabs go must not change yours. A flat JSON object, written whole on
/// each change through `Disk`, read once at launch.
pub struct Settings {
    path: PathBuf,
    values: Mutex<Map<String, Value>>,
}

impl Settings {
    pub fn at(path: PathBuf) -> Settings {
        let values = std::fs::read(&path)
            .ok()
            .and_then(|d| serde_json::from_slice::<Map<String, Value>>(&d).ok())
            .unwrap_or_default();
        Settings {
            path,
            values: Mutex::new(values),
        }
    }

    pub fn object(&self, key: &str) -> Option<Value> {
        self.values.lock().unwrap().get(key).cloned()
    }
    pub fn bool(&self, key: &str) -> bool {
        self.object(key).and_then(|v| v.as_bool()).unwrap_or(false)
    }
    pub fn bool_or(&self, key: &str, default: bool) -> bool {
        self.object(key)
            .and_then(|v| v.as_bool())
            .unwrap_or(default)
    }
    pub fn integer(&self, key: &str) -> i64 {
        self.object(key).and_then(|v| v.as_i64()).unwrap_or(0)
    }
    pub fn double(&self, key: &str) -> f64 {
        self.object(key).and_then(|v| v.as_f64()).unwrap_or(0.0)
    }
    pub fn string(&self, key: &str) -> Option<String> {
        self.object(key).and_then(|v| v.as_str().map(String::from))
    }
    pub fn strings(&self, key: &str) -> Vec<String> {
        self.object(key)
            .and_then(|v| v.as_array().cloned())
            .unwrap_or_default()
            .into_iter()
            .filter_map(|v| v.as_str().map(String::from))
            .collect()
    }
    pub fn get<T: serde::de::DeserializeOwned>(&self, key: &str) -> Option<T> {
        self.object(key)
            .and_then(|v| serde_json::from_value(v).ok())
    }

    pub fn set(&self, key: &str, value: impl Into<Value>) {
        let value = value.into();
        let mut v = self.values.lock().unwrap();
        if v.get(key) == Some(&value) {
            return;
        }
        v.insert(key.to_string(), value);
        drop(v);
        self.save();
    }
    pub fn set_codable<T: serde::Serialize>(&self, key: &str, value: &T) {
        if let Ok(v) = serde_json::to_value(value) {
            self.set(key, v);
        }
    }
    pub fn remove(&self, key: &str) {
        if self.values.lock().unwrap().remove(key).is_some() {
            self.save();
        }
    }
    pub fn keys(&self) -> Vec<String> {
        self.values.lock().unwrap().keys().cloned().collect()
    }

    fn save(&self) {
        let snapshot = Value::Object(self.values.lock().unwrap().clone());
        Disk::write(self.path.clone(), false, move || {
            serde_json::to_vec_pretty(&snapshot).ok()
        });
    }

    /// Everything written now, for the way out.
    pub fn flush(&self) {
        let snapshot = Value::Object(self.values.lock().unwrap().clone());
        Disk::write(self.path.clone(), true, move || {
            serde_json::to_vec_pretty(&snapshot).ok()
        });
    }
}

pub fn settings() -> &'static Settings {
    static S: OnceLock<Settings> = OnceLock::new();
    S.get_or_init(|| {
        let dir = xdg("XDG_CONFIG_HOME", ".config").join(world_dir_name());
        Settings::at(dir.join("settings.json"))
    })
}

// MARK: - Disk

/// Files written in the background, one at a time and the newest last.
///
/// Every write joins one serial queue, and a write that a newer one of the
/// same file has overtaken is dropped, including when the newer one was
/// written at once on the way out.
pub struct Disk;

type Job = Box<dyn FnOnce() + Send>;

struct DiskState {
    newest: HashMap<PathBuf, u64>,
    count: u64,
}

fn disk_state() -> &'static Mutex<DiskState> {
    static S: OnceLock<Mutex<DiskState>> = OnceLock::new();
    S.get_or_init(|| {
        Mutex::new(DiskState {
            newest: HashMap::new(),
            count: 0,
        })
    })
}

fn disk_queue() -> &'static Mutex<Sender<Job>> {
    static Q: OnceLock<Mutex<Sender<Job>>> = OnceLock::new();
    Q.get_or_init(|| {
        let (tx, rx) = channel::<Job>();
        std::thread::Builder::new()
            .name("search.disk".into())
            .spawn(move || {
                for job in rx {
                    job();
                }
            })
            .expect("disk thread");
        Mutex::new(tx)
    })
}

thread_local! {
    /// Set while the last writes of a closing window are made.
    static LEAVING: Cell<bool> = const { Cell::new(false) };
}

fn write_current(file: &Path, turn: u64, data: &[u8], durable: bool) -> io::Result<()> {
    let folder = file.parent().unwrap_or_else(|| Path::new("."));
    std::fs::create_dir_all(folder)?;
    let name = file.file_name().unwrap_or_default().to_string_lossy();
    let aside = folder.join(format!(".{name}.{}.{turn}.writing", std::process::id()));
    let mut writer = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&aside)?;
    let result: io::Result<bool> = (|| {
        writer.write_all(data)?;
        if durable {
            writer.sync_all()?;
        }
        drop(writer);
        let state = disk_state().lock().unwrap();
        if state.newest.get(file) != Some(&turn) {
            return Ok(false);
        }
        std::fs::rename(&aside, file)?;
        Ok(true)
    })();
    if !matches!(result, Ok(true)) {
        let _ = std::fs::remove_file(&aside);
    }
    if result? && durable {
        std::fs::File::open(folder)?.sync_all()?;
    }
    Ok(())
}

impl Disk {
    /// `encode` runs where the write does. `now` writes on the calling thread.
    pub fn write(
        file: PathBuf,
        now: bool,
        encode: impl FnOnce() -> Option<Vec<u8>> + Send + 'static,
    ) {
        let turn = {
            let mut s = disk_state().lock().unwrap();
            s.count += 1;
            let t = s.count;
            s.newest.insert(file.clone(), t);
            t
        };
        // Synced on the way out only: `now` is also every pin moved and tab
        // closed, and waiting for the disk there would hold the window.
        let durable = LEAVING.get();
        let put = move || {
            let current = disk_state().lock().unwrap().newest.get(&file) == Some(&turn);
            if !current {
                return;
            }
            let Some(data) = encode() else { return };
            if let Err(error) = write_current(&file, turn, &data, durable) {
                eprintln!("Search could not save {}: {error}", file.display());
            }
        };
        if now {
            put();
        } else {
            let _ = disk_queue().lock().unwrap().send(Box::new(put));
        }
    }

    /// What `work` writes is on the disk itself, not only handed to the
    /// system, by the time the queue is drained.
    pub fn on_the_way_out(work: impl FnOnce()) {
        LEAVING.set(true);
        work();
        LEAVING.set(false);
    }

    /// The file gone, after any write of it already asked for.
    pub fn remove(file: PathBuf) {
        let turn = {
            let mut s = disk_state().lock().unwrap();
            s.count += 1;
            let t = s.count;
            s.newest.insert(file.clone(), t);
            t
        };
        let _ = disk_queue().lock().unwrap().send(Box::new(move || {
            let s = disk_state().lock().unwrap();
            if s.newest.get(&file) == Some(&turn) {
                let _ = std::fs::remove_file(&file);
            }
        }));
    }

    /// Everything asked for so far, written — for the way out.
    pub fn drain() {
        let (tx, rx) = channel();
        let _ = disk_queue().lock().unwrap().send(Box::new(move || {
            let _ = tx.send(());
        }));
        let _ = rx.recv();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn worlds() {
        assert_eq!(world_for(false, Some("x")), None);
        assert_eq!(world_for(true, None).as_deref(), Some("test"));
        assert_eq!(world_for(true, Some("1")).as_deref(), Some("test"));
        assert_eq!(
            world_for(true, Some("Bench Run!")).as_deref(),
            Some("benchrun")
        );
    }

    #[test]
    fn probe_store_ids() {
        assert_eq!(
            probe_store(Some("test"), 1),
            "5E4C0000-0000-4000-8000-000000000001"
        );
        assert_eq!(probe_store(None, 2), "5E4C0000-0000-4000-8000-000000000002");
        assert_ne!(probe_store(Some("bench"), 1), probe_store(Some("test"), 1));
    }

    #[test]
    fn newest_write_wins() {
        let dir = std::env::temp_dir().join(format!("disk-{}", std::process::id()));
        let f = dir.join("a.json");
        Disk::write(f.clone(), false, || Some(b"old".to_vec()));
        Disk::write(f.clone(), true, || Some(b"new".to_vec()));
        Disk::drain();
        assert_eq!(std::fs::read(&f).unwrap(), b"new");
        Disk::remove(f.clone());
        Disk::drain();
        assert!(!f.exists());
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn synced_only_on_the_way_out() {
        let dir = std::env::temp_dir().join(format!("leave-{}", std::process::id()));
        let f = dir.join("a.json");
        assert!(!LEAVING.get());
        Disk::on_the_way_out(|| {
            assert!(LEAVING.get());
            Disk::write(f.clone(), false, || Some(b"queued".to_vec()));
            Disk::write(f.clone(), true, || Some(b"last".to_vec()));
        });
        assert!(!LEAVING.get(), "an ordinary save doesn't wait for the disk");
        Disk::drain();
        assert_eq!(std::fs::read(&f).unwrap(), b"last");
        let left = std::fs::read_dir(&dir).unwrap().count();
        assert_eq!(left, 1, "no .writing file left behind");
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn settings_round_trip_and_quarantine() {
        let dir = std::env::temp_dir().join(format!("set-{}", std::process::id()));
        let p = dir.join("settings.json");
        let s = Settings::at(p.clone());
        s.set("look", "dark");
        s.set("sidebar", true);
        s.flush();
        Disk::drain();
        let t = Settings::at(p.clone());
        assert_eq!(t.string("look").as_deref(), Some("dark"));
        assert!(t.bool("sidebar"));
        assert!(t.bool_or("missing", true));
        let bad = dir.join("history.json");
        std::fs::write(&bad, b"{nope").unwrap();
        assert!(read_json::<Value>(&bad).is_none());
        assert!(!bad.exists());
        std::fs::remove_dir_all(&dir).ok();
    }
}
