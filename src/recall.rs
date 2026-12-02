//! Port of Recall.swift: `When` (how a date is said), and the panels that
//! list what you have done — Downloads, and History beside it.
//!
//! Drawn as GTK widgets in their tab, not as an HTML page: upstream draws
//! them natively, and a page costs a web process of its own (measured: a
//! `search://` page is about 32 MB of pss that a panel here is not).
//!
//! `FetchRow` and the "Current downloads" card above the finished ones wait
//! on FetchEntry (Fetching.swift's second half), which isn't ported: a
//! download in flight has nothing to list yet.

use crate::loot::{Keep, Loot};
use crate::plate;
use gtk::prelude::*;
use std::cell::RefCell;
use std::rc::Rc;

pub enum When {}

impl When {
    /// Upstream's RelativeDateTimeFormatter, in the few words it ever makes
    /// of a download or a page from this year: "2 minutes ago", "3 days ago".
    pub fn said(date: f64) -> String {
        let since = crate::session::now() - date;
        if since < 0.0 {
            return "in a moment".into();
        }
        let (count, unit) = match since {
            s if s < 60.0 => return "just now".into(),
            s if s < 3600.0 => ((s / 60.0) as i64, "minute"),
            s if s < 86_400.0 => ((s / 3600.0) as i64, "hour"),
            s if s < 7.0 * 86_400.0 => ((s / 86_400.0) as i64, "day"),
            s if s < 30.0 * 86_400.0 => ((s / (7.0 * 86_400.0)) as i64, "week"),
            s if s < 365.0 * 86_400.0 => ((s / (30.0 * 86_400.0)) as i64, "month"),
            s => ((s / (365.0 * 86_400.0)) as i64, "year"),
        };
        let count = count.max(1);
        if count == 1 {
            format!("1 {unit} ago")
        } else {
            format!("{count} {unit}s ago")
        }
    }

    /// The time of day. Once a list is grouped by day, that is all a row needs.
    pub fn clock(date: f64) -> String {
        let (_, _, _, hour, minute) = parts(date);
        format!("{hour:02}:{minute:02}")
    }

    pub fn day(date: f64) -> String {
        let (year, month, day, _, _) = parts(date);
        let (today_y, today_m, today_d, _, _) = parts(crate::session::now());
        if (year, month, day) == (today_y, today_m, today_d) {
            return "Today".into();
        }
        let (y, m, d, _, _) = parts(crate::session::now() - 86_400.0);
        if (year, month, day) == (y, m, d) {
            return "Yesterday".into();
        }
        const MONTHS: [&str; 12] = [
            "January",
            "February",
            "March",
            "April",
            "May",
            "June",
            "July",
            "August",
            "September",
            "October",
            "November",
            "December",
        ];
        format!("{day} {}", MONTHS[(month as usize).clamp(1, 12) - 1])
    }
}

/// Year, month, day, hour, minute of a date, in the machine's own time.
fn parts(date: f64) -> (i32, u32, u32, u32, u32) {
    let stamp = date + crate::session::REFERENCE;
    let when = gtk::glib::DateTime::from_unix_local(stamp as i64)
        .unwrap_or_else(|_| gtk::glib::DateTime::from_unix_utc(0).unwrap());
    (
        when.year(),
        when.month() as u32,
        when.day_of_month() as u32,
        when.hour() as u32,
        when.minute() as u32,
    )
}

/// What a file's size is said to be, as ByteCountFormatter says it.
pub fn bytes_said(count: u64) -> String {
    const STEPS: [(u64, &str); 4] = [
        (1_000_000_000_000, "TB"),
        (1_000_000_000, "GB"),
        (1_000_000, "MB"),
        (1_000, "kB"),
    ];
    for (step, name) in STEPS {
        if count >= step {
            return format!("{:.1} {name}", count as f64 / step as f64);
        }
    }
    format!("{count} bytes")
}

/// The Downloads panel: the plate, the list of what was kept, and a foot
/// that says where files land and clears the list.
pub fn downloads_panel(browser: &crate::browser::BrowserRef) -> gtk::Widget {
    let plate = Rc::new(plate::Plate::new("Downloads", 560, true, || {}));
    let list = gtk::Box::new(gtk::Orientation::Vertical, 0);
    plate.content.append(&list);

    let where_to = plate::foot_text("", false);
    plate.foot.append(&where_to);
    let spacer = gtk::Box::new(gtk::Orientation::Horizontal, 0);
    spacer.set_hexpand(true);
    plate.foot.append(&spacer);
    let clear = plate::pill("Clear list", false, {
        move || crate::loot::shared().borrow_mut().forget_all()
    });
    plate.foot.append(&clear);
    plate.show_foot();

    let draw: Rc<RefCell<Option<Rc<dyn Fn()>>>> = Rc::new(RefCell::new(None));
    let again: Rc<dyn Fn()> = {
        let (list, where_to, clear, draw) =
            (list.clone(), where_to.clone(), clear.clone(), draw.clone());
        let folder = crate::prefs::with(|p| p.downloads());
        Rc::new(move || {
            while let Some(child) = list.first_child() {
                list.remove(&child);
            }
            let kept: Vec<Keep> = crate::loot::shared().borrow().kept().to_vec();
            let folder_name = folder
                .file_name()
                .map(|n| n.to_string_lossy().to_string())
                .unwrap_or_else(|| folder.to_string_lossy().to_string());
            let says = if kept.is_empty() {
                format!("Files land in {folder_name}")
            } else {
                "Clearing the list leaves the files where they are".to_string()
            };
            where_to.set_text(&says);
            clear.set_visible(!kept.is_empty());
            if kept.is_empty() {
                let card = plate::card();
                card.append(&plate::nothing("Nothing downloaded yet."));
                list.append(&card);
                return;
            }
            let column = gtk::Box::new(gtk::Orientation::Vertical, 6);
            column.append(&plate::caption("Completed"));
            let card = plate::card();
            for (index, keep) in kept.iter().enumerate() {
                if index > 0 {
                    card.append(&plate::rule(Some(0)));
                }
                let redraw = draw.borrow().clone();
                card.append(&kept_row(keep, redraw));
            }
            column.append(&card);
            list.append(&column);
        })
    };
    *draw.borrow_mut() = Some(again.clone());
    again();
    let _ = browser;
    plate.root.clone().upcast()
}

/// One line. The file, where it came from and when, and — hovered — the two
/// things you do with it. A file that has gone from where it was saved is
/// faint, and does nothing when clicked.
fn kept_row(keep: &Keep, redraw: Option<Rc<dyn Fn()>>) -> gtk::Widget {
    let row = gtk::Box::new(gtk::Orientation::Horizontal, 12);
    row.add_css_class("plate-row");
    let there = keep.still_there();
    let mark = gtk::Image::from_icon_name(if there {
        "text-x-generic-symbolic"
    } else {
        "image-missing-symbolic"
    });
    mark.set_width_request(18);
    mark.add_css_class(if there { "row-mark" } else { "row-mark-faint" });
    row.append(&mark);

    let names = gtk::Box::new(gtk::Orientation::Vertical, 2);
    let name = gtk::Label::new(Some(&keep.name));
    name.set_xalign(0.0);
    name.set_ellipsize(gtk::pango::EllipsizeMode::Middle);
    name.add_css_class(if there {
        "row-title"
    } else {
        "row-title-faint"
    });
    names.append(&name);
    let said = if keep.from.is_empty() {
        When::said(keep.date)
    } else {
        format!("{} · {}", keep.from, When::said(keep.date))
    };
    let under = gtk::Label::new(Some(&said));
    under.set_xalign(0.0);
    under.set_ellipsize(gtk::pango::EllipsizeMode::End);
    under.add_css_class("row-detail");
    names.append(&under);
    names.set_hexpand(true);
    row.append(&names);

    let doing = gtk::Box::new(gtk::Orientation::Horizontal, 6);
    if there {
        let keep = keep.clone();
        doing.append(&plate::quick("Show in Files", move || {
            crate::loot::shared().borrow().reveal(&keep)
        }));
    }
    let gone = keep.clone();
    let remove = plate::quick("Remove", move || {
        crate::loot::shared().borrow_mut().forget(gone.id());
        if let Some(redraw) = &redraw {
            redraw();
        }
    });
    remove.add_css_class("quick-warn");
    doing.append(&remove);
    // Shown while the pointer is on the row, as upstream's `hovering`.
    doing.set_visible(false);
    row.append(&doing);
    let hover = gtk::EventControllerMotion::new();
    let (on, off) = (doing.clone(), doing.clone());
    hover.connect_enter(move |_, _, _| on.set_visible(true));
    hover.connect_leave(move |_| off.set_visible(false));
    row.add_controller(hover);

    if there {
        let open = keep.clone();
        let click = gtk::GestureClick::new();
        click.connect_released(move |_, _, _, _| crate::loot::shared().borrow().open(&open));
        row.add_controller(click);
    }
    row.upcast()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn how_long_ago_a_thing_was() {
        let now = crate::session::now();
        assert_eq!(When::said(now), "just now");
        assert_eq!(When::said(now - 120.0), "2 minutes ago");
        assert_eq!(When::said(now - 3600.0), "1 hour ago");
        assert_eq!(When::said(now - 3.0 * 86_400.0), "3 days ago");
        assert_eq!(When::said(now - 14.0 * 86_400.0), "2 weeks ago");
        assert_eq!(When::said(now - 400.0 * 86_400.0), "1 year ago");
    }

    #[test]
    fn today_and_yesterday_are_said_as_such() {
        let now = crate::session::now();
        assert_eq!(When::day(now), "Today");
        assert_eq!(When::day(now - 86_400.0), "Yesterday");
        // Far enough back to be a date, whatever the hour it is run at.
        let then = When::day(now - 40.0 * 86_400.0);
        assert!(
            then.chars().next().is_some_and(|c| c.is_ascii_digit()),
            "{then}"
        );
    }

    #[test]
    fn the_clock_is_two_and_two() {
        let said = When::clock(crate::session::now());
        assert_eq!(said.len(), 5, "{said}");
        assert_eq!(said.chars().nth(2), Some(':'));
    }

    #[test]
    fn sizes_as_the_formatter_says_them() {
        assert_eq!(bytes_said(512), "512 bytes");
        assert_eq!(bytes_said(2_000), "2.0 kB");
        assert_eq!(bytes_said(5_400_000), "5.4 MB");
        assert_eq!(bytes_said(3_000_000_000), "3.0 GB");
    }
}
