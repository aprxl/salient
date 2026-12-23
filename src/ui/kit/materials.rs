//! The things on the staff table, drawn in code under the same light as the
//! map (from the upper left): paper, wood, brass, counters and rubber stamps.
//! Every function works in physical pixels; `s` is pixels per interface unit.

use super::bitmap::{Bitmap, Rgb, box_distance, mix, noise, scale};
use atomos::renderer::GlyphMask;

/// Room around an object for its shadow, in interface units.
pub const MARGIN: f32 = 12.;

pub const INK: Rgb = [42, 32, 24];
pub const RED: Rgb = [166, 38, 30];
pub const BLUE: Rgb = [38, 62, 104];
pub const GREEN: Rgb = [52, 90, 54];
pub const PAPER: Rgb = [232, 220, 188];
pub const MANILA: Rgb = [208, 174, 118];
pub const BUFF: Rgb = [222, 204, 160];
pub const TAPE: Rgb = [238, 229, 196];
pub const BRASS: Rgb = [182, 142, 70];
pub const WOOD: Rgb = [104, 66, 38];
pub const FELT: Rgb = [46, 62, 48];

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Sheet {
    /// A typed page.
    Plain,
    /// Ruled for accounts, with a red margin.
    Ledger,
    /// Squared paper for charts.
    Graph,
    /// A folder or index card in manila.
    Manila,
    /// A telegram form.
    Telegram,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Edge {
    Cut,
    /// Torn off along the bottom.
    Torn,
    /// Punched for a file along the left.
    Punched,
}

fn shadow(b: &mut Bitmap, r: [f32; 4], radius: f32, s: f32, strength: f32) {
    let drop = [r[0] + 3. * s, r[1] + 5. * s, r[2] + 3. * s, r[3] + 5. * s];
    b.shade(|x, y| {
        let d = box_distance(x, y, drop, radius + 2. * s);
        let soft = (0.5 - d / (7. * s)).clamp(0., 1.);
        ([12, 8, 4], soft * soft * strength)
    });
}

/// A sheet of paper `w` by `h` units, inside a shadow margin.
pub fn paper(w: f32, h: f32, s: f32, sheet: Sheet, edge: Edge, seed: u32) -> Bitmap {
    let m = MARGIN * s;
    let mut b = Bitmap::new(w * s + 2. * m, h * s + 2. * m);
    let r = [m, m, m + w * s, m + h * s];
    shadow(&mut b, r, 1. * s, s, 0.55);
    let base = match sheet {
        Sheet::Plain | Sheet::Graph => PAPER,
        Sheet::Ledger => [226, 218, 184],
        Sheet::Manila => MANILA,
        Sheet::Telegram => BUFF,
    };
    b.shade(|x, y| {
        let mut inside = (0.5 - box_distance(x, y, r, 1.5 * s)).clamp(0., 1.);
        let (u, v) = ((x - m) / s, (y - m) / s);
        let mut rim = 0.;
        if edge == Edge::Torn {
            let tear = h - 7. + noise(u / 9., 0.3, seed) * 5. + noise(u / 2.3, 0.7, seed) * 2.5;
            inside *= ((tear - v) * s + 0.5).clamp(0., 1.);
            rim = (1. - (tear - v) / 2.5).clamp(0., 1.);
        }
        if edge == Edge::Punched {
            let pitch = 46.;
            let near = ((v - 24.) / pitch)
                .round()
                .clamp(0., ((h - 48.) / pitch).floor());
            let d = (u - 9.).hypot(v - 24. - near * pitch);
            inside *= ((d - 4.2) * s + 0.5).clamp(0., 1.);
            rim = -((1. - (d - 4.2) / 2.).clamp(0., 1.));
        }
        if inside <= 0. {
            return (base, 0.);
        }
        let mottle = noise(u / 90., v / 70., seed) - 0.5;
        let cloud = noise(u / 23., v / 19., seed ^ 7) - 0.5;
        let grain = noise(u * 1.4, v * 1.4, seed ^ 13) - 0.5;
        let fibre = noise(u / 5., v / 0.9, seed ^ 29);
        let mut c = scale(base, 1. + mottle * 0.13 + cloud * 0.07 + grain * 0.09);
        if fibre > 0.79 {
            c = mix(c, [130, 105, 70], (fibre - 0.79) * 1.4);
        }
        // Age browns the edges.
        let depth = -box_distance(x, y, r, 1.5 * s) / s;
        c = mix(
            c,
            [150, 112, 62],
            (1. - depth / 16.).clamp(0., 1.).powi(2) * 0.42,
        );
        match sheet {
            Sheet::Ledger => {
                let line = ((v - 6.) / 18.).fract().abs();
                if v > 6. && (line * 18.) < 0.9 {
                    c = mix(c, [86, 122, 142], 0.34);
                }
                if (u - 20.).abs() < 0.7 || (u - 23.).abs() < 0.7 {
                    c = mix(c, RED, 0.4);
                }
            }
            Sheet::Graph => {
                let fine = |t: f32, pitch: f32| (t / pitch).fract().abs() * pitch < 0.8;
                if fine(u, 12.) || fine(v, 12.) {
                    c = mix(c, [84, 130, 128], 0.22);
                }
            }
            Sheet::Telegram => {
                if (v - 26.).abs() < 1. {
                    c = mix(c, RED, 0.55);
                }
            }
            Sheet::Plain | Sheet::Manila => {}
        }
        if rim > 0. {
            c = mix(c, [250, 244, 224], rim * 0.8);
        } else if rim < 0. {
            c = mix(c, [110, 84, 52], -rim * 0.6);
        }
        (c, inside)
    });
    b
}

fn grain(u: f32, v: f32, seed: u32) -> Rgb {
    let plank = (v / 118.).floor();
    let shift = (plank * 0.618).fract() * 900.;
    let warp = noise((u + shift) / 160., v / 60., seed);
    let fibre = noise((u + shift) / 260., v / 7. + warp * 7., seed ^ 3);
    let fine = noise(u / 40., v / 1.6, seed ^ 5);
    let tone = fibre * 0.8 + (plank * 0.377).fract().abs() * 0.3;
    let c = mix([58, 34, 21], [122, 80, 46], tone);
    let seam = ((v / 118. - 0.5).fract().abs() - 0.5).abs() * 118.;
    scale(
        c,
        (0.84 + fine * 0.34) * (1. - (1. - seam / 2.5).clamp(0., 1.) * 0.45),
    )
}

/// The table top, or a wooden block with a bevel when `raised`.
pub fn wood(w: f32, h: f32, s: f32, raised: bool, seed: u32) -> Bitmap {
    if !raised {
        let mut b = Bitmap::new(w * s, h * s);
        let (cx, cy) = (w * 0.38, h * 0.28);
        b.shade(|x, y| {
            let (u, v) = (x / s, y / s);
            // A lamp above the upper left.
            let d = ((u - cx) / w).hypot((v - cy) / h);
            (scale(grain(u, v, seed), 1.22 - d * 0.62), 1.)
        });
        return b;
    }
    let m = MARGIN * s;
    let mut b = Bitmap::new(w * s + 2. * m, h * s + 2. * m);
    let r = [m, m, m + w * s, m + h * s];
    shadow(&mut b, r, 4. * s, s, 0.6);
    b.shade(|x, y| {
        let d = box_distance(x, y, r, 4. * s);
        let (u, v) = ((x - m) / s, (y - m) / s);
        let mut c = scale(grain(u, v + 40., seed), 0.92);
        let bevel = (1. + d / (5. * s)).clamp(0., 1.);
        let lit = 0.5 - (u + v) / (w + h);
        c = scale(c, 1. + bevel * if lit > 0. { 0.55 } else { -0.45 });
        (c, (0.5 - d).clamp(0., 1.))
    });
    b
}

fn screw(b: &mut Bitmap, at: [f32; 2], s: f32, turn: f32) {
    b.disc([at[0] + s, at[1] + s], 4.2 * s, [40, 26, 10], 0.55);
    b.disc(at, 3.8 * s, scale(BRASS, 0.72), 1.);
    b.disc(
        [at[0] - 0.7 * s, at[1] - 0.7 * s],
        2.8 * s,
        scale(BRASS, 1.28),
        1.,
    );
    let (sin, cos) = turn.sin_cos();
    let reach = 3.1 * s;
    b.line(
        [at[0] - cos * reach, at[1] - sin * reach],
        [at[0] + cos * reach, at[1] + sin * reach],
        1.3 * s,
        [58, 38, 14],
        0.95,
    );
}

/// A screwed-down brass plate.
pub fn brass(w: f32, h: f32, s: f32, screws: bool, seed: u32) -> Bitmap {
    let m = MARGIN * s;
    let mut b = Bitmap::new(w * s + 2. * m, h * s + 2. * m);
    let r = [m, m, m + w * s, m + h * s];
    let radius = 4. * s;
    shadow(&mut b, r, radius, s, 0.55);
    b.shade(|x, y| {
        let d = box_distance(x, y, r, radius);
        let (u, v) = ((x - m) / s, (y - m) / s);
        let brushed = noise(u / 40., v * 1.3, seed) - 0.5;
        let sheen = noise((u + v) / 70., (u - v) / 300., seed ^ 3) - 0.5;
        let mut c = scale(BRASS, 1.08 - v / h * 0.24 + brushed * 0.22 + sheen * 0.34);
        let tarnish = noise(u / 26., v / 22., seed ^ 11);
        c = mix(c, [104, 88, 52], (tarnish - 0.6).max(0.));
        let bevel = (1. + d / (3.5 * s)).clamp(0., 1.);
        let top = (u.min(v)) < (w - u).min(h - v);
        c = scale(c, 1. + bevel * if top { 0.5 } else { -0.45 });
        (c, (0.5 - d).clamp(0., 1.))
    });
    if screws {
        let inset = 8. * s;
        for (i, at) in [
            [r[0] + inset, r[1] + inset],
            [r[2] - inset, r[1] + inset],
            [r[0] + inset, r[3] - inset],
            [r[2] - inset, r[3] - inset],
        ]
        .into_iter()
        .enumerate()
        {
            screw(&mut b, at, s, seed as f32 * 0.7 + i as f32 * 2.1);
        }
    }
    b
}

/// A square wooden counter with a painted face; `down` sits it in the tray.
pub fn counter(size: f32, s: f32, face: Rgb, down: bool, seed: u32) -> Bitmap {
    let m = MARGIN * s;
    let side = size * s;
    let mut b = Bitmap::new(side + 2. * m, side + 2. * m);
    let lift = if down { 1.5 * s } else { 0. };
    let r = [m + lift, m + lift, m + side + lift, m + side + lift];
    let radius = 5. * s;
    shadow(&mut b, r, radius, s, if down { 0.3 } else { 0.62 });
    b.shade(|x, y| {
        let d = box_distance(x, y, r, radius);
        let (u, v) = ((x - r[0]) / s, (y - r[1]) / s);
        let inner = box_distance(
            x,
            y,
            [r[0] + 4. * s, r[1] + 4. * s, r[2] - 4. * s, r[3] - 4. * s],
            2. * s,
        );
        let wear = noise(u / 7., v / 6., seed);
        let mut c = if inner < 0. {
            let paint = scale(face, 0.93 + wear * 0.14);
            mix(
                paint,
                grain(u * 2., v * 2., seed),
                (wear - 0.72).max(0.) * 2.2,
            )
        } else {
            scale(grain(u * 1.6, v * 1.6 + 7., seed), 1.35)
        };
        let bevel = (1. + d / (3.5 * s)).clamp(0., 1.);
        let top = (u.min(v)) < (size - u).min(size - v);
        c = scale(c, 1. + bevel * if top { 0.55 } else { -0.45 });
        if inner.abs() < 0.8 * s {
            c = scale(c, 0.6);
        }
        (c, (0.5 - d).clamp(0., 1.))
    });
    b
}

/// A turned wooden knob for the throw lever.
pub fn knob(w: f32, h: f32, s: f32) -> Bitmap {
    let m = MARGIN * s;
    let mut b = Bitmap::new(w * s + 2. * m, h * s + 2. * m);
    let r = [m, m, m + w * s, m + h * s];
    let radius = h * 0.48 * s;
    shadow(&mut b, r, radius, s, 0.7);
    b.shade(|x, y| {
        let d = box_distance(x, y, r, radius);
        let v = (y - m) / (h * s);
        let round = (1. - (v * 2. - 0.7).powi(2)).max(0.);
        let ribs = if ((x - m) / s / 4.).fract() < 0.2 {
            0.8
        } else {
            1.
        };
        let c = scale([96, 30, 22], (0.45 + round) * ribs);
        let gleam = (1. - (v - 0.24).abs() / 0.09).max(0.);
        (
            mix(c, [255, 214, 180], gleam * 0.55),
            (0.5 - d).clamp(0., 1.),
        )
    });
    b
}

/// A brass drawing pin.
pub fn pin(s: f32) -> Bitmap {
    let size = 18. * s;
    let mut b = Bitmap::new(size, size);
    b.disc([size * 0.6, size * 0.64], 6. * s, [20, 12, 4], 0.4);
    b.disc([size * 0.48, size * 0.46], 6. * s, scale(BRASS, 0.8), 1.);
    b.disc([size * 0.43, size * 0.4], 4.2 * s, scale(BRASS, 1.2), 1.);
    b.disc([size * 0.39, size * 0.36], 1.8 * s, [255, 236, 180], 0.9);
    b
}

/// A rubber stamp: words in a double frame, turned by `angle` radians, with
/// the ink unevenly taken. `glyphs` are the coverage masks of the lettering,
/// placed in the unturned stamp of `w` by `h` units.
pub fn stamp(
    glyphs: &[GlyphMask],
    w: f32,
    h: f32,
    s: f32,
    color: Rgb,
    angle: f32,
    seed: u32,
) -> Bitmap {
    let (flat_w, flat_h) = ((w * s).ceil() as usize, (h * s).ceil() as usize);
    let mut flat = vec![0f32; flat_w * flat_h];
    for g in glyphs {
        for y in 0..g.height as usize {
            for x in 0..g.width as usize {
                let (px, py) = (g.left + x as i32, g.top + y as i32);
                if px >= 0 && py >= 0 && (px as usize) < flat_w && (py as usize) < flat_h {
                    let at = py as usize * flat_w + px as usize;
                    flat[at] = flat[at].max(f32::from(g.alpha[y * g.width as usize + x]) / 255.);
                }
            }
        }
    }
    let frame = |u: f32, v: f32| {
        let band = |inset: f32, thick: f32| {
            let d = box_distance(u, v, [inset, inset, w - inset, h - inset], 2.);
            (0.5 - (d + thick * 0.5).abs() * s + thick * 0.5 * s).clamp(0., 1.)
        };
        band(1., h * 0.085).max(band(h * 0.15, h * 0.035))
    };
    let (sin, cos) = angle.sin_cos();
    let mut b = Bitmap::new(
        (w * cos.abs() + h * sin.abs() + 4.) * s,
        (w * sin.abs() + h * cos.abs() + 4.) * s,
    );
    let centre = [b.width as f32 * 0.5, b.height as f32 * 0.5];
    b.shade(|x, y| {
        let (dx, dy) = (x - centre[0], y - centre[1]);
        let px = dx * cos + dy * sin + flat_w as f32 * 0.5;
        let py = -dx * sin + dy * cos + flat_h as f32 * 0.5;
        let sample = |ix: f32, iy: f32| {
            if ix < 0. || iy < 0. || ix >= flat_w as f32 || iy >= flat_h as f32 {
                0.
            } else {
                flat[iy as usize * flat_w + ix as usize]
            }
        };
        let (fx, fy) = ((px - 0.5).fract(), (py - 0.5).fract());
        let (x0, y0) = (px - 0.5 - fx, py - 0.5 - fy);
        let top = sample(x0, y0) * (1. - fx) + sample(x0 + 1., y0) * fx;
        let bottom = sample(x0, y0 + 1.) * (1. - fx) + sample(x0 + 1., y0 + 1.) * fx;
        let ink = (top + (bottom - top) * fy).max(frame(px / s, py / s));
        if ink <= 0. {
            return (color, 0.);
        }
        let worn = noise(px / (9. * s), py / (7. * s), seed);
        let speck = noise(px / (1.3 * s), py / (1.3 * s), seed ^ 5);
        let take =
            (0.96 - (worn - 0.58).max(0.) * 1.4 - (speck - 0.7).max(0.) * 1.5).clamp(0.3, 0.96);
        (color, ink * take)
    });
    b
}

/// A strip of red and black hazard paint.
pub fn hazard(w: f32, h: f32, s: f32) -> Bitmap {
    let mut b = Bitmap::new(w * s, h * s);
    b.shade(|x, y| {
        let (u, v) = (x / s, y / s);
        let stripe = ((u + v) / 22.).rem_euclid(1.) < 0.5;
        let c = if stripe { [188, 40, 28] } else { [36, 26, 20] };
        (scale(c, 0.85 + noise(u / 3., v / 3., 9) * 0.3), 1.)
    });
    b
}
