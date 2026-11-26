//! Port of Side.swift (the column of tabs down the side), with the pin
//! squares from Pins.swift and the row's mark from Icons.swift (`Mark`).

use crate::browser::{BrowserRef, Event};
use crate::prefs;
use crate::tab::{Change, TabRef};
use gtk::prelude::*;
use gtk::{gdk, glib};
use std::cell::RefCell;
use std::rc::Rc;

/// Gap between rows (SideBar.gap).
pub const GAP: i32 = 2;
/// A pin square's side (Pins: 34 points, letter 12, corners 9).
pub const PIN_TILE: i32 = 34;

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

pub struct Side {
    pub root: gtk::Box,
    pins: gtk::FlowBox,
    list: gtk::Box,
    browser: BrowserRef,
    rows: RefCell<Vec<(String, gtk::Widget)>>,
    space_row: gtk::Box,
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
        band.append(&crate::lights::controls());
        let helm = crate::stage::helm(browser);
        band.append(&helm);
        let room = gtk::Box::new(gtk::Orientation::Horizontal, 0);
        room.set_hexpand(true);
        band.append(&room);
        band.append(&crate::lights::end_controls());
        let handle = gtk::WindowHandle::new();
        handle.set_child(Some(&band));
        root.append(&handle);
        // Always show the address bar: at the top of the column, a tab tall.
        let line = crate::address_line::new(browser, row_height(), false);
        line.set_margin_bottom(GAP);
        root.append(&line);

        let pins = gtk::FlowBox::new();
        pins.add_css_class("pins");
        pins.set_selection_mode(gtk::SelectionMode::None);
        pins.set_homogeneous(true);
        pins.set_min_children_per_line(4);
        pins.set_max_children_per_line(12);
        pins.set_column_spacing(10);
        pins.set_row_spacing(10);
        root.append(&pins);

        let list = gtk::Box::new(gtk::Orientation::Vertical, GAP);
        list.add_css_class("side-list");
        let scroller = gtk::ScrolledWindow::new();
        scroller.set_policy(gtk::PolicyType::Never, gtk::PolicyType::Automatic);
        scroller.set_vexpand(true);
        scroller.set_child(Some(&list));
        root.append(&scroller);
        // A right-click where nothing else answers it (ColumnMenu.swift).
        crate::column_menu::attach(&scroller);
        crate::column_menu::attach(&handle);

        // The foot: Settings, and the spaces' buttons with + for a new one.
        let foot = gtk::Box::new(gtk::Orientation::Horizontal, 0);
        foot.add_css_class("side-foot");
        let settings = crate::stage::door("emblem-system-symbolic", "Settings");
        settings.set_action_name(Some("win.settings"));
        foot.append(&settings);
        let room = gtk::Box::new(gtk::Orientation::Horizontal, 0);
        room.set_hexpand(true);
        foot.append(&room);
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
            list,
            browser: browser.clone(),
            rows: RefCell::new(vec![]),
            space_row,
        });
        let weak = Rc::downgrade(&side);
        browser.watch(move |_, e| {
            let Some(s) = weak.upgrade() else { return };
            match e {
                Event::Tabs | Event::Active => s.rebuild(),
                Event::Space => {
                    s.rebuild();
                    s.spaces();
                }
                Event::Tab(
                    id,
                    Change::Title | Change::Icon | Change::Pin | Change::Address | Change::Built,
                ) => s.refresh(id),
                Event::Tab(id, Change::Loading) if s.spinning(id) => s.refresh(id),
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
        while let Some(c) = self.space_row.first_child() {
            self.space_row.remove(&c);
        }
        let spaces = self.browser.spaces();
        self.space_row.set_visible(spaces.len() > 1);
        let here = self.browser.space.borrow().clone();
        let root = self.root.clone();
        for s in spaces {
            let b = crate::stage::door(crate::spaces::gtk_icon(s.symbol()), &s.name);
            if s.id == here {
                b.add_css_class("live");
            }
            let browser = self.browser.clone();
            let id = s.id.clone();
            b.connect_clicked(move |_| browser.switch_space(&id));
            let click = gtk::GestureClick::new();
            click.set_button(3);
            let id = s.id.clone();
            let first = s.is_first();
            let b2 = b.clone();
            click.connect_pressed(move |_, _, _, _| {
                let menu = gtk::gio::Menu::new();
                menu.append(
                    Some("Rename Space…"),
                    Some(&format!("win.space-rename::{id}")),
                );
                let colours = gtk::gio::Menu::new();
                for (i, name) in crate::spaces::COLOUR_NAMES.iter().enumerate() {
                    colours.append(Some(name), Some(&format!("win.space-colour::{id}|{i}")));
                }
                menu.append_submenu(Some("Colour"), &colours);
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
                let pop = gtk::PopoverMenu::from_model(Some(&menu));
                pop.set_parent(&b2);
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
        // The column wears the space's colour, faintly (Spaces.wash).
        let space = self.browser.space();
        for i in 1..6 {
            root.remove_css_class(&format!("wash-{i}"));
        }
        if crate::spaces::wash(space.colour, crate::style::dark()).is_some() {
            root.add_css_class(&format!("wash-{}", space.colour));
        }
    }

    fn rebuild(&self) {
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
                PinRowLine::Folder(f, d) => self.list.append(&crate::pin_folder_views::heading(
                    &self.browser,
                    f,
                    *d,
                    row_height(),
                )),
                PinRowLine::Pin(t, d) => {
                    let w = self.row(t, active.as_deref() == Some(t.id.as_str()));
                    w.set_margin_start(*d as i32 * crate::pin_folder_views::INDENT);
                    self.list.append(&w);
                    rows.push((t.id.clone(), w));
                }
                PinRowLine::Item(it, _, d) => self.list.append(&crate::pin_folder_views::post(
                    &self.browser,
                    it,
                    *d,
                    row_height(),
                )),
            }
        }
        if !lines.is_empty() {
            let rule = gtk::Separator::new(gtk::Orientation::Horizontal);
            rule.add_css_class("pin-rows-rule");
            self.list.append(&rule);
        }
        for t in self.browser.ordinary() {
            let w = self.row(&t, active.as_deref() == Some(t.id.as_str()));
            self.list.append(&w);
            rows.push((t.id.clone(), w));
        }
        self.list.append(&self.new_tab_row());
        *self.rows.borrow_mut() = rows;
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

    fn refresh(&self, _id: &str) {
        self.rebuild();
    }

    fn pin(&self, tab: &TabRef, live: bool) -> gtk::Widget {
        let b = gtk::Button::new();
        b.add_css_class("pin");
        if live {
            b.add_css_class("live");
        }
        b.set_size_request(PIN_TILE, PIN_TILE);
        b.set_tooltip_text(Some(&tab.label()));
        let show_icons = prefs::with(|p| p.glyph()) == prefs::Glyph::Icons;
        if let (true, Some(_)) = (show_icons, tab.icon.borrow().as_ref()) {
            // The page's count hung from the icon (UnreadBadge.swift).
            let icon = mark(tab, 16);
            b.set_child(Some(&crate::unread_badge::hang(
                &icon,
                crate::unread_badge::unread(tab),
                16,
            )));
        } else {
            let l = gtk::Label::new(Some(
                &tab.pin.borrow().clone().unwrap_or_else(|| tab.monogram()),
            ));
            l.add_css_class("pin-letter");
            b.set_child(Some(&l));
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
        b.upcast()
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
        row.set_size_request(-1, row_height());
        if !tab.is_blank() {
            row.append(&mark(
                tab,
                if prefs::with(|p| p.roomy_tabs()) {
                    17
                } else {
                    15
                },
            ));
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
        row.append(&crate::at_rest::title_at_rest(&title, rest, true, &row));
        if tab.loading.get() {
            let spin = gtk::Spinner::new();
            spin.set_spinning(true);
            spin.set_size_request(12, 12);
            row.append(&spin);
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

        let click = gtk::GestureClick::new();
        click.set_button(0);
        let browser = self.browser.clone();
        let id = tab.id.clone();
        click.connect_released(move |g, _, _, _| match g.current_button() {
            2 => browser.close(&id),
            1 => browser.select(&id),
            _ => {}
        });
        row.add_controller(click);
        self.menu(&row, tab);
        self.drag(&row, tab);
        row.upcast()
    }

    fn new_tab_row(&self) -> gtk::Widget {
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
        let click = gtk::GestureClick::new();
        click.set_button(3);
        let browser = self.browser.clone();
        let id = tab.id.clone();
        let pinned = tab.pin.borrow().is_some();
        let muted = tab.muted.get();
        let everywhere = tab.everywhere.get();
        let shares = browser.shows_shared_pins();
        let w2 = w.as_ref().clone();
        click.connect_pressed(move |_, _, x, y| {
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
            menu.append(
                Some("Duplicate Tab"),
                Some(&format!("win.tab-duplicate::{id}")),
            );
            menu.append(
                Some(if muted { "Unmute Tab" } else { "Mute Tab" }),
                Some(&format!("win.tab-mute::{id}")),
            );
            menu.append(Some("Rename Tab…"), Some(&format!("win.tab-rename::{id}")));
            menu.append(Some("Copy Address"), Some(&format!("win.tab-copy::{id}")));
            let closing = gtk::gio::Menu::new();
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
            pop.set_parent(&w2);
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

    /// A row dragged up or down the list moves its tab there.
    fn drag(&self, w: &gtk::Box, tab: &TabRef) {
        let source = gtk::DragSource::new();
        source.set_actions(gdk::DragAction::MOVE);
        let id = tab.id.clone();
        source
            .connect_prepare(move |_, _, _| Some(gdk::ContentProvider::for_value(&id.to_value())));
        crate::tab_lift::carry(&source, tab);
        w.add_controller(source);
        let target = gtk::DropTarget::new(glib::Type::STRING, gdk::DragAction::MOVE);
        let browser = self.browser.clone();
        let onto = tab.id.clone();
        target.connect_drop(move |_, v, _, _| {
            let Ok(moved) = v.get::<String>() else {
                return false;
            };
            if moved == onto {
                return false;
            }
            if let Some(to) = browser.index(&onto) {
                browser.move_tab(&moved, to);
            }
            true
        });
        w.add_controller(target);
    }
}
