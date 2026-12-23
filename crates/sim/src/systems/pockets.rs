//! Pockets (design section 17): land has to be held to be defended. A small
//! patch of a nation's ground with nothing of its own near falls to whoever
//! takes it, whatever the two armies weigh.
//!
//! Which ground makes a pocket is looked over a slice at a time; whether a
//! pocket still stands is judged the moment it is asked.

use std::collections::VecDeque;

use crate::balance::*;
use crate::command::Refusal;
use crate::event::Event;
use crate::state::{NationId, Target, Waste, World};

use super::buildings::BuildingKind;
use super::territory::{neighbours4, set_cell};
use super::units::UnitKind;

/// A patch of one nation's ground that nothing of its own holds.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Pocket {
    pub owner: NationId,
    /// Cells of it still theirs.
    pub cells: u32,
    /// One of them, to name it by.
    pub cell: u32,
    /// How many may fall before the owner's people rally: a nation loses only
    /// so much this way at a time.
    pub open: u32,
    /// One bit per nation whose land touches it.
    pub neighbours: u64,
}

impl Pocket {
    pub fn touches(&self, nation: NationId) -> bool {
        self.neighbours >> nation & 1 == 1
    }
}

/// What seizing a pocket would take.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SeizeEstimate {
    pub cells: u32,
    pub seconds: f32,
    pub troops: f32,
}

/// An order to take one pocket and stop at its edge.
#[derive(Clone, Debug, PartialEq)]
pub struct Seizure {
    pub attacker: NationId,
    pub target: NationId,
    /// The cell the order named.
    pub cell: u32,
    pub started: u64,
    pub captured: u32,
    /// The pocket as it was ordered, sorted: it takes no more than this.
    cells: Vec<u32>,
    neighbours: u64,
}

impl Seizure {
    /// The ground it was ordered to take.
    pub fn ground(&self) -> &[u32] {
        &self.cells
    }
}

#[derive(Clone, Copy)]
struct Patch {
    owner: NationId,
    start: usize,
    end: usize,
    /// Cells of it not yet taken.
    left: u32,
    neighbours: u64,
}

/// The pockets found by one look over the map.
#[derive(Default)]
struct Found {
    /// One more than the index of a cell's patch, 0 for none.
    of: Vec<u32>,
    patches: Vec<Patch>,
    cells: Vec<u32>,
}

impl Found {
    fn new(size: usize) -> Self {
        Self {
            of: vec![0; size],
            ..Self::default()
        }
    }

    fn clear(&mut self) {
        for &c in &self.cells {
            self.of[c as usize] = 0;
        }
        self.cells.clear();
        self.patches.clear();
    }
}

/// The patch being walked.
struct Walk {
    owner: NationId,
    /// Where its cells begin in the list being built.
    start: usize,
    /// Cells theirs now, and cells lately lost that still count to its size.
    now: u32,
    lost: u32,
    was_pocket: bool,
    neighbours: u64,
}

/// Something that holds the ground around it.
#[derive(Clone, Copy)]
struct Source {
    owner: NationId,
    cell: u32,
    reach: u32,
}

pub(crate) struct Pockets {
    found: Found,
    next: Found,
    /// The last look at which a cell was held, walked, or walked as lost.
    held: Vec<u32>,
    seen: Vec<u32>,
    seen_lost: Vec<u32>,
    /// Who last lost each cell, and when.
    lost_by: Vec<NationId>,
    lost_at: Vec<u64>,
    look: u32,
    began: u64,
    sources: Vec<Source>,
    stamped: usize,
    cursor: usize,
    scanning: bool,
    stack: Vec<u32>,
    walk: Option<Walk>,
}

impl Pockets {
    pub fn new(size: usize) -> Self {
        Self {
            found: Found::new(size),
            next: Found::new(size),
            held: vec![0; size],
            seen: vec![0; size],
            seen_lost: vec![0; size],
            lost_by: vec![0; size],
            lost_at: vec![0; size],
            look: 0,
            began: 0,
            sources: Vec::new(),
            stamped: 0,
            cursor: 0,
            scanning: false,
            stack: Vec::new(),
            walk: None,
        }
    }

    pub fn note_loss(&mut self, cell: usize, loser: NationId, tick: u64) {
        self.lost_by[cell] = loser;
        self.lost_at[cell] = tick;
    }
}

/// What a nation has on the ground right now.
pub(crate) struct Watch {
    owner: NationId,
    reach: Vec<(u32, u32)>,
    home: u32,
    tanks: Vec<[f32; 2]>,
    /// Cells with a building or a tank on them: a pocket with one is held.
    stationed: VecDeque<u32>,
}

impl Watch {
    pub(crate) fn new(world: &World, owner: NationId) -> Self {
        let [hx, hy] = world.map.spawns[world.nations[usize::from(owner) - 1].spawn];
        let mine = world.buildings.iter().filter(|b| b.owner == owner);
        let tanks: Vec<[f32; 2]> = world
            .units
            .iter()
            .filter(|u| u.owner == owner && u.kind == UnitKind::Tank)
            .map(|u| u.position)
            .collect();
        let mut stationed: VecDeque<u32> = mine.clone().map(|b| b.cell).collect();
        stationed.extend(tanks.iter().map(|&p| world.cell_of(p)));
        Self {
            owner,
            reach: mine
                .filter(|b| b.active())
                .map(|b| (b.cell, held_reach(b.kind, b.level)))
                .collect(),
            home: hy * world.map.width + hx,
            tanks,
            stationed,
        }
    }

    /// Whether the cell is theirs and nothing of theirs holds it.
    fn bare(&self, world: &World, cell: u32) -> bool {
        let i = cell as usize;
        if world.grid.owner[i] != self.owner || world.grid.waste[i] != Waste::None {
            return false;
        }
        let width = world.map.width;
        let at = [(cell % width) as f32 + 0.5, (cell / width) as f32 + 0.5];
        let near = |p: &[f32; 2]| (p[0] - at[0]).hypot(p[1] - at[1]) <= TANK_RADIUS;
        if self.tanks.iter().any(near) {
            return false;
        }
        // Ground cut off from the rest is held by nothing outside it.
        world.grid.cut[i]
            || world.distance2(self.home, cell) > HOMELAND_RADIUS * HOMELAND_RADIUS
                && self
                    .reach
                    .iter()
                    .all(|&(b, r)| world.distance2(b, cell) > r * r)
    }
}

fn held_reach(kind: BuildingKind, level: u32) -> u32 {
    match kind {
        BuildingKind::Outpost => outpost_radius(level),
        _ => HELD_RADIUS,
    }
}

/// Cells `id` may still lose to pockets before it rallies.
fn open(world: &World, id: NationId) -> f32 {
    let n = &world.nations[usize::from(id) - 1];
    (POCKET_SHARE * (n.land as f32 + n.pocket_bled) - n.pocket_bled).max(0.0)
}

/// The patch at `cell`, if it still stands as a pocket.
fn standing(world: &World, cell: u32) -> Option<(&Patch, Watch)> {
    let patch = patch_at(world, cell)?;
    let watch = Watch::new(world, patch.owner);
    stands(world, patch, cell, &watch).then_some((patch, watch))
}

fn patch_at(world: &World, cell: u32) -> Option<&Patch> {
    let found = &world.pockets.found;
    let id = *found.of.get(cell as usize)?;
    found.patches.get((id as usize).checked_sub(1)?)
}

fn stands(world: &World, patch: &Patch, cell: u32, watch: &Watch) -> bool {
    let of = &world.pockets.found.of;
    let id = of[cell as usize];
    watch.bare(world, cell)
        && !watch.stationed.iter().any(|&c| of[c as usize] == id)
        && !attacking_from(world, patch.owner, patch.neighbours)
        && open(world, patch.owner) >= 1.0
}

/// Whether `owner` is itself on the attack across a pocket with these
/// neighbours.
fn attacking_from(world: &World, owner: NationId, neighbours: u64) -> bool {
    world.attacks.iter().any(|a| {
        a.attacker == owner && matches!(a.target, Target::Nation(t) if neighbours >> t & 1 == 1)
    })
}

fn touching(world: &World, cell: u32, nation: NationId) -> bool {
    let (width, height) = (world.map.width as usize, world.map.height as usize);
    let mut touches = false;
    neighbours4(width, height, cell as usize, |n| {
        touches |= world.grid.owner[n] == nation;
    });
    touches
}

impl World {
    /// The pocket the ground at `cell` belongs to, if it is one now.
    pub fn pocket_at(&self, cell: u32) -> Option<Pocket> {
        let (patch, _) = standing(self, cell)?;
        Some(Pocket {
            owner: patch.owner,
            cells: patch.left,
            cell,
            open: open(self, patch.owner) as u32,
            neighbours: patch.neighbours,
        })
    }

    /// Every pocket there is.
    pub fn pockets(&self) -> Vec<Pocket> {
        let found = &self.pockets.found;
        // What each nation has on the ground, gathered once.
        let mut watches: Vec<Option<Watch>> = Vec::new();
        watches.resize_with(self.nations.len() + 1, || None);
        let mut pockets = Vec::new();
        for p in &found.patches {
            let cells = &found.cells[p.start..p.end];
            let Some(&cell) = cells.iter().find(|&&c| {
                self.grid.owner[c as usize] == p.owner && self.grid.waste[c as usize] == Waste::None
            }) else {
                continue;
            };
            let watch =
                watches[usize::from(p.owner)].get_or_insert_with(|| Watch::new(self, p.owner));
            if stands(self, p, cell, watch) {
                pockets.push(Pocket {
                    owner: p.owner,
                    cells: p.left,
                    cell,
                    open: open(self, p.owner) as u32,
                    neighbours: p.neighbours,
                });
            }
        }
        pockets
    }

    /// The cells of the pocket at `cell`, as last looked over: some may have
    /// fallen since. Empty if it is none.
    pub fn pocket_cells(&self, cell: u32) -> &[u32] {
        match standing(self, cell) {
            Some((p, _)) => &self.pockets.found.cells[p.start..p.end],
            None => &[],
        }
    }

    /// What `nation` would spend seizing the pocket at `cell`.
    pub fn seize_estimate(&self, nation: NationId, cell: u32) -> Option<SeizeEstimate> {
        let pocket = self.pocket_at(cell)?;
        let front = self
            .pocket_cells(cell)
            .iter()
            .filter(|&&c| self.grid.owner[c as usize] == pocket.owner && touching(self, c, nation))
            .count();
        let cells = pocket.cells.min(pocket.open);
        (front > 0).then(|| SeizeEstimate {
            cells,
            // The front shortens as a pocket is eaten: about half as long again.
            seconds: (1.6 * cells as f32 / (front as f32 * POCKET_SPEED)).max(1.0),
            troops: cells as f32 * POCKET_COST,
        })
    }

    /// Orders to seize that are under way.
    pub fn seizures(&self) -> &[Seizure] {
        &self.seizures
    }

    pub(crate) fn check_seize(&self, nation: NationId, cell: u32) -> Result<(), Refusal> {
        let owner = *self
            .grid
            .owner
            .get(cell as usize)
            .ok_or(Refusal::NoSuchTarget)?;
        if owner == nation {
            return Err(Refusal::OwnNation);
        }
        let pocket = self.pocket_at(cell).ok_or(Refusal::NotAPocket)?;
        if !pocket.touches(nation)
            || !self
                .pocket_cells(cell)
                .iter()
                .any(|&c| self.grid.owner[c as usize] == owner && touching(self, c, nation))
        {
            return Err(Refusal::PocketOutOfReach);
        }
        let under_way = |s: &Seizure| s.attacker == nation && s.cells.binary_search(&cell).is_ok();
        if self.seizures.iter().any(under_way) {
            return Err(Refusal::AlreadyAttacking);
        }
        Ok(())
    }
}

pub(crate) fn seize(world: &mut World, nation: NationId, cell: u32) {
    let Some((patch, _)) = standing(world, cell) else {
        return;
    };
    let (target, neighbours) = (patch.owner, patch.neighbours);
    let mut cells = world.pockets.found.cells[patch.start..patch.end].to_vec();
    cells.sort_unstable();
    if world.allied(nation, target) {
        super::diplomacy::betray(world, nation, target);
    }
    world.seizures.push(Seizure {
        attacker: nation,
        target,
        cell,
        started: world.tick,
        captured: 0,
        cells,
        neighbours,
    });
    world.events.push(Event::WarStarted {
        attacker: nation,
        defender: target,
    });
    super::diplomacy::note_war(world, nation, target);
}

/// Who pays for ground taken on pocket terms.
#[derive(Clone, Copy)]
pub(crate) enum Payer {
    Nation,
    Landing(usize),
}

/// One tick of `x` taking `candidates`, which are pocket ground of `y` on its
/// border. Returns the cells taken.
fn take_bare(world: &mut World, x: NationId, y: NationId, candidates: &[u32], by: Payer) -> u32 {
    let (width, height) = (world.map.width as usize, world.map.height as usize);
    // As on any front, inlets fill before headlands.
    let weights: Vec<f32> = candidates
        .iter()
        .map(|&c| {
            let (cx, cy) = (c as usize % width, c as usize / width);
            let mut held = 0;
            for ny in cy.saturating_sub(1)..=(cy + 1).min(height - 1) {
                for nx in cx.saturating_sub(1)..=(cx + 1).min(width - 1) {
                    held += usize::from(world.grid.owner[ny * width + nx] == x);
                }
            }
            NEIGHBOUR_WEIGHT[held.min(8)]
        })
        .collect();
    let mean = weights.iter().sum::<f32>() / weights.len().max(1) as f32;
    let mut taken = 0;
    for (&cell, weight) in candidates.iter().zip(weights) {
        let i = cell as usize;
        let terrain = world.map.terrain[i];
        let chance = weight / mean * DT * POCKET_SPEED * terrain_speed(terrain);
        if world.rng.next_f32() >= chance {
            continue;
        }
        if open(world, y) < 1.0 {
            break;
        }
        let price = POCKET_COST * terrain_loss(terrain);
        match by {
            Payer::Nation => world.nations[usize::from(x) - 1].bleed(price),
            Payer::Landing(l) => {
                let force = &mut world.landings[l];
                force.troops = (force.troops - price).max(0.0);
            }
        }
        world.nations[usize::from(y) - 1].pocket_bled += 1.0;
        let found = &mut world.pockets.found;
        if let Some(patch) = (found.of[i] as usize)
            .checked_sub(1)
            .and_then(|p| found.patches.get_mut(p))
        {
            patch.left = patch.left.saturating_sub(1);
        }
        set_cell(world, i, x, Waste::None);
        if let Payer::Landing(l) = by {
            super::landing::tag(world, i, l);
        }
        taken += 1;
    }
    taken
}

/// A front of `x` on `y` takes the pockets it touches at pocket terms: they
/// leave the candidates gathered in `world.work`, and some fall.
pub(crate) fn overrun(world: &mut World, x: NationId, y: NationId, by: Payer) -> u32 {
    if !has_pockets(world, y) {
        return 0;
    }
    let bare = bare_among(world, y, world.work.cells.iter().map(|c| c.0));
    if bare.is_empty() {
        return 0;
    }
    // Sorted, to be looked up.
    let mut sorted = bare.clone();
    sorted.sort_unstable();
    world
        .work
        .cells
        .retain(|c| sorted.binary_search(&c.0).is_err());
    take_bare(world, x, y, &bare, by)
}

pub(crate) fn has_pockets(world: &World, y: NationId) -> bool {
    open(world, y) >= 1.0 && world.pockets.found.patches.iter().any(|p| p.owner == y)
}

/// Which of `cells` lie in a standing pocket of `y`.
pub(crate) fn bare_among(world: &World, y: NationId, cells: impl Iterator<Item = u32>) -> Vec<u32> {
    if !has_pockets(world, y) {
        return Vec::new();
    }
    let found = &world.pockets.found;
    let watch = Watch::new(world, y);
    let mut held: Vec<u32> = watch
        .stationed
        .iter()
        .map(|&c| found.of[c as usize])
        .collect();
    for (n, p) in found.patches.iter().enumerate() {
        if p.owner == y && attacking_from(world, y, p.neighbours) {
            held.push(n as u32 + 1);
        }
    }
    cells
        .filter(|&c| {
            let id = found.of[c as usize];
            let patch = (id as usize).checked_sub(1).map(|p| &found.patches[p]);
            patch.is_some_and(|p| p.owner == y) && !held.contains(&id) && watch.bare(world, c)
        })
        .collect()
}

/// One tick of every order to seize.
fn press(world: &mut World) {
    let mut at = 0;
    while at < world.seizures.len() {
        let order = &world.seizures[at];
        let (x, y) = (order.attacker, order.target);
        let alive = |id: NationId| world.nations[usize::from(id) - 1].alive;
        let watch = Watch::new(world, y);
        let held = !alive(x)
            || !alive(y)
            || attacking_from(world, y, order.neighbours)
            || watch
                .stationed
                .iter()
                .any(|c| order.cells.binary_search(c).is_ok());
        let candidates: Vec<u32> = if held {
            Vec::new()
        } else {
            order
                .cells
                .iter()
                .copied()
                .filter(|&c| watch.bare(world, c) && touching(world, c, x))
                .collect()
        };
        if candidates.is_empty() || open(world, y) < 1.0 {
            let done = world.seizures.remove(at);
            world.events.push(Event::SeizeEnded {
                attacker: x,
                target: y,
                cell: done.cell,
                cells: done.captured,
            });
            continue;
        }
        super::diplomacy::note_war(world, x, y);
        let taken = take_bare(world, x, y, &candidates, Payer::Nation);
        world.seizures[at].captured += taken;
        at += 1;
    }
}

/// One tick: the seizures, the owners' rallying, and a slice of the next look
/// over the map.
pub(crate) fn update(world: &mut World) {
    press(world);
    for n in &mut world.nations {
        if n.pocket_bled > 0.0 {
            let back = POCKET_SHARE * (n.land as f32 + n.pocket_bled) / POCKET_RALLY_TICKS as f32;
            n.pocket_bled = (n.pocket_bled - back.max(0.01)).max(0.0);
        }
    }
    if !world.pockets.scanning {
        if world.tick < world.pockets.began + POCKET_LOOK_TICKS && world.pockets.look > 0 {
            return;
        }
        begin(world);
    }
    if world.pockets.stamped < world.pockets.sources.len() {
        stamp(world);
    } else {
        walk(world);
    }
}

fn begin(world: &mut World) {
    let tick = world.tick;
    let mut sources = std::mem::take(&mut world.pockets.sources);
    sources.clear();
    for b in world.buildings.iter().filter(|b| b.active()) {
        sources.push(Source {
            owner: b.owner,
            cell: b.cell,
            reach: held_reach(b.kind, b.level),
        });
    }
    for u in world.units.iter().filter(|u| u.kind == UnitKind::Tank) {
        sources.push(Source {
            owner: u.owner,
            cell: world.cell_of(u.position),
            reach: TANK_RADIUS as u32,
        });
    }
    for n in world.nations.iter().filter(|n| n.alive) {
        let [x, y] = world.map.spawns[n.spawn];
        sources.push(Source {
            owner: n.id,
            cell: y * world.map.width + x,
            reach: HOMELAND_RADIUS,
        });
    }
    let p = &mut world.pockets;
    p.sources = sources;
    p.stamped = 0;
    p.cursor = 0;
    p.scanning = true;
    p.look += 1;
    p.began = tick;
    p.next.clear();
}

/// Marks what is held, a few sources at a time.
fn stamp(world: &mut World) {
    let (width, height) = (i64::from(world.map.width), i64::from(world.map.height));
    let World { pockets, grid, .. } = world;
    let mut budget = POCKET_STAMP_BUDGET;
    while budget > 0 && pockets.stamped < pockets.sources.len() {
        let s = pockets.sources[pockets.stamped];
        pockets.stamped += 1;
        let (cx, cy) = (i64::from(s.cell) % width, i64::from(s.cell) / width);
        let r = i64::from(s.reach);
        for y in (cy - r).max(0)..=(cy + r).min(height - 1) {
            let half = ((r * r - (y - cy) * (y - cy)) as f32).sqrt() as i64;
            let (from, to) = ((cx - half).max(0), (cx + half).min(width - 1));
            let span = (y * width + from) as usize..=(y * width + to) as usize;
            budget = budget.saturating_sub((to - from + 1) as usize);
            let owners = &grid.owner[span.clone()];
            for (held, &owner) in pockets.held[span].iter_mut().zip(owners) {
                if owner == s.owner {
                    *held = pockets.look;
                }
            }
        }
    }
}

/// Walks the unheld ground, patch by patch, until the slice is used up.
fn walk(world: &mut World) {
    let (width, height) = (world.map.width as usize, world.map.height as usize);
    let tick = world.tick;
    let World {
        pockets: p,
        grid,
        nations,
        ..
    } = world;
    let look = p.look;
    let size = grid.owner.len();
    let bare = |held: &[u32], c: usize| {
        grid.owner[c] != 0 && grid.waste[c] == Waste::None && (held[c] != look || grid.cut[c])
    };
    let lately_lost = |lost_by: &[NationId], lost_at: &[u64], c: usize, by: NationId| {
        lost_by[c] == by && grid.owner[c] != by && tick - lost_at[c] <= POCKET_MEMORY_TICKS
    };
    let mut budget = POCKET_WALK_BUDGET * 8;
    while budget > 0 {
        let Some(mut walk) = p.walk.take() else {
            // Look for the next patch; passing over a cell is cheap.
            if p.cursor == size {
                std::mem::swap(&mut p.found, &mut p.next);
                p.scanning = false;
                return;
            }
            let c = p.cursor;
            p.cursor += 1;
            budget -= 1;
            if bare(&p.held, c) && p.seen[c] != look {
                p.seen[c] = look;
                p.stack.push(c as u32);
                p.walk = Some(Walk {
                    owner: grid.owner[c],
                    start: p.next.cells.len(),
                    now: 0,
                    lost: 0,
                    was_pocket: false,
                    neighbours: 0,
                });
            }
            continue;
        };
        let y = walk.owner;
        let limit = POCKET_SHARE * nations[usize::from(y) - 1].land as f32;
        while budget > 0 {
            let Some(cell) = p.stack.pop() else { break };
            let c = cell as usize;
            budget = budget.saturating_sub(8);
            let mine = grid.owner[c] == y;
            if mine {
                walk.now += 1;
                walk.was_pocket |= p.found.of[c] != 0;
                // Past the limit it is no pocket, so it is not kept.
                if walk.now as f32 <= limit {
                    p.next.cells.push(cell);
                }
            } else {
                walk.lost += 1;
            }
            neighbours4(width, height, c, |n| {
                if grid.owner[n] == y {
                    if bare(&p.held, n) && p.seen[n] != look {
                        p.seen[n] = look;
                        p.stack.push(n as u32);
                    }
                } else {
                    if mine && grid.owner[n] != 0 {
                        walk.neighbours |= 1 << grid.owner[n];
                    }
                    if lately_lost(&p.lost_by, &p.lost_at, n, y) && p.seen_lost[n] != look {
                        p.seen_lost[n] = look;
                        p.stack.push(n as u32);
                    }
                }
            });
        }
        if !p.stack.is_empty() {
            p.walk = Some(walk);
            return;
        }
        // Ground lately lost counts to its size, so that a great empty region
        // cannot be eaten down to pocket after pocket.
        let room = if walk.was_pocket {
            limit
        } else {
            limit * POCKET_ENTER
        };
        if walk.now > 0 && (walk.now + walk.lost) as f32 <= room {
            let id = p.next.patches.len() as u32 + 1;
            for &c in &p.next.cells[walk.start..] {
                p.next.of[c as usize] = id;
            }
            p.next.patches.push(Patch {
                owner: y,
                start: walk.start,
                end: p.next.cells.len(),
                left: walk.now,
                neighbours: walk.neighbours,
            });
        } else {
            p.next.cells.truncate(walk.start);
        }
    }
}
