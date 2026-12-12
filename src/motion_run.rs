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
//! An interrupted spring carries its velocity into its replacement.

use gtk::prelude::*;
use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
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
    /// A keyframe's own cubic, smooth at both ends (SwiftUI's
    /// `CubicKeyframe` with no velocity given): the downloads button's pulse
    /// is two of them.
    EaseInOut(f64),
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
            Curve::EaseOut(d) => ease_out(t / d),
            Curve::EaseIn(d) => 1.0 - ease_out(1.0 - t / d),
            Curve::EaseInOut(d) => {
                let x = t / d;
                x * x * (3.0 - 2.0 * x)
            }
            Curve::Spring { response, damping } => spring_at(response, damping, t),
        }
    }

    /// How long it runs for. A spring's tail is cut where it is within half
    /// a pixel of home on a 400pt panel (1/800), since the rest is frames
    /// spent on nothing.
    pub fn length(self) -> f64 {
        match self {
            Curve::EaseOut(d) | Curve::EaseIn(d) | Curve::EaseInOut(d) => d,
            Curve::Spring { response, damping } => spring_length(response, damping),
        }
    }
}

/// Invert the time coordinate of cubic-bezier(0, 0, 0.58, 1).
fn ease_out(x: f64) -> f64 {
    let (mut low, mut high) = (0.0, 1.0);
    for _ in 0..24 {
        let u = (low + high) * 0.5;
        let time = u * u * (1.74 - 0.74 * u);
        if time < x {
            low = u;
        } else {
            high = u;
        }
    }
    let u = (low + high) * 0.5;
    u * u * (3.0 - 2.0 * u)
}

/// Which edge a view comes in from and goes back out past, SwiftUI's
/// `.move(edge:)`. Leading and trailing are the window's own, left and
/// right; nothing in Search mirrors.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Edge {
    Top,
    Bottom,
    Leading,
    Trailing,
}

/// How far off its place a view sits `progress` of the way home: a whole
/// frame away at 0, exactly where it belongs at 1.
fn travel(edge: Edge, width: f64, height: f64, progress: f64) -> (f64, f64) {
    let away = 1.0 - progress;
    match edge {
        Edge::Top => (0.0, -height * away),
        Edge::Bottom => (0.0, height * away),
        Edge::Leading => (-width * away, 0.0),
        Edge::Trailing => (width * away, 0.0),
    }
}

/// The corner or side a scale grows out of, SwiftUI's `.scale(anchor:)`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Anchor {
    Center,
    Top,
    TopTrailing,
    Leading,
    BottomLeading,
}

impl Anchor {
    /// The same point in CSS's terms, for `transform-origin`.
    fn origin(self) -> &'static str {
        match self {
            Anchor::Center => "50% 50%",
            Anchor::Top => "50% 0%",
            Anchor::TopTrailing => "100% 0%",
            Anchor::Leading => "0% 50%",
            Anchor::BottomLeading => "0% 100%",
        }
    }
}

/// `from` at no progress, 1 at home.
fn grown(from: f64, progress: f64) -> f64 {
    from + (1.0 - from) * progress
}

/// The fraction of the way in a view already is, so a transition reversed
/// mid-flight carries on from where it stands rather than jumping to the
/// end. Opacity travels with the move and the scale, so it is the fraction.
/// Whether a view is shown is read off its own switch (`get_visible`), never
/// `is_visible`, which is its parents' too: before the window is on screen
/// every view reads as hidden, and a view put away then was left up.
fn standing(widget: &gtk::Widget, shown: bool) -> f64 {
    if !widget.get_visible() {
        return if shown { 0.0 } else { 1.0 };
    }
    widget.opacity().clamp(0.0, 1.0)
}

/// Show or hide a view the way upstream's
/// `.transition(.move(edge:).combined(with: .opacity))` does: it slides in
/// from that edge of its own frame as it fades in, and back out past it as
/// it fades away. Hidden for good once it is gone, so it takes no room.
pub fn show_moved(widget: &impl IsA<gtk::Widget>, shown: bool, edge: Edge, curve: Option<Curve>) {
    let widget = widget.as_ref();
    let (width, height) = frame(widget);
    slide(widget, shown, curve, move |style, progress| {
        let (x, y) = travel(edge, width, height, progress);
        style.translate(x, y);
    });
}

thread_local! {
    /// What was drawn last time, by kind and key (see `arrived`).
    static THERE: RefCell<HashSet<(&'static str, String)>> = RefCell::new(HashSet::new());
}

/// For a view drawn afresh on every redraw (a pin, a tab row): whether the
/// piece called `kind` on `key` is `here` now and was not last time — the
/// moment SwiftUI would run its insertion transition, and the only one.
pub fn arrived(kind: &'static str, key: &str, here: bool) -> bool {
    THERE.with(|t| {
        let mut t = t.borrow_mut();
        if here {
            t.insert((kind, key.to_string()))
        } else {
            t.remove(&(kind, key.to_string()));
            false
        }
    })
}

/// `.transition(.scale(scale:anchor:).combined(with: .opacity))`: it grows
/// from `scale` out of that anchor as it fades in, and shrinks back to it.
pub fn show_scaled(
    widget: &impl IsA<gtk::Widget>,
    shown: bool,
    scale: f64,
    anchor: Anchor,
    curve: Option<Curve>,
) {
    let widget = widget.as_ref();
    slide(widget, shown, curve, move |style, progress| {
        let s = grown(scale, progress);
        style.scaled(s, anchor);
    });
}

/// What the two above share: the fade, the visibility either side of it, and
/// a transform per frame. With Reduce animations on (`curve` is None) the
/// view is simply there or gone, with no transform left on it.
fn slide<F>(widget: &gtk::Widget, shown: bool, curve: Option<Curve>, each: F)
where
    F: Fn(&Transform, f64) + 'static,
{
    if curve.is_none() {
        cancel(widget, "slide");
        widget.set_opacity(1.0);
        widget.set_visible(shown);
        return;
    }
    let from = standing(widget, shown);
    if !widget.get_visible() {
        if !shown {
            return;
        }
        widget.set_opacity(0.0);
        widget.set_visible(true);
    }
    let style = Transform::new(widget);
    each(&style, from);
    run(
        widget,
        "slide",
        curve,
        from,
        if shown { 1.0 } else { 0.0 },
        move |w, progress| {
            w.set_opacity(progress.clamp(0.0, 1.0));
            each(&style, progress);
            if !shown && progress == 0.0 {
                w.set_visible(false);
                w.set_opacity(1.0);
            }
        },
    );
}

/// A view's own frame, for how far it has to travel. Asked of the layout
/// when it has none yet, since a view coming in for the first time has not
/// been given a size.
fn frame(widget: &gtk::Widget) -> (f64, f64) {
    if widget.width() > 0 && widget.height() > 0 {
        return (widget.width() as f64, widget.height() as f64);
    }
    let (_, width, _, _) = widget.measure(gtk::Orientation::Horizontal, -1);
    let (_, height, _, _) = widget.measure(gtk::Orientation::Vertical, width);
    (width as f64, height as f64)
}

pub fn quick_opacity(widget: &impl IsA<gtk::Widget>, to: f64) {
    let widget = widget.as_ref();
    run(
        widget,
        "opacity",
        crate::design::motion::quick_curve(),
        widget.opacity(),
        to,
        |w, value| w.set_opacity(value),
    );
}

/// Fade from the current presentation value so reversing never flashes.
pub fn fade_visible(widget: &impl IsA<gtk::Widget>, shown: bool, curve: Option<Curve>) {
    let widget = widget.as_ref();
    if !widget.get_visible() {
        if !shown {
            return;
        }
        widget.set_opacity(0.0);
        widget.set_visible(true);
    }
    run(
        widget,
        "opacity",
        curve,
        widget.opacity(),
        if shown { 1.0 } else { 0.0 },
        move |w, value| {
            w.set_opacity(value.clamp(0.0, 1.0));
            if !shown && value == 0.0 {
                w.set_visible(false);
            }
        },
    );
}

/// Fade a view away and do something once it is gone — a panel whose
/// contents are thrown away on close cannot be taken apart until then.
pub fn fade_out_then(
    widget: &impl IsA<gtk::Widget>,
    curve: Option<Curve>,
    after: impl Fn() + 'static,
) {
    let widget = widget.as_ref();
    if curve.is_none() || !widget.get_visible() {
        widget.set_visible(false);
        widget.set_opacity(1.0);
        after();
        return;
    }
    run(
        widget,
        "opacity",
        curve,
        widget.opacity(),
        0.0,
        move |w, value| {
            w.set_opacity(value.clamp(0.0, 1.0));
            if value <= 0.0 {
                w.set_visible(false);
                w.set_opacity(1.0);
                after();
            }
        },
    );
}

pub fn shake(widget: &impl IsA<gtk::Widget>) {
    let widget = widget.as_ref();
    let style = Transform::new(widget);
    run(
        widget,
        "shake",
        crate::design::motion::fade_curve(0.5),
        0.0,
        1.0,
        move |_, travel| {
            let x = (travel * PI * 6.0).sin() * 7.0 * (1.0 - travel);
            style.translate(x, 0.0);
        },
    );
}

pub struct Transform(gtk::StyleContext, gtk::CssProvider);

impl Transform {
    pub fn new(widget: &gtk::Widget) -> Self {
        let style = Self(widget.style_context(), gtk::CssProvider::new());
        style
            .0
            .add_provider(&style.1, gtk::STYLE_PROVIDER_PRIORITY_USER + 2);
        style
    }

    pub fn scale(&self, x: f64, y: f64) {
        self.1
            .load_from_string(&format!("* {{ transform: scale({x:.5}, {y:.5}); }}"));
    }

    /// A scale about one corner or side rather than the middle.
    pub fn scaled(&self, s: f64, anchor: Anchor) {
        self.1.load_from_string(&format!(
            "* {{ transform: scale({s:.5}, {s:.5}); transform-origin: {}; }}",
            anchor.origin()
        ));
    }

    pub fn translate(&self, x: f64, y: f64) {
        self.1.load_from_string(&format!(
            "* {{ transform: translate({x:.3}px, {y:.3}px); }}"
        ));
    }
}

impl Drop for Transform {
    fn drop(&mut self) {
        self.0.remove_provider(&self.1);
    }
}

/// The tab answers a press immediately and settles when released.
pub fn tab_give(widget: &gtk::Widget) {
    let scale = std::rc::Rc::new(std::cell::Cell::new(1.0));
    widget.connect_state_flags_changed(move |w, before| {
        let pressed = w.state_flags().contains(gtk::StateFlags::ACTIVE);
        if pressed == before.contains(gtk::StateFlags::ACTIVE) {
            return;
        }
        if !crate::prefs::with(|p| p.tabs_give()) && scale.get() == 1.0 {
            return;
        }
        let down =
            pressed && !crate::design::motion::reduced() && crate::prefs::with(|p| p.tabs_give());
        let curve = if down {
            crate::design::motion::quick_curve()
        } else {
            crate::design::motion::settle_curve()
        };
        let scale = scale.clone();
        let style = Transform::new(w);
        run(
            w,
            "press",
            curve,
            scale.get(),
            if down {
                crate::design::motion::GIVE
            } else {
                1.0
            },
            move |w, value| {
                scale.set(value);
                style.scale(value, value);
                if down {
                    w.add_css_class("tab-held");
                } else {
                    w.remove_css_class("tab-held");
                }
            },
        );
    });
}

/// Positions before a strip or column rebuild, in its own coordinate system.
#[derive(Default)]
pub struct RowPositions(HashMap<String, gtk::graphene::Rect>);

impl RowPositions {
    pub fn capture(parent: &impl IsA<gtk::Widget>, rows: &[(String, gtk::Widget)]) -> Self {
        if !parent.is_mapped() || crate::design::motion::reduced() {
            return Self::default();
        }
        Self(
            rows.iter()
                .filter_map(|(id, row)| {
                    if row.width() == 0 {
                        return None;
                    }
                    Some((id.clone(), row.compute_bounds(parent)?))
                })
                .collect(),
        )
    }

    pub fn settle(self, parent: &impl IsA<gtk::Widget>, rows: &[(String, gtk::Widget)]) {
        self.move_rows(parent, rows, crate::design::motion::settle_curve());
    }

    pub fn glide(self, parent: &impl IsA<gtk::Widget>, rows: &[(String, gtk::Widget)]) {
        self.move_rows(parent, rows, crate::design::motion::glide_curve());
    }

    fn move_rows(
        self,
        parent: &impl IsA<gtk::Widget>,
        rows: &[(String, gtk::Widget)],
        curve: Option<Curve>,
    ) {
        if self.0.is_empty() {
            return;
        }
        let Some(curve) = curve else { return };
        let parent = parent.as_ref();
        // GTK assigns the new rows their positions during layout. Read them
        // after that pass, before starting the next frame's transforms.
        let Some(clock) = parent.frame_clock() else {
            return;
        };
        let rows: Vec<_> = rows
            .iter()
            .map(|(id, row)| (self.0.get(id).copied(), row.downgrade()))
            .collect();
        let weak = parent.downgrade();
        let handler = std::rc::Rc::new(RefCell::new(None));
        let own = handler.clone();
        *handler.borrow_mut() = Some(clock.connect_after_paint(move |clock| {
            if let Some(id) = own.borrow_mut().take() {
                clock.disconnect(id);
            }
            let Some(parent) = weak.upgrade() else { return };
            for (old, row) in &rows {
                let Some(row) = row.upgrade().filter(|w| w.is_mapped()) else {
                    continue;
                };
                let Some(new) = row.compute_bounds(&parent) else {
                    continue;
                };
                if let Some(old) = old {
                    let dx = f64::from(old.x() - new.x());
                    let dy = f64::from(old.y() - new.y());
                    if dx.abs() < 0.5 && dy.abs() < 0.5 {
                        continue;
                    }
                    let style = Transform::new(&row);
                    run(
                        &row,
                        "placement",
                        Some(curve),
                        1.0,
                        0.0,
                        move |_, remaining| {
                            style.translate(dx * remaining, dy * remaining);
                        },
                    );
                } else {
                    row.set_opacity(0.0);
                    quick_opacity(&row, 1.0);
                }
            }
        }));
        parent.queue_allocate();
    }
}

/// A unit-mass spring let go at 0, arriving at 1, in SwiftUI's terms.
fn spring_at(response: f64, damping: f64, t: f64) -> f64 {
    spring_value(response, damping, 0.0, 1.0, 0.0, t)
}

fn spring_value(response: f64, damping: f64, from: f64, to: f64, velocity: f64, t: f64) -> f64 {
    let omega = 2.0 * PI / response;
    let offset = from - to;
    let decay = damping * omega;
    let initial = velocity + decay * offset;
    let displacement = if damping < 1.0 {
        let frequency = omega * (1.0 - damping * damping).sqrt();
        offset * (frequency * t).cos() + initial * (frequency * t).sin() / frequency
    } else {
        offset + initial * t
    };
    to + (-decay * t).exp() * displacement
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

type MotionKey = (usize, &'static str);

struct Running {
    id: gtk::TickCallbackId,
    velocity: std::rc::Rc<std::cell::Cell<f64>>,
}

// GTK can discard a tick callback when its widget is destroyed.
struct Registration(MotionKey, std::rc::Rc<std::cell::Cell<f64>>);

impl Drop for Registration {
    fn drop(&mut self) {
        let _ = RUNNING.try_with(|running| {
            let mut running = running.borrow_mut();
            if running
                .get(&self.0)
                .is_some_and(|r| std::rc::Rc::ptr_eq(&r.velocity, &self.1))
            {
                running.remove(&self.0);
            }
        });
    }
}

thread_local! {
    /// What is running, by the name it was started under, so a second
    /// animation of the same thing replaces the first rather than fighting
    /// it. Keyed by widget pointer and name, since one widget may have its
    /// opacity and its scale moving at once.
    static RUNNING: RefCell<HashMap<MotionKey, Running>> =
        RefCell::new(HashMap::new());
}

fn key(widget: &impl IsA<gtk::Widget>, name: &'static str) -> (usize, &'static str) {
    (widget.as_ref().as_ptr() as usize, name)
}

/// Stop `name` on this widget, if it is running, without putting it home.
pub fn cancel(widget: &impl IsA<gtk::Widget>, name: &'static str) {
    if let Some(id) = RUNNING.with(|r| r.borrow_mut().remove(&key(widget, name))) {
        id.id.remove();
    }
}

/// Whether `name` is running on this widget: a widget that is put away
/// and brought back mid-animation should not be snapped home.
pub fn running(widget: &impl IsA<gtk::Widget>, name: &'static str) -> bool {
    RUNNING.with(|r| r.borrow().contains_key(&key(widget, name)))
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
    let key = key(widget, name);
    let previous = RUNNING.with(|running| running.borrow_mut().remove(&key));
    let initial_velocity = previous.map_or(0.0, |running| {
        running.id.remove();
        running.velocity.get()
    });
    let Some(curve) = curve else {
        step(widget, to);
        return;
    };
    let length = curve.length();
    if (from == to && initial_velocity == 0.0) || length <= 0.0 || !widget.as_ref().is_realized() {
        step(widget, to);
        return;
    }
    if widget.as_ref().frame_clock().is_none() {
        step(widget, to);
        return;
    }
    // The clock's frame time is the last frame drawn, which on a window that
    // has been sitting still is long past: read before the first tick it
    // would make every animation after a quiet moment land finished. The
    // first tick is the start.
    let start: std::cell::Cell<Option<i64>> = std::cell::Cell::new(None);
    step(widget, from);
    let velocity = std::rc::Rc::new(std::cell::Cell::new(initial_velocity));
    let registration = Registration(key, velocity.clone());
    let sample = move |t| match curve {
        Curve::Spring { response, damping } => {
            spring_value(response, damping, from, to, initial_velocity, t)
        }
        _ => from + (to - from) * curve.at(t),
    };
    let id = widget.add_tick_callback(move |w, clock| {
        let began = match start.get() {
            Some(began) => began,
            None => {
                start.set(Some(clock.frame_time()));
                clock.frame_time()
            }
        };
        let t = (clock.frame_time() - began) as f64 / 1_000_000.0;
        let value = sample(t);
        let speed = (sample(t + 0.00001) - value) / 0.00001;
        registration.1.set(speed);
        let _keep_registration = &registration;
        let settled = initial_velocity == 0.0 || (value - to).abs() < 0.001 && speed.abs() < 0.02;
        if t >= length && settled || t >= 4.0 || crate::design::motion::reduced() {
            step(w, to);
            gtk::glib::ControlFlow::Break
        } else {
            step(w, value);
            gtk::glib::ControlFlow::Continue
        }
    });
    RUNNING.with(|r| r.borrow_mut().insert(key, Running { id, velocity }));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_piece_arrives_only_the_first_time_it_is_drawn() {
        // The pin is drawn again on every refresh; the badge comes in once,
        // when the count arrives, and again only after it has gone.
        assert!(arrived("test", "t1", true));
        assert!(!arrived("test", "t1", true));
        assert!(!arrived("test", "t1", false));
        assert!(arrived("test", "t1", true));
        assert!(!arrived("test", "t2", false));
        assert!(arrived("other", "t1", true), "kinds are kept apart");
    }

    #[test]
    fn an_edge_moves_the_view_off_its_own_frame() {
        // SwiftUI's .move(edge:) slides the view fully past the named edge:
        // at no progress it is a whole width or height away, at home it is 0.
        assert_eq!(travel(Edge::Top, 200.0, 40.0, 0.0), (0.0, -40.0));
        assert_eq!(travel(Edge::Bottom, 200.0, 40.0, 0.0), (0.0, 40.0));
        assert_eq!(travel(Edge::Leading, 200.0, 40.0, 0.0), (-200.0, 0.0));
        assert_eq!(travel(Edge::Trailing, 200.0, 40.0, 0.0), (200.0, 0.0));
        for edge in [Edge::Top, Edge::Bottom, Edge::Leading, Edge::Trailing] {
            assert_eq!(
                travel(edge, 200.0, 40.0, 1.0),
                (0.0, 0.0),
                "{edge:?} stops short"
            );
        }
        // Half way out, half the frame.
        assert_eq!(travel(Edge::Bottom, 200.0, 40.0, 0.5), (0.0, 20.0));
    }

    #[test]
    fn a_keyframes_cubic_is_slow_at_both_ends() {
        let c = Curve::EaseInOut(1.0);
        assert!(close(c.at(0.5), 0.5, 1e-9));
        assert!(c.at(0.25) < 0.25, "it should still be gathering speed");
        assert!(c.at(0.75) > 0.75, "and easing off by then");
    }

    #[test]
    fn a_scale_grows_from_its_anchor_to_one() {
        assert!(close(grown(0.97, 0.0), 0.97, 1e-9));
        assert!(close(grown(0.97, 1.0), 1.0, 1e-9));
        assert!(close(grown(0.85, 0.5), 0.925, 1e-9));
        // The anchor is the origin the shape grows out of, in CSS's terms.
        assert_eq!(Anchor::Center.origin(), "50% 50%");
        assert_eq!(Anchor::Top.origin(), "50% 0%");
        assert_eq!(Anchor::TopTrailing.origin(), "100% 0%");
        assert_eq!(Anchor::Leading.origin(), "0% 50%");
        assert_eq!(Anchor::BottomLeading.origin(), "0% 100%");
    }

    #[test]
    fn ease_out_matches_the_standard_bezier_midpoint() {
        assert!((Curve::EaseOut(1.0).at(0.5) - 0.68464).abs() < 0.0001);
        assert!((Curve::EaseIn(1.0).at(0.5) - 0.31536).abs() < 0.0001);
    }

    #[test]
    fn reversing_a_spring_keeps_its_velocity() {
        let dt = 0.000001;
        for damping in [0.82, 1.0] {
            let x = spring_value(0.34, damping, 0.6, 0.0, 3.0, dt);
            assert!(((x - 0.6) / dt - 3.0).abs() < 0.001);
        }
    }

    fn close(a: f64, b: f64, within: f64) -> bool {
        (a - b).abs() < within
    }

    #[test]
    fn a_curve_starts_at_nothing_and_ends_at_home() {
        for curve in [
            Curve::EaseOut(0.14),
            Curve::EaseIn(0.22),
            Curve::Spring {
                response: 0.34,
                damping: 0.82,
            },
            Curve::Spring {
                response: 0.13,
                damping: 1.0,
            },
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
        assert!(close(Curve::EaseOut(0.14).at(0.07), 0.68464, 0.01));
        assert!(close(Curve::EaseIn(0.14).at(0.07), 0.31536, 0.01));
    }

    #[test]
    fn glide_and_settle_overshoot_the_way_a_spring_does() {
        // damping 0.82 and 0.86 are under 1, so both pass 1.0 and come back.
        for curve in [
            Curve::Spring {
                response: 0.34,
                damping: 0.82,
            },
            Curve::Spring {
                response: 0.30,
                damping: 0.86,
            },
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
        let curve = Curve::Spring {
            response: 0.13,
            damping: 1.0,
        };
        let peak = (1..400)
            .map(|i| curve.at(i as f64 / 1000.0))
            .fold(0.0f64, f64::max);
        assert!(peak <= 1.0, "the fold wobbled on its way in: {peak}");
    }

    #[test]
    fn a_spring_runs_longer_than_its_response_but_not_for_ever() {
        let glide = Curve::Spring {
            response: 0.34,
            damping: 0.82,
        };
        // Upstream's own note: glide takes about half a second to settle.
        assert!(glide.length() > 0.34, "glide ended at its response");
        assert!(
            close(glide.length(), 0.5, 0.15),
            "glide ran {}s",
            glide.length()
        );
        // The short fold springs are over far sooner.
        assert!(
            Curve::Spring {
                response: 0.13,
                damping: 1.0
            }
            .length()
                < 0.3
        );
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

    /// A view put away while its window isn't on screen yet stays away once
    /// the window comes: the field shown, then hidden as the session came
    /// back, stood over the restored page (`is_visible` is the parents'
    /// too, and an unshown window made it read as already hidden).
    #[test]
    fn a_view_hidden_before_its_window_shows_stays_hidden() {
        crate::move_picked::tests::on_webkit(|| {
            let window = gtk::Window::new();
            let field = gtk::Box::new(gtk::Orientation::Vertical, 0);
            window.set_child(Some(&field));
            let curve = crate::design::motion::settle_curve();
            show_scaled(&field, true, 0.98, Anchor::Top, curve);
            show_scaled(&field, false, 0.98, Anchor::Top, curve);
            assert!(!field.get_visible(), "put away");
            fade_visible(&field, true, curve);
            fade_visible(&field, false, curve);
            assert!(!field.get_visible(), "faded away too");
            window.destroy();
        });
    }
}
