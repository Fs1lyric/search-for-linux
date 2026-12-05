//! Port of ThemesPage.swift: Settings › Themes — pick a family, then its
//! preset, then tune it. Every preview is the blank tab's own renderer
//! (home_theme::paint), drawn small, so a card shows exactly what the wall
//! will look like.
//!
//! Upstream draws it in SwiftUI inside the Settings row for `home.theme`;
//! here it is GTK widgets under that row in settings_panel.rs. Two pieces
//! differ because the toolkit does: SwiftUI's segmented Picker is a row of
//! linked toggle buttons (and, where the page is too narrow for the six
//! segments, a drop-down, by upstream's own 470-point rule), and SwiftUI's
//! ColorPicker is GTK's ColorDialogButton.

use crate::home_theme::{self, Family, GradientPreset, StickerPack, Theme, Tuning};
use crate::prefs;
use gtk::prelude::*;
use std::cell::RefCell;
use std::rc::Rc;

/// The preview card's size, as upstream has them.
const THUMB: (i32, i32) = (160, 100);
/// Below this the families go in a pop-up: the six segments (~488 pt) would
/// run off the card.
const SEGMENTS_FIT: i32 = 470;
/// Upstream's swatches, in order.
const SWATCHES: [&str; 6] = [
    "#E8DFD0", "#F3D9CF", "#D9E4D3", "#D3DFEA", "#E4D8EC", "#2B2B2E",
];

/// The whole page. `changed` is called whenever a choice is made, so the
/// panel around it can draw itself again.
pub fn view() -> gtk::Widget {
    let root = gtk::Box::new(gtk::Orientation::Vertical, 16);
    root.add_css_class("themes-page");
    root.set_hexpand(true);

    // The family on show. A family with nothing chosen yet (an image not
    // picked) can be on show without being on the wall.
    let family = Rc::new(RefCell::new(home_theme::theme().family()));
    // How wide the page is, for the picker and the grid (upstream measures
    // the preview, not the picker, whose segments would hold it wide).
    let width = Rc::new(std::cell::Cell::new(0));

    let mock = mock();
    root.append(&mock);

    let picker = gtk::Box::new(gtk::Orientation::Horizontal, 0);
    picker.set_halign(gtk::Align::Start);
    root.append(&picker);

    let rest = gtk::Box::new(gtk::Orientation::Vertical, 16);
    root.append(&rest);

    let draw: Rc<RefCell<Option<Rc<dyn Fn()>>>> = Rc::new(RefCell::new(None));
    let redraw = {
        let draw = draw.clone();
        move || {
            if let Some(d) = draw.borrow().clone() {
                d()
            }
        }
    };

    let paint: Rc<dyn Fn()> = {
        let (picker, rest, family, width, mock) = (
            picker.clone(),
            rest.clone(),
            family.clone(),
            width.clone(),
            mock.clone(),
        );
        let redraw = redraw.clone();
        Rc::new(move || {
            mock.queue_draw();
            while let Some(c) = picker.first_child() {
                picker.remove(&c);
            }
            while let Some(c) = rest.first_child() {
                rest.remove(&c);
            }
            picker.append(&families(*family.borrow(), width.get(), {
                let (family, redraw) = (family.clone(), redraw.clone());
                move |next| {
                    choose(next, &family);
                    redraw();
                }
            }));
            for piece in body(*family.borrow(), width.get(), redraw.clone()) {
                rest.append(&piece);
            }
        })
    };
    *draw.borrow_mut() = Some(paint.clone());
    paint();

    // The page's own width, as upstream reads the preview's.
    {
        let (width, redraw) = (width.clone(), redraw.clone());
        root.connect_map(move |r| {
            let now = r.width();
            if now > 0 && (now >= SEGMENTS_FIT) != (width.get() >= SEGMENTS_FIT) {
                width.set(now);
                redraw();
            } else {
                width.set(now);
            }
        });
    }
    {
        let (width, redraw) = (width.clone(), redraw);
        root.connect_width_request_notify(move |r| {
            let now = r.width();
            if now > 0 && (now >= SEGMENTS_FIT) != (width.get() >= SEGMENTS_FIT) {
                width.set(now);
                redraw();
            }
        });
    }
    root.upcast()
}

/// The family picked: upstream's `choose`. On the wall only once there is
/// something to put there.
fn choose(next: Family, family: &Rc<RefCell<Family>>) {
    *family.borrow_mut() = next;
    match next {
        Family::Off => home_theme::set_theme(Theme::Off),
        Family::Image => {
            if home_theme::load(prefs::with(|p| p.home_theme_image()).as_deref()).is_some() {
                home_theme::set_theme(Theme::Custom);
            }
        }
        _ => {
            if home_theme::theme().family() != next {
                home_theme::set_theme(next.first());
            }
        }
    }
}

/// The families, as six segments where they fit and a pop-up where they
/// don't.
fn families(now: Family, width: i32, pick: impl Fn(Family) + 'static) -> gtk::Widget {
    let pick = Rc::new(pick);
    if width == 0 || width >= SEGMENTS_FIT {
        let row = gtk::Box::new(gtk::Orientation::Horizontal, 0);
        row.add_css_class("linked");
        row.add_css_class("segmented");
        let mut first: Option<gtk::ToggleButton> = None;
        for f in Family::ALL.iter().copied() {
            let b = gtk::ToggleButton::with_label(f.title());
            b.set_active(f == now);
            if let Some(head) = &first {
                b.set_group(Some(head));
                b.set_active(f == now);
            } else {
                first = Some(b.clone());
            }
            let pick = pick.clone();
            b.connect_toggled(move |b| {
                if b.is_active() && f != now {
                    pick(f)
                }
            });
            row.append(&b);
        }
        return row.upcast();
    }
    let list = gtk::StringList::new(&[]);
    let mut picked = 0u32;
    for (i, f) in Family::ALL.iter().enumerate() {
        list.append(f.title());
        if *f == now {
            picked = i as u32;
        }
    }
    let menu = gtk::DropDown::new(Some(list), gtk::Expression::NONE);
    menu.set_selected(picked);
    menu.connect_selected_notify(move |m| {
        if let Some(f) = Family::ALL.get(m.selected() as usize).copied()
            && f != now
        {
            pick(f)
        }
    });
    menu.upcast()
}

/// What goes under the picker for the family on show, and the shuffle tick
/// and sliders after it.
fn body(family: Family, width: i32, redraw: impl Fn() + Clone + 'static) -> Vec<gtk::Widget> {
    let mut out: Vec<gtk::Widget> = vec![];
    match family {
        Family::Off => {
            let l = crate::plate::foot_text("The blank tab stays plain.", false);
            l.set_xalign(0.0);
            out.push(l.upcast());
        }
        Family::Wall => {
            let cards: Vec<gtk::Widget> = Theme::WALLS
                .iter()
                .copied()
                .map(|theme| {
                    let on = home_theme::theme() == theme;
                    let again = redraw.clone();
                    card(theme.title(), on, preview(theme, None), move || {
                        home_theme::set_theme(theme);
                        again();
                    })
                })
                .collect();
            out.push(grid(cards, width));
        }
        Family::Stickers => {
            let cards: Vec<gtk::Widget> = StickerPack::ALL
                .iter()
                .copied()
                .map(|pack| {
                    let mut t = home_theme::tuning();
                    t.pack = pack;
                    let on =
                        home_theme::theme() == Theme::Stickers && home_theme::tuning().pack == pack;
                    let again = redraw.clone();
                    card(
                        pack.title(),
                        on,
                        preview(Theme::Stickers, Some(t.clone())),
                        move || {
                            let mut now = home_theme::tuning();
                            now.pack = pack;
                            home_theme::set_tuning(&now);
                            home_theme::set_theme(Theme::Stickers);
                            again();
                        },
                    )
                })
                .collect();
            out.push(grid(cards, width));
        }
        Family::Solid => out.push(solid(redraw.clone())),
        Family::Gradient => out.push(gradient(width, redraw.clone())),
        Family::Image => out.push(image(redraw.clone())),
    }

    if family == Family::Wall || family == Family::Stickers {
        let tick = gtk::CheckButton::with_label("Shuffle: a different one each day");
        tick.set_active(prefs::with(|p| p.home_shuffle()));
        tick.connect_toggled(move |t| prefs::with(|p| p.set_home_shuffle(t.is_active())));
        out.push(tick.upcast());
    }

    let has_picture = home_theme::load(prefs::with(|p| p.home_theme_image()).as_deref()).is_some();
    if family != Family::Off && (family != Family::Image || has_picture) {
        out.push(sliders(redraw));
    }
    out
}

// MARK: - the live preview

/// The window in small: the tabs where yours are, the address field in the
/// middle, and the chosen theme behind it. The blank tab's own renderer, so
/// it changes when a theme is picked or a slider let go.
fn mock() -> gtk::Widget {
    let area = gtk::DrawingArea::new();
    area.add_css_class("themes-mock");
    area.set_content_height(300);
    area.set_hexpand(true);
    area.set_halign(gtk::Align::Fill);
    area.set_size_request(-1, 300);
    area.set_draw_func(|_, cr, w, h| {
        let (w, h) = (w.min(480) as f64, h as f64);
        if w < 2.0 || h < 2.0 {
            return;
        }
        let dark = crate::style::dark();
        let ground = home_theme::ground(dark);
        let _ = cr.save();
        rounded_path(cr, 0.0, 0.0, w, h, 12.0);
        cr.clip();
        cr.set_source_rgb(ground.0, ground.1, ground.2);
        let _ = cr.paint();
        let theme = home_theme::theme();
        if theme != Theme::Off {
            let t = home_theme::tuning();
            let shuffle = prefs::with(|p| p.home_shuffle());
            let (theme, t) = home_theme::today(theme, &t, shuffle, false);
            if theme == Theme::Custom {
                if let Some(picture) =
                    home_theme::load(prefs::with(|p| p.home_theme_image()).as_deref())
                {
                    draw_filling(cr, &picture, w, h);
                    home_theme::set(cr, (ground.0, ground.1, ground.2, 1.0 - t.intensity));
                    let _ = cr.paint();
                }
            } else {
                home_theme::paint(theme, &t, cr, w, h, dark);
            }
        }
        // The tabs, where yours are.
        let side = prefs::with(|p| p.sidebar());
        let right = prefs::with(|p| p.side_position()) == prefs::SidebarPosition::Right;
        let bar = if dark { 1.0 } else { 0.0 };
        home_theme::set(cr, (ground.0, ground.1, ground.2, 0.55));
        if side {
            cr.rectangle(if right { w - 70.0 } else { 0.0 }, 0.0, 70.0, h);
            let _ = cr.fill();
            for i in 0..4 {
                home_theme::set(cr, (bar, bar, bar, 0.35));
                let x = if right { w - 60.0 } else { 10.0 };
                rounded_path(cr, x, 10.0 + i as f64 * 14.0, 50.0, 8.0, 3.0);
                let _ = cr.fill();
            }
        } else {
            cr.rectangle(0.0, 0.0, w, 26.0);
            let _ = cr.fill();
            for i in 0..4 {
                home_theme::set(cr, (bar, bar, bar, 0.35));
                rounded_path(cr, 10.0 + i as f64 * 62.0, 8.0, 56.0, 10.0, 3.0);
                let _ = cr.fill();
            }
        }
        // The address field in the middle.
        let (fw, fh) = (220.0, 30.0);
        let (fx, fy) = ((w - fw) / 2.0, (h - fh) / 2.0);
        cr.set_source_rgb(ground.0, ground.1, ground.2);
        rounded_path(cr, fx, fy, fw, fh, 9.0);
        let _ = cr.fill_preserve();
        home_theme::set(cr, (bar, bar, bar, 0.12));
        cr.set_line_width(1.0);
        let _ = cr.stroke();
        home_theme::set(cr, (bar, bar, bar, 0.45));
        cr.select_font_face("sans", cairo::FontSlant::Normal, cairo::FontWeight::Normal);
        cr.set_font_size(11.0);
        let words = "Search or enter address";
        let room = cr.text_extents(words).map(|e| e.width()).unwrap_or(120.0);
        cr.move_to(fx + (fw - room) / 2.0, fy + fh / 2.0 + 4.0);
        let _ = cr.show_text(words);
        let _ = cr.restore();
        // The hairline around it.
        home_theme::set(cr, (bar, bar, bar, 0.12));
        cr.set_line_width(1.0);
        rounded_path(cr, 0.5, 0.5, w - 1.0, h - 1.0, 12.0);
        let _ = cr.stroke();
    });
    // Drawn again when the look or any of the knobs changes.
    let a = area.clone();
    prefs::watch(move |key| {
        if key.starts_with("home.") || key == "look" || key.starts_with("sidebar") {
            a.queue_draw();
        }
    });
    area.upcast()
}

fn rounded_path(cr: &cairo::Context, x: f64, y: f64, w: f64, h: f64, r: f64) {
    let r = r.min(w / 2.0).min(h / 2.0);
    cr.new_sub_path();
    cr.arc(x + w - r, y + r, r, -std::f64::consts::FRAC_PI_2, 0.0);
    cr.arc(x + w - r, y + h - r, r, 0.0, std::f64::consts::FRAC_PI_2);
    cr.arc(
        x + r,
        y + h - r,
        r,
        std::f64::consts::FRAC_PI_2,
        std::f64::consts::PI,
    );
    cr.arc(
        x + r,
        y + r,
        r,
        std::f64::consts::PI,
        1.5 * std::f64::consts::PI,
    );
    cr.close_path();
}

fn draw_filling(cr: &cairo::Context, picture: &gtk::gdk_pixbuf::Pixbuf, w: f64, h: f64) {
    let (pw, ph) = (picture.width() as f64, picture.height() as f64);
    if pw < 1.0 || ph < 1.0 {
        return;
    }
    let k = (w / pw).max(h / ph);
    let _ = cr.save();
    cr.rectangle(0.0, 0.0, w, h);
    cr.clip();
    cr.translate((w - pw * k) / 2.0, (h - ph * k) / 2.0);
    cr.scale(k, k);
    use gtk::gdk::prelude::GdkCairoContextExt;
    cr.set_source_pixbuf(picture, 0.0, 0.0);
    let _ = cr.paint();
    let _ = cr.restore();
}

/// A theme drawn small for a card.
fn preview(theme: Theme, tuning: Option<Tuning>) -> gtk::Widget {
    let t = tuning.unwrap_or_else(home_theme::tuning);
    let dark = crate::style::dark();
    let picture = gtk::Picture::new();
    picture.set_size_request(THUMB.0, THUMB.1);
    picture.set_content_fit(gtk::ContentFit::Cover);
    if let Some(png) = home_theme::thumbnail_png(theme, &t, THUMB.0 * 2, THUMB.1 * 2, dark)
        && let Ok(texture) = gtk::gdk::Texture::from_bytes(&gtk::glib::Bytes::from_owned(png))
    {
        picture.set_paintable(Some(&texture));
    }
    picture.add_css_class("theme-thumb");
    picture.upcast()
}

/// One card: the preview, a ring around it while it is the chosen one, and
/// its name under.
fn card(title: &str, on: bool, preview: gtk::Widget, act: impl Fn() + 'static) -> gtk::Widget {
    let column = gtk::Box::new(gtk::Orientation::Vertical, 6);
    // Upstream rings the preview, with the name below it outside the ring.
    let ring = gtk::Box::new(gtk::Orientation::Vertical, 0);
    ring.add_css_class("theme-ring");
    ring.set_halign(gtk::Align::Center);
    ring.append(&preview);
    column.append(&ring);
    let name = gtk::Label::new(Some(title));
    name.add_css_class("theme-card-name");
    column.append(&name);
    let button = gtk::Button::new();
    button.set_child(Some(&column));
    button.add_css_class("theme-card");
    button.add_css_class("flat");
    if on {
        ring.add_css_class("on");
        name.add_css_class("on");
    }
    button.set_tooltip_text(Some(title));
    button.connect_clicked(move |_| act());
    button.upcast()
}

/// Three across where there is room, as many as fit where there isn't.
fn grid(cards: Vec<gtk::Widget>, width: i32) -> gtk::Widget {
    let flow = gtk::FlowBox::new();
    flow.set_selection_mode(gtk::SelectionMode::None);
    flow.set_homogeneous(true);
    flow.set_row_spacing(14);
    flow.set_column_spacing(14);
    flow.set_min_children_per_line(1);
    flow.set_max_children_per_line(if width == 0 || width >= SEGMENTS_FIT {
        3
    } else {
        2
    });
    flow.set_halign(gtk::Align::Start);
    for c in cards {
        flow.append(&c);
    }
    flow.upcast()
}

// MARK: - families

fn solid(redraw: impl Fn() + Clone + 'static) -> gtk::Widget {
    let row = gtk::Box::new(gtk::Orientation::Horizontal, 10);
    for hex in SWATCHES {
        let t = home_theme::tuning();
        let on = t.solid.eq_ignore_ascii_case(hex) && home_theme::theme() == Theme::Solid;
        let dot = gtk::DrawingArea::new();
        dot.set_content_width(24);
        dot.set_content_height(24);
        let colour = home_theme::channels(hex);
        dot.set_draw_func(move |_, cr, w, h| {
            let r = (w.min(h) as f64) / 2.0;
            cr.arc(
                w as f64 / 2.0,
                h as f64 / 2.0,
                r - 1.0,
                0.0,
                std::f64::consts::TAU,
            );
            cr.set_source_rgb(colour.0, colour.1, colour.2);
            let _ = cr.fill_preserve();
            if on {
                cr.set_source_rgba(0.0, 0.0, 0.0, 0.85);
            } else {
                cr.set_source_rgba(0.5, 0.5, 0.5, 0.4);
            }
            cr.set_line_width(1.5);
            let _ = cr.stroke();
        });
        let button = gtk::Button::new();
        button.add_css_class("flat");
        button.add_css_class("swatch");
        button.set_child(Some(&dot));
        button.set_tooltip_text(Some(&format!("Colour {hex}")));
        let again = redraw.clone();
        button.connect_clicked(move |_| {
            let mut now = home_theme::tuning();
            now.solid = hex.to_string();
            home_theme::set_tuning(&now);
            home_theme::set_theme(Theme::Solid);
            again();
        });
        row.append(&button);
    }
    let again = redraw.clone();
    row.append(&colour_button(
        "Colour",
        &home_theme::tuning().solid,
        move |hex| {
            let mut now = home_theme::tuning();
            now.solid = hex;
            home_theme::set_tuning(&now);
            home_theme::set_theme(Theme::Solid);
            again();
        },
    ));
    row.upcast()
}

fn gradient(width: i32, redraw: impl Fn() + Clone + 'static) -> gtk::Widget {
    let column = gtk::Box::new(gtk::Orientation::Vertical, 12);
    let cards: Vec<gtk::Widget> = GradientPreset::ALL
        .iter()
        .copied()
        .map(|preset| {
            let (a, b, angle) = preset.colours();
            let mut t = home_theme::tuning();
            t.gradient_a = a.into();
            t.gradient_b = b.into();
            t.angle = angle;
            let now = home_theme::tuning();
            let on = home_theme::theme() == Theme::Gradient
                && now.gradient_a.eq_ignore_ascii_case(a)
                && now.gradient_b.eq_ignore_ascii_case(b);
            let again = redraw.clone();
            card(
                preset.title(),
                on,
                preview(Theme::Gradient, Some(t)),
                move || {
                    let mut now = home_theme::tuning();
                    now.gradient_a = a.into();
                    now.gradient_b = b.into();
                    now.angle = angle;
                    home_theme::set_tuning(&now);
                    home_theme::set_theme(Theme::Gradient);
                    again();
                },
            )
        })
        .collect();
    column.append(&grid(cards, width));

    let row = gtk::Box::new(gtk::Orientation::Horizontal, 16);
    let again = redraw.clone();
    row.append(&colour_button(
        "From",
        &home_theme::tuning().gradient_a,
        move |hex| {
            let mut now = home_theme::tuning();
            now.gradient_a = hex;
            home_theme::set_tuning(&now);
            home_theme::set_theme(Theme::Gradient);
            again();
        },
    ));
    let again = redraw.clone();
    row.append(&colour_button(
        "To",
        &home_theme::tuning().gradient_b,
        move |hex| {
            let mut now = home_theme::tuning();
            now.gradient_b = hex;
            home_theme::set_tuning(&now);
            home_theme::set_theme(Theme::Gradient);
            again();
        },
    ));
    column.append(&row);

    let again = redraw;
    column.append(&slider(
        "Angle",
        home_theme::tuning().angle,
        0.0,
        360.0,
        "°",
        move |v| {
            let mut now = home_theme::tuning();
            now.angle = v;
            home_theme::set_tuning(&now);
            home_theme::set_theme(Theme::Gradient);
            again();
        },
    ));
    column.upcast()
}

fn image(redraw: impl Fn() + Clone + 'static) -> gtk::Widget {
    let row = gtk::Box::new(gtk::Orientation::Horizontal, 16);
    row.set_valign(gtk::Align::Start);
    let kept = prefs::with(|p| p.home_theme_image());
    let shown: gtk::Widget = match home_theme::load(kept.as_deref()) {
        Some(picture) => {
            let p = gtk::Picture::for_pixbuf(&picture);
            p.set_content_fit(gtk::ContentFit::Cover);
            p.set_size_request(176, 114);
            p.add_css_class("theme-thumb");
            p.upcast()
        }
        None => {
            let empty = gtk::Label::new(Some("No picture"));
            empty.add_css_class("theme-thumb");
            empty.add_css_class("empty");
            empty.set_size_request(176, 114);
            empty.upcast()
        }
    };
    row.append(&shown);

    let column = gtk::Box::new(gtk::Orientation::Vertical, 8);
    let again = redraw.clone();
    let pick = crate::plate::pill("Choose Image…", false, move || {
        // Cancelled, or not copied: what was there stays.
        let again = again.clone();
        let parent = crate::windows::all()
            .first()
            .map(|w| w.window.clone().upcast::<gtk::Window>());
        home_theme::choose(parent.as_ref(), move |kept| {
            let old = prefs::with(|p| p.home_theme_image());
            prefs::with(|p| p.set_home_theme_image(Some(&kept)));
            if old.as_deref() != Some(kept.as_str()) {
                home_theme::forget(old.as_deref());
            }
            home_theme::set_theme(Theme::Custom);
            again();
        });
    });
    column.append(&pick);
    if kept.is_some() {
        let again = redraw.clone();
        column.append(&crate::plate::pill("Remove", false, move || {
            let old = prefs::with(|p| p.home_theme_image());
            home_theme::forget(old.as_deref());
            prefs::with(|p| p.set_home_theme_image(None));
            if home_theme::theme() == Theme::Custom {
                home_theme::set_theme(Theme::Off);
            }
            again();
        }));
    }
    let note = crate::plate::foot_text("A copy is kept inside Search.", true);
    note.set_xalign(0.0);
    column.append(&note);
    row.append(&column);
    row.upcast()
}

/// SwiftUI's ColorPicker, which GTK has as a colour button and its dialog.
fn colour_button(title: &str, hex: &str, then: impl Fn(String) + 'static) -> gtk::Widget {
    let row = gtk::Box::new(gtk::Orientation::Horizontal, 8);
    let name = gtk::Label::new(Some(title));
    name.add_css_class("theme-knob");
    row.append(&name);
    let (r, g, b) = home_theme::channels(hex);
    let button = gtk::ColorDialogButton::new(Some(gtk::ColorDialog::new()));
    button.set_rgba(&gtk::gdk::RGBA::new(r as f32, g as f32, b as f32, 1.0));
    button.set_valign(gtk::Align::Center);
    button.connect_rgba_notify(move |b| {
        let c = b.rgba();
        then(home_theme::hex((
            c.red() as f64,
            c.green() as f64,
            c.blue() as f64,
        )));
    });
    row.append(&button);
    row.upcast()
}

// MARK: - tuning

fn sliders(redraw: impl Fn() + Clone + 'static) -> gtk::Widget {
    let column = gtk::Box::new(gtk::Orientation::Vertical, 8);
    let again = redraw.clone();
    column.append(&slider(
        "Intensity",
        home_theme::tuning().intensity * 100.0,
        0.0,
        100.0,
        "%",
        move |v| {
            let mut now = home_theme::tuning();
            now.intensity = v / 100.0;
            home_theme::set_tuning(&now);
            again();
        },
    ));
    if home_theme::theme() == Theme::Stickers {
        let again = redraw.clone();
        column.append(&slider(
            "Density",
            home_theme::tuning().density * 100.0,
            0.0,
            100.0,
            "%",
            move |v| {
                let mut now = home_theme::tuning();
                now.density = v / 100.0;
                home_theme::set_tuning(&now);
                again();
            },
        ));
        let again = redraw;
        column.append(&slider(
            "Scale",
            home_theme::tuning().scale * 100.0,
            0.0,
            100.0,
            "%",
            move |v| {
                let mut now = home_theme::tuning();
                now.scale = v / 100.0;
                home_theme::set_tuning(&now);
                again();
            },
        ));
    }
    column.upcast()
}

/// Upstream's ThemeSlider: let go before it is applied, since dragging it
/// would draw the whole background again at every step. GTK has no
/// "editing ended", so the press is watched: the number under the hand
/// follows the drag, and the value is taken when the button comes up (and
/// at once from the keyboard, which has no drag).
fn slider(
    title: &str,
    value: f64,
    from: f64,
    to: f64,
    unit: &str,
    commit: impl Fn(f64) + 'static,
) -> gtk::Widget {
    let row = gtk::Box::new(gtk::Orientation::Horizontal, 10);
    let name = gtk::Label::new(Some(title));
    name.add_css_class("theme-knob");
    name.set_xalign(0.0);
    name.set_size_request(64, -1);
    row.append(&name);

    let scale = gtk::Scale::with_range(gtk::Orientation::Horizontal, from, to, 1.0);
    scale.set_value(value);
    scale.set_draw_value(false);
    scale.set_hexpand(true);
    row.append(&scale);

    let unit = unit.to_string();
    let said = gtk::Label::new(Some(&format!("{}{unit}", value.round() as i64)));
    said.add_css_class("theme-knob");
    said.set_xalign(1.0);
    said.set_size_request(40, -1);
    row.append(&said);

    let held = Rc::new(std::cell::Cell::new(false));
    {
        let (said, unit) = (said.clone(), unit.clone());
        scale.connect_value_changed(move |s| {
            said.set_text(&format!("{}{unit}", s.value().round() as i64));
        });
    }
    let commit = Rc::new(commit);
    {
        let (held, commit) = (held.clone(), commit.clone());
        let press = gtk::GestureClick::new();
        press.set_button(0);
        press.connect_pressed(|_, _, _, _| {});
        let h = held.clone();
        press.connect_begin(move |_, _| h.set(true));
        let s = scale.clone();
        press.connect_end(move |_, _| {
            held.set(false);
            commit(s.value());
        });
        scale.add_controller(press);
    }
    {
        let held = held.clone();
        scale.connect_value_changed(move |s| {
            // From the keyboard, or a click on the trough: taken at once.
            if !held.get() {
                commit(s.value());
            }
        });
    }
    row.upcast()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Upstream's `choose`: Off clears the wall, a family with something to
    /// show puts its first theme up, and Image waits for a picture.
    #[test]
    fn choosing_a_family_puts_its_first_theme_up() {
        let family = Rc::new(RefCell::new(Family::Off));
        for f in [
            Family::Wall,
            Family::Stickers,
            Family::Solid,
            Family::Gradient,
        ] {
            choose(f, &family);
            assert_eq!(*family.borrow(), f);
            assert_eq!(home_theme::theme(), f.first());
            // Chosen again, what is already up stays up.
            choose(f, &family);
            assert_eq!(home_theme::theme(), f.first());
        }
        // No picture picked: Image is on show without being on the wall.
        let was = home_theme::theme();
        choose(Family::Image, &family);
        assert_eq!(*family.borrow(), Family::Image);
        if home_theme::load(prefs::with(|p| p.home_theme_image()).as_deref()).is_none() {
            assert_eq!(home_theme::theme(), was);
        }
        choose(Family::Off, &family);
        assert_eq!(home_theme::theme(), Theme::Off);
    }
}
