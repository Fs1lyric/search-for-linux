//! Settings.swift's `Segmented`: a few words side by side on a wash, the
//! chosen one on a white that slides to the word you pick
//! (`matchedGeometryEffect(id: "chosen")` on `Motion.settle`).
//!
//! Upstream uses it for Settings › Tabs wear and for Welcome's two rows
//! (where things come from, what tabs wear). The control is often drawn
//! again the moment a word is picked (the page it sits on redraws), so the
//! white is a keyed `Chosen`: the new control's white starts where the old
//! one stood and slides from there, as SwiftUI's match across redraws does.

use gtk::prelude::*;
use std::rc::Rc;

/// The row of words. `key` names the control across redraws (one per
/// setting); `wide` shares the width out evenly, as upstream's `wide: true`.
/// `pick` is told the index of a word chosen, only when it changes.
pub fn segmented(
    key: &str,
    titles: &[String],
    on: usize,
    wide: bool,
    pick: impl Fn(usize) + 'static,
) -> gtk::Widget {
    let row = gtk::Box::new(gtk::Orientation::Horizontal, 2);
    row.add_css_class("seg-row");
    if wide {
        row.add_css_class("wide");
        row.set_homogeneous(true);
    }
    let white = crate::chosen::Chosen::keyed(&row, "seg-white", key);
    // The wash goes on the holder: the words are drawn over the white, so a
    // background on the row would hide it.
    white.holder.add_css_class("seg");
    white.holder.set_halign(if wide {
        gtk::Align::Fill
    } else {
        gtk::Align::Start
    });
    white.holder.set_valign(gtk::Align::Center);
    let pick = Rc::new(pick);
    let mut chosen: Option<gtk::Button> = None;
    for (i, title) in titles.iter().enumerate() {
        let b = gtk::Button::with_label(title);
        b.add_css_class("flat");
        b.set_hexpand(wide);
        if i == on {
            b.add_css_class("on");
            chosen = Some(b.clone());
        }
        let (w, pick) = (Rc::downgrade(&white), pick.clone());
        b.connect_clicked(move |b| {
            if b.has_css_class("on") {
                return;
            }
            if let Some(row) = b.parent() {
                let mut at = row.first_child();
                while let Some(x) = at {
                    x.remove_css_class("on");
                    at = x.next_sibling();
                }
            }
            b.add_css_class("on");
            if let Some(w) = w.upgrade() {
                w.at(b, crate::design::motion::settle_curve());
            }
            pick(i);
        });
        row.append(&b);
    }
    if let Some(b) = chosen {
        white.when_laid_out(&b, crate::design::motion::settle_curve());
    }
    white.holder.clone().upcast()
}

/// Upstream's numbers: a 2-point inset on the wash (radius 9), words 2
/// apart at 11.5, padded 10 along (4 when wide) and 5 up and down, the
/// chosen one medium and in the ink on the ground (radius 7, a 3-point
/// shadow at 0.08).
pub const CSS: &str = "
.seg { border-radius: 9px; background: @search_wash; }
.seg-row { padding: 2px; }
.seg-row button { padding: 5px 10px; min-height: 0; min-width: 0; font-size: 11.5px; color: @search_muted; background: none; border: none; box-shadow: none; border-radius: 7px; text-shadow: none; }
.seg-row.wide button { padding: 5px 4px; }
.seg-row button.on { color: @search_ink; font-weight: 500; }
.seg-white { background: @search_ground; border-radius: 7px; box-shadow: 0 1px 3px rgba(0,0,0,0.08); }
";

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;

    fn buttons(w: &gtk::Widget) -> Vec<gtk::Button> {
        let holder = w.clone().downcast::<gtk::Overlay>().unwrap();
        let row = holder.last_child().unwrap();
        let mut out = vec![];
        let mut at = row.first_child();
        while let Some(x) = at {
            out.push(x.clone().downcast::<gtk::Button>().unwrap());
            at = x.next_sibling();
        }
        out
    }

    #[test]
    fn a_word_picked_wears_on_alone_and_is_told_once() {
        crate::move_picked::tests::on_webkit(|| {
            let told = Rc::new(RefCell::new(vec![]));
            let t = told.clone();
            let titles: Vec<String> = ["Icons", "Letters", "Both"].map(String::from).to_vec();
            let w = segmented("test.seg", &titles, 0, false, move |i| {
                t.borrow_mut().push(i)
            });
            let b = buttons(&w);
            assert!(b[0].has_css_class("on"));
            b[2].emit_clicked();
            b[2].emit_clicked();
            let on: Vec<bool> = b.iter().map(|x| x.has_css_class("on")).collect();
            assert_eq!(on, vec![false, false, true]);
            assert_eq!(*told.borrow(), vec![2]);
        });
    }

    #[test]
    fn a_redrawn_control_starts_its_white_where_the_last_one_stood() {
        crate::chosen::remember("test.keyed", (40, 2));
        assert_eq!(crate::chosen::recalled("test.keyed"), Some((40, 2)));
        assert_eq!(crate::chosen::recalled("test.never"), None);
    }
}
