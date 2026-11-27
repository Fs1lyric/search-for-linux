//! Port of SpacesExport.swift: every space saved to a file: File › Export
//! Spaces… and Settings › Bring Things Over. Two kinds of file.
//!
//!  - A bookmarks page (.html), the Netscape format every browser imports
//!    (see BookmarksFile.swift): a folder per space, in each profile's order,
//!    holding its pins — its folders of rows nested as they are — then its
//!    open tabs in a folder of their own, their tab groups as folders in it.
//!    The pins every space shows go in a folder of their own, first.
//!  - Search's own (.json): the same and what a bookmarks page can't hold —
//!    each space's colour, icon and gradient, which pins are rows and which
//!    are squares, its profile. File… in Bring Things Over reads it back
//!    (see SpacesExport.sidebar and Browser.takeArc).
//!
//! Nothing secret is in either: addresses and names, no cookies, no
//! passwords, no history.
//!
//! Owed at the merge: `sidebar` and Browser.takeSpacesFile turn a file into
//! an ArcSidebar for Browser.takeArc, both Part 4's (ImportArc).

use crate::browser::Browser;
use crate::session::Shape;
use gtk::gio::prelude::FileExt;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeSet, HashMap};

/// What the .json says it is, to be told from any other JSON file.
pub const FORMAT: &str = "search-spaces";
pub const VERSION: i64 = 1;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Bundle {
    pub format: String,
    pub version: i64,
    /// ISO 8601, as JSONEncoder's .iso8601 writes it.
    pub exported: String,
    pub profiles: Vec<Profile>,
}

impl Bundle {
    pub fn new(profiles: Vec<Profile>) -> Bundle {
        Bundle {
            format: FORMAT.into(),
            version: VERSION,
            exported: now_iso8601(),
            profiles,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Profile {
    pub name: String,
    /// The pins every space of the profile shows.
    #[serde(default)]
    pub every_space: Vec<Pin>,
    pub spaces: Vec<Space>,
}

#[derive(Clone, Debug, PartialEq, Default, Serialize, Deserialize)]
pub struct Space {
    pub name: String,
    #[serde(default)]
    pub colour: i64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub icon: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub gradient: Option<crate::space_gradient::SpaceGradient>,
    #[serde(default)]
    pub pins: Vec<Pin>,
    #[serde(default)]
    pub folders: Vec<Folder>,
    #[serde(default)]
    pub tabs: Vec<Tab>,
    #[serde(default)]
    pub groups: Vec<Group>,
}

#[derive(Clone, Debug, PartialEq, Default, Serialize, Deserialize)]
pub struct Pin {
    pub title: String,
    pub url: String,
    /// A row under the pins, rather than a square.
    #[serde(default)]
    pub listed: bool,
    /// The folder of rows it is in (Folder.id).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub folder: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Default, Serialize, Deserialize)]
pub struct Folder {
    pub id: String,
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub parent: Option<String>,
    /// A live folder's feed, and its posts as last fetched.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub feed: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub items: Option<Vec<Link>>,
}

#[derive(Clone, Debug, PartialEq, Default, Serialize, Deserialize)]
pub struct Link {
    pub title: String,
    pub url: String,
}

#[derive(Clone, Debug, PartialEq, Default, Serialize, Deserialize)]
pub struct Tab {
    pub title: String,
    pub url: String,
    /// Its tab group (Group.id).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub group: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Default, Serialize, Deserialize)]
pub struct Group {
    pub id: String,
    pub name: String,
}

fn now_iso8601() -> String {
    gtk::glib::DateTime::now_utc()
        .and_then(|d| d.format("%Y-%m-%dT%H:%M:%SZ"))
        .map(|s| s.to_string())
        .unwrap_or_else(|_| "1970-01-01T00:00:00Z".into())
}

// MARK: - gathering

/// Every profile's spaces as they are now, every window's tabs written first
/// so the rows read are the ones on screen.
pub fn gather() -> Bundle {
    let windows = crate::windows::all();
    for w in &windows {
        w.browser.save_now();
    }
    // Each window's rows; a space no window holds, from its session file.
    let mut rows: HashMap<String, Shape> = HashMap::new();
    for w in &windows {
        rows.entry(w.browser.space.borrow().clone())
            .or_insert_with(|| w.browser.shape());
    }
    let profiles: Vec<Profile> = crate::profiles::with(|p| p.list())
        .into_iter()
        .map(|profile| Profile {
            name: profile.name.clone(),
            every_space: crate::pins::shared(&profile.id).iter().map(pin).collect(),
            spaces: crate::spaces::read_profile(&profile.id)
                .iter()
                .map(|space| {
                    let row = rows
                        .get(&space.id)
                        .cloned()
                        .unwrap_or_else(|| crate::session::read(&space.id));
                    gather_space(space, &row)
                })
                .collect(),
        })
        .collect();
    Bundle::new(
        profiles
            .into_iter()
            .filter(|p| !p.spaces.is_empty() || !p.every_space.is_empty())
            .collect(),
    )
}

pub fn gather_space(space: &crate::spaces::Space, row: &Shape) -> Space {
    let folders: Vec<Folder> = crate::pin_folders::folders(&space.id)
        .into_iter()
        .map(|folder| Folder {
            id: folder.id.clone(),
            name: folder.name.clone(),
            parent: folder.parent.clone(),
            feed: folder.feed.clone(),
            items: folder.feed.as_ref().map(|_| {
                folder
                    .items
                    .clone()
                    .unwrap_or_default()
                    .into_iter()
                    .map(|i| Link {
                        title: i.title,
                        url: i.link,
                    })
                    .collect()
            }),
        })
        .collect();
    let known: BTreeSet<&str> = folders.iter().map(|f| f.id.as_str()).collect();
    let pins: Vec<Pin> = crate::pins::defs(&space.id)
        .iter()
        .map(|def| {
            let mut out = pin(def);
            if let Some(folder) = def.folder.as_deref()
                && known.contains(folder)
            {
                out.folder = Some(folder.to_string());
            }
            out
        })
        .collect();
    let groups: Vec<Group> = row
        .groups
        .clone()
        .unwrap_or_default()
        .into_iter()
        .map(|g| Group {
            name: g
                .rest
                .get("name")
                .and_then(|n| n.as_str())
                .unwrap_or_default()
                .to_string(),
            id: g.id,
        })
        .collect();
    let grouped: BTreeSet<&str> = groups.iter().map(|g| g.id.as_str()).collect();
    let tabs: Vec<Tab> = row
        .tabs
        .iter()
        .filter(|e| e.pin.is_none() && kept(&e.url))
        .map(|e| Tab {
            title: e.name.clone().unwrap_or_else(|| e.title.clone()),
            url: e.url.clone(),
            group: e.group_id.clone().filter(|g| grouped.contains(g.as_str())),
        })
        .collect();
    let used: BTreeSet<String> = tabs.iter().filter_map(|t| t.group.clone()).collect();
    Space {
        name: space.name.clone(),
        colour: space.colour,
        icon: space.icon.clone(),
        gradient: space.gradient.clone(),
        pins,
        folders: folders.clone(),
        tabs,
        groups: groups
            .into_iter()
            .filter(|g| used.contains(&g.id))
            .collect(),
    }
}

fn pin(def: &crate::pins::PinDef) -> Pin {
    let name = def.name.as_deref().map(str::trim).filter(|n| !n.is_empty());
    Pin {
        title: name
            .map(str::to_string)
            .unwrap_or_else(|| def.title.clone()),
        url: def.home.clone(),
        listed: def.listed == Some(true),
        folder: None,
    }
}

/// An address worth a bookmark: one with a scheme, not an empty tab.
fn kept(text: &str) -> bool {
    let Ok(url) = url::Url::parse(text) else {
        return false;
    };
    !["about", "javascript", "data", "blob"].contains(&url.scheme().to_lowercase().as_str())
}

// MARK: - the bookmarks page

/// The Netscape bookmarks page: a folder per space, the shared pins in one
/// of their own before them.
pub fn html(bundle: &Bundle) -> String {
    let mut out = String::from(
        "<!DOCTYPE NETSCAPE-Bookmark-file-1>\n\
<!-- This is an automatically generated file.\n     \
It will be read and overwritten.\n     \
DO NOT EDIT! -->\n\
<META HTTP-EQUIV=\"Content-Type\" CONTENT=\"text/html; charset=UTF-8\">\n\
<TITLE>Bookmarks</TITLE>\n\
<H1>Spaces</H1>\n\
<DL><p>\n",
    );
    let several = bundle.profiles.len() > 1;
    struct W<'a>(&'a mut String);
    impl W<'_> {
        fn line(&mut self, depth: usize, text: &str) {
            self.0.push_str(&"    ".repeat(depth));
            self.0.push_str(text);
            self.0.push('\n');
        }
        fn link(&mut self, depth: usize, title: &str, url: &str) {
            let t = if title.is_empty() { url } else { title };
            self.line(
                depth,
                &format!("<DT><A HREF=\"{}\">{}</A>", escape(url), escape(t)),
            );
        }
        fn open(&mut self, depth: usize, name: &str) {
            self.line(depth, &format!("<DT><H3>{}</H3>", escape(name)));
            self.line(depth, "<DL><p>");
        }
        fn close(&mut self, depth: usize) {
            self.line(depth, "</DL><p>");
        }
    }
    let mut w = W(&mut out);
    for profile in bundle.profiles.iter().filter(|p| !p.every_space.is_empty()) {
        w.open(
            1,
            &if several {
                format!("Every Space ({})", profile.name)
            } else {
                "Every Space".into()
            },
        );
        for pin in &profile.every_space {
            w.link(2, &pin.title, &pin.url);
        }
        w.close(1);
    }
    // The rows, folders first in each as they are drawn.
    fn rows(w: &mut W, space: &Space, parent: Option<&str>, depth: usize, seen: &BTreeSet<String>) {
        for inner in space
            .folders
            .iter()
            .filter(|f| f.parent.as_deref() == parent && !seen.contains(&f.id))
        {
            w.open(depth, &inner.name);
            let mut seen = seen.clone();
            seen.insert(inner.id.clone());
            rows(w, space, Some(&inner.id), depth + 1, &seen);
            for item in inner.items.iter().flatten() {
                w.link(depth + 1, &item.title, &item.url);
            }
            w.close(depth);
        }
        for pin in space
            .pins
            .iter()
            .filter(|p| p.listed && p.folder.as_deref() == parent)
        {
            w.link(depth, &pin.title, &pin.url);
        }
    }
    for profile in &bundle.profiles {
        for space in &profile.spaces {
            w.open(1, &space.name);
            // The squares first, as they sit above the rows.
            for pin in space.pins.iter().filter(|p| !p.listed) {
                w.link(2, &pin.title, &pin.url);
            }
            let known: BTreeSet<&str> = space.folders.iter().map(|f| f.id.as_str()).collect();
            // A folder whose parent is gone sits at the top, as PinTree has it.
            let tops: Vec<&Folder> = space
                .folders
                .iter()
                .filter(|f| f.parent.as_deref().is_none_or(|p| !known.contains(p)))
                .collect();
            for top in tops {
                w.open(2, &top.name);
                rows(
                    &mut w,
                    space,
                    Some(&top.id),
                    3,
                    &BTreeSet::from([top.id.clone()]),
                );
                for item in top.items.iter().flatten() {
                    w.link(3, &item.title, &item.url);
                }
                w.close(2);
            }
            for pin in space
                .pins
                .iter()
                .filter(|p| p.listed && p.folder.as_deref().is_none_or(|f| !known.contains(f)))
            {
                w.link(2, &pin.title, &pin.url);
            }
            if !space.tabs.is_empty() {
                w.open(2, "Open Tabs");
                for group in &space.groups {
                    w.open(3, &group.name);
                    for tab in space
                        .tabs
                        .iter()
                        .filter(|t| t.group.as_deref() == Some(&group.id))
                    {
                        w.link(4, &tab.title, &tab.url);
                    }
                    w.close(3);
                }
                for tab in space.tabs.iter().filter(|t| t.group.is_none()) {
                    w.link(3, &tab.title, &tab.url);
                }
                w.close(2);
            }
            w.close(1);
        }
    }
    out.push_str("</DL><p>\n");
    out
}

pub fn escape(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

// MARK: - Search's own file

/// Pretty-printed, keys sorted, slashes as they are.
pub fn json(bundle: &Bundle) -> Vec<u8> {
    let value = serde_json::to_value(bundle).unwrap_or_default();
    // serde_json's Map is a BTreeMap without "preserve_order": keys sorted.
    serde_json::to_vec_pretty(&value).unwrap_or_default()
}

/// A Search spaces file, or None for any other JSON.
pub fn bundle(data: &[u8]) -> Option<Bundle> {
    let bundle: Bundle = serde_json::from_slice(data).ok()?;
    (bundle.format == FORMAT).then_some(bundle)
}

/// The size no spaces file comes near.
pub const LIMIT: usize = 32 << 20;

impl Browser {
    /// File › Export Spaces…: a bookmarks page any browser takes, or Search's
    /// own file, chosen in the save dialog (its filter picks the format).
    pub fn export_spaces(self: &std::rc::Rc<Self>) {
        let html = gtk::FileFilter::new();
        html.set_name(Some("Bookmarks file (HTML) — for any browser"));
        html.add_suffix("html");
        let json = gtk::FileFilter::new();
        json.set_name(Some("Search spaces file (JSON) — keeps colours and icons"));
        json.add_suffix("json");
        let filters = gtk::gio::ListStore::new::<gtk::FileFilter>();
        filters.append(&html);
        filters.append(&json);
        let dialog = gtk::FileDialog::builder()
            .title("Every space, with its pins, folders and open tabs.")
            .initial_name("Search Spaces.html")
            .filters(&filters)
            .default_filter(&html)
            .build();
        dialog.set_initial_folder(Some(&gtk::gio::File::for_path(crate::prefs::with(|p| {
            p.downloads()
        }))));
        let parent = crate::windows::of(self).map(|w| w.window.clone());
        let me = std::rc::Rc::downgrade(self);
        dialog.save(
            parent
                .as_ref()
                .map(|w| gtk::prelude::Cast::upcast_ref::<gtk::Window>(w)),
            gtk::gio::Cancellable::NONE,
            move |answer| {
                let (Ok(file), Some(b)) = (answer, me.upgrade()) else {
                    return;
                };
                let Some(mut path) = file.path() else { return };
                // The file's ending follows the format chosen when it has none.
                if path.extension().is_none() {
                    path.set_extension("html");
                }
                let said = b.export_spaces_to(&path);
                b.announce_file(&said, Some(path));
            },
        );
    }

    /// Writes the file, as .json when its name says so, else as a bookmarks
    /// page. Says what it wrote.
    pub fn export_spaces_to(&self, file: &std::path::Path) -> String {
        let bundle = gather();
        let is_json = file
            .extension()
            .is_some_and(|e| e.to_string_lossy().eq_ignore_ascii_case("json"));
        let data = if is_json {
            json(&bundle)
        } else {
            html(&bundle).into_bytes()
        };
        if let Err(error) = std::fs::write(file, data) {
            return format!("Couldn't save the spaces: {error}");
        }
        let count: usize = bundle.profiles.iter().map(|p| p.spaces.len()).sum();
        if count == 1 {
            "1 space exported".into()
        } else {
            format!("{count} spaces exported")
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn p(title: &str, url: &str, listed: bool, folder: Option<&str>) -> Pin {
        Pin {
            title: title.into(),
            url: url.into(),
            listed,
            folder: folder.map(Into::into),
        }
    }

    fn sample() -> Bundle {
        let mut work = Space {
            name: "Work & <Play>".into(),
            colour: 1,
            icon: Some("briefcase".into()),
            ..Default::default()
        };
        work.pins = vec![
            p("Mail", "https://mail.example.com/", false, None),
            p("Loose row", "https://example.com/loose", true, None),
            p("Deep row", "https://example.com/deep", true, Some("F2")),
            p(
                "Top row \"quoted\"",
                "https://example.com/top?a=1&b=2",
                true,
                Some("F1"),
            ),
        ];
        work.folders = vec![
            Folder {
                id: "F1".into(),
                name: "Projects".into(),
                ..Default::default()
            },
            Folder {
                id: "F2".into(),
                name: "Inner".into(),
                parent: Some("F1".into()),
                ..Default::default()
            },
        ];
        work.groups = vec![Group {
            id: "G1".into(),
            name: "Research".into(),
        }];
        work.tabs = vec![
            Tab {
                title: "Open one".into(),
                url: "https://example.org/1".into(),
                group: None,
            },
            Tab {
                title: "Grouped".into(),
                url: "https://example.org/2".into(),
                group: Some("G1".into()),
            },
        ];
        let home = Space {
            name: "Home".into(),
            pins: vec![p("News", "https://news.example.com/", true, None)],
            ..Default::default()
        };
        Bundle::new(vec![Profile {
            name: "Personal".into(),
            every_space: vec![p("Calendar", "https://cal.example.com/", false, None)],
            spaces: vec![work, home],
        }])
    }

    /// The bookmarks page as (depth, title) lines, folders and links alike:
    /// the order a Netscape reader finds them in (BookmarksFile.parse, Part
    /// 4's, takes over these checks at the merge).
    fn outline(html: &str) -> Vec<(usize, String)> {
        html.lines()
            .filter_map(|l| {
                let depth = (l.len() - l.trim_start().len()) / 4;
                let t = l.trim_start();
                let title = t
                    .strip_prefix("<DT><H3>")
                    .and_then(|r| r.strip_suffix("</H3>"))
                    .or_else(|| {
                        t.strip_prefix("<DT><A HREF=\"")
                            .and_then(|r| r.split_once("\">"))
                            .and_then(|(_, r)| r.strip_suffix("</A>"))
                    })?;
                let title = title
                    .replace("&quot;", "\"")
                    .replace("&lt;", "<")
                    .replace("&gt;", ">")
                    .replace("&amp;", "&");
                Some((depth, title))
            })
            .collect()
    }

    fn at(outline: &[(usize, String)], depth: usize) -> Vec<String> {
        outline
            .iter()
            .filter(|(d, _)| *d == depth)
            .map(|(_, t)| t.clone())
            .collect()
    }

    #[test]
    fn bookmarks_page_has_a_folder_per_space_and_the_shared_pins_first() {
        let html = html(&sample());
        assert!(html.starts_with("<!DOCTYPE NETSCAPE-Bookmark-file-1>"));
        let o = outline(&html);
        assert_eq!(at(&o, 1), ["Every Space", "Work & <Play>", "Home"]);
        assert_eq!(o[1], (2, "Calendar".into()));
    }

    #[test]
    fn a_space_holds_its_squares_then_its_folders_nested_then_its_rows_then_its_open_tabs() {
        let o = outline(&html(&sample()));
        let start = o.iter().position(|x| x.1 == "Work & <Play>").unwrap();
        let end = o.iter().position(|x| x.1 == "Home").unwrap();
        let work = &o[start + 1..end];
        assert_eq!(at(work, 2), ["Mail", "Projects", "Loose row", "Open Tabs"]);
        let projects: Vec<_> = work
            .iter()
            .skip(2)
            .take_while(|x| x.0 > 2)
            .cloned()
            .collect();
        assert_eq!(at(&projects, 3), ["Inner", "Top row \"quoted\""]);
        assert_eq!(at(&projects, 4), ["Deep row"]);
        let open: Vec<_> = work
            .iter()
            .skip_while(|x| x.1 != "Open Tabs")
            .skip(1)
            .cloned()
            .collect();
        assert_eq!(at(&open, 3), ["Research", "Open one"]);
        assert_eq!(at(&open, 4), ["Grouped"]);
    }

    #[test]
    fn names_and_addresses_are_escaped() {
        let html = html(&sample());
        assert!(html.contains("<H3>Work &amp; &lt;Play&gt;</H3>"));
        assert!(html.contains("HREF=\"https://example.com/top?a=1&amp;b=2\""));
        assert!(html.contains("Top row &quot;quoted&quot;"));
        assert!(!html.contains("<Play>"));
    }

    #[test]
    fn a_folder_whose_parent_is_gone_and_a_folder_in_itself_still_come() {
        let space = Space {
            name: "Odd".into(),
            folders: vec![
                Folder {
                    id: "A".into(),
                    name: "Orphan".into(),
                    parent: Some("missing".into()),
                    ..Default::default()
                },
                Folder {
                    id: "B".into(),
                    name: "Self".into(),
                    parent: Some("B".into()),
                    ..Default::default()
                },
            ],
            pins: vec![
                p("In orphan", "https://example.com/a", true, Some("A")),
                p("Lost", "https://example.com/b", true, Some("nowhere")),
            ],
            ..Default::default()
        };
        let o = outline(&html(&Bundle::new(vec![Profile {
            name: "P".into(),
            spaces: vec![space],
            ..Default::default()
        }])));
        assert_eq!(at(&o, 2), ["Orphan", "Lost"]);
        assert_eq!(at(&o, 3), ["In orphan"]);
    }

    #[test]
    fn several_profiles_name_their_shared_folders() {
        let mut bundle = sample();
        bundle.profiles.push(Profile {
            name: "Club".into(),
            every_space: vec![p("Chat", "https://chat.example.com/", false, None)],
            spaces: vec![Space {
                name: "Games".into(),
                ..Default::default()
            }],
        });
        let o = outline(&html(&bundle));
        assert_eq!(
            at(&o, 1),
            [
                "Every Space (Personal)",
                "Every Space (Club)",
                "Work & <Play>",
                "Home",
                "Games"
            ]
        );
    }

    #[test]
    fn the_spaces_file_reads_back_as_it_was_written() {
        let bundle = sample();
        let read = super::bundle(&json(&bundle)).unwrap();
        assert_eq!(read.profiles, bundle.profiles);
        assert!(super::bundle(br#"{"history": []}"#).is_none());
        assert!(
            super::bundle(
                br#"{"format": "other", "version": 1, "exported": "2026-01-01T00:00:00Z", "profiles": []}"#
            )
            .is_none()
        );
        let text = String::from_utf8(json(&bundle)).unwrap();
        assert!(text.contains("\"everySpace\""), "upstream's own key names");
        assert!(
            text.contains("https://cal.example.com/"),
            "slashes as they are"
        );
    }
}
