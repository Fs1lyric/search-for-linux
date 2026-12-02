//! Port of BookmarksFile.swift: a bookmarks file, as every browser exports
//! one. Chrome, Safari, Firefox, Arc and the rest all write the same old
//! Netscape format, an HTML page of nested lists. It is the one way in from a
//! browser Search can't read directly, or from another computer.
//!
//! ```text
//!     <DT><H3>Folder</H3>
//!     <DL><p>
//!         <DT><A HREF="https://example.com/">Example</A>
//!     </DL><p>
//! ```
//!
//! Read loosely, as browsers write it loosely: tags in any case, paragraphs
//! and closing tags left out, attributes in any order. Only http and https
//! addresses are kept, as the other imports do.

use crate::bookmarks::Bookmark;
use crate::import_file::{Cancelled, Control, Error};
use regex::Regex;
use std::path::Path;
use std::sync::LazyLock;

pub type ProgressFn<'a> = &'a dyn Fn(&str, usize, Option<usize>);

/// A cancellable form used by the file importer. The progress closure gets
/// stage names and work deltas, never bookmark contents.
pub fn read(
    url: &Path,
    control: &Control,
    progress: ProgressFn,
) -> Result<Option<Vec<Bookmark>>, Error> {
    let data = crate::import_file::read_data(url, control, &mut |completed, total| {
        progress("Reading bookmark file", completed, total)
    })?;
    control.check_cancellation()?;
    let text = match String::from_utf8(data) {
        Ok(t) => t,
        // ISO Latin 1: every byte is its own character.
        Err(e) => e.into_bytes().iter().map(|&b| b as char).collect(),
    };
    if !text.to_ascii_uppercase().contains("<DL") {
        return Ok(None);
    }
    Ok(Some(parse_with(&text, control, progress)?))
}

pub fn parse(text: &str) -> Vec<Bookmark> {
    parse_with(text, &Control::default(), &|_, _, _| {}).unwrap_or_default()
}

/// Upstream counts NSString (UTF-16) lengths for progress.
fn utf16_len(s: &str) -> usize {
    s.encode_utf16().count()
}

struct List {
    title: Option<String>,
    nodes: Vec<Bookmark>,
}

/// Parses matching tags as they are found, so cancellation remains
/// responsive even for very large exported bookmark files.
pub fn parse_with(
    text: &str,
    control: &Control,
    progress: ProgressFn,
) -> Result<Vec<Bookmark>, Cancelled> {
    control.check_cancellation()?;
    // One pass over the tags that matter. A folder's heading is kept until
    // its list opens; a list that closes hands its pages to the folder that
    // holds it.
    let length = utf16_len(text);
    let mut stack: Vec<List> = Vec::new();
    let mut root: Vec<Bookmark> = Vec::new();
    let mut heading: Option<String> = None;
    // The bookmarks bar, as Chrome and Firefox mark it: its pages go to the
    // top, as bringing Chrome's in directly puts them.
    let mut bar = false;

    fn append(stack: &mut [List], root: &mut Vec<Bookmark>, node: Bookmark) {
        match stack.last_mut() {
            Some(top) => top.nodes.push(node),
            None => root.push(node),
        }
    }

    fn close(stack: &mut Vec<List>, root: &mut Vec<Bookmark>, list: List) {
        if let Some(title) = list.title {
            append(stack, root, Bookmark::folder(&title, list.nodes));
        } else if stack.is_empty() {
            root.extend(list.nodes);
        } else {
            let top = stack.len() - 1;
            stack[top].nodes.extend(list.nodes);
        }
    }

    let mut parsed_through = 0usize;
    for caps in TAG_EXPRESSION.captures_iter(text) {
        control.check_cancellation()?;
        let whole = caps.get(0).unwrap();
        parsed_through = parsed_through.max(utf16_len(&text[..whole.end()]));
        let tag = if caps.get(1).is_some() {
            Some(("H3", caps.get(1), caps.get(2)))
        } else if caps.get(3).is_some() {
            Some(("A", caps.get(3), caps.get(4)))
        } else {
            None
        };
        if let Some((tag, attributes, title)) = tag {
            let attributes = attributes.map(|m| m.as_str()).unwrap_or("");
            let title = clean(title.map(|m| m.as_str()).unwrap_or(""));
            if tag == "H3" {
                heading = Some(title);
                bar = attribute(&TOOLBAR_EXPRESSION, attributes).map(|a| a.to_lowercase())
                    == Some("true".into());
            } else if let Some(href) = attribute(&HREF_EXPRESSION, attributes) {
                if let Ok(url) = url::Url::parse(&href) {
                    if url.scheme() == "http" || url.scheme() == "https" {
                        let name = if title.is_empty() {
                            url.host_str()
                                .map(String::from)
                                .unwrap_or_else(|| href.clone())
                        } else {
                            title
                        };
                        append(&mut stack, &mut root, Bookmark::site(&name, &href));
                    }
                }
            }
        } else if caps.get(5).map(|m| m.as_str()).unwrap_or("").is_empty() {
            // <DL>: the list of the folder just named, or, the first time,
            // of the file itself. Past a depth no one files at, a list's
            // pages join the folder that holds it, so a file nested without
            // end can't be too deep to keep.
            let title = if stack.len() >= 64
                || (heading.is_none() && stack.is_empty() && root.is_empty())
                || (bar && stack.len() <= 1)
            {
                None
            } else {
                Some(heading.clone().unwrap_or_else(|| "Folder".into()))
            };
            stack.push(List {
                title,
                nodes: Vec::new(),
            });
            heading = None;
            bar = false;
        } else if let Some(list) = stack.pop() {
            // </DL>
            close(&mut stack, &mut root, list);
        }
        progress("Parsing bookmarks", parsed_through, Some(length));
    }
    control.check_cancellation()?;
    progress("Parsing bookmarks", length, Some(length));
    // A file cut short: what was open still counts.
    while let Some(list) = stack.pop() {
        control.check_cancellation()?;
        close(&mut stack, &mut root, list);
    }
    Ok(root)
}

// Upstream's `<(H3|A)\b([^>]*)>(.*?)</\1\s*>|<(/?)DL\b[^>]*>`, with the
// back reference spelled out (the regex crate has none).
static TAG_EXPRESSION: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?is)<H3\b([^>]*)>(.*?)</H3\s*>|<A\b([^>]*)>(.*?)</A\s*>|<(/?)DL\b[^>]*>").unwrap()
});
static HREF_EXPRESSION: LazyLock<Regex> = LazyLock::new(|| attribute_expression("HREF"));
static TOOLBAR_EXPRESSION: LazyLock<Regex> =
    LazyLock::new(|| attribute_expression("PERSONAL_TOOLBAR_FOLDER"));
static NUMBERED_ENTITY_EXPRESSION: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"&#(x?)([0-9a-fA-F]+);").unwrap());
static MARKUP: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"<[^>]*>").unwrap());

fn attribute_expression(name: &str) -> Regex {
    Regex::new(&format!(
        r#"(?i){name}\s*=\s*("([^"]*)"|'([^']*)'|([^\s>]+))"#
    ))
    .unwrap()
}

fn attribute(expression: &Regex, text: &str) -> Option<String> {
    let caps = expression.captures(text)?;
    (2..=4)
        .find_map(|g| caps.get(g))
        .map(|m| decode(m.as_str()))
}

/// A title without any markup left in it, its entities decoded.
fn clean(text: &str) -> String {
    let bare = MARKUP.replace_all(text, "");
    decode(&bare).trim().to_string()
}

fn replace_ci(text: &str, entity: &str, with: &str) -> String {
    let re = Regex::new(&format!("(?i){}", regex::escape(entity))).unwrap();
    re.replace_all(text, regex::NoExpand(with)).into_owned()
}

fn decode(text: &str) -> String {
    if !text.contains('&') {
        return text.to_string();
    }
    let mut out = text.to_string();
    for (entity, character) in [
        ("&lt;", "<"),
        ("&gt;", ">"),
        ("&quot;", "\""),
        ("&#39;", "'"),
        ("&apos;", "'"),
        ("&nbsp;", " "),
    ] {
        out = replace_ci(&out, entity, character);
    }
    // Numbered ones, then the ampersand itself last, so "&amp;lt;" stays "&lt;".
    out = NUMBERED_ENTITY_EXPRESSION
        .replace_all(&out, |c: &regex::Captures| {
            let hex = &c[1] == "x";
            u32::from_str_radix(&c[2], if hex { 16 } else { 10 })
                .ok()
                .and_then(char::from_u32)
                .map(String::from)
                .unwrap_or_else(|| c[0].to_string())
        })
        .into_owned();
    replace_ci(&out, "&amp;", "&")
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::Cell;

    #[test]
    fn bookmarks_parser_keeps_netscape_folders_and_decoded_titles() {
        let html = r#"
        <DL><p>
          <DT><H3 PERSONAL_TOOLBAR_FOLDER="true">Bookmarks Bar</H3><DL><p>
            <DT><A HREF="https://example.com/?a=1&amp;b=2">A &amp; B</A>
          </DL><p>
          <DT><H3>Folder &amp; one</H3><DL><p>
            <DT><A HREF="https://inside.example/">Nested</A>
          </DL><p>
        </DL>
        "#;
        let bookmarks = parse(html);
        let titles: Vec<_> = bookmarks.iter().map(|b| b.title.as_str()).collect();
        assert_eq!(titles, ["A & B", "Folder & one"]);
        assert_eq!(
            bookmarks[0].url.as_deref(),
            Some("https://example.com/?a=1&b=2")
        );
        let nested: Vec<_> = bookmarks[1]
            .children
            .as_ref()
            .unwrap()
            .iter()
            .map(|b| b.title.as_str())
            .collect();
        assert_eq!(nested, ["Nested"]);
    }

    #[test]
    fn html_parser_progress_can_cancel_during_regex_enumeration() {
        let html = format!(
            "<DL>{}</DL>",
            (0..2_000)
                .map(|i| format!(r#"<DT><A HREF="https://example.com/{i}">Bookmark {i}</A>"#))
                .collect::<String>()
        );
        let control = Control::default();
        let through = Cell::new(0usize);
        let result = parse_with(&html, &control, &|stage, completed, _| {
            if stage == "Parsing bookmarks" {
                through.set(completed);
                if completed > 1_000 {
                    control.cancel();
                }
            }
        });
        assert_eq!(result, Err(Cancelled));
        assert!(through.get() > 1_000);
        assert!(through.get() < utf16_len(&html));
    }

    #[test]
    fn numbered_entities_and_amp_last() {
        assert_eq!(decode("&#65;&#x42;&amp;lt;"), "AB&lt;");
        assert_eq!(clean(" <b>Bold</b> &NBSP;x "), "Bold  x");
    }

    #[test]
    fn a_file_cut_short_still_counts_and_non_web_is_dropped() {
        let html = r#"<DL><p><DT><H3>Open</H3><DL><p><DT><A HREF="https://a.example/">A</A><DT><A HREF="javascript:alert(1)">J</A>"#;
        let b = parse(html);
        assert_eq!(b.len(), 1);
        assert_eq!(b[0].title, "Open");
        assert_eq!(b[0].children.as_ref().unwrap().len(), 1);
    }
}
