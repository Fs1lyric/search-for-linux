//! Port of ShortcutsPage.swift: Settings › Keyboard › Shortcuts — every
//! menu command with its key, a card to a menu, narrowed by name or key.
//! Click a key and press the new one; Clear takes it off and Default puts
//! the menus' own back.
//!
//! Upstream's page is SwiftUI inside Settings. Settings here is a page
//! (settings.rs), so the card is drawn as part of it and each key box is a
//! button in that page: clicked, it listens, and the key pressed comes back
//! over the `searchSettings` message. Everything that decides whether a key
//! will do stays here, as upstream's `KeyBox.take` has it, and what the box
//! should say is handed back as a line of script for the page to run —
//! upstream's `note`, `taking` and `label` in one.
//!
//! A web page has no context menu of its own, so upstream's two context
//! menu items (Clear Shortcut, Reset to Default) are small buttons beside
//! the key, shown when the row is under the pointer.
//!
//! Extension commands (upstream's `extensionCommands`) wait on B13: no
//! extension can be installed yet, so there are none to list.

use crate::shortcuts::{Command, KeyCombo, Section};

/// Upstream's `shown`: a command is listed unless what it does is switched
/// off, and unless the words typed match neither its title nor its key.
pub fn shown(command: &Command, hunt: &str) -> bool {
    let p = |f: fn(&crate::prefs::Preferences) -> bool| crate::prefs::with(f);
    if command.section == Section::Spaces && !p(|p| p.uses_spaces()) {
        return false;
    }
    if command.section == Section::Profiles && !crate::profiles::with(|p| p.several()) {
        return false;
    }
    if crate::shortcuts::AI.contains(&command.id.as_str()) && !p(|p| p.ai()) {
        return false;
    }
    if crate::shortcuts::DUSK.contains(&command.id.as_str()) && !p(|p| p.darkens_pages()) {
        return false;
    }
    if crate::shortcuts::ARCHIVE.contains(&command.id.as_str())
        && crate::prefs::with(|p| p.tab_life()) == crate::prefs::TabLife::Never
    {
        return false;
    }
    if crate::shortcuts::CAPTURE.contains(&command.id.as_str()) && !p(|p| p.captures_pages()) {
        return false;
    }
    if crate::shortcuts::STYLES.contains(&command.id.as_str()) && !p(|p| p.sites_styles()) {
        return false;
    }
    let words = hunt.trim();
    if words.is_empty() {
        return true;
    }
    let key = crate::shortcuts::with(|s| s.key(&command.id))
        .map(|k| crate::platform::keys::display(&k))
        .unwrap_or_default();
    let bare = words.replace(' ', "");
    has(&command.title, words) || has(&key, &bare)
}

/// Upstream's `localizedCaseInsensitiveContains`.
fn has(text: &str, words: &str) -> bool {
    text.to_lowercase().contains(&words.to_lowercase())
}

/// The keys that pick a tab by its place: not a menu command, and not
/// yours to move one by one, but listed so they can be found.
pub fn numbers_shown(hunt: &str) -> bool {
    let words = hunt.trim();
    if words.is_empty() {
        return true;
    }
    let bare = words.replace(' ', "");
    has("Tab 1 to 9", words)
        || has("numbers", words)
        || has(&said_numbers(), &bare)
        || (1..=9).any(|n| {
            has(
                &crate::platform::keys::display(&KeyCombo::tab_number(n)),
                &bare,
            )
        })
}

/// The tabs' numbers as this keyboard says them: "Ctrl+1–Ctrl+9".
pub fn said_numbers() -> String {
    crate::platform::keys::said(KeyCombo::tab_numbers())
}

/// Upstream's `numbersNote`, with the keys said as they are pressed here.
pub fn numbers_note() -> String {
    let spaces = crate::prefs::with(|p| p.uses_spaces());
    let on_command = crate::prefs::with(|p| p.spaces_on_command());
    if spaces && on_command {
        return format!(
            "The ninth is the last. {} switch spaces: Settings › Spaces",
            crate::platform::keys::said("⌘1–⌘9")
        );
    }
    if spaces {
        "The ninth is the last. To switch spaces with them instead: Settings › Spaces".into()
    } else {
        "The ninth is the last. With spaces on, they can switch spaces instead".into()
    }
}

/// Upstream's Reset All pill: shown once something was changed, and only
/// while nothing is typed in the find box.
pub fn reset_all_shown(hunt: &str) -> bool {
    hunt.trim().is_empty()
        && (crate::shortcuts::with(|s| s.any_changed())
            || crate::prefs::with(|p| p.peek_click()) != crate::prefs::PeekClick::Shift)
}

/// Upstream's Reset All to Defaults, which puts the ⌥-click switch back too.
pub fn reset_all() {
    crate::shortcuts::with(|s| s.reset_all());
    crate::prefs::with(|p| p.set_peek_click(crate::prefs::PeekClick::Shift));
}

/// Settings › Keyboard › From any app › Key: the launcher's own key, which
/// is not a menu command but is recorded in a key box all the same
/// (hot_key.rs, upstream's Launcher's own recorder).
pub const LAUNCHER_KEY: &str = "launcher.key";

/// What a key box should say now (upstream's `label`).
pub fn key_label(id: &str) -> String {
    if id == LAUNCHER_KEY {
        let text = crate::prefs::with(|p| p.launcher_key());
        return match crate::hot_key::from_text(&text) {
            Some(combo) => crate::platform::keys::display(&combo),
            None => "None".into(),
        };
    }
    crate::shortcuts::with(|s| s.display(id))
        .map(|_| {
            crate::shortcuts::with(|s| s.key(id))
                .map(|k| crate::platform::keys::display(&k))
                .unwrap_or_default()
        })
        .unwrap_or_else(|| "None".into())
}

/// The commands of one menu, in upstream's order, with what is listed now.
pub fn of_section(section: Section, hunt: &str) -> Vec<&'static Command> {
    crate::shortcuts::all()
        .iter()
        .filter(|c| c.section == section && shown(c, hunt))
        .collect()
}

pub const SECTIONS: &[Section] = &[
    Section::App,
    Section::File,
    Section::Edit,
    Section::View,
    Section::Tabs,
    Section::Spaces,
    Section::Profiles,
    Section::Bookmarks,
    Section::History,
];

/// The card itself, as part of the Settings page.
pub fn html() -> String {
    let esc = crate::settings::escaped;
    let mut out = String::new();
    for &section in SECTIONS {
        let commands = of_section(section, "");
        let numbered = section == Section::Tabs && numbers_shown("");
        if commands.is_empty() && !numbered {
            continue;
        }
        out += &format!(r#"<h3>{}</h3><div class=card>"#, esc(section.title()));
        for c in commands {
            out += &format!(
                r#"<div class=row><div class=words><div class=title>{t}</div></div>
<button class="keybox {ch}" data-shortcut="{id}">{k}</button>
<button class=sidekey data-clear="{id}">Clear</button>
<button class=sidekey data-default="{id}">Default</button></div>"#,
                t = esc(&c.title),
                id = esc(&c.id),
                k = esc(&key_label(&c.id)),
                ch = if crate::shortcuts::with(|s| s.is_changed(&c.id)) {
                    "changed"
                } else {
                    ""
                }
            );
        }
        if numbered {
            out += &format!(
                r#"<div class=row><div class=words><div class=title>Tab 1 to 9</div><div class=detail>{n}</div></div><span class=fixedkey title="Set in Settings › Spaces">{k}</span></div>"#,
                n = esc(&numbers_note()),
                k = esc(&said_numbers())
            );
        }
        out += "</div>";
    }
    if reset_all_shown("") {
        out += r#"<div class=pillrow><button data-action="reset-shortcuts">Reset All to Defaults</button></div>"#;
    }
    out
}

/// What a key box is told to say, as a line of script the page runs: the
/// note while it won't do, and the key once it will (upstream's `note`,
/// `taking` and the box going back to rest).
fn says(id: &str, text: &str, listening: bool) -> String {
    format!(
        "window.searchKeySays({},{},{})",
        serde_json::to_string(id).unwrap_or_default(),
        serde_json::to_string(text).unwrap_or_default(),
        if listening { "true" } else { "false" }
    )
}

thread_local! {
    /// A key another command has, pressed once: pressed again, it moves
    /// here (upstream's `taking`).
    static TAKING: std::cell::RefCell<Option<(String, KeyCombo)>> =
        const { std::cell::RefCell::new(None) };
}

/// A key pressed in a listening box: the combo it makes, from what the page
/// says of the event. Ctrl stands in for ⌘ and Alt for ⌥, as
/// platform::keys has it throughout.
pub fn combo_of(key: &str, ctrl: bool, alt: bool, shift: bool) -> Option<KeyCombo> {
    let key = match key {
        "Space" | " " => "space",
        "Enter" => "return",
        "Backspace" => "delete",
        "Escape" => "escape",
        "Tab" => "tab",
        "ArrowLeft" => "left",
        "ArrowRight" => "right",
        "ArrowUp" => "up",
        "ArrowDown" => "down",
        "Shift" | "Control" | "Alt" | "Meta" | "CapsLock" | "Dead" => return None,
        k => k,
    };
    if key.is_empty() {
        return None;
    }
    Some(KeyCombo::new(key, ctrl, shift, alt, false))
}

/// The key pressed, as upstream's `KeyBox.take` takes it: the box put back
/// at rest, the key cleared, or a note saying why it won't do.
pub fn pressed(id: &str, key: &str, ctrl: bool, alt: bool, shift: bool) -> Option<String> {
    let bare = !(ctrl || alt || shift);
    if key == "Escape" && bare {
        TAKING.with(|t| *t.borrow_mut() = None);
        return Some(says(id, &key_label(id), false));
    }
    if (key == "Backspace" || key == "Delete") && bare {
        TAKING.with(|t| *t.borrow_mut() = None);
        return clear(id);
    }
    let combo = combo_of(key, ctrl, alt, shift)?;
    let say = |text: &str| Some(says(id, text, true));
    if id == LAUNCHER_KEY {
        if !combo.is_usable() && !combo.shift {
            return say("Add Ctrl, Alt or Shift");
        }
        if KeyCombo::is_reserved(&combo) {
            return say("Can’t be used");
        }
        crate::prefs::with(|p| p.set_launcher_key(&crate::platform::keys::display(&combo)));
        crate::hot_key::refresh();
        return match crate::hot_key::refusal() {
            Some(why) => say(&why),
            None => Some(says(id, &key_label(id), false)),
        };
    }
    if !combo.is_usable() {
        return say("Add Ctrl or Alt");
    }
    // Ctrl+1–Ctrl+9 pick tabs: the whole set moves, with its switch.
    if combo.is_tab_number() {
        return say(if crate::prefs::with(|p| p.uses_spaces()) {
            "Picks a tab — see Spaces"
        } else {
            "Picks a tab"
        });
    }
    if KeyCombo::is_reserved(&combo) {
        return say("Can’t be changed");
    }
    // The switcher stays up while its key's modifier is held, and takes the
    // tab picked when it is let go of: a key needs one.
    if id == crate::shortcuts::RECENT_TABS && !(combo.control || combo.option || combo.command) {
        return say("Hold Ctrl or Alt with it");
    }
    let other = crate::shortcuts::with(|s| s.owner(&combo, id));
    let held = TAKING.with(|t| t.borrow().clone());
    if let Some((_, title)) = other.clone()
        && held.as_ref() != Some(&(id.to_string(), combo.clone()))
    {
        TAKING.with(|t| *t.borrow_mut() = Some((id.to_string(), combo.clone())));
        return say(&format!("Used by {title} — press again"));
    }
    crate::shortcuts::with(|s| s.assign(combo.clone(), id));
    TAKING.with(|t| *t.borrow_mut() = None);
    if let Some((_, title)) = other
        && let Some(w) = crate::windows::all().first()
    {
        w.browser.announce(&format!(
            "{} moved from {title}",
            crate::platform::keys::display(&combo)
        ));
    }
    Some(says(id, &key_label(id), false))
}

/// The box clicked again while it listens: at rest, nothing changed
/// (upstream's `listen` calling `stop`).
pub fn stopped(id: &str) -> Option<String> {
    TAKING.with(|t| *t.borrow_mut() = None);
    Some(says(id, &key_label(id), false))
}

/// Clear Shortcut and Reset to Default, upstream's two context menu items.
pub fn clear(id: &str) -> Option<String> {
    if id == LAUNCHER_KEY {
        crate::prefs::with(|p| p.set_launcher_key(""));
        crate::hot_key::refresh();
        return Some(says(id, &key_label(id), false));
    }
    crate::shortcuts::with(|s| s.clear(id));
    Some(says(id, &key_label(id), false))
}

pub fn put_back(id: &str) -> Option<String> {
    if id == LAUNCHER_KEY {
        // Its default is the one Settings offers in one click.
        crate::prefs::with(|p| p.set_launcher_key(crate::launcher::SUGGESTED));
        crate::hot_key::refresh();
        return Some(says(id, &key_label(id), false));
    }
    crate::shortcuts::with(|s| s.reset(id));
    Some(says(id, &key_label(id), false))
}

/// The page's own side of a key box: click to listen, every key taken while
/// it does, and the note it is told to show.
pub const SCRIPT: &str = r#"
window.searchKeySays=(id,text,listening)=>{const b=document.querySelector('[data-shortcut="'+id+'"]');
if(!b)return;b.textContent=text;b.classList.toggle('listening',listening);if(!listening&&window.searchKeyBox===id)window.searchKeyBox=null};
document.querySelectorAll('[data-shortcut]').forEach(b=>b.addEventListener('click',()=>{
if(window.searchKeyBox===b.dataset.shortcut){window.searchKeyBox=null;tell('shortcut-stop',b.dataset.shortcut);return}
window.searchKeyBox=b.dataset.shortcut;b.textContent='Type a shortcut';b.classList.add('listening')}));
document.querySelectorAll('[data-clear]').forEach(b=>b.addEventListener('click',()=>tell('shortcut-clear',b.dataset.clear)));
document.querySelectorAll('[data-default]').forEach(b=>b.addEventListener('click',()=>tell('shortcut-default',b.dataset.default)));
window.addEventListener('keydown',e=>{if(!window.searchKeyBox)return;e.preventDefault();
tell('shortcut-key',{id:window.searchKeyBox,key:e.key.length===1?e.key.toLowerCase():e.key,ctrl:e.ctrlKey,alt:e.altKey,shift:e.shiftKey})},true);
"#;

#[cfg(test)]
mod tests {
    use super::*;

    fn keys() -> std::sync::MutexGuard<'static, ()> {
        crate::shortcuts::tests::lock()
    }

    /// By name, or by key as this keyboard writes it: "tab" and "Ctrl+T"
    /// both find New Tab.
    #[test]
    fn found_by_name_or_by_key() {
        let _k = keys();
        let new_tab = crate::shortcuts::all()
            .iter()
            .find(|c| c.title == "New Tab")
            .expect("New Tab");
        assert!(shown(new_tab, ""));
        assert!(shown(new_tab, "tab"));
        assert!(shown(new_tab, "Ctrl+T"));
        assert!(shown(new_tab, "ctrl + t"), "spaces are dropped from a key");
        assert!(!shown(new_tab, "nonsense"));
    }

    /// A command whose work is switched off isn't listed.
    #[test]
    fn switched_off_work_is_not_listed() {
        let _k = keys();
        let spaces = crate::shortcuts::all()
            .iter()
            .find(|c| c.section == Section::Spaces);
        if let Some(c) = spaces {
            crate::prefs::with(|p| p.set_uses_spaces(false));
            assert!(!shown(c, ""));
            crate::prefs::with(|p| p.set_uses_spaces(true));
            assert!(shown(c, ""));
            crate::prefs::with(|p| p.set_uses_spaces(false));
        }
    }

    /// The tabs' numbers are found by their words and by their keys.
    #[test]
    fn the_numbers_row_is_findable() {
        let _k = keys();
        assert!(numbers_shown(""));
        assert!(numbers_shown("Tab 1"));
        assert!(numbers_shown("numbers"));
        assert!(numbers_shown("Ctrl+3"));
        assert!(!numbers_shown("nonsense"));
        assert!(numbers_note().starts_with("The ninth is the last."));
    }

    /// A key pressed in a box: what won't do, and what does.
    #[test]
    fn a_key_is_taken_or_turned_down() {
        let _k = keys();
        let id = "file.newTab";
        // No modifier at all.
        assert!(
            pressed(id, "j", false, false, false)
                .unwrap()
                .contains("Add Ctrl or Alt")
        );
        // One of the keys that pick a tab.
        assert!(
            pressed(id, "2", true, false, false)
                .unwrap()
                .contains("Picks a tab")
        );
        // One the system keeps.
        assert!(
            pressed(id, "q", true, false, false)
                .unwrap()
                .contains("Can’t be changed")
        );
        // A key nobody has: taken at once, and the box says it.
        let said = pressed(id, "k", true, true, false).unwrap();
        assert!(said.contains("Ctrl+Alt+K"), "{said}");
        assert_eq!(
            crate::shortcuts::with(|s| s.key(id)),
            Some(KeyCombo::new("k", true, false, true, false))
        );
        // Backspace takes it off, Escape leaves it be.
        assert!(
            pressed(id, "Backspace", false, false, false)
                .unwrap()
                .contains("None")
        );
        assert!(crate::shortcuts::with(|s| s.key(id)).is_none());
        crate::shortcuts::with(|s| s.reset_all());
    }

    /// A key another command has: pressed once it says whose, pressed
    /// again it moves (upstream's `taking`).
    #[test]
    fn a_key_moves_only_when_pressed_twice() {
        let _k = keys();
        let (mine, theirs) = ("file.newTab", "file.newWindow");
        crate::shortcuts::with(|s| s.assign(KeyCombo::new("k", true, false, true, false), theirs));
        let first = pressed(mine, "k", true, true, false).unwrap();
        assert!(first.contains("press again"), "{first}");
        assert!(
            crate::shortcuts::with(|s| s.key(mine))
                != Some(KeyCombo::new("k", true, false, true, false))
        );
        let again = pressed(mine, "k", true, true, false).unwrap();
        assert!(again.contains("Ctrl+Alt+K"), "{again}");
        assert!(crate::shortcuts::with(|s| s.key(theirs)).is_none());
        crate::shortcuts::with(|s| s.reset_all());
    }

    /// Clear takes the key off; Default puts the menus' own back.
    #[test]
    fn clear_and_default() {
        let _k = keys();
        let id = "file.newTab";
        let was = crate::shortcuts::with(|s| s.key(id));
        clear(id);
        assert!(crate::shortcuts::with(|s| s.key(id)).is_none());
        put_back(id);
        assert_eq!(crate::shortcuts::with(|s| s.key(id)), was);
        assert!(!crate::shortcuts::with(|s| s.is_changed(id)));
    }

    /// The launcher's own key is recorded in a box of its own, and kept
    /// as the pref's text (hot_key.rs reads it back).
    #[test]
    fn the_launcher_key_is_recorded_too() {
        let _k = keys();
        assert!(
            pressed(LAUNCHER_KEY, "j", false, false, false)
                .unwrap()
                .contains("Add Ctrl, Alt or Shift")
        );
        let said = pressed(LAUNCHER_KEY, " ", false, false, true).unwrap();
        assert!(said.contains("Shift+Space"), "{said}");
        assert_eq!(crate::prefs::with(|p| p.launcher_key()), "Shift+Space");
        assert_eq!(
            crate::hot_key::from_text(&crate::prefs::with(|p| p.launcher_key())).map(|c| c.key),
            Some("space".to_string())
        );
        clear(LAUNCHER_KEY);
        assert_eq!(crate::prefs::with(|p| p.launcher_key()), "");
    }

    /// Every menu with a command of its own is a card, and each row has a
    /// key box.
    #[test]
    fn the_card_holds_every_menu() {
        let _k = keys();
        let html = html();
        assert!(html.contains("New Tab"));
        assert!(html.contains(r#"data-shortcut="file.newTab""#));
        assert!(html.contains("Tab 1 to 9"));
        for s in [Section::File, Section::View, Section::Tabs] {
            assert!(html.contains(s.title()), "{}", s.title());
        }
    }
}
