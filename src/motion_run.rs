//! Port of SwiftUI's two animation kinds, for the widgets that have to be
//! moved by hand.
//!
//! On a Mac, `.animation(Motion.quick)` on a view is all it takes: SwiftUI
//! sees the state change, works out the curve and tweens every property that
//! differs. GTK has nothing of the sort — a widget's opacity, or the scale in
//! its CSS, is whatever it was last set to. So each of upstream's animations
//! becomes: a curve, read frame by frame off the window's frame clock
//! (`add_tick_callback`, GTK's CADisplayLink), handed to a closure that puts
//! the value where it belongs.
//!
//! The curves are upstream's own (Design.swift's `Motion`). SwiftUI's
//! `.spring(response:dampingFraction:)` is a unit-mass spring with
//! `stiffness = (2π/response)²` and `damping = 4π·dampingFraction/response`,
//! so a spring here is that same second-order system solved in closed form
//! rather than stepped, which keeps a frame's value independent of how many
//! frames came before it — a dropped frame moves the animation on, it doesn't
//! change where it lands.
//!
//! Not ported: SwiftUI's velocity hand-over, where a spring interrupted
//! mid-flight starts the next one at the speed it already had. A new
//! animation on the same widget cancels the old one and starts from where it
//! stood (`Running::replace`).

use gtk::prelude::*;
use std::cell::RefCell;
use std::collections::HashMap;
use std::f64::consts::PI;

/// How a value travels from 0 to 1.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Curve {
    /// SwiftUI's `.easeOut(duration:)`.
    EaseOut(f64),
    /// SwiftUI's `.easeIn(duration:)`: the folded column going back in.
    EaseIn(f64),
    /// SwiftUI's `.spring(response:dampingFraction:)`.
    Spring { response: f64, damping: f64 },
}

impl Curve {
    /// Where the value stands `t` seconds in, with 1.0 being home.
    ///
    /// Past `length` this is exactly 1.0, so the last frame lands on the
    /// value asked for rather than near it.
    pub fn at(self, t: f64) -> f64 {
        if t <= 0.0 {
            return 0.0;
        }
        if t >= self.length() {
            return 1.0;
        }
        match self {
            // SwiftUI's ease-out is a cubic Bézier (0, 0, 0.58, 1); the
            // quadratic below is within a percent of it over the whole run
            // and is what Core Animation's own kCAMediaTimingFunctionEaseOut
            // amounts to.
            Curve::EaseOut(d) => {
                let x = t / d;
                1.0 - (1.0 - x) * (1.0 - x)
            }
            Curve::EaseIn(d) => {
                let x = t / d;
                x * x
            }
            Curve::Spring { response, damping } => spring_at(response, damping, t),
        }
    }

    /// How long it runs for. A spring's tail is cut where it is within half
    /// a pixel of home on a 400pt panel (1/800), since the rest is frames
    /// spent on nothing.
    pub fn length(self) -> f64 {
        match self {
            Curve::EaseOut(d) | Curve::EaseIn(d) => d,
            Curve::Spring { response, damping } => spring_length(response, damping),
        }
    }
}

/// A unit-mass spring let go at 0, arriving at 1, in SwiftUI's terms.
fn spring_at(response: f64, damping: f64, t: f64) -> f64 {
    let w0 = 2.0 * PI / response;
    let zeta = damping;
    if zeta < 1.0 {
        let wd = w0 * (1.0 - zeta * zeta).sqrt();
        let decay = (-zeta * w0 * t).exp();
        1.0 - decay * ((wd * t).cos() + (zeta * w0 / wd) * (wd * t).sin())
    } else {
        // Critically damped (fold's way back in, damping 1.0): no overshoot,
        // so nothing is arriving to settle.
        let decay = (-w0 * t).exp();
        1.0 - decay * (1.0 + w0 * t)
    }
}

/// Where a spring's tail is cut: the first whole frame (at 120Hz) by which
/// it stays inside 1/800 of home.
fn spring_length(response: f64, damping: f64) -> f64 {
    const STEP: f64 = 1.0 / 120.0;
    const NEAR: f64 = 1.0 / 800.0;
    let mut t = STEP;
    // A spring with these responses is home well inside a second; the cap
    // keeps a daft pair of numbers from spinning here.
    while t < 4.0 {
        if (1.0 - spring_at(response, damping, t)).abs() < NEAR
            && (1.0 - spring_at(response, damping, t + STEP)).abs() < NEAR
        {
            return t;
        }
        t += STEP;
    }
    t
}

thread_local! {
    /// What is running, by the name it was started under, so a second
    /// animation of the same thing replaces the first rather than fighting
    /// it. Keyed by widget pointer and name, since one widget may have its
    /// opacity and its scale moving at once.
    static RUNNING: RefCell<HashMap<(usize, &'static str), gtk::TickCallbackId>> =
        RefCell::new(HashMap::new());
}

fn key(widget: &impl IsA<gtk::Widget>, name: &'static str) -> (usize, &'static str) {
    (widget.as_ref().as_ptr() as usize, name)
}

/// Stop `name` on this widget, if it is running, without putting it home.
pub fn cancel(widget: &impl IsA<gtk::Widget>, name: &'static str) {
    if let Some(id) = RUNNING.with(|r| r.borrow_mut().remove(&key(widget, name))) {
        id.remove();
    }
}

/// Run `curve` from `from` to `to`, handing each frame's value to `step`,
/// and `step(to)` on the last frame.
///
/// `name` tells one animation of this widget from another: starting the same
/// name again stops the first. With Reduce animations on, or no window to
/// take a frame clock from, `step(to)` is called once and that is the whole
/// animation.
pub fn run<W, F>(widget: &W, name: &'static str, curve: Option<Curve>, from: f64, to: f64, step: F)
where
    W: IsA<gtk::Widget> + Clone + 'static,
    F: Fn(&W, f64) + 'static,
{
    cancel(widget, name);
    let Some(curve) = curve else {
        step(widget, to);
        return;
    };
    let length = curve.length();
    if length <= 0.0 || !widget.as_ref().is_realized() {
        step(widget, to);
        return;
    }
    let start = widget.as_ref().frame_clock().map(|c| c.frame_time());
    let Some(start) = start else {
        step(widget, to);
        return;
    };
    step(widget, from);
    let owner = widget.clone();
    let id = widget.as_ref().add_tick_callback(move |w, clock| {
        // frame_time is microseconds since an arbitrary start.
        let t = (clock.frame_time() - start) as f64 / 1_000_000.0;
        let done = t >= length;
        let value = from + (to - from) * curve.at(t);
        step(&owner, if done { to } else { value });
        if done {
            RUNNING.with(|r| {
                r.borrow_mut().remove(&(w.as_ptr() as usize, name));
            });
            gtk::glib::ControlFlow::Break
        } else {
            gtk::glib::ControlFlow::Continue
        }
    });
    RUNNING.with(|r| r.borrow_mut().insert(key(widget, name), id));
}

#[cfg(test)]
mod tests {
    use super::*;

    fn close(a: f64, b: f64, within: f64) -> bool {
        (a - b).abs() < within
    }

    #[test]
    fn a_curve_starts_at_nothing_and_ends_at_home() {
        for curve in [
            Curve::EaseOut(0.14),
            Curve::EaseIn(0.22),
            Curve::Spring { response: 0.34, damping: 0.82 },
            Curve::Spring { response: 0.13, damping: 1.0 },
        ] {
            assert_eq!(curve.at(0.0), 0.0, "{curve:?} starts away from 0");
            assert_eq!(curve.at(-1.0), 0.0, "{curve:?} before it began");
            assert_eq!(curve.at(curve.length()), 1.0, "{curve:?} stops short");
            assert_eq!(curve.at(99.0), 1.0, "{curve:?} past its end");
        }
    }

    #[test]
    fn ease_out_is_quick_off_the_mark_and_ease_in_is_slow() {
        // Half way through its 0.14s, upstream's quick is most of the way
        // there; an ease-in of the same length has hardly left.
        assert!(close(Curve::EaseOut(0.14).at(0.07), 0.75, 0.01));
        assert!(close(Curve::EaseIn(0.14).at(0.07), 0.25, 0.01));
    }

    #[test]
    fn glide_and_settle_overshoot_the_way_a_spring_does() {
        // damping 0.82 and 0.86 are under 1, so both pass 1.0 and come back.
        for curve in [
            Curve::Spring { response: 0.34, damping: 0.82 },
            Curve::Spring { response: 0.30, damping: 0.86 },
        ] {
            let peak = (1..400)
                .map(|i| curve.at(i as f64 / 1000.0))
                .fold(0.0f64, f64::max);
            assert!(peak > 1.0, "{curve:?} never overshot: {peak}");
            // Not by much, or it reads as a wobble rather than a settle.
            assert!(peak < 1.06, "{curve:?} overshot too far: {peak}");
        }
    }

    #[test]
    fn the_folds_way_back_in_never_overshoots() {
        // Damping 1: nothing is arriving to settle (Motion.fold(out: false)).
        let curve = Curve::Spring { response: 0.13, damping: 1.0 };
        let peak = (1..400)
            .map(|i| curve.at(i as f64 / 1000.0))
            .fold(0.0f64, f64::max);
        assert!(peak <= 1.0, "the fold wobbled on its way in: {peak}");
    }

    #[test]
    fn a_spring_runs_longer_than_its_response_but_not_for_ever() {
        let glide = Curve::Spring { response: 0.34, damping: 0.82 };
        // Upstream's own note: glide takes about half a second to settle.
        assert!(glide.length() > 0.34, "glide ended at its response");
        assert!(close(glide.length(), 0.5, 0.15), "glide ran {}s", glide.length());
        // The short fold springs are over far sooner.
        assert!(Curve::Spring { response: 0.13, damping: 1.0 }.length() < 0.3);
    }

    #[test]
    fn a_curve_is_monotonic_until_it_overshoots() {
        let curve = Curve::EaseOut(0.16);
        let mut last = 0.0;
        for i in 0..=160 {
            let now = curve.at(i as f64 / 1000.0);
            assert!(now >= last, "ease-out went backwards at {i}ms");
            last = now;
        }
    }
}
