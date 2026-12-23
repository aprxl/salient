//! Border tracing. The map is cut into chunks; a chunk is retraced only when
//! cells in or near it change, so dashes elsewhere never move.
//!
//! The contour is where the 3x3 quadratic B-spline vote changes winner, the
//! same function the terrain shader fills territory with.

use super::{field::Heightfield, ribbon::Ribbon};
use std::collections::HashMap;

pub const CHUNK: usize = 64;
/// Extra cells copied around a chunk, enough for the edge distance field.
pub const MARGIN: usize = 10;
/// Cells the edge distance saturates at.
pub const EDGE_RANGE: f32 = 8.;
pub const WATER: u8 = 255;
const LIFT: f32 = 0.12;

/// One chunk's owners plus their surroundings.
pub struct Region {
    pub chunk: [usize; 2],
    /// Map size in cells.
    pub map: [usize; 2],
    /// Map cell of `cells[0]`.
    pub origin: [usize; 2],
    pub size: [usize; 2],
    pub cells: Vec<u8>,
}

pub struct Traced {
    pub chunk: [usize; 2],
    pub ribbons: Vec<Ribbon>,
    /// `CHUNK * CHUNK` distances to the nearest frontier, cropped to the map
    /// by the uploader.
    pub edge: Vec<u8>,
}

impl Region {
    pub fn cut(owner: &[u8], map: [usize; 2], chunk: [usize; 2]) -> Self {
        let origin = chunk.map(|c| (c * CHUNK).saturating_sub(MARGIN));
        let end = [0, 1].map(|a| ((chunk[a] + 1) * CHUNK + MARGIN).min(map[a]));
        let size = [end[0] - origin[0], end[1] - origin[1]];
        let mut cells = Vec::with_capacity(size[0] * size[1]);
        for y in origin[1]..end[1] {
            cells.extend_from_slice(&owner[y * map[0] + origin[0]..y * map[0] + end[0]]);
        }
        Self {
            chunk,
            map,
            origin,
            size,
            cells,
        }
    }

    fn cell(&self, x: isize, y: isize) -> u8 {
        let x = x.clamp(0, self.map[0] as isize - 1) as usize;
        let y = y.clamp(0, self.map[1] as isize - 1) as usize;
        let x = x.clamp(self.origin[0], self.origin[0] + self.size[0] - 1) - self.origin[0];
        let y = y.clamp(self.origin[1], self.origin[1] + self.size[1] - 1) - self.origin[1];
        self.cells[y * self.size[0] + x]
    }
}

/// The vote at one point: each land owner's share of the neighbourhood.
#[derive(Clone, Copy)]
struct Vote {
    ids: [u8; 9],
    weights: [f32; 9],
    winner: u8,
}

impl Vote {
    fn at(region: &Region, p: [f32; 2]) -> Self {
        let base = p.map(f32::floor);
        let f = [p[0] - base[0] - 0.5, p[1] - base[1] - 0.5];
        let w = f.map(|f| {
            [
                0.5 * (0.5 - f) * (0.5 - f),
                0.75 - f * f,
                0.5 * (0.5 + f) * (0.5 + f),
            ]
        });
        // Frontiers stop at the water's edge; across a river each bank's
        // coastline carries its owner's ink instead.
        let wet = region.cell(base[0] as isize, base[1] as isize) == WATER;
        let mut ids = [WATER; 9];
        let mut weights = [0.; 9];
        for i in 0..9 {
            let (dx, dy) = (i % 3, i / 3);
            ids[i] = region.cell(
                base[0] as isize + dx as isize - 1,
                base[1] as isize + dy as isize - 1,
            );
            weights[i] = w[0][dx] * w[1][dy];
        }
        let mut vote = Self {
            ids,
            weights,
            winner: WATER,
        };
        if wet {
            return vote;
        }
        if ids.iter().all(|&id| id == ids[4] || id == WATER) {
            vote.winner = ids.into_iter().find(|&id| id != WATER).unwrap_or(WATER);
            return vote;
        }
        let mut best = -1.;
        for &id in &ids {
            if id == WATER {
                continue;
            }
            let total = vote.share(id);
            if total > best || (total == best && id > vote.winner) {
                best = total;
                vote.winner = id;
            }
        }
        vote
    }

    fn share(&self, id: u8) -> f32 {
        (0..9)
            .filter(|&i| self.ids[i] == id)
            .map(|i| self.weights[i])
            .sum()
    }
}

/// A half-edge of the contour between nations `pair.0 > pair.1`, running with
/// `pair.0` on its `(-dy, dx)` side.
struct Segment {
    pair: (u8, u8),
    a: [f32; 2],
    b: [f32; 2],
}

fn key(p: [f32; 2]) -> (i32, i32) {
    ((p[0] * 1024.).round() as i32, (p[1] * 1024.).round() as i32)
}

fn march(region: &Region) -> Vec<Segment> {
    // Two samples per cell, a quarter cell in from the cell edges. A chunk owns
    // the squares whose north-west sample lies inside it.
    const SIDE: usize = CHUNK * 2 + 1;
    let start = region.chunk.map(|c| (c * CHUNK) as f32 + 0.25);
    let limit = [region.map[0] as f32, region.map[1] as f32];
    let at = |i: usize, j: usize| {
        [
            (start[0] + i as f32 * 0.5).min(limit[0] - 0.25),
            (start[1] + j as f32 * 0.5).min(limit[1] - 0.25),
        ]
    };
    let mut votes = Vec::with_capacity(SIDE * SIDE);
    for j in 0..SIDE {
        for i in 0..SIDE {
            votes.push(Vote::at(region, at(i, j)));
        }
    }
    let mut out = Vec::new();
    for j in 0..SIDE - 1 {
        for i in 0..SIDE - 1 {
            let corners = [(i, j), (i + 1, j), (i + 1, j + 1), (i, j + 1)];
            let labels = corners.map(|(i, j)| votes[j * SIDE + i].winner);
            if labels.iter().all(|&l| l == labels[0]) {
                continue;
            }
            // Edges listed from their lesser to their greater end, so the two
            // squares sharing one compute the identical crossing.
            let mut crossings: Vec<(u8, u8, [f32; 2], [f32; 2])> = Vec::with_capacity(4);
            for (from, to) in [(0, 1), (1, 2), (3, 2), (0, 3)] {
                let (l0, l1) = (labels[from], labels[to]);
                if l0 == l1 || l0 == WATER || l1 == WATER {
                    continue;
                }
                let v0 = &votes[corners[from].1 * SIDE + corners[from].0];
                let v1 = &votes[corners[to].1 * SIDE + corners[to].0];
                let f0 = v0.share(l0) - v0.share(l1);
                let f1 = v1.share(l0) - v1.share(l1);
                let t = if (f0 - f1).abs() > 1e-6 {
                    (f0 / (f0 - f1)).clamp(0.02, 0.98)
                } else {
                    0.5
                };
                let p0 = at(corners[from].0, corners[from].1);
                let p1 = at(corners[to].0, corners[to].1);
                let point = [p0[0] + (p1[0] - p0[0]) * t, p0[1] + (p1[1] - p0[1]) * t];
                let inside = if l0 > l1 { p0 } else { p1 };
                crossings.push((l0.max(l1), l0.min(l1), point, inside));
            }
            let mut push = |pair: (u8, u8), a: [f32; 2], b: [f32; 2], inside: [f32; 2]| {
                if key(a) == key(b) {
                    return;
                }
                let d = [b[0] - a[0], b[1] - a[1]];
                let cross = d[0] * (inside[1] - a[1]) - d[1] * (inside[0] - a[0]);
                let (a, b) = if cross < 0. { (b, a) } else { (a, b) };
                out.push(Segment { pair, a, b });
            };
            match crossings[..] {
                [(a0, b0, p, inside), (a1, b1, q, _)] if (a0, b0) == (a1, b1) => {
                    push((a0, b0), p, q, inside);
                }
                _ => {
                    // A junction: every branch meets in the middle.
                    let n = crossings.len().max(1) as f32;
                    let middle = if crossings.len() > 1 {
                        crossings
                            .iter()
                            .fold([0.; 2], |m, c| [m[0] + c.2[0] / n, m[1] + c.2[1] / n])
                    } else {
                        let p = at(i, j);
                        [p[0] + 0.25, p[1] + 0.25]
                    };
                    for &(a, b, p, inside) in &crossings {
                        push((a, b), p, middle, inside);
                    }
                }
            }
        }
    }
    out
}

/// The two nations a line separates.
type Pair = (u8, u8);
/// A point of one pair's lines, for joining segments that meet there.
type Joint = (Pair, (i32, i32));

/// Join segments into polylines, one pair of nations at a time.
fn chain(mut segments: Vec<Segment>) -> Vec<(Pair, Vec<[f32; 2]>)> {
    // A stable order makes dash phases depend only on the chain itself.
    segments.sort_by_key(|s| (s.pair, key(s.a), key(s.b)));
    let mut starts: HashMap<Joint, Vec<usize>> = HashMap::new();
    let mut entered: HashMap<Joint, u32> = HashMap::new();
    for (i, s) in segments.iter().enumerate() {
        starts.entry((s.pair, key(s.a))).or_default().push(i);
        *entered.entry((s.pair, key(s.b))).or_default() += 1;
    }
    let mut used = vec![false; segments.len()];
    let mut out = Vec::new();
    for heads_only in [true, false] {
        for first in 0..segments.len() {
            let s = &segments[first];
            if used[first] || (heads_only && entered.contains_key(&(s.pair, key(s.a)))) {
                continue;
            }
            let pair = s.pair;
            let mut points = vec![s.a];
            let mut next = Some(first);
            while let Some(i) = next {
                used[i] = true;
                points.push(segments[i].b);
                next = starts
                    .get(&(pair, key(segments[i].b)))
                    .and_then(|list| list.iter().copied().find(|&j| !used[j]));
            }
            out.push((pair, points));
        }
    }
    out
}

/// Ease out the marching-squares wobble, leaving the ends where they are.
fn smooth(points: &mut [[f32; 2]]) {
    for _ in 0..3 {
        let mut previous = points[0];
        for i in 1..points.len() - 1 {
            let here = points[i];
            points[i] =
                [0, 1].map(|a| 0.25 * previous[a] + 0.5 * here[a] + 0.25 * points[i + 1][a]);
            previous = here;
        }
    }
}

fn ribbons(region: &Region, heights: &Heightfield) -> Vec<Ribbon> {
    let mut out = Vec::new();
    for ((a, b), mut points) in chain(march(region)) {
        smooth(&mut points);
        let mut s = 0.;
        for pair in points.windows(2) {
            let length = (pair[1][0] - pair[0][0]).hypot(pair[1][1] - pair[0][1]);
            out.push(Ribbon::border(
                heights.world(pair[0], LIFT),
                heights.world(pair[1], LIFT),
                [s, s + length],
                [a, b],
            ));
            s += length;
        }
    }
    out
}

/// Distance from each cell of the chunk to the nearest cell touching another
/// owner.
fn edges(region: &Region) -> Vec<u8> {
    let [w, h] = region.size;
    let mut d = vec![EDGE_RANGE; w * h];
    for y in 0..h {
        for x in 0..w {
            let here = region.cells[y * w + x];
            if here == WATER {
                continue;
            }
            let differs = |x: usize, y: usize| {
                let other = region.cells[y * w + x];
                other != WATER && other != here
            };
            if (x > 0 && differs(x - 1, y))
                || (x + 1 < w && differs(x + 1, y))
                || (y > 0 && differs(x, y - 1))
                || (y + 1 < h && differs(x, y + 1))
            {
                d[y * w + x] = 0.5;
            }
        }
    }
    let relax = |d: &mut [f32], x: usize, y: usize, dx: isize, dy: isize, cost: f32| {
        let (nx, ny) = (x as isize + dx, y as isize + dy);
        if nx >= 0 && ny >= 0 && (nx as usize) < w && (ny as usize) < h {
            let other = d[ny as usize * w + nx as usize] + cost;
            if other < d[y * w + x] {
                d[y * w + x] = other;
            }
        }
    };
    for y in 0..h {
        for x in 0..w {
            relax(&mut d, x, y, -1, 0, 1.);
            relax(&mut d, x, y, 0, -1, 1.);
            relax(&mut d, x, y, -1, -1, 1.414);
            relax(&mut d, x, y, 1, -1, 1.414);
        }
    }
    for y in (0..h).rev() {
        for x in (0..w).rev() {
            relax(&mut d, x, y, 1, 0, 1.);
            relax(&mut d, x, y, 0, 1, 1.);
            relax(&mut d, x, y, 1, 1, 1.414);
            relax(&mut d, x, y, -1, 1, 1.414);
        }
    }
    let mut out = vec![255; CHUNK * CHUNK];
    let base = [0, 1].map(|a| region.chunk[a] * CHUNK - region.origin[a]);
    for y in 0..CHUNK.min(h - base[1]) {
        for x in 0..CHUNK.min(w - base[0]) {
            let v = d[(base[1] + y) * w + base[0] + x];
            out[y * CHUNK + x] = (v.min(EDGE_RANGE) / EDGE_RANGE * 255.) as u8;
        }
    }
    out
}

pub fn trace(region: &Region, heights: &Heightfield) -> Traced {
    Traced {
        chunk: region.chunk,
        ribbons: ribbons(region, heights),
        edge: edges(region),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn grid(w: usize, h: usize, f: impl Fn(usize, usize) -> u8) -> Vec<u8> {
        (0..h)
            .flat_map(|y| (0..w).map(move |x| (x, y)))
            .map(|(x, y)| f(x, y))
            .collect()
    }

    #[test]
    fn a_straight_frontier_is_one_chain_on_the_cell_edge() {
        let owner = grid(64, 64, |x, _| if x < 30 { 1 } else { 2 });
        let chains = chain(march(&Region::cut(&owner, [64, 64], [0, 0])));
        assert_eq!(chains.len(), 1);
        let (pair, points) = &chains[0];
        assert_eq!(*pair, (2, 1));
        assert!(points.iter().all(|p| (p[0] - 30.).abs() < 0.01));
        assert!(points.len() > 100);
    }

    #[test]
    fn water_and_single_owners_draw_nothing() {
        let owner = grid(64, 64, |x, _| if x < 30 { 4 } else { WATER });
        assert!(march(&Region::cut(&owner, [64, 64], [0, 0])).is_empty());
    }

    #[test]
    fn chains_keep_the_higher_nation_on_one_side() {
        let owner = grid(64, 64, |x, y| {
            if (x as i32 - 32).pow(2) + (y as i32 - 32).pow(2) < 200 {
                9
            } else {
                3
            }
        });
        let chains = chain(march(&Region::cut(&owner, [64, 64], [0, 0])));
        assert_eq!(chains.len(), 1, "one closed loop");
        for pair in chains[0].1.windows(2) {
            let (a, b) = (pair[0], pair[1]);
            let n = [a[1] - b[1], b[0] - a[0]];
            let middle = [(a[0] + b[0]) * 0.5, (a[1] + b[1]) * 0.5];
            // The disc (nation 9) is on the normal side.
            assert!(n[0] * (32. - middle[0]) + n[1] * (32. - middle[1]) > 0.);
        }
    }

    #[test]
    fn a_far_change_leaves_a_chunk_untouched() {
        let mut owner = grid(192, 64, |x, y| 1 + u8::from(y > 30 + x % 3));
        let heights = Heightfield::flat(192, 64);
        let phases = |owner: &[u8]| {
            trace(&Region::cut(owner, [192, 64], [0, 0]), &heights)
                .ribbons
                .iter()
                .map(Ribbon::phase)
                .collect::<Vec<_>>()
        };
        let before = phases(&owner);
        owner[10 * 192 + 150] = 5;
        assert_eq!(before, phases(&owner));
    }
}
