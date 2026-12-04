//! Port of ImportGeckoTabs.swift: the tabs a Firefox, Zen or other Gecko
//! browser has open, and its tab groups, from its session store — each
//! normal window's tabs in order, a tab's page the entry it was on, groups
//! by name and whether they were folded — into the same snapshot Chromium's
//! are read into (import_session.rs), and brought in the same way.
//!
//! Nothing here is the Mac's: the session store is the same file on every
//! platform. Only where it lives differs, and `import.rs`'s sources already
//! say that.

use crate::import_session::{Group, Snapshot, Tab, Token, titled};
use serde_json::Value;
use std::path::Path;

/// Every normal window's tabs. `leaving_pins` leaves pinned tabs and
/// Essentials behind, for Zen, whose pins come with its spaces.
pub fn read(top: &Value, leaving_pins: bool, salt: &str) -> Snapshot {
    let mut snapshot = Snapshot::default();
    let mut unnamed = 0;
    let array = |v: Option<&Value>| -> Vec<Value> {
        v.and_then(|a| a.as_array()).cloned().unwrap_or_default()
    };
    // The windows open; with none, the last one closed. A browser can stay
    // open with its last window closed, and its session store then holds
    // that window only among the closed ones.
    let mut windows: Vec<Value> = array(top.get("windows"))
        .into_iter()
        .filter(normal)
        .collect();
    if !windows.iter().any(|w| !array(w.get("tabs")).is_empty())
        && let Some(last) = array(top.get("_closedWindows")).into_iter().find(normal)
    {
        windows = vec![last];
    }

    for (number, window) in windows.iter().enumerate() {
        for raw in array(window.get("spaces")) {
            let Some(id) = raw.get("uuid").and_then(|u| u.as_str()) else {
                continue;
            };
            if snapshot.space_names.contains_key(id) {
                continue;
            }
            let name = raw
                .get("name")
                .and_then(|n| n.as_str())
                .map(str::trim)
                .filter(|n| !n.is_empty())
                .unwrap_or("Space");
            snapshot
                .space_names
                .insert(id.to_string(), name.to_string());
        }
        // Zen's folders and split views are groups too; a folder's tabs are
        // pinned, and a split view's are tabs side by side, not a group
        // anyone named.
        let mut groups: Vec<(String, Group)> = vec![];
        for raw in array(window.get("groups")) {
            let Some(id) = raw.get("id").and_then(|i| i.as_str()) else {
                continue;
            };
            if raw.get("splitView").and_then(|s| s.as_bool()) == Some(true) {
                continue;
            }
            groups.push((
                id.to_string(),
                Group {
                    title: raw
                        .get("name")
                        .and_then(|n| n.as_str())
                        .unwrap_or("")
                        .to_string(),
                    collapsed: raw
                        .get("collapsed")
                        .and_then(|c| c.as_bool())
                        .unwrap_or(false),
                },
            ));
        }

        let mut tabs: Vec<Tab> = vec![];
        for tab in array(window.get("tabs")) {
            let pinned = tab.get("pinned").and_then(|p| p.as_bool()) == Some(true)
                || essential(tab.get("zenEssential"));
            if leaving_pins && pinned {
                continue;
            }
            if tab.get("zenIsGlance").and_then(|g| g.as_bool()) == Some(true)
                || tab.get("zenIsEmpty").and_then(|g| g.as_bool()) == Some(true)
            {
                continue;
            }
            let entries = array(tab.get("entries"));
            if entries.is_empty() {
                continue;
            }
            let at = match tab.get("index").and_then(|i| i.as_i64()) {
                Some(i) => (i.clamp(1, entries.len() as i64) - 1) as usize,
                None => entries.len() - 1,
            };
            let Some(url) = page(entries[at].get("url").and_then(|u| u.as_str())) else {
                continue;
            };
            let mut token = None;
            if !pinned
                && let Some(id) = tab.get("groupId").and_then(|g| g.as_str())
                && let Some((_, group)) = groups.iter().find(|(gid, _)| gid == id)
            {
                let made = Token {
                    high: fnv(&format!("{salt}/{number}")),
                    low: fnv(id),
                };
                if !snapshot.groups.contains_key(&made) {
                    let title = group.title.trim();
                    let group = if title.is_empty() {
                        unnamed += 1;
                        Group {
                            title: format!("Group {unnamed}"),
                            collapsed: group.collapsed,
                        }
                    } else {
                        Group {
                            title: titled(title, None),
                            collapsed: group.collapsed,
                        }
                    };
                    snapshot.groups.insert(made, group);
                }
                token = Some(made);
            }
            // Zen's workspace, kept on the tab or, older, as its attribute.
            let space = tab
                .get("zenWorkspace")
                .and_then(|w| w.as_str())
                .filter(|w| !w.is_empty())
                .or_else(|| {
                    tab.get("attributes")
                        .and_then(|a| a.get("zen-workspace-id"))
                        .and_then(|w| w.as_str())
                })
                .map(String::from);
            tabs.push(Tab {
                title: titled(
                    entries[at]
                        .get("title")
                        .and_then(|t| t.as_str())
                        .unwrap_or(""),
                    Some(&url),
                ),
                url,
                pinned,
                group: token,
                space,
            });
        }
        if !tabs.is_empty() {
            snapshot.windows.push(tabs);
        }
    }
    snapshot.found = snapshot.tabs();
    snapshot
}

/// Zen's Essentials, which it has written both ways.
fn essential(value: Option<&Value>) -> bool {
    match value {
        Some(Value::Bool(true)) => true,
        Some(Value::String(s)) => s == "true",
        _ => false,
    }
}

fn normal(window: &Value) -> bool {
    let off = |k: &str| window.get(k).and_then(|v| v.as_bool()) != Some(true);
    off("isPopup") && off("isPrivate") && off("isTaskbarTab")
}

/// A page worth bringing: http or https, and nothing else (Arc.page).
pub fn page(url: Option<&str>) -> Option<String> {
    let text = url?.trim();
    let parsed = url::Url::parse(text).ok()?;
    (parsed.scheme() == "http" || parsed.scheme() == "https").then(|| text.to_string())
}

/// FNV-1a, for a group's token from its id: the same id, the same group.
fn fnv(text: &str) -> u64 {
    text.bytes().fold(0xcbf2_9ce4_8422_2325u64, |h, b| {
        (h ^ b as u64).wrapping_mul(0x1000_0000_01b3)
    })
}

/// The newest session store a Gecko profile has (MozillaSession.store).
pub fn store(folder: &Path) -> Option<Value> {
    let mut found: Vec<(std::time::SystemTime, std::path::PathBuf)> = [
        "sessionstore-backups/recovery.jsonlz4",
        "sessionstore.jsonlz4",
        "sessionstore-backups/recovery.baklz4",
    ]
    .iter()
    .map(|n| folder.join(n))
    .filter_map(|f| {
        let info = std::fs::symlink_metadata(&f).ok()?;
        info.is_file()
            .then(|| (info.modified().unwrap_or(std::time::UNIX_EPOCH), f))
    })
    .collect();
    found.sort_by(|a, b| b.0.cmp(&a.0));
    for (_, file) in found {
        if let Some(top) = crate::import::moz_lz4(&std::fs::read(&file).ok()?)
            .and_then(|raw| serde_json::from_slice::<Value>(&raw).ok())
        {
            return Some(top);
        }
    }
    None
}

/// The open tabs and tab groups of one profile, or every one, capped as
/// Chromium's are. Zen's pins stay behind: they come with its spaces
/// (Mozilla.sessions).
pub fn sessions(source: &crate::import::Source, profile: Option<&str>) -> Snapshot {
    let mut all = Snapshot::default();
    let keeps_spaces = source.name == "Zen";
    for folder in source.profiles() {
        if let Some(only) = profile
            && folder.file_name().is_none_or(|n| n != only)
        {
            continue;
        }
        let Some(top) = store(&folder) else { continue };
        let salt = folder
            .file_name()
            .map(|n| n.to_string_lossy().to_string())
            .unwrap_or_default();
        let read = read(&top, keeps_spaces, &salt);
        all.windows.extend(read.windows);
        all.found += read.found;
        for (token, group) in read.groups {
            all.groups.entry(token).or_insert(group);
        }
        for (id, name) in read.space_names {
            all.space_names.entry(id).or_insert(name);
        }
    }
    all.capped(crate::import_session::LIMIT)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn each_windows_tabs_in_order_with_their_groups() {
        let top = json!({"windows": [{
            "groups": [
                {"id": "g1", "name": "Work", "collapsed": true},
                {"id": "split", "name": "Side by side", "splitView": true}
            ],
            "tabs": [
                {"index": 2, "entries": [
                    {"url": "https://old.example/", "title": "Old"},
                    {"url": "https://new.example/", "title": "New"}
                ], "groupId": "g1"},
                {"entries": [{"url": "https://pinned.example/", "title": "Pin"}], "pinned": true},
                {"entries": [{"url": "about:blank", "title": "Blank"}]},
                {"entries": [], "title": "Nothing"},
                {"entries": [{"url": "https://split.example/"}], "groupId": "split"}
            ]
        }]});
        let read = read(&top, false, "p1");
        assert_eq!(read.windows.len(), 1);
        let tabs = &read.windows[0];
        assert_eq!(
            tabs.iter().map(|t| t.url.as_str()).collect::<Vec<_>>(),
            [
                "https://new.example/",
                "https://pinned.example/",
                "https://split.example/"
            ],
            "the entry it was on, the pin, and the split view's tab; about: is left"
        );
        assert!(tabs[1].pinned);
        let token = tabs[0].group.unwrap();
        assert_eq!(read.groups[&token].title, "Work");
        assert!(read.groups[&token].collapsed);
        assert_eq!(tabs[2].group, None, "a split view is no group");
        // The same id in the same profile is the same group twice over.
        let again = self::read(&top, false, "p1");
        assert_eq!(again.windows[0][0].group, Some(token));
    }

    #[test]
    fn zens_pins_spaces_and_the_windows_it_left_closed() {
        let top = json!({
            "windows": [{"tabs": []}],
            "_closedWindows": [{
                "spaces": [{"uuid": "s1", "name": "Reading"}, {"uuid": "s2", "name": "  "}],
                "tabs": [
                    {"entries": [{"url": "https://pin.example/"}], "zenEssential": "true"},
                    {"entries": [{"url": "https://page.example/", "title": "Page"}],
                     "zenWorkspace": "s1"},
                    {"entries": [{"url": "https://old.example/"}],
                     "attributes": {"zen-workspace-id": "s2"}},
                    {"entries": [{"url": "https://glance.example/"}], "zenIsGlance": true}
                ]
            }]
        });
        // Zen's pins stay behind: they come with its spaces.
        let read = read(&top, true, "p");
        let tabs: Vec<&Tab> = read.windows.iter().flatten().collect();
        assert_eq!(
            tabs.iter().map(|t| t.url.as_str()).collect::<Vec<_>>(),
            ["https://page.example/", "https://old.example/"],
            "the Essential and the glance are left"
        );
        assert_eq!(tabs[0].space.as_deref(), Some("s1"));
        assert_eq!(tabs[1].space.as_deref(), Some("s2"), "the old attribute");
        assert_eq!(read.space_names["s1"], "Reading");
        assert_eq!(read.space_names["s2"], "Space", "a space with no name");
        // Firefox, which has no spaces, keeps its pins.
        assert_eq!(self::read(&top, false, "p").tabs(), 3);
    }

    #[test]
    fn a_private_or_popup_window_is_no_ones_business() {
        let top = json!({"windows": [
            {"isPrivate": true, "tabs": [{"entries": [{"url": "https://private.example/"}]}]},
            {"isPopup": true, "tabs": [{"entries": [{"url": "https://popup.example/"}]}]},
            {"tabs": [{"entries": [{"url": "https://normal.example/"}]}]}
        ]});
        let read = read(&top, false, "p");
        assert_eq!(read.windows.len(), 1);
        assert_eq!(read.windows[0][0].url, "https://normal.example/");
    }
}
