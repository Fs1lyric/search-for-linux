//! Port of Lights.swift: the traffic lights where a Mac app with a toolbar
//! has them, set in from the corner and centred in the strip's height,
//! without the toolbar.
//!
//! Linux: the desktop's own buttons (GtkWindowControls, the theme's grey
//! circle-X and rounded squares) read as unfinished beside the column, so
//! the three are drawn here as macOS draws them: 14 across, 23 apart
//! centre to centre, red, yellow and green, their glyphs showing while the
//! pointer is on the group. With the window behind, they rest as flat grey
//! circles (Stage.swift's RestingLights, `Palette.NS.resting`).

use gtk::prelude::*;

/// Where the close button's centre goes, from the window's top left: x 26,
/// down the strip's middle.
pub const CENTRE_X: i32 = 26;
/// One light across: macOS 26's buttons, measured 19 to 79 for the three
/// (Metrics.lights).
pub const SIZE: i32 = 14;
/// Centre to centre, the spacing AppKit gives them.
pub const SPACING: i32 = 23;
/// The three side by side, edge to edge.
pub const ROW_WIDTH: i32 = 2 * SPACING + SIZE;
/// Stacked, the close button's centre is 22 down (Lights.stackTop).
pub const STACK_TOP_MARGIN: i32 = 22 - SIZE / 2;

/// The row's margin from a band whose own padding is `inset`, so the close
/// button's centre lands at `CENTRE_X` in the window.
pub const fn row_margin(inset: i32) -> i32 {
    CENTRE_X - SIZE / 2 - inset
}

/// The air between the row and the helm in the column, so back's box
/// starts `Metrics.sideLights` in from the column's padding.
pub const fn helm_after() -> i32 {
    crate::design::metrics::SIDE_LIGHTS as i32 - row_margin(10) - ROW_WIDTH
}

/// Whether a set of lights shows: the row in the column with titles (or
/// the strip), the stacked three in the column of icons, and neither in
/// full screen, where macOS leaves the window's buttons to its own title
/// bar (Lights.swift `placeOnce`) and the column gives their room back
/// (SideBar.lights, 0 in full screen).
pub const fn shown(stacked: bool, icons: bool, full: bool) -> bool {
    !full && stacked == icons
}

/// The air before the helm in the column: the lights' room, or none
/// with them gone (full screen) or stacked above it (icons).
pub const fn helm_margin(icons: bool, full: bool) -> i32 {
    if icons || full { 0 } else { helm_after() }
}

/// Whether the window holding `w` is in full screen.
pub fn full(w: &impl IsA<gtk::Widget>) -> bool {
    w.root()
        .and_downcast::<gtk::Window>()
        .is_some_and(|win| win.is_fullscreen())
}

/// Tells `f` each time the window holding `w` goes into full screen or
/// comes out of it, once `w` is in a window.
pub fn on_full_screen(w: &impl IsA<gtk::Widget>, f: impl Fn(bool) + 'static) {
    let f = std::rc::Rc::new(f);
    let heard = std::cell::Cell::new(false);
    w.connect_realize(move |w| {
        if heard.replace(true) {
            return;
        }
        let Some(win) = w.root().and_downcast::<gtk::Window>() else {
            return;
        };
        let f = f.clone();
        win.connect_fullscreened_notify(move |win| f(win.is_fullscreen()));
    });
}

#[derive(Clone, Copy)]
enum Kind {
    Close,
    Minimize,
    Zoom,
}

impl Kind {
    /// The glyph's ink: the dark of each light's own colour, as AppKit's.
    fn glyph(self) -> (f64, f64, f64) {
        match self {
            Kind::Close => (0.30, 0.0, 0.0),
            Kind::Minimize => (0.60, 0.34, 0.0),
            Kind::Zoom => (0.0, 0.39, 0.0),
        }
    }
}

const BUTTONS: [(Kind, &str, &str, &str); 3] = [
    (Kind::Close, "close", "window.close", "Close"),
    (Kind::Minimize, "minimize", "window.minimize", "Minimize"),
    (Kind::Zoom, "zoom", "window.toggle-maximized", "Zoom"),
];

/// The three, in a row or one over the other.
fn group(vertical: bool) -> gtk::Box {
    let o = if vertical {
        gtk::Orientation::Vertical
    } else {
        gtk::Orientation::Horizontal
    };
    let b = gtk::Box::new(o, SPACING - SIZE);
    b.add_css_class("lights");
    for (kind, name, action, tip) in BUTTONS {
        let glyph = gtk::DrawingArea::new();
        glyph.set_content_width(SIZE);
        glyph.set_content_height(SIZE);
        let g = b.clone();
        glyph.set_draw_func(move |_, cr, w, h| {
            let f = g.state_flags();
            if f.contains(gtk::StateFlags::PRELIGHT) {
                draw_glyph(cr, kind, w as f64, h as f64);
            }
        });
        let d = gtk::Button::new();
        d.set_child(Some(&glyph));
        d.add_css_class("light");
        d.add_css_class(name);
        d.set_tooltip_text(Some(tip));
        d.set_action_name(Some(action));
        d.set_focusable(false);
        d.set_valign(gtk::Align::Center);
        d.set_halign(gtk::Align::Center);
        b.append(&d);
    }
    // The glyphs come and go with the pointer on the group, as a whole.
    b.connect_state_flags_changed(|b, old| {
        let now = b.state_flags().contains(gtk::StateFlags::PRELIGHT);
        if now != old.contains(gtk::StateFlags::PRELIGHT) {
            let mut c = b.first_child();
            while let Some(w) = c {
                if let Some(g) = w.first_child() {
                    g.queue_draw();
                }
                c = w.next_sibling();
            }
        }
    });
    b
}

/// AppKit's glyphs, drawn small and centred: ×, − and the two arrows of
/// full screen.
fn draw_glyph(cr: &gtk::cairo::Context, kind: Kind, w: f64, h: f64) {
    let (r, g, b) = kind.glyph();
    cr.set_source_rgba(r, g, b, 1.0);
    let (cx, cy) = (w / 2.0, h / 2.0);
    match kind {
        Kind::Close => {
            let a = 3.0;
            cr.set_line_width(1.2);
            cr.set_line_cap(gtk::cairo::LineCap::Round);
            cr.move_to(cx - a, cy - a);
            cr.line_to(cx + a, cy + a);
            cr.move_to(cx + a, cy - a);
            cr.line_to(cx - a, cy + a);
            let _ = cr.stroke();
        }
        Kind::Minimize => {
            cr.set_line_width(1.3);
            cr.set_line_cap(gtk::cairo::LineCap::Round);
            cr.move_to(cx - 3.6, cy);
            cr.line_to(cx + 3.6, cy);
            let _ = cr.stroke();
        }
        Kind::Zoom => {
            // Two right triangles, corners out, a gap down the diagonal
            // between them.
            let (a, l) = (3.3, 4.6);
            cr.move_to(cx - a, cy - a);
            cr.line_to(cx - a + l, cy - a);
            cr.line_to(cx - a, cy - a + l);
            cr.close_path();
            cr.move_to(cx + a, cy + a);
            cr.line_to(cx + a - l, cy + a);
            cr.line_to(cx + a, cy + a - l);
            cr.close_path();
            let _ = cr.fill();
        }
    }
}

/// The lights, for the band at the start of the column or the strip.
/// `inset` is that band's own padding, so the close button's centre lands
/// 26 in from the window's edge whatever holds it.
pub fn controls(inset: i32) -> gtk::Widget {
    let b = group(false);
    b.set_valign(gtk::Align::Center);
    b.set_margin_start(row_margin(inset));
    b.upcast()
}

/// Lights, vertical (SideIcons.swift's band): the three one over the
/// other, for the column of icons, which has no room for them in a row.
pub fn stacked() -> gtk::Widget {
    let b = group(true);
    b.add_css_class("lights-stacked");
    b.set_halign(gtk::Align::Center);
    b.set_valign(gtk::Align::Start);
    b.set_margin_top(STACK_TOP_MARGIN);
    b.upcast()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_row_runs_from_19_to_79_as_measured() {
        // The column's band has 10 of padding before it (style.rs `.side`).
        let start = 10 + row_margin(10);
        assert_eq!(start, 19);
        assert_eq!(start + SIZE / 2, CENTRE_X);
        assert_eq!(start + ROW_WIDTH, 79);
        // The strip across the top has 6.
        assert_eq!(6 + row_margin(6), 19);
    }

    #[test]
    fn the_helm_starts_where_side_lights_puts_it() {
        // Back's box 80 in from the column's padding (Metrics.sideLights).
        assert_eq!(row_margin(10) + ROW_WIDTH + helm_after(), 80);
    }

    #[test]
    fn full_screen_shows_no_lights_and_gives_their_room_back() {
        // A row in the column, stacked in the column of icons.
        assert!(shown(false, false, false));
        assert!(!shown(false, true, false));
        assert!(shown(true, true, false));
        assert!(!shown(true, false, false));
        for (stacked, icons) in [(false, false), (true, true)] {
            assert!(!shown(stacked, icons, true));
        }
        // SideBar.lights: 0 in full screen, the helm at the padding.
        assert_eq!(helm_margin(false, false), helm_after());
        assert_eq!(helm_margin(false, true), 0);
        assert_eq!(helm_margin(true, false), 0);
    }

    #[test]
    fn stacked_the_close_centre_is_22_down() {
        assert_eq!(STACK_TOP_MARGIN + SIZE / 2, 22);
    }
}
