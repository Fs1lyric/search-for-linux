//! Port of Plate.swift: the pieces every panel is made of, so that Settings,
//! History, Downloads, Passwords and Bookmarks read as one kind of thing: the
//! same plate, the same title with the cross beside it, the same hairline
//! cards with a rule between lines, the same field for searching. Built once
//! here; each panel only says what goes in it.
//!
//! SwiftUI views become GTK widgets of the same make; the measures are
//! upstream's, the look is in style.rs under `.plate*`.

use gtk::prelude::*;

/// The plate: a rounded card with a title, a cross, whatever the panel is
/// about, and — when there is one — a foot below a hairline.
pub struct Plate {
    pub root: gtk::Box,
    /// Where the panel puts what it is about.
    pub content: gtk::Box,
    /// The foot, below a hairline; hidden until something goes in it.
    pub foot: gtk::Box,
    foot_rule: gtk::Separator,
    pub title: gtk::Label,
}

impl Plate {
    /// A card over the page (`as_tab` false) or, in a tab of its own, the same
    /// title and content as wide as the card was down the middle of the page:
    /// no card, no shadow, no cross — the tab is what closes.
    pub fn new(title: &str, width: i32, as_tab: bool, close: impl Fn() + 'static) -> Plate {
        let root = gtk::Box::new(gtk::Orientation::Vertical, 0);
        let title_label = gtk::Label::new(Some(title));
        title_label.set_xalign(0.0);
        let content = gtk::Box::new(gtk::Orientation::Vertical, 0);
        let foot_rule = gtk::Separator::new(gtk::Orientation::Horizontal);
        foot_rule.add_css_class("plate-rule");
        foot_rule.set_margin_top(18);
        let foot = gtk::Box::new(gtk::Orientation::Horizontal, 8);
        foot_rule.set_visible(false);
        foot.set_visible(false);
        if as_tab {
            root.add_css_class("plate-page");
            title_label.add_css_class("plate-page-title");
            title_label.set_margin_top(44);
            title_label.set_margin_bottom(20);
            root.append(&title_label);
            root.append(&content);
            root.append(&foot_rule);
            foot.set_margin_top(14);
            foot.set_margin_bottom(14);
            root.append(&foot);
            root.set_margin_start(22);
            root.set_margin_end(22);
            root.set_width_request(width.min(width));
            root.set_halign(gtk::Align::Center);
            root.set_valign(gtk::Align::Start);
        } else {
            root.add_css_class("plate");
            root.set_width_request(width);
            root.set_halign(gtk::Align::Center);
            root.set_valign(gtk::Align::Center);
            let head = gtk::Box::new(gtk::Orientation::Horizontal, 10);
            head.set_margin_start(22);
            head.set_margin_end(22);
            head.set_margin_top(18);
            head.set_margin_bottom(14);
            title_label.add_css_class("plate-title");
            title_label.set_hexpand(true);
            head.append(&title_label);
            let door = gtk::Button::from_icon_name("window-close-symbolic");
            door.add_css_class("door");
            door.set_tooltip_text(Some("Done   esc"));
            door.connect_clicked(move |_| close());
            head.append(&door);
            root.append(&head);
            content.set_margin_start(22);
            content.set_margin_end(22);
            root.append(&content);
            root.append(&foot_rule);
            foot.set_margin_start(22);
            foot.set_margin_end(22);
            foot.set_margin_top(14);
            foot.set_margin_bottom(14);
            root.append(&foot);
            // Without a foot, room below the content instead.
            content.set_margin_bottom(20);
        }
        Plate {
            root,
            content,
            foot,
            foot_rule,
            title: title_label,
        }
    }

    /// The foot shown, below its hairline.
    pub fn show_foot(&self) {
        self.foot_rule.set_visible(true);
        self.foot.set_visible(true);
        self.content.set_margin_bottom(0);
    }
}

/// A group of lines in one hairline box.
pub fn card() -> gtk::Box {
    let b = gtk::Box::new(gtk::Orientation::Vertical, 0);
    b.add_css_class("plate-card");
    b.set_overflow(gtk::Overflow::Hidden);
    b
}

/// The hairline between two lines of a card, inset like the text unless the
/// card says otherwise.
pub fn rule(inset: Option<i32>) -> gtk::Separator {
    let s = gtk::Separator::new(gtk::Orientation::Horizontal);
    s.add_css_class("plate-rule");
    s.set_margin_start(inset.unwrap_or(RULE_INSET));
    s
}

/// Where a Rule without an inset of its own starts.
pub const RULE_INSET: i32 = 14;

/// One thing to set or do: what it is on the left, the control on the right.
pub fn line(title: &str, detail: Option<&str>, control: Option<&gtk::Widget>) -> gtk::Box {
    let row = gtk::Box::new(gtk::Orientation::Horizontal, 16);
    row.add_css_class("plate-line");
    let words = gtk::Box::new(gtk::Orientation::Vertical, 3);
    words.set_hexpand(true);
    words.set_valign(gtk::Align::Center);
    let t = gtk::Label::new(Some(title));
    t.set_xalign(0.0);
    t.add_css_class("plate-ink");
    words.append(&t);
    if let Some(d) = detail {
        let d = gtk::Label::new(Some(d));
        d.set_xalign(0.0);
        d.set_wrap(true);
        d.set_lines(3);
        d.set_ellipsize(gtk::pango::EllipsizeMode::End);
        d.add_css_class("plate-detail");
        words.append(&d);
    }
    row.append(&words);
    if let Some(c) = control {
        c.set_valign(gtk::Align::Center);
        row.append(c);
    }
    row
}

/// A small heading over a card, for when a panel has more than one.
pub fn caption(text: &str) -> gtk::Label {
    let l = gtk::Label::new(Some(text));
    l.set_xalign(0.0);
    l.add_css_class("plate-caption");
    l.set_margin_start(2);
    l
}

/// The field for narrowing a list. The wash, the glass, the caret.
pub fn hunt(prompt: &str) -> gtk::SearchEntry {
    let e = gtk::SearchEntry::new();
    e.set_placeholder_text(Some(prompt));
    e.add_css_class("plate-hunt");
    e
}

/// What a panel says when its list is empty.
pub fn nothing(text: &str) -> gtk::Label {
    let l = gtk::Label::new(Some(text));
    l.set_xalign(0.0);
    l.set_hexpand(true);
    l.add_css_class("plate-nothing");
    l
}

/// A small text action inside a row — Show, Copy, Remove.
pub fn quick(title: &str, act: impl Fn() + 'static) -> gtk::Button {
    let b = gtk::Button::with_label(title);
    b.add_css_class("plate-quick");
    b.connect_clicked(move |_| act());
    b
}

/// The filled or plain round button in a foot ("Pill").
pub fn pill(title: &str, filled: bool, act: impl Fn() + 'static) -> gtk::Button {
    let b = gtk::Button::with_label(title);
    b.add_css_class(if filled {
        "plate-pill-filled"
    } else {
        "plate-pill"
    });
    b.connect_clicked(move |_| act());
    b
}

/// A muted word in a foot (a count, "kept for 30 days").
pub fn foot_text(text: &str, faint: bool) -> gtk::Label {
    let l = gtk::Label::new(Some(text));
    l.add_css_class(if faint { "plate-faint" } else { "plate-muted" });
    l
}
