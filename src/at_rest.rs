//! Port of AtRest.swift and AtRestLine.swift: where the page on the tab you're on comes from, said
//! at rest — without clicking the tab to see its address (Settings › Tabs ›
//! Show the address on the tab you're on).
//!
//! The site is its registrable domain, the part nobody else can register
//! under: "github.com" in gist.github.com, "bbc.co.uk" in www.bbc.co.uk. That
//! part is what a look-alike can't fake, so it is drawn in ink and never cut;
//! the subdomain before it is dim and gives way first. A name in another
//! alphabet is shown as itself only when it can't pass for a Latin one, as
//! Safari does; otherwise as the punycode it really is (xn--80ak6aa92e.com,
//! not "аррӏе.com" in Cyrillic letters). A page over plain http says it isn't
//! secure, and a file on this computer is named by its file name.

use std::cell::RefCell;
use std::collections::{HashMap, HashSet, VecDeque};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Secure,
    /// Plain http, somewhere other than this computer.
    NotSecure,
    /// A file on this computer: `name` is its file name.
    File,
    /// Not a website at all: an extension's page, data:, blob:.
    Other,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AtRest {
    pub kind: Kind,
    /// Before the registrable domain, dim: "gist." Never "www.".
    pub lead: String,
    /// The registrable domain; a file's name; what the page is.
    pub name: String,
    /// A port that isn't the scheme's own, dim: ":3000".
    pub tail: String,
}

thread_local! {
    /// Worked out once per address: a row asks on every update it gets.
    static CACHE: RefCell<(HashMap<String, Option<AtRest>>, VecDeque<String>)> = RefCell::new((HashMap::new(), VecDeque::new()));
}
const CACHE_LIMIT: usize = 256;

impl AtRest {
    /// Worth saying even with the setting off: a page over plain http, or a
    /// name shown as the punycode it is because it could pass for another
    /// (Hosts.display). With Settings › Tabs › Show the address on the tab
    /// you're on, every page is said; without it, only these.
    pub fn warns(&self) -> bool {
        self.kind == Kind::NotSecure
            || (self.kind == Kind::Secure
                && format!("{}{}", self.lead, self.name)
                    .split('.')
                    .any(|l| l.starts_with("xn--")))
    }

    /// What the tab you're on says at rest: everything with the setting on,
    /// only a warning with it off.
    pub fn said(url: Option<&str>, always: bool) -> Option<AtRest> {
        let rest = AtRest::of(url)?;
        if !(always || rest.warns()) {
            return None;
        }
        // An extension's page standing in for the new tab is a new tab (#1214):
        // no extension runtime yet (B13), so none is.
        Some(rest)
    }

    /// All of it as one line, as read aloud and as the bench reports it.
    pub fn text(&self) -> String {
        format!(
            "{}{}{}{}",
            if self.kind == Kind::NotSecure {
                "Not secure — "
            } else {
                ""
            },
            self.lead,
            self.name,
            self.tail
        )
    }

    /// The page on screen (`Tab.pageAddress`), at rest. None for a tab with
    /// nowhere to say: a new tab, about:blank.
    pub fn of(url: Option<&str>) -> Option<AtRest> {
        let url = url?;
        if let Some(kept) = CACHE.with(|c| c.borrow().0.get(url).cloned()) {
            return kept;
        }
        let made = AtRest::make(url, Some(&crate::registrable::system_suffix));
        CACHE.with(|c| {
            let (map, order) = &mut *c.borrow_mut();
            if map.len() >= CACHE_LIMIT
                && let Some(old) = order.pop_front()
            {
                map.remove(&old);
            }
            map.insert(url.to_string(), made.clone());
            order.push_back(url.to_string());
        });
        made
    }

    pub fn make(address: &str, is_suffix: Option<&dyn Fn(&str) -> bool>) -> Option<AtRest> {
        let Ok(url) = url::Url::parse(address) else {
            return if address.starts_with("about:") || address.is_empty() {
                None
            } else {
                Some(other("Not a website"))
            };
        };
        let scheme = url.scheme().to_lowercase();
        match scheme.as_str() {
            "http" | "https" => {
                let raw = url.host_str().filter(|h| !h.is_empty())?;
                // The url crate keeps an IPv6 address in its brackets.
                let raw = raw
                    .strip_prefix('[')
                    .and_then(|r| r.strip_suffix(']'))
                    .unwrap_or(raw);
                let ascii = hosts::ascii(raw);
                let ip = hosts::is_address(&ascii);
                let bare = if !ip && ascii.starts_with("www.") && ascii.split('.').count() > 2 {
                    ascii[4..].to_string()
                } else {
                    ascii.clone()
                };
                let domain = if ip {
                    bare.clone()
                } else {
                    crate::registrable::domain(&bare, is_suffix)
                };
                let shown = hosts::display(&bare);
                // The same labels, as shown: the registrable part is the last
                // few, whatever alphabet they are drawn in.
                let count = domain.split('.').filter(|l| !l.is_empty()).count();
                let labels: Vec<&str> = shown.split('.').collect();
                let (name, lead) = if ip {
                    (
                        if ascii.contains(':') {
                            format!("[{ascii}]")
                        } else {
                            ascii.clone()
                        },
                        String::new(),
                    )
                } else if labels.len() > count {
                    (
                        labels[labels.len() - count..].join("."),
                        labels[..labels.len() - count].join(".") + ".",
                    )
                } else {
                    (shown.clone(), String::new())
                };
                let standard = if scheme == "https" { 443 } else { 80 };
                let tail = url
                    .port()
                    .map(|p| {
                        if p == standard {
                            String::new()
                        } else {
                            format!(":{p}")
                        }
                    })
                    .unwrap_or_default();
                let local = hosts::is_loopback(&ascii);
                Some(AtRest {
                    kind: if scheme == "https" || local {
                        Kind::Secure
                    } else {
                        Kind::NotSecure
                    },
                    lead,
                    name,
                    tail,
                })
            }
            "file" => {
                let last = url
                    .path_segments()
                    .and_then(|mut s| s.next_back())
                    .unwrap_or("");
                let file = percent_encoding::percent_decode_str(last)
                    .decode_utf8_lossy()
                    .into_owned();
                Some(AtRest {
                    kind: Kind::File,
                    lead: String::new(),
                    name: if file.is_empty() || file == "/" {
                        "File".into()
                    } else {
                        file
                    },
                    tail: String::new(),
                })
            }
            "about" | "" => None,
            "chrome-extension" | "webkit-extension" => Some(other("Extension page")),
            _ => Some(other("Not a website")),
        }
    }
}

fn other(name: &str) -> AtRest {
    AtRest {
        kind: Kind::Other,
        lead: String::new(),
        name: name.into(),
        tail: String::new(),
    }
}

/// Host names as they are, and as they are safe to show.
pub mod hosts {
    use super::*;
    use unicode_normalization::UnicodeNormalization;

    /// An IPv4 or IPv6 address rather than a name.
    pub fn is_address(host: &str) -> bool {
        if host.contains(':') {
            return true;
        }
        let parts: Vec<&str> = host.split('.').collect();
        parts.len() == 4 && parts.iter().all(|p| p.parse::<u8>().is_ok())
    }

    /// This computer, where plain http is the rule rather than a risk.
    pub fn is_loopback(host: &str) -> bool {
        // 127.x written as an address only: 127.0.0.1.example.com is a
        // website like any other (see Dialogs.isLoopback).
        host == "localhost"
            || host.ends_with(".localhost")
            || host == "::1"
            || (is_address(host) && host.starts_with("127."))
    }

    /// The host in ASCII: each label written in another alphabet turned to
    /// its punycode, as WebKit hands it on. Lower case, no trailing dot.
    pub fn ascii(host: &str) -> String {
        let trimmed = host.to_lowercase().trim_matches('.').to_string();
        if trimmed.is_ascii() {
            return trimmed;
        }
        let mapped: String = trimmed.nfkc().collect();
        mapped
            .split('.')
            .map(|label| {
                if label.is_ascii() {
                    return label.to_string();
                }
                match super::punycode::encode(label) {
                    Some(e) => format!("xn--{e}"),
                    None => label.to_string(),
                }
            })
            .collect::<Vec<_>>()
            .join(".")
    }

    /// The host as shown: in its own alphabet when every label is safe to
    /// read that way, otherwise all of it as punycode. One unsafe label is
    /// enough to show the lot as it is.
    pub fn display(ascii: &str) -> String {
        let labels: Vec<&str> = ascii.split('.').collect();
        if !labels.iter().any(|l| l.starts_with("xn--")) {
            return ascii.to_string();
        }
        let mut shown = vec![];
        for label in labels {
            let Some(code) = label.strip_prefix("xn--") else {
                shown.push(label.to_string());
                continue;
            };
            match super::punycode::decode(code) {
                // A label that comes back plain ASCII was never a real
                // international one: it stays as it was written.
                Some(d) if !d.is_empty() && !d.is_ascii() && safe(&d) => shown.push(d),
                _ => return ascii.to_string(),
            }
        }
        shown.join(".")
    }

    #[derive(Clone, Copy, PartialEq, Eq, Hash)]
    enum Script {
        Latin,
        LatinExtra,
        Cjk,
        Hangul,
        Arabic,
        Hebrew,
        Thai,
        Devanagari,
    }

    /// A label is safe to show in its own letters when every one of them is
    /// from a script that can't pass for Latin — Chinese, Japanese, Korean,
    /// Arabic, Hebrew, Thai, Devanagari — or Latin with its common accents,
    /// and the scripts aren't mixed beyond Latin with Chinese, Japanese or
    /// Korean. Cyrillic, Greek, Armenian, Cherokee, IPA and the Latin
    /// letters with dots below are all left out: whole words of them can be
    /// made to look like Latin ones.
    pub fn safe(label: &str) -> bool {
        let mut scripts: HashSet<Script> = HashSet::new();
        let mut strokes = false;
        for c in label.chars() {
            let v = c as u32;
            match v {
                0x30..=0x39 | 0x2D => continue, // digits, hyphen
                0x61..=0x7A => {
                    scripts.insert(Script::Latin);
                }
                // Latin letters that pass for plain ones are left out, as
                // Chrome leaves them out: dotless ı, kra ĸ (k), thorn þ (p),
                // eth ð (d), ŀ, ŉ and long ſ.
                0xF0 | 0xFE | 0x131 | 0x138 | 0x13F | 0x140 | 0x149 | 0x17F => return false,
                0xDF..=0xF6 | 0xF8..=0xFF | 0x100..=0x17F => {
                    scripts.insert(Script::LatinExtra);
                }
                // Kana and ideographs that are a stroke, a slash or a ring,
                // which beside Latin letters read as -, /, l or o.
                0x30FC | 0x30CE | 0x4E00 | 0x4E28 | 0x4E36 | 0x30FD | 0x30FE => {
                    strokes = true;
                    scripts.insert(Script::Cjk);
                }
                0x3041..=0x3096
                | 0x309D..=0x309F
                | 0x30A1..=0x30FA
                | 0x30FF
                | 0x3400..=0x4DBF
                | 0x4E00..=0x9FFF => {
                    scripts.insert(Script::Cjk);
                }
                // Hangul syllables only: a lone jamo such as ᅵ reads as l or I.
                0xAC00..=0xD7A3 => {
                    scripts.insert(Script::Hangul);
                }
                0x0620..=0x064A | 0x0660..=0x0669 | 0x0671..=0x06D3 | 0x06F0..=0x06FF => {
                    scripts.insert(Script::Arabic);
                }
                0x05D0..=0x05EA => {
                    scripts.insert(Script::Hebrew);
                }
                0x0E01..=0x0E3A | 0x0E40..=0x0E4E | 0x0E50..=0x0E59 => {
                    scripts.insert(Script::Thai);
                }
                0x0901..=0x0939 | 0x093C..=0x094D | 0x0950 | 0x0966..=0x096F => {
                    scripts.insert(Script::Devanagari);
                }
                _ => return false,
            }
        }
        let latin = scripts
            .iter()
            .any(|s| matches!(s, Script::Latin | Script::LatinExtra));
        let others: HashSet<Script> = scripts
            .into_iter()
            .filter(|s| !matches!(s, Script::Latin | Script::LatinExtra))
            .collect();
        if others.len() > 1 {
            return false;
        }
        if strokes && latin {
            return false;
        }
        if others.is_empty() {
            return true;
        }
        // Latin beside one other script: only beside the ones written with
        // Latin letters in everyday names (as in 東京tokyo.jp).
        !latin || others.contains(&Script::Cjk) || others.contains(&Script::Hangul)
    }
}

/// RFC 3492, for the labels of internationalised names (xn--…).
pub mod punycode {
    const BASE: i64 = 36;
    const T_MIN: i64 = 1;
    const T_MAX: i64 = 26;
    const SKEW: i64 = 38;
    const DAMP: i64 = 700;
    const INITIAL_BIAS: i64 = 72;
    const INITIAL_N: i64 = 128;

    fn adapt(delta: i64, count: i64, first: bool) -> i64 {
        let mut delta = if first { delta / DAMP } else { delta / 2 };
        delta += delta / count;
        let mut k = 0;
        while delta > ((BASE - T_MIN) * T_MAX) / 2 {
            delta /= BASE - T_MIN;
            k += BASE;
        }
        k + (BASE - T_MIN + 1) * delta / (delta + SKEW)
    }

    fn digit(c: u8) -> Option<i64> {
        match c {
            0x30..=0x39 => Some(c as i64 - 22), // 0–9 → 26–35
            0x41..=0x5A => Some(c as i64 - 0x41),
            0x61..=0x7A => Some(c as i64 - 0x61),
            _ => None,
        }
    }

    fn character(d: i64) -> char {
        (if d < 26 { d + 0x61 } else { d + 22 }) as u8 as char
    }

    pub fn decode(input: &str) -> Option<String> {
        let bytes = input.as_bytes();
        if !bytes.iter().all(|b| *b < 0x80) {
            return None;
        }
        let mut output: Vec<u32> = vec![];
        let mut start = 0;
        if let Some(dash) = bytes.iter().rposition(|b| *b == 0x2D) {
            output = bytes[..dash].iter().map(|b| *b as u32).collect();
            start = dash + 1;
        }
        let (mut n, mut i, mut bias) = (INITIAL_N, 0i64, INITIAL_BIAS);
        let mut index = start;
        while index < bytes.len() {
            let old = i;
            let mut w = 1i64;
            let mut k = BASE;
            loop {
                let d = digit(*bytes.get(index)?)?;
                index += 1;
                let sum = i.checked_add(d.checked_mul(w)?)?;
                if sum >= i32::MAX as i64 {
                    return None;
                }
                i = sum;
                let t = if k <= bias {
                    T_MIN
                } else if k >= bias + T_MAX {
                    T_MAX
                } else {
                    k - bias
                };
                if d < t {
                    break;
                }
                w = w.checked_mul(BASE - t)?;
                k += BASE;
            }
            let length = output.len() as i64 + 1;
            bias = adapt(i - old, length, old == 0);
            n += i / length;
            if n >= 0x110000 {
                return None;
            }
            i %= length;
            output.insert(i as usize, n as u32);
            i += 1;
        }
        output.into_iter().map(char::from_u32).collect()
    }

    pub fn encode(input: &str) -> Option<String> {
        let scalars: Vec<i64> = input.chars().map(|c| c as i64).collect();
        let mut output: String = scalars
            .iter()
            .filter(|v| **v < 0x80)
            .map(|v| *v as u8 as char)
            .collect();
        let basic = output.chars().count() as i64;
        let mut handled = basic;
        if basic > 0 {
            output.push('-');
        }
        let (mut n, mut delta, mut bias) = (INITIAL_N, 0i64, INITIAL_BIAS);
        while handled < scalars.len() as i64 {
            let m = scalars.iter().copied().filter(|v| *v >= n).min()?;
            delta = delta.checked_add((m - n).checked_mul(handled + 1)?)?;
            n = m;
            for &value in &scalars {
                if value < n {
                    delta += 1;
                }
                if value == n {
                    let mut q = delta;
                    let mut k = BASE;
                    loop {
                        let t = if k <= bias {
                            T_MIN
                        } else if k >= bias + T_MAX {
                            T_MAX
                        } else {
                            k - bias
                        };
                        if q < t {
                            break;
                        }
                        output.push(character(t + (q - t) % (BASE - t)));
                        q = (q - t) / (BASE - t);
                        k += BASE;
                    }
                    output.push(character(q));
                    bias = adapt(delta, handled + 1, handled == basic);
                    delta = 0;
                    handled += 1;
                }
            }
            delta += 1;
            n += 1;
        }
        Some(output)
    }
}

/// Port of AtRestLine.swift: the site, as the tab you're on says it at
/// rest: the subdomain dim and first to give way, the registrable domain in
/// ink, a port after it, and "Not secure" before a page that came over plain
/// http. `compact` is across the top, where a tab is a few words wide: an
/// open lock says "Not secure" in the room of one letter (the words are its
/// tooltip), and the registrable domain alone stands for the host.
pub fn line(rest: &AtRest, compact: bool) -> gtk::Box {
    use gtk::prelude::*;
    let b = gtk::Box::new(gtk::Orientation::Horizontal, 0);
    b.add_css_class("at-rest");
    let dim = |text: &str| {
        let l = gtk::Label::new(Some(text));
        l.add_css_class("at-rest-dim");
        l
    };
    if rest.kind == Kind::NotSecure {
        if compact {
            let lock = gtk::Image::from_icon_name("changes-allow-symbolic");
            lock.add_css_class("at-rest-dim");
            lock.set_tooltip_text(Some("Not secure"));
            b.append(&lock);
            b.append(&dim(" "));
        } else {
            b.append(&dim("Not secure  "));
        }
    }
    if !rest.lead.is_empty() && !compact {
        let lead = dim(&rest.lead);
        lead.set_ellipsize(gtk::pango::EllipsizeMode::Start);
        lead.set_width_chars(1);
        b.append(&lead);
    }
    let name = gtk::Label::new(Some(&rest.name));
    name.add_css_class(if matches!(rest.kind, Kind::File | Kind::Other) {
        "at-rest-name"
    } else {
        "at-rest-site"
    });
    name.set_ellipsize(gtk::pango::EllipsizeMode::Middle);
    b.append(&name);
    if !rest.tail.is_empty() {
        b.append(&dim(&rest.tail));
    }
    b.update_property(&[gtk::accessible::Property::Label(&rest.text())]);
    b
}

/// Port of TitleAtRest: a tab's title — or, on the tab you're on with the
/// setting on, where its page is, in the title's place. The title comes back
/// under the pointer: the two swap in the same place, so the row doesn't move
/// and nothing beside it does.
/// AtRestLine.besideName: what the line takes beside the name across the top
/// — the open lock and its space, the port. Measured once a port.
///
/// GTK can only measure text through a widget's Pango context, so a run with
/// no display (a plain `cargo test`) falls back to half the size a letter,
/// which is what the check it feeds needs: whether the name still has room.
pub fn beside_name(rest: &AtRest, size: f64) -> f64 {
    use gtk::prelude::*;
    let mut beside = if rest.kind == Kind::NotSecure {
        size + 2.0
    } else {
        0.0
    };
    if rest.tail.is_empty() {
        return beside;
    }
    let key = format!("{size} {}", rest.tail);
    if let Some(known) = MEASURED.with(|m| m.borrow().get(&key).copied()) {
        return beside + known;
    }
    let width = if gtk::is_initialized() {
        let label = gtk::Label::new(Some(&rest.tail));
        let layout = label.create_pango_layout(Some(&rest.tail));
        let mut font = layout.context().font_description().unwrap_or_default();
        font.set_size((size * gtk::pango::SCALE as f64) as i32);
        layout.set_font_description(Some(&font));
        (layout.pixel_size().0 as f64).ceil()
    } else {
        (rest.tail.chars().count() as f64 * size / 2.0).ceil()
    };
    MEASURED.with(|m| {
        let mut m = m.borrow_mut();
        if m.len() > 200 {
            m.clear();
        }
        m.insert(key, width);
    });
    beside += width;
    beside
}

thread_local! {
    static MEASURED: RefCell<HashMap<String, f64>> = RefCell::new(HashMap::new());
}

// Settings.swift:741–745, Side.swift:2379,2436, TabBar.swift:993.
// Warnings stay, and internal pages have no site to exchange for their title.
pub fn changes_with_address(url: Option<&str>) -> bool {
    AtRest::of(url).is_some_and(|rest| !rest.warns())
}

pub fn glide_title(widget: &gtk::Widget) {
    use gtk::prelude::*;
    if widget.has_css_class("title-at-rest") {
        crate::motion_run::run(
            widget,
            "address",
            crate::design::motion::glide_curve(),
            0.0,
            1.0,
            |label, opacity| label.set_opacity(opacity.clamp(0.0, 1.0)),
        );
        return;
    }
    let mut child = widget.first_child();
    while let Some(w) = child {
        glide_title(&w);
        child = w.next_sibling();
    }
}

pub fn title_at_rest(
    title: &gtk::Label,
    rest: Option<AtRest>,
    roomy: bool,
    hover_on: &impl gtk::prelude::IsA<gtk::Widget>,
) -> gtk::Widget {
    use gtk::prelude::*;
    let Some(rest) = rest else {
        title.add_css_class("title-at-rest");
        return title.clone().upcast();
    };
    let stack = gtk::Stack::new();
    stack.add_css_class("title-at-rest");
    stack.set_hhomogeneous(true);
    stack.set_hexpand(true);
    stack.set_transition_type(if crate::design::motion::reduced() {
        gtk::StackTransitionType::None
    } else {
        gtk::StackTransitionType::Crossfade
    });
    stack.set_transition_duration(220);
    stack.add_named(title, Some("title"));
    let l = line(&rest, !roomy);
    stack.add_named(&l, Some("rest"));
    stack.set_visible_child_name("rest");
    // The pointer brings the title back at once (no animation on hover).
    let hover = gtk::EventControllerMotion::new();
    hover.connect_enter({
        let s = stack.clone();
        move |_, _, _| {
            s.set_transition_type(gtk::StackTransitionType::None);
            s.set_visible_child_name("title");
        }
    });
    hover.connect_leave({
        let s = stack.clone();
        move |_| {
            s.set_transition_type(gtk::StackTransitionType::None);
            s.set_visible_child_name("rest");
        }
    });
    hover_on.add_controller(hover);
    stack.upcast()
}

#[cfg(test)]
mod tests {
    use super::hosts::{ascii, display};
    use super::*;

    fn rest(a: &str) -> Option<AtRest> {
        AtRest::make(a, Some(&crate::registrable::system_suffix))
    }

    #[test]
    fn registrable_domain_in_ink_subdomain_dim() {
        let gist = rest("https://gist.github.com/someone/abc").unwrap();
        assert_eq!(gist.kind, Kind::Secure);
        assert_eq!(gist.lead, "gist.");
        assert_eq!(gist.name, "github.com");
        assert_eq!(gist.tail, "");
        assert_eq!(gist.text(), "gist.github.com");
        let bbc = rest("https://www.bbc.co.uk/news").unwrap();
        assert_eq!(bbc.lead, "");
        assert_eq!(bbc.name, "bbc.co.uk");
        let deep = rest("https://a.b.someone.github.io/").unwrap();
        assert_eq!(
            deep.name, "someone.github.io",
            "github.io is a suffix anyone registers under"
        );
        assert_eq!(deep.lead, "a.b.");
    }

    #[test]
    fn www_is_left_off() {
        assert_eq!(rest("https://www.apple.com/").unwrap().text(), "apple.com");
        assert_eq!(
            rest("https://WWW.Apple.COM./mac").unwrap().text(),
            "apple.com"
        );
    }

    #[test]
    fn userinfo_never_passes_for_the_site() {
        assert_eq!(
            rest("https://apple.com@evil.example/").unwrap().text(),
            "evil.example"
        );
        let t = rest("https://accounts.google.com.evil.example/login").unwrap();
        assert_eq!(t.name, "evil.example");
        assert_eq!(t.lead, "accounts.google.com.");
    }

    #[test]
    fn plain_http_is_marked() {
        let plain = rest("http://neverssl.com/").unwrap();
        assert_eq!(plain.kind, Kind::NotSecure);
        assert_eq!(plain.text(), "Not secure — neverssl.com");
        assert_eq!(rest("http://localhost:3000/").unwrap().kind, Kind::Secure);
        assert_eq!(
            rest("http://localhost:3000/").unwrap().text(),
            "localhost:3000"
        );
        assert_eq!(rest("http://127.0.0.1:8080/x").unwrap().kind, Kind::Secure);
        assert_eq!(rest("http://[::1]:5173/").unwrap().text(), "[::1]:5173");
        assert_eq!(rest("http://192.168.1.10/").unwrap().kind, Kind::NotSecure);
    }

    #[test]
    fn ports_only_when_not_the_schemes_own() {
        assert_eq!(rest("https://example.com:443/").unwrap().tail, "");
        assert_eq!(rest("https://example.com:8443/").unwrap().tail, ":8443");
        assert_eq!(rest("http://example.com:80/").unwrap().tail, "");
    }

    #[test]
    fn addresses_stay_whole() {
        assert_eq!(rest("https://8.8.8.8/").unwrap().name, "8.8.8.8");
        assert_eq!(rest("https://8.8.8.8/").unwrap().lead, "");
    }

    #[test]
    fn files_by_name() {
        let u = url::Url::from_file_path("/home/someone/Desktop/My report.pdf").unwrap();
        let f = rest(u.as_str()).unwrap();
        assert_eq!(f.kind, Kind::File);
        assert_eq!(f.text(), "My report.pdf");
    }

    #[test]
    fn not_websites() {
        assert!(rest("about:blank").is_none());
        assert!(AtRest::of(None).is_none());
        assert_eq!(rest("data:text/html,hi").unwrap().text(), "Not a website");
        assert_eq!(rest("data:text/html,hi").unwrap().kind, Kind::Other);
        assert_eq!(
            rest("webkit-extension://abc/popup.html").unwrap().text(),
            "Extension page"
        );
    }

    #[test]
    fn cyrillic_lookalike_shows_punycode() {
        assert_eq!(
            rest("https://xn--80ak6aa92e.com/").unwrap().text(),
            "xn--80ak6aa92e.com"
        );
        assert_eq!(
            rest("https://xn--80ak6aa92e.com").unwrap().name,
            "xn--80ak6aa92e.com"
        );
        assert_eq!(ascii("аррӏе.com"), "xn--80ak6aa92e.com");
    }

    #[test]
    fn mixed_script_lookalike_shows_punycode() {
        let a = ascii("аpple.com");
        assert!(a.starts_with("xn--"), "{a}");
        assert_eq!(display(&a), a);
        let greek = ascii("gοοgle.com");
        assert_eq!(display(&greek), greek);
        let dotted = ascii("ạpple.com");
        assert_eq!(display(&dotted), dotted);
        let sub = ascii("аррӏе.github.io");
        assert_eq!(display(&sub), sub);
    }

    #[test]
    fn scripts_that_cant_pass_for_latin_show_as_themselves() {
        assert_eq!(display(&ascii("münchen.de")), "münchen.de");
        assert_eq!(display(&ascii("例え.jp")), "例え.jp");
        assert_eq!(display(&ascii("한국.kr")), "한국.kr");
        assert_eq!(display(&ascii("bücher.example")), "bücher.example");
        let japanese = rest(&format!("https://www.{}/", ascii("例え.jp"))).unwrap();
        assert_eq!(japanese.text(), "例え.jp");
        let mixed = ascii("aمثال.example");
        assert_eq!(display(&mixed), mixed);
    }

    #[test]
    fn latin_lookalikes_and_cjk_strokes_show_punycode() {
        for name in [
            "gıthub.com",
            "þaypal.com",
            "ĸoogle.com",
            "app丨e.com",
            "goo一gle.com",
            "faceノbook.com",
            "appᅵe.com",
        ] {
            let a = ascii(name);
            assert_eq!(display(&a), a, "{name}");
        }
        assert_eq!(
            display(&ascii("一番.jp")),
            "一番.jp",
            "a stroke among ideographs alone is a word"
        );
    }

    #[test]
    fn loopback_only_as_an_address() {
        assert_eq!(
            rest("http://127.0.0.1.example.com/").unwrap().kind,
            Kind::NotSecure
        );
        assert_eq!(rest("http://127.0.0.1/").unwrap().kind, Kind::Secure);
    }

    #[test]
    fn an_xn_label_that_decodes_to_ascii_stays_as_written() {
        assert_eq!(display("xn--google-.com"), "xn--google-.com");
        assert_eq!(display("xn--!!!.com"), "xn--!!!.com");
    }

    #[test]
    fn punycode_round_trips() {
        for (text, code) in [
            ("münchen", "mnchen-3ya"),
            ("bücher", "bcher-kva"),
            ("例え", "r8jz45g"),
            ("аррӏе", "80ak6aa92e"),
            ("한국", "3e0b707e"),
        ] {
            assert_eq!(punycode::encode(text).as_deref(), Some(code), "{text}");
            assert_eq!(punycode::decode(code).as_deref(), Some(text), "{code}");
        }
        assert!(punycode::decode("ü").is_none());
        assert!(punycode::decode("99999999999999999").is_none());
    }

    #[test]
    fn cached_and_same_as_made() {
        let u = "https://docs.github.com/en";
        assert_eq!(AtRest::of(Some(u)), rest(u));
        assert_eq!(AtRest::of(Some(u)), AtRest::of(Some(u)));
    }

    #[test]
    fn address_glide_only_for_a_title_that_changes() {
        assert!(!super::changes_with_address(None));
        assert!(!super::changes_with_address(Some("http://example.com")));
        assert!(super::changes_with_address(Some("http://localhost:3000")));
    }

    #[test]
    fn warnings_are_said_with_the_setting_off() {
        assert!(rest("http://example.com/").unwrap().warns(), "plain http");
        assert!(rest("https://xn--80ak6aa92e.com/").unwrap().warns());
        assert!(rest("https://xn--80ak6aa92e.example.com/").unwrap().warns());
        assert!(!rest("https://github.com/").unwrap().warns());
        assert!(
            !rest("http://localhost:3000/").unwrap().warns(),
            "this computer"
        );
        assert!(
            !rest("https://xn--wgv71a119e.jp/").unwrap().warns(),
            "日本語.jp is safe to show as itself"
        );
        assert!(AtRest::said(Some("https://github.com/"), false).is_none());
        assert!(AtRest::said(Some("https://github.com/"), true).is_some());
        assert!(AtRest::said(Some("http://example.com/"), false).is_some());
        assert!(AtRest::said(Some("about:blank"), true).is_none());
    }
}
