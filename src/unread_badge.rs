//! Port of UnreadBadge.swift: what a page says is waiting for you, read off
//! the front of its title the way WhatsApp, Messenger, Facebook, X and
//! Discord put it there: "(3) WhatsApp", "(12+) …". A pin shows its icon and
//! never its title, so on a pin the count was only to be had by holding the
//! pointer over it.
//!
//! Only a count at the very front, in brackets: a number further along is
//! as likely to be a year ("Dune (2021) - IMDb") as anything waiting.

use gtk::prelude::*;

/// The count as the badge shows it, nil for none: "3", "12+", "99+".
pub fn count(title: &str) -> Option<String> {
    let title = title.trim();
    let rest = title.strip_prefix('(')?;
    let close = rest.find(')')?;
    let mut inside = rest[..close].trim();
    let more = inside.ends_with('+');
    if more {
        inside = &inside[..inside.len() - 1];
    }
    if !(1..=5).contains(&inside.chars().count()) || !inside.chars().all(|c| c.is_ascii_digit()) {
        return None;
    }
    let n: u32 = inside.parse().ok()?;
    if n == 0 {
        return None;
    }
    if n > 99 {
        return Some("99+".into());
    }
    Some(if more { format!("{n}+") } else { n.to_string() })
}

/// The badge's count for a tab as a pin: the page's own title, not the name
/// the pin was given, and nothing while it sleeps.
pub fn unread(tab: &crate::tab::Tab) -> Option<String> {
    if tab.asleep() {
        None
    } else {
        count(&tab.title())
    }
}

/// The count hung from the top right of a pin's icon, as an app's hangs from
/// its icon in the Dock: red, ringed in the square's own grey, drawn only (a
/// click on it is a click on the pin). `icon`: the icon's side.
/// `key` names the pin across redraws: the badge grows in from 0.6 as it
/// fades in, on quick, the first time a count is hung there
/// (`.transition(.scale(scale: 0.6).combined(with: .opacity))`), and is
/// simply there on every redraw after.
pub fn hang(key: &str, over: &gtk::Widget, count: Option<String>, icon: i32) -> gtk::Widget {
    let fresh = crate::motion_run::arrived("unread", key, count.is_some());
    let Some(count) = count else {
        return over.clone();
    };
    let o = gtk::Overlay::new();
    o.set_child(Some(over));
    let badge = gtk::Label::new(Some(&count));
    badge.add_css_class("unread-badge");
    badge.set_can_target(false);
    badge.set_halign(gtk::Align::End);
    badge.set_valign(gtk::Align::Start);
    let attrs = gtk::pango::AttrList::new();
    let mut font = gtk::pango::FontDescription::new();
    font.set_absolute_size((icon as f64 * 0.45).max(7.0) * gtk::pango::SCALE as f64);
    font.set_weight(gtk::pango::Weight::Bold);
    attrs.insert(gtk::pango::AttrFontDesc::new(&font));
    badge.set_attributes(Some(&attrs));
    badge.set_size_request((icon as f64 * 0.7) as i32, (icon as f64 * 0.7) as i32);
    badge.set_margin_end(-(icon as f64 * 0.3) as i32);
    badge.set_margin_top(-(icon as f64 * 0.25) as i32);
    o.add_overlay(&badge);
    if fresh {
        badge.set_visible(false);
        crate::motion_run::show_scaled(
            &badge,
            true,
            0.6,
            crate::motion_run::Anchor::Center,
            crate::design::motion::quick_curve(),
        );
    }
    o.set_accessible_role(gtk::AccessibleRole::Group);
    badge.update_property(&[gtk::accessible::Property::Label(&format!("{count} unread"))]);
    o.upcast()
}

#[cfg(test)]
mod tests {
    use super::*;


    #[test]
    fn counts_at_the_front() {
        assert_eq!(count("(3) WhatsApp").as_deref(), Some("3"));
        assert_eq!(count("(12) Messenger").as_deref(), Some("12"));
        assert_eq!(count("(12+) Telegram").as_deref(), Some("12+"));
        assert_eq!(count("( 4 ) Discord").as_deref(), Some("4"));
        assert_eq!(count("  (7) X").as_deref(), Some("7"));
    }

    #[test]
    fn capped_at_ninety_nine() {
        assert_eq!(count("(150) Facebook").as_deref(), Some("99+"));
    }

    #[test]
    fn nothing_else_is_a_count() {
        for title in [
            "WhatsApp",
            "(0) WhatsApp",
            "Dune (2021) - IMDb",
            "(beta) Notes",
            "()",
            "(3",
            "(123456) x",
            "(١٢) Arabic digits",
            "Inbox (3) - Gmail",
            "",
        ] {
            assert_eq!(count(title), None, "{title}");
        }
    }
}
