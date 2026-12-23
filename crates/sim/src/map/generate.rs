//! Map generation. The stages, each drawing from its own random stream:
//!
//! 1. [`land`]: warped continent shapes cut to a chosen land fraction;
//! 2. [`relief`]: mountains, dunes or hills, and ground cover;
//! 3. [`rivers`]: drainage over that relief;
//! 4. shores eased down to the water and terrain classed (here);
//! 5. [`spawns`].
//!
//! If a result breaks a guarantee, the next sub-seed is tried, ending in a
//! plain single continent. Everything is single-threaded and avoids libm, so a
//! seed gives the same map everywhere. The terrain can depend on `nations`
//! only through those retries.

use super::grid::Grid;
use super::noise::{Noise, smoothstep};
use super::relief::{HILL, MOUNTAIN, TUNDRA_HILL};
use super::{Map, MapConfig, Setting, Terrain, land, relief, rivers, spawns};
use crate::rng::Rng;

/// What every stage needs to know.
pub(super) struct Ctx {
    pub grid: Grid,
    pub setting: Setting,
    pub rng: Rng,
    /// Scale of mountain, forest and river features: 1 on a large map,
    /// shrinking more slowly than the map so small maps stay legible.
    pub feature: f32,
    /// Square root of the map area in cells.
    pub span: f32,
}

const ATTEMPTS: u64 = 10;
/// From this attempt on, use the plain fallback layout.
const SAFE: u64 = 7;

pub(super) fn generate(config: &MapConfig) -> Map {
    let grid = Grid {
        w: config.width as usize,
        h: config.height as usize,
    };
    let base = Rng::new(config.seed).fork(match config.setting {
        Setting::Taiga => 11,
        Setting::Desert => 12,
        Setting::Tundra => 13,
    });
    let span = (grid.len() as f32).sqrt();
    let mut attempt = 0;
    loop {
        let ctx = Ctx {
            grid,
            setting: config.setting,
            rng: base.fork(attempt),
            feature: (span / 1012.).sqrt().clamp(0.4, 1.15),
            span,
        };
        let last = attempt + 1 == ATTEMPTS;
        let (terrain, elevation) = surface(&ctx, attempt >= SAFE);
        let land_cells = terrain.iter().filter(|t| !t.is_water()).count() as u32;
        let fraction = land_cells as f32 / grid.len().max(1) as f32;
        let fits = (0.46..=0.74).contains(&fraction);
        if (fits || last)
            && let Some(spawns) = spawns::place(&ctx, &terrain, config.nations, last)
        {
            return Map {
                width: config.width,
                height: config.height,
                seed: config.seed,
                setting: config.setting,
                terrain,
                elevation,
                spawns,
                land_cells,
            };
        }
        // Only reachable on the last attempt if there is less land than
        // nations, which no supported size allows.
        assert!(!last, "map too small for {} nations", config.nations);
        attempt += 1;
    }
}

/// Terrain and elevation for one attempt.
fn surface(ctx: &Ctx, safe: bool) -> (Vec<Terrain>, Vec<f32>) {
    let grid = ctx.grid;
    let n = grid.len();
    let land = land::generate(ctx, safe);
    let sea: Vec<bool> = land.iter().map(|&l| !l).collect();
    let coast = grid.distance(&sea);
    let relief = relief::generate(ctx, &land, &coast);
    let rivers = rivers::generate(ctx, &land, &relief.height, &coast);

    let wet: Vec<bool> = (0..n).map(|i| !land[i] || rivers.water[i]).collect();
    let low: Vec<bool> = (0..n).map(|i| wet[i] || rivers.ice[i]).collect();
    // Distance to any water or ice eases banks and shores; distance to dry
    // land gives the sea its shelf and depth.
    let to_low = grid.distance(&low);
    let to_dry = grid.distance(&wet.iter().map(|&w| !w).collect::<Vec<_>>());

    // A soft minimum of the relief and a ramp up from the water.
    let mut rng = ctx.rng.fork(4);
    let bed = Noise(rng.next_u32());
    let mut elevation: Vec<f32> = (0..n)
        .map(|i| {
            let (x, y) = ((i % grid.w) as f32, (i / grid.w) as f32);
            if wet[i] {
                f32::INFINITY
            } else if rivers.ice[i] {
                0.005
            } else {
                let steep = 1. + 0.6 * bed.fbm(x / 23. + 9., y / 23., 3);
                let ramp = 0.004 + 0.022 * to_low[i] * steep.max(0.4);
                let raw = relief.height[i].max(0.004);
                let ratio = raw / ramp;
                (raw / (1. + ratio * ratio * ratio * ratio).sqrt().sqrt()).min(1.)
            }
        })
        .collect();
    limit_slopes(grid, &mut elevation);

    let hill = if ctx.setting == Setting::Tundra {
        TUNDRA_HILL
    } else {
        HILL
    };
    let mut terrain = Vec::with_capacity(n);
    for i in 0..n {
        let (x, y) = ((i % grid.w) as f32, (i / grid.w) as f32);
        let height = elevation[i];
        let (class, height) = if rivers.water[i] {
            (Terrain::River, -0.012 - 0.003 * to_dry[i].min(4.))
        } else if !land[i] {
            let shelf = 1. + 1.1 * bed.fbm(x / 60., y / 60., 4);
            let depth = (0.012 + 0.0065 * to_dry[i] * shelf.max(0.2)).min(0.6);
            let class = if depth > 0.075 {
                Terrain::DeepWater
            } else {
                Terrain::ShallowWater
            };
            (class, -depth)
        } else if rivers.ice[i] {
            (Terrain::Ice, height)
        } else {
            let class = if height >= MOUNTAIN {
                Terrain::Mountain
            } else if height >= hill {
                Terrain::Hills
            } else {
                relief.cover[i]
            };
            // Faint grain so flats are not perfectly smooth.
            let rough = if ctx.setting == Setting::Tundra {
                0.0007
            } else {
                0.0025
            };
            let grain = rough * smoothstep(0.006, 0.02, height) * bed.at(x / 5., y / 5.);
            (class, (height + grain).min(1.))
        };
        terrain.push(class);
        elevation[i] = height;
    }
    (terrain, elevation)
}

/// Steepest rise between neighbouring land cells.
const MAX_STEP: f32 = 0.075;

/// Lowers peaks until no land cell rises more than [`MAX_STEP`] above a
/// neighbour. Water cells hold infinity, so they constrain nothing.
fn limit_slopes(grid: Grid, height: &mut [f32]) {
    let (w, n) = (grid.w, grid.len());
    let mut relax = |i: usize, from: usize| {
        height[i] = height[i].min(height[from] + MAX_STEP);
    };
    for i in 0..n {
        if i % w > 0 {
            relax(i, i - 1);
        }
        if i >= w {
            relax(i, i - w);
        }
    }
    for i in (0..n).rev() {
        if i % w + 1 < w {
            relax(i, i + 1);
        }
        if i + w < n {
            relax(i, i + w);
        }
    }
}
