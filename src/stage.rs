//! Port of Stage.swift: where the page in front is shown — a card inset
//! from the window's edges with the tabs down the side (Design's CardEdge),
//! the loading line along its top, and what a failed load says.

use crate::browser::{BrowserRef, Event};
use crate::prefs;
use crate::tab::Change;
use gtk::prelude::*;
use std::cell::RefCell;
use std::rc::Rc;
use webkit6::prelude::*;

/// A door: one of the small square buttons Search draws (26 points).
pub fn door(icon: &str, tip: &str) -> gtk::Button {
    let b = gtk::Button::from_icon_name(icon);
    b.add_css_class("door");
    b.set_size_request(26, 26);
    b.set_valign(gtk::Align::Center);
    b.set_tooltip_text(Some(tip));
    b
}

/// Back, forward and reload — the doors Settings leaves shown.
// Settings.swift:670–676. Keep the neighbouring buttons moving as one
// leaves. Only the door itself fades, and a second click reverses the fade.
pub fn door_visibility(button: &impl IsA<gtk::Widget>, key: &'static str) {
    let button = button.as_ref();
    let shown = move || !prefs::with(|p| p.bool_by_key(key).unwrap_or(false));
    button.set_visible(shown());
    let weak = button.downgrade();
    prefs::watch(move |k| {
        if k != key {
            return;
        }
        let Some(b) = weak.upgrade() else { return };
        let Some(parent) = b.parent().filter(|p| p.is_mapped()) else {
            b.set_visible(shown());
            b.set_opacity(1.0);
            return;
        };
        let mut rows = Vec::new();
        let mut at = parent.first_child();
        while let Some(w) = at {
            at = w.next_sibling();
            if w != b {
                rows.push((rows.len().to_string(), w));
            }
        }
        let start = crate::motion_run::RowPositions::capture(&parent, &rows);
        let curve = crate::design::motion::glide_curve();
        if shown() {
            crate::motion_run::fade_visible(&b, true, curve);
            start.glide(&parent, &rows);
        } else {
            let parent = parent.downgrade();
            let start = std::cell::RefCell::new(Some(start));
            crate::motion_run::run(&b, "opacity", curve, b.opacity(), 0.0, move |w, opacity| {
                w.set_opacity(opacity.clamp(0.0, 1.0));
                if opacity == 0.0 {
                    w.set_visible(false);
                    if let Some(parent) = parent.upgrade()
                        && let Some(start) = start.take()
                    {
                        start.glide(&parent, &rows);
                    }
                }
            });
        }
    });
}

pub fn helm(browser: &BrowserRef) -> gtk::Box {
    let row = gtk::Box::new(gtk::Orientation::Horizontal, 4);
    row.add_css_class("helm");
    row.set_margin_start(10);

    let back = door("go-previous-symbolic", "Back");
    back.set_action_name(Some("win.back"));
    let fwd = door("go-next-symbolic", "Forward");
    fwd.set_action_name(Some("win.forward"));
    let reload = door("view-refresh-symbolic", "Reload");
    reload.set_action_name(Some("win.reload"));
    door_visibility(&back, "helm.back.hidden");
    door_visibility(&fwd, "helm.forward.hidden");
    door_visibility(&reload, "helm.reload.hidden");
    row.append(&back);
    row.append(&fwd);
    row.append(&reload);
    let _ = browser;
    row
}

pub struct Stage {
    pub root: gtk::Overlay,
    card: gtk::Box,
    pages: gtk::Stack,
    line: gtk::ProgressBar,
    failure: gtk::Box,
    failure_text: gtk::Label,
    /// The line that rises from the bottom (ContentView.announcement).
    said: gtk::Box,
    said_text: gtk::Label,
    said_show: gtk::Label,
    browser: BrowserRef,
    shown: RefCell<Option<String>>,
    split_key: RefCell<Option<String>>,
    split_name: RefCell<Option<String>>,
    /// Split View's stage, made once and never rebuilt (PaneStage.swift).
    panes: RefCell<Option<Rc<crate::pane_stage::PaneStage>>>,
    /// Whether the last show was of a page ahead (Browser.page_ahead).
    ahead_was: std::cell::Cell<bool>,
}

/// The line that says one thing, coming up from the foot of the page and
/// going back down (App.swift: move(edge: .bottom) with opacity, on
/// Motion.settle).
fn rise(line: &gtk::Box, shown: bool) {
    crate::motion_run::show_moved(
        line,
        shown,
        crate::motion_run::Edge::Bottom,
        crate::design::motion::settle_curve(),
    );
}

/// The card's gap from the window's edges: only as a card.
pub fn card_gap(cards: bool) -> f64 {
    if cards {
        crate::design::metrics::CARD_GAP
    } else {
        0.0
    }
}

/// The card's top, bottom and trailing margins with its top at `top` on the
/// way to `to`, the top and bottom together `sum` meanwhile: the page keeps
/// one height while its top glides (WebKitGTK draws nothing new mid-resize;
/// see page_hold.rs), and has its own once the top lands. Its trailing edge
/// is out past the held page's clip, so it takes its place at once.
pub fn gap_margins(top: f64, sum: f64, to: f64) -> (i32, i32, i32) {
    let r = |v: f64| v.round().max(0.0) as i32;
    if (top - to).abs() < 0.5 {
        return (r(to), r(to), r(to));
    }
    (r(top), r(sum - top), r(to))
}

impl Stage {
    pub fn new(browser: &BrowserRef) -> Rc<Stage> {
        let root = gtk::Overlay::new();
        root.add_css_class("stage");
        root.set_hexpand(true);
        root.set_vexpand(true);

        let card = gtk::Box::new(gtk::Orientation::Vertical, 0);
        card.add_css_class("card");
        card.set_overflow(gtk::Overflow::Hidden);
        let pages = gtk::Stack::new();
        pages.set_hexpand(true);
        pages.set_vexpand(true);
        pages.set_transition_type(gtk::StackTransitionType::None);
        // The painted background behind the blank tab (HomeTheme.swift),
        // with the page's own widgets over it.
        let blank_holder = gtk::Overlay::new();
        blank_holder.set_child(Some(&crate::home_theme::background()));
        let blank = gtk::Box::new(gtk::Orientation::Vertical, 0);
        blank.add_css_class("blank");
        // The Home folder's sites, under where the field stands
        // (HomeGrid.swift).
        let grid = crate::home_grid::grid(browser);
        grid.set_valign(gtk::Align::Start);
        // The page's own height decides where it hangs, so it follows the
        // window (GTK has no GeometryReader).
        let g = grid.clone();
        blank.add_tick_callback(move |b, _| {
            let want = crate::home_grid::below_the_field(b.height());
            if g.margin_top() != want {
                g.set_margin_top(want);
            }
            gtk::glib::ControlFlow::Continue
        });
        blank.append(&grid);
        blank_holder.add_overlay(&blank);
        pages.add_named(&blank_holder, Some("blank"));
        card.append(&pages);
        root.set_child(Some(&card));

        let line = gtk::ProgressBar::new();
        line.add_css_class("loading-line");
        line.set_valign(gtk::Align::Start);
        line.set_visible(false);
        line.set_can_target(false);
        root.add_overlay(&line);

        // The failure covers the page in the ground's colour: WebKit's own
        // failed page under it is white, in the dark look too.
        let failure = gtk::Box::new(gtk::Orientation::Vertical, 0);
        failure.add_css_class("failure-ground");
        let words = gtk::Box::new(gtk::Orientation::Vertical, 8);
        words.add_css_class("failure");
        words.set_halign(gtk::Align::Center);
        words.set_valign(gtk::Align::Center);
        words.set_vexpand(true);
        failure.append(&words);
        let head = gtk::Label::new(Some("This page didn't open"));
        head.add_css_class("failure-head");
        let failure_text = gtk::Label::new(None);
        failure_text.add_css_class("failure-text");
        failure_text.set_wrap(true);
        failure_text.set_max_width_chars(60);
        let again = gtk::Button::with_label("Try Again");
        again.add_css_class("plain-button");
        again.set_action_name(Some("win.reload"));
        again.set_halign(gtk::Align::Start);
        words.append(&head);
        words.append(&failure_text);
        words.append(&again);
        failure.set_visible(false);
        root.add_overlay(&failure);

        // A line that rises from the bottom, says one thing, and leaves.
        let said = gtk::Box::new(gtk::Orientation::Horizontal, 8);
        said.add_css_class("toast");
        said.set_halign(gtk::Align::Center);
        said.set_valign(gtk::Align::End);
        said.set_visible(false);
        let said_text = gtk::Label::new(None);
        let said_show = gtk::Label::new(Some("Show in Files"));
        said_show.add_css_class("muted");
        said_show.set_visible(false);
        said.append(&said_text);
        said.append(&said_show);
        let press = gtk::GestureClick::new();
        root.add_overlay(&said);

        let stage = Rc::new(Stage {
            root,
            card,
            pages,
            line,
            failure,
            failure_text,
            said,
            said_text,
            said_show,
            browser: browser.clone(),
            shown: RefCell::new(None),
            split_key: RefCell::new(None),
            split_name: RefCell::new(None),
            panes: RefCell::new(None),
            ahead_was: std::cell::Cell::new(false),
        });
        stage.apply_layout(false);
        stage.carried();
        // A file just saved: the line shows it in the file manager.
        let weak = Rc::downgrade(&stage);
        press.connect_released(move |_, _, _, _| {
            if let Some(s) = weak.upgrade()
                && let Some(file) = s.browser.announced_file.borrow().clone()
            {
                crate::platform::show_in_files(&file);
            }
        });
        stage.said.add_controller(press);
        stage.announced();
        let weak = Rc::downgrade(&stage);
        browser.watch(move |b, e| {
            let Some(s) = weak.upgrade() else { return };
            match e {
                Event::Active | Event::Tabs => s.show(),
                Event::Announcement => s.announced(),
                Event::PaneQuestions => {
                    if let Some(p) = s.panes.borrow().clone() {
                        p.questions();
                    }
                }
                Event::Typed | Event::Field => {
                    if let Some(p) = s.panes.borrow().clone() {
                        p.typed();
                    }
                }
                Event::Tab(id, c) if b.active().is_some_and(|a| &a.id == id) => match c {
                    Change::Loading => s.loading(),
                    Change::Built | Change::Address => s.show(),
                    _ => {}
                },
                _ => {}
            }
        });
        let weak = Rc::downgrade(&stage);
        prefs::watch(move |k| {
            if let Some(s) = weak.upgrade()
                && matches!(k, "layout.cards" | "sidebar")
            {
                s.apply_layout(true);
            }
        });
        stage
    }

    /// With the tabs down the side the page is a card: 8 from the window's
    /// edges, its corners 10 round. `glide`: the layout is changing, and the
    /// gap goes on Motion.glide with the rest of the window (App.swift's
    /// `.animation(Motion.glide, value: prefs.sidebar)` takes the card's
    /// padding along); set at once, the page jumped 8 the wrong way on the
    /// first frame of a switch and then glided back.
    fn apply_layout(&self, glide: bool) {
        let cards = prefs::with(|p| p.cards() && p.sidebar());
        let gap = card_gap(cards);
        if cards {
            self.card.add_css_class("on");
        } else {
            self.card.remove_css_class("on");
        }
        let line = self.line.clone();
        // Taller of before and after, so no margin goes under nothing.
        let sum = f64::from(self.card.margin_top() + self.card.margin_bottom()).max(gap);
        let set = move |card: &gtk::Box, top: f64| {
            let (t, b, e) = gap_margins(top, sum, gap);
            card.set_margin_top(t);
            card.set_margin_bottom(b);
            card.set_margin_end(e);
            card.set_margin_start(0);
            line.set_margin_top(t);
            line.set_margin_end(e);
        };
        let curve = if glide {
            crate::design::motion::glide_curve()
        } else {
            None
        };
        let from = f64::from(self.card.margin_top());
        if curve.is_none() || from == gap {
            crate::motion_run::cancel(&self.card, "card-gap");
            set(&self.card, gap);
            return;
        }
        crate::motion_run::run(&self.card, "card-gap", curve, from, gap, set);
    }

    /// What Browser.announce last said, or nothing.
    fn announced(&self) {
        let said = self.browser.announcement.borrow().clone();
        match said {
            Some(text) => {
                self.said_text.set_text(&text);
                self.said_show
                    .set_visible(self.browser.announced_file.borrow().is_some());
                rise(&self.said, true);
            }
            None => rise(&self.said, false),
        }
    }

    fn show(&self) {
        let before = self.shown.borrow().clone();
        self.show_now();
        // A page put in front for a space on its way in, or back to this
        // space's own on a swipe brought back short, fades in
        // (PaneStage.show(now:, fading: true)).
        let ahead = self.browser.page_ahead.borrow().is_some();
        let after = self.shown.borrow().clone();
        if after != before && (ahead || self.ahead_was.replace(ahead)) {
            self.pages.set_opacity(0.0);
            crate::motion_run::quick_opacity(&self.pages, 1.0);
        }
        self.ahead_was.set(ahead);
    }

    fn show_now(&self) {
        // The page of a space on its way in, already (SplitView's
        // `browser.pageAhead`): in front of this space's, never a pair.
        let ahead = self.browser.page_ahead.borrow().clone();
        let active = ahead.clone().or_else(|| self.browser.active());
        // Pages no longer in this window leave the stack.
        let mut ids: Vec<String> = self
            .browser
            .tabs
            .borrow()
            .iter()
            .map(|t| t.id.clone())
            .collect();
        ids.extend(ahead.as_ref().map(|t| t.id.clone()));
        let mut child = self.pages.first_child();
        while let Some(c) = child {
            child = c.next_sibling();
            let name = self
                .pages
                .page(&c)
                .name()
                .map(|n| n.to_string())
                .unwrap_or_default();
            let native = name.strip_prefix("native-");
            let gone = match native {
                Some(id) => self.browser.tab(id).is_none_or(|t| t.page().is_none()),
                // "panes" is Split View's stage: made once, never thrown
                // away (PaneStage.swift).
                None => {
                    name != "blank"
                        && name != "panes"
                        && !name.starts_with("split-")
                        && !ids.contains(&name)
                }
            };
            let slept = self
                .browser
                .tab(&name)
                .is_some_and(|t| t.built().is_none() || t.floating.get());
            if gone || slept {
                self.pages.remove(&c);
            }
        }
        // A split on screen: its pages side by side, the one with the keys outlined.
        if ahead.is_none()
            && let Some(pair) = self.browser.active_split()
        {
            self.show_split(&pair);
            self.loading();
            return;
        }
        self.unsplit();
        match active {
            // One of Search's own pages drawn natively: its panel, no web view.
            Some(t) if t.page().is_some() => {
                let page = t.page().unwrap_or_else(|| unreachable!());
                let name = format!("native-{}", t.id);
                let stale = self
                    .pages
                    .child_by_name(&name)
                    .is_some_and(|c| c.widget_name() != page.url());
                if stale && let Some(old) = self.pages.child_by_name(&name) {
                    self.pages.remove(&old);
                }
                if self.pages.child_by_name(&name).is_none() {
                    let panel = crate::internal_pages::panel(&page, &self.browser);
                    panel.set_widget_name(&page.url());
                    let scroll = gtk::ScrolledWindow::new();
                    scroll.set_hscrollbar_policy(gtk::PolicyType::Never);
                    scroll.set_child(Some(&panel));
                    scroll.set_widget_name(&page.url());
                    self.pages.add_named(&scroll, Some(&name));
                }
                self.pages.set_visible_child_name(&name);
                *self.shown.borrow_mut() = Some(t.id.clone());
                crate::motion_run::fade_visible(
                    &self.failure,
                    false,
                    crate::design::motion::quick_curve(),
                );
            }
            Some(t) if !t.is_blank() && !t.floating.get() => {
                let view = t.web();
                if view.parent().is_none()
                    && self.pages.child_by_name(&t.id).is_some()
                    && let Some(old) = self.pages.child_by_name(&t.id)
                {
                    self.pages.remove(&old);
                }
                if view.parent().is_none() {
                    self.pages.add_named(&view, Some(&t.id));
                }
                self.pages.set_visible_child_name(&t.id);
                *self.shown.borrow_mut() = Some(t.id.clone());
                if !self.browser.editing.get() {
                    view.grab_focus();
                }
                let failed = t.failure.borrow().clone();
                crate::motion_run::fade_visible(
                    &self.failure,
                    failed.is_some(),
                    crate::design::motion::quick_curve(),
                );
                if let Some(f) = failed {
                    self.failure_text.set_text(&f);
                }
            }
            _ => {
                self.pages.set_visible_child_name("blank");
                *self.shown.borrow_mut() = None;
                crate::motion_run::fade_visible(
                    &self.failure,
                    false,
                    crate::design::motion::quick_curve(),
                );
            }
        }
        self.loading();
    }

    /// Where the field stands over a split: the focused pane, in the
    /// stage's own coordinates. None off a split, or with Settings' field
    /// in the middle of the window (Browser.fieldOnWindow).
    pub fn field_pane(&self) -> Option<gtk::graphene::Rect> {
        if crate::prefs::with(|p| p.field_on_window()) {
            return None;
        }
        if self.pages.visible_child_name().as_deref() != Some("panes") {
            return None;
        }
        let panes = self.panes.borrow().clone()?;
        panes.focused_slot()?.compute_bounds(&self.root)
    }

    /// Every page in a split, each in its pane of the one stage
    /// (PaneStage.swift): the stage is made once and never rebuilt, from
    /// one tab to the next or from one page to four.
    fn show_split(&self, pair: &crate::split::TabSplit) {
        let stage = self.panes.borrow().clone();
        let stage = match stage {
            Some(s) => s,
            None => {
                let s = crate::pane_stage::PaneStage::new(&self.browser);
                self.pages.add_named(&s.root, Some("panes"));
                *self.panes.borrow_mut() = Some(s.clone());
                s
            }
        };
        let tabs: Vec<crate::tab::TabRef> = pair
            .tabs
            .iter()
            .filter_map(|id| self.browser.tab(id))
            .collect();
        let focused = pair
            .focused
            .clone()
            .or_else(|| self.browser.active().map(|t| t.id.clone()));
        stage.show(&tabs, Some(pair.clone()), focused.as_deref());
        self.pages.set_visible_child_name("panes");
        *self.split_name.borrow_mut() = Some("panes".into());
        crate::motion_run::fade_visible(&self.failure, false, crate::design::motion::quick_curve());
        if let Some(f) = focused
            .as_ref()
            .and_then(|f| self.browser.tab(f))
            .and_then(|t| t.built())
            && !self.browser.editing.get()
        {
            f.grab_focus();
        }
    }

    /// The split's pages back on the stack, one at a time.
    fn unsplit(&self) {
        *self.split_key.borrow_mut() = None;
        *self.split_name.borrow_mut() = None;
        if let Some(stage) = self.panes.borrow().clone() {
            stage.empty();
        }
        let mut olds = vec![];
        let mut c = self.pages.first_child();
        while let Some(x) = c {
            c = x.next_sibling();
            if self
                .pages
                .page(&x)
                .name()
                .is_some_and(|n| n.starts_with("split-"))
            {
                olds.push(x);
            }
        }
        for split in olds {
            self.take_apart(&split);
        }
    }

    fn take_apart(&self, split: &gtk::Widget) {
        fn views(w: &gtk::Widget, out: &mut Vec<webkit6::WebView>) {
            if let Ok(v) = w.clone().downcast::<webkit6::WebView>() {
                out.push(v);
                return;
            }
            let mut c = w.first_child();
            while let Some(x) = c {
                views(&x, out);
                c = x.next_sibling();
            }
        }
        let mut found = vec![];
        views(split, &mut found);
        self.pages.remove(split);
        for v in found {
            if let Some(b) = v.parent().and_then(|p| p.downcast::<gtk::Box>().ok()) {
                b.remove(&v);
            }
        }
    }

    /// A tab carried over the page (TabDrag): the page as a SplitDropZone
    /// (each pane of a split is one of its own, see show_split), a drop on
    /// it taken before the page's own, and what letting go would do drawn
    /// over it (split::drop_layer).
    fn carried(self: &Rc<Self>) {
        let b = Rc::downgrade(&self.browser);
        crate::tab_drag::shared().register_widget(
            &self.browser,
            crate::tab_drag::Kind::Stage,
            &self.card,
            move || {
                let b = b.upgrade()?;
                if b.active_split().is_some() {
                    return None;
                }
                b.active().map(|t| t.id.clone())
            },
        );
        let target = gtk::DropTarget::new(gtk::glib::Type::STRING, gtk::gdk::DragAction::MOVE);
        target.set_propagation_phase(gtk::PropagationPhase::Capture);
        let b = self.browser.clone();
        target.connect_drop(move |_, v, _, _| {
            let Ok(moved) = v.get::<String>() else {
                return false;
            };
            let (source, d, _) = crate::tab_drag::shared().finish(&b, &moved);
            match d {
                crate::tab_drag::Drop::Stage(page, on_left) => {
                    b.pair(&source, &page, on_left);
                    true
                }
                _ => false,
            }
        });
        self.root.add_controller(target);
        let weak = Rc::downgrade(self);
        let layer = crate::split::drop_layer(&self.browser, move |id| weak.upgrade()?.frame_of(id));
        self.root.add_overlay(&layer);
    }

    /// Where the page of `id` is on the stage, while it is shown.
    fn frame_of(&self, id: &str) -> Option<crate::tab_drag::Rect> {
        fn pane(w: &gtk::Widget, id: &str) -> Option<gtk::Widget> {
            if w.has_css_class("pane") && w.widget_name() == id {
                return Some(w.clone());
            }
            let mut c = w.first_child();
            while let Some(x) = c {
                if let Some(found) = pane(&x, id) {
                    return Some(found);
                }
                c = x.next_sibling();
            }
            None
        }
        let shown = match self.browser.active_split() {
            Some(_) => pane(self.pages.visible_child()?.upcast_ref(), id)?,
            None if self.browser.active().is_some_and(|t| t.id == id) => self.card.clone().upcast(),
            None => return None,
        };
        let r = shown.compute_bounds(&self.root)?;
        Some(crate::tab_drag::Rect {
            x: r.x() as f64,
            y: r.y() as f64,
            w: r.width() as f64,
            h: r.height() as f64,
        })
    }

    fn loading(&self) {
        let Some(t) = self.browser.active() else {
            self.line.set_visible(false);
            return;
        };
        let on = prefs::with(|p| p.shows_loading_line()) && t.loading.get();
        self.line.set_visible(on);
        self.line.set_fraction(t.progress.get());
        let failed = t.failure.borrow().clone();
        crate::motion_run::fade_visible(
            &self.failure,
            failed.is_some(),
            crate::design::motion::quick_curve(),
        );
        if let Some(f) = failed {
            self.failure_text.set_text(&f);
        }
    }

    pub fn web(&self) -> Option<webkit6::WebView> {
        self.browser.active().and_then(|t| t.built())
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn the_card_stands_off_the_edges_only_as_a_card() {
        assert_eq!(super::card_gap(true), crate::design::metrics::CARD_GAP);
        assert_eq!(super::card_gap(false), 0.0);
    }

    #[test]
    fn mid_glide_the_page_keeps_its_height_and_only_its_top_moves() {
        use super::gap_margins;
        // side to top: 8 all round to none
        let s = 16.0;
        assert_eq!(gap_margins(8.0, s, 0.0), (8, 8, 0));
        assert_eq!(gap_margins(4.0, s, 0.0), (4, 12, 0));
        assert_eq!(gap_margins(0.0, s, 0.0), (0, 0, 0));
        // top to side: the page is 8 shorter from the start, and stays so
        let s = 8.0;
        assert_eq!(gap_margins(0.0, s, 8.0), (0, 8, 8));
        assert_eq!(gap_margins(5.0, s, 8.0), (5, 3, 8));
        assert_eq!(gap_margins(8.0, s, 8.0), (8, 8, 8));
    }
}
