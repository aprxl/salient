//! Land heights and ground cover for each setting.

use super::generate::Ctx;
use super::land::{between, island_limit, percentile, unit_vector};
use super::noise::{Noise, smoothstep};
use super::{Setting, Terrain};
use crate::rng::Rng;

/// Heights at or above these read as hills and mountains.
pub(super) const HILL: f32 = 0.17;
pub(super) const MOUNTAIN: f32 = 0.40;
/// Tundra is so flat that its little hills start much lower.
pub(super) const TUNDRA_HILL: f32 = 0.066;

pub(super) struct Relief {
    /// Height of each land cell before shores are eased down to the water.
    pub height: Vec<f32>,
    /// The terrain a low-lying cell has; hills and mountains come from height.
    pub cover: Vec<Terrain>,
}

pub(super) fn generate(ctx: &Ctx, land: &[bool], coast: &[f32]) -> Relief {
    let mut rng = ctx.rng.fork(2);
    let mut relief = match ctx.setting {
        Setting::Taiga => taiga(ctx, &mut rng, land, coast),
        Setting::Desert => desert(ctx, &mut rng, land, coast),
        Setting::Tundra => tundra(ctx, &mut rng, land),
    };
    if ctx.setting != Setting::Tundra {
        island_crags(ctx, &mut rng, land, coast, &mut relief.height);
    }
    relief
}

/// Gives islands rocky middles, so they are not all flat.
fn island_crags(ctx: &Ctx, rng: &mut Rng, land: &[bool], coast: &[f32], height: &mut [f32]) {
    let noise = Noise(rng.next_u32());
    let (labels, sizes) = ctx.grid.components(land);
    let limit = island_limit(ctx.grid.len());
    for (i, h) in height.iter_mut().enumerate() {
        if land[i] && sizes[labels[i] as usize] <= limit {
            let (x, y) = ((i % ctx.grid.w) as f32, (i / ctx.grid.w) as f32);
            let patch = smoothstep(-0.05, 0.35, noise.fbm(x / 21., y / 21., 3));
            let inner = smoothstep(2., 11., coast[i]);
            *h += inner * patch * (0.08 + 0.26 * noise.ridged(x / 13., y / 13., 3));
        }
    }
}

/// Fades high ground out towards the sea by a ragged margin, so that coastal
/// plains vary in width instead of tracing the shoreline.
fn inland(ctx: &Ctx, noise: Noise, coast: f32, x: f32, y: f32) -> f32 {
    let s = 1. / (45. * ctx.feature);
    let margin = coast * (1. + 1.1 * noise.fbm(x * s, y * s, 3));
    0.12 + 0.88 * smoothstep(0., 34. * ctx.feature, margin)
}

/// Mountain spines: meandering polylines, returned as a field that is 1 on a
/// crest and falls to 0 one foothill width away. Gaps along a spine form passes.
fn ranges(
    ctx: &Ctx,
    rng: &mut Rng,
    coast: &[f32],
    count: u32,
    length: (f32, f32),
    width: (f32, f32),
) -> Vec<f32> {
    let grid = ctx.grid;
    let passes = Noise(rng.next_u32());
    let mut field = vec![0f32; grid.len()];
    for _ in 0..count {
        // Start well inland where possible.
        let mut start = 0;
        for _ in 0..60 {
            let i = rng.range(0, grid.len() as u32) as usize;
            if coast[i] >= coast[start] {
                start = i;
            }
            if coast[i] > 30. * ctx.feature {
                break;
            }
        }
        let origin = [(start % grid.w) as f32, (start / grid.w) as f32];
        let heading = unit_vector(rng);
        let total = between(rng, length.0, length.1) * ctx.span / 1012.;
        let reach = between(rng, width.0, width.1) * ctx.feature;
        let strength = between(rng, 0.8, 1.05);
        let step = (14. * ctx.feature).max(4.);
        let steps = ((total * 0.5 / step) as u32).max(1);
        // Grow both ways from the start.
        for sign in [1f32, -1.] {
            let mut p = origin;
            let mut d = [heading[0] * sign, heading[1] * sign];
            for s in 0..steps {
                let jitter = unit_vector(rng);
                d = [d[0] + jitter[0] * 0.45, d[1] + jitter[1] * 0.45];
                let norm = (d[0] * d[0] + d[1] * d[1]).sqrt().max(1e-3);
                d = [d[0] / norm, d[1] / norm];
                let q = [p[0] + d[0] * step, p[1] + d[1] * step];
                let taper = |k: u32| 1. - 0.6 * smoothstep(0.55, 1., k as f32 / steps as f32);
                stamp(ctx, &mut field, p, q, reach, |x, y| {
                    let gap = passes.at(x / (38. * ctx.feature), y / (38. * ctx.feature));
                    strength * taper(s) * (1. - 0.55 * smoothstep(0.18, 0.5, gap))
                });
                p = q;
            }
        }
    }
    field
}

fn stamp(
    ctx: &Ctx,
    field: &mut [f32],
    a: [f32; 2],
    b: [f32; 2],
    reach: f32,
    strength: impl Fn(f32, f32) -> f32,
) {
    let grid = ctx.grid;
    let low = |p: f32, q: f32| (p.min(q) - reach).max(0.) as usize;
    let high = |p: f32, q: f32, n: usize| ((p.max(q) + reach).max(0.) as usize + 1).min(n);
    let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
    let length2 = (dx * dx + dy * dy).max(1e-3);
    for y in low(a[1], b[1])..high(a[1], b[1], grid.h) {
        for x in low(a[0], b[0])..high(a[0], b[0], grid.w) {
            let (px, py) = (x as f32 - a[0], y as f32 - a[1]);
            let t = ((px * dx + py * dy) / length2).clamp(0., 1.);
            let (ex, ey) = (px - dx * t, py - dy * t);
            let near = 1. - (ex * ex + ey * ey).sqrt() / reach;
            if near > 0. {
                let value = near * strength(x as f32, y as f32);
                let cell = &mut field[y * grid.w + x];
                *cell = cell.max(value);
            }
        }
    }
}

/// Reads `field` at a noise-displaced position, so crests and foothills wander.
struct Warp(Noise, Noise);

impl Warp {
    fn sample(&self, ctx: &Ctx, field: &[f32], x: f32, y: f32) -> f32 {
        let f = ctx.feature;
        let s = 1. / (34. * f);
        let dx = 17. * f * self.0.fbm(x * s, y * s, 3);
        let dy = 17. * f * self.1.fbm(x * s, y * s, 3);
        let xi = (x + dx).clamp(0., ctx.grid.w as f32 - 1.001);
        let yi = (y + dy).clamp(0., ctx.grid.h as f32 - 1.001);
        let (x0, y0) = (xi as usize, yi as usize);
        let (tx, ty) = (xi - x0 as f32, yi - y0 as f32);
        let row = |y: usize| {
            let i = y * ctx.grid.w + x0;
            field[i] + (field[i + 1] - field[i]) * tx
        };
        row(y0) + (row(y0 + 1) - row(y0)) * ty
    }
}

/// A noise field over the land, and the value only `share` of the land exceeds.
fn patches(
    ctx: &Ctx,
    land: &[bool],
    share: f32,
    field: impl Fn(f32, f32) -> f32,
) -> (Vec<f32>, f32) {
    let mut values = vec![-10.; ctx.grid.len()];
    let mut on_land = Vec::new();
    for (i, value) in values.iter_mut().enumerate() {
        if land[i] {
            *value = field((i % ctx.grid.w) as f32, (i / ctx.grid.w) as f32);
            on_land.push(*value);
        }
    }
    let cut = percentile(on_land, 1. - share);
    (values, cut)
}

fn taiga(ctx: &Ctx, rng: &mut Rng, land: &[bool], coast: &[f32]) -> Relief {
    let f = ctx.feature;
    let count = ((rng.range(6, 10) as f32 * ctx.span / 1012.).round() as u32).max(2);
    let spine = ranges(ctx, rng, coast, count, (240., 520.), (34., 58.));
    let warp = Warp(Noise(rng.next_u32()), Noise(rng.next_u32()));
    let [rolling, crag, knoll, wood, shore] = std::array::from_fn(|_| Noise(rng.next_u32()));
    let mut height = vec![0.; ctx.grid.len()];
    for (i, h) in height.iter_mut().enumerate() {
        if !land[i] {
            continue;
        }
        let (x, y) = ((i % ctx.grid.w) as f32, (i / ctx.grid.w) as f32);
        let m = warp.sample(ctx, &spine, x, y).clamp(0., 1.);
        let base = 0.06 + 0.04 * rolling.fbm(x / (110. * f), y / (110. * f), 4);
        let ridge = crag.ridged(x / (30. * f), y / (30. * f), 4);
        let crest = smoothstep(0.28, 0.92, m);
        let foot = smoothstep(0.02, 0.55, m);
        let lone = smoothstep(0.28, 0.6, knoll.fbm(x / (34. * f), y / (34. * f), 3));
        let upland = crest * (0.24 + 0.72 * ridge) + foot * ridge * 0.17 + lone * 0.19 * ridge;
        *h = base + upland * inland(ctx, shore, coast[i], x, y);
    }
    // Dense clumps with ragged edges, well apart from each other.
    let (woods, cut) = patches(ctx, land, 0.2, |x, y| {
        wood.fbm(x / (52. * f), y / (52. * f), 3) + 0.3 * wood.fbm(x / 11. + 71., y / 11., 3)
    });
    let cover = woods
        .iter()
        .map(|&v| {
            if v > cut {
                Terrain::Forest
            } else {
                Terrain::Plains
            }
        })
        .collect();
    Relief { height, cover }
}

fn desert(ctx: &Ctx, rng: &mut Rng, land: &[bool], coast: &[f32]) -> Relief {
    let f = ctx.feature;
    let count = ((rng.range(3, 7) as f32 * ctx.span / 1012.).round() as u32).max(1);
    let spine = ranges(ctx, rng, coast, count, (100., 300.), (20., 34.));
    let warp = Warp(Noise(rng.next_u32()), Noise(rng.next_u32()));
    let [swell, bend, crest, rock, flat, scrub] = std::array::from_fn(|_| Noise(rng.next_u32()));
    let wind = unit_vector(rng);

    // Sandstone pockets.
    let (stone, stone_cut) = patches(ctx, land, 0.2, |x, y| {
        flat.fbm(x / (105. * f), y / (105. * f), 3) + 0.22 * flat.fbm(x / 19. + 31., y / 19., 3)
    });
    let water: Vec<bool> = land.iter().map(|&l| !l).collect();
    let (lake_labels, lake_sizes) = ctx.grid.components(&water);
    // Water this small is an oasis lake rather than a sea.
    let open_sea = ctx.grid.edge_labels(&lake_labels, lake_sizes.len());
    let oasis_water: Vec<bool> = lake_labels
        .iter()
        .map(|&l| {
            let l = l as usize;
            l != 0 && !open_sea[l] && lake_sizes[l] < (ctx.grid.len() / 100) as u32
        })
        .collect();
    let oasis = ctx.grid.distance(&oasis_water);

    let mut height = vec![0.; ctx.grid.len()];
    let mut cover = vec![Terrain::Sand; ctx.grid.len()];
    for i in 0..ctx.grid.len() {
        if !land[i] {
            continue;
        }
        let (x, y) = ((i % ctx.grid.w) as f32, (i / ctx.grid.w) as f32);
        // Coordinates along and across the wind; dunes run across it.
        let along = x * wind[0] + y * wind[1];
        let across = y * wind[0] - x * wind[1];
        let sway = 1.3 * bend.fbm(x / (90. * f), y / (90. * f), 3)
            + 0.25 * bend.fbm(x / 23. + 11., y / 23., 2);
        let wave = crest.at(along / (17. * f) + sway, across / (75. * f));
        let ridge = 1. - (wave * 1.6).abs().min(1.);
        let dune_size = smoothstep(-0.45, 0.35, swell.fbm(x / (170. * f), y / (170. * f), 3));
        let flatness = smoothstep(stone_cut - 0.03, stone_cut + 0.03, stone[i]);
        let dunes = 0.035 + ridge * ridge * (0.04 + 0.09 * dune_size);
        let slab = 0.075 + 0.012 * swell.fbm(x / 13., y / 13., 2);
        let m = warp.sample(ctx, &spine, x, y).clamp(0., 1.);
        let outcrop =
            smoothstep(0.1, 0.85, m) * (0.1 + 0.36 * rock.ridged(x / (19. * f), y / (19. * f), 3));
        height[i] = dunes + (slab - dunes) * flatness + outcrop;
        if stone[i] > stone_cut {
            cover[i] = Terrain::Sandstone;
        }
        let tuft = scrub.fbm(x / (16. * f), y / (16. * f), 3) + 0.25 * scrub.at(x / 4., y / 4.);
        let damp = smoothstep(45. * f, 3., coast[i]);
        if tuft > 0.62 - 0.22 * damp {
            cover[i] = Terrain::Plains;
        }
        if oasis[i] < 12. * f + 10. * f * tuft {
            cover[i] = if oasis[i] < 5. * f + 9. * f * tuft {
                Terrain::Forest
            } else {
                Terrain::Plains
            };
        }
    }
    Relief { height, cover }
}

fn tundra(ctx: &Ctx, rng: &mut Rng, land: &[bool]) -> Relief {
    let f = ctx.feature;
    let [swell, bump, red, snow, cluster] = std::array::from_fn(|_| Noise(rng.next_u32()));
    let (reds, red_cut) = patches(ctx, land, 0.36, |x, y| {
        red.fbm(x / (85. * f), y / (85. * f), 4) + 0.2 * red.fbm(x / 9. + 5., y / 9., 3)
    });
    // A slow regional term lets pockets merge into broad fields in some places
    // and shrink to flecks in others.
    let (snows, snow_cut) = patches(ctx, land, 0.085, |x, y| {
        snow.fbm(x / (34. * f), y / (34. * f), 3)
            + 0.6 * snow.fbm(x / (150. * f) + 7., y / (150. * f), 2)
            + 0.1 * snow.fbm(x / 9. + 19., y / 9., 2)
    });
    let mut height = vec![0.; ctx.grid.len()];
    let mut cover = vec![Terrain::Plains; ctx.grid.len()];
    for i in 0..ctx.grid.len() {
        if !land[i] {
            continue;
        }
        let (x, y) = ((i % ctx.grid.w) as f32, (i / ctx.grid.w) as f32);
        // Long open flats, broken by loose groups of little hills.
        let district = swell.fbm(x / (170. * f), y / (170. * f), 3);
        let group = smoothstep(-0.06, 0.2, cluster.fbm(x / (78. * f), y / (78. * f), 3));
        let broad = bump.fbm(x / (27. * f), y / (27. * f), 2);
        let small = bump.fbm(x / (12. * f) + 43., y / (12. * f), 2);
        let tall = 0.75 + 0.5 * swell.at(x / (41. * f) + 9., y / (41. * f));
        let hill = smoothstep(0.02, 0.45, broad).max(0.75 * smoothstep(0.08, 0.42, small));
        height[i] = 0.036 + 0.016 * district + 0.07 * group * hill * tall;
        cover[i] = if snows[i] > snow_cut {
            Terrain::Snow
        } else if reds[i] > red_cut {
            Terrain::RedGrass
        } else {
            Terrain::Plains
        };
    }
    Relief { height, cover }
}
