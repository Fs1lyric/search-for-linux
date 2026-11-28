//! Port of TabOffers.swift: what the field in the tab offers as you type
//! (#534): the same places, search and command as ⌘L's field, in a list
//! under the tab, where the site card stands before anything is typed.
//!
//! Its own small surface, as the card's is: under the field, whether the
//! tabs are in the column or across the top, and never taking the keys —
//! the caret stays in the tab, the arrow keys walk the list from there, and
//! a click on a row is only a click.
//!
//! Linux: upstream's borderless child NSPanel is a GTK popover that never
//! hides itself or takes focus (autohide off, can't be focused).

use crate::browser::{BrowserRef, Event};
use gtk::glib;
use gtk::prelude::*;
use std::cell::RefCell;

thread_local! {
    static PANEL: RefCell<Option<gtk::Popover>> = const { RefCell::new(None) };
    static ANCHORS: RefCell<Vec<glib::WeakRef<gtk::Entry>>> = const { RefCell::new(Vec::new()) };
    static WATCHING: RefCell<Vec<std::rc::Weak<crate::browser::Browser>>> = const { RefCell::new(Vec::new()) };
}

/// The field the address is being typed in. The row can be made more
/// than once as the edit begins, so the list follows the latest one.
pub fn follow(browser: &BrowserRef, field: &gtk::Entry) {
    hide();
    ANCHORS.with(|a| {
        let mut a = a.borrow_mut();
        a.retain(|w| w.upgrade().is_some());
        a.push(field.downgrade());
    });
    // The row rebuilt under it: the list goes with its field, before the
    // field does.
    field.connect_unmap(|f| {
        let mine = PANEL.with(|p| {
            p.borrow()
                .as_ref()
                .is_some_and(|p| p.parent().as_ref() == Some(f.upcast_ref()))
        });
        if mine {
            hide();
        }
    });
    let fresh = WATCHING.with(|w| {
        let mut w = w.borrow_mut();
        w.retain(|b| b.strong_count() > 0);
        if w.iter()
            .any(|b| std::ptr::eq(b.as_ptr(), std::rc::Rc::as_ptr(browser)))
        {
            false
        } else {
            w.push(std::rc::Rc::downgrade(browser));
            true
        }
    });
    if !fresh {
        return;
    }
    // Made from inside the browser's own telling (the row rebuilt for the
    // edit): the watch goes on once that's done.
    let weak = std::rc::Rc::downgrade(browser);
    glib::idle_add_local_once(move || {
        if let Some(browser) = weak.upgrade() {
            watch(&browser);
        }
    });
}

fn watch(browser: &BrowserRef) {
    browser.watch(|b, e| match e {
        Event::TabOffers => {
            let Some(me) = b.me().upgrade() else { return };
            if b.tab_offers().is_empty() || b.editing_tab().is_none() {
                hide();
            } else {
                show(&me);
            }
        }
        Event::TabEdit if b.editing_tab().is_none() => hide(),
        _ => {}
    });
}

pub fn is_shown() -> bool {
    PANEL.with(|p| p.borrow().is_some())
}

/// The list, drawn afresh for what is offered and the row picked; under the
/// field, lined up with the tab's own edge.
fn show(browser: &BrowserRef) {
    // The field with the caret in it is the one on screen; failing that,
    // the latest one made, once it is in its window.
    let fields: Vec<gtk::Entry> =
        ANCHORS.with(|a| a.borrow().iter().filter_map(|w| w.upgrade()).collect());
    let focused = fields.iter().find(|f| {
        f.root()
            .and_then(|r| gtk::prelude::RootExt::focus(&r))
            .is_some_and(|w| w.is_ancestor(*f) || &w == f.upcast_ref::<gtk::Widget>())
    });
    let Some(field) = focused
        .or_else(|| fields.iter().rev().find(|f| f.is_mapped()))
        .cloned()
    else {
        return;
    };
    if field.root().is_none() {
        return;
    }
    let list = list(browser, &field);
    let panel = PANEL
        .with(|p| p.borrow().clone())
        .filter(|p| p.parent().as_ref() == Some(field.upcast_ref()));
    let panel = match panel {
        Some(p) => p,
        None => {
            hide();
            let p = gtk::Popover::new();
            p.add_css_class("tab-offers");
            p.set_has_arrow(false);
            p.set_autohide(false);
            p.set_can_focus(false);
            p.set_focusable(false);
            p.set_position(gtk::PositionType::Bottom);
            p.set_halign(gtk::Align::Start);
            // Lined up with the tab's own edge, 2 under the field.
            p.set_offset(-20, 2);
            p.set_parent(&field);
            PANEL.with(|s| *s.borrow_mut() = Some(p.clone()));
            p
        }
    };
    // As wide as the field and the card's margin either side, within reason.
    let width = (field.width() + 24).clamp(320, 460);
    list.set_size_request(width, -1);
    panel.set_child(Some(&list));
    if !panel.is_visible() {
        panel.popup();
    }
}

/// TabOffersList: the rows, drawn as ⌘L's are.
fn list(browser: &BrowserRef, field: &gtk::Entry) -> gtk::ListBox {
    let rows = gtk::ListBox::new();
    rows.add_css_class("offers");
    rows.set_can_focus(false);
    rows.set_focusable(false);
    rows.set_selection_mode(gtk::SelectionMode::None);
    let offers = browser.tab_offers();
    let picked = browser.tab_picked();
    for (i, offer) in offers.iter().enumerate() {
        let r = crate::omnibox::row(offer);
        r.set_focusable(false);
        if picked == Some(i) {
            r.add_css_class("picked");
        }
        rows.append(&r);
    }
    let (b, f) = (browser.clone(), field.downgrade());
    rows.connect_row_activated(move |_, r| {
        let Some(offer) = offers.get(r.index() as usize) else {
            return;
        };
        let win = f.upgrade().and_then(|f| f.root());
        if let Some(command) = b.take_tab_offer(offer)
            && let Some(win) = win
        {
            command.run(&b, &win);
        }
    });
    rows.set_activate_on_single_click(true);
    rows
}

pub fn hide() {
    if let Some(p) = PANEL.with(|p| p.borrow_mut().take()) {
        p.popdown();
        p.unparent();
    }
}
