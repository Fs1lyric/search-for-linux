//! Port of HomeGrid.swift: a blank tab's grid — the sites of the bookmark
//! folder called Home, each a tile with its saved title. On unless
//! Settings › Tabs turns it off; nothing is drawn without such a folder.
//!
//! Upstream hangs it under the field in the blank page's own view. The
//! stage here draws a blank tab as a GTK page of its own, so the grid is a
//! widget of that page, the field's width wide and in rows of four, 50 tall
//! with 8 between.

use crate::browser::BrowserRef;
use gtk::prelude::*;

/// Four to a row, as upstream lays them out.
pub const PER_ROW: usize = 4;
const TILE: i32 = 50;
const GAP: i32 = 8;

/// The empty page is up: a blank tab, or a window with no tab at all,
/// which is the same page with the same field (upstream has a tab there
/// whatever happens; here a window can stand with none).
fn empty(browser: &BrowserRef) -> bool {
    browser.active().is_none_or(|t| t.is_blank())
}

/// Settings › Tabs › the grid on a blank tab.
pub fn on() -> bool {
    crate::prefs::with(|p| p.home_grid())
}

/// The sites the grid would show for this window's profile, in order.
pub fn sites(browser: &BrowserRef) -> Vec<crate::bookmarks::Bookmark> {
    if !on() {
        return vec![];
    }
    crate::bookmarks::of(&browser.profile, |b| b.home_sites())
}

/// How tall the grid stands, nought when it isn't drawn: what goes under
/// it is laid out against this (upstream's `height`).
pub fn height(browser: &BrowserRef) -> i32 {
    if !empty(browser) || !browser.typed.borrow().is_empty() {
        return 0;
    }
    let count = sites(browser).len();
    if count == 0 {
        return 0;
    }
    let rows = count.div_ceil(PER_ROW) as i32;
    rows * TILE + (rows - 1) * GAP
}

/// Where the first row's top sits: the field stands at the middle of the
/// page, 50 tall, and the grid hangs 10 under it (upstream's
/// `page.size.height / 2 - 30 + 25 + 10`).
pub fn below_the_field(page: i32) -> i32 {
    page / 2 + TILE / 2 + 10
}

/// The grid itself, rebuilt whenever the field or the tab changes.
pub fn grid(browser: &BrowserRef) -> gtk::Widget {
    let holder = gtk::Box::new(gtk::Orientation::Vertical, 0);
    holder.add_css_class("home-grid-holder");
    holder.set_halign(gtk::Align::Center);
    holder.set_size_request(crate::design::metrics::FIELD_WIDTH as i32, -1);
    let b = browser.clone();
    let h = holder.clone();
    let fill = move || {
        while let Some(c) = h.first_child() {
            h.remove(&c);
        }
        let sites = sites(&b);
        if sites.is_empty() || !empty(&b) || !b.typed.borrow().is_empty() {
            h.set_visible(false);
            return;
        }
        let rows = gtk::Box::new(gtk::Orientation::Vertical, GAP);
        for line in sites.chunks(PER_ROW) {
            let row = gtk::Box::new(gtk::Orientation::Horizontal, GAP);
            row.set_homogeneous(true);
            for site in line {
                row.append(&tile(&b, site));
            }
            // A last row of fewer than four keeps the others' width.
            for _ in line.len()..PER_ROW {
                let empty = gtk::Box::new(gtk::Orientation::Horizontal, 0);
                empty.set_opacity(0.0);
                empty.set_can_target(false);
                row.append(&empty);
            }
            rows.append(&row);
        }
        h.append(&rows);
        h.set_visible(true);
    };
    fill();
    let mut again = fill;
    browser.watch(move |_, e| {
        use crate::browser::Event;
        if matches!(e, Event::Field | Event::Active | Event::Tabs) {
            again();
        }
    });
    holder.upcast()
}

fn tile(browser: &BrowserRef, site: &crate::bookmarks::Bookmark) -> gtk::Widget {
    let button = gtk::Button::new();
    button.add_css_class("home-tile");
    button.set_size_request(-1, TILE);
    button.set_hexpand(true);
    let label = gtk::Label::new(Some(&site.label()));
    label.set_ellipsize(gtk::pango::EllipsizeMode::End);
    button.set_child(Some(&label));
    button.set_tooltip_text(site.url.as_deref());
    let b = browser.clone();
    let url = site.url.clone();
    button.connect_clicked(move |_| {
        if let Some(url) = url.clone() {
            b.open_bookmark(&url, false);
        }
    });
    button.upcast()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::bookmarks::Bookmark;

    /// Sixteen at most, four to a row, and only the folder called Home.
    #[test]
    fn the_home_folder_only() {
        let mut b = crate::bookmarks::Bookmarks::at(std::path::PathBuf::from("/nonexistent"));
        b.roots = vec![
            Bookmark::folder(
                "Reading",
                vec![Bookmark::site("Elsewhere", "https://elsewhere.test")],
            ),
            Bookmark::folder(
                "home",
                (0..20)
                    .map(|i| Bookmark::site(&format!("Site {i}"), &format!("https://s{i}.test")))
                    .chain(std::iter::once(Bookmark::folder("Inside", vec![])))
                    .collect(),
            ),
        ];
        let sites = b.home_sites();
        assert_eq!(sites.len(), 16, "sixteen at most");
        assert_eq!(sites[0].title, "Site 0");
        assert!(
            sites.iter().all(|s| !s.is_folder()),
            "a folder inside Home is not a tile"
        );
        // No folder called Home: no grid.
        b.roots = vec![Bookmark::folder("Reading", vec![])];
        assert!(b.home_sites().is_empty());
    }

    /// The rows it stands in: four to a row, 50 tall, 8 between.
    #[test]
    fn its_height_is_its_rows() {
        let rows = |count: usize| {
            let rows = count.div_ceil(PER_ROW) as i32;
            rows * TILE + (rows - 1) * GAP
        };
        assert_eq!(rows(1), 50);
        assert_eq!(rows(4), 50);
        assert_eq!(rows(5), 108);
        assert_eq!(rows(16), 4 * 50 + 3 * 8);
    }

    /// On unless Settings turns it off.
    #[test]
    fn on_unless_turned_off() {
        assert!(crate::prefs::with(|p| p.home_grid()));
    }
}
