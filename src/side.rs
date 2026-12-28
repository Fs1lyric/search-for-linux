//! Port of Side.swift and SideIcons.swift (the column of tabs down the side), with the pin
//! squares from Pins.swift and the row's mark from Icons.swift (`Mark`).

#![forbid(unsafe_code)]

use crate::browser::{BrowserRef, Event};
use crate::design::metrics;
use crate::prefs;
use crate::tab::{Change, TabRef};
use gtk::prelude::*;
use gtk::{gdk, glib};
use std::cell::{Cell, RefCell};
use std::rc::Rc;

/// Gap between rows (SideBar.gap).
pub const GAP: i32 = 2;
/// A pin square's side (Pins: 34 points, letter 12, corners 9).
pub const PIN_TILE: i32 = 34;
/// Between two squares, either way (SideBar.pinGap).
pub const PIN_GAP: f64 = 4.0;

/// SideBar.pinRows: `count` squares in rows of at most `most`, as even as
/// can be, the longer rows first.
pub fn pin_rows(count: usize, most: usize) -> Vec<usize> {
    if count == 0 {
        return vec![];
    }
    let most = most.max(1);
    let rows = count.div_ceil(most);
    let (base, extra) = (count / rows, count % rows);
    (0..rows)
        .map(|r| if r < extra { base + 1 } else { base })
        .collect()
}

/// Side.pinCells: where each square goes in a column `room` wide. Each row
/// splits the width between its own squares, edge to edge; a lone row of
/// fewer than three keeps three places; every row is as tall as the
/// narrowest cell allows, never taller than the square, so past that a
/// cell is a wide, short button rather than a bigger icon.
pub fn pin_cells(count: usize, room: f64) -> Vec<crate::pin_drop::Rect> {
    let square = PIN_TILE as f64;
    let fits = (((room + PIN_GAP) / (square + PIN_GAP)).floor() as usize).max(0);
    let rows = pin_rows(count, fits.clamp(1, 3));
    let lone = rows.len() == 1;
    let widths: Vec<f64> = rows
        .iter()
        .map(|&n| {
            let slots = if lone { n.max(fits.min(3)) } else { n };
            ((room - (slots as f64 - 1.0) * PIN_GAP) / slots as f64).max(20.0)
        })
        .collect();
    let height = widths.iter().copied().fold(square, f64::min);
    let mut cells = vec![];
    for (row, &n) in rows.iter().enumerate() {
        for col in 0..n {
            cells.push(crate::pin_drop::Rect::new(
                col as f64 * (widths[row] + PIN_GAP),
                row as f64 * (height + PIN_GAP),
                widths[row],
                height,
            ));
        }
    }
    cells
}

/// The cells of `n` squares at `room` wide: `pin_cells`, or one to a line
/// in the column of icons.
fn pin_places(icons: bool, n: usize, room: f64) -> Vec<crate::pin_drop::Rect> {
    if icons {
        let step = PIN_TILE as f64 + 10.0;
        (0..n)
            .map(|i| crate::pin_drop::Rect::new(0.0, i as f64 * step, room, PIN_TILE as f64))
            .collect()
    } else {
        pin_cells(n, room)
    }
}

mod pin_layout {
    use gtk::glib;
    use gtk::prelude::*;
    use gtk::subclass::prelude::*;
    use std::cell::Cell;

    fn kids(w: &gtk::Widget) -> Vec<gtk::Widget> {
        let mut out = vec![];
        let mut c = w.first_child();
        while let Some(k) = c {
            c = k.next_sibling();
            if k.should_layout() {
                out.push(k);
            }
        }
        out
    }

    /// The squares' own layout (Side.pinCells), height for width.
    #[derive(Default)]
    pub struct PinLayout {
        pub icons: Cell<bool>,
    }

    #[glib::object_subclass]
    impl ObjectSubclass for PinLayout {
        const NAME: &'static str = "SearchPinLayout";
        type Type = super::PinLayout;
        type ParentType = gtk::LayoutManager;
    }

    impl ObjectImpl for PinLayout {}

    impl LayoutManagerImpl for PinLayout {
        fn request_mode(&self, _widget: &gtk::Widget) -> gtk::SizeRequestMode {
            gtk::SizeRequestMode::HeightForWidth
        }

        fn measure(
            &self,
            widget: &gtk::Widget,
            orientation: gtk::Orientation,
            for_size: i32,
        ) -> (i32, i32, i32, i32) {
            if orientation == gtk::Orientation::Horizontal {
                return (super::PIN_TILE, super::PIN_TILE, -1, -1);
            }
            let room = if for_size > 0 {
                for_size
            } else {
                super::PIN_TILE
            } as f64;
            let cells = super::pin_places(self.icons.get(), kids(widget).len(), room);
            let h = cells
                .iter()
                .map(|c| c.y + c.height)
                .fold(0.0, f64::max)
                .ceil() as i32;
            (h, h, -1, -1)
        }

        fn allocate(&self, widget: &gtk::Widget, width: i32, _height: i32, _baseline: i32) {
            let kids = kids(widget);
            let cells = super::pin_places(self.icons.get(), kids.len(), width as f64);
            for (k, c) in kids.iter().zip(cells) {
                let (x, y) = (c.x.round() as i32, c.y.round() as i32);
                let w = ((c.x + c.width).round() as i32 - x).max(1);
                let h = (c.height.round() as i32).max(1);
                k.size_allocate(&gtk::Allocation::new(x, y, w, h), -1);
            }
        }
    }
}

gtk::glib::wrapper! {
    pub struct PinLayout(ObjectSubclass<pin_layout::PinLayout>) @extends gtk::LayoutManager;
}

impl PinLayout {
    fn set_icons(&self, on: bool) {
        use gtk::subclass::prelude::ObjectSubclassIsExt;
        self.imp().icons.set(on);
        self.layout_changed();
    }
}
/// The Clear line's height (Side.KeepLine.height).
pub const KEEP_LINE: i32 = 18;

/// Whether the line is drawn at all (Side.showsLine): the pinned rows on,
/// something kept above it and something under it.
pub fn keep_line_shows(kept: usize, listed: usize, loose: usize) -> bool {
    crate::browser_pin_folders::shows_pin_rows() && kept > 0 && listed + loose > 0
}

pub fn row_height() -> i32 {
    if prefs::with(|p| p.roomy_tabs()) {
        36
    } else {
        28
    }
}

pub fn title_size() -> f64 {
    if prefs::with(|p| p.roomy_tabs()) {
        14.0
    } else {
        12.5
    }
}

/// A site's mark: its icon, or its letter on a faint square (Icons.swift's
/// `Mark`): corners 22% of the side, the letter at 56%.
pub fn mark(tab: &TabRef, size: i32) -> gtk::Widget {
    // One of Search's own pages: its symbol, in the row's ink at 0.75,
    // inset 6% (Mark's template icon), light or dark.
    if let Some(page) = tab.page() {
        let pic = gtk::Image::from_icon_name(page.kind.icon());
        pic.set_pixel_size((size as f64 * 0.88).round() as i32);
        pic.add_css_class("mark-symbol");
        let frame = gtk::Box::new(gtk::Orientation::Horizontal, 0);
        frame.set_size_request(size, size);
        frame.set_valign(gtk::Align::Center);
        frame.set_halign(gtk::Align::Start);
        frame.set_hexpand(false);
        frame.set_homogeneous(true);
        frame.append(&pic);
        return frame.upcast();
    }
    let show_icons = prefs::with(|p| p.glyph()) == prefs::Glyph::Icons;
    if let (true, Some(icon)) = (show_icons, tab.icon.borrow().clone()) {
        let pic = gtk::Image::from_paintable(Some(&icon));
        pic.set_pixel_size(size);
        pic.add_css_class("mark-icon");
        let frame = gtk::Box::new(gtk::Orientation::Horizontal, 0);
        frame.set_size_request(size, size);
        frame.set_valign(gtk::Align::Center);
        frame.append(&pic);
        return frame.upcast();
    }
    let letter = gtk::Label::new(Some(&tab.monogram()));
    letter.add_css_class("mark-letter");
    letter.set_size_request(size, size);
    letter.set_valign(gtk::Align::Center);
    letter.set_halign(gtk::Align::Center);
    let attrs = gtk::pango::AttrList::new();
    let mut font = gtk::pango::FontDescription::new();
    font.set_absolute_size(size as f64 * 0.56 * gtk::pango::SCALE as f64);
    font.set_weight(gtk::pango::Weight::Medium);
    attrs.insert(gtk::pango::AttrFontDesc::new(&font));
    letter.set_attributes(Some(&attrs));
    letter.upcast()
}

fn sidebar_mark(tab: &TabRef) -> gtk::Widget {
    let size = if prefs::with(|p| p.roomy_tabs()) {
        17
    } else {
        15
    };
    let widget = mark(tab, size);
    widget.add_css_class("sidebar-mark");
    widget
}

fn sidebar_spinner() -> gtk::Spinner {
    let spinner = gtk::Spinner::new();
    spinner.set_spinning(true);
    spinner.set_size_request(12, 12);
    spinner
}

/// IconTiles.tip: the title, then what a row would have said beside it.
pub fn icon_tip(tab: &TabRef, address: Option<&crate::at_rest::AtRest>) -> String {
    let label = tab.label();
    let mut lines = vec![if label.is_empty() {
        "New Tab".to_string()
    } else {
        label
    }];
    if let Some(a) = address {
        lines.push(format!("{}{}{}", a.lead, a.name, a.tail));
    }
    let mut marks = vec![];
    if tab.shy {
        marks.push("Private");
    }
    if !tab.loading.get() && tab.muted.get() {
        marks.push("Muted");
    }
    if !marks.is_empty() {
        lines.push(marks.join(" · "));
    }
    lines.join("\n")
}

/// A group in the column of icons: its first letter, small, where the row
/// had its name — pressed to fold or unfold it, the name in its tooltip
/// (IconGroupBracket's heading; GroupHeading.compactHeight).
fn icon_group_heading(browser: &BrowserRef, group: &crate::tab_group::TabGroup) -> gtk::Widget {
    let row = gtk::Box::new(gtk::Orientation::Horizontal, 0);
    row.add_css_class("group-heading");
    row.add_css_class("compact");
    row.set_widget_name(&format!("group:{}", group.id));
    row.set_size_request(metrics::ICON_TILE as i32, 18);
    row.set_halign(gtk::Align::Start);
    row.set_margin_start(10);
    let name = if group.name.is_empty() {
        "Group"
    } else {
        group.name.as_str()
    };
    row.set_tooltip_text(Some(name));
    let letter: String = name
        .chars()
        .next()
        .map(|c| c.to_uppercase().collect())
        .unwrap_or_default();
    let l = gtk::Label::new(Some(&letter));
    l.set_hexpand(true);
    row.append(&l);
    let click = gtk::GestureClick::new();
    let (b, id) = (browser.clone(), group.id.clone());
    click.connect_released(move |_, _, _, _| b.toggle_tab_group(&id));
    row.add_controller(click);
    row.upcast()
}

#[derive(Default)]
struct LabRows {
    rebuilds: Cell<usize>,
    updates: Cell<usize>,
    created: Cell<usize>,
    live: Rc<Cell<usize>>,
}

impl LabRows {
    fn track(&self, row: &gtk::Widget) {
        self.created.set(self.created.get() + 1);
        self.live.set(self.live.get() + 1);
        let live = self.live.clone();
        row.connect_destroy(move |_| {
            live.set(live.get() - 1);
        });
    }

    fn report(&self, current: usize) {
        eprintln!(
            "lab sidebar rebuilds={} updates={} created={} live={} current={}",
            self.rebuilds.get(),
            self.updates.get(),
            self.created.get(),
            self.live.get(),
            current,
        );
    }
}

pub struct Side {
    pub root: gtk::Box,
    pins: gtk::Box,
    pins_layout: PinLayout,
    list: gtk::Box,
    browser: BrowserRef,
    rows: RefCell<Vec<(String, gtk::Widget)>>,
    incremental_rows: bool,
    lab: Option<LabRows>,
    space_row: gtk::Box,
    /// The space you're in as one icon, where One button per space is off
    /// (SpaceDot, upstream's default).
    dot: Rc<crate::space_dot::SpaceDot>,
    /// What the space row was last drawn from (each space's id, name and
    /// icon, and the profile badge), and its buttons by space: a switch of
    /// space alone moves `live` between them, so the grey tweens from one
    /// to the other (SpaceButton's `.animation(Motion.quick, value:
    /// current)`) rather than every button being thrown away and made again.
    space_drawn: RefCell<(String, Vec<(String, gtk::Button)>)>,
    band: gtk::Box,
    helm: gtk::Box,
    line: gtk::Widget,
    foot: gtk::Box,
}

/// What the space row is drawn from, as one string: the same string, the
/// same buttons, and only `live` moves.
fn space_row_key<'a>(
    spaces: impl Iterator<Item = (&'a str, &'a str, &'a str)>,
    badge: bool,
) -> String {
    let mut key = String::from(if badge { "badge" } else { "" });
    for (id, name, symbol) in spaces {
        key.push('\u{1f}');
        key.push_str(id);
        key.push('\u{1e}');
        key.push_str(name);
        key.push('\u{1e}');
        key.push_str(symbol);
    }
    key
}

/// A space's menu in the column (SpaceMenu.menu): Rename, Colour…
/// — the whole picker in one popover, never a submenu — the icons, and
/// Delete for every space but the first.
pub(crate) fn space_menu(id: &str, first: bool) -> gtk::gio::Menu {
    let menu = gtk::gio::Menu::new();
    menu.append(
        Some("Rename Space…"),
        Some(&format!("win.space-rename::{id}")),
    );
    // Colour…: the whole picker in one popover by the icon
    // (SpaceGradient.swift's SpaceLookPicker).
    menu.append(Some("Colour…"), Some(&format!("win.space-look::{id}")));
    let icons = gtk::gio::Menu::new();
    for (i, name) in crate::spaces::ICON_NAMES.iter().enumerate() {
        icons.append(
            Some(name),
            Some(&format!("win.space-icon::{id}|{}", crate::spaces::ICONS[i])),
        );
    }
    menu.append_submenu(Some("Icon"), &icons);
    if !first {
        menu.append(
            Some("Delete Space"),
            Some(&format!("win.space-delete::{id}")),
        );
    }
    menu
}

impl Side {
    pub fn new(browser: &BrowserRef) -> Rc<Side> {
        let root = gtk::Box::new(gtk::Orientation::Vertical, 0);
        root.add_css_class("side");
        root.set_size_request(crate::design::metrics::SIDE_MIN as i32, -1);

        // The band at the top: back, forward and reload, and room to drag
        // the window by.
        let band = gtk::Box::new(gtk::Orientation::Horizontal, 2);
        band.add_css_class("side-band");
        band.set_size_request(-1, crate::design::metrics::strip(false, true) as i32);
        // The window's buttons in the column's corner (Lights.swift).
        band.append(&crate::lights::controls(10));
        let helm = crate::stage::helm(browser);
        band.append(&helm);
        let room = gtk::Box::new(gtk::Orientation::Horizontal, 0);
        room.set_hexpand(true);
        band.append(&room);
        band.append(&crate::lights::stacked());
        let handle = gtk::WindowHandle::new();
        handle.set_child(Some(&band));
        root.append(&handle);
        // Always show the address bar: at the top of the column, a tab tall.
        let line = crate::address_line::new(browser, row_height(), false);
        line.set_margin_bottom(GAP);
        root.append(&line);

        // The bookmarks bar at the top of the column, before the pinned
        // rows, in every space (SideBookmarks).
        root.append(&crate::bookmarks_bar::side_bookmarks(browser));

        let pins = gtk::Box::new(gtk::Orientation::Horizontal, 0);
        pins.add_css_class("pins");
        let pins_layout: PinLayout = gtk::glib::Object::new();
        pins.set_layout_manager(Some(pins_layout.clone()));
        root.append(&pins);

        let list = gtk::Box::new(gtk::Orientation::Vertical, GAP);
        list.add_css_class("side-list");
        let scroller = gtk::ScrolledWindow::new();
        scroller.set_policy(gtk::PolicyType::Never, gtk::PolicyType::Automatic);
        scroller.set_vexpand(true);
        scroller.set_child(Some(&list));
        // The rows ride in the swipe's map: the space on screen and, as
        // the fingers bring it, the one beside it (SpaceSwipe's
        // SwipeShift).
        let map = crate::space_swipe::Map::new(browser, &scroller);
        map.root.set_vexpand(true);
        root.append(&map.root);
        // A right-click where nothing else answers it (ColumnMenu.swift).
        crate::column_menu::attach(&scroller);
        crate::column_menu::attach(&handle);

        // What plays in another tab, above the doors (Player.swift).
        root.append(&crate::player::row(browser));
        // The foot: Settings, and the spaces' buttons with + for a new one.
        let foot = gtk::Box::new(gtk::Orientation::Horizontal, 0);
        foot.add_css_class("side-foot");
        let settings = crate::stage::door("emblem-system-symbolic", "Settings");
        settings.set_action_name(Some("win.settings"));
        foot.append(&settings);
        // The space you're in, first in the foot as upstream's (SideFoot:
        // the dot leads, so its name above it lies over the column).
        let dot = crate::space_dot::SpaceDot::new(browser);
        foot.append(&dot.holder);
        let room = gtk::Box::new(gtk::Orientation::Horizontal, 0);
        room.set_hexpand(true);
        foot.append(&room);
        // Downloads, only while one is coming in or its card hangs, then
        // the bookmarks button, before the spaces' (Side's foot order).
        foot.append(&crate::downloads_float::door(browser));
        // The extensions button, with the pinned extensions' own before it
        // (Side's foot order: extensions, bookmarks, profile).
        foot.append(&crate::extensions_ui::door(browser));
        // The bookmarks button, before the spaces' (Side's foot order).
        foot.append(&crate::bookmark_door::door(browser));
        let space_row = gtk::Box::new(gtk::Orientation::Horizontal, 2);
        space_row.add_css_class("space-buttons");
        foot.append(&space_row);
        let plus = crate::stage::door("list-add-symbolic", "New Space");
        plus.set_action_name(Some("win.new-space"));
        foot.append(&plus);
        root.append(&foot);

        let side = Rc::new(Side {
            root,
            pins,
            pins_layout,
            list,
            browser: browser.clone(),
            rows: RefCell::new(vec![]),
            incremental_rows: std::env::var("SEARCH_INCREMENTAL_SIDEBAR").as_deref() == Ok("1"),
            lab: (std::env::var("SEARCH_LAB").as_deref() == Ok("1")).then(LabRows::default),
            space_row,
            dot,
            space_drawn: RefCell::new((String::new(), vec![])),
            band: band.clone(),
            helm: helm.clone(),
            line: line.clone().upcast(),
            foot: foot.clone(),
        });
        // The column's ground, under every row (Side.swift's SplitDropZone
        // with no tab): a carried pair's half let go there comes apart at
        // the end.
        crate::tab_drag::shared().register_widget(
            browser,
            crate::tab_drag::Kind::Strip,
            &side.list,
            || None,
        );
        let ground = gtk::DropTarget::new(glib::Type::STRING, gdk::DragAction::MOVE);
        let b = browser.clone();
        ground.connect_drop(move |_, v, _, _| {
            let Ok(moved) = v.get::<String>() else {
                return false;
            };
            if crate::pin_drop::land(&b, &moved) {
                crate::tab_drag::shared().call_off(&moved);
                return true;
            }
            let (source, d, _) = crate::tab_drag::shared().finish(&b, &moved);
            match d {
                crate::tab_drag::Drop::Strip(before) => {
                    b.drop_tab_into_strip(&source, before.as_deref());
                    true
                }
                _ => false,
            }
        });
        side.list.add_controller(ground);
        // Carried and about to come apart: the half that stays dims
        // (SplitTabItem.staying).
        let weak = Rc::downgrade(&side);
        crate::tab_drag::shared().watch(move || {
            let Some(s) = weak.upgrade() else { return };
            let leaving = crate::tab_drag::shared().leaving.borrow().clone();
            let pair = leaving.as_ref().and_then(|l| s.browser.split_for(l));
            for (id, w) in s.rows.borrow().iter() {
                let staying = leaving.as_ref().is_some_and(|l| l != id)
                    && pair.as_ref().is_some_and(|p| p.contains(id));
                crate::motion_run::quick_opacity(w, if staying { 0.35 } else { 1.0 });
            }
        });
        side.pin_carry();
        side.lay_out();
        // Full screen takes the lights and their room away, and gives
        // them back after (Lights.swift, SideBar.lights).
        let weak = Rc::downgrade(&side);
        crate::lights::on_full_screen(&side.root, move |_| {
            if let Some(s) = weak.upgrade() {
                s.lay_out();
            }
        });
        // Settings.swift:650–654. Retarget the tab heights from the current frame.
        let weak = Rc::downgrade(&side);
        crate::prefs::watch(move |k| {
            if k == "sidebar.roomy"
                && let Some(s) = weak.upgrade()
            {
                let from = s.line.height_request();
                if crate::browser_tab_edit::icon_column() {
                    s.line.set_height_request(row_height());
                    return;
                }
                let to = row_height();
                s.rebuild();
                let weak = Rc::downgrade(&s);
                crate::motion_run::run(
                    &s.root,
                    "roomy",
                    crate::design::motion::glide_curve(),
                    from as f64,
                    to as f64,
                    move |_, h| {
                        let Some(s) = weak.upgrade() else { return };
                        let height = h.round() as i32;
                        s.line.set_height_request(height);
                        for (_, row) in s.rows.borrow().iter() {
                            if row.parent().as_ref() == Some(s.list.upcast_ref())
                                && row.height_request() > 0
                            {
                                row.set_height_request(height);
                            }
                        }
                    },
                );
            }
        });
        let weak = Rc::downgrade(&side);
        crate::prefs::watch(move |key| {
            if matches!(
                key,
                "sidebar.doorsUp" | "sidebar.width" | "spaces.buttons" | "spaces"
            ) || key.starts_with("helm.")
                || key.starts_with("foot.")
            {
                if let Some(s) = weak.upgrade() {
                    s.place_doors();
                }
            }
        });
        // Settings.swift:740–745. Only the active tab exchanges its title
        // for the site. Rebuild also applies AtRest's warning and fit rules.
        let weak = Rc::downgrade(&side);
        prefs::watch(move |key| {
            if key != "tabs.address" {
                return;
            }
            let Some(view) = weak.upgrade() else { return };
            let Some(tab) = view.browser.active() else {
                return;
            };
            if !crate::at_rest::changes_with_address(tab.rest_address().as_deref()) {
                return;
            }
            view.rebuild();
            if let Some((_, row)) = view.rows.borrow().iter().find(|(id, _)| *id == tab.id) {
                crate::at_rest::glide_title(row);
            }
        });
        // Prefs.swift:445–447. Creating a second profile makes the door available.
        let weak = Rc::downgrade(&side);
        crate::profiles::watch(move || {
            if let Some(side) = weak.upgrade() {
                side.spaces();
                side.place_doors();
            }
        });
        // One button per space turned on or off: the dot or the buttons.
        let weak = Rc::downgrade(&side);
        crate::prefs::watch(move |k| {
            if (k == "spaces.buttons" || k == "spaces")
                && let Some(s) = weak.upgrade()
            {
                s.spaces();
            }
        });
        let weak = Rc::downgrade(&side);
        browser.watch(move |_, e| {
            let Some(s) = weak.upgrade() else { return };
            match e {
                Event::Tabs | Event::Active | Event::TabEdit | Event::PaneQuestions => s.rebuild(),
                Event::Space => {
                    s.rebuild();
                    s.spaces();
                }
                Event::Tab(
                    id,
                    change @ (Change::Title
                    | Change::Icon
                    | Change::Pin
                    | Change::Address
                    | Change::Built
                    | Change::Look),
                ) => s.refresh(id, change),
                Event::Tab(id, change @ Change::Loading) if s.spinning(id) => s.refresh(id, change),
                _ => {}
            }
        });
        side.rebuild();
        side.spaces();
        side
    }

    /// A button for each space, the one in front lit; its menu renames it,
    /// gives it an icon or a colour, or deletes it.
    fn spaces(&self) {
        // With profiles in one window, every profile's spaces are listed,
        // profile by profile (OneWindow.everySpace).
        let spaces = self.browser.every_space();
        // The profile this window is in, beside the space's icons, only
        // once there is more than one profile (ProfileBadge).
        let badge = crate::profile_badge::badge(&self.browser);
        let here = self.browser.space.borrow().clone();
        // One icon for the space you're in (SpaceDot), unless Settings ›
        // Spaces › One button per space asks for a button each.
        let shows_spaces = spaces.len() > 1 || crate::prefs::with(|p| p.uses_spaces());
        let buttons_each = crate::prefs::with(|p| p.space_buttons());
        self.dot.holder.set_visible(shows_spaces && !buttons_each);
        if let Some((index, s)) = spaces.iter().enumerate().find(|(_, s)| s.id == here) {
            let colour = crate::spaces::tint_css(s.colour);
            // Where nothing else says the name: the space's own announce
            // covers buttons, doors up and the folded column (spaces.rs).
            let say = !buttons_each
                && !crate::prefs::with(|p| p.doors_up())
                && !self.browser.folded.get();
            self.dot
                .show(&s.id, index, s.symbol(), &s.name, colour.as_deref(), say);
        }
        let spaces: Vec<_> = if buttons_each { spaces } else { vec![] };
        let drawn_from = space_row_key(
            spaces
                .iter()
                .map(|s| (s.id.as_str(), s.name.as_str(), s.symbol())),
            badge.is_some(),
        );
        if self.space_drawn.borrow().0 == drawn_from {
            for (id, b) in &self.space_drawn.borrow().1 {
                if *id == here {
                    b.add_css_class("live");
                } else {
                    b.remove_css_class("live");
                }
            }
            crate::space_gradient::repaint_soon();
            return;
        }
        while let Some(c) = self.space_row.first_child() {
            self.space_row.remove(&c);
        }
        let mut buttons = vec![];
        self.space_row
            .set_visible(spaces.len() > 1 || badge.is_some());
        if let Some(badge) = badge {
            crate::stage::door_visibility(&badge, "foot.profile.hidden");
            self.space_row.append(&badge);
        }
        let root = self.root.clone();
        for s in spaces {
            let b = crate::stage::door(crate::spaces::gtk_icon(s.symbol()), &s.name);
            if s.id == here {
                b.add_css_class("live");
            }
            buttons.push((s.id.clone(), b.clone()));
            let browser = self.browser.clone();
            let id = s.id.clone();
            b.connect_clicked(move |_| {
                // A space of another profile: that profile's window takes
                // this one's place (Browsers.join(space:from:)).
                if browser.merges() {
                    crate::one_window::join_space(&id, &browser);
                } else {
                    browser.switch_space(&id);
                }
            });
            let click = gtk::GestureClick::new();
            click.set_button(3);
            let id = s.id.clone();
            let first = s.is_first();
            click.connect_pressed(move |gesture, _, _, _| {
                let Some(button) = gesture.widget() else {
                    return;
                };
                crate::space_gradient::set_anchor(Some(&button));
                let menu = space_menu(&id, first);
                let pop = gtk::PopoverMenu::from_model(Some(&menu));
                pop.set_parent(&button);
                pop.set_has_arrow(false);
                pop.connect_closed(|p| {
                    let p = p.clone();
                    glib::idle_add_local_once(move || p.unparent());
                });
                pop.popup();
            });
            b.add_controller(click);
            self.space_row.append(&b);
        }
        *self.space_drawn.borrow_mut() = (drawn_from, buttons);
        // The column wears the space's colour or gradient, faintly
        // (Spaces.wash, SpaceGradient.swift).
        let _ = &root;
        crate::space_gradient::repaint_soon();
    }

    fn rebuild(&self) {
        let old = crate::motion_run::RowPositions::capture(&self.root, &self.rows.borrow());
        crate::pin_drop::set_crossing(None);
        crate::pin_preview::hide();
        while let Some(c) = self.pins.first_child() {
            self.pins.remove(&c);
        }
        while let Some(c) = self.list.first_child() {
            self.list.remove(&c);
        }
        let mut rows = vec![];
        let active = self.browser.active().map(|t| t.id.clone());
        // The squares; the pinned rows under them when they show
        // (BrowserPinFolders.swift), folders and all.
        let lists = crate::browser_pin_folders::shows_pin_rows();
        let pins: Vec<TabRef> = self
            .browser
            .pins()
            .into_iter()
            .filter(|t| !lists || t.listed.get() != Some(true))
            .collect();
        self.pins.set_visible(!pins.is_empty());
        for t in pins {
            let w = self.pin(&t, active.as_deref() == Some(t.id.as_str()));
            self.pins.append(&w);
            rows.push((t.id.clone(), w));
        }
        use crate::browser_pin_folders::PinRowLine;
        let lines = self.browser.pin_row_lines();
        for line in &lines {
            match line {
                PinRowLine::Folder(f, d) => {
                    let w = crate::pin_folder_views::heading(&self.browser, f, *d, row_height());
                    w.add_css_class("pin-line");
                    self.list.append(&w);
                }
                PinRowLine::Pin(t, d) => {
                    let w = self.row(t, active.as_deref() == Some(t.id.as_str()));
                    w.set_margin_start(*d as i32 * crate::pin_folder_views::INDENT);
                    w.add_css_class("pin-line");
                    w.add_css_class("pin-row");
                    self.list.append(&w);
                    rows.push((t.id.clone(), w));
                }
                PinRowLine::Item(it, _, d) => {
                    let w = crate::pin_folder_views::post(&self.browser, it, *d, row_height());
                    w.add_css_class("pin-line");
                    self.list.append(&w);
                }
            }
        }
        if !lines.is_empty() {
            let rule = gtk::Separator::new(gtk::Orientation::Horizontal);
            rule.add_css_class("pin-rows-rule");
            self.list.append(&rule);
        }
        // Each group under its heading, in the groups' order, then the tabs
        // in none (TabGroups.swift; Browser.visibleTabs(in:)).
        let groups = self.browser.tab_groups.borrow().clone();
        for g in &groups {
            if crate::browser_tab_edit::icon_column() {
                self.list.append(&icon_group_heading(&self.browser, g));
            } else {
                self.list
                    .append(&crate::tab_groups::heading(&self.browser, g));
            }
            for t in self.browser.visible_tabs_in(g) {
                let w = self.row_or_tile(&t, active.as_deref() == Some(t.id.as_str()));
                w.add_css_class("in-group");
                self.list.append(&w);
                rows.push((t.id.clone(), w));
            }
        }
        // Under the groups: Clear keeps them, as it keeps the pins, so
        // everything above the line is what stays (Side.KeepLine).
        let loose = self.browser.tabs_in(None);
        if keep_line_shows(
            self.browser.pins().len()
                + if crate::browser_tab_groups::uses_tab_groups() {
                    groups.len()
                } else {
                    0
                },
            self.browser.listed_pins().len(),
            loose.iter().filter(|t| !t.is_blank()).count(),
        ) {
            self.list.append(&self.keep_line(!loose.is_empty()));
        }
        // The air after a group's band (GroupBand.Air): a tab after one
        // plainly isn't in it.
        let mut air = !groups.is_empty();
        for t in loose {
            let w = self.row_or_tile(&t, active.as_deref() == Some(t.id.as_str()));
            if std::mem::take(&mut air) {
                w.set_margin_top(crate::tab_groups::AIR);
            }
            w.add_css_class("loose-row");
            self.list.append(&w);
            rows.push((t.id.clone(), w));
        }
        self.list.append(&self.new_tab_row());
        for (_, row) in &rows {
            crate::motion_run::tab_give(row);
        }
        old.settle(&self.root, &rows);
        if let Some(lab) = &self.lab {
            lab.rebuilds.set(lab.rebuilds.get() + 1);
            for (_, row) in &rows {
                lab.track(row);
            }
        }
        let count = rows.len();
        *self.rows.borrow_mut() = rows;
        if let Some(lab) = &self.lab {
            lab.report(count);
        }
    }

    /// Whether a row's spinner no longer says what the tab is doing.
    fn spinning(&self, id: &str) -> bool {
        let Some(t) = self.browser.tab(id) else {
            return false;
        };
        let shown = self
            .rows
            .borrow()
            .iter()
            .find(|(r, _)| r == id)
            .map(|(_, w)| {
                let mut c = w.first_child();
                let mut spinning = false;
                while let Some(x) = c {
                    if x.is::<gtk::Spinner>() {
                        spinning = true;
                    }
                    c = x.next_sibling();
                }
                spinning
            });
        shown.is_some_and(|s| s != t.loading.get())
    }

    fn refresh(&self, id: &str, change: &Change) {
        if self.incremental_rows && self.update_row(id, change).is_some() {
            if let Some(lab) = &self.lab {
                lab.updates.set(lab.updates.get() + 1);
                lab.report(self.rows.borrow().len());
            }
        } else {
            self.rebuild();
        }
    }

    /// An ordinary text row can keep its container and controllers for
    /// changes that affect only one of its children.
    fn update_row(&self, id: &str, change: &Change) -> Option<()> {
        if !matches!(change, Change::Title | Change::Icon | Change::Loading) {
            return None;
        }
        let tab = self.browser.tab(id)?;
        if tab.is_blank()
            || tab.pin.borrow().is_some()
            || !tab.blocked_popups.borrow().is_empty()
            || self.browser.split_for(id).is_some()
            || self.browser.editing_tab().as_deref() == Some(id)
        {
            return None;
        }
        let row = self
            .rows
            .borrow()
            .iter()
            .find(|(key, _)| key == id)?
            .1
            .downcast_ref::<gtk::Box>()?
            .clone();
        if !row.has_css_class("tab-row")
            || !row.has_css_class("loose-row")
            || row.parent().as_ref() != Some(self.list.upcast_ref())
        {
            return None;
        }
        let children = || std::iter::successors(row.first_child(), |child| child.next_sibling());
        // A commit can clear a pop-up sign before the next loading notification.
        if children().any(|child| child.has_css_class("popup-sign")) {
            return None;
        }
        match change {
            Change::Title => {
                let title = children().find(|child| child.has_css_class("title-at-rest"))?;
                let title = if let Some(rest) = title.downcast_ref::<gtk::Stack>() {
                    rest.child_by_name("title")?
                } else {
                    title
                };
                title.downcast_ref::<gtk::Label>()?.set_text(&tab.label());
            }
            Change::Icon => {
                let old = row
                    .first_child()
                    .filter(|child| child.has_css_class("sidebar-mark"))?;
                row.remove(&old);
                row.prepend(&sidebar_mark(&tab));
            }
            Change::Loading => {
                if !tab.loading.get() {
                    let spinner = children().find(|child| child.is::<gtk::Spinner>())?;
                    row.remove(&spinner);
                } else {
                    let tail = row.last_child().filter(|child| {
                        child.has_css_class("tab-close")
                            || child.has_css_class("tab-shortcut-number")
                    })?;
                    row.insert_child_after(&sidebar_spinner(), tail.prev_sibling().as_ref());
                }
            }
            _ => return None,
        }
        Some(())
    }

    fn pin(&self, tab: &TabRef, live: bool) -> gtk::Widget {
        let b = gtk::Button::new();
        b.add_css_class("pin");
        if live {
            b.add_css_class("live");
        }
        b.set_size_request(PIN_TILE, PIN_TILE);
        // The card says it while previews are on (Side.swift's .help).
        if !prefs::with(|p| p.pin_previews()) {
            b.set_tooltip_text(Some(&tab.label()));
        }
        let show_icons = prefs::with(|p| p.glyph()) == prefs::Glyph::Icons;
        if let (true, Some(_)) = (show_icons, tab.icon.borrow().as_ref()) {
            // The page's count hung from the icon (UnreadBadge.swift).
            // Centred in the square, however wide its cell (Side.swift's
            // PinTile: the mark in a frame filling the tile). A row's mark
            // keeps to its leading edge; here it must not.
            let icon = mark(tab, 16);
            let hung =
                crate::unread_badge::hang(&tab.id, &icon, crate::unread_badge::unread(tab), 16);
            hung.set_halign(gtk::Align::Center);
            hung.set_valign(gtk::Align::Center);
            b.set_child(Some(&hung));
        } else {
            let l = gtk::Label::new(Some(
                &tab.pin.borrow().clone().unwrap_or_else(|| tab.monogram()),
            ));
            l.add_css_class("pin-letter");
            b.set_child(Some(&l));
        }
        // Its letter being typed (Side.PinField): the square is a field of
        // one character, the letter in it chosen so a keystroke replaces it
        // and doing nothing keeps it.
        if self.browser.editing_pin().as_deref() == Some(tab.id.as_str()) {
            let field = gtk::Entry::new();
            field.add_css_class("pin-field");
            gtk::prelude::EntryExt::set_alignment(&field, 0.5);
            field.set_has_frame(false);
            field.set_max_width_chars(1);
            field.set_width_chars(1);
            field.set_text(&tab.pin.borrow().clone().unwrap_or_default());
            let (browser, t) = (self.browser.clone(), tab.clone());
            // Upstream's `typing` guard: the field is put right after the
            // keystroke, not inside it — GTK refuses to change an entry
            // from its own "changed", and the change would come round again.
            let typing = std::rc::Rc::new(std::cell::Cell::new(false));
            field.connect_changed(move |f| {
                if typing.get() {
                    return;
                }
                // One character only, and shown as it will be worn.
                let typed = f.text().to_string();
                browser.letter(&typed, &t);
                let worn = t.pin.borrow().clone().unwrap_or_default();
                if typed == worn {
                    return;
                }
                let (f, typing) = (f.downgrade(), typing.clone());
                glib::idle_add_local_once(move || {
                    // The column may have been drawn again since, and this
                    // field is then gone.
                    let Some(f) = f.upgrade().filter(|f| f.root().is_some()) else {
                        return;
                    };
                    typing.set(true);
                    f.set_text(&worn);
                    f.set_position(-1);
                    typing.set(false);
                });
            });
            let browser = self.browser.clone();
            field.connect_activate(move |_| {
                let browser = browser.clone();
                glib::idle_add_local_once(move || browser.end_pin_edit());
            });
            let browser = self.browser.clone();
            let keys = gtk::EventControllerKey::new();
            keys.connect_key_pressed(move |_, key, _, _| {
                if matches!(
                    key,
                    gdk::Key::Escape | gdk::Key::Tab | gdk::Key::ISO_Left_Tab
                ) {
                    let browser = browser.clone();
                    glib::idle_add_local_once(move || browser.end_pin_edit());
                    return glib::Propagation::Stop;
                }
                glib::Propagation::Proceed
            });
            field.add_controller(keys);
            let browser = self.browser.clone();
            let focus = gtk::EventControllerFocus::new();
            // Ended after the event, not inside it: ending draws the column
            // again, which takes this very field away.
            focus.connect_leave(move |_| {
                let browser = browser.clone();
                glib::idle_add_local_once(move || browser.end_pin_edit());
            });
            field.add_controller(focus);
            b.set_child(Some(&field));
            // The square is not in the window yet while it is being built,
            // and a widget outside it can't take the keyboard: the field
            // claims it on the next turn of the loop, as upstream's does
            // (PinField's DispatchQueue.main.async).
            let taking = field.downgrade();
            glib::idle_add_local_once(move || {
                let Some(field) = taking.upgrade().filter(|f| f.root().is_some()) else {
                    return;
                };
                field.grab_focus();
                // The letter arrives chosen, so one keystroke replaces it
                // and doing nothing keeps it.
                field.select_region(0, -1);
            });
        }
        let browser = self.browser.clone();
        let id = tab.id.clone();
        b.connect_clicked(move |_| browser.select(&id));
        // A double-click takes a pin that wandered back to its page
        // (PinIconHome.swift's PinDouble).
        let twice = gtk::GestureClick::new();
        let browser = self.browser.clone();
        let t = tab.clone();
        twice.connect_pressed(move |_, n, _, _| {
            let live = browser.active().is_some_and(|a| a.id == t.id);
            if crate::pin_icon_home::goes_home(n, live, false, crate::pin_icon_home::wandered(&t)) {
                browser.go_home(&t);
            }
        });
        b.add_controller(twice);
        self.menu(&b, tab);
        self.carry_square(b.upcast_ref(), tab);
        // A glance at the pin, the pointer resting on it (PinPreview.swift).
        let motion = gtk::EventControllerMotion::new();
        let (br, t, sq) = (self.browser.clone(), tab.clone(), b.downgrade());
        motion.connect_enter(move |_, _, _| {
            if let Some(sq) = sq.upgrade() {
                crate::pin_preview::hover(true, &t, sq.upcast_ref(), &br);
            }
        });
        let (br, t, sq) = (self.browser.clone(), tab.clone(), b.downgrade());
        motion.connect_leave(move |_| {
            if let Some(sq) = sq.upgrade() {
                crate::pin_preview::hover(false, &t, sq.upcast_ref(), &br);
            }
        });
        b.add_controller(motion);
        b.upcast()
    }

    /// PinCarried: a square picked up and carried out among the rows, or
    /// along the grid.
    fn carry_square(&self, w: &gtk::Widget, tab: &TabRef) {
        let source = gtk::DragSource::new();
        source.set_actions(gdk::DragAction::MOVE);
        let id = tab.id.clone();
        source
            .connect_prepare(move |_, _, _| Some(gdk::ContentProvider::for_value(&id.to_value())));
        crate::tab_lift::carry(&source, tab);
        let id = tab.id.clone();
        source.connect_drag_begin(move |_, _| crate::pin_drop::carry(Some(&id)));
        source.connect_drag_cancel(|_, _, _| {
            crate::pin_drop::carry(None);
            false
        });
        source.connect_drag_end(|_, _, _| crate::pin_drop::carry(None));
        w.add_controller(source);
        // A square let go on another: it takes that one's place.
        let target = gtk::DropTarget::new(glib::Type::STRING, gdk::DragAction::MOVE);
        let (browser, onto) = (self.browser.clone(), tab.id.clone());
        target.connect_drop(move |_, v, _, _| {
            let Ok(moved) = v.get::<String>() else {
                return false;
            };
            if crate::pin_drop::land(&browser, &moved) {
                return true;
            }
            if moved == onto {
                return false;
            }
            let (Some(m), Some(to)) = (browser.tab(&moved), browser.index(&onto)) else {
                return false;
            };
            if m.pin.borrow().is_some() {
                browser.move_tab(&moved, to);
                browser.save_soon();
            }
            true
        });
        w.add_controller(target);
    }

    /// The carry across the line between the pins and the tabs
    /// (Side.swift's cross, target and land, PinDrop.swift): the column
    /// watches where the hand is during a drag, and a drop where nothing
    /// else takes it — the grid, the band above it — lands there.
    fn pin_carry(self: &Rc<Self>) {
        let motion = gtk::DropControllerMotion::new();
        let weak = Rc::downgrade(self);
        motion.connect_motion(move |_, x, y| {
            if let Some(s) = weak.upgrade() {
                s.cross(x, y);
            }
        });
        motion.connect_leave(|_| crate::pin_drop::set_crossing(None));
        self.root.add_controller(motion);
        let target = gtk::DropTarget::new(glib::Type::STRING, gdk::DragAction::MOVE);
        let b = self.browser.clone();
        target.connect_drop(move |_, v, _, _| {
            let Ok(moved) = v.get::<String>() else {
                return false;
            };
            if crate::pin_drop::land(&b, &moved) {
                crate::tab_drag::shared().call_off(&moved);
                return true;
            }
            false
        });
        self.root.add_controller(target);
    }

    fn bounds(&self, w: &impl IsA<gtk::Widget>) -> Option<crate::pin_drop::Rect> {
        w.compute_bounds(&self.root).map(|r| {
            crate::pin_drop::Rect::new(
                r.x() as f64,
                r.y() as f64,
                r.width() as f64,
                r.height() as f64,
            )
        })
    }

    /// The hand moved: the block it is over shows where the tab would land.
    fn cross(&self, x: f64, y: f64) {
        use crate::pin_drop::{self, Crossing};
        let Some(id) = pin_drop::carried() else {
            return;
        };
        let Some(tab) = self.browser.tab(&id) else {
            return;
        };
        let now = self.target(&tab, x, y).map(|target| Crossing {
            tab: id.clone(),
            target,
        });
        if now == pin_drop::crossing() {
            return;
        }
        pin_drop::set_crossing(now.clone());
        if let Some(c) = now {
            self.open_ghost(&tab, &c.target);
        }
    }

    /// The column's children of `class`, the ghost left out, with where
    /// each is.
    fn lines(&self, class: &str) -> Vec<(gtk::Widget, crate::pin_drop::Rect)> {
        let mut out = vec![];
        let mut c = self.list.first_child();
        while let Some(w) = c {
            if w.has_css_class(class)
                && let Some(r) = self.bounds(&w)
            {
                out.push((w.clone(), r));
            }
            c = w.next_sibling();
        }
        out
    }

    /// Where `tab` would land with the hand at (x, y) (the column's
    /// space): None over its own block, where it moves as it always did,
    /// or over one that won't take it — a pair, a private tab.
    fn target(&self, tab: &TabRef, x: f64, y: f64) -> Option<crate::pin_drop::Target> {
        use crate::pin_drop::{self, Rect, Target, Zone};
        let crossing = pin_drop::crossing().map(|c| c.target);
        let ghost = pin_drop::ghost();
        let ghost_cell = ghost.as_ref().and_then(|g| g.parent());
        let carried_cell = self
            .rows
            .borrow()
            .iter()
            .find(|(i, _)| *i == tab.id)
            .map(|(_, w)| w.clone())
            .filter(|w| w.parent().as_ref() == Some(self.pins.upcast_ref()));
        // The squares, as the grid has them, the carried one left out.
        let grid = self.bounds(&self.pins).filter(|_| self.pins.is_visible());
        let mut cells: Vec<Rect> = vec![];
        let mut c = self.pins.first_child();
        while let Some(w) = c {
            let skip = Some(&w) == carried_cell.as_ref();
            if !skip && let (Some(r), Some(g)) = (self.bounds(&w), grid) {
                cells.push(Rect::new(r.x - g.x, r.y - g.y, r.width, r.height));
            }
            c = w.next_sibling();
        }
        let has_ghost_square = matches!(crossing, Some(Target::Squares(_)));
        let squares = cells.len() - usize::from(has_ghost_square && ghost_cell.is_some());
        let grid_shown = grid.is_some() && (squares > 0 || has_ghost_square);
        let rows_on = crate::browser_pin_folders::shows_pin_rows();
        let listed_lines = self.lines("pin-line");
        let listed_ghost = matches!(crossing, Some(Target::Listed(_)));
        let mut listed: Option<Rect> = None;
        for (w, r) in &listed_lines {
            let _ = w;
            listed = Some(match listed {
                None => *r,
                Some(l) => Rect::new(l.x, l.y, l.width, r.max_y() - l.y),
            });
        }
        if listed_ghost && let Some(g) = ghost.as_ref().and_then(|g| self.bounds(g)) {
            listed = Some(match listed {
                None => g,
                Some(l) => {
                    let top = l.y.min(g.y);
                    Rect::new(l.x, top, l.width, l.max_y().max(g.max_y()) - top)
                }
            });
        }
        let list = self.bounds(&self.list)?;
        // No grid: its block is above the rows' start.
        let grid_bottom = if grid_shown {
            grid.map(|g| g.max_y())
        } else {
            let top = self
                .list
                .ancestor(gtk::ScrolledWindow::static_type())
                .and_then(|s| self.bounds(&s))
                .map(|r| r.y)
                .unwrap_or(list.y);
            Some(top - pin_drop::GRID_SLACK - GAP as f64)
        };
        let point = (x - list.x, y);
        let zone = pin_drop::zone(
            point,
            list.width,
            grid_bottom,
            if rows_on && (listed.is_some() || listed_ghost) {
                listed
            } else {
                None
            },
        );
        let pinned = tab.pin.borrow().is_some();
        let is_listed = tab.listed.get() == Some(true);
        match zone {
            Zone::None => None,
            Zone::Squares => {
                // A split, pinned or not, goes among the rows only.
                let takes = if pinned {
                    rows_on && is_listed
                } else {
                    self.browser.pins_by_drag(tab)
                } && self.browser.split_for(&tab.id).is_none();
                if !takes {
                    return None;
                }
                let origin = grid.filter(|_| grid_shown).unwrap_or_default();
                // Room for one more: the place after the last square.
                if !has_ghost_square || ghost_cell.is_none() {
                    let next = match cells.last() {
                        None => Rect::new(0.0, 0.0, PIN_TILE as f64, PIN_TILE as f64),
                        Some(l)
                            if l.x + 2.0 * l.width + PIN_GAP <= origin.width.max(list.width) =>
                        {
                            Rect::new(l.x + l.width + PIN_GAP, l.y, l.width, l.height)
                        }
                        Some(l) => Rect::new(0.0, l.max_y() + PIN_GAP, l.width, l.height),
                    };
                    cells.push(next);
                }
                let slot = pin_drop::grid_slot((x - origin.x, y - origin.y), &cells);
                Some(Target::Squares(self.browser.pin_slot(tab, false, slot)))
            }
            Zone::Listed => {
                let takes = if pinned {
                    !is_listed
                } else {
                    self.browser.pins_by_drag(tab)
                };
                let l = listed?;
                if !takes {
                    return None;
                }
                let rows = self.lines("pin-row").len();
                let ghost_at = match crossing {
                    Some(Target::Listed(at)) => Some((at, row_height() as f64)),
                    _ => None,
                };
                let heights = vec![row_height() as f64; rows];
                let slot = pin_drop::row_slot(y - l.y, &heights, GAP as f64, ghost_at);
                Some(Target::Listed(self.browser.pin_slot(tab, true, slot)))
            }
            Zone::Loose => {
                if !pinned {
                    return None;
                }
                // Over a group's heading or its tabs: into the group.
                if crate::browser_tab_groups::uses_tab_groups() {
                    let mut group: Option<(String, Rect)> = None;
                    let mut found = None;
                    let mut c = self.list.first_child();
                    while let Some(w) = c {
                        let name = w.widget_name();
                        if let Some(id) = name.strip_prefix("group:") {
                            group = self.bounds(&w).map(|r| (id.to_string(), r));
                        } else if !w.has_css_class("in-group") {
                            group = None;
                        }
                        if let (Some((id, _)), Some(r)) = (&group, self.bounds(&w))
                            && y >= r.y
                            && y < r.max_y()
                        {
                            found = Some(id.clone());
                        }
                        c = w.next_sibling();
                    }
                    if let Some(id) = found {
                        return Some(Target::Group(id));
                    }
                }
                let loose = self.lines("loose-row");
                if loose.is_empty() {
                    return Some(Target::Loose(0));
                }
                let ghost_at = match crossing {
                    Some(Target::Loose(at)) => Some((at, row_height() as f64)),
                    _ => None,
                };
                let mut top = loose[0].1.y;
                if ghost_at.is_some_and(|(at, _)| at == 0)
                    && let Some(g) = ghost.as_ref().and_then(|g| self.bounds(g))
                {
                    top = top.min(g.y);
                }
                let heights: Vec<f64> = loose.iter().map(|(_, r)| r.height).collect();
                Some(Target::Loose(pin_drop::row_slot(
                    y - top,
                    &heights,
                    GAP as f64,
                    ghost_at,
                )))
            }
        }
    }

    /// The place opened where the carried tab would land.
    fn open_ghost(&self, tab: &TabRef, target: &crate::pin_drop::Target) {
        use crate::pin_drop::{self, Target};
        let after =
            |lines: &[(gtk::Widget, crate::pin_drop::Rect)], at: usize| -> Option<gtk::Widget> {
                if at == 0 {
                    lines.first().and_then(|(w, _)| w.prev_sibling())
                } else {
                    lines.get(at - 1).or(lines.last()).map(|(w, _)| w.clone())
                }
            };
        match target {
            Target::Squares(at) => {
                let g = pin_drop::pin_ghost(tab, PIN_TILE, PIN_TILE);
                self.pins.set_visible(true);
                let mut before = None;
                let mut c = self.pins.first_child();
                for _ in 0..*at {
                    let Some(w) = c else { break };
                    c = w.next_sibling();
                    before = Some(w);
                }
                self.pins.insert_child_after(&g, before.as_ref());
                pin_drop::set_ghost(&g);
            }
            Target::Listed(at) => {
                let g = pin_drop::row_ghost(tab, row_height());
                let rows: Vec<_> = self
                    .lines("pin-row")
                    .into_iter()
                    .filter(|(w, _)| {
                        !self
                            .rows
                            .borrow()
                            .iter()
                            .any(|(i, r)| *i == tab.id && r == w)
                    })
                    .collect();
                let sibling = if rows.is_empty() {
                    self.lines("pin-line").last().map(|(w, _)| w.clone())
                } else {
                    after(&rows, *at)
                };
                self.list.insert_child_after(&g, sibling.as_ref());
                pin_drop::set_ghost(&g);
            }
            Target::Loose(at) => {
                let g = pin_drop::row_ghost(tab, row_height());
                let loose = self.lines("loose-row");
                let sibling = if loose.is_empty() {
                    self.list.last_child().and_then(|w| w.prev_sibling())
                } else {
                    after(&loose, *at)
                };
                self.list.insert_child_after(&g, sibling.as_ref());
                pin_drop::set_ghost(&g);
            }
            Target::Group(_) => {}
        }
    }

    fn row(&self, tab: &TabRef, live: bool) -> gtk::Widget {
        let row = gtk::Box::new(gtk::Orientation::Horizontal, 8);
        row.add_css_class("tab-row");
        if live {
            row.add_css_class("live");
        }
        if tab.asleep() && !live && prefs::with(|p| p.dims_sleeping_tabs()) {
            row.add_css_class("dim");
        }
        if self.browser.selected.borrow().contains(&tab.id) {
            row.add_css_class("picked");
        }
        row.set_size_request(-1, row_height());
        // The tab's address, or its name, typed in the row (TabAddressField).
        let editing = self.browser.editing_tab().as_deref() == Some(tab.id.as_str());
        if editing {
            row.append(&crate::tab_bar::address_field(&self.browser));
        }
        if !tab.is_blank() && !editing {
            row.append(&sidebar_mark(tab));
        }
        let title = gtk::Label::new(Some(&tab.label()));
        title.set_xalign(0.0);
        title.set_hexpand(true);
        title.set_ellipsize(gtk::pango::EllipsizeMode::End);
        title.add_css_class("tab-title");
        // The tab you're on says where its page is (AtRest.swift).
        let rest = if live && !self.browser.editing.get() {
            crate::at_rest::AtRest::said(
                tab.rest_address().as_deref(),
                prefs::with(|p| p.shows_address()),
            )
        } else {
            None
        };
        if !editing {
            row.append(&crate::at_rest::title_at_rest(&title, rest, true, &row));
        }
        // The sign for a window this page was refused (BlockedPopups.swift).
        if let Some(sign) = crate::blocked_popups::sign("popup-sign-column", &self.browser, tab) {
            row.append(&sign);
        }
        if tab.loading.get() && !editing {
            row.append(&sidebar_spinner());
        }
        let close = gtk::Button::from_icon_name("window-close-symbolic");
        close.add_css_class("tab-close");
        close.set_valign(gtk::Align::Center);
        let browser = self.browser.clone();
        let id = tab.id.clone();
        close.connect_clicked(move |_| browser.close(&id));
        // ⌘'s number in the close button's place while Ctrl is held.
        match self.browser.tab_shortcut_numbers().get(&tab.id) {
            Some(n) => row.append(&crate::tab_shortcut_hint::number(*n)),
            None => row.append(&close),
        }

        self.press(&row, tab);
        self.menu(&row, tab);
        self.drag(&row, tab);
        row.upcast()
    }

    /// The column as icons only (SideIcons.swift; Settings › Appearance ›
    /// Tabs, Icons only): a fixed narrow width, the window's buttons and
    /// back, forward and reload stacked at the top, no address line (a
    /// click on the tile you're on opens the field over the page), the foot
    /// stacked too.
    // Side.swift:181–208,2032–2041. Reserve Downloads even when idle.
    fn place_doors(&self) {
        let full = crate::lights::full(&self.root);
        let up = prefs::with(|p| {
            if !p.sidebar() || !p.doors_up() {
                return false;
            }
            if p.icon_column() {
                return !p.side_icons();
            }
            let width = p.column_width();
            let helm = metrics::helm_doors(p.helm_doors());
            let fold =
                if p.fold_button() && (full || width - 50.0 - helm >= metrics::SIDE_LIGHTS_LEAST) {
                    30.0
                } else {
                    0.0
                };
            let lights = if full {
                0.0
            } else {
                (width - 20.0 - helm - fold).clamp(0.0, metrics::SIDE_LIGHTS)
            };
            let spaces = if p.space_buttons() {
                self.browser.every_space().len()
            } else {
                usize::from(p.uses_spaces())
            };
            let kept = 1
                + spaces
                + usize::from(!p.hides_extensions_door())
                + usize::from(!p.hides_bookmarks_door())
                + usize::from(!p.hides_profile_door() && crate::profiles::with(|p| p.several()));
            width - 20.0 - lights - fold - metrics::helm(p.helm_doors()) >= (kept * 28 - 2) as f64
        });
        if up == (self.foot.parent().as_ref() == Some(self.band.upcast_ref())) {
            return;
        }
        let rows = [("doors".to_string(), self.foot.clone().upcast())];
        let old = crate::motion_run::RowPositions::capture(&self.root, &rows);
        if up {
            self.root.remove(&self.foot);
            self.band.append(&self.foot);
        } else {
            self.band.remove(&self.foot);
            self.root.append(&self.foot);
        }
        old.glide(&self.root, &rows);
    }

    pub fn lay_out(&self) {
        let icons = crate::browser_tab_edit::icon_column();
        if icons {
            self.root.add_css_class("icons");
            self.root.set_size_request(metrics::ICON_COLUMN as i32, -1);
        } else {
            self.root.remove_css_class("icons");
            self.root.set_size_request(metrics::SIDE_MIN as i32, -1);
        }
        let o = if icons {
            gtk::Orientation::Vertical
        } else {
            gtk::Orientation::Horizontal
        };
        self.band.set_orientation(o);
        self.band.set_size_request(
            -1,
            if icons {
                metrics::ICON_LIGHTS as i32
            } else {
                metrics::strip(false, true) as i32
            },
        );
        let full = crate::lights::full(&self.root);
        let mut c = self.band.first_child();
        while let Some(w) = c {
            if w.has_css_class("lights") && !w.has_css_class("lights-stacked") {
                w.set_visible(crate::lights::shown(false, icons, full));
            } else if w.has_css_class("lights-stacked") {
                w.set_visible(crate::lights::shown(true, icons, full));
                // First in the band: the lights stacked at its top.
                if icons {
                    self.band.reorder_child_after(&w, None::<&gtk::Widget>);
                }
            }
            c = w.next_sibling();
        }
        self.helm
            .set_visible(!prefs::with(|p| p.icon_column() && !p.side_icons()));
        self.helm.set_orientation(o);
        self.helm
            .set_margin_start(crate::lights::helm_margin(icons, full));
        self.helm.set_halign(if icons {
            gtk::Align::Center
        } else {
            gtk::Align::Fill
        });
        self.helm.set_margin_bottom(if icons { 8 } else { 0 });
        self.line.set_visible(!icons);
        self.foot.set_orientation(o);
        self.place_doors();
        self.space_row.set_orientation(o);
        self.pins_layout.set_icons(icons);
        self.rebuild();
    }

    fn row_or_tile(&self, tab: &TabRef, live: bool) -> gtk::Widget {
        // A split stands in one place in the row, where its first page
        // would be: its pages as lines one under the other
        // (SplitTabItem.swift), or as one tile of halves (IconPair).
        let pair = self
            .browser
            .split_for(&tab.id)
            .filter(|p| p.tabs.first().map(String::as_str) == Some(tab.id.as_str()));
        let pages: Vec<TabRef> = pair
            .as_ref()
            .map(|p| {
                p.tabs
                    .iter()
                    .filter_map(|id| self.browser.tab(id))
                    .collect()
            })
            .unwrap_or_default();
        if let Some(pair) = pair.filter(|_| pages.len() >= 2) {
            let active = self.browser.active().map(|t| t.id.clone());
            let lit = active.as_deref().is_some_and(|a| pair.contains(a));
            if crate::browser_tab_edit::icon_column() {
                return self.icon_pair(&pages, lit, active.as_deref());
            }
            return crate::split_tab_item::item(
                &self.browser,
                &pages,
                None,
                row_height() as f64,
                lit,
                active.as_deref(),
                true,
            );
        }
        if crate::browser_tab_edit::icon_column() {
            self.icon_tile(tab, live, false)
        } else {
            self.row(tab, live)
        }
    }

    /// SideIcons.swift's IconPair: a split as one tile of the column of
    /// icons, its pages' marks one under the other inside one edge. Each
    /// half is pressed on its own, as a half of a split's row is.
    fn icon_pair(&self, pages: &[TabRef], live: bool, focused: Option<&str>) -> gtk::Widget {
        let pair = gtk::Box::new(gtk::Orientation::Vertical, 0);
        pair.add_css_class("icon-pair");
        if live {
            pair.add_css_class("live");
        }
        let ids: Vec<String> = pages.iter().map(|t| t.id.clone()).collect();
        let mut weak = vec![];
        for tab in pages {
            let w = self.icon_tile(tab, focused == Some(tab.id.as_str()), true);
            weak.push((tab.id.clone(), w.downgrade()));
            pair.append(&w);
        }
        // Carried and about to come apart: the half that stays dims.
        crate::tab_drag::shared().watch(move || {
            let leaving = crate::tab_drag::shared().leaving.borrow().clone();
            for (id, w) in &weak {
                if let Some(w) = w.upgrade() {
                    crate::motion_run::quick_opacity(
                        &w,
                        if crate::split_tab_item::staying(&ids, leaving.as_deref(), id) {
                            0.35
                        } else {
                            1.0
                        },
                    );
                }
            }
        });
        pair.upcast()
    }

    /// IconTile: one tab as a tile of the column of icons. Its site's mark
    /// (the ring while it loads, the + for a blank tab), ⌘'s number while
    /// Ctrl is held, a cross on the tab you're on under the pointer, the
    /// speaker in its corner, and the title as a tooltip: nothing grows or
    /// slides out under the pointer.
    fn icon_tile(&self, tab: &TabRef, live: bool, half: bool) -> gtk::Widget {
        let tile = gtk::Box::new(gtk::Orientation::Horizontal, 0);
        tile.add_css_class("icon-tile");
        // A half of a pair wears no ground of its own: the pair draws it.
        if half {
            tile.add_css_class("half");
        }
        if live {
            tile.add_css_class("live");
        }
        if self.browser.selected.borrow().contains(&tab.id) {
            tile.add_css_class("picked");
        }
        let size = metrics::ICON_TILE as i32;
        tile.set_size_request(size, size);
        tile.set_halign(gtk::Align::Start);
        tile.set_margin_start(10);
        let rest = if live {
            crate::at_rest::AtRest::said(
                tab.rest_address().as_deref(),
                prefs::with(|p| p.shows_address()),
            )
        } else {
            None
        };
        tile.set_tooltip_text(Some(&icon_tip(tab, rest.as_ref())));
        let over = gtk::Overlay::new();
        over.set_hexpand(true);
        let mark_of = |tab: &TabRef| -> gtk::Widget {
            if tab.loading.get() {
                let spin = gtk::Spinner::new();
                spin.set_spinning(true);
                spin.set_size_request(14, 14);
                spin.upcast()
            } else if tab.is_blank() {
                let l = gtk::Label::new(Some("+"));
                l.add_css_class("plus");
                l.upcast()
            } else {
                let m = mark(tab, 16);
                m.set_opacity(if live { 1.0 } else { 0.85 });
                m
            }
        };
        let face: gtk::Widget = match self.browser.tab_shortcut_numbers().get(&tab.id) {
            Some(n) => crate::tab_shortcut_hint::number(*n).upcast(),
            None => mark_of(tab),
        };
        face.set_halign(gtk::Align::Center);
        face.set_valign(gtk::Align::Center);
        over.set_child(Some(&face));
        // The speaker of a tile: small, in its bottom corner; a press mutes
        // or unmutes (CornerSpeaker).
        if !tab.loading.get() && tab.muted.get() {
            let speaker = gtk::Button::from_icon_name("audio-volume-muted-symbolic");
            speaker.add_css_class("corner-speaker");
            speaker.set_tooltip_text(Some("Unmute Tab"));
            speaker.set_halign(gtk::Align::End);
            speaker.set_valign(gtk::Align::End);
            let t = tab.clone();
            speaker.connect_clicked(move |_| t.set_muted(!t.muted.get()));
            over.add_overlay(&speaker);
        }
        tile.append(&over);
        // Only the tab already on screen wears a cross, so picking another
        // tile cannot close it with that same press.
        if live && tab.pin.borrow().is_none() {
            let close = gtk::Button::from_icon_name("window-close-symbolic");
            close.add_css_class("tile-close");
            close.set_halign(gtk::Align::Center);
            close.set_valign(gtk::Align::Center);
            close.set_visible(false);
            let (b, id) = (self.browser.clone(), tab.id.clone());
            close.connect_clicked(move |_| b.close(&id));
            over.add_overlay(&close);
            let hover = gtk::EventControllerMotion::new();
            let (c, f) = (close.downgrade(), face.downgrade());
            hover.connect_enter(move |_, _, _| {
                if let (Some(c), Some(f)) = (c.upgrade(), f.upgrade()) {
                    c.set_visible(true);
                    crate::motion_run::quick_opacity(&f, 0.0);
                }
            });
            let (c, f) = (close.downgrade(), face.downgrade());
            hover.connect_leave(move |_| {
                if let (Some(c), Some(f)) = (c.upgrade(), f.upgrade()) {
                    c.set_visible(false);
                    crate::motion_run::quick_opacity(&f, 1.0);
                }
            });
            tile.add_controller(hover);
        }
        self.press(&tile, tab);
        self.menu(&tile, tab);
        self.drag(&tile, tab);
        tile.upcast()
    }

    /// A row's or a tile's press (TabPress, OneClick, ModifiedTabClick,
    /// MiddleClick).
    fn press(&self, row: &gtk::Box, tab: &TabRef) {
        let click = gtk::GestureClick::new();
        click.set_button(0);
        let browser = self.browser.clone();
        let id = tab.id.clone();
        click.connect_released(move |g, _, _, _| match g.current_button() {
            2 => browser.close(&id),
            1 => {
                crate::move_picked::forget_move();
                // Ctrl toggles one tab, Shift picks a run (Browser.extendTabSelection);
                // a plain click is done with the picked ones, unless it's one of them.
                let m = g.current_event_state();
                let held = crate::browser_tab_groups::Held {
                    command: m.contains(gdk::ModifierType::CONTROL_MASK),
                    shift: m.contains(gdk::ModifierType::SHIFT_MASK),
                };
                let Some(tab) = browser.tab(&id) else { return };
                if held.command || held.shift {
                    browser.extend_tab_selection(&tab, held);
                    browser.tell(crate::browser::Event::Tabs);
                    return;
                }
                if browser.editing_tab().as_deref() == Some(id.as_str()) {
                    return;
                }
                if !browser.is_picked_among_others(&tab) && !browser.selected.borrow().is_empty() {
                    browser.clear_tab_selection();
                    browser.tell(crate::browser::Event::Tabs);
                }
                // The tab you're on turns into its address; any other comes
                // to the front, and that press doesn't edit (SidebarPressTests).
                if browser.active().is_some_and(|a| a.id == id) {
                    browser.begin_tab_edit(&tab, None);
                } else {
                    browser.select(&id);
                }
            }
            _ => {}
        });
        row.add_controller(click);
    }

    /// Arc's line above the tabs that come and go (Side.KeepLine): a rule
    /// across the column with a Clear under the pointer, which closes
    /// everything below it. Pins and groups stay, above it.
    fn keep_line(&self, clears: bool) -> gtk::Widget {
        let line = gtk::Box::new(gtk::Orientation::Horizontal, 6);
        line.add_css_class("keep-line");
        line.set_size_request(-1, KEEP_LINE);
        line.set_margin_start(10);
        line.set_margin_end(10);
        let rule = gtk::Separator::new(gtk::Orientation::Horizontal);
        rule.set_hexpand(true);
        rule.set_valign(gtk::Align::Center);
        line.append(&rule);
        if !clears {
            return line.upcast();
        }
        let clear = gtk::Box::new(gtk::Orientation::Horizontal, 3);
        clear.add_css_class("keep-clear");
        let down = gtk::Label::new(Some("↓"));
        down.add_css_class("keep-arrow");
        clear.append(&down);
        clear.append(&gtk::Label::new(Some("Clear")));
        clear.set_tooltip_text(Some(&format!(
            "Close the tabs under the line. Pins and groups stay; {} brings them all back.",
            crate::shortcuts::with(|k| k.display("file.reopen"))
                .unwrap_or_else(|| "Reopen Closed Tab".into())
        )));
        // Drawn only under the pointer, as upstream's is.
        clear.set_visible(false);
        line.append(&clear);
        let hover = gtk::EventControllerMotion::new();
        let shown = clear.clone();
        hover.connect_enter(move |_, _, _| shown.set_visible(true));
        let shown = clear.clone();
        hover.connect_leave(move |_| shown.set_visible(false));
        line.add_controller(hover);
        let click = gtk::GestureClick::new();
        let browser = self.browser.clone();
        click.connect_released(move |_, _, _, _| browser.clear_tabs());
        clear.add_controller(click);
        line.upcast()
    }

    fn new_tab_row(&self) -> gtk::Widget {
        if crate::browser_tab_edit::icon_column() {
            // Icons only: the + alone, in a tile's place.
            let tile = gtk::Box::new(gtk::Orientation::Horizontal, 0);
            tile.add_css_class("icon-tile");
            tile.add_css_class("new-tab");
            tile.set_size_request(metrics::ICON_TILE as i32, metrics::ICON_TILE as i32);
            tile.set_halign(gtk::Align::Start);
            tile.set_margin_start(10);
            tile.set_margin_top(GAP);
            tile.set_tooltip_text(Some("New Tab"));
            let plus = gtk::Label::new(Some("+"));
            plus.add_css_class("plus");
            plus.set_hexpand(true);
            tile.append(&plus);
            let click = gtk::GestureClick::new();
            let browser = self.browser.clone();
            click.connect_released(move |_, _, _, _| browser.new_tab());
            tile.add_controller(click);
            return tile.upcast();
        }
        let row = gtk::Box::new(gtk::Orientation::Horizontal, 8);
        row.add_css_class("tab-row");
        row.add_css_class("new-tab");
        row.set_size_request(-1, row_height());
        let plus = gtk::Label::new(Some("+"));
        plus.set_size_request(15, 15);
        plus.add_css_class("plus");
        row.append(&plus);
        let l = gtk::Label::new(Some("New tab"));
        l.set_xalign(0.0);
        l.add_css_class("tab-title");
        row.append(&l);
        let click = gtk::GestureClick::new();
        let browser = self.browser.clone();
        click.connect_released(move |_, _, _, _| browser.new_tab());
        row.add_controller(click);
        row.upcast()
    }

    /// The tab's menu, on a right click.
    fn menu(&self, w: &impl IsA<gtk::Widget>, tab: &TabRef) {
        tab_menu(&self.browser, w, tab)
    }
}

/// TabMenu.swift's menu, on a row, a tile or a split's half (SplitTabHalf
/// opens the same one).
pub fn tab_menu(browser: &BrowserRef, w: &impl IsA<gtk::Widget>, tab: &TabRef) {
    {
        let click = gtk::GestureClick::new();
        click.set_button(3);
        let browser = browser.clone();
        let id = tab.id.clone();
        let pinned = tab.pin.borrow().is_some();
        let muted = tab.muted.get();
        let everywhere = tab.everywhere.get();
        let shares = browser.shows_shared_pins();
        let to_panel = tab.is_web() && !tab.shy;
        click.connect_pressed(move |gesture, _, x, y| {
            let Some(widget) = gesture.widget() else {
                return;
            };
            let menu = gtk::gio::Menu::new();
            menu.append(
                Some(if pinned { "Unpin Tab" } else { "Pin Tab" }),
                Some(&format!("win.tab-pin::{id}")),
            );
            // A square made a row, a row a square; a row into a folder.
            if pinned && crate::browser_pin_folders::shows_pin_rows() {
                let listed = browser
                    .tab(&id)
                    .is_some_and(|t| t.listed.get() == Some(true));
                menu.append(
                    Some(if listed {
                        "Show as Square"
                    } else {
                        "Show as Row"
                    }),
                    Some(&format!("win.pin-listed::{id}")),
                );
                let takes = browser.tab(&id).is_some_and(|t| browser.takes_folder(&t));
                // New Live Folder… on a square too, where it lands at the top
                // of the rows: it holds a feed, not this pin.
                if crate::browser_pin_folders::shows_pin_folders() {
                    let inside = if takes {
                        browser.tab(&id).and_then(|t| t.pin_folder.borrow().clone())
                    } else {
                        None
                    };
                    match inside {
                        Some(f) => {
                            let i = gtk::gio::MenuItem::new(Some("New Live Folder…"), None);
                            i.set_action_and_target_value(
                                Some("win.live-folder-new-in"),
                                Some(&f.to_variant()),
                            );
                            menu.append_item(&i);
                        }
                        None => {
                            menu.append(Some("New Live Folder…"), Some("win.live-folder-new-top"))
                        }
                    }
                }
                if takes && crate::browser_pin_folders::shows_pin_folders() {
                    let to = gtk::gio::Menu::new();
                    let i = gtk::gio::MenuItem::new(Some("New Folder"), None);
                    i.set_action_and_target_value(
                        Some("win.pin-folder-new"),
                        Some(&id.to_variant()),
                    );
                    to.append_item(&i);
                    let i = gtk::gio::MenuItem::new(Some("Top of Pinned Rows"), None);
                    i.set_action_and_target_value(
                        Some("win.pin-to-folder"),
                        Some(&format!("{id}|").to_variant()),
                    );
                    to.append_item(&i);
                    for (f, title) in crate::pin_folder_views::entries(&browser.pin_folders()) {
                        let i = gtk::gio::MenuItem::new(Some(&title), None);
                        i.set_action_and_target_value(
                            Some("win.pin-to-folder"),
                            Some(&format!("{id}|{}", f.id).to_variant()),
                        );
                        to.append_item(&i);
                    }
                    menu.append_submenu(Some("Move to Folder"), &to);
                }
            }
            // Pins every space shows (Pins.swift).
            if pinned && shares {
                if everywhere {
                    menu.append(
                        Some("Only in This Space"),
                        Some(&format!("win.pin-keep-here::{id}")),
                    );
                } else {
                    menu.append(
                        Some("Keep in Every Space"),
                        Some(&format!("win.pin-everywhere::{id}")),
                    );
                }
            }
            // Move to Group: all the picked tabs when it's one of them (TabBar.swift's groupMenu).
            if let Some(t) = browser.tab(&id).filter(|t| !pinned && !t.shy) {
                let moving = browser.carried(&t);
                let to = gtk::gio::Menu::new();
                to.append(Some("New Group"), Some(&format!("win.group-add::{id}")));
                let groups = browser.tab_groups.borrow().clone();
                let named = gtk::gio::Menu::new();
                for g in &groups {
                    if moving
                        .iter()
                        .all(|m| m.group_id.borrow().as_deref() == Some(g.id.as_str()))
                    {
                        continue;
                    }
                    let i = gtk::gio::MenuItem::new(Some(&g.name), None);
                    i.set_action_and_target_value(
                        Some("win.group-move"),
                        Some(&format!("{id}|{}", g.id).to_variant()),
                    );
                    named.append_item(&i);
                }
                to.append_section(None, &named);
                if moving.iter().any(|m| m.group_id.borrow().is_some()) {
                    let out = gtk::gio::Menu::new();
                    let i = gtk::gio::MenuItem::new(Some("Remove from Group"), None);
                    i.set_action_and_target_value(
                        Some("win.group-move"),
                        Some(&format!("{id}|").to_variant()),
                    );
                    out.append_item(&i);
                    to.append_section(None, &out);
                }
                menu.append_submenu(Some("Move to Group"), &to);
            }
            menu.append(
                Some("Duplicate Tab"),
                Some(&format!("win.tab-duplicate::{id}")),
            );
            // Only with small windows turned on in Settings › General:
            // someone who never asked for them never sees them (TabBar's
            // Open in Small Window).
            if crate::prefs::with(|p| p.little_links())
                && browser.tab(&id).is_some_and(|t| browser.liftable(&t))
            {
                menu.append(
                    Some("Open in Small Window"),
                    Some(&format!("win.tab-little::{id}")),
                );
            }
            // A web page, not a private tab's (SidePanel.openInSidePanel).
            if to_panel {
                menu.append(
                    Some("Open in Side Panel"),
                    Some(&format!("win.tab-side-panel::{id}")),
                );
            }
            menu.append(
                Some(if muted { "Unmute Tab" } else { "Mute Tab" }),
                Some(&format!("win.tab-mute::{id}")),
            );
            menu.append(Some("Rename Tab…"), Some(&format!("win.tab-rename::{id}")));
            // A pin's letter, typed into its square (App.swift's menu).
            if pinned {
                menu.append(
                    Some("Change Letter"),
                    Some(&format!("win.pin-letter::{id}")),
                );
            }
            let many = browser
                .tab(&id)
                .is_some_and(|t| browser.is_picked_among_others(&t));
            menu.append(
                Some(if many {
                    "Copy Addresses"
                } else {
                    "Copy Address"
                }),
                Some(&format!("win.tab-copy::{id}")),
            );
            // Site Information… (SiteCard.swift): the card hangs from the
            // tab's own row, which `site_card_anchor` finds (Side::new).
            if browser
                .tab(&id)
                .is_some_and(|t| crate::site_card::offers_site_information(&t))
            {
                menu.append(
                    Some("Site Information…"),
                    Some(&format!("win.tab-site-card::{id}")),
                );
            }
            // Several picked, and they could stand side by side: all of them
            // in one split (TabBar's "Open N Tabs in Split View").
            if let Some(t) = browser
                .tab(&id)
                .filter(|t| browser.is_picked_among_others(t))
                && let Some(picked) = browser.picked_split()
            {
                menu.append(
                    Some(&format!("Open {} Tabs in Split View", picked.len())),
                    Some(&format!("win.tabs-pair-picked::{id}")),
                );
            }
            // Another window, or a new one (TabBar's "Move to New Window").
            // A pin is in every window already, so it never moves.
            if !pinned {
                let others: Vec<(usize, String)> = crate::windows::all()
                    .iter()
                    .enumerate()
                    .filter(|(_, w)| !std::rc::Rc::ptr_eq(&w.browser, &browser))
                    .filter(|(_, w)| w.browser.profile == browser.profile)
                    .map(|(i, w)| (i, crate::windows::name_of(&w.browser)))
                    .collect();
                let may_make_one = browser.tabs.borrow().len() > 1;
                if others.is_empty() {
                    if may_make_one {
                        menu.append(
                            Some("Move to New Window"),
                            Some(&format!("win.tab-move-window::{id}")),
                        );
                    }
                } else {
                    let to = gtk::gio::Menu::new();
                    if may_make_one {
                        to.append(
                            Some("New Window"),
                            Some(&format!("win.tab-move-window::{id}")),
                        );
                    }
                    for (which, name) in others {
                        to.append(
                            Some(&name),
                            Some(&format!("win.tab-move-to-window::{id}|{which}")),
                        );
                    }
                    menu.append_submenu(Some("Move to Window"), &to);
                }
            }
            let closing = gtk::gio::Menu::new();
            // Several picked: every one of them, closed as one act, so a
            // single ⇧⌘T brings them back (TabBar's "Close N Tabs").
            let several = browser
                .tab(&id)
                .is_some_and(|t| browser.is_picked_among_others(&t));
            if several {
                let count = browser.picked_tabs().len();
                closing.append(
                    Some(&format!("Close {count} Tabs")),
                    Some("win.tabs-close-picked"),
                );
            }
            closing.append(
                Some(if pinned { "Put Tab Away" } else { "Close Tab" }),
                Some(&format!("win.tab-close::{id}")),
            );
            closing.append(
                Some("Close Other Tabs"),
                Some(&format!("win.tab-close-others::{id}")),
            );
            closing.append(
                Some("Close Tabs Below"),
                Some(&format!("win.tab-close-below::{id}")),
            );
            menu.append_section(None, &closing);
            let pop = gtk::PopoverMenu::from_model(Some(&menu));
            pop.set_parent(&widget);
            pop.set_has_arrow(false);
            pop.set_pointing_to(Some(&gdk::Rectangle::new(x as i32, y as i32, 1, 1)));
            pop.connect_closed(|p| {
                let p = p.clone();
                glib::idle_add_local_once(move || p.unparent());
            });
            pop.popup();
            let _ = &browser;
        });
        w.as_ref().add_controller(click);
    }
}

impl Side {
    /// A row dragged up or down the list moves its tab there.
    fn drag(&self, w: &gtk::Box, tab: &TabRef) {
        let source = gtk::DragSource::new();
        source.set_actions(gdk::DragAction::MOVE);
        let id = tab.id.clone();
        source
            .connect_prepare(move |_, _, _| Some(gdk::ContentProvider::for_value(&id.to_value())));
        crate::tab_lift::carry(&source, tab);
        // The drag told to TabDrag (TabBar's gesture): where it set off, in
        // the window content's coordinates; GTK's cancel, Escape included,
        // calls it off, and so does an end no drop here finished.
        let (b, id) = (self.browser.clone(), tab.id.clone());
        source.connect_drag_begin(move |s, _| {
            let Some(w) = s.widget() else { return };
            let (x, y) = s.point(s.current_sequence().as_ref()).unwrap_or((0.0, 0.0));
            let origin = w
                .root()
                .and_then(|r| r.dynamic_cast::<gtk::Window>().ok())
                .and_then(|r| r.child())
                .and_then(|c| w.compute_point(&c, &gtk::graphene::Point::new(x as f32, y as f32)))
                .map(|p| (p.x() as f64, p.y() as f64))
                .unwrap_or((x, y));
            crate::tab_drag::shared().start(&b, &id, origin);
            crate::pin_drop::carry(Some(&id));
        });
        let (id, b) = (tab.id.clone(), self.browser.clone());
        source.connect_drag_cancel(move |_, _, reason| {
            crate::tab_drag::shared().call_off(&id);
            crate::pin_drop::carry(None);
            // Let go where nothing of this application's took it: out into
            // a window of its own (Browser.dragOut). Wayland tells a window
            // nothing about where the pointer is outside it, so GTK's own
            // "no target" stands in for upstream's isPastEdge.
            if reason == gdk::DragCancelReason::NoTarget
                && let Some(t) = b.tab(&id)
            {
                let b = b.clone();
                glib::idle_add_local_once(move || {
                    b.move_to_window(&t, None);
                });
                return true;
            }
            false
        });
        let id = tab.id.clone();
        source.connect_drag_end(move |_, _, _| {
            crate::tab_drag::shared().call_off(&id);
            crate::pin_drop::carry(None);
        });
        w.add_controller(source);
        let id = tab.id.clone();
        crate::tab_drag::shared().register_widget(
            &self.browser,
            crate::tab_drag::Kind::Strip,
            w,
            move || Some(id.clone()),
        );
        let target = gtk::DropTarget::new(glib::Type::STRING, gdk::DragAction::MOVE);
        let browser = self.browser.clone();
        let onto = tab.id.clone();
        target.connect_drop(move |t, v, _, y| {
            let Ok(moved) = v.get::<String>() else {
                return false;
            };
            // Across the line between the pins and the tabs (PinDrop).
            if crate::pin_drop::land(&browser, &moved) {
                crate::tab_drag::shared().call_off(&moved);
                return true;
            }
            // A carried pair's half shown coming apart here: it leaves
            // the pair, in front of this tab (TabBar's onEnded, .strip).
            let (source, d, _) = crate::tab_drag::shared().finish(&browser, &moved);
            if let crate::tab_drag::Drop::Strip(before) = d {
                browser.drop_tab_into_strip(&source, before.as_deref());
                return true;
            }
            if moved == onto {
                return false;
            }
            // Dragged in from another window of this profile: it comes over
            // here first, and then lands where it was let go
            // (Browser.moveToWindow, the drop half).
            if browser.tab(&moved).is_none()
                && let Some((from, t)) = crate::windows::all()
                    .iter()
                    .filter(|w| !std::rc::Rc::ptr_eq(&w.browser, &browser))
                    .find_map(|w| w.browser.tab(&moved).map(|t| (w.browser.clone(), t)))
                && from.move_to_window(&t, Some(&browser))
                && let Some(to) = browser.index(&onto)
            {
                browser.move_tab(&moved, to);
                return true;
            }
            let (Some(m), Some(o)) = (browser.tab(&moved), browser.tab(&onto)) else {
                return false;
            };
            // Onto a group's tab: into the group beside it; a grouped tab
            // onto a loose one: out of its group in front of it
            // (Browser.move(_:toGroup:), move(_:outOfGroupBefore:)).
            if m.pin.borrow().is_none() && o.pin.borrow().is_none() {
                if let Some(g) = browser.group_of(&o) {
                    let after = t.widget().is_some_and(|w| y > w.height() as f64 / 2.0);
                    let target = crate::tab_groups::GroupDropTarget {
                        group: g,
                        member: Some(onto.clone()),
                        after,
                    };
                    browser.move_to_target(&m, &target, false);
                    return true;
                }
                if browser.group_of(&m).is_some() {
                    browser.move_out_of_group(&m, Some(&onto));
                    return true;
                }
            }
            if let Some(to) = browser.index(&onto) {
                browser.move_tab(&moved, to);
            }
            true
        });
        w.add_controller(target);
    }
}

#[cfg(test)]
mod icon_tests {
    use crate::move_picked::tests::on_webkit;

    /// IconColumnTests: a fixed narrow width, a pulled width kept, not
    /// used; the tooltip is the title, then what the row says at rest.
    #[test]
    fn tiles_of_a_fixed_narrow_width() {
        let (sidebar, icons) = crate::prefs::with(|p| (p.sidebar(), p.side_icons()));
        crate::prefs::with(|p| {
            p.set_sidebar(true);
            p.set_side_icons(true);
        });
        let width = crate::prefs::with(|p| p.column_width());
        let kept = crate::prefs::with(|p| p.side_width());
        crate::prefs::with(|p| {
            p.set_sidebar(sidebar);
            p.set_side_icons(icons);
        });
        assert_eq!(width, crate::design::metrics::ICON_COLUMN);
        assert!(
            kept >= crate::design::metrics::SIDE_MIN,
            "a pulled width is kept, not used"
        );
    }

    #[test]
    fn the_tip_is_the_title_then_the_address() {
        on_webkit(|| {
            let t = crate::tab::Tab::new(false, "test-icons");
            t.restore("https://example.com/four", "four", None);
            assert_eq!(super::icon_tip(&t, None), "four");
            let rest = crate::at_rest::AtRest::said(Some("https://example.com/four"), true);
            let tip = super::icon_tip(&t, rest.as_ref());
            assert!(
                tip.starts_with("four\n") && tip.contains("example.com"),
                "{tip}"
            );
            let blank = crate::tab::Tab::new(false, "test-icons");
            assert_eq!(super::icon_tip(&blank, None), "New Tab");
        });
    }
}

#[cfg(test)]
mod space_row_tests {
    use super::space_row_key;

    #[test]
    fn the_row_is_drawn_again_only_when_a_space_itself_changes() {
        let two = [("a", "Home", "house"), ("b", "Work", "briefcase")];
        let key = |s: &[(&'static str, &'static str, &'static str)], badge| {
            space_row_key(s.iter().copied(), badge)
        };
        assert_eq!(key(&two, false), key(&two, false));
        assert_ne!(key(&two, false), key(&two, true));
        assert_ne!(key(&two, false), key(&[("a", "Home", "house")], false));
        assert_ne!(
            key(&two, false),
            key(&[("a", "Home", "house"), ("b", "Play", "briefcase")], false)
        );
        assert_ne!(
            key(&two, false),
            key(&[("a", "Home", "house"), ("b", "Work", "star")], false)
        );
        assert_ne!(
            key(&two, false),
            key(&[("b", "Work", "briefcase"), ("a", "Home", "house")], false)
        );
    }
}

#[cfg(test)]
mod pin_cell_tests {
    use super::{PIN_GAP, PIN_TILE, pin_cells, pin_rows};

    /// SideBar.pinRows: as even as can be, the longer rows first.
    #[test]
    fn rows_share_the_pins_evenly() {
        assert!(pin_rows(0, 4).is_empty());
        assert_eq!(pin_rows(1, 4), vec![1]);
        assert_eq!(pin_rows(4, 4), vec![4]);
        assert_eq!(pin_rows(5, 4), vec![3, 2]);
        assert_eq!(pin_rows(9, 4), vec![3, 3, 3]);
        assert_eq!(pin_rows(3, 0), vec![1, 1, 1], "at least one a row");
    }

    /// Side.pinCells: a lone pin keeps three places, so it is a wide,
    /// short button a third of the row, not a small square.
    #[test]
    fn a_lone_pin_is_a_third_of_the_row() {
        let room = 200.0;
        let cells = pin_cells(1, room);
        assert_eq!(cells.len(), 1);
        let c = cells[0];
        assert_eq!((c.x, c.y), (0.0, 0.0));
        assert!((c.width - (room - 2.0 * PIN_GAP) / 3.0).abs() < 1e-9);
        assert_eq!(c.height, PIN_TILE as f64);
    }

    /// Each row fills edge to edge, and no row is taller than the square.
    #[test]
    fn a_row_fills_the_width() {
        let room = 200.0;
        let cells = pin_cells(3, room);
        assert_eq!(cells.len(), 3);
        let last = cells[2];
        assert!(
            (last.x + last.width - room).abs() < 1e-9,
            "the row ends at the edge"
        );
        assert!(
            cells
                .iter()
                .all(|c| c.y == 0.0 && c.height <= PIN_TILE as f64)
        );
        let two = pin_cells(5, room);
        assert_eq!(two.iter().filter(|c| c.y == 0.0).count(), 3);
        assert_eq!(two[3].y, PIN_TILE as f64 + PIN_GAP);
        assert!(
            (two[4].x + two[4].width - room).abs() < 1e-9,
            "a shorter row fills too"
        );
    }

    /// Never more than three to a row, however wide the column (the user's
    /// call: four in a row looks cluttered).
    #[test]
    fn at_most_three_to_a_row() {
        for n in 1..=12 {
            let cells = pin_cells(n, 400.0);
            let mut ys: Vec<f64> = cells.iter().map(|c| c.y).collect();
            ys.dedup();
            for y in ys {
                assert!(cells.iter().filter(|c| c.y == y).count() <= 3, "{n} pins");
            }
        }
        assert_eq!(pin_cells(6, 400.0).iter().filter(|c| c.y == 0.0).count(), 3);
    }

    /// A narrow column fits fewer to a row, never fewer than one.
    #[test]
    fn a_narrow_column_fits_fewer() {
        assert_eq!(pin_cells(4, 80.0).iter().filter(|c| c.y == 0.0).count(), 2);
        assert_eq!(pin_cells(2, 10.0).len(), 2);
        assert!(pin_cells(2, 10.0).iter().all(|c| c.width >= 20.0));
    }
}
