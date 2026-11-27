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
pub fn helm(browser: &BrowserRef) -> gtk::Box {
    let row = gtk::Box::new(gtk::Orientation::Horizontal, 4);
    row.add_css_class("helm");
    row.set_margin_start(10);
    let (hb, hf, hr) = prefs::with(|p| (p.hides_back(), p.hides_forward(), p.hides_reload()));
    let back = door("go-previous-symbolic", "Back");
    back.set_action_name(Some("win.back"));
    let fwd = door("go-next-symbolic", "Forward");
    fwd.set_action_name(Some("win.forward"));
    let reload = door("view-refresh-symbolic", "Reload");
    reload.set_action_name(Some("win.reload"));
    back.set_visible(!hb);
    fwd.set_visible(!hf);
    reload.set_visible(!hr);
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
        let blank = gtk::Box::new(gtk::Orientation::Vertical, 0);
        blank.add_css_class("blank");
        pages.add_named(&blank, Some("blank"));
        card.append(&pages);
        root.set_child(Some(&card));

        let line = gtk::ProgressBar::new();
        line.add_css_class("loading-line");
        line.set_valign(gtk::Align::Start);
        line.set_visible(false);
        line.set_can_target(false);
        root.add_overlay(&line);

        let failure = gtk::Box::new(gtk::Orientation::Vertical, 8);
        failure.add_css_class("failure");
        failure.set_halign(gtk::Align::Center);
        failure.set_valign(gtk::Align::Center);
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
        failure.append(&head);
        failure.append(&failure_text);
        failure.append(&again);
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
        });
        stage.apply_layout();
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
                s.apply_layout();
            }
        });
        stage
    }

    /// With the tabs down the side the page is a card: 8 from the window's
    /// edges, its corners 10 round.
    fn apply_layout(&self) {
        let cards = prefs::with(|p| p.cards() && p.sidebar());
        let gap = if cards {
            crate::design::metrics::CARD_GAP as i32
        } else {
            0
        };
        self.card.set_margin_top(gap);
        self.card.set_margin_bottom(gap);
        self.card.set_margin_end(gap);
        self.card.set_margin_start(0);
        if cards {
            self.card.add_css_class("on");
        } else {
            self.card.remove_css_class("on");
        }
        self.line.set_margin_top(gap);
        self.line.set_margin_end(gap);
    }

    /// What Browser.announce last said, or nothing.
    fn announced(&self) {
        let said = self.browser.announcement.borrow().clone();
        match said {
            Some(text) => {
                self.said_text.set_text(&text);
                self.said_show
                    .set_visible(self.browser.announced_file.borrow().is_some());
                self.said.set_visible(true);
            }
            None => self.said.set_visible(false),
        }
    }

    fn show(&self) {
        let active = self.browser.active();
        // Pages no longer in this window leave the stack.
        let ids: Vec<String> = self
            .browser
            .tabs
            .borrow()
            .iter()
            .map(|t| t.id.clone())
            .collect();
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
                None => name != "blank" && !name.starts_with("split-") && !ids.contains(&name),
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
        if let Some(pair) = self.browser.active_split() {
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
                self.failure.set_visible(false);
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
                self.failure.set_visible(failed.is_some());
                if let Some(f) = failed {
                    self.failure_text.set_text(&f);
                }
            }
            _ => {
                self.pages.set_visible_child_name("blank");
                *self.shown.borrow_mut() = None;
                self.failure.set_visible(false);
            }
        }
        self.loading();
    }

    /// Every page in a split, each in its pane (an empty one shows blank).
    fn show_split(&self, pair: &crate::split::TabSplit) {
        // The same split already up, its pages built: only the outline moves.
        let key = format!(
            "{}|{}|{}",
            pair.tabs.join(","),
            pair.axis,
            pair.tabs
                .iter()
                .map(|t| self
                    .browser
                    .tab(t)
                    .is_some_and(|t| t.is_blank())
                    .to_string())
                .collect::<Vec<_>>()
                .join(",")
        );
        if let Some(name) = self.split_name.borrow().clone()
            && self.split_key.borrow().as_deref() == Some(key.as_str())
            && self.pages.child_by_name(&name).is_some()
        {
            self.outline(pair);
            self.pages.set_visible_child_name(&name);
            return;
        }
        *self.split_key.borrow_mut() = Some(key);
        self.unsplit();
        let horizontal = pair.axis != "vertical";
        let orient = if horizontal {
            gtk::Orientation::Horizontal
        } else {
            gtk::Orientation::Vertical
        };
        let mut panes: Vec<gtk::Widget> = vec![];
        for id in &pair.tabs {
            let Some(t) = self.browser.tab(id) else {
                continue;
            };
            let frame = gtk::Box::new(gtk::Orientation::Vertical, 0);
            frame.add_css_class("pane");
            frame.set_widget_name(id);
            let tid = id.clone();
            crate::tab_drag::shared().register_widget(
                &self.browser,
                crate::tab_drag::Kind::Stage,
                &frame,
                move || Some(tid.clone()),
            );
            if pair.focused.as_deref() == Some(id.as_str()) {
                frame.add_css_class("focused");
            }
            if t.is_blank() {
                let blank = gtk::Box::new(gtk::Orientation::Vertical, 0);
                blank.add_css_class("blank");
                blank.set_vexpand(true);
                frame.append(&blank);
            } else {
                let v = t.web();
                if let Some(p) = v.parent() {
                    if let Some(st) = p.downcast_ref::<gtk::Stack>() {
                        st.remove(&v);
                    } else if let Some(b) = p.downcast_ref::<gtk::Box>() {
                        b.remove(&v);
                    }
                }
                frame.append(&v);
            }
            let click = gtk::GestureClick::new();
            click.set_propagation_phase(gtk::PropagationPhase::Capture);
            let (b, tid) = (self.browser.clone(), id.clone());
            click.connect_pressed(move |_, _, _, _| {
                if b.active().map(|a| a.id.clone()) != Some(tid.clone()) {
                    b.select(&tid);
                }
            });
            frame.add_controller(click);
            panes.push(frame.upcast());
        }
        // Panes nest right to left, each pair a Paned, at their shares.
        let mut tail: Option<gtk::Widget> = None;
        for (i, w) in panes
            .into_iter()
            .enumerate()
            .collect::<Vec<_>>()
            .into_iter()
            .rev()
        {
            tail = Some(match tail {
                None => w,
                Some(rest) => {
                    let p = gtk::Paned::new(orient);
                    p.add_css_class("split-paned");
                    p.set_start_child(Some(&w));
                    p.set_end_child(Some(&rest));
                    p.set_wide_handle(true);
                    let share = pair.sizes.get(i).copied().unwrap_or(0.5)
                        / pair.sizes[i..].iter().sum::<f64>().max(0.01);
                    p.set_resize_start_child(true);
                    p.set_resize_end_child(true);
                    p.set_shrink_start_child(false);
                    p.set_shrink_end_child(false);
                    let placed = std::cell::Cell::new(false);
                    p.connect_max_position_notify(move |p| {
                        if !placed.get() && p.max_position() > 0 {
                            placed.set(true);
                            p.set_position((p.max_position() as f64 * share) as i32);
                        }
                    });
                    p.upcast()
                }
            });
        }
        if let Some(root) = tail {
            let name = format!("split-{}", crate::ids::uuid());
            self.pages.add_named(&root, Some(&name));
            self.pages.set_visible_child_name(&name);
            *self.split_name.borrow_mut() = Some(name);
        }
        self.failure.set_visible(false);
        if let Some(f) = pair
            .focused
            .as_ref()
            .and_then(|f| self.browser.tab(f))
            .and_then(|t| t.built())
            && !self.browser.editing.get()
        {
            f.grab_focus();
        }
    }

    fn outline(&self, pair: &crate::split::TabSplit) {
        fn panes(w: &gtk::Widget, out: &mut Vec<gtk::Widget>) {
            if w.has_css_class("pane") {
                out.push(w.clone());
                return;
            }
            let mut c = w.first_child();
            while let Some(x) = c {
                panes(&x, out);
                c = x.next_sibling();
            }
        }
        let Some(split) = self
            .split_name
            .borrow()
            .clone()
            .and_then(|n| self.pages.child_by_name(&n))
        else {
            return;
        };
        let mut found = vec![];
        panes(&split, &mut found);
        for (w, id) in found.iter().zip(&pair.tabs) {
            if pair.focused.as_deref() == Some(id.as_str()) {
                w.add_css_class("focused");
            } else {
                w.remove_css_class("focused");
            }
        }
    }

    /// The split's pages back on the stack, one at a time.
    fn unsplit(&self) {
        *self.split_key.borrow_mut() = None;
        *self.split_name.borrow_mut() = None;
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
        self.failure.set_visible(failed.is_some());
        if let Some(f) = failed {
            self.failure_text.set_text(&f);
        }
    }

    pub fn web(&self) -> Option<webkit6::WebView> {
        self.browser.active().and_then(|t| t.built())
    }
}
