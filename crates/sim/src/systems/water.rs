//! Navigable water: bodies of water, and a coarse graph over them so that a
//! route can be found without searching the whole grid.

use std::cmp::Reverse;
use std::collections::{BinaryHeap, VecDeque};

use crate::balance::*;
use crate::map::Map;

use super::territory::neighbours4;

const NONE: u32 = u32::MAX;

/// A connected patch of water inside one block.
struct Region {
    /// A water cell near its middle.
    centre: u32,
    first: u32,
    count: u32,
}

pub(crate) struct Water {
    width: usize,
    height: usize,
    /// Body of water of each cell, or `NONE` on land.
    body: Vec<u32>,
    body_size: Vec<u32>,
    region: Vec<u32>,
    regions: Vec<Region>,
    /// Neighbouring regions, grouped by region.
    edges: Vec<u32>,
}

impl Water {
    /// The graph over water, for boats.
    pub fn new(map: &Map) -> Self {
        Self::build(map, true)
    }

    /// The same graph over dry land, for traders and tanks. Every "water"
    /// name below then means land.
    pub fn land(map: &Map) -> Self {
        Self::build(map, false)
    }

    fn build(map: &Map, wet: bool) -> Self {
        let (width, height) = (map.width as usize, map.height as usize);
        let cells = width * height;
        let water = |i: usize| map.terrain[i].is_water() == wet;
        let mut body = vec![NONE; cells];
        let mut body_size = Vec::new();
        let mut stack = Vec::new();
        for start in 0..cells {
            if !water(start) || body[start] != NONE {
                continue;
            }
            let id = body_size.len() as u32;
            let mut size = 0;
            body[start] = id;
            stack.push(start);
            while let Some(i) = stack.pop() {
                size += 1;
                neighbours4(width, height, i, |n| {
                    if water(n) && body[n] == NONE {
                        body[n] = id;
                        stack.push(n);
                    }
                });
            }
            body_size.push(size);
        }

        let block = |i: usize| (i % width / WATER_BLOCK, i / width / WATER_BLOCK);
        let mut region = vec![NONE; cells];
        let mut regions = Vec::new();
        let mut members = Vec::new();
        for start in 0..cells {
            if !water(start) || region[start] != NONE {
                continue;
            }
            let id = regions.len() as u32;
            members.clear();
            region[start] = id;
            stack.push(start);
            while let Some(i) = stack.pop() {
                members.push(i);
                neighbours4(width, height, i, |n| {
                    if water(n) && region[n] == NONE && block(n) == block(start) {
                        region[n] = id;
                        stack.push(n);
                    }
                });
            }
            let mean = |f: &dyn Fn(usize) -> usize| {
                members.iter().map(|&i| f(i)).sum::<usize>() / members.len()
            };
            let (mx, my) = (mean(&|i| i % width), mean(&|i| i / width));
            let centre = members
                .iter()
                .copied()
                .min_by_key(|&i| ((i % width).abs_diff(mx) + (i / width).abs_diff(my), i))
                .unwrap_or(start);
            regions.push(Region {
                centre: centre as u32,
                first: 0,
                count: 0,
            });
        }

        let mut pairs = Vec::new();
        for i in (0..cells).filter(|&i| water(i)) {
            neighbours4(width, height, i, |n| {
                if water(n) && region[n] != region[i] {
                    pairs.push((region[i], region[n]));
                }
            });
        }
        pairs.sort_unstable();
        pairs.dedup();
        let mut edges = Vec::with_capacity(pairs.len());
        for &(from, to) in &pairs {
            let r = &mut regions[from as usize];
            if r.count == 0 {
                r.first = edges.len() as u32;
            }
            r.count += 1;
            edges.push(to);
        }
        Self {
            width,
            height,
            body,
            body_size,
            region,
            regions,
            edges,
        }
    }

    fn navigable(&self, i: usize) -> bool {
        self.body[i] != NONE && self.body_size[self.body[i] as usize] >= NAVIGABLE_CELLS
    }

    pub fn body(&self, cell: u32) -> u32 {
        self.body[cell as usize]
    }

    /// Whether a port could stand on this land cell.
    pub fn coastal(&self, i: usize) -> bool {
        self.berths(i).next().is_some()
    }

    /// Navigable water cells within a port's reach of `i`, nearest first.
    pub fn berths(&self, i: usize) -> impl Iterator<Item = u32> + '_ {
        let (x, y) = ((i % self.width) as i32, (i / self.width) as i32);
        let mut found = Vec::new();
        for dy in -PORT_REACH..=PORT_REACH {
            for dx in -PORT_REACH..=PORT_REACH {
                let (px, py) = (x + dx, y + dy);
                let d = dx * dx + dy * dy;
                if d <= PORT_REACH * PORT_REACH
                    && px >= 0
                    && py >= 0
                    && (px as usize) < self.width
                    && (py as usize) < self.height
                {
                    let n = py as usize * self.width + px as usize;
                    if self.navigable(n) {
                        found.push((d, n as u32));
                    }
                }
            }
        }
        found.sort_unstable();
        found.into_iter().map(|f| f.1)
    }

    /// Navigable water cells beside the land cell `i`: where a boat can land.
    pub fn landing_water(&self, i: usize) -> Vec<u32> {
        let mut found = Vec::new();
        neighbours4(self.width, self.height, i, |n| {
            if self.navigable(n) {
                found.push(n as u32);
            }
        });
        found
    }

    /// The shortest route from one of `starts` to one of `goals`: which start,
    /// and a smoothed path in continuous cell coordinates.
    pub fn route(&self, starts: &[u32], goals: &[u32]) -> Option<(usize, Vec<[f32; 2]>)> {
        // Search backwards from the goals so that one pass serves every start.
        if !starts
            .iter()
            .any(|&s| goals.iter().any(|&g| self.body(g) == self.body(s)))
        {
            return None;
        }
        // With one start, aim for it (A*); distances between centres never
        // overestimate, so the route is still the shortest in the graph.
        let aim = |region: u32| match starts {
            [start] => self.length(self.regions[region as usize].centre, *start),
            _ => 0.0,
        };
        let mut cost = vec![f32::INFINITY; self.regions.len()];
        let mut toward = vec![NONE; self.regions.len()];
        let mut queue = BinaryHeap::new();
        for &goal in goals {
            let r = self.region[goal as usize];
            cost[r as usize] = 0.0;
            queue.push(Reverse((aim(r).to_bits(), r)));
        }
        let mut wanted: Vec<(u32, usize)> = starts
            .iter()
            .enumerate()
            .map(|(n, &s)| (self.region[s as usize], n))
            .collect();
        wanted.sort_unstable();
        while let Some(Reverse((bits, at))) = queue.pop() {
            if f32::from_bits(bits) > cost[at as usize] + aim(at) {
                continue;
            }
            let found = wanted.partition_point(|w| w.0 < at);
            if let Some(&(region, start)) = wanted.get(found)
                && region == at
            {
                return Some((start, self.trace(starts[start], at, &toward, goals)));
            }
            let r = &self.regions[at as usize];
            for &next in &self.edges[r.first as usize..(r.first + r.count) as usize] {
                let step = self.length(r.centre, self.regions[next as usize].centre);
                let total = cost[at as usize] + step;
                if total < cost[next as usize] {
                    cost[next as usize] = total;
                    toward[next as usize] = at;
                    queue.push(Reverse(((total + aim(next)).to_bits(), next)));
                }
            }
        }
        None
    }

    /// The cell a position lies in.
    pub fn cell_at(&self, p: [f32; 2]) -> u32 {
        let x = (p[0] as usize).min(self.width - 1);
        let y = (p[1] as usize).min(self.height - 1);
        (y * self.width + x) as u32
    }

    fn point(&self, cell: u32) -> [f32; 2] {
        let i = cell as usize;
        [(i % self.width) as f32 + 0.5, (i / self.width) as f32 + 0.5]
    }

    fn length(&self, a: u32, b: u32) -> f32 {
        let (p, q) = (self.point(a), self.point(b));
        ((p[0] - q[0]).powi(2) + (p[1] - q[1]).powi(2)).sqrt()
    }

    /// Turns a chain of regions into water cells, then straightens it.
    fn trace(&self, start: u32, mut at: u32, toward: &[u32], goals: &[u32]) -> Vec<[f32; 2]> {
        let mut cells = vec![start];
        let mut here = start;
        while toward[at as usize] != NONE {
            let next = toward[at as usize];
            // The last hop goes straight to the goal cell itself.
            if toward[next as usize] == NONE {
                break;
            }
            let target = self.regions[next as usize].centre;
            self.walk(here, target, &mut cells);
            here = target;
            at = next;
        }
        let last = toward[at as usize];
        let end_region = if last == NONE { at } else { last };
        if let Some(&goal) = goals
            .iter()
            .find(|&&g| self.region[g as usize] == end_region)
        {
            self.walk(here, goal, &mut cells);
        }
        self.straighten(&cells)
    }

    /// Appends the cells from `from` to `to`, staying in their two regions.
    fn walk(&self, from: u32, to: u32, out: &mut Vec<u32>) {
        if from == to {
            return;
        }
        let allowed = [self.region[from as usize], self.region[to as usize]];
        // Both regions lie within blocks, so this is a tiny search.
        let mut came: Vec<(u32, u32)> = vec![(to, NONE)];
        let mut queue = VecDeque::from([to]);
        'search: while let Some(i) = queue.pop_front() {
            let mut reached = false;
            neighbours4(self.width, self.height, i as usize, |n| {
                let n = n as u32;
                if !reached
                    && allowed.contains(&self.region[n as usize])
                    && !came.iter().any(|c| c.0 == n)
                {
                    came.push((n, i));
                    queue.push_back(n);
                    reached = n == from;
                }
            });
            if reached {
                break 'search;
            }
        }
        let mut at = from;
        while let Some(&(_, next)) = came.iter().find(|c| c.0 == at) {
            if next == NONE {
                break;
            }
            out.push(next);
            at = next;
        }
    }

    /// Whether the straight line between two points stays on water, with a
    /// hair to spare so that nothing moving along it clips a corner.
    pub fn clear(&self, a: [f32; 2], b: [f32; 2]) -> bool {
        let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
        let length = (dx * dx + dy * dy).sqrt();
        if length == 0.0 {
            return self.crosses(a, b);
        }
        let side = [-dy / length * CORNER_MARGIN, dx / length * CORNER_MARGIN];
        [-1.0, 1.0].into_iter().all(|s| {
            self.crosses(
                [a[0] + s * side[0], a[1] + s * side[1]],
                [b[0] + s * side[0], b[1] + s * side[1]],
            )
        })
    }

    /// Visits every cell the segment passes through.
    fn crosses(&self, a: [f32; 2], b: [f32; 2]) -> bool {
        let wet = |x: f32, y: f32| {
            let x = (x as usize).min(self.width - 1);
            let y = (y as usize).min(self.height - 1);
            self.body[y * self.width + x] != NONE
        };
        let delta = [b[0] - a[0], b[1] - a[1]];
        // The parameter of the next grid line on each axis, and between lines.
        let mut next = [f32::INFINITY; 2];
        let mut step = [f32::INFINITY; 2];
        for k in 0..2 {
            if delta[k] != 0.0 {
                let line = if delta[k] > 0.0 {
                    a[k].floor() + 1.0
                } else {
                    a[k].ceil() - 1.0
                };
                next[k] = (line - a[k]) / delta[k];
                step[k] = (1.0 / delta[k]).abs();
            }
        }
        let mut at = 0.0f32;
        loop {
            let k = usize::from(next[1] < next[0]);
            let to = next[k].min(1.0);
            let middle = (at + to) * 0.5;
            if !wet(a[0] + delta[0] * middle, a[1] + delta[1] * middle) {
                return false;
            }
            if to >= 1.0 {
                return true;
            }
            at = to;
            next[k] += step[k];
        }
    }

    /// Drops waypoints that can be skipped, then rounds the corners.
    fn straighten(&self, cells: &[u32]) -> Vec<[f32; 2]> {
        let mut pulled = vec![self.point(cells[0])];
        let mut anchor = 0;
        while anchor + 1 < cells.len() {
            let from = self.point(cells[anchor]);
            let fits = |at: usize| {
                at < cells.len()
                    && at - anchor <= SMOOTH_REACH
                    && self.clear(from, self.point(cells[at]))
            };
            // Gallop forwards, then close in: a handful of line tests for a
            // long open crossing instead of one per cell.
            let mut reach = anchor + 1;
            let mut step = 2;
            while fits(reach + step) {
                reach += step;
                step *= 2;
            }
            while step > 1 {
                step /= 2;
                if fits(reach + step) {
                    reach += step;
                }
            }
            pulled.push(self.point(cells[reach]));
            anchor = reach;
        }
        for _ in 0..2 {
            let mut round = vec![pulled[0]];
            for w in pulled.windows(3) {
                let mix = |a: [f32; 2], b: [f32; 2]| {
                    [a[0] * 0.25 + b[0] * 0.75, a[1] * 0.25 + b[1] * 0.75]
                };
                let (before, after) = (mix(w[0], w[1]), mix(w[2], w[1]));
                let last = round[round.len() - 1];
                if self.clear(last, before) && self.clear(before, after) && self.clear(after, w[2])
                {
                    round.extend([before, after]);
                } else {
                    round.push(w[1]);
                }
            }
            if pulled.len() > 1 {
                round.push(pulled[pulled.len() - 1]);
            }
            pulled = round;
        }
        pulled
    }
}
