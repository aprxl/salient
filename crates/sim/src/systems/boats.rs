//! Expedition boats (design section 7): launch from a port, sail, land.

use crate::balance::*;
use crate::command::Refusal;
use crate::event::Event;
use crate::state::{NationId, Waste, World};

use super::buildings::{BuildingId, BuildingKind};

#[derive(Clone, Debug, PartialEq)]
pub struct Boat {
    /// Never reused within a match.
    pub id: u32,
    pub owner: NationId,
    pub troops: f32,
    /// For warships to take away.
    pub health: f32,
    /// The shore it is bound for.
    pub target: u32,
    /// The port it sailed from.
    pub port: BuildingId,
    /// Position in continuous cell coordinates (cell centres at +0.5).
    pub position: [f32; 2],
    /// Direction of travel in radians, from +x towards +y.
    pub heading: f32,
    /// Waypoints, all joined over water.
    pub path: Vec<[f32; 2]>,
    /// Index of the waypoint being sailed to.
    pub next: usize,
    /// Homeward, after a recall or a shore that could not be landed on.
    pub returning: bool,
}

impl World {
    pub fn boats(&self) -> &[Boat] {
        &self.boats
    }

    pub fn boat(&self, id: u32) -> Option<&Boat> {
        self.boats.iter().find(|b| b.id == id)
    }

    /// Troops of `id` aboard boats.
    pub fn troops_at_sea(&self, id: NationId) -> f32 {
        self.boats
            .iter()
            .filter(|b| b.owner == id)
            .map(|b| b.troops)
            .sum()
    }

    /// Boats `id` can still launch, and the most it can have at sea.
    pub fn boat_capacity(&self, id: NationId) -> (u32, u32) {
        let mut free = 0;
        let mut total = 0;
        for port in self.ports(id) {
            let room = BOATS_PER_PORT + port.level - 1;
            let out = self.boats.iter().filter(|b| b.port == port.id).count() as u32;
            total += room;
            free += room.saturating_sub(out);
        }
        (free, total)
    }

    /// Troops a boat would carry: a share of the committed pool.
    pub fn boat_load(&self, id: NationId, percent: Option<u8>) -> f32 {
        self.nation(id).map_or(0.0, |n| {
            n.committed() * f32::from(percent.unwrap_or(BOAT_LOAD_PERCENT).min(100)) / 100.0
        })
    }

    fn ports(&self, id: NationId) -> impl Iterator<Item = &super::buildings::Building> {
        self.buildings
            .iter()
            .filter(move |b| b.owner == id && b.kind == BuildingKind::Port && b.active())
    }

    /// Ports with a free berth that share water with `cell`, as
    /// (port, water cell to sail from).
    fn departures(&self, id: NationId, goals: &[u32]) -> Vec<(BuildingId, u32)> {
        let mut found = Vec::new();
        for port in self.ports(id) {
            let out = self.boats.iter().filter(|b| b.port == port.id).count() as u32;
            if out >= BOATS_PER_PORT + port.level - 1 {
                continue;
            }
            for &goal in goals {
                let body = self.water.body(goal);
                if let Some(berth) = self
                    .water
                    .berths(port.cell as usize)
                    .find(|&b| self.water.body(b) == body)
                    && !found.contains(&(port.id, berth))
                {
                    found.push((port.id, berth));
                }
            }
        }
        found
    }

    /// Everything about a launch except finding the route.
    pub(crate) fn check_launch(
        &self,
        nation: NationId,
        cell: u32,
        percent: Option<u8>,
    ) -> Result<(), Refusal> {
        if percent.is_some_and(|p| !(1..=100).contains(&p)) {
            return Err(Refusal::BadCommitment);
        }
        if self.ports(nation).next().is_none() {
            return Err(Refusal::NoPort);
        }
        let i = cell as usize;
        if i >= self.map.terrain.len() || self.map.terrain[i].is_water() {
            return Err(Refusal::NotAShore);
        }
        let goals = self.water.landing_water(i);
        if goals.is_empty() {
            return Err(Refusal::NotAShore);
        }
        if self.grid.waste[i] != Waste::None {
            return Err(Refusal::CannotLandThere);
        }
        if self.grid.owner[i] == nation {
            return Err(Refusal::OwnShore);
        }
        if self.boat_capacity(nation).0 == 0 {
            return Err(Refusal::AllBoatsAtSea);
        }
        if self.departures(nation, &goals).is_empty() {
            return Err(Refusal::ShoreUnreachable);
        }
        if self.boat_load(nation, percent) < BOAT_MIN_TROOPS {
            return Err(Refusal::TooFewTroops);
        }
        Ok(())
    }
}

pub(crate) fn launch(world: &mut World, nation: NationId, cell: u32, percent: Option<u8>) {
    let goals = world.water.landing_water(cell as usize);
    let departures = world.departures(nation, &goals);
    // Routes are dear: after the first in a tick, a boat waits at its berth
    // for its turn to be plotted.
    let (chosen, path) = if world.searched < ROUTE_SEARCHES_PER_TICK {
        world.searched += 1;
        let starts: Vec<u32> = departures.iter().map(|d| d.1).collect();
        let Some(route) = world.water.route(&starts, &goals) else {
            return;
        };
        route
    } else if let Some(first) = departures.first() {
        let width = world.map.width;
        let berth = [
            (first.1 % width) as f32 + 0.5,
            (first.1 / width) as f32 + 0.5,
        ];
        (0, vec![berth])
    } else {
        return;
    };
    let owner = world.grid.owner[cell as usize];
    if owner != 0 && world.allied(nation, owner) {
        super::diplomacy::betray(world, nation, owner);
    }
    let troops = world.boat_load(nation, percent);
    world.nations[usize::from(nation) - 1].troops -= troops;
    world.next_boat += 1;
    let id = world.next_boat;
    world.boats.push(Boat {
        id,
        owner: nation,
        troops,
        health: BOAT_HEALTH,
        target: cell,
        port: departures[chosen].0,
        position: path[0],
        heading: 0.0,
        path,
        next: 1,
        returning: false,
    });
    world.events.push(Event::BoatLaunched {
        id,
        nation,
        target: cell,
        against: (owner != 0).then_some(owner),
    });
}

/// Turns a boat for home along the way it came.
fn turn_back(boat: &mut Boat) {
    let mut home = vec![boat.position];
    home.extend(boat.path[..boat.next.min(boat.path.len())].iter().rev());
    boat.path = home;
    boat.next = 1;
    boat.returning = true;
}

pub(crate) fn recall(world: &mut World, id: u32) {
    if let Some(boat) = world.boats.iter_mut().find(|b| b.id == id) {
        turn_back(boat);
        let nation = boat.owner;
        world.events.push(Event::BoatRecalled { id, nation });
    }
}

/// Moves `travel` cells along a path of waypoints.
pub(crate) fn follow(
    position: &mut [f32; 2],
    heading: &mut f32,
    path: &[[f32; 2]],
    next: &mut usize,
    mut travel: f32,
) {
    while travel > 0.0 && *next < path.len() {
        let to = path[*next];
        let (dx, dy) = (to[0] - position[0], to[1] - position[1]);
        let left = (dx * dx + dy * dy).sqrt();
        if left > 0.0 {
            *heading = dy.atan2(dx);
        }
        if left <= travel {
            *position = to;
            *next += 1;
            travel -= left;
        } else {
            position[0] += dx / left * travel;
            position[1] += dy / left * travel;
            travel = 0.0;
        }
    }
}

/// Routes one waiting boat, if the tick's searching is not already done.
fn plot(world: &mut World) {
    if world.searched >= ROUTE_SEARCHES_PER_TICK {
        return;
    }
    let Some(boat) = world
        .boats
        .iter_mut()
        .find(|b| b.path.len() == 1 && !b.returning)
    else {
        return;
    };
    world.searched += 1;
    let berth = world.water.cell_at(boat.position);
    let goals = world.water.landing_water(boat.target as usize);
    match world.water.route(&[berth], &goals) {
        Some((_, path)) => {
            boat.path = path;
            boat.next = 1;
        }
        // No way through after all: it unloads where it lies.
        None => boat.returning = true,
    }
}

/// Sails every boat one tick and deals with those that have arrived.
pub(crate) fn update(world: &mut World) {
    plot(world);
    let mut index = 0;
    while index < world.boats.len() {
        let boat = &mut world.boats[index];
        follow(
            &mut boat.position,
            &mut boat.heading,
            &boat.path,
            &mut boat.next,
            BOAT_SPEED * DT,
        );
        let waiting = boat.path.len() == 1 && !boat.returning;
        if waiting || boat.next < boat.path.len() || !arrive(world, index) {
            index += 1;
        }
    }
}

/// Returns whether the boat is gone.
fn arrive(world: &mut World, index: usize) -> bool {
    let boat = &world.boats[index];
    let (id, nation, troops, cell) = (boat.id, boat.owner, boat.troops, boat.target);
    if boat.returning {
        world.boats.remove(index);
        world.nations[usize::from(nation) - 1].troops += troops;
        world.events.push(Event::BoatReturned { id, nation });
        return true;
    }
    let owner = world.grid.owner[cell as usize];
    let friendly = owner == nation || (owner != 0 && world.allied(nation, owner));
    if friendly || world.grid.waste[cell as usize] != Waste::None {
        turn_back(&mut world.boats[index]);
        return false;
    }
    world.boats.remove(index);
    world.events.push(Event::BoatArrived { id, nation, cell });
    // Cannot be refused: the shore is land, unwasted, and the owner lives.
    let landed = world.land_troops(nation, cell, troops);
    debug_assert!(landed.is_ok(), "{landed:?}");
    true
}

/// The boats of an eliminated nation are lost.
pub(crate) fn scuttle(world: &mut World, nation: NationId) {
    let events = &mut world.events;
    world.boats.retain(|boat| {
        if boat.owner == nation {
            events.push(Event::BoatLost {
                id: boat.id,
                nation,
            });
        }
        boat.owner != nation
    });
}
