//! Port of ImportSession.swift: the tabs a Chromium browser has open, and
//! their tab groups, read from the newest "Session_*" file in a profile's
//! Sessions/ folder (or the older "Current Session" beside it).
//!
//! Read-only, and the file is read whole through the same checked,
//! size-capped read every other import uses, so a browser that is running
//! and still writing it is never touched, and what is read is a copy of it
//! as it stood.
//!
//! A session file is SNSS: "SNSS", a version, then frames — a size, a
//! command and the command's bytes — appended as the browser goes. Only the
//! commands that say what is open are read; any other is passed over by its
//! size. A torn frame at the end ends the read; a file that isn't SNSS, or
//! is encrypted, has nothing to bring.
//!
//! Nothing of the file is platform's: this is upstream's reader, field for
//! field, in Rust.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

/// At most this many tabs come over, so a session of thousands doesn't make
/// thousands of tabs at once.
pub const LIMIT: usize = 300;

/// A tab group's id, as Chromium writes it: two halves of a token.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub struct Token {
    pub high: u64,
    pub low: u64,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Tab {
    pub url: String,
    pub title: String,
    pub pinned: bool,
    pub group: Option<Token>,
    /// The space it was open in, by the other browser's own id for it:
    /// Zen's workspace. None for a browser without spaces.
    pub space: Option<String>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Group {
    pub title: String,
    pub collapsed: bool,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Snapshot {
    /// Each open normal window's tabs, in the order they stand there.
    pub windows: Vec<Vec<Tab>>,
    /// The groups those tabs are in, by token. Only ones with tabs.
    pub groups: HashMap<Token, Group>,
    /// How many there were before the limit, when more than it.
    pub found: usize,
    /// The names of the spaces those tabs were open in, by the id a tab
    /// carries in `space`, for finding the space here of that name.
    pub space_names: HashMap<String, String>,
}

impl Snapshot {
    pub fn tabs(&self) -> usize {
        self.windows.iter().map(|w| w.len()).sum()
    }

    /// No more than `limit` tabs, window by window, and only the groups
    /// those still hold.
    pub fn capped(&self, limit: usize) -> Snapshot {
        let mut out = Snapshot {
            found: self.found.max(self.tabs()),
            space_names: self.space_names.clone(),
            ..Snapshot::default()
        };
        let mut room = limit;
        for window in &self.windows {
            if room == 0 {
                break;
            }
            let kept: Vec<Tab> = window.iter().take(room).cloned().collect();
            room -= kept.len();
            out.windows.push(kept);
        }
        for token in out
            .windows
            .iter()
            .flatten()
            .filter_map(|t| t.group)
            .collect::<HashSet<_>>()
        {
            if let Some(group) = self.groups.get(&token) {
                out.groups.insert(token, group.clone());
            }
        }
        out
    }
}

/// The commands that say what is open (components/sessions in Chromium).
mod command {
    pub const WINDOW: u8 = 0;
    pub const INDEX: u8 = 2;
    pub const NAVIGATION: u8 = 6;
    pub const SELECTED_NAVIGATION: u8 = 7;
    pub const WINDOW_TYPE: u8 = 9;
    pub const PINNED: u8 = 12;
    pub const TAB_CLOSED: u8 = 16;
    pub const WINDOW_CLOSED: u8 = 17;
    pub const PRUNED: u8 = 24;
    pub const GROUP: u8 = 25;
    pub const GROUP_METADATA: u8 = 27;
}

pub fn read(data: &[u8]) -> Snapshot {
    let mut file = Cursor::new(data);
    // The magic, then a version this reads: 1, or 3 with its marker.
    // Anything else — an encrypted file among them — is none to bring.
    if file.bytes(4) != Some(b"SNSS".as_slice()) || !matches!(file.i32(), Some(1) | Some(3)) {
        return Snapshot::default();
    }

    let mut window_of: HashMap<i32, i32> = HashMap::new();
    let mut window_tabs: HashMap<i32, HashSet<i32>> = HashMap::new();
    let mut window_order: Vec<i32> = vec![];
    let mut window_seen: HashSet<i32> = HashSet::new();
    let mut window_type: HashMap<i32, i32> = HashMap::new();
    let mut tab_index: HashMap<i32, i32> = HashMap::new();
    let mut tab_seen: HashMap<i32, usize> = HashMap::new();
    let mut entries: HashMap<i32, HashMap<i32, (String, String)>> = HashMap::new();
    let mut selected: HashMap<i32, i32> = HashMap::new();
    let mut pinned: HashSet<i32> = HashSet::new();
    let mut tab_group: HashMap<i32, Token> = HashMap::new();
    let mut meta: HashMap<Token, Group> = HashMap::new();

    macro_rules! note {
        ($tab:expr) => {{
            let next = tab_seen.len();
            tab_seen.entry($tab).or_insert(next);
        }};
    }

    while file.left() > 0 {
        let (Some(size),) = (file.u16(),) else { break };
        if size < 1 || file.left() < size as usize {
            break;
        }
        let (Some(id), Some(body)) = (file.u8(), file.bytes(size as usize - 1)) else {
            break;
        };
        let mut frame = Cursor::new(body);
        match id {
            command::WINDOW => {
                if let (Some(window), Some(tab)) = (frame.i32(), frame.i32()) {
                    if let Some(old) = window_of.get(&tab)
                        && let Some(set) = window_tabs.get_mut(old)
                    {
                        set.remove(&tab);
                    }
                    window_of.insert(tab, window);
                    window_tabs.entry(window).or_default().insert(tab);
                    if window_seen.insert(window) {
                        window_order.push(window);
                    }
                    note!(tab);
                }
            }
            command::INDEX => {
                if let (Some(tab), Some(index)) = (frame.i32(), frame.i32()) {
                    tab_index.insert(tab, index);
                    note!(tab);
                }
            }
            command::NAVIGATION => {
                // A pickle: its size, the tab, the entry's index, its
                // address, its title, then the page's own state, not needed.
                frame.skip(4);
                if let (Some(tab), Some(index), Some(url), Some(title)) =
                    (frame.i32(), frame.i32(), frame.utf8(), frame.utf16())
                {
                    entries.entry(tab).or_default().insert(index, (url, title));
                    note!(tab);
                }
            }
            command::SELECTED_NAVIGATION => {
                if let (Some(tab), Some(index)) = (frame.i32(), frame.i32()) {
                    selected.insert(tab, index);
                    note!(tab);
                }
            }
            command::WINDOW_TYPE => {
                if let (Some(window), Some(kind)) = (frame.i32(), frame.i32()) {
                    window_type.insert(window, kind);
                    if window_seen.insert(window) {
                        window_order.push(window);
                    }
                }
            }
            command::PINNED => {
                if let (Some(tab), Some(state)) = (frame.i32(), frame.u8()) {
                    if state != 0 {
                        pinned.insert(tab);
                    } else {
                        pinned.remove(&tab);
                    }
                    note!(tab);
                }
            }
            command::TAB_CLOSED => {
                if let Some(tab) = frame.i32() {
                    close_tab(
                        tab,
                        &mut window_of,
                        &mut window_tabs,
                        &mut tab_index,
                        &mut entries,
                        &mut selected,
                        &mut pinned,
                        &mut tab_group,
                    );
                }
            }
            command::WINDOW_CLOSED => {
                if let Some(window) = frame.i32() {
                    window_type.remove(&window);
                    for tab in window_tabs.remove(&window).unwrap_or_default() {
                        close_tab(
                            tab,
                            &mut window_of,
                            &mut window_tabs,
                            &mut tab_index,
                            &mut entries,
                            &mut selected,
                            &mut pinned,
                            &mut tab_group,
                        );
                    }
                }
            }
            command::PRUNED => {
                // Entries [index, index + count) are gone, and the ones
                // after them move down by count, as Chromium does. Only the
                // entries there are are looked at, whatever count the file
                // says.
                if let (Some(tab), Some(index), Some(count)) =
                    (frame.i32(), frame.i32(), frame.i32())
                    && index >= 0
                    && count > 0
                    && let Some(navs) = entries.get(&tab).cloned()
                {
                    let from = index as i64;
                    let end = from + count as i64;
                    let moved = |at: i64| -> Option<i32> {
                        if at < from {
                            Some(at as i32)
                        } else if at >= end {
                            Some((at - count as i64) as i32)
                        } else {
                            None
                        }
                    };
                    let mut kept: HashMap<i32, (String, String)> = HashMap::new();
                    for (at, entry) in navs {
                        if let Some(to) = moved(at as i64) {
                            kept.insert(to, entry);
                        }
                    }
                    entries.insert(tab, kept);
                    if let Some(current) = selected.get(&tab).copied() {
                        match moved(current as i64).or(if index > 0 {
                            Some(index - 1)
                        } else {
                            None
                        }) {
                            Some(to) => selected.insert(tab, to),
                            None => selected.remove(&tab),
                        };
                    }
                }
            }
            command::GROUP => {
                // A raw struct: the tab, padding for the token's alignment,
                // the token, and whether it is in a group at all.
                if let Some(tab) = frame.i32() {
                    frame.skip(4);
                    if let (Some(high), Some(low)) = (frame.u64(), frame.u64()) {
                        match frame.u8() {
                            Some(0) | None => tab_group.remove(&tab),
                            Some(_) => tab_group.insert(tab, Token { high, low }),
                        };
                    }
                    note!(tab);
                }
            }
            command::GROUP_METADATA => {
                // A pickle: its size, the token, the name, the colour, then
                // (in newer files) whether it is folded. Search's groups
                // have no colour.
                frame.skip(4);
                if let (Some(high), Some(low), Some(title)) =
                    (frame.u64(), frame.u64(), frame.utf16())
                {
                    frame.skip(4);
                    let collapsed = frame.i32().is_some_and(|c| c != 0);
                    meta.insert(Token { high, low }, Group { title, collapsed });
                }
            }
            _ => {}
        }
    }

    let mut snapshot = Snapshot::default();
    for window in window_order {
        // Popups, apps and devtools aren't tabs to keep. A window never
        // given a type is a normal one.
        if window_type.get(&window).is_some_and(|t| *t != 0) {
            continue;
        }
        let mut ids: Vec<i32> = window_tabs
            .get(&window)
            .cloned()
            .unwrap_or_default()
            .into_iter()
            .collect();
        ids.sort_by(|a, b| {
            let (x, y) = (
                tab_index.get(a).copied().unwrap_or(i32::MAX),
                tab_index.get(b).copied().unwrap_or(i32::MAX),
            );
            if x != y {
                x.cmp(&y)
            } else {
                tab_seen
                    .get(a)
                    .copied()
                    .unwrap_or(0)
                    .cmp(&tab_seen.get(b).copied().unwrap_or(0))
            }
        });
        let mut tabs: Vec<Tab> = vec![];
        for id in ids {
            let Some(navs) = entries.get(&id).filter(|n| !n.is_empty()) else {
                continue;
            };
            let at = selected
                .get(&id)
                .copied()
                .filter(|s| navs.contains_key(s))
                .or_else(|| navs.keys().copied().max());
            let Some(entry) = at.and_then(|a| navs.get(&a)) else {
                continue;
            };
            let Ok(url) = url::Url::parse(&entry.0) else {
                continue;
            };
            if url.scheme() != "http" && url.scheme() != "https" {
                continue;
            }
            // A pin is never in a group.
            let pin = pinned.contains(&id);
            tabs.push(Tab {
                url: entry.0.clone(),
                title: titled(&entry.1, Some(&entry.0)),
                pinned: pin,
                group: if pin {
                    None
                } else {
                    tab_group.get(&id).copied()
                },
                space: None,
            });
        }
        if !tabs.is_empty() {
            snapshot.windows.push(tabs);
        }
    }
    // Only groups that still have tabs; one never named gets a plain name.
    let mut unnamed = 0;
    let wanted: Vec<Token> = snapshot
        .windows
        .iter()
        .flatten()
        .filter_map(|t| t.group)
        .collect();
    for token in wanted {
        if snapshot.groups.contains_key(&token) {
            continue;
        }
        let found = meta.get(&token);
        let group = match found.filter(|g| !g.title.trim().is_empty()) {
            Some(g) => Group {
                title: titled(&g.title, None),
                collapsed: g.collapsed,
            },
            None => {
                unnamed += 1;
                Group {
                    title: format!("Group {unnamed}"),
                    collapsed: found.is_some_and(|g| g.collapsed),
                }
            }
        };
        snapshot.groups.insert(token, group);
    }
    snapshot.found = snapshot.tabs();
    snapshot
}

#[allow(clippy::too_many_arguments)]
fn close_tab(
    tab: i32,
    window_of: &mut HashMap<i32, i32>,
    window_tabs: &mut HashMap<i32, HashSet<i32>>,
    tab_index: &mut HashMap<i32, i32>,
    entries: &mut HashMap<i32, HashMap<i32, (String, String)>>,
    selected: &mut HashMap<i32, i32>,
    pinned: &mut HashSet<i32>,
    tab_group: &mut HashMap<i32, Token>,
) {
    if let Some(window) = window_of.remove(&tab)
        && let Some(set) = window_tabs.get_mut(&window)
    {
        set.remove(&tab);
    }
    tab_index.remove(&tab);
    entries.remove(&tab);
    selected.remove(&tab);
    pinned.remove(&tab);
    tab_group.remove(&tab);
}

/// A title fit to keep: trimmed, capped, never empty.
pub fn titled(title: &str, url: Option<&str>) -> String {
    let trimmed = title.trim();
    if !trimmed.is_empty() {
        return trimmed.chars().take(300).collect();
    }
    url.and_then(|u| {
        url::Url::parse(u)
            .ok()
            .and_then(|p| p.host_str().map(String::from))
    })
    .or_else(|| url.map(String::from))
    .unwrap_or_else(|| "Untitled".into())
}

/// Bytes a frame at a time, little-endian; a read past the end is None,
/// never a trap.
struct Cursor<'a> {
    data: &'a [u8],
    at: usize,
}

impl<'a> Cursor<'a> {
    fn new(data: &'a [u8]) -> Cursor<'a> {
        Cursor { data, at: 0 }
    }

    fn left(&self) -> usize {
        self.data.len() - self.at
    }

    fn bytes(&mut self, count: usize) -> Option<&'a [u8]> {
        if self.left() < count {
            return None;
        }
        let out = &self.data[self.at..self.at + count];
        self.at += count;
        Some(out)
    }

    fn skip(&mut self, count: usize) {
        self.at += count.min(self.left());
    }

    fn u8(&mut self) -> Option<u8> {
        self.bytes(1).map(|b| b[0])
    }

    fn u16(&mut self) -> Option<u16> {
        self.bytes(2).map(|b| u16::from_le_bytes([b[0], b[1]]))
    }

    fn i32(&mut self) -> Option<i32> {
        self.bytes(4)
            .map(|b| i32::from_le_bytes([b[0], b[1], b[2], b[3]]))
    }

    fn u64(&mut self) -> Option<u64> {
        self.bytes(8)
            .map(|b| u64::from_le_bytes(b.try_into().unwrap()))
    }

    /// A pickle string: a byte count, the bytes, padding to four.
    fn utf8(&mut self) -> Option<String> {
        let count = self.i32()?;
        if count < 0 {
            return None;
        }
        let bytes = self.bytes(count as usize)?.to_vec();
        self.skip((4 - (count as usize) % 4) % 4);
        Some(String::from_utf8_lossy(&bytes).into_owned())
    }

    /// A pickle string16: a unit count, UTF-16LE, padding to four. A lone
    /// surrogate becomes the replacement character.
    fn utf16(&mut self) -> Option<String> {
        let count = self.i32()?;
        if count < 0 || (count as usize).saturating_mul(2) > self.left() {
            return None;
        }
        let bytes = self.bytes(count as usize * 2)?.to_vec();
        self.skip((4 - (count as usize * 2) % 4) % 4);
        let units: Vec<u16> = bytes
            .chunks_exact(2)
            .map(|c| u16::from_le_bytes([c[0], c[1]]))
            .collect();
        Some(String::from_utf16_lossy(&units))
    }
}

// MARK: - the profile's own file

/// The open tabs and tab groups of one profile, or of every one when
/// `profile` is None, from the newest session file in each, at most LIMIT
/// of them (Chromium.sessions).
pub fn sessions(source: &crate::import_chromium::Source, profile: Option<&str>) -> Snapshot {
    let mut all = Snapshot::default();
    for folder in source.profiles_only(profile) {
        let Some(data) = session_data(&folder, source) else {
            continue;
        };
        let read = read(&data);
        all.windows.extend(read.windows);
        all.found += read.found;
        // Tokens are random per group, so two profiles never share one.
        for (token, group) in read.groups {
            all.groups.entry(token).or_insert(group);
        }
    }
    all.capped(LIMIT)
}

/// The newest "Session_*" in Sessions/, or "Current Session" in an older
/// profile, through the same checked read as every other import file: a
/// regular file, no link followed, inside the browser's folder.
fn session_data(folder: &Path, source: &crate::import_chromium::Source) -> Option<Vec<u8>> {
    if let Some(dir) = source.file("Sessions", Some(folder))
        && let Ok(names) = std::fs::read_dir(&dir)
    {
        let mut found: Vec<(std::time::SystemTime, String, PathBuf)> = vec![];
        for entry in names.flatten() {
            let name = entry.file_name().to_string_lossy().to_string();
            if !name.starts_with("Session_") {
                continue;
            }
            let Some(file) = source.file(&format!("Sessions/{name}"), Some(folder)) else {
                continue;
            };
            let Ok(info) = std::fs::symlink_metadata(&file) else {
                continue;
            };
            if !info.is_file() {
                continue;
            }
            found.push((info.modified().unwrap_or(std::time::UNIX_EPOCH), name, file));
        }
        found.sort_by(|a, b| a.0.cmp(&b.0).then(a.1.cmp(&b.1)));
        if let Some((_, _, file)) = found.last()
            && let Some(data) = capped_read(file)
        {
            return Some(data);
        }
    }
    source
        .file("Current Session", Some(folder))
        .and_then(|f| capped_read(&f))
}

/// At most 64 MB, and only a regular file: a link is read as nothing.
fn capped_read(file: &Path) -> Option<Vec<u8>> {
    let info = std::fs::symlink_metadata(file).ok()?;
    if !info.is_file() || info.len() > 64 << 20 {
        return None;
    }
    std::fs::read(file).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    // MARK: - writing the vectors, as upstream's SessionImportTests does:
    // by hand, field by field the way Chromium writes them, so a wrong
    // offset fails here rather than in someone's browser.

    fn w16(v: u16, out: &mut Vec<u8>) {
        out.extend(v.to_le_bytes());
    }
    fn wi32(v: i32, out: &mut Vec<u8>) {
        out.extend(v.to_le_bytes());
    }
    fn wu64(v: u64, out: &mut Vec<u8>) {
        out.extend(v.to_le_bytes());
    }
    /// A pickle string: a byte count, the bytes, padding to four.
    fn wstr(s: &str, out: &mut Vec<u8>) {
        let bytes = s.as_bytes();
        wi32(bytes.len() as i32, out);
        out.extend(bytes);
        out.extend(std::iter::repeat_n(0u8, (4 - bytes.len() % 4) % 4));
    }
    /// A pickle string16: a unit count, UTF-16LE, padding to four.
    fn wstr16(s: &str, out: &mut Vec<u8>) {
        let units: Vec<u16> = s.encode_utf16().collect();
        wi32(units.len() as i32, out);
        for u in &units {
            out.extend(u.to_le_bytes());
        }
        out.extend(std::iter::repeat_n(0u8, (4 - (units.len() * 2) % 4) % 4));
    }
    fn frame(id: u8, body: &[u8]) -> Vec<u8> {
        let mut out = vec![];
        w16(body.len() as u16 + 1, &mut out);
        out.push(id);
        out.extend(body);
        out
    }
    fn raw(ints: &[i32]) -> Vec<u8> {
        let mut out = vec![];
        for v in ints {
            wi32(*v, &mut out);
        }
        out
    }
    /// An UpdateTabNavigation for one entry: tab, entry index, URL, title.
    fn navigation(tab: i32, index: i32, url: &str, title: &str) -> Vec<u8> {
        let mut body = vec![];
        wi32(0, &mut body); // the pickle's size, unread
        wi32(tab, &mut body);
        wi32(index, &mut body);
        wstr(url, &mut body);
        wstr16(title, &mut body);
        frame(6, &body)
    }
    /// A SetTabGroup: tab, alignment padding, token, still grouped or not.
    fn grouping(tab: i32, high: u64, low: u64, grouped: bool) -> Vec<u8> {
        let mut body = vec![];
        wi32(tab, &mut body);
        wi32(0, &mut body);
        wu64(high, &mut body);
        wu64(low, &mut body);
        body.push(u8::from(grouped));
        frame(25, &body)
    }
    /// A SetTabGroupMetadata2: token, title, colour, folded, saved.
    fn metadata(high: u64, low: u64, title: &str, collapsed: bool) -> Vec<u8> {
        let mut body = vec![];
        wi32(0, &mut body);
        wu64(high, &mut body);
        wu64(low, &mut body);
        wstr16(title, &mut body);
        wi32(1, &mut body);
        wi32(i32::from(collapsed), &mut body);
        wi32(0, &mut body);
        frame(27, &body)
    }
    fn session(frames: &[Vec<u8>]) -> Vec<u8> {
        let mut out = b"SNSS".to_vec();
        wi32(3, &mut out);
        for f in frames {
            out.extend(f);
        }
        out
    }

    #[test]
    fn windows_tabs_and_groups() {
        let data = session(&[
            frame(9, &raw(&[7, 0])), // window 7, normal
            frame(0, &raw(&[7, 101])),
            frame(2, &raw(&[101, 1])),
            navigation(101, 0, "https://b.example/", "B"),
            frame(7, &raw(&[101, 0])),
            frame(0, &raw(&[7, 100])),
            frame(2, &raw(&[100, 0])),
            navigation(100, 0, "https://a.example/", "A"),
            grouping(100, 1, 2, true),
            grouping(101, 1, 2, true),
            metadata(1, 2, "Work", true),
            frame(0, &raw(&[7, 102])),
            frame(2, &raw(&[102, 2])),
            navigation(102, 0, "https://c.example/", "C"),
            frame(12, &[raw(&[102]), vec![1]].concat()), // pinned
            // A popup window's tabs are its own business.
            frame(9, &raw(&[8, 1])),
            frame(0, &raw(&[8, 200])),
            navigation(200, 0, "https://popup.example/", "P"),
            // A closed tab leaves nothing behind.
            frame(0, &raw(&[7, 103])),
            navigation(103, 0, "https://gone.example/", "Gone"),
            frame(16, &raw(&[103])),
            // Not a page to keep.
            frame(0, &raw(&[7, 104])),
            frame(2, &raw(&[104, 3])),
            navigation(104, 0, "chrome://newtab/", "New Tab"),
        ]);
        let read = read(&data);
        assert_eq!(read.windows.len(), 1);
        let tabs = &read.windows[0];
        assert_eq!(
            tabs.iter().map(|t| t.url.as_str()).collect::<Vec<_>>(),
            [
                "https://a.example/",
                "https://b.example/",
                "https://c.example/"
            ]
        );
        assert_eq!(tabs[0].title, "A");
        assert!(!tabs[0].pinned);
        assert!(tabs[2].pinned);
        // Pins are never in a group, even a grouped one.
        assert_eq!(read.groups.len(), 1);
        let token = Token { high: 1, low: 2 };
        assert_eq!(read.groups[&token].title, "Work");
        assert!(read.groups[&token].collapsed);
        assert_eq!(tabs[0].group, Some(token));
        assert_eq!(tabs[1].group, Some(token));
        assert_eq!(tabs[2].group, None);
        assert_eq!(read.tabs(), 3);
    }

    #[test]
    fn the_entry_showing_ungrouping_and_short_metadata() {
        let mut short = vec![];
        wi32(0, &mut short);
        wu64(9, &mut short);
        wu64(9, &mut short);
        wstr16("Short", &mut short);
        wi32(2, &mut short);
        let data = session(&[
            frame(0, &raw(&[7, 105])),
            frame(2, &raw(&[105, 0])),
            navigation(105, 0, "https://old.example/", "Old"),
            navigation(105, 1, "https://new.example/", "New"),
            frame(7, &raw(&[105, 0])), // went back: the old entry shows
            frame(0, &raw(&[7, 106])),
            grouping(106, 5, 6, true),
            navigation(106, 0, "https://g.example/", "G"),
            grouping(106, 5, 6, false),
            // Metadata from before folding was stored: name and colour only.
            frame(27, &short),
            frame(0, &raw(&[7, 107])),
            grouping(107, 9, 9, true),
            navigation(107, 0, "https://h.example/", "H"),
        ]);
        let read = read(&data);
        let tabs: Vec<&Tab> = read.windows.iter().flatten().collect();
        assert_eq!(
            tabs.iter()
                .find(|t| t.url == "https://old.example/")
                .map(|t| t.title.as_str()),
            Some("Old")
        );
        assert!(!tabs.iter().any(|t| t.url == "https://new.example/"));
        assert_eq!(
            tabs.iter()
                .find(|t| t.url == "https://g.example/")
                .and_then(|t| t.group),
            None
        );
        let short = &read.groups[&Token { high: 9, low: 9 }];
        assert_eq!(short.title, "Short");
        assert!(!short.collapsed);
        // Ungrouped away, the group has no tabs and is gone with it.
        assert!(!read.groups.contains_key(&Token { high: 5, low: 6 }));
    }

    #[test]
    fn a_torn_tail_unknown_commands_and_other_versions() {
        let good = session(&[
            frame(0, &raw(&[7, 101])),
            navigation(101, 0, "https://a.example/", "A"),
            frame(99, &raw(&[1, 2, 3])), // a newer Chrome's command
        ]);
        let mut torn = good.clone();
        torn.extend([0x20, 0x00, 6]); // a frame Chrome never finished
        assert_eq!(read(&torn).tabs(), 1);

        let mut magic = b"X NSS".to_vec();
        wi32(3, &mut magic);
        assert!(read(&magic).windows.is_empty());

        let mut encrypted = b"SNSS".to_vec();
        wi32(5, &mut encrypted);
        assert!(read(&encrypted).windows.is_empty(), "an encrypted file");

        assert!(read(&[]).windows.is_empty());
    }

    #[test]
    fn a_huge_prune_count_is_quick_and_shifts_the_entries_after_it() {
        let started = std::time::Instant::now();
        let data = session(&[
            frame(0, &raw(&[7, 110])),
            navigation(110, 0, "https://one.example/", "One"),
            navigation(110, 1, "https://two.example/", "Two"),
            navigation(110, 2, "https://three.example/", "Three"),
            frame(7, &raw(&[110, 2])),
            // Pretends a billion entries went: only the ones there are count.
            frame(24, &raw(&[110, 0, 1_000_000_000])),
            frame(0, &raw(&[7, 111])),
            navigation(111, 0, "https://a.example/", "A"),
            navigation(111, 1, "https://b.example/", "B"),
            frame(7, &raw(&[111, 1])),
            frame(24, &raw(&[111, 0, 1])),
        ]);
        let read = read(&data);
        assert!(started.elapsed().as_secs() < 2, "a count is not a loop");
        let tabs: Vec<&Tab> = read.windows.iter().flatten().collect();
        // Everything of 110 was pruned away.
        assert!(!tabs.iter().any(|t| t.url.contains("three.example")));
        // 111's entry 1 moved down to 0, and still shows.
        assert_eq!(
            tabs.iter().map(|t| t.url.as_str()).collect::<Vec<_>>(),
            ["https://b.example/"]
        );
    }

    #[test]
    fn at_most_the_limit_come_over() {
        let mut frames: Vec<Vec<u8>> = vec![];
        for i in 0..(LIMIT as i32 + 20) {
            frames.push(frame(0, &raw(&[7, 1000 + i])));
            frames.push(frame(2, &raw(&[1000 + i, i])));
            frames.push(navigation(
                1000 + i,
                0,
                &format!("https://example.test/{i}"),
                "Page",
            ));
        }
        let read = read(&session(&frames));
        assert_eq!(read.tabs(), LIMIT + 20);
        let capped = read.capped(LIMIT);
        assert_eq!(capped.tabs(), LIMIT);
        assert_eq!(capped.found, LIMIT + 20, "what there was, before the cap");
    }

    #[test]
    fn a_title_is_trimmed_capped_and_never_empty() {
        assert_eq!(titled("  Spaced  ", None), "Spaced");
        assert_eq!(
            titled("", Some("https://example.test/page")),
            "example.test"
        );
        assert_eq!(titled("", None), "Untitled");
        assert_eq!(titled(&"x".repeat(400), None).chars().count(), 300);
    }
}
