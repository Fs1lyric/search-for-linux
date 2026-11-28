//! Port of Archive.swift: the tabs Search closed by itself, as Arc's archive keeps them.
//!
//! With Settings › Tabs › Close tabs left alone on, a tab nobody has looked
//! at for its time closes (Closing.swift). ⇧⌘T and Recently Closed hold a
//! dozen closes, and every close counts, ⌘W's too: a week's worth of tabs
//! closed overnight went past them, and History has each page among
//! everything else. Here they stay together, newest first, for thirty days
//! or the last five hundred: History › Archived Tabs… lists them, with a
//! search, and a click opens one again in the space on screen.
//!
//! Only what Search closed: a tab you closed yourself is one you meant to.
//! Never a private tab, which nothing keeps. Each profile has its own, as it
//! has its own history: a window lists only its profile's, and deleting a
//! profile, or clearing its history, empties it. With tabs never closing,
//! nothing is added and the menu doesn't offer it.

use crate::store::{self, Disk};
use serde::{Deserialize, Serialize};
use std::cell::RefCell;
use std::collections::HashMap;
use std::path::PathBuf;
use std::rc::Rc;

/// One tab Search closed, as the archive keeps it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Archived {
    pub id: String,
    pub url: String,
    pub title: String,
    /// When it was closed: seconds since 1970 here, ISO 8601 in the file as
    /// upstream's encoder writes it.
    #[serde(with = "iso8601")]
    pub closed: f64,
}

impl Archived {
    pub fn label(&self) -> String {
        if self.title.is_empty() {
            crate::address::without_www(&crate::address::editable(&self.url))
        } else {
            self.title.clone()
        }
    }
    pub fn site(&self) -> String {
        let host = url::Url::parse(&self.url)
            .ok()
            .and_then(|u| u.host_str().map(String::from));
        crate::address::without_www(&host.unwrap_or_else(|| crate::address::editable(&self.url)))
    }
}

/// Kept at most: far more than anybody scrolls back through, and a small file.
pub const CAP: usize = 500;
/// Kept for a month: past that, History has it.
pub const LASTS: f64 = 30.0 * 86_400.0;

pub struct Archive {
    /// Newest first.
    tabs: Vec<Archived>,
    pub file: PathBuf,
    /// Its profile deleted: nothing more is written.
    retired: bool,
    watchers: Vec<Box<dyn Fn()>>,
}

pub type ArchiveRef = Rc<RefCell<Archive>>;

/// Upstream's Profile.personalID.
pub const PERSONAL: &str = "00000000-0000-0000-0000-0000000000A1";

thread_local! {
    static MADE: RefCell<HashMap<String, ArchiveRef>> = RefCell::new(HashMap::new());
}

fn now() -> f64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs_f64())
        .unwrap_or(0.0)
}

impl Archive {
    pub fn new(file_name: &str) -> Archive {
        let file = store::file(file_name);
        let saved: Vec<Archived> = store::read_json(&file).unwrap_or_default();
        Archive {
            tabs: trimmed(saved, now()),
            file,
            retired: false,
            watchers: vec![],
        }
    }

    pub fn tabs(&self) -> &[Archived] {
        &self.tabs
    }

    /// archive.json for Personal, one of its own for each other profile, as
    /// history is (see Profiles.history).
    pub fn file_name(profile: &str) -> String {
        if profile == PERSONAL {
            "archive.json".into()
        } else {
            format!("archive-{}.json", profile.to_uppercase())
        }
    }

    pub fn of(profile: &str) -> ArchiveRef {
        MADE.with(|m| {
            m.borrow_mut()
                .entry(profile.to_string())
                .or_insert_with(|| {
                    Rc::new(RefCell::new(Archive::new(&Archive::file_name(profile))))
                })
                .clone()
        })
    }

    /// A profile deleted: its archive emptied and its file gone, opened this
    /// run or not.
    #[allow(dead_code)]
    pub fn forget(profile: &str) {
        if let Some(a) = MADE.with(|m| m.borrow_mut().remove(profile)) {
            a.borrow_mut().retired = true;
        }
        Disk::remove(store::file(&Archive::file_name(profile)));
    }

    // MARK: - changing it

    /// A tab Search just closed. A page already here moves to the top.
    pub fn add(&mut self, url: &str, title: &str, closed: Option<f64>) {
        if self.retired {
            return;
        }
        let Some(url) = crate::history::kept(url) else {
            return;
        };
        let mut list: Vec<Archived> = self.tabs.iter().filter(|t| t.url != url).cloned().collect();
        list.insert(
            0,
            Archived {
                id: crate::ids::uuid(),
                url,
                title: title.into(),
                closed: closed.unwrap_or_else(now),
            },
        );
        self.tabs = trimmed(list, now());
        self.save();
    }

    pub fn remove(&mut self, id: &str) {
        if !self.tabs.iter().any(|t| t.id == id) {
            return;
        }
        self.tabs.retain(|t| t.id != id);
        self.save();
    }

    pub fn clear(&mut self) {
        if self.tabs.is_empty() {
            return;
        }
        self.tabs.clear();
        self.save();
    }

    /// What the list shows: past the month, nothing, even before anything is
    /// next added; and, with words typed, what has all of them in its title
    /// or address.
    pub fn listed(&self, hunt: &str, at: Option<f64>) -> Vec<Archived> {
        let words: Vec<String> = hunt
            .to_lowercase()
            .split_whitespace()
            .map(String::from)
            .collect();
        trimmed(self.tabs.clone(), at.unwrap_or_else(now))
            .into_iter()
            .filter(|t| {
                let text = format!("{} {}", t.title, t.url).to_lowercase();
                words.iter().all(|w| text.contains(w.as_str()))
            })
            .collect()
    }

    /// Told when the list changes (the panel redraws).
    pub fn watch(&mut self, f: impl Fn() + 'static) {
        self.watchers.push(Box::new(f));
    }

    fn save(&self) {
        for w in &self.watchers {
            w();
        }
        if self.retired {
            return;
        }
        let snapshot = self.tabs.clone();
        Disk::write(self.file.clone(), false, move || {
            serde_json::to_vec(&snapshot).ok()
        });
    }
}

/// Newest first, a month at most, and no more than the cap.
pub fn trimmed(mut list: Vec<Archived>, now: f64) -> Vec<Archived> {
    let since = now - LASTS;
    list.retain(|t| t.closed >= since);
    list.sort_by(|a, b| {
        b.closed
            .partial_cmp(&a.closed)
            .unwrap_or(std::cmp::Ordering::Equal)
    });
    list.truncate(CAP);
    list
}

/// Dates as JSONEncoder's .iso8601 writes them: "2026-11-26T09:30:00Z".
mod iso8601 {
    use serde::{Deserialize, Deserializer, Serializer};

    pub fn serialize<S: Serializer>(t: &f64, s: S) -> Result<S::Ok, S::Error> {
        let d = gtk::glib::DateTime::from_unix_utc(t.floor() as i64)
            .map_err(serde::ser::Error::custom)?;
        let text = d
            .format("%Y-%m-%dT%H:%M:%SZ")
            .map_err(serde::ser::Error::custom)?;
        s.serialize_str(&text)
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(d: D) -> Result<f64, D::Error> {
        let text = String::deserialize(d)?;
        let utc = gtk::glib::TimeZone::utc();
        let at = gtk::glib::DateTime::from_iso8601(&text, Some(&utc))
            .map_err(serde::de::Error::custom)?;
        Ok(at.to_unix() as f64)
    }
}

/// Closing one by itself (Closing.swift): into the archive first. Its address
/// as the tab knows it, asleep or not; Search's own pages are one click away
/// already.
pub fn archive(profile: &str, tab: &crate::tab::Tab) {
    if tab.shy {
        return;
    }
    let Some(url) = tab.address() else { return };
    if url.starts_with(&format!("{}:", crate::internal_pages::SCHEME)) {
        return;
    }
    let scheme = url::Url::parse(&url)
        .map(|u| u.scheme().to_lowercase())
        .unwrap_or_default();
    if !["http", "https", "file"].contains(&scheme.as_str()) {
        return;
    }
    Archive::of(profile)
        .borrow_mut()
        .add(&url, &tab.title(), None);
}

/// Reopened from the list: a tab of its own in the space on screen, in
/// front, and out of the archive.
pub fn reopen(browser: &crate::browser::BrowserRef, archived: &Archived) {
    Archive::of(&browser.profile)
        .borrow_mut()
        .remove(&archived.id);
    browser.open(Some(&archived.url), false);
}

/// When's day name: Today, Yesterday, or "26 November".
fn day_name(day: &gtk::glib::DateTime, today: &gtk::glib::DateTime) -> String {
    let same = |a: &gtk::glib::DateTime, b: &gtk::glib::DateTime| a.ymd() == b.ymd();
    if same(day, today) {
        return "Today".into();
    }
    if today.add_days(-1).is_ok_and(|y| same(day, &y)) {
        return "Yesterday".into();
    }
    day.format("%-d %B")
        .map(|s| s.to_string())
        .unwrap_or_default()
}

fn local(t: f64) -> Option<gtk::glib::DateTime> {
    gtk::glib::DateTime::from_unix_local(t.floor() as i64).ok()
}

/// History › Archived Tabs…: History's look, its days and its rows, for the
/// tabs Search closed by itself.
pub fn panel(browser: &crate::browser::BrowserRef) -> gtk::Widget {
    use crate::plate;
    use gtk::prelude::*;
    let plate = Rc::new(plate::Plate::new("Archived Tabs", 600, true, || {}));
    let column = gtk::Box::new(gtk::Orientation::Vertical, 14);
    let hunt = plate::hunt("Search the tabs Search closed");
    column.append(&hunt);
    let list = gtk::Box::new(gtk::Orientation::Vertical, 0);
    column.append(&list);
    plate.content.append(&column);
    let count = plate::foot_text("", false);
    plate.foot.append(&count);
    plate
        .foot
        .append(&plate::foot_text("· kept for 30 days", true));
    let spacer = gtk::Box::new(gtk::Orientation::Horizontal, 0);
    spacer.set_hexpand(true);
    plate.foot.append(&spacer);
    let profile = browser.profile.clone();
    let clear = plate::pill("Clear", false, move || {
        Archive::of(&profile).borrow_mut().clear()
    });
    plate.foot.append(&clear);
    plate.show_foot();

    let draw: Rc<dyn Fn()> = {
        let (list, hunt, count, clear, browser) = (
            list.clone(),
            hunt.clone(),
            count.clone(),
            clear.clone(),
            browser.clone(),
        );
        let profile_drawn = browser.profile.clone();
        Rc::new(move || {
            while let Some(c) = list.first_child() {
                list.remove(&c);
            }
            let archive = Archive::of(&profile_drawn);
            let (listed, any) = {
                let a = archive.borrow();
                (a.listed(&hunt.text(), None), !a.tabs().is_empty())
            };
            count.set_text(&if listed.len() == 1 {
                "1 tab".to_string()
            } else {
                format!("{} tabs", listed.len())
            });
            clear.set_visible(any);
            if listed.is_empty() {
                let empty = if !hunt.text().is_empty() {
                    "Nothing matches."
                } else if crate::prefs::with(|p| p.tab_life()).interval().is_none() {
                    "Tabs never close by themselves (Settings › Tabs)."
                } else {
                    "Nothing yet. Tabs Search closes for you land here."
                };
                let card = plate::card();
                card.append(&plate::nothing(empty));
                list.append(&card);
                return;
            }
            // Each day's name, then its tabs, newest first.
            let today = gtk::glib::DateTime::now_local().ok();
            let mut at = 0;
            while at < listed.len() {
                let day = local(listed[at].closed).map(|d| d.ymd());
                let mut end = at;
                while end < listed.len() && local(listed[end].closed).map(|d| d.ymd()) == day {
                    end += 1;
                }
                let name = match (local(listed[at].closed), &today) {
                    (Some(d), Some(t)) => day_name(&d, t),
                    _ => String::new(),
                };
                let caption = plate::caption(&name);
                caption.set_margin_top(if at == 0 { 0 } else { 14 });
                caption.set_margin_bottom(6);
                list.append(&caption);
                let card = plate::card();
                for (n, tab) in listed[at..end].iter().enumerate() {
                    if n > 0 {
                        card.append(&plate::rule(None));
                    }
                    card.append(&row(&browser, tab));
                }
                list.append(&card);
                at = end;
            }
        })
    };
    draw();
    hunt.connect_search_changed({
        let draw = draw.clone();
        move |_| draw()
    });
    let weak = Rc::downgrade(&draw);
    Archive::of(&browser.profile).borrow_mut().watch(move || {
        if let Some(d) = weak.upgrade() {
            gtk::glib::idle_add_local_once(move || d());
        }
    });
    // The panel keeps its drawing alive as long as it is up.
    unsafe { plate.root.set_data("draw", draw) };
    hunt.grab_focus();
    plate.root.clone().upcast()
}

/// A title, its site, and when it closed: History's row.
fn row(browser: &crate::browser::BrowserRef, tab: &Archived) -> gtk::Widget {
    use gtk::prelude::*;
    let row = gtk::Box::new(gtk::Orientation::Horizontal, 12);
    row.add_css_class("plate-row");
    let letter = gtk::Label::new(Some(
        &tab.site()
            .chars()
            .next()
            .map(|c| c.to_uppercase().to_string())
            .unwrap_or_else(|| "•".into()),
    ));
    letter.add_css_class("mark-letter");
    letter.set_size_request(16, 16);
    letter.set_valign(gtk::Align::Center);
    row.append(&letter);
    let words = gtk::Box::new(gtk::Orientation::Vertical, 2);
    words.set_hexpand(true);
    let title = gtk::Label::new(Some(&tab.label()));
    title.set_xalign(0.0);
    title.set_ellipsize(gtk::pango::EllipsizeMode::End);
    title.add_css_class("plate-ink");
    let site = gtk::Label::new(Some(&tab.site()));
    site.set_xalign(0.0);
    site.set_ellipsize(gtk::pango::EllipsizeMode::Middle);
    site.add_css_class("plate-detail");
    words.append(&title);
    words.append(&site);
    row.append(&words);
    let clock = gtk::Label::new(
        local(tab.closed)
            .and_then(|d| d.format("%H:%M").ok())
            .as_deref(),
    );
    clock.add_css_class("plate-detail");
    clock.add_css_class("numeric");
    let id = tab.id.clone();
    let profile = browser.profile.clone();
    let remove = crate::plate::quick("Remove", move || {
        Archive::of(&profile).borrow_mut().remove(&id)
    });
    remove.set_visible(false);
    row.append(&clock);
    row.append(&remove);
    row.set_tooltip_text(Some("Open again in this space"));
    let hover = gtk::EventControllerMotion::new();
    hover.connect_enter({
        let (c, r) = (clock.clone(), remove.clone());
        move |_, _, _| {
            c.set_visible(false);
            r.set_visible(true);
        }
    });
    hover.connect_leave({
        let (c, r) = (clock.clone(), remove.clone());
        move |_| {
            c.set_visible(true);
            r.set_visible(false);
        }
    });
    row.add_controller(hover);
    let click = gtk::GestureClick::new();
    let (b, t) = (browser.clone(), tab.clone());
    click.connect_released(move |g, _, _, _| {
        g.set_state(gtk::EventSequenceState::Claimed);
        reopen(&b, &t);
    });
    row.add_controller(click);
    row.upcast()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fresh() -> Archive {
        let name = format!("archive-test-{}.json", crate::ids::uuid());
        Archive::new(&name)
    }
    /// Its file removed once every write of it has landed.
    fn gone(a: &Archive) {
        Disk::drain();
        let _ = std::fs::remove_file(&a.file);
    }
    fn site(i: usize) -> String {
        format!("https://site{i}.example/page")
    }
    fn titles(a: &Archive) -> Vec<String> {
        a.tabs().iter().map(|t| t.title.clone()).collect()
    }

    #[test]
    fn adds_newest_first_and_moves_a_repeat_to_the_top() {
        let mut a = fresh();
        let n = now();
        a.add(&site(1), "One", Some(n - 60.0));
        a.add(&site(2), "Two", Some(n - 30.0));
        assert_eq!(titles(&a), ["Two", "One"]);
        a.add(&site(1), "One again", Some(n));
        assert_eq!(titles(&a), ["One again", "Two"], "one line per page");
        gone(&a);
    }

    #[test]
    fn keeps_no_more_than_the_cap_and_the_newest() {
        let mut a = fresh();
        let start = now() - 3_600.0;
        for i in 0..(CAP + 40) {
            a.add(&site(i), &format!("Tab {i}"), Some(start + i as f64));
        }
        assert_eq!(a.tabs().len(), CAP);
        assert_eq!(a.tabs()[0].url, site(CAP + 39));
        assert!(
            !a.tabs().iter().any(|t| t.url == site(39)),
            "the oldest went"
        );
        assert!(a.tabs().iter().any(|t| t.url == site(40)));
        gone(&a);
    }

    #[test]
    fn a_month_old_tab_goes() {
        let mut a = fresh();
        let n = now();
        a.add(&site(1), "Old", Some(n - LASTS - 60.0));
        a.add(&site(2), "Recent", Some(n - 86_400.0));
        assert_eq!(titles(&a), ["Recent"], "past its month, it is not kept");
        assert_eq!(a.listed("", Some(n + LASTS)).len(), 0);
        gone(&a);
    }

    #[test]
    fn search_matches_title_and_address() {
        let mut a = fresh();
        a.add("https://docs.example/swift", "Swift Guide", None);
        a.add("https://news.example/today", "Headlines", None);
        let t = |h: &str| {
            a.listed(h, None)
                .into_iter()
                .map(|x| x.title)
                .collect::<Vec<_>>()
        };
        assert_eq!(t("swift"), ["Swift Guide"]);
        assert_eq!(t("NEWS today"), ["Headlines"]);
        assert!(t("nothing").is_empty());
        assert_eq!(t("").len(), 2);
        gone(&a);
    }

    #[test]
    fn remove_and_clear() {
        let mut a = fresh();
        a.add(&site(1), "One", None);
        a.add(&site(2), "Two", None);
        let id = a.tabs()[0].id.clone();
        a.remove(&id);
        assert_eq!(titles(&a), ["One"]);
        a.clear();
        assert!(a.tabs().is_empty());
        gone(&a);
    }

    #[test]
    fn no_name_or_password_is_kept() {
        let mut a = fresh();
        a.add("https://me:secret@site.example/x", "Signed", None);
        assert_eq!(a.tabs()[0].url, "https://site.example/x");
        gone(&a);
    }

    #[test]
    fn survives_a_relaunch() {
        let mut a = fresh();
        let closed = (now() - 600.0).round();
        a.add(&site(1), "One", Some(closed - 1.0));
        a.add(&site(2), "Two", Some(closed));
        Disk::drain();
        let name = a.file.file_name().unwrap().to_string_lossy().into_owned();
        let again = Archive::new(&name);
        assert_eq!(again.tabs(), a.tabs());
        assert_eq!(again.tabs()[0].closed, closed);
        let raw = std::fs::read_to_string(&a.file).unwrap();
        assert!(
            raw.contains("Z\""),
            "dates as ISO 8601, as upstream writes them: {raw}"
        );
        let mut again = again;
        again.clear();
        Disk::drain();
        assert!(Archive::new(&name).tabs().is_empty());
        gone(&a);
    }

    #[test]
    fn each_profile_keeps_its_own() {
        let mine = crate::ids::uuid();
        let theirs = crate::ids::uuid();
        assert_eq!(Archive::file_name(PERSONAL), "archive.json");
        assert_ne!(Archive::file_name(&mine), Archive::file_name(&theirs));
        assert!(
            Rc::ptr_eq(&Archive::of(&mine), &Archive::of(&mine)),
            "one per profile"
        );
        Archive::of(&mine).borrow_mut().add(&site(1), "Mine", None);
        Archive::of(&theirs)
            .borrow_mut()
            .add(&site(2), "Theirs", None);
        assert_eq!(titles(&Archive::of(&mine).borrow()), ["Mine"]);
        assert_eq!(titles(&Archive::of(&theirs).borrow()), ["Theirs"]);
        Archive::of(&theirs).borrow_mut().clear();
        assert_eq!(titles(&Archive::of(&mine).borrow()), ["Mine"]);
        Disk::drain();
        assert!(store::file(&Archive::file_name(&mine)).exists());
        Archive::forget(&mine);
        Disk::drain();
        assert!(!store::file(&Archive::file_name(&mine)).exists());
        assert!(Archive::of(&mine).borrow().tabs().is_empty());
        Archive::forget(&mine);
        Archive::forget(&theirs);
        Disk::drain();
    }
}
