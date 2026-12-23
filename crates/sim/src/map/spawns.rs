//! Starting positions: spread across the sizeable landmasses in proportion to
//! their area, then evened out within each.
//!
//! When a tiny map is asked for more nations than it comfortably holds, the
//! same method packs them closer together; every nation still gets its own
//! land cell, but the guaranteed room around it shrinks with the map.

use super::Terrain;
use super::generate::Ctx;
use super::land::{MIN_LAND, island_limit};

/// Share of the land that must lie on landmasses holding a spawn, with a
/// little headroom over the 70% the design asks for.
const COVERAGE: f32 = 0.72;

/// Places `nations` spawns, or returns `None` if this land cannot host them
/// fairly. With `force`, always returns `nations` spawns if there is room.
pub(super) fn place(
    ctx: &Ctx,
    terrain: &[Terrain],
    nations: usize,
    force: bool,
) -> Option<Vec<[u32; 2]>> {
    let grid = ctx.grid;
    let (w, h) = (grid.w, grid.h);
    if nations == 0 {
        return Some(Vec::new());
    }
    let dry: Vec<bool> = terrain.iter().map(|t| !t.is_water()).collect();
    let (labels, sizes) = grid.components(&dry);
    let land: u32 = sizes.iter().sum();
    let share = land as f32 / nations as f32;

    // Deal nations to landmasses (D'Hondt), largest first. Islands get none.
    let islands = island_limit(grid.len());
    let floor = (islands + 1).max(MIN_LAND).max((share * 0.35) as u32);
    let mut quota = vec![0u32; sizes.len()];
    for _ in 0..nations {
        let best = (1..sizes.len())
            .filter(|&c| sizes[c] >= floor)
            .max_by(|&a, &b| {
                let weight = |c: usize| sizes[c] as f32 / (quota[c] + 1) as f32;
                weight(a).total_cmp(&weight(b)).then(b.cmp(&a))
            });
        match best {
            Some(c) => quota[c] += 1,
            None => break,
        }
    }
    let covered: u32 = (1..sizes.len())
        .filter(|&c| quota[c] > 0)
        .map(|c| sizes[c])
        .sum();
    if !force && (covered as f32) < COVERAGE * land as f32 {
        return None;
    }

    // Summed areas of open ground, to judge the room around a candidate.
    let mut sums = vec![0u32; (w + 1) * (h + 1)];
    for y in 0..h {
        let mut row = 0;
        for x in 0..w {
            let t = terrain[y * w + x];
            row += u32::from(!t.is_water() && t != Terrain::Mountain && t != Terrain::Ice);
            sums[(y + 1) * (w + 1) + x + 1] = sums[y * (w + 1) + x + 1] + row;
        }
    }
    let open = |x: usize, y: usize, r: usize| {
        let (x0, y0) = (x.saturating_sub(r), y.saturating_sub(r));
        let (x1, y1) = ((x + r + 1).min(w), (y + r + 1).min(h));
        let at = |x: usize, y: usize| sums[y * (w + 1) + x];
        let count = at(x1, y1) + at(x0, y0) - at(x0, y1) - at(x1, y0);
        // Cells off the map count as closed.
        count as f32 / ((2 * r + 1) * (2 * r + 1)) as f32
    };

    let spacing = share.sqrt();
    let step = ((spacing / 6.) as usize).clamp(1, 8);
    let room = ((spacing * 0.35) as usize).clamp(3, 28);
    let core = ((spacing * 0.15) as usize).clamp(1, 4);
    let mut candidates: Vec<Vec<(u32, u32, f32)>> = vec![Vec::new(); sizes.len()];
    for y in (step / 2..h).step_by(step) {
        for x in (step / 2..w).step_by(step) {
            let i = y * w + x;
            if dry[i]
                && !matches!(terrain[i], Terrain::Mountain | Terrain::Ice)
                && open(x, y, core) > 0.99
            {
                let q = open(x, y, room);
                candidates[labels[i] as usize].push((x as u32, y as u32, q));
            }
        }
    }

    let mut spawns: Vec<[u32; 2]> = Vec::with_capacity(nations);
    let distance2 = |a: [u32; 2], x: u32, y: u32| {
        let (dx, dy) = (a[0] as f32 - x as f32, a[1] as f32 - y as f32);
        dx * dx + dy * dy
    };
    for c in 1..sizes.len() {
        let k = quota[c] as usize;
        let list = &candidates[c];
        if k == 0 || list.len() < k {
            continue;
        }
        // Farthest-point start, favouring roomy ground away from the edges.
        let first = spawns.len();
        let mut nearest: Vec<f32> = list
            .iter()
            .map(|&(x, y, _)| {
                let edge = x.min(y).min(w as u32 - 1 - x).min(h as u32 - 1 - y);
                let edge = (2 * edge * 2 * edge) as f32;
                spawns
                    .iter()
                    .fold(edge, |best, &s| best.min(distance2(s, x, y)))
            })
            .collect();
        for _ in 0..k {
            let score = |j: usize| nearest[j] * (0.15 + list[j].2 * list[j].2);
            let mut best = 0;
            for j in 1..list.len() {
                if score(j) > score(best) {
                    best = j;
                }
            }
            let (x, y, _) = list[best];
            spawns.push([x, y]);
            for (d, &(cx, cy, _)) in nearest.iter_mut().zip(list) {
                *d = d.min(distance2([x, y], cx, cy));
            }
        }
        // Lloyd relaxation: move each spawn towards the middle of its share.
        for _ in 0..4 {
            let mine = &spawns[first..];
            let mut total = vec![[0f32; 3]; k];
            for &(x, y, q) in list {
                let owner = (0..k)
                    .min_by(|&a, &b| distance2(mine[a], x, y).total_cmp(&distance2(mine[b], x, y)))
                    .unwrap_or(0);
                let weight = 0.1 + q * q;
                total[owner][0] += x as f32 * weight;
                total[owner][1] += y as f32 * weight;
                total[owner][2] += weight;
            }
            for (j, [sx, sy, weight]) in total.into_iter().enumerate() {
                if weight == 0. {
                    continue;
                }
                let (mx, my) = (sx / weight, sy / weight);
                let score = |&(x, y, q): &(u32, u32, f32)| {
                    let (dx, dy) = (x as f32 - mx, y as f32 - my);
                    (dx * dx + dy * dy).sqrt() + spacing * 0.5 * (1. - q)
                };
                // Never crowd a neighbour, on this landmass or across the water.
                let apart = (0.45 * spacing).max(1.);
                let crowds = |p: &(u32, u32, f32)| {
                    spawns
                        .iter()
                        .enumerate()
                        .any(|(o, &s)| o != first + j && distance2(s, p.0, p.1) < apart * apart)
                };
                if let Some(&(x, y, _)) = list
                    .iter()
                    .filter(|p| !crowds(p))
                    .min_by(|a, b| score(a).total_cmp(&score(b)))
                {
                    spawns[first + j] = [x, y];
                }
            }
        }
    }

    if spawns.len() < nations {
        if !force {
            return None;
        }
        // Crowded fallback: any mainland cell, as far from the others as
        // possible. Islands are used only if there is no mainland at all.
        let mainland = |i: usize| sizes[labels[i] as usize] > islands;
        let any_mainland = sizes.iter().any(|&s| s > islands);
        let mut nearest = vec![f32::MAX; grid.len()];
        for &s in &spawns {
            for (i, d) in nearest.iter_mut().enumerate() {
                *d = d.min(distance2(s, (i % w) as u32, (i / w) as u32));
            }
        }
        while spawns.len() < nations {
            let best = (0..grid.len())
                .filter(|&i| dry[i] && nearest[i] > 0. && (mainland(i) || !any_mainland))
                .max_by(|&a, &b| nearest[a].total_cmp(&nearest[b]).then(b.cmp(&a)))?;
            let s = [(best % w) as u32, (best / w) as u32];
            spawns.push(s);
            for (i, d) in nearest.iter_mut().enumerate() {
                *d = d.min(distance2(s, (i % w) as u32, (i / w) as u32));
            }
        }
    }
    Some(spawns)
}
