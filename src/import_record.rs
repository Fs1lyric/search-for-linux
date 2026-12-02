//! Port of ImportRecord.swift: what was brought over from each browser, and
//! when. The sheet says so beside the browser, and "Replace" takes back out
//! exactly the bookmarks that came from it. Kept by the browser's name,
//! whichever profile; only imports made since this was kept have one — an
//! older one is never guessed at.

use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

const KEY: &str = "import.records";

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ImportRecord {
    pub date: f64,
    #[serde(default)]
    pub bookmarks: i64,
    #[serde(default)]
    pub places: i64,
    #[serde(default)]
    pub passwords: i64,
    /// Every bookmark and folder an import from it added, still to be found
    /// or not.
    #[serde(default, rename = "bookmarkIDs")]
    pub bookmark_ids: Vec<String>,
    /// Arc's spaces made, and its pins and pinned tabs brought (see
    /// `take_arc`). Absent in a record from before they were kept.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub spaces: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pinned: Option<i64>,
}

/// What an import from `name` just added, on top of what was noted before.
#[derive(Default)]
pub struct Added {
    pub bookmark_ids: Vec<String>,
    pub bookmarks: i64,
    pub places: i64,
    pub passwords: i64,
    pub spaces: i64,
    pub pinned: i64,
}

pub fn of(name: &str) -> Option<ImportRecord> {
    all().remove(name)
}

pub fn all() -> BTreeMap<String, ImportRecord> {
    crate::store::settings().get(KEY).unwrap_or_default()
}

fn write(records: &BTreeMap<String, ImportRecord>) {
    crate::store::settings().set_codable(KEY, records);
}

pub fn note(name: &str, added: Added) {
    let mut records = all();
    let record = records.entry(name.to_string()).or_default();
    record.date = crate::session::now();
    record.bookmarks += added.bookmarks;
    record.places += added.places;
    record.passwords += added.passwords;
    record.bookmark_ids.extend(added.bookmark_ids);
    if added.spaces > 0 {
        record.spaces = Some(record.spaces.unwrap_or(0) + added.spaces);
    }
    if added.pinned > 0 {
        record.pinned = Some(record.pinned.unwrap_or(0) + added.pinned);
    }
    write(&records);
}

/// Its bookmarks taken back out: what is recorded of them goes too.
pub fn forget_bookmarks(name: &str) {
    let mut records = all();
    if let Some(record) = records.get_mut(name) {
        record.bookmark_ids.clear();
        record.bookmarks = 0;
    }
    write(&records);
}

/// A record is forgotten whole when its browser is taken off the sheet.
pub fn forget(name: &str) {
    let mut records = all();
    records.remove(name);
    write(&records);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fresh(name: &str) {
        forget(name);
    }

    /// Nothing is guessed at: a browser never imported from has no record.
    #[test]
    fn only_what_was_imported_has_a_record() {
        // The records live in the one settings map every test shares: run
        // on the shared thread so two of them never read-modify-write at once.
        crate::move_picked::tests::on_webkit(|| {
            fresh("Never");
            assert!(of("Never").is_none());
        });
    }

    /// Each import adds to the one before, and the date is the last one's.
    #[test]
    fn an_import_adds_to_the_one_before() {
        // The records live in the one settings map every test shares: run
        // on the shared thread so two of them never read-modify-write at once.
        crate::move_picked::tests::on_webkit(|| {
            let name = "RecordTest";
            fresh(name);
            note(
                name,
                Added {
                    bookmark_ids: vec!["a".into(), "b".into()],
                    bookmarks: 2,
                    places: 10,
                    passwords: 1,
                    ..Added::default()
                },
            );
            note(
                name,
                Added {
                    bookmark_ids: vec!["c".into()],
                    bookmarks: 1,
                    places: 5,
                    ..Added::default()
                },
            );
            let r = of(name).expect("a record");
            assert_eq!(r.bookmarks, 3);
            assert_eq!(r.places, 15);
            assert_eq!(r.passwords, 1);
            assert_eq!(r.bookmark_ids, vec!["a", "b", "c"]);
            assert!(r.date > 0.0);
            // Arc's own counts are absent until an import brings some.
            assert_eq!(r.spaces, None);
            assert_eq!(r.pinned, None);
            note(
                name,
                Added {
                    spaces: 2,
                    pinned: 7,
                    ..Added::default()
                },
            );
            let r = of(name).expect("a record");
            assert_eq!(r.spaces, Some(2));
            assert_eq!(r.pinned, Some(7));
            fresh(name);
        });
    }

    /// Replace: the bookmarks it added are taken out, and so is their count.
    #[test]
    fn replacing_forgets_its_bookmarks_only() {
        // The records live in the one settings map every test shares: run
        // on the shared thread so two of them never read-modify-write at once.
        crate::move_picked::tests::on_webkit(|| {
            let name = "ReplaceTest";
            fresh(name);
            note(
                name,
                Added {
                    bookmark_ids: vec!["a".into()],
                    bookmarks: 1,
                    places: 4,
                    passwords: 2,
                    ..Added::default()
                },
            );
            forget_bookmarks(name);
            let r = of(name).expect("a record");
            assert!(r.bookmark_ids.is_empty());
            assert_eq!(r.bookmarks, 0);
            assert_eq!(r.places, 4, "what it brought besides stays said");
            assert_eq!(r.passwords, 2);
            fresh(name);
        });
    }
}
