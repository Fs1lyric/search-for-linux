//! Port of SplitTabItem.swift: a split's one place in the row. In the column
//! its pages are lines, one under the other — two, three or four — joined by
//! hairlines: halves side by side in 232 points would cut most titles to a
//! dozen letters. Across the top they sit side by side, with a single cross
//! at the end for the half under the pointer — two crosses next to each
//! other are two chances to close the wrong page.
//!
//! The page the keys go to wears the live grey, the same one that glides
//! from tab to tab, so it glides from one half to the other too.
//!
//! The pair reads as one thing: a faint ground of its own under both halves
//! and an outline round them, with a fine line between the halves while
//! neither is lit. Two lit halves — the live one and the one under the
//! pointer — meet square where they touch, so the two greys join with no
//! notch between their corners.

use crate::browser::BrowserRef;
use crate::design::metrics;
use crate::prefs;
use crate::tab::TabRef;
use gtk::glib;
use gtk::prelude::*;
use std::cell::RefCell;
use std::rc::Rc;

/// A half's grey across the top: a tab's pill, 15 points of mark and 6
/// above and below.
pub const PILL_HEIGHT: f64 = 28.0;
/// A half's own parts across the top, end to end: its air at the left, the
/// mark, the gap after it, its air at the right. Everything but the title.
pub const FIXED: f64 = 9.0 + 13.0 + 5.0 + 4.0;

/// TabBar.splitItemWidth: a pair takes more of the strip than one tab, more
/// again for each page past two, between a floor and a ceiling.
pub fn item_width(base: f64, pages: usize) -> f64 {
    let more = pages.saturating_sub(2) as f64;
    (210.0 + 90.0 * more).min((136.0 + 60.0 * more).max(base * (1.55 + 0.65 * more)))
}

/// Across the top, what one half's title gets; None in the column.
pub fn title_room(width: Option<f64>, pages: usize) -> Option<f64> {
    let count = pages as f64;
    width.map(|w| (w - (count - 1.0)) / count - FIXED)
}

/// Too narrow for three letters or so of a title (Metrics.tabTitleRoom): the
/// mark alone, as a narrow tab has, never the mark and a lone "…".
pub fn narrow(room: Option<f64>) -> bool {
    room.is_some_and(|r| r < metrics::TAB_TITLE_ROOM)
}

/// Across the top, the outline is as tall as a tab's pill (28 points) rather
/// than the strip, so a pair stands as high as the tabs beside it.
fn inset(stacked: bool, height: f64) -> f64 {
    if stacked {
        0.0
    } else {
        ((height - PILL_HEIGHT) / 2.0).max(0.0)
    }
}

/// What the tab you're on says at rest on its half (SplitTabHalf.rest): with
/// room for the site's name beside its lock and port; else the title stands
/// in for it. A warning is said however little room.
pub fn rest(tab: &TabRef, focused: bool, room: Option<f64>) -> Option<crate::at_rest::AtRest> {
    if !focused || narrow(room) {
        return None;
    }
    let said = crate::at_rest::AtRest::said(
        tab.rest_address().as_deref(),
        prefs::with(|p| p.shows_address()),
    )?;
    let Some(room) = room else { return Some(said) };
    if said.warns() {
        return Some(said);
    }
    (room - crate::at_rest::beside_name(&said, 12.0) >= metrics::TAB_TITLE_ROOM).then_some(said)
}

/// The other pages of the one a carried split is letting go of
/// (SplitTabItem.staying).
pub fn staying(pages: &[String], leaving: Option<&str>, tab: &str) -> bool {
    let Some(leaving) = leaving else { return false };
    leaving != tab && pages.iter().any(|p| p == leaving)
}

struct Item {
    browser: BrowserRef,
    pages: Vec<TabRef>,
    width: Option<f64>,
    height: f64,
    live: bool,
    focused_id: Option<String>,
    interactive: bool,
    /// The half under the pointer, shared by the halves: across the top one
    /// cross at the end of the item is for whichever half it is.
    hovered: RefCell<Option<String>>,
}

impl Item {
    fn stacked(&self) -> bool {
        self.width.is_none()
    }

    fn focused(&self) -> Option<String> {
        if !self.live {
            return None;
        }
        self.focused_id
            .clone()
            .or_else(|| self.browser.active().map(|t| t.id.clone()))
    }

    /// A half wearing a grey: the live one, a selected one, the one under
    /// the pointer.
    fn lit(&self, id: &str) -> bool {
        self.focused().as_deref() == Some(id)
            || self.hovered.borrow().as_deref() == Some(id)
            || self.browser.selected.borrow().contains(&id.to_string())
    }
}

/// The item: every page of the split in one place in the row.
pub fn item(
    browser: &BrowserRef,
    pages: &[TabRef],
    width: Option<f64>,
    height: f64,
    live: bool,
    focused_id: Option<&str>,
    interactive: bool,
) -> gtk::Widget {
    let it = Rc::new(Item {
        browser: browser.clone(),
        pages: pages.to_vec(),
        width,
        height,
        live,
        focused_id: focused_id.map(str::to_string),
        interactive,
        hovered: RefCell::new(None),
    });
    let stacked = it.stacked();
    let body = gtk::Box::new(
        if stacked {
            gtk::Orientation::Vertical
        } else {
            gtk::Orientation::Horizontal
        },
        0,
    );
    let inset = inset(stacked, height);
    let mut halves: Vec<(String, gtk::Widget, Option<gtk::Separator>)> = vec![];
    for (index, tab) in pages.iter().enumerate() {
        let mut line = None;
        if index > 0 {
            // A line between each two, gone while either is lit.
            let rule = gtk::Separator::new(if stacked {
                gtk::Orientation::Horizontal
            } else {
                gtk::Orientation::Vertical
            });
            rule.add_css_class("split-line");
            if stacked {
                rule.set_margin_start(10);
                rule.set_margin_end(10);
            } else {
                rule.set_margin_top((inset + 6.0) as i32);
                rule.set_margin_bottom((inset + 6.0) as i32);
            }
            body.append(&rule);
            line = Some(rule);
        }
        let w = half(&it, index);
        body.append(&w);
        halves.push((tab.id.clone(), w, line));
    }
    // The pair's own ground and the outline round both halves.
    let frame = gtk::Overlay::new();
    let ground = gtk::Box::new(gtk::Orientation::Horizontal, 0);
    ground.add_css_class("split-item");
    if live {
        ground.add_css_class("live");
    }
    ground.set_margin_top(inset as i32);
    ground.set_margin_bottom(inset as i32);
    ground.set_can_target(false);
    frame.set_child(Some(&ground));
    frame.add_overlay(&body);
    if let Some(w) = width {
        frame.set_size_request(w as i32, height as i32);
    } else {
        frame.set_size_request(-1, (height * pages.len() as f64) as i32);
    }
    // Across the top: one cross, at the end of the item, for whichever half
    // the pointer is over.
    let cross: Option<gtk::Button> = (!stacked && interactive).then(|| {
        let b = gtk::Button::from_icon_name("window-close-symbolic");
        b.add_css_class("tab-close");
        b.set_halign(gtk::Align::End);
        b.set_valign(gtk::Align::Center);
        b.set_margin_end(7);
        b.set_visible(false);
        let (it2, bw) = (it.clone(), b.downgrade());
        b.connect_clicked(move |_| {
            let Some(id) = it2.hovered.borrow().clone() else {
                return;
            };
            if let Some(b) = bw.upgrade() {
                b.set_visible(false);
            }
            it2.browser.close(&id);
        });
        frame.add_overlay(&b);
        b
    });
    // Each half's greys follow the one under the pointer, and so do the
    // hairlines between them: the look is worked out for the whole item.
    // `now` for the item as it is built: in place at once, nothing tweened.
    let look: Rc<dyn Fn(bool)> = {
        let (it2, halves2, cross2) = (it.clone(), halves.clone(), cross.clone());
        Rc::new(move |now| {
            for (id, w, line) in &halves2 {
                let lit = it2.lit(id);
                if lit {
                    w.add_css_class("hovered");
                } else {
                    w.remove_css_class("hovered");
                }
                if let Some(line) = line {
                    let before = halves2
                        .iter()
                        .position(|(x, _, _)| x == id)
                        .and_then(|i| i.checked_sub(1))
                        .map(|i| halves2[i].0.clone());
                    // On quick, as the greys it lies between
                    // (SplitTabItem's `.animation(Motion.quick, value: hovered)`).
                    let to = if lit || before.is_some_and(|b| it2.lit(&b)) {
                        0.0
                    } else {
                        1.0
                    };
                    if now {
                        line.set_opacity(to);
                    } else {
                        crate::motion_run::quick_opacity(line, to);
                    }
                }
            }
            if let Some(cross) = &cross2 {
                let on = it2.hovered.borrow().clone();
                // Comes and goes by its opacity (the cross's `.transition(.opacity)`).
                let shown = on.is_some() && it2.browser.editing_tab().is_none();
                if now {
                    cross.set_visible(shown);
                } else {
                    crate::motion_run::fade_visible(
                        cross,
                        shown,
                        crate::design::motion::quick_curve(),
                    );
                }
                if let Some(id) = on.and_then(|id| it2.browser.tab(&id)) {
                    cross.set_tooltip_text(Some(
                        if Some(&id.id) == it2.pages.first().map(|t| &t.id) {
                            "Close the left page"
                        } else if Some(&id.id) == it2.pages.last().map(|t| &t.id) {
                            "Close the right page"
                        } else {
                            "Close this page"
                        },
                    ));
                }
            }
        })
    };
    look(true);
    // The pointer over the cross is over the cross, not over either half, so
    // a half losing it can't take the cross away under it: only leaving the
    // whole item clears the half.
    for (id, w, _) in &halves {
        let hover = gtk::EventControllerMotion::new();
        let (it2, look2, id2) = (it.clone(), look.clone(), id.clone());
        hover.connect_enter(move |_, _, _| {
            *it2.hovered.borrow_mut() = Some(id2.clone());
            look2(false);
        });
        if stacked {
            // In the column each line is on its own; across the top the item
            // clears it, so the shared cross keeps its half.
            let (it2, look2, id2) = (it.clone(), look.clone(), id.clone());
            hover.connect_leave(move |_| {
                if it2.hovered.borrow().as_deref() == Some(id2.as_str()) {
                    *it2.hovered.borrow_mut() = None;
                    look2(false);
                }
            });
        }
        w.add_controller(hover);
    }
    if !stacked {
        let leave = gtk::EventControllerMotion::new();
        let (it2, look2) = (it.clone(), look.clone());
        leave.connect_leave(move |_| {
            *it2.hovered.borrow_mut() = None;
            look2(false);
        });
        frame.add_controller(leave);
    }
    // Carried and about to come apart: the half that stays dims.
    let ids: Vec<String> = pages.iter().map(|t| t.id.clone()).collect();
    let weak: Vec<(String, glib::WeakRef<gtk::Widget>)> = halves
        .iter()
        .map(|(id, w, _)| (id.clone(), w.downgrade()))
        .collect();
    crate::tab_drag::shared().watch(move || {
        let leaving = crate::tab_drag::shared().leaving.borrow().clone();
        for (id, w) in &weak {
            if let Some(w) = w.upgrade() {
                crate::motion_run::quick_opacity(
                    &w,
                    if staying(&ids, leaving.as_deref(), id) {
                        0.35
                    } else {
                        1.0
                    },
                );
            }
        }
    });
    frame.set_widget_name("split-tab-item");
    frame.update_property(&[gtk::accessible::Property::Label("Split tabs")]);
    frame.upcast()
}

/// SplitTabHalf: one page of the pair, with its own grey, mark and title.
fn half(it: &Rc<Item>, index: usize) -> gtk::Widget {
    let tab = &it.pages[index];
    let stacked = it.stacked();
    let room = title_room(it.width, it.pages.len());
    let narrow = narrow(room);
    let focused = it.focused().as_deref() == Some(tab.id.as_str());
    let row = gtk::Box::new(gtk::Orientation::Horizontal, if stacked { 8 } else { 5 });
    row.add_css_class("split-half");
    if focused {
        row.add_css_class("live");
    }
    if it.browser.selected.borrow().contains(&tab.id) {
        row.add_css_class("picked");
    }
    if prefs::with(|p| p.dims_sleeping_tabs()) && tab.asleep() && !focused {
        row.add_css_class("dim");
    }
    // The grey's shape: round, but square on the side it shares with the
    // other half while that one is lit too.
    let first = index == 0;
    let last = index + 1 == it.pages.len();
    if !first {
        row.add_css_class(if stacked { "joins-above" } else { "joins-left" });
    }
    if !last {
        row.add_css_class(if stacked {
            "joins-below"
        } else {
            "joins-right"
        });
    }
    row.set_hexpand(true);
    if stacked {
        row.set_size_request(-1, it.height as i32);
    } else {
        row.set_size_request(-1, PILL_HEIGHT as i32);
        row.set_valign(gtk::Align::Center);
    }
    row.set_margin_start(if stacked { 0 } else { 9 });
    row.set_margin_end(if stacked { 7 } else { 4 });

    // The tab's address, or its name, typed in the half itself.
    let editing = it.interactive && it.browser.editing_tab().as_deref() == Some(tab.id.as_str());
    if editing {
        row.append(&crate::tab_bar::address_field(&it.browser));
        return row.upcast();
    }
    let holder = gtk::Box::new(gtk::Orientation::Horizontal, if stacked { 8 } else { 5 });
    holder.set_hexpand(true);
    if stacked {
        holder.set_margin_start(10);
    }
    if prefs::with(|p| p.glyph() == crate::prefs::Glyph::Icons) || !tab.is_blank() || narrow {
        holder.append(&crate::side::mark(tab, if stacked { 15 } else { 13 }));
    }
    if tab.shy {
        let eye = gtk::Image::from_icon_name("view-conceal-symbolic");
        eye.add_css_class("shy-sign");
        holder.append(&eye);
    }
    // The page is asking something, over its half of the stage.
    if it.browser.question_for(&tab.id).is_some() {
        let dot = gtk::DrawingArea::new();
        dot.set_content_width(5);
        dot.set_content_height(5);
        dot.set_valign(gtk::Align::Center);
        dot.set_draw_func(|_, cr, w, h| {
            let c = crate::design::palette::MUTED.get(crate::style::dark());
            cr.set_source_rgba(c.0, c.1, c.2, c.3);
            cr.arc(
                w as f64 / 2.0,
                h as f64 / 2.0,
                2.5,
                0.0,
                std::f64::consts::TAU,
            );
            let _ = cr.fill();
        });
        dot.update_property(&[gtk::accessible::Property::Label("Asking a question")]);
        holder.append(&dot);
    }
    if !narrow {
        let title = gtk::Label::new(Some(&tab.label()));
        title.add_css_class("tab-title");
        title.set_ellipsize(gtk::pango::EllipsizeMode::End);
        title.set_xalign(0.0);
        title.set_hexpand(true);
        title.set_width_chars(1);
        let rest = rest(tab, focused && !it.browser.editing.get(), room);
        holder.append(&crate::at_rest::title_at_rest(&title, rest, stacked, &row));
    }
    row.append(&holder);
    // ⌘'s number in the close button's place while Ctrl is held.
    if it.interactive
        && let Some(n) = it.browser.tab_shortcut_numbers().get(&tab.id)
    {
        row.append(&crate::tab_shortcut_hint::number(*n));
    }
    // The speaker, or the ring while the page loads.
    if !tab.loading.get() && tab.muted.get() {
        let speaker = gtk::Button::from_icon_name("audio-volume-muted-symbolic");
        speaker.add_css_class("corner-speaker");
        speaker.set_tooltip_text(Some("Unmute Tab"));
        let t = tab.clone();
        speaker.connect_clicked(move |_| t.set_muted(!t.muted.get()));
        row.append(&speaker);
    } else if tab.loading.get() {
        let spin = gtk::Spinner::new();
        spin.set_spinning(true);
        spin.set_size_request(10, 10);
        row.append(&spin);
    }
    // In the column each line has its own cross at its own end, one under
    // the other; across the top the item has one.
    if it.interactive && stacked {
        let close = gtk::Button::from_icon_name("window-close-symbolic");
        close.add_css_class("tab-close");
        close.set_valign(gtk::Align::Center);
        let (b, id) = (it.browser.clone(), tab.id.clone());
        close.connect_clicked(move |_| b.close(&id));
        row.append(&close);
    }
    row.set_tooltip_text(Some(&tab.label()));
    if it.interactive {
        press(it, &row, tab, focused);
    }
    row.upcast()
}

/// A half's presses: a click focuses the pane (the one you're on turns into
/// its address), a modified one picks, ⌥ takes it out of the pair, the middle
/// button closes it, and the right one opens the tab's menu.
fn press(it: &Rc<Item>, row: &gtk::Box, tab: &TabRef, focused: bool) {
    let click = gtk::GestureClick::new();
    click.set_button(0);
    let (b, id) = (it.browser.clone(), tab.id.clone());
    click.connect_released(move |g, _, _, _| {
        let held = g.current_event_state();
        let ctrl = held.contains(gtk::gdk::ModifierType::CONTROL_MASK);
        let shift = held.contains(gtk::gdk::ModifierType::SHIFT_MASK);
        let alt = held.contains(gtk::gdk::ModifierType::ALT_MASK);
        match g.current_button() {
            2 => b.close(&id),
            1 if alt => b.option_click(&id),
            1 if ctrl || shift => {
                if let Some(t) = b.tab(&id) {
                    b.extend_tab_selection(
                        &t,
                        crate::browser_tab_groups::Held {
                            command: ctrl,
                            shift,
                        },
                    );
                }
            }
            1 => {
                b.clear_tab_selection();
                match b.tab(&id) {
                    Some(t) if focused => b.begin_tab_edit(&t, None),
                    Some(_) => b.focus_pane(&id),
                    None => {}
                }
            }
            _ => {}
        }
    });
    row.add_controller(click);
    crate::side::tab_menu(&it.browser, row, tab);
    // A tab let go over a half joins the split (SplitDropZone, kind .strip).
    crate::tab_drag::shared().register_widget(&it.browser, crate::tab_drag::Kind::Stage, row, {
        let id = tab.id.clone();
        move || Some(id.clone())
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_pair_takes_more_of_the_strip_than_one_tab_between_a_floor_and_a_ceiling() {
        // TabBar.splitItemWidth, two pages.
        assert_eq!(item_width(100.0, 2), 155.0);
        // Narrow tabs: never under the floor.
        assert_eq!(item_width(40.0, 2), 136.0);
        // Wide tabs: never over the ceiling.
        assert_eq!(item_width(186.0, 2), 210.0);
        // One more page each time, floor and ceiling with it.
        assert_eq!(item_width(40.0, 3), 196.0);
        assert_eq!(item_width(186.0, 3), 300.0);
        assert_eq!(item_width(186.0, 4), 390.0);
        // Fewer than two pages counts as two.
        assert_eq!(item_width(100.0, 1), item_width(100.0, 2));
    }

    #[test]
    fn each_half_gets_its_share_of_the_width_less_the_lines_between_them() {
        // Two halves of a 210-wide item: one line between them.
        let room = title_room(Some(210.0), 2).unwrap();
        assert!((room - ((210.0 - 1.0) / 2.0 - FIXED)).abs() < 0.001);
        assert!(!narrow(Some(room)));
        // Three halves of the same width: too narrow for a title.
        assert!(narrow(title_room(Some(136.0), 3)));
        // In the column there is no width: the title is never narrow.
        assert_eq!(title_room(None, 2), None);
        assert!(!narrow(None));
    }

    #[test]
    fn the_half_that_stays_dims_while_the_other_is_carried_off() {
        let pages = vec!["a".to_string(), "b".to_string()];
        assert!(staying(&pages, Some("a"), "b"));
        assert!(!staying(&pages, Some("a"), "a"));
        assert!(!staying(&pages, Some("c"), "b"));
        assert!(!staying(&pages, None, "b"));
    }

    #[test]
    fn the_outline_is_a_pills_height_across_the_top_and_the_lines_in_the_column() {
        assert_eq!(inset(true, 40.0), 0.0);
        assert_eq!(inset(false, 52.0), (52.0 - PILL_HEIGHT) / 2.0);
        assert_eq!(inset(false, 20.0), 0.0);
    }
}
