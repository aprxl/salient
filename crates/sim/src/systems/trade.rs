//! Trade (design section 8): ships between ports and caravans between markets.
//! Each arrival pays both ends.

use std::sync::Arc;

use crate::balance::*;
use crate::event::Event;
use crate::state::{NationId, World};

use super::boats::follow;
use super::buildings::{Building, BuildingId, BuildingKind};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TraderKind {
    /// Port to port, over water.
    Ship,
    /// Market to market, over land.
    Caravan,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Trader {
    /// Never reused within a match.
    pub id: u32,
    pub kind: TraderKind,
    pub owner: NationId,
    /// Who it is bound for.
    pub partner: NationId,
    pub from: BuildingId,
    pub to: BuildingId,
    /// Position in continuous cell coordinates.
    pub position: [f32; 2],
    /// Direction of travel in radians, from +x towards +y.
    pub heading: f32,
    /// For warships to take away.
    pub health: f32,
    /// Gold each end is paid on arrival, before alliance and traitor effects.
    pub value: f64,
    /// Shared between everyone making the same journey.
    pub path: Arc<[[f32; 2]]>,
    pub(crate) next: usize,
}

impl World {
    pub fn traders(&self) -> &[Trader] {
        &self.traders
    }

    /// Gold one arrival over `length` cells from a building pays each end.
    fn cargo(&self, from: &Building, length: f32) -> f64 {
        let mut value = TRADE_BASE + TRADE_PER_CELL * f64::from(length.min(TRADE_MAX_LENGTH));
        value *= 1.0 + TRADE_LEVEL_BONUS * f64::from(from.level.saturating_sub(1));
        if from.kind == BuildingKind::Market {
            value *= CARAVAN_VALUE;
            if from.boosted {
                value *= 1.0 + f64::from(CLUSTER_BONUS);
            }
        }
        value
    }
}

/// Where a trip between two buildings starts and may end.
fn ends(world: &World, from: &Building, to: &Building) -> Option<(u32, Vec<u32>)> {
    if from.kind == BuildingKind::Port {
        let goals: Vec<u32> = world.water.berths(to.cell as usize).collect();
        let start = world
            .water
            .berths(from.cell as usize)
            .find(|&s| world.water.body(s) == from.body)?;
        Some((start, goals))
    } else {
        Some((from.cell, vec![to.cell]))
    }
}

/// Sends a trader from building `at` to a partner, if one can be found.
/// `searches` limits how many new routes may be worked out this tick.
fn dispatch(world: &mut World, at: usize, searches: &mut u32) {
    let from = world.buildings[at];
    let kind = if from.kind == BuildingKind::Port {
        TraderKind::Ship
    } else {
        TraderKind::Caravan
    };
    let slots = TRADER_SLOTS + from.level / TRADER_SLOT_LEVELS;
    let (mut out, mut owned) = (0, 0);
    for t in &world.traders {
        out += u32::from(t.from == from.id);
        owned += u32::from(t.owner == from.owner && t.kind == kind);
    }
    if out >= slots || owned >= TRADERS_PER_NATION {
        return;
    }
    let partners: Vec<usize> = (0..world.buildings.len())
        .filter(|&i| {
            let to = &world.buildings[i];
            to.kind == from.kind
                && to.owner != from.owner
                && to.body == from.body
                && to.active()
                && world.may_trade(from.owner, to.owner)
        })
        .collect();
    if partners.is_empty() {
        return;
    }
    let to = world.buildings[partners[world.rng.range(0, partners.len() as u32) as usize]];
    let key = (from.cell, to.cell);
    let path = match world.routes.get(&key) {
        Some(path) => path.clone(),
        None => {
            let Some((start, goals)) = ends(world, &from, &to) else {
                return;
            };
            if *searches == 0 {
                return;
            }
            *searches -= 1;
            let graph = match kind {
                TraderKind::Ship => &world.water,
                TraderKind::Caravan => &world.land,
            };
            let Some((_, path)) = graph.route(&[start], &goals) else {
                return;
            };
            let path: Arc<[[f32; 2]]> = path.into();
            if world.routes.len() >= ROUTE_CACHE {
                world.routes.clear();
            }
            world.routes.insert(key, path.clone());
            path
        }
    };
    let length: f32 = path
        .windows(2)
        .map(|w| (w[1][0] - w[0][0]).hypot(w[1][1] - w[0][1]))
        .sum();
    let value = world.cargo(&from, length);
    world.next_trader += 1;
    world.traders.push(Trader {
        id: world.next_trader,
        kind,
        owner: from.owner,
        partner: to.owner,
        from: from.id,
        to: to.id,
        position: path[0],
        heading: 0.0,
        health: TRADER_HEALTH,
        value,
        path,
        next: 1,
    });
}

/// Gold from trade, subject to the storage cap.
fn pay(world: &mut World, nation: NationId, gold: f64) {
    let traitor = world.is_traitor(nation);
    let n = &mut world.nations[usize::from(nation) - 1];
    if !n.alive {
        return;
    }
    let gold = if traitor { gold * TRAITOR_TRADE } else { gold };
    n.gold = (n.gold + gold).min(n.storage().max(n.gold));
    n.trade_rate += gold / TRADE_RATE_SECONDS;
}

pub(crate) fn update(world: &mut World) {
    for n in &mut world.nations {
        n.trade_rate *= 1.0 - f64::from(DT) / TRADE_RATE_SECONDS;
    }
    let mut index = 0;
    while index < world.traders.len() {
        let t = &mut world.traders[index];
        let speed = match t.kind {
            TraderKind::Ship => SHIP_SPEED,
            TraderKind::Caravan => CARAVAN_SPEED,
        };
        follow(
            &mut t.position,
            &mut t.heading,
            &t.path,
            &mut t.next,
            speed * DT,
        );
        if t.next < t.path.len() {
            index += 1;
            continue;
        }
        let t = world.traders.remove(index);
        // A destination destroyed or taken on the way pays nobody.
        let Some(to) = world.building(t.to).copied() else {
            continue;
        };
        if to.owner != t.partner || !world.nation(t.owner).is_some_and(|n| n.alive) {
            continue;
        }
        let gold = if world.allied(t.owner, t.partner) {
            t.value * ALLY_TRADE
        } else {
            t.value
        };
        pay(world, t.owner, gold);
        pay(world, t.partner, gold);
        world.events.push(Event::TradeArrived {
            from: t.owner,
            to: t.partner,
            gold,
            cell: to.cell,
        });
    }
    let period = TRADE_PERIOD_TICKS;
    let mut searches = ROUTE_SEARCHES_PER_TICK.saturating_sub(world.searched);
    for at in 0..world.buildings.len() {
        let b = world.buildings[at];
        let trades = matches!(b.kind, BuildingKind::Port | BuildingKind::Market);
        if trades && b.active() && (world.tick + u64::from(b.id) * 13).is_multiple_of(period) {
            dispatch(world, at, &mut searches);
        }
    }
}
