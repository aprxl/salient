//! Elimination, surround and leader warnings, and victory.

use crate::balance::*;
use crate::event::Event;
use crate::state::{Fallen, NationId, Phase, Target, World};

pub(crate) fn update(world: &mut World) {
    eliminate(world);
    warn(world);
    let living = world.nations.iter().filter(|n| n.alive);
    let strength = |n: &crate::state::Nation| {
        f64::from(n.troops)
            + f64::from(world.landed_troops(n.id))
            + f64::from(world.troops_at_sea(n.id))
    };
    let total_troops: f64 = living.clone().map(strength).sum();
    let count = living.clone().count();
    let land = u64::from(world.map.land_cells);
    let winner = living
        .into_iter()
        .find(|n| {
            let troops = strength(n);
            (count == 1 && world.nations.len() > 1)
                || (u64::from(n.land) * 100 >= land * VICTORY_LAND_PERCENT
                    && troops > total_troops - troops)
        })
        .map(|n| n.id);
    if let Some(winner) = winner {
        world.phase = Phase::Finished { winner };
        world.attacks.clear();
        world.events.push(Event::Victory { nation: winner });
    }
}

fn eliminate(world: &mut World) {
    for index in 0..world.nations.len() {
        let nation = &mut world.nations[index];
        if !nation.alive || nation.land > 0 {
            continue;
        }
        nation.alive = false;
        // Those still under arms fall with it, and are counted.
        let left = nation.troops;
        nation.troops = 0.0;
        nation.baseline = None;
        nation.surrounded_by = None;
        let (id, taker, gold) = (nation.id, nation.last_taker, nation.gold);
        nation.gold = 0.0;
        let by: Option<NationId> = (taker != 0 && taker != id).then_some(taker);
        let mut spoils = 0.0;
        if let Some(by) = by {
            let conqueror = &mut world.nations[usize::from(by) - 1];
            let before = conqueror.gold;
            conqueror.gold = (before + gold * CONQUEST_GOLD).min(conqueror.storage().max(before));
            spoils = conqueror.gold - before;
        }
        world.landings.retain(|l| l.nation != id);
        for landing in &mut world.landings {
            if landing.target == Some(id) {
                landing.target = None;
            }
        }
        super::diplomacy::forget(world, id);
        super::boats::scuttle(world, id);
        world.traders.retain(|t| t.owner != id && t.partner != id);
        world.units.retain(|u| u.owner != id);
        for unit in &mut world.units {
            if unit.objective == Some(id) {
                unit.objective = None;
            }
        }
        world.events.push(Event::NationEliminated {
            nation: id,
            by,
            gold: spoils,
        });
        // They are put down to whoever finished it off, and to them alone.
        let finisher = world
            .attacks
            .iter()
            .filter(|a| a.target == Target::Nation(id))
            .max_by_key(|a| (Some(a.attacker) == by, a.captured))
            .map(|a| a.attacker);
        for a in &world.attacks {
            if a.target == Target::Nation(id) {
                let rest = if Some(a.attacker) == finisher {
                    left
                } else {
                    0.0
                };
                world.fallen.push(Fallen {
                    attacker: a.attacker,
                    defender: id,
                    attacker_losses: a.attacker_losses,
                    defender_losses: a.defender_losses + rest,
                    captured: a.captured,
                });
            }
        }
        let events = &mut world.events;
        world.attacks.retain(|a| {
            let gone = a.attacker == id || a.target == Target::Nation(id);
            if gone {
                events.push(Event::AttackEnded {
                    attacker: a.attacker,
                    target: a.target,
                });
            }
            !gone
        });
    }
}

fn warn(world: &mut World) {
    alarms(world);
    let land = u64::from(world.map.land_cells);
    for index in 0..world.nations.len() {
        if !world.nations[index].alive {
            continue;
        }
        let id = world.nations[index].id;
        let surrounded = world.surrounded_by(id);
        let nation = &mut world.nations[index];
        if surrounded != nation.surrounded_by {
            nation.surrounded_by = surrounded;
            if let Some(by) = surrounded {
                world.events.push(Event::Surrounded { nation: id, by });
            }
        }
        let share = u64::from(nation.land) * 100;
        if !nation.alerted && share >= land * LEADER_ALERT_PERCENT {
            nation.alerted = true;
            world.events.push(Event::LeaderAlert { nation: id });
        } else if share < land * LEADER_REARM_PERCENT {
            nation.alerted = false;
        }
    }
}

/// The loud warnings: an empty pool under attack, and land going fast.
fn alarms(world: &mut World) {
    let tick = world.tick;
    let second = u64::from(TICKS_PER_SECOND);
    let slot = (tick / second) as usize % LOSS_WINDOW;
    for index in 0..world.nations.len() {
        let id = world.nations[index].id;
        let attacked = world.attacks.iter().any(|a| a.target == Target::Nation(id))
            || world.landings.iter().any(|l| l.target == Some(id));
        let nation = &mut world.nations[index];
        if !nation.alive {
            continue;
        }
        let pool = nation.committed();
        if attacked && !nation.exhausted && pool < nation.troops * EXHAUSTED_BELOW {
            nation.exhausted = true;
            world.events.push(Event::PoolExhausted { nation: id });
        } else if !attacked || pool > nation.troops * EXHAUSTED_REARM {
            nation.exhausted = false;
        }
        if !tick.is_multiple_of(second) {
            continue;
        }
        // The slot about to be overwritten holds the oldest count.
        let before = nation.land_history[slot];
        nation.land_history[slot] = nation.land;
        let lost = before.saturating_sub(nation.land);
        let fast = lost >= LOSING_FAST_CELLS && lost as f32 >= before as f32 * LOSING_FAST;
        if fast && !nation.losing {
            nation.losing = true;
            world.events.push(Event::LosingLand {
                nation: id,
                to: nation.last_taker,
                lost,
            });
        } else if (lost as f32) < before as f32 * LOSING_REARM {
            nation.losing = false;
        }
    }
}
