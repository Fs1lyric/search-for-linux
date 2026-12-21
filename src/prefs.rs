//! Port of Prefs.swift.
//!
//! Every setting Search has, under upstream's own key and with upstream's
//! default. Upstream keeps each in an `@Published` property mirrored into
//! UserDefaults; here the settings store *is* the property: a getter reads
//! `store::settings()` (an in-memory map, cheap), a setter writes it and tells
//! whoever watches (`watch`), the way `objectWillChange` does.
//!
//! Settings whose types live in files not ported yet are kept as their raw
//! string and typed when that file lands.

use crate::design::Look;
use crate::store::{self, Settings};
use std::cell::RefCell;

// MARK: - Enums from Prefs.swift and the files that own them

macro_rules! raw_enum {
    ($(#[$m:meta])* $name:ident { $($case:ident = $raw:literal => $title:literal),+ $(,)? } default $def:ident) => {
        $(#[$m])*
        #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
        pub enum $name { $($case),+ }
        impl $name {
            pub const ALL: &'static [$name] = &[$($name::$case),+];
            pub fn raw(self) -> &'static str { match self { $($name::$case => $raw),+ } }
            pub fn from_raw(s: &str) -> Option<Self> { match s { $($raw => Some($name::$case),)+ _ => None } }
            pub fn title(self) -> &'static str { match self { $($name::$case => $title),+ } }
        }
        impl Default for $name { fn default() -> Self { $name::$def } }
    };
}

raw_enum!(Glyph { Letters = "letters" => "Letters", Icons = "icons" => "Site icons" } default Icons);
raw_enum!(PeekClick {
    Shift = "shift" => "Shift-click",
    OptionShift = "optionShift" => "Alt-Shift-click",
    OptionCommand = "optionCommand" => "Alt-Ctrl-click",
} default Shift);
raw_enum!(NewTabPlace { Next = "next" => "Next", Top = "top" => "Top", End = "end" => "End" } default Next);
raw_enum!(DownloadsOpening {
    Tab = "tab" => "In a tab",
    Popover = "popover" => "Floating by the button",
    Panel = "panel" => "In the side panel",
} default Tab);
raw_enum!(SidebarPosition { Left = "left" => "Left", Right = "right" => "Right" } default Left);
raw_enum!(AddressWidth { Small = "small" => "Small", Medium = "medium" => "Medium" } default Small);
raw_enum!(GlassStyle { Frosted = "frosted" => "Frosted", Liquid = "liquid" => "Liquid" } default Frosted);
raw_enum!(FloatStyle { Search = "search" => "Search", System = "system" => "System" } default Search);
raw_enum!(FastPages { Never = "never" => "Never", OnPower = "onPower" => "On power", Always = "always" => "Always" } default OnPower);
raw_enum!(SleepPace { Later = "later" => "Later", Normal = "normal" => "Normal", Sooner = "sooner" => "Sooner" } default Normal);
raw_enum!(Webmail {
    None = "none" => "None",
    Gmail = "gmail" => "Gmail",
    Outlook = "outlook" => "Outlook",
    Fastmail = "fastmail" => "Fastmail",
    Proton = "proton" => "Proton Mail",
} default None);

/// How long a tab may sit unvisited before it is closed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TabLife {
    Never = 0,
    HalfDay = 12,
    Day = 24,
    Week = 168,
    Month = 720,
}

impl TabLife {
    pub const ALL: [TabLife; 5] = [
        TabLife::Never,
        TabLife::HalfDay,
        TabLife::Day,
        TabLife::Week,
        TabLife::Month,
    ];
    pub fn from_raw(v: i64) -> Option<TabLife> {
        TabLife::ALL.into_iter().find(|t| *t as i64 == v)
    }
    /// Seconds, or none for never.
    pub fn interval(self) -> Option<f64> {
        (self != TabLife::Never).then_some(self as i64 as f64 * 3600.0)
    }
    pub fn title(self) -> &'static str {
        match self {
            TabLife::Never => "Never",
            TabLife::HalfDay => "After 12 hours",
            TabLife::Day => "After a day",
            TabLife::Week => "After a week",
            TabLife::Month => "After a month",
        }
    }
}

/// Whether a fresh install starts with the tabs down the side.
pub mod sidebar_default {
    use crate::store::Settings;
    use std::path::Path;

    pub const SETTLED_KEY: &str = "sidebar.settled";
    pub const TRACES: [&str; 3] = ["welcomed", "glyph", "NSWindow Frame search"];

    pub fn fresh(testing: bool) -> bool {
        !testing
    }

    /// Someone who used Search before the side became the default keeps the
    /// strip they had; a new person gets the side.
    pub fn settle(store: &Settings, testing: bool, ran_before: bool) {
        if store.bool(SETTLED_KEY) {
            return;
        }
        store.set(SETTLED_KEY, true);
        if !fresh(testing) || store.object("sidebar").is_some() || store.object("manner").is_some()
        {
            return;
        }
        if ran_before || TRACES.iter().any(|k| store.object(k).is_some()) {
            store.set("sidebar", false);
        }
    }

    pub fn ran_before(folder: &Path) -> bool {
        ["session.json", "windows.json", "pins.json"]
            .iter()
            .any(|f| folder.join(f).exists())
    }
}

pub const SIDE_PANEL_WIDTHS: (f64, f64) = (300.0, 640.0);
pub const FRESH_KEY: &str = "start.fresh";
pub const CONFIRM_QUIT_KEY: &str = "quit.confirm";
pub const BACKSPACE_KEY: &str = "keys.backspaceBack";
pub const LITTLE_KEY: &str = "links.little";
pub const SPACE_BUTTONS_KEY: &str = "spaces.buttons";
pub const WAITS_KEY: &str = "media.click";
pub const SPACES_ON_COMMAND_KEY: &str = "spaces.commandNumbers";

// MARK: - Preferences

thread_local! {
    static WATCHERS: RefCell<Vec<Box<dyn Fn(&str)>>> = RefCell::new(Vec::new());
}

/// Calls `f` with the key of every setting that changes from now on.
pub fn watch(f: impl Fn(&str) + 'static) {
    WATCHERS.with(|w| w.borrow_mut().push(Box::new(f)));
}

/// For a setting written straight to the store rather than through a
/// preference of its own (the fold, say): tell the watchers all the same.
pub fn told(key: &str) {
    changed(key);
}

fn changed(key: &str) {
    WATCHERS.with(|w| {
        for f in w.borrow().iter() {
            f(key);
        }
    });
}

pub struct Preferences {
    store: &'static Settings,
}

macro_rules! bools {
    ($($name:ident, $set:ident = $key:expr, $def:expr;)+) => {
        impl Preferences {
            $(
                pub fn $name(&self) -> bool { self.store.bool_or($key, $def) }
                pub fn $set(&self, v: bool) { self.put($key, v.into()); }
            )+
            /// The default of a switch, by its key; none for a key that isn't one.
            pub fn bool_default(key: &str) -> Option<bool> {
                $( if key == $key { return Some($def); } )+
                None
            }
            /// A switch by its key, for Settings' rows.
            pub fn bool_by_key(&self, key: &str) -> Option<bool> {
                Self::bool_default(key).map(|d| self.store.bool_or(key, d))
            }
            pub fn set_bool_by_key(&self, key: &str, v: bool) -> bool {
                if Self::bool_default(key).is_none() { return false; }
                self.put(key, v.into());
                true
            }
        }
    };
}

macro_rules! strings {
    ($($name:ident, $set:ident = $key:expr;)+) => {
        impl Preferences {
            $(
                pub fn $name(&self) -> String { self.store.string($key).unwrap_or_default() }
                pub fn $set(&self, v: &str) { self.put($key, v.into()); }
            )+
        }
    };
}

macro_rules! enums {
    ($($name:ident, $set:ident: $ty:ident = $key:expr;)+) => {
        impl Preferences {
            $(
                pub fn $name(&self) -> $ty {
                    self.store.string($key).and_then(|s| $ty::from_raw(&s)).unwrap_or_default()
                }
                pub fn $set(&self, v: $ty) { self.put($key, v.raw().into()); }
            )+
        }
    };
}

macro_rules! sets {
    ($($name:ident, $set:ident = $key:expr;)+) => {
        impl Preferences {
            $(
                pub fn $name(&self) -> std::collections::BTreeSet<String> {
                    self.store.strings($key).into_iter().collect()
                }
                pub fn $set(&self, v: &std::collections::BTreeSet<String>) {
                    self.put($key, v.iter().cloned().collect::<Vec<_>>().into());
                }
            )+
        }
    };
}

bools! {
    navigation_left, set_navigation_left = "toolbar.left", false;
    compact_strip, set_compact_strip = "tabs.compact", false;
    bench, set_bench = "bench", false;
    agents, set_agents = "agents", false;
    home_shuffle, set_home_shuffle = "home.shuffle", false;
    side_hides, set_side_hides = "sidebar.hides", false;
    slides_column, set_slides_column = "sidebar.slides", false;
    roomy_tabs, set_roomy_tabs = "sidebar.roomy", false;
    doors_up, set_doors_up = "sidebar.doorsUp", false;
    fold_button, set_fold_button = "sidebar.foldButton", false;
    side_icons, set_side_icons = "sidebar.icons", false;
    folds_to_icons, set_folds_to_icons = "sidebar.foldIcons", false;
    narrows_to_icons, set_narrows_to_icons = "sidebar.narrowIcons", false;
    narrowed, set_narrowed = "sidebar.narrowed", false;
    shows_player, set_shows_player = "sidebar.player", true;
    cards, set_cards = "layout.cards", true;
    cards_in_full_screen, set_cards_in_full_screen = "layout.cardsFullScreen", false;
    address_line, set_address_line = "address.shown", false;
    scrollbars_fade, set_scrollbars_fade = "scrollbars.fade", false;
    glass, set_glass = "window.glass", false;
    liquid_tabs, set_liquid_tabs = "tabs.liquid", false;
    tabs_give, set_tabs_give = "tabs.give", false;
    popup_windows, set_popup_windows = "tabs.popupWindows", true;
    sleeps_tabs, set_sleeps_tabs = "tabs.sleep", true;
    dims_sleeping_tabs, set_dims_sleeping_tabs = "tabs.sleep.dim", false;
    hides_back, set_hides_back = "helm.back.hidden", false;
    hides_forward, set_hides_forward = "helm.forward.hidden", false;
    hides_reload, set_hides_reload = "helm.reload.hidden", false;
    hides_extensions_door, set_hides_extensions_door = "foot.extensions.hidden", false;
    hides_bookmarks_door, set_hides_bookmarks_door = "foot.bookmarks.hidden", false;
    hides_profile_door, set_hides_profile_door = "foot.profile.hidden", false;
    shows_loading_line, set_shows_loading_line = "fold.loadingLine", true;
    lazy_tabs, set_lazy_tabs = "tabs.lazy", false;
    new_tab_after_last, set_new_tab_after_last = "tabs.newAfterLast", false;
    keep_window_after_last, set_keep_window_after_last = "tabs.keepWindow", false;
    close_goes_back, set_close_goes_back = "tabs.closeGoesBack", false;
    undo_reopens_tab, set_undo_reopens_tab = "tabs.undoReopens", true;
    home_grid, set_home_grid = "home.grid", true;
    switcher_behind_first, set_switcher_behind_first = "tabs.switcherBehindFirst", false;
    switcher_leaves_out_pins, set_switcher_leaves_out_pins = "tabs.switcherLeavesOutPins", false;
    front_links_beside, set_front_links_beside = "tabs.frontBeside", true;
    swipe_back_closes, set_swipe_back_closes = "tabs.swipeBackCloses", true;
    mirrors_tabs, set_mirrors_tabs = "tabs.mirror", false;
    starts_fresh, set_starts_fresh = FRESH_KEY, false;
    confirms_quit, set_confirms_quit = CONFIRM_QUIT_KEY, false;
    engine_suggests, set_engine_suggests = "search.suggest", false;
    site_notifications, set_site_notifications = "notifications.ask", true;
    shows_tab_shortcuts, set_shows_tab_shortcuts = "tabs.shortcuts", false;
    shows_reading, set_shows_reading = "tabs.reading", false;
    shows_pin_counts, set_shows_pin_counts = "tabs.pinCounts", true;
    pin_previews, set_pin_previews = "pins.preview", true;
    screenshots_in_downloads, set_screenshots_in_downloads = "downloads.screenshots", false;
    high_contrast_text, set_high_contrast_text = "tabs.highContrast", false;
    // Off, as the Mac tour shows it (upstream code: on); see the test
    // a_new_install_shows_the_title_in_the_live_row.
    shows_address, set_shows_address = "tabs.address", false;
    tab_click_address_only, set_tab_click_address_only = "tabs.clickAddressOnly", false;
    tab_click_keeps_name, set_tab_click_keeps_name = "tabs.clickKeepsName", false;
    tab_click_renames, set_tab_click_renames = "tabs.clickRenames", false;
    shielded, set_shielded = "shield", true;
    keeps_sign_ins, set_keeps_sign_ins = "sites.keep", false;
    sends_privacy_signal, set_sends_privacy_signal = "privacy.gpc", true;
    tries_https_first, set_tries_https_first = "privacy.httpsFirst", true;
    removes_click_ids, set_removes_click_ids = "privacy.clickIDs", true;
    asks_where_to_save, set_asks_where_to_save = "downloads.ask", false;
    saves_passwords, set_saves_passwords = "passwords.save", true;
    fills_passwords, set_fills_passwords = "passwords.fill", true;
    asks_before_filling, set_asks_before_filling = "passwords.fill.prove", false;
    fills_contacts, set_fills_contacts = "contacts.fill", false;
    uses_spaces, set_uses_spaces = "spaces", false;
    spaces_on_command, set_spaces_on_command = SPACES_ON_COMMAND_KEY, false;
    profiles_in_one_window, set_profiles_in_one_window = "profiles.oneWindow", false;
    lists_pins, set_lists_pins = "pins.list", false;
    pin_folders, set_pin_folders = "pins.folders", true;
    pin_command_opens_tab, set_pin_command_opens_tab = "pins.commandNewTab", false;
    pin_links_open_tabs, set_pin_links_open_tabs = "pins.linksNewTab", false;
    ai, set_ai = "ai", false;
    command_bar, set_command_bar = "commandbar", true;
    floating_new_tab, set_floating_new_tab = "newtab.floating", false;
    field_on_window, set_field_on_window = "field.window", false;
    field_hides_page, set_field_hides_page = "field.hidesPage", false;
    launcher, set_launcher = "launcher.on", false;
    launcher_little, set_launcher_little = "launcher.little", false;
    recent_in_new_tab, set_recent_in_new_tab = "newtab.recent", false;
    arc_tab_popup, set_arc_tab_popup = "newtab.arc", false;
    return_takes_top, set_return_takes_top = "field.top", false;
    holds_history, set_holds_history = "swipe.history", true;
    float_flicks, set_float_flicks = "float.flicks", true;
    float_you_tube_skip_ad, set_float_you_tube_skip_ad = "float.youtubeSkipAd", false;
    float_minimizes, set_float_minimizes = "float.minimize", true;
    floats_away, set_floats_away = "float.away", false;
    floats_on_leave, set_floats_on_leave = "float.leave", true;
    escape_twice, set_escape_twice = "fullscreen.escapeTwice", false;
    keeps_window, set_keeps_window = "fullscreen.keepsWindow", false;
    waits_for_play, set_waits_for_play = WAITS_KEY, false;
    peeks_links, set_peeks_links = "links.peek", true;
    peek_stays, set_peek_stays = "links.peek.stays", false;
    option_click_splits, set_option_click_splits = "links.optionSplit", false;
    backspace_goes_back, set_backspace_goes_back = BACKSPACE_KEY, false;
    reads_twins, set_reads_twins = "reader.twins", false;
    reader_follows_look, set_reader_follows_look = "reader.follows", true;
    little_links, set_little_links = LITTLE_KEY, false;
    links_find_tabs, set_links_find_tabs = "links.little.tabs", false;
    sends_links_to_spaces, set_sends_links_to_spaces = "spaces.links", false;
    space_buttons, set_space_buttons = SPACE_BUTTONS_KEY, false;
    asks_space_for_links, set_asks_space_for_links = "links.ask", false;
    bookmarks_bar, set_bookmarks_bar = "bookmarks.bar", false;
    bookmarks_in_sidebar, set_bookmarks_in_sidebar = "bookmarks.side", false;
    bookmarks_icons_only, set_bookmarks_icons_only = "bookmarks.iconsOnly", false;
    bookmarks_new_tab_only, set_bookmarks_new_tab_only = "bookmarks.newTabOnly", false;
    always_shows_downloads, set_always_shows_downloads = "downloads.button", false;
    shows_links, set_shows_links = "links.show", true;
    darkens_pages, set_darkens_pages = "pages.dusk", false;
    captures_pages, set_captures_pages = "pages.capture", true;
    copies_captures_only, set_copies_captures_only = "pages.capture.copyOnly", false;
    sites_styles, set_sites_styles = "sites.styles", true;
    inspector_chrome, set_inspector_chrome = "inspector.chrome", false;
    inspector_dark, set_inspector_dark = "inspector.dark", false;
    auto_scroll, set_auto_scroll = "autoscroll", false;
    video_keys, set_video_keys = "video.keys", true;
    wheel_glides, set_wheel_glides = "wheel.smooth", true;
    bounces, set_bounces = "pages.bounce", false;
    light_motion, set_light_motion = "motion.light", true;
    instant_motion, set_instant_motion = "motion.instant", false;
    autocorrect, set_autocorrect = "autocorrect", false;
    installs_updates, set_installs_updates = "update.install", true;
    shows_update_ready, set_shows_update_ready = "update.notice", true;
    welcomed_flag, set_welcomed = "welcomed", false;
}

strings! {
    custom_engine, set_custom_engine = "search.custom";
    custom_suggest, set_custom_suggest = "search.customSuggest";
    shift_custom, set_shift_custom = "search.shiftCustom";
    panel_site, set_panel_site = "panel.site";
    translate_target, set_translate_target = "translate.target";
    engine_raw, set_engine_raw = "search.engine";
    home_theme_raw, set_home_theme_raw = "home.theme";
    home_tuning_raw, set_home_tuning_raw = "home.tuning";
    ai_provider_raw, set_ai_provider_raw = "ai.provider";
    // The key that raises the address field from any app (hot_key.rs),
    // written as this keyboard says it: "Ctrl+Shift+Space".
    launcher_key, set_launcher_key = "launcher.key";
}

enums! {
    glyph, set_glyph: Glyph = "glyph";
    peek_click, set_peek_click: PeekClick = "links.peekClick";
    new_tab_place, set_new_tab_place: NewTabPlace = "tabs.newPlace";
    downloads_opening, set_downloads_opening: DownloadsOpening = "downloads.open";
    side_position, set_side_position: SidebarPosition = "sidebar.position";
    address_width, set_address_width: AddressWidth = "address.width";
    glass_style, set_glass_style: GlassStyle = "window.glass.style";
    float_style, set_float_style: FloatStyle = "float.style";
    sleep_pace, set_sleep_pace: SleepPace = "tabs.sleep.pace";
    webmail, set_webmail: Webmail = "mail.webmail";
}

sets! {
    awake_sites, set_awake_sites = "tabs.awakeSites";
    popup_sites, set_popup_sites = "privacy.popupSites";
    translate_always, set_translate_always = "translate.always";
}

/// Small windows for links became the default for new installs (Drice, 17
/// Nov 2026); an install from before keeps its links in the browser's
/// window, as they always went, rather than finding them changed by an
/// update. Settled once, the first time a build with this runs: no line
/// yet, and a line from an earlier launch (the welcome walked through, a
/// glyph chosen, or the passkey lines every launch has written since
/// 1.0.1) means an install from before, which gets its old value, off.
pub mod little_default {
    use crate::store::Settings;

    /// The lines an install from before has written by now.
    pub const TRACES: [&str; 4] = ["welcomed", "glyph", "passkeys.for", "passkeys.entitled"];

    pub fn settle(store: &Settings) {
        if store.object(super::LITTLE_KEY).is_some() {
            return;
        }
        let before = TRACES.iter().any(|k| store.object(k).is_some());
        store.set(super::LITTLE_KEY, !before);
    }
}

impl Preferences {
    pub fn new(store: &'static Settings) -> Preferences {
        sidebar_default::settle(
            store,
            store::testing(),
            sidebar_default::ran_before(&store::folder()),
        );
        little_default::settle(store);
        Preferences { store }
    }

    /// Send links to a space: each site's rule (SpaceRoutes.swift), kept as
    /// a list of plain dictionaries under "spaces.links.rules".
    pub fn space_routes(&self) -> Vec<crate::space_routes::SpaceRoute> {
        match self.store.object(crate::space_routes::RULES_KEY) {
            Some(serde_json::Value::Array(list)) => list
                .iter()
                .filter_map(crate::space_routes::SpaceRoute::from_plist)
                .collect(),
            _ => Vec::new(),
        }
    }
    pub fn set_space_routes(&self, v: &[crate::space_routes::SpaceRoute]) {
        let list: Vec<serde_json::Value> = v.iter().map(|r| r.plist()).collect();
        self.put(crate::space_routes::RULES_KEY, list.into());
    }
    /// The space links from other apps that no rule names open in; None for
    /// the current space.
    pub fn space_for_other_links(&self) -> Option<String> {
        self.store.string(crate::space_routes::OTHER_KEY)
    }
    pub fn set_space_for_other_links(&self, v: Option<&str>) {
        match v {
            Some(id) => self.put(crate::space_routes::OTHER_KEY, id.into()),
            None => {
                self.store.remove(crate::space_routes::OTHER_KEY);
                changed(crate::space_routes::OTHER_KEY);
            }
        }
    }

    pub fn store(&self) -> &'static Settings {
        self.store
    }

    /// Any key, as Settings sets it (the headless script's `pref:` step).
    pub fn set_raw(&self, key: &str, v: serde_json::Value) {
        self.put(key, v);
    }

    fn put(&self, key: &str, v: serde_json::Value) {
        // Settings.swift:657–663. Turning it back on starts with titles.
        if key == "sidebar.narrowIcons" && v == false && self.narrowed() {
            self.set_narrowed(false);
        }
        if self.store.object(key).as_ref() == Some(&v) {
            return;
        }
        self.store.set(key, v);
        changed(key);
    }

    pub fn look(&self) -> Look {
        self.store
            .string("look")
            .and_then(|s| Look::from_raw(&s))
            .unwrap_or(Look::System)
    }
    pub fn set_look(&self, v: Look) {
        self.put("look", v.raw().into());
    }

    /// The tabs down the side: what was chosen, else the old "manner", else
    /// the side for a new person.
    pub fn sidebar(&self) -> bool {
        self.store
            .object("sidebar")
            .and_then(|v| v.as_bool())
            .or_else(|| self.store.string("manner").map(|m| m == "side"))
            .unwrap_or_else(|| sidebar_default::fresh(store::testing()))
    }
    pub fn set_sidebar(&self, v: bool) {
        self.put("sidebar", v.into());
    }

    pub fn side_width(&self) -> f64 {
        use crate::design::metrics::{SIDE, SIDE_MAX, SIDE_MIN};
        let w = self
            .store
            .object("sidebar.width")
            .and_then(|v| v.as_f64())
            .unwrap_or(SIDE);
        w.clamp(SIDE_MIN, SIDE_MAX)
    }
    /// Prefs.columnWidth: the column of icons' own width, else the one
    /// pulled (kept while icons only, not used).
    pub fn column_width(&self) -> f64 {
        if self.icon_column() {
            crate::design::metrics::ICON_COLUMN
        } else if self.narrows_to_icons() {
            self.side_width().max(crate::design::metrics::NARROW_LINE)
        } else {
            self.side_width()
        }
    }
    // Prefs.swift:289–301.
    pub fn icon_column(&self) -> bool {
        self.sidebar() && (self.side_icons() || self.narrows_to_icons() && self.narrowed())
    }
    pub fn set_side_width(&self, v: f64) {
        self.put("sidebar.width", v.into());
    }

    /// Prefs.sideBookmarks: the bookmarks bar at the top of the column
    /// instead of above the page — only with the tabs down a side and the
    /// bar asked for at all, so the switch under a hidden bar does nothing.
    pub fn side_bookmarks(&self) -> bool {
        self.sidebar() && self.bookmarks_bar() && self.bookmarks_in_sidebar()
    }

    pub fn side_panel_width(&self) -> f64 {
        let w = self
            .store
            .object("sidepanel.width")
            .and_then(|v| v.as_f64())
            .unwrap_or(380.0);
        w.clamp(SIDE_PANEL_WIDTHS.0, SIDE_PANEL_WIDTHS.1)
    }
    pub fn set_side_panel_width(&self, v: f64) {
        self.put(
            "sidepanel.width",
            v.clamp(SIDE_PANEL_WIDTHS.0, SIDE_PANEL_WIDTHS.1).into(),
        );
    }

    fn unit(&self, key: &str, def: f64) -> f64 {
        self.store
            .object(key)
            .and_then(|v| v.as_f64())
            .map(|v| v.clamp(0.0, 1.0))
            .unwrap_or(def)
    }
    pub fn glass_grain(&self) -> f64 {
        self.unit("window.glass.grain", 0.2)
    }
    pub fn set_glass_grain(&self, v: f64) {
        self.put("window.glass.grain", v.into());
    }
    pub fn glass_clear(&self) -> f64 {
        self.unit("window.glass.clear", 0.5)
    }
    pub fn set_glass_clear(&self, v: f64) {
        self.put("window.glass.clear", v.into());
    }

    pub fn tab_life(&self) -> TabLife {
        TabLife::from_raw(self.store.integer("tabs.close.after")).unwrap_or(TabLife::Never)
    }
    pub fn set_tab_life(&self, v: TabLife) {
        self.put("tabs.close.after", (v as i64).into());
    }

    pub fn fast_pages(&self) -> FastPages {
        self.store
            .string("pages.120.mode")
            .and_then(|s| FastPages::from_raw(&s))
            .or_else(|| {
                self.store
                    .object("pages.120")
                    .and_then(|v| v.as_bool())
                    .map(|b| {
                        if b {
                            FastPages::Always
                        } else {
                            FastPages::Never
                        }
                    })
            })
            .unwrap_or(FastPages::OnPower)
    }
    pub fn set_fast_pages(&self, v: FastPages) {
        self.put("pages.120.mode", v.raw().into());
    }

    pub fn shift_engine_raw(&self) -> Option<String> {
        self.store.string("search.shift")
    }
    pub fn set_shift_engine_raw(&self, v: Option<&str>) {
        match v {
            Some(s) => self.put("search.shift", s.into()),
            None => {
                self.store.remove("search.shift");
                changed("search.shift");
            }
        }
    }

    pub fn home_theme_image(&self) -> Option<String> {
        self.store.string("home.theme.image")
    }
    /// The picture kept inside Search for the custom wall; cleared when it
    /// is taken away (ThemesPage's Remove).
    pub fn set_home_theme_image(&self, path: Option<&str>) {
        match path {
            Some(p) => self.put("home.theme.image", p.into()),
            None => {
                if self.store.string("home.theme.image").is_some() {
                    self.store.remove("home.theme.image");
                    changed("home.theme.image");
                }
            }
        }
    }

    /// Developer mode's local pages: on unless testing.
    pub fn developer_local(&self) -> bool {
        self.store.bool_or("developer.local", !store::testing())
    }
    pub fn set_developer_local(&self, v: bool) {
        self.put("developer.local", v.into());
    }

    /// Pins go back to their own site when clicked (the old two switches,
    /// home and peek, folded into one).
    pub fn pins_go_home(&self) -> bool {
        let home = self.store.object("pins.home").and_then(|v| v.as_bool());
        let peek = self.store.object("pins.peek").and_then(|v| v.as_bool());
        if home.is_none() && peek.is_none() {
            true
        } else {
            home.unwrap_or(false) || peek.unwrap_or(false)
        }
    }
    pub fn set_pins_go_home(&self, v: bool) {
        self.put("pins.home", v.into());
        self.put("pins.peek", v.into());
    }

    pub fn welcomed(&self) -> bool {
        self.store.bool("welcomed") || self.store.object("glyph").is_some()
    }

    pub fn page_zoom(&self) -> f64 {
        self.store
            .object("pageZoom")
            .and_then(|v| v.as_f64())
            .unwrap_or(1.0)
    }
    pub fn set_page_zoom(&self, v: f64) {
        self.put("pageZoom", v.into());
    }

    /// Where downloads go: what was chosen, else the XDG download folder.
    /// A test run gets a folder of its own.
    pub fn downloads(&self) -> std::path::PathBuf {
        if store::testing() {
            let d = store::folder().join("Downloads");
            let _ = std::fs::create_dir_all(&d);
            return d;
        }
        self.store
            .string("downloads")
            .map(Into::into)
            .unwrap_or_else(xdg_downloads)
    }
    pub fn set_downloads(&self, v: &std::path::Path) {
        self.put("downloads", v.to_string_lossy().as_ref().into());
    }

    /// How many of back, forward and reload are shown.
    pub fn helm_doors(&self) -> u32 {
        [self.hides_back(), self.hides_forward(), self.hides_reload()]
            .iter()
            .filter(|h| !**h)
            .count() as u32
    }

    pub fn ai_models(&self) -> std::collections::BTreeMap<String, String> {
        self.store.get("ai.models").unwrap_or_default()
    }
}

/// `xdg-user-dir DOWNLOAD`, read from user-dirs.dirs, else ~/Downloads.
fn xdg_downloads() -> std::path::PathBuf {
    let home = std::path::PathBuf::from(std::env::var_os("HOME").unwrap_or_default());
    let dirs = std::env::var_os("XDG_CONFIG_HOME")
        .map(std::path::PathBuf::from)
        .unwrap_or_else(|| home.join(".config"))
        .join("user-dirs.dirs");
    if let Ok(text) = std::fs::read_to_string(dirs) {
        for line in text.lines() {
            if let Some(v) = line.strip_prefix("XDG_DOWNLOAD_DIR=") {
                let v = v
                    .trim_matches('"')
                    .replace("$HOME", &home.to_string_lossy());
                return v.into();
            }
        }
    }
    home.join("Downloads")
}

thread_local! {
    static SHARED: Preferences = Preferences::new(store::settings());
}

/// `Shared.prefs`: the one set of preferences the app reads.
pub fn with<R>(f: impl FnOnce(&Preferences) -> R) -> R {
    SHARED.with(f)
}

#[cfg(test)]
mod tests {
    #[test]
    fn turning_off_narrow_icons_restores_titles() {
        let p = Preferences { store: temp() };
        p.set_sidebar(true);
        p.set_narrows_to_icons(true);
        p.set_narrowed(true);
        assert_eq!(p.column_width(), crate::design::metrics::ICON_COLUMN);
        p.set_narrows_to_icons(false);
        assert!(!p.narrowed());
        assert_eq!(p.column_width(), p.side_width());
    }
    use super::*;

    fn temp() -> &'static Settings {
        let p =
            std::env::temp_dir().join(format!("prefs-{}-{}.json", std::process::id(), rand_id()));
        Box::leak(Box::new(Settings::at(p)))
    }
    fn rand_id() -> u64 {
        use std::sync::atomic::{AtomicU64, Ordering};
        static N: AtomicU64 = AtomicU64::new(0);
        N.fetch_add(1, Ordering::Relaxed)
    }

    #[test]
    fn defaults_match_upstream() {
        let p = Preferences { store: temp() };
        assert!(p.cards());
        assert!(p.shielded());
        assert!(p.sleeps_tabs());
        assert!(!p.glass());
        assert_eq!(p.glyph(), Glyph::Icons);
        assert_eq!(p.look(), Look::System);
        assert_eq!(p.side_width(), 232.0);
        assert_eq!(p.side_panel_width(), 380.0);
        assert_eq!(p.glass_grain(), 0.2);
        assert_eq!(p.tab_life(), TabLife::Never);
        assert_eq!(p.fast_pages(), FastPages::OnPower);
        assert!(p.pins_go_home());
        assert_eq!(p.helm_doors(), 3);
    }

    /// The tab you're on says its title, as in the Mac tour
    /// (hero-tour-v5: "Water Lilies (Monet series)…" in the live row), not
    /// its address; upstream's code defaults tabs.address on. Not upstream.
    #[test]
    fn a_new_install_shows_the_title_in_the_live_row() {
        let p = Preferences { store: temp() };
        assert!(!p.shows_address());
    }

    /// LittleLinksDefaultTests.testANewInstallGetsSmallWindows and
    /// testAnInstallFromBeforeKeepsThemOff.
    #[test]
    fn a_new_install_gets_small_windows_and_one_from_before_keeps_them_off() {
        let s = temp();
        little_default::settle(s);
        assert_eq!(s.object(LITTLE_KEY), Some(true.into()));
        for key in little_default::TRACES {
            let s = temp();
            s.set(
                key,
                if key == "glyph" {
                    "letters".into()
                } else {
                    serde_json::Value::Bool(true)
                },
            );
            little_default::settle(s);
            assert_eq!(
                s.object(LITTLE_KEY),
                Some(false.into()),
                "an install with {key} written"
            );
        }
    }

    /// LittleLinksDefaultTests.testAChoiceMadeStands and
    /// testSettledOnceForANewInstall.
    #[test]
    fn a_choice_made_stands_and_a_new_install_settles_once() {
        let s = temp();
        s.set("welcomed", true);
        s.set(LITTLE_KEY, true);
        little_default::settle(s);
        assert_eq!(s.object(LITTLE_KEY), Some(true.into()));
        let s = temp();
        s.set(LITTLE_KEY, false);
        little_default::settle(s);
        assert_eq!(s.object(LITTLE_KEY), Some(false.into()));
        // The second launch of a new install finds the lines the first one
        // wrote, and still has small windows on.
        let s = temp();
        little_default::settle(s);
        s.set("welcomed", true);
        s.set("passkeys.for", false);
        little_default::settle(s);
        assert_eq!(s.object(LITTLE_KEY), Some(true.into()));
    }

    #[test]
    fn widths_are_clamped() {
        let p = Preferences { store: temp() };
        p.set_side_width(9000.0);
        assert_eq!(p.side_width(), 440.0);
        p.set_side_width(10.0);
        assert_eq!(p.side_width(), 176.0);
    }

    #[test]
    fn old_manner_and_120_keys_still_read() {
        let s = temp();
        s.set("manner", "side");
        s.set("pages.120", true);
        let p = Preferences { store: s };
        assert!(p.sidebar());
        assert_eq!(p.fast_pages(), FastPages::Always);
    }

    #[test]
    fn someone_who_ran_before_keeps_the_strip() {
        let s = temp();
        s.set("welcomed", true);
        sidebar_default::settle(s, false, false);
        assert_eq!(s.object("sidebar").and_then(|v| v.as_bool()), Some(false));
        let fresh = temp();
        sidebar_default::settle(fresh, false, false);
        assert!(fresh.object("sidebar").is_none());
        let p = Preferences { store: fresh };
        assert_eq!(p.sidebar(), sidebar_default::fresh(store::testing()));
    }

    #[test]
    fn watchers_hear_changes_once() {
        let p = Preferences { store: temp() };
        let heard = std::rc::Rc::new(RefCell::new(Vec::new()));
        let h = heard.clone();
        watch(move |k| h.borrow_mut().push(k.to_string()));
        p.set_cards(false);
        p.set_cards(false);
        assert_eq!(heard.borrow().as_slice(), ["layout.cards"]);
    }

    #[test]
    fn tab_life_intervals() {
        assert_eq!(TabLife::Day.interval(), Some(86_400.0));
        assert_eq!(TabLife::Never.interval(), None);
        assert_eq!(TabLife::from_raw(168), Some(TabLife::Week));
    }
}
