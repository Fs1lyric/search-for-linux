//! Port of PopoverSide.swift: where a popover hangs, its arrow kept clear
//! of the popover's own corners.
//!
//! A popover is centred on its button along the side it hangs from. With
//! the button near an edge there is no room to centre it: the popover
//! slides along until it fits, the arrow stays on the button, and the
//! arrow ends up in the popover's rounded corner, drawn bent into the
//! curve. Beside a button at the column's foot, with the window down to
//! the foot of the screen, that's the bottom corner; above or under a
//! button near the left or right edge, a side corner.
//!
//! So the point the popover hangs from is moved along its side, away from
//! the edge, just far enough for the arrow to stand clear of the corner.
//! Beside a button, that's only while the arrow still points at the
//! button; further, and the popover hangs above it instead (under it, at
//! the top), moved sideways the same way if it has to be.
//!
//! Two things differ from upstream, both forced by GTK:
//!
//!  - **The room is the window, not the screen.** GTK4 tells an app
//!    nothing about where its window sits (`gdk_surface_get_position` is
//!    gone, and Wayland never had it), so the edges a popover is kept
//!    clear of are the window's. That is what the arrow actually meets:
//!    GTK slides a popover to fit its surface, and the compositor keeps
//!    the surface on the screen.
//!  - **`holder(of:in:edge:)` is not ported.** It walks up the view tree
//!    because NSPopover shows nothing at all when its rect lies wholly
//!    off the view it is given. A GtkPopover takes a `pointing_to`
//!    outside its parent's allocation and clamps it, so there is nothing
//!    to work around. Its four tests go with it (PART-1.md).
//!
//! The geometry below is upstream's, in screen points with y upwards, so
//! its tests are the same tests. GTK's own coordinates count y downwards:
//! `placement_of` and `show` flip at that boundary and nowhere else.

/// Nearer than this, from the edge to the arrow, the arrow meets the
/// corner. Measured with plain popovers: bent at 20 to 44, clean from 48.
pub const CLEARANCE: f64 = 52.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Turn {
    None,
    Above,
    Under,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Placement {
    pub turn: Turn,
    /// How far to move the point it hangs from, in points, y up.
    pub shift: (f64, f64),
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Rect {
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
}

impl Rect {
    pub fn new(x: f64, y: f64, w: f64, h: f64) -> Self {
        Self { x, y, w, h }
    }
    pub fn mid_x(&self) -> f64 {
        self.x + self.w / 2.0
    }
    pub fn mid_y(&self) -> f64 {
        self.y + self.h / 2.0
    }
}

/// How far to move an arrow pointing at `middle` so it stands at least
/// `CLEARANCE` inside `low..=high`, the room's extent along the popover's
/// side. Zero when it is clear already, or the room is too small to be
/// clear of both ends.
pub fn shift(middle: f64, low: f64, high: f64) -> f64 {
    if high - low < 2.0 * CLEARANCE {
        return 0.0;
    }
    middle.max(low + CLEARANCE).min(high - CLEARANCE) - middle
}

/// Where a popover hangs from `frame`, in `room`, both in points, y up:
/// on a side of it (`beside`), or above or under it.
pub fn placement(frame: Rect, room: Rect, beside: bool) -> Placement {
    let across = Placement {
        turn: Turn::None,
        shift: (shift(frame.mid_x(), room.x, room.x + room.w), 0.0),
    };
    if !beside {
        return across;
    }
    let up = shift(frame.mid_y(), room.y, room.y + room.h);
    // Moved no further than the button's own edge, the arrow still points
    // at the button.
    if up.abs() <= frame.h / 2.0 {
        return Placement {
            turn: Turn::None,
            shift: (0.0, up),
        };
    }
    Placement {
        turn: if up > 0.0 { Turn::Above } else { Turn::Under },
        shift: across.shift,
    }
}

/// Whether an arrow moved by `by` has left the `size` it pointed at:
/// further along than the button's own edge, it points at whatever stands
/// beside the button.
pub fn strays(by: (f64, f64), size: (f64, f64)) -> bool {
    by.0.abs() > size.0 / 2.0 || by.1.abs() > size.1 / 2.0
}

/// `by` cut down so the arrow still points at the `size` it hangs from, at
/// most to its edge: where the arrow can't stand clear of the corner
/// without leaving the button, a corner it is.
pub fn kept(by: (f64, f64), size: (f64, f64)) -> (f64, f64) {
    (
        by.0.max(-size.0 / 2.0).min(size.0 / 2.0),
        by.1.max(-size.1 / 2.0).min(size.1 / 2.0),
    )
}

/// The same for `rect` in `widget`, measured in the window that holds it
/// (see the note above). `rect` is in the widget's own coordinates, y
/// down; the placement comes back in upstream's, y up. A widget in no
/// window hangs as asked.
pub fn placement_of(widget: &gtk::Widget, rect: Rect, beside: bool) -> Placement {
    use gtk::prelude::*;
    let none = Placement {
        turn: Turn::None,
        shift: (0.0, 0.0),
    };
    let Some(root) = widget.root() else {
        return none;
    };
    let root: gtk::Widget = root.upcast();
    let Some(point) = widget.compute_point(
        &root,
        &gtk::graphene::Point::new(rect.x as f32, rect.y as f32),
    ) else {
        return none;
    };
    let point = (f64::from(point.x()), f64::from(point.y()));
    let (room_w, room_h) = (f64::from(root.width()), f64::from(root.height()));
    if room_w <= 0.0 || room_h <= 0.0 {
        return none;
    }
    // y down to y up, in the window's own box.
    let frame = Rect::new(point.0, room_h - point.1 - rect.h, rect.w, rect.h);
    placement(frame, Rect::new(0.0, 0.0, room_w, room_h), beside)
}

/// `popover.popup()` from `rect` of `widget`, hung as above: the side it
/// asks for unless there is no room beside, the point moved along so the
/// arrow stands clear of the corner, and no arrow at all where one whole
/// could not point at the button (`pointed`) — one that points at the
/// button beside it says the wrong thing.
pub fn show(
    popover: &gtk::Popover,
    rect: Rect,
    widget: &gtk::Widget,
    side: gtk::PositionType,
    pointed: bool,
) {
    use gtk::prelude::*;
    let beside = matches!(side, gtk::PositionType::Left | gtk::PositionType::Right);
    let place = placement_of(widget, rect, beside);
    let side = match place.turn {
        Turn::None => side,
        Turn::Above => gtk::PositionType::Top,
        Turn::Under => gtk::PositionType::Bottom,
    };
    let bare = pointed && strays(place.shift, (rect.w, rect.h));
    popover.set_has_arrow(!bare);
    let at = if bare {
        rect
    } else {
        // y up to y down again.
        Rect::new(
            rect.x + place.shift.0,
            rect.y - place.shift.1,
            rect.w,
            rect.h,
        )
    };
    popover.set_position(side);
    popover.set_pointing_to(Some(&gtk::gdk::Rectangle::new(
        at.x as i32,
        at.y as i32,
        at.w.max(1.0) as i32,
        at.h.max(1.0) as i32,
    )));
    if popover.parent().is_none() {
        popover.set_parent(widget);
    }
    popover.popup();
}

#[cfg(test)]
mod tests {
    use super::*;

    const SCREEN: Rect = Rect {
        x: 0.0,
        y: 0.0,
        w: 2560.0,
        h: 1400.0,
    };

    /// A 26-point button whose middle is at `x`, `y`.
    fn button(x: f64, y: f64) -> Rect {
        Rect::new(x - 13.0, y - 13.0, 26.0, 26.0)
    }

    fn none() -> Placement {
        Placement {
            turn: Turn::None,
            shift: (0.0, 0.0),
        }
    }

    /// #1460: the puzzle in the screen's corner, 23 points from the edge to
    /// its middle, was moved 29 along and the popover, hung wholly off it,
    /// never opened. Kept on the button, at most to its edge.
    #[test]
    fn a_popovers_move_stays_on_its_button() {
        let corner = placement(button(23.0, 600.0), SCREEN, false);
        assert_eq!(
            corner.shift.0,
            CLEARANCE - 23.0,
            "the arrow would stand clear"
        );
        let on = kept(corner.shift, (26.0, 26.0));
        assert_eq!(on, (13.0, 0.0));
        assert!(on.0 < 26.0, "still over the button");
        assert_eq!(kept((-5.0, 40.0), (26.0, 26.0)), (-5.0, 13.0));
    }

    #[test]
    fn an_arrow_clear_of_the_edges_stays_where_it_is() {
        assert_eq!(shift(400.0, 0.0, 1400.0), 0.0);
        assert_eq!(shift(CLEARANCE, 0.0, 1400.0), 0.0, "exactly clear");
        assert_eq!(shift(1400.0 - CLEARANCE, 0.0, 1400.0), 0.0);
        assert_eq!(placement(button(400.0, 400.0), SCREEN, true), none());
    }

    #[test]
    fn a_shift_is_just_far_enough() {
        assert_eq!(shift(20.0, 0.0, 1400.0), CLEARANCE - 20.0);
        assert_eq!(
            shift(90.0, 70.0, 1400.0),
            CLEARANCE - 20.0,
            "measured from above the dock"
        );
        assert_eq!(shift(1390.0, 0.0, 1400.0), 1400.0 - CLEARANCE - 1390.0);
        assert_eq!(
            shift(2550.0, 1440.0, 2560.0),
            2560.0 - CLEARANCE - 2550.0,
            "a second screen"
        );
        assert_eq!(
            shift(10.0, 0.0, 2.0 * CLEARANCE - 1.0),
            0.0,
            "too small to be clear of both ends"
        );
    }

    /// Beside a button a little near the foot, the arrow moves up while it
    /// still points at the button: no further than its edge.
    #[test]
    fn beside_a_button_the_arrow_moves_up_while_it_still_points_at_it() {
        assert_eq!(
            placement(button(400.0, 45.0), SCREEN, true),
            Placement {
                turn: Turn::None,
                shift: (0.0, CLEARANCE - 45.0)
            }
        );
        assert_eq!(
            placement(button(400.0, CLEARANCE - 13.0), SCREEN, true),
            Placement {
                turn: Turn::None,
                shift: (0.0, 13.0)
            },
            "up to the button's top edge"
        );
    }

    /// The column's foot buttons stand about 20 points above the window's
    /// bottom: too near it for the arrow to stay on the button, so the
    /// popover hangs above.
    #[test]
    fn nearer_it_hangs_above() {
        assert_eq!(
            placement(button(400.0, 20.0), SCREEN, true),
            Placement {
                turn: Turn::Above,
                shift: (0.0, 0.0)
            }
        );
        assert_eq!(
            placement(button(400.0, 1390.0), SCREEN, true),
            Placement {
                turn: Turn::Under,
                shift: (0.0, 0.0)
            },
            "at the top, under"
        );
    }

    /// In the bottom-left corner, hung above, and moved right to keep the
    /// arrow clear of the side corner.
    #[test]
    fn in_the_corner_it_hangs_above_moved_along() {
        assert_eq!(
            placement(button(37.0, 20.0), SCREEN, true),
            Placement {
                turn: Turn::Above,
                shift: (CLEARANCE - 37.0, 0.0)
            }
        );
    }

    #[test]
    fn above_or_under_a_button_only_moves_along() {
        assert_eq!(
            placement(button(23.0, 20.0), SCREEN, false),
            Placement {
                turn: Turn::None,
                shift: (CLEARANCE - 23.0, 0.0)
            }
        );
        assert_eq!(placement(button(400.0, 20.0), SCREEN, false), none());
    }

    #[test]
    fn an_arrow_moved_off_its_button_strays() {
        let size = (26.0, 26.0);
        assert!(!strays((0.0, 0.0), size));
        assert!(!strays((13.0, 0.0), size), "to the button's edge");
        assert!(strays((14.0, 0.0), size));
        assert!(strays((-14.0, 0.0), size), "by the right edge");
        assert!(
            strays((CLEARANCE - 23.0, 0.0), size),
            "the first button in the corner"
        );
        assert!(
            !strays((CLEARANCE - 23.0, 0.0), (200.0, 26.0)),
            "a tab is wide enough"
        );
        // Beside a button the arrow is never moved past its edge.
        assert!(!strays(
            placement(button(400.0, CLEARANCE - 13.0), SCREEN, true).shift,
            size
        ));
        // In the corner it hangs above, moved along: off a 26-point button.
        assert!(strays(
            placement(button(23.0, 20.0), SCREEN, true).shift,
            size
        ));
    }

    /// A widget in no window hangs as asked (testAViewInNoWindowHangsAsAsked).
    #[test]
    fn a_widget_in_no_window_hangs_as_asked() {
        crate::move_picked::tests::on_webkit(|| {
            let loose = gtk::Button::new();
            assert_eq!(
                placement_of(
                    &gtk::prelude::Cast::upcast::<gtk::Widget>(loose),
                    Rect::new(0.0, 0.0, 26.0, 26.0),
                    true
                ),
                Placement {
                    turn: Turn::None,
                    shift: (0.0, 0.0)
                }
            );
        });
    }
}
