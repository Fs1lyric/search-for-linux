//! Port of Markdown.swift: markdown turned into the HTML reading mode shows
//! (see Reader.twin).
//!
//! What it draws is CommonMark and the GitHub additions people actually
//! write (tables, strikethrough, task lists, bare links), close enough
//! rather than to the letter, with upstream's two departures for MDX: four
//! spaces is not a code block, and a component's tags are read for what
//! they can give — a title, a link, a callout — and otherwise stepped over.
//!
//! Nothing from the markdown reaches the page as markup of its own. Every
//! piece of text is escaped, every tag written in the source is rebuilt
//! from a short list with its safe attributes only, and every address has
//! to be a web or mail one.
//!
//! NSRegularExpression is GLib's Regex here (PCRE, so upstream's
//! lookarounds hold); everything else is the same pass in the same order.

use std::collections::HashMap;

#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct Page {
    /// The page's heading, lifted out of the body so reading mode can set
    /// it the way it sets every title.
    pub title: Option<String>,
    pub html: String,
}

pub fn page(text: &str, base: Option<&url::Url>) -> Page {
    let mut lines = normalized(text);
    let mut title = front_matter(&mut lines);
    let mut parser = Parser::new(base.cloned());
    parser.references = references(&mut lines);
    let mut blocks = parser.blocks(&lines);

    // The first heading of the top level is the title, if it comes before
    // any section does.
    if let Some(first) = blocks.iter().position(|b| matches!(b, Block::Heading(..)))
        && let Block::Heading(1, text) = blocks[first].clone()
    {
        title = Some(plain(&text));
        blocks.remove(first);
    }
    let html = parser.render_all(&blocks, false);
    Page {
        title: title.filter(|t| !t.is_empty()),
        html,
    }
}

// MARK: - lines

fn normalized(text: &str) -> Vec<String> {
    let mut text = text
        .replace("\r\n", "\n")
        .replace('\r', "\n")
        .replace('\t', "    ")
        // Inline uses these two to hold its place; nobody writes them.
        .replace('\u{E000}', "")
        .replace('\u{E001}', "");
    if let Some(rest) = text.strip_prefix('\u{FEFF}') {
        text = rest.to_string();
    }
    text.split('\n').map(|l| l.to_string()).collect()
}

/// YAML at the very top, between two lines of dashes: what the site
/// publishes about the page. Only its title is of any use here.
fn front_matter(lines: &mut Vec<String>) -> Option<String> {
    if lines.first().map(|l| l.trim()) != Some("---") || lines.len() < 2 || !lines[1].contains(':') {
        return None;
    }
    let end = lines
        .iter()
        .enumerate()
        .skip(1)
        .find(|(_, l)| {
            let line = l.trim();
            line == "---" || line == "..."
        })
        .map(|(i, _)| i)?;
    let head: Vec<String> = lines[1..end].to_vec();
    lines.drain(0..=end);
    for line in head {
        if let Some(rest) = line.strip_prefix("title:") {
            let mut value = rest.trim().to_string();
            let quote = value.chars().next();
            if value.chars().count() >= 2
                && (quote == Some('"') || quote == Some('\''))
                && value.chars().next_back() == quote
            {
                let mut chars: Vec<char> = value.chars().collect();
                chars.pop();
                chars.remove(0);
                value = chars.into_iter().collect();
            }
            return Some(value);
        }
    }
    None
}

/// `[name]: address "title"` lines, wherever they are, taken out of the
/// text and kept for the links that name them.
fn references(lines: &mut Vec<String>) -> HashMap<String, (String, Option<String>)> {
    let mut found: HashMap<String, (String, Option<String>)> = HashMap::new();
    let mut fenced = false;
    lines.retain(|line| {
        let trimmed = line.trim();
        if trimmed.starts_with("```") || trimmed.starts_with("~~~") {
            fenced = !fenced;
        }
        if fenced || !trimmed.starts_with('[') {
            return true;
        }
        let Some(close) = trimmed.find("]:") else {
            return true;
        };
        let name = &trimmed[1..close];
        if name.is_empty() || name.contains(']') {
            return true;
        }
        let mut scanner = Scanner::new(&trimmed[close + 2..]);
        let Some((address, title)) = scanner.destination(None) else {
            return true;
        };
        found.entry(label(name)).or_insert((address, title));
        false
    });
    found
}

pub fn label(name: &str) -> String {
    name.to_lowercase()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

/// Text with the markup taken off, for a title.
fn plain(text: &str) -> String {
    let html = Inline::new(None, HashMap::new()).render(text);
    let mut bare = String::new();
    let mut inside = false;
    for c in html.chars() {
        match c {
            '<' => inside = true,
            '>' => inside = false,
            _ if !inside => bare.push(c),
            _ => {}
        }
    }
    unescape(&bare).trim().to_string()
}

// MARK: - escaping

pub fn escape(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&#39;"),
            _ => out.push(c),
        }
    }
    out
}

fn unescape(text: &str) -> String {
    if !text.contains('&') {
        return text.to_string();
    }
    text.replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&#39;", "'")
        .replace("&amp;", "&")
}

/// An address from the markdown, made whole against the twin's own and kept
/// only if it goes somewhere a link should: a web page, a mail, or a place
/// on this page. `javascript:` and its kind never get through.
pub fn address(raw: &str, base: Option<&url::Url>) -> Option<String> {
    let raw = raw.trim();
    if raw.is_empty() {
        return None;
    }
    if raw.starts_with('#') {
        return Some(raw.to_string());
    }
    let made = match base {
        Some(b) => url::Url::options().base_url(Some(b)).parse(raw).ok(),
        None => url::Url::parse(raw).ok(),
    };
    let url = made?;
    if !["http", "https", "mailto"].contains(&url.scheme()) {
        return None;
    }
    let mut made = url.to_string();
    // url::Url writes the root slash a bare host never had; Foundation's
    // absoluteString keeps the address as it was written.
    if url.path() == "/"
        && url.query().is_none()
        && url.fragment().is_none()
        && !raw.ends_with('/')
        && made.ends_with('/')
    {
        made.pop();
    }
    Some(made)
}

/// The id a heading is given, so that a contents list's `#links` land.
/// GitHub's way, which is what most of those links were written for.
pub fn slug(text: &str) -> String {
    plain(text)
        .to_lowercase()
        .chars()
        .filter(|c| c.is_alphanumeric() || *c == ' ' || *c == '-' || *c == '_')
        .map(|c| if c == ' ' { '-' } else { c })
        .collect()
}

// MARK: - blocks

#[derive(Clone, Debug)]
enum Block {
    Heading(usize, String),
    Paragraph(String),
    Code(Option<String>, String),
    Quote(Vec<Block>),
    List {
        ordered: bool,
        start: i64,
        items: Vec<Vec<Block>>,
        checks: Vec<Option<bool>>,
        tight: bool,
    },
    Rule,
    Table {
        head: Vec<String>,
        aligns: Vec<Option<String>>,
        rows: Vec<Vec<String>>,
    },
    /// A line of tags written in the source, rebuilt through Inline::tag.
    Html(String),
}

struct Parser {
    base: Option<url::Url>,
    references: HashMap<String, (String, Option<String>)>,
    /// Ids already given, so two headings of the same name don't share one.
    ids: HashMap<String, usize>,
}

#[derive(Clone, Copy, Debug)]
struct Marker {
    indent: usize,
    ordered: bool,
    start: i64,
    /// The character that makes the marker: -, * or +, or . or ) after a number.
    sign: char,
    /// Where an item's own text begins, counted from the line's start.
    content: usize,
}

fn indent_of(line: &str) -> usize {
    line.chars().take_while(|c| *c == ' ').count()
}

/// Characters dropped from the front of a line, as Swift's dropFirst does.
fn drop_first(line: &str, n: usize) -> String {
    line.chars().skip(n).collect()
}

impl Parser {
    fn new(base: Option<url::Url>) -> Parser {
        Parser {
            base,
            references: HashMap::new(),
            ids: HashMap::new(),
        }
    }

    // MARK: reading lines into blocks

    fn blocks(&mut self, lines: &[String]) -> Vec<Block> {
        let mut out: Vec<Block> = vec![];
        let mut i = 0;
        while i < lines.len() {
            let line = &lines[i];
            let trimmed = line.trim().to_string();
            if trimmed.is_empty() {
                i += 1;
                continue;
            }
            if let Some((fence, info)) = Self::fence(&trimmed) {
                let indent = indent_of(line);
                let mut body: Vec<String> = vec![];
                i += 1;
                while i < lines.len() {
                    let inner = &lines[i];
                    let bare = inner.trim();
                    if bare.starts_with(&fence)
                        && bare.chars().all(|c| Some(c) == fence.chars().next())
                    {
                        i += 1;
                        break;
                    }
                    // Code indented along with its fence comes back out with it.
                    let mut dropped = 0;
                    let mut text: &str = inner;
                    while dropped < indent && text.starts_with(' ') {
                        text = &text[1..];
                        dropped += 1;
                    }
                    body.push(text.to_string());
                    i += 1;
                }
                let language = info
                    .split(' ')
                    .next()
                    .filter(|s| !s.is_empty())
                    .map(|s| s.to_string());
                out.push(Block::Code(language, body.join("\n")));
                continue;
            }
            if trimmed.starts_with("<!--") {
                while i < lines.len() && !lines[i].contains("-->") {
                    i += 1;
                }
                i += 1;
                continue;
            }
            if let Some(heading) = Self::atx(&trimmed) {
                out.push(heading);
                i += 1;
                continue;
            }
            if Self::is_rule(&trimmed) {
                out.push(Block::Rule);
                i += 1;
                continue;
            }
            if trimmed.starts_with('>') {
                let mut inner: Vec<String> = vec![];
                while i < lines.len() {
                    let bare = lines[i].trim().to_string();
                    if let Some(rest) = bare.strip_prefix('>') {
                        inner.push(rest.strip_prefix(' ').unwrap_or(rest).to_string());
                    } else if !bare.is_empty()
                        && inner.last().is_some_and(|l| !l.trim().is_empty())
                        && !Self::starts(&bare)
                    {
                        // A paragraph carried on without its marker.
                        inner.push(bare);
                    } else {
                        break;
                    }
                    i += 1;
                }
                // A note left at the top for agents — where to find the
                // site's index for language models — says nothing to a
                // person reading.
                if inner.iter().any(|l| l.contains("llms.txt")) {
                    continue;
                }
                let blocks = self.blocks(&inner);
                out.push(Block::Quote(blocks));
                continue;
            }
            if Self::marker(line).is_some() {
                let (list, next) = self.list(lines, i);
                out.push(list);
                i = next;
                continue;
            }
            if i + 1 < lines.len()
                && trimmed.contains('|')
                && Self::delimiters(&lines[i + 1]).is_some()
            {
                let (table, next) = Self::table(lines, i);
                out.push(table);
                i = next;
                continue;
            }
            if Self::is_tag_line(&trimmed) {
                // A tag may be spread over lines, attribute by attribute.
                let mut tag = trimmed.clone();
                let mut reach = 0;
                while !tag.contains('>') && i + 1 < lines.len() && reach < 20 {
                    let next = lines[i + 1].trim().to_string();
                    if next.is_empty() {
                        break;
                    }
                    tag += " ";
                    tag += &next;
                    i += 1;
                    reach += 1;
                }
                out.push(Block::Html(tag));
                i += 1;
                continue;
            }
            // A paragraph, until something else begins.
            let mut text: Vec<String> = vec![line.trim_start_matches(' ').to_string()];
            i += 1;
            let mut setext: Option<usize> = None;
            while i < lines.len() {
                let next = &lines[i];
                let bare = next.trim();
                if bare.is_empty() {
                    break;
                }
                if !bare.is_empty() && bare.chars().all(|c| c == '=') {
                    setext = Some(1);
                    i += 1;
                    break;
                }
                if bare.chars().count() >= 2 && bare.chars().all(|c| c == '-') {
                    setext = Some(2);
                    i += 1;
                    break;
                }
                if Self::starts(bare) || Self::interrupts(next) {
                    break;
                }
                if bare.contains('|')
                    && i + 1 < lines.len()
                    && Self::delimiters(&lines[i + 1]).is_some()
                {
                    break;
                }
                text.push(next.trim_start_matches(' ').to_string());
                i += 1;
            }
            let joined = text.join("\n");
            match setext {
                Some(level) => out.push(Block::Heading(level, joined.trim().to_string())),
                None => out.push(Block::Paragraph(joined)),
            }
        }
        out
    }

    /// Lines that end a paragraph by starting something of their own.
    fn starts(bare: &str) -> bool {
        Self::fence(bare).is_some()
            || Self::atx(bare).is_some()
            || Self::is_rule(bare)
            || bare.starts_with('>')
            || bare.starts_with("<!--")
            || Self::is_tag_line(bare)
    }

    /// A list may break into a paragraph too — an ordered one only if it
    /// counts from one, so that a sentence ending "in 1984." on a new line
    /// stays a sentence.
    fn interrupts(line: &str) -> bool {
        match Self::marker(line) {
            Some(item) => !item.ordered || item.start == 1,
            None => false,
        }
    }

    fn fence(bare: &str) -> Option<(String, String)> {
        for mark in ["```", "~~~"] {
            if !bare.starts_with(mark) {
                continue;
            }
            let first = mark.chars().next().unwrap();
            let run: String = bare.chars().take_while(|c| *c == first).collect();
            let info = drop_first(bare, run.chars().count()).trim().to_string();
            if mark == "```" && info.contains('`') {
                return None;
            }
            return Some((run, info));
        }
        None
    }

    fn atx(bare: &str) -> Option<Block> {
        let hashes = bare.chars().take_while(|c| *c == '#').count();
        if !(1..=6).contains(&hashes) {
            return None;
        }
        let rest = drop_first(bare, hashes);
        if !rest.is_empty() && !rest.starts_with(' ') {
            return None;
        }
        let mut text = rest.trim().to_string();
        // A closing run of #s is decoration, when it stands apart.
        let bare_text = text.clone();
        let tail: String = bare_text.chars().rev().take_while(|c| *c == '#').collect();
        if !tail.is_empty() {
            let kept: String = bare_text
                .chars()
                .take(bare_text.chars().count() - tail.chars().count())
                .collect();
            if kept.is_empty() || kept.ends_with(char::is_whitespace) {
                text = kept.trim().to_string();
            }
        }
        Some(Block::Heading(hashes, text))
    }

    fn is_rule(bare: &str) -> bool {
        let Some(mark) = bare.chars().next() else {
            return false;
        };
        if !"-*_".contains(mark) {
            return false;
        }
        let marks: Vec<char> = bare.chars().filter(|c| *c != ' ').collect();
        marks.len() >= 3 && marks.iter().all(|c| *c == mark)
    }

    /// A line that is nothing but tags: `<Note>`, `</Steps>`, `<img … />`,
    /// or the start of a tag that carries on below. An autolink is not one.
    fn is_tag_line(bare: &str) -> bool {
        if !bare.starts_with('<') || bare.chars().count() <= 2 {
            return false;
        }
        let second = bare.chars().nth(1).unwrap();
        if !second.is_alphabetic() && second != '/' {
            return false;
        }
        if matches(r"^<[A-Za-z][A-Za-z0-9+.-]*:[^\s<>]*>$", bare) {
            return false;
        }
        if matches(r"^<[^\s<>@]+@[^\s<>@]+>$", bare) {
            return false;
        }
        bare.ends_with('>') || !bare.contains('>')
    }

    fn marker(line: &str) -> Option<Marker> {
        let indent = indent_of(line);
        let rest: Vec<char> = line.chars().skip(indent).collect();
        let first = *rest.first()?;
        let mut width;
        let mut ordered = false;
        let mut start = 1;
        let mut sign = first;
        let mut at = 0;
        if "-*+".contains(first) {
            width = 1;
            at = 1;
        } else {
            let digits: String = rest
                .iter()
                .take_while(|c| c.is_ascii() && c.is_numeric())
                .collect();
            if !(1..=9).contains(&digits.chars().count()) {
                return None;
            }
            let number: i64 = digits.parse().ok()?;
            at = digits.len();
            let delimiter = *rest.get(at)?;
            if delimiter != '.' && delimiter != ')' {
                return None;
            }
            at += 1;
            ordered = true;
            start = number;
            sign = delimiter;
            width = digits.len() + 1;
        }
        let spaces = rest[at..].iter().take_while(|c| **c == ' ').count();
        // A marker with nothing after it on the line is still an item; one
        // run straight into the text ("-not", "3.14") is not.
        let empty_after = rest.len() <= at;
        if spaces == 0 && !empty_after {
            return None;
        }
        let nothing_but_spaces = rest.len() <= at + spaces;
        width += if spaces > 4 || nothing_but_spaces {
            1
        } else {
            spaces
        };
        Some(Marker {
            indent,
            ordered,
            start,
            sign,
            content: indent + width,
        })
    }

    fn list(&mut self, lines: &[String], begin: usize) -> (Block, usize) {
        let Some(first) = Self::marker(&lines[begin]) else {
            return (Block::Paragraph(lines[begin].clone()), begin + 1);
        };
        let mut items: Vec<Vec<String>> = vec![];
        let mut current: Vec<String> = vec![];
        let mut content = first.content;
        let mut blank = false;
        let mut loose = false;
        let mut i = begin;
        while i < lines.len() {
            let line = &lines[i];
            let bare = line.trim().to_string();
            if bare.is_empty() {
                blank = true;
                current.push(String::new());
                i += 1;
                continue;
            }
            let indent = indent_of(line);
            let item = Self::marker(line);
            if let Some(item) = item
                && item.ordered == first.ordered
                && item.sign == first.sign
                && indent < content
                && !Self::is_rule(&bare)
            {
                if !items.is_empty() || !current.is_empty() {
                    if blank {
                        loose = true;
                    }
                    items.push(std::mem::take(&mut current));
                }
                // The text begins after the marker; dropping the item's
                // width from every line of it lines nested blocks up at 0.
                current = vec![drop_first(line, item.content.min(line.chars().count()))];
                content = item.content;
                blank = false;
                i += 1;
                continue;
            }
            if indent >= content {
                if blank && current.iter().any(|l| !l.is_empty()) {
                    loose = true;
                }
                current.push(drop_first(line, content));
                blank = false;
                i += 1;
                continue;
            }
            // Carried on without its indent: part of the paragraph above,
            // unless it starts something of its own.
            if !blank && !Self::starts(&bare) && Self::marker(line).is_none() {
                current.push(bare);
                i += 1;
                continue;
            }
            break;
        }
        items.push(current);
        // Blank lines at the very end belong to whatever follows.
        let mut parsed: Vec<Vec<Block>> = vec![];
        let mut checks: Vec<Option<bool>> = vec![];
        for mut item in items {
            while item.last().map(|l| l.is_empty()) == Some(true) {
                item.pop();
            }
            let mut check: Option<bool> = None;
            if let Some(head) = item.first().cloned() {
                for (box_, state) in [("[ ] ", false), ("[x] ", true), ("[X] ", true)] {
                    if head.starts_with(box_) {
                        check = Some(state);
                        item[0] = drop_first(&head, box_.len());
                    }
                }
            }
            checks.push(check);
            parsed.push(self.blocks(&item));
        }
        (
            Block::List {
                ordered: first.ordered,
                start: first.start,
                items: parsed,
                checks,
                tight: !loose,
            },
            i,
        )
    }

    fn delimiters(line: &str) -> Option<Vec<Option<String>>> {
        if !line.contains('|') {
            return None;
        }
        let cells = Self::row(line);
        if cells.is_empty() {
            return None;
        }
        let mut aligns: Vec<Option<String>> = vec![];
        for cell in cells {
            let bare = cell.trim();
            if !matches(r"^:?-+:?$", bare) {
                return None;
            }
            aligns.push(match (bare.starts_with(':'), bare.ends_with(':')) {
                (true, true) => Some("center".into()),
                (false, true) => Some("right".into()),
                (true, false) => Some("left".into()),
                _ => None,
            });
        }
        Some(aligns)
    }

    /// A table row's cells. A pipe inside code, or escaped, stays in its cell.
    fn row(line: &str) -> Vec<String> {
        let mut bare = line.trim().to_string();
        if bare.starts_with('|') {
            bare.remove(0);
        }
        if bare.ends_with('|') && !bare.ends_with("\\|") {
            bare.pop();
        }
        let mut cells: Vec<String> = vec![];
        let mut cell = String::new();
        let mut code = false;
        let mut escaped = false;
        for character in bare.chars() {
            if escaped {
                if character != '|' {
                    cell.push('\\');
                }
                cell.push(character);
                escaped = false;
            } else if character == '\\' {
                escaped = true;
            } else if character == '`' {
                code = !code;
                cell.push(character);
            } else if character == '|' && !code {
                cells.push(cell.trim().to_string());
                cell = String::new();
            } else {
                cell.push(character);
            }
        }
        if escaped {
            cell.push('\\');
        }
        cells.push(cell.trim().to_string());
        cells
    }

    fn table(lines: &[String], begin: usize) -> (Block, usize) {
        let head = Self::row(&lines[begin]);
        let aligns = Self::delimiters(&lines[begin + 1]).unwrap_or_default();
        let mut rows: Vec<Vec<String>> = vec![];
        let mut i = begin + 2;
        while i < lines.len() {
            let bare = lines[i].trim().to_string();
            if bare.is_empty() || Self::starts(&bare) {
                break;
            }
            rows.push(Self::row(&bare));
            i += 1;
        }
        (Block::Table { head, aligns, rows }, i)
    }

    // MARK: drawing blocks

    /// A tag that stood aside draws nothing, and leaves no gap for it.
    fn render_all(&mut self, blocks: &[Block], tight: bool) -> String {
        let mut parts: Vec<String> = vec![];
        for block in blocks {
            let html = self.render(block, tight);
            if !html.is_empty() {
                parts.push(html);
            }
        }
        parts.join("\n")
    }

    fn render(&mut self, block: &Block, tight: bool) -> String {
        match block {
            Block::Heading(level, text) => {
                let mut id = slug(text);
                match self.ids.get(&id).copied() {
                    Some(seen) => {
                        self.ids.insert(id.clone(), seen + 1);
                        id += &format!("-{seen}");
                    }
                    None => {
                        self.ids.insert(id.clone(), 1);
                    }
                }
                let attribute = if id.is_empty() {
                    String::new()
                } else {
                    format!(" id=\"{}\"", escape(&id))
                };
                format!(
                    "<h{level}{attribute}>{}</h{level}>",
                    self.inline(text)
                )
            }
            Block::Paragraph(text) => {
                let html = self.inline(text);
                if html.trim().is_empty() {
                    return String::new();
                }
                if tight {
                    html
                } else {
                    format!("<p>{html}</p>")
                }
            }
            Block::Code(language, text) => {
                let kind = language
                    .as_ref()
                    .map(|l| format!(" class=\"language-{}\"", escape(l)))
                    .unwrap_or_default();
                format!("<pre><code{kind}>{}</code></pre>", escape(text))
            }
            Block::Quote(blocks) => {
                format!("<blockquote>{}</blockquote>", self.render_all(blocks, false))
            }
            Block::List {
                ordered,
                start,
                items,
                checks,
                tight,
            } => {
                let tag = if *ordered { "ol" } else { "ul" };
                let from = if *ordered && *start != 1 {
                    format!(" start=\"{start}\"")
                } else {
                    String::new()
                };
                let mut html = format!("<{tag}{from}>");
                for (item, check) in items.iter().zip(checks.iter()) {
                    let box_ = match check {
                        Some(true) => "<input type=\"checkbox\" checked disabled> ",
                        Some(false) => "<input type=\"checkbox\" disabled> ",
                        None => "",
                    };
                    html += "<li>";
                    html += box_;
                    html += &self.render_all(item, *tight);
                    html += "</li>";
                }
                html + &format!("</{tag}>")
            }
            Block::Rule => "<hr>".to_string(),
            Block::Table { head, aligns, rows } => {
                let mut cells = |values: &[String], tag: &str, me: &mut Parser| -> String {
                    aligns
                        .iter()
                        .enumerate()
                        .map(|(index, align)| {
                            let style = align
                                .as_ref()
                                .map(|a| format!(" style=\"text-align:{a}\""))
                                .unwrap_or_default();
                            let value = values.get(index).cloned().unwrap_or_default();
                            format!("<{tag}{style}>{}</{tag}>", me.inline(&value))
                        })
                        .collect()
                };
                let head_html = cells(head, "th", self);
                let body: String = rows
                    .iter()
                    .map(|r| format!("<tr>{}</tr>", cells(r, "td", self)))
                    .collect();
                // Wide tables scroll inside their own box, not the page.
                format!(
                    "<div class=\"office-wide\"><table><thead><tr>{head_html}</tr></thead><tbody>{body}</tbody></table></div>"
                )
            }
            Block::Html(text) => Inline::tags(text, self.base.as_ref(), true),
        }
    }

    // MARK: inline

    fn inline(&self, text: &str) -> String {
        Inline::new(self.base.clone(), self.references.clone()).render(text)
    }
}

// MARK: - inline

struct Inline {
    base: Option<url::Url>,
    references: HashMap<String, (String, Option<String>)>,
}

/// Every match of `pattern` in `text`: where it starts and ends in bytes,
/// and its groups (NSRegularExpression's matches(in:), which GLib's Regex
/// walks one match at a time).
fn finds(pattern: &str, text: &str, dotall: bool) -> Vec<(usize, usize, Vec<Option<String>>)> {
    let flags = if dotall {
        gtk::glib::RegexCompileFlags::DOTALL
    } else {
        gtk::glib::RegexCompileFlags::empty()
    };
    let Ok(Some(regex)) = gtk::glib::Regex::new(
        pattern,
        flags,
        gtk::glib::RegexMatchFlags::empty(),
    ) else {
        return vec![];
    };
    let held = gtk::glib::GString::from(text);
    let Ok(info) = regex.match_(held.as_gstr(), gtk::glib::RegexMatchFlags::empty()) else {
        return vec![];
    };
    let mut out = vec![];
    while info.matches() {
        if let Some((from, to)) = info.fetch_pos(0) {
            let groups = (0..info.match_count())
                .map(|i| info.fetch(i).map(|g| g.to_string()))
                .collect();
            out.push((from as usize, to as usize, groups));
        }
        if !info.next().unwrap_or(false) {
            break;
        }
    }
    out
}

/// Does `text` match this pattern anywhere.
fn matches(pattern: &str, text: &str) -> bool {
    !finds(pattern, text, false).is_empty()
}

/// The match of `pattern` anchored at the start of `text`, if any, and how
/// many characters it is.
fn head_match(pattern: &str, text: &str) -> Option<(String, usize)> {
    let (from, to, _) = finds(pattern, text, false).into_iter().next()?;
    if from != 0 {
        return None;
    }
    let whole = text[..to].to_string();
    let count = whole.chars().count();
    Some((whole, count))
}

impl Inline {
    fn new(
        base: Option<url::Url>,
        references: HashMap<String, (String, Option<String>)>,
    ) -> Inline {
        Inline { base, references }
    }

    /// The parts that are already HTML — code, links, tags — stand aside as
    /// placeholders while emphasis is worked out over what is left, so that
    /// an asterisk inside a URL or a code span is never read as one.
    fn render(&self, text: &str) -> String {
        let mut kept: Vec<String> = vec![];
        let mut scanner = Scanner::new(text);
        let mut out = String::new();
        let mut pending = String::new();

        macro_rules! flush {
            () => {{
                out += &escape(&pending);
                pending.clear();
            }};
        }
        macro_rules! keep {
            ($html:expr) => {{
                kept.push($html);
                format!("\u{E000}{}\u{E001}", kept.len() - 1)
            }};
        }

        while let Some(character) = scanner.peek(0) {
            match character {
                '\\' => {
                    scanner.advance();
                    match scanner.peek(0) {
                        Some(next)
                            if next.is_ascii()
                                && (next.is_ascii_punctuation() || is_symbol(next)) =>
                        {
                            // Held aside, so the emphasis pass never sees it
                            // as a mark.
                            flush!();
                            out += &keep!(escape(&next.to_string()));
                            scanner.advance();
                        }
                        Some('\n') => {
                            flush!();
                            out += &keep!("<br>".to_string());
                        }
                        _ => pending.push('\\'),
                    }
                }
                '`' => {
                    let mark = scanner.run(of_char('`'));
                    match scanner.until_run(&mark) {
                        Some(code) => {
                            let mut code = code.replace('\n', " ");
                            if code.chars().count() >= 2
                                && code.starts_with(' ')
                                && code.ends_with(' ')
                                && code.chars().any(|c| c != ' ')
                            {
                                code = code[1..code.len() - 1].to_string();
                            }
                            flush!();
                            out += &keep!(format!("<code>{}</code>", escape(&code)));
                        }
                        None => pending += &mark,
                    }
                }
                '!' if scanner.peek(1) == Some('[') => {
                    scanner.advance();
                    match self.link(&mut scanner) {
                        Some((alt, address_text, title)) => {
                            flush!();
                            // A picture with nowhere to come from — `![]()`
                            // — is left out.
                            if let Some(source) = address(&address_text, self.base.as_ref()) {
                                let plain_alt = plain(&alt);
                                let caption = title
                                    .map(|t| format!(" title=\"{}\"", escape(&t)))
                                    .unwrap_or_default();
                                out += &keep!(format!(
                                    "<img src=\"{}\" alt=\"{}\"{caption} loading=\"lazy\">",
                                    escape(&source),
                                    escape(&plain_alt)
                                ));
                            }
                        }
                        None => pending.push('!'),
                    }
                }
                '[' => {
                    let save = scanner.position;
                    match self.link(&mut scanner) {
                        Some((label_text, address_text, title)) => {
                            flush!();
                            let inner =
                                Inline::new(self.base.clone(), self.references.clone())
                                    .render(&label_text);
                            match address(&address_text, self.base.as_ref()) {
                                Some(target) => {
                                    let caption = title
                                        .map(|t| format!(" title=\"{}\"", escape(&t)))
                                        .unwrap_or_default();
                                    out += &keep!(format!(
                                        "<a href=\"{}\"{caption}>{inner}</a>",
                                        escape(&target)
                                    ));
                                }
                                None => out += &keep!(inner),
                            }
                        }
                        None => {
                            scanner.position = save + 1;
                            pending.push('[');
                        }
                    }
                }
                '<' => match self.angle(&scanner.rest()) {
                    Some((html, length)) => {
                        flush!();
                        out += &keep!(html);
                        scanner.position += length;
                    }
                    None => {
                        pending.push('<');
                        scanner.advance();
                    }
                },
                'h' | 'w' => {
                    let apart = pending
                        .chars()
                        .next_back()
                        .map(|c| !c.is_alphabetic() && !c.is_numeric())
                        .unwrap_or(true);
                    let rest = scanner.rest();
                    let looks = rest.starts_with("http") || rest.starts_with("www.");
                    match (apart && looks).then(|| self.bare(&rest)).flatten() {
                        Some((html, length)) => {
                            flush!();
                            out += &keep!(html);
                            scanner.position += length;
                        }
                        None => {
                            pending.push(character);
                            scanner.advance();
                        }
                    }
                }
                '\n' => {
                    // Two spaces at the end of a line break it.
                    if pending.ends_with("  ") {
                        while pending.ends_with(' ') {
                            pending.pop();
                        }
                        flush!();
                        out += &keep!("<br>".to_string());
                    } else {
                        while pending.ends_with(' ') {
                            pending.pop();
                        }
                        pending.push('\n');
                    }
                    scanner.advance();
                }
                '&' => {
                    // An entity written into the text is already HTML:
                    // &amp;, &copy;, &#8212; go through as they are.
                    let window: String = scanner.rest().chars().take(12).collect();
                    let entity = window
                        .find(';')
                        .map(|end| window[..=end].to_string())
                        .filter(|e| {
                            matches(
                                r"^&(#[0-9]{1,7}|#[xX][0-9a-fA-F]{1,6}|[A-Za-z][A-Za-z0-9]{1,10});$",
                                e,
                            )
                        });
                    match entity {
                        Some(entity) => {
                            flush!();
                            scanner.position += entity.chars().count();
                            out += &keep!(entity);
                        }
                        None => {
                            pending.push('&');
                            scanner.advance();
                        }
                    }
                }
                _ => {
                    pending.push(character);
                    scanner.advance();
                }
            }
        }
        flush!();

        out = Self::emphasis(&out);
        // Placeholders can hold placeholders of their own (a link's text).
        for (index, html) in kept.iter().enumerate().rev() {
            out = out.replace(&format!("\u{E000}{index}\u{E001}"), html);
        }
        out
    }

    fn emphasis(text: &str) -> String {
        if !text.chars().any(|c| c == '*' || c == '_' || c == '~') {
            return text.to_string();
        }
        let patterns: [(&str, &str); 5] = [
            (r"\*\*(?=\S)(.+?)(?<=\S)\*\*", "<strong>\\1</strong>"),
            (
                r"(?<![\p{L}\p{N}_])__(?=\S)(.+?)(?<=\S)__(?![\p{L}\p{N}_])",
                "<strong>\\1</strong>",
            ),
            (r"\*(?=[^\s*])(.+?)(?<=[^\s*])\*", "<em>\\1</em>"),
            (
                r"(?<![\p{L}\p{N}_])_(?=[^\s_])(.+?)(?<=[^\s_])_(?![\p{L}\p{N}_])",
                "<em>\\1</em>",
            ),
            (r"~~(?=\S)(.+?)(?<=\S)~~", "<del>\\1</del>"),
        ];
        let mut text = text.to_string();
        for (pattern, template) in patterns {
            let Ok(Some(regex)) = gtk::glib::Regex::new(
                pattern,
                gtk::glib::RegexCompileFlags::DOTALL,
                gtk::glib::RegexMatchFlags::empty(),
            ) else {
                continue;
            };
            if let Ok(done) = regex.replace(
                text.as_str(),
                0,
                template,
                gtk::glib::RegexMatchFlags::empty(),
            ) {
                text = done.to_string();
            }
        }
        text
    }

    /// `[text](address "title")`, `[text][name]`, `[text][]` or `[name]`,
    /// with the scanner on the opening bracket. Answers the link's text,
    /// where it goes and its title, and leaves the scanner after it.
    fn link(&self, scanner: &mut Scanner) -> Option<(String, String, Option<String>)> {
        let save = scanner.position;
        if scanner.peek(0) != Some('[') {
            return None;
        }
        scanner.advance();
        let mut depth = 1;
        let mut label_text = String::new();
        while let Some(character) = scanner.peek(0) {
            scanner.advance();
            if character == '\\'
                && let Some(next) = scanner.peek(0)
            {
                label_text.push(character);
                label_text.push(next);
                scanner.advance();
                continue;
            }
            if character == '`' {
                // A bracket inside code doesn't close the text.
                label_text.push(character);
                while let Some(inner) = scanner.peek(0) {
                    scanner.advance();
                    label_text.push(inner);
                    if inner == '`' {
                        break;
                    }
                }
                continue;
            }
            if character == '[' {
                depth += 1;
            }
            if character == ']' {
                depth -= 1;
                if depth == 0 {
                    break;
                }
            }
            label_text.push(character);
        }
        if depth != 0 {
            scanner.position = save;
            return None;
        }
        if scanner.peek(0) == Some('(') {
            scanner.advance();
            if let Some((address, title)) = scanner.destination(Some(')')) {
                return Some((label_text, address, title));
            }
            scanner.position = save;
            return None;
        }
        let mut name = label_text.clone();
        if scanner.peek(0) == Some('[') {
            let back = scanner.position;
            scanner.advance();
            let mut written = String::new();
            while let Some(character) = scanner.peek(0) {
                if character == ']' || character == '[' {
                    break;
                }
                written.push(character);
                scanner.advance();
            }
            if scanner.peek(0) == Some(']') {
                scanner.advance();
                if !written.is_empty() {
                    name = written;
                }
            } else {
                scanner.position = back;
            }
        }
        if let Some((address, title)) = self.references.get(&label(&name)) {
            return Some((label_text, address.clone(), title.clone()));
        }
        scanner.position = save;
        None
    }

    /// Something in angle brackets: an autolink, a comment, or a tag.
    fn angle(&self, rest: &str) -> Option<(String, usize)> {
        let text: String = rest.chars().take(2000).collect();
        if let Some((whole, length)) =
            head_match(r"^<([A-Za-z][A-Za-z0-9+.-]{1,31}:[^\s<>]*)>", &text)
        {
            let inner: String = whole[1..whole.len() - 1].to_string();
            return match address(&inner, self.base.as_ref()) {
                Some(target) => Some((
                    format!(
                        "<a href=\"{}\">{}</a>",
                        escape(&target),
                        escape(&inner)
                    ),
                    length,
                )),
                None => Some((escape(&inner), length)),
            };
        }
        if let Some((whole, length)) = head_match(
            r"^<[A-Za-z0-9.!#$%&'*+/=?^_`{|}~-]+@[A-Za-z0-9-]+(\.[A-Za-z0-9-]+)+>",
            &text,
        ) {
            let inner: String = whole[1..whole.len() - 1].to_string();
            return Some((
                format!(
                    "<a href=\"mailto:{}\">{}</a>",
                    escape(&inner),
                    escape(&inner)
                ),
                length,
            ));
        }
        if text.starts_with("<!--")
            && let Some(end) = text.find("-->")
        {
            return Some((String::new(), text[..end + 3].chars().count()));
        }
        if let Some((whole, length)) = head_match(TAG_PATTERN, &text) {
            return Some((Self::tags(&whole, self.base.as_ref(), false), length));
        }
        None
    }

    /// A web address written out bare, as GitHub links it: from http(s)://
    /// or www. to the next space, less the punctuation that ends a sentence.
    fn bare(&self, rest: &str) -> Option<(String, usize)> {
        let text: String = rest.chars().take(2000).collect();
        let (whole, _) = head_match(r"^(https?://|www\.)[^\s<>]+", &text)?;
        let mut found = whole;
        while let Some(last) = found.chars().next_back() {
            let unbalanced = last == ')'
                && found.matches('(').count() < found.matches(')').count();
            if ".,:;!?\"'*_~".contains(last) || unbalanced {
                found.pop();
            } else {
                break;
            }
        }
        if found.chars().count() <= 7 {
            return None;
        }
        let raw = if found.starts_with("www.") {
            format!("https://{found}")
        } else {
            found.clone()
        };
        let target = address(&raw, None)?;
        Some((
            format!(
                "<a href=\"{}\">{}</a>",
                escape(&target),
                escape(&found)
            ),
            found.chars().count(),
        ))
    }

    // MARK: tags written in the markdown

    /// Tags drawn as themselves, with the attributes each may keep.
    fn kept(name: &str) -> Option<&'static [&'static str]> {
        let none: &[&str] = &[];
        Some(match name {
            "a" => &["href", "title"],
            "img" => &["src", "alt", "title"],
            "abbr" => &["title"],
            "th" | "td" => &["align"],
            "ol" => &["start"],
            "br" | "em" | "i" | "strong" | "b" | "u" | "s" | "del" | "ins" | "code" | "kbd"
            | "mark" | "sub" | "sup" | "small" | "details" | "summary" | "figure"
            | "figcaption" | "table" | "thead" | "tbody" | "tr" | "blockquote" | "hr" | "p"
            | "pre" | "ul" | "li" | "h1" | "h2" | "h3" | "h4" | "h5" | "h6" => none,
            _ => return None,
        })
    }

    /// The callouts docs sites write as components — a note, a tip, a
    /// warning — drawn as a quote, which is what they are to a reader.
    fn callout(name: &str) -> bool {
        [
            "note",
            "tip",
            "info",
            "warning",
            "caution",
            "danger",
            "check",
            "callout",
            "aside",
            "admonition",
        ]
        .contains(&name)
    }

    /// Tags from the source, rebuilt: a known one with its safe attributes,
    /// a callout as a quote, and any other component reduced to its title —
    /// linked, if it goes somewhere — or to nothing. Standing tags are on a
    /// line of their own, where a title can be a paragraph.
    fn tags(text: &str, base: Option<&url::Url>, standing: bool) -> String {
        let mut out = String::new();
        let mut last = 0usize;
        for (from, to, _) in finds(&TAG_PATTERN[1..], text, false) {
            if from < last {
                continue;
            }
            out += &escape(&text[last..from]);
            last = to;
            out += &Self::tag(&text[from..to], base, standing);
        }
        out += &escape(&text[last..]);
        out
    }

    fn tag(source: &str, base: Option<&url::Url>, standing: bool) -> String {
        let closing = source.starts_with("</");
        let name: String = source
            .chars()
            .skip(if closing { 2 } else { 1 })
            .take_while(|c| c.is_alphabetic() || c.is_numeric() || *c == '-')
            .collect();
        let lower = name.to_lowercase();
        if Self::callout(&lower) {
            return if closing {
                "</blockquote>".into()
            } else {
                "<blockquote>".into()
            };
        }
        let attributes = if closing {
            HashMap::new()
        } else {
            Self::attributes(source)
        };
        // Lowercase is HTML; a capital is a component. A <Table> is not a
        // <table>.
        let allowed = (name == lower).then(|| Self::kept(&lower)).flatten();
        let Some(allowed) = allowed else {
            if closing {
                return String::new();
            }
            let Some(title) = attributes.get("title").filter(|t| !t.is_empty()) else {
                return String::new();
            };
            let mut html = format!("<strong>{}</strong>", escape(title));
            if let Some(href) = attributes.get("href")
                && let Some(target) = address(href, base)
            {
                html = format!("<a href=\"{}\">{html}</a>", escape(&target));
            }
            return if standing {
                format!("<p class=\"office-part\">{html}</p>")
            } else {
                html
            };
        };
        if closing {
            return format!("</{lower}>");
        }
        let mut html = format!("<{lower}");
        let mut keys: Vec<&&str> = allowed.iter().collect();
        keys.sort();
        for key in keys {
            let Some(value) = attributes.get(*key) else {
                continue;
            };
            let mut value = value.clone();
            if *key == "href" || *key == "src" {
                match address(&value, base) {
                    Some(target) => value = target,
                    None => {
                        if *key == "src" {
                            return String::new();
                        }
                        continue;
                    }
                }
            }
            html += &format!(" {key}=\"{}\"", escape(&value));
        }
        if lower == "img" {
            if !attributes.contains_key("src") {
                return String::new();
            }
            html += " loading=\"lazy\"";
        }
        html + ">"
    }

    fn attributes(source: &str) -> HashMap<String, String> {
        let mut found: HashMap<String, String> = HashMap::new();
        for (_, _, groups) in finds(
            r#"([^\s=>/"']+)\s*=\s*("([^"]*)"|'([^']*)'|([^\s"'=<>`{}]+))"#,
            source,
            false,
        ) {
            let Some(Some(key)) = groups.get(1) else {
                continue;
            };
            let value = [3, 4, 5]
                .iter()
                .filter_map(|n| groups.get(*n).cloned().flatten())
                .find(|v| !v.is_empty())
                .map(|v| unescape(&v))
                .unwrap_or_default();
            found.insert(key.to_lowercase(), value);
        }
        found
    }
}

pub const TAG_PATTERN: &str =
    r#"^</?[A-Za-z][A-Za-z0-9-]*(\s+[^\s=>/"']+(\s*=\s*("[^"]*"|'[^']*'|\{[^}]*\}|[^\s"'=<>`]+))?)*\s*/?>"#;

fn is_symbol(c: char) -> bool {
    "$+<=>^`|~".contains(c)
}

fn of_char(c: char) -> char {
    c
}

// MARK: scanning

struct Scanner {
    characters: Vec<char>,
    position: usize,
}

impl Scanner {
    fn new(text: &str) -> Scanner {
        Scanner {
            characters: text.chars().collect(),
            position: 0,
        }
    }

    fn rest(&self) -> String {
        self.characters[self.position.min(self.characters.len())..]
            .iter()
            .collect()
    }

    fn peek(&self, ahead: usize) -> Option<char> {
        self.characters.get(self.position + ahead).copied()
    }

    fn advance(&mut self) {
        self.position += 1;
    }

    fn run(&mut self, character: char) -> String {
        let mut run = String::new();
        while self.peek(0) == Some(character) {
            run.push(character);
            self.advance();
        }
        run
    }

    /// The text up to a run of backticks exactly as long as `mark`, with the
    /// scanner left after it; nothing, and the scanner unmoved, if there
    /// isn't one.
    fn until_run(&mut self, mark: &str) -> Option<String> {
        let save = self.position;
        let mut text = String::new();
        while let Some(character) = self.peek(0) {
            if character == '`' {
                let run = self.run('`');
                if run.chars().count() == mark.chars().count() {
                    return Some(text);
                }
                text += &run;
            } else {
                text.push(character);
                self.advance();
            }
        }
        self.position = save;
        None
    }

    /// `address "title")` after a link's opening parenthesis, or the same
    /// with no closing one for a reference definition.
    fn destination(&mut self, closing: Option<char>) -> Option<(String, Option<String>)> {
        self.skip_spaces();
        let mut address = String::new();
        if self.peek(0) == Some('<') {
            self.advance();
            while let Some(character) = self.peek(0) {
                if character == '>' || character == '\n' {
                    break;
                }
                address.push(character);
                self.advance();
            }
            if self.peek(0) != Some('>') {
                return None;
            }
            self.advance();
        } else {
            let mut depth = 0;
            while let Some(character) = self.peek(0) {
                if character.is_whitespace() {
                    break;
                }
                if character == '(' {
                    depth += 1;
                }
                if character == ')' {
                    if depth == 0 {
                        break;
                    }
                    depth -= 1;
                }
                if character == '\\'
                    && let Some(next) = self.peek(1)
                    && next.is_ascii_punctuation()
                {
                    address.push(next);
                    self.position += 2;
                    continue;
                }
                address.push(character);
                self.advance();
            }
        }
        self.skip_spaces();
        let mut title: Option<String> = None;
        if let Some(open) = self.peek(0)
            && (open == '"' || open == '\'' || open == '(')
        {
            let close = if open == '(' { ')' } else { open };
            self.advance();
            let mut text = String::new();
            while let Some(character) = self.peek(0) {
                if character == close {
                    break;
                }
                text.push(character);
                self.advance();
            }
            if self.peek(0) != Some(close) {
                return None;
            }
            self.advance();
            title = Some(text);
            self.skip_spaces();
        }
        match closing {
            Some(closing) => {
                if self.peek(0) != Some(closing) {
                    return None;
                }
                self.advance();
            }
            None => {
                if self.position < self.characters.len() {
                    return None;
                }
            }
        }
        Some((address, title))
    }

    fn skip_spaces(&mut self) {
        while let Some(character) = self.peek(0) {
            if character == ' ' || character == '\n' {
                self.advance();
            } else {
                break;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn base() -> url::Url {
        url::Url::parse("https://docs.example.test/guide/start.md").unwrap()
    }

    fn html(text: &str) -> String {
        page(text, Some(&base())).html
    }

    // MARK: - the title

    #[test]
    fn first_heading_becomes_the_title_and_leaves_the_body() {
        let p = page("# Getting *started*\n\nHello.", Some(&base()));
        assert_eq!(p.title.as_deref(), Some("Getting started"));
        assert_eq!(p.html, "<p>Hello.</p>");
    }

    #[test]
    fn heading_below_a_section_is_not_the_title() {
        let p = page("## Setup\n\n# Later\n", Some(&base()));
        assert_eq!(p.title, None);
        assert!(p.html.contains("<h1 id=\"later\">Later</h1>"));
    }

    #[test]
    fn front_matter_gives_the_title_and_is_not_shown() {
        let p = page(
            "---\ntitle: \"Intro to Things\"\nurl: https://x.test\n---\n\nBody text.",
            Some(&base()),
        );
        assert_eq!(p.title.as_deref(), Some("Intro to Things"));
        assert_eq!(p.html, "<p>Body text.</p>");
    }

    #[test]
    fn note_to_agents_about_llms_txt_is_dropped() {
        let p = page(
            "> ## Documentation Index\n> Fetch the complete documentation index at: https://docs.example.test/llms.txt\n\n# Quickstart\n\n> A real quote.",
            Some(&base()),
        );
        assert_eq!(p.title.as_deref(), Some("Quickstart"));
        assert!(!p.html.contains("llms.txt"));
        assert_eq!(p.html, "<blockquote><p>A real quote.</p></blockquote>");
    }

    // MARK: - nothing gets through as markup of its own

    #[test]
    fn raw_script_is_dropped() {
        let out = html("<script>alert(1)</script>\n\nText <script>x()</script> here");
        assert!(!out.to_lowercase().contains("<script"));
    }

    #[test]
    fn dangerous_addresses_are_not_linked() {
        let out = html(
            "[click](javascript:alert(1)) ![x](data:text/html,hi) <a href=\"javascript:bad()\">a</a>",
        );
        assert!(!out.contains("javascript:"));
        assert!(!out.contains("data:"));
        assert!(out.contains("click"));
    }

    #[test]
    fn attributes_are_trimmed_to_the_safe_ones() {
        let out = html("<img src=\"/a.png\" onerror=\"steal()\" alt=\"A\">");
        assert_eq!(
            out,
            "<img alt=\"A\" src=\"https://docs.example.test/a.png\" loading=\"lazy\">"
        );
    }

    #[test]
    fn text_is_escaped() {
        assert_eq!(
            html("1 < 2 & \"so\" 3 > 2"),
            "<p>1 &lt; 2 &amp; &quot;so&quot; 3 &gt; 2</p>"
        );
    }

    #[test]
    fn entities_pass_through() {
        assert_eq!(html("AT&amp;T &copy; &#8212;"), "<p>AT&amp;T &copy; &#8212;</p>");
    }

    // MARK: - addresses

    #[test]
    fn relative_addresses_resolve_against_the_twin() {
        let out = html("[next](next.md) [root](/pricing) [here](#setup) ![pic](img/a.png)");
        assert!(out.contains("href=\"https://docs.example.test/guide/next.md\""));
        assert!(out.contains("href=\"https://docs.example.test/pricing\""));
        assert!(out.contains("href=\"#setup\""));
        assert!(out.contains("src=\"https://docs.example.test/guide/img/a.png\""));
    }

    #[test]
    fn empty_picture_is_left_out() {
        assert_eq!(html("Before ![]() after"), "<p>Before  after</p>");
    }

    #[test]
    fn reference_links() {
        let out = html(
            "See [the docs][d] and [Docs].\n\n[d]: https://x.test/a \"Title\"\n[docs]: https://x.test/b",
        );
        assert!(out.contains("<a href=\"https://x.test/a\" title=\"Title\">the docs</a>"));
        assert!(out.contains("<a href=\"https://x.test/b\">Docs</a>"));
    }

    #[test]
    fn bare_addresses_are_linked_without_their_full_stop() {
        let out = html("Go to https://example.test/a_b. Or www.example.test!");
        assert!(out.contains("<a href=\"https://example.test/a_b\">https://example.test/a_b</a>."));
        assert!(out.contains("<a href=\"https://www.example.test\">www.example.test</a>!"));
    }

    // MARK: - inline

    #[test]
    fn emphasis_marks() {
        assert_eq!(
            html("*a* **b** _c_ __d__ ~~e~~"),
            "<p><em>a</em> <strong>b</strong> <em>c</em> <strong>d</strong> <del>e</del></p>"
        );
    }

    #[test]
    fn underscores_inside_words_and_stars_inside_code_stay_put() {
        assert_eq!(
            html("snake_case_name and `a*b*c` and 2 * 3 * 4"),
            "<p>snake_case_name and <code>a*b*c</code> and 2 * 3 * 4</p>"
        );
    }

    #[test]
    fn escaped_punctuation() {
        assert_eq!(
            html(r"\*not em\* and \[not a link\]"),
            "<p>*not em* and [not a link]</p>"
        );
    }

    #[test]
    fn hard_breaks() {
        assert_eq!(html("one  \ntwo\\\nthree\nfour"), "<p>one<br>two<br>\nthree\nfour</p>");
    }

    // MARK: - blocks

    #[test]
    fn fenced_code_keeps_its_text_and_language() {
        let out = html("```bash theme={null}\necho \"<hi>\" *x*\n```");
        assert_eq!(
            out,
            "<pre><code class=\"language-bash\">echo &quot;&lt;hi&gt;&quot; *x*</code></pre>"
        );
    }

    #[test]
    fn four_spaces_is_not_code() {
        assert_eq!(html("    Indented, as MDX does."), "<p>Indented, as MDX does.</p>");
    }

    #[test]
    fn tight_and_loose_lists() {
        assert_eq!(html("- a\n- b"), "<ul><li>a</li><li>b</li></ul>");
        assert_eq!(html("- a\n\n- b"), "<ul><li><p>a</p></li><li><p>b</p></li></ul>");
    }

    #[test]
    fn nested_and_ordered_lists() {
        let out = html("3. three\n4. four\n   - inner\n   - more\n5. five");
        assert_eq!(
            out,
            "<ol start=\"3\"><li>three</li><li>four\n<ul><li>inner</li><li>more</li></ul></li><li>five</li></ol>"
        );
    }

    #[test]
    fn code_inside_a_list_item() {
        let out = html("1. Run:\n\n   ```bash\n   mint dev \\\n     --port 3000\n   ```\n2. Done");
        assert!(out.contains("<pre><code class=\"language-bash\">mint dev \\\n  --port 3000</code></pre>"));
        assert!(out.starts_with("<ol><li><p>Run:</p>"));
    }

    #[test]
    fn task_list() {
        let out = html("- [ ] todo\n- [x] done");
        assert_eq!(
            out,
            "<ul><li><input type=\"checkbox\" disabled> todo</li><li><input type=\"checkbox\" checked disabled> done</li></ul>"
        );
    }

    #[test]
    fn sentence_ending_in_a_number_is_not_a_list() {
        assert_eq!(
            html("It began\n1984. Then it ended."),
            "<p>It began\n1984. Then it ended.</p>"
        );
    }

    #[test]
    fn table_cells() {
        let out = html("| Name | Cost |\n| :--- | ---: |\n| `a|b` | **1** |");
        assert_eq!(
            out,
            "<div class=\"office-wide\"><table><thead><tr><th style=\"text-align:left\">Name</th><th style=\"text-align:right\">Cost</th></tr></thead><tbody><tr><td style=\"text-align:left\"><code>a|b</code></td><td style=\"text-align:right\"><strong>1</strong></td></tr></tbody></table></div>"
        );
    }

    #[test]
    fn setext_headings_and_rules() {
        let p = page("Title\n=====\n\nSub\n---\n\n***", Some(&base()));
        assert_eq!(p.title.as_deref(), Some("Title"));
        assert_eq!(p.html, "<h2 id=\"sub\">Sub</h2>\n<hr>");
    }

    #[test]
    fn repeated_headings_get_their_own_ids() {
        assert_eq!(
            html("## Setup\n## Setup"),
            "<h2 id=\"setup\">Setup</h2>\n<h2 id=\"setup-1\">Setup</h2>"
        );
    }

    #[test]
    fn comments_are_dropped() {
        assert_eq!(html("<!-- a\nb -->\nText <!-- c --> end"), "<p>Text  end</p>");
    }

    // MARK: - what docs sites write

    #[test]
    fn components_give_their_titles_and_step_aside() {
        let out = html(
            "<Steps>\n  <Step title=\"Make your first call\">\n    Install the SDK and send a message.\n\n    [Go to the quickstart](/get-started)\n  </Step>\n</Steps>",
        );
        assert_eq!(
            out,
            "<p class=\"office-part\"><strong>Make your first call</strong></p>\n<p>Install the SDK and send a message.</p>\n<p><a href=\"https://docs.example.test/get-started\">Go to the quickstart</a></p>"
        );
    }

    #[test]
    fn card_title_links_where_the_card_goes() {
        let out = html(
            "<Card\n  title=\"Pricing\"\n  href=\"/pricing\"\n  icon=\"coins\"\n>\n  How it's billed.\n</Card>",
        );
        assert!(out.starts_with(
            "<p class=\"office-part\"><a href=\"https://docs.example.test/pricing\"><strong>Pricing</strong></a></p>"
        ));
        assert!(out.contains("<p>How it&#39;s billed.</p>"));
    }

    #[test]
    fn callouts_become_quotes() {
        let out = html("<Note>\n  Looking to chat? Visit [the app](https://app.test).\n</Note>");
        assert_eq!(
            out,
            "<blockquote>\n<p>Looking to chat? Visit <a href=\"https://app.test\">the app</a>.</p>\n</blockquote>"
        );
    }

    #[test]
    fn inline_html_that_is_known_is_kept() {
        assert_eq!(
            html("[<u>Markdown</u>](https://x.test) <kbd>⌘R</kbd> <span>plain</span>"),
            "<p><a href=\"https://x.test\"><u>Markdown</u></a> <kbd>⌘R</kbd> plain</p>"
        );
    }

    #[test]
    fn details_survive() {
        let out = html("<details>\n<summary>More</summary>\n\nHidden text.\n\n</details>");
        assert_eq!(out, "<details>\n<summary>More</summary>\n<p>Hidden text.</p>\n</details>");
    }

    // MARK: - size

    #[test]
    fn a_large_document_renders_quickly() {
        let section = "## Section\n\nSome **bold** text with a [link](https://example.test/page) and `code`, and more words to read.\n\n- one\n- two with *emphasis*\n\n```swift\nlet x = 1\n```\n\n";
        let text = section.repeat(2_000);
        let start = std::time::Instant::now();
        let p = page(&text, Some(&base()));
        assert!(start.elapsed().as_secs_f64() < 3.0);
        assert!(p.html.contains("id=\"section-1999\""));
    }
}
