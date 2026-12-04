//! Port of HomeStickers.swift: ten sticker packs, drawn in code. A sticker
//! is a few layers in a unit square around the origin; the die-cut white
//! edge and soft shadow are made from the layers themselves. Scattered with
//! a fixed seed, slightly tilted, and kept out of the middle where the
//! address field sits.
//!
//! Upstream's layers are SwiftUI Paths; here each is a list of steps a
//! cairo context plays back, so one layer can be stroked white for the
//! die-cut edge and then filled in its own colour, as upstream does.
//! Upstream's shadow filter has no cairo counterpart: the white edge is
//! laid down once more, a little lower and in translucent black, which
//! leaves the same soft lift under the sticker.

use crate::home_theme::{Pen, Rgb, Seeded, StickerPack, seed, set};
use gtk::cairo;
use std::f64::consts::PI;

/// One step of a sticker's outline, in the sticker's own units.
#[derive(Clone, Copy, Debug)]
enum Step {
    Move(f64, f64),
    Line(f64, f64),
    Quad(f64, f64, f64, f64),
    Curve(f64, f64, f64, f64, f64, f64),
    /// Centre, radius, from and to in degrees.
    Arc(f64, f64, f64, f64, f64),
    /// Centre and the two radii.
    Ellipse(f64, f64, f64, f64),
    /// A rounded box: centre, width, height, corner.
    Box(f64, f64, f64, f64, f64),
    Close,
}

/// One layer: its outline, a colour (palette index; -1 ink, -2 white, -3
/// the pack's ground), and a line width (0 fills).
#[derive(Clone, Debug)]
struct Layer {
    steps: Vec<Step>,
    colour: i32,
    width: f64,
}

fn f(steps: Vec<Step>, colour: i32) -> Layer {
    Layer {
        steps,
        colour,
        width: 0.0,
    }
}

fn s(steps: Vec<Step>, colour: i32, width: f64) -> Layer {
    Layer {
        steps,
        colour,
        width,
    }
}

// MARK: shape helpers

fn disc(x: f64, y: f64, r: f64) -> Vec<Step> {
    vec![Step::Ellipse(x, y, r, r)]
}

fn oval(x: f64, y: f64, rx: f64, ry: f64) -> Vec<Step> {
    vec![Step::Ellipse(x, y, rx, ry)]
}

fn boxed(x: f64, y: f64, w: f64, h: f64, r: f64) -> Vec<Step> {
    vec![Step::Box(x, y, w, h, r)]
}

/// Points as x, y, x, y…; closed when filled.
fn poly(v: &[f64], closed: bool) -> Vec<Step> {
    let mut out = vec![];
    let mut i = 0;
    while i + 1 < v.len() {
        if i == 0 {
            out.push(Step::Move(v[i], v[i + 1]));
        } else {
            out.push(Step::Line(v[i], v[i + 1]));
        }
        i += 2;
    }
    if closed {
        out.push(Step::Close);
    }
    out
}

fn arc(x: f64, y: f64, r: f64, a: f64, b: f64, close: bool) -> Vec<Step> {
    let mut out = vec![Step::Arc(x, y, r, a, b)];
    if close {
        out.push(Step::Close);
    }
    out
}

fn star(n: usize, outer: f64, inner: f64, cx: f64, cy: f64) -> Vec<Step> {
    let mut out = vec![];
    for k in 0..(n * 2) {
        let a = -PI / 2.0 + k as f64 * PI / n as f64;
        let r = if k % 2 == 0 { outer } else { inner };
        let (x, y) = (cx + r * a.cos(), cy + r * a.sin());
        if k == 0 {
            out.push(Step::Move(x, y));
        } else {
            out.push(Step::Line(x, y));
        }
    }
    out.push(Step::Close);
    out
}

fn sparkle(cx: f64, cy: f64, k: f64) -> Vec<Step> {
    let d = 0.13 * k;
    vec![
        Step::Move(cx, cy - k),
        Step::Quad(cx + d, cy - d, cx + k, cy),
        Step::Quad(cx + d, cy + d, cx, cy + k),
        Step::Quad(cx - d, cy + d, cx - k, cy),
        Step::Quad(cx - d, cy - d, cx, cy - k),
        Step::Close,
    ]
}

fn rays(n: usize, r0: f64, r1: f64) -> Vec<Step> {
    let mut out = vec![];
    for k in 0..n {
        let a = k as f64 * 2.0 * PI / n as f64;
        out.push(Step::Move(r0 * a.cos(), r0 * a.sin()));
        out.push(Step::Line(r1 * a.cos(), r1 * a.sin()));
    }
    out
}

/// A half ring, squashed and turned, as Saturn's is.
fn ring_half(front: bool) -> Vec<Step> {
    let mut out = vec![];
    let turn: f64 = -0.4;
    let steps = 24;
    let (from, to) = if front { (0.0, PI) } else { (PI, 2.0 * PI) };
    for i in 0..=steps {
        let t = from + (to - from) * i as f64 / steps as f64;
        let (x, y) = (1.05 * t.cos(), 0.3 * t.sin());
        let (rx, ry) = (
            x * turn.cos() - y * turn.sin(),
            x * turn.sin() + y * turn.cos(),
        );
        if i == 0 {
            out.push(Step::Move(rx, ry));
        } else {
            out.push(Step::Line(rx, ry));
        }
    }
    out
}

// MARK: packs

/// Ground colour and the colours its stickers are made of.
fn look(pack: StickerPack) -> (Rgb, Vec<Rgb>) {
    match pack {
        StickerPack::Space => (
            (0.88, 0.86, 0.97),
            vec![
                (0.42, 0.40, 0.85),
                (0.98, 0.80, 0.32),
                (0.35, 0.66, 0.88),
                (0.90, 0.50, 0.72),
                (0.98, 0.58, 0.40),
            ],
        ),
        StickerPack::RoadTrip => (
            (0.98, 0.93, 0.82),
            vec![
                (0.30, 0.62, 0.62),
                (0.97, 0.78, 0.30),
                (0.90, 0.40, 0.35),
                (0.45, 0.70, 0.45),
                (0.30, 0.35, 0.55),
            ],
        ),
        StickerPack::Ocean => (
            (0.84, 0.93, 0.96),
            vec![
                (0.30, 0.60, 0.85),
                (0.98, 0.55, 0.50),
                (0.98, 0.82, 0.45),
                (0.35, 0.75, 0.70),
                (0.25, 0.35, 0.60),
            ],
        ),
        StickerPack::Jungle => (
            (0.88, 0.95, 0.84),
            vec![
                (0.35, 0.65, 0.40),
                (0.20, 0.45, 0.35),
                (0.98, 0.82, 0.35),
                (0.95, 0.45, 0.35),
                (0.30, 0.60, 0.85),
            ],
        ),
        StickerPack::StreetFood => (
            (0.99, 0.91, 0.80),
            vec![
                (0.97, 0.65, 0.30),
                (0.90, 0.35, 0.30),
                (0.98, 0.84, 0.50),
                (0.50, 0.75, 0.45),
                (0.60, 0.40, 0.30),
            ],
        ),
        StickerPack::RetroTech => (
            (0.92, 0.90, 0.84),
            vec![
                (0.35, 0.65, 0.70),
                (0.90, 0.40, 0.60),
                (0.98, 0.80, 0.35),
                (0.55, 0.45, 0.80),
                (0.25, 0.28, 0.45),
            ],
        ),
        StickerPack::Weather => (
            (0.88, 0.94, 0.98),
            vec![
                (0.50, 0.74, 0.95),
                (0.99, 0.80, 0.30),
                (0.62, 0.70, 0.82),
                (0.96, 0.50, 0.45),
                (0.40, 0.38, 0.72),
            ],
        ),
        StickerPack::Music => (
            (0.96, 0.90, 0.93),
            vec![
                (0.92, 0.42, 0.45),
                (0.60, 0.45, 0.85),
                (0.98, 0.80, 0.35),
                (0.35, 0.72, 0.70),
                (0.25, 0.22, 0.38),
            ],
        ),
        StickerPack::Wonders => (
            (0.97, 0.92, 0.84),
            vec![
                (0.93, 0.75, 0.45),
                (0.85, 0.35, 0.30),
                (0.30, 0.65, 0.65),
                (0.62, 0.60, 0.76),
                (0.50, 0.34, 0.26),
                (0.80, 0.60, 0.32),
            ],
        ),
        StickerPack::Search => (
            (0.90, 0.92, 0.98),
            vec![
                (0.35, 0.55, 0.95),
                (0.98, 0.60, 0.30),
                (0.40, 0.80, 0.65),
                (0.65, 0.50, 0.90),
                (0.95, 0.50, 0.60),
                (0.80, 0.80, 0.88),
            ],
        ),
    }
}

fn stickers(pack: StickerPack) -> Vec<Vec<Layer>> {
    match pack {
        StickerPack::Space => space(),
        StickerPack::RoadTrip => road_trip(),
        StickerPack::Ocean => ocean(),
        StickerPack::Jungle => jungle(),
        StickerPack::StreetFood => street_food(),
        StickerPack::RetroTech => retro_tech(),
        StickerPack::Weather => weather(),
        StickerPack::Music => music(),
        StickerPack::Wonders => wonders(),
        StickerPack::Search => search(),
    }
}

fn space() -> Vec<Vec<Layer>> {
    vec![
        vec![
            s(ring_half(false), 1, 0.13),
            f(disc(0.0, 0.0, 0.62), 0),
            s(arc(0.0, 0.0, 0.45, 200.0, 300.0, false), 3, 0.08),
            s(ring_half(true), 1, 0.13),
        ],
        vec![
            f(poly(&[-0.2, 0.55, 0.0, 1.1, 0.2, 0.55], true), 1),
            f(
                poly(
                    &[-0.35, 0.6, -0.35, -0.2, 0.0, -1.0, 0.35, -0.2, 0.35, 0.6],
                    true,
                ),
                -2,
            ),
            f(poly(&[-0.35, 0.15, -0.75, 0.75, -0.35, 0.6], true), 4),
            f(poly(&[0.35, 0.15, 0.75, 0.75, 0.35, 0.6], true), 4),
            f(poly(&[-0.35, -0.2, 0.0, -1.0, 0.35, -0.2], true), 4),
            f(disc(0.0, 0.0, 0.2), 2),
            s(disc(0.0, 0.0, 0.2), 0, 0.06),
        ],
        vec![
            f(disc(0.0, 0.0, 0.85), -2),
            s(disc(0.0, 0.0, 0.85), 0, 0.1),
            f(boxed(0.0, 0.05, 1.1, 0.7, 0.3), 0),
            f(oval(-0.3, -0.12, 0.2, 0.1), 2),
            f(disc(-0.95, 0.1, 0.12), 1),
            f(disc(0.95, 0.1, 0.12), 1),
        ],
        vec![
            f(star(5, 1.0, 0.45, 0.0, 0.0), 1),
            f(disc(-0.15, -0.1, 0.07), -1),
            f(disc(0.15, -0.1, 0.07), -1),
        ],
        vec![
            f(poly(&[0.05, -0.6, 0.6, -0.05, -0.9, 0.9], true), 1),
            s(poly(&[-0.2, 0.2, 0.3, -0.3], false), 3, 0.08),
            f(disc(0.35, -0.35, 0.38), 4),
        ],
        vec![
            f(arc(0.0, -0.1, 0.45, 180.0, 360.0, true), 2),
            f(oval(0.0, 0.15, 0.95, 0.3), 0),
            f(disc(-0.5, 0.2, 0.07), 1),
            f(disc(0.0, 0.28, 0.07), 1),
            f(disc(0.5, 0.2, 0.07), 1),
        ],
    ]
}

fn road_trip() -> Vec<Vec<Layer>> {
    vec![
        vec![
            f(boxed(0.0, 0.05, 1.8, 0.95, 0.28), 0),
            f(boxed(0.0, 0.32, 1.8, 0.4, 0.14), 1),
            f(boxed(-0.4, -0.15, 0.55, 0.38, 0.08), -2),
            f(boxed(0.35, -0.15, 0.45, 0.38, 0.08), -2),
            f(disc(-0.55, 0.56, 0.22), -1),
            f(disc(0.55, 0.56, 0.22), -1),
            f(disc(-0.55, 0.56, 0.08), -2),
            f(disc(0.55, 0.56, 0.08), -2),
        ],
        vec![
            f(disc(0.0, -0.25, 0.6), 2),
            f(poly(&[-0.5, 0.05, 0.0, 0.95, 0.5, 0.05], true), 2),
            f(disc(0.0, -0.25, 0.22), -2),
        ],
        vec![
            f(boxed(0.0, 0.7, 0.12, 0.9, 0.0), 4),
            f(
                poly(&[0.0, -0.95, 0.8, -0.2, 0.0, 0.55, -0.8, -0.2], true),
                1,
            ),
            s(poly(&[-0.3, -0.05, 0.0, -0.4, 0.3, -0.05], false), -1, 0.13),
        ],
        vec![f(disc(0.0, 0.0, 0.5), 1), s(rays(8, 0.7, 0.97), 1, 0.15)],
        vec![
            f(boxed(0.0, 0.1, 0.42, 1.6, 0.21), 3),
            s(poly(&[-0.2, 0.2, -0.6, 0.2, -0.6, -0.25], false), 3, 0.2),
            s(poly(&[0.2, -0.05, 0.6, -0.05, 0.6, -0.5], false), 3, 0.2),
            f(boxed(0.0, 0.88, 0.7, 0.3, 0.06), 2),
        ],
        vec![
            f(boxed(0.0, 0.1, 1.0, 1.3, 0.12), 2),
            s(
                poly(&[-0.35, -0.55, -0.35, -0.85, 0.1, -0.85, 0.1, -0.55], false),
                2,
                0.12,
            ),
            f(
                poly(&[0.3, -0.5, 0.55, -0.9, 0.75, -0.8, 0.6, -0.5], true),
                2,
            ),
            s(poly(&[-0.3, -0.2, 0.3, 0.5], false), -2, 0.12),
            s(poly(&[0.3, -0.2, -0.3, 0.5], false), -2, 0.12),
        ],
    ]
}

fn ocean() -> Vec<Vec<Layer>> {
    let wave = vec![
        Step::Move(-0.95, 0.65),
        Step::Curve(-0.95, -0.1, -0.4, -0.85, 0.15, -0.85),
        Step::Curve(0.6, -0.9, 0.9, -0.55, 0.7, -0.2),
        Step::Quad(0.6, -0.5, 0.3, -0.4),
        Step::Quad(0.1, -0.1, 0.4, 0.2),
        Step::Line(0.95, 0.65),
        Step::Close,
    ];
    let mut ribs = vec![];
    for k in 1..=5 {
        let a = 180.0 + k as f64 * 30.0;
        ribs.push(Step::Move(0.0, 0.35));
        ribs.push(Step::Line(
            0.85 * (a * PI / 180.0).cos(),
            0.35 + 0.85 * (a * PI / 180.0).sin(),
        ));
    }
    vec![
        vec![
            f(wave, 0),
            s(
                poly(
                    &[-0.75, 0.4, -0.3, 0.25, 0.1, 0.4, 0.55, 0.28, 0.85, 0.42],
                    false,
                ),
                -2,
                0.1,
            ),
        ],
        vec![
            f(arc(0.0, 0.35, 0.9, 180.0, 360.0, true), 1),
            f(boxed(0.0, 0.5, 0.45, 0.3, 0.1), 1),
            s(ribs, -2, 0.07),
        ],
        vec![
            f(oval(-0.1, 0.0, 0.7, 0.45), 3),
            f(poly(&[0.5, 0.0, 0.95, -0.4, 0.95, 0.4], true), 3),
            f(poly(&[-0.1, -0.4, 0.1, -0.78, 0.3, -0.38], true), 4),
            f(disc(-0.5, -0.1, 0.09), -2),
            f(disc(-0.5, -0.1, 0.045), -1),
            s(poly(&[0.1, -0.35, 0.1, 0.35], false), -2, 0.08),
        ],
        vec![
            s(disc(0.0, -0.72, 0.17), 4, 0.1),
            s(poly(&[0.0, -0.55, 0.0, 0.8], false), 4, 0.14),
            s(poly(&[-0.4, -0.3, 0.4, -0.3], false), 4, 0.14),
            s(arc(0.0, 0.1, 0.75, 20.0, 160.0, false), 4, 0.14),
        ],
        vec![
            f(
                poly(&[-0.3, 0.9, -0.2, -0.5, 0.2, -0.5, 0.3, 0.9], true),
                -2,
            ),
            f(
                poly(&[-0.27, 0.35, -0.24, 0.0, 0.24, 0.0, 0.27, 0.35], true),
                1,
            ),
            f(boxed(0.0, -0.55, 0.6, 0.1, 0.0), 4),
            f(boxed(0.0, -0.75, 0.3, 0.25, 0.0), 2),
            f(poly(&[-0.25, -0.88, 0.0, -1.08, 0.25, -0.88], true), 4),
            f(boxed(0.0, 0.93, 0.8, 0.14, 0.05), 4),
        ],
        vec![
            f(star(5, 1.0, 0.5, 0.0, 0.0), 1),
            f(disc(0.0, 0.0, 0.1), 2),
            f(disc(0.0, -0.5, 0.06), 2),
            f(disc(0.45, -0.15, 0.06), 2),
            f(disc(0.28, 0.4, 0.06), 2),
            f(disc(-0.28, 0.4, 0.06), 2),
            f(disc(-0.45, -0.15, 0.06), 2),
        ],
    ]
}

fn jungle() -> Vec<Vec<Layer>> {
    let banana = vec![
        Step::Move(-0.85, -0.3),
        Step::Quad(0.0, 1.2, 0.85, -0.6),
        Step::Quad(0.0, 0.45, -0.85, -0.3),
    ];
    let beak = vec![
        Step::Move(-0.1, -0.6),
        Step::Quad(0.8, -0.7, 0.95, 0.1),
        Step::Quad(0.5, 0.5, -0.1, 0.25),
        Step::Close,
    ];
    let mut petals = vec![];
    for k in 0..5 {
        let a = k as f64 * 2.0 * PI / 5.0 - PI / 2.0;
        petals.push(Step::Ellipse(0.55 * a.cos(), 0.55 * a.sin(), 0.4, 0.4));
    }
    vec![
        vec![
            s(poly(&[0.0, 0.2, 0.0, 1.0], false), 1, 0.12),
            f(disc(0.0, -0.05, 0.9), 0),
            f(poly(&[-1.0, -0.35, -0.35, -0.05, -1.0, 0.05], true), -3),
            f(poly(&[1.0, -0.35, 0.35, -0.05, 1.0, 0.05], true), -3),
            f(poly(&[-0.95, 0.35, -0.3, 0.2, -0.75, 0.6], true), -3),
            f(poly(&[0.95, 0.35, 0.3, 0.2, 0.75, 0.6], true), -3),
            s(poly(&[0.0, 0.7, 0.0, -0.8], false), 1, 0.07),
        ],
        vec![
            f(poly(&[-0.2, 0.7, -0.5, 1.1, 0.05, 1.05, 0.2, 0.7], true), 2),
            f(oval(0.0, 0.1, 0.55, 0.8), 3),
            f(oval(-0.18, 0.2, 0.3, 0.5), 4),
            f(disc(0.15, -0.65, 0.36), 3),
            f(poly(&[0.45, -0.72, 0.85, -0.55, 0.45, -0.42], true), 2),
            f(disc(0.22, -0.72, 0.09), -2),
            f(disc(0.24, -0.72, 0.04), -1),
        ],
        vec![
            f(banana, 2),
            f(disc(-0.85, -0.3, 0.07), -1),
            f(disc(0.85, -0.6, 0.07), -1),
        ],
        vec![
            f(disc(-0.4, 0.0, 0.6), -1),
            f(disc(-0.35, 0.12, 0.3), -2),
            f(beak, 2),
            s(poly(&[0.0, -0.2, 0.9, 0.0], false), 3, 0.1),
            f(disc(-0.3, -0.2, 0.12), -2),
            f(disc(-0.28, -0.2, 0.06), -1),
        ],
        vec![
            f(petals, 3),
            f(disc(0.0, 0.0, 0.6), 3),
            f(disc(0.0, 0.0, 0.3), 2),
        ],
        vec![
            f(poly(&[-0.4, -0.3, -0.3, -0.95, -0.1, -0.45], true), 0),
            f(poly(&[-0.1, -0.4, 0.0, -1.05, 0.1, -0.4], true), 0),
            f(poly(&[0.1, -0.45, 0.3, -0.95, 0.4, -0.3], true), 0),
            f(oval(0.0, 0.3, 0.5, 0.68), 2),
            s(
                poly(
                    &[
                        -0.35, 0.0, 0.35, 0.7, -0.4, 0.35, 0.4, 0.05, -0.1, -0.2, 0.1, 0.95,
                    ],
                    false,
                ),
                3,
                0.06,
            ),
        ],
    ]
}

fn street_food() -> Vec<Vec<Layer>> {
    let mut noodles = vec![];
    for k in 0..4 {
        let y = -0.35 + k as f64 * 0.12;
        noodles.push(Step::Move(-0.7, y));
        noodles.push(Step::Quad(-0.35, y - 0.25, 0.0, y));
        noodles.push(Step::Quad(0.35, y + 0.25, 0.7, y));
    }
    let chilli = vec![
        Step::Move(-0.7, -0.7),
        Step::Quad(0.6, -0.8, 0.9, 0.9),
        Step::Quad(-0.2, 0.5, -0.7, -0.7),
    ];
    let steam = vec![
        Step::Move(-0.15, -0.55),
        Step::Quad(-0.4, -0.75, -0.15, -0.95),
        Step::Move(0.2, -0.55),
        Step::Quad(-0.05, -0.75, 0.2, -0.95),
    ];
    vec![
        vec![
            f(disc(-0.6, -0.12, 0.22), 3),
            f(disc(-0.2, -0.28, 0.25), 1),
            f(disc(0.25, -0.25, 0.25), 3),
            f(disc(0.65, -0.12, 0.2), 1),
            f(arc(0.0, -0.1, 0.95, 0.0, 180.0, true), 2),
            s(arc(0.0, -0.1, 0.7, 30.0, 150.0, false), 0, 0.07),
        ],
        vec![
            f(oval(0.0, -0.1, 0.8, 0.45), 2),
            s(noodles, 0, 0.05),
            s(poly(&[0.2, -0.2, 0.8, -0.95], false), 4, 0.07),
            s(poly(&[0.35, -0.2, 0.95, -0.8], false), 4, 0.07),
            f(arc(0.0, 0.0, 0.9, 0.0, 180.0, true), 1),
        ],
        vec![
            f(
                poly(&[-0.55, -0.4, 0.55, -0.4, 0.4, 0.8, -0.4, 0.8], true),
                0,
            ),
            s(arc(0.55, 0.15, 0.3, 270.0, 450.0, false), 0, 0.1),
            f(oval(0.0, -0.4, 0.55, 0.12), 4),
            s(steam, 4, 0.07),
        ],
        vec![
            f(arc(0.0, 0.35, 0.9, 180.0, 360.0, true), 2),
            f(boxed(0.0, 0.4, 1.8, 0.1, 0.05), 2),
            s(
                poly(
                    &[
                        -0.4, -0.3, -0.3, -0.05, -0.1, -0.5, -0.05, -0.05, 0.15, -0.55, 0.2, -0.05,
                        0.4, -0.4, 0.45, -0.05,
                    ],
                    false,
                ),
                4,
                0.05,
            ),
        ],
        vec![
            f(chilli, 1),
            f(poly(&[-0.7, -0.7, -0.95, -0.95, -0.5, -0.85], true), 3),
        ],
        vec![
            f(boxed(0.0, 0.8, 0.18, 0.5, 0.0), 4),
            f(boxed(0.0, -0.15, 0.8, 1.3, 0.4), 1),
            s(poly(&[-0.2, -0.5, -0.2, -0.1], false), -2, 0.1),
        ],
    ]
}

fn retro_tech() -> Vec<Vec<Layer>> {
    let heart = [
        "-XX-XX-", "XXXXXXX", "XXXXXXX", "-XXXXX-", "--XXX--", "---X---",
    ];
    let mut pixels = vec![];
    for (row, line) in heart.iter().enumerate() {
        for (col, ch) in line.chars().enumerate() {
            if ch != 'X' {
                continue;
            }
            let x = -0.98 + col as f64 * 0.28;
            let y = -0.84 + row as f64 * 0.28;
            pixels.push(Step::Move(x, y));
            pixels.push(Step::Line(x + 0.28, y));
            pixels.push(Step::Line(x + 0.28, y + 0.28));
            pixels.push(Step::Line(x, y + 0.28));
            pixels.push(Step::Close);
        }
    }
    vec![
        vec![
            f(boxed(0.0, 0.0, 1.7, 1.7, 0.1), 0),
            f(boxed(0.15, -0.65, 0.9, 0.5, 0.04), 4),
            f(boxed(0.35, -0.65, 0.16, 0.3, 0.0), -2),
            f(boxed(0.0, 0.5, 1.2, 0.7, 0.05), -2),
            s(poly(&[-0.4, 0.35, 0.4, 0.35], false), 4, 0.06),
            s(poly(&[-0.4, 0.6, 0.2, 0.6], false), 4, 0.06),
        ],
        vec![
            f(boxed(0.0, 0.0, 1.9, 1.2, 0.12), 1),
            f(boxed(0.0, -0.15, 1.5, 0.6, 0.06), -2),
            f(disc(-0.4, -0.15, 0.18), 4),
            f(disc(0.4, -0.15, 0.18), 4),
            f(boxed(0.0, 0.5, 0.9, 0.3, 0.1), 4),
        ],
        vec![
            f(boxed(0.0, 0.65, 1.5, 0.5, 0.15), 3),
            s(poly(&[0.0, 0.5, 0.0, -0.3], false), 4, 0.16),
            f(disc(0.0, -0.5, 0.38), 1),
            f(disc(-0.5, 0.62, 0.1), 2),
            f(disc(0.5, 0.62, 0.1), 2),
        ],
        vec![
            f(boxed(0.0, 0.8, 1.0, 0.2, 0.06), 0),
            f(boxed(0.0, -0.05, 1.8, 1.4, 0.25), 0),
            f(boxed(-0.1, -0.05, 1.3, 1.0, 0.2), -1),
            s(
                poly(&[-0.6, -0.25, -0.35, -0.05, -0.6, 0.15], false),
                2,
                0.07,
            ),
            s(poly(&[-0.25, 0.2, 0.05, 0.2], false), 2, 0.07),
            f(disc(0.75, -0.3, 0.1), 2),
            f(disc(0.75, 0.0, 0.1), 2),
        ],
        vec![f(pixels, 1), f(boxed(-0.56, -0.56, 0.28, 0.28, 0.0), -2)],
        vec![
            f(boxed(0.0, 0.0, 1.8, 0.9, 0.4), 3),
            s(poly(&[-0.6, 0.0, -0.2, 0.0], false), 4, 0.12),
            s(poly(&[-0.4, -0.2, -0.4, 0.2], false), 4, 0.12),
            f(disc(0.3, 0.1, 0.12), 1),
            f(disc(0.6, -0.1, 0.12), 2),
        ],
    ]
}

fn weather() -> Vec<Vec<Layer>> {
    let mut flake = vec![];
    for k in 0..6 {
        let a = k as f64 * PI / 3.0;
        let (c, sn) = (a.cos(), a.sin());
        flake.push(Step::Move(0.0, 0.0));
        flake.push(Step::Line(0.95 * c, 0.95 * sn));
        for side in [-1.0, 1.0] {
            let b = a + side * PI / 5.0;
            flake.push(Step::Move(0.6 * c, 0.6 * sn));
            flake.push(Step::Line(
                0.6 * c + 0.3 * b.cos(),
                0.6 * sn + 0.3 * b.sin(),
            ));
        }
    }
    let mut cloud = vec![];
    cloud.extend(disc(-0.5, 0.1, 0.42));
    cloud.extend(disc(0.0, -0.2, 0.55));
    cloud.extend(disc(0.5, 0.1, 0.42));
    cloud.extend(boxed(0.0, 0.36, 1.84, 0.52, 0.26));
    vec![
        vec![f(cloud, 0)],
        vec![f(
            poly(
                &[
                    0.15, -1.0, -0.6, 0.15, -0.1, 0.15, -0.3, 1.0, 0.6, -0.2, 0.05, -0.2,
                ],
                true,
            ),
            1,
        )],
        vec![
            s(arc(0.0, 0.5, 0.9, 180.0, 360.0, false), 3, 0.2),
            s(arc(0.0, 0.5, 0.7, 180.0, 360.0, false), 1, 0.2),
            s(arc(0.0, 0.5, 0.5, 180.0, 360.0, false), 0, 0.2),
            f(oval(-0.8, 0.5, 0.2, 0.14), -2),
            f(oval(0.8, 0.5, 0.2, 0.14), -2),
        ],
        vec![
            f(arc(0.0, 0.0, 0.95, 180.0, 360.0, true), 3),
            s(poly(&[0.0, -0.95, -0.35, 0.0], false), -2, 0.06),
            s(poly(&[0.0, -0.95, 0.35, 0.0], false), -2, 0.06),
            s(poly(&[0.0, 0.0, 0.0, 0.7], false), 4, 0.1),
            s(arc(-0.2, 0.7, 0.2, 0.0, 180.0, false), 4, 0.1),
        ],
        vec![s(flake, 0, 0.12)],
        vec![f(disc(0.0, 0.0, 0.5), 1), s(rays(8, 0.7, 0.97), 1, 0.15)],
    ]
}

fn music() -> Vec<Vec<Layer>> {
    let mic = disc(0.0, -0.4, 0.4);
    let grid = vec![
        Step::Move(-0.35, -0.4),
        Step::Line(0.35, -0.4),
        Step::Move(0.0, -0.78),
        Step::Line(0.0, -0.02),
    ];
    let pick = vec![
        Step::Move(0.0, 0.95),
        Step::Curve(-0.5, 0.55, -0.9, 0.0, -0.85, -0.55),
        Step::Quad(0.0, -1.0, 0.85, -0.55),
        Step::Curve(0.9, 0.0, 0.5, 0.55, 0.0, 0.95),
        Step::Close,
    ];
    vec![
        vec![
            f(disc(0.0, 0.0, 0.95), 4),
            s(disc(0.0, 0.0, 0.72), 1, 0.04),
            s(disc(0.0, 0.0, 0.58), 1, 0.04),
            f(disc(0.0, 0.0, 0.35), 0),
            f(disc(0.0, 0.0, 0.06), -3),
        ],
        vec![
            s(arc(0.0, 0.05, 0.75, 180.0, 360.0, false), 1, 0.14),
            f(boxed(-0.78, 0.25, 0.4, 0.65, 0.15), 0),
            f(boxed(0.78, 0.25, 0.4, 0.65, 0.15), 0),
        ],
        vec![
            s(poly(&[-0.22, 0.6, -0.22, -0.6], false), 1, 0.1),
            s(poly(&[0.68, 0.4, 0.68, -0.8], false), 1, 0.1),
            f(
                poly(&[-0.22, -0.6, 0.68, -0.8, 0.68, -0.55, -0.22, -0.35], true),
                1,
            ),
            f(disc(-0.45, 0.6, 0.25), 1),
            f(disc(0.45, 0.4, 0.25), 1),
        ],
        vec![
            f(boxed(0.0, 0.0, 1.2, 1.8, 0.15), 4),
            f(disc(0.0, 0.35, 0.42), 0),
            f(disc(0.0, 0.35, 0.15), 2),
            f(disc(0.0, -0.5, 0.2), 0),
        ],
        vec![
            f(pick, 2),
            s(arc(0.0, -0.1, 0.5, 200.0, 280.0, false), -2, 0.08),
        ],
        vec![
            f(
                poly(&[-0.18, -0.1, 0.18, -0.1, 0.1, 0.95, -0.1, 0.95], true),
                4,
            ),
            f(mic, 1),
            s(grid, -2, 0.06),
        ],
    ]
}

fn wonders() -> Vec<Vec<Layer>> {
    let dome = vec![
        Step::Move(-0.45, 0.2),
        Step::Curve(-0.95, -0.2, -0.2, -0.55, 0.0, -0.85),
        Step::Curve(0.2, -0.55, 0.95, -0.2, 0.45, 0.2),
        Step::Close,
    ];
    let mut tiers: Vec<Layer> = vec![];
    for k in 0..3 {
        let kf = k as f64;
        let yb = 0.8 - kf * 0.55;
        let sh = 0.2 * kf;
        tiers.push(f(boxed(0.0, yb - 0.1, 0.8 - 0.2 * kf, 0.3, 0.0), 5));
        tiers.push(f(
            poly(
                &[
                    -(0.95 - sh),
                    yb - 0.18,
                    0.95 - sh,
                    yb - 0.18,
                    0.7 - sh,
                    yb - 0.42,
                    -(0.7 - sh),
                    yb - 0.42,
                ],
                true,
            ),
            1,
        ));
    }
    tiers.push(s(poly(&[0.0, -0.75, 0.0, -1.02], false), 4, 0.08));
    let mut arch = vec![
        Step::Move(-0.95, 0.9),
        Step::Line(-0.95, -0.1),
        Step::Arc(0.0, -0.1, 0.95, 180.0, 360.0),
        Step::Line(0.95, 0.9),
        Step::Close,
    ];
    let mut opening = vec![
        Step::Move(-0.45, 0.9),
        Step::Line(-0.45, 0.0),
        Step::Arc(0.0, 0.0, 0.45, 180.0, 360.0),
        Step::Line(0.45, 0.9),
        Step::Close,
    ];
    let mut blades = vec![];
    for k in 0..4 {
        let a = k as f64 * PI / 2.0 + 0.5;
        blades.push(Step::Move(0.0, -0.25));
        blades.push(Step::Line(0.9 * a.cos(), -0.25 + 0.9 * a.sin()));
    }
    let out = vec![
        vec![
            f(poly(&[-0.95, 0.7, 0.0, -0.8, 0.95, 0.7], true), 0),
            f(poly(&[0.0, -0.8, 0.95, 0.7, 0.2, 0.7], true), 5),
        ],
        vec![
            f(boxed(-0.55, 0.15, 0.16, 1.4, 0.0), 1),
            f(boxed(0.55, 0.15, 0.16, 1.4, 0.0), 1),
            f(
                poly(&[-1.0, -0.6, 1.0, -0.6, 0.8, -0.38, -0.8, -0.38], true),
                1,
            ),
            f(boxed(0.0, -0.15, 1.4, 0.14, 0.0), 1),
            f(boxed(0.0, -0.64, 2.0, 0.1, 0.0), -1),
        ],
        vec![
            f(boxed(0.0, 0.55, 0.6, 0.8, 0.0), 0),
            f(dome, 2),
            s(poly(&[0.0, -0.85, 0.0, -1.08], false), 1, 0.08),
            f(arc(0.0, 0.9, 0.16, 180.0, 360.0, true), 4),
        ],
        vec![
            f(std::mem::take(&mut arch), 3),
            f(std::mem::take(&mut opening), -3),
            f(
                poly(&[-0.12, -1.04, 0.12, -1.04, 0.1, -0.6, -0.1, -0.6], true),
                0,
            ),
        ],
        tiers,
        vec![
            f(poly(&[-0.3, 0.9, -0.2, -0.1, 0.2, -0.1, 0.3, 0.9], true), 3),
            f(poly(&[-0.25, -0.1, 0.0, -0.38, 0.25, -0.1], true), 1),
            s(blades, 1, 0.2),
            f(disc(0.0, -0.25, 0.1), 4),
        ],
    ];
    out
}

fn search() -> Vec<Vec<Layer>> {
    vec![
        vec![
            f(disc(-0.15, -0.15, 0.55), -2),
            s(disc(-0.15, -0.15, 0.55), 0, 0.2),
            s(poly(&[0.25, 0.25, 0.9, 0.9], false), 1, 0.26),
            s(arc(-0.15, -0.15, 0.35, 200.0, 260.0, false), -2, 0.07),
        ],
        vec![
            f(boxed(0.3, -0.3, 1.2, 1.0, 0.12), 2),
            f(boxed(-0.2, 0.15, 1.3, 1.1, 0.12), 0),
            f(boxed(-0.65, -0.55, 0.6, 0.25, 0.1), 0),
            s(poly(&[-0.7, 0.0, 0.1, 0.0], false), -2, 0.09),
            s(poly(&[-0.7, 0.3, -0.1, 0.3], false), -2, 0.09),
        ],
        vec![f(
            poly(
                &[
                    -0.5, -0.9, -0.5, 0.7, -0.15, 0.35, 0.15, 0.95, 0.4, 0.85, 0.1, 0.25, 0.6, 0.25,
                ],
                true,
            ),
            -1,
        )],
        vec![
            f(boxed(0.0, 0.1, 1.7, 1.6, 0.3), 5),
            f(boxed(0.0, -0.05, 1.7, 1.5, 0.3), -2),
            s(poly(&[0.25, -0.5, -0.25, 0.4], false), -1, 0.2),
        ],
        vec![
            f(
                poly(
                    &[-0.55, -0.95, 0.55, -0.95, 0.55, 0.95, 0.0, 0.5, -0.55, 0.95],
                    true,
                ),
                4,
            ),
            f(star(5, 0.25, 0.11, 0.0, -0.35), -2),
        ],
        vec![
            f(sparkle(-0.1, -0.1, 0.9), 1),
            f(sparkle(0.65, 0.6, 0.35), 2),
        ],
    ]
}

// MARK: scattering

/// One layer's outline into the context.
fn trace(cr: &cairo::Context, steps: &[Step]) {
    cr.new_path();
    let mut at = (0.0, 0.0);
    for step in steps {
        match *step {
            Step::Move(x, y) => {
                cr.move_to(x, y);
                at = (x, y);
            }
            Step::Line(x, y) => {
                cr.line_to(x, y);
                at = (x, y);
            }
            Step::Quad(cx, cy, x, y) => {
                cr.curve_to(
                    at.0 + 2.0 / 3.0 * (cx - at.0),
                    at.1 + 2.0 / 3.0 * (cy - at.1),
                    x + 2.0 / 3.0 * (cx - x),
                    y + 2.0 / 3.0 * (cy - y),
                    x,
                    y,
                );
                at = (x, y);
            }
            Step::Curve(x1, y1, x2, y2, x, y) => {
                cr.curve_to(x1, y1, x2, y2, x, y);
                at = (x, y);
            }
            Step::Arc(x, y, r, a, b) => {
                cr.arc(x, y, r, a * PI / 180.0, b * PI / 180.0);
                at = (
                    x + r * (b * PI / 180.0).cos(),
                    y + r * (b * PI / 180.0).sin(),
                );
            }
            Step::Ellipse(cx, cy, rx, ry) => {
                if rx <= 0.0 || ry <= 0.0 {
                    continue;
                }
                let _ = cr.save();
                cr.translate(cx, cy);
                cr.scale(rx, ry);
                cr.new_sub_path();
                cr.arc(0.0, 0.0, 1.0, 0.0, 2.0 * PI);
                cr.close_path();
                let _ = cr.restore();
            }
            Step::Box(cx, cy, w, h, r) => {
                let (x, y) = (cx - w / 2.0, cy - h / 2.0);
                let r = r.min(w / 2.0).min(h / 2.0).max(0.0);
                cr.new_sub_path();
                if r <= 0.0 {
                    cr.rectangle(x, y, w, h);
                } else {
                    cr.arc(x + w - r, y + r, r, -PI / 2.0, 0.0);
                    cr.arc(x + w - r, y + h - r, r, 0.0, PI / 2.0);
                    cr.arc(x + r, y + h - r, r, PI / 2.0, PI);
                    cr.arc(x + r, y + r, r, PI, 1.5 * PI);
                }
                cr.close_path();
            }
            Step::Close => cr.close_path(),
        }
    }
}

/// Upstream's `HomeStickers.paint`: the pack's ground, then as many
/// stickers as the knobs ask for, scattered out of the middle.
pub fn paint(cr: &cairo::Context, w: f64, h: f64, t: &crate::home_theme::Tuning, dark: bool) {
    let pen = Pen::new(dark);
    let (ground, palette) = look(t.pack);
    let art = stickers(t.pack);
    let mut rng = Seeded::new(seed(&format!("stickers.{}", t.pack.raw())));
    set(cr, pen.of(ground, 1.0));
    let _ = cr.paint();
    let m = w.min(h);
    let area = (w * h) / (1200.0 * 800.0);
    let count = (((6.0 + t.density * 26.0) * area.max(0.5)) as usize).clamp(8, 60);
    let base = m * (0.04 + 0.075 * t.scale);
    let mut placed: Vec<((f64, f64), f64)> = vec![];
    let first = rng.below(art.len());
    let colour = |code: i32| -> (f64, f64, f64, f64) {
        match code {
            -1 => pen.of((0.20, 0.18, 0.24), 1.0),
            -2 => pen.of((1.0, 1.0, 1.0), 1.0),
            -3 => pen.of(ground, 1.0),
            code => pen.of(palette[(code as usize).min(palette.len() - 1)], 1.0),
        }
    };
    for i in 0..count {
        let r = base * rng.in_range(0.85, 1.2);
        let mut spot: Option<(f64, f64)> = None;
        for _ in 0..60 {
            let c = (rng.in_range(0.04, 0.96) * w, rng.in_range(0.05, 0.95) * h);
            // Out of the middle, where the address field is.
            let dx = (c.0 - w / 2.0) / (w * 0.3);
            let dy = (c.1 - h / 2.0) / (h * 0.25);
            if dx * dx + dy * dy < 1.0 {
                continue;
            }
            if placed
                .iter()
                .any(|(p, pr)| (p.0 - c.0).hypot(p.1 - c.1) < (pr + r) * 1.35)
            {
                continue;
            }
            spot = Some(c);
            break;
        }
        let Some(c) = spot else { continue };
        placed.push((c, r));
        let layers = &art[(i + first) % art.len()];
        let tilt = rng.in_range(-22.0, 22.0);
        let _ = cr.save();
        cr.translate(c.0, c.1);
        cr.rotate(tilt * PI / 180.0);
        cr.scale(r, r);
        cr.set_line_cap(cairo::LineCap::Round);
        cr.set_line_join(cairo::LineJoin::Round);
        // The die-cut edge's shadow, then the edge itself: upstream's
        // shadow filter, drawn as one more pass a little lower.
        for pass in 0..2 {
            let _ = cr.save();
            if pass == 0 {
                cr.translate(0.0, 0.03);
                cr.set_source_rgba(0.0, 0.0, 0.0, if dark { 0.35 } else { 0.14 });
            } else {
                let white = pen.of((1.0, 1.0, 1.0), 1.0);
                set(cr, white);
            }
            for l in layers {
                trace(cr, &l.steps);
                cr.set_line_width(0.34 + l.width);
                let _ = cr.stroke_preserve();
                if l.width == 0.0 {
                    let _ = cr.fill();
                } else {
                    cr.new_path();
                }
            }
            let _ = cr.restore();
        }
        for l in layers {
            trace(cr, &l.steps);
            set(cr, colour(l.colour));
            if l.width == 0.0 {
                let _ = cr.fill();
            } else {
                cr.set_line_width(l.width);
                let _ = cr.stroke();
            }
        }
        let _ = cr.restore();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::home_theme::Tuning;

    fn canvas(w: i32, h: i32) -> (cairo::ImageSurface, cairo::Context) {
        let s = cairo::ImageSurface::create(cairo::Format::ARgb32, w, h).unwrap();
        let cr = cairo::Context::new(&s).unwrap();
        (s, cr)
    }

    /// Every pack has its own stickers, its own ground and a palette long
    /// enough for the colours its stickers name.
    #[test]
    fn every_pack_is_drawable() {
        for pack in StickerPack::ALL {
            let (_, palette) = look(*pack);
            assert!(!palette.is_empty(), "{}", pack.title());
            let art = stickers(*pack);
            assert_eq!(art.len(), 6, "six stickers a pack: {}", pack.title());
            for sticker in &art {
                assert!(!sticker.is_empty());
                for l in sticker {
                    assert!(!l.steps.is_empty());
                    assert!(l.colour >= -3);
                }
            }
        }
    }

    /// The ground covers the canvas and the stickers are drawn on it, in
    /// both looks.
    #[test]
    fn the_ground_is_covered_and_stickers_land_on_it() {
        for pack in StickerPack::ALL {
            for dark in [false, true] {
                let t = Tuning {
                    pack: *pack,
                    ..Tuning::default()
                };
                let (mut surface, cr) = canvas(160, 100);
                paint(&cr, 160.0, 100.0, &t, dark);
                drop(cr);
                let data = surface.data().expect("pixels");
                assert!(data.chunks(4).all(|p| p[3] > 0), "{}", pack.title());
                let tones: std::collections::HashSet<[u8; 3]> =
                    data.chunks(4).map(|p| [p[0], p[1], p[2]]).collect();
                assert!(tones.len() > 3, "{} in {dark:?}", pack.title());
            }
        }
    }

    /// Nothing is drawn over the middle, where the address field sits.
    #[test]
    fn the_middle_is_left_alone() {
        let t = Tuning {
            density: 1.0,
            scale: 0.2,
            ..Tuning::default()
        };
        let (mut surface, cr) = canvas(200, 120);
        paint(&cr, 200.0, 120.0, &t, false);
        drop(cr);
        let data = surface.data().expect("pixels");
        let ground = look(t.pack).0;
        let want = [
            (ground.2 * 255.0).round() as u8,
            (ground.1 * 255.0).round() as u8,
            (ground.0 * 255.0).round() as u8,
        ];
        // The middle of the page, well inside the ellipse the scatter keeps
        // clear. A channel may land a step either way of the ground, since
        // cairo keeps its pixels multiplied through by their alpha.
        for y in 58..62 {
            for x in 98..102 {
                let p = &data[(y * 200 + x) * 4..][..3];
                for k in 0..3 {
                    assert!(
                        p[k].abs_diff(want[k]) <= 2,
                        "at {x},{y}: {:?} not {want:?}",
                        &p[..3]
                    );
                }
            }
        }
    }

    /// The knobs count: more density is more stickers, bigger scale is
    /// bigger ones.
    #[test]
    fn the_knobs_change_the_scatter() {
        let painted = |t: &Tuning| {
            let (mut surface, cr) = canvas(160, 100);
            paint(&cr, 160.0, 100.0, t, false);
            drop(cr);
            let data = surface.data().expect("pixels");
            let ground = look(t.pack).0;
            let bare = [
                (ground.2 * 255.0).round() as u8,
                (ground.1 * 255.0).round() as u8,
                (ground.0 * 255.0).round() as u8,
            ];
            data.chunks(4)
                .filter(|p| (0..3).any(|k| p[k].abs_diff(bare[k]) > 2))
                .count()
        };
        let few = painted(&Tuning {
            density: 0.0,
            ..Tuning::default()
        });
        let many = painted(&Tuning {
            density: 1.0,
            ..Tuning::default()
        });
        assert!(many > few, "{many} should beat {few}");
        let small = painted(&Tuning {
            scale: 0.0,
            ..Tuning::default()
        });
        let big = painted(&Tuning {
            scale: 1.0,
            ..Tuning::default()
        });
        assert!(big > small, "{big} should beat {small}");
    }
}
