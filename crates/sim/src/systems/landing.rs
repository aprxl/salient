//! Troops put ashore from the sea (design section 7, expedition boats): the
//! entry point boats will call, and the life of a landed force afterwards.

use crate::balance::*;
use crate::command::Refusal;
use crate::event::Event;
use crate::state::{Landing, NationId, Phase, Waste, World};

use super::combat::engage;
use super::territory::{neighbours4, set_cell};

impl World {
    /// Lands `troops` of `nation` at `cell`. The caller (a boat) has already
    /// taken them out of the nation's pool.
    ///
    /// Unclaimed shore becomes a foothold that joins automatic expansion.
    /// Another nation's shore becomes a beachhead that attacks its owner with
    /// these troops, shared border or not. On the nation's own land they just
    /// rejoin (their beachhead, if the cell has one, or the pool).
    pub(crate) fn land_troops(
        &mut self,
        nation: NationId,
        cell: u32,
        troops: f32,
    ) -> Result<(), Refusal> {
        let actor = self.nation(nation).ok_or(Refusal::NoSuchNation)?;
        if !actor.alive {
            return Err(Refusal::Eliminated);
        }
        if self.phase != Phase::Running {
            return Err(Refusal::MatchNotStarted);
        }
        let i = cell as usize;
        if i >= self.map.terrain.len()
            || self.map.terrain[i].is_water()
            || self.grid.waste[i] != Waste::None
            || troops.is_nan()
            || troops <= 0.0
        {
            return Err(Refusal::CannotLandThere);
        }
        let owner = self.grid.owner[i];
        if owner == nation {
            let serial = self.grid.beach[i];
            match self.landings.iter_mut().find(|l| l.serial == serial) {
                Some(force) => force.troops += troops,
                None => self.nations[usize::from(nation) - 1].troops += troops,
            }
            return Ok(());
        }
        if owner != 0 && self.allied(nation, owner) {
            super::diplomacy::betray(self, nation, owner);
        }

        let shore = foothold(self, i, troops);
        self.next_landing += 1;
        self.landings.push(Landing {
            nation,
            target: (owner != 0).then_some(owner),
            troops,
            cell,
            landed: self.tick,
            last_action: self.tick,
            cells: 0,
            front: 0,
            serial: self.next_landing,
        });
        let index = self.landings.len() - 1;
        // Coming ashore against someone costs what taking the ground would.
        let (price, toll) = match self.nation(owner) {
            Some(defender) => {
                let density = defender.troops / defender.land.max(1) as f32;
                (
                    CAPTURE_COST_FLAT + CAPTURE_COST_DENSITY * density,
                    DEFENDER_CELL_LOSS * density,
                )
            }
            None => (0.0, 0.0),
        };
        if owner != 0 {
            engage(self, nation);
            engage(self, owner);
            super::diplomacy::note_war(self, nation, owner);
            self.events.push(Event::WarStarted {
                attacker: nation,
                defender: owner,
            });
        }
        for c in shore {
            if self.landings[index].troops < price {
                break;
            }
            self.landings[index].troops -= price;
            if owner != 0 {
                self.nations[usize::from(owner) - 1].lose(toll);
            }
            set_cell(self, c, nation, Waste::None);
            tag(self, c, index);
        }
        self.events.push(Event::Landed {
            nation,
            cell,
            against: (owner != 0).then_some(owner),
        });
        Ok(())
    }
}

/// The cells a landing at `start` would take: connected, held like `start`,
/// nearest first, more of them for a larger force.
fn foothold(world: &World, start: usize, troops: f32) -> Vec<usize> {
    let (width, height) = (world.map.width as usize, world.map.height as usize);
    let wanted =
        ((troops / FOOTHOLD_TROOPS_PER_CELL) as usize).clamp(FOOTHOLD_CELLS.0, FOOTHOLD_CELLS.1);
    let owner = world.grid.owner[start];
    let far = |i: usize| {
        let dx = (i % width).abs_diff(start % width);
        let dy = (i / width).abs_diff(start / width);
        dx * dx + dy * dy
    };
    let mut taken = vec![start];
    let mut edge: Vec<usize> = Vec::new();
    let mut next = start;
    while taken.len() < wanted {
        neighbours4(width, height, next, |n| {
            if !world.map.terrain[n].is_water()
                && world.grid.waste[n] == Waste::None
                && world.grid.owner[n] == owner
                && !taken.contains(&n)
                && !edge.contains(&n)
            {
                edge.push(n);
            }
        });
        let Some(best) = (0..edge.len()).min_by_key(|&e| (far(edge[e]), edge[e])) else {
            break;
        };
        next = edge.swap_remove(best);
        taken.push(next);
    }
    taken
}

/// Adds a cell its nation just took to the beachhead at `index`.
pub(crate) fn tag(world: &mut World, cell: usize, index: usize) {
    let serial = world.landings[index].serial;
    if world.grid.beach[cell] != serial {
        world.grid.beach[cell] = serial;
        world.landings[index].cells += 1;
    }
}

/// Ground expanded into from a beachhead belongs to it too.
pub(crate) fn inherit(world: &mut World, cell: usize, nation: NationId) {
    if world.landings.is_empty() {
        return;
    }
    let (width, height) = (world.map.width as usize, world.map.height as usize);
    let mut found = None;
    neighbours4(width, height, cell, |n| {
        let serial = world.grid.beach[n];
        if found.is_none() && serial != 0 && world.grid.owner[n] == nation {
            found = world.landings.iter().position(|l| l.serial == serial);
        }
    });
    if let Some(index) = found {
        tag(world, cell, index);
    }
}

/// Whether a cell is on a beachhead too fresh to count as cut off.
pub(crate) fn graced(world: &World, cell: usize) -> bool {
    let serial = world.grid.beach[cell];
    serial != 0
        && world
            .landings
            .iter()
            .any(|l| l.serial == serial && world.tick - l.landed < SUPPLY_GRACE_TICKS)
}

/// The supply scan found a beachhead cell in the main territory: a force that
/// has stopped attacking there is no longer needed apart from the pool.
pub(crate) fn link_up(world: &mut World, cell: usize) {
    let serial = world.grid.beach[cell];
    if serial == 0 {
        return;
    }
    let tick = world.tick;
    if let Some(index) = world.landings.iter().position(|l| l.serial == serial) {
        let force = world.landings[index];
        if force.target.is_none() && tick - force.landed >= LINK_UP_TICKS {
            disband(world, index);
        }
    }
}

fn disband(world: &mut World, index: usize) {
    let force = world.landings.remove(index);
    world.nations[usize::from(force.nation) - 1].troops += force.troops;
}

/// Ends forces that have lost their ground or their troops, or been idle long.
pub(crate) fn update(world: &mut World) {
    let tick = world.tick;
    let mut index = 0;
    while index < world.landings.len() {
        let force = world.landings[index];
        if force.cells == 0 || force.troops < 1.0 {
            world.landings.remove(index);
        } else if force.target.is_none() && tick - force.last_action >= GARRISON_TICKS {
            disband(world, index);
        } else {
            index += 1;
        }
    }
}
