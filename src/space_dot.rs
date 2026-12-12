//! Spaces.swift's `SpaceDot`: the space you're in as one icon at the
//! column's foot, where Settings › Spaces › One button per space is off
//! (upstream's default). A switch pushes the new icon in the way the tabs
//! went (`.transition(.push(from:))` on an ease-out of 0.22), its name
//! shows beside it for a moment (opacity and a scale from 0.94, on quick),
//! and a click opens the space's menu (SpaceMenu.menu).

use crate::browser::BrowserRef;
use gtk::prelude::*;
use std::cell::{Cell, RefCell};
use std::rc::Rc;

/// How long the name stays beside the icon (SpaceDot.name's 1.4 s).
pub const NAMED_FOR: f64 = 1.4;

/// The push's way: sideways in the column, the next space coming in from
/// the trailing edge and the one before from the leading.
pub fn push_from(step: isize) -> gtk::StackTransitionType {
    if step > 0 {
        gtk::StackTransitionType::SlideLeft
    } else {
        gtk::StackTransitionType::SlideRight
    }
}

pub struct SpaceDot {
    pub holder: gtk::Overlay,
    pub button: gtk::Button,
    stack: gtk::Stack,
    name: gtk::Label,
    /// The key drawn (space id and icon) and where that space stands, so a
    /// switch knows which way to push.
    shown: RefCell<Option<(String, usize)>>,
    naming: Rc<Cell<u32>>,
    names: RefCell<Vec<String>>,
}

impl SpaceDot {
    pub fn new(browser: &BrowserRef) -> Rc<Self> {
        let stack = gtk::Stack::new();
        stack.set_size_request(26, 26);
        stack.set_overflow(gtk::Overflow::Hidden);
        let button = gtk::Button::new();
        button.add_css_class("door");
        button.add_css_class("space-dot");
        button.set_size_request(26, 26);
        button.set_valign(gtk::Align::Center);
        button.set_child(Some(&stack));
        let name = gtk::Label::new(None);
        name.add_css_class("space-dot-name");
        name.set_can_target(false);
        name.set_visible(false);
        let holder = gtk::Overlay::new();
        holder.set_child(Some(&button));
        holder.add_overlay(&name);
        // Above the icon at the column's foot (below, the window's edge
        // would cut it): over whatever is there, moving nothing.
        holder.connect_get_child_position(|_, child| {
            let (_, natural) = child.preferred_size();
            let y = -(natural.height() + 4);
            Some(gtk::gdk::Rectangle::new(
                0,
                y,
                natural.width(),
                natural.height(),
            ))
        });
        let dot = Rc::new(SpaceDot {
            holder,
            button,
            stack,
            name,
            shown: RefCell::new(None),
            naming: Rc::new(Cell::new(0)),
            names: RefCell::new(vec![]),
        });
        let b = browser.clone();
        dot.button.connect_clicked(move |button| menu(&b, button));
        dot
    }

    /// Draw the space in front: `index` is where it stands among the
    /// spaces, `colour` its tint (CSS) if it has one, and `say` whether its
    /// name should show beside it (not on the first drawing, nor where
    /// something else says it).
    pub fn show(
        &self,
        id: &str,
        index: usize,
        icon: &str,
        name: &str,
        colour: Option<&str>,
        say: bool,
    ) {
        let key = format!("{id}-{icon}");
        let before = self.shown.borrow().clone();
        self.button.set_tooltip_text(Some(&format!(
            "{name} — ⌃1–⌃9, or two fingers sideways over the tabs, to switch"
        )));
        self.tint(colour);
        if before.as_ref().is_some_and(|(k, _)| *k == key) {
            return;
        }
        let image = gtk::Image::from_icon_name(crate::spaces::gtk_icon(icon));
        if self.stack.child_by_name(&key).is_none() {
            self.stack.add_named(&image, Some(&key));
        }
        match &before {
            None => {
                self.stack
                    .set_transition_type(gtk::StackTransitionType::None);
                self.stack.set_visible_child_name(&key);
            }
            Some((_, was)) => {
                let step = if index > *was { 1 } else { -1 };
                // With Reduce animations on, the new icon is simply there.
                let length = if crate::design::motion::reduced() {
                    0
                } else {
                    220
                };
                self.stack.set_transition_duration(length);
                self.stack.set_visible_child_full(&key, push_from(step));
            }
        }
        self.let_go_of_old();
        let switched = before
            .as_ref()
            .is_some_and(|(k, _)| !k.starts_with(&format!("{id}-")));
        *self.shown.borrow_mut() = Some((key, index));
        if say && switched {
            self.say(name);
        }
    }

    /// The icons pushed out, once they are out of sight.
    fn let_go_of_old(&self) {
        let stack = self.stack.clone();
        let tidy = move |stack: &gtk::Stack| {
            if stack.is_transition_running() {
                return;
            }
            let here = stack.visible_child();
            let mut at = stack.first_child();
            while let Some(c) = at {
                at = c.next_sibling();
                if Some(&c) != here.as_ref() {
                    stack.remove(&c);
                }
            }
        };
        tidy(&stack);
        stack.connect_transition_running_notify(move |s| tidy(s));
    }

    fn tint(&self, colour: Option<&str>) {
        thread_local! {
            static PROVIDER: RefCell<Option<gtk::CssProvider>> = const { RefCell::new(None) };
        }
        let css = match colour {
            Some(c) => format!(
                "button.space-dot {{ color: {c}; background: alpha({c}, 0.14); }} button.space-dot:hover {{ background: alpha({c}, 0.24); }}"
            ),
            None => String::new(),
        };
        PROVIDER.with(|p| {
            let mut p = p.borrow_mut();
            let provider = p.get_or_insert_with(|| {
                let provider = gtk::CssProvider::new();
                if let Some(display) = gtk::gdk::Display::default() {
                    gtk::style_context_add_provider_for_display(
                        &display,
                        &provider,
                        gtk::STYLE_PROVIDER_PRIORITY_APPLICATION + 2,
                    );
                }
                provider
            });
            provider.load_from_string(&css);
        });
    }

    /// The name beside the icon the moment you get there, and gone again.
    fn say(&self, name: &str) {
        self.names.borrow_mut().push(name.to_string());
        let turn = self.naming.get() + 1;
        self.naming.set(turn);
        self.name.set_label(name);
        let curve = crate::design::motion::quick_curve();
        crate::motion_run::show_scaled(
            &self.name,
            true,
            0.94,
            crate::motion_run::Anchor::BottomLeading,
            curve,
        );
        let (label, naming) = (self.name.downgrade(), self.naming.clone());
        gtk::glib::timeout_add_local_once(
            std::time::Duration::from_secs_f64(NAMED_FOR),
            move || {
                // A later switch has its own name and its own clock.
                if naming.get() != turn {
                    return;
                }
                if let Some(l) = label.upgrade() {
                    crate::motion_run::show_scaled(
                        &l,
                        false,
                        0.94,
                        crate::motion_run::Anchor::BottomLeading,
                        curve,
                    );
                }
            },
        );
    }

    /// Every name said so, for a probe or a test to read.
    pub fn names(&self) -> Vec<String> {
        self.names.borrow().clone()
    }

    /// The key drawn now, for a probe or a test to read.
    pub fn showing(&self) -> Option<String> {
        self.stack.visible_child_name().map(|s| s.to_string())
    }
}

/// SpaceMenu.menu: every space, the one you're in ticked, New Space…, then
/// this space's own (Rename, Colour…, Icon, Delete).
pub fn menu_model(browser: &BrowserRef) -> gtk::gio::Menu {
    let menu = gtk::gio::Menu::new();
    let spaces = gtk::gio::Menu::new();
    for (i, s) in browser.every_space().iter().enumerate() {
        let item = gtk::gio::MenuItem::new(Some(&s.name), None);
        item.set_action_and_target_value(Some("win.space-go"), Some(&s.id.to_variant()));
        if i < 9 {
            item.set_attribute_value("accel", Some(&format!("<Control>{}", i + 1).to_variant()));
        }
        spaces.append_item(&item);
    }
    menu.append_section(None, &spaces);
    let new = gtk::gio::Menu::new();
    new.append(Some("New Space…"), Some("win.new-space"));
    menu.append_section(None, &new);
    let here = browser.space();
    let own = crate::side::space_menu(&here.id, here.is_first());
    menu.append_section(None, &own);
    menu
}

fn menu(browser: &BrowserRef, button: &gtk::Button) {
    if let Some(win) = button
        .root()
        .and_then(|r| r.downcast::<gtk::ApplicationWindow>().ok())
        && let Some(go) = win.lookup_action("space-go")
    {
        go.change_state(&browser.space().id.to_variant());
    }
    crate::space_gradient::set_anchor(Some(button.upcast_ref::<gtk::Widget>()));
    let pop = gtk::PopoverMenu::from_model(Some(&menu_model(browser)));
    pop.set_parent(button);
    pop.set_has_arrow(false);
    pop.connect_closed(|p| {
        let p = p.clone();
        gtk::glib::idle_add_local_once(move || p.unparent());
    });
    pop.popup();
}

/// SpaceDot's name capsule: 11.5 medium in the ink on the ground, a
/// hairline, a soft shadow (radius 10, 3 down, 0.10).
pub const CSS: &str = "
.space-dot-name { font-size: 11.5px; font-weight: 500; color: @search_ink; padding: 5px 9px; border-radius: 999px; background: @search_ground; box-shadow: inset 0 0 0 1px @search_hairline, 0 3px 10px rgba(0,0,0,0.10); }
";

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_next_space_comes_in_from_the_trailing_edge() {
        assert_eq!(push_from(1), gtk::StackTransitionType::SlideLeft);
        assert_eq!(push_from(-1), gtk::StackTransitionType::SlideRight);
    }
}
