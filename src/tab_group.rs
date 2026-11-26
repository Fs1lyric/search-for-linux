//! Port of TabGroup.swift: a named section of ordinary tabs in one space's
//! tab layout. Its tabs remain ordinary tabs; their own group ids describe
//! membership.

use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TabGroup {
    pub id: String,
    pub name: String,
    /// A group saved without its folded state is an open one.
    #[serde(default)]
    pub collapsed: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub colour: Option<i64>,
}

/// The number an extension knows the group by, as Chrome numbers its groups.
/// Taken from the identifier, so it stays the same for as long as the group
/// lasts, across launches too, with nothing to keep.
pub fn number(id: &str) -> i64 {
    let hex: String = id
        .chars()
        .filter(|c| c.is_ascii_hexdigit())
        .take(8)
        .collect();
    let b = u32::from_str_radix(&format!("{hex:0<8}"), 16)
        .unwrap_or(0)
        .to_be_bytes();
    let n = ((b[0] & 0x7F) as i64) << 24 | (b[1] as i64) << 16 | (b[2] as i64) << 8 | b[3] as i64;
    if n == 0 { 1 } else { n }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_group_saved_without_folding_is_open() {
        let g: TabGroup = serde_json::from_str(r#"{"id":"A","name":"Work"}"#).unwrap();
        assert!(!g.collapsed);
        assert_eq!(g.colour, None);
    }

    #[test]
    fn number_comes_from_the_id() {
        assert_eq!(number("FF000001-0000-0000-0000-000000000000"), 0x7F000001);
        assert_eq!(number("00000000-0000-0000-0000-000000000000"), 1);
        assert_eq!(number("12345678-aaaa-bbbb-cccc-dddddddddddd"), 0x12345678);
    }
}
