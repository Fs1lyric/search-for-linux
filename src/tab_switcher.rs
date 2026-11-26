//! Port of TabSwitcher.swift: ⌃Tab, the tabs of the space on screen as
//! pictures, the one you are on first and then the ones you last left,
//! latest first. One gesture's order stays fixed until ⌃ is let go of, so
//! walking it does not rearrange what is being walked.
//!
//! The small windows beside it (its moons) come with Little.swift.

use std::collections::HashMap;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Direction {
    Left,
    Right,
    Up,
    Down,
}

/// A letter pressed with ⌃ still held, on the card picked (Settings › Tabs
/// › Keys in the tab switcher).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    Close,
    Reload,
    Mute,
}

impl Action {
    pub fn from_key(key: &str) -> Option<Action> {
        match key {
            "w" => Some(Action::Close),
            "r" => Some(Action::Reload),
            "m" => Some(Action::Mute),
            _ => None,
        }
    }
}

#[derive(Default)]
pub struct TabSwitcher {
    /// The tabs left, latest first, in every space.
    recent: Vec<String>,
    /// The grid's order: the tabs left and the links opened behind the page,
    /// latest first.
    used: Vec<String>,
    pub candidates: Vec<String>,
    pub selected: Option<String>,
    pub visible: bool,
    /// The card the gesture started on: the tab on screen.
    pub home: Option<String>,
    /// Pictures of the tabs, as they were when left: (address, picture).
    previews: HashMap<String, (String, gtk::gdk::Texture)>,
}

impl TabSwitcher {
    pub fn active(&self) -> bool {
        self.home.is_some()
    }

    fn ring(&self) -> &[String] {
        &self.candidates
    }

    /// The latest tab left that is still among `row`, other than `id`: where
    /// a pin's number pressed again goes back to.
    pub fn last_left(&self, row: &[String], other: &str) -> Option<String> {
        self.recent
            .iter()
            .find(|r| r.as_str() != other && row.contains(r))
            .cloned()
    }

    /// The tab just left goes to the front. Tabs that are gone fall out, and
    /// only the ten latest keep a picture.
    pub fn left(&mut self, id: &str, alive: &[String]) {
        self.recent.retain(|r| r != id && alive.contains(r));
        self.recent.insert(0, id.to_string());
        self.used.retain(|r| r != id && alive.contains(r));
        self.used.insert(0, id.to_string());
        let kept: Vec<String> = self.recent.iter().take(10).cloned().collect();
        self.previews.retain(|k, _| kept.contains(k));
    }

    /// A link opened behind the page: it is in the grid's order from now on.
    pub fn opened_behind(&mut self, id: &str) {
        self.used.retain(|r| r != id);
        self.used.insert(0, id.to_string());
    }

    /// The grid: the tab on screen, the one left last, then the rest in the
    /// order they were used, then the row. Ten at most. `behind_first`: the
    /// tab on screen has no tab left behind it yet.
    pub fn ordered(
        &self,
        row: &[String],
        current: Option<&str>,
        behind_first: bool,
    ) -> Vec<String> {
        let back: Vec<String> = if behind_first {
            vec![]
        } else {
            self.recent
                .iter()
                .find(|r| Some(r.as_str()) != current && row.contains(r))
                .cloned()
                .into_iter()
                .collect()
        };
        let mut seen = std::collections::HashSet::new();
        current
            .map(String::from)
            .into_iter()
            .chain(back)
            .chain(self.used.iter().cloned())
            .chain(row.iter().cloned())
            .filter(|id| row.contains(id) && seen.insert(id.clone()))
            .take(10)
            .collect()
    }

    /// ⌃Tab pressed: the gesture starts on the tab on screen, the card after
    /// it picked (the last, backwards); pressed again, the next.
    pub fn step(&mut self, row: &[String], current: &str, backwards: bool) -> bool {
        if self.active() {
            self.walk(backwards);
            return true;
        }
        if !row.iter().any(|r| r == current) {
            return false;
        }
        let planet = self.ordered(row, Some(current), false);
        self.begin(current, planet, backwards)
    }

    fn begin(&mut self, home: &str, planet: Vec<String>, backwards: bool) -> bool {
        self.candidates = planet;
        if self.candidates.len() < 2 || self.candidates.first().map(String::as_str) != Some(home) {
            self.candidates.clear();
            return false;
        }
        self.home = Some(home.to_string());
        self.selected = Some(if backwards {
            self.candidates.last().cloned().unwrap_or_default()
        } else {
            self.candidates[1].clone()
        });
        true
    }

    fn walk(&mut self, backwards: bool) {
        let ring = self.ring().to_vec();
        let Some(i) = self
            .selected
            .as_ref()
            .and_then(|s| ring.iter().position(|r| r == s))
        else {
            return;
        };
        let n = ring.len() as isize;
        let next = ((i as isize + if backwards { -1 } else { 1 }) + n) % n;
        self.selected = Some(ring[next as usize].clone());
        self.visible = true;
    }

    /// The arrows: along the row, or up and down its two lines of five.
    pub fn move_by(&mut self, direction: Direction) {
        let ring = self.ring().to_vec();
        let Some(i) = self
            .selected
            .as_ref()
            .and_then(|s| ring.iter().position(|r| r == s))
        else {
            return;
        };
        self.visible = true;
        let n = ring.len();
        match direction {
            Direction::Left => self.selected = Some(ring[(i + n - 1) % n].clone()),
            Direction::Right => self.selected = Some(ring[(i + 1) % n].clone()),
            Direction::Up => {
                if i >= 5 {
                    self.selected = Some(ring[i - 5].clone());
                }
            }
            Direction::Down => {
                if i < 5 && n > 5 {
                    self.selected = Some(ring[(i + 5).min(n - 1)].clone());
                }
            }
        }
    }

    /// A card's tab closed while the switcher is up.
    pub fn remove(&mut self, id: &str) {
        if !self.active() {
            return;
        }
        if self.home.as_deref() == Some(id) {
            return self.cancel();
        }
        let before = self.ring().to_vec();
        let Some(i) = before.iter().position(|r| r == id) else {
            return;
        };
        self.candidates.retain(|c| c != id);
        if self.ring().len() <= 1 {
            return self.cancel();
        }
        if self.selected.as_deref() == Some(id) {
            self.selected = Some(before[(i + 1) % before.len()].clone());
        }
    }

    /// ⌃ let go: the card picked, if it is still there.
    pub fn finish(&mut self, picking: Option<&str>) -> Option<String> {
        let target = picking.map(String::from).or_else(|| self.selected.clone());
        let valid = target.filter(|t| self.ring().contains(t));
        self.cancel();
        valid
    }

    pub fn cancel(&mut self) {
        self.candidates.clear();
        self.home = None;
        self.selected = None;
        self.visible = false;
    }

    pub fn reset(&mut self) {
        self.cancel();
        self.recent.clear();
        self.used.clear();
        self.previews.clear();
    }

    pub fn preview(&self, id: &str, address: Option<&str>) -> Option<gtk::gdk::Texture> {
        let (a, t) = self.previews.get(id)?;
        (Some(a.as_str()) == address).then(|| t.clone())
    }

    pub fn cache_preview(&mut self, id: &str, address: &str, image: gtk::gdk::Texture) {
        let kept = self.recent.iter().take(10).any(|r| r == id);
        if kept || (self.visible && self.ring().iter().any(|r| r == id)) {
            self.previews
                .insert(id.to_string(), (address.to_string(), image));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ids(v: &[&str]) -> Vec<String> {
        v.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn the_tab_left_last_comes_second() {
        let mut s = TabSwitcher::default();
        let row = ids(&["a", "b", "c", "d"]);
        s.left("c", &row);
        s.left("b", &row);
        // On d, having left c then b: d, b, c, then the row.
        assert_eq!(
            s.ordered(&row, Some("d"), false),
            ids(&["d", "b", "c", "a"])
        );
    }

    #[test]
    fn a_step_picks_the_next_card_and_walks_round() {
        let mut s = TabSwitcher::default();
        let row = ids(&["a", "b", "c"]);
        s.left("b", &row);
        assert!(s.step(&row, "a", false));
        assert_eq!(s.selected.as_deref(), Some("b"));
        s.step(&row, "a", false);
        assert_eq!(s.selected.as_deref(), Some("c"));
        s.step(&row, "a", false);
        assert_eq!(s.selected.as_deref(), Some("a"));
        assert_eq!(s.finish(None).as_deref(), Some("a"));
        assert!(!s.active());
    }

    #[test]
    fn backwards_starts_from_the_last() {
        let mut s = TabSwitcher::default();
        let row = ids(&["a", "b", "c"]);
        s.step(&row, "a", true);
        assert_eq!(s.selected.as_deref(), Some("c"));
    }

    #[test]
    fn one_tab_is_no_gesture() {
        let mut s = TabSwitcher::default();
        assert!(!s.step(&ids(&["a"]), "a", false));
        assert!(!s.active());
    }

    #[test]
    fn ten_cards_at_most_and_two_lines_of_five() {
        let mut s = TabSwitcher::default();
        let row: Vec<String> = (0..14).map(|i| format!("t{i}")).collect();
        s.step(&row, "t0", false);
        assert_eq!(s.candidates.len(), 10);
        s.move_by(Direction::Down);
        assert_eq!(s.selected.as_deref(), Some("t6"));
        s.move_by(Direction::Up);
        assert_eq!(s.selected.as_deref(), Some("t1"));
    }

    #[test]
    fn closing_the_picked_card_picks_the_next() {
        let mut s = TabSwitcher::default();
        let row = ids(&["a", "b", "c"]);
        s.step(&row, "a", false);
        s.remove("b");
        assert_eq!(s.selected.as_deref(), Some("c"));
        s.remove("a");
        assert!(!s.active());
    }
}

// MARK: - the overlay (TabSwitcherOverlay)

use crate::browser::BrowserRef;
use gtk::prelude::*;

/// The grid over the page: up to five cards to a line, each its page's
/// picture with its mark and title under it, the picked one ringed.
pub fn overlay(browser: &BrowserRef) -> gtk::Widget {
    let shade = gtk::Box::new(gtk::Orientation::Vertical, 0);
    shade.add_css_class("tab-switcher-shade");
    shade.set_visible(false);
    let grid = gtk::Grid::new();
    grid.add_css_class("tab-switcher");
    grid.set_column_spacing(8);
    grid.set_row_spacing(8);
    grid.set_halign(gtk::Align::Center);
    grid.set_valign(gtk::Align::Center);
    grid.set_vexpand(true);
    shade.set_hexpand(true);
    shade.set_vexpand(true);
    shade.set_halign(gtk::Align::Fill);
    shade.set_valign(gtk::Align::Fill);
    shade.append(&grid);
    // A click outside the cards: the switcher goes.
    let click = gtk::GestureClick::new();
    let b = std::rc::Rc::downgrade(browser);
    click.connect_released(move |_, _, _, _| {
        if let Some(b) = b.upgrade() {
            b.switcher.borrow_mut().cancel();
            b.tell(crate::browser::Event::Switcher);
        }
    });
    shade.add_controller(click);
    let b = std::rc::Rc::downgrade(browser);
    let s = shade.clone();
    browser.watch(move |_, e| {
        if *e != crate::browser::Event::Switcher {
            return;
        }
        let Some(b) = b.upgrade() else { return };
        draw(&b, &s, &grid);
    });
    shade.upcast()
}

fn draw(browser: &BrowserRef, shade: &gtk::Box, grid: &gtk::Grid) {
    let (visible, cards, selected) = {
        let s = browser.switcher.borrow();
        (s.visible, s.candidates.clone(), s.selected.clone())
    };
    shade.set_visible(visible);
    while let Some(c) = grid.first_child() {
        grid.remove(&c);
    }
    if !visible {
        return;
    }
    let width = 176;
    let picture = ((width - 16) as f64 * 0.62) as i32;
    for (n, id) in cards.into_iter().enumerate() {
        let Some(tab) = browser.tab(&id) else {
            continue;
        };
        let card = gtk::Box::new(gtk::Orientation::Vertical, 6);
        card.add_css_class("tab-card");
        if selected.as_deref() == Some(id.as_str()) {
            card.add_css_class("picked");
        }
        card.set_size_request(width, -1);
        card.set_hexpand(false);
        card.set_halign(gtk::Align::Start);
        let shot = browser
            .switcher
            .borrow()
            .preview(&id, tab.address().as_deref());
        let frame = gtk::Box::new(gtk::Orientation::Vertical, 0);
        frame.add_css_class("tab-card-picture");
        frame.set_size_request(width - 16, picture);
        frame.set_overflow(gtk::Overflow::Hidden);
        match shot {
            Some(t) => {
                let p = gtk::Picture::for_paintable(&t);
                p.set_content_fit(gtk::ContentFit::Cover);
                p.set_size_request(width - 16, picture);
                p.set_can_shrink(true);
                frame.append(&p);
            }
            None => {
                let m = crate::side::mark(&tab, 28);
                m.set_vexpand(true);
                m.set_valign(gtk::Align::Center);
                m.set_halign(gtk::Align::Center);
                frame.append(&m);
            }
        }
        card.append(&frame);
        let line = gtk::Box::new(gtk::Orientation::Horizontal, 6);
        line.append(&crate::side::mark(&tab, 14));
        let t = gtk::Label::new(Some(&tab.label()));
        t.set_ellipsize(gtk::pango::EllipsizeMode::End);
        t.set_xalign(0.0);
        t.set_hexpand(true);
        t.add_css_class("tab-card-title");
        // An ellipsized title still asks for its whole width: held to the card's.
        t.set_max_width_chars(1);
        line.append(&t);
        card.append(&line);
        let pick = gtk::GestureClick::new();
        let b = browser.clone();
        let i = id.clone();
        pick.connect_released(move |g, _, _, _| {
            g.set_state(gtk::EventSequenceState::Claimed);
            let chosen = b.switcher.borrow_mut().finish(Some(&i));
            b.tell(crate::browser::Event::Switcher);
            if let Some(c) = chosen {
                b.select(&c);
            }
        });
        card.add_controller(pick);
        // Five to a line.
        grid.attach(&card, (n % 5) as i32, (n / 5) as i32, 1, 1);
    }
}

/// A page's picture for its card, taken a moment after it is left.
pub fn picture(browser: &BrowserRef, tab: &crate::tab::TabRef) {
    let Some(view) = tab.built() else { return };
    let Some(address) = tab.address() else { return };
    let b = std::rc::Rc::downgrade(browser);
    let id = tab.id.clone();
    webkit6::prelude::WebViewExt::snapshot(
        &view,
        webkit6::SnapshotRegion::Visible,
        webkit6::SnapshotOptions::NONE,
        gtk::gio::Cancellable::NONE,
        move |r| {
            let (Some(b), Ok(t)) = (b.upgrade(), r) else {
                return;
            };
            // At a card's width (Tab.preview(width: 180)).
            let Some(t) = scaled(&t, 160) else { return };
            b.switcher.borrow_mut().cache_preview(&id, &address, t);
        },
    );
}

/// A picture made `width` wide, its height in proportion.
fn scaled(t: &gtk::gdk::Texture, width: i32) -> Option<gtk::gdk::Texture> {
    use gtk::gdk_pixbuf::Pixbuf;
    let png = t.save_to_png_bytes();
    let stream = gtk::gio::MemoryInputStream::from_bytes(&png);
    let pix = Pixbuf::from_stream(&stream, gtk::gio::Cancellable::NONE).ok()?;
    let h = (pix.height() as f64 * width as f64 / pix.width().max(1) as f64).round() as i32;
    let small = pix.scale_simple(width, h.max(1), gtk::gdk_pixbuf::InterpType::Bilinear)?;
    #[allow(deprecated)]
    Some(gtk::gdk::Texture::for_pixbuf(&small))
}
