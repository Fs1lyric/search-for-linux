//! Port of Peek.swift: a peek at a link, Arc's way. A modified click
//! (Shift-click unless Settings says otherwise) opens its page in a panel
//! over the one you are reading; Escape, a click beside it or its cross puts
//! it away, its other button keeps it as a tab beside this one, loaded as it is.
//!
//! The page is a tab of its own, only not in the row.

use crate::browser::BrowserRef;
use crate::tab::{Tab, TabRef};
use gtk::prelude::*;
use gtk::{gdk, glib};
use std::cell::RefCell;
use std::rc::Rc;

pub struct Peek {
    pub root: gtk::Overlay,
    panel: gtk::Box,
    browser: BrowserRef,
    scale: Rc<crate::motion_run::Transform>,
    spread: std::cell::Cell<f64>,
    tab: RefCell<Option<TabRef>>,
}

/// Whether a click's modifiers are the peek click (Prefs' PeekClick).
pub fn is_peek_click(state: gdk::ModifierType) -> bool {
    use crate::prefs::PeekClick;
    let want = match crate::prefs::with(|p| p.peek_click()) {
        PeekClick::Shift => gdk::ModifierType::SHIFT_MASK,
        PeekClick::OptionShift => gdk::ModifierType::ALT_MASK | gdk::ModifierType::SHIFT_MASK,
        PeekClick::OptionCommand => gdk::ModifierType::ALT_MASK | gdk::ModifierType::CONTROL_MASK,
    };
    let held = state
        & (gdk::ModifierType::SHIFT_MASK
            | gdk::ModifierType::ALT_MASK
            | gdk::ModifierType::CONTROL_MASK);
    held == want
}

impl Peek {
    pub fn new(browser: &BrowserRef) -> Rc<Peek> {
        let root = gtk::Overlay::new();
        root.add_css_class("peek-shade");
        root.set_visible(false);
        let shade = gtk::Box::new(gtk::Orientation::Vertical, 0);
        shade.set_hexpand(true);
        shade.set_vexpand(true);
        root.set_child(Some(&shade));
        let panel = gtk::Box::new(gtk::Orientation::Vertical, 0);
        panel.add_css_class("peek");
        panel.set_halign(gtk::Align::Center);
        panel.set_valign(gtk::Align::Center);
        panel.set_overflow(gtk::Overflow::Hidden);
        root.add_overlay(&panel);
        let doors = gtk::Box::new(gtk::Orientation::Vertical, 6);
        doors.set_halign(gtk::Align::End);
        doors.set_valign(gtk::Align::Start);
        doors.set_margin_top(14);
        doors.set_margin_end(14);
        let close = crate::stage::door("window-close-symbolic", "Close");
        close.add_css_class("peek-door");
        let keep = crate::stage::door("view-dual-symbolic", "Open as a Tab");
        keep.add_css_class("peek-door");
        doors.append(&close);
        doors.append(&keep);
        root.add_overlay(&doors);
        let p = Rc::new(Peek {
            root,
            scale: Rc::new(crate::motion_run::Transform::new(panel.upcast_ref())),
            spread: std::cell::Cell::new(0.0),
            panel,
            browser: browser.clone(),
            tab: RefCell::new(None),
        });
        let w = Rc::downgrade(&p);
        close.connect_clicked(move |_| {
            if let Some(p) = w.upgrade() {
                p.close();
            }
        });
        let w = Rc::downgrade(&p);
        keep.connect_clicked(move |_| {
            if let Some(p) = w.upgrade() {
                p.keep();
            }
        });
        let click = gtk::GestureClick::new();
        let w = Rc::downgrade(&p);
        click.connect_pressed(move |_, _, _, _| {
            if let Some(p) = w.upgrade() {
                p.close();
            }
        });
        shade.add_controller(click);
        let keys = gtk::EventControllerKey::new();
        keys.set_propagation_phase(gtk::PropagationPhase::Capture);
        let w = Rc::downgrade(&p);
        keys.connect_key_pressed(move |_, k, _, _| {
            if k == gdk::Key::Escape {
                if let Some(p) = w.upgrade() {
                    p.close();
                }
                return glib::Propagation::Stop;
            }
            glib::Propagation::Proceed
        });
        let pinch = gtk::GestureZoom::new();
        pinch.set_propagation_phase(gtk::PropagationPhase::Capture);
        let weak = Rc::downgrade(&p);
        pinch.connect_scale_changed(move |gesture, ratio| {
            let Some(p) = weak.upgrade() else { return };
            if !p.showing() || ratio <= 1.0 && p.spread.get() == 0.0 {
                return;
            }
            gesture.set_state(gtk::EventSequenceState::Claimed);
            let spread = ((ratio - 1.0) / 0.3).clamp(0.0, 1.0);
            p.spread.set(spread);
            if !crate::design::motion::reduced() {
                let scale = 1.0 + 0.04 * spread;
                p.scale.scale(scale, scale);
            }
        });
        let weak = Rc::downgrade(&p);
        pinch.connect_cancel(move |_, _| {
            if let Some(p) = weak.upgrade() {
                p.release_pinch(false);
            }
        });
        let weak = Rc::downgrade(&p);
        pinch.connect_end(move |_, _| {
            if let Some(p) = weak.upgrade() {
                p.release_pinch(true);
            }
        });
        p.panel.add_controller(pinch);
        p.root.add_controller(keys);
        p
    }

    fn release_pinch(self: &Rc<Self>, ended: bool) {
        let spread = self.spread.replace(0.0);
        if spread == 0.0 || !self.showing() {
            return;
        }
        let grow = ended && spread >= 1.0;
        if grow && crate::design::motion::reduced() {
            self.keep();
            return;
        }
        let curve = if grow {
            Some(crate::motion_run::Curve::Spring {
                response: 0.3,
                damping: 0.92,
            })
        } else {
            crate::design::motion::quick_curve()
        };
        let start = 1.0 + 0.04 * spread;
        let (x, y) = if grow {
            (1.0 / 0.82, 1.0 / 0.86)
        } else {
            (1.0, 1.0)
        };
        let weak = Rc::downgrade(self);
        crate::motion_run::run(&self.panel, "peek-scale", curve, 0.0, 1.0, move |_, v| {
            if let Some(p) = weak.upgrade() {
                p.scale
                    .scale(start + (x - start) * v, start + (y - start) * v);
                if grow && v == 1.0 {
                    p.keep();
                }
            }
        });
    }

    pub fn showing(&self) -> bool {
        self.tab.borrow().is_some()
    }

    /// The link's page, in the panel over this one: 82% by 86% of the page.
    pub fn open(&self, url: &str) {
        self.close();
        let shy = self.browser.active().is_some_and(|t| t.shy);
        let tab = Tab::new(shy, &self.browser.space.borrow());
        self.browser.adopt_tab(&tab);
        tab.go(url);
        let view = tab.web();
        let (w, h) = (
            self.root.parent().map(|p| p.width()).unwrap_or(1000),
            self.root.parent().map(|p| p.height()).unwrap_or(700),
        );
        self.panel
            .set_size_request((w as f64 * 0.82) as i32, (h as f64 * 0.86) as i32);
        self.panel.append(&view);
        *self.tab.borrow_mut() = Some(tab);
        self.root.set_can_target(true);
        self.root.set_visible(true);
        self.root.set_opacity(0.0);
        let curve = crate::design::motion::settle_curve();
        crate::motion_run::fade_visible(&self.root, true, curve);
        let scale = self.scale.clone();
        crate::motion_run::run(&self.panel, "peek-scale", curve, 0.98, 1.0, move |_, v| {
            scale.scale(v, v)
        });
        view.grab_focus();
    }

    pub fn close(&self) {
        let Some(tab) = self.tab.borrow_mut().take() else {
            return;
        };
        if let Some(v) = tab.built() {
            self.panel.remove(&v);
            use webkit6::prelude::*;
            v.terminate_web_process();
        }
        self.spread.set(0.0);
        crate::motion_run::cancel(&self.panel, "peek-scale");
        self.root.set_can_target(false);
        crate::motion_run::fade_visible(&self.root, false, crate::design::motion::quick_curve());
    }

    /// Its other button: kept, as a tab beside this one, loaded as it is.
    pub fn keep(&self) {
        let Some(tab) = self.tab.borrow_mut().take() else {
            return;
        };
        if let Some(v) = tab.built() {
            self.panel.remove(&v);
        }
        self.spread.set(0.0);
        crate::motion_run::cancel(&self.panel, "peek-scale");
        self.root.set_can_target(false);
        crate::motion_run::fade_visible(&self.root, false, crate::design::motion::quick_curve());
        let at = self
            .browser
            .active()
            .and_then(|a| self.browser.index(&a.id))
            .map(|i| i + 1)
            .unwrap_or(self.browser.tabs.borrow().len());
        self.browser.tabs.borrow_mut().insert(at, tab.clone());
        self.browser.tell(crate::browser::Event::Tabs);
        self.browser.select(&tab.id);
    }
}
