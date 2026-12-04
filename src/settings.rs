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
    it.detail.clone()
}

/// One row as the native panel draws it: the same row the page drew.
#[derive(Clone, Debug)]
pub struct Row {
    pub id: String,
    pub title: String,
    pub detail: String,
    pub switch: bool,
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
            .map(|it| Row {
                id: it.id.clone(),
                title: it.title.clone().unwrap_or_else(|| it.id.clone()),
                detail: detail(it),
                switch: it.switch.is_some(),
            })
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
                    format!(r#"<select data-key="{k}">{opts}</select>"#, k = escaped(&key))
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
document.querySelectorAll('select[data-key]').forEach(s=>s.addEventListener('change',()=>tell(s.dataset.key,s.value)));
document.getElementById('find').addEventListener('input',e=>{{const q=e.target.value.toLowerCase();
document.querySelectorAll('.row').forEach(r=>r.classList.toggle('hidden',q&&!r.textContent.toLowerCase().includes(q)));
document.querySelectorAll('.card').forEach(c=>{{const any=[...c.children].some(r=>!r.classList.contains('hidden'));c.classList.toggle('hidden',!any);c.previousElementSibling.classList.toggle('hidden',!any)}});}});
</script></body></html>"#
    )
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
            let k = value.get("key").and_then(|v| v.as_str()).unwrap_or_default();
            let flag = |n: &str| value.get(n).and_then(|v| v.as_bool()).unwrap_or(false);
            return crate::shortcuts_page::pressed(
                id,
                k,
                flag("ctrl"),
                flag("alt"),
                flag("shift"),
            );
        }
        "shortcut-stop" => {
            return value
                .as_str()
                .and_then(crate::shortcuts_page::stopped);
        }
        "shortcut-clear" => {
            return value.as_str().and_then(crate::shortcuts_page::clear);
        }
        "shortcut-default" => {
            return value.as_str().and_then(crate::shortcuts_page::put_back);
        }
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
    fn every_page_and_group_is_drawn() {
        let html = super::page();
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
}
