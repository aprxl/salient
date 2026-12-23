//! Tanks, warships and strikes: what gold buys once the realm is built.

use crate::Verdict;
use crate::balance::{
    FLAK_MISSILE, FLAK_NUKE, FLAK_RADIUS, SILO_RANGE, SILO_RANGE_PER_LEVEL, TANK_RADIUS,
    WARSHIP_RANGE, outpost_radius,
};
use crate::command::{Command, Refusal, check};
use crate::state::{NationId, Target, World};
use crate::systems::buildings::{BuildingId, BuildingKind};
use crate::systems::strikes::StrikeKind;
use crate::systems::units::UnitKind;

use super::war::Threat;
use super::{Ctx, Mind, Stance};

/// Enemy buildings considered as aiming points.
const AIMS: usize = 24;
/// Every how many openings a nation with the silos for it saves for a nuke
/// instead of firing.
const SAVING: u64 = 5;

/// The nation most worth hurting now, if any.
pub(super) fn enemy(ctx: &Ctx, me: &Mind, threat: Option<Threat>) -> Option<NationId> {
    let world = ctx.world;
    let foe = |id: NationId| id != me.id && !world.allied(me.id, id) && ctx.board.get(id).alive;
    let leader = ctx.board.leader;
    if me.skill.coalition && ctx.board.leader_share > 0.4 && foe(leader) {
        return Some(leader);
    }
    if let Some(t) = threat {
        return Some(t.by);
    }
    let attacking = world.attacks().iter().find_map(|a| match a.target {
        Target::Nation(t) if a.attacker == me.id => Some(t),
        _ => None,
    });
    if attacking.is_some() {
        return attacking;
    }
    // With few left, or a neighbour in the way, the strongest rival.
    let few = ctx.board.living <= 4;
    (1..=world.nations().len() as NationId)
        .filter(|&id| foe(id) && (few || world.border_length(me.id, id) > 0))
        .max_by(|&a, &b| {
            let rank = |id: NationId| {
                ctx.board.get(id).troops * (1.0 + me.grudge[usize::from(id)].min(3.0) * 0.2)
            };
            rank(a).total_cmp(&rank(b))
        })
}

/// The rival a MIRV would be for: a runaway leader, else the strongest army
/// that is not a friend.
fn mirv_target(ctx: &Ctx, me: &Mind) -> Option<NationId> {
    let world = ctx.world;
    let mine = world.nation(me.id)?.troops;
    let foe = |id: NationId| id != me.id && !world.allied(me.id, id) && ctx.board.get(id).alive;
    let leader = ctx.board.leader;
    if ctx.board.leader_share > 0.35 && foe(leader) {
        return Some(leader);
    }
    (1..=world.nations().len() as NationId)
        .filter(|&id| foe(id) && ctx.board.get(id).troops > mine * 0.6)
        .max_by(|&a, &b| {
            let rank = |id: NationId| ctx.board.get(id).troops + ctx.board.get(id).land as f32;
            rank(a).total_cmp(&rank(b))
        })
}

/// Whether to hoard for a MIRV: the war has gone on long enough, or someone
/// is running away with it, and we have the silos.
pub(super) fn hoarding(ctx: &Ctx, me: &Mind) -> bool {
    let board = ctx.board;
    let runaway = board.leader != me.id && board.leader_share > 0.45;
    let endgame = (board.living <= 4 && board.seconds > 1500.0) || board.seconds > 1900.0;
    (me.skill.strikes || board.seconds > 1800.0)
        && ctx.world.tick() >= me.next_mirv
        && (runaway || endgame)
        && ctx.world.has_cluster(me.id, BuildingKind::Silo)
        && mirv_target(ctx, me).is_some()
}

pub(super) fn think(ctx: &mut Ctx, me: &mut Mind, threat: Option<Threat>) {
    // A novice finds the launch keys very late in the day.
    let armed = me.skill.strikes || ctx.board.seconds > 1500.0;
    if !armed {
        return;
    }
    if hoarding(ctx, me) {
        if me.thoughts.is_multiple_of(3) {
            launch_mirv(ctx, me);
        }
        return;
    }
    if ctx.board.get(me.id).count(BuildingKind::Silo) == 0 || ctx.world.tick() < me.next_strike {
        return;
    }
    let Some(target) = enemy(ctx, me, threat) else {
        return;
    };
    strike(ctx, me, target);
}

/// Whether a blast at `cell` would also burn our own or a friend's ground.
fn backfires(ctx: &Ctx, me: NationId, cell: u32, radius: u32) -> bool {
    let world = ctx.world;
    let (width, height) = (world.map().width as i32, world.map().height as i32);
    let (x, y) = (cell as i32 % width, cell as i32 / width);
    let r = radius as i32;
    // Every cell: a sliver of an ally's land is a betrayal all the same.
    (-r..=r).any(|dy| {
        (-r..=r).any(|dx| {
            let (nx, ny) = (x + dx, y + dy);
            if dx * dx + dy * dy > r * r || nx < 0 || ny < 0 || nx >= width || ny >= height {
                return false;
            }
            let owner = world.owner()[(ny * width + nx) as usize];
            owner == me || (owner != 0 && world.allied(me, owner))
        })
    })
}

/// A place worth a strike.
#[derive(Clone, Copy)]
struct Aim {
    worth: f32,
    cell: u32,
    /// Chance that a tower of theirs bursts it.
    stopped: f32,
}

/// The aiming points on `target` for this weapon, the best first. What stands
/// near our own frontier counts for most: hitting it opens a push.
fn aims(ctx: &Ctx, me: &Mind, target: NationId, kind: StrikeKind) -> Vec<Aim> {
    let world = ctx.world;
    let theirs: Vec<(u32, BuildingKind, u32)> = world
        .buildings()
        .iter()
        .filter(|b| b.owner == target)
        .map(|b| (b.cell, b.kind, b.level))
        .collect();
    let towers: Vec<(u32, u32)> = world
        .buildings()
        .iter()
        .filter(|b| b.owner == target && b.kind == BuildingKind::FlakTower && b.active())
        .map(|b| (b.cell, b.level))
        .collect();
    let radius = world.strike_quote(me.id, kind, None).radius;
    let step = theirs.len().div_ceil(AIMS).max(1);
    let width = world.map().width;
    let frontier: Vec<u32> = {
        let border = world.border_cells(target);
        let every = (border.len() / 200).max(1);
        border
            .iter()
            .step_by(every)
            .copied()
            .filter(|&c| {
                let owner = world.owner();
                [-4i64, 4, -4 * i64::from(width), 4 * i64::from(width)]
                    .iter()
                    .any(|&d| owner.get((i64::from(c) + d) as usize) == Some(&me.id))
            })
            .collect()
    };
    let mut found = Vec::new();
    for &(cell, ..) in theirs.iter().step_by(step) {
        let close = frontier
            .iter()
            .any(|&c| ctx.geo.distance(c, cell) < radius as f32 + 20.0);
        let worth: f32 = theirs
            .iter()
            .filter(|o| ctx.geo.distance(o.0, cell) <= radius as f32)
            .map(|&(_, k, level)| {
                let weight = match k {
                    BuildingKind::Outpost if close => 5.0,
                    BuildingKind::FlakTower if close => 4.0,
                    BuildingKind::Silo => 4.0,
                    BuildingKind::City | BuildingKind::Base => 2.0,
                    BuildingKind::Bank | BuildingKind::Factory => 1.5,
                    _ => 1.0,
                };
                weight * (level as f32 + 1.0)
            })
            .sum::<f32>()
            * if close { 2.5 } else { 1.0 };
        // What the best tower watching there would do about it.
        let mut stopped: f32 = 0.0;
        for &(tower, level) in &towers {
            if ctx.geo.distance(tower, cell) <= FLAK_RADIUS as f32 + radius as f32 * 0.7 {
                let by = level.clamp(1, 3) as usize - 1;
                stopped = stopped.max(match kind {
                    StrikeKind::Missile => FLAK_MISSILE[by],
                    StrikeKind::Nuke => FLAK_NUKE[by],
                    StrikeKind::Mirv => 0.0,
                });
            }
        }
        // A sure interception is money thrown away, and a nuke is too dear to
        // risk on much of one. Weak cover is there to be broken through.
        if stopped >= 0.99 || (kind == StrikeKind::Nuke && stopped > 0.3) {
            continue;
        }
        found.push(Aim {
            worth: worth * (1.0 - 0.7 * stopped),
            cell,
            stopped,
        });
    }
    found.sort_by(|a, b| b.worth.total_cmp(&a.worth).then(a.cell.cmp(&b.cell)));
    found
}

/// Whether a strike on `aim` may be sent, and would hurt nobody we mind.
fn clear(ctx: &Ctx, me: &Mind, kind: StrikeKind, cell: u32, radius: u32) -> bool {
    let world = ctx.world;
    check(world, me.id, &Command::Strike { kind, cell }).is_ok()
        // With room to spare: borders move while it flies. An ally caught in
        // it would make a traitor of us.
        && !backfires(ctx, me.id, cell, radius + radius / 2)
}

/// Gold this nation has already spoken for in this tick's orders.
fn spoken_for(ctx: &Ctx, me: NationId) -> f64 {
    let world = ctx.world;
    ctx.out
        .iter()
        .filter(|(id, _)| *id == me)
        .map(|&(_, command)| match command {
            Command::Build { kind, .. } => world.build_cost(me, kind),
            Command::Upgrade { id } => world.upgrade_cost(id).unwrap_or(0.0),
            Command::BuyUnit { kind, .. } => f64::from(world.unit_offer(me, kind).price),
            _ => 0.0,
        })
        .sum()
}

/// Our loaded silos: where each stands and how far it throws.
fn loaded(world: &World, me: NationId, kind: StrikeKind) -> Vec<(u32, f32)> {
    world
        .buildings()
        .iter()
        .filter(|b| {
            b.owner == me
                && b.kind == BuildingKind::Silo
                && b.active()
                && b.reload_until <= world.tick()
                && (kind == StrikeKind::Missile || b.clustered)
        })
        .map(|b| {
            let range = SILO_RANGE + SILO_RANGE_PER_LEVEL * b.level.saturating_sub(1) as f32;
            (b.cell, range)
        })
        .collect()
}

fn launch_mirv(ctx: &mut Ctx, me: &mut Mind) {
    let world = ctx.world;
    let Some(nation) = world.nation(me.id) else {
        return;
    };
    if nation.gold < world.strike_price(me.id, StrikeKind::Mirv) {
        return;
    }
    let Some(target) = mirv_target(ctx, me) else {
        return;
    };
    // One on the way is enough.
    if world.strikes().iter().any(|s| s.kind == StrikeKind::Mirv) {
        return;
    }
    let cell = world
        .buildings()
        .iter()
        .find(|b| b.owner == target)
        .map(|b| b.cell);
    let fired = cell.is_some_and(|cell| {
        ctx.order(
            me.id,
            Command::Strike {
                kind: StrikeKind::Mirv,
                cell,
            },
        )
    });
    if fired {
        let name = world.nation(target).map_or("", |n| n.name);
        me.last_progress = world.tick();
        // Once is a gamble; it is not a habit.
        me.next_mirv = world.tick() + 600 * u64::from(crate::balance::TICKS_PER_SECOND);
        me.shun[usize::from(target)] = 0;
        me.intent = super::Intent {
            stance: Stance::Attacking,
            target: Some(target),
            reason: format!("Everything on one card: a MIRV for {name}"),
            exception: None,
        };
    }
}

fn strike(ctx: &mut Ctx, me: &mut Mind, target: NationId) {
    let world = ctx.world;
    let Some(nation) = world.nation(me.id) else {
        return;
    };
    // Strikes are for a war being fought, not for every reload.
    let fighting = world.at_war(me.id, target);
    let runaway = target == ctx.board.leader && ctx.board.leader_share > 0.4;
    if !fighting && !runaway {
        return;
    }
    let name = world.nation(target).map_or("", |n| n.name);
    let mut gold = nation.gold - spoken_for(ctx, me.id);
    let pause = u64::from(me.skill.strike_pause) * u64::from(crate::balance::TICKS_PER_SECOND);
    let announce = |me: &mut Mind| {
        me.next_strike = world.tick() + pause;
        me.salvos += 1;
        me.say(Stance::Attacking, Some(target), || {
            format!("Bombarding {name}: its works are within range")
        });
    };

    // A nuke when the silos and the money are there for one.
    let nuke = world.strike_price(me.id, StrikeKind::Nuke);
    let grouped = world.has_cluster(me.id, BuildingKind::Silo);
    if grouped && gold >= nuke * f64::from(me.skill.reserve) {
        let radius = world.strike_quote(me.id, StrikeKind::Nuke, None).radius;
        let best = aims(ctx, me, target, StrikeKind::Nuke)
            .into_iter()
            .filter(|a| a.worth >= 12.0)
            .find(|a| clear(ctx, me, StrikeKind::Nuke, a.cell, radius));
        if let Some(aim) = best
            && ctx.order(
                me.id,
                Command::Strike {
                    kind: StrikeKind::Nuke,
                    cell: aim.cell,
                },
            )
        {
            announce(me);
            return;
        }
    }
    // Now and then it holds its fire to afford one.
    if grouped && me.salvos % SAVING == SAVING - 1 && gold >= nuke * 0.6 && gold < nuke * 1.5 {
        return;
    }

    let kind = StrikeKind::Missile;
    let price = world.strike_price(me.id, kind);
    // Keep some back for the rest of the realm.
    let spare = price * f64::from(me.skill.reserve - 1.0);
    let mut silos = loaded(world, me.id, kind);
    if silos.is_empty() || gold < price + spare {
        return;
    }
    let radius = world.strike_quote(me.id, kind, None).radius;
    let width = world.map().width;
    let mut hit: Vec<u32> = world
        .strikes()
        .iter()
        .filter(|s| s.owner == me.id)
        .map(|s| s.cell)
        .collect();
    let mut fired = 0;
    for aim in aims(ctx, me, target, kind) {
        if fired >= me.skill.salvo || aim.worth < 4.0 || gold < price + spare || silos.is_empty() {
            break;
        }
        if hit
            .iter()
            .any(|&c| ctx.geo.distance(c, aim.cell) <= radius as f32)
            || !clear(ctx, me, kind, aim.cell, radius)
        {
            continue;
        }
        // One is enough on open ground; a tower is beaten by sending more.
        let wanted = 1 + (aim.stopped * 3.0) as u32;
        for _ in 0..wanted {
            if fired >= me.skill.salvo || gold < price + spare {
                break;
            }
            // The launcher takes the loaded silo nearest the mark.
            let (x, y) = ((aim.cell % width) as f32, (aim.cell / width) as f32);
            let far = |silo: u32| ((silo % width) as f32 - x).hypot((silo / width) as f32 - y);
            let Some(at) = (0..silos.len())
                .filter(|&i| far(silos[i].0) <= silos[i].1)
                .min_by(|&a, &b| far(silos[a].0).total_cmp(&far(silos[b].0)))
            else {
                break;
            };
            if !ctx.order(
                me.id,
                Command::Strike {
                    kind,
                    cell: aim.cell,
                },
            ) {
                break;
            }
            silos.swap_remove(at);
            gold -= price;
            fired += 1;
        }
        hit.push(aim.cell);
    }
    if fired > 0 {
        announce(me);
    }
}

/// Answers to an outpost that holds a front up: a missile on it, or a tank
/// sent at it. Whether either is on the way.
pub(super) fn break_outpost(ctx: &mut Ctx, me: &mut Mind, foe: NationId) -> bool {
    let world = ctx.world;
    let Some(nation) = world.nation(me.id) else {
        return false;
    };
    // The post nearest to our side of the line.
    let frontier = world.border_cells(me.id);
    let step = (frontier.len() / 200).max(1);
    let near = |cell: u32| {
        frontier
            .iter()
            .step_by(step)
            .map(|&c| ctx.geo.distance(c, cell))
            .fold(f32::MAX, f32::min)
    };
    // Of those in reach of the line, the strongest first, then the nearest.
    let Some((_, _, post)) = world
        .buildings()
        .iter()
        .filter(|b| b.owner == foe && b.kind == BuildingKind::Outpost && b.active())
        .map(|b| (near(b.cell), b.level, b.cell))
        .filter(|&(far, level, _)| far <= outpost_radius(level) as f32 * 2.0)
        .min_by(|a, b| b.1.cmp(&a.1).then(a.0.total_cmp(&b.0)))
    else {
        return false;
    };
    let flying = world
        .strikes()
        .iter()
        .any(|s| s.owner == me.id && ctx.geo.distance(s.cell, post) < 8.0);
    if flying {
        return true;
    }
    let missile = Command::Strike {
        kind: StrikeKind::Missile,
        cell: post,
    };
    let radius = world.strike_quote(me.id, StrikeKind::Missile, None).radius;
    if me.skill.strikes
        && check(world, me.id, &missile).is_ok()
        && !backfires(ctx, me.id, post, radius)
        && ctx.order(me.id, missile)
    {
        return true;
    }
    if !me.skill.strikes {
        return false;
    }
    let tank = world.units().iter().find(|u| {
        u.owner == me.id
            && u.kind == UnitKind::Tank
            && world.land.body(world.cell_of(u.position)) == world.land.body(post)
    });
    if let Some(tank) = tank {
        return tank.moving() && tank.objective == Some(foe)
            || ctx.order(
                me.id,
                Command::MoveUnit {
                    id: tank.id,
                    cell: post,
                },
            );
    }
    let offer = world.unit_offer(me.id, UnitKind::Tank);
    if let (None, Some(at)) = (offer.refusal, offer.yard)
        && nation.gold >= f64::from(offer.price)
    {
        return ctx.order(
            me.id,
            Command::BuyUnit {
                kind: UnitKind::Tank,
                at,
            },
        );
    }
    false
}

/// The building of `of` worth driving at that lies nearest `from`.
fn prize(world: &World, of: NationId, from: [f32; 2], body: u32) -> Option<u32> {
    let width = world.map().width;
    let far = |c: u32| ((c % width) as f32 - from[0]).hypot((c / width) as f32 - from[1]);
    world
        .buildings()
        .iter()
        .filter(|b| b.owner == of && world.land.body(b.cell) == body)
        // Far enough on that there is ground to take on the way.
        .filter(|b| far(b.cell) > TANK_RADIUS)
        .map(|b| {
            // An outpost holds the whole front up: worth going further for.
            let pull = if b.kind == BuildingKind::Outpost {
                0.4
            } else {
                1.0
            };
            (far(b.cell) * pull, b.cell)
        })
        .min_by(|a, b| a.0.total_cmp(&b.0))
        .map(|b| b.1)
}

/// The cell of `of`'s border against `against`, on the landmass `body`,
/// closest to `from`.
fn nearest_front(
    world: &World,
    of: NationId,
    against: NationId,
    from: [f32; 2],
    body: u32,
) -> Option<u32> {
    let border = world.border_cells(of);
    let (width, height) = (world.map().width, world.map().height);
    let theirs = |cell: u32| world.owner()[cell as usize] == against;
    let far = |c: u32| {
        let dx = (c % width) as f32 - from[0];
        let dy = (c / width) as f32 - from[1];
        dx * dx + dy * dy
    };
    border
        .iter()
        .step_by((border.len() / 500).max(1))
        .copied()
        .filter(|&c| {
            let (x, y) = (c % width, c / width);
            (x > 3 && theirs(c - 3))
                || (x + 3 < width && theirs(c + 3))
                || (y > 3 && theirs(c - 3 * width))
                || (y + 3 < height && theirs(c + 3 * width))
        })
        .filter(|&c| world.land.body(c) == body)
        .min_by(|&a, &b| far(a).total_cmp(&far(b)).then(a.cmp(&b)))
}

/// Buys and directs tanks and warships.
pub(super) fn units(ctx: &mut Ctx, me: &mut Mind, threat: Option<Threat>) {
    let world = ctx.world;
    let attacking = world.attacks().iter().find_map(|a| match a.target {
        Target::Nation(t) if a.attacker == me.id => Some(t),
        _ => None,
    });
    // Tanks move with the attack from the moment it starts.
    let second_thought = me.thoughts.is_multiple_of(2);
    if me.skill.strikes && (attacking.is_some() || threat.is_some() || second_thought) {
        tanks(ctx, me, attacking, threat);
    }
    if !second_thought {
        return;
    }
    warships(ctx, me, threat.map(|t| t.by).or(attacking));
}

fn strongest_neighbour(ctx: &Ctx, me: NationId) -> Option<NationId> {
    ctx.world
        .neighbours(me)
        .filter(|n| n.nation != 0 && !ctx.world.allied(me, n.nation))
        .map(|n| n.nation)
        .max_by(|&a, &b| ctx.board.get(a).troops.total_cmp(&ctx.board.get(b).troops))
}

/// The outpost that sells tanks nearest to `foe`'s ground.
fn yard_near(world: &World, me: NationId, foe: NationId) -> Option<BuildingId> {
    let width = world.map().width;
    let at = |c: u32| ((c % width) as f32, (c / width) as f32);
    let border = world.border_cells(foe);
    let step = (border.len() / 100).max(1);
    let far = |yard: u32| {
        let (x, y) = at(yard);
        border
            .iter()
            .step_by(step)
            .map(|&c| (at(c).0 - x).hypot(at(c).1 - y))
            .fold(f32::MAX, f32::min)
    };
    world
        .buildings()
        .iter()
        .filter(|b| b.owner == me && b.kind == BuildingKind::Outpost && b.clustered && b.active())
        .map(|b| (far(b.cell), b.id))
        .min_by(|a, b| a.0.total_cmp(&b.0))
        .map(|b| b.1)
}

/// The wars most worth a tank, the even or stalled ones before those already
/// won.
fn fronts_for_tanks(world: &World, me: NationId) -> Vec<NationId> {
    let mut wars: Vec<(f32, NationId)> = world
        .attacks()
        .iter()
        .filter_map(|a| match a.target {
            Target::Nation(t) if a.attacker == me && world.at_war(me, t) => Some(t),
            _ => None,
        })
        .map(|t| {
            let odds = world.front_report(me, t).map_or(1.0, |r| r.ratio);
            ((odds - 1.2).abs(), t)
        })
        .collect();
    wars.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)));
    wars.into_iter().map(|w| w.1).take(2).collect()
}

/// Tanks lead the attack, or stand where the invasion comes in.
fn tanks(ctx: &mut Ctx, me: &mut Mind, attacking: Option<NationId>, threat: Option<Threat>) {
    let world = ctx.world;
    let id = me.id;
    let offer = world.unit_offer(id, UnitKind::Tank);
    let war = attacking.is_some() || threat.is_some();
    let Some(nation) = world.nation(id) else {
        return;
    };
    if let (None, Some(at)) = (offer.refusal, offer.yard)
        && ctx.board.seconds > 360.0
        && !hoarding(ctx, me)
        && offer.owned < if war { 4 } else { 2 }
        && nation.gold > f64::from(offer.price) * if war { 1.0 } else { 2.0 }
    {
        // Bought where it will be wanted, so that it is not late.
        let toward = attacking
            .or(threat.map(|t| t.by))
            .or_else(|| strongest_neighbour(ctx, id));
        let at = toward
            .and_then(|foe| yard_near(world, id, foe))
            .unwrap_or(at);
        ctx.order(
            id,
            Command::BuyUnit {
                kind: UnitKind::Tank,
                at,
            },
        );
    }
    if offer.owned == 0 {
        return;
    }
    let width = world.map().width;
    let foes = fronts_for_tanks(world, id);
    // Only an invasion that is getting through needs a tank to hold it.
    let invader = threat.map(|t| t.by).filter(|&by| {
        world
            .front_report(by, id)
            .is_some_and(|r| matches!(r.verdict, Verdict::Winning | Verdict::Overrunning))
    });
    // At peace they wait where trouble would most likely come from.
    let watch = (!war).then(|| strongest_neighbour(ctx, id)).flatten();
    let tanks: Vec<(u32, [f32; 2], bool, Option<NationId>)> = world
        .units()
        .iter()
        .filter(|u| u.owner == id && u.kind == UnitKind::Tank)
        .map(|u| (u.id, u.position, u.moving(), u.objective))
        .collect();
    for (i, &(unit, position, moving, objective)) in tanks.iter().enumerate() {
        // Already on its way into one of the wars: no turning back.
        if moving && objective.is_some_and(|o| foes.contains(&o)) && !(i == 0 && invader.is_some())
        {
            continue;
        }
        // One holds where the invasion comes in; the rest go forward.
        let guard = invader.filter(|_| i == 0).or(watch);
        // Only ground it can drive to: it may sit on another landmass.
        let body = world.land.body(world.cell_of(position));
        // Two by two, so that they are felt where they are.
        let foe = foes.get((i / 2) % foes.len().max(1)).copied();
        let cell = match (guard, foe) {
            (Some(by), _) => {
                if moving && objective.is_none() {
                    continue;
                }
                nearest_front(world, id, by, position, body)
            }
            // Something behind their lines, and a fresh one each time it
            // arrives: it drives up with the front and takes the ground
            // around it.
            (None, Some(foe)) => prize(world, foe, position, body)
                .or_else(|| nearest_front(world, foe, id, position, body)),
            (None, None) => None,
        };
        let Some(cell) = cell else {
            continue;
        };
        let dx = position[0] - (cell % width) as f32;
        let dy = position[1] - (cell / width) as f32;
        // Already standing by it.
        if dx.hypot(dy) < TANK_RADIUS * 0.5 {
            continue;
        }
        ctx.order(id, Command::MoveUnit { id: unit, cell });
    }
}

/// Warships patrol by themselves; spare ones raid the enemy's harbours or go
/// ahead of an invasion.
fn warships(ctx: &mut Ctx, me: &mut Mind, foe: Option<NationId>) {
    let world = ctx.world;
    if ctx.board.seconds < 300.0 || ctx.board.get(me.id).count(BuildingKind::Port) == 0 {
        return;
    }
    let Some(nation) = world.nation(me.id) else {
        return;
    };
    if hoarding(ctx, me) {
        return;
    }
    let offer = world.unit_offer(me.id, UnitKind::Warship);
    if offer.refusal == Some(Refusal::PortTooSmall) {
        // Make one port big enough to build them.
        let port = world
            .buildings()
            .iter()
            .filter(|b| b.owner == me.id && b.kind == BuildingKind::Port && b.ready_at.is_none())
            .max_by_key(|b| b.level);
        if let Some(port) = port {
            ctx.order(me.id, Command::Upgrade { id: port.id });
        }
        return;
    }
    let most = if me.skill.strikes { 2 } else { 1 };
    if let (None, Some(at)) = (offer.refusal, offer.yard)
        && offer.owned < most
        && nation.gold > f64::from(offer.price) * 2.0
    {
        ctx.order(
            me.id,
            Command::BuyUnit {
                kind: UnitKind::Warship,
                at,
            },
        );
    }
    // Where there is something for a second ship to do.
    let landing = world
        .boats()
        .iter()
        .filter(|b| b.owner == me.id)
        .map(|b| b.target)
        .next();
    let harbour = foe.filter(|&f| world.hostile(me.id, f)).and_then(|f| {
        world
            .buildings()
            .iter()
            .find(|b| b.owner == f && b.kind == BuildingKind::Port)
            .map(|b| b.cell)
    });
    let Some(goal) = landing.or(harbour) else {
        return;
    };
    let mut ships = world
        .units()
        .iter()
        .filter(|u| u.owner == me.id && u.kind == UnitKind::Warship);
    // The first stays on watch at home.
    ships.next();
    let Some(ship) = ships.find(|u| u.patrol || !u.moving()) else {
        return;
    };
    let width = world.map().width;
    let (x, y) = ((goal % width) as i32, (goal / width) as i32);
    if (ship.position[0] - x as f32).hypot(ship.position[1] - y as f32) < WARSHIP_RANGE {
        return;
    }
    for _ in 0..6 {
        let (nx, ny) = (
            x + me.rng.range(0, 19) as i32 - 9,
            y + me.rng.range(0, 19) as i32 - 9,
        );
        if nx < 0 || ny < 0 || nx >= width as i32 || ny >= world.map().height as i32 {
            continue;
        }
        let cell = ny as u32 * width + nx as u32;
        if ctx.order(me.id, Command::MoveUnit { id: ship.id, cell }) {
            return;
        }
    }
}
