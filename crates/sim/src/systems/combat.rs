//! Fronts (design section 5): the committed pool is shared between a nation's
//! fronts, strengths are compared, ground is taken and troops are lost.

use crate::balance::*;
use crate::event::Event;
use crate::state::{Attack, MAX_NATIONS, NationId, Pace, Target, Waste, World};

use super::buildings::BuildingKind;
use super::pockets::{Payer, has_pockets, overrun};
use super::territory::{gather, mean_weight, set_cell};
use super::units::UnitKind;

/// Marks a nation as fighting, taking the baseline when it comes from peace.
pub(crate) fn engage(world: &mut World, id: NationId) {
    let tick = world.tick;
    let nation = &mut world.nations[usize::from(id) - 1];
    nation.last_fight = tick;
    if nation.baseline.is_none() {
        nation.baseline = Some(nation.troops);
    }
}

/// The two parties of a front; waste has no second nation.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
struct Front {
    a: NationId,
    /// 0 for waste.
    b: NationId,
}

pub(crate) fn resolve(world: &mut World) {
    end_hopeless(world);
    keep_paces(world);
    let mut fronts: Vec<Front> = world
        .attacks
        .iter()
        .map(|attack| match attack.target {
            Target::Nation(t) => Front {
                a: attack.attacker.min(t),
                b: attack.attacker.max(t),
            },
            Target::Waste => Front {
                a: attack.attacker,
                b: 0,
            },
        })
        .collect();
    fronts.sort_unstable();
    fronts.dedup();
    // Beachheads are fronts of their own for the nation they are attacking.
    let beaches: Vec<(u32, NationId, NationId, f32)> = world
        .landings
        .iter()
        .filter_map(|l| {
            let target = l.target?;
            Some((
                l.serial,
                l.nation,
                target,
                l.front as f32 + MIN_FRONT_WEIGHT,
            ))
        })
        .collect();
    if fronts.is_empty() && beaches.is_empty() {
        return;
    }

    let weight = |world: &World, id: NationId, other: NationId| {
        let edges = if other == 0 {
            world.waste_border(id)
        } else {
            world.grid.contact(id, other)
        };
        edges as f32 + MIN_FRONT_WEIGHT
    };
    // Share every pool as it stands now, before anyone takes losses.
    let mut total = [0.0f32; MAX_NATIONS + 1];
    for front in &fronts {
        total[usize::from(front.a)] += weight(world, front.a, front.b);
        if front.b != 0 {
            total[usize::from(front.b)] += weight(world, front.b, front.a);
        }
    }
    for &(_, _, target, w) in &beaches {
        total[usize::from(target)] += w;
    }
    let mut pool = [0.0f32; MAX_NATIONS + 1];
    for nation in &world.nations {
        pool[usize::from(nation.id)] = nation.committed();
    }
    let share = |world: &World, id: NationId, other: NationId| {
        pool[usize::from(id)] * weight(world, id, other) / total[usize::from(id)]
    };
    let shares: Vec<(f32, f32)> = fronts
        .iter()
        .map(|f| {
            let second = if f.b == 0 {
                0.0
            } else {
                share(world, f.b, f.a)
            };
            (share(world, f.a, f.b), second)
        })
        .collect();

    for &(serial, nation, target, w) in &beaches {
        let defence = pool[usize::from(target)] * w / total[usize::from(target)];
        engage(world, nation);
        engage(world, target);
        fight_beach(world, serial, defence);
    }
    // Rotate so that no front is always resolved first.
    let count = fronts.len();
    if count == 0 {
        return;
    }
    for turn in 0..count {
        let n = (turn + world.tick as usize) % count;
        let (front, (sa, sb)) = (fronts[n], shares[n]);
        engage(world, front.a);
        if front.b == 0 {
            clear_waste(world, front.a, sa);
        } else {
            engage(world, front.b);
            super::diplomacy::note_war(world, front.a, front.b);
            fight(world, front.a, front.b, sa, sb);
        }
    }
    settle(world);
}

/// Drops orders that have nothing left to take.
fn end_hopeless(world: &mut World) {
    let World {
        attacks,
        grid,
        events,
        ..
    } = world;
    attacks.retain(|attack| {
        // Craters between the two keep a front open.
        let open = match attack.target {
            Target::Nation(t) => {
                grid.contact(attack.attacker, t) > 0 || grid.craters_of(attack.attacker, t)
            }
            Target::Waste => grid.contact(attack.attacker, super::territory::WASTE_CONTACT) > 0,
        };
        if !open {
            events.push(Event::AttackEnded {
                attacker: attack.attacker,
                target: attack.target,
            });
        }
        open
    });
}

/// Attack bonus of `x` against `y`.
fn surround_bonus(world: &World, x: NationId, y: NationId) -> f32 {
    if world.surrounded_by(y) == Some(x) {
        1.0 + SURROUND_BONUS
    } else {
        1.0
    }
}

/// Defence bonus of `x` against a much larger `y`.
pub(crate) fn comeback_bonus(world: &World, x: NationId, y: NationId) -> f32 {
    let land = |id: NationId| world.nations[usize::from(id) - 1].land.max(1) as f32;
    let ratio = land(y) / land(x);
    let ramp = (ratio - COMEBACK_FROM) / (COMEBACK_FULL - COMEBACK_FROM);
    1.0 + COMEBACK_BONUS * ramp.clamp(0.0, 1.0)
}

/// Cells of depth per second for a strength ratio and troop density.
pub(crate) fn advance_speed(ratio: f32, density: f32) -> f32 {
    if ratio <= STALL_RATIO || density < MIN_DENSITY {
        return 0.0;
    }
    let over = ratio - STALL_RATIO;
    // Past long odds it is a rout, and quicker still.
    let rout = ROUT_SPEED * (ratio - ROUT_RATIO).max(0.0);
    let speed = (MAX_ADVANCE * over / (over + HALF_SPEED_MARGIN) + rout).min(MAX_ADVANCE)
        * (density / FULL_DENSITY).min(1.0);
    if speed < MIN_ADVANCE { 0.0 } else { speed }
}

/// The troops `id` has on the front with `other`: its committed pool shared
/// by border length between all its fronts, this one included.
pub(crate) fn front_share(world: &World, id: NationId, other: NationId) -> f32 {
    let weight = |o: NationId| world.grid.contact(id, o) as f32 + MIN_FRONT_WEIGHT;
    let mut others = 0u64;
    for attack in &world.attacks {
        let against = match attack.target {
            Target::Nation(t) if attack.attacker == id => Some(t),
            Target::Nation(t) if t == id => Some(attack.attacker),
            Target::Waste if attack.attacker == id => Some(0),
            _ => None,
        };
        if let Some(o) = against {
            others |= 1 << o;
        }
    }
    others &= !(1 << other);
    let mut total = weight(other);
    for o in (0..=MAX_NATIONS as u8).filter(|&o| others >> o & 1 == 1) {
        total += if o == 0 {
            world.waste_border(id) as f32 + MIN_FRONT_WEIGHT
        } else {
            weight(o)
        };
    }
    total += world
        .landings
        .iter()
        .filter(|l| l.target == Some(id))
        .map(|l| l.front as f32 + MIN_FRONT_WEIGHT)
        .sum::<f32>();
    world.nation(id).map_or(0.0, |n| n.committed()) * weight(other) / total
}

/// How fast ground goes on one front, by whose tank is near it.
#[derive(Clone, Copy)]
pub(crate) struct Speeds {
    pub plain: f32,
    /// Near the attacker's tank.
    pub assault: f32,
    /// Near the defender's.
    pub guarded: f32,
    /// Within reach of one of the defender's outposts, by its level.
    pub posted: [f32; 3],
}

impl Speeds {
    pub(crate) fn new(ratio: f32, density: f32) -> Self {
        Self {
            plain: advance_speed(ratio, density),
            assault: advance_speed(ratio * TANK_ASSAULT, density),
            guarded: advance_speed(ratio / TANK_GUARD, density),
            posted: OUTPOST_ODDS.map(|odds| advance_speed(ratio / odds, density)),
        }
    }
}

/// One tick of the front between two nations; `sa` and `sb` are their shares
/// of committed troops.
fn fight(world: &mut World, a: NationId, b: NationId, sa: f32, sb: f32) {
    let momentum = |world: &World, x: NationId, y: NationId| {
        world
            .attacks
            .iter()
            .find(|o| o.attacker == x && o.target == Target::Nation(y))
            .map(|o| o.momentum)
    };
    let (ma, mb) = (momentum(world, a, b), momentum(world, b, a));
    let (a_attacks, b_attacks) = (ma.is_some(), mb.is_some());
    // Strengths for attrition: each side's bonus in the role it has.
    let bonus = |x: NationId, y: NationId, mine: Option<f32>, attacked: bool| {
        let attack = mine.map_or(1.0, |m| surround_bonus(world, x, y) * (1.0 + m));
        let defence = if attacked {
            comeback_bonus(world, x, y)
        } else {
            1.0
        };
        attack * defence
    };
    let ea = sa * bonus(a, b, ma, b_attacks);
    let eb = sb * bonus(b, a, mb, a_attacks);
    let engaged = ea.min(eb);
    let mut bled = [0.0f32; 2];
    if engaged > 0.0 {
        let ratio = |x: f32, y: f32| (x / y).min(ATTRITION_RATIO_CAP);
        let border = world.grid.contact(a, b).max(1) as f32;
        let moving = |attacks: bool, own: f32, theirs: f32| {
            attacks && advance_speed(own / theirs.max(1.0), own / border) > 0.0
        };
        // A moving front favours the stronger. A deadlock bleeds both in
        // proportion, so that it costs dearly without tipping by itself.
        let [from_a, from_b] = if moving(a_attacks, ea, eb) || moving(b_attacks, eb, ea) {
            [ratio(eb, ea), ratio(ea, eb)].map(|r| ATTRITION * engaged * r)
        } else {
            [ea, eb].map(|own| DEADLOCK_ATTRITION * own * (engaged / ea.max(eb)))
        };
        bled = [lose(world, a, from_a * DT), lose(world, b, from_b * DT)];
    }

    let mut order = [
        (a, b, sa, sb, a_attacks, bled),
        (b, a, sb, sa, b_attacks, [bled[1], bled[0]]),
    ];
    if world.tick % 2 == 1 {
        order.swap(0, 1);
    }
    for (x, y, sx, sy, attacks, [mine, theirs]) in order {
        if !attacks {
            continue;
        }
        let momentum = momentum(world, x, y).unwrap_or(0.0);
        let strength = sx * surround_bonus(world, x, y) * (1.0 + momentum);
        let resistance = sy * comeback_bonus(world, y, x);
        let border = world.grid.contact(x, y);
        let ratio = strength / resistance.max(1.0);
        let cap = pace(world, x, y).map_or(ratio * PACE_SLACK, |p| p.cap);
        let speeds = Speeds::new(
            ratio.min(paced(world, x, y, cap)),
            strength / border.max(1) as f32,
        );
        let tanked = world
            .units
            .iter()
            .any(|u| u.kind == UnitKind::Tank && (u.owner == x || u.owner == y));
        let moving = speeds.plain > 0.0 || tanked && speeds.assault > 0.0;
        // Their undefended pockets fall even where the front does not move.
        let pockets = has_pockets(world, y);
        if moving || pockets {
            gather(world, x, Target::Nation(y), None);
        }
        let overrun = overrun(world, x, y, Payer::Nation);
        let taken = if moving {
            pull(world, x, y);
            // Ground taken against long odds costs far more.
            let opposition = 1.0 / ratio.min(paced(world, x, y, cap)).max(0.5);
            let terms = terms(world, x, y);
            take(world, x, y, speeds, opposition, terms, None)
        } else {
            Taken::default()
        };
        let tick = world.tick;
        if let Some(attack) = world
            .attacks
            .iter_mut()
            .find(|o| o.attacker == x && o.target == Target::Nation(y))
        {
            attack.attacker_strength = strength;
            attack.defender_strength = resistance;
            attack.border = border;
            attack.pace_cap = cap;
            attack.attacker_losses += mine + taken.paid;
            attack.defender_losses += theirs + taken.toll;
            let step = MOMENTUM_MAX * DT / MOMENTUM_SECONDS;
            attack.momentum = if taken.cells > 0 {
                (attack.momentum + step).min(MOMENTUM_MAX)
            } else if speeds.plain > 0.0 {
                attack.momentum
            } else {
                (attack.momentum - step).max(0.0)
            };
            attack.demand = taken.demand;
            record(attack, taken.cells, tick);
            attack.captured += overrun;
            if overrun > 0 {
                attack.last_capture = tick;
            }
        }
    }
}

/// The cap, raised as the front eats into what they had: a collapse quickens.
pub(crate) fn paced(world: &World, x: NationId, y: NationId, cap: f32) -> f32 {
    let captured = world
        .attacks
        .iter()
        .find(|o| o.attacker == x && o.target == Target::Nation(y))
        .map_or(0, |o| o.captured);
    let left = world.nation(y).map_or(0, |n| n.land);
    cap * (1.0 + PACE_GAIN * captured as f32 / (captured + left).max(1) as f32)
}

pub(crate) fn pace(world: &World, x: NationId, y: NationId) -> Option<&Pace> {
    world
        .paces
        .iter()
        .find(|p| p.attacker == x && p.target == y)
}

/// What a change in moves the cap: the two sliders, a strike on the defender,
/// encirclement, and who else is fighting either side. The pair's own orders
/// are left out, so that cancelling and re-ordering changes nothing.
fn pace_key(world: &World, x: NationId, y: NationId) -> [u64; 3] {
    let mut others = 0u64;
    for attack in &world.attacks {
        let a = attack.attacker;
        let t = match attack.target {
            Target::Nation(t) => t,
            Target::Waste => 0,
        };
        let own = a == x && t == y || a == y && t == x;
        if !own && (a == x || a == y || t == x || t == y) {
            let pair = u64::from(a) << 8 | u64::from(t);
            // Order does not matter to a sum.
            others = others.wrapping_add((pair + 1).wrapping_mul(0x9E37_79B9_7F4A_7C15));
        }
    }
    let nation = |id| world.nation(id);
    let commitment = |id| nation(id).map_or(0, |n| u64::from(n.commitment));
    let struck = nation(y).map_or(0, |n| u64::from(n.struck));
    let surrounded = u64::from(world.surrounded_by(y) == Some(x));
    [
        commitment(x) | commitment(y) << 8,
        struck << 1 | surrounded,
        others,
    ]
}

/// The odds of `x` against `y` as they stand, momentum aside.
fn odds(world: &World, x: NationId, y: NationId) -> f32 {
    let strength = front_share(world, x, y) * surround_bonus(world, x, y);
    let resistance = front_share(world, y, x) * comeback_bonus(world, y, x);
    (strength / resistance.max(1.0)).clamp(0.01, 100.0)
}

/// Opens and ages the pace of every war, and moves a cap by exactly as much as
/// whatever changed has moved the odds.
fn keep_paces(world: &mut World) {
    let tick = world.tick;
    for n in 0..world.attacks.len() {
        let attack = world.attacks[n];
        let Target::Nation(y) = attack.target else {
            continue;
        };
        let x = attack.attacker;
        if pace(world, x, y).is_none() {
            let odds = odds(world, x, y);
            world.paces.push(Pace {
                attacker: x,
                target: y,
                cap: odds * PACE_SLACK,
                odds,
                key: pace_key(world, x, y),
                last_order: tick,
                land: world.nations[usize::from(y) - 1].land,
                density: {
                    let n = &world.nations[usize::from(y) - 1];
                    n.troops / n.land.max(1) as f32
                },
                size: world.nations[usize::from(y) - 1].max_troops()
                    / world.nations[usize::from(x) - 1].max_troops().max(1.0),
                defence: world.nations[usize::from(y) - 1].commitment,
            });
        }
    }
    let mut at = 0;
    while at < world.paces.len() {
        let mut p = world.paces[at];
        let (x, y) = (p.attacker, p.target);
        if world.is_attacking(x, Target::Nation(y)) || world.is_attacking(y, Target::Nation(x)) {
            p.last_order = tick;
        }
        let alive = |id| world.nation(id).is_some_and(|n| n.alive);
        if tick - p.last_order > PACE_MEMORY || !alive(x) || !alive(y) {
            world.paces.remove(at);
            continue;
        }
        let now = odds(world, x, y);
        let key = pace_key(world, x, y);
        if key != p.key {
            // A slider alone moves the odds by exactly its own change, so
            // nudging it back and forth comes out where it began.
            let moved = if key[1..] == p.key[1..] {
                let slider = |k: u64, at: u32| (k >> at & 0xFF).max(1) as f32;
                let change = |at| slider(key[0], at) / slider(p.key[0], at);
                change(0) / change(8)
            } else {
                now / p.odds
            };
            p.cap = (p.cap * moved).clamp(0.01, 100.0);
            // A defender who digs in harder also stops the attack's run.
            if key[0] >> 8 > p.key[0] >> 8 {
                for order in &mut world.attacks {
                    if order.attacker == x && order.target == Target::Nation(y) {
                        order.momentum = 0.0;
                    }
                }
            }
            p.key = key;
        }
        p.odds = now;
        world.paces[at] = p;
        at += 1;
    }
}

/// Takes troops from a nation's committed pool and says how many went.
fn lose(world: &mut World, id: NationId, troops: f32) -> f32 {
    let nation = &mut world.nations[usize::from(id) - 1];
    let before = nation.troops;
    nation.bleed(troops);
    before - nation.troops
}

/// A tank sent against `y` draws the front towards itself.
fn pull(world: &mut World, x: NationId, y: NationId) {
    let spears: Vec<[f32; 2]> = world
        .units
        .iter()
        .filter(|u| u.owner == x && u.kind == UnitKind::Tank && u.objective == Some(y))
        .map(|u| u.position)
        .collect();
    if spears.is_empty() {
        return;
    }
    let width = world.map.width;
    for (cell, weight) in &mut world.work.cells {
        let at = [(*cell % width) as f32 + 0.5, (*cell / width) as f32 + 0.5];
        let near = spears
            .iter()
            .map(|s| (s[0] - at[0]).hypot(s[1] - at[1]))
            .fold(f32::INFINITY, f32::min);
        *weight *= 1.0 + TANK_PULL * (1.0 - near / TANK_PULL_RANGE).max(0.0);
    }
}

fn record(attack: &mut crate::state::Attack, taken: u32, tick: u64) {
    attack.captured += taken;
    attack.rate += (taken as f32 / DT - attack.rate) * 0.1;
    if taken > 0 {
        attack.last_capture = tick;
    }
}

/// One tick of a beachhead's own front against its target.
fn fight_beach(world: &mut World, serial: u32, defence: f32) {
    let Some(index) = world.landings.iter().position(|l| l.serial == serial) else {
        return;
    };
    let landing = world.landings[index];
    let Some(target) = landing.target else { return };
    let x = landing.nation;
    gather(world, x, Target::Nation(target), Some(serial));
    let front = world.work.cells.len() as u32;
    let resistance = defence * comeback_bonus(world, target, x);
    let engaged = landing.troops.min(resistance);
    if front > 0 && engaged > 0.0 {
        let ratio = |a: f32, b: f32| (a / b).min(ATTRITION_RATIO_CAP);
        let rate = ATTRITION * DT * engaged;
        world.landings[index].troops -=
            (rate * ratio(resistance, landing.troops)).min(landing.troops);
        lose(world, target, rate * ratio(landing.troops, resistance));
    }
    let overrun = overrun(world, x, target, Payer::Landing(index));
    let strength = world.landings[index].troops;
    let speeds = Speeds::new(
        strength / resistance.max(1.0),
        strength / front.max(1) as f32,
    );
    let taken = overrun
        + if speeds.plain > 0.0 && front > 0 {
            let opposition = resistance / strength;
            take(
                world,
                x,
                target,
                speeds,
                opposition,
                Terms::NONE,
                Some(index),
            )
            .cells
        } else {
            0
        };
    let tick = world.tick;
    let landing = &mut world.landings[index];
    landing.front = front;
    if taken > 0 {
        landing.last_action = tick;
    }
    if front == 0 || tick - landing.last_action >= SETTLE_TICKS {
        landing.target = None;
        landing.last_action = tick;
        world
            .events
            .push(Event::BeachheadSettled { nation: x, target });
    }
}

/// What a tick's advance took and cost.
#[derive(Clone, Copy, Default)]
struct Taken {
    cells: u32,
    /// How many would have gone with nothing to hold the advance back.
    demand: f32,
    paid: f32,
    toll: f32,
}

/// Limits on one front's advance.
#[derive(Clone, Copy)]
struct Terms {
    /// Most cells all the target's attackers together may take this tick,
    /// and how many the others would take if nothing held them.
    cells: f32,
    others: f32,
    /// Extra price of each, in troops: storming a smaller nation is not free.
    storm: f32,
}

impl Terms {
    const NONE: Self = Self {
        cells: f32::INFINITY,
        others: 0.0,
        storm: 0.0,
    };
}

/// Seconds `y` takes to fall at the least before this one attacker: by the
/// two sliders, or by size if `y` is much the smaller. `all_in` asks what it
/// would be were that attacker committing everything.
fn fall_seconds(world: &World, p: &Pace, all_in: Option<NationId>) -> f32 {
    let slider = |id| {
        world.nation(id).map_or(1.0, |n| {
            let percent = if all_in == Some(id) {
                100
            } else {
                n.commitment
            };
            f32::from(percent.max(1))
        })
    };
    let odds = slider(p.attacker) / slider(p.target);
    let by_odds = (FALL_AT_NO_ODDS - FALL_PER_ODDS * odds).clamp(FALL_PEER, FALL_SLOWEST);
    let by_size = (FALL_PER_SIZE * p.size.min(0.5)).max(FALL_LEAST);
    let peer = ((p.size - 0.5) / (STORM_UNTIL - 0.5)).clamp(0.0, 1.0);
    // Blended as rates, so a little over half size is still nearly half size.
    1.0 / ((1.0 - peer) / by_size + peer / by_odds)
}

/// However the odds and bonuses compound, a nation does not vanish: there is a
/// most it can lose in a second, to all its attackers together. The strongest
/// of them sets it, or a second front does; another attacker or a higher slider
/// can only raise it, and raising its own slider lowers it at once.
///
/// In cells per second; `all_in` as for [`fall_seconds`].
pub(super) fn collapse_rate(world: &World, y: NationId, all_in: Option<NationId>) -> f32 {
    let slider = |id| {
        world.nation(id).map_or(0.0, |n| {
            let percent = if all_in == Some(id) {
                100
            } else {
                n.commitment
            };
            f32::from(percent)
        })
    };
    let defence = slider(y).max(1.0);
    let (mut rate, mut land) = (0.0f32, 0);
    // What the attackers weigh against it, together and the heaviest of them.
    let (mut weight, mut heaviest) = (0.0, 0.0f32);
    for a in &world.attacks {
        if a.target != Target::Nation(y) {
            continue;
        }
        let Some(q) = pace(world, a.attacker, y) else {
            continue;
        };
        // Scraps of ground are not a nation's collapse.
        let alone = q.land as f32 / fall_seconds(world, q, all_in);
        rate = rate.max(alone.max(FALL_SCRAPS));
        land = land.max(q.land);
        let against = slider(a.attacker) / (defence * q.size.max(0.01));
        weight += against;
        heaviest = heaviest.max(against);
    }
    // Fighting on two fronts it can be brought down as fast as its own slider
    // allows, the sooner the more the others weigh beside the heaviest.
    let second = (weight - heaviest).min(1.0);
    rate.max(land as f32 / (FALL_TWO_FRONTS * defence) * second)
}

/// Cells per second the attacks on `y` would take with nothing to hold them.
pub(super) fn demand_on(world: &World, y: NationId) -> f32 {
    let on_y = |a: &&Attack| a.target == Target::Nation(y);
    world
        .attacks
        .iter()
        .filter(on_y)
        .map(|a| a.demand)
        .sum::<f32>()
        / DT
}

fn terms(world: &World, x: NationId, y: NationId) -> Terms {
    let Some(p) = pace(world, x, y).copied() else {
        return Terms::NONE;
    };
    let small = ((STORM_UNTIL - p.size) / (STORM_UNTIL - 0.5)).clamp(0.0, 1.0);
    let others = world
        .attacks
        .iter()
        .filter(|a| a.target == Target::Nation(y) && a.attacker != x)
        .filter(|a| pace(world, a.attacker, y).is_some())
        .fold(0.0, |sum, a| sum + a.demand);
    Terms {
        cells: collapse_rate(world, y, None) * DT,
        others,
        storm: STORM_COST * p.density * small,
    }
}

/// What stands between one candidate cell and falling.
#[derive(Clone, Copy)]
struct CellOdds {
    /// Cells of depth per second it goes at.
    pace: f32,
    /// Multiplier on time and (half as much) on price.
    hold: f32,
    spear: bool,
    supply: f32,
    garrison: Option<usize>,
    crossing: Option<(f32, f32)>,
}

fn odds_of(
    world: &World,
    ground: &Ground,
    speeds: &Speeds,
    cell: u32,
    landing: Option<usize>,
) -> CellOdds {
    let x = ground.attacker;
    let i = cell as usize;
    let terrain = world.map.terrain[i];
    let waste = world.grid.waste[i];
    // A landed force still on its ground makes it slower and dearer.
    let garrison = match world.grid.beach[i] {
        0 => None,
        serial => world.landings.iter().position(|l| l.serial == serial),
    };
    let held = garrison.map_or(1.0, |g| {
        let attacker = match landing {
            Some(l) => world.landings[l].troops,
            None => world.nations[usize::from(x) - 1].committed(),
        };
        (1.0 + world.landings[g].troops / attacker.max(1.0)).min(GARRISON_HOLD_CAP)
    });
    let at = ground.at(world, cell);
    // Defences do not stack: the strongest counts.
    let mut hold = held.max(at.outpost).max(at.homeland);
    let mut speed = match at.post {
        0 => speeds.plain,
        level => speeds.posted[usize::from(level) - 1],
    };
    match (at.spear, at.guard) {
        (true, false) => {
            speed = speeds.assault;
            hold = 1.0 + (hold - 1.0) * TANK_PIERCES;
        }
        (false, true) => speed = speeds.guarded,
        _ => {}
    }
    // Craters left in their land are part of the front.
    let crossing = match waste {
        Waste::None => None,
        Waste::Wasteland => Some((WASTE_SPEED, WASTE_COST)),
        Waste::Nuclear => Some((NUCLEAR_SPEED, NUCLEAR_COST)),
    };
    if let Some((through, _)) = crossing {
        speed = through;
        hold = 1.0;
    }
    // Cut-off land defends at a fraction: it falls faster and cheaper.
    CellOdds {
        pace: speed * terrain_speed(terrain) / (at.supply * hold),
        hold,
        spear: at.spear,
        supply: at.supply,
        garrison,
        crossing,
    }
}

/// Takes ground from `y` for `x` out of the already gathered candidates,
/// paying for each cell from the pool or from a landed force.
fn take(
    world: &mut World,
    x: NationId,
    y: NationId,
    speeds: Speeds,
    opposition: f32,
    terms: Terms,
    landing: Option<usize>,
) -> Taken {
    let mut total = Taken::default();
    if world.work.cells.is_empty() {
        return total;
    }
    let (xi, yi) = (usize::from(x) - 1, usize::from(y) - 1);
    let defender = &world.nations[yi];
    let density = defender.troops / defender.land.max(1) as f32;
    let resist = (opposition * opposition * 1.8).min(1.5);
    let cost = CAPTURE_COST_FLAT + CAPTURE_COST_DENSITY * density * resist;
    let toll = DEFENDER_CELL_LOSS * density;
    let per_cell = DT / mean_weight(&world.work);
    let ground = Ground::new(world, x, y);
    // What stands against each candidate, looked at once: the sum says how
    // many would fall, to thin them evenly if that is too many.
    let mut expected = 0.0;
    let looked: Vec<CellOdds> = world
        .work
        .cells
        .iter()
        .map(|&(cell, weight)| {
            let odds = odds_of(world, &ground, &speeds, cell, landing);
            expected += (weight * per_cell * odds.pace).min(1.0);
            odds
        })
        .collect();
    let thin = (terms.cells / (expected + terms.others).max(1e-6)).min(1.0);
    total.demand = expected;
    for (n, odds) in looked.into_iter().enumerate() {
        let (cell, weight) = world.work.cells[n];
        let i = cell as usize;
        let CellOdds {
            pace,
            hold,
            spear,
            supply,
            garrison,
            crossing,
        } = odds;
        let terrain = world.map.terrain[i];
        let chance = weight * per_cell * pace * thin;
        if world.rng.next_f32() >= chance {
            continue;
        }
        let price = match crossing {
            Some((_, cost)) => cost,
            None => {
                let near = if spear { TANK_PRICE_FACTOR } else { 1.0 };
                cost * terrain_loss(terrain) * supply * (1.0 + hold) * 0.5 * near + terms.storm
            }
        };
        match landing {
            Some(l) => {
                if world.landings[l].troops < price {
                    break;
                }
                world.landings[l].troops -= price;
            }
            None => {
                if world.nations[xi].committed() < price {
                    break;
                }
                world.nations[xi].bleed(price);
            }
        }
        total.paid += price;
        if crossing.is_none() {
            total.toll += lose(world, y, toll);
        }
        if let Some(g) = garrison {
            let force = &mut world.landings[g];
            force.troops = (force.troops - price * 0.5).max(0.0);
            force.last_action = world.tick;
        }
        set_cell(world, i, x, Waste::None);
        if let Some(l) = landing {
            super::landing::tag(world, i, l);
        }
        total.cells += 1;
    }
    total
}

/// What shapes the defence of the ground `y` holds against `x`.
pub(crate) struct Ground {
    attacker: NationId,
    /// Where they stand and their level.
    outposts: Vec<(u32, u8)>,
    home: u32,
    spears: Vec<[f32; 2]>,
    guards: Vec<[f32; 2]>,
}

/// The same for one cell.
pub(crate) struct Spot {
    /// Multiplier on time and (half as much) on price; 1 for none.
    pub outpost: f32,
    /// Level of the best outpost covering it, 0 for none.
    pub post: u8,
    pub homeland: f32,
    /// Defence of cut-off land, or 1.
    pub supply: f32,
    /// Whether the attacker's or the defender's tank is near.
    pub spear: bool,
    pub guard: bool,
}

impl Ground {
    pub(crate) fn new(world: &World, x: NationId, y: NationId) -> Self {
        let tanks = |id: NationId| {
            world
                .units
                .iter()
                .filter(|u| u.owner == id && u.kind == UnitKind::Tank)
                .map(|u| u.position)
                .collect()
        };
        let [hx, hy] = world.map.spawns[world.nations[usize::from(y) - 1].spawn];
        Self {
            attacker: x,
            outposts: world
                .buildings
                .iter()
                .filter(|b| b.owner == y && b.kind == BuildingKind::Outpost && b.active())
                .map(|b| (b.cell, b.level.min(3) as u8))
                .collect(),
            home: hy * world.map.width + hx,
            spears: tanks(x),
            guards: tanks(y),
        }
    }

    pub(crate) fn at(&self, world: &World, cell: u32) -> Spot {
        let width = world.map.width;
        let at = [(cell % width) as f32 + 0.5, (cell / width) as f32 + 0.5];
        let near = |p: &[f32; 2]| (p[0] - at[0]).hypot(p[1] - at[1]) <= TANK_RADIUS;
        // Overlap never adds up: the highest level that reaches counts.
        let mut post = 0;
        for &(o, level) in &self.outposts {
            let reach = OUTPOST_RADIUS[usize::from(level) - 1];
            if level > post && world.distance2(o, cell) <= reach * reach {
                post = level;
            }
        }
        Spot {
            outpost: match post {
                0 => 1.0,
                level => OUTPOST_HOLD[usize::from(level) - 1],
            },
            post,
            homeland: if world.distance2(self.home, cell) <= HOMELAND_RADIUS * HOMELAND_RADIUS {
                world.homeland_hold
            } else {
                1.0
            },
            supply: if world.grid.cut[cell as usize] {
                CUT_OFF_DEFENCE
            } else {
                1.0
            },
            spear: self.spears.iter().any(near),
            guard: self.guards.iter().any(near),
        }
    }
}

fn clear_waste(world: &mut World, id: NationId, strength: f32) {
    let border = world.waste_border(id);
    let density = strength / border.max(1) as f32;
    let index = usize::from(id) - 1;
    let mut taken = 0;
    if density >= MIN_DENSITY {
        gather(world, id, Target::Waste, None);
        let scale = DT / mean_weight(&world.work) * (density / FULL_DENSITY).min(1.0);
        for n in 0..world.work.cells.len() {
            let (cell, weight) = world.work.cells[n];
            let i = cell as usize;
            let (speed, cost) = match world.grid.waste[i] {
                Waste::Nuclear => (NUCLEAR_SPEED, NUCLEAR_COST),
                _ => (WASTE_SPEED, WASTE_COST),
            };
            let terrain = world.map.terrain[i];
            if world.rng.next_f32() >= weight * scale * speed * terrain_speed(terrain) {
                continue;
            }
            if world.nations[index].committed() < cost {
                break;
            }
            world.nations[index].lose(cost);
            set_cell(world, i, id, Waste::None);
            taken += 1;
        }
    }
    let tick = world.tick;
    if let Some(attack) = world
        .attacks
        .iter_mut()
        .find(|o| o.attacker == id && o.target == Target::Waste)
    {
        attack.attacker_strength = strength;
        attack.border = border;
        record(attack, taken, tick);
    }
}

/// A front that has taken nothing for a while, in either direction, ends.
fn settle(world: &mut World) {
    let tick = world.tick;
    let stale: Vec<bool> = world
        .attacks
        .iter()
        .map(|attack| {
            let moved = |o: &crate::state::Attack| tick - o.last_capture < SETTLE_TICKS;
            let counter_moved = match attack.target {
                Target::Nation(t) => world.attacks.iter().any(|o| {
                    o.attacker == t && o.target == Target::Nation(attack.attacker) && moved(o)
                }),
                Target::Waste => false,
            };
            !moved(attack) && !counter_moved
        })
        .collect();
    let mut index = 0;
    let events = &mut world.events;
    world.attacks.retain(|attack| {
        let settled = stale[index];
        index += 1;
        if settled {
            events.push(Event::AttackSettled {
                attacker: attack.attacker,
                target: attack.target,
            });
        }
        !settled
    });
}
