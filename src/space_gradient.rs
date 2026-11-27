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

#[cfg(test)]
mod tests {
    use super::*;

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
}
