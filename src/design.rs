//! Port of Design.swift.
//!
//! Lifted from Office Inspiration, with the ground turned white: there the work
//! floats on an off-white canvas, here the page *is* the ground and everything
//! the browser draws has to get out of its way.
//!
//! Every colour is a pair — one for a light window, one for a dark — and
//! resolves itself against whatever appearance the window has. On Linux the
//! pair becomes two GTK CSS stylesheets (see `css`), swapped by `Look::apply`.

/// An sRGB colour with alpha, 0…1.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Rgba(pub f64, pub f64, pub f64, pub f64);

impl Rgba {
    pub const fn white(w: f64) -> Self {
        Rgba(w, w, w, 1.0)
    }
    pub fn css(self) -> String {
        let c = |v: f64| (v * 255.0).round() as u8;
        if self.3 >= 1.0 {
            format!("rgb({},{},{})", c(self.0), c(self.1), c(self.2))
        } else {
            format!(
                "rgba({},{},{},{:.4})",
                c(self.0),
                c(self.1),
                c(self.2),
                self.3
            )
        }
    }
}

/// One colour for a light window, one for a dark.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Pair {
    pub light: Rgba,
    pub dark: Rgba,
}

impl Pair {
    pub fn get(self, dark: bool) -> Rgba {
        if dark { self.dark } else { self.light }
    }
}

const fn pair(light: f64, dark: f64) -> Pair {
    Pair {
        light: Rgba::white(light),
        dark: Rgba::white(dark),
    }
}

const fn tint(light: (f64, f64, f64), dark: (f64, f64, f64)) -> Pair {
    Pair {
        light: Rgba(light.0, light.1, light.2, 1.0),
        dark: Rgba(dark.0, dark.1, dark.2, 1.0),
    }
}

/// Black in a light window, white in a dark one, at the given strength.
const fn shade(light: f64, dark: f64) -> Pair {
    Pair {
        light: Rgba(0.0, 0.0, 0.0, light),
        dark: Rgba(1.0, 1.0, 1.0, dark),
    }
}

pub mod palette {
    use super::*;
    pub const GROUND: Pair = pair(1.0, 0.11);
    /// neutral-900 · neutral-100
    pub const INK: Pair = pair(0.09, 0.93);
    /// neutral-500
    pub const MUTED: Pair = pair(0.55, 0.58);
    /// neutral-300 · neutral-700
    pub const FAINT: Pair = pair(0.83, 0.32);
    /// neutral-200 · neutral-800
    pub const HAIRLINE: Pair = pair(0.91, 0.20);
    /// the live tab
    pub const WASH: Pair = pair(0.937, 0.175);
    /// the one under the pointer
    pub const HOVER: Pair = pair(0.965, 0.15);
    /// Around the page's card, with the tabs down the side: the column, the
    /// bookmarks bar and the gaps share it, a touch off the page's white.
    pub const FRAME: Pair = pair(0.955, 0.075);
    /// The resting traffic lights, drawn by hand when the app is behind.
    pub const RESTING: Pair = pair(0.80, 0.30);
    /// A connection nobody can read on the way (green-700 · green-400).
    pub const SAFE: Pair = tint((0.08, 0.50, 0.24), (0.29, 0.87, 0.50));
    /// One anybody can (amber-700 · amber-400).
    pub const UNSAFE: Pair = tint((0.71, 0.33, 0.04), (0.98, 0.75, 0.14));
}

/// The greys of the column's rows, pins and buttons, for the ground they lie
/// on: the white's, or the window's beside the page's card.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Greys {
    pub wash: Pair,
    pub hover: Pair,
    pub tile: Pair,
    pub pin_live: Pair,
    pub wash_on_tile: Pair,
    pub hover_on_tile: Pair,
    pub muted: Pair,
    pub faint: Pair,
}

const fn opacity(p: Pair, o: f64) -> Pair {
    Pair {
        light: Rgba(p.light.0, p.light.1, p.light.2, p.light.3 * o),
        dark: Rgba(p.dark.0, p.dark.1, p.dark.2, p.dark.3 * o),
    }
}

impl Greys {
    pub const WHITE: Greys = Greys {
        wash: shade(0.063, 0.073),
        hover: shade(0.035, 0.045),
        tile: opacity(shade(0.063, 0.073), 0.55),
        pin_live: shade(0.10, 0.112),
        wash_on_tile: shade(0.0294, 0.0342),
        hover_on_tile: shade(0.004, 0.005),
        muted: shade(0.45, 0.5281),
        faint: shade(0.17, 0.236),
    };
    pub const FRAME: Greys = Greys {
        wash: shade(0.0628, 0.0865),
        hover: shade(0.0419, 0.0595),
        tile: shade(0.0314, 0.0432),
        pin_live: shade(0.0995, 0.1243),
        wash_on_tile: shade(0.0324, 0.0452),
        hover_on_tile: shade(0.0108, 0.0169),
        muted: shade(0.4241, 0.5459),
        faint: shade(0.1309, 0.2649),
    };
}

/// Light, dark, or the system's own — the one choice that colours everything.
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Look {
    Light,
    Dark,
    System,
}

impl Look {
    pub const ALL: [Look; 3] = [Look::Light, Look::Dark, Look::System];

    pub fn raw(self) -> &'static str {
        match self {
            Look::Light => "light",
            Look::Dark => "dark",
            Look::System => "system",
        }
    }

    pub fn from_raw(s: &str) -> Option<Look> {
        Look::ALL.into_iter().find(|l| l.raw() == s)
    }

    pub fn title(self) -> &'static str {
        match self {
            Look::Light => "Light",
            Look::Dark => "Dark",
            Look::System => "System",
        }
    }

    /// Whether the window is dark under this look, given what the system says.
    pub fn is_dark(self, system_dark: bool) -> bool {
        match self {
            Look::Light => false,
            Look::Dark => true,
            Look::System => system_dark,
        }
    }
}

pub mod metrics {
    /// The tab strip: 36 with the shorter tab bar across the top, else 52.
    pub fn strip(compact_strip: bool, sidebar: bool) -> f64 {
        if compact_strip && !sidebar {
            36.0
        } else {
            52.0
        }
    }
    pub const CARD_GAP: f64 = 8.0;
    pub const CARD_RADIUS: f64 = 10.0;
    /// Where the first tab starts (room for the window buttons).
    pub const LIGHTS: f64 = 100.0;
    /// Back, forward and reload at the far end of the row.
    pub const HELM: f64 = 3.0 * 26.0 + 2.0 * 2.0 + 8.0;
    pub const SIDE_LIGHTS: f64 = 80.0;
    pub const SIDE_LIGHTS_LEAST: f64 = 72.0;
    pub const HELM_DOORS: f64 = 3.0 * 26.0 + 2.0 * 4.0;
    /// The helm's width for the doors Settings leaves shown.
    pub fn helm(doors: u32) -> f64 {
        let n = doors as f64;
        if doors == 0 {
            0.0
        } else {
            n * 26.0 + (n - 1.0) * 2.0 + 8.0
        }
    }
    pub fn helm_doors(doors: u32) -> f64 {
        let n = doors as f64;
        if doors == 0 {
            0.0
        } else {
            n * 26.0 + (n - 1.0) * 4.0
        }
    }
    pub const TAB_WIDTH: f64 = 186.0;
    pub const TAB_LEAD: f64 = 11.0;
    pub const TAB_TRAIL: f64 = 7.0;
    pub const TAB_MARK: f64 = 15.0;
    pub const TAB_SPACING: f64 = 6.0;
    pub const TAB_SPRING: f64 = 2.0;
    pub const TAB_CLOSE_SLOT: f64 = 15.0;
    pub const TAB_FIXED: f64 = TAB_LEAD
        + TAB_MARK
        + TAB_SPACING
        + TAB_SPACING
        + TAB_SPRING
        + TAB_SPACING
        + TAB_CLOSE_SLOT
        + TAB_TRAIL;
    pub const TAB_TITLE_ROOM: f64 = 36.0;
    pub const TAB_SIGN: f64 = 17.0;
    pub const TAB_GLYPH: f64 = 12.0;
    pub const TAB_TITLED: f64 = TAB_FIXED + TAB_TITLE_ROOM;
    pub const TAB_MIN_WIDTH: f64 = 36.0;
    pub const TAB_GAP: f64 = 2.0;
    pub const PIN_WIDTH: f64 = 30.0;
    pub const PLUS_WIDTH: f64 = 30.0;
    pub const TAB_ROW_HOLD: f64 = 40.0;
    pub const FIELD_WIDTH: f64 = 560.0;
    pub const SIDE: f64 = 232.0;
    pub const SIDE_MIN: f64 = 176.0;
    pub const NARROW_LINE: f64 = 200.0;
    pub const SIDE_MAX: f64 = 440.0;
    /// SideIcons.swift: the column of icons: a tile's 32 and 10 either side.
    pub const ICON_COLUMN: f64 = 52.0;
    /// One tab's tile in it, and one pinned square's.
    pub const ICON_TILE: f64 = 32.0;
    /// The band the window's buttons take, stacked, at its top.
    pub const ICON_LIGHTS: f64 = 80.0;
}

pub mod grip {
    pub const WIDTH: f64 = 4.0;
    pub const REST: f64 = 28.0;
    pub const LIT: f64 = 40.0;
}

/// Card edge strengths (CardEdge).
pub mod card_edge {
    pub const SHADOW: f64 = 0.07;
    pub const EDGE: f64 = 0.08;
}

/// How things move. Springs become ease-out curves of the same length.
pub mod motion {
    use std::sync::atomic::{AtomicBool, Ordering};

    pub static INSTANT: AtomicBool = AtomicBool::new(false);
    pub static REDUCED: AtomicBool = AtomicBool::new(false);
    pub const INSTANT_KEY: &str = "motion.instant";
    pub const LIGHT_KEY: &str = "motion.light";
    pub const SLIDES_KEY: &str = "sidebar.slides";

    pub fn instant() -> bool {
        INSTANT.load(Ordering::Relaxed)
    }
    pub fn reduced() -> bool {
        instant() || REDUCED.load(Ordering::Relaxed)
    }
    pub fn seconds(s: f64) -> f64 {
        if instant() { 0.0 } else { s }
    }
    /// glide: spring 0.34 (light: ease-out 0.16)
    pub fn glide(light: bool) -> Option<f64> {
        if reduced() {
            None
        } else if light {
            Some(0.16)
        } else {
            Some(0.34)
        }
    }
    /// settle: spring 0.30 (light: ease-out 0.16)
    pub fn settle(light: bool) -> Option<f64> {
        if reduced() {
            None
        } else if light {
            Some(0.16)
        } else {
            Some(0.30)
        }
    }
    pub fn quick() -> Option<f64> {
        if reduced() { None } else { Some(0.14) }
    }
    pub const GIVE: f64 = 0.97;
    pub fn fold(out: bool) -> (f64, f64) {
        if out { (0.14, 0.86) } else { (0.13, 1.0) }
    }
    pub fn slide(slides: bool, out: bool) -> Option<f64> {
        if !slides {
            return None;
        }
        Some(if out { 0.26 } else { 0.22 })
    }
    pub const FADE: f64 = 0.2;

    /// Whether the machine is short of power, so the two springs become a
    /// short ease-out (upstream's `Motion.light`).
    ///
    /// A Mac asks Low Power Mode and the thermal state. The Linux pair:
    /// power-profiles-daemon's own `power-saver` profile, which is what
    /// GNOME's battery-saver switch sets, and a thermal zone that has
    /// passed a trip point. Both read through `power_saving` below, which
    /// caches, since `quick` and friends are asked for on nearly every row.
    ///
    /// Unless it is turned off in Settings › General (light_motion).
    pub fn light() -> bool {
        if !crate::prefs::with(|p| p.light_motion()) {
            return false;
        }
        crate::power::saving()
    }

    /// glide: spring 0.34 damping 0.82 (light: ease-out 0.16).
    pub fn glide_curve() -> Option<crate::motion_run::Curve> {
        spring_or_light(0.34, 0.82)
    }

    /// settle: spring 0.30 damping 0.86 (light: ease-out 0.16).
    pub fn settle_curve() -> Option<crate::motion_run::Curve> {
        spring_or_light(0.30, 0.86)
    }

    /// quick: ease-out 0.14. No spring, so `light` leaves it alone — it is
    /// already over before a missed frame would show.
    pub fn quick_curve() -> Option<crate::motion_run::Curve> {
        if reduced() {
            None
        } else {
            Some(crate::motion_run::Curve::EaseOut(0.14))
        }
    }

    /// The rail's white as it moves to the page you pick (Settings'
    /// `slide`): the column's glide, a touch longer and with a little give
    /// at the end, so the eye follows it down the rail. A plain ease in Low
    /// Power Mode, as glide, and none with Reduce animations.
    pub fn rail_curve() -> Option<crate::motion_run::Curve> {
        if reduced() {
            None
        } else if light() {
            Some(crate::motion_run::Curve::EaseOut(0.2))
        } else {
            Some(crate::motion_run::Curve::Spring {
                response: 0.45,
                damping: 0.72,
            })
        }
    }

    /// A fade of its own length rather than one of the curves above.
    pub fn fade_curve(seconds: f64) -> Option<crate::motion_run::Curve> {
        if reduced() {
            None
        } else {
            Some(crate::motion_run::Curve::EaseOut(seconds))
        }
    }

    /// The folded column coming out over the page and going back
    /// (upstream's `Motion.folding`): the slide, if Settings › Appearance ›
    /// Slide the column in and out is on, else the short springs.
    pub fn folding(out: bool) -> Option<crate::motion_run::Curve> {
        if reduced() {
            return None;
        }
        if let Some(seconds) = slide(slides(), out) {
            return Some(if out {
                crate::motion_run::Curve::EaseOut(seconds)
            } else {
                crate::motion_run::Curve::EaseIn(seconds)
            });
        }
        let (response, damping) = fold(out);
        Some(crate::motion_run::Curve::Spring { response, damping })
    }

    /// Settings › Appearance › Slide the column in and out.
    pub fn slides() -> bool {
        crate::prefs::with(|p| p.slides_column())
    }

    fn spring_or_light(response: f64, damping: f64) -> Option<crate::motion_run::Curve> {
        if reduced() {
            None
        } else if light() {
            Some(crate::motion_run::Curve::EaseOut(0.16))
        } else {
            Some(crate::motion_run::Curve::Spring { response, damping })
        }
    }
}

/// Search's mark: a rounded bar with an S cut out of it.
pub mod logomark {
    pub const CANVAS: (f64, f64) = (608.0, 276.0);
    pub const DATA: &str = "M469.443 0C545.471 0.00013198 607.103 61.6325 607.104 137.66C607.104 213.688 545.471 275.321 469.443 275.321H137.66C61.6323 275.321 0 213.688 0 137.66C0.00016085 61.6325 61.6325 0.000140192 137.66 0H469.443ZM138.104 51.5977C127.234 51.5977 117.512 53.5115 108.938 57.3389C100.518 61.0132 93.8581 66.2188 88.959 72.9551C84.2132 79.5381 81.8398 87.3464 81.8398 96.3789C81.8399 105.258 83.6773 112.607 87.3516 118.425C91.0258 124.089 95.9251 128.682 102.049 132.203C108.173 135.571 114.833 138.327 122.028 140.471L151.652 149.197C158.389 151.188 163.9 154.249 168.187 158.383C172.473 162.516 174.617 168.028 174.617 174.917C174.617 182.572 171.402 188.849 164.972 193.748C158.695 198.494 150.122 200.867 139.252 200.867C132.21 200.867 125.702 199.413 119.731 196.504C113.914 193.442 109.091 189.308 105.264 184.103C101.436 178.744 99.2169 172.697 98.6045 165.961H97.6855L75.4102 171.013C76.3287 180.658 79.697 189.308 85.5146 196.963C91.3322 204.618 98.9103 210.665 108.249 215.104C117.741 219.544 128.076 221.765 139.252 221.765C151.193 221.765 161.68 219.774 170.713 215.794C179.746 211.813 186.711 206.225 191.61 199.029C196.662 191.834 199.188 183.414 199.188 173.769C199.188 164.124 197.352 156.239 193.678 150.115C190.003 143.838 185.104 138.863 178.98 135.188C172.857 131.514 166.044 128.605 158.542 126.462L128.229 117.735C121.799 115.898 116.516 113.219 112.383 109.698C108.402 106.177 106.412 101.354 106.412 95.2305C106.412 88.188 109.168 82.6758 114.68 78.6953C120.344 74.5619 128.152 72.4951 138.104 72.4951C147.901 72.4952 155.939 74.9448 162.216 79.8438C168.493 84.7428 172.397 91.1729 173.928 99.1338H174.847L196.663 93.8525C195.745 85.5853 192.605 78.3131 187.247 72.0361C181.889 65.6061 174.923 60.6306 166.35 57.1094C157.929 53.4351 148.514 51.5977 138.104 51.5977Z";

    /// The path's commands and their numbers, parsed the way upstream does.
    pub fn commands() -> Vec<(char, Vec<f64>)> {
        let mut out = Vec::new();
        let mut current: Option<char> = None;
        let mut numbers = Vec::new();
        let mut token = String::new();
        fn flush(token: &mut String, numbers: &mut Vec<f64>) {
            if let Ok(v) = token.parse::<f64>() {
                numbers.push(v);
            }
            token.clear();
        }
        for ch in DATA.chars() {
            if "MLHVCZ".contains(ch) {
                flush(&mut token, &mut numbers);
                if let Some(c) = current {
                    out.push((c, std::mem::take(&mut numbers)));
                }
                current = Some(ch);
                numbers.clear();
            } else if ch == ' ' || ch == ',' {
                flush(&mut token, &mut numbers);
            } else if ch == '-' && !token.is_empty() {
                flush(&mut token, &mut numbers);
                token.push('-');
            } else {
                token.push(ch);
            }
        }
        flush(&mut token, &mut numbers);
        if let Some(c) = current {
            out.push((c, numbers));
        }
        out
    }

    /// Draws the mark into a cairo context, centred and scaled to fit the rect.
    pub fn draw(cr: &gtk::cairo::Context, x: f64, y: f64, w: f64, h: f64) {
        let scale = (w / CANVAS.0).min(h / CANVAS.1);
        let ox = x + w / 2.0 - CANVAS.0 * scale / 2.0;
        let oy = y + h / 2.0 - CANVAS.1 * scale / 2.0;
        let pt = |px: f64, py: f64| (ox + px * scale, oy + py * scale);
        let (mut lx, mut ly) = (0.0, 0.0);
        let (mut sx, mut sy) = (0.0, 0.0);
        for (c, n) in commands() {
            match c {
                'M' => {
                    (lx, ly) = (n[0], n[1]);
                    (sx, sy) = (lx, ly);
                    let p = pt(lx, ly);
                    cr.move_to(p.0, p.1);
                }
                'L' => {
                    (lx, ly) = (n[0], n[1]);
                    let p = pt(lx, ly);
                    cr.line_to(p.0, p.1);
                }
                'H' => {
                    lx = n[0];
                    let p = pt(lx, ly);
                    cr.line_to(p.0, p.1);
                }
                'V' => {
                    ly = n[0];
                    let p = pt(lx, ly);
                    cr.line_to(p.0, p.1);
                }
                'C' => {
                    let mut k = 0;
                    while k + 5 < n.len() {
                        let a = pt(n[k], n[k + 1]);
                        let b = pt(n[k + 2], n[k + 3]);
                        let e = pt(n[k + 4], n[k + 5]);
                        cr.curve_to(a.0, a.1, b.0, b.1, e.0, e.1);
                        (lx, ly) = (n[k + 4], n[k + 5]);
                        k += 6;
                    }
                }
                'Z' => {
                    cr.close_path();
                    (lx, ly) = (sx, sy);
                }
                _ => {}
            }
        }
        cr.set_fill_rule(gtk::cairo::FillRule::EvenOdd);
    }
}

/// The GTK stylesheet for one appearance: every palette colour as a named
/// colour (`@search_ink`), plus the card and grip.
pub fn css(dark: bool) -> String {
    use palette::*;
    let mut s = String::new();
    for (name, p) in [
        ("ground", GROUND),
        ("ink", INK),
        ("muted", MUTED),
        ("faint", FAINT),
        ("hairline", HAIRLINE),
        ("wash", WASH),
        ("hover", HOVER),
        ("frame", FRAME),
        ("resting", RESTING),
        ("safe", SAFE),
        ("unsafe", UNSAFE),
    ] {
        s += &format!("@define-color search_{name} {};\n", p.get(dark).css());
    }
    for (prefix, g) in [("white", Greys::WHITE), ("frame", Greys::FRAME)] {
        for (name, p) in [
            ("wash", g.wash),
            ("hover", g.hover),
            ("tile", g.tile),
            ("pin_live", g.pin_live),
            ("wash_on_tile", g.wash_on_tile),
            ("hover_on_tile", g.hover_on_tile),
            ("muted", g.muted),
            ("faint", g.faint),
        ] {
            s += &format!(
                "@define-color greys_{prefix}_{name} {};\n",
                p.get(dark).css()
            );
        }
    }
    s
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tab_fixed_adds_up() {
        assert_eq!(metrics::TAB_FIXED, 68.0);
        assert_eq!(metrics::TAB_TITLED, 104.0);
        assert_eq!(metrics::HELM, 90.0);
        assert_eq!(metrics::helm(3), metrics::HELM);
        assert_eq!(metrics::helm(0), 0.0);
        assert_eq!(metrics::helm_doors(3), metrics::HELM_DOORS);
    }

    #[test]
    fn strip_is_short_only_across_the_top() {
        assert_eq!(metrics::strip(true, false), 36.0);
        assert_eq!(metrics::strip(true, true), 52.0);
        assert_eq!(metrics::strip(false, false), 52.0);
    }

    #[test]
    fn look_round_trips() {
        for l in Look::ALL {
            assert_eq!(Look::from_raw(l.raw()), Some(l));
        }
        assert!(Look::System.is_dark(true));
        assert!(!Look::Light.is_dark(true));
    }

    #[test]
    fn logomark_parses_into_two_closed_shapes() {
        let cmds = logomark::commands();
        assert_eq!(cmds.iter().filter(|c| c.0 == 'M').count(), 2);
        assert_eq!(cmds.iter().filter(|c| c.0 == 'Z').count(), 2);
        assert_eq!(cmds[0].1, vec![469.443, 0.0]);
    }

    #[test]
    fn css_names_every_colour() {
        let css = css(true);
        assert!(css.contains("@define-color search_ground rgb(28,28,28);"));
        assert!(css.contains("greys_frame_faint"));
    }
}
