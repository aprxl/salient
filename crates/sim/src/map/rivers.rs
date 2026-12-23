//! Rivers from drainage: every land cell is flooded from the sea over the
//! relief, flow accumulates back down that tree, and the largest streams are
//! smoothed, made to meander and painted onto the grid.

use super::Setting;
use super::generate::Ctx;
use super::land::{MIN_LAND, MIN_WATER};
use super::noise::{Noise, smoothstep};

const LEVELS: usize = 4096;
const NONE: u32 = u32::MAX;

pub(super) struct Rivers {
    /// Unfrozen river water.
    pub water: Vec<bool>,
    /// Frozen river: land in every rule.
    pub ice: Vec<bool>,
}

pub(super) fn generate(ctx: &Ctx, land: &[bool], height: &[f32], coast: &[f32]) -> Rivers {
    let n = ctx.grid.len();
    let mut rivers = Rivers {
        water: vec![false; n],
        ice: vec![false; n],
    };
    if ctx.setting == Setting::Desert {
        return rivers;
    }
    let mut rng = ctx.rng.fork(3);
    let [rough, sway_x, sway_y] = std::array::from_fn(|_| Noise(rng.next_u32()));
    let (receiver, order) = drain(ctx, land, height, coast, rough);
    let mut flow = vec![0u32; n];
    for &i in order.iter().rev() {
        let i = i as usize;
        flow[i] += 1;
        let r = receiver[i] as usize;
        if land[r] {
            flow[r] += flow[i];
        }
    }

    // Choose the largest river mouths, spread apart.
    let (w, area) = (ctx.grid.w, n as f32 / 1_024_000.);
    let scale = area.sqrt();
    let mut mouths: Vec<u32> = order
        .iter()
        .copied()
        .filter(|&i| !land[receiver[i as usize] as usize])
        .filter(|&i| flow[i as usize] as f32 > 2600. * scale)
        .collect();
    mouths.sort_unstable_by_key(|&i| (u32::MAX - flow[i as usize], i));
    let wanted = match ctx.setting {
        Setting::Taiga => rng.range(11, 17),
        _ => rng.range(9, 14),
    } as f32;
    let wanted = ((wanted * scale) as usize).max(3);
    let apart = 75. * ctx.feature;
    let mut chosen: Vec<u32> = Vec::new();
    for m in mouths {
        let near = chosen.iter().any(|&c| {
            let dx = (m as usize % w) as f32 - (c as usize % w) as f32;
            let dy = (m as usize / w) as f32 - (c as usize / w) as f32;
            dx * dx + dy * dy < apart * apart
        });
        if !near {
            chosen.push(m);
            if chosen.len() == wanted {
                break;
            }
        }
    }

    // Walk upstream: a channel is any cell of a chosen system with enough flow.
    let threshold = ((2400. * scale) as u32).max(150);
    let mut system = vec![NONE; n];
    for (s, &m) in chosen.iter().enumerate() {
        system[m as usize] = s as u32;
    }
    let mut channel = Vec::new();
    let mut main_child = vec![NONE; n];
    for &i in &order {
        let i = i as usize;
        let r = receiver[i] as usize;
        if land[r] && flow[i] >= threshold && system[r] != NONE {
            system[i] = system[r];
            let best = main_child[r];
            if best == NONE || flow[best as usize] < flow[i] {
                main_child[r] = i as u32;
            }
        }
        if system[i] != NONE {
            channel.push(i);
        }
    }

    // Smooth the staircase paths, sharing positions so junctions stay joined.
    let centre = |i: usize| [(i % w) as f32, (i / w) as f32];
    let mut pos: Vec<[f32; 2]> = (0..n).map(centre).collect();
    let mut next = pos.clone();
    for _ in 0..24 {
        for &i in &channel {
            let r = receiver[i] as usize;
            let c = main_child[i];
            let up = if c == NONE { pos[i] } else { pos[c as usize] };
            next[i] = [0, 1].map(|k| 0.5 * pos[i][k] + 0.25 * (pos[r][k] + up[k]));
        }
        for &i in &channel {
            pos[i] = next[i];
        }
    }
    let f = ctx.feature;
    for &i in &channel {
        let [x, y] = pos[i];
        // No sway at the mouth, so the river still reaches the water.
        let taper = smoothstep(1., 14., coast[i]);
        let bend = |noise: Noise| {
            11. * f * noise.at(x / (31. * f), y / (31. * f))
                + 3.6 * f * noise.at(x / (12. * f) + 19., y / (12. * f))
        };
        next[i] = [x + taper * bend(sway_x), y + taper * bend(sway_y)];
    }
    for &i in &channel {
        pos[i] = next[i];
    }

    let mut frozen: Vec<bool> = chosen
        .iter()
        .map(|_| ctx.setting == Setting::Tundra && rng.next_f32() < 0.8)
        .collect();
    if ctx.setting == Setting::Tundra && frozen.len() > 1 && frozen.iter().all(|&x| x) {
        let open = rng.range(0, frozen.len() as u32) as usize;
        frozen[open] = false;
    }

    let channel = thin(ctx, &channel, &receiver, &main_child, &flow, &pos);

    let largest = chosen.first().map_or(1, |&m| flow[m as usize]) as f32;
    for &i in &channel {
        let size = (flow[i].saturating_sub(threshold) as f32 / largest).clamp(0., 1.);
        // The lower courses of big rivers widen further, to read from afar.
        let radius = 1.0 + (2.4 * size.sqrt() + 1.9 * smoothstep(0.1, 0.55, size)) * f.min(1.);
        let paint = if frozen[system[i] as usize] {
            &mut rivers.ice
        } else {
            &mut rivers.water
        };
        capsule(ctx, land, paint, pos[i], pos[receiver[i] as usize], radius);
    }
    settle(ctx, land, &mut rivers);
    rivers
}

/// Drops branches that would run alongside a larger one. Branches are taken
/// biggest first, and each is cut off where it comes too close to one already
/// kept; near its own junction it is allowed to.
fn thin(
    ctx: &Ctx,
    channel: &[usize],
    receiver: &[u32],
    main_child: &[u32],
    flow: &[u32],
    pos: &[[f32; 2]],
) -> Vec<usize> {
    let grid = ctx.grid;
    let apart = 15. * ctx.feature;
    let grace = (20. * ctx.feature) as usize;
    let shortest = (26. * ctx.feature) as usize;
    let mut inside = vec![false; grid.len()];
    for &i in channel {
        inside[i] = true;
    }
    // A branch starts at a mouth, or where a lesser stream joins.
    let mut heads: Vec<usize> = channel
        .iter()
        .copied()
        .filter(|&i| {
            let r = receiver[i] as usize;
            !inside[r] || main_child[r] != i as u32
        })
        .collect();
    heads.sort_unstable_by_key(|&i| (u32::MAX - flow[i], i));

    // Which branch holds each kept point.
    let mut held = vec![NONE; grid.len()];
    let mut kept = vec![false; grid.len()];
    let mut out = Vec::new();
    for (branch, &head) in heads.iter().enumerate() {
        let below = receiver[head] as usize;
        if inside[below] && !kept[below] {
            continue;
        }
        let parent = if kept[below] {
            held[cell_of(ctx, pos[below])]
        } else {
            NONE
        };
        let mut path = Vec::new();
        let mut i = head as u32;
        while i != NONE {
            let at = i as usize;
            let [x, y] = pos[at];
            let reach = apart as i64;
            let crowded = (-reach..=reach).any(|dy| {
                (-reach..=reach).any(|dx| {
                    let (nx, ny) = (x as i64 + dx, y as i64 + dy);
                    if dx * dx + dy * dy > reach * reach
                        || nx < 0
                        || ny < 0
                        || nx >= grid.w as i64
                        || ny >= grid.h as i64
                    {
                        return false;
                    }
                    let other = held[ny as usize * grid.w + nx as usize];
                    other != NONE && (other != parent || path.len() > grace)
                })
            });
            if crowded && path.len() > grace {
                break;
            }
            path.push(at);
            i = main_child[at];
        }
        if path.len() < shortest {
            continue;
        }
        for at in path {
            kept[at] = true;
            held[cell_of(ctx, pos[at])] = branch as u32;
            out.push(at);
        }
    }
    out
}

fn cell_of(ctx: &Ctx, [x, y]: [f32; 2]) -> usize {
    let x = (x.max(0.) as usize).min(ctx.grid.w - 1);
    let y = (y.max(0.) as usize).min(ctx.grid.h - 1);
    y * ctx.grid.w + x
}

/// Priority flood from every water cell. Returns each land cell's downstream
/// neighbour and the land cells in the order they were reached.
fn drain(
    ctx: &Ctx,
    land: &[bool],
    height: &[f32],
    coast: &[f32],
    rough: Noise,
) -> (Vec<u32>, Vec<u32>) {
    let grid = ctx.grid;
    let (w, h, f) = (grid.w, grid.h, ctx.feature);
    let level: Vec<u16> = (0..grid.len())
        .map(|i| {
            if !land[i] {
                return 0;
            }
            let (x, y) = ((i % w) as f32, (i / w) as f32);
            let z = height[i]
                + 0.0007 * coast[i].min(250.)
                + 0.21 * rough.fbm(x / (44. * f), y / (44. * f), 3)
                + 0.035 * rough.fbm(x / 8. + 33., y / 8., 2);
            ((z.max(0.) * 2000.) as usize).min(LEVELS - 1) as u16
        })
        .collect();
    let mut buckets: Vec<Vec<u32>> = vec![Vec::new(); LEVELS];
    let mut receiver = vec![NONE; grid.len()];
    let mut seen: Vec<bool> = land.iter().map(|&l| !l).collect();
    for i in 0..grid.len() {
        if !land[i] && grid.neighbours(i).any(|n| land[n]) {
            buckets[0].push(i as u32);
        }
    }
    let mut order = Vec::new();
    for current in 0..LEVELS {
        let mut head = 0;
        while head < buckets[current].len() {
            let i = buckets[current][head] as usize;
            head += 1;
            if land[i] {
                order.push(i as u32);
            }
            let (x, y) = (i % w, i / w);
            for ny in y.saturating_sub(1)..(y + 2).min(h) {
                for nx in x.saturating_sub(1)..(x + 2).min(w) {
                    let n = ny * w + nx;
                    if !seen[n] {
                        seen[n] = true;
                        receiver[n] = i as u32;
                        buckets[(level[n] as usize).max(current)].push(n as u32);
                    }
                }
            }
        }
    }
    (receiver, order)
}

/// Paints the land cells within `radius` of the segment from `a` to `b`.
fn capsule(ctx: &Ctx, land: &[bool], paint: &mut [bool], a: [f32; 2], b: [f32; 2], radius: f32) {
    let grid = ctx.grid;
    let low = |p: f32, q: f32| (p.min(q) - radius).max(0.) as usize;
    let high = |p: f32, q: f32, n: usize| ((p.max(q) + radius).max(0.) as usize + 2).min(n);
    let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
    let length2 = (dx * dx + dy * dy).max(1e-3);
    for y in low(a[1], b[1])..high(a[1], b[1], grid.h) {
        for x in low(a[0], b[0])..high(a[0], b[0], grid.w) {
            let (px, py) = (x as f32 - a[0], y as f32 - a[1]);
            let t = ((px * dx + py * dy) / length2).clamp(0., 1.);
            let (ex, ey) = (px - dx * t, py - dy * t);
            let i = y * grid.w + x;
            if land[i] && ex * ex + ey * ey <= radius * radius {
                paint[i] = true;
            }
        }
    }
}

/// Removes what rivers leave behind: slivers of land, stray puddles, and any
/// stretch of river that no longer reaches the sea or a lake.
fn settle(ctx: &Ctx, land: &[bool], rivers: &mut Rivers) {
    let grid = ctx.grid;
    let n = grid.len();
    for i in 0..n {
        rivers.ice[i] &= !rivers.water[i];
    }
    loop {
        let mut changed = false;
        let dry: Vec<bool> = (0..n).map(|i| land[i] && !rivers.water[i]).collect();
        let (labels, sizes) = grid.components(&dry);
        for i in 0..n {
            if dry[i] && sizes[labels[i] as usize] < MIN_LAND {
                rivers.water[i] = true;
                rivers.ice[i] = false;
                changed = true;
            }
        }
        // Every river or ice body must touch a sea or lake.
        let stream: Vec<bool> = (0..n).map(|i| rivers.water[i] || rivers.ice[i]).collect();
        let (labels, sizes) = grid.components(&stream);
        let mut reaches = vec![false; sizes.len()];
        for i in 0..n {
            if stream[i] && grid.neighbours(i).any(|j| !land[j]) {
                reaches[labels[i] as usize] = true;
            }
        }
        for i in 0..n {
            if stream[i] && !reaches[labels[i] as usize] {
                rivers.water[i] = false;
                rivers.ice[i] = false;
                changed = true;
            }
        }
        let wet: Vec<bool> = (0..n).map(|i| !land[i] || rivers.water[i]).collect();
        let (labels, sizes) = grid.components(&wet);
        for i in 0..n {
            if rivers.water[i] && sizes[labels[i] as usize] < MIN_WATER {
                rivers.water[i] = false;
                changed = true;
            }
        }
        if !changed {
            break;
        }
    }
}
