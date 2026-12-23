//! Tanks and warships (design section 7): bought at a cluster, moved by order,
//! and firing on their own at nations they are fighting or have banned.

use crate::balance::*;
use crate::command::{Command, Refusal, check};
use crate::event::Event;
use crate::state::{NationId, Target, Waste, World};

use super::boats::follow;
use super::buildings::{BuildingId, BuildingKind};
use super::queries::UnitStatus;
use super::trade::TraderKind;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UnitKind {
    Tank,
    Warship,
}

impl UnitKind {
    /// The building whose cluster sells it.
    pub fn yard(self) -> BuildingKind {
        match self {
            Self::Tank => BuildingKind::Outpost,
            Self::Warship => BuildingKind::Port,
        }
    }

    pub fn price(self) -> f64 {
        match self {
            Self::Tank => TANK_PRICE,
            Self::Warship => WARSHIP_PRICE,
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Unit {
    /// Never reused within a match.
    pub id: u32,
    pub kind: UnitKind,
    pub owner: NationId,
    /// Out of [`UNIT_HEALTH`].
    pub health: f32,
    /// Position in continuous cell coordinates.
    pub position: [f32; 2],
    /// Direction of travel in radians, from +x towards +y.
    pub heading: f32,
    /// Waypoints of the current order; empty without one.
    pub path: Vec<[f32; 2]>,
    pub(crate) next: usize,
    /// A destination whose route has not been worked out yet.
    pub(crate) order: Option<u32>,
    pub(crate) ready_at: u64,
    /// Where it last fired and when, for the interface to draw.
    pub last_shot: Option<([f32; 2], u64)>,
    /// The nation a tank has been sent against.
    pub objective: Option<NationId>,
    /// A warship left to patrol its home waters.
    pub patrol: bool,
    /// The building it came from.
    pub home: BuildingId,
    /// The unit it is following, and whose that is.
    pub chasing: Option<u32>,
    pub(crate) quarry: Option<NationId>,
}

impl Unit {
    pub fn moving(&self) -> bool {
        self.order.is_some() || self.next < self.path.len()
    }
}

impl World {
    /// The cell a unit is on its way to.
    fn path_goal(&self, unit: &Unit) -> Option<u32> {
        let end = unit.path.last().filter(|_| unit.next < unit.path.len());
        unit.order.or_else(|| end.map(|&p| self.cell_of(p)))
    }

    /// Every tank and warship.
    pub fn units(&self) -> &[Unit] {
        &self.units
    }

    pub fn unit(&self, id: u32) -> Option<&Unit> {
        self.units.iter().find(|u| u.id == id)
    }

    pub fn unit_count(&self, nation: NationId, kind: UnitKind) -> usize {
        self.units
            .iter()
            .filter(|u| u.owner == nation && u.kind == kind)
            .count()
    }

    pub(crate) fn cell_of(&self, position: [f32; 2]) -> u32 {
        let x = (position[0] as u32).min(self.map.width - 1);
        let y = (position[1] as u32).min(self.map.height - 1);
        y * self.map.width + x
    }

    /// Whether `a`'s units and warships fire on `b` without being told to.
    pub fn hostile(&self, a: NationId, b: NationId) -> bool {
        a != b && b != 0 && !self.allied(a, b) && (self.at_war(a, b) || self.embargoed(a, b))
    }

    pub(crate) fn check_buy(
        &self,
        nation: NationId,
        kind: UnitKind,
        at: BuildingId,
    ) -> Result<(), Refusal> {
        let b = self.building(at).ok_or(Refusal::NoSuchBuilding)?;
        if b.owner != nation {
            return Err(Refusal::NotYourBuilding);
        }
        if b.kind != kind.yard() {
            return Err(Refusal::WrongBuilding);
        }
        let fit = match kind {
            UnitKind::Tank => b.clustered,
            UnitKind::Warship => b.clustered || b.level >= WARSHIP_PORT_LEVEL,
        };
        if !fit || !b.active() {
            return Err(match kind {
                UnitKind::Tank => Refusal::NoCluster,
                UnitKind::Warship => Refusal::PortTooSmall,
            });
        }
        if self.unit_count(nation, kind) >= self.unit_limit(nation, kind) {
            return Err(Refusal::UnitLimit);
        }
        Ok(())
    }

    /// Most of `kind` the nation may have: 5, or 2 warships until three of its
    /// ports stand together.
    pub fn unit_limit(&self, nation: NationId, kind: UnitKind) -> usize {
        if kind == UnitKind::Warship && !self.has_cluster(nation, BuildingKind::Port) {
            WARSHIPS_PER_PORT
        } else {
            UNIT_LIMIT
        }
    }

    /// The nation a tank order would start a war with, so the interface can
    /// ask first.
    pub fn would_start_war(&self, nation: NationId, id: u32, cell: u32) -> Option<NationId> {
        let tank = self
            .unit(id)
            .is_some_and(|u| u.owner == nation && u.kind == UnitKind::Tank);
        let owner = *self.owner().get(cell as usize)?;
        (tank
            && owner != 0
            && owner != nation
            && !self.allied(nation, owner)
            && !self.at_war(nation, owner))
        .then_some(owner)
    }

    /// The nation that ordering a chase of `target` would open a war with.
    pub fn would_chase_start_war(&self, nation: NationId, target: u32) -> Option<NationId> {
        let owner = self.unit(target)?.owner;
        (owner != nation && !self.allied(nation, owner) && !self.at_war(nation, owner))
            .then_some(owner)
    }

    pub(crate) fn check_chase(
        &self,
        nation: NationId,
        id: u32,
        target: u32,
    ) -> Result<(), Refusal> {
        let unit = self
            .unit(id)
            .filter(|u| u.owner == nation)
            .ok_or(Refusal::NoSuchUnit)?;
        let prey = self.unit(target).ok_or(Refusal::NoTarget)?;
        if prey.owner == nation {
            return Err(Refusal::OwnNation);
        }
        if self.allied(nation, prey.owner) {
            return Err(Refusal::AlreadyAllied);
        }
        if !self.within_reach(unit, prey) {
            return Err(Refusal::NotReachable);
        }
        Ok(())
    }

    /// Whether `unit` could ever get to where `prey` is.
    fn within_reach(&self, unit: &Unit, prey: &Unit) -> bool {
        let graph = match unit.kind {
            UnitKind::Tank => &self.land,
            UnitKind::Warship => &self.water,
        };
        unit.kind == prey.kind
            && graph.body(self.cell_of(unit.position)) == graph.body(self.cell_of(prey.position))
    }

    /// Whether a warship may be stationed on this water cell.
    pub fn near_coast(&self, cell: u32) -> bool {
        let (width, height) = (i64::from(self.map.width), i64::from(self.map.height));
        let (cx, cy) = (i64::from(cell) % width, i64::from(cell) / width);
        let r = WARSHIP_COAST_RANGE;
        (-r..=r).any(|dy| {
            (-r..=r).any(|dx| {
                let (x, y) = (cx + dx, cy + dy);
                dx * dx + dy * dy <= r * r
                    && x >= 0
                    && y >= 0
                    && x < width
                    && y < height
                    && !self.map.terrain[(y * width + x) as usize].is_water()
            })
        })
    }

    /// Everything about a move order except finding the route.
    pub(crate) fn check_move(&self, nation: NationId, id: u32, cell: u32) -> Result<(), Refusal> {
        let unit = self
            .unit(id)
            .filter(|u| u.owner == nation)
            .ok_or(Refusal::NoSuchUnit)?;
        let i = cell as usize;
        if i >= self.map.terrain.len() {
            return Err(Refusal::NotReachable);
        }
        let graph = match unit.kind {
            UnitKind::Tank => &self.land,
            UnitKind::Warship => &self.water,
        };
        let here = graph.body(self.cell_of(unit.position));
        if self.map.terrain[i].is_water() != (unit.kind == UnitKind::Warship)
            || graph.body(cell) != here
        {
            return Err(Refusal::NotReachable);
        }
        if unit.kind == UnitKind::Warship && !self.near_coast(cell) {
            return Err(Refusal::TooFarFromCoast);
        }
        Ok(())
    }
}

pub(crate) fn buy(world: &mut World, nation: NationId, kind: UnitKind, at: BuildingId) {
    let Some(yard) = world.building(at).copied() else {
        return;
    };
    let cell = match kind {
        UnitKind::Tank => Some(yard.cell),
        UnitKind::Warship => world.water.berths(yard.cell as usize).next(),
    };
    let Some(cell) = cell else {
        return;
    };
    world.nations[usize::from(nation) - 1].gold -= kind.price();
    world.next_unit += 1;
    let id = world.next_unit;
    let width = world.map.width;
    world.units.push(Unit {
        id,
        kind,
        owner: nation,
        health: UNIT_HEALTH,
        position: [(cell % width) as f32 + 0.5, (cell / width) as f32 + 0.5],
        heading: 0.0,
        path: Vec::new(),
        next: 0,
        order: None,
        ready_at: world.tick,
        last_shot: None,
        objective: None,
        patrol: kind == UnitKind::Warship,
        home: at,
        chasing: None,
        quarry: None,
    });
    world.events.push(Event::UnitBought { id, nation, kind });
}

pub(crate) fn order(world: &mut World, id: u32, cell: u32) {
    let Some(at) = world.units.iter().position(|u| u.id == id) else {
        return;
    };
    let (nation, kind) = (world.units[at].owner, world.units[at].kind);
    let owner = world.grid.owner[cell as usize];
    let against =
        (kind == UnitKind::Tank && owner != 0 && owner != nation && !world.allied(nation, owner))
            .then_some(owner);
    let starts = against.filter(|&o| !world.at_war(nation, o));
    let unit = &mut world.units[at];
    unit.order = Some(cell);
    unit.patrol = false;
    unit.chasing = None;
    unit.quarry = None;
    unit.objective = against;
    // A tank sent into foreign land goes to war there.
    let Some(target) = against else {
        return;
    };
    let order = Command::Attack { target };
    if check(world, nation, &order).is_ok() {
        world.apply(nation, order);
    } else if let Some(target) = starts {
        world.events.push(Event::WarStarted {
            attacker: nation,
            defender: target,
        });
        super::diplomacy::note_war(world, nation, target);
    }
}

pub(crate) fn chase(world: &mut World, id: u32, target: u32) {
    let (Some(at), Some(prey)) = (
        world.units.iter().position(|u| u.id == id),
        world.unit(target),
    ) else {
        return;
    };
    let (nation, enemy) = (world.units[at].owner, prey.owner);
    let starts = !world.at_war(nation, enemy);
    let unit = &mut world.units[at];
    unit.chasing = Some(target);
    unit.quarry = Some(enemy);
    unit.patrol = false;
    unit.objective = None;
    unit.order = None;
    unit.path.clear();
    unit.next = 0;
    if starts {
        world.events.push(Event::WarStarted {
            attacker: nation,
            defender: enemy,
        });
    }
    super::diplomacy::note_war(world, nation, enemy);
    head_for(world, at);
    // As with a move: a tank sent into foreign land opens a front there.
    if let Some(ground) = world.units[at].objective {
        let order = Command::Attack { target: ground };
        if check(world, nation, &order).is_ok() {
            world.apply(nation, order);
        }
    }
}

/// Points a chaser at where its prey is now, or halts it within range. The
/// route itself is worked out with the other orders.
fn head_for(world: &mut World, at: usize) {
    let unit = &world.units[at];
    let Some(prey) = unit.chasing.and_then(|id| world.unit(id)) else {
        return;
    };
    let cell = world.cell_of(prey.position);
    let goal = world.path_goal(unit);
    let owner = world.grid.owner[cell as usize];
    let against = (unit.kind == UnitKind::Tank
        && owner != 0
        && owner != unit.owner
        && !world.allied(unit.owner, owner))
    .then_some(owner);
    let close = in_range(unit, prey.position);
    let unit = &mut world.units[at];
    unit.objective = against;
    if close {
        unit.order = None;
        unit.path.clear();
        unit.next = 0;
    } else if goal != Some(cell) {
        // A prey that has not stirred needs no new search.
        unit.order = Some(cell);
    }
}

fn in_range(unit: &Unit, at: [f32; 2]) -> bool {
    let range = match unit.kind {
        UnitKind::Tank => TANK_RANGE,
        UnitKind::Warship => WARSHIP_RANGE,
    };
    offset(unit.position, at) <= range * CHASE_STAND
}

/// Keeps every chase going, or ends it.
fn hunt(world: &mut World) {
    for at in 0..world.units.len() {
        let unit = &world.units[at];
        let Some(target) = unit.chasing else {
            continue;
        };
        let prey = world
            .unit(target)
            .filter(|p| !world.allied(unit.owner, p.owner) && world.within_reach(unit, p));
        let Some(prey) = prey else {
            let unit = &mut world.units[at];
            unit.chasing = None;
            unit.quarry = None;
            unit.objective = None;
            unit.order = None;
            unit.path.clear();
            unit.next = 0;
            continue;
        };
        let (owner, enemy) = (unit.owner, prey.owner);
        let close = in_range(unit, prey.position);
        let due = (world.tick + u64::from(unit.id) * 3).is_multiple_of(CHASE_TICKS);
        super::diplomacy::note_war(world, owner, enemy);
        if due || close && world.units[at].moving() {
            head_for(world, at);
        }
    }
}

/// Sends idle patrolling warships somewhere else along their home coast, or
/// after enemy shipping in sight.
fn patrol(world: &mut World) {
    let width = i64::from(world.map.width);
    let height = i64::from(world.map.height);
    for at in 0..world.units.len() {
        let unit = &world.units[at];
        let due = (world.tick + u64::from(unit.id) * 7).is_multiple_of(PATROL_TICKS);
        if !unit.patrol || !due {
            continue;
        }
        let sight = 2.0 * WARSHIP_RANGE;
        let prey = world
            .boats
            .iter()
            .map(|b| (b.owner, b.position))
            .chain(
                world
                    .traders
                    .iter()
                    .filter(|t| t.kind == TraderKind::Ship)
                    .map(|t| (t.owner, t.position)),
            )
            .find(|&(owner, p)| {
                world.hostile(unit.owner, owner) && offset(unit.position, p) <= sight
            })
            .map(|(_, p)| world.cell_of(p));
        if prey.is_none() && unit.moving() {
            continue;
        }
        let body = world.water.body(world.cell_of(unit.position));
        let home = world
            .building(unit.home)
            .map_or_else(|| world.cell_of(unit.position), |b| b.cell);
        let (hx, hy) = (i64::from(home) % width, i64::from(home) / width);
        let goal = prey.or_else(|| {
            (0..8).find_map(|_| {
                let mut near = |c: i64| {
                    c + i64::from(world.rng.range(0, 2 * PATROL_RANGE as u32 + 1)) - PATROL_RANGE
                };
                let (x, y) = (near(hx), near(hy));
                let cell = (y * width + x) as u32;
                (x >= 0
                    && y >= 0
                    && x < width
                    && y < height
                    && world.water.body(cell) == body
                    && world.near_coast(cell))
                .then_some(cell)
            })
        });
        if let Some(goal) = goal.filter(|&g| world.water.body(g) == body) {
            world.units[at].order = Some(goal);
        }
    }
}

/// Works out the routes of fresh orders, only so many a tick.
fn plot(world: &mut World) {
    let mut left = ROUTE_SEARCHES_PER_TICK.saturating_sub(world.searched);
    for at in 0..world.units.len() {
        let unit = &world.units[at];
        let Some(cell) = unit.order else {
            continue;
        };
        if left == 0 {
            break;
        }
        left -= 1;
        world.searched += 1;
        let start = world.cell_of(unit.position);
        let graph = match unit.kind {
            UnitKind::Tank => &world.land,
            UnitKind::Warship => &world.water,
        };
        let route = graph.route(&[start], &[cell]);
        let unit = &mut world.units[at];
        unit.order = None;
        if let Some((_, mut path)) = route {
            // Set off from where it is, not from the middle of its cell.
            path[0] = unit.position;
            unit.path = path;
            unit.next = 1;
        }
    }
}

fn offset(a: [f32; 2], b: [f32; 2]) -> f32 {
    (a[0] - b[0]).hypot(a[1] - b[1])
}

/// Land cells within `radius` of `centre`, nearest first.
pub(crate) fn disc(world: &World, centre: u32, radius: i64) -> Vec<u32> {
    let (width, height) = (i64::from(world.map.width), i64::from(world.map.height));
    let (cx, cy) = (i64::from(centre) % width, i64::from(centre) / width);
    let mut cells = Vec::new();
    for y in (cy - radius).max(0)..=(cy + radius).min(height - 1) {
        for x in (cx - radius).max(0)..=(cx + radius).min(width - 1) {
            let d = (x - cx) * (x - cx) + (y - cy) * (y - cy);
            let cell = (y * width + x) as u32;
            if d <= radius * radius && !world.map.terrain[cell as usize].is_water() {
                cells.push((d, cell));
            }
        }
    }
    cells.sort_unstable();
    cells.into_iter().map(|c| c.1).collect()
}

/// Turns enemy ground around `centre` neutral. Buildings are spared: tanks
/// deal with outposts by shelling them.
fn shell_ground(world: &mut World, by: NationId, centre: u32) {
    for cell in disc(world, centre, SHELL_RADIUS) {
        let i = cell as usize;
        let owner = world.grid.owner[i];
        if world.hostile(by, owner) && world.grid.structure[i] == 0 {
            super::territory::set_cell(world, i, 0, Waste::None);
            world.nations[usize::from(owner) - 1].last_taker = by;
        }
    }
}

enum Aim {
    Unit(u32),
    Outpost(BuildingId),
    Boat(u32),
    Trader(u32),
    Ground(u32),
}

fn choose(world: &World, unit: &Unit) -> Option<(Aim, [f32; 2])> {
    let range = match unit.kind {
        UnitKind::Tank => TANK_RANGE,
        UnitKind::Warship => WARSHIP_RANGE,
    };
    let near = |p: [f32; 2]| offset(unit.position, p) <= range;
    // What it was sent after comes first.
    if let Some(prey) = unit.chasing.and_then(|id| world.unit(id))
        && near(prey.position)
    {
        return Some((Aim::Unit(prey.id), prey.position));
    }
    let enemy = |other: NationId| world.hostile(unit.owner, other);
    let closest = |a: &(Aim, [f32; 2]), b: &(Aim, [f32; 2])| {
        offset(unit.position, a.1).total_cmp(&offset(unit.position, b.1))
    };
    let other = world
        .units
        .iter()
        .filter(|u| u.kind == unit.kind && enemy(u.owner) && near(u.position))
        .map(|u| (Aim::Unit(u.id), u.position))
        .min_by(closest);
    if other.is_some() {
        return other;
    }
    let width = world.map.width;
    let centre = |cell: u32| [(cell % width) as f32 + 0.5, (cell / width) as f32 + 0.5];
    let secondary = match unit.kind {
        UnitKind::Tank => world
            .buildings
            .iter()
            .filter(|b| b.kind == BuildingKind::Outpost && enemy(b.owner))
            .map(|b| (Aim::Outpost(b.id), centre(b.cell)))
            .filter(|a| near(a.1))
            .min_by(closest),
        UnitKind::Warship => {
            let boats = world
                .boats
                .iter()
                .filter(|b| enemy(b.owner) && near(b.position))
                .map(|b| (Aim::Boat(b.id), b.position));
            let ships = world
                .traders
                .iter()
                .filter(|t| t.kind == TraderKind::Ship && enemy(t.owner) && near(t.position))
                .map(|t| (Aim::Trader(t.id), t.position));
            boats.min_by(closest).or_else(|| ships.min_by(closest))
        }
    };
    if secondary.is_some() {
        return secondary;
    }
    // Ground: for a warship, only the shore.
    let water = &world.water;
    disc(world, world.cell_of(unit.position), range as i64)
        .into_iter()
        .find(|&c| {
            let i = c as usize;
            enemy(world.grid.owner[i])
                && !(unit.kind == UnitKind::Tank
                    && world.is_attacking(unit.owner, Target::Nation(world.grid.owner[i])))
                && world.grid.structure[i] == 0
                && (unit.kind == UnitKind::Tank || !water.landing_water(i).is_empty())
        })
        .map(|c| (Aim::Ground(c), centre(c)))
}

fn fire(world: &mut World, by: NationId, aim: Aim) {
    match aim {
        Aim::Unit(id) => {
            if let Some(target) = world.units.iter_mut().find(|u| u.id == id) {
                target.health -= UNIT_DAMAGE;
            }
        }
        Aim::Outpost(id) => {
            if let Some(b) = world.buildings.iter_mut().find(|b| b.id == id) {
                b.damage += 1;
                if b.damage >= outpost_hits(b.level) {
                    super::buildings::raze(world, id);
                }
            }
        }
        Aim::Boat(id) => {
            if let Some(at) = world.boats.iter().position(|b| b.id == id) {
                world.boats[at].health -= SHIP_DAMAGE;
                if world.boats[at].health <= 0.0 {
                    let nation = world.boats.remove(at).owner;
                    world.events.push(Event::BoatLost { id, nation });
                }
            }
        }
        Aim::Trader(id) => {
            if let Some(at) = world.traders.iter().position(|t| t.id == id) {
                world.traders[at].health -= SHIP_DAMAGE;
                if world.traders[at].health <= 0.0 {
                    let owner = world.traders.remove(at).owner;
                    world.events.push(Event::TraderSunk { owner, by });
                }
            }
        }
        Aim::Ground(cell) => shell_ground(world, by, cell),
    }
}

/// Outposts shoot back at hostile tanks, and units at home are repaired.
fn wear_and_repair(world: &mut World) {
    for at in 0..world.units.len() {
        let unit = &world.units[at];
        let cell = world.cell_of(unit.position);
        let change = match unit.kind {
            UnitKind::Tank => {
                // The strongest post in range fires; they do not add up.
                let guns = world
                    .buildings
                    .iter()
                    .filter(|b| {
                        b.kind == BuildingKind::Outpost
                            && b.active()
                            && world.hostile(b.owner, unit.owner)
                            && world.distance2(b.cell, cell) <= OUTPOST_GUN_RANGE.pow(2)
                    })
                    .map(|b| outpost_gun_damage(b.level))
                    .fold(0.0, f32::max);
                if guns > 0.0 {
                    -guns
                } else if world.grid.owner[cell as usize] == unit.owner {
                    UNIT_REPAIR
                } else {
                    0.0
                }
            }
            UnitKind::Warship => {
                let home = world.buildings.iter().any(|b| {
                    b.kind == BuildingKind::Port
                        && b.owner == unit.owner
                        && world.distance2(b.cell, cell) <= HARBOUR_RANGE.pow(2)
                });
                if home { UNIT_REPAIR } else { 0.0 }
            }
        };
        let unit = &mut world.units[at];
        unit.health = (unit.health + change * DT).min(UNIT_HEALTH);
    }
}

pub(crate) fn update(world: &mut World) {
    if world.units.is_empty() {
        return;
    }
    let tick = world.tick;
    patrol(world);
    hunt(world);
    plot(world);
    let waiting: Vec<u32> = world
        .units
        .iter()
        .filter(|u| ahead_of_its_front(world, u))
        .map(|u| u.id)
        .collect();
    for unit in &mut world.units {
        if waiting.contains(&unit.id) {
            continue;
        }
        let speed = match unit.kind {
            UnitKind::Tank => TANK_SPEED,
            UnitKind::Warship => WARSHIP_SPEED,
        };
        follow(
            &mut unit.position,
            &mut unit.heading,
            &unit.path,
            &mut unit.next,
            speed * DT,
        );
    }
    wear_and_repair(world);
    for at in 0..world.units.len() {
        let unit = &world.units[at];
        if unit.ready_at > tick || unit.health <= 0.0 {
            continue;
        }
        let owner = unit.owner;
        match choose(world, unit) {
            Some((aim, position)) => {
                let unit = &mut world.units[at];
                unit.ready_at = tick + UNIT_RELOAD_TICKS;
                unit.last_shot = Some((position, tick));
                fire(world, owner, aim);
            }
            // Look again in a moment rather than every tick.
            None => world.units[at].ready_at = tick + u64::from(TICKS_PER_SECOND / 2),
        }
    }
    bury(world);
}

/// A tank sent to war goes no further into the enemy than its own side has
/// come: it leads the front rather than leaving it behind.
fn ahead_of_its_front(world: &World, unit: &Unit) -> bool {
    let Some(enemy) = unit.objective else {
        return false;
    };
    let cell = world.cell_of(unit.position);
    world.grid.owner[cell as usize] == enemy
        && world.is_attacking(unit.owner, Target::Nation(enemy))
        && !disc(world, cell, TANK_LEAD)
            .iter()
            .any(|&c| world.grid.owner[c as usize] == unit.owner)
}

/// Removes destroyed units.
pub(crate) fn bury(world: &mut World) {
    let events = &mut world.events;
    world.units.retain(|u| {
        if u.health <= 0.0 {
            events.push(Event::UnitDestroyed {
                id: u.id,
                owner: u.owner,
                kind: u.kind,
            });
        }
        u.health > 0.0
    });
}

/// The facts a unit's status is read from.
pub(crate) struct UnitStatusInput {
    kind: UnitKind,
    moving: bool,
    patrol: bool,
    firing: bool,
    home: bool,
    hurt: bool,
    objective: Option<NationId>,
    /// At war, with the enemy's ground within its radius.
    near_front: bool,
}

impl UnitStatusInput {
    pub(crate) fn of(world: &World, unit: &Unit) -> Self {
        let cell = world.cell_of(unit.position);
        let tank = unit.kind == UnitKind::Tank;
        Self {
            kind: unit.kind,
            moving: unit.moving(),
            patrol: unit.patrol,
            firing: unit
                .last_shot
                .is_some_and(|(_, at)| world.tick - at <= UNIT_RELOAD_TICKS),
            home: tank && world.grid.owner[cell as usize] == unit.owner,
            hurt: unit.health < UNIT_HEALTH,
            objective: unit.objective,
            near_front: tank
                && disc(world, cell, TANK_RADIUS as i64).iter().any(|&c| {
                    let owner = world.grid.owner[c as usize];
                    owner != 0 && owner != unit.owner && world.at_war(unit.owner, owner)
                }),
        }
    }

    pub(crate) fn status(&self) -> (UnitStatus, &'static str) {
        if self.moving && self.patrol {
            return (UnitStatus::Patrolling, "Patrolling its home waters.");
        }
        if self.moving {
            return (UnitStatus::Moving, "Under way.");
        }
        if self.near_front {
            return match self.objective {
                Some(n) => (
                    UnitStatus::Spearheading(n),
                    "Spearheading: ground near it falls faster and cheaper.",
                ),
                None => (
                    UnitStatus::Guarding,
                    "Guarding: ground near it holds much harder.",
                ),
            };
        }
        if self.firing {
            return (UnitStatus::Firing, "Engaging the enemy.");
        }
        if self.hurt && (self.home || self.kind == UnitKind::Warship) {
            return (UnitStatus::Repairing, "Holding and repairing.");
        }
        match self.kind {
            UnitKind::Warship if self.patrol => {
                (UnitStatus::Patrolling, "Patrolling its home waters.")
            }
            UnitKind::Warship => (
                UnitStatus::Holding,
                "No enemy in range. Ban trade or go to war to give it targets.",
            ),
            UnitKind::Tank => (
                UnitStatus::Holding,
                "No enemy within reach. Order it onto a target.",
            ),
        }
    }
}
