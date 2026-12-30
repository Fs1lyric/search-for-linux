//! Port of Settings.swift and SettingsIndex.swift: Settings as a page.
//!
//! Every row comes from upstream's own list (assets/settings.json, pulled
//! out of SettingsIndex.swift by upstream-map/settings_index.py): the same
//! sections, groups, titles and lines. A row that upstream draws as a plain
//! switch is a switch here, reading and writing the same key; the page tells
//! Search through the `searchSettings` message.

use crate::prefs;
use serde::Deserialize;

#[derive(Deserialize)]
struct Index {
    pages: Vec<String>,
    groups: Vec<Group>,
    items: Vec<Item>,
}

#[derive(Deserialize)]
struct Group {
    id: String,
    page: String,
    title: String,
}

#[derive(Deserialize)]
struct Item {
    id: String,
    group: String,
    title: Option<String>,
    detail: String,
    #[serde(default)]
    more: Option<String>,
    #[serde(default)]
    words: Vec<String>,
    #[serde(default)]
    keys: Vec<String>,
    #[serde(rename = "findOnly")]
    find_only: bool,
    note: bool,
    switch: Option<String>,
}

thread_local! {
    static ACTIONS: std::cell::RefCell<Option<Box<dyn Fn(&str)>>> = const { std::cell::RefCell::new(None) };
}

/// Where Settings' buttons go (the window's commands).
pub fn on_action(f: impl Fn(&str) + 'static) {
    ACTIONS.with(|a| *a.borrow_mut() = Some(Box::new(f)));
}

/// Rows that are a button: their row id and the window command they run.
fn button(id: &str) -> Option<(&'static str, &'static str)> {
    Some(match id {
        "general.import" => ("Bring Over…", "import"),
        "general.exportSpaces" => ("Export Spaces…", "export-spaces"),
        "clear.history" | "privacy.clearHistory" => ("Clear History", "clear-history"),
        // Every site's camera, microphone, location and notification answer
        // taken back (Settings.swift's "privacy.forget").
        "privacy.forget" => ("Forget choices", "forget-choices"),
        _ => return None,
    })
}

/// AI.swift's switch: the AI add-on isn't shipped, so its page and
/// commands stay out of sight.
pub const AI_SHIPPED: bool = false;

/// SettingsPanel.Page: Settings' pages, in the rail's order.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Page {
    General,
    Appearance,
    Themes,
    Tabs,
    Browsing,
    Spaces,
    Passwords,
    Privacy,
    Ai,
    Extensions,
    Keyboard,
    About,
}

impl Page {
    pub const ALL: [Page; 12] = [
        Page::General,
        Page::Appearance,
        Page::Themes,
        Page::Tabs,
        Page::Browsing,
        Page::Spaces,
        Page::Passwords,
        Page::Privacy,
        Page::Ai,
        Page::Extensions,
        Page::Keyboard,
        Page::About,
    ];

    pub fn raw(self) -> &'static str {
        match self {
            Page::General => "general",
            Page::Appearance => "appearance",
            Page::Themes => "themes",
            Page::Tabs => "tabs",
            Page::Browsing => "browsing",
            Page::Spaces => "spaces",
            Page::Passwords => "passwords",
            Page::Privacy => "privacy",
            Page::Ai => "ai",
            Page::Extensions => "extensions",
            Page::Keyboard => "keyboard",
            Page::About => "about",
        }
    }

    /// The row's icon in the rail (SettingsPanel.Page.icon), as the icon
    /// name GTK knows it by.
    pub fn icon(self) -> &'static str {
        match self {
            // gearshape
            Page::General => "emblem-system-symbolic",
            // paintbrush
            Page::Appearance => "applications-graphics-symbolic",
            // photo.artframe
            Page::Themes => "image-x-generic-symbolic",
            // square.on.square
            Page::Tabs => "view-paged-symbolic",
            // globe
            Page::Browsing => "web-browser-symbolic",
            // square.stack
            Page::Spaces => "view-grid-symbolic",
            // key
            Page::Passwords => "dialog-password-symbolic",
            // hand.raised
            Page::Privacy => "security-high-symbolic",
            // sparkles
            Page::Ai => "starred-symbolic",
            // puzzlepiece.extension
            Page::Extensions => "application-x-addon-symbolic",
            // keyboard
            Page::Keyboard => "input-keyboard-symbolic",
            // info.circle
            Page::About => "help-about-symbolic",
        }
    }

    pub fn title(self) -> &'static str {
        match self {
            Page::General => "General",
            Page::Appearance => "Appearance",
            Page::Themes => "Themes",
            Page::Tabs => "Tabs",
            Page::Browsing => "Browsing",
            Page::Spaces => "Spaces & Pins",
            Page::Passwords => "Passwords",
            Page::Privacy => "Privacy",
            Page::Ai => "AI",
            Page::Extensions => "Extensions",
            Page::Keyboard => "Keyboard & Mouse",
            Page::About => "About",
        }
    }

    /// A section by its name in an address or in the settings file,
    /// the old names included: Downloads is in General now, Shortcuts
    /// is Keyboard & Mouse.
    pub fn named(name: &str) -> Option<Page> {
        match name.to_lowercase().as_str() {
            "downloads" => Some(Page::General),
            "shortcuts" | "mouse" => Some(Page::Keyboard),
            n => Page::ALL.into_iter().find(|p| p.raw() == n),
        }
    }
}

pub(crate) const INDEX: &str = include_str!("../assets/settings.json");

fn page_title(p: &str) -> &str {
    match p {
        "general" => "General",
        "appearance" => "Appearance",
        "themes" => "Themes",
        "tabs" => "Tabs",
        "browsing" => "Browsing",
        "spaces" => "Spaces",
        "passwords" => "Passwords",
        "privacy" => "Privacy",
        "ai" => "AI",
        "extensions" => "Extensions",
        "keyboard" => "Keyboard",
        "about" => "About",
        _ => p,
    }
}

pub fn escaped(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

/// A choice row: the setting's key and its options as (raw, title).
fn choice(id: &str) -> Option<(String, Vec<(String, String)>)> {
    use prefs::*;
    let pick = |all: Vec<(&str, &str)>| {
        all.into_iter()
            .map(|(a, b)| (a.to_string(), b.to_string()))
            .collect::<Vec<_>>()
    };
    Some(match id {
        "look" | "theme.look" => (
            "look".into(),
            pick(
                crate::design::Look::ALL
                    .iter()
                    .map(|l| (l.raw(), l.title()))
                    .collect(),
            ),
        ),
        "search.engine" => (
            "search.engine".into(),
            pick(
                crate::engine::Engine::ALL
                    .iter()
                    .filter(|e| **e != crate::engine::Engine::Custom)
                    .map(|e| (e.raw(), e.title()))
                    .collect(),
            ),
        ),
        "glyph" => (
            "glyph".into(),
            pick(Glyph::ALL.iter().map(|g| (g.raw(), g.title())).collect()),
        ),
        "tabs.newPlace" => (
            "tabs.newPlace".into(),
            pick(vec![
                ("next", "Next to the tab in front"),
                ("top", "At the top"),
                ("end", "At the end"),
            ]),
        ),
        "sidebar.position" => (
            "sidebar.position".into(),
            pick(
                SidebarPosition::ALL
                    .iter()
                    .map(|g| (g.raw(), g.title()))
                    .collect(),
            ),
        ),
        "mail.webmail" => (
            "mail.webmail".into(),
            pick(Webmail::ALL.iter().map(|g| (g.raw(), g.title())).collect()),
        ),
        _ => return None,
    })
}

/// A row upstream draws as its Segmented: the words, which one stands now,
/// whether it has the width to itself (`wide: true`, drawn under the row's
/// words), and the line upstream puts under it (Sleep's pace).
pub struct SegmentedRow {
    pub options: Vec<(String, String)>,
    pub now: usize,
    pub wide: bool,
    pub note: Option<String>,
}

/// Settings.swift's Segmented rows that have two sides on Linux: Tabs show,
/// Address width, Sleep tabs (SleepChoice over `tabs.sleep` and
/// `tabs.sleep.pace`) and Float the video on its own (FloatOwn over
/// `float.leave` and `float.away`).
pub fn segmented_of(id: &str) -> Option<SegmentedRow> {
    use prefs::*;
    let pick = |all: &[(&str, &str)], now: &str, wide: bool, note: Option<String>| {
        let options: Vec<(String, String)> = all
            .iter()
            .map(|(a, b)| (a.to_string(), b.to_string()))
            .collect();
        let now = options.iter().position(|(r, _)| r == now).unwrap_or(0);
        Some(SegmentedRow {
            options,
            now,
            wide,
            note,
        })
    };
    match id {
        "glyph" => {
            let all: Vec<(&str, &str)> = Glyph::ALL.iter().map(|g| (g.raw(), g.title())).collect();
            pick(&all, prefs::with(|p| p.glyph()).raw(), false, None)
        }
        "address.width" => {
            let all: Vec<(&str, &str)> = AddressWidth::ALL
                .iter()
                .map(|g| (g.raw(), g.title()))
                .collect();
            pick(&all, prefs::with(|p| p.address_width()).raw(), false, None)
        }
        "tabs.sleep" if !crate::sleep::TAB_SUSPENSION_AVAILABLE => pick(
            &[("off", "Off")],
            "off",
            true,
            Some("Tab suspension is temporarily disabled to protect unsaved page data.".into()),
        ),
        "tabs.sleep" => {
            let (on, pace) = prefs::with(|p| (p.sleeps_tabs(), p.sleep_pace()));
            let mut all = vec![("never", "Never")];
            all.extend(SleepPace::ALL.iter().map(|g| (g.raw(), g.title())));
            let note = if on {
                format!(
                    "{}, a tab rests and wakes when you go back to it.",
                    pace.detail().replace('.', "")
                )
            } else {
                "Every tab keeps its page, however long you leave it.".to_string()
            };
            pick(
                &all,
                if on { pace.raw() } else { "never" },
                true,
                Some(note),
            )
        }
        "float.own" => {
            let now = match float_own() {
                FloatOwn::Never => "never",
                FloatOwn::Tabs => "tabs",
                FloatOwn::TabsOrApps => "tabsOrApps",
            };
            pick(
                &[
                    ("never", "Never"),
                    ("tabs", "Switching tabs"),
                    ("tabsOrApps", "Tabs or apps"),
                ],
                now,
                true,
                None,
            )
        }
        _ => None,
    }
}

/// A word picked in one of `segmented_of`'s rows: every key it stands for.
/// A word the row does not offer changes nothing.
pub fn set_segmented(id: &str, raw: &str) {
    use prefs::*;
    if !segmented_of(id).is_some_and(|s| s.options.iter().any(|(r, _)| r == raw)) {
        return;
    }
    match id {
        "glyph" => {
            if let Some(g) = Glyph::from_raw(raw) {
                prefs::with(|p| p.set_glyph(g));
            }
        }
        "address.width" => {
            if let Some(w) = AddressWidth::from_raw(raw) {
                prefs::with(|p| p.set_address_width(w));
            }
        }
        "tabs.sleep" => prefs::with(|p| match SleepPace::from_raw(raw) {
            Some(pace) => {
                p.set_sleeps_tabs(true);
                p.set_sleep_pace(pace);
            }
            None => p.set_sleeps_tabs(false),
        }),
        "float.own" => set_float_own(match raw {
            "tabs" => FloatOwn::Tabs,
            "tabsOrApps" => FloatOwn::TabsOrApps,
            _ => FloatOwn::Never,
        }),
        _ => {}
    }
}

/// Segmented rows whose other side is the Mac's alone (DROPPED.md), with
/// what the row says in place of the choice.
pub fn one_sided(id: &str) -> Option<&'static str> {
    match id {
        // LiquidTab: GTK has no glass material to bend what is under it.
        "window.glass.style" => Some("Frosted: Liquid Glass is the Mac's"),
        // NativePiP: WebKitGTK has no picture-in-picture window of its own.
        "float.style" => Some("Search's own window"),
        // FrameRate: pages follow the screen's own rate under WebKitGTK.
        "pages.120" => Some("At the screen's own rate"),
        _ => None,
    }
}

/// A row's line where Linux reads differently from upstream's own, or where
/// upstream draws a note beside the switch (ScreenshotsSwitch).
fn detail(it: &Item) -> String {
    if it.id == crate::screenshots::KEY {
        return crate::screenshots::detail();
    }
    if it.id == "sites.styles" {
        // SiteStylesControl's menu of the sites that have one. Taking a
        // style off for good is clearing it in the panel until Settings is
        // drawn as upstream's own widgets.
        if let Some(sites) = crate::site_styles::sites_line() {
            return format!("{} — {sites}", it.detail);
        }
    }
    if it.id == "inspector.chrome" || it.id == "inspector.dark" {
        // The inspector's own page is a WebKitWebViewBase: nothing can be
        // run in it and it takes no stylesheet from outside (inspector.rs).
        return format!(
            "{} — not on Linux: WebKitGTK keeps the inspector's own page closed to us",
            it.detail
        );
    }
    it.detail.clone()
}

/// One row as the native panel draws it: the same row the page drew.
#[derive(Clone, Debug)]
pub struct Row {
    pub id: String,
    pub title: String,
    pub detail: String,
    pub switch: bool,
    /// What the ⓘ beside its title opens (SettingRow's `more`).
    pub more: Option<String>,
}

fn row(it: &Item) -> Row {
    Row {
        id: it.id.clone(),
        title: it.title.clone().unwrap_or_else(|| it.id.clone()),
        detail: detail(it),
        // Settings.swift:644–668,686–690,741–745 use custom Bindings,
        // so SettingsIndex has no simple switch key path for these rows.
        switch: it.switch.is_some()
            || matches!(
                it.id.as_str(),
                "tabs.compact"
                    | "sidebar.roomy"
                    | "sidebar.narrowIcons"
                    | "sidebar.doorsUp"
                    | "bookmarks.side"
                    | "tabs.address"
            ),
        more: it.more.clone(),
    }
}

/// A row the find field found, and where it lives.
#[derive(Clone, Debug)]
pub struct Hit {
    pub id: String,
    pub page: String,
    pub group: String,
    pub group_title: String,
    /// Found only (no row of its own on its page): its head opens the page
    /// without lighting anything.
    pub find_only: bool,
    /// Always there, nothing to set: listed apart, after the settings.
    pub note: bool,
    pub row: Row,
}

/// SettingsIndex.find: the rows whose title, line, ⓘ text, group, page,
/// words and keys hold every word typed, in the rail's order and then the
/// groups'.
pub fn find(typed: &str) -> Vec<Hit> {
    let words: Vec<String> = typed
        .to_lowercase()
        .split_whitespace()
        .map(String::from)
        .collect();
    if words.is_empty() {
        return Vec::new();
    }
    let index = index();
    let pages: Vec<String> = pages_with_rows().into_iter().map(|(p, _)| p).collect();
    let mut hits: Vec<(usize, usize, Hit)> = Vec::new();
    for it in &index.items {
        let Some((gi, g)) = index
            .groups
            .iter()
            .enumerate()
            .find(|(_, g)| g.id == it.group)
        else {
            continue;
        };
        let Some(pi) = pages.iter().position(|p| *p == g.page) else {
            continue;
        };
        let mut hay = vec![
            it.title.clone().unwrap_or_default(),
            it.detail.clone(),
            it.more.clone().unwrap_or_default(),
            g.title.clone(),
            page_title(&g.page).to_string(),
        ];
        hay.extend(it.words.iter().cloned());
        hay.extend(it.keys.iter().cloned());
        let hay = hay.join(" ").to_lowercase();
        if !words.iter().all(|w| hay.contains(w.as_str())) {
            continue;
        }
        hits.push((
            pi,
            gi,
            Hit {
                id: it.id.clone(),
                page: g.page.clone(),
                group: g.id.clone(),
                group_title: g.title.clone(),
                find_only: it.find_only,
                note: it.note,
                row: row(it),
            },
        ));
    }
    hits.sort_by_key(|(p, g, _)| (*p, *g));
    hits.into_iter().map(|(_, _, h)| h).collect()
}

/// How many of `hits` each page holds (the rail's counts while finding).
pub fn counts(hits: &[Hit]) -> std::collections::HashMap<String, usize> {
    let mut out = std::collections::HashMap::new();
    for h in hits {
        *out.entry(h.page.clone()).or_insert(0) += 1;
    }
    out
}

fn index() -> Index {
    serde_json::from_str(INDEX).expect("settings index")
}

/// The pages that have any rows, in upstream's order, with their titles.
pub fn pages_with_rows() -> Vec<(String, String)> {
    let index = index();
    index
        .pages
        .iter()
        .filter(|p| index.groups.iter().any(|g| &g.page == *p))
        .map(|p| (p.clone(), page_title(p).to_string()))
        .collect()
}

pub fn page_title_of(page: &str) -> String {
    page_title(page).to_string()
}

/// A page's groups, each with the rows under it (the find-only rows and
/// the notes stay out, as the page left them out).
pub fn rows_of(page: &str) -> Vec<(String, Vec<Row>)> {
    let index = index();
    let mut out = vec![];
    for g in index.groups.iter().filter(|g| g.page == page) {
        let rows: Vec<Row> = index
            .items
            .iter()
            .filter(|i| i.group == g.id && !i.find_only && !i.note)
            .map(row)
            .collect();
        if !rows.is_empty() {
            out.push((g.title.clone(), rows));
        }
    }
    out
}

/// The menu a row has, if it has one.
pub fn choice_of(id: &str) -> Option<(String, Vec<(String, String)>)> {
    choice(id)
}

/// The button a row is, if it is one.
pub fn button_of(id: &str) -> Option<(&'static str, &'static str)> {
    button(id)
}

/// A button pressed: the window's command behind it.
pub fn run_action(action: &str) {
    ACTIONS.with(|f| {
        if let Some(f) = f.borrow().as_ref() {
            f(action)
        }
    });
}

pub fn page() -> String {
    let index: Index = serde_json::from_str(INDEX).expect("settings index");
    let mut nav = String::new();
    let mut body = String::new();
    for p in &index.pages {
        let groups: Vec<&Group> = index.groups.iter().filter(|g| &g.page == p).collect();
        if groups.is_empty() {
            continue;
        }
        nav += &format!(r##"<a href="#{p}">{}</a>"##, page_title(p));
        body += &format!(r#"<section id="{p}"><h2>{}</h2>"#, page_title(p));
        for g in groups {
            let rows: Vec<&Item> = index
                .items
                .iter()
                .filter(|i| i.group == g.id && !i.find_only && !i.note)
                .collect();
            if rows.is_empty() {
                continue;
            }
            body += &format!(r#"<h3>{}</h3><div class=card>"#, escaped(&g.title));
            for it in rows {
                let title = it.title.clone().unwrap_or_else(|| it.id.clone());
                let control = if it.switch.is_some() {
                    match prefs::with(|p| p.bool_by_key(&it.id)) {
                        Some(on) => format!(
                            r#"<label class=switch><input type=checkbox data-key="{k}" {c}><span></span></label>"#,
                            k = escaped(&it.id),
                            c = if on { "checked" } else { "" }
                        ),
                        None => r#"<span class=later>Not on Linux yet</span>"#.into(),
                    }
                } else if let Some((key, options)) = choice(&it.id) {
                    let now = crate::store::settings().string(&key).unwrap_or_default();
                    let opts: String = options
                        .iter()
                        .map(|(raw, t)| {
                            format!(
                                r#"<option value="{r}" {s}>{t}</option>"#,
                                r = escaped(raw),
                                t = escaped(t),
                                s = if *raw == now { "selected" } else { "" }
                            )
                        })
                        .collect();
                    format!(
                        r#"<select data-key="{k}">{opts}</select>"#,
                        k = escaped(&key)
                    )
                } else if it.id == crate::shortcuts_page::LAUNCHER_KEY {
                    // The launcher's own key, recorded as a shortcut is
                    // (shortcuts_page.rs, hot_key.rs).
                    format!(
                        r#"<button class=keybox data-shortcut="{id}">{k}</button><button class=sidekey data-clear="{id}">Clear</button>"#,
                        id = escaped(&it.id),
                        k = escaped(&crate::shortcuts_page::key_label(&it.id))
                    )
                } else if let Some((label, action)) = button(&it.id) {
                    format!(r#"<button data-action="{action}">{label}</button>"#)
                } else {
                    String::new()
                };
                body += &format!(
                    r#"<div class=row><div class=words><div class=title>{t}</div><div class=detail>{d}</div></div>{control}</div>"#,
                    t = escaped(&title),
                    d = escaped(&detail(it))
                );
            }
            // Settings › Privacy: the sites allowed to open pop-ups, each
            // with a way to take it back (PopupSiteList). Nothing shows
            // while there are none.
            if g.id == "permissions" {
                // The sites allowed to send notifications, each with a way
                // to take it back (SiteNotifications.allowed).
                for site in crate::site_notifications::allowed() {
                    body += &format!(
                        r#"<div class=row><div class=words><div class=title>{t}</div><div class=detail>Can send notifications</div></div><button data-action="forget-notifications {t}">Remove</button></div>"#,
                        t = escaped(&site)
                    );
                }
                for site in crate::prefs::with(|p| p.popup_sites()) {
                    body += &format!(
                        r#"<div class=row><div class=words><div class=title>{t}</div><div class=detail>Can open pop-ups without a click</div></div><button data-action="forget-popups {t}">Remove</button></div>"#,
                        t = escaped(&site)
                    );
                }
            }
            body += "</div>";
        }
        // Settings › Keyboard › Shortcuts: every menu command with its key
        // (ShortcutsPage.swift).
        if p == "keyboard" {
            body += &crate::shortcuts_page::html();
        }
        // Settings › Privacy › Proxy (Proxy.swift): not one of upstream's
        // index rows, so it is drawn here as the shortcuts are.
        if p == "privacy" {
            body += &crate::proxy::html();
        }
        body += "</section>";
    }
    let dark = crate::style::dark();
    let (ground, ink, muted, hair, frame, wash) = if dark {
        (
            "#1c1c1c", "#ededed", "#949494", "#333", "#131313", "#2d2d2d",
        )
    } else {
        (
            "#fff", "#171717", "#8c8c8c", "#e8e8e8", "#f4f4f4", "#efefef",
        )
    };
    let shortcuts_script = crate::shortcuts_page::SCRIPT;
    let proxy_script = crate::proxy::SCRIPT;
    format!(
        r#"<!doctype html><html><head><meta charset=utf-8><title>Settings</title><style>
*{{box-sizing:border-box}}
body{{margin:0;background:{ground};color:{ink};font:13px/1.45 system-ui,sans-serif;display:flex}}
nav{{position:sticky;top:0;height:100vh;width:190px;padding:48px 12px;display:flex;flex-direction:column;gap:2px;background:{frame}}}
nav a{{color:{muted};text-decoration:none;padding:6px 10px;border-radius:8px}}
nav a:hover{{background:{wash};color:{ink}}}
main{{flex:1;max-width:700px;padding:40px 36px 120px}}
h1{{font-size:15px;font-weight:500;margin:0 0 6px}}
#find{{width:100%;margin:8px 0 18px;padding:8px 12px;border-radius:9px;border:1px solid {hair};background:{ground};color:{ink};font:inherit}}
h2{{font-size:15px;font-weight:500;margin:34px 0 4px}}
h3{{font-size:12px;font-weight:500;color:{muted};margin:18px 0 6px}}
.card{{border:1px solid {hair};border-radius:12px;overflow:hidden}}
.row{{display:flex;align-items:center;gap:16px;padding:10px 14px;border-top:1px solid {hair}}}
.row:first-child{{border-top:0}}
.words{{flex:1}}
.title{{font-weight:500}}
.detail{{color:{muted};font-size:12px}}
.later{{color:{muted};font-size:11px;white-space:nowrap}}
button{{font:inherit;color:{ground};background:{ink};border:0;border-radius:999px;padding:4px 12px;white-space:nowrap}}
select{{font:inherit;color:{ink};background:{ground};border:1px solid {hair};border-radius:7px;padding:3px 6px}}
.switch{{position:relative;width:30px;height:18px;flex:none}}
.switch input{{opacity:0;width:0;height:0}}
.switch span{{position:absolute;inset:0;border-radius:9px;background:{hair};transition:background .14s}}
.switch span:before{{content:"";position:absolute;width:14px;height:14px;left:2px;top:2px;border-radius:50%;background:#fff;transition:transform .14s;box-shadow:0 1px 2px rgba(0,0,0,.2)}}
.switch input:checked+span{{background:{ink}}}
.switch input:checked+span:before{{transform:translateX(12px);background:{ground}}}
.hidden{{display:none}}
.keybox{{font:inherit;color:{ink};background:{ground};border:1px solid {hair};border-radius:7px;padding:3px 10px;min-width:64px;white-space:nowrap}}
.keybox.changed{{font-weight:600}}
.keybox.listening{{border-color:{ink};background:{wash}}}
.fixedkey{{color:{muted};border:1px solid {hair};border-radius:7px;padding:3px 10px;min-width:64px;text-align:center;white-space:nowrap}}
.sidekey{{font:inherit;font-size:11px;color:{muted};background:none;border:0;padding:2px 4px;opacity:0;white-space:nowrap}}
.row:hover .sidekey{{opacity:1}}
.pillrow{{margin:14px 0}}
</style></head><body><nav>{nav}</nav><main><h1>Settings</h1><input id=find placeholder="Find a setting">{body}</main>
<script>
const tell=(key,value)=>window.webkit.messageHandlers.searchSettings.postMessage(JSON.stringify({{key,value}}));
document.querySelectorAll('input[data-key]').forEach(i=>i.addEventListener('change',()=>tell(i.dataset.key,i.checked)));
document.querySelectorAll('button[data-action]').forEach(b=>b.addEventListener('click',()=>{{tell('action',b.dataset.action);b.textContent='…'}}));
{shortcuts_script}
{proxy_script}
document.querySelectorAll('select[data-key]').forEach(s=>s.addEventListener('change',()=>tell(s.dataset.key,s.value)));
document.getElementById('find').addEventListener('input',e=>{{const q=e.target.value.toLowerCase();
document.querySelectorAll('.row').forEach(r=>r.classList.toggle('hidden',q&&!r.textContent.toLowerCase().includes(q)));
document.querySelectorAll('.card').forEach(c=>{{const any=[...c.children].some(r=>!r.classList.contains('hidden'));c.classList.toggle('hidden',!any);c.previousElementSibling.classList.toggle('hidden',!any)}});}});
</script></body></html>"#
    )
}

// MARK: - Set Up Like Arc (SettingsIndex.swift's `extension Preferences`)

/// How the tabs are held, as one choice over the three keys it is made of
/// (TabsLayout).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum TabsLayout {
    Top,
    Left,
    Right,
    Icons,
}

pub fn tabs_layout() -> TabsLayout {
    prefs::with(|p| {
        if !p.sidebar() {
            TabsLayout::Top
        } else if p.side_icons() {
            TabsLayout::Icons
        } else if p.side_position() == prefs::SidebarPosition::Right {
            TabsLayout::Right
        } else {
            TabsLayout::Left
        }
    })
}

pub fn set_tabs_layout(now: TabsLayout) {
    prefs::with(|p| match now {
        TabsLayout::Top => p.set_sidebar(false),
        TabsLayout::Icons => {
            p.set_side_icons(true);
            p.set_sidebar(true);
        }
        TabsLayout::Left | TabsLayout::Right => {
            p.set_side_position(if now == TabsLayout::Right {
                prefs::SidebarPosition::Right
            } else {
                prefs::SidebarPosition::Left
            });
            p.set_side_icons(false);
            p.set_sidebar(true);
        }
    })
}

/// When the video floats out on its own (FloatOwn), over the two keys.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum FloatOwn {
    Never,
    Tabs,
    TabsOrApps,
}

pub fn float_own() -> FloatOwn {
    prefs::with(|p| {
        if p.floats_away() {
            FloatOwn::TabsOrApps
        } else if p.floats_on_leave() {
            FloatOwn::Tabs
        } else {
            FloatOwn::Never
        }
    })
}

pub fn set_float_own(now: FloatOwn) {
    prefs::with(|p| {
        p.set_floats_on_leave(now != FloatOwn::Never);
        p.set_floats_away(now == FloatOwn::TabsOrApps);
    })
}

/// What Set Up Like Arc found before it, so Undo can put it back
/// (Preferences.ArcSetup). The pins' two raw keys are kept as they were,
/// unwritten included, so Undo puts back the exact choice.
#[derive(Clone, Debug, PartialEq)]
pub struct ArcSetup {
    /// The three keys the tabs' layout is made of, so Undo puts back the
    /// side and icons a top layout kept underneath.
    pub side: (bool, bool, prefs::SidebarPosition),
    pub spaces: bool,
    pub rows: bool,
    pub keep: (Option<bool>, Option<bool>),
    pub floating: bool,
    /// Arc's habits: tabs that close themselves, the video that floats
    /// out, swipe back closing a link's tab, and peek.
    pub life: prefs::TabLife,
    pub float: (bool, bool),
    pub swipe_closes: bool,
    pub peek: (bool, prefs::PeekClick),
}

pub fn arc_snapshot() -> ArcSetup {
    prefs::with(|p| ArcSetup {
        side: (p.sidebar(), p.side_icons(), p.side_position()),
        spaces: p.uses_spaces(),
        rows: p.lists_pins(),
        keep: (
            crate::store::settings()
                .object("pins.home")
                .and_then(|v| v.as_bool()),
            crate::store::settings()
                .object("pins.peek")
                .and_then(|v| v.as_bool()),
        ),
        floating: p.floating_new_tab(),
        life: p.tab_life(),
        float: (p.floats_on_leave(), p.floats_away()),
        swipe_closes: p.swipe_back_closes(),
        peek: (p.peeks_links(), p.peek_click()),
    })
}

/// Any duration, float or click someone chose counts: Set Up only turns on
/// what is off, with Arc's own (12 hours, on leaving a tab, Shift-click),
/// and leaves a choice already made alone.
pub fn looks_like_arc() -> bool {
    tabs_layout() == TabsLayout::Left
        && float_own() != FloatOwn::Never
        && prefs::with(|p| {
            p.uses_spaces()
                && p.lists_pins()
                && p.pins_go_home()
                && p.floating_new_tab()
                && p.tab_life() != prefs::TabLife::Never
                && p.swipe_back_closes()
                && p.peeks_links()
        })
}

/// Turns Arc's way on and says what changed.
pub fn set_up_like_arc() -> Vec<String> {
    let mut changed: Vec<String> = vec![];
    if tabs_layout() != TabsLayout::Left {
        set_tabs_layout(TabsLayout::Left);
        changed.push("tabs on the left".into());
    }
    prefs::with(|p| {
        if !p.uses_spaces() {
            p.set_uses_spaces(true);
            changed.push("Spaces".into());
        }
        if !p.lists_pins() {
            p.set_lists_pins(true);
            changed.push("pinned rows".into());
        }
        if !p.pins_go_home() {
            p.set_pins_go_home(true);
            changed.push("pins keep their site".into());
        }
        if !p.floating_new_tab() {
            p.set_floating_new_tab(true);
            changed.push("the floating new tab".into());
        }
        if p.tab_life() == prefs::TabLife::Never {
            p.set_tab_life(prefs::TabLife::HalfDay);
            changed.push("tabs close after 12 hours".into());
        }
    });
    if float_own() == FloatOwn::Never {
        set_float_own(FloatOwn::Tabs);
        changed.push("the video floats on its own".into());
    }
    prefs::with(|p| {
        if !p.swipe_back_closes() {
            p.set_swipe_back_closes(true);
            changed.push("swipe back closes a link's tab".into());
        }
        if !p.peeks_links() {
            p.set_peek_click(prefs::PeekClick::Shift);
            p.set_peeks_links(true);
            changed.push("Shift-click peeks at a link".into());
        }
    });
    changed
}

/// Only what differs is written back, so a key Set Up never touched stays
/// as unwritten as it was.
pub fn restore_arc(before: &ArcSetup) {
    prefs::with(|p| {
        if p.side_position() != before.side.2 {
            p.set_side_position(before.side.2);
        }
        if p.side_icons() != before.side.1 {
            p.set_side_icons(before.side.1);
        }
        if p.sidebar() != before.side.0 {
            p.set_sidebar(before.side.0);
        }
        if p.uses_spaces() != before.spaces {
            p.set_uses_spaces(before.spaces);
        }
        if p.lists_pins() != before.rows {
            p.set_lists_pins(before.rows);
        }
        let store = crate::store::settings();
        for (key, was) in [("pins.home", before.keep.0), ("pins.peek", before.keep.1)] {
            let now = store.object(key).and_then(|v| v.as_bool());
            if now != was {
                match was {
                    Some(v) => store.set(key, v),
                    None => store.remove(key),
                }
                prefs::told(key);
            }
        }
        if p.floating_new_tab() != before.floating {
            p.set_floating_new_tab(before.floating);
        }
        if p.tab_life() != before.life {
            p.set_tab_life(before.life);
        }
        if p.floats_on_leave() != before.float.0 {
            p.set_floats_on_leave(before.float.0);
        }
        if p.floats_away() != before.float.1 {
            p.set_floats_away(before.float.1);
        }
        if p.swipe_back_closes() != before.swipe_closes {
            p.set_swipe_back_closes(before.swipe_closes);
        }
        if p.peek_click() != before.peek.1 {
            p.set_peek_click(before.peek.1);
        }
        if p.peeks_links() != before.peek.0 {
            p.set_peeks_links(before.peek.0);
        }
    })
}

thread_local! {
    /// Set Up Like Arc, wherever it is offered (Settings, the welcome,
    /// after Arc's spaces are brought over): what was there before it, for
    /// one Undo shared by all three (LikeArc.shared).
    static BEFORE_ARC: std::cell::RefCell<Option<ArcSetup>> =
        const { std::cell::RefCell::new(None) };
}

/// Sets it up, keeps what was there, and says what changed.
pub fn like_arc_set_up() -> Vec<String> {
    let was = arc_snapshot();
    let changed = set_up_like_arc();
    if !changed.is_empty() {
        BEFORE_ARC.with(|b| *b.borrow_mut() = Some(was));
    }
    changed
}

pub fn like_arc_undo() {
    let before = BEFORE_ARC.with(|b| b.borrow().clone());
    if let Some(before) = before {
        restore_arc(&before);
        BEFORE_ARC.with(|b| *b.borrow_mut() = None);
    }
}

/// Undo is there while it is still set up like Arc: changed by hand since,
/// there is nothing to undo.
pub fn like_arc_undoable() -> bool {
    BEFORE_ARC.with(|b| b.borrow().is_some()) && looks_like_arc()
}

pub fn like_arc_said(changed: &[String]) -> String {
    if changed.is_empty() {
        "Already set up like Arc".into()
    } else {
        format!("Turned on: {}", changed.join(", "))
    }
}

/// What the Settings page said: a switch or a choice changed.
/// What the Settings page said, and what the page is told back: a line of
/// script to run in it, where something it drew should change (a key box's
/// note, ShortcutsPage.swift's `label`).
pub fn told(message: &str) -> Option<String> {
    let v = serde_json::from_str::<serde_json::Value>(message).ok()?;
    let (Some(key), Some(value)) = (v.get("key").and_then(|k| k.as_str()), v.get("value")) else {
        return None;
    };
    // Settings › Keyboard › Shortcuts: a key box.
    match key {
        "shortcut-key" => {
            let id = value.get("id").and_then(|v| v.as_str()).unwrap_or_default();
            let k = value
                .get("key")
                .and_then(|v| v.as_str())
                .unwrap_or_default();
            let flag = |n: &str| value.get(n).and_then(|v| v.as_bool()).unwrap_or(false);
            return crate::shortcuts_page::pressed(id, k, flag("ctrl"), flag("alt"), flag("shift"));
        }
        "shortcut-stop" => {
            return value.as_str().and_then(crate::shortcuts_page::stopped);
        }
        "shortcut-clear" => {
            return value.as_str().and_then(crate::shortcuts_page::clear);
        }
        "shortcut-default" => {
            return value.as_str().and_then(crate::shortcuts_page::put_back);
        }
        // Settings › Privacy › Proxy's Apply (Proxy.swift).
        "proxy-apply" => return crate::proxy::apply(value),
        _ => {}
    }
    if key == "unhide" {
        if let Some((host, selector)) = value.as_str().and_then(|v| v.split_once('|')) {
            crate::curtain::with(|c| c.restore(selector, host));
        }
        return None;
    }
    if key == "action" {
        // Reset All to Defaults, the pill under the shortcuts (upstream's
        // ShortcutsPage).
        if value.as_str() == Some("reset-shortcuts") {
            crate::shortcuts_page::reset_all();
            return None;
        }
        // A notification site's Remove: that site is asked again.
        if let Some(site) = value
            .as_str()
            .and_then(|a| a.strip_prefix("forget-notifications "))
        {
            crate::site_notifications::forget(site);
            return None;
        }
        // PopupSiteList's Remove: that site opens pop-ups on a click again.
        if let Some(site) = value
            .as_str()
            .and_then(|a| a.strip_prefix("forget-popups "))
        {
            let mut sites = prefs::with(|p| p.popup_sites());
            sites.remove(site);
            prefs::with(|p| p.set_popup_sites(&sites));
            return None;
        }
        if let Some(a) = value.as_str() {
            ACTIONS.with(|f| {
                if let Some(f) = f.borrow().as_ref() {
                    f(a)
                }
            });
        }
        return None;
    }
    if let Some(b) = value.as_bool() {
        // Turned on, your card is read; no card, and it stays off and says
        // where to put one. In place of upstream's Contacts permission
        // question, which Linux has no counterpart for (me_card.rs).
        if key == "contacts.fill" && b && !crate::me_card::reload() {
            if let Some(w) = crate::windows::all().first() {
                w.browser.announce(&format!(
                    "No card of yours yet: export your own contact as a vCard to {}",
                    crate::me_card::path().display()
                ));
            }
            return None;
        }
        prefs::with(|p| p.set_bool_by_key(key, b));
        return None;
    }
    if let Some(s) = value.as_str() {
        if key == "look" {
            if let Some(l) = crate::design::Look::from_raw(s) {
                prefs::with(|p| p.set_look(l));
            }
        } else if choice(key).is_some_and(|(_, o)| o.iter().any(|(r, _)| r == s)) {
            crate::store::settings().set(key, s);
        }
    }
    None
}

#[cfg(test)]
mod tests {
    #[test]
    fn custom_glide_bindings_are_switches_in_pages_and_find() {
        for id in [
            "tabs.compact",
            "sidebar.roomy",
            "sidebar.narrowIcons",
            "sidebar.doorsUp",
            "bookmarks.side",
            "tabs.address",
        ] {
            let hit = super::find(id).into_iter().find(|h| h.id == id).unwrap();
            assert!(hit.row.switch, "{id}");
            assert!(
                super::rows_of(&hit.page)
                    .into_iter()
                    .flat_map(|(_, rows)| rows)
                    .any(|r| r.id == id && r.switch)
            );
            assert!(crate::prefs::with(|p| p.bool_by_key(id)).is_some());
        }
    }
    /// LikeArcTests: Set Up Like Arc (idea 964) — the Arc habits come on
    /// with it, a choice already made is left alone, and Undo puts every
    /// key back. Here the pins' two keys are one switch (pins_go_home), so
    /// "peek on, home off" is a state the port has no way to be in.
    /// Both Arc tests work on the one set of preferences the app reads, so
    /// they take turns.
    static ARC_TURN: std::sync::Mutex<()> = std::sync::Mutex::new(());

    fn unlike() {
        crate::prefs::with(|p| {
            p.set_side_position(crate::prefs::SidebarPosition::Right);
            p.set_side_icons(false);
            p.set_sidebar(false);
            p.set_uses_spaces(false);
            p.set_lists_pins(false);
            p.set_pins_go_home(false);
            p.set_floating_new_tab(false);
            p.set_tab_life(crate::prefs::TabLife::Never);
            p.set_floats_on_leave(false);
            p.set_floats_away(false);
            p.set_swipe_back_closes(false);
            p.set_peek_click(crate::prefs::PeekClick::OptionCommand);
            p.set_peeks_links(false);
        });
        assert!(!super::looks_like_arc());
    }

    #[test]
    fn set_up_names_every_change_and_undo_puts_it_back() {
        let _turn = ARC_TURN.lock().unwrap_or_else(|e| e.into_inner());
        unlike();
        let changed = super::like_arc_set_up();
        assert!(super::looks_like_arc());
        assert_eq!(super::tabs_layout(), super::TabsLayout::Left);
        crate::prefs::with(|p| {
            assert!(p.uses_spaces() && p.lists_pins() && p.pins_go_home() && p.floating_new_tab());
            assert_eq!(
                p.tab_life(),
                crate::prefs::TabLife::HalfDay,
                "Arc's 12 hours"
            );
            assert!(p.swipe_back_closes());
            assert!(p.peeks_links());
            assert_eq!(
                p.peek_click(),
                crate::prefs::PeekClick::Shift,
                "Arc's Shift-click"
            );
        });
        assert_eq!(
            super::float_own(),
            super::FloatOwn::Tabs,
            "out when you leave its tab"
        );
        assert_eq!(
            changed,
            [
                "tabs on the left",
                "Spaces",
                "pinned rows",
                "pins keep their site",
                "the floating new tab",
                "tabs close after 12 hours",
                "the video floats on its own",
                "swipe back closes a link's tab",
                "Shift-click peeks at a link",
            ]
        );
        assert!(super::like_arc_undoable());
        super::like_arc_undo();
        assert!(!super::looks_like_arc());
        assert_eq!(super::tabs_layout(), super::TabsLayout::Top);
        crate::prefs::with(|p| {
            assert_eq!(
                p.side_position(),
                crate::prefs::SidebarPosition::Right,
                "the side kept under the top layout"
            );
            assert!(
                !(p.uses_spaces() || p.lists_pins() || p.pins_go_home() || p.floating_new_tab())
            );
            assert_eq!(p.tab_life(), crate::prefs::TabLife::Never);
            assert!(!(p.floats_on_leave() || p.floats_away()));
            assert!(!p.swipe_back_closes());
            assert!(!p.peeks_links());
            assert_eq!(
                p.peek_click(),
                crate::prefs::PeekClick::OptionCommand,
                "the click chosen before"
            );
        });
        assert!(!super::like_arc_undoable());
    }

    #[test]
    fn choices_already_made_are_left_alone() {
        let _turn = ARC_TURN.lock().unwrap_or_else(|e| e.into_inner());
        unlike();
        crate::prefs::with(|p| p.set_tab_life(crate::prefs::TabLife::Week));
        super::set_float_own(super::FloatOwn::TabsOrApps);
        crate::prefs::with(|p| {
            p.set_peek_click(crate::prefs::PeekClick::OptionShift);
            p.set_peeks_links(true);
        });
        let changed = super::like_arc_set_up();
        assert!(super::looks_like_arc());
        crate::prefs::with(|p| {
            assert_eq!(p.tab_life(), crate::prefs::TabLife::Week);
            assert_eq!(p.peek_click(), crate::prefs::PeekClick::OptionShift);
        });
        assert_eq!(super::float_own(), super::FloatOwn::TabsOrApps);
        assert!(
            !changed
                .iter()
                .any(|c| c == "tabs close after 12 hours" || c == "Shift-click peeks at a link")
        );
        super::like_arc_undo();
    }

    #[test]
    fn every_page_and_group_is_drawn() {
        let html = super::page();
        // Settings › Privacy › Forget choices, which runs the window's
        // forget-choices command (Browser.forgetCaptureChoices).
        assert!(html.contains("Forget choices"), "the Privacy pill is drawn");
        assert!(html.contains("forget-choices"), "and it runs something");
        for t in [
            "General",
            "Appearance",
            "Tabs",
            "Privacy",
            "Your browser",
            "Downloads",
        ] {
            assert!(html.contains(t), "{t}");
        }
        assert!(html.contains(r#"data-key="layout.cards""#) || html.contains("data-key"));
    }

    #[test]
    fn a_switch_writes_its_key() {
        super::told(r#"{"key":"tabs.reading","value":true}"#);
        assert!(crate::prefs::with(|p| p.shows_reading()));
        super::told(r#"{"key":"nonsense.key","value":true}"#);
        assert!(crate::store::settings().object("nonsense.key").is_none());
    }

    /// The rows upstream draws as its Segmented (Settings.swift's
    /// `case "address.width"`, `"tabs.sleep"`, `"float.own"`): each offers
    /// upstream's words, starts on the setting as it is, and a pick writes
    /// every key the row stands for. Both of these tests take ARC_TURN, as
    /// they move preferences the Arc tests read.
    #[test]
    fn segmented_rows_offer_upstreams_words_and_write_their_keys() {
        let _turn = ARC_TURN.lock().unwrap_or_else(|e| e.into_inner());
        let titles = |id: &str| {
            super::segmented_of(id)
                .map(|s| s.options.into_iter().map(|(_, t)| t).collect::<Vec<_>>())
                .unwrap_or_default()
        };
        assert_eq!(titles("address.width"), ["Small", "Medium"]);
        if crate::sleep::TAB_SUSPENSION_AVAILABLE {
            assert_eq!(titles("tabs.sleep"), ["Never", "Later", "Normal", "Sooner"]);
        } else {
            assert_eq!(titles("tabs.sleep"), ["Off"]);
        }
        assert_eq!(
            titles("float.own"),
            ["Never", "Switching tabs", "Tabs or apps"]
        );
        assert!(super::segmented_of("tabs.sleep").unwrap().wide);
        assert!(super::segmented_of("float.own").unwrap().wide);
        assert!(!super::segmented_of("address.width").unwrap().wide);

        if crate::sleep::TAB_SUSPENSION_AVAILABLE {
            super::set_segmented("tabs.sleep", "never");
            assert!(!crate::prefs::with(|p| p.sleeps_tabs()));
            assert_eq!(super::segmented_of("tabs.sleep").unwrap().now, 0);
            super::set_segmented("tabs.sleep", "sooner");
            assert!(crate::prefs::with(|p| p.sleeps_tabs()));
            assert_eq!(
                crate::prefs::with(|p| p.sleep_pace()),
                crate::prefs::SleepPace::Sooner
            );
            assert_eq!(super::segmented_of("tabs.sleep").unwrap().now, 3);
            assert_eq!(
                super::segmented_of("tabs.sleep").unwrap().note.as_deref(),
                Some("After ten minutes away, a tab rests and wakes when you go back to it.")
            );
            super::set_segmented("tabs.sleep", "normal");
        } else {
            super::set_segmented("tabs.sleep", "sooner");
            let row = super::segmented_of("tabs.sleep").unwrap();
            assert_eq!(row.options[row.now].0, "off");
        }

        super::set_segmented("float.own", "tabsOrApps");
        assert_eq!(super::float_own(), super::FloatOwn::TabsOrApps);
        super::set_segmented("float.own", "tabs");
        assert_eq!(super::segmented_of("float.own").unwrap().now, 1);

        super::set_segmented("address.width", "medium");
        assert_eq!(
            crate::prefs::with(|p| p.address_width()),
            crate::prefs::AddressWidth::Medium
        );
        super::set_segmented("address.width", "small");
        super::set_segmented("address.width", "nonsense");
        assert_eq!(
            crate::prefs::with(|p| p.address_width()),
            crate::prefs::AddressWidth::Small
        );
    }

    /// Glass style, the floating video's style and 120 Hz pages have one
    /// side on Linux (DROPPED.md: LiquidTab, NativePiP, FrameRate), so they
    /// are not offered as a choice: the row says why instead.
    #[test]
    fn rows_with_one_side_on_linux_say_so_rather_than_offer_a_choice() {
        for id in ["window.glass.style", "float.style", "pages.120"] {
            assert!(super::segmented_of(id).is_none(), "{id}");
            assert!(super::one_sided(id).is_some(), "{id}");
        }
        assert!(super::one_sided("address.width").is_none());
    }

    #[test]
    fn find_wants_every_word_somewhere_in_the_row() {
        assert!(super::find("").is_empty());
        assert!(super::find("   ").is_empty());
        // "gmail" is only among the webmail row's own words.
        let ids: Vec<String> = super::find("gmail").into_iter().map(|h| h.id).collect();
        assert!(ids.contains(&"mail.webmail".to_string()), "{ids:?}");
        assert!(super::find("gmail zzqx").is_empty());
        // A row's ⓘ text counts too (SettingsIndex.find's hay).
        let ids: Vec<String> = super::find("mailto").into_iter().map(|h| h.id).collect();
        assert!(ids.contains(&"mail.webmail".to_string()));
    }

    #[test]
    fn found_rows_keep_the_rails_order_and_each_page_counts_its_own() {
        let hits = super::find("tabs");
        assert!(hits.len() > 3);
        let pages: Vec<String> = super::pages_with_rows()
            .into_iter()
            .map(|(p, _)| p)
            .collect();
        let place = |p: &str| pages.iter().position(|x| x == p).unwrap();
        assert!(
            hits.windows(2)
                .all(|w| place(&w[0].page) <= place(&w[1].page))
        );
        let counts = super::counts(&hits);
        assert_eq!(counts.values().sum::<usize>(), hits.len());
        // Nothing comes from a page the rail doesn't show.
        assert!(hits.iter().all(|h| pages.contains(&h.page)));
    }

    #[test]
    fn a_row_with_more_to_say_carries_it() {
        let rows = super::rows_of("general");
        let webmail = rows
            .iter()
            .flat_map(|(_, r)| r)
            .find(|r| r.id == "mail.webmail")
            .unwrap();
        assert!(webmail.more.as_deref().unwrap_or("").contains("mailto"));
    }
}
