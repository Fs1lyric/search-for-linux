//! Port of LinkChooser.swift: the panel that asks which space a link from
//! another app opens in — what it lists, how it is numbered, what it
//! remembers and which links wait for it. No windows here; the panel
//! (link_chooser_panel.rs) builds on this.

use crate::spaces::Space;
use gtk::gdk;
use serde_json::{Value, json};

#[derive(Clone, Debug, PartialEq)]
pub struct Row {
    pub space: String,
    pub name: String,
    pub symbol: String,
    /// The colour its dot wears (Space.tint), none for none.
    pub tint: Option<(f64, f64, f64)>,
    pub profile: String,
    /// The key that picks it: 1 to 9, then 0, for the first ten rows.
    pub digit: Option<u32>,
}

/// Space.tint: its colour, none for the first, which stands for none.
pub fn tint(space: &Space) -> Option<(f64, f64, f64)> {
    let c = space.colour;
    if c > 0 && (c as usize) < crate::spaces::COLOURS.len() {
        Some(crate::spaces::COLOURS[c as usize])
    } else {
        None
    }
}

/// Every profile's spaces in the order of the Spaces menu.
pub fn rows(profiles: &[(String, String)], spaces: impl Fn(&str) -> Vec<Space>) -> Vec<Row> {
    let all: Vec<(Space, String)> = profiles
        .iter()
        .flat_map(|(id, name)| spaces(id).into_iter().map(move |s| (s, name.clone())))
        .collect();
    all.into_iter()
        .enumerate()
        .map(|(index, (space, profile))| Row {
            space: space.id.clone(),
            name: space.name.clone(),
            symbol: space.symbol().to_string(),
            tint: tint(&space),
            profile,
            digit: if index < 10 {
                Some((index as u32 + 1) % 10)
            } else {
                None
            },
        })
        .collect()
}

// MARK: - keys

/// The digit a key types, on the main row or the keypad (upstream reads
/// the Mac's key codes; GTK hands the key itself).
pub fn digit(key: gdk::Key) -> Option<u32> {
    use gdk::Key;
    const ROW: [Key; 10] = [
        Key::_1,
        Key::_2,
        Key::_3,
        Key::_4,
        Key::_5,
        Key::_6,
        Key::_7,
        Key::_8,
        Key::_9,
        Key::_0,
    ];
    const PAD: [Key; 10] = [
        Key::KP_1,
        Key::KP_2,
        Key::KP_3,
        Key::KP_4,
        Key::KP_5,
        Key::KP_6,
        Key::KP_7,
        Key::KP_8,
        Key::KP_9,
        Key::KP_0,
    ];
    ROW.iter()
        .position(|k| *k == key)
        .or_else(|| PAD.iter().position(|k| *k == key))
        .map(|i| (i as u32 + 1) % 10)
}

pub fn row_for_digit(digit: u32, rows: &[Row]) -> Option<&Row> {
    rows.iter().find(|r| r.digit == Some(digit))
}

// MARK: - memory

/// A site and the space it was last sent to.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Choice {
    pub site: String,
    pub space: String,
}

impl Choice {
    /// As it is kept in the settings: a plain dictionary, like a SpaceRoute.
    pub fn plist(&self) -> Value {
        json!({"site": self.site, "space": self.space})
    }

    pub fn from_plist(v: &Value) -> Option<Choice> {
        let site = v.get("site")?.as_str()?;
        let space = v.get("space")?.as_str()?;
        if !crate::ids::is_uuid(space) {
            return None;
        }
        Some(Choice {
            site: site.into(),
            space: space.into(),
        })
    }
}

const MEMORY_SIZE: usize = 200;

/// The list with this choice first and the oldest dropped past the cap.
pub fn remembered(list: &[Choice], site: &str, space: &str) -> Vec<Choice> {
    std::iter::once(Choice {
        site: site.into(),
        space: space.into(),
    })
    .chain(list.iter().filter(|c| c.site != site).cloned())
    .take(MEMORY_SIZE)
    .collect()
}

/// The row to pick first: where this site went last, else the space in
/// front, else the top.
pub fn preselected(
    site: Option<&str>,
    rows: &[Row],
    memory: &[Choice],
    front: Option<&str>,
) -> usize {
    let last = memory
        .iter()
        .find(|c| Some(c.site.as_str()) == site)
        .map(|c| c.space.as_str());
    rows.iter()
        .position(|r| Some(r.space.as_str()) == last)
        .or_else(|| rows.iter().position(|r| Some(r.space.as_str()) == front))
        .unwrap_or(0)
}

pub fn pruned(list: &[Choice], known: &std::collections::HashSet<String>) -> Vec<Choice> {
    list.iter()
        .filter(|c| known.contains(&c.space))
        .cloned()
        .collect()
}

/// What is left after clearing the history of these spaces.
pub fn cleared(list: &[Choice], spaces: &std::collections::HashSet<String>) -> Vec<Choice> {
    list.iter()
        .filter(|c| !spaces.contains(&c.space))
        .cloned()
        .collect()
}

/// Preferences.linkChoices ("links.ask.last").
pub fn choices() -> Vec<Choice> {
    crate::store::settings()
        .get::<Vec<Value>>("links.ask.last")
        .unwrap_or_default()
        .iter()
        .filter_map(Choice::from_plist)
        .collect()
}

pub fn set_choices(list: &[Choice]) {
    crate::prefs::with(|p| {
        p.set_raw(
            "links.ask.last",
            Value::Array(list.iter().map(Choice::plist).collect()),
        )
    });
}

// MARK: - copy

pub fn title(sender: Option<&str>) -> String {
    match sender {
        Some(s) => format!("Open a link from {s}"),
        None => "Open a link".into(),
    }
}

// MARK: - waiting links

/// Links that arrive while the panel is open, asked about one at a time in
/// the order they came, each with the app it came from.
#[derive(Default)]
pub struct Queue {
    waiting: Vec<(String, Option<String>, Option<i32>)>,
}

impl Queue {
    pub fn current(&self) -> Option<&(String, Option<String>, Option<i32>)> {
        self.waiting.first()
    }
    /// How many came after the current one.
    pub fn behind(&self) -> usize {
        self.waiting.len().saturating_sub(1)
    }
    pub fn add(&mut self, url: &str, sender: Option<&str>, pid: Option<i32>) {
        self.waiting
            .push((url.into(), sender.map(String::from), pid));
    }
    pub fn finish_current(&mut self) {
        if !self.waiting.is_empty() {
            self.waiting.remove(0);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    fn spaces(names: &[&str], profile: &str) -> Vec<Space> {
        names
            .iter()
            .map(|n| Space {
                id: crate::ids::uuid(),
                name: n.to_string(),
                colour: 0,
                icon: None,
                shares_sign_ins: None,
                downloads: None,
                profile: Some(profile.into()),
                gradient: None,
                strength: None,
            })
            .collect()
    }

    fn rows_of(names: &[&str]) -> Vec<Row> {
        names
            .iter()
            .map(|n| Row {
                space: crate::ids::uuid(),
                name: n.to_string(),
                symbol: "house".into(),
                tint: None,
                profile: "Personal".into(),
                digit: None,
            })
            .collect()
    }

    #[test]
    fn rows_follow_profile_order_and_number_ten() {
        let p = vec![
            ("p".to_string(), "Personal".to_string()),
            ("w".to_string(), "Work".to_string()),
            ("s".to_string(), "Side".to_string()),
        ];
        let by = |id: &str| match id {
            "p" => spaces(&["Home", "Family", "Reading", "Travel", "Health"], "p"),
            "w" => spaces(&["Work", "Mail", "Calendar", "Docs"], "w"),
            _ => spaces(&["Clients", "Studio"], "s"),
        };
        let rows = rows(&p, by);
        assert_eq!(
            rows.iter().map(|r| r.name.as_str()).collect::<Vec<_>>(),
            [
                "Home", "Family", "Reading", "Travel", "Health", "Work", "Mail", "Calendar",
                "Docs", "Clients", "Studio"
            ]
        );
        assert_eq!(
            rows.iter().map(|r| r.digit).collect::<Vec<_>>(),
            [1, 2, 3, 4, 5, 6, 7, 8, 9, 0]
                .map(Some)
                .into_iter()
                .chain([None])
                .collect::<Vec<_>>()
        );
        assert_eq!(rows[5].profile, "Work");
        assert_eq!(rows[10].profile, "Side");
    }

    #[test]
    fn digits_by_key() {
        assert_eq!(digit(gdk::Key::_1), Some(1));
        assert_eq!(digit(gdk::Key::_9), Some(9));
        assert_eq!(digit(gdk::Key::_0), Some(0));
        assert_eq!(digit(gdk::Key::KP_1), Some(1));
        assert_eq!(digit(gdk::Key::KP_0), Some(0));
        assert_eq!(digit(gdk::Key::space), None);
        assert_eq!(digit(gdk::Key::a), None);
    }

    #[test]
    fn row_for_a_digit() {
        let names: Vec<String> = (0..11).map(|i| format!("S{i}")).collect();
        let n: Vec<&str> = names.iter().map(|s| s.as_str()).collect();
        let list = rows(&[("p".into(), "Personal".into())], |_| spaces(&n, "p"));
        assert_eq!(row_for_digit(1, &list).unwrap().name, "S0");
        assert_eq!(row_for_digit(0, &list).unwrap().name, "S9");
        assert!(row_for_digit(5, &list[..2]).is_none());
    }

    #[test]
    fn preselects_memory_then_front() {
        let list = rows_of(&["Home", "Work", "Mail"]);
        let memory = vec![Choice {
            site: "github.com".into(),
            space: list[2].space.clone(),
        }];
        assert_eq!(
            preselected(Some("github.com"), &list, &memory, Some(&list[1].space)),
            2
        );
        assert_eq!(
            preselected(Some("example.org"), &list, &memory, Some(&list[1].space)),
            1
        );
        assert_eq!(preselected(None, &list, &memory, None), 0);
        let gone = vec![Choice {
            site: "github.com".into(),
            space: crate::ids::uuid(),
        }];
        assert_eq!(
            preselected(Some("github.com"), &list, &gone, Some(&list[1].space)),
            1
        );
    }

    #[test]
    fn remembered_moves_to_front_and_caps() {
        let (first, second) = (crate::ids::uuid(), crate::ids::uuid());
        let mut list = remembered(&[], "a.com", &first);
        list = remembered(&list, "b.com", &first);
        list = remembered(&list, "a.com", &second);
        assert_eq!(
            list,
            vec![
                Choice {
                    site: "a.com".into(),
                    space: second.clone()
                },
                Choice {
                    site: "b.com".into(),
                    space: first.clone()
                }
            ]
        );
        let mut many = vec![];
        for i in 0..=200 {
            many = remembered(&many, &format!("site{i}.com"), &first);
        }
        assert_eq!(many.len(), 200);
        assert_eq!(many[0].site, "site200.com");
        assert_eq!(many.last().unwrap().site, "site1.com");
    }

    #[test]
    fn title_names_sender_when_known() {
        assert_eq!(title(Some("Slack")), "Open a link from Slack");
        assert_eq!(title(None), "Open a link");
    }

    #[test]
    fn pruned_drops_gone_spaces() {
        let (here, gone) = (crate::ids::uuid(), crate::ids::uuid());
        let list = vec![
            Choice {
                site: "a.com".into(),
                space: gone,
            },
            Choice {
                site: "b.com".into(),
                space: here.clone(),
            },
        ];
        assert_eq!(pruned(&list, &HashSet::from([here])), vec![list[1].clone()]);
    }

    #[test]
    fn queue_keeps_order_and_survives_cancel() {
        let mut q = Queue::default();
        assert!(q.current().is_none());
        q.add("https://a.example/", Some("Slack"), None);
        q.add("https://b.example/", None, Some(42));
        q.add("https://c.example/", Some("Mail"), None);
        assert_eq!(q.current().unwrap().0, "https://a.example/");
        assert_eq!(q.current().unwrap().1.as_deref(), Some("Slack"));
        assert_eq!(q.behind(), 2);
        q.finish_current();
        assert_eq!(q.current().unwrap().2, Some(42));
        q.finish_current();
        assert_eq!(q.behind(), 0);
        q.finish_current();
        assert!(q.current().is_none());
        assert_eq!(q.behind(), 0);
    }

    #[test]
    fn ask_is_off_by_default() {
        assert_eq!(
            crate::prefs::Preferences::bool_default("links.ask"),
            Some(false)
        );
    }

    #[test]
    fn link_choices_round_trip() {
        let saved = choices();
        let list = vec![
            Choice {
                site: "example.com".into(),
                space: crate::ids::uuid(),
            },
            Choice {
                site: "example.org".into(),
                space: crate::ids::uuid(),
            },
        ];
        set_choices(&list);
        assert_eq!(choices(), list);
        set_choices(&saved);
    }

    #[test]
    fn clearing_a_profile_drops_its_choices() {
        let kept = Choice {
            site: "example.org".into(),
            space: crate::ids::uuid(),
        };
        let dropped = Choice {
            site: "example.com".into(),
            space: crate::ids::uuid(),
        };
        let list = vec![dropped.clone(), kept.clone()];
        assert_eq!(cleared(&list, &HashSet::from([dropped.space])), vec![kept]);
        assert_eq!(cleared(&list, &HashSet::new()), list);
    }
}
