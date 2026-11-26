//! Port of Session.swift.
//!
//! What was open last time. A list of addresses and their names, and which one
//! you were looking at — nothing else, because everything else is either on the
//! page or in the history file next door.
//!
//! The file is upstream's JSON exactly: dates as seconds since 2001-01-01
//! (Foundation's JSONEncoder default), UUIDs as upper-case strings.

use crate::store::{self, Disk};
use serde::{Deserialize, Deserializer, Serialize};
use serde_json::Value;
use std::path::PathBuf;

/// The first space's id: its session is the plain `session.json`.
pub const FIRST_SPACE: &str = "00000000-0000-0000-0000-000000000001";

/// Seconds between 1970 and 2001, Foundation's reference date.
pub const REFERENCE: f64 = 978_307_200.0;

/// Now, as Foundation's Date encodes it.
pub fn now() -> f64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs_f64())
        .unwrap_or(0.0)
        - REFERENCE
}

fn lenient<'de, D: Deserializer<'de>, T: serde::de::DeserializeOwned>(
    d: D,
) -> Result<Option<T>, D::Error> {
    let v = Value::deserialize(d)?;
    Ok(serde_json::from_value(v).ok())
}

fn lenient_bool<'de, D: Deserializer<'de>>(d: D) -> Result<bool, D::Error> {
    Ok(lenient::<D, bool>(d)?.unwrap_or(false))
}

fn is_false(b: &bool) -> bool {
    !*b
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Entry {
    pub url: String,
    pub title: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pin: Option<String>,
    /// The name you gave the tab, when you gave it one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    /// A pin's own page, the one it was pinned at.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub home: Option<String>,
    #[serde(
        rename = "groupID",
        default,
        deserialize_with = "lenient",
        skip_serializing_if = "Option::is_none"
    )]
    pub group_id: Option<String>,
    #[serde(
        rename = "pinID",
        default,
        deserialize_with = "lenient",
        skip_serializing_if = "Option::is_none"
    )]
    pub pin_id: Option<String>,
    /// When you last left the tab.
    #[serde(
        default,
        deserialize_with = "lenient",
        skip_serializing_if = "Option::is_none"
    )]
    pub touched: Option<f64>,
    #[serde(
        default,
        deserialize_with = "lenient",
        skip_serializing_if = "Option::is_none"
    )]
    pub let_go: Option<f64>,
    /// A pin kept as a row. None for a square.
    #[serde(
        default,
        deserialize_with = "lenient",
        skip_serializing_if = "Option::is_none"
    )]
    pub listed: Option<bool>,
    #[serde(
        default,
        deserialize_with = "lenient_bool",
        skip_serializing_if = "is_false"
    )]
    pub muted: bool,
    #[serde(
        rename = "twinID",
        default,
        deserialize_with = "lenient",
        skip_serializing_if = "Option::is_none"
    )]
    pub twin_id: Option<String>,
    #[serde(
        default,
        deserialize_with = "lenient",
        skip_serializing_if = "Option::is_none"
    )]
    pub lifted: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct TabGroupRecord {
    pub id: String,
    #[serde(flatten)]
    pub rest: serde_json::Map<String, Value>,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Split {
    pub tabs: Vec<usize>,
    pub axis: String,
    pub sizes: Vec<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub focused: Option<usize>,
}

impl<'de> Deserialize<'de> for Split {
    /// Leniently: an axis this version doesn't know is drawn side by side,
    /// and the first shape Split View was written in (left, right, fraction)
    /// still reads.
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        let v = Value::deserialize(d)?;
        let o = v
            .as_object()
            .ok_or_else(|| serde::de::Error::custom("split"))?;
        let (tabs, sizes) = if let Some(tabs) = o
            .get("tabs")
            .and_then(|t| serde_json::from_value::<Vec<usize>>(t.clone()).ok())
        {
            let sizes = o
                .get("sizes")
                .and_then(|s| serde_json::from_value(s.clone()).ok())
                .unwrap_or_else(|| even(tabs.len()));
            (tabs, sizes)
        } else {
            let left = o
                .get("left")
                .and_then(Value::as_u64)
                .ok_or_else(|| serde::de::Error::custom("left"))? as usize;
            let right = o
                .get("right")
                .and_then(Value::as_u64)
                .ok_or_else(|| serde::de::Error::custom("right"))? as usize;
            let f = o.get("fraction").and_then(Value::as_f64).unwrap_or(0.5);
            (vec![left, right], vec![f, 1.0 - f])
        };
        let axis = o
            .get("axis")
            .and_then(Value::as_str)
            .filter(|a| *a == "horizontal" || *a == "vertical")
            .unwrap_or("horizontal")
            .to_string();
        let focused = o.get("focused").and_then(Value::as_u64).map(|f| f as usize);
        Ok(Split {
            tabs,
            axis,
            sizes,
            focused,
        })
    }
}

/// Equal shares for `n` panes.
pub fn even(n: usize) -> Vec<f64> {
    if n == 0 {
        vec![]
    } else {
        vec![1.0 / n as f64; n]
    }
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Shape {
    pub tabs: Vec<Entry>,
    pub active: i64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub groups: Option<Vec<TabGroupRecord>>,
    pub splits: Vec<Split>,
}

impl Default for Shape {
    fn default() -> Self {
        Shape {
            tabs: vec![],
            active: 0,
            groups: None,
            splits: vec![],
        }
    }
}

impl<'de> Deserialize<'de> for Shape {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        let v = Value::deserialize(d)?;
        let o = v
            .as_object()
            .ok_or_else(|| serde::de::Error::custom("shape"))?;
        let tabs = serde_json::from_value(o.get("tabs").cloned().unwrap_or(Value::Null))
            .map_err(serde::de::Error::custom)?;
        let active = o
            .get("active")
            .and_then(Value::as_i64)
            .ok_or_else(|| serde::de::Error::custom("active"))?;
        let groups = o
            .get("groups")
            .and_then(|g| serde_json::from_value(g.clone()).ok());
        let splits = o
            .get("splits")
            .and_then(|s| serde_json::from_value(s.clone()).ok())
            .unwrap_or_default();
        Ok(Shape {
            tabs,
            active,
            groups,
            splits,
        })
    }
}

fn file(space: &str) -> PathBuf {
    store::file(&if space == FIRST_SPACE {
        "session.json".to_string()
    } else {
        format!("session-{space}.json")
    })
}

/// A row as a fresh start leaves it: pins, named tabs and the tabs in groups;
/// a split only when both its pages stay. No tab in front.
pub fn fresh(shape: &Shape) -> Shape {
    let groups = shape.groups.clone().unwrap_or_default();
    let grouped: Vec<&str> = groups.iter().map(|g| g.id.as_str()).collect();
    let mut places = std::collections::HashMap::new();
    let mut tabs = Vec::new();
    for (i, e) in shape.tabs.iter().enumerate() {
        let kept = e.pin.is_some()
            || e.name.is_some()
            || e.group_id.as_deref().is_some_and(|g| grouped.contains(&g));
        if !kept {
            continue;
        }
        places.insert(i, tabs.len());
        tabs.push(e.clone());
    }
    let kept_groups: Vec<_> = groups
        .into_iter()
        .filter(|g| {
            tabs.iter()
                .any(|t| t.group_id.as_deref() == Some(g.id.as_str()))
        })
        .collect();
    let splits = shape
        .splits
        .iter()
        .filter_map(|p| {
            let moved: Vec<usize> = p
                .tabs
                .iter()
                .filter_map(|t| places.get(t).copied())
                .collect();
            (moved.len() == p.tabs.len()).then(|| Split {
                tabs: moved,
                focused: p.focused.and_then(|f| places.get(&f).copied()),
                ..p.clone()
            })
        })
        .collect();
    Shape {
        tabs,
        active: -1,
        groups: (!kept_groups.is_empty()).then_some(kept_groups),
        splits,
    }
}

/// Settings › General › Start with a fresh window, at launch.
pub fn start_fresh(spaces: &[String]) {
    for space in spaces {
        let shape = read(space);
        let left = fresh(&shape);
        if left.tabs.len() == shape.tabs.len() && shape.active < 0 {
            continue;
        }
        write(true, space, &left);
    }
}

pub fn erase(space: &str) {
    if space != FIRST_SPACE {
        let _ = std::fs::remove_file(file(space));
    }
}

pub fn read(space: &str) -> Shape {
    let f = file(space);
    let Ok(data) = std::fs::read(&f) else {
        return Shape::default();
    };
    match serde_json::from_slice(&data) {
        Ok(s) => s,
        Err(_) => {
            // A file that's there but won't decode is not the same as no file.
            store::quarantine(&f);
            Shape::default()
        }
    }
}

/// `now` writes on the calling thread, for the way out.
pub fn write(now: bool, space: &str, shape: &Shape) {
    let shape = shape.clone();
    Disk::write(file(space), now, move || serde_json::to_vec(&shape).ok());
}

#[cfg(test)]
mod tests {
    use super::*;

    fn e(url: &str) -> Entry {
        Entry {
            url: url.into(),
            title: url.into(),
            ..Default::default()
        }
    }

    #[test]
    fn reads_upstreams_file_leniently() {
        let json = r#"{"tabs":[{"url":"https://a.com","title":"A","pin":"A","touched":786000000.5,"groupID":42},
                       {"url":"https://b.com","title":"B","muted":"loud"}],
                       "active":1,"groups":"nonsense","splits":[{"left":0,"right":1,"fraction":0.3}]}"#;
        let s: Shape = serde_json::from_str(json).unwrap();
        assert_eq!(s.tabs.len(), 2);
        assert_eq!(s.tabs[0].touched, Some(786000000.5));
        assert_eq!(
            s.tabs[0].group_id, None,
            "a bad group id is no group, not a bad file"
        );
        assert!(!s.tabs[1].muted);
        assert!(s.groups.is_none());
        assert_eq!(s.splits[0].tabs, vec![0, 1]);
        assert!((s.splits[0].sizes[1] - 0.7).abs() < 1e-9);
        assert_eq!(s.splits[0].axis, "horizontal");
    }

    #[test]
    fn writes_only_what_is_set() {
        let s = Shape {
            tabs: vec![e("https://a.com")],
            active: 0,
            groups: None,
            splits: vec![],
        };
        let out = serde_json::to_string(&s).unwrap();
        assert_eq!(
            out,
            r#"{"tabs":[{"url":"https://a.com","title":"https://a.com"}],"active":0,"splits":[]}"#
        );
    }

    #[test]
    fn fresh_start_keeps_pins_names_and_groups() {
        let mut pin = e("https://p.com");
        pin.pin = Some("P".into());
        let mut named = e("https://n.com");
        named.name = Some("Notes".into());
        let mut grouped = e("https://g.com");
        grouped.group_id = Some("G".into());
        let shape = Shape {
            tabs: vec![pin, e("https://x.com"), named, grouped, e("https://y.com")],
            active: 1,
            groups: Some(vec![TabGroupRecord {
                id: "G".into(),
                rest: Default::default(),
            }]),
            splits: vec![
                Split {
                    tabs: vec![0, 2],
                    axis: "horizontal".into(),
                    sizes: even(2),
                    focused: Some(2),
                },
                Split {
                    tabs: vec![1, 3],
                    axis: "horizontal".into(),
                    sizes: even(2),
                    focused: None,
                },
            ],
        };
        let f = fresh(&shape);
        assert_eq!(
            f.tabs.iter().map(|t| t.url.as_str()).collect::<Vec<_>>(),
            ["https://p.com", "https://n.com", "https://g.com"]
        );
        assert_eq!(f.active, -1);
        assert_eq!(f.splits.len(), 1);
        assert_eq!(f.splits[0].tabs, vec![0, 1]);
        assert_eq!(f.splits[0].focused, Some(1));
        assert_eq!(f.groups.unwrap().len(), 1);
    }
}
