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
    tabs: std::cell::RefCell<Vec<(String, gtk::Widget)>>,
    browser: BrowserRef,
    /// The width the tabs were last laid out in, so a window being dragged
    /// wider or narrower lays them out again and nothing else does.
    laid_out_in: std::cell::Cell<i32>,
}

impl TabBar {
    pub fn new(browser: &BrowserRef) -> Rc<TabBar> {
        let strip = gtk::Box::new(gtk::Orientation::Horizontal, metrics::TAB_GAP as i32);
        strip.add_css_class("tab-bar");
        let compact = prefs::with(|p| p.compact_strip());
        strip.set_size_request(-1, metrics::strip(compact, false) as i32);
        let lights = crate::lights::controls(6);
        strip.append(&lights);
        // None in full screen (TabBar.lights: the tabs start 12 in).
        crate::lights::on_full_screen(&strip, move |full| lights.set_visible(!full));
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
        // Tabs shrink together to fit and never widen the window: the row's
        // own width is what the window gives it, not the sum of its tabs
        // (TabBar lays the strip out in the width it has).
        let held = gtk::ScrolledWindow::new();
        held.set_policy(gtk::PolicyType::External, gtk::PolicyType::Never);
        held.set_propagate_natural_width(false);
        held.set_hexpand(true);
        held.set_child(Some(&row));
        strip.append(&held);
        let root = gtk::WindowHandle::new();
        root.set_child(Some(&strip));
        let bar = Rc::new(TabBar {
            root,
            row,
            tabs: Default::default(),
            browser: browser.clone(),
            laid_out_in: std::cell::Cell::new(0),
        });
        // Settings.swift:740–745. Only the active tab exchanges its title
        // for the site. Rebuild also applies AtRest's warning and fit rules.
        let weak = Rc::downgrade(&bar);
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
            if let Some((_, row)) = view.tabs.borrow().iter().find(|(id, _)| *id == tab.id) {
                crate::at_rest::glide_title(row);
            }
        });
        let w = Rc::downgrade(&bar);
        bar.row.connect_notify_local(Some("width"), move |row, _| {
            if let Some(b) = w.upgrade()
                && row.width() > 1
                && b.laid_out_in.get() != row.width()
            {
                b.rebuild();
            }
        });
        let w = Rc::downgrade(&bar);
        browser.watch(move |_, e| {
            if let Some(b) = w.upgrade()
                && matches!(
                    e,
                    Event::Tabs
                        | Event::PaneQuestions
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
        let old = crate::motion_run::RowPositions::capture(&self.row, &self.tabs.borrow());
        let mut rows = Vec::new();
        self.laid_out_in.set(self.row.width());
        while let Some(c) = self.row.first_child() {
            self.row.remove(&c);
        }
        let active = self.browser.active().map(|t| t.id.clone());
        for t in self.browser.pins() {
            let pin = self.pin(&t, active.as_deref() == Some(t.id.as_str()));
            self.row.append(&pin);
            rows.push((t.id.clone(), pin));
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
        let room = (if self.row.width() > 1 {
            self.row.width()
        } else {
            self.root.width().max(900) - metrics::HELM as i32
        } as f64)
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
            rows.push((t.id.clone(), w));
        }
        let plus = crate::stage::door("list-add-symbolic", "New Tab");
        plus.set_halign(gtk::Align::Start);
        plus.set_action_name(Some("win.new-tab"));
        plus.set_size_request(metrics::PLUS_WIDTH as i32, BAND);
        self.row.append(&plus);
        for (_, row) in &rows {
            crate::motion_run::tab_give(row);
        }
        old.settle(&self.row, &rows);
        self.tabs.replace(rows);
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
        room_for_title(
            width,
            t.is_blank(),
            t.shy,
            !t.blocked_popups.borrow().is_empty(),
        )
    }

    /// TabPill.compact: too narrow for a title — the site's mark alone, the
    /// title in the tooltip. A cross on something this small would be what
    /// a click to pick the tab lands on, so only the tab you're on,
    /// already picked, wears one, in place of its mark while the pointer is
    /// on it, as in Chrome.
    ///
    /// Too narrow is less room for the title than Metrics.tabTitleRoom,
    /// three letters or so: past that the title was a lone "…" beside
    /// the mark, which said nothing the mark alone doesn't.
    fn compact(t: &TabRef, width: f64, editing: bool) -> bool {
        !editing && t.pin.borrow().is_none() && Self::title_room(t, width) < metrics::TAB_TITLE_ROOM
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
        let compact = Self::compact(t, room, editing);
        // A compact tab's mark goes in the slot at the end, under the
        // cross, not before the title it has no room for.
        let mark: Option<gtk::Widget> = if !t.is_blank() && !editing {
            let m = crate::side::mark(t, metrics::TAB_MARK as i32);
            if !compact {
                b.append(&m);
            }
            Some(m)
        } else {
            None
        };
        // Quiet, and only on the tabs that keep nothing (TabPill's shy).
        if t.shy && !editing && !compact {
            let eye = gtk::Image::from_icon_name("view-conceal-symbolic");
            eye.add_css_class("tab-glyph");
            eye.set_pixel_size(metrics::TAB_GLYPH as i32);
            b.append(&eye);
        }
        // A window the page asked for was refused (BlockedPopups' PopupSign).
        if !editing && !compact {
            if let Some(sign) = crate::blocked_popups::sign("popup-sign-strip", &self.browser, t) {
                b.append(&sign);
            }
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
        if !editing && !compact {
            b.append(&crate::at_rest::title_at_rest(
                &title,
                rest.clone(),
                false,
                &b,
            ));
        }
        if compact {
            // The title the tab has no room for, and where the page is,
            // said in the tooltip instead (TabPill's help).
            b.set_tooltip_text(Some(&crate::side::icon_tip(t, rest.as_ref())));
            b.add_css_class("compact");
            b.set_size_request(metrics::TAB_MIN_WIDTH as i32, -1);
        }

        let spring = gtk::Box::new(gtk::Orientation::Horizontal, 0);
        spring.set_hexpand(true);
        spring.set_size_request(metrics::TAB_SPRING as i32, -1);
        b.append(&spring);

        // The shortcut number while ⌘ is held, in place of the cross
        // (TabShortcutNumber).
        if !editing && !compact {
            if let Some(n) = self.browser.tab_shortcut_numbers().get(t.id.as_str()) {
                b.append(&crate::tab_shortcut_hint::number(*n));
            }
        }

        // A page recording something wears a red dot, so a recording is
        // findable in the row wherever the compositor put the pill
        // (RecordingIndicator.swift).
        if !editing && t.recording.get() {
            let dot = gtk::DrawingArea::new();
            dot.set_size_request(7, 7);
            dot.set_valign(gtk::Align::Center);
            dot.add_css_class("recording-dot");
            dot.set_tooltip_text(Some("This page is recording"));
            dot.set_draw_func(|_, cr, w, h| {
                let r = (w.min(h) as f64) / 2.0;
                cr.set_source_rgb(1.0, 0.27, 0.23);
                cr.arc(
                    w as f64 / 2.0,
                    h as f64 / 2.0,
                    r,
                    0.0,
                    std::f64::consts::TAU,
                );
                let _ = cr.fill();
            });
            b.append(&dot);
        }

        // The speaker, which can be pressed, is at the end of the pill on
        // its own, and one place in under the pointer, beside the cross and
        // clear of its reach (TabPill's speaker).
        if !editing && !t.loading.get() && (t.noisy.get() || t.muted.get()) {
            let speaker = gtk::Button::from_icon_name(if t.muted.get() {
                "audio-volume-muted-symbolic"
            } else {
                "audio-volume-high-symbolic"
            });
            speaker.add_css_class("tab-speaker");
            speaker.set_valign(gtk::Align::Center);
            speaker.set_tooltip_text(Some(if t.muted.get() {
                "Unmute Tab"
            } else {
                "Mute Tab"
            }));
            let tt = t.clone();
            speaker.connect_clicked(move |_| tt.set_muted(!tt.muted.get()));
            b.append(&speaker);
        }

        // One slot doing two jobs: the cross when the pointer is here, the
        // ring while the page is still coming, never both. On a compact tab
        // the cross takes the mark's place, and only on the tab you're on.
        let close = gtk::Button::from_icon_name("window-close-symbolic");
        close.add_css_class("tab-close");
        close.set_valign(gtk::Align::Center);
        let (br, id) = (self.browser.clone(), t.id.clone());
        close.connect_clicked(move |_| br.close(&id));
        let ring: Option<gtk::Spinner> = if t.loading.get() && !editing {
            let spin = gtk::Spinner::new();
            spin.set_spinning(true);
            spin.set_size_request(
                metrics::TAB_CLOSE_SLOT as i32,
                metrics::TAB_CLOSE_SLOT as i32,
            );
            Some(spin)
        } else {
            None
        };
        if compact {
            if live {
                let over = gtk::Overlay::new();
                over.set_child(mark.as_ref());
                over.add_overlay(&close);
                b.append(&over);
            } else if let Some(spin) = &ring {
                b.append(spin);
            } else if let Some(m) = &mark {
                b.append(m);
            }
        } else {
            if let Some(spin) = &ring {
                b.append(spin);
            }
            if !editing {
                b.append(&close);
            }
        }
        // The cross comes up under the pointer (the strip's CSS), and the
        // ring, and a compact tab's mark, stand down for it (TabPill's
        // hovering).
        if !editing && (ring.is_some() || (compact && live)) {
            let hover = gtk::EventControllerMotion::new();
            let (c, m, r) = (
                close.downgrade(),
                mark.as_ref().map(|m| m.downgrade()),
                ring.as_ref().map(|s| s.downgrade()),
            );
            let compact_mark = compact;
            hover.connect_enter(move |_, _, _| {
                let _ = &c;
                if let Some(r) = r.as_ref().and_then(|r| r.upgrade()) {
                    r.set_visible(false);
                }
                if compact_mark {
                    if let Some(m) = m.as_ref().and_then(|m| m.upgrade()) {
                        crate::motion_run::quick_opacity(&m, 0.0);
                    }
                }
            });
            let (c, m, r) = (
                close.downgrade(),
                mark.as_ref().map(|m| m.downgrade()),
                ring.as_ref().map(|s| s.downgrade()),
            );
            hover.connect_leave(move |_| {
                let _ = &c;
                if let Some(r) = r.as_ref().and_then(|r| r.upgrade()) {
                    r.set_visible(true);
                }
                if compact_mark {
                    if let Some(m) = m.as_ref().and_then(|m| m.upgrade()) {
                        crate::motion_run::quick_opacity(&m, 1.0);
                    }
                }
            });
            b.add_controller(hover);
        }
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
                } else if b.editing_tab().is_some() && !b.renaming_tab() {
                    crate::motion_run::shake(&f);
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

/// TabPill.titleRoom, without the tab: the width less the pill's own parts
/// and the signs before the title that stay while the page does.
fn room_for_title(width: f64, blank: bool, shy: bool, popups: bool) -> f64 {
    let mut room = width - metrics::TAB_FIXED;
    if blank {
        room += metrics::TAB_MARK + metrics::TAB_SPACING;
    }
    if shy {
        room -= metrics::TAB_GLYPH + metrics::TAB_SPACING;
    }
    if popups {
        room -= metrics::TAB_SIGN + metrics::TAB_SPACING;
    }
    room
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_title_gets_the_tab_less_its_own_parts_and_the_signs_that_stay() {
        // A full-width tab (Metrics.tabWidth), nothing before the title.
        assert_eq!(
            room_for_title(metrics::TAB_WIDTH, false, false, false),
            metrics::TAB_WIDTH - metrics::TAB_FIXED
        );
        // A blank tab wears no mark, so the title has that room back.
        assert_eq!(
            room_for_title(100.0, true, false, false),
            100.0 - metrics::TAB_FIXED + metrics::TAB_MARK + metrics::TAB_SPACING
        );
        // A private tab's eye and a refused window's sign each take theirs.
        assert_eq!(
            room_for_title(100.0, false, true, false),
            100.0 - metrics::TAB_FIXED - metrics::TAB_GLYPH - metrics::TAB_SPACING
        );
        assert_eq!(
            room_for_title(100.0, false, false, true),
            100.0 - metrics::TAB_FIXED - metrics::TAB_SIGN - metrics::TAB_SPACING
        );
    }

    #[test]
    fn a_tab_with_less_room_than_three_letters_is_the_mark_alone() {
        // Metrics.tabTitleRoom is the line (TabPill.compact).
        let wide = metrics::TAB_FIXED + metrics::TAB_TITLE_ROOM;
        assert!(room_for_title(wide, false, false, false) >= metrics::TAB_TITLE_ROOM);
        assert!(room_for_title(wide - 1.0, false, false, false) < metrics::TAB_TITLE_ROOM);
        // The floor a shrinking strip puts tabs on is below it, so tabs do
        // go compact (Metrics.tabMinWidth).
        assert!(
            room_for_title(metrics::TAB_MIN_WIDTH, false, false, false) < metrics::TAB_TITLE_ROOM
        );
    }
}
