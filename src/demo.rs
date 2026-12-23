//! A stand-in match so the renderer can be seen and measured before the game
//! drives it: ragged territories, two alliances, one war, waste and every kind
//! of piece. Deterministic for a given map.

use crate::game::ground::enclosures;
use crate::render::{
    Arc, Counter, CounterKind, Explosion, Marker, MarkerKind, Mirv, Overlay, PathLine, Relations,
    Shot, Submunition, TerritoryView, WASTE_LAND, WASTE_NUCLEAR, Warhead,
};
use salient_sim::map::{Map, Terrain};
use std::{cmp::Reverse, collections::BinaryHeap};

/// Seconds between demo ticks.
pub const TICK: f32 = 0.1;
/// The nation shown as the player.
pub const PLAYER: u8 = 1;

const MARKER_SPACING: f32 = 9.;

fn hash(a: u32, b: u32) -> f32 {
    let mut h = a.wrapping_mul(0x9E37_79B9) ^ b.wrapping_mul(0x85EB_CA6B);
    h ^= h >> 15;
    h = h.wrapping_mul(0x2C1B_3C6D);
    h ^= h >> 13;
    (h >> 8) as f32 / (1 << 24) as f32
}

fn smooth_noise(x: f32, y: f32, seed: u32) -> f32 {
    let (ix, iy) = (x.floor(), y.floor());
    let (fx, fy) = (x - ix, y - iy);
    let at = |dx: f32, dy: f32| hash((ix + dx) as u32 ^ seed, (iy + dy) as u32);
    let top = at(0., 0.) + (at(1., 0.) - at(0., 0.)) * fx;
    let bottom = at(0., 1.) + (at(1., 1.) - at(0., 1.)) * fx;
    top + (bottom - top) * fy
}

fn distance(a: [f32; 2], b: [f32; 2]) -> f32 {
    (a[0] - b[0]).hypot(a[1] - b[1])
}

pub struct Demo {
    width: usize,
    height: usize,
    seed: u32,
    land: Vec<bool>,
    pub owner: Vec<u8>,
    pub waste: Vec<u8>,
    pub relations: Relations,
    changed: Vec<u32>,
    contested: Vec<u32>,
    ticks: u32,
    /// The two nations at war, attacker first.
    war: [u8; 2],
    markers: Vec<Marker>,
    /// Water cells for boats, with a land goal for the troop boat.
    lanes: Vec<[f32; 2]>,
    points: Vec<(&'static str, [f32; 2])>,
    strikes: [[f32; 2]; 3],
    silo: [f32; 2],
}

/// Where the members of one demo cluster stand, by kind and nation.
type Members = ((MarkerKind, u8), Vec<[f32; 2]>);

impl Demo {
    pub fn new(map: &Map) -> Self {
        let (width, height) = (map.width as usize, map.height as usize);
        let cells = width * height;
        let land: Vec<bool> = map.terrain.iter().map(|t| !t.is_water()).collect();
        let mut demo = Self {
            width,
            height,
            seed: map.seed as u32,
            land,
            owner: vec![0; cells],
            waste: vec![0; cells],
            relations: Relations::default(),
            changed: Vec::new(),
            contested: Vec::new(),
            ticks: 0,
            war: [2, PLAYER],
            markers: Vec::new(),
            lanes: Vec::new(),
            points: Vec::new(),
            strikes: [[0.; 2]; 3],
            silo: [0.; 2],
        };
        demo.settle(map);
        demo.diplomacy();
        demo.strike_sites();
        demo.pieces(map);
        demo
    }

    fn cell(&self, i: usize) -> [f32; 2] {
        [(i % self.width) as f32 + 0.5, (i / self.width) as f32 + 0.5]
    }

    fn neighbours(&self, i: usize) -> impl Iterator<Item = usize> + use<> {
        let (w, h) = (self.width, self.height);
        let (x, y) = (i % w, i / w);
        [
            (x > 0).then(|| i - 1),
            (x + 1 < w).then(|| i + 1),
            (y > 0).then(|| i - w),
            (y + 1 < h).then(|| i + w),
        ]
        .into_iter()
        .flatten()
    }

    /// Grow each nation from its spawn over noisy ground until its share is
    /// used, leaving some land to nobody.
    fn settle(&mut self, map: &Map) {
        let nations = map.spawns.len().min(60);
        if nations == 0 {
            return;
        }
        let share = map.land_cells as f32 * 0.93 / nations as f32;
        let mut budget: Vec<usize> = (0..nations)
            .map(|n| (share * (0.6 + 1.1 * hash(self.seed, n as u32))) as usize)
            .collect();
        let mut queue = BinaryHeap::new();
        for (n, &[x, y]) in map.spawns.iter().take(nations).enumerate() {
            let want = [x as f32 + 0.5, y as f32 + 0.5];
            // The nearest land, should a spawn be wet.
            let mut at = y as usize * self.width + x as usize;
            if !self.land.get(at).copied().unwrap_or(false) {
                let near = (0..self.land.len())
                    .filter(|&i| self.land[i])
                    .min_by(|&a, &b| {
                        distance(self.cell(a), want).total_cmp(&distance(self.cell(b), want))
                    });
                let Some(near) = near else { return };
                at = near;
            }
            queue.push((Reverse(0u32), at, n));
        }
        while let Some((Reverse(cost), i, n)) = queue.pop() {
            if self.owner[i] != 0 || budget[n] == 0 {
                continue;
            }
            self.owner[i] = n as u8 + 1;
            budget[n] -= 1;
            for j in self.neighbours(i) {
                if self.land[j] && self.owner[j] == 0 {
                    let [x, y] = self.cell(j);
                    let rough = smooth_noise(x / 11., y / 11., self.seed)
                        + 0.5 * smooth_noise(x / 3.5, y / 3.5, self.seed ^ 5);
                    queue.push((Reverse(cost + 20 + (rough * rough * 110.) as u32), j, n));
                }
            }
        }
    }

    fn borders(&self) -> Vec<[u32; 61]> {
        let mut touching = vec![[0; 61]; 61];
        for i in 0..self.owner.len() {
            let a = self.owner[i] as usize;
            for j in self.neighbours(i) {
                let b = self.owner[j] as usize;
                if a != 0 && b != 0 && a != b {
                    touching[a][b] += 1;
                }
            }
        }
        touching
    }

    fn diplomacy(&mut self) {
        let touching = self.borders();
        let mut around: Vec<usize> = (2..61).filter(|&n| touching[1][n] > 0).collect();
        around.sort_by_key(|&n| Reverse(touching[1][n]));
        if let Some(&enemy) = around.first() {
            self.war = [enemy as u8, PLAYER];
        }
        if let Some(&friend) = around.get(1) {
            self.relations.set_allied(PLAYER, friend as u8, true);
        }
        // A couple of alliances elsewhere.
        let mut made = 0;
        for (a, row) in touching.iter().enumerate().take(61).skip(3) {
            let Some(b) = (a + 1..61).find(|&b| {
                row[b] > 30 && b != usize::from(self.war[0]) && a != usize::from(self.war[0])
            }) else {
                continue;
            };
            self.relations.set_allied(a as u8, b as u8, true);
            made += 1;
            if made == 3 {
                break;
            }
        }
    }

    fn centre(&self, nation: u8) -> [f32; 2] {
        let (mut sum, mut n) = ([0f64; 2], 0.);
        for i in 0..self.owner.len() {
            if self.owner[i] == nation {
                let c = self.cell(i);
                sum = [sum[0] + f64::from(c[0]), sum[1] + f64::from(c[1])];
                n += 1.;
            }
        }
        if n == 0. {
            return [self.width as f32 * 0.5, self.height as f32 * 0.5];
        }
        let mean = [(sum[0] / n) as f32, (sum[1] / n) as f32];
        // The owned cell closest to the mean, for crescent-shaped countries.
        (0..self.owner.len())
            .filter(|&i| self.owner[i] == nation)
            .map(|i| self.cell(i))
            .min_by(|&a, &b| distance(a, mean).total_cmp(&distance(b, mean)))
            .unwrap_or(mean)
    }

    fn scar(&mut self, at: [f32; 2], radius: f32, kind: u8) {
        for i in 0..self.owner.len() {
            let c = self.cell(i);
            let ragged = radius * (0.75 + 0.5 * smooth_noise(c[0] / 4., c[1] / 4., self.seed ^ 9));
            if self.land[i] && distance(c, at) < ragged {
                self.waste[i] = kind;
                self.owner[i] = 0;
            }
        }
    }

    fn strike_sites(&mut self) {
        let touching = self.borders();
        let mine = self.centre(PLAYER);
        let mut others: Vec<u8> = (2..61u8)
            .filter(|&n| n != self.war[0] && !self.relations.allied(PLAYER, n))
            .filter(|&n| touching[usize::from(n)].iter().any(|&t| t > 0))
            .collect();
        others.sort_by(|&a, &b| {
            distance(self.centre(a), mine).total_cmp(&distance(self.centre(b), mine))
        });
        let pick = |k: usize| others.get(k).map_or(mine, |&n| self.centre(n));
        let nuked = pick(0);
        let shelled = pick(1);
        let mirv = pick(2);
        self.scar(nuked, 22., WASTE_NUCLEAR);
        self.scar(shelled, 9., WASTE_LAND);
        self.scar([shelled[0] + 17., shelled[1] + 9.], 7., WASTE_LAND);
        self.strikes = [nuked, shelled, mirv];
        self.points.push(("waste", nuked));
        self.points.push(("strike", shelled));
        self.points.push(("mirv", mirv));
    }

    fn pieces(&mut self, map: &Map) {
        use MarkerKind::*;
        const ALL: [MarkerKind; 9] = [
            City, Factory, Base, Market, Bank, Hospital, Outpost, Silo, Port,
        ];
        let w = self.width;
        let nations = self.owner.iter().copied().max().unwrap_or(0);
        let mut owned: Vec<Vec<usize>> = vec![Vec::new(); usize::from(nations) + 1];
        for (i, &o) in self.owner.iter().enumerate() {
            owned[usize::from(o)].push(i);
        }
        // Water within reach of a port.
        let shore = |demo: &Self, i: usize| {
            let (x, y) = (i % w, i / w);
            x > 2
                && y > 2
                && x + 3 < w
                && y + 3 < demo.height
                && [i - 2, i + 2, i - 2 * w, i + 2 * w]
                    .iter()
                    .any(|&j| !demo.land[j])
        };
        let mine = self.centre(PLAYER);
        for nation in 1..=nations {
            let cells = &owned[usize::from(nation)];
            if cells.is_empty() {
                continue;
            }
            let home = self.centre(nation);
            let interior = |demo: &Self, i: usize| {
                let (x, y) = (i % w, i / w);
                x > 3
                    && y > 3
                    && x + 4 < w
                    && y + 4 < demo.height
                    && [i - 3, i + 3, i - 3 * w, i + 3 * w]
                        .iter()
                        .all(|&j| demo.owner[j] == nation)
            };
            let count = if nation == PLAYER {
                ALL.len() + 3
            } else {
                2 + (hash(self.seed, u32::from(nation) * 3) * 4.) as usize
            };
            for k in 0..count {
                let kind = ALL[if nation == PLAYER || k == 0 {
                    k % ALL.len()
                } else {
                    (hash(u32::from(nation), k as u32) * ALL.len() as f32) as usize % ALL.len()
                }];
                // Try scattered cells near home until one suits.
                let found = (0..400u32).find_map(|t| {
                    let at = (hash(u32::from(nation) << 16 | t, k as u32 ^ self.seed)
                        * cells.len() as f32) as usize;
                    let i = cells[at.min(cells.len() - 1)];
                    let pos = self.cell(i);
                    let reach = if nation == PLAYER { 55. } else { 90. } + t as f32 * 0.4;
                    let fits = if kind == Port {
                        shore(self, i)
                    } else {
                        interior(self, i) && distance(pos, home) < reach
                    };
                    (fits
                        && self
                            .markers
                            .iter()
                            .all(|m| distance(m.pos, pos) > MARKER_SPACING))
                    .then_some(pos)
                });
                let Some(pos) = found else { continue };
                let mut marker = Marker::new(pos, kind, nation);
                marker.level = 1 + (hash(u32::from(nation), k as u32 + 40) * 3.2) as u16;
                if nation == PLAYER {
                    match kind {
                        City => {
                            marker.level = 7;
                            marker.selected = k == 0;
                        }
                        Hospital => marker.progress = Some(0.55),
                        _ => {}
                    }
                }
                self.markers.push(marker);
            }
        }
        // A cluster of factories, a tank column, and ships.
        let base = self
            .markers
            .iter()
            .find(|m| m.nation == PLAYER && m.kind == Factory)
            .map_or(mine, |m| m.pos);
        for offset in [[10., 3.], [3., 10.]] {
            let pos = [base[0] + offset[0], base[1] + offset[1]];
            let i = (pos[1] as usize).min(self.height - 1) * w + (pos[0] as usize).min(w - 1);
            if self.owner[i] == PLAYER && self.markers.iter().all(|m| distance(m.pos, pos) > 6.) {
                let mut marker = Marker::new(pos, Factory, PLAYER);
                marker.level = 2;
                marker.cluster = true;
                self.markers.push(marker);
            }
        }
        for m in &mut self.markers {
            if m.nation == PLAYER && m.kind == Factory && distance(m.pos, base) < 12. {
                m.cluster = true;
            }
        }
        for (nation, offset, health) in [
            (PLAYER, [16., -9.], 1.),
            (self.war[0], [-14., 8.], 0.45),
            (PLAYER, [-22., 14.], 1.),
        ] {
            let c = self.centre(nation);
            let mut tank = Marker::new([c[0] + offset[0], c[1] + offset[1]], Tank, nation);
            tank.health = Some(health);
            self.markers.push(tank);
        }
        // Open water, nearest the player first.
        let mut open: Vec<[f32; 2]> = (0..self.land.len())
            .step_by(7)
            .filter(|&i| {
                matches!(map.terrain[i], Terrain::DeepWater | Terrain::ShallowWater)
                    && shore_distance(self, i) > 4
            })
            .map(|i| self.cell(i))
            .collect();
        open.sort_by(|&a, &b| distance(a, mine).total_cmp(&distance(b, mine)));
        for &pos in &open {
            if self.lanes.len() < 9 && self.lanes.iter().all(|&l| distance(l, pos) > 22.) {
                self.lanes.push(pos);
            }
        }
        for (k, &pos) in self.lanes.iter().take(2).enumerate() {
            let nation = if k == 0 { PLAYER } else { self.war[0] };
            self.markers.push(Marker::new(pos, Warship, nation));
        }
        // Unclaimed starting poles on neutral ground.
        let mut spawns = 0;
        for i in (0..self.owner.len()).step_by(613) {
            let pos = self.cell(i);
            if spawns < 4
                && self.land[i]
                && self.owner[i] == 0
                && self.waste[i] == 0
                && self.markers.iter().all(|m| distance(m.pos, pos) > 30.)
            {
                self.markers.push(Marker::new(pos, Spawn, 0));
                spawns += 1;
            }
        }
        self.silo = self
            .markers
            .iter()
            .find(|m| m.nation == PLAYER && m.kind == Silo)
            .map_or(mine, |m| m.pos);
        self.points.push(("player", mine));
        self.points
            .push(("city", self.markers.first().map_or(mine, |m| m.pos)));
        self.points.push(("front", self.front_point()));
        self.points
            .push(("coast", self.lanes.first().copied().unwrap_or(mine)));
        let peak = (0..self.owner.len())
            .max_by(|&a, &b| map.elevation[a].total_cmp(&map.elevation[b]))
            .map_or(mine, |i| self.cell(i));
        self.points.push(("mountain", peak));
    }

    /// The middle of the war's frontier.
    fn front_point(&self) -> [f32; 2] {
        let [a, b] = self.war;
        let front: Vec<[f32; 2]> = (0..self.owner.len())
            .filter(|&i| self.owner[i] == b && self.neighbours(i).any(|j| self.owner[j] == a))
            .map(|i| self.cell(i))
            .collect();
        let n = front.len().max(1) as f32;
        let mean = front
            .iter()
            .fold([0.; 2], |s, c| [s[0] + c[0] / n, s[1] + c[1] / n]);
        front
            .iter()
            .copied()
            .min_by(|&a, &b| distance(a, mean).total_cmp(&distance(b, mean)))
            .unwrap_or(mean)
    }

    /// A named point of interest: player, front, waste, strike, mirv, city,
    /// coast or mountain.
    pub fn point(&self, name: &str) -> Option<[f32; 2]> {
        self.points.iter().find(|p| p.0 == name).map(|p| p.1)
    }

    /// Seconds of fighting so far.
    pub fn now(&self) -> f32 {
        self.ticks as f32 * TICK
    }

    /// Advance the war by one tick. [`view`](Self::view) then lists what
    /// changed.
    pub fn tick(&mut self) {
        self.ticks += 1;
        self.changed.clear();
        self.contested.clear();
        let [attacker, defender] = self.war;
        let mut taken = Vec::new();
        for i in 0..self.owner.len() {
            if self.owner[i] != defender {
                continue;
            }
            let pressing = self
                .neighbours(i)
                .filter(|&j| self.owner[j] == attacker)
                .count();
            if pressing == 0 {
                continue;
            }
            let [x, y] = self.cell(i);
            // Tongues push where the slow noise is high.
            let tongue = smooth_noise(x / 9., y / 9., self.seed ^ 21 ^ (self.ticks / 40));
            let chance = 0.008 * (pressing * pressing) as f32 * (tongue * tongue * 3.);
            let roll = hash(i as u32, self.ticks);
            if roll < chance {
                taken.push(i);
            } else if roll < chance + 0.05 {
                self.contested.push(i as u32);
            }
        }
        for i in taken {
            self.owner[i] = attacker;
            self.changed.push(i as u32);
        }
    }

    pub fn view(&self) -> TerritoryView<'_> {
        TerritoryView {
            owner: &self.owner,
            waste: &self.waste,
            changed: &self.changed,
            contested: &self.contested,
        }
    }

    /// Pieces and strikes at time `t`. Strikes repeat, so any time shows some.
    pub fn overlay(&self, t: f32) -> Overlay {
        let cycle = |period: f32, offset: f32| ((t - offset) / period).floor() * period + offset;
        let [nuked, shelled, doomed] = self.strikes;
        let mine = self.point("player").unwrap_or(self.silo);
        let mut overlay = Overlay {
            markers: self.markers.clone(),
            ..Overlay::default()
        };
        let mut clusters: Vec<Members> = Vec::new();
        for m in self.markers.iter().filter(|m| m.cluster) {
            let key = (m.kind, m.nation);
            match clusters.iter_mut().find(|c| c.0 == key) {
                Some(c) => c.1.push(m.pos),
                None => clusters.push((key, vec![m.pos])),
            }
        }
        let shapes: Vec<_> = clusters
            .into_iter()
            .map(|((kind, _), members)| (members, 4.5, kind))
            .collect();
        overlay.patches.extend(enclosures(&shapes));
        // The first tank is in action.
        if let Some(tank) = overlay
            .markers
            .iter_mut()
            .find(|m| m.kind == MarkerKind::Tank)
        {
            tank.firing = true;
            let to = [tank.pos[0] + 9., tank.pos[1] + 3.];
            tank.heading = (to[1] - tank.pos[1]).atan2(to[0] - tank.pos[0]);
            overlay.shots.push(Shot { from: tank.pos, to });
        }
        for (k, pair) in self.lanes.windows(2).enumerate().skip(2) {
            let (a, b) = (pair[0], pair[1]);
            // Short hops back and forth near the lane's start.
            let step = (t * 0.06 + k as f32 * 0.37).rem_euclid(1.);
            let near = |i: usize| a[i] + (b[i] - a[i]).clamp(-18., 18.) * step;
            overlay.counters.push(Counter {
                pos: [near(0), near(1)],
                kind: CounterKind::TradeBoat,
                nation: 1 + (k as u8 * 5) % 12,
                selected: false,
            });
        }
        let cities: Vec<[f32; 2]> = self
            .markers
            .iter()
            .filter(|m| m.nation == PLAYER && m.kind != MarkerKind::Warship)
            .map(|m| m.pos)
            .collect();
        for (k, pair) in cities.windows(2).enumerate().take(3) {
            let step = (t * 0.08 + k as f32 * 0.3).rem_euclid(1.);
            overlay.counters.push(Counter {
                pos: [0, 1].map(|i| pair[0][i] + (pair[1][i] - pair[0][i]) * step),
                kind: CounterKind::Trader,
                nation: PLAYER,
                selected: false,
            });
        }
        if let [from, to, ..] = self.lanes[..] {
            let step = 0.25 + (t * 0.03).rem_euclid(0.5);
            let pos = [0, 1].map(|i| from[i] + (to[i] - from[i]) * step);
            overlay.counters.push(Counter {
                pos,
                kind: CounterKind::TroopBoat,
                nation: PLAYER,
                selected: true,
            });
            overlay.paths.push(PathLine {
                points: vec![pos, to, self.point("front").unwrap_or(to)],
                nation: PLAYER,
            });
        }
        overlay.arcs.push(Arc {
            from: self.silo,
            to: shelled,
            launched: cycle(8., 2.),
            flight: 5.,
            warhead: Warhead::Missile,
        });
        overlay.explosions.push(Explosion {
            at: nuked,
            started: cycle(12., 4.5),
            radius: 22.,
            warhead: Warhead::Nuke,
        });
        let warheads = (0..46)
            .map(|i| {
                // A sunflower spiral covers the country evenly.
                let r = 34. * ((i as f32 + 0.5) / 46.).sqrt();
                let a = i as f32 * 2.399_963;
                let jitter = hash(i, self.seed) - 0.5;
                Submunition {
                    at: [
                        doomed[0] + a.cos() * r + jitter * 5.,
                        doomed[1] + a.sin() * r - jitter * 4.,
                    ],
                    delay: hash(i, 77) * 1.6,
                }
            })
            .collect();
        overlay.mirvs.push(Mirv {
            from: if distance(self.silo, doomed) > 20. {
                self.silo
            } else {
                mine
            },
            to: doomed,
            launched: cycle(18., 3.),
            flight: 6.,
            warheads,
            radius: 7.,
        });
        overlay
    }
}

/// Cells to the nearest land along the four axes, up to 6.
fn shore_distance(demo: &Demo, i: usize) -> usize {
    let (w, h) = (demo.width, demo.height);
    let (x, y) = (i % w, i / w);
    (1..6)
        .find(|&d| {
            (x >= d && demo.land[i - d])
                || (x + d < w && demo.land[i + d])
                || (y >= d && demo.land[i - d * w])
                || (y + d < h && demo.land[i + d * w])
        })
        .unwrap_or(6)
}
