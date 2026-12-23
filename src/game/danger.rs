//! What is threatening the player and where: the stretches of border being
//! invaded and the strikes falling on our land. Worked out once a tick.

use super::{PLAYER, adapter::cell_position};
use salient_sim::{
    NationId, StrikeKind, Target, World,
    balance::{MIRV_COVER, NUKE_RADIUS},
};
use std::{cell::Cell, collections::BTreeMap};

/// Side of the squares pressed edges are averaged over, in cells.
const SAMPLE: u32 = 3;
/// Side of the squares gathered into one stretch of front.
const BUCKET: i32 = 12;
/// Two stretches nearer than this share a sign.
const APART: f32 = 90.;
/// An anchor stays put until the front has moved this far from it.
const HOLD: f32 = 9.;
/// Ticks a sign outlives its front, so that a flickering one does not blink.
const LINGER: u64 = 20;

/// A point of a pressed border, and the way the enemy pushes through it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Pressed {
    pub at: [f32; 2],
    /// Unit vector into our land.
    pub inward: [f32; 2],
}

/// One place where one nation is invading us.
#[derive(Clone, Debug)]
pub struct Invasion {
    pub nation: NationId,
    /// Where the sign is pinned. It holds still while the front shifts.
    pub anchor: [f32; 2],
    pub push: [f32; 2],
    /// Only a beachhead, with no war over a land border.
    pub landing: bool,
    /// Interface time at which its sign was first shown, for the slam.
    pub since: Option<f32>,
    seen: u64,
    /// Where the sign hangs on screen, kept by the interface between frames.
    pub spot: Cell<Option<Spot>>,
    pub border: Vec<Pressed>,
}

/// Where an invasion's sign hangs.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Spot {
    /// At the anchor, and following it.
    Anchor,
    /// On another part of the front, because the anchor was out of sight.
    Held([f32; 2]),
}

impl Invasion {
    /// Where to hang the sign, given what can be seen. `clear` says a place
    /// is well in view, `kept` that it still just is. A sign stays where it
    /// is for as long as it can, and otherwise takes the visible part of the
    /// front nearest the anchor; `None` if no part is in view.
    pub fn spot(
        &self,
        clear: impl Fn([f32; 2]) -> bool,
        kept: impl Fn([f32; 2]) -> bool,
    ) -> Option<(Spot, [f32; 2])> {
        match self.spot.get() {
            Some(Spot::Anchor) if kept(self.anchor) => return Some((Spot::Anchor, self.anchor)),
            // Nor may the front have marched away from under it.
            Some(Spot::Held(p))
                if kept(p)
                    && (self.border.is_empty()
                        || self.border.iter().any(|b| distance(b.at, p) < HOLD * 1.5)) =>
            {
                return Some((Spot::Held(p), p));
            }
            _ => {}
        }
        if clear(self.anchor) {
            return Some((Spot::Anchor, self.anchor));
        }
        let nearest = |sees: &dyn Fn([f32; 2]) -> bool| {
            self.border
                .iter()
                .map(|b| b.at)
                .filter(|&p| sees(p))
                .min_by(|a, b| distance(*a, self.anchor).total_cmp(&distance(*b, self.anchor)))
        };
        nearest(&clear)
            .or_else(|| nearest(&kept))
            .map(|p| (Spot::Held(p), p))
            .or_else(|| kept(self.anchor).then_some((Spot::Anchor, self.anchor)))
    }

    /// The way the enemy pushes at `spot`.
    pub fn push_at(&self, spot: Spot) -> [f32; 2] {
        let Spot::Held(at) = spot else {
            return self.push;
        };
        let near = self.border.iter().filter(|p| distance(p.at, at) < 24.);
        let sum = near.fold([0.; 2], |s, p| [s[0] + p.inward[0], s[1] + p.inward[1]]);
        if sum == [0.; 2] { self.push } else { unit(sum) }
    }
}

/// A strike that will hit our land.
#[derive(Clone, Debug)]
pub struct Incoming {
    pub id: u32,
    pub by: NationId,
    pub kind: StrikeKind,
    pub origin: [f32; 2],
    pub target: [f32; 2],
    /// Blast radius in cells.
    pub radius: f32,
    pub launched: u64,
    pub arrives: u64,
    /// Chance that our flak, or a friend's, stops it.
    pub chance: f32,
    /// A MIRV that has yet to split: the area is what it is expected to cover.
    pub carrier: bool,
    /// Our buildings inside the blast.
    pub threatened: Vec<[f32; 2]>,
}

#[cfg(test)]
impl Invasion {
    /// A front with no war behind it, to try the interface on.
    pub fn at(anchor: [f32; 2]) -> Self {
        Self {
            nation: 2,
            anchor,
            push: [1., 0.],
            landing: false,
            since: None,
            seen: 0,
            spot: Cell::new(None),
            border: Vec::new(),
        }
    }
}

#[derive(Clone, Debug, Default)]
pub struct Danger {
    pub invasions: Vec<Invasion>,
    pub incoming: Vec<Incoming>,
}

impl Danger {
    /// Look again, keeping what was already pinned where it was.
    pub fn update(&mut self, world: &World) {
        self.update_invasions(world);
        self.incoming = incoming(world);
    }

    /// Note the interface time on signs not yet shown.
    pub fn stamp(&mut self, time: f32) {
        for i in &mut self.invasions {
            i.since.get_or_insert(time);
        }
    }

    fn update_invasions(&mut self, world: &World) {
        let tick = world.tick();
        let mut pressed = pressed(world);
        let mut found = Vec::new();
        for (nation, mut samples) in std::mem::take(&mut pressed) {
            let marching = world
                .attacks()
                .iter()
                .any(|a| a.attacker == nation && a.target == Target::Nation(PLAYER));
            if !marching {
                // Only the beachheads are fought over, not every border we
                // may share with them.
                samples.retain(|s| {
                    world.landings().iter().any(|l| {
                        let reach = (l.cells as f32).sqrt() * 1.2 + 16.;
                        l.nation == nation && distance(s.at, cell_position(world, l.cell)) < reach
                    })
                });
            }
            for border in stretches(&samples) {
                let (anchor, push) = pin(&border);
                found.push((nation, anchor, push, !marching, border));
            }
        }
        // A beachhead not yet touching anything of ours still has its sign.
        for l in world.landings() {
            if l.target == Some(PLAYER) && !found.iter().any(|f| f.0 == l.nation) {
                let at = cell_position(world, l.cell);
                let us = world.nation(PLAYER).map_or(at, |n| n.centre);
                found.push((l.nation, at, toward(at, us), true, Vec::new()));
            }
        }
        let mut old = std::mem::take(&mut self.invasions);
        for (nation, anchor, push, landing, border) in found {
            let nearest = old
                .iter()
                .enumerate()
                .filter(|(_, o)| o.nation == nation)
                .map(|(i, o)| (i, distance(o.anchor, anchor)))
                .filter(|m| m.1 < APART)
                .min_by(|a, b| a.1.total_cmp(&b.1));
            let mut spot = None;
            let (anchor, push, since) = match nearest {
                Some((i, away)) => {
                    let was = old.swap_remove(i);
                    let turned = was.push[0] * push[0] + was.push[1] * push[1] < 0.85;
                    let anchor = if away > HOLD {
                        std::array::from_fn(|k| was.anchor[k] + (anchor[k] - was.anchor[k]) * 0.12)
                    } else {
                        was.anchor
                    };
                    let push = if turned {
                        unit(std::array::from_fn(|k| was.push[k] * 0.9 + push[k] * 0.1))
                    } else {
                        was.push
                    };
                    spot = was.spot.get();
                    (anchor, push, was.since)
                }
                None => (anchor, push, None),
            };
            self.invasions.push(Invasion {
                nation,
                anchor,
                push,
                landing,
                since,
                seen: tick,
                spot: Cell::new(spot),
                border,
            });
        }
        // Signs whose front has just gone stay a moment.
        for mut gone in old {
            let replaced = self.invasions.iter().any(|i| i.nation == gone.nation);
            if !replaced && tick < gone.seen + LINGER {
                gone.border.clear();
                self.invasions.push(gone);
            }
        }
        // The longest fronts first, so that they get the best places.
        self.invasions
            .sort_by_key(|i| (usize::MAX - i.border.len(), i.nation));
    }
}

fn distance(a: [f32; 2], b: [f32; 2]) -> f32 {
    (a[0] - b[0]).hypot(a[1] - b[1])
}

fn unit(v: [f32; 2]) -> [f32; 2] {
    let n = v[0].hypot(v[1]);
    if n < 1e-4 {
        [0., 1.]
    } else {
        [v[0] / n, v[1] / n]
    }
}

fn toward(from: [f32; 2], to: [f32; 2]) -> [f32; 2] {
    unit([to[0] - from[0], to[1] - from[1]])
}

/// Every edge between our land and a nation invading it, averaged over small
/// squares.
fn pressed(world: &World) -> BTreeMap<NationId, Vec<Pressed>> {
    let mut invading = [false; 256];
    for a in world.attacks() {
        if a.target == Target::Nation(PLAYER) {
            invading[usize::from(a.attacker)] = true;
        }
    }
    for l in world.landings() {
        if l.target == Some(PLAYER) {
            invading[usize::from(l.nation)] = true;
        }
    }
    if !invading.contains(&true) {
        return BTreeMap::new();
    }
    let owner = world.owner();
    let width = world.map().width as usize;
    let mut sums: BTreeMap<(NationId, u32, u32), ([f32; 4], f32)> = BTreeMap::new();
    for &cell in world.border_cells(PLAYER) {
        let i = cell as usize;
        let (x, y) = (i % width, i / width);
        let around = [
            (x > 0).then(|| (i - 1, [-1.0f32, 0.])),
            (x + 1 < width).then(|| (i + 1, [1., 0.])),
            (y > 0).then(|| (i - width, [0., -1.])),
            (i + width < owner.len()).then(|| (i + width, [0., 1.])),
        ];
        for (other, out) in around.into_iter().flatten() {
            let nation = owner[other];
            if !invading[usize::from(nation)] {
                continue;
            }
            let key = (nation, x as u32 / SAMPLE, y as u32 / SAMPLE);
            let sum = sums.entry(key).or_default();
            sum.0[0] += x as f32 + 0.5 + out[0] * 0.5;
            sum.0[1] += y as f32 + 0.5 + out[1] * 0.5;
            sum.0[2] -= out[0];
            sum.0[3] -= out[1];
            sum.1 += 1.;
        }
    }
    let mut found: BTreeMap<NationId, Vec<Pressed>> = BTreeMap::new();
    for ((nation, ..), ([x, y, dx, dy], n)) in sums {
        found.entry(nation).or_default().push(Pressed {
            at: [x / n, y / n],
            inward: unit([dx, dy]),
        });
    }
    found
}

/// Split one nation's pressed points into one stretch, or two if the fighting
/// is in places far apart.
pub fn stretches(samples: &[Pressed]) -> Vec<Vec<Pressed>> {
    let mut buckets: BTreeMap<(i32, i32), Vec<usize>> = BTreeMap::new();
    for (i, s) in samples.iter().enumerate() {
        let key = (s.at[0] as i32 / BUCKET, s.at[1] as i32 / BUCKET);
        buckets.entry(key).or_default().push(i);
    }
    let mut groups: Vec<Vec<Pressed>> = Vec::new();
    while let Some((start, members)) = buckets.pop_first() {
        let mut group = members;
        let mut open = vec![start];
        while let Some((x, y)) = open.pop() {
            for dy in -2..=2 {
                for dx in -2..=2 {
                    if let Some(more) = buckets.remove(&(x + dx, y + dy)) {
                        group.extend(more);
                        open.push((x + dx, y + dy));
                    }
                }
            }
        }
        groups.push(group.into_iter().map(|i| samples[i]).collect());
    }
    groups.sort_by_key(|g| usize::MAX - g.len());
    let mut kept: Vec<Vec<Pressed>> = Vec::new();
    for group in groups {
        let at = middle(&group);
        let nearest = kept
            .iter()
            .enumerate()
            .map(|(i, k)| (i, distance(middle(k), at)))
            .min_by(|a, b| a.1.total_cmp(&b.1));
        match nearest {
            // A third place, or a scrap of the first, joins the nearest.
            Some((i, away)) if away < APART || kept.len() == 2 || group.len() < 3 => {
                kept[i].extend(group);
            }
            _ => kept.push(group),
        }
    }
    kept
}

fn middle(group: &[Pressed]) -> [f32; 2] {
    let n = group.len().max(1) as f32;
    let sum = group
        .iter()
        .fold([0.; 2], |s, p| [s[0] + p.at[0], s[1] + p.at[1]]);
    [sum[0] / n, sum[1] / n]
}

/// Where to pin the sign on a stretch of front, and which way it points.
pub fn pin(group: &[Pressed]) -> ([f32; 2], [f32; 2]) {
    let middle = middle(group);
    let anchor = group
        .iter()
        .min_by(|a, b| distance(a.at, middle).total_cmp(&distance(b.at, middle)))
        .map_or(middle, |p| p.at);
    // The front near the pin says which way better than the whole of it,
    // which may wrap right round a bulge.
    let near = group.iter().filter(|p| distance(p.at, anchor) < 24.);
    let sum = near.fold([0.; 2], |s, p| [s[0] + p.inward[0], s[1] + p.inward[1]]);
    (anchor, unit(sum))
}

/// Whether any land of ours lies within `radius` of `at`.
fn touches_us(world: &World, at: [f32; 2], radius: f32) -> bool {
    let map = world.map();
    let owner = world.owner();
    let reach = radius as i32;
    let (cx, cy) = (at[0] as i32, at[1] as i32);
    (-reach..=reach).any(|dy| {
        let y = cy + dy;
        (-reach..=reach).any(|dx| {
            let x = cx + dx;
            dx * dx + dy * dy <= reach * reach
                && (0..map.width as i32).contains(&x)
                && (0..map.height as i32).contains(&y)
                && owner[(y * map.width as i32 + x) as usize] == PLAYER
        })
    })
}

/// Strikes of others that will hit our land, soonest first.
fn incoming(world: &World) -> Vec<Incoming> {
    let mut found = Vec::new();
    for s in world.strikes() {
        if s.owner == PLAYER {
            continue;
        }
        let carrier = s.kind == StrikeKind::Mirv && s.radius == 0;
        let radius = if carrier {
            if s.victim != Some(PLAYER) {
                continue;
            }
            let land = world.nation(PLAYER).map_or(0, |n| n.land) as f32;
            (land * MIRV_COVER / std::f32::consts::PI)
                .sqrt()
                .max(NUKE_RADIUS as f32)
        } else {
            s.radius as f32
        };
        if !carrier && !touches_us(world, s.target, radius) {
            continue;
        }
        let threatened = world
            .buildings()
            .iter()
            .filter(|b| b.owner == PLAYER)
            .map(|b| cell_position(world, b.cell))
            .filter(|&p| distance(p, s.target) <= radius)
            .collect();
        found.push(Incoming {
            id: s.id,
            by: s.owner,
            kind: s.kind,
            origin: s.origin,
            target: s.target,
            radius,
            launched: s.launched,
            arrives: s.arrives,
            chance: world.stop_chance(s.owner, s.kind, s.cell),
            carrier,
            threatened,
        });
    }
    found.sort_by_key(|i| (i.arrives, i.id));
    found
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::game::{Difficulty, Session};
    use salient_sim::{
        Command,
        map::{MapConfig, Setting},
    };

    fn line(x: f32, y: std::ops::Range<i32>) -> Vec<Pressed> {
        y.step_by(3)
            .map(|y| Pressed {
                at: [x, y as f32],
                inward: [1., 0.],
            })
            .collect()
    }

    /// A match run until we have neighbours.
    fn crowded() -> Session {
        let mut s = Session::new(
            &MapConfig {
                width: 640,
                height: 400,
                seed: 1,
                setting: Setting::Taiga,
                nations: 22,
            },
            Difficulty::Normal,
        );
        s.order(Command::Begin).expect("begin");
        for _ in 0..900 {
            s.step();
        }
        s
    }

    fn holder(world: &World, p: [f32; 2]) -> NationId {
        let map = world.map();
        let x = (p[0].max(0.) as u32).min(map.width - 1);
        let y = (p[1].max(0.) as u32).min(map.height - 1);
        world.owner()[(y * map.width + x) as usize]
    }

    #[test]
    fn an_invasion_is_signed_on_our_shared_border_pointing_in() {
        let mut s = crowded();
        crate::script::invade(&mut s, 1).expect("a neighbour");
        let found = s.danger.invasions.first().expect("a sign");
        let near = |nation| {
            (-4..=4).any(|dy| {
                (-4..=4).any(|dx| {
                    let p = [found.anchor[0] + dx as f32, found.anchor[1] + dy as f32];
                    holder(&s.world, p) == nation
                })
            })
        };
        assert!(near(PLAYER) && near(found.nation), "on the border");
        // Over the whole stretch, ahead is ours and behind is theirs.
        let count = |way: f32, nation| {
            found
                .border
                .iter()
                .filter(|p| {
                    let at = [0, 1].map(|k| p.at[k] + p.inward[k] * 1.5 * way);
                    holder(&s.world, at) == nation
                })
                .count()
        };
        assert!(count(1., PLAYER) * 2 > found.border.len());
        assert!(count(-1., found.nation) * 2 > found.border.len());
    }

    #[test]
    fn a_sign_takes_the_visible_part_of_a_front_and_stays_there() {
        let mut front = Invasion::at([100., 100.]);
        front.border = line(100., 40..200);
        // Only the top of the front is on screen.
        let top = |limit: f32| move |p: [f32; 2]| p[1] < limit;
        let (spot, at) = front.spot(top(70.), top(80.)).expect("in view");
        assert!(at[1] < 70. && at[1] > 60., "nearest the anchor: {at:?}");
        front.spot.set(Some(spot));
        // Panning a little back and forth leaves it where it is, though the
        // anchor comes into view.
        for limit in [150., 68., 120.] {
            let held = front.spot(top(limit), top(limit + 10.)).expect("in view");
            assert_eq!(held.1, at, "at {limit}");
        }
        let gone = front.spot(top(50.), top(60.)).expect("still in view");
        assert!(gone.1[1] < 50.);
        assert!(front.spot(top(0.), top(0.)).is_none());
    }

    #[test]
    fn an_anchor_holds_while_the_front_moves() {
        let mut s = crowded();
        crate::script::invade(&mut s, 1).expect("a neighbour");
        let (mut ticks, mut steady) = (0, 0);
        for _ in 0..400 {
            let before = s.danger.invasions.clone();
            s.step();
            for now in &s.danger.invasions {
                let moved = before
                    .iter()
                    .filter(|w| w.nation == now.nation)
                    .map(|w| distance(w.anchor, now.anchor))
                    .fold(f32::INFINITY, f32::min);
                // A sign with nothing near it before is a front somewhere new.
                if moved >= APART {
                    continue;
                }
                assert!(moved < 12., "jumped {moved} cells");
                ticks += 1;
                steady += u32::from(moved == 0.);
            }
        }
        assert!(ticks > 100, "the war was over in {ticks} ticks");
        assert!(steady * 2 > ticks, "still in {steady} of {ticks} ticks");
    }

    #[test]
    fn a_strike_next_door_counts_if_its_blast_reaches_us() {
        let s = crowded();
        let us = s.world.nation(PLAYER).expect("alive").centre;
        let width = s.world.map().width;
        // Walk east from our heart to the last cell of ours, then just over.
        let mut edge = us;
        while holder(&s.world, [edge[0] + 1., edge[1]]) == PLAYER {
            edge[0] += 1.;
        }
        assert!(edge[0] < width as f32 - 40.);
        assert!(touches_us(&s.world, [edge[0] + 3., edge[1]], 5.));
        assert!(!touches_us(&s.world, [edge[0] + 300., edge[1]], 5.));
    }

    #[test]
    fn one_front_has_one_sign_and_far_apart_ones_have_two() {
        let mut one = line(100., 100..160);
        assert_eq!(stretches(&one).len(), 1);
        let (anchor, push) = pin(&one);
        assert_eq!(anchor[0], 100.);
        assert!((anchor[1] - 128.).abs() < 6., "{anchor:?}");
        assert_eq!(push, [1., 0.]);
        // A gap too wide to join but still the same part of the border.
        one.extend(line(100., 190..210));
        assert_eq!(stretches(&one).len(), 1);
        one.extend(line(400., 100..130));
        one.extend(line(700., 100..130));
        assert_eq!(stretches(&one).len(), 2, "never more than two");
    }
}
