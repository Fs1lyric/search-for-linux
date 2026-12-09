//! Port of TabGroups.swift: where a tab let go over a group lands
//! (GroupDropFrames.resolve, .leaving), a group's heading in the column with
//! its menu, and the band an open group wears across the top (GroupBand).
//!
//! SwiftUI's frames become plain rectangles here; the column reads them off
//! its widgets when a drag ends.

use crate::browser::BrowserRef;
use crate::tab_group::TabGroup;
use gtk::prelude::*;
use gtk::{gdk, glib};
use std::collections::HashMap;

#[derive(Clone, Copy, Debug, PartialEq)]
#[allow(dead_code)] // read by TabDrag's whole-row drop, next to port
pub struct Rect {
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
}

#[allow(dead_code)] // read by TabDrag's whole-row drop, next to port
impl Rect {
    pub fn new(x: f64, y: f64, w: f64, h: f64) -> Rect {
        Rect { x, y, w, h }
    }
    fn max_x(&self) -> f64 {
        self.x + self.w
    }
    fn max_y(&self) -> f64 {
        self.y + self.h
    }
    fn mid(&self, vertical: bool) -> f64 {
        if vertical {
            self.y + self.h / 2.0
        } else {
            self.x + self.w / 2.0
        }
    }
    fn min(&self, vertical: bool) -> f64 {
        if vertical { self.y } else { self.x }
    }
    fn union(a: Option<Rect>, b: Rect) -> Rect {
        let Some(a) = a else { return b };
        let x = a.x.min(b.x);
        let y = a.y.min(b.y);
        Rect::new(
            x,
            y,
            a.max_x().max(b.max_x()) - x,
            a.max_y().max(b.max_y()) - y,
        )
    }
    fn contains(&self, p: (f64, f64)) -> bool {
        p.0 >= self.x && p.0 < self.max_x() && p.1 >= self.y && p.1 < self.max_y()
    }
}

/// Unshifted heading and member frames in the row's own space.
#[derive(Clone, Debug, PartialEq)]
#[allow(dead_code)] // read by TabDrag's whole-row drop, next to port
pub struct GroupDropFrame {
    pub group: String,
    pub tab: Option<String>,
    pub rect: Rect,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GroupDropTarget {
    pub group: String,
    pub member: Option<String>,
    pub after: bool,
}

impl GroupDropTarget {
    pub fn group(group: &str) -> GroupDropTarget {
        GroupDropTarget {
            group: group.into(),
            member: None,
            after: false,
        }
    }
}

/// A tab of a group let go outside every group: in front of the tab in no
/// group it lands before, or after them all.
#[derive(Clone, Debug, PartialEq, Eq)]
#[allow(dead_code)] // read by TabDrag's whole-row drop, next to port
pub struct LooseDrop {
    pub before: Option<String>,
}

#[allow(dead_code)] // read by TabDrag's whole-row drop, next to port
pub fn resolve(
    point: (f64, f64),
    frames: &HashMap<String, GroupDropFrame>,
    groups: &[TabGroup],
    source: &str,
    vertical: bool,
) -> Option<GroupDropTarget> {
    // Model group order gives overlapping regions a deterministic priority.
    for group in groups {
        let heading = frames.get(&group.id).map(|f| f.rect);
        let mut members: Vec<&GroupDropFrame> = frames
            .values()
            .filter(|f| f.group == group.id && f.tab.is_some() && f.tab.as_deref() != Some(source))
            .collect();
        members.sort_by(|a, b| a.rect.min(vertical).total_cmp(&b.rect.min(vertical)));
        let mut extent = heading;
        for m in &members {
            extent = Some(Rect::union(extent, m.rect));
        }
        let Some(extent) = extent else { continue };
        if !extent.contains(point) {
            continue;
        }
        if heading.is_some_and(|h| h.contains(point)) || group.collapsed || members.is_empty() {
            return Some(GroupDropTarget::group(&group.id));
        }
        let position = if vertical { point.1 } else { point.0 };
        if let Some(next) = members.iter().find(|m| position < m.rect.mid(vertical)) {
            return Some(GroupDropTarget {
                group: group.id.clone(),
                member: next.tab.clone(),
                after: false,
            });
        }
        return Some(GroupDropTarget {
            group: group.id.clone(),
            member: members.last().and_then(|m| m.tab.clone()),
            after: true,
        });
    }
    None
}

/// Where a tab carried out of its group lands, or None when it stays: let
/// go anywhere along a group's run, its own included, or off to the side of
/// the row. `loose` is the tabs in no group, by where they are drawn.
#[allow(dead_code)] // read by TabDrag's whole-row drop, next to port
pub fn leaving(
    point: (f64, f64),
    frames: &HashMap<String, GroupDropFrame>,
    loose: &HashMap<String, Rect>,
    groups: &[TabGroup],
    source: &str,
    vertical: bool,
) -> Option<LooseDrop> {
    if frames.get(source).and_then(|f| f.tab.as_deref()) != Some(source) {
        return None;
    }
    let mut row: Option<Rect> = None;
    for r in frames
        .values()
        .map(|f| f.rect)
        .chain(loose.values().copied())
    {
        row = Some(Rect::union(row, r));
    }
    let row = row?;
    let across = if vertical {
        (row.x..=row.max_x()).contains(&point.0)
    } else {
        (row.y..=row.max_y()).contains(&point.1)
    };
    if !across {
        return None;
    }
    let position = if vertical { point.1 } else { point.0 };
    for group in groups {
        let mut run: Option<Rect> = None;
        for f in frames.values().filter(|f| f.group == group.id) {
            run = Some(Rect::union(run, f.rect));
        }
        if let Some(run) = run {
            let (a, b) = if vertical {
                (run.y, run.max_y())
            } else {
                (run.x, run.max_x())
            };
            if (a..=b).contains(&position) {
                return None;
            }
        }
    }
    let next = loose
        .iter()
        .filter(|(_, r)| position < r.mid(vertical))
        .min_by(|a, b| a.1.min(vertical).total_cmp(&b.1.min(vertical)));
    Some(LooseDrop {
        before: next.map(|(k, _)| k.clone()),
    })
}

/// The air after an open group, more than between two tabs (GroupBand.Air.space).
pub const AIR: i32 = 8;

/// A heading's height in the column, a little under a tab's.
pub const HEADING_HEIGHT: i32 = 24;

/// A quiet name above the tabs it holds: a click folds it, a right-click
/// gives its menu, a double-click (or Rename Group) edits the name in place.
pub fn heading(browser: &BrowserRef, group: &TabGroup) -> gtk::Widget {
    let row = gtk::Box::new(gtk::Orientation::Horizontal, 8);
    row.add_css_class("group-heading");
    // Found by the column when a pin is carried over it (PinDrop .group).
    row.set_widget_name(&format!("group:{}", group.id));
    row.set_size_request(-1, HEADING_HEIGHT);
    if crate::prefs::with(|p| p.high_contrast_text()) {
        row.add_css_class("high-contrast");
    }
    let editing = browser.editing_group.borrow().as_deref() == Some(group.id.as_str());
    if editing {
        let field = gtk::Entry::new();
        field.set_text(&group.name);
        field.set_placeholder_text(Some("Group name"));
        field.set_hexpand(true);
        field.add_css_class("group-name-field");
        let b = browser.clone();
        let id = group.id.clone();
        field.connect_activate(move |f| {
            *b.editing_group.borrow_mut() = None;
            b.rename_tab_group(&id, &f.text());
        });
        let keys = gtk::EventControllerKey::new();
        let b = browser.clone();
        keys.connect_key_pressed(move |_, key, _, _| {
            if key == gdk::Key::Escape {
                *b.editing_group.borrow_mut() = None;
                b.tell(crate::browser::Event::Tabs);
                return glib::Propagation::Stop;
            }
            glib::Propagation::Proceed
        });
        field.add_controller(keys);
        row.append(&field);
        glib::idle_add_local_once(move || {
            field.grab_focus();
        });
        return row.upcast();
    }
    let name = gtk::Label::new(Some(&group.name));
    name.set_xalign(0.0);
    name.set_hexpand(true);
    name.set_ellipsize(gtk::pango::EllipsizeMode::End);
    name.add_css_class("group-name");
    row.append(&name);
    if group.collapsed
        && let Some(n) = browser.tab_shortcut_numbers().get(&group.id)
    {
        row.append(&crate::tab_shortcut_hint::number(*n));
    }
    let chevron = gtk::Image::from_icon_name("pan-down-symbolic");
    chevron.add_css_class("group-chevron");
    if group.collapsed {
        chevron.set_icon_name(Some("pan-end-symbolic"));
    }
    chevron.set_opacity(0.0);
    row.append(&chevron);
    let hover = gtk::EventControllerMotion::new();
    let c = chevron.clone();
    hover.connect_enter(move |_, _, _| crate::motion_run::quick_opacity(&c, 1.0));
    let c = chevron.clone();
    hover.connect_leave(move |_| crate::motion_run::quick_opacity(&c, 0.0));
    row.add_controller(hover);
    if let Some(colour) = group.colour
        && let Some((r, g, b)) = crate::spaces::COLOURS.get(colour as usize)
    {
        let p = gtk::CssProvider::new();
        p.load_from_string(&format!(
            ".group-heading .group-name {{ color: rgb({},{},{}); }}",
            (r * 255.0) as u8,
            (g * 255.0) as u8,
            (b * 255.0) as u8
        ));
        #[allow(deprecated)]
        name.style_context()
            .add_provider(&p, gtk::STYLE_PROVIDER_PRIORITY_APPLICATION);
    }
    let click = gtk::GestureClick::new();
    let b = browser.clone();
    let id = group.id.clone();
    click.connect_released(move |g, n, _, _| {
        if n == 2 {
            *b.editing_group.borrow_mut() = Some(id.clone());
            b.tell(crate::browser::Event::Tabs);
        } else if g.current_button() == 1 {
            b.toggle_tab_group(&id);
        }
    });
    row.add_controller(click);
    menu(browser, &row, group);
    // A tab let go on the heading goes into the group, at its end.
    let drop = gtk::DropTarget::new(glib::Type::STRING, gdk::DragAction::MOVE);
    let b = browser.clone();
    let id = group.id.clone();
    drop.connect_drop(move |_, v, _, _| {
        let Ok(value) = v.get::<String>() else {
            return false;
        };
        // A heading let go on another: the group takes that one's place.
        if let Some(moved) = value.strip_prefix("search-group:") {
            let at = b.tab_groups.borrow().iter().position(|g| g.id == id);
            if let Some(at) = at {
                b.move_tab_group(moved, at);
            }
            return true;
        }
        let Some(tab) = b.tab(&value) else {
            return false;
        };
        b.move_to_target(&tab, &GroupDropTarget::group(&id), false);
        true
    });
    row.add_controller(drop);
    let source = gtk::DragSource::new();
    source.set_actions(gdk::DragAction::MOVE);
    let value = format!("search-group:{}", group.id);
    source.connect_prepare(move |_, _, _| Some(gdk::ContentProvider::for_value(&value.to_value())));
    row.add_controller(source);
    row.upcast()
}

/// The heading's menu, as upstream's GroupHeadingShared has it.
/// A group heading's menu (TabGroups.swift's context menu). Its own
/// function so a test can ask what it holds, as side::space_menu is.
pub(crate) fn group_menu(browser: &BrowserRef, id: &str, collapsed: bool) -> gtk::gio::Menu {
    let menu = gtk::gio::Menu::new();

    // First, as Chrome has it: a tab at the group's end, in front.
    menu.append(
        Some("New Tab in Group"),
        Some(&format!("win.group-new-tab::{id}")),
    );
    let naming = gtk::gio::Menu::new();
    naming.append(
        Some("Rename Group"),
        Some(&format!("win.group-rename::{id}")),
    );
    naming.append(
        Some(if collapsed {
            "Expand Group"
        } else {
            "Collapse Group"
        }),
        Some(&format!("win.group-toggle::{id}")),
    );
    let colours = gtk::gio::Menu::new();
    for (i, name) in crate::spaces::COLOUR_NAMES.iter().enumerate() {
        let item = gtk::gio::MenuItem::new(Some(name), None);
        item.set_action_and_target_value(
            Some("win.group-colour"),
            Some(&format!("{id}|{i}").to_variant()),
        );
        colours.append_item(&item);
    }
    naming.append_submenu(Some("Colour"), &colours);
    menu.append_section(None, &naming);
    // The whole group into another space, still a group there: Arc's
    // folders came in wherever Arc had them.
    if crate::prefs::with(|p| p.uses_spaces()) && browser.spaces().len() > 1 {
        let spaces = gtk::gio::Menu::new();
        let here = browser.space.borrow().clone();
        for space in browser.spaces().into_iter().filter(|s| s.id != here) {
            let item = gtk::gio::MenuItem::new(Some(&space.name), None);
            item.set_action_and_target_value(
                Some("win.group-to-space"),
                Some(&format!("{id}|{}", space.id).to_variant()),
            );
            spaces.append_item(&item);
        }
        let holder = gtk::gio::Menu::new();
        holder.append_submenu(Some("Move Group to Space"), &spaces);
        menu.append_section(None, &holder);
    }
    let ending = gtk::gio::Menu::new();
    ending.append(
        Some("Ungroup Tabs"),
        Some(&format!("win.group-ungroup::{id}")),
    );
    ending.append(Some("Close Group"), Some(&format!("win.group-close::{id}")));
    menu.append_section(None, &ending);
    menu
}

fn menu(browser: &BrowserRef, w: &gtk::Box, group: &TabGroup) {
    let click = gtk::GestureClick::new();
    click.set_button(3);
    let id = group.id.clone();
    let collapsed = group.collapsed;
    let w2 = w.clone();
    let browser = browser.clone();
    click.connect_pressed(move |_, _, x, y| {
        let menu = group_menu(&browser, &id, collapsed);
        let pop = gtk::PopoverMenu::from_model(Some(&menu));
        pop.set_parent(&w2);
        pop.set_has_arrow(false);
        pop.set_pointing_to(Some(&gdk::Rectangle::new(x as i32, y as i32, 1, 1)));
        pop.connect_closed(|p| {
            let p = p.clone();
            glib::idle_add_local_once(move || p.unparent());
        });
        pop.popup();
    });
    w.add_controller(click);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn group(id: &str) -> TabGroup {
        TabGroup {
            id: id.into(),
            name: "Group".into(),
            collapsed: false,
            colour: None,
        }
    }

    // TabGroupDropTests.testVisibleGeometryInBothLayouts
    #[test]
    fn visible_geometry_in_both_layouts() {
        let g = group("G");
        let (first, last, source) = ("F", "L", "S");
        // Unequal lengths and a negative origin also exercise scrolled coordinates.
        for vertical in [false, true] {
            let rect = |start: f64, length: f64| {
                if vertical {
                    Rect::new(10.0, start, 80.0, length)
                } else {
                    Rect::new(start, 10.0, length, 80.0)
                }
            };
            let point = |p: f64| if vertical { (30.0, p) } else { (p, 30.0) };
            let f = |tab: Option<&str>, r: Rect| GroupDropFrame {
                group: "G".into(),
                tab: tab.map(str::to_string),
                rect: r,
            };
            let frames: HashMap<String, GroupDropFrame> = [
                ("G".to_string(), f(None, rect(-40.0, 20.0))),
                (first.to_string(), f(Some(first), rect(-10.0, 30.0))),
                (last.to_string(), f(Some(last), rect(30.0, 80.0))),
                (source.to_string(), f(Some(source), rect(120.0, 30.0))),
            ]
            .into_iter()
            .collect();
            let t = |member: Option<&str>, after: bool| GroupDropTarget {
                group: "G".into(),
                member: member.map(str::to_string),
                after,
            };
            for (position, target) in [
                (-30.0, t(None, false)),
                (-5.0, t(Some(first), false)),
                (25.0, t(Some(last), false)),
                (100.0, t(Some(last), true)),
            ] {
                assert_eq!(
                    resolve(point(position), &frames, &[g.clone()], source, vertical),
                    Some(target),
                    "{vertical} {position}"
                );
            }
            assert_eq!(
                resolve(point(140.0), &frames, &[g.clone()], source, vertical),
                None
            );
            let mut collapsed = g.clone();
            collapsed.collapsed = true;
            assert_eq!(
                resolve(point(40.0), &frames, &[collapsed], source, vertical),
                Some(t(None, false))
            );
        }
    }
}
