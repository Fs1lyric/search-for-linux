//! Port of Snap.swift (SnapGeometry, the layer's script, Browser's
//! toggleSnap/stopSnapping/snap): Capture… — a picture of part of the page,
//! as Arc's Capture takes one.
//!
//! One light layer over the page (upstream's script, verbatim) and three
//! ways out of it: drag across an area, click an element, or press Whole
//! Page. Escape, or the command again, and nothing is taken. The picture
//! goes on the clipboard and into the downloads folder as a PNG (only the
//! clipboard with Copy captures only on).
//!
//! WebKit differences: upstream draws a whole page from the PDF WebKit
//! makes of it, because takeSnapshot leaves what is off screen white;
//! WebKitGTK's own snapshot takes a `FullDocument` region, which is the
//! whole page already, so `draw(pdf:)` isn't ported and `raster` says how
//! big that picture may be. A private tab's copy can't be marked transient:
//! Wayland's clipboard has no equal of org.nspasteboard.TransientType.

use crate::browser::BrowserRef;
use crate::tab::TabRef;
use gtk::prelude::*;
use webkit6::prelude::*;

const SCRIPT: &str = include_str!("../assets/js/Snap.script.js");

/// The tallest picture taken, in points: past it, a page that keeps loading
/// more as it is scrolled has no end.
pub const TALLEST: f64 = 30_000.0;
/// The most pixels a picture may have, about 256 MB as WebKit draws it.
pub const BUDGET: f64 = 64_000_000.0;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Rect {
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
}

impl Rect {
    pub fn new(x: f64, y: f64, w: f64, h: f64) -> Rect {
        Rect { x, y, w, h }
    }

    fn zero() -> Rect {
        Rect::new(0.0, 0.0, 0.0, 0.0)
    }

    /// CGRect.intersection: none when they don't meet.
    fn meeting(&self, other: &Rect) -> Option<Rect> {
        let x = self.x.max(other.x);
        let y = self.y.max(other.y);
        let right = (self.x + self.w).min(other.x + other.w);
        let bottom = (self.y + self.h).min(other.y + other.h);
        (right > x && bottom > y).then(|| Rect::new(x, y, right - x, bottom - y))
    }

    /// CGRect.integral: the smallest whole-point rectangle holding it.
    fn integral(&self) -> Rect {
        let x = self.x.floor();
        let y = self.y.floor();
        Rect::new(
            x,
            y,
            (self.x + self.w).ceil() - x,
            (self.y + self.h).ceil() - y,
        )
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Area,
    Element,
    Page,
}

impl Kind {
    fn of(name: &str) -> Option<Kind> {
        match name {
            "area" => Some(Kind::Area),
            "element" => Some(Kind::Element),
            "page" => Some(Kind::Page),
            _ => None,
        }
    }

    pub fn said(&self) -> &'static str {
        match self {
            Kind::Area => "area",
            Kind::Element => "element",
            Kind::Page => "page",
        }
    }
}

/// What the layer in the page answers with.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Choice {
    pub kind: Kind,
    /// Where it is in the page's viewport, in CSS pixels. Unused for a
    /// whole page, which is `document` from its top-left corner.
    pub rect: Rect,
    /// How far the page is scrolled.
    pub scroll: (f64, f64),
    /// The page's full size.
    pub document: (f64, f64),
    /// Where the visual viewport sits in the layout one, and its scale.
    pub offset: (f64, f64),
    pub scale: f64,
}

impl Choice {
    pub fn new(kind: Kind) -> Choice {
        Choice {
            kind,
            rect: Rect::zero(),
            scroll: (0.0, 0.0),
            document: (0.0, 0.0),
            offset: (0.0, 0.0),
            scale: 1.0,
        }
    }

    /// As the page posts it. None for anything else, a cancel included.
    pub fn read(value: Option<&serde_json::Value>) -> Option<Choice> {
        let found = value?.as_object()?;
        let kind = Kind::of(found.get("kind")?.as_str()?)?;
        let number = |key: &str| found.get(key).and_then(|v| v.as_f64()).unwrap_or(0.0);
        let scale = number("vs");
        Some(Choice {
            kind,
            rect: Rect::new(number("x"), number("y"), number("w"), number("h")),
            scroll: (number("sx"), number("sy")),
            document: (number("dw"), number("dh")),
            offset: (number("vx"), number("vy")),
            scale: if scale > 0.0 { scale } else { 1.0 },
        })
    }
}

/// What to ask WebKit for.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Plan {
    /// In the web view's points, from its top-left corner. Off the visible
    /// part where the page goes on: WebKit paints that too.
    pub rect: Rect,
    /// The picture's width in points, when it isn't `rect`'s: a whole page
    /// at its own size whatever the pinch zoom, or a picture too big to
    /// hold made smaller.
    pub width: Option<f64>,
    /// A page taller than `TALLEST` points: its top only.
    pub cropped: bool,
}

/// The page, from its top-left corner, in the viewport's CSS pixels.
pub fn page(choice: &Choice) -> Rect {
    Rect::new(
        -choice.scroll.0,
        -choice.scroll.1,
        choice.document.0,
        choice.document.1,
    )
}

/// CSS pixels in the viewport to the web view's points: the pinch zoom
/// moves and scales the visual viewport, and page zoom (⌘+) makes each CSS
/// pixel bigger.
pub fn view(css: &Rect, choice: &Choice, zoom: f64) -> Rect {
    let factor = choice.scale * zoom;
    Rect::new(
        (css.x - choice.offset.0) * factor,
        (css.y - choice.offset.1) * factor,
        css.w * factor,
        css.h * factor,
    )
}

/// None when there is nothing there to take: a click on nothing, an area
/// dragged off the page.
pub fn plan(choice: &Choice, zoom: f64, backing: f64) -> Option<Plan> {
    plan_within(choice, zoom, backing, TALLEST, BUDGET)
}

pub fn plan_within(
    choice: &Choice,
    zoom: f64,
    backing: f64,
    tallest: f64,
    budget: f64,
) -> Option<Plan> {
    let page = page(choice);
    // A page that says it has no size is its viewport.
    let bounds = if page.w > 0.0 && page.h > 0.0 {
        page
    } else {
        choice.rect
    };
    let css = if choice.kind == Kind::Page {
        Some(bounds)
    } else {
        choice.rect.meeting(&bounds)
    };
    let css = css.filter(|c| c.w >= 2.0 && c.h >= 2.0)?;
    let mut rect = view(&css, choice, zoom).integral();
    if rect.w < 2.0 || rect.h < 2.0 {
        return None;
    }

    // Its size with no pinch zoom: a whole page is taken at that, a part as
    // you see it.
    let pinch = choice.scale.max(0.01);
    let mut cropped = false;
    if rect.h / pinch > tallest {
        rect.h = (tallest * pinch).floor();
        cropped = true;
    }
    let mut width = if choice.kind == Kind::Page {
        (rect.w / pinch).round()
    } else {
        rect.w
    };
    let height = width / rect.w * rect.h;
    let pixels = width * height * backing * backing;
    if pixels > budget {
        width = (width * (budget / pixels).sqrt()).floor();
    }
    Some(Plan {
        rect,
        width: (width != rect.w).then(|| width.max(1.0)),
        cropped,
    })
}

/// A whole page: how big to draw it. `size` is the part drawn, in points,
/// from the page's top: all of it, or `TALLEST` of it. `scale` is pixels a
/// point: the screen's, or less for a picture past `BUDGET`. None for a
/// page with no size.
pub fn raster(page: (f64, f64), backing: f64) -> Option<((f64, f64), f64, bool)> {
    raster_within(page, backing, TALLEST, BUDGET)
}

pub fn raster_within(
    page: (f64, f64),
    backing: f64,
    tallest: f64,
    budget: f64,
) -> Option<((f64, f64), f64, bool)> {
    if page.0 < 2.0 || page.1 < 2.0 {
        return None;
    }
    let size = (page.0.floor(), page.1.min(tallest).floor());
    let mut scale = backing;
    let pixels = size.0 * size.1 * scale * scale;
    if pixels > budget {
        scale = (budget / (size.0 * size.1)).sqrt();
    }
    Some((size, scale, page.1 > tallest))
}

/// "Capture 2026-11-17 at 14.03.22.png": a time (in seconds since 1970, as
/// upstream's Date is), as the desktop names its own screenshots, and not
/// the site, which a private tab's would give away in the Downloads folder.
pub fn file_name(at: f64) -> String {
    let when = gtk::glib::DateTime::from_unix_local(at as i64)
        .and_then(|d| d.format("%Y-%m-%d at %H.%M.%S"))
        .map(|s| s.to_string())
        .unwrap_or_default();
    format!("Capture {when}.png")
}

/// Where a capture is saved in `folder`: nowhere with Copy captures only
/// on, when the clipboard is all it goes to.
pub fn file(copy_only: bool, folder: &std::path::Path, at: f64) -> Option<std::path::PathBuf> {
    (!copy_only).then(|| crate::fetching::free_name(folder, &file_name(at)))
}

/// Now, in seconds since 1970: session::now() counts from upstream's own
/// reference date, which would name a capture 1995.
fn unix_now() -> f64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs_f64())
        .unwrap_or(0.0)
}

/// The accent colour the layer outlines with, as "r, g, b". GTK names no
/// system accent a plain app can read (libadwaita's is its own), so this is
/// the colour upstream's script falls back to.
pub fn accent() -> String {
    "10, 132, 255".to_string()
}

/// Browser.toggleSnap — Capture… in the View menu: the layer goes up over
/// the page in front, or, if it is already up, comes down.
pub fn toggle(browser: &BrowserRef) {
    if browser.snapping.get() {
        return stop(browser);
    }
    if !crate::prefs::with(|p| p.captures_pages()) {
        return;
    }
    let Some(tab) = browser.active().filter(|t| t.is_web()) else {
        return;
    };
    // One pointing mode at a time.
    if tab.picking.get() {
        tab.stop_picking();
    }
    browser.snapping.set(true);
    *browser.snap_tab.borrow_mut() = Some(tab.id.clone());
    let args = gtk::glib::VariantDict::new(None);
    args.insert("accent", accent());
    let body = format!(
        "{SCRIPT}\nreturn await new Promise(function (answer) {{ window.__officeCapture.on(answer, accent); }});"
    );
    let b = std::rc::Rc::downgrade(browser);
    let id = tab.id.clone();
    tab.web().call_async_javascript_function(
        &body,
        Some(&args.end()),
        Some(crate::web::WORLD),
        None,
        gtk::gio::Cancellable::NONE,
        move |value| {
            let Some(b) = b.upgrade() else { return };
            if b.snap_tab.borrow().as_deref() != Some(id.as_str()) {
                return;
            }
            b.snapping.set(false);
            *b.snap_tab.borrow_mut() = None;
            let said = value
                .ok()
                .and_then(|v| v.to_json(0))
                .and_then(|s| serde_json::from_str::<serde_json::Value>(s.as_str()).ok());
            let Some(choice) = Choice::read(said.as_ref()) else {
                return;
            };
            let Some(tab) = b.tab(&id) else { return };
            take(&b, &tab, &choice);
        },
    );
}

/// Browser.stopSnapping: Escape, another tab, or Hide Elements — the layer
/// comes down and nothing is taken.
pub fn stop(browser: &BrowserRef) {
    let tab = browser
        .snap_tab
        .borrow_mut()
        .take()
        .and_then(|id| browser.tab(&id));
    browser.snapping.set(false);
    if let Some(t) = tab {
        t.in_search("window.__officeCapture && window.__officeCapture.off()");
    }
}

/// Browser.snap: the picture itself, copied and saved.
pub fn take(browser: &BrowserRef, tab: &TabRef, choice: &Choice) {
    let Some(web) = tab.built() else { return };
    let backing = web.scale_factor().max(1) as f64;
    let Some(plan) = plan(choice, web.zoom_level(), backing) else {
        return browser.announce("Nothing there to capture");
    };
    let folder = crate::prefs::with(|p| p.downloads());
    let file = file(
        crate::prefs::with(|p| p.copies_captures_only()),
        &folder,
        unix_now(),
    );
    let b = std::rc::Rc::downgrade(browser);
    let whole = choice.kind == Kind::Page;
    // The whole page is WebKitGTK's FullDocument region, which paints all
    // of it; a part is the visible region, cut to the rectangle.
    let region = if whole {
        webkit6::SnapshotRegion::FullDocument
    } else {
        webkit6::SnapshotRegion::Visible
    };
    let rect = plan.rect;
    web.snapshot(
        region,
        webkit6::SnapshotOptions::NONE,
        gtk::gio::Cancellable::NONE,
        move |shot| {
            let Some(b) = b.upgrade() else { return };
            let Ok(texture) = shot else {
                return b.announce("Couldn't capture this page");
            };
            let cut = if whole {
                Some(texture)
            } else {
                crop(&texture, &rect)
            };
            let Some(picture) = cut else {
                return b.announce("Couldn't capture this page");
            };
            keep(&b, &picture, plan.cropped, file.as_deref());
        },
    );
}

/// The picture on the clipboard and in its file, if it has one, and said so.
fn keep(
    browser: &BrowserRef,
    picture: &gtk::gdk::Texture,
    cropped: bool,
    file: Option<&std::path::Path>,
) {
    if let Some(d) = gtk::gdk::Display::default() {
        d.clipboard().set_texture(picture);
    }
    let copied = if cropped {
        "The top of the page copied"
    } else {
        "Copied"
    };
    let Some(file) = file else {
        return browser.announce(copied);
    };
    let wrote = picture
        .save_to_png_bytes()
        .pipe(|bytes| std::fs::write(file, &bytes).is_ok());
    if wrote {
        let folder = file
            .parent()
            .and_then(|p| p.file_name())
            .map(|n| n.to_string_lossy().to_string())
            .unwrap_or_default();
        browser.announce_file(
            &format!("{copied} and saved to {folder}"),
            Some(file.to_path_buf()),
        );
    } else {
        browser.announce(&format!("{copied}, but couldn't save it"));
    }
}

trait Pipe: Sized {
    fn pipe<T>(self, f: impl FnOnce(Self) -> T) -> T {
        f(self)
    }
}
impl<T> Pipe for T {}

/// The part of a picture a choice asked for: WebKitGTK snapshots a whole
/// region, where WebKit takes a rectangle of one.
fn crop(texture: &gtk::gdk::Texture, rect: &Rect) -> Option<gtk::gdk::Texture> {
    let scale = texture.width() as f64 / texture.intrinsic_width().max(1) as f64;
    let scale = if scale > 0.0 { scale } else { 1.0 };
    let x = (rect.x * scale).round().max(0.0) as i32;
    let y = (rect.y * scale).round().max(0.0) as i32;
    let w = ((rect.w * scale).round() as i32).min(texture.width() - x);
    let h = ((rect.h * scale).round() as i32).min(texture.height() - y);
    if w < 1 || h < 1 {
        return None;
    }
    let stride = texture.width() as usize * 4;
    let mut whole = vec![0u8; stride * texture.height() as usize];
    texture.download(&mut whole, stride);
    let mut cut = Vec::with_capacity(w as usize * h as usize * 4);
    for row in 0..h as usize {
        let from = (y as usize + row) * stride + x as usize * 4;
        cut.extend_from_slice(&whole[from..from + w as usize * 4]);
    }
    Some(
        gtk::gdk::MemoryTexture::new(
            w,
            h,
            gtk::gdk::MemoryFormat::B8g8r8a8Premultiplied,
            &gtk::glib::Bytes::from_owned(cut),
            w as usize * 4,
        )
        .upcast(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    const PAGE: (f64, f64) = (1200.0, 5000.0);

    fn choice(kind: Kind, rect: Rect) -> Choice {
        Choice {
            rect,
            document: PAGE,
            ..Choice::new(kind)
        }
    }

    #[test]
    fn an_area_at_no_zoom_is_what_was_dragged() {
        let mut c = choice(Kind::Area, Rect::new(10.0, 20.0, 300.0, 200.0));
        c.scroll = (0.0, 800.0);
        assert_eq!(
            plan(&c, 1.0, 2.0),
            Some(Plan {
                rect: Rect::new(10.0, 20.0, 300.0, 200.0),
                width: None,
                cropped: false
            })
        );
    }

    #[test]
    fn page_zoom_makes_each_css_pixel_bigger() {
        let c = choice(Kind::Element, Rect::new(100.0, 40.0, 200.0, 80.0));
        let p = plan(&c, 1.5, 2.0).unwrap();
        assert_eq!(p.rect, Rect::new(150.0, 60.0, 300.0, 120.0));
        assert_eq!(p.width, None);
    }

    #[test]
    fn a_pinch_zoom_moves_and_scales_the_viewport() {
        let mut c = choice(Kind::Area, Rect::new(60.0, 50.0, 100.0, 100.0));
        c.offset = (50.0, 40.0);
        c.scale = 2.0;
        assert_eq!(
            plan(&c, 1.0, 1.0).unwrap().rect,
            Rect::new(20.0, 20.0, 200.0, 200.0)
        );
    }

    #[test]
    fn an_element_is_cut_to_the_page() {
        let mut c = choice(Kind::Element, Rect::new(-20.0, -400.0, 1300.0, 700.0));
        c.scroll = (0.0, 100.0);
        assert_eq!(
            plan(&c, 1.0, 2.0).unwrap().rect,
            Rect::new(0.0, -100.0, 1200.0, 400.0)
        );
    }

    #[test]
    fn the_whole_page_starts_above_the_scroll() {
        let mut c = Choice::new(Kind::Page);
        c.scroll = (0.0, 1234.0);
        c.document = (1200.0, 3000.0);
        let p = plan(&c, 1.0, 2.0).unwrap();
        assert_eq!(p.rect, Rect::new(0.0, -1234.0, 1200.0, 3000.0));
        assert_eq!(p.width, None);
        assert!(!p.cropped);
    }

    #[test]
    fn a_whole_page_is_taken_at_its_own_size_whatever_the_pinch() {
        let mut c = Choice::new(Kind::Page);
        c.document = (1000.0, 2000.0);
        c.scale = 2.0;
        let p = plan(&c, 1.0, 2.0).unwrap();
        assert_eq!((p.rect.w, p.rect.h), (2000.0, 4000.0));
        assert_eq!(p.width, Some(1000.0));
    }

    #[test]
    fn an_endless_page_gives_its_top() {
        let mut c = Choice::new(Kind::Page);
        c.document = (800.0, 100_000.0);
        let p = plan(&c, 1.0, 1.0).unwrap();
        assert_eq!(p.rect.h, TALLEST);
        assert!(p.cropped);
    }

    #[test]
    fn a_picture_too_big_to_hold_is_made_smaller() {
        let mut c = Choice::new(Kind::Page);
        c.document = (2000.0, 20_000.0);
        let width = plan(&c, 1.0, 2.0).unwrap().width.unwrap();
        assert!(width < 2000.0);
        let pixels = width * (width / 2000.0 * 20_000.0) * 4.0;
        assert!(pixels <= BUDGET);
        assert!(pixels > BUDGET * 0.99);
    }

    #[test]
    fn nothing_there_is_nothing_taken() {
        let off = choice(Kind::Area, Rect::new(0.0, -900.0, 100.0, 100.0));
        assert_eq!(plan(&off, 1.0, 2.0), None);
        let speck = choice(Kind::Element, Rect::new(5.0, 5.0, 1.0, 40.0));
        assert_eq!(plan(&speck, 1.0, 2.0), None);
    }

    #[test]
    fn the_choice_as_the_page_posts_it() {
        let posted = serde_json::json!({"kind": "element", "x": 1.5, "y": 2, "w": 30, "h": 40,
            "sx": 0, "sy": 600, "dw": 1200, "dh": 5000, "vx": 0, "vy": 0, "vs": 1});
        let mut want = choice(Kind::Element, Rect::new(1.5, 2.0, 30.0, 40.0));
        want.scroll = (0.0, 600.0);
        assert_eq!(Choice::read(Some(&posted)), Some(want));
        assert_eq!(Choice::read(None), None);
        assert_eq!(
            Choice::read(Some(&serde_json::json!({"kind": "screen"}))),
            None
        );
    }

    #[test]
    fn the_file_is_named_for_the_time_not_the_site() {
        // Upstream's test is in UTC; here the name is in the local zone, so
        // the shape is what is checked.
        let name = file_name(1_795_000_000.0);
        assert!(
            name.starts_with("Capture 2026-11-18 at ")
                || name.starts_with("Capture 2026-11-17 at ")
        );
        assert!(name.ends_with(".png"));
        assert_eq!(name.len(), "Capture 2026-11-18 at 11.06.40.png".len());
    }

    #[test]
    fn copy_only_names_no_file() {
        let folder = std::env::temp_dir().join(format!("snap-copy-only-{}", crate::ids::uuid()));
        assert_eq!(file(true, &folder, 0.0), None);
        let f = file(false, &folder, 0.0).unwrap();
        assert_eq!(f.parent().unwrap(), folder);
        assert_eq!(f.file_name().unwrap().to_string_lossy(), file_name(0.0));
    }

    #[test]
    fn a_whole_page_is_drawn_at_the_screens_scale() {
        let drawn = raster((1180.0, 5040.0), 2.0).unwrap();
        assert_eq!(drawn.0, (1180.0, 5040.0));
        assert_eq!(drawn.1, 2.0);
        assert!(!drawn.2);
    }

    #[test]
    fn a_whole_page_past_the_caps_is_its_top_and_smaller() {
        let long = raster((800.0, 100_000.0), 1.0).unwrap();
        assert_eq!(long.0, (800.0, TALLEST));
        assert!(long.2);
        let big = raster((2000.0, 20_000.0), 2.0).unwrap();
        assert!(big.1 < 2.0);
        assert!(2000.0 * big.1 * 20_000.0 * big.1 <= BUDGET * 1.0001);
        assert_eq!(raster((0.0, 0.0), 2.0), None);
    }

    #[test]
    fn the_layer_has_no_holes() {
        assert!(!SCRIPT.contains("{{"));
    }
}
