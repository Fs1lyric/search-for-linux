//! Port of MeCard.swift: your own details under a form's boxes — name,
//! email, phone, address — a row per address, email or number, with the
//! rest of the card beside it. Off unless Fill in your contact details is
//! on (Settings › Passwords).
//!
//! Not portable as upstream has it: there is no Contacts on Linux, and no
//! card "marked Make This My Card" to read. `CNContactStore` and its
//! permission question have no counterpart here — Evolution Data Server
//! would be the way in, and it is neither installed everywhere nor the one
//! address book a desktop agrees on. So the card is a vCard of your own,
//! `me.vcf` in Search's own folder (`~/.local/share/search/me.vcf`), which
//! is what Contacts, GNOME Contacts and every phone export. It is read when
//! the switch goes on and again whenever the file changes, held in memory
//! while Search runs and written nowhere; nothing of it reaches a page until
//! you pick a row under a box.
//!
//! Two smaller differences, both from vCard itself: a country's ISO code is
//! only there when the file carries RFC 6350's `CC` parameter (or writes the
//! country as its two letters), and a label is the vCard `TYPE` ("home",
//! "cell") rather than Contacts' own, shown the same way ("Home", "Mobile").

use crate::accounts::ContactOffer;
use std::cell::RefCell;
use std::collections::BTreeMap;

/// One of your addresses, as ADR has its parts.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Place {
    pub street: String,
    pub city: String,
    pub state: String,
    pub postal: String,
    pub country: String,
    /// The country's two letters, when the file says (`CC=`).
    pub iso: String,
}

/// Your card as read (CNContact, the keys MeCard.keys asks for).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Card {
    pub full_name: String,
    pub given: String,
    pub middle: String,
    pub family: String,
    pub organization: String,
    /// Each with its label as the file gives it ("home", "cell").
    pub emails: Vec<(String, String)>,
    pub phones: Vec<(String, String)>,
    pub places: Vec<(String, Place)>,
}

impl Card {
    /// The name as Contacts formats it (CNContactFormatter .fullName), or
    /// the given and family names with a space between.
    fn name(&self) -> String {
        if !self.full_name.is_empty() {
            return self.full_name.clone();
        }
        [&self.given, &self.family]
            .iter()
            .filter(|s| !s.is_empty())
            .map(|s| s.as_str())
            .collect::<Vec<_>>()
            .join(" ")
    }

    fn empty(&self) -> bool {
        *self == Card::default()
    }
}

thread_local! {
    /// The card as last read, and whether it has been read at all
    /// (MeCard.card / MeCard.read).
    static HELD: RefCell<(Option<Card>, bool)> = const { RefCell::new((None, false)) };
}

/// Said to a page, before its own scripts, with the switch on
/// (FormRelay.contactsOn).
pub const ON: &str = "window.__officeContacts = true;";

/// The same, said to the pages already up when it changes
/// (FormRelay.contacts(_:)).
pub fn switch(on: bool) -> String {
    format!("window.__officeContacts = {on};")
}

/// A page's origin as the page itself gives it (location.origin): scheme and
/// host, and the port only when it isn't the scheme's own (Tab.origin(of:)).
pub fn origin_of(page: &str) -> Option<String> {
    let u = url::Url::parse(page).ok()?;
    let host = u
        .host_str()
        .map(|h| h.to_lowercase())
        .filter(|h| !h.is_empty())?;
    let scheme = u.scheme().to_lowercase();
    Some(match u.port() {
        Some(p) => format!("{scheme}://{host}:{p}"),
        None => format!("{scheme}://{host}"),
    })
}

/// Browser's sink on prefs.$fillsContacts: the card read again, and the
/// pages already up told, so a box the caret is in now is offered rows
/// without waiting for the next page (Browser.swift's watch on it).
pub fn follow() {
    crate::prefs::watch(|k| {
        if k != "contacts.fill" {
            return;
        }
        let on = crate::prefs::with(|p| p.fills_contacts());
        if on {
            reload();
        }
        let said = switch(on);
        for w in crate::windows::all() {
            let b = &w.browser;
            let mut tabs = b.tabs.borrow().clone();
            for (parked, _) in b.parked.borrow().values() {
                tabs.extend(parked.iter().cloned());
            }
            for tab in tabs {
                tab.rearm();
                tab.in_search(&said);
            }
        }
    });
}

/// Where your card is looked for.
pub fn path() -> std::path::PathBuf {
    crate::store::file("me.vcf")
}

/// Whether there is a card to fill in from (MeCard.allowed): on Linux that
/// is the file being there and holding something, in place of Contacts'
/// answer to the permission question.
pub fn allowed() -> bool {
    read_if_needed();
    HELD.with(|h| h.borrow().0.is_some())
}

/// Reads your card again; whether there is one (MeCard.reload).
pub fn reload() -> bool {
    let card = std::fs::read_to_string(path())
        .ok()
        .and_then(|text| parse(&text));
    let got = card.is_some();
    HELD.with(|h| *h.borrow_mut() = (card, true));
    got
}

/// The card as last read, for a test run and for the rows.
pub fn card() -> Option<Card> {
    read_if_needed();
    HELD.with(|h| h.borrow().0.clone())
}

fn read_if_needed() {
    if !HELD.with(|h| h.borrow().1) {
        reload();
    }
}

/// The rows under a box of `kind`, from the card as last read. Nothing
/// unless the switch is on and there is a card (Browser.hang's guard).
pub fn offers(kind: &str) -> Vec<ContactOffer> {
    if !crate::prefs::with(|p| p.fills_contacts()) || !allowed() {
        return Vec::new();
    }
    match card() {
        Some(c) => offers_from(&c, kind),
        None => Vec::new(),
    }
}

/// The colour the boxes it fills flash, as CSS: the desktop's accent colour,
/// faint enough to read the text through (MeCard.tint). In place of
/// NSColor.controlAccentColor: libadwaita's `accent_bg_color`, which the
/// GNOME theme sets from Settings › Appearance, with Adwaita's blue when the
/// theme names no such colour.
pub fn tint() -> String {
    use gtk::gio::prelude::SettingsExt;
    // GNOME's accent colour (Settings › Appearance), one of the names
    // Adwaita offers, with its blue when the desktop names none.
    let name = gtk::gio::SettingsSchemaSource::default()
        .and_then(|s| s.lookup("org.gnome.desktop.interface", true))
        .filter(|s| s.has_key("accent-color"))
        .map(|_| {
            gtk::gio::Settings::new("org.gnome.desktop.interface")
                .string("accent-color")
                .to_string()
        })
        .unwrap_or_default();
    let (r, g, b) = accent(&name);
    tint_of(r, g, b)
}

/// Adwaita's accent colours, as libadwaita has them.
fn accent(name: &str) -> (f32, f32, f32) {
    let of = |hex: u32| {
        (
            ((hex >> 16) & 0xff) as f32 / 255.0,
            ((hex >> 8) & 0xff) as f32 / 255.0,
            (hex & 0xff) as f32 / 255.0,
        )
    };
    of(match name {
        "teal" => 0x2190a4,
        "green" => 0x3a944a,
        "yellow" => 0xc88800,
        "orange" => 0xed5b00,
        "red" => 0xe62d42,
        "pink" => 0xd56199,
        "purple" => 0x9141ac,
        "slate" => 0x6f8396,
        _ => 0x3584e4,
    })
}

/// The accent colour as CSS, 0.32 of the way over the text.
fn tint_of(r: f32, g: f32, b: f32) -> String {
    let byte = |part: f32| (part.clamp(0.0, 1.0) * 255.0).round() as i32;
    format!("rgba({}, {}, {}, 0.32)", byte(r), byte(g), byte(b))
}

/// The rows for a box of `kind`: one per address under an address's box, per
/// email under an email's, per number under a phone's; under a name's, one
/// per address. Four at most (MeCard.offers(from:for:)).
pub fn offers_from(card: &Card, kind: &str) -> Vec<ContactOffer> {
    let name = card.name();
    let email = card.emails.first().map(|(_, v)| v.clone());
    let phone = card.phones.first().map(|(_, v)| v.clone());
    let place = card.places.first().map(|(_, p)| p.clone());

    let fields = |email: Option<&str>, phone: Option<&str>, place: Option<&Place>| {
        let mut out: BTreeMap<String, String> = BTreeMap::new();
        let mut put = |k: &str, v: &str| {
            if !v.is_empty() {
                out.insert(k.to_string(), v.to_string());
            }
        };
        put("name", &name);
        put("given-name", &card.given);
        put("additional-name", &card.middle);
        put("family-name", &card.family);
        put("organization", &card.organization);
        put("email", email.unwrap_or(""));
        put("tel", phone.unwrap_or(""));
        put("tel-national", &national(phone.unwrap_or("")));
        if let Some(p) = place {
            let lines: Vec<String> = p
                .street
                .lines()
                .map(|l| l.trim().to_string())
                .filter(|l| !l.is_empty())
                .collect();
            put("street-address", &lines.join("\n"));
            put(
                "address-line1",
                lines.first().map(String::as_str).unwrap_or(""),
            );
            put("address-line2", &lines[1.min(lines.len())..].join(", "));
            put("address-level2", &p.city);
            put("address-level1", &p.state);
            put("postal-code", &p.postal);
            put("country", &p.iso.to_uppercase());
            put("country-name", &p.country);
        }
        out
    };

    let offer =
        |id: &str, all: BTreeMap<String, String>, detail: Vec<String>| -> Option<ContactOffer> {
            // What the box itself takes; a country's box shows its name.
            let shown = match kind {
                "country" => all.get("country-name").cloned(),
                "street-address" => all.get("street-address").map(|s| s.replace('\n', ", ")),
                k => all.get(k).cloned(),
            };
            let title = shown.filter(|t| !t.is_empty())?;
            let rest: Vec<String> = detail
                .into_iter()
                .filter(|d| !d.is_empty() && *d != title)
                .collect();
            let _ = id;
            Some(ContactOffer {
                title,
                detail: if rest.is_empty() {
                    "Your card".to_string()
                } else {
                    rest.join(" · ")
                },
                fields: serde_json::to_value(&all).unwrap_or(serde_json::Value::Null),
            })
        };

    let mut out: Vec<Option<ContactOffer>> = vec![];
    let addressy = kind.starts_with("address-")
        || matches!(
            kind,
            "street-address" | "postal-code" | "country" | "country-name"
        );
    if kind == "email" {
        for (i, (label, value)) in card.emails.iter().enumerate() {
            out.push(offer(
                &format!("email{i}"),
                fields(Some(value), phone.as_deref(), place.as_ref()),
                vec![name.clone(), shown_label(label)],
            ));
        }
    } else if kind == "tel" || kind == "tel-national" {
        for (i, (label, value)) in card.phones.iter().enumerate() {
            out.push(offer(
                &format!("tel{i}"),
                fields(email.as_deref(), Some(value), place.as_ref()),
                vec![name.clone(), shown_label(label)],
            ));
        }
    } else if addressy {
        for (i, (label, p)) in card.places.iter().enumerate() {
            let beside = if kind == "address-line1" || kind == "street-address" {
                name.clone()
            } else {
                one_line(p)
            };
            out.push(offer(
                &format!("place{i}"),
                fields(email.as_deref(), phone.as_deref(), Some(p)),
                vec![shown_label(label), beside],
            ));
        }
    } else {
        // A name or a company: with each address, or with none.
        if card.places.is_empty() {
            out.push(offer(
                "card",
                fields(email.as_deref(), phone.as_deref(), None),
                vec![
                    email.clone().unwrap_or_default(),
                    phone.clone().unwrap_or_default(),
                ],
            ));
        }
        for (i, (label, p)) in card.places.iter().enumerate() {
            out.push(offer(
                &format!("place{i}"),
                fields(email.as_deref(), phone.as_deref(), Some(p)),
                vec![one_line(p), shown_label(label)],
            ));
        }
    }
    out.into_iter().flatten().take(4).collect()
}

/// The number without its country's code, for a box that asks for it so
/// (tel-national): "+1 555 0100" is "555 0100". A number written with no
/// space after the code is left whole.
fn national(phone: &str) -> String {
    if phone.is_empty() {
        return String::new();
    }
    static CODE: std::sync::OnceLock<regex::Regex> = std::sync::OnceLock::new();
    CODE.get_or_init(|| regex::Regex::new(r"^\s*\+\d{1,3}[\s.\-]+").unwrap())
        .replace(phone, "")
        .to_string()
}

/// "home" as the file has it; "Home" as it is shown. "cell" is a mobile, as
/// Contacts names it.
fn shown_label(raw: &str) -> String {
    let word = match raw.trim().to_lowercase().as_str() {
        "" => return String::new(),
        "cell" | "mobile" => "mobile".to_string(),
        "voice" => return String::new(),
        other => other.to_string(),
    };
    let mut c = word.chars();
    match c.next() {
        Some(first) => first.to_uppercase().collect::<String>() + c.as_str(),
        None => String::new(),
    }
}

/// An address in a line, for the row beside something else of yours.
fn one_line(p: &Place) -> String {
    [p.street.lines().next().unwrap_or(""), &p.city]
        .iter()
        .map(|s| s.trim())
        .filter(|s| !s.is_empty())
        .collect::<Vec<_>>()
        .join(", ")
}

// MARK: - the file

/// A vCard (2.1, 3.0 or 4.0) read into a card: the first card in the file,
/// and of it only the keys MeCard.keys asks Contacts for.
pub fn parse(text: &str) -> Option<Card> {
    let mut card = Card::default();
    for line in unfold(text) {
        let Some((head, value)) = line.split_once(':') else {
            continue;
        };
        let mut parts = head.split(';');
        let name = parts.next().unwrap_or("");
        let params: Vec<&str> = parts.collect();
        // A group ("item1.EMAIL"), as iOS writes.
        let name = name.rsplit('.').next().unwrap_or(name).to_uppercase();
        let value = unescape(value);
        match name.as_str() {
            "END" => break,
            "FN" if card.full_name.is_empty() => card.full_name = value,
            "N" if card.family.is_empty() && card.given.is_empty() => {
                let bits: Vec<String> = value.split(';').map(|b| unescape(b)).collect();
                card.family = bits.first().cloned().unwrap_or_default();
                card.given = bits.get(1).cloned().unwrap_or_default();
                card.middle = bits.get(2).cloned().unwrap_or_default();
            }
            "ORG" if card.organization.is_empty() => {
                card.organization = value
                    .split(';')
                    .next()
                    .map(|o| unescape(o))
                    .unwrap_or_default();
            }
            "EMAIL" if !value.is_empty() => card.emails.push((label_of(&params), value)),
            "TEL" if !value.is_empty() => card.phones.push((label_of(&params), value)),
            "ADR" => {
                let bits: Vec<String> = value.split(';').map(|b| unescape(b)).collect();
                let at = |i: usize| bits.get(i).cloned().unwrap_or_default();
                // PO box, extended, street, locality, region, postal, country.
                let street = [at(1), at(2)]
                    .iter()
                    .filter(|s| !s.is_empty())
                    .cloned()
                    .collect::<Vec<_>>()
                    .join("\n");
                let country = at(6);
                let place = Place {
                    street,
                    city: at(3),
                    state: at(4),
                    postal: at(5),
                    iso: param(&params, "CC").unwrap_or_else(|| {
                        if country.len() == 2 {
                            country.clone()
                        } else {
                            String::new()
                        }
                    }),
                    country,
                };
                if place != Place::default() {
                    card.places.push((label_of(&params), place));
                }
            }
            _ => {}
        }
    }
    (!card.empty()).then_some(card)
}

/// vCard folds a long line onto the next, which starts with a space or tab.
fn unfold(text: &str) -> Vec<String> {
    let mut out: Vec<String> = vec![];
    for raw in text.split('\n') {
        let line = raw.trim_end_matches('\r');
        if (line.starts_with(' ') || line.starts_with('\t')) && !out.is_empty() {
            out.last_mut().unwrap().push_str(&line[1..]);
        } else {
            out.push(line.to_string());
        }
    }
    out
}

/// `\n`, `\,` and `\;` as vCard escapes them.
fn unescape(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    let mut chars = value.chars();
    while let Some(c) = chars.next() {
        if c != '\\' {
            out.push(c);
            continue;
        }
        match chars.next() {
            Some('n') | Some('N') => out.push('\n'),
            Some(other) => out.push(other),
            None => {}
        }
    }
    out
}

/// A property's parameter by name (`CC=GB`, `TYPE=home`).
fn param(params: &[&str], want: &str) -> Option<String> {
    params.iter().find_map(|p| {
        let (k, v) = p.split_once('=')?;
        k.eq_ignore_ascii_case(want)
            .then(|| v.trim_matches('"').to_string())
    })
}

/// A property's label: `TYPE=home`, or 2.1's bare `HOME`. The first one that
/// isn't a vCard housekeeping word.
fn label_of(params: &[&str]) -> String {
    let skip = |w: &str| {
        matches!(
            w.to_lowercase().as_str(),
            "internet" | "pref" | "voice" | "" | "x-apple-label"
        )
    };
    for p in params {
        let raw = match p.split_once('=') {
            Some((k, v)) if k.eq_ignore_ascii_case("TYPE") => v.to_string(),
            Some(_) => continue,
            None => p.to_string(),
        };
        for word in raw.trim_matches('"').split(',') {
            if !skip(word) {
                return word.to_string();
            }
        }
    }
    String::new()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ada() -> Card {
        parse(
            "BEGIN:VCARD\r\nVERSION:3.0\r\nN:Lovelace;Ada;;;\r\nFN:Ada Lovelace\r\n\
             EMAIL;TYPE=home:ada@example.test\r\nEMAIL;TYPE=work:ada@engines.test\r\n\
             TEL;TYPE=cell:+44 20 7946 0000\r\n\
             ADR;TYPE=home;CC=gb:;12 St James's Square;Flat 3;London;;SW1Y 4JH;United Kingdom\r\n\
             END:VCARD\r\n",
        )
        .unwrap()
    }

    /// Ported from upstream's ContactFillTests.testTheRowsFollowTheBox.
    #[test]
    fn the_rows_follow_the_box() {
        let card = ada();
        let field =
            |o: &ContactOffer, k: &str| o.fields.get(k).and_then(|v| v.as_str()).map(String::from);

        let emails = offers_from(&card, "email");
        assert_eq!(
            emails.iter().map(|o| o.title.clone()).collect::<Vec<_>>(),
            ["ada@example.test", "ada@engines.test"],
            "a row per email"
        );
        assert_eq!(
            field(&emails[0], "postal-code").as_deref(),
            Some("SW1Y 4JH"),
            "the rest of the card comes with it"
        );

        let street = offers_from(&card, "address-line1");
        assert_eq!(
            street.iter().map(|o| o.title.clone()).collect::<Vec<_>>(),
            ["12 St James's Square"]
        );
        assert_eq!(
            field(&street[0], "address-line2").as_deref(),
            Some("Flat 3")
        );
        assert_eq!(field(&street[0], "country").as_deref(), Some("GB"));

        let names = offers_from(&card, "name");
        assert_eq!(names[0].title, "Ada Lovelace");
        assert_eq!(
            field(&names[0], "organization"),
            None,
            "nothing empty is sent"
        );

        assert!(
            offers_from(&Card::default(), "email").is_empty(),
            "no email, no row"
        );

        let phones = offers_from(&card, "tel");
        assert_eq!(
            phones.iter().map(|o| o.title.clone()).collect::<Vec<_>>(),
            ["+44 20 7946 0000"]
        );
        assert_eq!(phones[0].detail, "Ada Lovelace · Mobile");
        assert_eq!(
            offers_from(&card, "tel-national")[0].title,
            "20 7946 0000",
            "without the country's code"
        );
        assert_eq!(
            offers_from(&card, "country")[0].title,
            "United Kingdom",
            "a country by its name"
        );
        assert_eq!(
            offers_from(&card, "street-address")[0].title,
            "12 St James's Square, Flat 3"
        );

        let nowhere =
            parse("BEGIN:VCARD\nVERSION:4.0\nN:;Ada;;;\nEMAIL:ada@example.test\nEND:VCARD\n")
                .unwrap();
        let lone = offers_from(&nowhere, "name");
        assert_eq!(
            lone.iter().map(|o| o.title.clone()).collect::<Vec<_>>(),
            ["Ada"],
            "a name with no address: one row"
        );
        assert_eq!(lone[0].detail, "ada@example.test");
    }

    #[test]
    fn a_v_card_is_read_as_contacts_writes_one() {
        let card = ada();
        assert_eq!(card.full_name, "Ada Lovelace");
        assert_eq!(
            (card.given.as_str(), card.family.as_str()),
            ("Ada", "Lovelace")
        );
        assert_eq!(card.emails[1], ("work".into(), "ada@engines.test".into()));
        assert_eq!(card.phones[0].0, "cell");
        assert_eq!(card.places[0].1.city, "London");
        assert_eq!(card.places[0].1.street, "12 St James's Square\nFlat 3");
        assert_eq!(card.places[0].1.iso, "gb", "RFC 6350's CC parameter");
        // A fold, an escape, a group and 2.1's bare label.
        let folded = parse(
            "BEGIN:VCARD\nVERSION:2.1\nFN:Grace Hop\n per\nitem1.EMAIL;HOME:g@example.test\n\
             ORG:Navy;Research\nADR;WORK:;;1 Main St\\, Suite 2;Arlington;VA;22202;USA\nEND:VCARD\n",
        )
        .unwrap();
        assert_eq!(folded.full_name, "Grace Hopper");
        assert_eq!(folded.emails[0], ("HOME".into(), "g@example.test".into()));
        assert_eq!(folded.organization, "Navy");
        assert_eq!(folded.places[0].1.street, "1 Main St, Suite 2");
        assert_eq!(
            folded.places[0].1.iso, "",
            "no CC, and USA is not two letters"
        );
        // Nothing in it, nothing read: `allowed` stays false on such a file.
        assert_eq!(parse("BEGIN:VCARD\nVERSION:3.0\nEND:VCARD\n"), None);
        assert_eq!(parse("not a vcard"), None);
    }

    /// Ported from upstream's ContactFillTests.testAnOriginIsTheOneThePageGives.
    #[test]
    fn an_origin_is_the_one_the_page_gives() {
        assert_eq!(
            origin_of("https://Shop.Example.test/checkout?x=1").as_deref(),
            Some("https://shop.example.test")
        );
        assert_eq!(
            origin_of("https://shop.example.test:443/").as_deref(),
            Some("https://shop.example.test")
        );
        assert_eq!(
            origin_of("https://shop.example.test:8443/").as_deref(),
            Some("https://shop.example.test:8443")
        );
        assert_eq!(
            origin_of("http://127.0.0.1:8765/").as_deref(),
            Some("http://127.0.0.1:8765")
        );
        assert_ne!(
            origin_of("https://www.example.test/"),
            origin_of("https://example.test/")
        );
        assert_eq!(origin_of("about:blank"), None);
        assert_eq!(switch(false), "window.__officeContacts = false;");
    }

    #[test]
    fn the_flash_is_the_desktops_accent_colour() {
        assert_eq!(tint_of(0.21, 0.52, 0.894), "rgba(54, 133, 228, 0.32)");
        assert_eq!(tint_of(0.0, 1.0, 0.0), "rgba(0, 255, 0, 0.32)");
        // The desktop's name for it, as Adwaita has the colour.
        assert_eq!(accent("purple"), accent("purple"));
        let (r, g, b) = accent("red");
        assert_eq!(tint_of(r, g, b), "rgba(230, 45, 66, 0.32)");
        let (r, g, b) = accent("nothing of the sort");
        assert_eq!(
            tint_of(r, g, b),
            "rgba(53, 132, 228, 0.32)",
            "Adwaita's blue"
        );
    }
}
