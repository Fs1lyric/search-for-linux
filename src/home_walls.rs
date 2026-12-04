//! Port of HomeWalls.swift: ten scenic murals, drawn in code — layered flat
//! silhouettes in a few tones. Vector, seeded and still, so a wall is the
//! same on every render. Each scene keeps its horizon low or its detail to
//! the edges, so the middle stays calm for the address field.
//!
//! Upstream draws into a SwiftUI GraphicsContext; here the same shapes go
//! into a cairo context. Two of SwiftUI's drawing favours have no cairo
//! counterpart and are made another way, noted where they are used: a
//! blurred layer (the northern lights) is laid down as a few offset passes,
//! and an inverse clip (the moon's crescent) is cut with a difference.

use crate::home_theme::{Pen, Rgb, Seeded, seed, set};
use gtk::cairo;
use std::f64::consts::PI;

pub fn paint(theme: crate::home_theme::Theme, cr: &cairo::Context, w: f64, h: f64, dark: bool) {
    use crate::home_theme::Theme as T;
    let s = Scene {
        cr,
        w,
        h,
        pen: Pen::night(dark, theme.is_night()),
        rng: std::cell::RefCell::new(Seeded::new(seed(theme.raw()))),
    };
    match theme {
        T::OpenRoad => s.open_road(),
        T::DesertHighway => s.desert_highway(),
        T::CoastalCliffs => s.coastal_cliffs(),
        T::MountainLake => s.mountain_lake(),
        T::RiceTerraces => s.rice_terraces(),
        T::NorthernLights => s.northern_lights(),
        T::SaturnRise => s.saturn_rise(),
        T::Moonscape => s.moonscape(),
        T::CityAtNight => s.city_at_night(),
        T::MonsoonForest => s.monsoon_forest(),
        _ => return,
    }
    s.grain();
}

/// One canvas with its pen and generator. Coordinates are fractions of the
/// width and height unless a name says otherwise.
struct Scene<'a> {
    cr: &'a cairo::Context,
    w: f64,
    h: f64,
    pen: Pen,
    rng: std::cell::RefCell<Seeded>,
}

impl Scene<'_> {
    // MARK: helpers

    fn rand(&self, from: f64, to: f64) -> f64 {
        self.rng.borrow_mut().in_range(from, to)
    }

    fn pt(&self, x: f64, y: f64) -> (f64, f64) {
        (x * self.w, y * self.h)
    }

    /// The path of a closed polygon, in fractions.
    fn poly(&self, pts: &[(f64, f64)]) {
        for (i, q) in pts.iter().enumerate() {
            let (x, y) = self.pt(q.0, q.1);
            if i == 0 {
                self.cr.move_to(x, y);
            } else {
                self.cr.line_to(x, y);
            }
        }
        self.cr.close_path();
    }

    /// An open line through the given points, in fractions.
    fn line(&self, pts: &[(f64, f64)]) {
        for (i, q) in pts.iter().enumerate() {
            let (x, y) = self.pt(q.0, q.1);
            if i == 0 {
                self.cr.move_to(x, y);
            } else {
                self.cr.line_to(x, y);
            }
        }
    }

    /// A disc; the radius is a fraction of the height.
    fn disc(&self, x: f64, y: f64, r: f64) {
        self.ellipse(x * self.w, y * self.h, r * self.h, r * self.h);
    }

    /// An oval in fractions of each side.
    fn oval(&self, x: f64, y: f64, rx: f64, ry: f64) {
        self.ellipse(x * self.w, y * self.h, rx * self.w, ry * self.h);
    }

    /// An ellipse in points.
    fn ellipse(&self, cx: f64, cy: f64, rx: f64, ry: f64) {
        if rx <= 0.0 || ry <= 0.0 {
            return;
        }
        let _ = self.cr.save();
        self.cr.translate(cx, cy);
        self.cr.scale(rx, ry);
        self.cr.new_sub_path();
        self.cr.arc(0.0, 0.0, 1.0, 0.0, 2.0 * PI);
        self.cr.close_path();
        let _ = self.cr.restore();
    }

    fn rect(&self, x: f64, y: f64, rw: f64, rh: f64) {
        self.cr
            .rectangle(x * self.w, y * self.h, rw * self.w, rh * self.h);
    }

    /// A rounded rectangle in points, as upstream's `Path(roundedRect:)`.
    fn rounded(&self, x: f64, y: f64, w: f64, h: f64, r: f64) {
        let r = r.min(w / 2.0).min(h / 2.0).max(0.0);
        let cr = self.cr;
        cr.new_sub_path();
        cr.arc(x + w - r, y + r, r, -PI / 2.0, 0.0);
        cr.arc(x + w - r, y + h - r, r, 0.0, PI / 2.0);
        cr.arc(x + r, y + h - r, r, PI / 2.0, PI);
        cr.arc(x + r, y + r, r, PI, 1.5 * PI);
        cr.close_path();
    }

    fn fill(&self, c: Rgb, a: f64) {
        set(self.cr, self.pen.of(c, a));
        let _ = self.cr.fill();
    }

    fn fill_keep(&self, c: Rgb, a: f64) {
        set(self.cr, self.pen.of(c, a));
        let _ = self.cr.fill_preserve();
    }

    fn stroke(&self, c: Rgb, width: f64, a: f64) {
        set(self.cr, self.pen.of(c, a));
        self.cr.set_line_width(width);
        self.cr.set_line_cap(cairo::LineCap::Round);
        self.cr.set_line_join(cairo::LineJoin::Round);
        let _ = self.cr.stroke();
    }

    /// A vertical gradient down the canvas, evenly spaced stops.
    fn gradient(&self, from: f64, to: f64, cols: &[(Rgb, f64)]) {
        let g = cairo::LinearGradient::new(0.0, from, 0.0, to);
        for (i, (c, a)) in cols.iter().enumerate() {
            let at = if cols.len() == 1 {
                0.0
            } else {
                i as f64 / (cols.len() - 1) as f64
            };
            let c = self.pen.of(*c, *a);
            g.add_color_stop_rgba(at, c.0, c.1, c.2, c.3);
        }
        let _ = self.cr.set_source(&g);
    }

    /// A vertical gradient across the whole canvas.
    fn sky(&self, cols: &[Rgb], to: f64) {
        let stops: Vec<(Rgb, f64)> = cols.iter().map(|c| (*c, 1.0)).collect();
        self.cr.rectangle(-2.0, -2.0, self.w + 4.0, self.h + 4.0);
        self.gradient(0.0, self.h * to, &stops);
        let _ = self.cr.fill();
    }

    fn ridge_y(&self, u: f64, base: f64, amp: f64, freq: f64, phase: f64) -> f64 {
        let a = (u * freq * 2.0 * PI + phase).sin();
        let b = (u * freq * 5.4 * PI / 2.0 + phase * 1.7).sin();
        base + amp * (0.6 * a + 0.4 * b)
    }

    /// A rolling silhouette filled down to the bottom edge.
    fn ridge(&self, base: f64, amp: f64, freq: f64, phase: f64) {
        let cr = self.cr;
        cr.move_to(-4.0, self.h * 1.05);
        for i in 0..=64 {
            let u = i as f64 / 64.0;
            cr.line_to(
                -4.0 + u * (self.w + 8.0),
                self.ridge_y(u, base, amp, freq, phase) * self.h,
            );
        }
        cr.line_to(self.w + 4.0, self.h * 1.05);
        cr.close_path();
    }

    fn stars(&self, n: usize, top: f64, bottom: f64) {
        let k = self.w.min(self.h) / 900.0;
        for _ in 0..n {
            let x = self.rand(0.0, 1.0) * self.w;
            let y = self.rand(top, bottom) * self.h;
            let r = self.rand(0.5, 1.6) * k;
            let a = self.rand(0.4, 0.95);
            self.ellipse(x, y, r, r);
            self.fill((1.0, 1.0, 0.92), a);
        }
    }

    fn cloud(&self, x: f64, y: f64, s: f64, c: Rgb, a: f64) {
        self.oval(x, y, 0.07 * s, 0.022 * s);
        self.fill(c, a);
        self.oval(x - 0.03 * s, y - 0.016 * s, 0.04 * s, 0.022 * s);
        self.fill(c, a);
        self.oval(x + 0.03 * s, y - 0.012 * s, 0.045 * s, 0.02 * s);
        self.fill(c, a);
    }

    fn pine(&self, x: f64, base: f64, height: f64, c: Rgb) {
        let tw = height * 0.16 * self.h / self.w;
        self.rect(x - tw / 2.0, base - height * 0.12, tw, height * 0.14);
        self.fill(c, 1.0);
        for k in 0..3 {
            let kf = k as f64;
            let top = base - height + kf * height * 0.24;
            let bot = base - height * 0.1 - (2.0 - kf) * height * 0.2;
            let half = (0.22 + 0.16 * kf) * height * self.h / self.w * 0.9;
            self.poly(&[(x, top), (x + half, bot), (x - half, bot)]);
            self.fill(c, 1.0);
        }
    }

    /// A little grain, cheap: a few hundred specks.
    fn grain(&self) {
        let k = (self.w.min(self.h) / 900.0).max(0.7);
        for i in 0..240 {
            let x = self.rand(0.0, 1.0) * self.w;
            let y = self.rand(0.0, 1.0) * self.h;
            let r = self.rand(0.4, 1.0) * k;
            self.ellipse(x + r, y + r, r, r);
            if i % 2 == 0 {
                self.cr.set_source_rgba(0.0, 0.0, 0.0, 0.035);
            } else {
                self.cr.set_source_rgba(1.0, 1.0, 1.0, 0.05);
            }
            let _ = self.cr.fill();
        }
    }

    // MARK: 1. Open Road

    fn open_road(&self) {
        self.sky(
            &[(0.58, 0.78, 0.92), (0.80, 0.90, 0.94), (0.99, 0.93, 0.82)],
            0.65,
        );
        self.cloud(0.2, 0.2, 1.4, (1.0, 1.0, 1.0), 0.7);
        self.cloud(0.78, 0.14, 1.1, (1.0, 1.0, 1.0), 0.6);
        self.cloud(0.55, 0.32, 0.8, (1.0, 1.0, 1.0), 0.45);
        self.ridge(0.62, 0.02, 1.3, 0.5);
        self.fill((0.66, 0.78, 0.68), 1.0);
        self.ridge(0.645, 0.016, 1.9, 2.0);
        self.fill((0.52, 0.70, 0.48), 1.0);
        let hz = 0.65;
        self.rect(-0.01, hz, 1.02, 1.0 - hz + 0.02);
        self.fill((0.55, 0.72, 0.36), 1.0);
        let vp = self.pt(0.5, hz);
        // Fields: stripes fanning out from the vanishing point, and bands
        // across.
        let tones: [Rgb; 3] = [(0.62, 0.77, 0.38), (0.80, 0.74, 0.40), (0.48, 0.66, 0.34)];
        for i in -12..12 {
            let x0 = 0.5 + i as f64 * 0.22;
            let x1 = x0 + 0.22;
            self.cr.move_to(vp.0, vp.1);
            let a = self.pt(x0 + (x0 - 0.5) * 3.0, 1.05);
            let b = self.pt(x1 + (x1 - 0.5) * 3.0, 1.05);
            self.cr.line_to(a.0, a.1);
            self.cr.line_to(b.0, b.1);
            self.cr.close_path();
            self.fill(
                tones[(((i % 3) + 3) % 3) as usize],
                if i % 2 == 0 { 0.9 } else { 0.5 },
            );
        }
        for k in 0..9 {
            let t0 = (k as f64 / 9.0).powi(2);
            let t1 = ((k as f64 + 0.5) / 9.0).powi(2);
            self.rect(-0.01, hz + (1.0 - hz) * t0, 1.02, (1.0 - hz) * (t1 - t0));
            self.fill((1.0, 1.0, 0.8), 0.1);
        }
        // The road.
        self.cr.move_to(vp.0 - 0.004 * self.w, vp.1);
        self.cr.line_to(vp.0 + 0.004 * self.w, vp.1);
        let a = self.pt(0.67, 1.02);
        let b = self.pt(0.33, 1.02);
        self.cr.line_to(a.0, a.1);
        self.cr.line_to(b.0, b.1);
        self.cr.close_path();
        self.fill((0.42, 0.42, 0.46), 1.0);
        let n = 14;
        for k in (0..n).step_by(2) {
            let t0 = (k as f64 / n as f64).powi(2);
            let t1 = ((k as f64 + 1.0) / n as f64).powi(2);
            let w0 = 0.002 + 0.007 * t0;
            let w1 = 0.002 + 0.007 * t1;
            let y0 = hz + (1.02 - hz) * t0;
            let y1 = hz + (1.02 - hz) * t1;
            self.poly(&[
                (0.5 - w0, y0),
                (0.5 + w0, y0),
                (0.5 + w1, y1),
                (0.5 - w1, y1),
            ]);
            self.fill((0.96, 0.9, 0.62), 1.0);
        }
        // Telegraph poles and the wires between them.
        for side in [-1.0, 1.0] {
            let mut tops: Vec<(f64, f64)> = vec![];
            for j in 0..7 {
                let t = ((j as f64 + 1.3) / 8.2_f64).powf(1.7);
                let y = hz + (1.02 - hz) * t;
                let x = 0.5 + side * (0.004 + 0.166 * t + 0.03 * t + 0.008);
                let ph = 0.2 * t;
                self.rect(x - 0.0015 - 0.002 * t, y - ph, 0.003 + 0.004 * t, ph);
                self.fill((0.30, 0.24, 0.22), 1.0);
                self.rect(
                    x - 0.008 * (0.4 + t),
                    y - ph,
                    0.016 * (0.4 + t),
                    0.004 + 0.006 * t,
                );
                self.fill((0.30, 0.24, 0.22), 1.0);
                tops.push(self.pt(x, y - ph));
            }
            for j in 0..tops.len() - 1 {
                let (p, q) = (tops[j], tops[j + 1]);
                self.cr.move_to(p.0, p.1);
                quad(
                    self.cr,
                    p,
                    ((p.0 + q.0) / 2.0, (p.1 + q.1) / 2.0 + 0.012 * self.h),
                    q,
                );
                self.stroke((0.28, 0.24, 0.24), 1.0, 0.7);
            }
        }
    }

    // MARK: 2. Desert Highway

    fn mesa(&self, cx: f64, wd: f64, ht: f64, base: f64) {
        const SHAPE: [(f64, f64); 8] = [
            (-0.5, 0.0),
            (-0.46, -0.55),
            (-0.40, -0.58),
            (-0.38, -1.0),
            (0.30, -1.0),
            (0.33, -0.6),
            (0.40, -0.55),
            (0.5, 0.0),
        ];
        let pts: Vec<(f64, f64)> = SHAPE
            .iter()
            .map(|(x, y)| (cx + x * wd, base + y * ht))
            .collect();
        self.poly(&pts);
    }

    fn desert_highway(&self) {
        self.sky(
            &[
                (0.26, 0.18, 0.44),
                (0.62, 0.30, 0.50),
                (0.94, 0.52, 0.44),
                (0.99, 0.76, 0.46),
            ],
            0.67,
        );
        let hz = 0.67;
        for (k, a) in [(1.9, 0.12), (1.45, 0.2), (0.98, 0.9)] {
            self.disc(0.74, hz, 0.12 * k);
            self.fill((1.0, 0.82, 0.5), a);
        }
        self.disc(0.74, hz, 0.12);
        self.fill((1.0, 0.88, 0.55), 1.0);
        for (cx, wd, ht) in [
            (0.12, 0.2, 0.14),
            (0.34, 0.14, 0.09),
            (0.9, 0.2, 0.15),
            (0.64, 0.1, 0.05),
        ] {
            self.mesa(cx, wd, ht, hz + 0.01);
            self.fill((0.62, 0.34, 0.50), 1.0);
        }
        for (cx, wd, ht) in [
            (0.04, 0.26, 0.2),
            (0.23, 0.15, 0.1),
            (0.97, 0.22, 0.17),
            (0.8, 0.12, 0.07),
        ] {
            self.mesa(cx, wd, ht, hz + 0.02);
            self.fill((0.74, 0.36, 0.34), 1.0);
        }
        self.cr.rectangle(-2.0, hz * self.h, self.w + 4.0, self.h);
        self.gradient(
            hz * self.h,
            self.h,
            &[((0.72, 0.36, 0.32), 1.0), ((0.40, 0.19, 0.28), 1.0)],
        );
        let _ = self.cr.fill();
        // The winding road, as a ribbon along a centre line.
        let centre = |t: f64| {
            (
                (0.5 + (t * PI * 1.6).sin() * 0.17 * t) * self.w,
                (hz + (1.03 - hz) * t.powf(1.6)) * self.h,
            )
        };
        let half = |t: f64| (0.003 + 0.13 * t) * self.w;
        let mut left: Vec<(f64, f64)> = vec![];
        let mut right: Vec<(f64, f64)> = vec![];
        for i in 0..=40 {
            let t = i as f64 / 40.0;
            let c = centre(t);
            let hw = half(t);
            left.push((c.0 - hw, c.1));
            right.push((c.0 + hw, c.1));
        }
        self.cr.move_to(left[0].0, left[0].1);
        for q in &left[1..] {
            self.cr.line_to(q.0, q.1);
        }
        for q in right.iter().rev() {
            self.cr.line_to(q.0, q.1);
        }
        self.cr.close_path();
        self.fill((0.27, 0.19, 0.30), 1.0);
        for k in (1..20).step_by(2) {
            let t0 = k as f64 / 20.0;
            let t1 = (k as f64 + 1.0) / 20.0;
            let (a, b) = (centre(t0), centre(t1));
            let (d0, d1) = (half(t0) * 0.07, half(t1) * 0.07);
            self.cr.move_to(a.0 - d0, a.1);
            self.cr.line_to(a.0 + d0, a.1);
            self.cr.line_to(b.0 + d1, b.1);
            self.cr.line_to(b.0 - d1, b.1);
            self.cr.close_path();
            self.fill((0.98, 0.80, 0.50), 1.0);
        }
        // Saguaro silhouettes at the edges.
        for (x, y, k) in [(0.07, 0.93, 1.0), (0.14, 0.86, 0.6), (0.92, 0.9, 0.8)] {
            let c: Rgb = (0.20, 0.10, 0.20);
            let bw = 0.012 * k;
            self.rounded(
                (x - bw) * self.w,
                (y - 0.2 * k) * self.h,
                bw * 2.0 * self.w,
                0.2 * k * self.h,
                bw * self.w,
            );
            self.fill(c, 1.0);
            self.line(&[
                (x - bw, y - 0.07 * k),
                (x - 0.035 * k, y - 0.07 * k),
                (x - 0.035 * k, y - 0.13 * k),
            ]);
            self.stroke(c, 0.014 * self.w * k, 1.0);
            self.line(&[
                (x + bw, y - 0.1 * k),
                (x + 0.035 * k, y - 0.1 * k),
                (x + 0.035 * k, y - 0.16 * k),
            ]);
            self.stroke(c, 0.014 * self.w * k, 1.0);
        }
    }

    // MARK: 3. Coastal Cliffs

    /// A stepped cliff face at the left (side -1) or right (side 1) edge.
    fn cliff(&self, side: f64, top: f64, width: f64, steps: usize) {
        let x = |f: f64| if side < 0.0 { f } else { 1.0 - f };
        let mut pts: Vec<(f64, f64)> =
            vec![(x(-0.02), 1.05), (x(-0.02), top), (x(width), top + 0.015)];
        for i in 1..=steps {
            let f = i as f64 / steps as f64;
            let jitter = self.rand(-0.02, 0.02);
            pts.push((
                x(width * (1.0 - 0.5 * f) + jitter),
                top + (0.94 - top) * (f - 0.5 / steps as f64),
            ));
            pts.push((
                x(width * (1.0 - 0.5 * f) - 0.015 + jitter),
                top + (0.94 - top) * f,
            ));
        }
        pts.push((x(0.04), 1.05));
        self.poly(&pts);
    }

    fn coastal_cliffs(&self) {
        self.sky(
            &[(0.68, 0.84, 0.95), (0.88, 0.93, 0.94), (0.99, 0.92, 0.84)],
            0.56,
        );
        self.disc(0.58, 0.26, 0.05);
        self.fill((1.0, 0.96, 0.84), 0.7);
        self.cloud(0.3, 0.16, 1.2, (1.0, 1.0, 1.0), 0.7);
        self.cloud(0.8, 0.28, 0.9, (1.0, 1.0, 1.0), 0.55);
        let hz = 0.56;
        self.cr.rectangle(-2.0, hz * self.h, self.w + 4.0, self.h);
        self.gradient(
            hz * self.h,
            self.h,
            &[((0.46, 0.72, 0.80), 1.0), ((0.20, 0.46, 0.60), 1.0)],
        );
        let _ = self.cr.fill();
        self.ridge(0.55, 0.008, 2.2, 1.0);
        self.fill((0.62, 0.76, 0.78), 0.8);
        for _ in 0..16 {
            let y = self.rand(0.6, 0.96);
            let x = self.rand(0.1, 0.8);
            let l = self.rand(0.03, 0.1);
            self.rounded(
                x * self.w,
                y * self.h,
                l * self.w,
                0.003 * self.h + 1.0,
                2.0,
            );
            self.fill((1.0, 1.0, 1.0), 0.28);
        }
        // Far headlands, with the lighthouse on the right.
        self.cliff(-1.0, 0.52, 0.3, 4);
        self.fill((0.62, 0.58, 0.60), 1.0);
        self.cliff(1.0, 0.52, 0.27, 4);
        self.fill((0.62, 0.58, 0.60), 1.0);
        self.rect(0.88, 0.505, 0.12, 0.02);
        self.fill((0.50, 0.66, 0.44), 1.0);
        let (lx, base) = (0.9, 0.515);
        self.poly(&[(lx, 0.35), (0.62, 0.37), (0.62, 0.43)]);
        self.fill((1.0, 0.95, 0.65), 0.2);
        self.poly(&[
            (lx - 0.016, base),
            (lx - 0.009, 0.34),
            (lx + 0.009, 0.34),
            (lx + 0.016, base),
        ]);
        self.fill((0.97, 0.95, 0.92), 1.0);
        self.poly(&[
            (lx - 0.0135, 0.4),
            (lx - 0.0115, 0.37),
            (lx + 0.0115, 0.37),
            (lx + 0.0135, 0.4),
        ]);
        self.fill((0.84, 0.30, 0.28), 1.0);
        self.poly(&[
            (lx - 0.0155, 0.465),
            (lx - 0.0135, 0.435),
            (lx + 0.0135, 0.435),
            (lx + 0.0155, 0.465),
        ]);
        self.fill((0.84, 0.30, 0.28), 1.0);
        self.rect(lx - 0.012, 0.325, 0.024, 0.016);
        self.fill((1.0, 0.9, 0.5), 1.0);
        self.poly(&[(lx - 0.013, 0.325), (lx, 0.30), (lx + 0.013, 0.325)]);
        self.fill((0.30, 0.28, 0.34), 1.0);
        // Near cliffs, grass on top.
        self.cliff(-1.0, 0.64, 0.22, 5);
        self.fill((0.46, 0.40, 0.42), 1.0);
        self.cliff(1.0, 0.7, 0.2, 5);
        self.fill((0.44, 0.38, 0.41), 1.0);
        self.rect(-0.01, 0.635, 0.22, 0.016);
        self.fill((0.44, 0.62, 0.40), 1.0);
        self.rect(0.8, 0.695, 0.21, 0.016);
        self.fill((0.44, 0.62, 0.40), 1.0);
        for (x, y) in [(0.2, 0.9), (0.12, 0.96), (0.84, 0.92), (0.92, 0.97)] {
            self.oval(x, y, 0.05, 0.012);
            self.fill((1.0, 1.0, 1.0), 0.5);
        }
    }

    // MARK: 4. Mountain Lake

    fn peak(&self, cx: f64, wd: f64, ph: f64, wh: f64) {
        self.poly(&[
            (cx - wd, wh),
            (cx - wd * 0.4, wh - ph * 0.62),
            (cx - wd * 0.12, wh - ph * 0.78),
            (cx, wh - ph),
            (cx + wd * 0.2, wh - ph * 0.72),
            (cx + wd * 0.5, wh - ph * 0.5),
            (cx + wd, wh),
        ]);
    }

    fn cap(&self, cx: f64, wd: f64, ph: f64, wh: f64) {
        self.poly(&[
            (cx - wd * 0.3, wh - ph * 0.64),
            (cx - wd * 0.12, wh - ph * 0.78),
            (cx, wh - ph),
            (cx + wd * 0.2, wh - ph * 0.72),
            (cx + wd * 0.28, wh - ph * 0.62),
            (cx + wd * 0.12, wh - ph * 0.68),
            (cx, wh - ph * 0.6),
            (cx - wd * 0.1, wh - ph * 0.68),
        ]);
    }

    fn mountain_lake(&self) {
        let wh = 0.62;
        self.sky(
            &[(0.72, 0.80, 0.95), (0.97, 0.86, 0.82), (0.99, 0.90, 0.78)],
            wh,
        );
        let far = [(0.14, 0.3, 0.3), (0.45, 0.28, 0.15), (0.8, 0.32, 0.3)];
        let near = [
            (0.03, 0.28, 0.34),
            (0.3, 0.24, 0.2),
            (0.7, 0.22, 0.17),
            (0.96, 0.3, 0.4),
        ];
        let far_c: Rgb = (0.62, 0.68, 0.84);
        let near_c: Rgb = (0.38, 0.48, 0.64);
        for p in far {
            self.peak(p.0, p.1, p.2, wh);
            self.fill(far_c, 1.0);
        }
        for p in far {
            self.cap(p.0, p.1, p.2, wh);
            self.fill((0.96, 0.96, 1.0), 1.0);
        }
        for p in near {
            self.peak(p.0, p.1, p.2, wh);
            self.fill(near_c, 1.0);
        }
        for p in near {
            self.cap(p.0, p.1, p.2, wh);
            self.fill((1.0, 1.0, 1.0), 1.0);
        }
        // Still water, with the peaks upside down in it.
        self.cr.rectangle(-2.0, wh * self.h, self.w + 4.0, self.h);
        self.gradient(
            wh * self.h,
            self.h,
            &[((0.58, 0.72, 0.82), 1.0), ((0.32, 0.50, 0.64), 1.0)],
        );
        let _ = self.cr.fill();
        let _ = self.cr.save();
        self.cr.rectangle(0.0, wh * self.h, self.w, self.h);
        self.cr.clip();
        self.cr.translate(0.0, 2.0 * wh * self.h);
        self.cr.scale(1.0, -1.0);
        for p in far {
            self.peak(p.0, p.1, p.2, wh);
            self.fill(far_c, 0.45);
        }
        for p in near {
            self.peak(p.0, p.1, p.2, wh);
            self.fill(near_c, 0.5);
        }
        for p in near {
            self.cap(p.0, p.1, p.2, wh);
            self.fill((1.0, 1.0, 1.0), 0.3);
        }
        let _ = self.cr.restore();
        for _ in 0..14 {
            let y = self.rand(wh + 0.03, 0.95);
            let x = self.rand(0.1, 0.8);
            let l = self.rand(0.04, 0.12);
            self.rounded(
                x * self.w,
                y * self.h,
                l * self.w,
                0.003 * self.h + 1.0,
                2.0,
            );
            self.fill((1.0, 1.0, 1.0), 0.3);
        }
        // Shore and pines at the edges.
        let shore: Rgb = (0.20, 0.34, 0.30);
        self.ridge(0.94, 0.02, 1.4, 0.3);
        self.fill(shore, 1.0);
        for (x, hgt, b) in [
            (0.03, 0.34, 0.95),
            (0.09, 0.26, 0.96),
            (0.16, 0.2, 0.94),
            (0.22, 0.1, 0.9),
            (0.97, 0.36, 0.95),
            (0.9, 0.28, 0.96),
            (0.83, 0.2, 0.94),
            (0.77, 0.09, 0.9),
        ] {
            self.pine(x, b, hgt, shore);
        }
        self.pine(0.04, 0.66, 0.1, (0.28, 0.40, 0.38));
        self.pine(0.95, 0.66, 0.09, (0.28, 0.40, 0.38));
    }

    // MARK: 5. Rice Terraces

    fn rice_terraces(&self) {
        self.sky(&[(0.84, 0.92, 0.90), (0.97, 0.95, 0.88)], 0.5);
        self.ridge(0.30, 0.05, 1.1, 0.4);
        self.fill((0.74, 0.84, 0.82), 1.0);
        self.ridge(0.37, 0.05, 1.6, 2.2);
        self.fill((0.64, 0.78, 0.74), 1.0);
        self.ridge(0.43, 0.04, 2.1, 4.1);
        self.fill((0.54, 0.72, 0.62), 1.0);
        self.cr.rectangle(0.0, 0.3 * self.h, self.w, 0.24 * self.h);
        self.gradient(
            0.3 * self.h,
            0.54 * self.h,
            &[
                ((1.0, 1.0, 0.97), 0.0),
                ((1.0, 1.0, 0.97), 0.5),
                ((1.0, 1.0, 0.97), 0.0),
            ],
        );
        let _ = self.cr.fill();
        let greens: [Rgb; 4] = [
            (0.50, 0.70, 0.40),
            (0.62, 0.78, 0.46),
            (0.42, 0.62, 0.38),
            (0.70, 0.80, 0.50),
        ];
        for k in 0..10 {
            let kf = k as f64;
            let base = 0.5 + kf * 0.058;
            let amp = 0.012 + 0.004 * kf;
            self.ridge(base, amp, 0.9 + 0.2 * (k % 3) as f64, kf * 1.3);
            self.fill_keep(greens[k % 4], 1.0);
            self.stroke((0.86, 0.94, 0.80), 1.6, 0.6);
        }
        self.cr.rectangle(0.0, 0.46 * self.h, self.w, 0.14 * self.h);
        self.gradient(
            0.46 * self.h,
            0.6 * self.h,
            &[
                ((1.0, 1.0, 0.97), 0.0),
                ((1.0, 1.0, 0.97), 0.28),
                ((1.0, 1.0, 0.97), 0.0),
            ],
        );
        let _ = self.cr.fill();
    }

    // MARK: 6. Northern Lights

    fn northern_lights(&self) {
        self.sky(
            &[(0.02, 0.05, 0.15), (0.05, 0.14, 0.26), (0.08, 0.24, 0.32)],
            0.8,
        );
        self.stars(130, 0.0, 0.6);
        let ribbons: [(f64, f64, f64, f64, Rgb); 4] = [
            (0.16, 0.1, 1.3, 0.4, (0.35, 0.95, 0.65)),
            (0.26, 0.12, 1.7, 2.3, (0.30, 0.85, 0.85)),
            (0.12, 0.08, 2.1, 4.4, (0.55, 0.45, 0.92)),
            (0.32, 0.09, 1.2, 1.1, (0.40, 0.92, 0.55)),
        ];
        // Upstream blurs the whole layer; cairo has no blur, so each ribbon
        // is laid down a few times, a little apart and faint, which softens
        // its edge the same way.
        let k = self.w.min(self.h) * 0.014;
        for (y0, ht, f, ph, c) in ribbons {
            for pass in 0..5 {
                let off = (pass as f64 - 2.0) * k * 0.5;
                let cr = self.cr;
                for i in 0..=60 {
                    let u = i as f64 / 60.0;
                    let y = (y0 + 0.07 * (u * f * 2.0 * PI + ph).sin()) * self.h + off;
                    if i == 0 {
                        cr.move_to(u * self.w, y);
                    } else {
                        cr.line_to(u * self.w, y);
                    }
                }
                for i in (0..=60).rev() {
                    let u = i as f64 / 60.0;
                    let top = y0 + 0.07 * (u * f * 2.0 * PI + ph).sin();
                    cr.line_to(
                        u * self.w,
                        (top + ht * (0.7 + 0.3 * (u * 9.0 + ph).sin())) * self.h + off,
                    );
                }
                cr.close_path();
                self.gradient(
                    (y0 - 0.07) * self.h + off,
                    (y0 + ht + 0.07) * self.h + off,
                    &[(c, 0.0), (c, 0.6 / 3.0), ((0.3, 0.8, 0.7), 0.0)],
                );
                let _ = cr.fill();
            }
        }
        self.ridge(0.68, 0.05, 1.2, 1.0);
        self.fill((0.30, 0.40, 0.56), 1.0);
        self.ridge(0.79, 0.035, 1.7, 3.2);
        self.fill((0.72, 0.80, 0.92), 1.0);
        // The cabin on the near ridge.
        let cx = 0.8;
        let cy = self.ridge_y(0.8, 0.79, 0.035, 1.7, 3.2);
        self.rect(cx - 0.028, cy - 0.05, 0.056, 0.058);
        self.fill((0.30, 0.20, 0.20), 1.0);
        self.poly(&[
            (cx - 0.036, cy - 0.048),
            (cx, cy - 0.095),
            (cx + 0.036, cy - 0.048),
        ]);
        self.fill((0.20, 0.14, 0.16), 1.0);
        self.rect(cx + 0.012, cy - 0.095, 0.01, 0.03);
        self.fill((0.20, 0.14, 0.16), 1.0);
        self.disc(cx - 0.005, cy - 0.028, 0.026);
        self.fill((1.0, 0.85, 0.4), 0.25);
        self.rect(cx - 0.014, cy - 0.036, 0.018, 0.02);
        self.fill((1.0, 0.85, 0.45), 1.0);
        self.pine(cx - 0.07, cy + 0.01, 0.1, (0.14, 0.22, 0.26));
        self.pine(cx + 0.075, cy + 0.01, 0.13, (0.14, 0.22, 0.26));
        self.ridge(0.92, 0.025, 1.3, 5.0);
        self.fill((0.86, 0.92, 1.0), 1.0);
    }

    // MARK: 7. Saturn Rise

    /// Half of a tilted ring, front or back.
    fn ring_path(&self, front: bool, c: (f64, f64), rx: f64, ry: f64, tilt: f64) {
        let cr = self.cr;
        let _ = cr.save();
        cr.translate(c.0, c.1);
        cr.rotate(tilt);
        cr.scale(rx, ry);
        cr.new_sub_path();
        if front {
            cr.arc(0.0, 0.0, 1.0, 0.0, PI);
        } else {
            cr.arc(0.0, 0.0, 1.0, PI, 2.0 * PI);
        }
        let _ = cr.restore();
    }

    /// A ring is stroked in its own tilted, squashed frame, so the line is
    /// stroked there too and comes out the width upstream's does.
    fn stroke_ring(
        &self,
        front: bool,
        c: (f64, f64),
        rx: f64,
        ry: f64,
        tilt: f64,
        col: Rgb,
        width: f64,
    ) {
        let cr = self.cr;
        let _ = cr.save();
        cr.translate(c.0, c.1);
        cr.rotate(tilt);
        cr.scale(rx, ry);
        cr.new_sub_path();
        if front {
            cr.arc(0.0, 0.0, 1.0, 0.0, PI);
        } else {
            cr.arc(0.0, 0.0, 1.0, PI, 2.0 * PI);
        }
        set(cr, self.pen.of(col, 1.0));
        cr.set_line_width(width / rx.max(0.001));
        cr.set_line_cap(cairo::LineCap::Round);
        let _ = cr.stroke();
        let _ = cr.restore();
    }

    fn saturn_rise(&self) {
        self.sky(
            &[(0.04, 0.03, 0.14), (0.20, 0.10, 0.30), (0.52, 0.24, 0.36)],
            0.82,
        );
        self.stars(170, 0.0, 0.75);
        // A small far moon.
        self.disc(0.16, 0.24, 0.035);
        self.fill((0.72, 0.68, 0.76), 1.0);
        self.disc(0.15, 0.235, 0.008);
        self.fill((0.55, 0.52, 0.6), 0.8);
        let c = self.pt(0.7, 0.66);
        let r = 0.2 * self.h;
        let tilt = -0.3;
        let ring_w = r * 0.1;
        self.stroke_ring(false, c, r * 2.1, r * 0.5, tilt, (0.92, 0.82, 0.64), ring_w);
        self.stroke_ring(
            false,
            c,
            r * 1.7,
            r * 0.4,
            tilt,
            (0.80, 0.68, 0.52),
            ring_w * 0.5,
        );
        self.ellipse(c.0, c.1, r, r);
        self.fill((0.94, 0.80, 0.56), 1.0);
        let _ = self.cr.save();
        self.ellipse(c.0, c.1, r, r);
        self.cr.clip();
        for (i, f) in [-0.6, -0.25, 0.05, 0.4].iter().enumerate() {
            self.cr.rectangle(
                c.0 - r,
                c.1 + f * r,
                2.0 * r,
                r * if i % 2 == 0 { 0.2 } else { 0.12 },
            );
            self.fill((0.78, 0.54, 0.38), 0.45);
        }
        self.ellipse(c.0 - r * 0.45, c.1 - r * 0.1, r, r);
        self.fill((0.2, 0.08, 0.2), 0.35);
        let _ = self.cr.restore();
        self.stroke_ring(true, c, r * 2.1, r * 0.5, tilt, (0.92, 0.82, 0.64), ring_w);
        self.stroke_ring(
            true,
            c,
            r * 1.7,
            r * 0.4,
            tilt,
            (0.80, 0.68, 0.52),
            ring_w * 0.5,
        );
        // Rocky horizon.
        self.ridge(0.8, 0.03, 2.4, 0.7);
        self.fill((0.30, 0.14, 0.30), 1.0);
        for _ in 0..14 {
            let x = self.rand(0.0, 1.0);
            let y = self.ridge_y(x, 0.8, 0.03, 2.4, 0.7);
            let s = self.rand(0.012, 0.03);
            self.poly(&[
                (x - s, y + 0.01),
                (x - s * 0.3, y - s * 1.6),
                (x + s * 0.5, y - s),
                (x + s, y + 0.01),
            ]);
            self.fill((0.30, 0.14, 0.30), 1.0);
        }
        self.ridge(0.9, 0.025, 1.6, 2.5);
        self.fill((0.15, 0.07, 0.20), 1.0);
        for _ in 0..10 {
            let x = self.rand(0.0, 1.0);
            let y = self.ridge_y(x, 0.9, 0.025, 1.6, 2.5);
            let s = self.rand(0.015, 0.04);
            self.poly(&[
                (x - s, y + 0.01),
                (x - s * 0.5, y - s * 1.2),
                (x + s * 0.3, y - s * 1.5),
                (x + s, y + 0.01),
            ]);
            self.fill((0.15, 0.07, 0.20), 1.0);
        }
    }

    // MARK: 8. Moonscape

    fn moonscape(&self) {
        self.sky(
            &[(0.02, 0.03, 0.09), (0.07, 0.08, 0.18), (0.14, 0.14, 0.24)],
            0.72,
        );
        self.stars(160, 0.0, 0.66);
        let c = self.pt(0.78, 0.27);
        let r = 0.09 * self.h;
        self.ellipse(c.0, c.1, r * 1.08, r * 1.08);
        self.stroke((0.55, 0.75, 1.0), 2.0, 0.4);
        self.ellipse(c.0, c.1, r, r);
        self.fill((0.22, 0.46, 0.84), 1.0);
        let _ = self.cr.save();
        self.ellipse(c.0, c.1, r, r);
        self.cr.clip();
        for (dx, dy, sx, sy) in [
            (-0.3, -0.2, 0.5, 0.35),
            (0.35, 0.25, 0.4, 0.5),
            (-0.1, 0.45, 0.3, 0.2),
        ] {
            self.ellipse(c.0 + dx * r, c.1 + dy * r, sx * r / 2.0, sy * r / 2.0);
            self.fill((0.40, 0.68, 0.40), 1.0);
        }
        for (dx, dy) in [(-0.1, -0.5), (0.3, 0.0), (-0.4, 0.3)] {
            self.ellipse(c.0 + dx * r, c.1 + dy * r, 0.4 * r, 0.1 * r);
            self.fill((1.0, 1.0, 1.0), 0.55);
        }
        self.ellipse(c.0 - r * 0.5, c.1 + r * 0.2, r, r);
        self.fill((0.02, 0.03, 0.1), 0.45);
        let _ = self.cr.restore();
        self.ridge(0.68, 0.012, 2.6, 0.5);
        self.fill((0.46, 0.46, 0.52), 1.0);
        self.ridge(0.73, 0.014, 1.5, 2.2);
        self.gradient(
            0.73 * self.h,
            self.h,
            &[((0.70, 0.70, 0.74), 1.0), ((0.50, 0.50, 0.56), 1.0)],
        );
        let _ = self.cr.fill();
        for _ in 0..26 {
            let x = self.rand(0.02, 0.98);
            let y = self.rand(0.76, 0.98);
            if (x - 0.5).abs() < 0.2 && y < 0.86 {
                continue;
            }
            let rx = self.rand(0.025, 0.08) * (0.6 + (y - 0.75));
            let ry = rx * self.w / self.h * 0.22;
            self.oval(x, y, rx, ry);
            self.fill((0.40, 0.40, 0.46), 0.8);
            self.oval(x, y + ry * 0.18, rx * 0.88, ry * 0.8);
            self.fill((0.50, 0.50, 0.56), 0.7);
            self.oval(x, y, rx, ry);
            self.stroke((0.84, 0.84, 0.88), 1.2, 0.5);
        }
    }

    // MARK: 9. City at Night

    fn city_at_night(&self) {
        self.sky(
            &[
                (0.08, 0.08, 0.28),
                (0.34, 0.20, 0.50),
                (0.80, 0.46, 0.52),
                (0.98, 0.66, 0.50),
            ],
            0.86,
        );
        self.stars(70, 0.0, 0.45);
        let mc = self.pt(0.78, 0.2);
        let mr = 0.06 * self.h;
        self.ellipse(mc.0, mc.1, mr * 2.2, mr * 2.2);
        self.fill((1.0, 0.95, 0.7), 0.1);
        // Upstream clips the crescent away with an inverse clip; here the
        // moon and the bite out of it are one path with the even-odd rule,
        // which leaves the same crescent.
        self.cr.set_fill_rule(cairo::FillRule::EvenOdd);
        self.ellipse(mc.0, mc.1, mr, mr);
        self.ellipse(mc.0 + mr * 0.45, mc.1 - mr * 0.2, mr, mr);
        self.fill((1.0, 0.95, 0.72), 1.0);
        self.cr.set_fill_rule(cairo::FillRule::Winding);
        let layers: [(f64, Rgb, bool); 3] = [
            (0.84, (0.34, 0.26, 0.54), false),
            (0.90, (0.20, 0.16, 0.38), true),
            (1.0, (0.10, 0.08, 0.22), true),
        ];
        for (li, layer) in layers.iter().enumerate() {
            let mut x = -0.01;
            while x < 1.01 {
                let bw = self.rand(0.03, 0.065);
                let edge = (x + bw / 2.0 - 0.5).abs() * 2.0;
                let ht = (0.05 + self.rand(0.0, 0.05))
                    + (0.05 + self.rand(0.0, 0.2)) * edge * edge * (1.2 - li as f64 * 0.2);
                let top = layer.0 - ht;
                self.rect(x, top, bw, ht + 0.2);
                self.fill(layer.1, 1.0);
                if self.rand(0.0, 1.0) < 0.25 {
                    self.rect(x + bw / 2.0 - 0.001, top - 0.03, 0.002, 0.03);
                    self.fill(layer.1, 1.0);
                }
                if layer.2 {
                    let cols = ((bw / 0.011) as usize).max(1);
                    let rows = ((ht / 0.02) as usize).max(1);
                    for c_i in 0..cols {
                        for r_i in 0..rows {
                            if self.rand(0.0, 1.0) >= 0.4 {
                                continue;
                            }
                            self.rect(
                                x + 0.006 + c_i as f64 * 0.011,
                                top + 0.008 + r_i as f64 * 0.02,
                                0.005,
                                0.01,
                            );
                            self.fill((1.0, 0.86, 0.46), 0.85);
                        }
                    }
                }
                x += bw + self.rand(0.0, 0.004);
            }
        }
    }

    // MARK: 10. Monsoon Forest

    fn monsoon_forest(&self) {
        self.sky(&[(0.66, 0.74, 0.72), (0.84, 0.89, 0.85)], 0.6);
        let tones: [Rgb; 5] = [
            (0.60, 0.72, 0.66),
            (0.44, 0.62, 0.52),
            (0.32, 0.52, 0.42),
            (0.20, 0.38, 0.30),
            (0.11, 0.25, 0.20),
        ];
        let bases = [0.44, 0.54, 0.64, 0.75, 0.88];
        for (i, base) in bases.iter().enumerate() {
            let n = 26 + i * 2;
            let lift = if i >= 3 { 0.3 } else { 0.05 };
            for j in 0..=n {
                let u = j as f64 / n as f64;
                let edge = ((u - 0.5).abs() * 2.0).powi(2);
                let y = base - lift * edge + self.rand(-0.015, 0.015);
                let rr = self.rand(0.045, 0.085) * (0.8 + 0.1 * i as f64);
                self.oval(u, y, rr, rr * self.w / self.h * 0.8 * 0.9);
                self.fill(tones[i], 1.0);
            }
            self.rect(-0.01, base + 0.02, 1.02, 1.1 - base);
            self.fill(tones[i], 1.0);
            if i < 4 {
                self.cr
                    .rectangle(0.0, (base - 0.05) * self.h, self.w, 0.2 * self.h);
                self.gradient(
                    (base - 0.05) * self.h,
                    (base + 0.15) * self.h,
                    &[
                        ((0.92, 0.96, 0.94), 0.0),
                        ((0.92, 0.96, 0.94), 0.42),
                        ((0.92, 0.96, 0.94), 0.0),
                    ],
                );
                let _ = self.cr.fill();
            }
        }
        for x in [0.05, 0.12, 0.9, 0.96] {
            let jitter = self.rand(-0.02, 0.02);
            self.line(&[(x, 0.35), (x + jitter, 1.02)]);
            self.stroke((0.08, 0.18, 0.15), 0.012 * self.w, 0.8);
        }
        for _ in 0..260 {
            let x = self.rand(0.0, 1.05) * self.w;
            let y = self.rand(-0.05, 1.0) * self.h;
            let l = self.rand(0.03, 0.06) * self.h;
            self.cr.move_to(x, y);
            self.cr.line_to(x - l * 0.16, y + l);
            self.stroke((0.92, 0.96, 0.98), 0.9, 0.3);
        }
    }
}

/// A quadratic curve, which cairo draws as the cubic it is: the control
/// point is pulled two thirds of the way from each end.
fn quad(cr: &cairo::Context, from: (f64, f64), control: (f64, f64), to: (f64, f64)) {
    cr.curve_to(
        from.0 + 2.0 / 3.0 * (control.0 - from.0),
        from.1 + 2.0 / 3.0 * (control.1 - from.1),
        to.0 + 2.0 / 3.0 * (control.0 - to.0),
        to.1 + 2.0 / 3.0 * (control.1 - to.1),
        to.0,
        to.1,
    );
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::home_theme::Theme;

    fn canvas(w: i32, h: i32) -> (cairo::ImageSurface, cairo::Context) {
        let s = cairo::ImageSurface::create(cairo::Format::ARgb32, w, h).unwrap();
        let cr = cairo::Context::new(&s).unwrap();
        (s, cr)
    }

    /// Something is painted everywhere for each of the ten walls, in both
    /// looks: no scene leaves the canvas bare.
    #[test]
    fn every_wall_covers_its_canvas() {
        for theme in Theme::WALLS {
            for dark in [false, true] {
                let (mut surface, cr) = canvas(96, 60);
                paint(*theme, &cr, 96.0, 60.0, dark);
                drop(cr);
                let data = surface.data().expect("pixels");
                let painted = data.chunks(4).filter(|p| p[3] > 0).count();
                assert_eq!(painted, 96 * 60, "{} in {dark:?}", theme.title());
            }
        }
    }

    /// The same wall twice is the same wall: the generator is seeded by the
    /// theme's own name.
    #[test]
    fn a_wall_is_the_same_wall_each_time() {
        let bytes = |theme| {
            let (mut surface, cr) = canvas(64, 40);
            paint(theme, &cr, 64.0, 40.0, false);
            drop(cr);
            surface.data().expect("pixels").to_vec()
        };
        assert_eq!(bytes(Theme::CityAtNight), bytes(Theme::CityAtNight));
        assert_ne!(bytes(Theme::CityAtNight), bytes(Theme::Moonscape));
    }

    /// A theme outside the ten paints nothing here (its own family does).
    #[test]
    fn only_the_walls_are_walls() {
        let (mut surface, cr) = canvas(32, 20);
        paint(Theme::Stickers, &cr, 32.0, 20.0, false);
        drop(cr);
        let data = surface.data().expect("pixels");
        assert!(data.chunks(4).all(|p| p[3] == 0));
    }

    /// The dark look takes the pigments down, so a wall is not the same
    /// pixels in both (Pen).
    #[test]
    fn the_dark_look_is_its_own() {
        let bytes = |dark| {
            let (mut surface, cr) = canvas(48, 30);
            paint(Theme::RiceTerraces, &cr, 48.0, 30.0, dark);
            drop(cr);
            surface.data().expect("pixels").to_vec()
        };
        assert_ne!(bytes(false), bytes(true));
    }
}
