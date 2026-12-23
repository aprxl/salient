//! Which cells are land: warped continent shapes, straits and fractal noise,
//! cut at whatever height gives the wanted land fraction.

use super::grid::Grid;
use super::noise::{Noise, smoothstep};
use super::{Setting, generate::Ctx};
use crate::rng::Rng;

/// Smallest land and water bodies the map may contain.
pub(super) const MIN_LAND: u32 = 60;
pub(super) const MIN_WATER: u32 = 40;

/// A rotated ellipse in map units (1 unit = the square root of the map area).
struct Blob {
    centre: [f32; 2],
    axis: [f32; 2],
    radii: [f32; 2],
    weight: f32,
}

impl Blob {
    /// 0 at the centre, 1 on the ellipse.
    fn radius_at(&self, x: f32, y: f32) -> f32 {
        let (dx, dy) = (x - self.centre[0], y - self.centre[1]);
        let a = (dx * self.axis[0] + dy * self.axis[1]) / self.radii[0];
        let b = (dy * self.axis[0] - dx * self.axis[1]) / self.radii[1];
        (a * a + b * b).sqrt()
    }
}

pub(super) fn unit_vector(rng: &mut Rng) -> [f32; 2] {
    loop {
        let x = rng.next_f32() * 2. - 1.;
        let y = rng.next_f32() * 2. - 1.;
        let d = x * x + y * y;
        if (0.05..=1.).contains(&d) {
            let d = d.sqrt();
            return [x / d, y / d];
        }
    }
}

pub(super) fn between(rng: &mut Rng, low: f32, high: f32) -> f32 {
    low + (high - low) * rng.next_f32()
}

struct Layout {
    land: Vec<Blob>,
    sea: Vec<Blob>,
    /// How strongly each of the left, right, top and bottom edges is sea.
    edges: [f32; 4],
}

fn layout(rng: &mut Rng, hx: f32, hy: f32, safe: bool) -> Layout {
    let blob = |rng: &mut Rng, centre: [f32; 2], rx: f32, ry: f32, weight: f32| Blob {
        centre,
        axis: unit_vector(rng),
        radii: [rx, ry],
        weight,
    };
    let mut land = Vec::new();
    let mut sea = Vec::new();
    let mut edges = [0.; 4];
    for edge in &mut edges {
        if rng.next_f32() < 0.55 {
            *edge = between(rng, 0.45, 0.9);
        }
    }
    // Mirroring keeps every layout from always facing the same way.
    let flip = [
        if rng.next_u32() & 1 == 0 { 1. } else { -1. },
        if rng.next_u32() & 1 == 0 { 1. } else { -1. },
    ];
    let at = |x: f32, y: f32| [x * hx * flip[0], y * hy * flip[1]];
    let kind = if safe { 4 } else { rng.range(0, 4) };
    match kind {
        // Two continents facing each other across a winding sea.
        0 => {
            for side in [-1., 1.] {
                let c = at(side * between(rng, 0.5, 0.7), between(rng, -0.3, 0.3));
                land.push(blob(rng, c, hx * 0.75, hy * 1.05, 1.));
            }
            let lean = between(rng, -0.35, 0.35);
            sea.push(Blob {
                centre: at(between(rng, -0.12, 0.12), 0.),
                axis: normalise([lean, 1.]),
                radii: [hy * 1.5, hx * between(rng, 0.16, 0.27)],
                weight: 0.9,
            });
            // Sometimes a narrow land bridge spans it.
            if rng.next_f32() < 0.65 {
                let c = at(0., between(rng, -0.6, 0.6));
                land.push(Blob {
                    centre: c,
                    axis: normalise([1., between(rng, -0.4, 0.4)]),
                    radii: [hx * 0.55, hy * 0.13],
                    weight: 1.5,
                });
            }
        }
        // A ring of land around a great inland sea with a way out.
        1 => {
            land.push(blob(rng, at(0., 0.), hx * 1.35, hy * 1.35, 1.));
            let c = at(between(rng, -0.2, 0.2), between(rng, -0.15, 0.15));
            let (rx, ry) = (between(rng, 0.45, 0.65), between(rng, 0.35, 0.55));
            sea.push(Blob {
                centre: c,
                axis: normalise([1., between(rng, -0.3, 0.3)]),
                radii: [hx * rx, hy * ry],
                weight: 1.4,
            });
            let out = at(between(rng, 0.6, 0.9), between(rng, -0.8, 0.8));
            sea.push(channel(c, out, hy * 0.1, 1.0));
            for _ in 0..rng.range(1, 3) {
                let p = [
                    c[0] + between(rng, -0.5, 0.5) * hx * rx,
                    c[1] + between(rng, -0.5, 0.5) * hy * ry,
                ];
                let r = between(rng, 0.04, 0.09);
                land.push(blob(rng, p, r * 1.6, r, 1.6));
            }
        }
        // Several landmasses of unequal size.
        2 => {
            let spots = [[-0.55, -0.45], [0.55, -0.35], [-0.35, 0.55], [0.5, 0.5]];
            let big = rng.range(0, 4) as usize;
            for (i, s) in spots.iter().enumerate() {
                let c = at(
                    s[0] + between(rng, -0.2, 0.2),
                    s[1] + between(rng, -0.2, 0.2),
                );
                let size = if i == big {
                    between(rng, 0.75, 0.95)
                } else {
                    between(rng, 0.4, 0.65)
                };
                land.push(blob(rng, c, hx * size, hy * size * 0.9, 1.));
            }
        }
        // One continent cut into by long gulfs, making peninsulas.
        3 => {
            land.push(blob(rng, at(0., 0.), hx * 1.3, hy * 1.3, 1.));
            let gulfs = rng.range(3, 6);
            for g in 0..gulfs {
                let along = between(rng, -0.8, 0.8);
                let from = match (g + rng.range(0, 2)) % 4 {
                    0 => at(-1.05, along),
                    1 => at(1.05, along),
                    2 => at(along, -1.05),
                    _ => at(along, 1.05),
                };
                let to = at(between(rng, -0.35, 0.35), between(rng, -0.35, 0.35));
                let width = hy * between(rng, 0.09, 0.17);
                sea.push(channel(from, to, width, 1.2));
            }
            let c = at(between(rng, -0.35, 0.35), between(rng, -0.35, 0.35));
            sea.push(blob(rng, c, hx * 0.28, hy * 0.26, 1.1));
        }
        // The fallback: one broad continent that always satisfies the rules.
        _ => {
            land.push(blob(rng, at(0., 0.), hx * 1.2, hy * 1.2, 1.3));
            edges = [0.5; 4];
        }
    }
    Layout { land, sea, edges }
}

fn normalise(v: [f32; 2]) -> [f32; 2] {
    let d = (v[0] * v[0] + v[1] * v[1]).sqrt().max(1e-6);
    [v[0] / d, v[1] / d]
}

/// A long thin sea blob running from `a` to `b`.
fn channel(a: [f32; 2], b: [f32; 2], width: f32, weight: f32) -> Blob {
    let d = [b[0] - a[0], b[1] - a[1]];
    let length = (d[0] * d[0] + d[1] * d[1]).sqrt();
    Blob {
        centre: [(a[0] + b[0]) * 0.5, (a[1] + b[1]) * 0.5],
        axis: normalise(d),
        radii: [length * 0.62, width],
        weight,
    }
}

/// The land mask, with no land or water body below the minimum size.
pub(super) fn generate(ctx: &Ctx, safe: bool) -> Vec<bool> {
    let grid = ctx.grid;
    let mut rng = ctx.rng.fork(1);
    let unit = 1. / (grid.len() as f32).sqrt();
    let (hx, hy) = (grid.w as f32 * unit * 0.5, grid.h as f32 * unit * 0.5);
    let shape = layout(&mut rng, hx, hy, safe);
    let [warp_x, warp_y, rough, fine] = std::array::from_fn(|_| Noise(rng.next_u32()));

    let mut potential = Vec::with_capacity(grid.len());
    for y in 0..grid.h {
        for x in 0..grid.w {
            let px = x as f32 * unit - hx;
            let py = y as f32 * unit - hy;
            let wx = px
                + 0.11 * warp_x.fbm(px * 3., py * 3., 3)
                + 0.035 * warp_x.fbm(px * 11. + 40., py * 11., 3);
            let wy = py
                + 0.11 * warp_y.fbm(px * 3., py * 3., 3)
                + 0.035 * warp_y.fbm(px * 11. + 40., py * 11., 3);
            let mut value = -0.6f32;
            for b in &shape.land {
                value = value.max((1. - b.radius_at(wx, wy)) * b.weight);
            }
            for b in &shape.sea {
                let r = b.radius_at(wx, wy);
                value -= smoothstep(1.5, 0.3, r) * b.weight;
            }
            value += 0.55 * rough.fbm(wx * 3.5, wy * 3.5, 5);
            value += 0.10 * fine.fbm(wx * 18., wy * 18., 3);
            let edge_distance = [wx + hx, hx - wx, wy + hy, hy - wy];
            for (d, weight) in edge_distance.iter().zip(shape.edges) {
                value -= weight * smoothstep(0.13, 0., *d);
            }
            potential.push(value);
        }
    }

    let fraction = match ctx.setting {
        Setting::Taiga => between(&mut rng, 0.57, 0.66),
        Setting::Desert => between(&mut rng, 0.57, 0.68),
        Setting::Tundra => between(&mut rng, 0.60, 0.70),
    };
    let fraction = if safe { 0.66 } else { fraction };
    let cut = percentile(potential.clone(), 1. - fraction);
    let mut land: Vec<bool> = potential.iter().map(|&v| v > cut).collect();
    tidy(grid, &mut land);
    islands(ctx, &mut ctx.rng.fork(5), &mut land);
    if ctx.setting == Setting::Desert {
        // The only small water in a desert is the rare lake added below, so
        // drop the ponds that coasts and islands happen to enclose.
        fill_ponds(grid, &mut land);
    }
    lakes(ctx, &mut rng, &mut land);
    tidy(grid, &mut land);
    land
}

/// Land bodies no larger than this are islands: objectives to be reached by
/// boat, where nobody starts.
pub(super) fn island_limit(cells: usize) -> u32 {
    (cells as u32 / 160).max(200)
}

/// Raises islands of mixed sizes in the open seas, spread apart from each other
/// and at varied distances from the mainland.
fn islands(ctx: &Ctx, rng: &mut Rng, land: &mut [bool]) {
    let grid = ctx.grid;
    let limit = island_limit(grid.len());
    // Only seas with long coasts, so that several nations can launch at them.
    let water: Vec<bool> = land.iter().map(|&l| !l).collect();
    let (labels, sizes) = grid.components(&water);
    let offshore = grid.distance(land);
    let open: Vec<u32> = (0..grid.len())
        .filter(|&i| !land[i] && sizes[labels[i] as usize] as usize >= grid.len() / 25)
        .map(|i| i as u32)
        .collect();
    if open.is_empty() {
        return;
    }

    let size = (grid.len() as f32 / 1_024_000.).sqrt();
    let wanted = if rng.next_f32() < 0.06 {
        rng.range(2, 5)
    } else {
        rng.range(6, 11)
    };
    let wanted = (wanted as f32 * size.clamp(0.45, 1.)).round() as usize;
    // Radii from the island limit, leaving headroom for ragged coasts.
    let largest = (limit as f32 / std::f32::consts::PI).sqrt() * 0.75;
    let smallest = (largest * 0.3).max(6.);
    let shore = Noise(rng.next_u32());
    let mut placed: Vec<([f32; 2], f32)> = Vec::new();
    for attempt in 0..wanted * 400 {
        if placed.len() == wanted {
            break;
        }
        let cell = open[rng.range(0, open.len() as u32) as usize] as usize;
        let (cx, cy) = ((cell % grid.w) as f32, (cell / grid.w) as f32);
        let u = rng.next_f32();
        let stretch = between(rng, 1., 1.5);
        let gap = between(rng, 0., 1.);
        // Ask for less when the seas turn out to be crowded.
        let patience = attempt / (wanted * 100);
        let radius = if patience >= 3 {
            smallest
        } else {
            smallest + (largest - smallest).max(0.) * u
        };
        let extent = radius * stretch * 1.2;
        let near = 5. + gap * gap * 70. * ctx.feature;
        let room = offshore[cell] - extent;
        let spread = ctx.span * [0.17, 0.11, 0.06, 0.02][patience.min(3)];
        let edge = cx.min(cy).min(grid.w as f32 - cx).min(grid.h as f32 - cy);
        if room < 5.
            || edge < extent + 2.
            || (patience < 2 && (room < near || room > near + 30. * ctx.feature))
            || placed.iter().any(|&([x, y], other)| {
                let d = ((cx - x) * (cx - x) + (cy - y) * (cy - y)).sqrt();
                d < (extent + other + 8.).max(spread)
            })
        {
            continue;
        }
        placed.push(([cx, cy], extent));
        let [ax, ay] = unit_vector(rng);
        let reach = extent * 1.3 + 2.;
        let grain = (radius * 0.75).max(4.);
        for y in (cy - reach).max(0.) as usize..((cy + reach) as usize + 1).min(grid.h) {
            for x in (cx - reach).max(0.) as usize..((cx + reach) as usize + 1).min(grid.w) {
                let (dx, dy) = (x as f32 - cx, y as f32 - cy);
                let a = (dx * ax + dy * ay) / stretch;
                let b = (dy * ax - dx * ay) * stretch;
                let wobble = 1. + 0.75 * shore.fbm(x as f32 / grain, y as f32 / grain, 4);
                if (a * a + b * b).sqrt() < radius * wobble.min(1.3) {
                    land[y * grid.w + x] = true;
                }
            }
        }
    }
}

/// The value below which `fraction` of `values` lie.
pub(super) fn percentile(mut values: Vec<f32>, fraction: f32) -> f32 {
    if values.is_empty() {
        return 0.;
    }
    let k = ((values.len() - 1) as f32 * fraction.clamp(0., 1.)) as usize;
    *values.select_nth_unstable_by(k, f32::total_cmp).1
}

fn lakes(ctx: &Ctx, rng: &mut Rng, land: &mut [bool]) {
    let grid = ctx.grid;
    let (count, low, high) = match ctx.setting {
        Setting::Taiga => (rng.range(3, 8), 7., 17.),
        Setting::Tundra => (rng.range(1, 4), 6., 12.),
        // A rare single oasis.
        Setting::Desert => (u32::from(rng.next_f32() < 0.35), 9., 14.),
    };
    let shore = Noise(rng.next_u32());
    let water: Vec<bool> = land.iter().map(|&l| !l).collect();
    let coast = grid.distance(&water);
    for _ in 0..count {
        let radius = (between(rng, low, high) * ctx.feature).max(5.);
        for _try in 0..200 {
            let i = rng.range(0, grid.len() as u32) as usize;
            if coast[i] < radius * 2.5 {
                continue;
            }
            let (cx, cy) = (i % grid.w, i / grid.w);
            let [ax, ay] = unit_vector(rng);
            let reach = (radius * 2.6) as usize;
            for y in cy.saturating_sub(reach)..(cy + reach).min(grid.h) {
                for x in cx.saturating_sub(reach)..(cx + reach).min(grid.w) {
                    let (dx, dy) = (x as f32 - cx as f32, y as f32 - cy as f32);
                    let a = (dx * ax + dy * ay) / 1.5;
                    let b = dy * ax - dx * ay;
                    let wobble = 1. + 0.8 * shore.fbm(x as f32 / 11., y as f32 / 11., 3);
                    if (a * a + b * b).sqrt() < radius * wobble {
                        land[y * grid.w + x] = false;
                    }
                }
            }
            break;
        }
    }
}

/// Fills enclosed water that is too small to count as an inland sea.
fn fill_ponds(grid: Grid, land: &mut [bool]) {
    let water: Vec<bool> = land.iter().map(|&l| !l).collect();
    let (labels, sizes) = grid.components(&water);
    let open = grid.edge_labels(&labels, sizes.len());
    for (cell, &label) in land.iter_mut().zip(&labels) {
        let l = label as usize;
        if l != 0 && !open[l] && sizes[l] < (grid.len() / 100) as u32 {
            *cell = true;
        }
    }
}

/// Sinks islands below [`MIN_LAND`], then fills water below [`MIN_WATER`].
fn tidy(grid: Grid, land: &mut [bool]) {
    let (labels, sizes) = grid.components(land);
    for (cell, &label) in land.iter_mut().zip(&labels) {
        *cell &= sizes[label as usize] >= MIN_LAND;
    }
    let water: Vec<bool> = land.iter().map(|&l| !l).collect();
    let (labels, sizes) = grid.components(&water);
    for (cell, &label) in land.iter_mut().zip(&labels) {
        if label != 0 && sizes[label as usize] < MIN_WATER {
            *cell = true;
        }
    }
}
