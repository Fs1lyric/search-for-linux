//! Port of Find.swift (FindState, FindBar) and the find half of Browser.swift
//! it reads (needle, matchCase, wholeWords, findStatus, openFind, closeFind,
//! look, askFind, forgetFind, resetFindState, invalidateFindPage): looking for
//! a word on the page. A pill in the top corner, the same white and hairline
//! as everything else that floats, and gone the moment it isn't wanted.

use crate::browser::{BrowserRef, Event};
use crate::page_find::{FindResult, PageFind};
use gtk::prelude::*;
use gtk::{gdk, gio, glib};
use std::cell::{Cell, RefCell};
use std::rc::{Rc, Weak};

/// Find on Page's words, its two switches and what the page last answered.
#[derive(Default)]
pub struct FindState {
    pub needle: RefCell<String>,
    pub match_case: Cell<bool>,
    pub whole_words: Cell<bool>,
    pub missed: Cell<bool>,
    pub focus: Cell<u32>,
    pub result: Cell<Option<FindResult>>,
}

#[derive(Clone, PartialEq, Eq)]
struct FindSpec {
    tab: String,
    query: String,
    match_case: bool,
    whole_words: bool,
}

/// "3 of 17", as the page counted it (Browser.findStatus).
pub fn status(needle: &str, whole_words: bool, result: Option<FindResult>) -> Option<String> {
    if needle.trim().is_empty() {
        return None;
    }
    let result = result?;
    if !result.available {
        return Some("Search unavailable".into());
    }
    if result.native_fallback {
        if whole_words && !result.whole_words_available {
            return Some("Whole words unavailable".into());
        }
        return Some(
            if result.found {
                "Match found"
            } else {
                "No matches"
            }
            .into(),
        );
    }
    match (result.index, result.count) {
        (Some(index), Some(count)) if count > 0 => Some(format!(
            "{index} of {count}{}",
            if result.more { "+" } else { "" }
        )),
        _ => Some("No matches".into()),
    }
}

/// The bar and the window's side of it.
pub struct Find {
    pub root: gtk::Box,
    field: gtk::Entry,
    status_label: gtk::Label,
    up: gtk::Button,
    down: gtk::Button,
    options: gtk::MenuButton,
    actions: gio::SimpleActionGroup,
    browser: BrowserRef,
    pub seeking: FindState,
    pub finding: Cell<bool>,
    page_find: PageFind,
    spec: RefCell<Option<FindSpec>>,
    generation: Cell<u64>,
    asking: Cell<Option<u64>>,
    asked: Cell<u64>,
    fresh: Cell<bool>,
    steps: Cell<i64>,
    resetting: Cell<bool>,
    web: RefCell<Option<glib::WeakRef<webkit6::WebView>>>,
    me: RefCell<Weak<Find>>,
}

pub type FindRef = Rc<Find>;

impl Find {
    pub fn new(browser: &BrowserRef) -> FindRef {
        let root = gtk::Box::new(gtk::Orientation::Horizontal, 6);
        root.add_css_class("findbar");
        root.set_halign(gtk::Align::End);
        root.set_valign(gtk::Align::Start);
        let field = gtk::Entry::new();
        field.set_placeholder_text(Some("Find on page"));
        field.set_tooltip_text(Some(
            "Type text to search this page. Press Return to find the next match.",
        ));
        field.set_width_chars(1);
        field.set_size_request(150, -1);
        let status_label = gtk::Label::new(None);
        status_label.add_css_class("find-status");
        status_label.set_visible(false);
        let step = |icon: &str, help: &str| {
            let b = gtk::Button::from_icon_name(icon);
            b.add_css_class("find-step");
            b.set_tooltip_text(Some(help));
            b.set_focus_on_click(false);
            b
        };
        let up = step("go-up-symbolic", "Previous Match");
        let down = step("go-down-symbolic", "Next Match");
        let options = gtk::MenuButton::new();
        options.set_icon_name("view-more-symbolic");
        options.add_css_class("find-step");
        options.set_tooltip_text(Some("Search options"));
        options.set_always_show_arrow(false);
        let close = step(
            "window-close-symbolic",
            "Close the find field and clear its selection.",
        );
        root.append(&field);
        root.append(&status_label);
        root.append(&up);
        root.append(&down);
        root.append(&options);
        root.append(&close);
        root.set_visible(false);
        let f = Rc::new(Find {
            root,
            field,
            status_label,
            up,
            down,
            options,
            actions: gio::SimpleActionGroup::new(),
            browser: browser.clone(),
            seeking: FindState::default(),
            finding: Cell::new(false),
            page_find: PageFind::default(),
            spec: RefCell::new(None),
            generation: Cell::new(0),
            asking: Cell::new(None),
            asked: Cell::new(0),
            fresh: Cell::new(false),
            steps: Cell::new(0),
            resetting: Cell::new(false),
            web: RefCell::new(None),
            me: RefCell::new(Weak::new()),
        });
        *f.me.borrow_mut() = Rc::downgrade(&f);
        f.wire(close);
        f
    }

    fn weak(&self) -> Weak<Find> {
        self.me.borrow().clone()
    }

    fn wire(&self, close: gtk::Button) {
        let me = self.weak();
        self.field.connect_changed(move |e| {
            if let Some(f) = me.upgrade() {
                f.set_needle(&e.text());
            }
        });
        let me = self.weak();
        self.field.connect_activate(move |_| {
            if let Some(f) = me.upgrade() {
                f.look(true);
            }
        });
        let keys = gtk::EventControllerKey::new();
        let me = self.weak();
        keys.connect_key_pressed(move |_, k, _, m| {
            let Some(f) = me.upgrade() else {
                return glib::Propagation::Proceed;
            };
            match k {
                gdk::Key::Escape => {
                    f.close_find();
                    glib::Propagation::Stop
                }
                gdk::Key::Return | gdk::Key::KP_Enter
                    if m.contains(gdk::ModifierType::SHIFT_MASK) =>
                {
                    f.look(false);
                    glib::Propagation::Stop
                }
                _ => glib::Propagation::Proceed,
            }
        });
        self.field.add_controller(keys);
        let me = self.weak();
        self.up.connect_clicked(move |_| {
            if let Some(f) = me.upgrade() {
                f.look(false);
            }
        });
        let me = self.weak();
        self.down.connect_clicked(move |_| {
            if let Some(f) = me.upgrade() {
                f.look(true);
            }
        });
        let me = self.weak();
        close.connect_clicked(move |_| {
            if let Some(f) = me.upgrade() {
                f.close_find();
            }
        });
        // Match case, Whole words.
        let group = &self.actions;
        for (name, which) in [("match-case", 0), ("whole-words", 1)] {
            let a = gio::SimpleAction::new_stateful(name, None, &false.to_variant());
            let me = self.weak();
            a.connect_change_state(move |a, v| {
                let Some(f) = me.upgrade() else { return };
                let on = v.and_then(|v| v.get::<bool>()).unwrap_or(false);
                a.set_state(&on.to_variant());
                if which == 0 {
                    f.set_match_case(on);
                } else {
                    f.set_whole_words(on);
                }
            });
            group.add_action(&a);
        }
        self.root.insert_action_group("find", Some(group));
        let menu = gio::Menu::new();
        menu.append(Some("Match case"), Some("find.match-case"));
        menu.append(Some("Whole words"), Some("find.whole-words"));
        self.options.set_menu_model(Some(&menu));
        // A tab or document changed under an open find bar.
        let me = self.weak();
        self.browser.watch(move |b, e| {
            let Some(f) = me.upgrade() else { return };
            match e {
                // What was found belongs to the page just left; the words
                // typed go on to be looked for on this one.
                Event::Active => f.invalidate_find_page(true),
                Event::Tab(id, crate::tab::Change::Address)
                    if b.active().is_some_and(|a| &a.id == id) =>
                {
                    f.invalidate_find_page(false)
                }
                _ => {}
            }
        });
    }

    fn action_state(&self, name: &str, on: bool) {
        if let Some(a) = self
            .actions
            .lookup_action(name)
            .and_then(|a| a.downcast::<gio::SimpleAction>().ok())
        {
            a.set_state(&on.to_variant());
        }
    }

    // The same words written back (the field does, as it appears) aren't a
    // Next: Return and the buttons ask for that themselves.
    pub fn set_needle(&self, v: &str) {
        let old = self.seeking.needle.replace(v.to_string());
        if !self.resetting.get() && old != v {
            self.look(true);
        }
        self.draw();
    }

    pub fn set_match_case(&self, v: bool) {
        let old = self.seeking.match_case.replace(v);
        if !self.resetting.get() && old != v {
            self.look(true);
        }
        self.draw();
    }

    pub fn set_whole_words(&self, v: bool) {
        let old = self.seeking.whole_words.replace(v);
        if !self.resetting.get() && old != v {
            self.look(true);
        }
        self.draw();
    }

    pub fn find_status(&self) -> Option<String> {
        status(
            &self.seeking.needle.borrow(),
            self.seeking.whole_words.get(),
            self.seeking.result.get(),
        )
    }

    /// A question to the page not answered yet, or one waiting to be asked.
    pub fn busy(&self) -> bool {
        self.asking.get().is_some() || self.fresh.get() || self.steps.get() != 0
    }

    /// ⌘F.
    pub fn open_find(&self) {
        if !self.browser.active().is_some_and(|t| t.is_web()) {
            return;
        }
        self.finding.set(true);
        self.seeking.focus.set(self.seeking.focus.get() + 1);
        self.root.set_visible(true);
        self.focus();
    }

    /// Into the field, and once more a moment later if it didn't take.
    fn focus(&self) {
        self.field.grab_focus();
        let field = self.field.clone();
        glib::idle_add_local_once(move || {
            if !field.has_focus() {
                field.grab_focus();
            }
        });
    }

    pub fn close_find(&self) {
        if !self.finding.get()
            && self.seeking.needle.borrow().is_empty()
            && self.seeking.result.get().is_none()
        {
            return;
        }
        // The page's own selection back, and the match's highlight gone.
        self.reset_find_state();
        // The keyboard back to the page, as in Safari.
        if let Some(v) = self.browser.active().and_then(|t| t.built()) {
            v.grab_focus();
        }
    }

    pub fn look(&self, forward: bool) {
        let Some(tab) = self.browser.active() else {
            self.seeking.missed.set(false);
            self.seeking.result.set(None);
            self.draw();
            return;
        };
        let needle = self.seeking.needle.borrow().clone();
        if needle.trim().is_empty() {
            self.seeking.missed.set(false);
            self.seeking.result.set(None);
            self.draw();
            if self.spec.borrow().is_none() && self.find_web().is_none() {
                return;
            }
            let web = self.find_web().or_else(|| tab.built());
            self.forget_find();
            if let Some(web) = web {
                self.clear_find(&web);
            }
            return;
        }
        let Some(web) = tab.built() else { return };
        let spec = FindSpec {
            tab: tab.id.clone(),
            query: needle,
            match_case: self.seeking.match_case.get(),
            whole_words: self.seeking.whole_words.get(),
        };
        if self.spec.borrow().as_ref() != Some(&spec) || self.find_web().as_ref() != Some(&web) {
            self.generation.set(self.generation.get().wrapping_add(1));
            *self.spec.borrow_mut() = Some(spec);
            *self.web.borrow_mut() = Some(web.downgrade());
            self.fresh.set(true);
            self.steps.set(0);
        } else {
            self.steps
                .set(self.steps.get() + if forward { 1 } else { -1 });
        }
        self.ask_find();
    }

    fn find_web(&self) -> Option<webkit6::WebView> {
        self.web.borrow().as_ref().and_then(|w| w.upgrade())
    }

    /// Sends what is waiting to the page, unless a question is still out:
    /// its answer sends the next one.
    fn ask_find(&self) {
        let (Some(spec), Some(web)) = (self.spec.borrow().clone(), self.find_web()) else {
            return;
        };
        if self.asking.get().is_some() || !(self.fresh.get() || self.steps.get() != 0) {
            return;
        }
        self.asked.set(self.asked.get().wrapping_add(1));
        let asking = self.asked.get();
        let generation = self.generation.get();
        let steps = self.steps.get();
        self.asking.set(Some(asking));
        self.fresh.set(false);
        self.steps.set(0);
        let on_page = self
            .browser
            .active()
            .filter(|a| a.id == spec.tab)
            .and_then(|a| a.built())
            .is_some_and(|v| v == web);
        if !on_page {
            if self.asking.get() == Some(asking) {
                self.asking.set(None);
            }
            return;
        }
        let me = self.weak();
        let web2 = web.clone();
        let query = spec.query.clone();
        self.page_find.update(
            &web,
            &query,
            spec.match_case,
            spec.whole_words,
            steps,
            generation,
            move |result| {
                let Some(f) = me.upgrade() else { return };
                // Something newer took over while the page was answering.
                if f.asking.get() != Some(asking) {
                    return;
                }
                f.asking.set(None);
                let still = f
                    .browser
                    .active()
                    .filter(|a| a.id == spec.tab)
                    .and_then(|a| a.built())
                    .is_some_and(|v| v == web2);
                if !result.stale
                    && f.generation.get() == generation
                    && f.spec.borrow().as_ref() == Some(&spec)
                    && still
                {
                    f.seeking.result.set(Some(result));
                    f.seeking.missed.set(
                        result.available
                            && !result.found
                            && (!result.native_fallback
                                || !spec.whole_words
                                || result.whole_words_available),
                    );
                    f.draw();
                }
                f.ask_find();
            },
        );
    }

    /// Nothing asked or waiting any more; whatever answer is out is dropped.
    fn forget_find(&self) {
        self.generation.set(self.generation.get().wrapping_add(1));
        *self.spec.borrow_mut() = None;
        *self.web.borrow_mut() = None;
        self.asking.set(None);
        self.fresh.set(false);
        self.steps.set(0);
    }

    fn clear_find(&self, web: &webkit6::WebView) {
        self.page_find.clear(web, self.generation.get(), |_| {});
    }

    fn reset_find_state(&self) {
        let web = self.find_web();
        self.forget_find();
        self.resetting.set(true);
        self.finding.set(false);
        self.field.set_text("");
        self.set_needle("");
        self.set_match_case(false);
        self.set_whole_words(false);
        self.action_state("match-case", false);
        self.action_state("whole-words", false);
        self.resetting.set(false);
        self.seeking.result.set(None);
        self.seeking.missed.set(false);
        if let Some(web) = web {
            self.clear_find(&web);
        }
        self.root.set_visible(false);
        self.draw();
    }

    /// A tab or document changed under an open find bar. Keep what was
    /// typed, but retire every result tied to the page that just left.
    fn invalidate_find_page(&self, retry_on_active_tab: bool) {
        let web = self.find_web();
        self.forget_find();
        self.seeking.result.set(None);
        self.seeking.missed.set(false);
        if let Some(web) = web {
            self.clear_find(&web);
        }
        self.draw();
        if !retry_on_active_tab
            || !self.finding.get()
            || self.seeking.needle.borrow().trim().is_empty()
        {
            return;
        }
        let Some(tab) = self.browser.active() else {
            return;
        };
        if tab.loading.get() || !tab.is_web() {
            return;
        }
        self.look(true);
    }

    /// The bar drawn from the state: the status, red when missed, the
    /// options' dot, and the narrow pane's room.
    fn draw(&self) {
        let status = self.find_status();
        self.status_label.set_visible(status.is_some());
        self.status_label.set_text(status.as_deref().unwrap_or(""));
        let missed = self.seeking.missed.get();
        for w in [
            self.root.upcast_ref::<gtk::Widget>(),
            self.status_label.upcast_ref(),
        ] {
            if missed {
                w.add_css_class("missed");
            } else {
                w.remove_css_class("missed");
            }
        }
        if self.seeking.match_case.get() || self.seeking.whole_words.get() {
            self.options.add_css_class("on");
        } else {
            self.options.remove_css_class("on");
        }
    }

    /// The pane's width: under 290 the steps go (Return and ⇧Return stay),
    /// and the field takes what is left (FindBar.fieldWidth).
    pub fn fit(&self, available: Option<i32>) {
        let narrow = available.is_some_and(|w| w < 290);
        let width = match available {
            None => 150,
            Some(w) => (w - if narrow { 80 } else { 130 }).clamp(40, 160),
        };
        self.field.set_size_request(width, -1);
        self.up.set_visible(!narrow);
        self.down.set_visible(!narrow);
        self.root.set_margin_start(0);
        if narrow {
            self.root.add_css_class("narrow");
        } else {
            self.root.remove_css_class("narrow");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::page_find::{EMPTY, UNAVAILABLE};

    fn r(count: i64, index: i64, more: bool) -> Option<FindResult> {
        Some(FindResult {
            count: Some(count),
            index: if index == 0 { None } else { Some(index) },
            more,
            found: count > 0,
            ..EMPTY
        })
    }

    #[test]
    fn status_reads_as_upstream() {
        assert_eq!(status("", false, r(3, 1, false)), None);
        assert_eq!(status("  ", false, r(3, 1, false)), None);
        assert_eq!(status("a", false, None), None);
        assert_eq!(
            status("a", false, r(17, 3, false)).as_deref(),
            Some("3 of 17")
        );
        assert_eq!(
            status("a", false, r(1000, 1, true)).as_deref(),
            Some("1 of 1000+")
        );
        assert_eq!(
            status("a", false, r(0, 0, false)).as_deref(),
            Some("No matches")
        );
        assert_eq!(
            status("a", false, Some(UNAVAILABLE)).as_deref(),
            Some("Search unavailable")
        );
        let native = FindResult {
            count: None,
            index: None,
            found: true,
            native_fallback: true,
            whole_words_available: false,
            ..EMPTY
        };
        assert_eq!(
            status("a", false, Some(native)).as_deref(),
            Some("Match found")
        );
        assert_eq!(
            status("a", true, Some(native)).as_deref(),
            Some("Whole words unavailable")
        );
        let none = FindResult {
            found: false,
            ..native
        };
        assert_eq!(
            status("a", false, Some(none)).as_deref(),
            Some("No matches")
        );
    }
}
