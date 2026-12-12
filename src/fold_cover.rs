//! Port of Fold.swift's `Browser.cover` and `Browser.drawn`: a page given
//! more room is drawn by WebKit at its old size until its web process has
//! laid it out again, and the rest of the view shows WebKit's own ground,
//! black or white, the column's width across. Folding the column away, the
//! page is given the room first and the column slides once the page has been
//! drawn at that size; what it has yet to draw is covered in the page's own
//! colour meanwhile.

use gtk::prelude::*;

/// The part of a page now `new` in size, once `old`, that WebKit has yet to
/// draw: past the old width, and below the old height. Its drawing keeps to
/// the top left corner (Fold.swift `undrawn`).
pub fn undrawn(old: (i32, i32), new: (i32, i32)) -> Vec<gtk::gdk::Rectangle> {
    let mut rects = Vec::new();
    if new.0 > old.0 {
        rects.push(gtk::gdk::Rectangle::new(old.0, 0, new.0 - old.0, new.1));
    }
    if new.1 > old.1 {
        rects.push(gtk::gdk::Rectangle::new(
            0,
            old.1,
            old.0.min(new.0),
            new.1 - old.1,
        ));
    }
    rects
}

/// The middle colour of a column of pixels in GDK's default memory format
/// (B, G, R, A, premultiplied), channel by channel: the page's ground at its
/// edge, whatever a link or a picture crosses it.
pub fn middle_colour(bgra: &[u8]) -> Option<gtk::gdk::RGBA> {
    let n = bgra.len() / 4;
    if n == 0 {
        return None;
    }
    let middle = |c: usize| {
        let mut v: Vec<u8> = bgra.chunks_exact(4).map(|p| p[c]).collect();
        v.sort_unstable();
        f32::from(v[n / 2]) / 255.0
    };
    let a = middle(3);
    if a <= 0.0 {
        return None;
    }
    Some(gtk::gdk::RGBA::new(
        (middle(2) / a).min(1.0),
        (middle(1) / a).min(1.0),
        (middle(0) / a).min(1.0),
        1.0,
    ))
}

/// The pages on screen beside the column: the one in front, and the rest of
/// its split (Fold.swift `shownPages`).
pub fn shown_pages(browser: &crate::browser::Browser) -> Vec<webkit6::WebView> {
    let Some(active) = browser.active() else {
        return Vec::new();
    };
    let tabs = match browser.active_split() {
        Some(pair) => pair.tabs.iter().filter_map(|id| browser.tab(id)).collect(),
        None => vec![active],
    };
    tabs.iter()
        .filter(|t| t.is_web() && !t.asleep() && !t.floating.get())
        .filter_map(|t| t.built())
        .filter(|v| v.is_mapped())
        .collect()
}

fn size(page: &webkit6::WebView) -> (i32, i32) {
    (page.width(), page.height())
}

/// The colour along the page's trailing edge as last drawn, a little in
/// from it so an overlay scroll bar isn't taken for the ground; WebKit's
/// own ground if it can't be read (Fold.swift: underPageBackgroundColor).
fn edge_colour(page: &webkit6::WebView) -> gtk::gdk::RGBA {
    use webkit6::prelude::WebViewExt;
    let fallback = page.background_color();
    let (w, h) = size(page);
    if w < 2 || h < 2 {
        return fallback;
    }
    let read = || -> Option<gtk::gdk::RGBA> {
        let renderer = page.native()?.renderer()?;
        let paintable = gtk::WidgetPaintable::new(Some(page));
        let snapshot = gtk::Snapshot::new();
        paintable.snapshot(&snapshot, f64::from(w), f64::from(h));
        let node = snapshot.to_node()?;
        let x = (w - 24).max(0) as f32;
        let texture =
            renderer.render_texture(node, Some(&gtk::graphene::Rect::new(x, 0.0, 1.0, h as f32)));
        let (tw, th) = (texture.width() as usize, texture.height() as usize);
        let mut bytes = vec![0u8; tw * th * 4];
        texture.download(&mut bytes, tw * 4);
        middle_colour(&bytes)
    };
    read().unwrap_or(fallback)
}

/// Each frame until one of `pages` is no longer `sizes`, then `then`; not
/// at all once `until` has passed with nothing changed.
fn when_resized(
    pages: Vec<webkit6::WebView>,
    sizes: Vec<(i32, i32)>,
    until: std::time::Duration,
    then: impl FnOnce(Vec<webkit6::WebView>, Vec<(i32, i32)>) + 'static,
) {
    let Some(first) = pages.first().cloned() else {
        return;
    };
    use std::{cell::RefCell, rc::Rc};
    let started = std::time::Instant::now();
    let then = Rc::new(RefCell::new(Some(then)));
    // Looked at once the frame's layout has run (Fold.swift covers as the
    // page's frame changes): a tick comes before layout, so a page grown in
    // this frame was painted bare once before its cover came, a bar of the
    // web view's own ground for a frame. GDK lays the frame out again when
    // the covers are added from here, so they are in the same paint.
    let check: Rc<dyn Fn() -> bool> = {
        let (pages, sizes, then) = (pages.clone(), sizes.clone(), then.clone());
        Rc::new(move || {
            if !pages.iter().zip(&sizes).any(|(p, s)| size(p) != *s) {
                return false;
            }
            if let Some(then) = then.borrow_mut().take() {
                then(pages.clone(), sizes.clone());
            }
            true
        })
    };
    let laid_out: Rc<RefCell<Option<(gtk::gdk::FrameClock, gtk::glib::SignalHandlerId)>>> =
        Rc::new(RefCell::new(None));
    if let Some(clock) = first.frame_clock() {
        let (check, laid_out_in) = (check.clone(), laid_out.clone());
        let id = clock.connect_layout(move |clock| {
            if check() {
                if let Some((_, id)) = laid_out_in.borrow_mut().take() {
                    clock.disconnect(id);
                }
            }
        });
        *laid_out.borrow_mut() = Some((clock, id));
    }
    first.add_tick_callback(move |_, _| {
        let done = then.borrow().is_none() || check() || started.elapsed() > until;
        if !done {
            return gtk::glib::ControlFlow::Continue;
        }
        if let Some((clock, id)) = laid_out.borrow_mut().take() {
            clock.disconnect(id);
        }
        gtk::glib::ControlFlow::Break
    });
}

/// `finish` once each of `pages` has put a frame on screen since now: two
/// animation frames of its own, asked of its web process, and one of ours
/// after them. WebKitGTK has no `_doAfterNextPresentationUpdate`; a page
/// that has run its second frame callback has laid itself out and drawn at
/// the size it was told before the question.
fn presented(pages: &[webkit6::WebView], finish: impl FnOnce() + 'static) {
    use webkit6::prelude::WebViewExt;
    let left = std::rc::Rc::new(std::cell::Cell::new(pages.len()));
    let finish = std::rc::Rc::new(std::cell::RefCell::new(Some(finish)));
    for page in pages {
        let (left, finish, page_ref) = (left.clone(), finish.clone(), page.clone());
        page.call_async_javascript_function(
            "return new Promise(r => requestAnimationFrame(() => requestAnimationFrame(() => r(1))));",
            None,
            Some(crate::web::WORLD),
            None,
            gtk::gio::Cancellable::NONE,
            move |_| {
                left.set(left.get().saturating_sub(1));
                if left.get() > 0 {
                    return;
                }
                let finish = finish.clone();
                page_ref.add_tick_callback(move |_, _| {
                    if let Some(f) = finish.borrow_mut().take() {
                        f();
                    }
                    gtk::glib::ControlFlow::Break
                });
            },
        );
    }
}

/// `done` once each of `pages` has its new size and WebKit has put it on
/// screen drawn at that size, or after `within` seconds, whichever is first
/// (Fold.swift `Browser.drawn`). Call it before the change that resizes
/// them.
pub fn drawn(pages: &[webkit6::WebView], within: f64, done: impl FnOnce() + 'static) {
    let finish = std::rc::Rc::new(std::cell::RefCell::new(Some(done)));
    let finish_now = {
        let finish = finish.clone();
        move || {
            if let Some(f) = finish.borrow_mut().take() {
                f();
            }
        }
    };
    let timed = finish_now.clone();
    gtk::glib::timeout_add_local_once(std::time::Duration::from_secs_f64(within), timed);
    let sizes = pages.iter().map(size).collect();
    when_resized(
        pages.to_vec(),
        sizes,
        std::time::Duration::from_secs_f64(within),
        move |pages, _| presented(&pages, finish_now),
    );
}

/// What each of `pages` grows into, once its size changes, covered in the
/// page's own colour until WebKit has drawn it at that size, or after a
/// second whatever happens (Fold.swift `Browser.cover`). Call it before the
/// change that resizes them. The covers lie in `over`, the window's overlay.
pub fn cover(over: &gtk::Overlay, pages: &[webkit6::WebView]) {
    if pages.is_empty() {
        return;
    }
    let sizes: Vec<(i32, i32)> = pages.iter().map(size).collect();
    let colours: Vec<gtk::gdk::RGBA> = pages.iter().map(edge_colour).collect();
    let over = over.clone();
    when_resized(
        pages.to_vec(),
        sizes,
        std::time::Duration::from_millis(250),
        move |pages, sizes| {
            let mut covers: Vec<gtk::Widget> = Vec::new();
            let mut grown = Vec::new();
            for ((page, old), colour) in pages.iter().zip(&sizes).zip(&colours) {
                let rects = undrawn(*old, size(page));
                if rects.is_empty() {
                    continue;
                }
                let Some(at) = page.compute_point(&over, &gtk::graphene::Point::zero()) else {
                    continue;
                };
                grown.push(page.clone());
                for rect in rects {
                    let piece = gtk::DrawingArea::new();
                    piece.add_css_class("fold-cover");
                    piece.set_can_target(false);
                    piece.set_halign(gtk::Align::Start);
                    piece.set_valign(gtk::Align::Start);
                    piece.set_margin_start(at.x().round() as i32 + rect.x());
                    piece.set_margin_top(at.y().round() as i32 + rect.y());
                    piece.set_size_request(rect.width(), rect.height());
                    let colour = *colour;
                    piece.set_draw_func(move |_, cr, w, h| {
                        cr.set_source_rgba(
                            colour.red().into(),
                            colour.green().into(),
                            colour.blue().into(),
                            1.0,
                        );
                        cr.rectangle(0.0, 0.0, w.into(), h.into());
                        let _ = cr.fill();
                    });
                    over.add_overlay(&piece);
                    covers.push(piece.upcast());
                }
            }
            if covers.is_empty() {
                return;
            }
            let gone = std::rc::Rc::new(std::cell::Cell::new(false));
            let remove = {
                let over = over.clone();
                move || {
                    if gone.replace(true) {
                        return;
                    }
                    for c in &covers {
                        over.remove_overlay(c);
                    }
                }
            };
            let late = remove.clone();
            gtk::glib::timeout_add_local_once(std::time::Duration::from_secs(1), late);
            presented(&grown, remove);
        },
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    fn r(x: i32, y: i32, w: i32, h: i32) -> gtk::gdk::Rectangle {
        gtk::gdk::Rectangle::new(x, y, w, h)
    }

    #[test]
    fn wider_page_is_undrawn_past_its_old_width() {
        assert_eq!(undrawn((800, 600), (1040, 600)), vec![r(800, 0, 240, 600)]);
    }

    #[test]
    fn taller_page_is_undrawn_below_its_old_height() {
        assert_eq!(undrawn((1000, 560), (1000, 600)), vec![r(0, 560, 1000, 40)]);
    }

    #[test]
    fn both_ways_the_strip_below_keeps_to_the_old_width() {
        assert_eq!(
            undrawn((800, 560), (1040, 600)),
            vec![r(800, 0, 240, 600), r(0, 560, 800, 40)]
        );
    }

    #[test]
    fn the_middle_colour_ignores_a_link_crossing_the_edge() {
        // white, white, blue, white, white (B, G, R, A)
        let mut px = Vec::new();
        for (b, g, r) in [
            (255, 255, 255),
            (255, 255, 255),
            (200, 80, 20),
            (255, 255, 255),
            (255, 255, 255),
        ] {
            px.extend([b, g, r, 255]);
        }
        assert_eq!(
            middle_colour(&px),
            Some(gtk::gdk::RGBA::new(1.0, 1.0, 1.0, 1.0))
        );
        assert_eq!(middle_colour(&[]), None);
    }

    #[test]
    fn a_page_that_shrank_has_nothing_undrawn() {
        assert!(undrawn((1040, 600), (800, 560)).is_empty());
    }
}
