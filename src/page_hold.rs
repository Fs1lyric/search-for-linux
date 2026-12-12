//! The page held still while the chrome around it glides (the Linux side of
//! SwiftUI animating the window's whole layout on Motion.glide and the
//! fold's slide: App.swift `.animation(Motion.glide, value: sidebar)`,
//! Fold.swift `moveColumn`).
//!
//! On a Mac the page's frame is animated and WKWebView redraws at each size
//! as it goes. WebKitGTK draws nothing new until the resizing stops, so a
//! page resized on every frame of a glide sat at its old size with WebKit's
//! own ground in the room it hadn't drawn yet, then snapped at the end.
//! Here the page is laid out once, at the larger of the sizes it will have
//! (`hold`), and only its edge moves: the room around it is clipped, and an
//! `inset` keeps its top or leading edge where the chrome pushes it. Once the
//! glide lands it is given its own size again (`release`).
//!
//! `Room`: a strip whose room grows or shrinks with the glide instead of
//! being taken or given back at once (the strip's move-from-the-top
//! transition, App.swift): it is as tall as `fraction` of its child, and the
//! child slides in from its top edge.

use gtk::glib;
use gtk::prelude::*;
use gtk::subclass::prelude::ObjectSubclassIsExt;
use std::cell::{Cell, RefCell};

/// Where the page goes inside a holder `w` by `h`: at the inset, its held
/// size if it is held, otherwise the room left.
pub fn page_rect(
    w: i32,
    h: i32,
    held: Option<(i32, i32)>,
    inset: (f64, f64),
) -> (i32, i32, i32, i32) {
    let x = inset.0.round() as i32;
    let y = inset.1.round() as i32;
    let (pw, ph) = held.unwrap_or(((w - x).max(0), (h - y).max(0)));
    (x, y, pw, ph)
}

/// The larger of two sizes, each way.
pub fn union(a: (i32, i32), b: (i32, i32)) -> (i32, i32) {
    (a.0.max(b.0), a.1.max(b.1))
}

/// A strip's room at `fraction` of its natural height `natural`, and where
/// its child sits in it: above the top edge by what isn't shown yet.
pub fn room(natural: i32, fraction: f64) -> (i32, i32) {
    let f = fraction.clamp(0.0, 1.0);
    let shown = (f64::from(natural) * f).round() as i32;
    (shown, shown - natural)
}

/// An inset of `full` at `progress` along a slide that may overshoot.
pub fn inset_at(full: f64, progress: f64) -> f64 {
    full * progress.clamp(0.0, 1.0)
}

mod imp {
    use super::*;
    use gtk::subclass::prelude::*;

    #[derive(Default)]
    pub struct HoldLayout {
        pub held: Cell<Option<(i32, i32)>>,
        pub inset: Cell<(f64, f64)>,
    }

    #[glib::object_subclass]
    impl ObjectSubclass for HoldLayout {
        const NAME: &'static str = "SearchHoldLayout";
        type Type = super::HoldLayout;
        type ParentType = gtk::LayoutManager;
    }

    impl ObjectImpl for HoldLayout {}

    impl LayoutManagerImpl for HoldLayout {
        fn measure(
            &self,
            widget: &gtk::Widget,
            orientation: gtk::Orientation,
            for_size: i32,
        ) -> (i32, i32, i32, i32) {
            match widget.first_child() {
                Some(c) if c.is_visible() => {
                    let (min, nat, _, _) = c.measure(orientation, for_size);
                    (min, nat, -1, -1)
                }
                _ => (0, 0, -1, -1),
            }
        }

        fn allocate(&self, widget: &gtk::Widget, width: i32, height: i32, _baseline: i32) {
            let Some(child) = widget.first_child() else {
                return;
            };
            let (x, y, w, h) = page_rect(width, height, self.held.get(), self.inset.get());
            child.size_allocate(&gtk::Allocation::new(x, y, w, h), -1);
        }
    }

    #[derive(Default)]
    pub struct RoomLayout {
        /// None: the strip as it is, room and all.
        pub fraction: Cell<Option<f64>>,
    }

    #[glib::object_subclass]
    impl ObjectSubclass for RoomLayout {
        const NAME: &'static str = "SearchRoomLayout";
        type Type = super::RoomLayout;
        type ParentType = gtk::LayoutManager;
    }

    impl ObjectImpl for RoomLayout {}

    impl LayoutManagerImpl for RoomLayout {
        fn measure(
            &self,
            widget: &gtk::Widget,
            orientation: gtk::Orientation,
            for_size: i32,
        ) -> (i32, i32, i32, i32) {
            let Some(c) = widget.first_child().filter(|c| c.is_visible()) else {
                return (0, 0, -1, -1);
            };
            let (min, nat, _, _) = c.measure(orientation, for_size);
            match (orientation, self.fraction.get()) {
                (gtk::Orientation::Vertical, Some(f)) => {
                    let (shown, _) = room(nat, f);
                    (shown.min(min), shown, -1, -1)
                }
                _ => (min, nat, -1, -1),
            }
        }

        fn allocate(&self, widget: &gtk::Widget, width: i32, height: i32, _baseline: i32) {
            let Some(child) = widget.first_child().filter(|c| c.is_visible()) else {
                return;
            };
            let (y, h) = match self.fraction.get() {
                Some(f) => {
                    let (_, nat, _, _) = child.measure(gtk::Orientation::Vertical, width);
                    (room(nat, f).1, nat)
                }
                None => (0, height),
            };
            child.size_allocate(&gtk::Allocation::new(0, y, width, h), -1);
        }
    }
}

glib::wrapper! {
    pub struct HoldLayout(ObjectSubclass<imp::HoldLayout>) @extends gtk::LayoutManager;
}

glib::wrapper! {
    pub struct RoomLayout(ObjectSubclass<imp::RoomLayout>) @extends gtk::LayoutManager;
}

/// The page's holder: one child, the page and whatever lies beside it.
pub struct PageHold {
    pub root: gtk::Box,
    layout: HoldLayout,
    /// Glides that have yet to land, by name; the page is released when none
    /// are left. A glide begun again before it landed is still one.
    gliding: RefCell<std::collections::HashSet<&'static str>>,
    released: RefCell<Vec<Box<dyn Fn()>>>,
}

impl PageHold {
    pub fn new(page: &impl IsA<gtk::Widget>) -> std::rc::Rc<PageHold> {
        let root = gtk::Box::new(gtk::Orientation::Horizontal, 0);
        root.add_css_class("page-hold");
        let layout: HoldLayout = glib::Object::new();
        root.set_layout_manager(Some(layout.clone()));
        root.set_overflow(gtk::Overflow::Hidden);
        root.set_hexpand(true);
        root.set_vexpand(true);
        root.append(page);
        std::rc::Rc::new(PageHold {
            root,
            layout,
            gliding: RefCell::new(Default::default()),
            released: RefCell::new(Vec::new()),
        })
    }

    /// The page's size now.
    pub fn page_size(&self) -> (i32, i32) {
        match self.root.first_child() {
            Some(c) => (c.width(), c.height()),
            None => (0, 0),
        }
    }

    /// A glide begins that will leave the page `to` in size: it is held at
    /// the larger of that and its size now until every glide begun has
    /// landed.
    pub fn glide(&self, name: &'static str, to: (i32, i32)) {
        let now = self.page_size();
        let held = match self.layout.imp().held.get() {
            Some(h) => union(h, union(now, to)),
            None => union(now, to),
        };
        self.gliding.borrow_mut().insert(name);
        if now.0 > 0 && now.1 > 0 {
            self.layout.imp().held.set(Some(held));
            self.root.queue_allocate();
        }
    }

    /// One glide landed; the last one gives the page its own size back.
    pub fn landed(&self, name: &'static str) {
        let mut gliding = self.gliding.borrow_mut();
        if !gliding.remove(name) || !gliding.is_empty() {
            return;
        }
        drop(gliding);
        {
            self.layout.imp().held.set(None);
            self.layout.imp().inset.set((0.0, 0.0));
            self.root.queue_allocate();
            for f in self.released.borrow().iter() {
                f();
            }
        }
    }

    pub fn held(&self) -> bool {
        self.layout.imp().held.get().is_some()
    }

    /// The page's leading and top edges pushed in by this much.
    pub fn set_inset(&self, start: f64, top: f64) {
        if self.layout.imp().inset.replace((start, top)) != (start, top) {
            self.root.queue_allocate();
        }
    }

    /// Told each time the page is given its own size back.
    pub fn when_released(&self, f: impl Fn() + 'static) {
        self.released.borrow_mut().push(Box::new(f));
    }
}

/// A strip whose room glides (see the module's note).
pub struct Room {
    pub root: gtk::Box,
    layout: RoomLayout,
}

impl Room {
    pub fn new(strip: &impl IsA<gtk::Widget>) -> Room {
        let root = gtk::Box::new(gtk::Orientation::Vertical, 0);
        root.add_css_class("strip-room");
        let layout: RoomLayout = glib::Object::new();
        root.set_layout_manager(Some(layout.clone()));
        root.set_overflow(gtk::Overflow::Hidden);
        root.append(strip);
        Room { root, layout }
    }

    /// Its room at this fraction of the strip's height; None: all of it, as
    /// at rest.
    pub fn set_fraction(&self, f: Option<f64>) {
        if self.layout.imp().fraction.replace(f) != f {
            self.root.queue_resize();
        }
    }

    pub fn fraction(&self) -> Option<f64> {
        self.layout.imp().fraction.get()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_free_page_takes_the_room_left_by_its_inset() {
        assert_eq!(page_rect(1000, 700, None, (0.0, 0.0)), (0, 0, 1000, 700));
        assert_eq!(
            page_rect(1000, 700, None, (120.4, 30.0)),
            (120, 30, 880, 670)
        );
    }

    #[test]
    fn a_held_page_keeps_its_size_wherever_its_edge_goes() {
        assert_eq!(
            page_rect(900, 650, Some((1040, 700)), (0.0, 26.0)),
            (0, 26, 1040, 700)
        );
    }

    #[test]
    fn held_at_the_larger_of_both_sizes() {
        // side to top: wider, shorter
        assert_eq!(union((800, 700), (1040, 648)), (1040, 700));
    }

    #[test]
    fn a_strip_half_way_shows_its_lower_half() {
        assert_eq!(room(52, 0.5), (26, -26));
        assert_eq!(room(52, 0.0), (0, -52));
        assert_eq!(room(52, 1.0), (52, 0));
        // a spring past the end doesn't give it more room than it has
        assert_eq!(room(52, 1.04), (52, 0));
    }

    #[test]
    fn an_overshooting_slide_keeps_the_inset_in_bounds() {
        assert_eq!(inset_at(240.0, 0.5), 120.0);
        assert_eq!(inset_at(240.0, 1.03), 240.0);
        assert_eq!(inset_at(240.0, -0.02), 0.0);
    }
}
