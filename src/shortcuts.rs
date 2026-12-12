//! Port of Shortcuts.swift.
//!
//! Your own keys for the menu commands (Settings › Shortcuts). Only what you
//! change is kept, on top of the keys the menus already have, so a browser
//! nobody has customised behaves exactly as it always did — and a default
//! that changes later still reaches everyone who never touched it.
//!
//! Keys are kept as upstream has them (⌘, ⌥, ⇧, ⌃) and in the same
//! settings; src/platform/keys.rs says how each is pressed on a PC keyboard.
//! Not here yet: the extension half (#189, B13), the SwiftUI view helpers
//! (`shortcut`, `shortcutHelp`: GTK reads `tip` instead), and reading an
//! NSEvent (GTK hands the window its accelerators).

use crate::store;
use serde::{Deserialize, Serialize};
use std::cell::RefCell;
use std::collections::HashMap;

/// A key and the modifiers held with it.
#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct KeyCombo {
    /// A lowercased character, or the name of a key that has none:
    /// left, right, up, down, return, delete, space, f1…f12.
    pub key: String,
    #[serde(default)]
    pub command: bool,
    #[serde(default)]
    pub shift: bool,
    #[serde(default)]
    pub option: bool,
    #[serde(default)]
    pub control: bool,
}

impl KeyCombo {
    pub fn new(key: &str, command: bool, shift: bool, option: bool, control: bool) -> Self {
        // ⌘+ is ⇧⌘= on some keyboards and a key of its own on others; both
        // mean the same thing, so both are kept as "+" with nothing about ⇧.
        let plus = key == "=" || key == "+";
        KeyCombo {
            key: if plus { "+".into() } else { key.to_lowercase() },
            shift: if plus { false } else { shift },
            command,
            option,
            control,
        }
    }

    /// `KeyCombo("t")`: the key with ⌘, as upstream's init defaults.
    pub fn cmd(key: &str) -> Self {
        Self::new(key, true, false, false, false)
    }
    /// The key with ⌃ and not ⌘: `KeyCombo(k, command: false, control: true)`.
    pub fn ctl(key: &str) -> Self {
        Self::new(key, false, false, false, true)
    }
    pub fn shift(self) -> Self {
        let k = self.key.clone();
        Self::new(&k, self.command, true, self.option, self.control)
    }
    pub fn option(mut self) -> Self {
        self.option = true;
        self
    }
    pub fn control(mut self) -> Self {
        self.control = true;
        self
    }

    /// As a menu shows it: ⌃⌥⇧⌘ then the key.
    pub fn display(&self) -> String {
        let symbol = match self.key.as_str() {
            "left" => "←".to_string(),
            "right" => "→".into(),
            "up" => "↑".into(),
            "down" => "↓".into(),
            "return" => "↩".into(),
            "delete" => "⌫".into(),
            "space" => "Space".into(),
            "tab" => "⇥".into(),
            "escape" => "⎋".into(),
            k => k.to_uppercase(),
        };
        format!(
            "{}{}{}{}{symbol}",
            if self.control { "⌃" } else { "" },
            if self.option { "⌥" } else { "" },
            if self.shift { "⇧" } else { "" },
            if self.command { "⌘" } else { "" },
        )
    }

    /// `combo` pressed against the switcher's `key`: nil when it isn't that
    /// key, true when it is with ⇧ added (back through the switcher).
    pub fn recent_switch(combo: &KeyCombo, key: Option<&KeyCombo>) -> Option<bool> {
        let key = key?;
        if combo == key {
            return Some(false);
        }
        let mut unshifted = combo.clone();
        unshifted.shift = false;
        if combo.shift && !key.shift && &unshifted == key {
            Some(true)
        } else {
            None
        }
    }

    fn is_function_key(&self) -> bool {
        self.key.len() > 1 && self.key.starts_with('f') && self.key[1..].parse::<i32>().is_ok()
    }

    /// A key alone, or with only ⇧, is typing — never a shortcut.
    pub fn is_usable(&self) -> bool {
        self.command || self.option || self.control || self.is_function_key()
    }

    /// A key the text system uses to move or select, so a command bound to
    /// it stands aside while the caret is in a field. ⌘ and an arrow is the
    /// line or the document; ⌥ and an arrow is a word or a paragraph; ⇧
    /// selects. A letter shortcut is not one of these: ⌘T and ⌘W stay the
    /// browser's while you type.
    pub fn moves_caret(&self) -> bool {
        let arrow = matches!(self.key.as_str(), "left" | "right" | "up" | "down");
        if !arrow || self.control {
            return false;
        }
        (self.command && !self.option) || (self.option && !self.command)
    }

    /// macOS's own, the ones every text field relies on, and the ones Search
    /// keeps for itself: ⌘1–⌘9 for tabs, Tab alone, with ⇧ or with ⌘, and
    /// Escape with anything. Not ours to give, and so never taken from the
    /// Mac. Tab with ⌃ or ⌥ is a key like another: ⌃Tab is the recent-tabs
    /// switcher's until it is given to something else, as in Arc.
    pub fn is_reserved(combo: &KeyCombo) -> bool {
        let k = KeyCombo::cmd;
        let system = [
            k("q"),
            k("q").option(),
            k("q").control(),
            k("q").shift(),
            k("q").shift().option(),
            k("h"),
            k("h").option(),
            k("m"),
            k("m").option(),
            k("c"),
            k("v"),
            k("x"),
            k("a"),
            k("z"),
            k("z").shift(),
            k("`"),
            k("`").shift(),
            k("f").control(),
            k("space"),
            KeyCombo::ctl("space"),
            k("space").option(),
            KeyCombo::new("space", false, false, true, true),
        ];
        if system.contains(combo) || combo.key == "escape" {
            return true;
        }
        if combo.key == "tab" && (combo.command || !(combo.control || combo.option)) {
            return true;
        }
        combo.is_tab_number()
    }

    /// ⌘1–⌘9 switch spaces and ⌃1–⌃9 pick tabs, the two swapped as in Arc
    /// (Settings › Spaces & Pins). Only while spaces are on: without them
    /// ⌘1–⌘9 are the tabs', as always. Read from the settings each time, so
    /// the switch, the bench and `defaults write` all count at once.
    pub fn spaces_on_command() -> bool {
        let s = store::settings();
        s.bool("spaces") && s.bool(crate::prefs::SPACES_ON_COMMAND_KEY)
    }

    /// Whether the tabs' numbers should show: their modifier held, alone
    /// or with others, as ⌘ always was. `command`/`control` as held.
    pub fn holds_tab_numbers(command: bool, control: bool) -> bool {
        if Self::spaces_on_command() {
            control
        } else {
            command
        }
    }

    /// The tab numbers as menus write them: "⌘1–⌘9", or "⌃1–⌃9".
    pub fn tab_numbers() -> &'static str {
        if Self::spaces_on_command() {
            "⌃1–⌃9"
        } else {
            "⌘1–⌘9"
        }
    }

    /// The key that picks the Nth tab: ⌘N, or ⌃N with spaces on ⌘.
    pub fn tab_number(number: u32) -> KeyCombo {
        let on = Self::spaces_on_command();
        KeyCombo::new(&number.to_string(), !on, false, false, on)
    }

    /// One of the keys that pick a tab by its place, kept for that.
    pub fn is_tab_number(&self) -> bool {
        let b = self.key.as_bytes();
        if b.len() != 1 || !(b'1'..=b'9').contains(&b[0]) || self.option || self.shift {
            return false;
        }
        *self == KeyCombo::tab_number((b[0] - b'0') as u32)
    }

    /// Keys an extension never has, wherever Search's own commands are:
    /// closing, and opening a tab or a window, as Chrome keeps them.
    pub fn is_browser_only(combo: &KeyCombo) -> bool {
        let k = KeyCombo::cmd;
        [
            k("w"),
            k("w").shift(),
            k("w").option(),
            k("t"),
            k("t").shift(),
            k("n"),
            k("n").shift(),
        ]
        .contains(combo)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Section {
    App,
    File,
    Edit,
    View,
    Tabs,
    Spaces,
    Profiles,
    Bookmarks,
    History,
}

impl Section {
    pub fn title(self) -> &'static str {
        match self {
            Section::App => "Search",
            Section::File => "File",
            Section::Edit => "Edit",
            Section::View => "View",
            Section::Tabs => "Tabs",
            Section::Spaces => "Spaces",
            Section::Profiles => "Profiles",
            Section::Bookmarks => "Bookmarks",
            Section::History => "History",
        }
    }
}

/// What a command does. Upstream's is a closure on the Browser; here most
/// are the window's own action ("win.<name>"), which already does it.
#[derive(Clone, Copy)]
pub enum Run {
    /// The window's action of that name.
    Action(&'static str),
    /// The window's action of that name, on the tab in front (by its id).
    OnTab(&'static str),
    Do(fn(&crate::browser::Browser)),
    /// What it does isn't ported yet.
    NotYet,
}

/// A menu command, and the key it has unless you give it another.
#[derive(Clone)]
pub struct Command {
    pub id: String,
    pub title: String,
    pub section: Section,
    /// The key as the menus first had it, before ⌘1–⌘9 went to the spaces.
    pub base_key: Option<KeyCombo>,
    pub run: Run,
}

/// The recent-tabs switcher's id (⌃Tab unless changed).
pub const RECENT_TABS: &str = "tabs.recent";
/// Split View's commands: with it off, not listed, and their keys go on
/// to the page.
pub const SPLIT: &[&str] = &[
    "tabs.split",
    "tabs.focusLeftPane",
    "tabs.focusRightPane",
    "tabs.focusOtherPane",
    "tabs.swapSplit",
    "tabs.separateSplit",
];
/// The AI add-on's: with it off, not listed.
pub const AI: &[&str] = &["view.summarize", "view.ask"];
/// Dark pages': with them off, not listed, and their keys go on to the page.
pub const DUSK: &[&str] = &["view.dusk", "view.duskPause"];
/// The archive's: with tabs never closing by themselves, not listed.
pub const ARCHIVE: &[&str] = &["history.archive"];
/// Capture…: with Capture pages off, not listed.
pub const CAPTURE: &[&str] = &["view.capture"];
/// Edit Site Style…: with Your own style for a site off, not listed.
pub const STYLES: &[&str] = &["view.style"];

impl Command {
    fn new(id: &str, title: &str, section: Section, key: Option<KeyCombo>, run: Run) -> Self {
        Command {
            id: id.into(),
            title: title.into(),
            section,
            base_key: key,
            run,
        }
    }

    /// Its key unless you give it another: a space's ⌃N is ⌘N while
    /// ⌘1–⌘9 switch spaces (KeyCombo.spacesOnCommand).
    pub fn default_key(&self) -> Option<KeyCombo> {
        match &self.base_key {
            Some(key)
                if self.section == Section::Spaces
                    && key.control
                    && KeyCombo::spaces_on_command() =>
            {
                let mut key = key.clone();
                key.control = false;
                key.command = true;
                Some(key)
            }
            k => k.clone(),
        }
    }

    pub fn named(id: &str) -> Option<&'static Command> {
        all().iter().find(|c| c.id == id)
    }

    /// Whether this port can run it yet.
    pub fn runs(&self) -> bool {
        !matches!(self.run, Run::NotYet)
    }

    /// Run it in the window `from` is in.
    pub fn run(
        &self,
        browser: &crate::browser::Browser,
        from: &impl gtk::prelude::IsA<gtk::Widget>,
    ) {
        use gtk::prelude::*;
        match self.run {
            Run::Action(name) => {
                let _ = from.activate_action(&format!("win.{name}"), None);
            }
            Run::OnTab(name) => {
                if let Some(t) = browser.active() {
                    let _ = from.activate_action(&format!("win.{name}"), Some(&t.id.to_variant()));
                }
            }
            Run::Do(f) => f(browser),
            Run::NotYet => {}
        }
    }
}

/// The same commands, keys and order as the menus (see App.swift).
pub fn all() -> &'static [Command] {
    use Run::*;
    use Section as S;
    static ALL: std::sync::OnceLock<Vec<Command>> = std::sync::OnceLock::new();
    ALL.get_or_init(|| {
        let k = |s: &str| Some(KeyCombo::cmd(s));
        let c = Command::new;
        let mut all = vec![
            c(
                "app.settings",
                "Settings…",
                S::App,
                k(","),
                Action("settings"),
            ),
            c("app.welcome", "Welcome…", S::App, None, Action("welcome")),
            c(
                "app.passwords",
                "Passwords…",
                S::App,
                Some(KeyCombo::cmd("l").option()),
                Action("passwords"),
            ),
            c(
                "file.newWindow",
                "New Window",
                S::File,
                k("n"),
                Action("new-window"),
            ),
            c("file.newTab", "New Tab", S::File, k("t"), Action("new-tab")),
            c(
                "file.newPrivateTab",
                "New Private Tab",
                S::File,
                Some(KeyCombo::cmd("n").shift()),
                Action("new-private-tab"),
            ),
            c(
                "file.reopen",
                "Reopen Closed Tab",
                S::File,
                Some(KeyCombo::cmd("t").shift()),
                Action("reopen"),
            ),
            c(
                "file.openAddress",
                "Open Address…",
                S::File,
                k("l"),
                Action("open-address"),
            ),
            c(
                "file.openFile",
                "Open File…",
                S::File,
                k("o"),
                Action("open-file"),
            ),
            c(
                "file.closeTab",
                "Close Tab",
                S::File,
                k("w"),
                Action("close-tab"),
            ),
            c(
                "file.closeWindow",
                "Close Window",
                S::File,
                Some(KeyCombo::cmd("w").shift()),
                NotYet,
            ),
            c(
                "file.import",
                "Bring Things Over…",
                S::File,
                None,
                Action("import"),
            ),
            c(
                "file.exportSpaces",
                "Export Spaces…",
                S::File,
                None,
                Action("export-spaces"),
            ),
            c("file.share", "Share…", S::File, None, NotYet),
            c(
                "file.savePage",
                "Save Page As…",
                S::File,
                None,
                Action("save-page"),
            ),
            c(
                "file.exportPDF",
                "Export as PDF…",
                S::File,
                None,
                Action("export-pdf"),
            ),
            c("file.print", "Print…", S::File, k("p"), Action("print")),
            // A coding agent connected (AgentControl): Stop from the keyboard.
            c(
                "file.stopAgent",
                "Stop Agent",
                S::File,
                Some(KeyCombo::cmd(".").option().control()),
                NotYet,
            ),
            c(
                "edit.pasteMatchStyle",
                "Paste and Match Style",
                S::Edit,
                Some(KeyCombo::cmd("v").shift().option()),
                Action("paste-match-style"),
            ),
            c(
                "edit.find",
                "Find on Page…",
                S::Edit,
                k("f"),
                Action("find"),
            ),
            c(
                "edit.findNext",
                "Find Next",
                S::Edit,
                k("g"),
                Action("find-next"),
            ),
            c(
                "edit.findPrevious",
                "Find Previous",
                S::Edit,
                Some(KeyCombo::cmd("g").shift()),
                Action("find-previous"),
            ),
            c(
                "edit.copyCleanLink",
                "Copy Clean Link",
                S::Edit,
                Some(KeyCombo::cmd("c").shift().option()),
                Action("copy-clean-link"),
            ),
            c(
                "view.sidebar",
                "Show Tabs in Sidebar",
                S::View,
                Some(KeyCombo::cmd("s").shift()),
                Action("sidebar-layout"),
            ),
            c(
                "view.fold",
                "Hide Sidebar or Tab Bar",
                S::View,
                k("s"),
                Action("toggle-sidebar"),
            ),
            // Every tab group of the space at once, as Arc's folders (⌥⌘[ and ⌥⌘],
            // beside ⌘[ and ⌘], which go back and forward).
            c(
                "view.foldGroups",
                "Fold All Groups",
                S::View,
                Some(KeyCombo::cmd("[").option()),
                Do(|b| b.fold_all_groups(true)),
            ),
            c(
                "view.unfoldGroups",
                "Unfold All Groups",
                S::View,
                Some(KeyCombo::cmd("]").option()),
                Do(|b| b.fold_all_groups(false)),
            ),
            c(
                "view.reload",
                "Reload Page",
                S::View,
                k("r"),
                Action("reload"),
            ),
            c(
                "view.reloadOrigin",
                "Reload Page From Origin",
                S::View,
                Some(KeyCombo::cmd("r").option()),
                Action("reload-hard"),
            ),
            c(
                "view.reader",
                "Reading Mode",
                S::View,
                Some(KeyCombo::cmd("r").shift()),
                Action("reader"),
            ),
            c(
                "view.float",
                "Float Video",
                S::View,
                Some(KeyCombo::cmd("p").shift()),
                Action("float"),
            ),
            c(
                "view.sitePanel",
                "Show Side Panel",
                S::View,
                None,
                Do(|b| b.toggle_site_panel()),
            ),
            c(
                "view.dusk",
                "Darken This Site",
                S::View,
                Some(KeyCombo::cmd("d").shift()),
                Action("dusk"),
            ),
            c(
                "view.duskPause",
                "Pause Darkening",
                S::View,
                Some(KeyCombo::cmd("d").shift().option()),
                Action("dusk-pause"),
            ),
            c("view.summarize", "Summarize Page", S::View, None, NotYet),
            c("view.ask", "Ask About This Page…", S::View, None, NotYet),
            // No key until you give one: Arc's ⇧⌘2 is a shifted digit, which
            // the menus read as a different character on many keyboards.
            c("view.capture", "Capture…", S::View, None, Action("capture")),
            c(
                "view.hide",
                "Hide Elements…",
                S::View,
                Some(KeyCombo::cmd("h").shift()),
                Action("hide"),
            ),
            c(
                "view.hidden",
                "Hidden on This Site…",
                S::View,
                Some(KeyCombo::cmd("u").shift()),
                Action("hidden"),
            ),
            c(
                "view.style",
                "Edit Site Style…",
                S::View,
                None,
                Action("style"),
            ),
            c("view.zoomIn", "Zoom In", S::View, k("+"), Action("zoom-in")),
            c(
                "view.zoomOut",
                "Zoom Out",
                S::View,
                k("-"),
                Action("zoom-out"),
            ),
            c(
                "view.actualSize",
                "Actual Size",
                S::View,
                k("0"),
                Action("zoom-reset"),
            ),
            c(
                "view.inspector",
                "Web Inspector",
                S::View,
                Some(KeyCombo::cmd("i").option()),
                Action("inspect"),
            ),
            c(
                "view.console",
                "JavaScript Console",
                S::View,
                Some(KeyCombo::cmd("j").option()),
                Action("console"),
            ),
            c(
                "view.inspect",
                "Inspect Element",
                S::View,
                Some(KeyCombo::cmd("c").option()),
                Action("inspect-element"),
            ),
            // Not ⌃D, Cra's: in a page's text field that deletes forward.
            c(
                "view.developerMode",
                "Developer Mode",
                S::View,
                Some(KeyCombo::cmd("i").shift().option()),
                Action("developer-mode"),
            ),
            c("tabs.back", "Back", S::Tabs, k("["), Action("back")),
            c(
                "tabs.forward",
                "Forward",
                S::Tabs,
                k("]"),
                Action("forward"),
            ),
            c(
                "tabs.next",
                "Next Tab",
                S::Tabs,
                Some(KeyCombo::cmd("]").shift()),
                Action("next-tab"),
            ),
            // ⌃Tab's switcher, most recently used first, on a key of your own
            // (Arc lets you move it): TabSwitcher.swift.
            c(
                RECENT_TABS,
                "Switch to Recent Tab",
                S::Tabs,
                Some(KeyCombo::ctl("tab")),
                Action("recent-tab"),
            ),
            c(
                "tabs.previous",
                "Previous Tab",
                S::Tabs,
                Some(KeyCombo::cmd("[").shift()),
                Action("previous-tab"),
            ),
            c(
                "tabs.search",
                "Search Tabs…",
                S::Tabs,
                k("k"),
                Action("search-tabs"),
            ),
            // ⌥⌘N, Chrome's on the Mac.
            c(
                "tabs.split",
                "Split Current Page",
                S::Tabs,
                Some(KeyCombo::cmd("n").option()),
                Action("split"),
            ),
            c(
                "tabs.focusLeftPane",
                "Focus Left Page",
                S::Tabs,
                Some(KeyCombo::cmd("left").control()),
                Action("focus-left-pane"),
            ),
            c(
                "tabs.focusRightPane",
                "Focus Right Page",
                S::Tabs,
                Some(KeyCombo::cmd("right").control()),
                Action("focus-right-pane"),
            ),
            c(
                "tabs.focusOtherPane",
                "Focus Other Page",
                S::Tabs,
                None,
                Action("focus-other-pane"),
            ),
            c(
                "tabs.swapSplit",
                "Swap Pages",
                S::Tabs,
                None,
                Action("split-swap"),
            ),
            c(
                "tabs.separateSplit",
                "Separate Split Tabs",
                S::Tabs,
                None,
                Action("separate-split"),
            ),
            // No key until you give one: either unpins a pinned tab.
            c("tabs.pin", "Pin Tab", S::Tabs, None, Action("pin")),
            c("tabs.pinRow", "Pin Tab as Row", S::Tabs, None, NotYet),
            c(
                "tabs.rename",
                "Rename Tab",
                S::Tabs,
                None,
                OnTab("tab-rename"),
            ),
            c(
                "tabs.duplicate",
                "Duplicate Tab",
                S::Tabs,
                k("d"),
                Action("duplicate"),
            ),
            c(
                "tabs.copyAddress",
                "Copy Address",
                S::Tabs,
                Some(KeyCombo::cmd("c").shift()),
                Action("copy-address"),
            ),
            c(
                "tabs.copyMarkdown",
                "Copy as Markdown Link",
                S::Tabs,
                None,
                Action("copy-markdown-link"),
            ),
            c(
                "tabs.pasteAndGo",
                "Paste and Go",
                S::Tabs,
                Some(KeyCombo::cmd("v").shift()),
                Action("paste-and-go"),
            ),
            c(
                "tabs.closeOthers",
                "Close Other Tabs",
                S::Tabs,
                None,
                OnTab("tab-close-others"),
            ),
            c(
                "tabs.mute",
                "Stop Sound in Tab",
                S::Tabs,
                Some(KeyCombo::cmd("m").shift()),
                Action("mute"),
            ),
            c(
                "bookmarks.add",
                "Add This Page",
                S::Bookmarks,
                Some(KeyCombo::cmd("b").shift()),
                Action("bookmark"),
            ),
            c(
                "bookmarks.show",
                "Show Bookmarks…",
                S::Bookmarks,
                None,
                Action("bookmarks"),
            ),
            c(
                "bookmarks.bar",
                "Show Bookmarks Bar",
                S::Bookmarks,
                None,
                Do(|_| crate::prefs::with(|p| p.set_bookmarks_bar(!p.bookmarks_bar()))),
            ),
            c(
                "history.show",
                "Show History…",
                S::History,
                k("y"),
                Action("history"),
            ),
            c(
                "history.downloads",
                "Downloads…",
                S::History,
                Some(KeyCombo::cmd("j").shift()),
                Action("downloads"),
            ),
            c(
                "history.archive",
                "Archived Tabs…",
                S::History,
                None,
                Action("archive"),
            ),
            c(
                "history.clearData",
                "Clear Browsing Data…",
                S::History,
                Some(KeyCombo::cmd("delete").shift()),
                Action("clear-data"),
            ),
            c(
                "history.clear",
                "Clear History",
                S::History,
                None,
                Action("clear-history"),
            ),
        ];
        const SPACE_ACTIONS: [&str; 9] = [
            "space-1", "space-2", "space-3", "space-4", "space-5", "space-6", "space-7", "space-8",
            "space-9",
        ];
        for n in 1..=9 {
            all.push(c(
                &format!("spaces.{n}"),
                &format!("Space {n}"),
                S::Spaces,
                Some(KeyCombo::ctl(&n.to_string())),
                Action(SPACE_ACTIONS[n - 1]),
            ));
        }
        // As the swipe goes, and stopping at the ends as it does. No key
        // until you give one in Settings › Shortcuts (idea 761).
        all.push(c(
            "spaces.next",
            "Next Space",
            S::Spaces,
            None,
            Action("next-space"),
        ));
        all.push(c(
            "spaces.previous",
            "Previous Space",
            S::Spaces,
            None,
            Action("previous-space"),
        ));
        // Listed only once there are two profiles (#1437).
        all.push(c(
            "profiles.next",
            "Next Profile",
            S::Profiles,
            None,
            Action("next-profile"),
        ));
        all.push(c(
            "profiles.previous",
            "Previous Profile",
            S::Profiles,
            None,
            Action("previous-profile"),
        ));
        const PROFILE_ACTIONS: [&str; 9] = [
            "profile-1",
            "profile-2",
            "profile-3",
            "profile-4",
            "profile-5",
            "profile-6",
            "profile-7",
            "profile-8",
            "profile-9",
        ];
        for n in 1..=9 {
            all.push(c(
                &format!("profiles.{n}"),
                &format!("Profile {n}"),
                S::Profiles,
                None,
                Action(PROFILE_ACTIONS[n - 1]),
            ));
        }
        all
    })
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
struct Override {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    key: Option<KeyCombo>,
}

/// What you've changed, on top of the defaults: a new key, or none. One for
/// the app, whichever window the key is pressed in. Only Settings › Shortcuts
/// changes it: no page and no extension can.
pub struct ShortcutStore {
    changed: HashMap<String, Override>,
    /// A key is being typed into Settings; the app's own keys stand aside.
    pub recording: bool,
    watchers: Vec<Box<dyn Fn()>>,
}

thread_local! {
    static SHARED: RefCell<ShortcutStore> = RefCell::new(ShortcutStore::new());
}

/// `ShortcutStore.shared`.
pub fn with<R>(f: impl FnOnce(&mut ShortcutStore) -> R) -> R {
    SHARED.with(|s| f(&mut s.borrow_mut()))
}

impl ShortcutStore {
    pub fn new() -> Self {
        // Read with the same rules the Settings box keeps: a key that isn't
        // ours to give stays the Mac's, whatever the file says.
        let saved: HashMap<String, Override> =
            store::settings().get("shortcuts").unwrap_or_default();
        let changed = saved
            .into_iter()
            .filter(|(id, o)| {
                o.key.as_ref().is_none_or(|k| {
                    !KeyCombo::is_reserved(k)
                        && !(id.starts_with("ext:") && KeyCombo::is_browser_only(k))
                })
            })
            .collect();
        ShortcutStore {
            changed,
            recording: false,
            watchers: Vec::new(),
        }
    }

    /// Told after every change (`@Published`).
    pub fn watch(&mut self, f: impl Fn() + 'static) {
        self.watchers.push(Box::new(f));
    }

    pub fn key(&self, id: &str) -> Option<KeyCombo> {
        if let Some(o) = self.changed.get(id) {
            return o.key.clone();
        }
        self.default_key(id)
    }

    fn default_key(&self, id: &str) -> Option<KeyCombo> {
        if id.starts_with("ext:") {
            // Extensions' keys come with B13.
            return None;
        }
        Command::named(id).and_then(|c| c.default_key())
    }

    pub fn is_changed(&self, id: &str) -> bool {
        self.changed.contains_key(id)
    }

    /// Words that name a key, with each key moved in Settings › Shortcuts
    /// said as it is now: "⌘S keeps the tabs out" once the fold is on ⌥⌘S.
    /// Whole keys only, so ⇧⌘S is never read as ⌘S; a key taken away
    /// altogether is left as written.
    pub fn relabel(&self, text: &str) -> String {
        let swapped = KeyCombo::spaces_on_command();
        if (self.changed.is_empty() && !swapped) || !text.chars().any(|c| "⌃⌥⇧⌘".contains(c))
        {
            return text.to_string();
        }
        let mut moved: HashMap<String, String> = HashMap::new();
        // As written, a space is on ⌃N and a tab on ⌘N; with the two
        // swapped, each says where it is now.
        for command in all() {
            if !(self.changed.contains_key(&command.id)
                || (swapped && command.section == Section::Spaces))
            {
                continue;
            }
            let (Some(was), Some(now)) = (
                command.base_key.as_ref().map(|k| k.display()),
                self.key(&command.id).map(|k| k.display()),
            ) else {
                continue;
            };
            if now != was {
                moved.insert(was, now);
            }
        }
        if swapped {
            for n in 1..=9 {
                moved.insert(
                    KeyCombo::cmd(&n.to_string()).display(),
                    KeyCombo::tab_number(n).display(),
                );
            }
        }
        if moved.is_empty() {
            return text.to_string();
        }
        // A key as menus write it: its modifiers, then the key
        // ("[⌃⌥⇧⌘]+(?:Space|[^\s⌃⌥⇧⌘])").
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
            let start = i;
            while i < chars.len() && mods(chars[i]) {
                i += 1;
            }
            let rest: String = chars[i..].iter().collect();
            if rest.starts_with("Space") {
                i += 5;
            } else if i < chars.len() && !chars[i].is_whitespace() {
                i += 1;
            }
            let word: String = chars[start..i].iter().collect();
            out += moved.get(&word).map(String::as_str).unwrap_or(&word);
        }
        out
    }

    /// A press of the recent-tabs switcher's key, and whether it walks back.
    pub fn recent_switch(&self, combo: &KeyCombo) -> Option<bool> {
        KeyCombo::recent_switch(combo, self.key(RECENT_TABS).as_ref())
    }

    /// The modifiers its key is held with — ⌃ for ⌃Tab — which keep the
    /// switcher up until one is let go of: (⌘, ⌥, ⌃).
    pub fn recent_hold(&self) -> (bool, bool, bool) {
        match self.key(RECENT_TABS) {
            Some(k) => (k.command, k.option, k.control),
            None => (false, false, true),
        }
    }

    /// Whether the switcher's modifiers are all still down.
    pub fn recent_held(&self, command: bool, option: bool, control: bool) -> bool {
        let (c, o, t) = self.recent_hold();
        (!c || command) && (!o || option) && (!t || control)
    }

    pub fn any_changed(&self) -> bool {
        !self.changed.is_empty()
    }

    /// Changed commands, and Space keys which have no menu to handle their defaults.
    pub fn custom_command(&self, combo: &KeyCombo) -> Option<&'static Command> {
        all().iter().find(|c| {
            (self.changed.contains_key(&c.id) || c.section == Section::Spaces)
                && self.key(&c.id).as_ref() == Some(combo)
        })
    }

    /// A key an extension may not have: one of the Mac's, or one of
    /// Search's commands has as things stand.
    pub fn keeps_from_extensions(&self, combo: &KeyCombo) -> bool {
        KeyCombo::is_reserved(combo)
            || KeyCombo::is_browser_only(combo)
            || all()
                .iter()
                .any(|c| self.key(&c.id).as_ref() == Some(combo))
    }

    /// A key the menus had that no command has now: the page's again.
    pub fn is_freed(&self, combo: &KeyCombo) -> bool {
        all()
            .iter()
            .any(|c| c.default_key().as_ref() == Some(combo) && self.changed.contains_key(&c.id))
            && !all()
                .iter()
                .any(|c| self.key(&c.id).as_ref() == Some(combo))
    }

    /// The command already on `combo`, other than `id`.
    pub fn owner(&self, combo: &KeyCombo, except: &str) -> Option<(String, String)> {
        all()
            .iter()
            .find(|c| c.id != except && self.key(&c.id).as_ref() == Some(combo))
            .map(|c| (c.id.clone(), c.title.clone()))
    }

    /// `combo` for `id`, taken from whichever command had it.
    pub fn assign(&mut self, combo: KeyCombo, id: &str) {
        if let Some((other, _)) = self.owner(&combo, id) {
            self.set(None, &other);
        }
        self.set(Some(combo), id);
    }

    pub fn clear(&mut self, id: &str) {
        self.set(None, id);
    }

    pub fn reset(&mut self, id: &str) {
        match self.default_key(id) {
            Some(key) => self.assign(key, id),
            None => self.set(None, id),
        }
    }

    pub fn reset_all(&mut self) {
        self.changed.clear();
        self.save();
    }

    /// Only a difference from the default is kept.
    fn set(&mut self, combo: Option<KeyCombo>, id: &str) {
        if combo == self.default_key(id) {
            self.changed.remove(id);
        } else {
            self.changed.insert(id.to_string(), Override { key: combo });
        }
        self.save();
    }

    fn save(&self) {
        if self.changed.is_empty() {
            store::settings().remove("shortcuts");
        } else {
            store::settings().set_codable("shortcuts", &self.changed);
        }
        for w in &self.watchers {
            w();
        }
    }

    /// "Title   ⇧⌘J", or the title alone while the command has no key.
    pub fn tip(&self, title: &str, id: Option<&str>) -> String {
        match id.and_then(|id| self.key(id)) {
            Some(key) => format!("{title}   {}", key.display()),
            None => title.to_string(),
        }
    }

    /// The command's key as a menu shows it, or nil with none.
    pub fn display(&self, id: &str) -> Option<String> {
        self.key(id).map(|k| k.display())
    }
}

impl Default for ShortcutStore {
    fn default() -> Self {
        Self::new()
    }
}

/// Every command's key handed to GTK as it stands, so the window's keys
/// follow Settings › Shortcuts.
pub fn apply(app: &gtk::Application) {
    use gtk::prelude::*;
    with(|s| {
        for c in all() {
            let Run::Action(name) = c.run else { continue };
            let keys: Vec<String> = s
                .key(&c.id)
                .map(|k| crate::platform::keys::accels(&k))
                .unwrap_or_default();
            let action = format!("win.{name}");
            // Several commands share one action (the inspector's three): add.
            let mut have: Vec<String> = app
                .accels_for_action(&action)
                .iter()
                .map(|g| g.to_string())
                .collect();
            for k in keys {
                if !have.contains(&k) {
                    have.push(k);
                }
            }
            let refs: Vec<&str> = have.iter().map(String::as_str).collect();
            app.set_accels_for_action(&action, &refs);
        }
    });
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use std::sync::Mutex;

    /// The settings are one file for every test thread: tests that change
    /// "shortcuts" or the spaces' keys take turns.
    pub static KEYS: Mutex<()> = Mutex::new(());

    pub fn lock() -> std::sync::MutexGuard<'static, ()> {
        let g = KEYS.lock().unwrap_or_else(|e| e.into_inner());
        store::settings().remove("shortcuts");
        g
    }

    fn ctl(k: &str) -> KeyCombo {
        KeyCombo::ctl(k)
    }

    /// A button's tooltip says its command's key as it stands (shortcutHelp):
    /// the default, then the one you gave it, then none once it's cleared.
    #[test]
    fn tooltips_follow_the_keys() {
        let _g = lock();
        let mut store = ShortcutStore::new();
        assert_eq!(
            store.tip("Downloads", Some("history.downloads")),
            "Downloads   ⇧⌘J"
        );
        assert_eq!(store.tip("Back", Some("tabs.back")), "Back   ⌘[");
        store.assign(KeyCombo::cmd("d").option(), "history.downloads");
        assert_eq!(
            store.tip("Downloads", Some("history.downloads")),
            "Downloads   ⌥⌘D"
        );
        store.clear("history.downloads");
        assert_eq!(
            store.tip("Downloads", Some("history.downloads")),
            "Downloads"
        );
        assert_eq!(store.display("history.downloads"), None);
        store.reset("history.downloads");
        assert_eq!(store.display("history.downloads").as_deref(), Some("⇧⌘J"));
        assert_eq!(store.tip("Bookmarks", None), "Bookmarks");
        store.reset_all();
    }

    #[test]
    fn space_keys_can_move_clear_reset_and_reload() {
        let _g = lock();
        let mut store = ShortcutStore::new();
        let original = ctl("1");
        let replacement = KeyCombo::cmd("1").option();
        assert_eq!(
            store.custom_command(&original).map(|c| c.id.as_str()),
            Some("spaces.1")
        );
        store.assign(replacement.clone(), "spaces.1");
        assert!(store.custom_command(&original).is_none());
        assert!(store.is_freed(&original));
        assert_eq!(
            ShortcutStore::new()
                .custom_command(&replacement)
                .map(|c| c.id.as_str()),
            Some("spaces.1")
        );
        store.clear("spaces.1");
        assert_eq!(store.key("spaces.1"), None);
        assert_eq!(ShortcutStore::new().key("spaces.1"), None);
        store.reset("spaces.1");
        assert_eq!(
            store.custom_command(&original).map(|c| c.id.as_str()),
            Some("spaces.1")
        );
        assert!(!store.any_changed());
    }

    /// ⌘1–⌘9 switch spaces and ⌃1–⌃9 pick tabs once the switch is on, as
    /// in Arc — only while spaces are on; a space's own key stays yours.
    #[test]
    fn spaces_on_command_swaps_the_number_keys() {
        let _g = lock();
        let settings = store::settings();
        let key = crate::prefs::SPACES_ON_COMMAND_KEY;
        let saved = (settings.object("spaces"), settings.object(key));
        let command3 = KeyCombo::cmd("3");
        let control3 = ctl("3");

        // Off: as always.
        settings.set("spaces", true);
        settings.set(key, false);
        assert!(!KeyCombo::spaces_on_command());
        assert!(KeyCombo::is_reserved(&command3));
        assert!(!KeyCombo::is_reserved(&control3));
        assert_eq!(
            ShortcutStore::new()
                .custom_command(&control3)
                .map(|c| c.id.as_str()),
            Some("spaces.3")
        );
        assert_eq!(KeyCombo::tab_numbers(), "⌘1–⌘9");
        assert!(KeyCombo::holds_tab_numbers(true, false));
        assert!(!KeyCombo::holds_tab_numbers(false, true));

        // The switch on, spaces off: nothing changes.
        settings.set("spaces", false);
        settings.set(key, true);
        assert!(!KeyCombo::spaces_on_command());
        assert_eq!(ShortcutStore::new().key("spaces.3"), Some(control3.clone()));

        // Both on: swapped.
        settings.set("spaces", true);
        assert!(KeyCombo::spaces_on_command());
        let mut store = ShortcutStore::new();
        assert_eq!(store.key("spaces.3"), Some(command3.clone()));
        assert_eq!(
            store.custom_command(&command3).map(|c| c.id.as_str()),
            Some("spaces.3")
        );
        assert!(store.custom_command(&control3).is_none());
        assert!(KeyCombo::is_reserved(&control3));
        assert!(!KeyCombo::is_reserved(&command3));
        assert!(control3.is_tab_number());
        assert!(!command3.is_tab_number());
        assert_eq!(KeyCombo::tab_number(9), ctl("9"));
        assert_eq!(KeyCombo::tab_numbers(), "⌃1–⌃9");
        assert!(KeyCombo::holds_tab_numbers(false, true));
        assert!(!KeyCombo::holds_tab_numbers(true, false));
        assert!(
            !store.any_changed(),
            "a swapped default is not a change of yours"
        );

        // Words written for the usual keys say where they are now.
        assert_eq!(
            store.relabel("Spaces, switched with ⌃1–⌃9"),
            "Spaces, switched with ⌘1–⌘9"
        );
        assert_eq!(
            store.relabel("Which tab each ⌘1–9 selects"),
            "Which tab each ⌃1–9 selects"
        );

        // A space's key you moved stays moved, and the default comes back ⌘N.
        let option3 = KeyCombo::cmd("3").option();
        store.assign(option3.clone(), "spaces.3");
        assert_eq!(ShortcutStore::new().key("spaces.3"), Some(option3));
        assert_eq!(store.relabel("⌃3"), "⌥⌘3");
        store.reset("spaces.3");
        assert_eq!(store.key("spaces.3"), Some(command3));
        assert!(!store.any_changed());

        // Off again: back to ⌃N, with nothing kept.
        settings.set(key, false);
        assert_eq!(ShortcutStore::new().key("spaces.3"), Some(control3));
        assert_eq!(store.relabel("⌃1–⌃9"), "⌃1–⌃9");

        let put = |k: &str, v: Option<serde_json::Value>| match v {
            Some(v) => settings.set(k, v),
            None => settings.remove(k),
        };
        put("spaces", saved.0);
        put(key, saved.1);
    }

    /// ⌃Tab's switcher on a key of its own, as Arc allows: ⇧ walks back,
    /// its modifiers hold it up, and ⌃Tab can go to another command.
    #[test]
    fn recent_tabs_switcher_can_be_rebound() {
        let _g = lock();
        let mut store = ShortcutStore::new();
        let control_tab = ctl("tab");
        let back = KeyCombo::new("tab", false, true, false, true);
        assert_eq!(store.key(RECENT_TABS), Some(control_tab.clone()));
        assert_eq!(
            KeyCombo::recent_switch(&control_tab, Some(&control_tab)),
            Some(false)
        );
        assert_eq!(
            KeyCombo::recent_switch(&back, Some(&control_tab)),
            Some(true)
        );
        assert_eq!(store.recent_hold(), (false, false, true));

        // Tab with ⌃ or ⌥ is a key to give; alone, with ⇧ or with ⌘ it isn't.
        assert!(!KeyCombo::is_reserved(&control_tab));
        assert!(!KeyCombo::is_reserved(&KeyCombo::new(
            "tab", false, false, true, false
        )));
        assert!(KeyCombo::is_reserved(&KeyCombo::new(
            "tab", false, false, false, false
        )));
        assert!(KeyCombo::is_reserved(&KeyCombo::new(
            "tab", false, true, false, false
        )));
        assert!(KeyCombo::is_reserved(&KeyCombo::cmd("tab")));

        let option_e = KeyCombo::new("e", false, false, true, false);
        store.assign(option_e.clone(), RECENT_TABS);
        assert_eq!(
            ShortcutStore::new().key(RECENT_TABS),
            Some(option_e.clone())
        );
        assert_eq!(
            KeyCombo::recent_switch(&option_e, Some(&option_e)),
            Some(false)
        );
        assert_eq!(
            KeyCombo::recent_switch(
                &KeyCombo::new("e", false, true, true, false),
                Some(&option_e)
            ),
            Some(true)
        );
        assert_eq!(KeyCombo::recent_switch(&control_tab, Some(&option_e)), None);
        assert_eq!(store.recent_hold(), (false, true, false));
        assert!(store.recent_held(false, true, false));
        assert!(!store.recent_held(false, false, true));
        // ⌃Tab, freed, goes to the page — or to the command it is given.
        assert!(store.is_freed(&control_tab));
        store.assign(control_tab.clone(), "tabs.next");
        assert_eq!(
            store.custom_command(&control_tab).map(|c| c.id.as_str()),
            Some("tabs.next")
        );
        assert_eq!(store.key(RECENT_TABS), Some(option_e));
        store.reset_all();
        assert_eq!(store.key(RECENT_TABS), Some(control_tab));
    }

    #[test]
    fn conflicts_with_space_keys_use_existing_reassignment_and_reset() {
        let _g = lock();
        let mut store = ShortcutStore::new();
        let original = ctl("2");
        assert!(!KeyCombo::is_reserved(&original));
        assert!(KeyCombo::is_reserved(&KeyCombo::cmd("2")));
        assert!(KeyCombo::is_reserved(&KeyCombo::cmd("c")));
        assert_eq!(
            store.owner(&original, "tabs.next").map(|o| o.0),
            Some("spaces.2".into())
        );
        store.assign(original.clone(), "tabs.next");
        assert_eq!(store.key("spaces.2"), None);
        assert_eq!(
            store.custom_command(&original).map(|c| c.id.as_str()),
            Some("tabs.next")
        );
        assert_eq!(
            ShortcutStore::new()
                .custom_command(&original)
                .map(|c| c.id.as_str()),
            Some("tabs.next")
        );
        store.reset("spaces.2");
        assert_eq!(
            store.custom_command(&original).map(|c| c.id.as_str()),
            Some("spaces.2")
        );
        assert_eq!(store.key("tabs.next"), None);
        assert_eq!(
            ShortcutStore::new()
                .custom_command(&original)
                .map(|c| c.id.as_str()),
            Some("spaces.2")
        );
        store.reset_all();
        assert_eq!(
            store.custom_command(&original).map(|c| c.id.as_str()),
            Some("spaces.2")
        );
        assert!(store::settings().object("shortcuts").is_none());
    }

    #[test]
    fn command_arrows_move_the_caret() {
        let k = KeyCombo::cmd;
        assert!(k("left").moves_caret());
        assert!(k("right").shift().moves_caret());
        assert!(k("up").moves_caret());
        assert!(k("down").shift().moves_caret());
        assert!(KeyCombo::new("left", false, false, true, false).moves_caret());
        assert!(KeyCombo::new("down", false, true, true, false).moves_caret());
        assert!(!k("left").control().moves_caret());
        assert!(!k("left").option().moves_caret());
        assert!(!k("[").moves_caret());
        assert!(!k("t").moves_caret());
        assert!(!k("delete").moves_caret());
    }
}
