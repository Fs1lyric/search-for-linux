//! Port of SpaceGradient.swift: a space's gradient — two or three colours
//! instead of one, the way Arc and Ardia theme a space. Only for whoever
//! wants one (the space's menu › Colour…, see `picker` below): a space
//! without one is washed with its colour, or nothing, exactly as before, and
//! reads and writes spaces.json as it always did. Removing it gives the
//! space back its colour.
//!
//! The gradient takes the colour's place wherever the wash is drawn — the
//! column or the strip, the bookmarks bar, the ground around the page's
//! card — at the same strength (Spaces.washLight, washDark). It runs across
//! the window, not across each of those on its own, so where the column
//! meets the ground the colours carry on.
//!
//! The colours are mixed in OKLab, keeping the chroma of the ends, so the
//! middle of blue to orange is as bright and as coloured as they are rather
//! than a grey. Each colour's lightness is held to the band the plain
//! colours sit in: whatever is picked, the wash moves the ground no further
//! than they do, and the greys of the live tab and the one under the
//! pointer keep their step from it.
//!
//! Drawn once, as a gradient of stops; nothing moves while it stays. The
//! grain is one small tile of noise, made once and laid over it.

use crate::spaces::{self, Space};
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct SpaceGradient {
    /// The colours in the order they run, "#RRGGBB" in sRGB: two or three.
    pub colours: Vec<String>,
    /// The way it runs, in degrees as CSS has them: 0 up, 90 right, 180 down.
    pub angle: f64,
    /// A faint, still grain over it.
    pub grain: bool,
}

pub const DEFAULT_ANGLE: f64 = 135.0;
pub const MOST: usize = 3;

impl SpaceGradient {
    pub fn new(colours: Vec<String>) -> SpaceGradient {
        SpaceGradient {
            colours,
            angle: DEFAULT_ANGLE,
            grain: false,
        }
    }

    pub fn made(colours: Vec<String>, angle: f64, grain: bool) -> SpaceGradient {
        SpaceGradient {
            colours,
            angle,
            grain,
        }
    }

    /// The colours as drawn: the first three that read, each held to the
    /// wash's band of lightness and chroma.
    pub fn drawn(&self) -> Vec<OKLab> {
        self.colours
            .iter()
            .filter_map(|c| OKLab::hex(c))
            .take(MOST)
            .map(|c| c.held())
            .collect()
    }

    /// Two colours or more that read; otherwise the space's colour stands.
    pub fn usable(&self) -> bool {
        self.drawn().len() >= 2
    }

    /// What the gradient is drawn with: its colours mixed in OKLab at
    /// `count` stops, evenly spaced. Neighbours are close enough that how
    /// the drawing blends between them doesn't show.
    pub fn stops(&self, count: usize, strength: SpaceStrength, dark: bool) -> Vec<(f64, OKLab)> {
        let lab: Vec<OKLab> = self
            .drawn()
            .into_iter()
            .map(|c| strength.tone(&c, dark))
            .collect();
        if lab.len() < 2 || count < 2 {
            return Vec::new();
        }
        (0..count)
            .map(|step| {
                let t = step as f64 / (count - 1) as f64;
                (t, OKLab::along(&lab, t))
            })
            .collect()
    }

    /// Its first colour as drawn: for the space's dot and its menu.
    pub fn lead(&self) -> Option<OKLab> {
        self.drawn().into_iter().next()
    }

    /// Where it starts and ends, as unit points of a box at `frame` in a
    /// window `room` big: the line through the window's middle at `angle`,
    /// long enough that the window's corners lie on its ends, as in CSS.
    /// The column, the bars and the ground then each show their part of one
    /// gradient. No room (drawn off screen) is the box alone.
    pub fn points(&self, frame: Rect, room: (f64, f64)) -> ((f64, f64), (f64, f64)) {
        let box_ = if room.0 > 0.0 && room.1 > 0.0 {
            Rect {
                x: 0.0,
                y: 0.0,
                w: room.0,
                h: room.1,
            }
        } else {
            frame
        };
        let radians = self.angle * std::f64::consts::PI / 180.0;
        let (dx, dy) = (radians.sin(), -radians.cos());
        let length = (box_.w * dx).abs() + (box_.h * dy).abs();
        let mid = (box_.x + box_.w / 2.0, box_.y + box_.h / 2.0);
        let start = (mid.0 - dx * length / 2.0, mid.1 - dy * length / 2.0);
        let end = (mid.0 + dx * length / 2.0, mid.1 + dy * length / 2.0);
        let unit = |p: (f64, f64)| {
            (
                if frame.w > 0.0 {
                    (p.0 - frame.x) / frame.w
                } else {
                    0.0
                },
                if frame.h > 0.0 {
                    (p.1 - frame.y) / frame.h
                } else {
                    0.0
                },
            )
        };
        (unit(start), unit(end))
    }

    /// Where along the window's gradient a box at `frame` begins and ends:
    /// what a drawing of the box's own must run between (see `css`).
    pub fn span(&self, frame: Rect, room: (f64, f64)) -> (f64, f64) {
        let radians = self.angle * std::f64::consts::PI / 180.0;
        let (dx, dy) = (radians.sin(), -radians.cos());
        let (rw, rh) = if room.0 > 0.0 && room.1 > 0.0 {
            room
        } else {
            (frame.w, frame.h)
        };
        let length = (rw * dx).abs() + (rh * dy).abs();
        if length <= 0.0 {
            return (0.0, 1.0);
        }
        let mine = (frame.w * dx).abs() + (frame.h * dy).abs();
        let start = (rw / 2.0 - dx * length / 2.0, rh / 2.0 - dy * length / 2.0);
        let mid = (frame.x + frame.w / 2.0, frame.y + frame.h / 2.0);
        let at = ((mid.0 - start.0) * dx + (mid.1 - start.1) * dy) / length;
        (at - mine / length / 2.0, at + mine / length / 2.0)
    }

    // MARK: - choices

    /// The colours the editor offers: twelve hues at one lightness and
    /// chroma, so each washes as strongly as the next, and two quiet ones.
    pub fn swatches() -> Vec<(&'static str, String)> {
        let hues: [(&str, f64); 12] = [
            ("Red", 25.0),
            ("Orange", 55.0),
            ("Amber", 85.0),
            ("Lime", 125.0),
            ("Green", 150.0),
            ("Teal", 185.0),
            ("Cyan", 215.0),
            ("Blue", 250.0),
            ("Indigo", 275.0),
            ("Violet", 300.0),
            ("Magenta", 330.0),
            ("Pink", 355.0),
        ];
        let mut out: Vec<(&'static str, String)> = hues
            .iter()
            .map(|(name, hue)| (*name, OKLab::of(0.70, 0.14, *hue).to_hex()))
            .collect();
        out.push(("Graphite", OKLab::of(0.62, 0.015, 260.0).to_hex()));
        out.push(("Sand", OKLab::of(0.78, 0.045, 75.0).to_hex()));
        out
    }

    fn swatch(name: &str) -> String {
        Self::swatches()
            .into_iter()
            .find(|(n, _)| *n == name)
            .map(|(_, hex)| hex)
            .unwrap_or_else(|| "#808080".into())
    }

    pub fn presets() -> Vec<(&'static str, SpaceGradient)> {
        let s = Self::swatch;
        vec![
            ("Sunrise", SpaceGradient::new(vec![s("Amber"), s("Pink")])),
            ("Lagoon", SpaceGradient::new(vec![s("Teal"), s("Blue")])),
            ("Orchard", SpaceGradient::new(vec![s("Lime"), s("Teal")])),
            (
                "Dusk",
                SpaceGradient::new(vec![s("Indigo"), s("Magenta"), s("Orange")]),
            ),
            ("Glacier", SpaceGradient::new(vec![s("Cyan"), s("Indigo")])),
            ("Ember", SpaceGradient::new(vec![s("Red"), s("Amber")])),
        ]
    }

    /// A first gradient for a space: its colour, if it has one, into the hue
    /// beside it; Lagoon otherwise.
    pub fn starting(colour: i64) -> SpaceGradient {
        let from = ["", "Blue", "Green", "Orange", "Red", "Violet"];
        let to = ["", "Violet", "Teal", "Pink", "Amber", "Pink"];
        if colour <= 0 || colour as usize >= from.len() {
            return Self::presets().remove(1).1;
        }
        let at = colour as usize;
        SpaceGradient::new(vec![Self::swatch(from[at]), Self::swatch(to[at])])
    }
}

/// Never fails: a gradient that doesn't read is no gradient (see `usable`),
/// and the space keeps its colour. Failing here would fail the whole list of
/// spaces.
impl<'de> Deserialize<'de> for SpaceGradient {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<SpaceGradient, D::Error> {
        let value = serde_json::Value::deserialize(d).unwrap_or(serde_json::Value::Null);
        let field = |key: &str| value.get(key).cloned().unwrap_or(serde_json::Value::Null);
        let colours = field("colours")
            .as_array()
            .map(|a| {
                a.iter()
                    .filter_map(|v| v.as_str().map(str::to_string))
                    .collect()
            })
            .unwrap_or_default();
        let angle = field("angle")
            .as_f64()
            .filter(|a| a.is_finite())
            .unwrap_or(DEFAULT_ANGLE);
        let grain = field("grain").as_bool().unwrap_or(false);
        Ok(SpaceGradient {
            colours,
            angle,
            grain,
        })
    }
}

/// A box in the window, in points, y down.
#[derive(Clone, Copy, Debug, PartialEq, Default)]
pub struct Rect {
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
}

// MARK: - strength

/// How strongly a space's colour or gradient washes the chrome. Subtle is
/// the faint wash every space had; Rich and Vivid are for whoever wants the
/// colour seen, closer to Arc's saturated themes (the Colour… picker's
/// Strength). Nothing in spaces.json is Subtle, so a list from before reads
/// and writes as it did.
///
/// Stronger, the wash stays on its side of the window's appearance: in a
/// light window a deeper tint the ink still reads on, in a dark one a deep
/// colour the light ink reads on. So the column's ink never has to turn
/// over; the colour's lightness is held further for that (`tone`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum SpaceStrength {
    Subtle,
    Rich,
    Vivid,
}

impl SpaceStrength {
    pub const ALL: [SpaceStrength; 3] = [
        SpaceStrength::Subtle,
        SpaceStrength::Rich,
        SpaceStrength::Vivid,
    ];

    pub fn name(&self) -> &'static str {
        match self {
            SpaceStrength::Subtle => "Subtle",
            SpaceStrength::Rich => "Rich",
            SpaceStrength::Vivid => "Vivid",
        }
    }

    pub fn from_text(text: &str) -> Option<SpaceStrength> {
        match text {
            "subtle" => Some(SpaceStrength::Subtle),
            "rich" => Some(SpaceStrength::Rich),
            "vivid" => Some(SpaceStrength::Vivid),
            _ => None,
        }
    }

    /// How much of the colour the chrome wears. Subtle is the colour's wash
    /// as it always was (Spaces.washLight, washDark).
    pub fn opacity(&self, dark: bool) -> f64 {
        match self {
            SpaceStrength::Subtle => {
                if dark {
                    spaces::WASH_DARK
                } else {
                    spaces::WASH_LIGHT
                }
            }
            SpaceStrength::Rich => {
                if dark {
                    0.22
                } else {
                    0.18
                }
            }
            SpaceStrength::Vivid => {
                if dark {
                    0.40
                } else {
                    0.30
                }
            }
        }
    }

    /// The colour as this strength washes with it: more chroma, and its
    /// lightness held so the washed ground stays light in a light window
    /// (Vivid: no darker than 0.62) and deep in a dark one (Rich: no lighter
    /// than 0.72, Vivid: 0.48 to 0.58). Subtle is the colour as held.
    pub fn tone(&self, colour: &OKLab, dark: bool) -> OKLab {
        let (boost, low, high) = match self {
            SpaceStrength::Subtle => (1.0, 0.0, 1.0),
            SpaceStrength::Rich => (1.15, 0.0, if dark { 0.72 } else { 1.0 }),
            SpaceStrength::Vivid => {
                if dark {
                    (1.3, 0.48, 0.58)
                } else {
                    (1.3, 0.62, 1.0)
                }
            }
        };
        // No more chroma than the band allows a colour, however strong: a
        // blue already near it would otherwise wash the column royal blue.
        let chroma = colour.chroma();
        let wanted = (chroma * boost).min(chroma.max(MOST_CHROMA));
        let scale = if chroma > 1e-9 { wanted / chroma } else { 1.0 };
        OKLab {
            l: colour.l.max(low).min(high),
            a: colour.a * scale,
            b: colour.b * scale,
        }
    }

    /// The grain, a touch stronger on a stronger colour, or it is lost in it.
    pub fn grain(&self, dark: bool) -> f64 {
        let base = if dark { GRAIN_DARK } else { GRAIN_LIGHT };
        match self {
            SpaceStrength::Subtle => base,
            SpaceStrength::Rich => base * 1.25,
            SpaceStrength::Vivid => base * 1.5,
        }
    }
}

/// Never fails: a strength a newer Search writes, or one that doesn't read,
/// is Subtle. Failing here would fail the whole list of spaces.
impl<'de> Deserialize<'de> for SpaceStrength {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<SpaceStrength, D::Error> {
        let value = serde_json::Value::deserialize(d).unwrap_or(serde_json::Value::Null);
        Ok(value
            .as_str()
            .and_then(SpaceStrength::from_text)
            .unwrap_or(SpaceStrength::Subtle))
    }
}

/// What a space washes the chrome with: one of Spaces.colours, or its
/// gradient. Nothing is nothing at all, the look every space had before.
#[derive(Clone, Debug, PartialEq)]
pub enum SpaceLook {
    Colour(i64),
    Gradient(SpaceGradient),
}

/// What a space wears, as the picker names it: nothing, one of the colours,
/// one of the ready-made gradients, or a gradient of one's own.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SpaceLookChoice {
    None,
    Colour(i64),
    Preset(usize),
    Custom,
}

impl Space {
    /// How strongly it washes the chrome: Subtle unless chosen.
    pub fn wash_strength(&self) -> SpaceStrength {
        self.strength.unwrap_or(SpaceStrength::Subtle)
    }

    pub fn look(&self) -> Option<SpaceLook> {
        if let Some(g) = self.gradient.as_ref()
            && g.usable()
        {
            return Some(SpaceLook::Gradient(g.clone()));
        }
        (self.colour > 0 && (self.colour as usize) < spaces::COLOURS.len())
            .then_some(SpaceLook::Colour(self.colour))
    }

    pub fn look_choice(&self) -> SpaceLookChoice {
        if let Some(g) = self.gradient.as_ref()
            && g.usable()
        {
            let at = SpaceGradient::presets()
                .iter()
                .position(|(_, p)| p.colours == g.colours);
            return at
                .map(SpaceLookChoice::Preset)
                .unwrap_or(SpaceLookChoice::Custom);
        }
        if self.colour > 0 && (self.colour as usize) < spaces::COLOURS.len() {
            SpaceLookChoice::Colour(self.colour)
        } else {
            SpaceLookChoice::None
        }
    }

    /// What the picker's preview says it is.
    pub fn look_name(&self) -> String {
        match self.look_choice() {
            SpaceLookChoice::None => "No colour".into(),
            SpaceLookChoice::Colour(c) => spaces::COLOUR_NAMES[c as usize].into(),
            SpaceLookChoice::Preset(at) => SpaceGradient::presets()[at].0.into(),
            SpaceLookChoice::Custom => "Custom gradient".into(),
        }
    }

    /// The gradient the picker's custom part shows: the space's, or the one
    /// a first change would make.
    pub fn shown_gradient(&self) -> SpaceGradient {
        self.gradient
            .clone()
            .filter(|g| g.usable())
            .unwrap_or_else(|| SpaceGradient::starting(self.colour))
    }
}

// MARK: - OKLab

/// A colour in Björn Ottosson's OKLab: L from black (0) to white (1), a and
/// b its two opponent axes. Even steps in it look even, which sRGB's don't.
#[derive(Clone, Copy, Debug, PartialEq, Default)]
pub struct OKLab {
    pub l: f64,
    pub a: f64,
    pub b: f64,
}

/// The band a wash colour is held to: the plain colours' own, about 0.6 to
/// 0.8. A near-black or near-white washed at their strength would move the
/// ground as far as the grey of the live tab is from it.
pub const LIGHTNESS_LOW: f64 = 0.56;
pub const LIGHTNESS_HIGH: f64 = 0.80;
pub const MOST_CHROMA: f64 = 0.20;

impl OKLab {
    pub fn of(lightness: f64, chroma: f64, degrees: f64) -> OKLab {
        let h = degrees * std::f64::consts::PI / 180.0;
        OKLab {
            l: lightness,
            a: chroma * h.cos(),
            b: chroma * h.sin(),
        }
    }

    pub fn rgb(r: f64, g: f64, blue: f64) -> OKLab {
        fn linear(c: f64) -> f64 {
            if c <= 0.04045 {
                c / 12.92
            } else {
                ((c + 0.055) / 1.055).powf(2.4)
            }
        }
        let (lr, lg, lb) = (linear(r), linear(g), linear(blue));
        let l = (0.4122214708 * lr + 0.5363325363 * lg + 0.0514459929 * lb).cbrt();
        let m = (0.2119034982 * lr + 0.6806995451 * lg + 0.1073969566 * lb).cbrt();
        let s = (0.0883024619 * lr + 0.2817188376 * lg + 0.6299787005 * lb).cbrt();
        OKLab {
            l: 0.2104542553 * l + 0.7936177850 * m - 0.0040720468 * s,
            a: 1.9779984951 * l - 2.4285922050 * m + 0.4505937099 * s,
            b: 0.0259040371 * l + 0.7827717662 * m - 0.8086757660 * s,
        }
    }

    /// "#RRGGBB" or "RRGGBB"; nothing for anything else.
    pub fn hex(text: &str) -> Option<OKLab> {
        let text = text.trim();
        let text = text.strip_prefix('#').unwrap_or(text);
        if text.len() != 6 || !text.chars().all(|c| c.is_ascii_hexdigit()) {
            return None;
        }
        let value = u32::from_str_radix(text, 16).ok()?;
        Some(OKLab::rgb(
            ((value >> 16) & 0xFF) as f64 / 255.0,
            ((value >> 8) & 0xFF) as f64 / 255.0,
            (value & 0xFF) as f64 / 255.0,
        ))
    }

    pub fn chroma(&self) -> f64 {
        (self.a * self.a + self.b * self.b).sqrt()
    }

    /// Linear sRGB, unclamped: outside 0…1 is outside what sRGB can show.
    pub fn linear(&self) -> (f64, f64, f64) {
        let l = (self.l + 0.3963377774 * self.a + 0.2158037573 * self.b).powi(3);
        let m = (self.l - 0.1055613458 * self.a - 0.0638541728 * self.b).powi(3);
        let s = (self.l - 0.0894841775 * self.a - 1.2914855480 * self.b).powi(3);
        (
            4.0767416621 * l - 3.3077115913 * m + 0.2309699292 * s,
            -1.2684380046 * l + 2.6097574011 * m - 0.3413193965 * s,
            -0.0041960863 * l - 0.7034186147 * m + 1.7076147010 * s,
        )
    }

    fn in_gamut(&self) -> bool {
        let (r, g, b) = self.linear();
        let e = 1e-6;
        r >= -e && r <= 1.0 + e && g >= -e && g <= 1.0 + e && b >= -e && b <= 1.0 + e
    }

    /// Gamma-encoded sRGB, 0…1. A colour sRGB can't show keeps its lightness
    /// and hue and loses only as much chroma as it must.
    pub fn srgb(&self) -> (f64, f64, f64) {
        let mut colour = *self;
        if !colour.in_gamut() {
            let (mut low, mut high) = (0.0, 1.0);
            for _ in 0..16 {
                let mid = (low + high) / 2.0;
                let try_ = OKLab {
                    l: self.l,
                    a: self.a * mid,
                    b: self.b * mid,
                };
                if try_.in_gamut() {
                    low = mid;
                } else {
                    high = mid;
                }
            }
            colour = OKLab {
                l: self.l,
                a: self.a * low,
                b: self.b * low,
            };
        }
        fn encode(c: f64) -> f64 {
            let c = c.clamp(0.0, 1.0);
            if c <= 0.0031308 {
                12.92 * c
            } else {
                1.055 * c.powf(1.0 / 2.4) - 0.055
            }
        }
        let (r, g, b) = colour.linear();
        (encode(r), encode(g), encode(b))
    }

    pub fn to_hex(&self) -> String {
        let (r, g, b) = self.srgb();
        format!(
            "#{:02X}{:02X}{:02X}",
            (r * 255.0).round() as i64,
            (g * 255.0).round() as i64,
            (b * 255.0).round() as i64
        )
    }

    /// As a CSS colour GTK takes.
    pub fn css(&self) -> String {
        let (r, g, b) = self.srgb();
        format!(
            "rgb({},{},{})",
            (r * 255.0).round() as i64,
            (g * 255.0).round() as i64,
            (b * 255.0).round() as i64
        )
    }

    pub fn held(&self) -> OKLab {
        let lightness = self.l.clamp(LIGHTNESS_LOW, LIGHTNESS_HIGH);
        let chroma = self.chroma();
        let scale = if chroma > MOST_CHROMA {
            MOST_CHROMA / chroma
        } else {
            1.0
        };
        OKLab {
            l: lightness,
            a: self.a * scale,
            b: self.b * scale,
        }
    }

    /// Between `self` and `other` at t: straight across OKLab for the hue,
    /// with the chroma going evenly from one end's to the other's, so the
    /// middle is no greyer than the ends.
    pub fn mix(&self, other: &OKLab, t: f64) -> OKLab {
        let mut out = OKLab {
            l: self.l + (other.l - self.l) * t,
            a: self.a + (other.a - self.a) * t,
            b: self.b + (other.b - self.b) * t,
        };
        let wanted = self.chroma() + (other.chroma() - self.chroma()) * t;
        let has = out.chroma();
        if has > 1e-4 {
            out.a *= wanted / has;
            out.b *= wanted / has;
        }
        out
    }

    /// Along a run of colours, evenly spaced, at t in 0…1.
    pub fn along(colours: &[OKLab], t: f64) -> OKLab {
        if colours.len() < 2 {
            return colours.first().copied().unwrap_or(OKLab {
                l: 0.7,
                a: 0.0,
                b: 0.0,
            });
        }
        let spot = t.clamp(0.0, 1.0) * (colours.len() - 1) as f64;
        let at = (spot as usize).min(colours.len() - 2);
        colours[at].mix(&colours[at + 1], spot - at as f64)
    }
}

/// The grain: noise, half lighter and half darker than what is under it, in
/// one tile made the first time it is wanted, and tiled. Never moves.
/// How much of the tile shows: faint enough to be felt, not seen as dots.
pub const GRAIN_LIGHT: f64 = 0.035;
pub const GRAIN_DARK: f64 = 0.04;

/// The tile's noise, 128 by 128, premultiplied white or black by how far
/// each pixel falls from the middle. The same noise every launch: a little
/// generator of our own.
pub fn grain_pixels(side: usize) -> Vec<u8> {
    let mut seed: u32 = 0x9E37_79B9;
    let mut next = move || {
        seed ^= seed << 13;
        seed ^= seed >> 17;
        seed ^= seed << 5;
        seed as f64 / u32::MAX as f64
    };
    let mut pixels = vec![0u8; side * side * 4];
    for i in 0..(side * side) {
        let v = next() * 2.0 - 1.0;
        let alpha = (v.abs().min(1.0) * 255.0) as u8;
        let ink: u8 = if v > 0.0 { alpha } else { 0 };
        pixels[i * 4] = ink;
        pixels[i * 4 + 1] = ink;
        pixels[i * 4 + 2] = ink;
        pixels[i * 4 + 3] = alpha;
    }
    pixels
}

// MARK: - the window

use crate::browser::{Browser, BrowserRef, Event};
use gtk::prelude::*;
use std::cell::RefCell;
use std::rc::Rc;

impl Browser {
    /// What the chrome wears: the space on screen's look, with spaces off
    /// nothing at all.
    ///
    /// Owed with SpaceSwipe: `spaceHeading` (the space a swipe is taking you
    /// to, washed already) and `makingSpace` (the card for a new space has
    /// no wash yet).
    pub fn wash(&self) -> Option<SpaceLook> {
        crate::prefs::with(|p| p.uses_spaces())
            .then(|| self.wash_space().look())
            .flatten()
    }

    /// The space the wash is of: the one a swipe is taking you to, from the
    /// moment its rows come, or the one on screen (Browser.washSpace).
    pub fn wash_space(&self) -> Space {
        let heading = self.space_heading.borrow().clone();
        heading
            .and_then(|id| self.spaces().into_iter().find(|s| s.id == id))
            .unwrap_or_else(|| self.space())
    }

    /// How strongly the wash is drawn: the space on screen's strength.
    pub fn wash_strength(&self) -> SpaceStrength {
        if self.wash().is_none() {
            SpaceStrength::Subtle
        } else {
            self.wash_space().wash_strength()
        }
    }

    /// The wash's colour, when it is one of the colours rather than a
    /// gradient.
    pub fn wash_colour(&self) -> Option<i64> {
        match self.wash() {
            Some(SpaceLook::Colour(c)) => Some(c),
            _ => None,
        }
    }

    /// A choice in the picker, made to the space at once: the window is the
    /// preview. A colour (or none) takes the gradient away; a ready-made
    /// gradient keeps the direction and grain the space's gradient had.
    pub fn choose_look(&self, id: &str, choice: SpaceLookChoice) {
        let Some(space) = self.spaces().into_iter().find(|s| s.id == id) else {
            return;
        };
        let current = space.gradient.clone().filter(|g| g.usable());
        match choice {
            SpaceLookChoice::None => self.set_space_colour(id, 0),
            SpaceLookChoice::Colour(colour) => self.set_space_colour(id, colour),
            SpaceLookChoice::Preset(at) => {
                let presets = SpaceGradient::presets();
                let Some((_, preset)) = presets.get(at) else {
                    return;
                };
                self.set_space_gradient(
                    id,
                    Some(SpaceGradient::made(
                        preset.colours.clone(),
                        current.as_ref().map(|g| g.angle).unwrap_or(DEFAULT_ANGLE),
                        current.as_ref().is_some_and(|g| g.grain),
                    )),
                );
            }
            SpaceLookChoice::Custom => {
                self.set_space_gradient(
                    id,
                    Some(current.unwrap_or_else(|| SpaceGradient::starting(space.colour))),
                );
            }
        }
    }

    /// The space's own gradient changed by `change`: its current one, or a
    /// first one from its colour.
    pub fn edit_gradient(&self, id: &str, change: impl FnOnce(&mut SpaceGradient)) {
        let Some(space) = self.spaces().into_iter().find(|s| s.id == id) else {
            return;
        };
        let mut gradient = space
            .gradient
            .clone()
            .filter(|g| g.usable())
            .unwrap_or_else(|| SpaceGradient::starting(space.colour));
        change(&mut gradient);
        self.set_space_gradient(id, Some(gradient));
    }

    /// Back to a look as it was: Escape in the picker.
    pub fn restore_look(
        &self,
        id: &str,
        colour: i64,
        gradient: Option<SpaceGradient>,
        strength: Option<SpaceStrength>,
    ) {
        self.set_space_colour(id, colour);
        if gradient.is_some() {
            self.set_space_gradient(id, gradient);
        }
        self.set_space_strength(id, strength.unwrap_or(SpaceStrength::Subtle));
    }
}

// MARK: - drawing

/// A piece of chrome wearing the wash: the column, the strip, the ground
/// round the page. Each shows its own stretch of the one line that runs
/// across the window (see `span`).
struct Painted {
    browser: std::rc::Weak<Browser>,
    widget: gtk::glib::WeakRef<gtk::Widget>,
    class: String,
}

thread_local! {
    static PAINTED: RefCell<Vec<Painted>> = const { RefCell::new(Vec::new()) };
    static PROVIDER: RefCell<Option<gtk::CssProvider>> = const { RefCell::new(None) };
    static COUNT: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

/// This widget wears the space's wash from now on. Called as the window is
/// built; the wash is drawn again whenever the space, the look or the
/// window's size changes.
pub fn wears_wash(browser: &BrowserRef, widget: &impl IsA<gtk::Widget>) {
    let class = COUNT.with(|c| {
        let n = c.get();
        c.set(n + 1);
        format!("washed-{n}")
    });
    let widget = widget.as_ref().clone();
    widget.add_css_class(&class);
    PAINTED.with(|p| {
        p.borrow_mut().push(Painted {
            browser: Rc::downgrade(browser),
            widget: widget.downgrade(),
            class,
        })
    });
    // The window grew or shrank: each piece's stretch of the line moved.
    let resized = |_: &gtk::Widget, _: &gtk::gdk::Rectangle| repaint_soon();
    widget.connect_map(move |w| {
        resized(w, &gtk::gdk::Rectangle::new(0, 0, 0, 0));
    });
    repaint_soon();
}

thread_local! {
    /// Until when (monotonic µs) the wash tweens: a swipe's heading moved.
    static HEADING_TWEEN: std::cell::Cell<i64> = const { std::cell::Cell::new(0) };
}

/// The space a swipe is heading for changed: its wash comes on quick
/// (SpaceSwipe's `withAnimation(Motion.quick) { spaceHeading = id }`).
/// Only for this change: a window resized repaints too, and a tween there
/// would trail the edge.
pub fn heading_moved() {
    HEADING_TWEEN.with(|t| t.set(gtk::glib::monotonic_time() + 400_000));
    repaint_soon();
}

/// The rule that lets a piece's wash tween, while a heading moves.
fn wash_transition(class: &str, tweening: bool, reduced: bool) -> String {
    if !tweening || reduced {
        return String::new();
    }
    format!(".{class} {{ transition: background-image 140ms ease-out; }}\n")
}

/// Drawn again once the layout has settled, so every piece is measured
/// where it will be.
pub fn repaint_soon() {
    gtk::glib::idle_add_local_once(repaint);
}

/// The window's wash, every piece of chrome at once.
pub fn repaint() {
    let Some(display) = gtk::gdk::Display::default() else {
        return;
    };
    let dark = crate::style::dark();
    let mut css = String::new();
    PAINTED.with(|p| {
        p.borrow_mut().retain(|painted| {
            let (Some(browser), Some(widget)) =
                (painted.browser.upgrade(), painted.widget.upgrade())
            else {
                return false;
            };
            if std::env::var_os("SEARCH_TRACE").is_some() {
                let (f, room) = frame_of(&widget);
                eprintln!(
                    "[wash] {} {} {f:?} room={room:?} mapped={} classes={:?}",
                    painted.class,
                    widget.type_().name(),
                    widget.is_mapped(),
                    widget.css_classes()
                );
            }
            css.push_str(&piece(&browser, &widget, &painted.class, dark));
            css.push_str(&wash_transition(
                &painted.class,
                HEADING_TWEEN.with(|t| t.get()) > gtk::glib::monotonic_time(),
                crate::design::motion::reduced(),
            ));
            true
        })
    });
    PROVIDER.with(|p| {
        let mut p = p.borrow_mut();
        let provider = p.get_or_insert_with(|| {
            let provider = gtk::CssProvider::new();
            gtk::style_context_add_provider_for_display(
                &display,
                &provider,
                gtk::STYLE_PROVIDER_PRIORITY_USER + 2,
            );
            provider
        });
        provider.load_from_string(&css);
    });
    if std::env::var_os("SEARCH_TRACE").is_some() {
        let w = crate::windows::front();
        eprintln!(
            "[wash] spaces={:?} space={:?} look={:?}\n{css}",
            crate::prefs::with(|p| p.uses_spaces()),
            w.as_ref().map(|w| w.browser.space().name.clone()),
            w.as_ref().and_then(|w| w.browser.wash()),
        );
    }
}

/// One piece's rule: nothing at all, the colour at its strength, or its
/// stretch of the gradient.
fn piece(browser: &BrowserRef, widget: &gtk::Widget, class: &str, dark: bool) -> String {
    let Some(look) = browser.wash() else {
        return format!(".{class} {{ background-image: none; }}\n");
    };
    let strength = browser.wash_strength();
    let alpha = strength.opacity(dark);
    let grain = |gradient: &SpaceGradient| {
        if !gradient.grain {
            return String::new();
        }
        grain_file(strength.grain(dark))
            .map(|f| format!("url(\"file://{}\"), ", f.display()))
            .unwrap_or_default()
    };
    match look {
        SpaceLook::Colour(colour) => {
            let c = spaces::COLOURS[colour as usize];
            let toned = strength.tone(&OKLab::rgb(c.0, c.1, c.2), dark);
            let (r, g, b) = toned.srgb();
            format!(
                ".{class} {{ background-image: linear-gradient(rgba({},{},{},{alpha:.4}), rgba({},{},{},{alpha:.4})); }}\n",
                (r * 255.0).round() as i64,
                (g * 255.0).round() as i64,
                (b * 255.0).round() as i64,
                (r * 255.0).round() as i64,
                (g * 255.0).round() as i64,
                (b * 255.0).round() as i64,
            )
        }
        SpaceLook::Gradient(gradient) => {
            let (frame, room) = frame_of(widget);
            let (t0, t1) = gradient.span(frame, room);
            let lab: Vec<OKLab> = gradient
                .drawn()
                .into_iter()
                .map(|c| strength.tone(&c, dark))
                .collect();
            if lab.len() < 2 {
                return format!(".{class} {{ background-image: none; }}\n");
            }
            let count = 24;
            let stops: Vec<String> = (0..count)
                .map(|step| {
                    let s = step as f64 / (count - 1) as f64;
                    let t = (t0 + (t1 - t0) * s).clamp(0.0, 1.0);
                    let (r, g, b) = OKLab::along(&lab, t).srgb();
                    format!(
                        "rgba({},{},{},{alpha:.4}) {:.3}%",
                        (r * 255.0).round() as i64,
                        (g * 255.0).round() as i64,
                        (b * 255.0).round() as i64,
                        s * 100.0
                    )
                })
                .collect();
            format!(
                ".{class} {{ background-image: {}linear-gradient({}deg, {}); }}\n",
                grain(&gradient),
                gradient.angle.round() as i64,
                stops.join(", ")
            )
        }
    }
}

/// Where a piece sits in its window, and how big the window is.
fn frame_of(widget: &gtk::Widget) -> (Rect, (f64, f64)) {
    let Some(root) = widget.root() else {
        return (Rect::default(), (0.0, 0.0));
    };
    let room = (root.width() as f64, root.height() as f64);
    let at = widget
        .compute_point(&root, &gtk::graphene::Point::new(0.0, 0.0))
        .map(|p| (p.x() as f64, p.y() as f64))
        .unwrap_or((0.0, 0.0));
    (
        Rect {
            x: at.0,
            y: at.1,
            w: widget.width() as f64,
            h: widget.height() as f64,
        },
        room,
    )
}

/// The grain as a file the stylesheet can tile, written once per strength.
fn grain_file(opacity: f64) -> Option<std::path::PathBuf> {
    let side = 128usize;
    let folder = crate::store::cache_folder();
    let file = folder.join(format!("grain-{:.3}.png", opacity));
    if file.exists() {
        return Some(file);
    }
    std::fs::create_dir_all(&folder).ok()?;
    // Un-premultiplied, as a PNG holds it: white or black, the noise's own
    // alpha scaled by how much of the tile shows.
    let premultiplied = grain_pixels(side);
    let mut pixels = vec![0u8; side * side * 4];
    for i in 0..(side * side) {
        let a = premultiplied[i * 4 + 3];
        let light = premultiplied[i * 4] > 0;
        let ink: u8 = if light { 255 } else { 0 };
        pixels[i * 4] = ink;
        pixels[i * 4 + 1] = ink;
        pixels[i * 4 + 2] = ink;
        pixels[i * 4 + 3] = (a as f64 * opacity).round().clamp(0.0, 255.0) as u8;
    }
    let bytes = gtk::glib::Bytes::from_owned(pixels);
    let pixbuf = gtk::gdk_pixbuf::Pixbuf::from_bytes(
        &bytes,
        gtk::gdk_pixbuf::Colorspace::Rgb,
        true,
        8,
        side as i32,
        side as i32,
        side as i32 * 4,
    );
    pixbuf.savev(&file, "png", &[]).ok()?;
    Some(file)
}

/// The window's pieces follow the space, the look and the window's size.
pub fn watch(browser: &BrowserRef, window: &gtk::ApplicationWindow) {
    browser.watch(|_, e| {
        if matches!(e, Event::Space | Event::Tabs) {
            repaint_soon();
        }
    });
    for key in [
        "default-width",
        "default-height",
        "maximized",
        "fullscreened",
    ] {
        window.connect_notify_local(Some(key), |_, _| repaint_soon());
    }
    crate::prefs::watch(|k| {
        if matches!(k, "spaces" | "look" | "sidebar" | "layout.cards") {
            repaint_soon();
        }
    });
}

// MARK: - the picker

/// The dot every choice is drawn as: one size for all of them, with a ring
/// round the one chosen (ColourSwatches.dot).
pub const DOT: i32 = 22;
pub const PICKER_WIDTH: i32 = 288;

/// A swatch: a 22 dot filled by `fill`, 3 of padding and a ring when it is
/// the one the space wears.
fn swatch(
    name: &str,
    selected: bool,
    fill: impl Fn(&gtk::cairo::Context, f64, f64, bool) + 'static,
    run: impl Fn() + 'static,
) -> gtk::Button {
    let area = gtk::DrawingArea::new();
    area.set_content_width(DOT + 6);
    area.set_content_height(DOT + 6);
    let dark = crate::style::dark();
    area.set_draw_func(move |_, cr, w, h| {
        let (cx, cy) = (w as f64 / 2.0, h as f64 / 2.0);
        fill(cr, cx, cy, dark);
        if selected {
            let ink = if dark { 1.0 } else { 0.0 };
            cr.set_source_rgba(ink, ink, ink, 0.75);
            cr.set_line_width(1.5);
            cr.arc(cx, cy, DOT as f64 / 2.0 + 2.25, 0.0, std::f64::consts::TAU);
            let _ = cr.stroke();
        }
    });
    let button = gtk::Button::new();
    button.set_child(Some(&area));
    button.add_css_class("flat");
    button.add_css_class("swatch");
    button.set_tooltip_text(Some(name));
    button.update_property(&[gtk::accessible::Property::Label(name)]);
    button.connect_clicked(move |_| run());
    button
}

fn fill_circle(cr: &gtk::cairo::Context, cx: f64, cy: f64, rgb: (f64, f64, f64)) {
    cr.set_source_rgb(rgb.0, rgb.1, rgb.2);
    cr.arc(cx, cy, DOT as f64 / 2.0, 0.0, std::f64::consts::TAU);
    let _ = cr.fill();
}

/// The solid colours used by both the Space and tab group pickers: the
/// first is None, a ring with a stroke through it.
pub fn colour_swatches(selected: Option<i64>, choose: impl Fn(i64) + 'static) -> gtk::Box {
    let row = gtk::Box::new(gtk::Orientation::Horizontal, 10);
    let choose = Rc::new(choose);
    for index in 0..spaces::COLOURS.len() as i64 {
        let c = spaces::COLOURS[index as usize];
        let run = choose.clone();
        let button = swatch(
            spaces::COLOUR_NAMES[index as usize],
            selected == Some(index),
            move |cr, cx, cy, dark| {
                if index == 0 {
                    let faint = if dark { 1.0 } else { 0.0 };
                    cr.set_source_rgba(faint, faint, faint, 0.18);
                    cr.set_line_width(1.0);
                    cr.arc(cx, cy, DOT as f64 / 2.0, 0.0, std::f64::consts::TAU);
                    let _ = cr.stroke();
                    let half = (DOT as f64 - 4.0) / 2.0 / std::f64::consts::SQRT_2;
                    cr.move_to(cx - half, cy + half);
                    cr.line_to(cx + half, cy - half);
                    let _ = cr.stroke();
                } else {
                    fill_circle(cr, cx, cy, c);
                }
            },
            move || run(index),
        );
        row.append(&button);
    }
    row
}

/// A dot filled with a gradient, for the ready-made ones and the wells.
fn gradient_dot(cr: &gtk::cairo::Context, cx: f64, cy: f64, lab: &[OKLab]) {
    let r = DOT as f64 / 2.0;
    let pattern = gtk::cairo::LinearGradient::new(cx - r, cy - r, cx + r, cy + r);
    for step in 0..8 {
        let t = step as f64 / 7.0;
        let (red, green, blue) = OKLab::along(lab, t).srgb();
        pattern.add_color_stop_rgb(t, red, green, blue);
    }
    cr.arc(cx, cy, r, 0.0, std::f64::consts::TAU);
    let _ = cr.set_source(&pattern);
    let _ = cr.fill();
}

fn section(title: &str, content: &impl IsA<gtk::Widget>) -> gtk::Box {
    let column = gtk::Box::new(gtk::Orientation::Vertical, 8);
    let label = gtk::Label::new(Some(title));
    label.set_xalign(0.0);
    label.add_css_class("picker-title");
    column.append(&label);
    column.append(content);
    column
}

/// Subtle, Rich or Vivid, for the colour and the gradient alike, in a small
/// segmented row. With no colour there is nothing to strengthen: shown, but
/// not to be had.
fn strength_control(browser: &BrowserRef, id: &str) -> gtk::Box {
    let space = space_of(browser, id);
    let current = space.wash_strength();
    let off = space.look_choice() == SpaceLookChoice::None;
    let row = gtk::Box::new(gtk::Orientation::Horizontal, 0);
    row.add_css_class("segmented");
    for strength in SpaceStrength::ALL {
        let on = current == strength;
        let button = gtk::Button::with_label(strength.name());
        button.add_css_class("flat");
        button.add_css_class("segment");
        button.set_hexpand(true);
        if on {
            button.add_css_class("on");
        }
        let (b, id) = (browser.clone(), id.to_string());
        button.connect_clicked(move |_| {
            b.set_space_strength(&id, strength);
            reopen_picker(&b);
        });
        row.append(&button);
    }
    row.set_sensitive(!off);
    row.set_tooltip_text(Some(if off {
        "Choose a colour or a gradient first"
    } else {
        "How strongly the space's colour shows"
    }));
    row
}

fn space_of(browser: &BrowserRef, id: &str) -> Space {
    browser
        .spaces()
        .into_iter()
        .find(|s| s.id == id)
        .unwrap_or_else(|| browser.space())
}

/// The space's icon on its look, as large as the eye needs to see which it
/// is, and the look's name.
fn preview(browser: &BrowserRef, id: &str) -> gtk::Widget {
    let space = space_of(browser, id);
    let dark = crate::style::dark();
    let look = space.look();
    let strength = space.wash_strength();
    let area = gtk::DrawingArea::new();
    area.set_content_height(76);
    area.set_hexpand(true);
    area.add_css_class("picker-preview");
    area.set_draw_func(move |_, cr, w, h| {
        let (w, h) = (w as f64, h as f64);
        let radius = 12.0;
        rounded(cr, 0.0, 0.0, w, h, radius);
        let ground = if dark { 0.075 } else { 0.955 };
        cr.set_source_rgb(ground, ground, ground);
        let _ = cr.fill_preserve();
        match &look {
            Some(SpaceLook::Colour(colour)) => {
                let c = spaces::COLOURS[*colour as usize];
                let toned = strength.tone(&OKLab::rgb(c.0, c.1, c.2), dark);
                let (r, g, b) = toned.srgb();
                cr.set_source_rgba(r, g, b, strength.opacity(dark));
                let _ = cr.fill_preserve();
            }
            Some(SpaceLook::Gradient(gradient)) => {
                let lab: Vec<OKLab> = gradient
                    .drawn()
                    .into_iter()
                    .map(|c| strength.tone(&c, dark))
                    .collect();
                let ((sx, sy), (ex, ey)) = gradient.points(
                    Rect {
                        x: 0.0,
                        y: 0.0,
                        w,
                        h,
                    },
                    (0.0, 0.0),
                );
                let pattern = gtk::cairo::LinearGradient::new(sx * w, sy * h, ex * w, ey * h);
                for step in 0..24 {
                    let t = step as f64 / 23.0;
                    let (r, g, b) = OKLab::along(&lab, t).srgb();
                    pattern.add_color_stop_rgba(t, r, g, b, strength.opacity(dark));
                }
                let _ = cr.set_source(&pattern);
                let _ = cr.fill_preserve();
            }
            None => {}
        }
        let hair = if dark { 1.0 } else { 0.0 };
        cr.set_source_rgba(hair, hair, hair, 0.12);
        cr.set_line_width(1.0);
        let _ = cr.stroke();
    });
    let stack = gtk::Overlay::new();
    stack.set_child(Some(&area));
    let icon = gtk::Image::from_icon_name(spaces::gtk_icon(space.symbol()));
    icon.set_pixel_size(20);
    icon.set_halign(gtk::Align::Center);
    icon.set_valign(gtk::Align::Center);
    stack.add_overlay(&icon);
    let name = gtk::Label::new(Some(&space.look_name()));
    name.add_css_class("picker-title");
    name.set_halign(gtk::Align::Start);
    name.set_valign(gtk::Align::End);
    name.set_margin_start(10);
    name.set_margin_bottom(8);
    stack.add_overlay(&name);
    stack.update_property(&[gtk::accessible::Property::Label(&format!(
        "{}: {}",
        space.name,
        space.look_name()
    ))]);
    stack.upcast()
}

fn rounded(cr: &gtk::cairo::Context, x: f64, y: f64, w: f64, h: f64, r: f64) {
    let half = std::f64::consts::FRAC_PI_2;
    cr.new_sub_path();
    cr.arc(x + w - r, y + r, r, -half, 0.0);
    cr.arc(x + w - r, y + h - r, r, 0.0, half);
    cr.arc(x + r, y + h - r, r, half, std::f64::consts::PI);
    cr.arc(
        x + r,
        y + r,
        r,
        std::f64::consts::PI,
        1.5 * std::f64::consts::PI,
    );
    cr.close_path();
}

/// Up, up and right, right… the eight ways a gradient can run.
pub const DIRECTIONS: [(f64, &str, &str); 8] = [
    (0.0, "go-up-symbolic", "Up"),
    (45.0, "go-up-symbolic", "Up and right"),
    (90.0, "go-next-symbolic", "Right"),
    (135.0, "go-down-symbolic", "Down and right"),
    (180.0, "go-down-symbolic", "Down"),
    (225.0, "go-down-symbolic", "Down and left"),
    (270.0, "go-previous-symbolic", "Left"),
    (315.0, "go-up-symbolic", "Up and left"),
];

/// Which well the swatches below set: kept while the picker is up.
thread_local! {
    static WELL: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
    static SHOWN: RefCell<Option<(gtk::Popover, Before)>> = const { RefCell::new(None) };
    static CUSTOM_OPEN: std::cell::Cell<Option<bool>> = const { std::cell::Cell::new(None) };
}

/// What the space wore when the picker opened: Escape puts it back.
#[derive(Clone)]
struct Before {
    id: String,
    colour: i64,
    gradient: Option<SpaceGradient>,
    strength: Option<SpaceStrength>,
}

/// A gradient of one's own: the wells, every swatch, the direction and the
/// grain.
fn custom(browser: &BrowserRef, id: &str) -> gtk::Box {
    let space = space_of(browser, id);
    let gradient = space.shown_gradient();
    let column = gtk::Box::new(gtk::Orientation::Vertical, 12);

    let wells = gtk::Box::new(gtk::Orientation::Horizontal, 10);
    let well = WELL
        .with(|w| w.get())
        .min(gradient.colours.len().saturating_sub(1));
    for (index, hex) in gradient.colours.iter().enumerate() {
        let lab = OKLab::hex(hex).unwrap_or_default();
        let (b, _id) = (browser.clone(), id.to_string());
        let button = swatch(
            &format!("Colour {}", index + 1),
            well == index,
            move |cr, cx, cy, _| fill_circle(cr, cx, cy, lab.srgb()),
            move || {
                WELL.with(|w| w.set(index));
                reopen_picker(&b);
            },
        );
        wells.append(&button);
    }
    let count = gradient.colours.len();
    let (b, sid) = (browser.clone(), id.to_string());
    let round_button = if count < MOST {
        let button = round_icon("list-add-symbolic", "Add a Colour");
        button.connect_clicked(move |_| {
            b.edit_gradient(&sid, |g| {
                let last = g
                    .colours
                    .last()
                    .cloned()
                    .unwrap_or_else(|| SpaceGradient::swatches().remove(0).1);
                g.colours.push(last);
            });
            WELL.with(|w| w.set(count.min(MOST - 1)));
            reopen_picker(&b);
        });
        button
    } else {
        let button = round_icon("list-remove-symbolic", "Remove the Last Colour");
        button.connect_clicked(move |_| {
            b.edit_gradient(&sid, |g| {
                g.colours.pop();
            });
            WELL.with(|w| w.set(w.get().min(count.saturating_sub(2))));
            reopen_picker(&b);
        });
        button
    };
    wells.append(&round_button);
    column.append(&wells);

    let grid = gtk::Grid::new();
    grid.set_row_spacing(10);
    grid.set_column_spacing(10);
    for (at, (name, hex)) in SpaceGradient::swatches().into_iter().enumerate() {
        let lab = OKLab::hex(&hex).unwrap_or_default();
        let on = gradient.colours.get(well) == Some(&hex);
        let (b, sid, pick) = (browser.clone(), id.to_string(), hex.clone());
        let button = swatch(
            name,
            false,
            move |cr, cx, cy, _| {
                fill_circle(cr, cx, cy, lab.srgb());
                if on {
                    cr.set_source_rgb(1.0, 1.0, 1.0);
                    cr.set_line_width(2.0);
                    cr.move_to(cx - 4.0, cy);
                    cr.line_to(cx - 1.0, cy + 3.5);
                    cr.line_to(cx + 4.5, cy - 3.0);
                    let _ = cr.stroke();
                }
            },
            move || {
                let well = WELL.with(|w| w.get());
                let pick = pick.clone();
                b.edit_gradient(&sid, move |g| {
                    if well < g.colours.len() {
                        g.colours[well] = pick;
                    }
                });
                reopen_picker(&b);
            },
        );
        grid.attach(&button, (at % 7) as i32, (at / 7) as i32, 1, 1);
    }
    column.append(&grid);

    let ways = gtk::Box::new(gtk::Orientation::Horizontal, 0);
    ways.add_css_class("segmented");
    for (angle, icon, name) in DIRECTIONS {
        let on = gradient.angle.round() as i64 == angle as i64;
        let button = gtk::Button::new();
        let image = gtk::Image::from_icon_name(icon);
        image.set_pixel_size(10);
        // The diagonals have no icon of their own on the desktop: the
        // nearest arrow, turned.
        if angle % 90.0 != 0.0 {
            image.set_tooltip_text(Some(name));
        }
        button.set_child(Some(&image));
        button.add_css_class("flat");
        button.add_css_class("segment");
        button.set_tooltip_text(Some(name));
        button.set_hexpand(true);
        if on {
            button.add_css_class("on");
        }
        let (b, sid) = (browser.clone(), id.to_string());
        button.connect_clicked(move |_| {
            b.edit_gradient(&sid, |g| g.angle = angle);
            reopen_picker(&b);
        });
        ways.append(&button);
    }
    column.append(&ways);

    // On glass the glass's own Grain, above, is the grain there is.
    if !crate::prefs::with(|p| p.glass()) {
        let row = gtk::Box::new(gtk::Orientation::Horizontal, 8);
        let label = gtk::Label::new(Some("Grain"));
        label.set_hexpand(true);
        label.set_xalign(0.0);
        row.append(&label);
        let switch = gtk::Switch::new();
        switch.set_active(gradient.grain);
        switch.set_valign(gtk::Align::Center);
        let (b, sid) = (browser.clone(), id.to_string());
        switch.connect_state_set(move |_, on| {
            b.edit_gradient(&sid, |g| g.grain = on);
            gtk::glib::Propagation::Proceed
        });
        row.append(&switch);
        column.append(&row);
    }
    column
}

fn round_icon(icon: &str, name: &str) -> gtk::Button {
    let button = gtk::Button::from_icon_name(icon);
    button.add_css_class("flat");
    button.add_css_class("round-swatch");
    button.set_tooltip_text(Some(name));
    button.set_valign(gtk::Align::Center);
    button
}

/// One of the glass's amounts: its name, and under it a plain slider.
fn glass_slider(name: &str, value: f64, set: impl Fn(f64) + 'static) -> gtk::Box {
    let column = gtk::Box::new(gtk::Orientation::Vertical, 4);
    let label = gtk::Label::new(Some(name));
    label.set_xalign(0.0);
    column.append(&label);
    let slider = gtk::Scale::with_range(gtk::Orientation::Horizontal, 0.0, 1.0, 0.01);
    slider.set_draw_value(false);
    slider.set_value(value);
    slider.update_property(&[gtk::accessible::Property::Label(name)]);
    slider.connect_value_changed(move |s| set(s.value()));
    column.append(&slider);
    column
}

/// Colour…: everything a space can wear, in one popover by its icon. At the
/// top, the space's icon on its look and the look's name; under it the
/// colours with None, then the ready-made gradients, then a gradient of
/// one's own, folded until wanted. The ring is on what the space has. Every
/// pick is made to the space at once, so the window is the preview too; a
/// click elsewhere keeps it, Escape puts back what was there.
pub fn picker(browser: &BrowserRef, id: &str) -> gtk::Widget {
    let space = space_of(browser, id);
    let choice = space.look_choice();
    let column = gtk::Box::new(gtk::Orientation::Vertical, 16);
    column.add_css_class("look-picker");
    column.set_size_request(PICKER_WIDTH, -1);
    column.append(&preview(browser, id));

    let solid = match choice {
        SpaceLookChoice::None => Some(0),
        SpaceLookChoice::Colour(index) => Some(index),
        _ => None,
    };
    let (b, sid) = (browser.clone(), id.to_string());
    let colours = colour_swatches(solid, move |index| {
        b.choose_look(
            &sid,
            if index == 0 {
                SpaceLookChoice::None
            } else {
                SpaceLookChoice::Colour(index)
            },
        );
        reopen_picker(&b);
    });
    column.append(&section("Colour", &colours));

    let presets_row = gtk::Box::new(gtk::Orientation::Horizontal, 10);
    for (at, (name, preset)) in SpaceGradient::presets().into_iter().enumerate() {
        let lab = preset.drawn();
        let (b, sid) = (browser.clone(), id.to_string());
        let button = swatch(
            name,
            choice == SpaceLookChoice::Preset(at),
            move |cr, cx, cy, _| gradient_dot(cr, cx, cy, &lab),
            move || {
                b.choose_look(&sid, SpaceLookChoice::Preset(at));
                reopen_picker(&b);
            },
        );
        presets_row.append(&button);
    }
    column.append(&section("Gradient", &presets_row));
    column.append(&section("Strength", &strength_control(browser, id)));

    // With the window as glass (Settings › Appearance › Window › Glass):
    // how much of the colour lies over it, and its grain. For every space
    // alike, as the glass is the window's.
    if crate::prefs::with(|p| p.glass()) {
        let box_ = gtk::Box::new(gtk::Orientation::Vertical, 10);
        box_.append(&glass_slider(
            "Transparency",
            crate::prefs::with(|p| p.glass_clear()),
            |v| crate::prefs::with(|p| p.set_glass_clear(v)),
        ));
        box_.append(&glass_slider(
            "Grain",
            crate::prefs::with(|p| p.glass_grain()),
            |v| crate::prefs::with(|p| p.set_glass_grain(v)),
        ));
        column.append(&section("Glass", &box_));
    }

    let folded = gtk::Box::new(gtk::Orientation::Vertical, 12);
    let open = CUSTOM_OPEN
        .with(|c| c.get())
        .unwrap_or(choice == SpaceLookChoice::Custom);
    let head = gtk::Button::new();
    head.add_css_class("flat");
    head.add_css_class("picker-fold");
    let head_row = gtk::Box::new(gtk::Orientation::Horizontal, 6);
    let chevron = gtk::Image::from_icon_name(if open {
        "pan-down-symbolic"
    } else {
        "pan-end-symbolic"
    });
    chevron.set_pixel_size(9);
    head_row.append(&chevron);
    let head_text = gtk::Label::new(Some("Custom gradient"));
    head_row.append(&head_text);
    if choice == SpaceLookChoice::Custom {
        let dot = gtk::DrawingArea::new();
        dot.set_content_width(5);
        dot.set_content_height(5);
        dot.set_valign(gtk::Align::Center);
        let dark = crate::style::dark();
        dot.set_draw_func(move |_, cr, w, h| {
            let ink = if dark { 1.0 } else { 0.0 };
            cr.set_source_rgba(ink, ink, ink, 0.7);
            cr.arc(
                w as f64 / 2.0,
                h as f64 / 2.0,
                2.5,
                0.0,
                std::f64::consts::TAU,
            );
            let _ = cr.fill();
        });
        dot.update_property(&[gtk::accessible::Property::Label("Chosen")]);
        head_row.append(&dot);
    }
    head.set_child(Some(&head_row));
    let b = browser.clone();
    head.connect_clicked(move |_| {
        CUSTOM_OPEN.with(|c| c.set(Some(!c.get().unwrap_or(false))));
        reopen_picker(&b);
    });
    folded.append(&head);
    if open {
        folded.append(&custom(browser, id));
    }
    column.append(&folded);
    column.upcast()
}

/// The picker, shown by the space's icon where its menu was opened.
pub fn show_picker(browser: &BrowserRef) {
    show_picker_at(browser, None);
}

/// Where the space's menu was last opened: the icon.
thread_local! {
    static ANCHOR: RefCell<Option<gtk::Widget>> = const { RefCell::new(None) };
}

pub fn set_anchor(widget: Option<&gtk::Widget>) {
    ANCHOR.with(|a| *a.borrow_mut() = widget.cloned());
}

fn show_picker_at(browser: &BrowserRef, anchor: Option<gtk::Widget>) {
    let Some(window) = crate::windows::of(browser).map(|w| w.window.clone()) else {
        return;
    };
    close_picker();
    let space = browser.space();
    let before = Before {
        id: space.id.clone(),
        colour: space.colour,
        gradient: space.gradient.clone(),
        strength: space.strength,
    };
    let popover = gtk::Popover::new();
    popover.add_css_class("look-popover");
    popover.set_child(Some(&picker(browser, &space.id)));
    let at = anchor
        .or_else(|| ANCHOR.with(|a| a.borrow().clone()))
        .filter(|w| {
            w.root()
                .map(|r| r.upcast::<gtk::Widget>() == window.clone().upcast::<gtk::Widget>())
                .unwrap_or(false)
        });
    // Hung as PopoverSide says: beside the icon, out of the column's
    // side, with the point moved along so the arrow stands clear of the
    // popover's corner, and no arrow where none whole could point at an
    // icon that narrow (SpaceLookPopover.show).
    let (right, sidebar) = crate::prefs::with(|p| {
        (
            p.side_position() == crate::prefs::SidebarPosition::Right,
            p.sidebar(),
        )
    });
    let side = match (sidebar, right) {
        (true, false) => gtk::PositionType::Right,
        (true, true) => gtk::PositionType::Left,
        _ => gtk::PositionType::Top,
    };
    let (from, spot, pointed) = match at {
        Some(w) => {
            let r = crate::popover_side::Rect::new(
                0.0,
                0.0,
                f64::from(gtk::prelude::WidgetExt::width(&w)),
                f64::from(gtk::prelude::WidgetExt::height(&w)),
            );
            (w, r, true)
        }
        None => {
            // Nothing right-clicked (the picker asked for by itself, as
            // the headless steps do): upstream hangs it from a spot 24 in
            // from the foot of the content.
            let w: gtk::Widget = gtk::prelude::Cast::upcast(window.clone());
            let x = if sidebar && right {
                f64::from(gtk::prelude::WidgetExt::width(&w)) - 24.0
            } else {
                24.0
            };
            let y = f64::from(gtk::prelude::WidgetExt::height(&w)) - 24.0;
            let r = crate::popover_side::Rect::new(x.max(0.0), y.max(0.0), 1.0, 1.0);
            (w, r, false)
        }
    };
    // Escape puts back what the space had; a click elsewhere keeps it.
    let keys = gtk::EventControllerKey::new();
    let (b, undo) = (browser.clone(), before.clone());
    keys.connect_key_pressed(move |_, key, _, _| {
        if key == gtk::gdk::Key::Escape {
            b.restore_look(&undo.id, undo.colour, undo.gradient.clone(), undo.strength);
            close_picker();
            return gtk::glib::Propagation::Stop;
        }
        gtk::glib::Propagation::Proceed
    });
    popover.add_controller(keys);
    popover.connect_closed(|p| {
        let p = p.clone();
        SHOWN.with(|s| {
            let mut s = s.borrow_mut();
            if s.as_ref().is_some_and(|(shown, _)| shown == &p) {
                *s = None;
            }
        });
        CUSTOM_OPEN.with(|c| c.set(None));
        gtk::glib::idle_add_local_once(move || p.unparent());
    });
    SHOWN.with(|s| *s.borrow_mut() = Some((popover.clone(), before)));
    crate::popover_side::show(&popover, spot, &from, side, pointed);
}

/// A pick made: the picker is drawn again with the ring where it belongs,
/// keeping what it was put back to.
fn reopen_picker(browser: &BrowserRef) {
    let shown = SHOWN.with(|s| s.borrow().clone());
    let Some((popover, before)) = shown else {
        return;
    };
    popover.set_child(Some(&picker(browser, &before.id)));
}

pub fn close_picker() {
    let shown = SHOWN.with(|s| s.borrow_mut().take());
    if let Some((popover, _)) = shown {
        popover.popdown();
        popover.unparent();
    }
}

/// The picker's own look, beside the rest of the sheet.
pub const CSS: &str = "
.look-picker { padding: 16px; }
.picker-title { font-size: 11px; font-weight: 500; color: @search_muted; }
.picker-preview { border-radius: 12px; }
.look-picker button.swatch { padding: 0; min-width: 0; min-height: 0; background: none; border: none; box-shadow: none; }
.look-picker button.round-swatch { padding: 0; min-width: 28px; min-height: 28px; border-radius: 999px; background: @search_hover; }
.look-picker .segmented { padding: 2px; border-radius: 7px; background: @search_hover; }
.look-picker button.segment { padding: 2px 6px; min-height: 22px; font-size: 11px; color: @search_muted; background: none; border: none; box-shadow: none; }
.look-picker button.segment.on { background: @search_ground; border-radius: 5px; color: @search_ink; font-weight: 500; }
.look-picker button.picker-fold { padding: 0; background: none; border: none; box-shadow: none; color: @search_muted; font-size: 11px; font-weight: 500; }
";

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_wash_tweens_on_quick_only_while_a_heading_moves() {
        assert_eq!(
            wash_transition("washed-0", true, false),
            ".washed-0 { transition: background-image 140ms ease-out; }\n"
        );
        assert_eq!(wash_transition("washed-0", false, false), "");
        assert_eq!(wash_transition("washed-0", true, true), "");
    }


    const BLUE: &str = "#4285F5";
    const ORANGE: &str = "#F59E33";
    const VIOLET: &str = "#9E66E6";

    fn space(colour: i64) -> Space {
        Space {
            id: "6F1C2D3E-0000-4000-8000-000000000002".into(),
            name: "Studio".into(),
            colour,
            icon: None,
            shares_sign_ins: None,
            downloads: None,
            profile: None,
            gradient: None,
            strength: None,
        }
    }

    // MARK: - stored

    /// A list from before gradients reads as it did, and is written back the
    /// same: no "gradient" key appears.
    #[test]
    fn old_spaces_read_and_write_as_before() {
        let old = r#"[{"id":"00000000-0000-0000-0000-000000000001","name":"Personal","colour":0},{"colour":2,"icon":"leaf","id":"6F1C2D3E-0000-4000-8000-000000000002","name":"Work","sharesSignIns":true}]"#;
        let spaces: Vec<Space> = serde_json::from_str(old).unwrap();
        assert_eq!(
            spaces.iter().map(|s| s.name.as_str()).collect::<Vec<_>>(),
            ["Personal", "Work"]
        );
        assert!(spaces[0].gradient.is_none());
        assert!(spaces[1].gradient.is_none());
        assert_eq!(spaces[0].look(), None);
        assert_eq!(spaces[1].look(), Some(SpaceLook::Colour(2)));
        let written = serde_json::to_string(&spaces).unwrap();
        assert!(!written.contains("gradient"), "{written}");
    }

    #[test]
    fn a_gradient_goes_and_comes_back() {
        let mut s = space(3);
        s.gradient = Some(SpaceGradient::made(
            vec![BLUE.into(), ORANGE.into(), VIOLET.into()],
            45.0,
            true,
        ));
        let back: Space = serde_json::from_str(&serde_json::to_string(&s).unwrap()).unwrap();
        assert_eq!(back, s);
        assert_eq!(back.colour, 3, "the colour is kept beside it");
        assert_eq!(
            back.look(),
            Some(SpaceLook::Gradient(s.gradient.clone().unwrap()))
        );
    }

    #[test]
    fn missing_fields_take_their_defaults() {
        let gradient: SpaceGradient =
            serde_json::from_str(r##"{"colours":["#4285F5","#F59E33"]}"##).unwrap();
        assert_eq!(gradient.angle, DEFAULT_ANGLE);
        assert!(!gradient.grain);
        assert!(gradient.usable());
    }

    /// A gradient that doesn't read — damaged, or from a newer Search that
    /// writes it otherwise — costs the space its gradient, never the list.
    #[test]
    fn a_damaged_gradient_never_costs_the_list() {
        for damaged in [
            "5",
            r#""x""#,
            r#"{"colours":"red"}"#,
            r##"{"colours":["#12"],"angle":"wide"}"##,
            r#"{"colours":[1,2]}"#,
            "[]",
            "null",
        ] {
            let text = format!(
                r#"[{{"id":"00000000-0000-0000-0000-000000000001","name":"Personal","colour":4,"gradient":{damaged}}}]"#
            );
            let spaces: Vec<Space> = serde_json::from_str(&text).unwrap_or_else(|e| {
                panic!("{damaged}: {e}");
            });
            assert_eq!(spaces.len(), 1, "{damaged}");
            assert_eq!(
                spaces[0].look(),
                Some(SpaceLook::Colour(4)),
                "falls back to the colour: {damaged}"
            );
        }
    }

    #[test]
    fn fewer_than_two_colours_is_the_colour_and_more_than_three_are_three() {
        let mut s = space(1);
        s.gradient = Some(SpaceGradient::new(vec![BLUE.into()]));
        assert_eq!(s.look(), Some(SpaceLook::Colour(1)));
        s.gradient = Some(SpaceGradient::new(vec![BLUE.into(), "nonsense".into()]));
        assert_eq!(s.look(), Some(SpaceLook::Colour(1)));
        s.colour = 0;
        assert_eq!(s.look(), None, "no colour and no usable gradient: nothing");
        s.gradient = Some(SpaceGradient::new(vec![
            BLUE.into(),
            ORANGE.into(),
            VIOLET.into(),
            BLUE.into(),
        ]));
        assert_eq!(s.gradient.as_ref().unwrap().drawn().len(), 3);
    }

    // MARK: - colour

    #[test]
    fn oklab_goes_back_to_the_same_colour() {
        let mut hexes: Vec<String> = SpaceGradient::swatches()
            .into_iter()
            .map(|(_, h)| h)
            .collect();
        for extra in [
            "#000000", "#FFFFFF", "#FF0000", "#00FF00", "#0000FF", "#7F7F7F", BLUE,
        ] {
            hexes.push(extra.into());
        }
        for hex in hexes {
            assert_eq!(
                OKLab::hex(&hex).map(|c| c.to_hex()),
                Some(hex.to_uppercase())
            );
        }
        assert!(OKLab::hex("#12345").is_none());
        assert!(OKLab::hex("#GGGGGG").is_none());
        assert!((OKLab::hex("ffffff").unwrap().l - 1.0).abs() < 1e-4);
        assert!(OKLab::hex("#000000").unwrap().l.abs() < 1e-4);
    }

    /// Ends are the colours themselves; the middle of blue to orange is as
    /// coloured as they are, where a plain mix would go grey.
    #[test]
    fn the_middle_is_no_greyer_than_the_ends() {
        let ends = SpaceGradient::new(vec![BLUE.into(), ORANGE.into()]).drawn();
        assert_eq!(OKLab::along(&ends, 0.0).to_hex(), ends[0].to_hex());
        assert_eq!(OKLab::along(&ends, 1.0).to_hex(), ends[1].to_hex());
        let middle = OKLab::along(&ends, 0.5);
        assert!(middle.chroma() >= ends[0].chroma().min(ends[1].chroma()) * 0.99);
        let plain = OKLab {
            l: (ends[0].l + ends[1].l) / 2.0,
            a: (ends[0].a + ends[1].a) / 2.0,
            b: (ends[0].b + ends[1].b) / 2.0,
        };
        assert!(
            plain.chroma() < middle.chroma() * 0.5,
            "a straight mix would have gone grey"
        );
        let mut last = ends[0].l;
        for step in 1..=20 {
            let l = OKLab::along(&ends, step as f64 / 20.0).l;
            assert!(((l - last) - (ends[1].l - ends[0].l) / 20.0).abs() < 1e-9);
            last = l;
        }
    }

    /// Neighbouring stops are close enough that the blend between them can't
    /// show as a band or a kink, for every preset.
    #[test]
    fn stops_are_even_and_close() {
        for (name, preset) in SpaceGradient::presets() {
            let stops = preset.stops(24, SpaceStrength::Subtle, false);
            assert_eq!(stops.len(), 24, "{name}");
            assert_eq!(stops.first().unwrap().0, 0.0);
            assert_eq!(stops.last().unwrap().0, 1.0);
            let drawn = preset.drawn();
            let lab: Vec<OKLab> = (0..24)
                .map(|i| OKLab::along(&drawn, i as f64 / 23.0))
                .collect();
            for pair in lab.windows(2) {
                let (a, b) = (pair[0], pair[1]);
                let d = ((a.l - b.l).powi(2) + (a.a - b.a).powi(2) + (a.b - b.b).powi(2)).sqrt();
                assert!(d < 0.03, "{name}");
            }
        }
    }

    /// Whatever is picked, what is drawn sits in the band of the plain
    /// colours' lightness, with no more chroma than they have.
    #[test]
    fn every_colour_is_held_to_the_washs_band() {
        let extremes = [
            "#000000", "#FFFFFF", "#FF0000", "#00FF00", "#0000FF", "#FFFF00", "#00FFFF", "#FF00FF",
        ];
        let swatches: Vec<String> = SpaceGradient::swatches()
            .into_iter()
            .map(|(_, h)| h)
            .collect();
        for hex in extremes.iter().map(|s| s.to_string()).chain(swatches) {
            let held = OKLab::hex(&hex).unwrap().held();
            assert!(
                (LIGHTNESS_LOW..=LIGHTNESS_HIGH).contains(&held.l),
                "{hex}: {}",
                held.l
            );
            assert!(held.chroma() <= MOST_CHROMA + 1e-9, "{hex}");
        }
        // The plain colours are already in it: the band is theirs.
        for c in spaces::COLOURS.iter().skip(1) {
            let lab = OKLab::rgb(c.0, c.1, c.2);
            assert!(
                (LIGHTNESS_LOW..=LIGHTNESS_HIGH).contains(&lab.l),
                "{}",
                lab.l
            );
        }
    }

    fn luminance(c: (f64, f64, f64)) -> f64 {
        fn lin(v: f64) -> f64 {
            if v <= 0.04045 {
                v / 12.92
            } else {
                ((v + 0.055) / 1.055).powf(2.4)
            }
        }
        0.2126 * lin(c.0) + 0.7152 * lin(c.1) + 0.0722 * lin(c.2)
    }

    fn ratio(a: f64, b: f64) -> f64 {
        (a.max(b) + 0.05) / (a.min(b) + 0.05)
    }

    fn over(base: (f64, f64, f64), top: (f64, f64, f64), alpha: f64) -> (f64, f64, f64) {
        (
            base.0 * (1.0 - alpha) + top.0 * alpha,
            base.1 * (1.0 - alpha) + top.1 * alpha,
            base.2 * (1.0 - alpha) + top.2 * alpha,
        )
    }

    /// The contrast the chrome is drawn for, checked on the ground washed at
    /// full strength with the worst colours there are: the live tab's grey
    /// and the one under the pointer stay as far from the ground as with the
    /// plain colours, and the ink keeps far more than AA.
    #[test]
    fn the_greys_and_the_ink_keep_their_contrast() {
        let plain: Vec<(f64, f64, f64)> = spaces::COLOURS.iter().skip(1).copied().collect();
        let mut picked: Vec<(f64, f64, f64)> = [
            "#000000", "#FFFFFF", "#FF0000", "#00FF00", "#0000FF", "#FFFF00",
        ]
        .iter()
        .map(|h| OKLab::hex(h).unwrap().held().srgb())
        .collect();
        for (_, preset) in SpaceGradient::presets() {
            let drawn = preset.drawn();
            for i in 0..=10 {
                picked.push(OKLab::along(&drawn, i as f64 / 10.0).srgb());
            }
        }
        let grounds = [
            (0.955, 0.895, 0.915, 0.09, spaces::WASH_LIGHT),
            (1.0, 0.937, 0.965, 0.09, spaces::WASH_LIGHT),
            (0.075, 0.155, 0.13, 0.93, spaces::WASH_DARK),
            (0.11, 0.175, 0.15, 0.93, spaces::WASH_DARK),
        ];
        for (ground, live, hover, ink, alpha) in grounds {
            let step = |colour: (f64, f64, f64), grey: f64| {
                ratio(
                    luminance(over((ground, ground, ground), colour, alpha)),
                    luminance((grey, grey, grey)),
                )
            };
            let worst = |grey: f64| {
                plain
                    .iter()
                    .map(|c| step(*c, grey))
                    .fold(f64::MAX, f64::min)
            };
            let (wl, wh, wi) = (worst(live), worst(hover), worst(ink));
            for colour in &picked {
                assert!(step(*colour, live) >= wl * 0.97, "live tab on {ground}");
                assert!(step(*colour, hover) >= wh * 0.97, "hover on {ground}");
                assert!(step(*colour, ink) >= wi * 0.97, "ink on {ground}");
                assert!(step(*colour, ink) > 7.0, "ink, AAA, on {ground}");
            }
        }
    }

    // MARK: - strength

    /// A list from before strengths reads as Subtle and is written back
    /// without a "strength" key; Subtle chosen is kept as none.
    #[test]
    fn old_spaces_are_subtle_and_a_strength_is_kept_only_when_chosen() {
        let old = r##"[{"id":"00000000-0000-0000-0000-000000000001","name":"Personal","colour":2,"gradient":{"colours":["#4285F5","#F59E33"]}}]"##;
        let spaces: Vec<Space> = serde_json::from_str(old).unwrap();
        assert!(spaces[0].strength.is_none());
        assert_eq!(spaces[0].wash_strength(), SpaceStrength::Subtle);
        assert!(!serde_json::to_string(&spaces).unwrap().contains("strength"));

        let mut s = space(3);
        s.strength = Some(SpaceStrength::Vivid);
        let back: Space = serde_json::from_str(&serde_json::to_string(&s).unwrap()).unwrap();
        assert_eq!(back.strength, Some(SpaceStrength::Vivid));
        assert_eq!(back, s);
    }

    /// A strength that doesn't read — damaged, or one a newer Search adds —
    /// is Subtle, never the end of the list.
    #[test]
    fn a_damaged_strength_never_costs_the_list() {
        for damaged in ["5", r#""ultra""#, "null", "{}", "[]", r#""VIVID""#] {
            let text = format!(
                r#"[{{"id":"00000000-0000-0000-0000-000000000001","name":"Personal","colour":4,"strength":{damaged}}}]"#
            );
            let spaces: Vec<Space> = serde_json::from_str(&text).unwrap();
            assert_eq!(spaces.len(), 1, "{damaged}");
            assert_eq!(
                spaces[0].wash_strength(),
                SpaceStrength::Subtle,
                "{damaged}"
            );
            assert_eq!(spaces[0].look(), Some(SpaceLook::Colour(4)), "{damaged}");
        }
        let rich: Vec<Space> = serde_json::from_str(
            r#"[{"id":"00000000-0000-0000-0000-000000000001","name":"P","colour":1,"strength":"rich"}]"#,
        )
        .unwrap();
        assert_eq!(rich[0].wash_strength(), SpaceStrength::Rich);
    }

    /// Subtle draws exactly as before strengths: the same stops, opacity and
    /// grain, and a plain colour as itself.
    #[test]
    fn subtle_is_the_wash_as_it_was() {
        for (_, preset) in SpaceGradient::presets() {
            for dark in [false, true] {
                assert_eq!(
                    preset.stops(24, SpaceStrength::Subtle, dark),
                    preset.stops(24, SpaceStrength::Subtle, dark)
                );
                for (_, lab) in preset.stops(24, SpaceStrength::Subtle, dark) {
                    assert_eq!(SpaceStrength::Subtle.tone(&lab, dark), lab);
                }
            }
        }
        assert_eq!(SpaceStrength::Subtle.opacity(false), spaces::WASH_LIGHT);
        assert_eq!(SpaceStrength::Subtle.opacity(true), spaces::WASH_DARK);
        assert_eq!(SpaceStrength::Subtle.grain(false), GRAIN_LIGHT);
        for dark in [false, true] {
            assert!(SpaceStrength::Subtle.opacity(dark) < SpaceStrength::Rich.opacity(dark));
            assert!(SpaceStrength::Rich.opacity(dark) < SpaceStrength::Vivid.opacity(dark));
        }
    }

    /// Rich and Vivid at their worst: every colour there is, toned and
    /// washed at full strength over the column's ground and the white, in
    /// the light and the dark.
    #[test]
    fn rich_and_vivid_keep_the_chrome_legible() {
        let mut picked: Vec<OKLab> = spaces::COLOURS
            .iter()
            .skip(1)
            .map(|c| OKLab::rgb(c.0, c.1, c.2))
            .collect();
        picked.extend(
            SpaceGradient::swatches()
                .iter()
                .map(|(_, h)| OKLab::hex(h).unwrap().held()),
        );
        let mut hue = 0.0;
        while hue < 360.0 {
            for lightness in [LIGHTNESS_LOW, LIGHTNESS_HIGH] {
                picked.push(OKLab::of(lightness, MOST_CHROMA, hue).held());
            }
            hue += 15.0;
        }
        picked.extend(
            [
                "#000000", "#FFFFFF", "#FF0000", "#00FF00", "#0000FF", "#FFFF00",
            ]
            .iter()
            .map(|h| OKLab::hex(h).unwrap().held()),
        );
        // (ground, ink, quiet title as alpha, live, pointer, the opaque
        // quiet grey; dark?)
        let grounds = [
            (0.955, 0.09, 0.4241, 0.0628, 0.0419, 0.55, false),
            (1.0, 0.09, 0.45, 0.063, 0.035, 0.55, false),
            (0.075, 0.93, 0.5459, 0.0865, 0.0595, 0.58, true),
            (0.11, 0.93, 0.5281, 0.073, 0.045, 0.58, true),
        ];
        for strength in [SpaceStrength::Rich, SpaceStrength::Vivid] {
            for (ground, ink, quiet, live, hover, opaque_quiet, dark) in grounds {
                let shade = if dark { 1.0 } else { 0.0 };
                let g = (ground, ground, ground);
                let plain_quiet = ratio(
                    luminance(g),
                    luminance((opaque_quiet, opaque_quiet, opaque_quiet)),
                );
                let plain_live = ratio(
                    luminance(g),
                    luminance(over(g, (shade, shade, shade), live)),
                );
                let plain_hover = ratio(
                    luminance(g),
                    luminance(over(g, (shade, shade, shade), hover)),
                );
                let mut colours: Vec<(f64, f64, f64)> = picked
                    .iter()
                    .map(|c| strength.tone(c, dark).srgb())
                    .collect();
                for (_, preset) in SpaceGradient::presets() {
                    let toned: Vec<OKLab> = preset
                        .drawn()
                        .iter()
                        .map(|c| strength.tone(c, dark))
                        .collect();
                    for i in 0..=10 {
                        colours.push(OKLab::along(&toned, i as f64 / 10.0).srgb());
                    }
                }
                for colour in colours {
                    let washed = over(g, colour, strength.opacity(dark));
                    let lum = luminance(washed);
                    let what = format!("{:?} on {ground}", strength);
                    let own = ratio(lum, luminance((ink, ink, ink)));
                    let other = ratio(
                        lum,
                        if dark {
                            luminance((0.09, 0.09, 0.09))
                        } else {
                            luminance((0.93, 0.93, 0.93))
                        },
                    );
                    assert!(own > other * 2.0, "the ink stays the window's own: {what}");
                    assert!(own > 7.0, "ink, AAA: {what}");
                    let title = ratio(lum, luminance(over(washed, (shade, shade, shade), quiet)));
                    assert!(
                        title >= plain_quiet * (if dark { 0.68 } else { 0.9 }),
                        "quiet title: {what}"
                    );
                    assert!(title > if dark { 4.0 } else { 2.6 }, "quiet title: {what}");
                    let live_step =
                        ratio(lum, luminance(over(washed, (shade, shade, shade), live)));
                    assert!(live_step >= plain_live * 0.93, "live tab: {what}");
                    let hover_step =
                        ratio(lum, luminance(over(washed, (shade, shade, shade), hover)));
                    assert!(hover_step >= plain_hover * 0.97, "pointer: {what}");
                }
            }
        }
    }

    /// Stronger is richer: Vivid's ground carries more colour than Subtle's
    /// in both appearances, so the choice is worth having.
    #[test]
    fn vivid_is_richer_than_subtle() {
        let washed = |strength: SpaceStrength, lab: &OKLab, dark: bool| {
            let ground = if dark { 0.075 } else { 0.955 };
            let (r, g, b) = strength.tone(lab, dark).srgb();
            let a = strength.opacity(dark);
            OKLab::rgb(
                ground * (1.0 - a) + r * a,
                ground * (1.0 - a) + g * a,
                ground * (1.0 - a) + b * a,
            )
        };
        for (name, hex) in SpaceGradient::swatches().into_iter().take(12) {
            let lab = OKLab::hex(&hex).unwrap().held();
            for dark in [false, true] {
                assert!(
                    washed(SpaceStrength::Vivid, &lab, dark).chroma()
                        > washed(SpaceStrength::Subtle, &lab, dark).chroma() * 2.0,
                    "{name}"
                );
                assert!(
                    washed(SpaceStrength::Rich, &lab, dark).chroma()
                        > washed(SpaceStrength::Subtle, &lab, dark).chroma() * 1.5,
                    "{name}"
                );
            }
        }
    }

    /// One line across the window: the column at the left edge shows the
    /// window's first stretch of it, not the whole of it squeezed in.
    #[test]
    fn it_runs_across_the_window() {
        let room = (1000.0, 600.0);
        let down = SpaceGradient::made(vec![BLUE.into(), ORANGE.into()], 180.0, false);
        let whole = down.points(
            Rect {
                x: 0.0,
                y: 0.0,
                w: room.0,
                h: room.1,
            },
            room,
        );
        assert!((whole.0.0 - 0.5).abs() < 1e-9);
        assert!(whole.0.1.abs() < 1e-9);
        assert!((whole.1.0 - 0.5).abs() < 1e-9);
        assert!((whole.1.1 - 1.0).abs() < 1e-9);
        let right = SpaceGradient::made(vec![BLUE.into(), ORANGE.into()], 90.0, false);
        let column = right.points(
            Rect {
                x: 0.0,
                y: 0.0,
                w: 250.0,
                h: 600.0,
            },
            room,
        );
        assert!(column.0.0.abs() < 1e-9);
        assert!(
            (column.1.0 - 4.0).abs() < 1e-9,
            "the column is a quarter of the way"
        );
        let bar = right.points(
            Rect {
                x: 250.0,
                y: 0.0,
                w: 750.0,
                h: 30.0,
            },
            room,
        );
        assert!(
            (bar.0.0 + 1.0 / 3.0).abs() < 1e-9,
            "the bar carries on where the column stopped"
        );
        // Diagonal: long enough that the window's far corners fall square on
        // the line's ends, as in CSS — the corners get the end colours.
        let diagonal = SpaceGradient::made(vec![BLUE.into(), ORANGE.into()], 135.0, false).points(
            Rect {
                x: 0.0,
                y: 0.0,
                w: room.0,
                h: room.1,
            },
            room,
        );
        let start = (diagonal.0.0 * room.0, diagonal.0.1 * room.1);
        let end = (diagonal.1.0 * room.0, diagonal.1.1 * room.1);
        let along = (end.0 - start.0, end.1 - start.1);
        let t = |p: (f64, f64)| {
            ((p.0 - start.0) * along.0 + (p.1 - start.1) * along.1)
                / (along.0 * along.0 + along.1 * along.1)
        };
        assert!(t((0.0, 0.0)).abs() < 1e-9);
        assert!((t((room.0, room.1)) - 1.0).abs() < 1e-9);
        assert!((diagonal.0.0 + diagonal.1.0 - 1.0).abs() < 1e-9);
        // Off screen, with no window: the box is its own.
        let alone = down.points(
            Rect {
                x: 40.0,
                y: 40.0,
                w: 200.0,
                h: 100.0,
            },
            (0.0, 0.0),
        );
        assert!(alone.0.1.abs() < 1e-9);
        assert!((alone.1.1 - 1.0).abs() < 1e-9);
    }

    /// `span`: the stretch of the window's gradient a box shows, which is
    /// what a drawing of the box's own runs between.
    #[test]
    fn a_box_shows_its_own_stretch_of_the_line() {
        let room = (1000.0, 600.0);
        let right = SpaceGradient::made(vec![BLUE.into(), ORANGE.into()], 90.0, false);
        let whole = right.span(
            Rect {
                x: 0.0,
                y: 0.0,
                w: room.0,
                h: room.1,
            },
            room,
        );
        assert!(whole.0.abs() < 1e-9 && (whole.1 - 1.0).abs() < 1e-9);
        let column = right.span(
            Rect {
                x: 0.0,
                y: 0.0,
                w: 250.0,
                h: 600.0,
            },
            room,
        );
        assert!(column.0.abs() < 1e-9, "{column:?}");
        assert!((column.1 - 0.25).abs() < 1e-9, "{column:?}");
        let bar = right.span(
            Rect {
                x: 250.0,
                y: 0.0,
                w: 750.0,
                h: 30.0,
            },
            room,
        );
        assert!((bar.0 - 0.25).abs() < 1e-9, "{bar:?}");
        assert!((bar.1 - 1.0).abs() < 1e-9, "{bar:?}");
    }

    /// The grain is the same noise every launch, half light and half dark.
    #[test]
    fn the_grain_is_the_same_noise_every_launch() {
        let a = grain_pixels(128);
        let b = grain_pixels(128);
        assert_eq!(a, b);
        assert_eq!(a.len(), 128 * 128 * 4);
        let light = a.chunks(4).filter(|p| p[0] > 0).count();
        assert!(
            (light as f64 / (128.0 * 128.0) - 0.5).abs() < 0.05,
            "half of it lighter: {light}"
        );
    }

    /// A space's strength is kept only when chosen, follows the space on
    /// screen, and survives a colour or a gradient being picked.
    /// (SpaceGradientTests.testTheStrengthIsSetAndFollowsTheSpaceOnScreen)
    #[test]
    fn the_strength_is_set_and_follows_the_space_on_screen() {
        crate::move_picked::tests::on_webkit(|| {
            let (b, first, second, put_back) = two_spaces();
            b.set_space_strength(&second, SpaceStrength::Vivid);
            assert_eq!(
                b.wash_strength(),
                SpaceStrength::Subtle,
                "the space on screen is still Subtle"
            );
            b.switch_space(&second);
            assert_eq!(b.wash_strength(), SpaceStrength::Vivid);
            b.choose_look(&second, SpaceLookChoice::Preset(0));
            assert_eq!(
                b.wash_strength(),
                SpaceStrength::Vivid,
                "for a gradient as for a colour"
            );
            b.choose_look(&second, SpaceLookChoice::Colour(3));
            assert_eq!(
                b.wash_strength(),
                SpaceStrength::Vivid,
                "picking another colour keeps it"
            );
            b.set_space_strength(&second, SpaceStrength::Subtle);
            assert_eq!(b.space().strength, None, "Subtle is kept as none");
            b.set_space_strength(&second, SpaceStrength::Rich);
            b.restore_look(&second, 3, None, None);
            assert_eq!(
                b.wash_strength(),
                SpaceStrength::Subtle,
                "Escape puts back what it had"
            );
            crate::prefs::with(|p| p.set_uses_spaces(false));
            assert_eq!(
                b.wash_strength(),
                SpaceStrength::Subtle,
                "no wash, nothing to strengthen"
            );
            let _ = first;
            put_back();
        });
    }

    /// The wash is the gradient while there is one, the colour when there
    /// isn't, and nothing at all with spaces off.
    /// (SpaceGradientTests.testTheWashFollowsTheGradientAndFallsBackToTheColour)
    #[test]
    fn the_wash_follows_the_gradient_and_falls_back_to_the_colour() {
        crate::move_picked::tests::on_webkit(|| {
            let (b, first, second, put_back) = two_spaces();
            let gradient = SpaceGradient::made(vec![BLUE.into(), VIOLET.into()], 90.0, true);
            b.set_space_gradient(&second, Some(gradient.clone()));
            assert_eq!(b.wash(), None, "the space on screen has neither");
            b.switch_space(&second);
            assert_eq!(b.wash(), Some(SpaceLook::Gradient(gradient.clone())));
            assert_eq!(b.wash_colour(), None);

            b.set_space_gradient(&second, None);
            assert_eq!(
                b.wash(),
                Some(SpaceLook::Colour(2)),
                "removed: back to its colour"
            );
            b.set_space_gradient(
                &second,
                Some(SpaceGradient::made(vec![BLUE.into()], 90.0, false)),
            );
            assert_eq!(
                b.wash(),
                Some(SpaceLook::Colour(2)),
                "one colour is no gradient"
            );

            b.set_space_gradient(&second, Some(gradient.clone()));
            b.set_space_colour(&second, 4);
            assert_eq!(
                b.wash(),
                Some(SpaceLook::Colour(4)),
                "a colour picked replaces the gradient"
            );
            assert_eq!(b.space().gradient, None);

            // Upstream also asks `makingSpace` here: the card for a new space
            // has no wash yet. The column makes a space in a dialog
            // (windows.rs, New Space), so there is no card to wash; it comes
            // with SpaceSwipe's spaceHeading.
            b.set_space_gradient(&second, Some(gradient));
            crate::prefs::with(|p| p.set_uses_spaces(false));
            assert_eq!(b.wash(), None, "spaces off, no wash");
            crate::prefs::with(|p| p.set_uses_spaces(true));
            b.switch_space(&first);
            assert_eq!(b.wash(), None);
            put_back();
        });
    }

    /// The picker: what it rings, what its preview says, and what each
    /// choice does to the space. One item in the space's menu opens it.
    /// (SpaceGradientTests.testThePickerChoosesAndNamesTheLook)
    #[test]
    fn the_picker_chooses_and_names_the_look() {
        crate::move_picked::tests::on_webkit(|| {
            let (b, first, _second, put_back) = two_spaces();
            let id = first;
            b.set_space_colour(&id, 0);
            assert_eq!(b.space().look_choice(), SpaceLookChoice::None);
            assert_eq!(b.space().look_name(), "No colour");

            b.choose_look(&id, SpaceLookChoice::Colour(2));
            assert_eq!(b.space().look_choice(), SpaceLookChoice::Colour(2));
            assert_eq!(b.space().look_name(), "Green");

            b.choose_look(&id, SpaceLookChoice::Custom);
            assert_eq!(
                b.space().gradient,
                Some(SpaceGradient::starting(2)),
                "a first gradient, from its colour"
            );
            assert_eq!(b.space().look_choice(), SpaceLookChoice::Custom);
            assert_eq!(b.space().colour, 2, "the colour kept beside it");

            b.edit_gradient(&id, |g| {
                g.angle = 270.0;
                g.grain = true;
            });
            b.choose_look(&id, SpaceLookChoice::Preset(3));
            assert_eq!(b.space().look_choice(), SpaceLookChoice::Preset(3));
            assert_eq!(b.space().look_name(), SpaceGradient::presets()[3].0);
            assert_eq!(
                b.space().gradient.as_ref().map(|g| g.angle),
                Some(270.0),
                "a ready-made gradient keeps the direction"
            );
            assert_eq!(
                b.space().gradient.as_ref().map(|g| g.grain),
                Some(true),
                "and the grain"
            );

            b.edit_gradient(&id, |g| {
                g.colours[0] = SpaceGradient::swatches()[0].1.clone()
            });
            assert_eq!(
                b.space().look_choice(),
                SpaceLookChoice::Custom,
                "changed: its own now"
            );

            b.choose_look(&id, SpaceLookChoice::None);
            assert_eq!(b.space().gradient, None);
            assert_eq!(b.space().look_choice(), SpaceLookChoice::None);

            // Escape: back to what it had when the picker opened.
            let had = SpaceGradient::made(
                SpaceGradient::presets()[1].1.colours.clone(),
                DEFAULT_ANGLE,
                false,
            );
            b.restore_look(&id, 4, Some(had.clone()), None);
            assert_eq!(b.space().gradient, Some(had));
            assert_eq!(b.space().colour, 4);
            b.restore_look(&id, 4, None, None);
            assert_eq!(b.space().look_choice(), SpaceLookChoice::Colour(4));

            // Colour… is one item in the space's menu, never a submenu.
            let menu = crate::side::space_menu(&id, true);
            let titles: Vec<String> = (0..menu.n_items())
                .filter_map(|i| {
                    menu.item_attribute_value(i, "label", Some(&String::static_variant_type()))
                        .and_then(|v| v.get::<String>())
                })
                .collect();
            assert!(titles.iter().any(|t| t == "Colour…"));
            assert!(!titles.iter().any(|t| t == "Colour"), "no submenu");
            let at = titles.iter().position(|t| t == "Colour…").unwrap() as i32;
            assert_eq!(
                menu.item_link(at, gtk::gio::MENU_LINK_SUBMENU),
                None,
                "Colour… opens the picker, not a submenu"
            );
            put_back();
        });
    }

    /// A browser with two spaces on a list of its own, and what puts the
    /// list and the setting back (upstream's `defer`).
    fn two_spaces() -> (crate::browser::BrowserRef, String, String, impl FnOnce()) {
        let had_spaces = crate::spaces::read();
        let had_uses = crate::prefs::with(|p| p.uses_spaces());
        let first = "6F1C2D3E-0000-4000-8000-00000000A001".to_string();
        let second = "6F1C2D3E-0000-4000-8000-00000000A002".to_string();
        let mut one = space(0);
        one.id = first.clone();
        one.name = "First".into();
        let mut two = space(2);
        two.id = second.clone();
        two.name = "Second".into();
        crate::prefs::with(|p| p.set_uses_spaces(true));
        let b = crate::browser::Browser::new(&first);
        // The list given to the window itself, as upstream assigns
        // `browser.spaces`: spaces.json is written on the disk queue, which
        // a test that read it through Browser::new would race.
        *b.space_list.borrow_mut() = vec![one, two];
        let put_back = move || {
            crate::spaces::write(&had_spaces);
            crate::prefs::with(|p| p.set_uses_spaces(had_uses));
        };
        (b, first, second, put_back)
    }
}
