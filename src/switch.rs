//! Settings.swift's `Switch`: on or off, in ink rather than in blue. A
//! 30×18 capsule, ink when on and faint when off, with a white knob (2 in
//! from the edge, a 1.5-point shadow) that moves across on `Motion.settle`
//! (`.animation(Motion.settle, value: on)`).
//!
//! GTK's own switch is wider, blue under Adwaita, and its slider jumps; this
//! draws upstream's and moves the knob on the port's own spring.

use gtk::prelude::*;
use std::cell::Cell;
use std::rc::Rc;

/// Where the knob stands, in points from the capsule's leading edge:
/// 2 off, and 30 − 2 − 14 on (the knob is 18 − 2·2 across).
pub const OFF: f64 = 2.0;
pub const ON: f64 = 14.0;

/// The switch. `toggled` is told the new state on each press.
pub fn switch(on: bool, toggled: impl Fn(bool) + 'static) -> gtk::Button {
    let knob = gtk::Box::new(gtk::Orientation::Horizontal, 0);
    knob.add_css_class("sw-knob");
    knob.set_size_request(14, 14);
    knob.set_halign(gtk::Align::Start);
    knob.set_valign(gtk::Align::Center);
    knob.set_margin_start(if on { ON } else { OFF } as i32);
    let track = gtk::Box::new(gtk::Orientation::Horizontal, 0);
    track.set_size_request(30, 18);
    track.append(&knob);
    let b = gtk::Button::new();
    b.add_css_class("sw");
    if on {
        b.add_css_class("on");
    }
    b.set_valign(gtk::Align::Center);
    b.set_halign(gtk::Align::End);
    b.set_child(Some(&track));
    b.update_state(&[gtk::accessible::State::Checked(if on {
        gtk::AccessibleTristate::True
    } else {
        gtk::AccessibleTristate::False
    })]);
    let state = Rc::new(Cell::new(on));
    b.connect_clicked(move |b| {
        let now = !state.get();
        state.set(now);
        if now {
            b.add_css_class("on");
        } else {
            b.remove_css_class("on");
        }
        b.update_state(&[gtk::accessible::State::Checked(if now {
            gtk::AccessibleTristate::True
        } else {
            gtk::AccessibleTristate::False
        })]);
        let from = knob.margin_start() as f64;
        let to = if now { ON } else { OFF };
        crate::motion_run::run(
            &knob,
            "switch",
            crate::design::motion::settle_curve(),
            from,
            to,
            |k, x| k.set_margin_start(x.round() as i32),
        );
        toggled(now);
    });
    b
}

/// Whether the switch is on, and where its knob stands now (for probes).
pub fn reading(b: &gtk::Button) -> (bool, i32) {
    let knob = b
        .child()
        .and_then(|t| t.first_child())
        .map_or(0, |k| k.margin_start());
    (b.has_css_class("on"), knob)
}

/// Upstream's numbers. The capsule's fill moves on settle's length with the
/// knob rather than on the app-wide quick tween.
pub const CSS: &str = "
button.sw { padding: 0; min-width: 0; min-height: 0; border: none; border-radius: 9px; background: @search_faint; box-shadow: none; transition: background-color 300ms cubic-bezier(0.2, 0.9, 0.3, 1); }
button.sw.on { background: @search_ink; }
button.sw:focus-visible { outline: 2px solid alpha(@search_ink, 0.4); outline-offset: 2px; }
.sw-knob { border-radius: 7px; background: @search_ground; box-shadow: 0 1px 1.5px rgba(0,0,0,0.18); }
";

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;

    #[test]
    fn a_press_turns_it_over_moves_the_knob_and_tells_once() {
        crate::move_picked::tests::on_webkit(|| {
            let told = Rc::new(RefCell::new(vec![]));
            let t = told.clone();
            let s = switch(false, move |on| t.borrow_mut().push(on));
            assert_eq!(reading(&s), (false, OFF as i32));
            s.emit_clicked();
            assert_eq!(reading(&s), (true, ON as i32));
            s.emit_clicked();
            assert_eq!(reading(&s), (false, OFF as i32));
            assert_eq!(*told.borrow(), vec![true, false]);
        });
    }

    #[test]
    fn it_starts_where_its_setting_is() {
        crate::move_picked::tests::on_webkit(|| {
            let s = switch(true, |_| {});
            assert_eq!(reading(&s), (true, ON as i32));
        });
    }
}
