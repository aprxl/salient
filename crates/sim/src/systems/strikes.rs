//! Missiles, nukes and MIRVs (design section 7), and the fading of the
//! wasteland they leave.

use std::cmp::Reverse;

use crate::balance::*;
use crate::command::Refusal;
use crate::event::Event;
use crate::state::{NationId, Waste, World};

use super::buildings::{Building, BuildingId, BuildingKind};
use super::units::disc;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StrikeKind {
    /// Small blast, leaves wasteland.
    Missile,
    /// Large blast, leaves nuclear wasteland. Needs a silo cluster.
    Nuke,
    /// Splits over a whole nation. Needs a silo cluster and a great hoard.
    Mirv,
}

/// Something in the air.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Strike {
    pub id: u32,
    pub kind: StrikeKind,
    pub owner: NationId,
    /// Who held the target when it was launched.
    pub victim: Option<NationId>,
    pub origin: [f32; 2],
    pub target: [f32; 2],
    pub cell: u32,
    /// Tick it left and tick it lands.
    pub launched: u64,
    pub arrives: u64,
    /// Blast radius in cells; 0 for a MIRV that has yet to split.
    pub radius: u32,
}

impl Strike {
    /// How far along its flight it is, 0 to 1, for drawing the arc.
    pub fn progress(&self, tick: u64) -> f32 {
        let whole = (self.arrives - self.launched).max(1) as f32;
        (tick.saturating_sub(self.launched) as f32 / whole).min(1.0)
    }

    /// Where it is over the ground.
    pub fn position(&self, tick: u64) -> [f32; 2] {
        let t = self.progress(tick);
        [
            self.origin[0] + (self.target[0] - self.origin[0]) * t,
            self.origin[1] + (self.target[1] - self.origin[1]) * t,
        ]
    }

    /// Height of the arc, 0 at both ends and 1 at the top.
    pub fn height(&self, tick: u64) -> f32 {
        let t = self.progress(tick);
        4.0 * t * (1.0 - t)
    }
}

/// The ground one Flak Tower watches.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FlakArea {
    pub tower: BuildingId,
    pub cell: u32,
    pub center: [f32; 2],
    pub radius: f32,
    pub level: u32,
}

/// What a strike would cost and do, for the interface and AI.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct StrikeQuote {
    pub kind: StrikeKind,
    pub price: f64,
    /// Longest reach of any silo able to fire this kind, in cells.
    pub range: f32,
    /// Reload after firing, in seconds.
    pub reload: f32,
    /// Silos able to fire this kind, and how many of them are loaded.
    pub silos: u32,
    pub ready: u32,
    /// Seconds until the first is loaded; 0 if one is.
    pub ready_in: f32,
    pub radius: u32,
    // The rest describe the target cell, and are zero without one.
    pub flight: f32,
    /// Land cells hit (for a MIRV, expected over the whole nation).
    pub cells: u32,
    pub troops_killed: f32,
    pub buildings: u32,
    /// An ally that would be attacked, making the launcher a traitor.
    pub betrays: Option<NationId>,
    /// Chance that a Flak Tower bursts it in the air, 0 to 1.
    pub stop_chance: f32,
}

fn flak_chance(kind: StrikeKind, level: u32) -> f32 {
    let step = level.clamp(1, 3) as usize - 1;
    match kind {
        StrikeKind::Missile => FLAK_MISSILE[step],
        StrikeKind::Nuke => FLAK_NUKE[step],
        StrikeKind::Mirv => 0.0,
    }
}

fn radius(kind: StrikeKind) -> u32 {
    match kind {
        StrikeKind::Missile => MISSILE_RADIUS,
        StrikeKind::Nuke => NUKE_RADIUS,
        StrikeKind::Mirv => WARHEAD_RADIUS,
    }
}

fn lethality(kind: StrikeKind) -> f32 {
    match kind {
        StrikeKind::Missile => MISSILE_LETHALITY,
        StrikeKind::Nuke | StrikeKind::Mirv => NUKE_LETHALITY,
    }
}

fn flight_ticks(kind: StrikeKind, distance: f32) -> u64 {
    let speed = match kind {
        StrikeKind::Missile => MISSILE_SPEED,
        StrikeKind::Nuke => NUKE_SPEED,
        StrikeKind::Mirv => MIRV_SPEED,
    };
    let seconds = (distance / speed).max(MIN_FLIGHT_SECONDS);
    (seconds * TICKS_PER_SECOND as f32).ceil() as u64
}

fn reload_seconds(kind: StrikeKind) -> u64 {
    match kind {
        StrikeKind::Missile => MISSILE_RELOAD,
        StrikeKind::Nuke => NUKE_RELOAD,
        StrikeKind::Mirv => MIRV_RELOAD,
    }
}

/// The nation's working silo `silo` sends another `kind` after this many
/// seconds: sooner with others standing close. A MIRV is not hurried.
fn reload_beside(world: &World, silo: &Building, kind: StrikeKind) -> f32 {
    let base = reload_seconds(kind) as f32;
    if kind == StrikeKind::Mirv {
        return base;
    }
    let near = CLUSTER_RADIUS * CLUSTER_RADIUS;
    let others = world
        .silos(silo.owner, StrikeKind::Missile)
        .filter(|o| o.id != silo.id && world.distance2(o.cell, silo.cell) <= near)
        .take(SILO_GROUP_MOST)
        .count();
    base / (1.0 + SILO_GROUP_BONUS * others as f32)
}

fn silo_range(silo: &Building) -> f32 {
    SILO_RANGE + SILO_RANGE_PER_LEVEL * silo.level.saturating_sub(1) as f32
}

impl World {
    /// Everything in the air.
    pub fn strikes(&self) -> &[Strike] {
        &self.strikes
    }

    /// Seconds silo `id` would reload for after firing `kind` now; `None` if
    /// it is no silo that can.
    pub fn silo_reload(&self, id: BuildingId, kind: StrikeKind) -> Option<f32> {
        let silo = self.building(id)?;
        self.silos(silo.owner, kind)
            .any(|s| s.id == id)
            .then(|| reload_beside(self, silo, kind))
    }

    pub fn strike_price(&self, nation: NationId, kind: StrikeKind) -> f64 {
        match kind {
            StrikeKind::Missile => MISSILE_PRICE,
            StrikeKind::Nuke => NUKE_PRICE,
            StrikeKind::Mirv => {
                let storage = self.nation(nation).map_or(0.0, |n| n.storage());
                MIRV_FLOOR.max((storage * MIRV_SHARE).floor())
            }
        }
    }

    fn silos(&self, nation: NationId, kind: StrikeKind) -> impl Iterator<Item = &Building> {
        self.buildings.iter().filter(move |b| {
            b.owner == nation
                && b.kind == BuildingKind::Silo
                && b.active()
                && (kind == StrikeKind::Missile || b.clustered)
        })
    }

    fn point(&self, cell: u32) -> [f32; 2] {
        let width = self.map.width;
        [(cell % width) as f32 + 0.5, (cell / width) as f32 + 0.5]
    }

    fn reach(&self, silo: &Building, kind: StrikeKind, cell: u32) -> bool {
        kind == StrikeKind::Mirv
            || (self.distance2(silo.cell, cell) as f32).sqrt() <= silo_range(silo)
    }

    /// The nearest loaded silo that reaches.
    fn launcher(&self, nation: NationId, kind: StrikeKind, cell: u32) -> Option<&Building> {
        self.silos(nation, kind)
            .filter(|s| s.reload_until <= self.tick && self.reach(s, kind, cell))
            .min_by_key(|s| (self.distance2(s.cell, cell), s.id))
    }

    /// Allies with ground the strike would hit.
    fn allies_hit(&self, nation: NationId, kind: StrikeKind, cell: u32) -> Vec<NationId> {
        let mut allies = Vec::new();
        let cells = if kind == StrikeKind::Mirv {
            vec![cell]
        } else {
            disc(self, cell, i64::from(radius(kind)))
        };
        for c in cells {
            let owner = self.grid.owner[c as usize];
            if owner != 0 && self.allied(nation, owner) && !allies.contains(&owner) {
                allies.push(owner);
            }
        }
        allies
    }

    pub(crate) fn check_strike(
        &self,
        nation: NationId,
        kind: StrikeKind,
        cell: u32,
    ) -> Result<(), Refusal> {
        if cell as usize >= self.map.terrain.len() {
            return Err(Refusal::NoTarget);
        }
        if kind == StrikeKind::Mirv {
            let owner = self.grid.owner[cell as usize];
            if owner == 0 || owner == nation {
                return Err(Refusal::NoTarget);
            }
        }
        if self.silos(nation, kind).next().is_none() {
            let any = self.silos(nation, StrikeKind::Missile).next().is_some();
            return Err(if any {
                Refusal::NoCluster
            } else {
                Refusal::NoSilo
            });
        }
        if !self.silos(nation, kind).any(|s| self.reach(s, kind, cell)) {
            return Err(Refusal::OutOfRange);
        }
        if self.launcher(nation, kind, cell).is_none() {
            return Err(Refusal::SilosReloading);
        }
        Ok(())
    }

    /// The towers of a nation; together their circles are what it covers.
    pub fn flak_area(&self, nation: NationId) -> Vec<FlakArea> {
        self.buildings
            .iter()
            .filter(|b| b.owner == nation && b.kind == BuildingKind::FlakTower && b.active())
            .map(|b| FlakArea {
                tower: b.id,
                cell: b.cell,
                center: self.point(b.cell),
                radius: FLAK_RADIUS as f32,
                level: b.level,
            })
            .collect()
    }

    /// The chance that a strike by `attacker` on `cell` would be stopped.
    pub fn stop_chance(&self, attacker: NationId, kind: StrikeKind, cell: u32) -> f32 {
        if cell as usize >= self.map.terrain.len() {
            return 0.0;
        }
        // Striking an ally's ground ends the alliance, and its cover with it.
        let betrayed = self.allies_hit(attacker, kind, cell);
        self.best_flak(attacker, kind, cell, &betrayed)
            .map_or(0.0, |(chance, ..)| chance)
    }

    /// The best tower to engage such a strike: its chance, id and owner. A
    /// tower engages one whose blast would touch its owner's ground within its
    /// reach. The chances of several neither add nor combine.
    fn best_flak(
        &self,
        attacker: NationId,
        kind: StrikeKind,
        cell: u32,
        betrayed: &[NationId],
    ) -> Option<(f32, BuildingId, NationId)> {
        if kind == StrikeKind::Mirv {
            return None;
        }
        let blast = disc(self, cell, i64::from(radius(kind)));
        let reach = FLAK_RADIUS * FLAK_RADIUS;
        let mut best: Option<(f32, BuildingId, NationId)> = None;
        for t in &self.buildings {
            if t.kind != BuildingKind::FlakTower
                || !t.active()
                || t.owner == attacker
                || self.allied(attacker, t.owner) && !betrayed.contains(&t.owner)
            {
                continue;
            }
            let chance = flak_chance(kind, t.level);
            if chance <= best.map_or(0.0, |b| b.0) {
                continue;
            }
            let threatened = blast.iter().any(|&c| {
                self.grid.owner[c as usize] == t.owner && self.distance2(t.cell, c) <= reach
            });
            if threatened {
                best = Some((chance, t.id, t.owner));
            }
        }
        best
    }

    /// Price, reach, readiness and expected effect of a strike. Whether it may
    /// be launched now is what [`crate::check`] says.
    pub fn strike_quote(
        &self,
        nation: NationId,
        kind: StrikeKind,
        cell: Option<u32>,
    ) -> StrikeQuote {
        let second = TICKS_PER_SECOND as f32;
        let mut quote = StrikeQuote {
            kind,
            price: self.strike_price(nation, kind),
            range: 0.0,
            reload: reload_seconds(kind) as f32,
            silos: 0,
            ready: 0,
            ready_in: 0.0,
            radius: radius(kind),
            flight: 0.0,
            cells: 0,
            troops_killed: 0.0,
            buildings: 0,
            betrays: None,
            stop_chance: 0.0,
        };
        // Of the silo that would fire, or else of the best there is.
        let cell_on_map = cell.filter(|&c| (c as usize) < self.map.terrain.len());
        if let Some(silo) = cell_on_map.and_then(|c| self.launcher(nation, kind, c)) {
            quote.reload = reload_beside(self, silo, kind);
        } else if let Some(best) = self
            .silos(nation, kind)
            .map(|s| reload_beside(self, s, kind))
            .min_by(f32::total_cmp)
        {
            quote.reload = best;
        }
        let mut soonest = u64::MAX;
        for silo in self.silos(nation, kind) {
            quote.silos += 1;
            quote.ready += u32::from(silo.reload_until <= self.tick);
            quote.range = quote.range.max(if kind == StrikeKind::Mirv {
                f32::INFINITY
            } else {
                silo_range(silo)
            });
            soonest = soonest.min(silo.reload_until.saturating_sub(self.tick));
        }
        if quote.silos > 0 {
            quote.ready_in = soonest as f32 / second;
        }
        let Some(cell) = cell.filter(|&c| (c as usize) < self.map.terrain.len()) else {
            return quote;
        };
        if let Some(silo) = self
            .silos(nation, kind)
            .min_by_key(|s| (self.distance2(s.cell, cell), s.id))
        {
            let distance = (self.distance2(silo.cell, cell) as f32).sqrt();
            quote.flight = flight_ticks(kind, distance) as f32 / second;
        }
        quote.betrays = self.allies_hit(nation, kind, cell).first().copied();
        quote.stop_chance = self.stop_chance(nation, kind, cell);
        if kind == StrikeKind::Mirv {
            let victim = self.grid.owner[cell as usize];
            if let Some(v) = self.nation(victim).filter(|_| victim != nation) {
                quote.cells = (v.land as f32 * MIRV_COVER) as u32;
                quote.troops_killed = v.troops * (MIRV_COVER * lethality(kind)).min(1.0);
                quote.buildings = (self.buildings.iter().filter(|b| b.owner == victim).count()
                    as f32
                    * MIRV_COVER) as u32;
            }
            return quote;
        }
        for c in disc(self, cell, i64::from(radius(kind))) {
            let owner = self.grid.owner[c as usize];
            quote.cells += 1;
            if let Some(n) = self.nation(owner) {
                quote.troops_killed += n.troops / n.land.max(1) as f32 * lethality(kind);
            }
            quote.buildings += u32::from(self.grid.structure[c as usize] != 0);
        }
        quote
    }

    /// Schedules wasteland to heal.
    pub(crate) fn schedule_fade(&mut self, cell: u32, waste: Waste) {
        let base = match waste {
            Waste::None => return,
            Waste::Wasteland => WASTE_FADE_TICKS,
            Waste::Nuclear => NUCLEAR_FADE_TICKS,
        };
        // Ragged, and never all on one tick.
        let jitter = u64::from(cell).wrapping_mul(0x9E37_79B9) % FADE_SPREAD_TICKS;
        let until = self.tick + base + jitter;
        self.waste_until[cell as usize] = until;
        self.fading.push(Reverse((until, cell)));
    }
}

pub(crate) fn launch(world: &mut World, nation: NationId, kind: StrikeKind, cell: u32) {
    let Some(silo) = world.launcher(nation, kind, cell).copied() else {
        return;
    };
    let price = world.strike_price(nation, kind);
    for ally in world.allies_hit(nation, kind, cell) {
        super::diplomacy::betray(world, nation, ally);
    }
    world.nations[usize::from(nation) - 1].gold -= price;
    let reload = reload_beside(world, &silo, kind) * TICKS_PER_SECOND as f32;
    let until = world.tick + reload.round() as u64;
    for b in &mut world.buildings {
        // A MIRV spends the whole cluster.
        let spent = b.id == silo.id
            || kind == StrikeKind::Mirv
                && b.owner == nation
                && b.kind == BuildingKind::Silo
                && b.clustered;
        if spent {
            b.reload_until = until;
        }
    }
    let owner = world.grid.owner[cell as usize];
    let victim = (owner != 0 && owner != nation).then_some(owner);
    let distance = (world.distance2(silo.cell, cell) as f32).sqrt();
    let arrives = world.tick + flight_ticks(kind, distance);
    world.next_strike += 1;
    let id = world.next_strike;
    world.strikes.push(Strike {
        id,
        kind,
        owner: nation,
        victim,
        origin: world.point(silo.cell),
        target: world.point(cell),
        cell,
        launched: world.tick,
        arrives,
        radius: if kind == StrikeKind::Mirv {
            0
        } else {
            radius(kind)
        },
    });
    world.events.push(Event::StrikeLaunched {
        id,
        kind,
        by: nation,
        cell,
        against: victim,
        arrives,
    });
}

/// A MIRV comes apart over its target: warheads spread over the nation's land.
fn split(world: &mut World, carrier: &Strike) {
    let Some(victim) = carrier.victim else {
        return;
    };
    let land: Vec<u32> = (0..world.grid.owner.len() as u32)
        .filter(|&c| world.grid.owner[c as usize] == victim)
        .collect();
    if land.is_empty() {
        return;
    }
    let area = std::f32::consts::PI * (WARHEAD_RADIUS * WARHEAD_RADIUS) as f32;
    let wanted = ((land.len() as f32 * MIRV_COVER / area).ceil() as usize)
        .clamp(MIRV_MIN_WARHEADS, MIRV_MAX_WARHEADS);
    let mut chosen: Vec<u32> = Vec::new();
    let mut apart = WARHEAD_RADIUS * 3 / 2;
    while chosen.len() < wanted && apart > 0 {
        for _ in 0..wanted * 8 {
            if chosen.len() == wanted {
                break;
            }
            let c = land[world.rng.range(0, land.len() as u32) as usize];
            if chosen
                .iter()
                .all(|&o| world.distance2(o, c) >= apart * apart)
            {
                chosen.push(c);
            }
        }
        apart /= 2;
    }
    let origin = carrier.target;
    for (n, &cell) in chosen.iter().enumerate() {
        world.next_strike += 1;
        world.strikes.push(Strike {
            id: world.next_strike,
            cell,
            origin,
            target: world.point(cell),
            launched: world.tick,
            arrives: world.tick + WARHEAD_TICKS + n as u64 * WARHEAD_STAGGER_TICKS,
            radius: WARHEAD_RADIUS,
            ..*carrier
        });
    }
    world.events.push(Event::MirvSplit {
        id: carrier.id,
        by: carrier.owner,
        against: victim,
        warheads: chosen.len() as u32,
    });
}

fn blast(world: &mut World, strike: &Strike) {
    let kind = strike.kind;
    let waste = match kind {
        StrikeKind::Missile => Waste::Wasteland,
        StrikeKind::Nuke | StrikeKind::Mirv => Waste::Nuclear,
    };
    // Warheads are aimed at one nation and spare everyone else's ground.
    let only = (kind == StrikeKind::Mirv).then_some(strike.victim.unwrap_or(0));
    let cells = disc(world, strike.cell, i64::from(strike.radius));
    let mut hit = vec![0u32; world.nations.len() + 1];
    let held: Vec<u32> = world.nations.iter().map(|n| n.land).collect();
    let mut total = 0;
    for &c in &cells {
        let i = c as usize;
        let owner = world.grid.owner[i];
        if only.is_some_and(|v| owner != v && owner != 0) {
            continue;
        }
        total += 1;
        hit[usize::from(owner)] += 1;
        // Nuclear ground stays nuclear under a lesser blast.
        let left = if world.grid.waste[i] == Waste::Nuclear {
            Waste::Nuclear
        } else {
            waste
        };
        super::territory::set_cell(world, i, 0, left);
        world.schedule_fade(c, left);
        if owner != 0 {
            world.nations[usize::from(owner) - 1].last_taker = strike.owner;
        }
    }
    let mut killed = 0.0;
    for (id, &cells) in hit.iter().enumerate().skip(1) {
        if cells == 0 {
            continue;
        }
        let share = (cells as f32 / held[id - 1].max(1) as f32 * lethality(kind)).min(1.0);
        let n = &mut world.nations[id - 1];
        n.struck += 1;
        let dead = n.troops * share;
        n.troops -= dead;
        n.baseline = n.baseline.map(|b| b * (1.0 - share));
        killed += dead;
        if id != usize::from(strike.owner) {
            super::diplomacy::note_war(world, strike.owner, id as NationId);
        }
    }
    let at = world.point(strike.cell);
    let inside = |p: [f32; 2]| (p[0] - at[0]).hypot(p[1] - at[1]) <= strike.radius as f32;
    let damage = if kind == StrikeKind::Missile {
        MISSILE_DAMAGE
    } else {
        UNIT_HEALTH
    };
    for unit in &mut world.units {
        if inside(unit.position) {
            unit.health -= damage;
        }
    }
    super::units::bury(world);
    let events = &mut world.events;
    world.boats.retain(|b| {
        if inside(b.position) {
            events.push(Event::BoatLost {
                id: b.id,
                nation: b.owner,
            });
        }
        !inside(b.position)
    });
    world.traders.retain(|t| !inside(t.position));
    world.events.push(Event::StrikeLanded {
        id: strike.id,
        kind,
        by: strike.owner,
        cell: strike.cell,
        cells: total,
        troops_killed: killed,
    });
}

/// The one roll a strike gets, shortly before it would land.
fn intercept(world: &mut World, strike: &Strike) -> bool {
    let Some((chance, tower, owner)) = world.best_flak(strike.owner, strike.kind, strike.cell, &[])
    else {
        return false;
    };
    if world.rng.next_f32() >= chance {
        return false;
    }
    world.events.push(Event::StrikeIntercepted {
        by: strike.owner,
        owner,
        kind: strike.kind,
        position: strike.position(world.tick),
        tower,
    });
    true
}

/// Lands what is due and lets old wasteland heal.
pub(crate) fn update(world: &mut World) {
    let tick = world.tick;
    let mut index = 0;
    while index < world.strikes.len() {
        let strike = world.strikes[index];
        // Warheads are never engaged, though they fly as `Mirv` too.
        if strike.arrives == tick + FLAK_LEAD_TICKS && intercept(world, &strike) {
            world.strikes.remove(index);
            continue;
        }
        if strike.arrives > tick {
            index += 1;
            continue;
        }
        let strike = world.strikes.remove(index);
        if strike.kind == StrikeKind::Mirv && strike.radius == 0 {
            split(world, &strike);
        } else {
            blast(world, &strike);
            super::buildings::refresh(world);
        }
    }
    while let Some(&Reverse((until, cell))) = world.fading.peek() {
        if until > tick {
            break;
        }
        world.fading.pop();
        let i = cell as usize;
        // Stale if it was cleared, or struck again, in the meantime.
        if world.waste_until[i] == until && world.grid.waste[i] != Waste::None {
            super::territory::set_cell(world, i, 0, Waste::None);
        }
    }
}
