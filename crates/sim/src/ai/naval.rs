//! Expedition boats: colonies on free shores first, then landings on the weak.

use crate::balance::{BOAT_MIN_TROOPS, FOOTHOLD_TROOPS_PER_CELL, STALL_RATIO};
use crate::command::{Command, check};
use crate::state::NationId;
use crate::systems::buildings::BuildingKind;

use super::war::Threat;
use super::{Ctx, Mind, Stance};

/// Shores examined for a route before giving up for now.
const TRIES: usize = 6;

pub(super) fn think(ctx: &mut Ctx, me: &mut Mind, threat: Option<Threat>) {
    if threat.is_some() || !me.thoughts.is_multiple_of(2) {
        return;
    }
    let world = ctx.world;
    let Some(nation) = world.nation(me.id) else {
        return;
    };
    let ports: Vec<u32> = world
        .buildings()
        .iter()
        .filter(|b| b.owner == me.id && b.kind == BuildingKind::Port && b.active())
        .map(|b| b.cell)
        .collect();
    if ports.is_empty() || world.boat_capacity(me.id).0 == 0 {
        return;
    }
    let committed = nation.committed();
    if committed < BOAT_MIN_TROOPS * 2.0 || nation.troops < nation.max_troops() * 0.35 {
        return;
    }
    if me.skill.invasions && mop_up(ctx, me, &ports, committed) {
        return;
    }
    if !colonise(ctx, me, &ports, committed) && me.skill.invasions {
        invade(ctx, me, &ports, committed);
    }
}

/// The percentage of the pool that carries about `troops`.
fn share(troops: f32, committed: f32) -> u8 {
    (troops / committed.max(1.0) * 100.0)
        .clamp(1.0, 90.0)
        .ceil() as u8
}

/// Whether a boat of ours is already bound for this landmass.
fn expected(ctx: &Ctx, me: NationId, mass: usize) -> bool {
    ctx.world
        .boats()
        .iter()
        .any(|b| b.owner == me && ctx.geo.mass_of(b.target) == Some(mass))
}

/// Whether another nation is close enough to `cell` to take it before a boat
/// gets there.
fn claimed_nearby(world: &crate::state::World, me: NationId, cell: u32) -> bool {
    const REACH: i64 = 48;
    let (width, owner) = (i64::from(world.map().width), world.owner());
    let (x, y) = (i64::from(cell) % width, i64::from(cell) / width);
    (-REACH..=REACH).step_by(8).any(|dy| {
        (-REACH..=REACH).step_by(8).any(|dx| {
            let (x, y) = (x + dx, y + dy);
            x >= 0
                && x < width
                && y >= 0
                && owner
                    .get((y * width + x) as usize)
                    .is_some_and(|&o| o != 0 && o != me)
        })
    })
}

/// Whether someone else's boat is already bound for thereabouts.
fn sought(ctx: &Ctx, me: NationId, cell: u32) -> bool {
    ctx.world
        .boats()
        .iter()
        .any(|b| b.owner != me && ctx.geo.distance(b.target, cell) < 80.0)
}

fn colonise(ctx: &mut Ctx, me: &mut Mind, ports: &[u32], committed: f32) -> bool {
    let world = ctx.world;
    let owner = world.owner();
    if world.tick() < me.next_colony {
        return false;
    }
    let held: Vec<usize> = world
        .border_cells(me.id)
        .iter()
        .step_by(4)
        .filter_map(|&c| ctx.geo.mass_of(c))
        .collect();
    // Settlers who arrive to find someone there start a war nobody meant.
    let early = ctx.board.seconds < 900.0;
    // (score, shore, mass)
    let mut shores: Vec<(f32, u32, usize)> = Vec::new();
    for (index, mass) in ctx.geo.masses.iter().enumerate() {
        if mass.cells < 80 || mass.shores.is_empty() {
            continue;
        }
        if held.contains(&index)
            || mass.shores.iter().any(|s| owner[s.0 as usize] == me.id)
            || expected(ctx, me.id, index)
        {
            continue;
        }
        let size = (mass.cells.min(20_000) as f32).sqrt();
        let open = |s: &&(u32, _)| {
            owner[s.0 as usize] == 0
                && !(early && (claimed_nearby(world, me.id, s.0) || sought(ctx, me.id, s.0)))
        };
        for &(cell, _) in mass.shores.iter().filter(open) {
            let far = ports
                .iter()
                .map(|&p| ctx.geo.distance(p, cell))
                .fold(f32::MAX, f32::min);
            let island = if mass.settled { 0.6 } else { 1.0 };
            shores.push((island * (size + 20.0) / (far + 60.0), cell, index));
        }
    }
    shores.sort_by(|a, b| b.0.total_cmp(&a.0).then(a.1.cmp(&b.1)));
    let mut tried = 0;
    let mut last = usize::MAX;
    for (_, cell, mass) in shores {
        // One shore of each landmass is enough to learn whether it is reachable.
        if mass == last {
            continue;
        }
        let want = (ctx.geo.masses[mass].cells as f32 * 0.25)
            .clamp(FOOTHOLD_TROOPS_PER_CELL * 24.0, 2_500.0);
        let command = Command::LaunchBoat {
            cell,
            percent: Some(share(want, committed).min(60)),
        };
        tried += 1;
        if check(world, me.id, &command).is_ok() {
            ctx.order(me.id, command);
            me.next_colony = world.tick() + 300;
            if !ctx.board.get(me.id).at_war() {
                me.say(Stance::Colonising, None, || {
                    "Sending settlers to an unclaimed shore".into()
                });
            }
            return true;
        }
        last = mass;
        if tried >= TRIES {
            break;
        }
    }
    false
}

/// The whole army that can be spared, in as many boats as there are.
fn assault(ctx: &mut Ctx, me: &mut Mind, ports: &[u32]) {
    let world = ctx.world;
    let Some(nation) = world.nation(me.id) else {
        return;
    };
    let tick = world.tick();
    if tick < me.next_landing {
        return;
    }
    let commit = me.skill.max_commit;
    let load = nation.troops * f32::from(commit) / 100.0 * 0.85;
    let owner = world.owner();
    // (distance, shore, holder)
    let mut shores: Vec<(f32, u32, NationId)> = Vec::new();
    for mass in &ctx.geo.masses {
        for &(cell, _) in &mass.shores {
            let held = owner[cell as usize];
            if held == 0 || held == me.id || world.allied(me.id, held) {
                continue;
            }
            if load < ctx.board.get(held).troops * 0.6 {
                continue;
            }
            let far = ports
                .iter()
                .map(|&p| ctx.geo.distance(p, cell))
                .fold(f32::MAX, f32::min);
            shores.push((far, cell, held));
        }
    }
    shores.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)));
    let step = (shores.len() / TRIES).max(1);
    let from = me.rng.range(0, step as u32) as usize;
    for &(_, cell, held) in shores.iter().skip(from).step_by(step).take(TRIES) {
        let command = Command::LaunchBoat {
            cell,
            percent: Some(85),
        };
        if check(world, me.id, &command).is_ok() {
            // Raised first, so that the boat is loaded from the larger pool.
            ctx.order(me.id, Command::SetCommitment(commit));
            ctx.order(me.id, command);
            me.next_landing = tick + 200;
            me.last_progress = tick;
            let name = world.nation(held).map_or("", |n| n.name);
            me.intent = super::Intent {
                stance: Stance::Attacking,
                target: Some(held),
                reason: format!("Invading {name} by sea: there is no other way in"),
                exception: None,
            };
            return;
        }
    }
}

/// Finishing off a nation that survives only in scraps beyond the land war.
fn mop_up(ctx: &mut Ctx, me: &mut Mind, ports: &[u32], committed: f32) -> bool {
    let world = ctx.world;
    let tick = world.tick();
    if tick < me.next_landing || ctx.board.seconds < 420.0 {
        return false;
    }
    let mine = ctx.board.get(me.id).land;
    for other in 1..=world.nations().len() as NationId {
        let theirs = ctx.board.get(other);
        if other == me.id
            || !theirs.alive
            || theirs.land > 2_500
            || theirs.land * 4 > mine
            || world.allied(me.id, other)
            || world.border_length(me.id, other) > 0
            || me.shun[usize::from(other)] > tick
        {
            continue;
        }
        let border = world.border_cells(other);
        let step = (border.len() / 40).max(1);
        // The shore nearest one of our ports.
        let mut shores: Vec<(f32, u32)> = border
            .iter()
            .step_by(step)
            .map(|&c| {
                let far = ports
                    .iter()
                    .map(|&p| ctx.geo.distance(p, c))
                    .fold(f32::MAX, f32::min);
                (far, c)
            })
            .collect();
        shores.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)));
        let load = (theirs.troops * 0.8).max(2_000.0).min(committed * 0.8);
        for &(_, cell) in shores.iter().take(TRIES) {
            let command = Command::LaunchBoat {
                cell,
                percent: Some(share(load, committed)),
            };
            if ctx.order(me.id, command) {
                me.next_landing = tick + 300;
                me.shun[usize::from(other)] = tick + 600;
                let name = world.nation(other).map_or("", |n| n.name);
                me.intent = super::Intent {
                    stance: Stance::Attacking,
                    target: Some(other),
                    reason: format!("Hunting down the last of {name}"),
                    exception: None,
                };
                return true;
            }
        }
    }
    false
}

/// A second front from the sea, where the defender cannot meet it.
fn invade(ctx: &mut Ctx, me: &mut Mind, ports: &[u32], committed: f32) {
    let world = ctx.world;
    let Some(nation) = world.nation(me.id) else {
        return;
    };
    let tick = world.tick();
    let fill = nation.troops / nation.max_troops().max(1.0);
    // With the field nearly clear there is nothing to wait for.
    let endgame = ctx.board.living <= 4 || ctx.board.seconds > 1500.0;
    // With few left and no frontier to fight on, everything goes by sea.
    let isolated = !world
        .neighbours(me.id)
        .any(|n| n.nation != 0 && !world.allied(me.id, n.nation));
    if endgame && isolated && fill > 0.7 {
        assault(ctx, me, ports);
        return;
    }
    // Only with an army to spare, and more readily when the land war is stuck.
    let stuck = tick.saturating_sub(me.last_progress) > 1200;
    let fronts = ctx.board.get(me.id).attacking.count_ones();
    if fill < 0.55
        || ctx.board.seconds < 420.0
        || (fronts > 0 && !stuck && !endgame)
        || tick < me.next_landing
    {
        return;
    }
    // The same patience as on land.
    let urge = super::war::urge(ctx, me, false);
    if !endgame && me.rng.next_f32() >= urge {
        return;
    }
    let load = committed * 0.7;
    let owner = world.owner();
    let mut shores: Vec<(f32, u32, NationId)> = Vec::new();
    for mass in &ctx.geo.masses {
        for &(cell, _) in &mass.shores {
            let held = owner[cell as usize];
            if held == 0 || held == me.id || world.allied(me.id, held) {
                continue;
            }
            let theirs = ctx.board.get(held);
            if me.shun[usize::from(held)] > tick
                || super::war::crowded(world, ctx.board, &me.skill, ctx.warred, held, false)
            {
                continue;
            }
            // What would be met ashore: a share of their pool.
            let meet = theirs.troops * 0.5 / (1.0 + theirs.attacked_by.count_ones() as f32);
            let ratio = load / meet.max(1.0);
            if ratio < STALL_RATIO * 1.3 {
                continue;
            }
            let far = ports
                .iter()
                .map(|&p| ctx.geo.distance(p, cell))
                .fold(f32::MAX, f32::min);
            let leader =
                if me.skill.coalition && held == ctx.board.leader && ctx.board.leader_share > 0.4 {
                    2.0
                } else {
                    1.0
                };
            shores.push((leader * ratio.min(4.0) / (far + 120.0), cell, held));
        }
    }
    shores.sort_by(|a, b| b.0.total_cmp(&a.0).then(a.1.cmp(&b.1)));
    for &(_, cell, held) in shores.iter().take(TRIES) {
        let command = Command::LaunchBoat {
            cell,
            percent: Some(70),
        };
        if check(world, me.id, &command).is_ok() {
            ctx.order(me.id, command);
            me.shun[usize::from(held)] = tick + 600;
            me.next_landing = tick + if endgame { 300 } else { 900 };
            me.last_progress = tick;
            let name = world.nation(held).map_or("", |n| n.name);
            me.intent = super::Intent {
                stance: Stance::Attacking,
                target: Some(held),
                reason: format!("Landing in {name}: a front it cannot watch"),
                exception: None,
            };
            return;
        }
    }
}
