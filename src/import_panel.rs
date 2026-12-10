//! Port of ImportPanel.swift: bringing things over from another browser,
//! all in one place — which browser, which of its profiles, and what of it.
//! `search://import` in its own tab, drawn as a plate rather than an HTML
//! page, as the other native pages are.
//!
//! What each browser holds is counted as the panel opens, from its files
//! alone — no key is asked for and nothing is decrypted, so nothing prompts
//! until Bring them in is pressed. Then the keyring is asked once, for that
//! browser's word.
//!
//! Linux's differences, all from the batch's other modules rather than from
//! here: there is no Safari to send to its own export, no "choose the data
//! folder" (nothing keeps Search out of a folder it owns), and extensions
//! are left out of the switches until B13 can install one. The Mac-only
//! browsers of upstream's list are in DROPPED.md.

use crate::import_record::Added;
use crate::plate;
use gtk::prelude::*;
use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::sync::{Arc, Weak};

/// One browser the panel can bring from, of either family.
#[derive(Clone, Debug, PartialEq)]
pub enum Which {
    Chromium(crate::import_chromium::Source),
    Mozilla(crate::import::Source),
}

impl Which {
    pub fn name(&self) -> &'static str {
        match self {
            Which::Chromium(s) => s.name,
            Which::Mozilla(s) => s.name,
        }
    }

    pub fn profiles(&self) -> Vec<std::path::PathBuf> {
        match self {
            Which::Chromium(s) => s.profiles(),
            Which::Mozilla(s) => s.profiles(),
        }
    }

    /// Whether its saved passwords can be read at all.
    pub fn imports_passwords(&self) -> bool {
        match self {
            Which::Chromium(s) => s.imports_passwords,
            Which::Mozilla(_) => true,
        }
    }

    /// Zen keeps spaces, pinned tabs and Essentials of its own.
    pub fn keeps_spaces(&self) -> bool {
        matches!(self, Which::Mozilla(s) if s.name == "Zen")
    }
}

/// Every browser on this computer, in upstream's order: the Chromium ones,
/// then the Gecko ones (ImportSource.installed).
pub fn installed() -> Vec<Which> {
    let mut out: Vec<Which> = crate::import_chromium::installed()
        .into_iter()
        .map(Which::Chromium)
        .collect();
    out.extend(
        crate::import::SOURCES
            .iter()
            .filter(|s| !s.profiles().is_empty())
            .map(|s| Which::Mozilla(s.clone())),
    );
    out
}

/// How much there is to bring from the profile chosen (ImportSource.Preview).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Preview {
    pub bookmarks: usize,
    pub places: usize,
    pub passwords: usize,
    pub tabs: usize,
    pub found_tabs: usize,
    pub groups: usize,
    pub pins: usize,
}

/// What a browser holds, counted from its files alone.
pub fn preview(which: &Which, profile: Option<&str>) -> Preview {
    match which {
        Which::Chromium(source) => {
            let seen = crate::import_chromium::preview(source, profile, 3000);
            let session = crate::import_session::sessions(source, profile);
            Preview {
                bookmarks: seen.bookmarks,
                places: seen.places,
                passwords: seen.passwords,
                tabs: session.tabs(),
                found_tabs: session.found,
                groups: session.groups.len(),
                pins: session
                    .windows
                    .iter()
                    .flatten()
                    .filter(|t| t.pinned)
                    .count(),
            }
        }
        Which::Mozilla(source) => {
            let folder = match profile {
                Some(name) => source
                    .profiles()
                    .into_iter()
                    .find(|p| p.file_name().is_some_and(|n| n == name)),
                None => source.profiles().into_iter().next(),
            };
            let Some(folder) = folder else {
                return Preview::default();
            };
            let session = crate::import_gecko_tabs::sessions(source, profile);
            Preview {
                bookmarks: crate::import::bookmarks(&folder).len(),
                places: crate::import::history(&folder).len(),
                passwords: std::fs::read_to_string(folder.join("logins.json"))
                    .map(|j| crate::import::sealed_logins(&j).len())
                    .unwrap_or(0),
                tabs: session.tabs(),
                found_tabs: session.found,
                groups: session.groups.len(),
                pins: if source.name == "Zen" {
                    crate::import::zen_pins(&folder).len()
                } else {
                    session
                        .windows
                        .iter()
                        .flatten()
                        .filter(|t| t.pinned)
                        .count()
                },
            }
        }
    }
}

/// A date as the sheet says it: "27 Sep" (upstream's
/// `.dateTime.day().month()`).
pub fn day_month(t2001: f64) -> String {
    gtk::glib::DateTime::from_unix_local((t2001 + crate::session::REFERENCE).floor() as i64)
        .ok()
        .and_then(|d| d.format("%-d %b").ok())
        .map(|s| s.to_string())
        .unwrap_or_default()
}

/// "1 bookmark", "3,004 places" — upstream's count(_:_:).
pub fn counted(n: usize, one: &str) -> String {
    if n == 1 {
        format!("1 {one}")
    } else {
        format!("{} {one}s", thousands(n))
    }
}

fn thousands(n: usize) -> String {
    let digits = n.to_string();
    let mut out = String::new();
    for (i, c) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i) % 3 == 0 {
            out.push(',');
        }
        out.push(c);
    }
    out
}

/// The line under a browser's name: what it has, and when things last came
/// from it (ImportPanel.detail).
pub fn detail(which: &Which, seen: &Preview) -> String {
    let mut parts: Vec<String> = vec![];
    for (n, one) in [
        (seen.bookmarks, "bookmark"),
        (seen.places, "place"),
        (seen.passwords, "password"),
    ] {
        if n > 0 {
            parts.push(counted(n, one));
        }
    }
    if seen.found_tabs > 0 {
        parts.push(counted(seen.found_tabs, "open tab"));
    }
    if which.keeps_spaces() && seen.pins > 0 {
        parts.push(counted(seen.pins, "pinned tab"));
    }
    if let Some(record) = crate::import_record::of(which.name()) {
        parts.push(format!("brought {}", day_month(record.date)));
    }
    if parts.is_empty() {
        "Nothing to bring in".into()
    } else {
        parts.join(" · ")
    }
}

/// What was brought from it before, in a line (ImportPanel.broughtBefore).
pub fn brought_before(record: &crate::import_record::ImportRecord) -> String {
    let parts: Vec<String> = [
        (record.bookmarks, "bookmark"),
        (record.places, "place"),
        (record.passwords, "password"),
        (record.spaces.unwrap_or(0), "space"),
        (record.pinned.unwrap_or(0), "pinned tab"),
    ]
    .iter()
    .filter(|(n, _)| *n > 0)
    .map(|(n, one)| counted(*n as usize, one))
    .collect();
    let what = if parts.is_empty() {
        "Nothing new".to_string()
    } else {
        parts.join(", ")
    };
    format!("{what}, {}", day_month(record.date))
}

/// SourceRow's ring at `t` of the way from left alone (0) to chosen (1):
/// its stroke, 1.2 to 4.5, and its colour, faint to ink.
fn ring_look(t: f64, dark: bool) -> (f64, crate::design::Rgba) {
    let (a, b) = (
        crate::design::palette::FAINT.get(dark),
        crate::design::palette::INK.get(dark),
    );
    let mix = |x: f64, y: f64| x * (1.0 - t) + y * t;
    (
        mix(1.2, 4.5),
        crate::design::Rgba(mix(a.0, b.0), mix(a.1, b.1), mix(a.2, b.2), mix(a.3, b.3)),
    )
}

/// The ring before a browser's name, 14 across, drawn inside its edge
/// (`Circle().strokeBorder`), moving to `to` on settle from `from`
/// (ImportPanel's `.animation(Motion.settle, value: pick)`).
fn ring(from: f64, to: f64) -> gtk::DrawingArea {
    let area = gtk::DrawingArea::new();
    area.set_content_width(14);
    area.set_content_height(14);
    area.set_valign(gtk::Align::Center);
    let t = Rc::new(Cell::new(from));
    let at = t.clone();
    area.set_draw_func(move |_, cr, w, h| {
        let (width, c) = ring_look(at.get(), crate::style::dark());
        let r = f64::from(w.min(h)) / 2.0;
        cr.set_source_rgba(c.0, c.1, c.2, c.3);
        cr.set_line_width(width);
        cr.arc(
            f64::from(w) / 2.0,
            f64::from(h) / 2.0,
            (r - width / 2.0).max(0.0),
            0.0,
            std::f64::consts::TAU,
        );
        let _ = cr.stroke();
    });
    if from != to {
        crate::motion_run::run(
            &area,
            "ring",
            crate::design::motion::settle_curve(),
            from,
            to,
            move |a, v| {
                t.set(v);
                a.queue_draw();
            },
        );
    }
    area
}

/// Whether "Bring them in" has something to do: a kind wanted that the
/// browser holds some of (ImportPanel's `.disabled(…)`).
fn anything(w: Wants, seen: &Preview, keeps_spaces: bool) -> bool {
    (w.passwords && seen.passwords > 0)
        || (w.bookmarks && seen.bookmarks > 0)
        || (w.history && seen.places > 0)
        || (w.tabs && seen.tabs > 0)
        || (w.spaces && keeps_spaces && seen.pins > 0)
}

/// What the switches are set to.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Wants {
    pub passwords: bool,
    pub bookmarks: bool,
    pub history: bool,
    pub tabs: bool,
    /// Zen's spaces, its pinned tabs and its Essentials.
    pub spaces: bool,
}

impl Default for Wants {
    fn default() -> Wants {
        Wants {
            passwords: true,
            bookmarks: true,
            history: true,
            tabs: false,
            spaces: true,
        }
    }
}

/// What a bring said, and whether bookmarks landed (ImportPanel's
/// `brought` and `marksLanded`).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Brought {
    pub said: Vec<Said>,
    pub marks_landed: bool,
}

/// The pills of the foot once something was brought: the bar is offered
/// only when bookmarks have just arrived and it is off (ImportPanel's foot).
pub fn foot_after(marks_landed: bool, bar_on: bool) -> Vec<&'static str> {
    let mut pills = vec!["Show bookmarks"];
    if marks_landed && !bar_on {
        pills.push("Show the bookmarks bar");
    }
    pills.push("Show passwords");
    pills
}

/// One line of what came of it, as the foot says it.
#[derive(Clone, Debug, PartialEq)]
pub struct Said {
    pub ok: bool,
    pub text: String,
}

/// Brings what was asked for over from `which`, and says what came of each
/// kind (ImportPanel.bring). The keyring is asked once here, for the
/// passwords, and not at all without them.
pub fn bring(
    browser: &crate::browser::BrowserRef,
    which: &Which,
    profile: Option<&str>,
    wants: Wants,
    seen: &Preview,
) -> Brought {
    let mut said: Vec<Said> = vec![];
    let mut added = Added::default();
    let mut marks_landed = false;

    // A kind it has none of isn't read at all: no keyring question for a
    // browser with no passwords.
    if wants.passwords && which.imports_passwords() && seen.passwords > 0 {
        said.push(take_passwords(which, profile, &mut added));
    }
    if wants.bookmarks && seen.bookmarks > 0 {
        let (line, landed) = take_bookmarks(which, profile, &mut added);
        marks_landed = landed;
        said.push(line);
    }
    if wants.history && seen.places > 0 {
        said.push(take_history(which, profile, &mut added));
    }
    if wants.spaces && which.keeps_spaces() && seen.pins > 0 {
        said.push(take_pins(browser, which, profile, &mut added));
    }
    if wants.tabs && seen.tabs > 0 {
        said.push(take_tabs(browser, which, profile));
    }
    if said.is_empty() {
        said.push(Said {
            ok: false,
            text: "Nothing of that kind to bring".into(),
        });
    } else {
        crate::import_record::note(which.name(), added);
    }
    Brought { said, marks_landed }
}

fn take_passwords(which: &Which, profile: Option<&str>, added: &mut Added) -> Said {
    // A test run's vault is a plain file: real passwords never go there.
    if crate::store::testing() {
        return Said {
            ok: false,
            text: "A test run keeps no passwords".into(),
        };
    }
    match which {
        Which::Chromium(source) => match crate::import_chromium::read(source, profile) {
            Ok(found) => {
                let mut kept = 0;
                for login in &found.logins {
                    if crate::vault::save(
                        &login.host,
                        &login.user,
                        &login.password,
                        login.used,
                        login.clear,
                    ) {
                        kept += 1;
                    }
                }
                for host in &found.never {
                    crate::vault::set_never(host);
                }
                // A Passwords panel open behind this sheet shows them at
                // once (Browser.relist).
                crate::passwords_panel::relist();
                added.passwords += kept as i64;
                // Ones that didn't decrypt: said, so an import that brought
                // nothing says why rather than "0 passwords".
                let skipped = if found.skipped > 0 {
                    format!(" ({} skipped: no address)", thousands(found.skipped))
                } else {
                    String::new()
                };
                let locked = if found.undecrypted > 0 {
                    format!(
                        " — {} couldn't be decrypted with {}'s key",
                        thousands(found.undecrypted),
                        source.name
                    )
                } else {
                    String::new()
                };
                Said {
                    ok: kept > 0 || found.undecrypted == 0,
                    text: counted(kept, "password") + &skipped + &locked,
                }
            }
            Err(crate::import_chromium::Trouble::NoPassphrase) => Said {
                ok: false,
                text: format!(
                    "The keyring didn't hand over {}'s word — unlock it and try again",
                    source.name
                ),
            },
            Err(_) => Said {
                ok: false,
                text: format!("No passwords readable in {}", source.name),
            },
        },
        Which::Mozilla(source) => {
            let Some(folder) = folder_of(which, profile) else {
                return Said {
                    ok: false,
                    text: format!("No profile to read in {}", source.name),
                };
            };
            match crate::import::passwords(&folder) {
                Ok((kept, _)) => {
                    added.passwords += kept as i64;
                    Said {
                        ok: kept > 0,
                        text: counted(kept, "password"),
                    }
                }
                Err(trouble) => Said {
                    ok: false,
                    text: trouble,
                },
            }
        }
    }
}

/// The line it says, and whether any bookmarks are here now, new or
/// already (`added + already > 0`).
fn take_bookmarks(which: &Which, profile: Option<&str>, added: &mut Added) -> (Said, bool) {
    let nodes = match which {
        Which::Chromium(source) => crate::import_chromium::bookmarks(source, profile),
        Which::Mozilla(_) => match folder_of(which, profile) {
            Some(folder) => crate::bookmarks::tree(crate::import::bookmarks(&folder)),
            None => vec![],
        },
    };
    let (kept, already) = crate::bookmarks::with(|m| m.take(nodes, which.name()));
    added.bookmarks += kept as i64;
    let landed = kept + already > 0;
    let already = if already > 0 {
        format!(" ({} already here)", thousands(already))
    } else {
        String::new()
    };
    let said = Said {
        ok: kept > 0,
        text: counted(kept, "bookmark") + &already,
    };
    (said, landed)
}

fn take_history(which: &Which, profile: Option<&str>, added: &mut Added) -> Said {
    let places: Vec<crate::import::Place> = match which {
        Which::Chromium(source) => crate::import_chromium::places(source, profile, 3000),
        Which::Mozilla(_) => match folder_of(which, profile) {
            Some(folder) => crate::import::history(&folder)
                .into_iter()
                .map(|(url, title, count, last)| crate::import::Place {
                    url,
                    title,
                    count,
                    last: last - crate::session::REFERENCE,
                })
                .collect(),
            None => vec![],
        },
    };
    crate::history::with(|h| {
        for p in &places {
            h.take(&p.url, &p.title, p.count, p.last);
        }
        h.settle();
    });
    added.places += places.len() as i64;
    Said {
        ok: !places.is_empty(),
        text: counted(places.len(), "place"),
    }
}

/// Zen's pins and Essentials, as pins here (Browser.takeArc's Linux half,
/// which import.rs has had since the Mozilla side was ported).
fn take_pins(
    browser: &crate::browser::BrowserRef,
    which: &Which,
    profile: Option<&str>,
    added: &mut Added,
) -> Said {
    let Some(folder) = folder_of(which, profile) else {
        return Said {
            ok: false,
            text: "No profile to read".into(),
        };
    };
    let have: Vec<String> = browser
        .pins()
        .iter()
        .filter_map(|t| t.home.borrow().clone())
        .collect();
    let mut made = 0;
    for (title, url, _) in crate::import::zen_pins(&folder) {
        if have.contains(&url) {
            continue;
        }
        browser.add_pin(&url, &title);
        made += 1;
    }
    added.pinned += made as i64;
    Said {
        ok: made > 0,
        text: counted(made, "pinned tab"),
    }
}

/// The browser's open tabs, asleep at the end of this space, its pinned
/// tabs as pins (ImportPanel's takeSession).
fn take_tabs(browser: &crate::browser::BrowserRef, which: &Which, profile: Option<&str>) -> Said {
    let snapshot = match which {
        Which::Chromium(source) => crate::import_session::sessions(source, profile),
        Which::Mozilla(source) => crate::import_gecko_tabs::sessions(source, profile),
    };
    let mut tabs = 0;
    let mut pins = 0;
    for tab in snapshot.windows.iter().flatten() {
        if tab.pinned {
            browser.add_pin(&tab.url, &tab.title);
            pins += 1;
        } else {
            browser.open_asleep(&tab.url, &tab.title);
            tabs += 1;
        }
    }
    let groups = if snapshot.groups.is_empty() {
        String::new()
    } else {
        format!(" in {}", counted(snapshot.groups.len(), "group"))
    };
    let pinned = if pins > 0 {
        format!(", {}", counted(pins, "pin"))
    } else {
        String::new()
    };
    Said {
        ok: tabs + pins > 0,
        text: format!("{}{groups}{pinned}", counted(tabs, "open tab")),
    }
}

fn folder_of(which: &Which, profile: Option<&str>) -> Option<std::path::PathBuf> {
    let all = which.profiles();
    match profile {
        Some(name) => all
            .into_iter()
            .find(|p| p.file_name().is_some_and(|n| n == name)),
        None => all.into_iter().next(),
    }
}

// MARK: - the panel

/// `search://import` in its tab.
pub fn panel(browser: &crate::browser::BrowserRef, wanted: Option<&str>) -> gtk::Widget {
    let plate = Rc::new(plate::Plate::new("Bring things over", 580, true, || {}));
    let column = gtk::Box::new(gtk::Orientation::Vertical, 14);
    let head = plate::foot_text(
        "Nothing in the other browser changes. Passwords go into your keyring.",
        true,
    );
    head.set_xalign(0.0);
    column.append(&head);

    let sources = installed();
    if sources.is_empty() {
        let card = plate::card();
        card.append(&plate::nothing("No other browser found on this computer."));
        column.append(&card);
        plate.content.append(&column);
        return plate.root.clone().upcast();
    }

    let picked: Rc<RefCell<Which>> = Rc::new(RefCell::new(
        sources
            .iter()
            .find(|s| Some(s.name()) == wanted)
            .cloned()
            .unwrap_or_else(|| sources[0].clone()),
    ));
    let profile: Rc<RefCell<Option<String>>> = Rc::new(RefCell::new(None));
    let wants = Rc::new(Cell::new(Wants::default()));
    let bringing = Rc::new(Cell::new(false));
    // What came of the last bring; cleared when another browser or profile
    // is picked (ImportPanel's `brought`).
    let brought: Rc<RefCell<Option<Brought>>> = Rc::new(RefCell::new(None));

    column.append(&plate::caption("On this computer"));
    let list = plate::card();
    column.append(&list);
    let options = gtk::Box::new(gtk::Orientation::Vertical, 0);
    column.append(&options);
    plate.content.append(&column);

    // The foot: what came of it, then Bring them in and a file instead.
    // The plate's own foot is a row, so these stand in a column of their
    // own inside it.
    let below = gtk::Box::new(gtk::Orientation::Vertical, 10);
    below.set_hexpand(true);
    plate.foot.append(&below);
    let answers = gtk::Box::new(gtk::Orientation::Vertical, 5);
    below.append(&answers);
    let feet = gtk::Box::new(gtk::Orientation::Horizontal, 8);
    below.append(&feet);
    plate.show_foot();

    let draw: Rc<RefCell<Option<Rc<dyn Fn()>>>> = Rc::new(RefCell::new(None));
    let again = {
        let draw = draw.clone();
        move || {
            if let Some(d) = draw.borrow().clone() {
                d()
            }
        }
    };

    // The browser whose ring was drawn full last time.
    let ringed: Rc<RefCell<Option<String>>> = Rc::new(RefCell::new(None));
    let paint: Rc<dyn Fn()> = {
        let (list, options, answers, feet) =
            (list.clone(), options.clone(), answers.clone(), feet.clone());
        let ringed = ringed.clone();
        let (picked, profile, wants, bringing, brought) = (
            picked.clone(),
            profile.clone(),
            wants.clone(),
            bringing.clone(),
            brought.clone(),
        );
        let (browser, sources, again) = (browser.clone(), sources.clone(), again.clone());
        Rc::new(move || {
            let empty = |w: &gtk::Box| {
                while let Some(c) = w.first_child() {
                    w.remove(&c);
                }
            };
            empty(&list);
            empty(&options);
            empty(&feet);
            if brought.borrow().is_none() {
                empty(&answers);
            }
            let now = picked.borrow().clone();
            let chosen = profile.borrow().clone();
            let seen = preview(&now, chosen.as_deref());

            for (i, source) in sources.iter().enumerate() {
                if i > 0 {
                    list.append(&plate::rule(None));
                }
                let here = source.name() == now.name();
                let counts = if here {
                    seen.clone()
                } else {
                    preview(source, None)
                };
                let row = plate::line(source.name(), Some(&detail(source, &counts)), None);
                row.set_spacing(12);
                row.add_css_class("import-row");
                if here {
                    row.add_css_class("open");
                }
                // The ring: the one picked just now thickens into place, the
                // one it was moves back; the rest stand as they are.
                let was = ringed.borrow().as_deref() == Some(source.name());
                let (from, to) = match (here, was) {
                    (true, true) => (1.0, 1.0),
                    (true, false) if ringed.borrow().is_some() => (0.0, 1.0),
                    (true, false) => (1.0, 1.0),
                    (false, true) => (1.0, 0.0),
                    (false, false) => (0.0, 0.0),
                };
                row.prepend(&ring(from, to));
                let click = gtk::GestureClick::new();
                let (picked, profile, source, again, bringing, brought) = (
                    picked.clone(),
                    profile.clone(),
                    source.clone(),
                    again.clone(),
                    bringing.clone(),
                    brought.clone(),
                );
                click.connect_released(move |_, _, _, _| {
                    if bringing.get() {
                        return;
                    }
                    *picked.borrow_mut() = source.clone();
                    *profile.borrow_mut() = None;
                    *brought.borrow_mut() = None;
                    again();
                });
                row.add_controller(click);
                list.append(&row);
            }

            *ringed.borrow_mut() = Some(now.name().to_string());

            // What came from it before.
            let card = plate::card();
            if let Some(record) = crate::import_record::of(now.name()) {
                card.append(&plate::line(
                    "Brought before",
                    Some(&brought_before(&record)),
                    None,
                ));
                card.append(&plate::rule(None));
            }
            // Which profile, when it has more than one.
            let folders = now.profiles();
            if folders.len() > 1 {
                let names: Vec<String> = std::iter::once("All profiles".to_string())
                    .chain(folders.iter().map(|f| {
                        f.file_name()
                            .map(|n| n.to_string_lossy().to_string())
                            .unwrap_or_default()
                    }))
                    .collect();
                let choose = gtk::DropDown::from_strings(
                    &names.iter().map(String::as_str).collect::<Vec<_>>(),
                );
                let at = chosen
                    .as_deref()
                    .and_then(|name| {
                        folders
                            .iter()
                            .position(|f| f.file_name().is_some_and(|n| n == name))
                    })
                    .map(|i| i + 1)
                    .unwrap_or(0);
                choose.set_selected(at as u32);
                let (profile, folders, again, brought) = (
                    profile.clone(),
                    folders.clone(),
                    again.clone(),
                    brought.clone(),
                );
                choose.connect_selected_notify(move |d| {
                    *brought.borrow_mut() = None;
                    let at = d.selected() as usize;
                    *profile.borrow_mut() = (at > 0).then(|| {
                        folders[at - 1]
                            .file_name()
                            .map(|n| n.to_string_lossy().to_string())
                            .unwrap_or_default()
                    });
                    again();
                });
                card.append(&plate::line(
                    "Profile",
                    None,
                    Some(choose.upcast_ref::<gtk::Widget>()),
                ));
                card.append(&plate::rule(None));
            }

            // The switches: a kind it has none of is off and out of reach.
            let mut rows: Vec<(&str, String, bool, bool)> = vec![
                (
                    "Passwords",
                    if now.imports_passwords() {
                        counted(seen.passwords, "password")
                    } else {
                        format!("{} keeps them behind a key of its own", now.name())
                    },
                    wants.get().passwords,
                    seen.passwords > 0 && now.imports_passwords(),
                ),
                (
                    "Bookmarks",
                    counted(seen.bookmarks, "bookmark"),
                    wants.get().bookmarks,
                    seen.bookmarks > 0,
                ),
                (
                    "History",
                    counted(seen.places, "place"),
                    wants.get().history,
                    seen.places > 0,
                ),
            ];
            let tabs = if seen.found_tabs > seen.tabs {
                format!(
                    "The first {} of {} open tabs — asleep at the end of this space",
                    thousands(seen.tabs),
                    thousands(seen.found_tabs)
                )
            } else if seen.tabs > 0 {
                format!(
                    "{} — asleep at the end of this space, pinned tabs as pins",
                    counted(seen.tabs, "open tab")
                )
            } else {
                format!("None open in {}", now.name())
            };
            rows.push(("Open tabs", tabs, wants.get().tabs, seen.tabs > 0));
            if now.keeps_spaces() {
                rows.push((
                    "Pinned tabs and Essentials",
                    format!("{} — each a pin here", counted(seen.pins, "pinned tab")),
                    wants.get().spaces,
                    seen.pins > 0,
                ));
            }
            // The foot's button, once it is made: a switch only changes
            // whether it can be pressed, so the panel isn't drawn again under
            // a knob still on its way across.
            let bring_slot: Rc<RefCell<Option<gtk::glib::WeakRef<gtk::Button>>>> =
                Rc::new(RefCell::new(None));
            for (i, (title, detail, on, can)) in rows.into_iter().enumerate() {
                if i > 0 || card.first_child().is_some() {
                    card.append(&plate::rule(None));
                }
                // Upstream's Switch, its knob on settle; one it has none of
                // off, out of reach and faint (ImportPanel's
                // `Switch(on: .constant(false)).disabled(true).opacity(0.4)`).
                let (wants, title_owned, slot) =
                    (wants.clone(), title.to_string(), bring_slot.clone());
                let (seen, keeps) = (seen.clone(), now.keeps_spaces());
                let switch = crate::switch::switch(on && can, move |active| {
                    let mut w = wants.get();
                    match title_owned.as_str() {
                        "Passwords" => w.passwords = active,
                        "Bookmarks" => w.bookmarks = active,
                        "History" => w.history = active,
                        "Open tabs" => w.tabs = active,
                        _ => w.spaces = active,
                    }
                    wants.set(w);
                    if let Some(b) = slot.borrow().as_ref().and_then(|b| b.upgrade()) {
                        b.set_sensitive(anything(w, &seen, keeps));
                    }
                });
                switch.set_sensitive(can && !bringing.get());
                if !can {
                    switch.set_opacity(0.4);
                }
                card.append(&plate::line(
                    title,
                    Some(&detail),
                    Some(switch.upcast_ref::<gtk::Widget>()),
                ));
            }
            options.append(&card);

            // The foot: once something came, where to see it; until then,
            // Bring them in. The Arc offer under what came (arcLanded) is
            // left out: it follows only Arc's own spaces, and Arc has no
            // Linux build to bring them from (ImportArc.sessionRepeatsSpaces).
            let landed = brought.borrow().as_ref().map(|b| b.marks_landed);
            if let Some(marks_landed) = landed {
                let bar_on = crate::prefs::with(|p| p.bookmarks_bar());
                for name in foot_after(marks_landed, bar_on) {
                    let (browser, again) = (browser.clone(), again.clone());
                    feet.append(&plate::pill(name, false, move || {
                        use crate::internal_pages::{InternalPage, Kind};
                        match name {
                            "Show bookmarks" => {
                                browser.lead(&InternalPage::new(Kind::Bookmarks, None))
                            }
                            "Show passwords" => {
                                browser.lead(&InternalPage::new(Kind::Passwords, None))
                            }
                            _ => {
                                // The bar comes in above the page, where it
                                // is seen; the pill goes once it is on.
                                crate::prefs::with(|p| p.set_bookmarks_bar(true));
                                again();
                            }
                        }
                    }));
                }
            }
            let can_bring = anything(wants.get(), &seen, now.keeps_spaces());
            let bring_in = {
                let (browser, picked, profile, wants, bringing, answers, again, brought) = (
                    browser.clone(),
                    picked.clone(),
                    profile.clone(),
                    wants.clone(),
                    bringing.clone(),
                    answers.clone(),
                    again.clone(),
                    brought.clone(),
                );
                let seen = seen.clone();
                plate::pill("Bring them in", true, move || {
                    if bringing.replace(true) {
                        return;
                    }
                    let came = bring(
                        &browser,
                        &picked.borrow().clone(),
                        profile.borrow().as_deref(),
                        wants.get(),
                        &seen,
                    );
                    let said = came.said.clone();
                    *brought.borrow_mut() = Some(came);
                    bringing.set(false);
                    while let Some(c) = answers.first_child() {
                        answers.remove(&c);
                    }
                    for line in said {
                        let row = gtk::Box::new(gtk::Orientation::Horizontal, 8);
                        let mark = gtk::Image::from_icon_name(if line.ok {
                            "object-select-symbolic"
                        } else {
                            "dialog-information-symbolic"
                        });
                        mark.set_pixel_size(11);
                        row.append(&mark);
                        let text = plate::foot_text(&line.text, !line.ok);
                        text.set_wrap(true);
                        text.set_xalign(0.0);
                        row.append(&text);
                        answers.append(&row);
                    }
                    // What came of it fades in, on settle (ImportPanel's
                    // `.transition(.opacity)` under `.animation(Motion.settle, value: brought)`).
                    answers.set_opacity(0.0);
                    crate::motion_run::run(
                        &answers,
                        "opacity",
                        crate::design::motion::settle_curve(),
                        0.0,
                        1.0,
                        |w, v| w.set_opacity(v.clamp(0.0, 1.0)),
                    );
                    again();
                })
            };
            bring_in.set_sensitive(can_bring && !bringing.get());
            *bring_slot.borrow_mut() = Some(bring_in.downgrade());
            if landed.is_none() {
                feet.append(&bring_in);
            }
            let spring = gtk::Box::new(gtk::Orientation::Horizontal, 0);
            spring.set_hexpand(true);
            feet.append(&spring);
            // A file another browser exported, instead of one on this
            // computer (Browser.importFile).
            {
                let (browser, again) = (browser.clone(), again.clone());
                feet.append(&plate::pill("File…", false, move || {
                    choose_file(&browser, again.clone());
                }));
            }
        })
    };
    *draw.borrow_mut() = Some(paint.clone());
    paint();
    plate.root.clone().upcast()
}

/// Bring in… from a file another browser exported: bookmarks (.html),
/// passwords (.csv), or a browsing-data export (.zip). Upstream's
/// Browser.importFile, with GTK's chooser in place of NSOpenPanel — the
/// panel's File… and the passwords panel's both come here.
thread_local! {
    static FILE_IMPORTS: RefCell<Vec<Weak<crate::import_file::Control>>> = const { RefCell::new(Vec::new()) };
}

pub fn cancel_all_file_imports() {
    FILE_IMPORTS.with(|imports| {
        for control in imports
            .borrow_mut()
            .drain(..)
            .filter_map(|job| job.upgrade())
        {
            control.cancel();
        }
    });
}

pub fn choose_file(browser: &crate::browser::BrowserRef, done: impl Fn() + Clone + 'static) {
    let chooser = gtk::FileDialog::builder()
        .title("Bring in from a file")
        .accept_label("Bring In")
        .build();
    let window = crate::windows::all()
        .into_iter()
        .find(|window| Rc::ptr_eq(&window.browser, browser))
        .map(|window| window.window.clone());
    let browser = browser.clone();
    chooser.open(window.as_ref(), gtk::gio::Cancellable::NONE, {
        let window = window.clone();
        move |answer| {
            let Ok(file) = answer else { return };
            let Some(path) = file.path() else { return };

            let dialog = gtk::Dialog::builder()
                .title("Bringing in from a file…")
                .modal(true)
                .destroy_with_parent(true)
                .build();
            dialog.set_transient_for(window.as_ref());
            dialog.add_button("Cancel", gtk::ResponseType::Cancel);
            let control = Arc::new(crate::import_file::Control::default());
            FILE_IMPORTS.with(|imports| {
                let mut imports = imports.borrow_mut();
                imports.retain(|job| job.strong_count() > 0);
                imports.push(Arc::downgrade(&control));
            });
            let cancel = control.clone();
            dialog.connect_response(move |dialog, _| {
                cancel.cancel();
                dialog.set_response_sensitive(gtk::ResponseType::Cancel, false);
                dialog.set_title(Some("Cancelling…"));
            });
            let cancel = control.clone();
            dialog.connect_destroy(move |_| cancel.cancel());
            dialog.present();

            gtk::glib::spawn_future_local(async move {
                let worker = control.clone();
                let result =
                    gtk::gio::spawn_blocking(move || crate::import_file::read(&path, &worker))
                        .await;
                let said = if control.is_cancelled() {
                    "Import cancelled".to_string()
                } else {
                    match result {
                        Ok(Ok(found)) => take_file(&browser, found),
                        Ok(Err(crate::import_file::Error::Cancelled)) => "Import cancelled".into(),
                        _ => "That file couldn't be read".into(),
                    }
                };
                dialog.destroy();
                browser.announce(&said);
                done();
            });
        }
    });
}

/// What a file held, brought in as a browser's own things are.
fn take_file(browser: &crate::browser::BrowserRef, found: crate::import_file::Found) -> String {
    let mut parts: Vec<String> = vec![];
    let mut added = Added::default();
    if !found.bookmarks.is_empty() {
        let (kept, already) = crate::bookmarks::with(|m| m.take(found.bookmarks.clone(), "a file"));
        added.bookmarks += kept as i64;
        parts.push(if already > 0 {
            format!("{} ({} already here)", counted(kept, "bookmark"), already)
        } else {
            counted(kept, "bookmark")
        });
    }
    if !found.places.is_empty() {
        crate::history::with(|h| {
            for p in &found.places {
                h.take(&p.url, &p.title, p.count, p.last);
            }
            h.settle();
        });
        added.places += found.places.len() as i64;
        parts.push(counted(found.places.len(), "place"));
    }
    // A passwords file is read as a CSV (Vault.take(csv:)). A test run's
    // vault is a plain file: real passwords never go there.
    if !found.passwords.is_empty() && !crate::store::testing() {
        let mut kept = 0;
        for text in &found.passwords {
            kept += crate::vault::take_csv(text).0;
        }
        added.passwords += kept as i64;
        if kept > 0 {
            crate::passwords_panel::relist();
        }
        parts.push(counted(kept, "password"));
        if found.from_safari {
            parts.push("that file holds your passwords in the clear".into());
        }
    }
    if parts.is_empty() {
        return "Nothing in that file to bring in".into();
    }
    crate::import_record::note("a file", added);
    let _ = browser;
    format!("From the file: {}.", parts.join(", "))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_ring_thickens_into_ink_as_it_is_chosen() {
        // Off: a faint hairline of 1.2; chosen: ink, 4.5 thick (SourceRow).
        let (w, c) = ring_look(0.0, false);
        assert!((w - 1.2).abs() < 1e-9);
        assert_eq!(c, crate::design::palette::FAINT.get(false));
        let (w, c) = ring_look(1.0, true);
        assert!((w - 4.5).abs() < 1e-9);
        assert_eq!(c, crate::design::palette::INK.get(true));
        let (w, _) = ring_look(0.5, false);
        assert!((w - 2.85).abs() < 1e-9);
    }

    #[test]
    fn after_a_bring_the_foot_leads_to_what_came() {
        // ImportPanel's foot once brought: the bar is offered only when
        // bookmarks landed and it is off.
        assert_eq!(
            foot_after(true, false),
            ["Show bookmarks", "Show the bookmarks bar", "Show passwords"]
        );
        assert_eq!(foot_after(true, true), ["Show bookmarks", "Show passwords"]);
        assert_eq!(
            foot_after(false, false),
            ["Show bookmarks", "Show passwords"]
        );
    }

    #[test]
    fn bringing_needs_a_kind_wanted_that_it_has() {
        let seen = Preview {
            bookmarks: 3,
            ..Preview::default()
        };
        let none = Wants {
            passwords: false,
            bookmarks: false,
            history: false,
            tabs: false,
            spaces: false,
        };
        assert!(!anything(none, &seen, false));
        assert!(anything(
            Wants {
                bookmarks: true,
                ..none
            },
            &seen,
            false
        ));
        // History wanted, none there: nothing to bring.
        assert!(!anything(
            Wants {
                history: true,
                ..none
            },
            &seen,
            false
        ));
        // Pins count only from a browser that keeps spaces.
        let pins = Preview {
            pins: 2,
            ..Preview::default()
        };
        assert!(!anything(
            Wants {
                spaces: true,
                ..none
            },
            &pins,
            false
        ));
        assert!(anything(
            Wants {
                spaces: true,
                ..none
            },
            &pins,
            true
        ));
    }

    #[test]
    fn a_count_reads_as_a_sentence_does() {
        assert_eq!(counted(1, "bookmark"), "1 bookmark");
        assert_eq!(counted(0, "password"), "0 passwords");
        assert_eq!(counted(3004, "place"), "3,004 places");
        assert_eq!(thousands(1_234_567), "1,234,567");
    }

    #[test]
    fn the_line_under_a_browser_says_what_it_has() {
        let zen = Which::Mozilla(crate::import::SOURCES[0].clone());
        assert_eq!(zen.name(), "Zen");
        let seen = Preview {
            bookmarks: 12,
            places: 300,
            passwords: 1,
            tabs: 7,
            found_tabs: 9,
            groups: 1,
            pins: 4,
        };
        assert_eq!(
            detail(&zen, &seen),
            "12 bookmarks · 300 places · 1 password · 9 open tabs · 4 pinned tabs"
        );
        assert_eq!(
            detail(&zen, &Preview::default()),
            "Nothing to bring in",
            "a browser with nothing in it says so"
        );
        // Only Zen's own pins are offered as pins.
        let chrome = Which::Chromium(crate::import_chromium::KNOWN[0]);
        assert!(!chrome.keeps_spaces());
        assert_eq!(
            detail(&chrome, &seen),
            "12 bookmarks · 300 places · 1 password · 9 open tabs"
        );
    }

    #[test]
    fn what_came_before_is_said_in_one_line() {
        let record = crate::import_record::ImportRecord {
            date: crate::session::now(),
            bookmarks: 312,
            places: 1204,
            passwords: 1,
            ..Default::default()
        };
        let line = brought_before(&record);
        assert!(
            line.starts_with("312 bookmarks, 1,204 places, 1 password, "),
            "{line}"
        );
        let nothing = crate::import_record::ImportRecord {
            date: crate::session::now(),
            ..Default::default()
        };
        assert!(brought_before(&nothing).starts_with("Nothing new, "));
    }
}
