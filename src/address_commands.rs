//! Port of AddressCommands.swift.
//!
//! The address field doubles as the most basic kind of command line: a
//! handful of words that mean "go here in the app" rather than "go here on
//! the web". Only the whole word runs on Return, so a search that starts
//! with one still searches; part of a word is just offered lower in the
//! list. On unless turned off (Settings › Spaces & Pins › Opening and
//! starting › Address bar commands), since 25 Nov 2026 (Drice): whoever
//! wants "settings" alone sent to their search engine turns it off.
//!
//! With it on, every menu command (Shortcuts.swift's Command) is offered
//! too, as in Arc's Command Bar, found by the words of its name, and every
//! Settings page by its name: under what was typed, so Return still goes
//! where it went, and run through the menu's own action.
//!
//! Here a command whose action isn't ported yet (shortcuts::Run::NotYet) is
//! not offered: a row that does nothing is worse than none.

use crate::browser::Browser;
use crate::settings::Page;
use crate::shortcuts::{self, Command, Section};
use crate::{address, fuzzy, prefs};

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum AddressCommand {
    Settings,
    NewTab,
    NewPrivateTab,
    NewSpace,
    Bookmarks,
    History,
    Downloads,
    Passwords,
    ToggleSidebar,
    /// A menu command, by its id in Command.all.
    Menu(String),
    /// A Settings page, opened on that page.
    Page(Page),
}

use AddressCommand as A;

/// The words, which run on Return when typed whole.
pub const ALL_CASES: [AddressCommand; 9] = [
    A::Settings,
    A::NewTab,
    A::NewPrivateTab,
    A::NewSpace,
    A::Bookmarks,
    A::History,
    A::Downloads,
    A::Passwords,
    A::ToggleSidebar,
];

/// Menu commands that make no sense from the field: it is already open,
/// there is nothing found to step through, or the key must be held.
const UNOFFERED: &[&str] = &[
    "file.openAddress",
    "edit.findNext",
    "edit.findPrevious",
    shortcuts::RECENT_TABS,
    "tabs.search",
];
/// Those the menu greys out without a web page in front.
const NEEDS_PAGE: &[&str] = &[
    "file.share",
    "file.savePage",
    "file.exportPDF",
    "file.print",
    "edit.copyCleanLink",
    "view.reader",
    "view.summarize",
    "view.ask",
    "tabs.duplicate",
    "tabs.copyAddress",
    "tabs.copyMarkdown",
    "bookmarks.add",
    "view.style",
    "view.developerMode",
];
/// More words for a few, the ones other browsers use.
fn also_called(id: &str) -> &'static str {
    match id {
        "view.reader" => "reader view",
        "tabs.mute" => "mute",
        "view.float" => "picture in picture pip",
        "view.inspector" => "devtools developer tools",
        "bookmarks.add" => "bookmark",
        "view.hide" => "zapper",
        "view.style" => "boost css",
        "view.developerMode" => "dev localhost cache inspector",
        _ => "",
    }
}

/// `localizedCapitalized`: each word's first letter upper case.
fn capitalized(s: &str) -> String {
    s.split(' ')
        .map(|w| {
            let mut c = w.chars();
            match c.next() {
                Some(f) => f.to_uppercase().collect::<String>() + c.as_str(),
                None => String::new(),
            }
        })
        .collect::<Vec<_>>()
        .join(" ")
}

impl AddressCommand {
    /// What you'd type to reach it. The first is what the list shows.
    pub fn aliases(&self) -> Vec<String> {
        let v = |a: &[&str]| a.iter().map(|s| s.to_string()).collect();
        match self {
            A::Settings => v(&["settings", "preferences"]),
            A::NewTab => v(&["new tab"]),
            A::NewPrivateTab => v(&["new private tab", "private tab"]),
            A::NewSpace => v(&["new space"]),
            A::Bookmarks => v(&["bookmarks"]),
            A::History => v(&["history"]),
            A::Downloads => v(&["downloads"]),
            A::Passwords => v(&["passwords"]),
            A::ToggleSidebar => v(&["toggle sidebar", "sidebar"]),
            A::Menu(id) => vec![
                Command::named(id)
                    .map(|c| c.title.clone())
                    .unwrap_or_else(|| id.clone()),
            ],
            A::Page(page) => vec![format!("{} Settings", page.title())],
        }
    }

    pub fn title(&self) -> String {
        match self {
            A::Menu(_) | A::Page(_) => self.aliases().remove(0),
            _ => capitalized(&self.aliases()[0]),
        }
    }

    /// The menu command that does the same, whose key the row shows.
    pub fn command_id(&self) -> Option<String> {
        let id = match self {
            A::Settings => "app.settings",
            A::NewTab => "file.newTab",
            A::NewPrivateTab => "file.newPrivateTab",
            A::Bookmarks => "bookmarks.show",
            A::History => "history.show",
            A::Downloads => "history.downloads",
            A::Passwords => "app.passwords",
            A::ToggleSidebar => "view.sidebar",
            A::Menu(id) => return Some(id.clone()),
            A::NewSpace | A::Page(_) => return None,
        };
        Some(id.to_string())
    }

    /// Its key as it stands, as the menu writes it: "⇧⌘N".
    pub fn key(&self) -> Option<String> {
        let id = self.command_id()?;
        shortcuts::with(|s| s.display(&id))
    }

    /// Some only mean something once the feature behind them is even on.
    pub fn available(&self, browser: &Browser) -> bool {
        match self {
            A::NewSpace => prefs::with(|p| p.uses_spaces()),
            A::Menu(id) => offers(id, browser),
            A::Page(page) => *page != Page::Ai || crate::settings::AI_SHIPPED,
            // Private tabs (Tab.shy, newShyTab) aren't ported yet.
            A::NewPrivateTab => false,
            _ => true,
        }
    }

    pub fn run(&self, browser: &Browser, from: &impl gtk::prelude::IsA<gtk::Widget>) {
        use gtk::prelude::*;
        let action = |name: &str| {
            let _ = from.activate_action(&format!("win.{name}"), None);
        };
        match self {
            A::Settings => action("settings"),
            A::NewTab => browser.new_tab(),
            A::NewPrivateTab => {}
            A::NewSpace => action("new-space"),
            A::Bookmarks => action("bookmarks"),
            A::History => action("history"),
            A::Downloads => action("downloads"),
            A::Passwords => action("passwords"),
            A::ToggleSidebar => action("sidebar-layout"),
            A::Menu(id) => {
                if let Some(c) = Command::named(id) {
                    c.run(browser, from)
                }
            }
            A::Page(page) => {
                browser.open(Some(&format!("search://settings/{}", page.raw())), false);
            }
        }
    }

    /// The command whose words are all that was typed, if any. Only the
    /// whole thing: a command must not take a search from anyone, so
    /// "settings for gmail" or "sett" still searches.
    pub fn matching(typed: &str, browser: &Browser) -> Option<AddressCommand> {
        let needle = typed.trim().to_lowercase();
        ALL_CASES
            .into_iter()
            .find(|c| c.available(browser) && c.aliases().contains(&needle))
    }

    /// A command that partly matches: "down", "dwn" or "downlaods" for
    /// Downloads. From three letters, and only offered, never run on Return.
    pub fn near(typed: &str, browser: &Browser) -> Option<AddressCommand> {
        let needle = typed.trim().to_lowercase();
        if needle.chars().count() < 3 || Self::matching(&needle, browser).is_some() {
            return None;
        }
        let letters = needle.as_bytes();
        let available: Vec<AddressCommand> = ALL_CASES
            .into_iter()
            .filter(|c| c.available(browser))
            .collect();
        // Closest match first, then the order above.
        let tests: [&dyn Fn(&str) -> bool; 3] = [
            &|a: &str| a.starts_with(&needle) || a.split(' ').any(|w| w.starts_with(&needle)),
            &|a: &str| a.split(' ').any(|w| fuzzy::abbreviates(&needle, w)),
            &|a: &str| fuzzy::nearly(letters, a),
        ];
        for test in tests {
            if let Some(found) = available
                .iter()
                .find(|c| c.aliases().iter().any(|a| test(a)))
            {
                return Some(found.clone());
            }
        }
        None
    }

    /// Menu commands and Settings pages every typed word begins a word of,
    /// in any order: "priv tab" for New Private Tab, "hide el" for Hide
    /// Elements…, "appear" for Appearance Settings. Those whose name starts
    /// with what was typed first, then the menus' order; never a command
    /// one of the words above already stands for. From three letters, and
    /// never for an address.
    pub fn listed(typed: &str, browser: &Browser, limit: usize) -> Vec<AddressCommand> {
        let needle = typed.trim().to_lowercase();
        if needle.chars().count() < 3 || address::url(&needle).is_some() {
            return vec![];
        }
        let asked: Vec<&str> = needle.split(' ').filter(|w| !w.is_empty()).collect();
        let taken: Vec<String> = [
            Self::matching(&needle, browser),
            Self::near(&needle, browser),
        ]
        .into_iter()
        .flatten()
        .filter_map(|c| c.command_id())
        .collect();
        let candidates = shortcuts::all()
            .iter()
            .map(|c| A::Menu(c.id.clone()))
            .chain(Page::ALL.into_iter().map(A::Page));
        let (mut first, mut rest) = (vec![], vec![]);
        for candidate in candidates {
            if candidate.command_id().is_some_and(|id| taken.contains(&id)) {
                continue;
            }
            let name = candidate.title().to_lowercase().replace('…', "");
            let extra = candidate
                .command_id()
                .map(|id| also_called(&id))
                .unwrap_or("");
            let both = format!("{name} {extra}");
            let words: Vec<&str> = both.split(' ').filter(|w| !w.is_empty()).collect();
            if !asked.iter().all(|t| words.iter().any(|w| w.starts_with(t)))
                || !candidate.available(browser)
            {
                continue;
            }
            if name.starts_with(&needle) {
                first.push(candidate)
            } else {
                rest.push(candidate)
            }
        }
        first.into_iter().chain(rest).take(limit).collect()
    }
}

/// A menu command, offered only where the menu has it, and enabled.
fn offers(id: &str, browser: &Browser) -> bool {
    let Some(command) = Command::named(id) else {
        return false;
    };
    if UNOFFERED.contains(&id) || !command.runs() {
        return false;
    }
    let active = browser.active();
    prefs::with(|p| {
        if command.section == Section::Spaces && !p.uses_spaces() {
            return false;
        }
        // Profiles (B04) aren't ported: never several.
        if command.section == Section::Profiles {
            return false;
        }
        // Split View is always on upstream (prefs.splitView, never written).
        if shortcuts::SPLIT.contains(&id) && id != "tabs.split" && browser.active_split().is_none()
        {
            return false;
        }
        if shortcuts::AI.contains(&id) && !p.ai() {
            return false;
        }
        if shortcuts::DUSK.contains(&id) && !p.darkens_pages() {
            return false;
        }
        if shortcuts::ARCHIVE.contains(&id) && p.tab_life() == prefs::TabLife::Never {
            return false;
        }
        if shortcuts::CAPTURE.contains(&id) && !p.captures_pages() {
            return false;
        }
        if shortcuts::STYLES.contains(&id)
            && (!p.sites_styles() || active.as_ref().is_some_and(|t| t.shy))
        {
            return false;
        }
        // prefs.sitesInPanel is always on upstream.
        if id == "tabs.pinRow" && !(p.lists_pins() && p.sidebar()) {
            return false;
        }
        // Tab groups (TabGroups.swift) aren't ported: nothing to fold.
        if id == "view.foldGroups" || id == "view.unfoldGroups" {
            return false;
        }
        if NEEDS_PAGE.contains(&id) && !active.as_ref().is_some_and(|t| t.is_web()) {
            return false;
        }
        true
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn browser() -> crate::browser::BrowserRef {
        Browser::new("test")
    }

    #[test]
    fn part_of_a_name_is_offered_but_never_takes_return() {
        let _g = crate::shortcuts::tests::lock();
        let b = browser();
        assert_eq!(
            AddressCommand::matching("downloads", &b),
            Some(A::Downloads)
        );
        assert_eq!(
            AddressCommand::near("downloads", &b),
            None,
            "a whole name is the command itself"
        );
        for typed in ["down", "dwn", "Downl", "downlaods", "dowloads"] {
            assert_eq!(
                AddressCommand::near(typed, &b),
                Some(A::Downloads),
                "{typed}"
            );
        }
        // Upstream: near("priv") is New Private Tab. Private tabs aren't
        // ported, so it isn't offered yet.
        assert_ne!(AddressCommand::near("priv", &b), Some(A::NewPrivateTab));
        assert_eq!(AddressCommand::near("setings", &b), Some(A::Settings));
        assert_eq!(AddressCommand::near("side", &b), Some(A::ToggleSidebar));
        assert_eq!(
            AddressCommand::near("do", &b),
            None,
            "two letters are any search"
        );
        assert_eq!(AddressCommand::near("weather", &b), None);
    }

    #[test]
    fn menu_commands_and_settings_pages_are_offered_under_the_rest() {
        let _g = crate::shortcuts::tests::lock();
        let b = browser();
        let first = |t: &str| AddressCommand::listed(t, &b, 4).into_iter().next();

        // By the words of the name, in any order, from their start.
        assert_eq!(first("hide el"), Some(A::Menu("view.hide".into())));
        assert_eq!(first("appear"), Some(A::Page(Page::Appearance)));
        assert_eq!(first("privacy"), Some(A::Page(Page::Privacy)));
        assert!(AddressCommand::listed("zoom", &b, 4).starts_with(&[
            A::Menu("view.zoomIn".into()),
            A::Menu("view.zoomOut".into())
        ]));
        assert_eq!(A::Menu("view.hide".into()).title(), "Hide Elements…");
        assert_eq!(
            A::Menu("view.hide".into()).key(),
            crate::shortcuts::with(|s| s.display("view.hide"))
        );
        assert_eq!(A::Page(Page::Privacy).title(), "Privacy Settings");
        // Upstream: "bar bookm" finds Show Bookmarks Bar, "priv tab" New
        // Private Tab. The bar's action is ported, private tabs aren't.
        assert_eq!(first("bar bookm"), Some(A::Menu("bookmarks.bar".into())));

        // Never an address, nor two letters, nor what a word above already is.
        assert!(AddressCommand::listed("reload.com", &b, 4).is_empty());
        assert!(AddressCommand::listed("zo", &b, 4).is_empty());
        assert!(
            !AddressCommand::listed("downloads", &b, 4)
                .contains(&A::Menu("history.downloads".into()))
        );
        assert!(
            !AddressCommand::listed("address", &b, 4).contains(&A::Menu("file.openAddress".into())),
            "the field is open"
        );

        // Hidden where the menu hides it: no pair, no page.
        assert!(AddressCommand::listed("split", &b, 4).contains(&A::Menu("tabs.split".into())));
        assert!(
            !AddressCommand::listed("swap pages", &b, 4)
                .contains(&A::Menu("tabs.swapSplit".into())),
            "no pair on screen"
        );
        let ai = prefs::with(|p| p.ai());
        prefs::with(|p| p.set_ai(false));
        assert!(AddressCommand::listed("summarize", &b, 4).is_empty());
        prefs::with(|p| p.set_ai(ai));
        assert!(b.active().is_none_or(|t| !t.is_web()));
        assert!(
            AddressCommand::listed("reader", &b, 4).is_empty(),
            "no page to read"
        );
    }
}
