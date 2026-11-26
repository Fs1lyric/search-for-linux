//! Upstream's keys (KeyCombo, written ⌃⌥⇧⌘) on a PC keyboard.
//!
//! The Mac has four modifiers and a PC browser uses three, so the menus'
//! keys are moved as Linux browsers have them:
//!
//! - ⌘ is Ctrl, ⌥ is Alt, ⇧ is Shift.
//! - ⌃ is Ctrl too where ⌘ isn't held, and the key is Tab: ⌃Tab is Ctrl+Tab,
//!   as in every browser here.
//! - ⌃ anywhere else is Ctrl+Alt (⌃1 for Space 1 is Ctrl+Alt+1), since Ctrl
//!   alone is ⌘'s and Super belongs to the window manager.
//!
//! What upstream writes in its words ("⇧⌘J") is said the same way here
//! ("Ctrl+Shift+J") by `said`, so a text keeps upstream's wording.

use crate::shortcuts::KeyCombo;

/// The modifiers a combo is pressed with here.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub struct Held {
    pub ctrl: bool,
    pub alt: bool,
    pub shift: bool,
}

pub fn held(combo: &KeyCombo) -> Held {
    let control_is_ctrl = combo.key == "tab" && !combo.command;
    Held {
        ctrl: combo.command || combo.control,
        alt: combo.option || (combo.control && !control_is_ctrl),
        shift: combo.shift,
    }
}

/// Keys every Linux browser takes beside the menus' own, by window action:
/// F5 and F6, Alt+arrows for back and forward, Ctrl+Page Up/Down and
/// Ctrl+Shift+Tab through the tabs, F12 for the inspector.
pub const EXTRA: &[(&str, &[&str])] = &[
    ("open-address", &["<Alt>d", "F6"]),
    ("back", &["<Alt>Left"]),
    ("forward", &["<Alt>Right"]),
    ("reload", &["F5"]),
    ("next-tab", &["<Control>Page_Down"]),
    (
        "previous-tab",
        &[
            "<Control>Page_Up",
            "<Control><Shift>Tab",
            "<Control><Shift>ISO_Left_Tab",
        ],
    ),
    ("inspect", &["F12"]),
];

/// GTK's name for a key (gdk keysym names).
fn keysym(key: &str) -> Vec<&'static str> {
    let one = |s: &'static str| vec![s];
    match key {
        "+" => vec!["plus", "equal"],
        "-" => one("minus"),
        "," => one("comma"),
        "." => one("period"),
        "[" => one("bracketleft"),
        "]" => one("bracketright"),
        "`" => one("grave"),
        ";" => one("semicolon"),
        "'" => one("apostrophe"),
        "/" => one("slash"),
        "\\" => one("backslash"),
        "left" => one("Left"),
        "right" => one("Right"),
        "up" => one("Up"),
        "down" => one("Down"),
        "return" => vec!["Return", "KP_Enter"],
        // The Mac's delete is the PC's Backspace.
        "delete" => one("BackSpace"),
        "space" => one("space"),
        "tab" => one("Tab"),
        "escape" => one("Escape"),
        _ => vec![],
    }
}

/// The accelerators GTK takes for a combo: "<Control><Shift>j".
pub fn accels(combo: &KeyCombo) -> Vec<String> {
    let h = held(combo);
    let mods = format!(
        "{}{}{}",
        if h.ctrl { "<Control>" } else { "" },
        if h.alt { "<Alt>" } else { "" },
        if h.shift { "<Shift>" } else { "" }
    );
    let mut names: Vec<String> = keysym(&combo.key).into_iter().map(String::from).collect();
    if names.is_empty() {
        if combo.key.len() > 1 && combo.key.starts_with('f') {
            names.push(combo.key.to_uppercase());
        } else {
            names.push(combo.key.clone());
        }
    }
    let mut out: Vec<String> = names.iter().map(|n| format!("{mods}{n}")).collect();
    // Shift+Tab arrives as ISO_Left_Tab.
    if combo.key == "tab" && h.shift {
        out.push(format!("{mods}ISO_Left_Tab"));
    }
    out
}

fn key_word(key: &str) -> String {
    match key {
        "left" => "Left".into(),
        "right" => "Right".into(),
        "up" => "Up".into(),
        "down" => "Down".into(),
        "return" | "↩" => "Enter".into(),
        "delete" | "⌫" => "Backspace".into(),
        "space" | "Space" => "Space".into(),
        "tab" | "⇥" => "Tab".into(),
        "escape" | "⎋" => "Esc".into(),
        "←" => "Left".into(),
        "→" => "Right".into(),
        "↑" => "Up".into(),
        "↓" => "Down".into(),
        k => k.to_uppercase(),
    }
}

/// A combo as this keyboard says it: "Ctrl+Shift+J".
pub fn display(combo: &KeyCombo) -> String {
    let h = held(combo);
    let mut s = String::new();
    if h.ctrl {
        s += "Ctrl+";
    }
    if h.alt {
        s += "Alt+";
    }
    if h.shift {
        s += "Shift+";
    }
    s + &key_word(&combo.key)
}

/// Upstream's words with every key in them said as it is pressed here:
/// "Downloads   ⇧⌘J" → "Downloads   Ctrl+Shift+J", "⌘1–⌘9" → "Ctrl+1–Ctrl+9".
pub fn said(text: &str) -> String {
    let mods = |c: char| "⌃⌥⇧⌘".contains(c);
    let chars: Vec<char> = text.chars().collect();
    let mut out = String::new();
    let mut i = 0;
    while i < chars.len() {
        if !mods(chars[i]) {
            out.push(chars[i]);
            i += 1;
            continue;
        }
        let mut combo = KeyCombo::new("", false, false, false, false);
        while i < chars.len() && mods(chars[i]) {
            match chars[i] {
                '⌃' => combo.control = true,
                '⌥' => combo.option = true,
                '⇧' => combo.shift = true,
                _ => combo.command = true,
            }
            i += 1;
        }
        let rest: String = chars[i..].iter().collect();
        let key = if rest.starts_with("Space") {
            i += 5;
            "space".to_string()
        } else if let Some(&c) = chars.get(i) {
            i += 1;
            match c {
                '←' => "left".into(),
                '→' => "right".into(),
                '↑' => "up".into(),
                '↓' => "down".into(),
                '↩' => "return".into(),
                '⌫' => "delete".into(),
                '⇥' => "tab".into(),
                '⎋' => "escape".into(),
                c => c.to_lowercase().to_string(),
            }
        } else {
            String::new()
        };
        combo.key = key;
        out += &display(&combo);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mac_keys_move_to_the_pc_keyboard() {
        assert_eq!(display(&KeyCombo::cmd("j").shift()), "Ctrl+Shift+J");
        assert_eq!(
            display(&KeyCombo::new("1", false, false, false, true)),
            "Ctrl+Alt+1"
        );
        assert_eq!(
            display(&KeyCombo::new("tab", false, false, false, true)),
            "Ctrl+Tab"
        );
        assert_eq!(display(&KeyCombo::cmd("l").option()), "Ctrl+Alt+L");
        assert_eq!(
            accels(&KeyCombo::cmd("+")),
            vec!["<Control>plus", "<Control>equal"]
        );
        assert_eq!(
            accels(&KeyCombo::cmd("delete").shift()),
            vec!["<Control><Shift>BackSpace"]
        );
        assert_eq!(
            accels(&KeyCombo::new("tab", false, true, false, true)),
            vec!["<Control><Shift>Tab", "<Control><Shift>ISO_Left_Tab"]
        );
    }

    #[test]
    fn upstream_words_say_the_keys_pressed_here() {
        assert_eq!(said("Downloads   ⇧⌘J"), "Downloads   Ctrl+Shift+J");
        assert_eq!(said("⌘1–⌘9"), "Ctrl+1–Ctrl+9");
        assert_eq!(said("⌃Space"), "Ctrl+Alt+Space");
        assert_eq!(said("no keys here"), "no keys here");
    }
}
