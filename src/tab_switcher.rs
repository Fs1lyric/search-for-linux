//! Port of TabSwitcher.swift: ⌃Tab, the tabs of the space on screen as
//! pictures, the one you are on first and then the ones you last left,
//! latest first. One gesture's order stays fixed until ⌃ is let go of, so
//! walking it does not rearrange what is being walked.
//!
//! The small windows sit beside it as its moons (Little.swift): from one
//! of them the gesture starts on a moon, and the ring is the moons then
//! the grid.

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
    /// ⌃W: closed as ⌘W closes it (a pin is put down); a small window closed.
    Close,
    /// ⌃R: its page loaded again.
    Reload,
    /// ⌃M: its sound off, or on again.
    Mute,
    /// ⌃O: a small window into the row, as its Open in Search.
    Keep,
}

impl Action {
    pub fn from_key(key: &str) -> Option<Action> {
        match key {
            "w" => Some(Action::Close),
            "r" => Some(Action::Reload),
            "m" => Some(Action::Mute),
            "o" => Some(Action::Keep),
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
    /// The card the gesture started on: the tab on screen, or the small
    /// window it was pressed in.
    pub home: Option<String>,
    /// The small windows beside the grid (Little.swift), at most four.
    pub moons: Vec<String>,
    /// Walked from a small window: its moons come first, then the planet.
    moons_lead: bool,
    /// A moon's page and the tab it was lifted from, for the card to say so.
    pub partners: HashMap<String, String>,
    /// Pictures of the tabs, as they were when left: (address, picture).
    previews: HashMap<String, (String, gtk::gdk::Texture)>,
    preview_tasks: HashMap<String, gtk::gio::Cancellable>,
}

impl TabSwitcher {
    pub fn active(&self) -> bool {
        self.home.is_some()
    }

    /// At most this many small windows have a card.
    pub const MOST_MOONS: usize = 4;

    /// Every card in the order ⌃Tab walks them: the grid, then its moons,
    /// or the moons first when the gesture started on one.
    fn ring(&self) -> Vec<String> {
        if self.moons_lead {
            self.moons.iter().chain(&self.candidates).cloned().collect()
        } else {
            self.candidates.iter().chain(&self.moons).cloned().collect()
        }
    }

    /// Up to three to a column, and the columns even: four moons are two
    /// and two, not three and one.
    pub fn moon_columns(&self) -> usize {
        (self.moons.len() + 2) / 3
    }

    pub fn moons_per_column(&self) -> usize {
        let columns = self.moon_columns();
        if columns == 0 {
            0
        } else {
            (self.moons.len() + columns - 1) / columns
        }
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
        self.preview_tasks.retain(|k, task| {
            if kept.contains(k) {
                true
            } else {
                task.cancel();
                false
            }
        });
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
        self.step_with_moons(row, current, backwards, &[])
    }

    /// The same, with the small windows beside the grid: one tab and a
    /// small window is still somewhere to go.
    pub fn step_with_moons(
        &mut self,
        row: &[String],
        current: &str,
        backwards: bool,
        moons: &[String],
    ) -> bool {
        if self.active() {
            self.walk(backwards);
            return true;
        }
        if !row.iter().any(|r| r == current) {
            return false;
        }
        let planet = self.ordered(row, Some(current), false);
        let moons: Vec<String> = moons
            .iter()
            .filter(|m| !planet.contains(m))
            .cloned()
            .collect();
        self.begin(current, planet, moons, false, backwards)
    }

    /// ⌃Tab in a small window: the same planet and moons, the moons first,
    /// walked from this one. The moons are in the order they were last in
    /// front, this one leading.
    pub fn step_from_moon(
        &mut self,
        moon: &str,
        moons: &[String],
        planet: &[String],
        backwards: bool,
    ) -> bool {
        if self.active() {
            self.walk(backwards);
            return true;
        }
        if !moons.iter().any(|m| m == moon) {
            return false;
        }
        let mut seen = std::collections::HashSet::new();
        let latest: Vec<String> = std::iter::once(moon.to_string())
            .chain(self.recent.iter().cloned())
            .chain(moons.iter().cloned())
            .filter(|id| moons.contains(id) && seen.insert(id.clone()))
            .collect();
        let planet: Vec<String> = planet.iter().take(10).cloned().collect();
        self.begin(moon, planet, latest, true, backwards)
    }

    fn begin(
        &mut self,
        home: &str,
        planet: Vec<String>,
        moons: Vec<String>,
        moons_lead: bool,
        backwards: bool,
    ) -> bool {
        self.candidates = planet;
        self.moons = moons.into_iter().take(Self::MOST_MOONS).collect();
        self.moons_lead = moons_lead;
        let ring = self.ring();
        if ring.len() < 2 || ring.first().map(String::as_str) != Some(home) {
            self.candidates.clear();
            self.moons.clear();
            self.moons_lead = false;
            return false;
        }
        self.home = Some(home.to_string());
        self.selected = Some(if backwards {
            ring.last().cloned().unwrap_or_default()
        } else {
            ring[1].clone()
        });
        true
    }

    fn walk(&mut self, backwards: bool) {
        let ring = self.ring();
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
        let ring = self.ring();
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
            // Up and down stay in the grid's columns, or the moons' own.
            Direction::Up | Direction::Down => {
                let up = direction == Direction::Up;
                let here = self.selected.clone().unwrap_or_default();
                if let Some(moon) = self.moons.iter().position(|m| *m == here) {
                    let per = self.moons_per_column().max(1);
                    let next = if up {
                        moon.checked_sub(1)
                    } else {
                        Some(moon + 1)
                    };
                    let Some(next) =
                        next.filter(|n| *n < self.moons.len() && n / per == moon / per)
                    else {
                        return;
                    };
                    self.selected = Some(self.moons[next].clone());
                } else if let Some(card) = self.candidates.iter().position(|c| *c == here) {
                    let m = self.candidates.len();
                    if up {
                        if card >= 5 {
                            self.selected = Some(self.candidates[card - 5].clone());
                        }
                    } else if card < 5 && m > 5 {
                        self.selected = Some(self.candidates[(card + 5).min(m - 1)].clone());
                    }
                }
                let _ = n;
            }
        }
    }

    /// A card's tab closed while the switcher is up.
    pub fn remove(&mut self, id: &str) {
        self.previews.remove(id);
        if let Some(task) = self.preview_tasks.remove(id) {
            task.cancel();
        }
        if !self.active() {
            return;
        }
        if self.home.as_deref() == Some(id) {
            return self.cancel();
        }
        let before = self.ring();
        let Some(i) = before.iter().position(|r| r == id) else {
            return;
        };
        self.candidates.retain(|c| c != id);
        self.moons.retain(|m| m != id);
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
        self.moons.clear();
        self.moons_lead = false;
        self.partners.clear();
        self.home = None;
        self.selected = None;
        self.visible = false;
    }

    pub fn reset(&mut self) {
        self.cancel();
        self.recent.clear();
        self.used.clear();
        self.previews.clear();
        for (_, task) in self.preview_tasks.drain() {
            task.cancel();
        }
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

    /// TabSwitcherTests: one tab and a small window is still somewhere to
    /// go, and the moons come after the grid.
    #[test]
    fn the_small_windows_are_the_grids_moons() {
        let mut s = TabSwitcher::default();
        let row = ids(&["a"]);
        let moons = ids(&["m1", "m2"]);
        assert!(
            s.step_with_moons(&row, "a", false, &moons),
            "one tab and a small window is somewhere to go"
        );
        assert_eq!(s.selected.as_deref(), Some("m1"));
        s.step_with_moons(&row, "a", false, &moons);
        assert_eq!(s.selected.as_deref(), Some("m2"));
        s.step_with_moons(&row, "a", false, &moons);
        assert_eq!(s.selected.as_deref(), Some("a"), "round the ring");
        s.cancel();
        assert!(s.moons.is_empty(), "the moons go with the gesture");
    }

    /// Walked from a small window: its moons come first, this one leading,
    /// then the planet.
    #[test]
    fn from_a_moon_the_moons_lead() {
        let mut s = TabSwitcher::default();
        let moons = ids(&["m1", "m2"]);
        let planet = ids(&["a", "b"]);
        assert!(s.step_from_moon("m2", &moons, &planet, false));
        assert_eq!(s.moons, ids(&["m2", "m1"]), "the one it started in first");
        assert_eq!(s.selected.as_deref(), Some("m1"));
        s.step_from_moon("m2", &moons, &planet, false);
        assert_eq!(s.selected.as_deref(), Some("a"), "then the planet");
        // Backwards from a moon starts at the end of the ring.
        let mut s = TabSwitcher::default();
        assert!(s.step_from_moon("m1", &moons, &planet, true));
        assert_eq!(s.selected.as_deref(), Some("b"));
        // A moon that isn't one of them is no gesture.
        let mut s = TabSwitcher::default();
        assert!(!s.step_from_moon("gone", &moons, &planet, false));
    }

    /// Four moons are two columns of two, not three and one.
    #[test]
    fn the_moons_columns_are_even() {
        let mut s = TabSwitcher::default();
        let planet = ids(&["a", "b"]);
        s.step_from_moon("m1", &ids(&["m1"]), &planet, false);
        assert_eq!((s.moon_columns(), s.moons_per_column()), (1, 1));
        s.cancel();
        s.step_from_moon("m1", &ids(&["m1", "m2", "m3", "m4"]), &planet, false);
        assert_eq!((s.moon_columns(), s.moons_per_column()), (2, 2));
        s.cancel();
        // Never more than four, however many are open.
        s.step_from_moon("m1", &ids(&["m1", "m2", "m3", "m4", "m5"]), &planet, false);
        assert_eq!(s.moons.len(), TabSwitcher::MOST_MOONS);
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
    let (shade, grid, moons, white) = parts();
    MOONS.with(|m| m.borrow_mut().push((browser.clone(), moons)));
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
        draw(&b, &s, &grid, &white);
    });
    shade.upcast()
}

thread_local! {
    /// Each window's moons panel, beside its grid.
    static MOONS: std::cell::RefCell<Vec<(BrowserRef, gtk::Box)>> =
        const { std::cell::RefCell::new(Vec::new()) };
}

/// The shade, the grid of cards, and the panel of moons beside it.
fn parts() -> (
    gtk::Box,
    gtk::Grid,
    gtk::Box,
    std::rc::Rc<crate::chosen::Chosen>,
) {
    let shade = gtk::Box::new(gtk::Orientation::Vertical, 0);
    shade.add_css_class("tab-switcher-shade");
    shade.set_visible(false);
    let beside = gtk::Box::new(gtk::Orientation::Horizontal, 12);
    beside.set_halign(gtk::Align::Center);
    beside.set_valign(gtk::Align::Center);
    beside.set_vexpand(true);
    let grid = gtk::Grid::new();
    grid.add_css_class("tab-switcher");
    grid.set_column_spacing(8);
    grid.set_row_spacing(8);
    grid.set_halign(gtk::Align::Center);
    grid.set_valign(gtk::Align::Center);
    // The moons: the small windows, in a panel of their own beside the
    // grid, in even columns, their cards smaller than a tab's.
    let moons = gtk::Box::new(gtk::Orientation::Horizontal, 6);
    moons.add_css_class("tab-switcher-moons");
    moons.set_valign(gtk::Align::Center);
    moons.set_visible(false);
    // The picked card's faint rectangle lies behind the grid and slides to
    // the card you step to (TabSwitcher.grid's offset on Motion.glide), it
    // is not a ring that turns on in one card and off in another.
    let white = crate::chosen::Chosen::around(&grid, "tab-card-chosen");
    white.holder.add_css_class("tab-switcher-panel");
    beside.append(&white.holder);
    beside.append(&moons);
    shade.set_hexpand(true);
    shade.set_vexpand(true);
    shade.set_halign(gtk::Align::Fill);
    shade.set_valign(gtk::Align::Fill);
    shade.append(&beside);
    (shade, grid, moons, white)
}

/// The switcher over a small window (Little.swift's TabSwitcherOverlay):
/// the same shade, grid and moons, drawn from the one switcher the small
/// windows share. `read` gives what it holds now, `planet` the browser
/// whose tabs the grid shows. Gives back the shade and the call that
/// draws it again.
pub fn moon_overlay(
    read: impl Fn() -> (bool, Vec<String>, Vec<String>, Option<String>, usize) + 'static,
    planet: impl Fn() -> Option<BrowserRef> + 'static,
) -> (gtk::Widget, std::rc::Rc<dyn Fn()>) {
    let (shade, grid, moons, white) = parts();
    let s = shade.clone();
    let again = move || {
        let (visible, cards, moon_ids, selected, per) = read();
        s.set_visible(visible);
        while let Some(c) = grid.first_child() {
            grid.remove(&c);
        }
        let planet = planet();
        draw_moons(
            planet.as_ref(),
            &moons,
            if visible { &moon_ids } else { &[] },
            per,
            selected.as_deref(),
        );
        if !visible {
            white.none();
            return;
        }
        let Some(browser) = planet else { return };
        let mut picked = None;
        for (n, id) in cards.into_iter().enumerate() {
            let on = selected.as_deref() == Some(id.as_str());
            if let Some(card) = tab_card(&browser, &id, on) {
                grid.attach(&card, (n % 5) as i32, (n / 5) as i32, 1, 1);
                if on {
                    picked = Some(card);
                }
            }
        }
        slide_to(&white, picked);
    };
    (shade.upcast(), std::rc::Rc::new(again))
}

/// A moon's card: its page, smaller than a tab's, named for its site.
fn moon_card(browser: Option<&BrowserRef>, id: &str, picked: bool) -> Option<gtk::Box> {
    let little = crate::little::holding(id)?;
    let tab = little.tab.clone();
    let width = 132;
    let card = gtk::Box::new(gtk::Orientation::Vertical, 6);
    card.add_css_class("tab-card");
    card.add_css_class("moon-card");
    if picked {
        card.add_css_class("picked");
    }
    card.set_size_request(width, -1);
    let frame = gtk::Box::new(gtk::Orientation::Vertical, 0);
    frame.add_css_class("tab-card-picture");
    frame.set_size_request(width - 12, ((width - 12) as f64 * 0.62) as i32);
    frame.set_overflow(gtk::Overflow::Hidden);
    let m = crate::side::mark(&tab, 24);
    m.set_vexpand(true);
    m.set_valign(gtk::Align::Center);
    m.set_halign(gtk::Align::Center);
    frame.append(&m);
    card.append(&frame);
    let title = gtk::Label::new(Some(&tab.label()));
    title.set_ellipsize(gtk::pango::EllipsizeMode::End);
    title.set_xalign(0.0);
    title.set_max_width_chars(1);
    title.add_css_class("tab-card-title");
    card.append(&title);
    let pick = gtk::GestureClick::new();
    let chosen = id.to_string();
    // As with a tab's card: the switcher is finished off rather than left
    // up behind the window brought forward (Browser.clickTabSwitcher).
    let planet = browser.cloned();
    pick.connect_released(move |g, _, _, _| {
        g.set_state(gtk::EventSequenceState::Claimed);
        match &planet {
            Some(b) => b.commit_tab_switch(Some(&chosen)),
            None => {
                if let Some(l) = crate::little::holding(&chosen) {
                    l.front();
                }
            }
        }
    });
    card.add_controller(pick);
    Some(card)
}

/// The moons beside a grid: in even columns, up to three to a column.
fn draw_moons(
    browser: Option<&BrowserRef>,
    panel: &gtk::Box,
    moons: &[String],
    per: usize,
    selected: Option<&str>,
) {
    while let Some(c) = panel.first_child() {
        panel.remove(&c);
    }
    panel.set_visible(!moons.is_empty());
    if moons.is_empty() {
        return;
    }
    for column in moons.chunks(per.max(1)) {
        let down = gtk::Box::new(gtk::Orientation::Vertical, 6);
        for id in column {
            if let Some(card) = moon_card(browser, id, selected == Some(id.as_str())) {
                down.append(&card);
            }
        }
        panel.append(&down);
    }
}

fn draw(
    browser: &BrowserRef,
    shade: &gtk::Box,
    grid: &gtk::Grid,
    white: &std::rc::Rc<crate::chosen::Chosen>,
) {
    let (visible, cards, selected, moons, per) = {
        let s = browser.switcher.borrow();
        (
            s.visible,
            s.candidates.clone(),
            s.selected.clone(),
            s.moons.clone(),
            s.moons_per_column(),
        )
    };
    shade.set_visible(visible);
    if let Some(panel) = MOONS.with(|m| {
        m.borrow()
            .iter()
            .find(|(b, _)| std::rc::Rc::ptr_eq(b, browser))
            .map(|(_, p)| p.clone())
    }) {
        draw_moons(
            Some(browser),
            &panel,
            if visible { &moons } else { &[] },
            per,
            selected.as_deref(),
        );
    }
    while let Some(c) = grid.first_child() {
        grid.remove(&c);
    }
    if !visible {
        white.none();
        return;
    }
    let mut picked = None;
    for (n, id) in cards.into_iter().enumerate() {
        let on = selected.as_deref() == Some(id.as_str());
        let Some(card) = tab_card(browser, &id, on) else {
            continue;
        };
        // Five to a line.
        grid.attach(&card, (n % 5) as i32, (n / 5) as i32, 1, 1);
        if on {
            picked = Some(card);
        }
    }
    slide_to(white, picked);
}

/// The faint rectangle to the card picked, once the grid it was attached to
/// has been laid out — until then a card has no place to slide to.
fn slide_to(white: &std::rc::Rc<crate::chosen::Chosen>, picked: Option<gtk::Box>) {
    let Some(card) = picked else {
        white.none();
        return;
    };
    white.when_laid_out(&card, crate::design::motion::glide_curve());
}

/// One tab's card: its page's picture with its mark and title under it,
/// the picked one ringed.
fn tab_card(browser: &BrowserRef, id: &str, picked: bool) -> Option<gtk::Box> {
    let width = 176;
    let picture = ((width - 16) as f64 * 0.62) as i32;
    {
        let id = id.to_string();
        let selected: Option<String> = picked.then(|| id.clone());
        let tab = browser.tab(&id)?;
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
        // A card clicked goes through commitTabSwitch, as ⌃ let go does,
        // so a moon's card brings its small window forward rather than
        // looking for a tab that isn't there (Browser.clickTabSwitcher).
        pick.connect_released(move |g, _, _, _| {
            g.set_state(gtk::EventSequenceState::Claimed);
            b.commit_tab_switch(Some(&i));
        });
        card.add_controller(pick);
        Some(card)
    }
}

/// A page's picture for its card, taken a moment after it is left.
pub fn picture(browser: &BrowserRef, tab: &crate::tab::TabRef) {
    let Some(view) = tab.built() else { return };
    let Some(address) = tab.address() else { return };
    let b = std::rc::Rc::downgrade(browser);
    let id = tab.id.clone();
    let task = gtk::gio::Cancellable::new();
    let previous = browser.switcher.borrow_mut().preview_tasks.insert(id.clone(), task.clone());
    if let Some(previous) = previous {
        previous.cancel();
    }
    let job = task.clone();
    webkit6::prelude::WebViewExt::snapshot(
        &view,
        webkit6::SnapshotRegion::Visible,
        webkit6::SnapshotOptions::NONE,
        Some(&task),
        move |result| {
            gtk::glib::spawn_future_local(async move {
                let pixels = match result {
                    Ok(texture) if !job.is_cancelled() => {
                        let worker_job = job.clone();
                        let source = PreviewPixels::download(&texture);
                        gtk::gio::spawn_blocking(move || {
                            let source = source?;
                            if worker_job.is_cancelled() {
                                return None;
                            }
                            let width = 160;
                            let height = (f64::from(source.height) * f64::from(width)
                                / f64::from(source.width)).round().max(1.0) as i32;
                            let small = source.scaled(width, height)?;
                            Some(PreviewPixels {
                                width,
                                height,
                                stride: small.rowstride(),
                                bytes: small.read_pixel_bytes(),
                            })
                        }).await.ok().flatten()
                    }
                    _ => None,
                };
                let Some(browser) = b.upgrade() else { return };
                let mut switcher = browser.switcher.borrow_mut();
                if switcher.preview_tasks.get(&id) != Some(&job) {
                    return;
                }
                switcher.preview_tasks.remove(&id);
                if let Some(pixels) = pixels
                    && browser.tab(&id).and_then(|tab| tab.address()).as_ref() == Some(&address)
                {
                    let texture = gtk::gdk::MemoryTexture::new(
                        pixels.width, pixels.height, gtk::gdk::MemoryFormat::R8g8b8a8,
                        &pixels.bytes, pixels.stride as usize,
                    );
                    switcher.cache_preview(&id, &address, texture.upcast());
                }
            });
        },
    );
}

pub(crate) fn scale_texture(
    t: &gtk::gdk::Texture,
    width: i32,
    height: i32,
) -> Option<gtk::gdk::Texture> {
    let small = PreviewPixels::download(t)?.scaled(width, height)?;
    #[allow(deprecated)]
    Some(gtk::gdk::Texture::for_pixbuf(&small))
}

struct PreviewPixels {
    bytes: gtk::glib::Bytes,
    width: i32,
    height: i32,
    stride: i32,
}

impl PreviewPixels {
    fn download(texture: &gtk::gdk::Texture) -> Option<Self> {
        use gtk::gdk::{MemoryFormat, TextureDownloader};

        let mut downloader = TextureDownloader::new(texture);
        downloader.set_format(MemoryFormat::R8g8b8a8);
        let (bytes, stride) = downloader.download_bytes();
        Some(Self {
            bytes,
            width: texture.width(),
            height: texture.height(),
            stride: i32::try_from(stride).ok()?,
        })
    }

    fn scaled(&self, width: i32, height: i32) -> Option<gtk::gdk_pixbuf::Pixbuf> {
        use gtk::gdk_pixbuf::{Colorspace, InterpType, Pixbuf};

        let pixbuf = Pixbuf::from_bytes(
            &self.bytes, Colorspace::Rgb, true, 8, self.width, self.height, self.stride,
        );
        pixbuf.scale_simple(width, height, InterpType::Bilinear)
    }
}
