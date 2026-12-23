//! The stamp blocks: every marker icon, drawn from a few shapes into one
//! distance-field atlas. Original artwork, in `-1..1` with y pointing down.
//!
//! Tiles are ordered like `MarkerKind`, then `CounterKind`.

pub const TILE: u32 = 128;
pub const COLUMNS: u32 = 4;
/// Distance from the outline, in icon units, at which the field saturates.
const SPREAD: f32 = 0.12;

type P = [f32; 2];

enum Shape {
    Disc(P, f32),
    /// Centre and half extents.
    Box(P, P),
    /// A stroke with round ends.
    Line(P, P, f32),
    Poly(Vec<P>),
}

fn segment(p: P, a: P, b: P) -> f32 {
    let ab = [b[0] - a[0], b[1] - a[1]];
    let ap = [p[0] - a[0], p[1] - a[1]];
    let t =
        ((ap[0] * ab[0] + ap[1] * ab[1]) / (ab[0] * ab[0] + ab[1] * ab[1]).max(1e-6)).clamp(0., 1.);
    (ap[0] - ab[0] * t).hypot(ap[1] - ab[1] * t)
}

impl Shape {
    fn distance(&self, p: P) -> f32 {
        match self {
            Self::Disc(c, r) => (p[0] - c[0]).hypot(p[1] - c[1]) - r,
            Self::Box(c, h) => {
                let d = [(p[0] - c[0]).abs() - h[0], (p[1] - c[1]).abs() - h[1]];
                d[0].max(0.).hypot(d[1].max(0.)) + d[0].max(d[1]).min(0.)
            }
            Self::Line(a, b, w) => segment(p, *a, *b) - w * 0.5,
            Self::Poly(points) => {
                let (mut near, mut inside) = (f32::MAX, false);
                for (i, &a) in points.iter().enumerate() {
                    let b = points[(i + 1) % points.len()];
                    near = near.min(segment(p, a, b));
                    if (a[1] > p[1]) != (b[1] > p[1])
                        && p[0] < a[0] + (p[1] - a[1]) / (b[1] - a[1]) * (b[0] - a[0])
                    {
                        inside = !inside;
                    }
                }
                if inside { -near } else { near }
            }
        }
    }
}

/// Shapes applied in order; `true` adds ink, `false` cuts it away.
type Icon = Vec<(bool, Shape)>;

fn poly(points: &[P]) -> Shape {
    Shape::Poly(points.to_vec())
}

fn star(centre: P, outer: f32, inner: f32, points: u32) -> Shape {
    Shape::Poly(
        (0..points * 2)
            .map(|i| {
                let a = i as f32 / (points * 2) as f32 * std::f32::consts::TAU;
                let r = if i % 2 == 0 { outer } else { inner };
                [centre[0] + a.sin() * r, centre[1] - a.cos() * r]
            })
            .collect(),
    )
}

fn icons() -> Vec<Icon> {
    use Shape::{Box as Rect, Disc, Line};
    const INK: bool = true;
    const CUT: bool = false;
    let factory = vec![
        (
            INK,
            poly(&[
                [-0.94, 0.86],
                [-0.94, -0.06],
                [-0.4, -0.48],
                [-0.4, -0.06],
                [0.14, -0.48],
                [0.14, -0.06],
                [0.4, -0.06],
                [0.44, -0.94],
                [0.86, -0.94],
                [0.94, -0.06],
                [0.94, 0.86],
            ]),
        ),
        (CUT, Rect([-0.46, 0.42], [0.16, 0.18])),
        (CUT, Rect([0.34, 0.42], [0.16, 0.18])),
    ];
    let mut port = vec![
        (INK, Disc([0., -0.64], 0.32)),
        (CUT, Disc([0., -0.64], 0.11)),
        (INK, Line([0., -0.4], [0., 0.8], 0.3)),
        (INK, Line([-0.5, -0.16], [0.5, -0.16], 0.25)),
        (INK, poly(&[[-1.0, 0.0], [-0.4, 0.2], [-0.78, 0.56]])),
        (INK, poly(&[[1.0, 0.0], [0.4, 0.2], [0.78, 0.56]])),
    ];
    let arc = |k: f32| [(k).sin() * 0.72, (k).cos() * 0.7 + 0.12];
    port.extend((0..10).map(|i| {
        let a = -1.25 + i as f32 * 0.25;
        (INK, Line(arc(a), arc(a + 0.25), 0.28))
    }));
    // A pair of scales.
    let market = vec![
        (INK, Disc([0., -0.78], 0.2)),
        (INK, Line([0., -0.7], [0., 0.8], 0.2)),
        (INK, Line([-0.66, -0.56], [0.66, -0.56], 0.17)),
        (INK, Line([-0.5, 0.82], [0.5, 0.82], 0.2)),
        (INK, Line([-0.64, -0.5], [-0.96, 0.14], 0.1)),
        (INK, Line([-0.64, -0.5], [-0.32, 0.14], 0.1)),
        (INK, Line([0.64, -0.5], [0.96, 0.14], 0.1)),
        (INK, Line([0.64, -0.5], [0.32, 0.14], 0.1)),
        (
            INK,
            poly(&[[-1.0, 0.1], [-0.28, 0.1], [-0.46, 0.42], [-0.82, 0.42]]),
        ),
        (
            INK,
            poly(&[[0.28, 0.1], [1.0, 0.1], [0.82, 0.42], [0.46, 0.42]]),
        ),
    ];
    let mut bank = vec![
        (INK, poly(&[[-0.98, -0.3], [0., -0.96], [0.98, -0.3]])),
        (INK, Rect([0., -0.22], [0.9, 0.1])),
        (INK, Rect([0., 0.76], [0.96, 0.15])),
    ];
    bank.extend([-0.62, 0., 0.62].map(|x| (INK, Rect([x, 0.24], [0.17, 0.42]))));
    // A skyline: three blocks, the middle one tall and pointed.
    let city = vec![
        (INK, Rect([-0.66, 0.36], [0.3, 0.5])),
        (INK, Rect([0., 0.14], [0.26, 0.72])),
        (INK, poly(&[[-0.34, -0.54], [0., -0.98], [0.34, -0.54]])),
        (INK, Rect([0.66, 0.16], [0.3, 0.7])),
        (CUT, Line([-0.33, -0.4], [-0.33, 0.9], 0.09)),
        (CUT, Line([0.33, -0.4], [0.33, 0.9], 0.09)),
        (CUT, Rect([0., 0.68], [0.1, 0.2])),
    ];
    let base = vec![(INK, star([0., 0.06], 1.0, 0.42, 5))];
    let hospital = vec![
        (INK, Rect([0., 0.], [0.34, 0.9])),
        (INK, Rect([0., 0.], [0.9, 0.34])),
    ];
    let outpost = vec![
        (
            INK,
            poly(&[[-0.6, 0.9], [-0.46, -0.3], [0.46, -0.3], [0.6, 0.9]]),
        ),
        (INK, Rect([0., -0.4], [0.74, 0.2])),
        (INK, Rect([-0.56, -0.72], [0.18, 0.22])),
        (INK, Rect([0., -0.72], [0.17, 0.22])),
        (INK, Rect([0.56, -0.72], [0.18, 0.22])),
        (CUT, Disc([0., 0.36], 0.22)),
        (CUT, Rect([0., 0.68], [0.22, 0.32])),
    ];
    let silo = vec![
        (
            INK,
            poly(&[
                [0., -1.0],
                [0.34, -0.5],
                [0.34, 0.62],
                [-0.34, 0.62],
                [-0.34, -0.5],
            ]),
        ),
        (INK, poly(&[[-0.3, 0.0], [-0.86, 0.9], [-0.3, 0.66]])),
        (INK, poly(&[[0.3, 0.0], [0.86, 0.9], [0.3, 0.66]])),
        (CUT, Disc([0., -0.32], 0.16)),
    ];
    let tank = vec![
        (INK, Line([-0.6, 0.48], [0.6, 0.48], 0.66)),
        (
            INK,
            poly(&[[-0.84, 0.3], [-0.66, -0.06], [0.7, -0.06], [0.92, 0.3]]),
        ),
        (
            INK,
            poly(&[[-0.56, -0.02], [-0.4, -0.66], [0.22, -0.66], [0.42, -0.02]]),
        ),
        (INK, Line([0.2, -0.42], [1.0, -0.5], 0.24)),
        (CUT, Line([-0.56, 0.5], [0.56, 0.5], 0.14)),
    ];
    let warship = vec![
        (
            INK,
            poly(&[[-1.0, 0.08], [1.0, 0.04], [0.66, 0.68], [-0.72, 0.68]]),
        ),
        (INK, Rect([-0.04, -0.14], [0.36, 0.3])),
        (INK, Rect([-0.12, -0.56], [0.15, 0.24])),
        (INK, Line([0.14, -0.4], [0.14, -0.92], 0.13)),
        (INK, Line([0.4, -0.02], [0.94, -0.3], 0.18)),
        (INK, Line([-0.4, -0.02], [-0.94, -0.3], 0.18)),
    ];
    let spawn = vec![
        (INK, star([0., 0.], 0.98, 0.22, 4)),
        (INK, star([0., 0.], 0.5, 0.2, 8)),
        (CUT, Disc([0., 0.], 0.16)),
        (INK, Disc([0., 0.], 0.08)),
    ];
    // Twin barrels raised at the sky over a mount.
    let flak = vec![
        (INK, Line([-0.42, 0.34], [0.26, -0.86], 0.2)),
        (INK, Line([0.04, 0.5], [0.72, -0.7], 0.2)),
        (INK, Disc([-0.14, 0.34], 0.36)),
        (
            INK,
            poly(&[[-0.78, 0.9], [-0.5, 0.5], [0.34, 0.5], [0.62, 0.9]]),
        ),
        (CUT, Disc([-0.14, 0.34], 0.12)),
        (INK, Disc([0.56, -0.96], 0.04)),
        (INK, Disc([0.96, -0.82], 0.04)),
    ];
    let trade = vec![
        (INK, poly(&[[-0.04, -0.94], [-0.04, 0.26], [-0.76, 0.26]])),
        (INK, poly(&[[0.12, -0.64], [0.66, 0.26], [0.12, 0.26]])),
        (
            INK,
            poly(&[[-0.94, 0.42], [0.94, 0.42], [0.58, 0.84], [-0.6, 0.84]]),
        ),
    ];
    let mut trader = vec![
        (
            INK,
            poly(&[[-0.7, -0.4], [0.5, -0.4], [0.4, 0.28], [-0.6, 0.28]]),
        ),
        (INK, Line([0.45, 0.14], [0.96, -0.12], 0.13)),
        (INK, Disc([-0.42, -0.5], 0.22)),
        (INK, Disc([0., -0.56], 0.26)),
    ];
    for x in [-0.42, 0.24] {
        trader.push((CUT, Disc([x, 0.5], 0.36)));
        trader.push((INK, Disc([x, 0.5], 0.3)));
        trader.push((CUT, Disc([x, 0.5], 0.11)));
    }
    let troops = vec![
        (
            INK,
            poly(&[
                [-0.96, 0.16],
                [0.6, 0.16],
                [0.96, -0.12],
                [0.78, 0.7],
                [-0.82, 0.7],
            ]),
        ),
        (INK, poly(&[[-0.48, -0.36], [-0.06, -0.92], [0.36, -0.36]])),
        (INK, Rect([-0.06, -0.2], [0.15, 0.22])),
        (CUT, Line([-0.7, 0.43], [0.6, 0.43], 0.09)),
    ];
    vec![
        factory, port, market, bank, city, base, hospital, outpost, silo, tank, warship, spawn,
        flak, trade, trader, troops,
    ]
}

/// The atlas as one byte per pixel: 128 on the outline, higher inside.
pub fn atlas() -> (u32, Vec<u8>) {
    let side = TILE * COLUMNS;
    let mut out = vec![0; (side * side) as usize];
    for (i, icon) in icons().iter().enumerate() {
        let (cx, cy) = (i as u32 % COLUMNS * TILE, i as u32 / COLUMNS * TILE);
        for y in 0..TILE {
            for x in 0..TILE {
                // A margin of an eighth on each side keeps mips apart.
                let p = [x, y].map(|n| ((n as f32 + 0.5) / TILE as f32 * 2. - 1.) * 1.14);
                let mut d = f32::MAX;
                for (ink, shape) in icon {
                    let s = shape.distance(p);
                    d = if *ink { d.min(s) } else { d.max(-s) };
                }
                let v = (0.5 - d * 0.5 / SPREAD).clamp(0., 1.);
                out[((cy + y) * side + cx + x) as usize] = (v * 255.) as u8;
            }
        }
    }
    (side, out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_icon_has_ink_and_stays_in_its_tile() {
        let (side, atlas) = atlas();
        for i in 0..icons().len() as u32 {
            let at =
                |x, y| atlas[((i / COLUMNS * TILE + y) * side + i % COLUMNS * TILE + x) as usize];
            let ink = (0..TILE * TILE)
                .filter(|p| at(p % TILE, p / TILE) > 127)
                .count();
            assert!(ink > 1200, "icon {i} has {ink} inked pixels");
            for k in 0..TILE {
                for v in [at(k, 0), at(k, TILE - 1), at(0, k), at(TILE - 1, k)] {
                    assert!(v < 128, "icon {i} touches its tile edge");
                }
            }
        }
    }
}
