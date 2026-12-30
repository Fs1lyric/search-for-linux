//! chrome.storage, which WebKit keeps for an extension: `local` and `sync` on
//! disk beside its package, `session` only while it runs, `managed` read-only
//! and empty here. One file per area, written as JSON, as WebKit's own store
//! does — and a test run keeps its own (store::probe_store).

use serde_json::{Map, Value};
use std::cell::RefCell;
use std::collections::HashMap;
use std::path::PathBuf;

/// Chrome's limits, which extensions read off the API and some check.
pub const LOCAL_QUOTA: u64 = 10 * 1024 * 1024;
pub const SYNC_QUOTA: u64 = 102_400;
pub const SYNC_QUOTA_PER_ITEM: u64 = 8_192;
pub const SYNC_MAX_ITEMS: u64 = 512;
pub const SESSION_QUOTA: u64 = 10 * 1024 * 1024;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Area {
    Local,
    Sync,
    Session,
    Managed,
}

impl Area {
    pub fn named(name: &str) -> Option<Area> {
        match name {
            "local" => Some(Area::Local),
            "sync" => Some(Area::Sync),
            "session" => Some(Area::Session),
            "managed" => Some(Area::Managed),
            _ => None,
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Area::Local => "local",
            Area::Sync => "sync",
            Area::Session => "session",
            Area::Managed => "managed",
        }
    }

    pub fn quota(self) -> u64 {
        match self {
            Area::Local => LOCAL_QUOTA,
            Area::Sync => SYNC_QUOTA,
            Area::Session => SESSION_QUOTA,
            Area::Managed => 0,
        }
    }

    fn on_disk(self) -> bool {
        matches!(self, Area::Local | Area::Sync)
    }
}

thread_local! {
    /// What is loaded now, by extension id and area.
    static KEPT: RefCell<HashMap<(String, Area), Map<String, Value>>> = RefCell::new(HashMap::new());
}

/// Where an extension's storage lives: its own folder under the store, so
/// removing it takes the storage with it (Extensions.forgetData).
pub fn folder(id: &str) -> PathBuf {
    crate::store::folder().join("ExtensionStorage").join(id)
}

fn file(id: &str, area: Area) -> PathBuf {
    folder(id).join(format!("{}.json", area.name()))
}

/// Access controls are extension preferences, separate from stored values.
/// An unreadable or malformed preference must not silently reopen an area.
pub fn read_access_levels(id: &str) -> Result<HashMap<Area, bool>, String> {
    let path = folder(id).join("access-levels.json");
    let data = match std::fs::read(path) {
        Ok(data) => data,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(HashMap::new()),
        Err(e) => return Err(e.to_string()),
    };
    let values: HashMap<String, bool> = serde_json::from_slice(&data).map_err(|e| e.to_string())?;
    values
        .into_iter()
        .map(|(name, open)| {
            Area::named(&name)
                .map(|area| (area, open))
                .ok_or_else(|| format!("Unknown storage area: {name}"))
        })
        .collect()
}

/// Commit before acknowledging the API call, including on process restart.
pub fn write_access_levels(id: &str, levels: &HashMap<Area, bool>) -> Result<(), String> {
    use std::io::Write;
    use std::sync::atomic::{AtomicU64, Ordering};
    static SERIAL: AtomicU64 = AtomicU64::new(0);
    let dir = folder(id);
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let values: HashMap<&str, bool> = levels
        .iter()
        .map(|(area, open)| (area.name(), *open))
        .collect();
    let bytes = serde_json::to_vec(&values).map_err(|e| e.to_string())?;
    let temp = dir.join(format!(
        ".access-levels.{}.{}.tmp",
        std::process::id(),
        SERIAL.fetch_add(1, Ordering::Relaxed)
    ));
    let result = (|| -> std::io::Result<()> {
        let mut file = std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&temp)?;
        file.write_all(&bytes)?;
        file.sync_all()?;
        std::fs::rename(&temp, dir.join("access-levels.json"))?;
        std::fs::File::open(&dir)?.sync_all()?;
        Ok(())
    })();
    if result.is_err() {
        let _ = std::fs::remove_file(temp);
    }
    result.map_err(|e| e.to_string())
}

fn load(id: &str, area: Area) -> Map<String, Value> {
    if !area.on_disk() {
        return Map::new();
    }
    std::fs::read(file(id, area))
        .ok()
        .and_then(|data| serde_json::from_slice::<Value>(&data).ok())
        .and_then(|v| v.as_object().cloned())
        .unwrap_or_default()
}

fn with<T>(id: &str, area: Area, f: impl FnOnce(&mut Map<String, Value>) -> T) -> T {
    KEPT.with(|kept| {
        let mut kept = kept.borrow_mut();
        let entry = kept
            .entry((id.to_string(), area))
            .or_insert_with(|| load(id, area));
        f(entry)
    })
}

fn save(id: &str, area: Area) {
    if !area.on_disk() {
        return;
    }
    let values = with(id, area, |v| Value::Object(v.clone()));
    let path = file(id, area);
    let _ = std::fs::create_dir_all(folder(id));
    crate::store::Disk::write(path, false, move || serde_json::to_vec(&values).ok());
}

/// `keys` as chrome.storage.get takes them: nothing for everything, a name,
/// a list of names, or an object of names with their defaults.
pub fn get(id: &str, area: Area, keys: Option<&Value>) -> Map<String, Value> {
    with(id, area, |store| match keys {
        None | Some(Value::Null) => store.clone(),
        Some(Value::String(k)) => one(store, k, None),
        Some(Value::Array(list)) => {
            let mut out = Map::new();
            for k in list.iter().filter_map(Value::as_str) {
                out.extend(one(store, k, None));
            }
            out
        }
        Some(Value::Object(defaults)) => {
            let mut out = Map::new();
            for (k, default) in defaults {
                out.extend(one(store, k, Some(default)));
            }
            out
        }
        _ => Map::new(),
    })
}

fn one(store: &Map<String, Value>, key: &str, default: Option<&Value>) -> Map<String, Value> {
    let mut out = Map::new();
    match (store.get(key), default) {
        (Some(v), _) => {
            out.insert(key.to_string(), v.clone());
        }
        (None, Some(d)) => {
            out.insert(key.to_string(), d.clone());
        }
        (None, None) => {}
    }
    out
}

/// What changed, as storage.onChanged describes it: {key: {oldValue, newValue}}.
pub type Changes = Map<String, Value>;

fn change(old: Option<&Value>, new: Option<&Value>) -> Value {
    let mut m = Map::new();
    if let Some(old) = old {
        m.insert("oldValue".into(), old.clone());
    }
    if let Some(new) = new {
        m.insert("newValue".into(), new.clone());
    }
    Value::Object(m)
}

pub fn set(id: &str, area: Area, values: &Map<String, Value>) -> Result<Changes, String> {
    if area == Area::Managed {
        return Err("This is a read-only store.".into());
    }
    let changes = with(id, area, |store| {
        let mut changes = Map::new();
        for (k, v) in values {
            let old = store.get(k).cloned();
            if old.as_ref() == Some(v) {
                continue;
            }
            changes.insert(k.clone(), change(old.as_ref(), Some(v)));
            store.insert(k.clone(), v.clone());
        }
        changes
    });
    let used = bytes_in_use(id, area, None);
    if used > area.quota() {
        // Put back what went over, as Chrome refuses the whole write.
        with(id, area, |store| {
            for (k, c) in &changes {
                match c.get("oldValue") {
                    Some(old) => {
                        store.insert(k.clone(), old.clone());
                    }
                    None => {
                        store.remove(k);
                    }
                }
            }
        });
        return Err(format!(
            "QUOTA_BYTES quota exceeded ({} of {})",
            used,
            area.quota()
        ));
    }
    if !changes.is_empty() {
        save(id, area);
    }
    Ok(changes)
}

pub fn remove(id: &str, area: Area, keys: &[String]) -> Result<Changes, String> {
    if area == Area::Managed {
        return Err("This is a read-only store.".into());
    }
    let changes = with(id, area, |store| {
        let mut changes = Map::new();
        for k in keys {
            if let Some(old) = store.remove(k) {
                changes.insert(k.clone(), change(Some(&old), None));
            }
        }
        changes
    });
    if !changes.is_empty() {
        save(id, area);
    }
    Ok(changes)
}

pub fn clear(id: &str, area: Area) -> Result<Changes, String> {
    if area == Area::Managed {
        return Err("This is a read-only store.".into());
    }
    let changes = with(id, area, |store| {
        let mut changes = Map::new();
        for (k, old) in store.iter() {
            changes.insert(k.clone(), change(Some(old), None));
        }
        store.clear();
        changes
    });
    if !changes.is_empty() {
        save(id, area);
    }
    Ok(changes)
}

/// getBytesInUse: each key and its JSON, as Chrome counts them.
pub fn bytes_in_use(id: &str, area: Area, keys: Option<&[String]>) -> u64 {
    with(id, area, |store| {
        store
            .iter()
            .filter(|(k, _)| keys.is_none_or(|list| list.contains(k)))
            .map(|(k, v)| (k.len() + serde_json::to_string(v).map(|s| s.len()).unwrap_or(0)) as u64)
            .sum()
    })
}

/// Everything this extension kept, gone with it.
pub fn forget(id: &str) {
    KEPT.with(|kept| kept.borrow_mut().retain(|(k, _), _| k != id));
    let _ = std::fs::remove_dir_all(folder(id));
}

/// Its session area alone, dropped when it reloads.
pub fn forget_session(id: &str) {
    KEPT.with(|kept| {
        kept.borrow_mut().remove(&(id.to_string(), Area::Session));
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn map(v: Value) -> Map<String, Value> {
        v.as_object().cloned().unwrap()
    }

    #[test]
    fn session_values_come_and_go_without_disk() {
        let id = format!("test-{}", crate::ids::uuid());
        set(&id, Area::Session, &map(json!({"a": 1, "b": "two"}))).unwrap();
        assert_eq!(
            get(&id, Area::Session, None),
            map(json!({"a": 1, "b": "two"}))
        );
        assert_eq!(
            get(&id, Area::Session, Some(&json!("a"))),
            map(json!({"a": 1}))
        );
        assert_eq!(
            get(&id, Area::Session, Some(&json!({"c": 3}))),
            map(json!({"c": 3}))
        );
        let changes = set(&id, Area::Session, &map(json!({"a": 2}))).unwrap();
        assert_eq!(changes, map(json!({"a": {"oldValue": 1, "newValue": 2}})));
        assert!(
            set(&id, Area::Session, &map(json!({"a": 2})))
                .unwrap()
                .is_empty(),
            "nothing changed"
        );
        let gone = remove(&id, Area::Session, &["a".into()]).unwrap();
        assert_eq!(gone, map(json!({"a": {"oldValue": 2}})));
        assert!(!file(&id, Area::Session).exists());
        forget(&id);
        assert!(get(&id, Area::Session, None).is_empty());
    }

    #[test]
    fn a_write_over_the_quota_is_refused_whole() {
        let id = format!("test-{}", crate::ids::uuid());
        let big = "x".repeat(SYNC_QUOTA as usize);
        let refused = set(&id, Area::Sync, &map(json!({"big": big})));
        assert!(refused.is_err(), "{refused:?}");
        assert!(get(&id, Area::Sync, None).is_empty());
        forget(&id);
    }

    #[test]
    fn managed_is_read_only() {
        let id = format!("test-{}", crate::ids::uuid());
        assert!(set(&id, Area::Managed, &map(json!({"a": 1}))).is_err());
        assert!(clear(&id, Area::Managed).is_err());
        assert!(get(&id, Area::Managed, None).is_empty());
    }
}
