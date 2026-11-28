//! Port of TabBar.swift: the tabs across the top, when they aren't down the
//! side. "The only chrome there is": the helm, the pins as squares, then the
//! titles, the live one in a grey pill, and + at the end. A 30-point band in
//! a 52-point strip (36 with Settings › Appearance › Shorter tab bar).

use crate::browser::{BrowserRef, Event};
use crate::design::metrics;
use crate::prefs;
use crate::tab::{Change, TabRef};
use gtk::glib;
use gtk::prelude::*;
use std::rc::Rc;

pub const BAND: i32 = 30;

pub struct TabBar {
    pub root: gtk::WindowHandle,
    row: gtk::Box,
    browser: BrowserRef,
}

impl TabBar {
    pub fn new(browser: &BrowserRef) -> Rc<TabBar> {
        let strip = gtk::Box::new(gtk::Orientation::Horizontal, metrics::TAB_GAP as i32);
        strip.add_css_class("tab-bar");
        let compact = prefs::with(|p| p.compact_strip());
        strip.set_size_request(-1, metrics::strip(compact, false) as i32);
        strip.append(&crate::lights::controls());
        strip.append(&crate::stage::helm(browser));
        let line = crate::address_line::new(browser, BAND, true);
        line.set_valign(gtk::Align::Center);
        line.set_margin_start(8);
        strip.append(&line);
        let row = gtk::Box::new(gtk::Orientation::Horizontal, metrics::TAB_GAP as i32);
        row.set_hexpand(true);
        row.set_margin_start(8);
        row.set_margin_end(8);
        row.set_valign(gtk::Align::Center);
        strip.append(&row);
        strip.append(&crate::lights::end_controls());
        let root = gtk::WindowHandle::new();
        root.set_child(Some(&strip));
        let bar = Rc::new(TabBar {
            root,
            row,
            browser: browser.clone(),
        });
        let w = Rc::downgrade(&bar);
        browser.watch(move |_, e| {
            if let Some(b) = w.upgrade()
                && matches!(
                    e,
                    Event::Tabs
                        | Event::Active
                        | Event::TabEdit
                        | Event::Space
                        | Event::Tab(
                            _,
                            Change::Title | Change::Icon | Change::Pin | Change::Built
                        )
                )
            {
                b.rebuild();
            }
        });
        bar.rebuild();
        bar
    }

    fn rebuild(&self) {
        while let Some(c) = self.row.first_child() {
            self.row.remove(&c);
        }
        let active = self.browser.active().map(|t| t.id.clone());
        for t in self.browser.pins() {
            self.row
                .append(&self.pin(&t, active.as_deref() == Some(t.id.as_str())));
        }
        // Each tab 186 wide, shrinking together to fit, never under 36.
        // A split's later pages stand in no place of their own: the pair
        // is one item where its first page would be (Browser.displayedTabs).
        let tabs: Vec<TabRef> = self
            .browser
            .displayed_tabs()
            .into_iter()
            .filter(|t| t.pin.borrow().is_none())
            .collect();
        let pins = self.browser.pins().len() as f64;
        let spring = gtk::Box::new(gtk::Orientation::Horizontal, 0);
        let _ = &spring;
        let room = (self.root.width().max(900) as f64)
            - metrics::HELM
            - 16.0
            - pins * (metrics::PIN_WIDTH + metrics::TAB_GAP)
            - metrics::PLUS_WIDTH;
        let mut each = if tabs.is_empty() {
            metrics::TAB_WIDTH
        } else {
            (room / tabs.len() as f64 - metrics::TAB_GAP)
                .clamp(metrics::TAB_MIN_WIDTH, metrics::TAB_WIDTH)
        };
        // TabBar.pairWidthExtra: a pair takes more of the strip than one
        // tab, so the tabs beside it take what is left.
        let extra = self.pair_width_extra(&tabs, each);
        if extra > 0.0 && !tabs.is_empty() {
            each = ((room - extra) / tabs.len() as f64 - metrics::TAB_GAP)
                .clamp(metrics::TAB_MIN_WIDTH, metrics::TAB_WIDTH);
        }
        for t in tabs {
            let (w, wide) = self.tab_or_pair(&t, active.as_deref(), each);
            w.set_size_request(wide as i32, BAND);
            // A title's expand would spread to its tab: tabs keep their width.
            w.set_hexpand(false);
            self.row.append(&w);
        }
        let plus = crate::stage::door("list-add-symbolic", "New Tab");
        plus.set_halign(gtk::Align::Start);
        plus.set_action_name(Some("win.new-tab"));
        plus.set_size_request(metrics::PLUS_WIDTH as i32, BAND);
        self.row.append(&plus);
    }

    fn pin(&self, t: &TabRef, live: bool) -> gtk::Widget {
        let b = gtk::Button::new();
        b.add_css_class("strip-pin");
        if live {
            b.add_css_class("live");
        }
        b.set_size_request(metrics::PIN_WIDTH as i32, BAND);
        b.set_child(Some(&crate::side::mark(t, metrics::TAB_MARK as i32)));
        b.set_tooltip_text(Some(&t.label()));
        let (br, id) = (self.browser.clone(), t.id.clone());
        b.connect_clicked(move |_| br.select(&id));
        b.upcast()
    }

    /// TabBar.pairWidthExtra: what the pairs in the row take over and above
    /// one tab each.
    fn pair_width_extra(&self, tabs: &[TabRef], base: f64) -> f64 {
        let ids: std::collections::HashSet<&str> = tabs.iter().map(|t| t.id.as_str()).collect();
        self.browser
            .splits
            .borrow()
            .iter()
            .filter(|p| {
                p.tabs.len() > 1 && p.tabs.first().is_some_and(|f| ids.contains(f.as_str()))
            })
            .map(|p| crate::split_tab_item::item_width(base, p.tabs.len()) - base)
            .sum()
    }

    /// TabBar.rowItem: a split in one place in the row, its pages side by
    /// side (SplitTabItem.swift); anything else as its own tab.
    fn tab_or_pair(&self, t: &TabRef, active: Option<&str>, each: f64) -> (gtk::Widget, f64) {
        let pair = self
            .browser
            .split_for(&t.id)
            .filter(|p| p.tabs.first().map(String::as_str) == Some(t.id.as_str()));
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
            // The half being typed in takes the room a field needs.
            let editing = pages
                .iter()
                .any(|p| self.browser.editing_tab().as_deref() == Some(p.id.as_str()));
            let width = if editing {
                340f64.min(self.root.width().max(900) as f64)
            } else {
                crate::split_tab_item::item_width(each, pair.tabs.len())
            };
            let lit = active.is_some_and(|a| pair.contains(a));
            let w = crate::split_tab_item::item(
                &self.browser,
                &pages,
                Some(width),
                BAND as f64,
                lit,
                active,
                true,
            );
            return (w, width);
        }
        (self.tab(t, active == Some(t.id.as_str()), each), each)
    }

    /// TabPill.titleRoom: what the title gets — the tab, less its own parts
    /// (Metrics.tabFixed), less the signs before the title that stay while
    /// the page does. The shortcut numbers and the cross under the pointer
    /// come and go, and the tab doesn't change shape for them.
    fn title_room(t: &TabRef, width: f64) -> f64 {
        let mut room = width - metrics::TAB_FIXED;
        if t.is_blank() {
            room += metrics::TAB_MARK + metrics::TAB_SPACING;
        }
        if t.shy {
            room -= metrics::TAB_GLYPH + metrics::TAB_SPACING;
        }
        room
    }

    fn tab(&self, t: &TabRef, live: bool, room: f64) -> gtk::Widget {
        let b = gtk::Box::new(gtk::Orientation::Horizontal, metrics::TAB_SPACING as i32);
        b.add_css_class("strip-tab");
        if live {
            b.add_css_class("live");
        }

        // The tab's address, or its name, typed in the tab (TabAddressField).
        let editing = self.browser.editing_tab().as_deref() == Some(t.id.as_str());
        if editing {
            b.append(&address_field(&self.browser));
        }
        if !t.is_blank() && !editing {
            b.append(&crate::side::mark(t, metrics::TAB_MARK as i32));
        }
        let title = gtk::Label::new(Some(&t.label()));
        title.add_css_class("tab-title");
        title.set_ellipsize(gtk::pango::EllipsizeMode::End);
        title.set_xalign(0.0);
        title.set_hexpand(true);
        title.set_width_chars(1);
        // Where there is room for the site beside its lock and port; a
        // warning however little room there is (TabBar's rest).
        // Where there is room for the site's name beside its lock and port:
        // a name cut down to "…" says nothing, so the title stands in for
        // it. A warning is said however little room there is (TabPill.rest).
        let rest = if live && !self.browser.editing.get() {
            crate::at_rest::AtRest::said(
                t.rest_address().as_deref(),
                crate::prefs::with(|p| p.shows_address()),
            )
            .filter(|said| {
                said.warns()
                    || Self::title_room(t, room) - crate::at_rest::beside_name(said, 12.5)
                        >= metrics::TAB_TITLE_ROOM
            })
        } else {
            None
        };
        if !editing {
            b.append(&crate::at_rest::title_at_rest(&title, rest, false, &b));
        }
        let close = gtk::Button::from_icon_name("window-close-symbolic");
        close.add_css_class("tab-close");
        close.set_valign(gtk::Align::Center);
        let (br, id) = (self.browser.clone(), t.id.clone());
        close.connect_clicked(move |_| br.close(&id));
        b.append(&close);
        let click = gtk::GestureClick::new();
        click.set_button(0);
        let (br, id) = (self.browser.clone(), t.id.clone());
        click.connect_released(move |g, _, _, _| match g.current_button() {
            2 => br.close(&id),
            1 => {
                if br.editing_tab().as_deref() == Some(id.as_str()) {
                    return;
                }
                // The tab you're on turns into its address (TabBar's OneClick).
                match br.tab(&id) {
                    Some(t) if br.active().is_some_and(|a| a.id == id) => {
                        br.begin_tab_edit(&t, None)
                    }
                    _ => br.select(&id),
                }
            }
            _ => {}
        });
        b.add_controller(click);
        b.upcast()
    }
}

/// TabBar.swift's TabAddressField: the address (or the name) typed in the
/// tab itself, the column's row or a tab across the top. Return commits,
/// Escape lets go, ↓↑ walk the list under it, and a press anywhere else
/// keeps what was typed, as Return does.
pub fn address_field(browser: &BrowserRef) -> gtk::Entry {
    use std::cell::Cell;
    let field = gtk::Entry::new();
    field.add_css_class("tab-address-field");
    field.set_has_frame(false);
    field.set_hexpand(true);
    field.set_width_chars(1);
    field.set_text(&browser.tab_draft());
    // The tab whose edit this field was made for. A field going away
    // late, as its row settles, ends only its own edit (#1310).
    let tab = browser.editing_tab();
    let typing = Rc::new(Cell::new(false));
    // A key that takes letters off: the field mustn't put the same
    // letters straight back as a completion, or it can't be shortened.
    let deleting = Rc::new(Cell::new(false));

    let (b, t, d) = (browser.clone(), typing.clone(), deleting.clone());
    field.connect_changed(move |f| {
        if t.get() {
            return;
        }
        t.set(true);
        let text = f.text().to_string();
        let ending = b.tab_typed(&text);
        // The rest of a place you have been, typed in selected, as ⌘L's
        // field does: the next key replaces it and Return takes it.
        if !d.get()
            && let Some(ending) = ending
        {
            f.set_text(&format!("{text}{ending}"));
            let start = text.chars().count() as i32;
            f.select_region(start, -1);
        }
        d.set(false);
        b.set_tab_draft(&f.text());
        t.set(false);
    });

    let keys = gtk::EventControllerKey::new();
    keys.set_propagation_phase(gtk::PropagationPhase::Capture);
    let (b, d, f) = (browser.clone(), deleting.clone(), field.downgrade());
    keys.connect_key_pressed(move |_, key, _, _| {
        use gtk::gdk::Key;
        let Some(f) = f.upgrade() else {
            return glib::Propagation::Proceed;
        };
        match key {
            Key::Return | Key::KP_Enter => {
                // The edit stays open when Return has nowhere to go.
                let win = f.root();
                if let Some(command) = b.commit_tab_edit(None)
                    && let Some(win) = win
                {
                    command.run(&b, &win);
                }
                glib::Propagation::Stop
            }
            Key::Escape => {
                b.cancel_tab_edit();
                glib::Propagation::Stop
            }
            Key::Down if !b.tab_offers().is_empty() => {
                b.walk_tab(1);
                glib::Propagation::Stop
            }
            Key::Up if !b.tab_offers().is_empty() => {
                b.walk_tab(-1);
                glib::Propagation::Stop
            }
            Key::BackSpace | Key::Delete | Key::KP_Delete => {
                d.set(true);
                glib::Propagation::Proceed
            }
            _ => glib::Propagation::Proceed,
        }
    });
    field.add_controller(keys);

    // Clicking anywhere else keeps what was typed, as Return does.
    let focus = gtk::EventControllerFocus::new();
    let (b, id) = (browser.clone(), tab.clone());
    focus.connect_leave(move |_| {
        let (b, id) = (b.clone(), id.clone());
        glib::idle_add_local_once(move || b.finish_tab_edit_of(id.as_deref()));
    });
    field.add_controller(focus);

    // A press on something that takes no focus — the strip's empty
    // stretch, the column below the rows — leaves the field focused and
    // editing, so presses are watched for while it is there: one anywhere
    // but in the field ends the edit the same way. The press itself goes
    // on to what it was for.
    let (b, id) = (browser.clone(), tab.clone());
    field.connect_map(move |f| {
        let Some(root) = f.root() else { return };
        let watch = gtk::GestureClick::new();
        watch.set_button(0);
        watch.set_propagation_phase(gtk::PropagationPhase::Capture);
        let (b, id, fw) = (b.clone(), id.clone(), f.downgrade());
        watch.connect_pressed(move |g, _, x, y| {
            let Some(f) = fw.upgrade() else { return };
            let inside = g
                .widget()
                .and_then(|w| w.compute_point(&f, &gtk::graphene::Point::new(x as f32, y as f32)))
                .is_some_and(|p| f.contains(p.x() as f64, p.y() as f64));
            if !inside {
                let (b, id) = (b.clone(), id.clone());
                glib::idle_add_local_once(move || b.finish_tab_edit_of(id.as_deref()));
            }
        });
        root.add_controller(watch.clone());
        let held = std::cell::RefCell::new(Some((root, watch)));
        f.connect_unmap(move |_| {
            if let Some((root, watch)) = held.borrow_mut().take() {
                root.remove_controller(&watch);
            }
        });
        // The caret in the field, everything in it selected.
        f.grab_focus();
        f.select_region(0, -1);
    });
    // The list of places once something is typed (TabOffers.swift).
    if !browser.renaming_tab() {
        crate::tab_offers::follow(browser, &field);
    }
    field
}
