//! What to build, where, and when to upgrade instead.
//!
//! Prices rise with every level of a kind, so buying whatever has the highest
//! `want / price` keeps a mix in proportion to what each personality wants.

use crate::BuildingId;
use crate::World;
use crate::balance::{BUILDING_SPACING, CLUSTER_RADIUS, FLAK_RADIUS, outpost_radius};
use crate::command::Command;
use crate::state::NationId;
use crate::systems::buildings::{BuildingKind as K, BuildingKind};
use crate::systems::strikes::StrikeKind;

use super::board::{KINDS, slot};
use super::war::Threat;
use super::{Ctx, Mind, Stance, strategic};

/// Candidate sites actually tried.
const TRIES: usize = 24;
/// Random cells tried for a site.
const SAMPLES: u32 = 70;
/// Points of the threatened border remembered while choosing a site.
const FRONT_POINTS: usize = 24;

/// The part of the frontier that faces other nations, and the bounds of the
/// realm.
struct Ground {
    front: Vec<u32>,
    /// Border cells facing the invader.
    breach: Vec<u32>,
    min: [u32; 2],
    max: [u32; 2],
}

fn survey(ctx: &Ctx, me: &Mind, invader: Option<NationId>) -> Ground {
    let world = ctx.world;
    let border = world.border_cells(me.id);
    let (width, height) = (world.map().width, world.map().height);
    let owner = world.owner();
    let mut ground = Ground {
        front: Vec::new(),
        breach: Vec::new(),
        min: [width, height],
        max: [0, 0],
    };
    let step = (border.len() / 160).max(1);
    for &cell in border.iter().step_by(step) {
        let (x, y) = (cell % width, cell / width);
        ground.min = [ground.min[0].min(x), ground.min[1].min(y)];
        ground.max = [ground.max[0].max(x), ground.max[1].max(y)];
        let around = [
            (x > 0).then(|| cell - 1),
            (x + 1 < width).then(|| cell + 1),
            (y > 0).then(|| cell - width),
            (y + 1 < height).then(|| cell + width),
        ];
        for n in around.into_iter().flatten() {
            let other = owner[n as usize];
            if other != 0 && other != me.id && !world.allied(me.id, other) {
                ground.front.push(cell);
                if Some(other) == invader {
                    ground.breach.push(cell);
                }
                break;
            }
        }
    }
    let thin = |points: &mut Vec<u32>| {
        let step = points.len().div_ceil(FRONT_POINTS).max(1);
        *points = points.iter().copied().step_by(step).collect();
    };
    thin(&mut ground.front);
    thin(&mut ground.breach);
    ground
}

fn nearest(ctx: &Ctx, points: &[u32], cell: u32) -> f32 {
    points
        .iter()
        .map(|&p| ctx.geo.distance(p, cell))
        .fold(1e9, f32::min)
}

/// A good cell for a building of `kind`.
fn site(ctx: &Ctx, me: &mut Mind, ground: &Ground, kind: BuildingKind) -> Option<u32> {
    let world = ctx.world;
    let width = world.map().width;
    let height = world.map().height;
    let fits = |cell: u32| world.check_site(me.id, kind, cell).is_ok();
    // Distance from trouble, as far as it matters to this kind.
    let safety = |cell: u32| nearest(ctx, &ground.front, cell).min(60.0);
    let precious = match kind {
        K::Bank | K::Silo => 3.0,
        K::Factory | K::City | K::Port | K::FlakTower => 1.0,
        K::Market | K::Base | K::Hospital => 0.6,
        K::Outpost => 0.0,
    };
    let near = (CLUSTER_RADIUS * CLUSTER_RADIUS) as f32;
    let mut mates: Vec<u32> = Vec::new();
    if me.skill.clusters || kind == K::Silo {
        mates.extend(
            world
                .buildings()
                .iter()
                // Silos go on helping each other past the third.
                .filter(|b| b.owner == me.id && b.kind == kind && (kind == K::Silo || !b.clustered))
                .map(|b| b.cell),
        );
    }
    let gathered = |cell: u32| {
        mates
            .iter()
            .filter(|&&m| ctx.geo.distance(m, cell).powi(2) <= near)
            .count()
    };

    // Whether a site fits is a dear question on a crowded map: gather the
    // candidates first, then ask from the best down, and not for ever.
    let first_fit = |mut found: Vec<(f32, u32)>| {
        found.sort_by(|a, b| b.0.total_cmp(&a.0).then(a.1.cmp(&b.1)));
        found
            .into_iter()
            .take(TRIES)
            .map(|s| s.1)
            .find(|&c| fits(c))
    };
    let mut found: Vec<(f32, u32)> = Vec::new();
    let score = |cell: u32, jitter: f32| {
        precious * safety(cell) + 100.0 * gathered(cell).min(2) as f32 + jitter * 6.0
    };

    if kind == K::Port {
        let border = world.border_cells(me.id);
        let step = (border.len() / 200).max(1);
        let from = me.rng.range(0, step as u32) as usize;
        let shore = border
            .iter()
            .skip(from)
            .step_by(step)
            .map(|&cell| (score(cell, me.rng.next_f32()), cell))
            .collect();
        return first_fit(shore);
    }
    if kind == K::Outpost {
        let points = if ground.breach.is_empty() {
            &ground.front
        } else {
            &ground.breach
        };
        if points.is_empty() {
            return None;
        }
        let at = points[me.rng.range(0, points.len() as u32) as usize];
        // A little behind the line, so that it lasts.
        let centre = world.nation(me.id)?.centre;
        let (x, y) = ((at % width) as f32, (at / width) as f32);
        let (dx, dy) = (centre[0] - x, centre[1] - y);
        let length = (dx * dx + dy * dy).sqrt().max(1.0);
        let back = 9.0f32.min(length);
        let aim = (y + dy / length * back) as u32 * width + (x + dx / length * back) as u32;
        return world.placement_near(me.id, kind, aim, 8);
    }

    // Beside its own kind, to make a cluster.
    let reach = CLUSTER_RADIUS as i32;
    for &mate in mates.iter().take(4) {
        for _ in 0..16 {
            let dx = me.rng.range(0, 2 * reach as u32 + 1) as i32 - reach;
            let dy = me.rng.range(0, 2 * reach as u32 + 1) as i32 - reach;
            let (x, y) = ((mate % width) as i32 + dx, (mate / width) as i32 + dy);
            if dx * dx + dy * dy < (BUILDING_SPACING * BUILDING_SPACING) as i32
                || x < 0
                || y < 0
                || x >= width as i32
                || y >= height as i32
            {
                continue;
            }
            let cell = y as u32 * width + x as u32;
            let jitter = me.rng.next_f32();
            found.push((score(cell, jitter), cell));
        }
    }
    if ground.min[0] <= ground.max[0] {
        for _ in 0..SAMPLES {
            let x = me.rng.range(ground.min[0], ground.max[0] + 1);
            let y = me.rng.range(ground.min[1], ground.max[1] + 1);
            let cell = y * width + x;
            if world.owner()[cell as usize] != me.id {
                continue;
            }
            // Away from where a cluster could form, unless joining one.
            let jitter = me.rng.next_f32();
            found.push((score(cell, jitter), cell));
        }
    }
    first_fit(found).or_else(|| {
        let centre = world.nation(me.id)?.centre;
        let at = centre[1] as u32 * width + centre[0] as u32;
        world.placement_near(me.id, kind, at, 14)
    })
}

/// Whether there is unclaimed island ground that a port of ours could reach.
fn islands_in_reach(ctx: &Ctx, me: &Mind) -> bool {
    let world = ctx.world;
    let owner = world.owner();
    ctx.geo
        .masses
        .iter()
        .any(|m| !m.settled && m.cells >= 80 && m.shores.iter().any(|s| owner[s.0 as usize] == 0))
        && world.border_cells(me.id).iter().step_by(4).any(|&c| {
            ctx.geo
                .seas_near(c, crate::balance::PORT_REACH)
                .next()
                .is_some()
        })
}

/// How much of each kind this nation wants now.
fn wants(ctx: &Ctx, me: &Mind, threat: Option<Threat>) -> [f32; KINDS] {
    let world = ctx.world;
    let mut want = [0.0; KINDS];
    let Some(nation) = world.nation(me.id) else {
        return want;
    };
    let seen = ctx.board.get(me.id);
    let (industry, muster) = (me.traits.industry, me.traits.muster);
    let war = seen.at_war();
    let fill = nation.troops / nation.max_troops().max(1.0);
    let full = nation.gold / nation.storage().max(1.0);
    let minutes = ctx.board.seconds / 60.0;

    want[slot(K::Factory)] = 1.0 * industry;
    want[slot(K::Market)] = 0.75 * industry;
    // Population matters once the army is near its limit.
    let crowded = if fill > 0.7 { 1.5 } else { 1.0 };
    want[slot(K::City)] = 0.95 * muster * crowded * if minutes < 1.5 { 0.6 } else { 1.0 };
    want[slot(K::Port)] = 0.5 * industry;
    if me.skill.clusters && seen.count(K::Port) == 0 && islands_in_reach(ctx, me) {
        want[slot(K::Port)] = 4.0;
    }
    want[slot(K::Bank)] = if full > 0.85 { 0.7 } else { 0.12 };
    want[slot(K::Base)] = muster
        * if nation.availability() < 0.93 {
            0.55
        } else {
            0.2
        }
        * if war { 1.4 } else { 1.0 };
    want[slot(K::Hospital)] = 0.3 * muster * if war { 1.5 } else { 1.0 };
    let exposed = world.neighbours(me.id).any(|n| {
        n.nation != 0
            && !world.allied(me.id, n.nation)
            && ctx.board.get(n.nation).troops > nation.troops * 0.9
    });
    let outposts = f32::from(seen.count(K::Outpost));
    want[slot(K::Outpost)] = if exposed && minutes > 2.0 {
        0.25 * muster / (1.0 + outposts * 0.5)
    } else {
        0.0
    };
    if threat.is_some() && !threat.is_some_and(|t| t.hopeless) {
        want[slot(K::Outpost)] = muster * 1.6 / (1.0 + outposts * 0.4);
        want[slot(K::Bank)] *= 0.5;
    }
    // Three outposts together are what tanks come from.
    if me.skill.strikes && minutes > 8.0 && !world.has_cluster(me.id, K::Outpost) {
        want[slot(K::Outpost)] = want[slot(K::Outpost)].max(0.45 * muster);
    }
    if minutes > if me.skill.strikes { 8.0 } else { 22.0 } && nation.income() > 40.0 {
        // A second and third beside the first reload each other; more reach
        // further.
        want[slot(K::Silo)] = if seen.count(K::Silo) < me.skill.silos {
            if war { 1.8 } else { 1.4 }
        } else {
            0.25
        };
    }
    let (towers, _) = flak_plan(ctx, me);
    want[slot(K::FlakTower)] = if seen.count(K::FlakTower) < towers {
        if me.struck { 1.3 } else { 0.9 }
    } else {
        0.0
    };
    want
}

/// A post below full strength that covers a border someone might come over.
fn post_to_raise(ctx: &Ctx, me: &Mind) -> Option<BuildingId> {
    let world = ctx.world;
    let owner = world.owner();
    let width = world.map().width as usize;
    let height = world.map().height as usize;
    let attacked = ctx.board.get(me.id).attacked_by;
    let theirs = |i: usize| {
        let o = owner[i];
        o != 0 && o != me.id && !world.allied(me.id, o)
    };
    let border = world.border_cells(me.id);
    let step = (border.len() / 300).max(1);
    // The stretch being invaded if any, else all that faces a stranger.
    let facing: Vec<u32> = border
        .iter()
        .step_by(step)
        .copied()
        .filter(|&c| {
            let (x, y) = (c as usize % width, c as usize / width);
            [
                (x + 3, y),
                (x.wrapping_sub(3), y),
                (x, y + 3),
                (x, y.wrapping_sub(3)),
            ]
            .iter()
            .any(|&(x, y)| {
                x < width && y < height && {
                    let i = y * width + x;
                    theirs(i) && (attacked == 0 || attacked >> owner[i] & 1 != 0)
                }
            })
        })
        .collect();
    world
        .buildings()
        .iter()
        .filter(|b| b.owner == me.id && b.kind == K::Outpost && b.level < 3 && b.ready_at.is_none())
        .filter_map(|b| {
            let reach = outpost_radius(b.level) as f32;
            let covered = facing
                .iter()
                .filter(|&&c| ctx.geo.distance(c, b.cell) <= reach)
                .count();
            (covered > 0).then_some((covered, b.id))
        })
        .max_by_key(|&(covered, id)| (covered, std::cmp::Reverse(id)))
        .map(|(_, id)| id)
}

/// Holds a large pocket of its own that a stranger could walk into, with a
/// post in it.
fn garrison(ctx: &mut Ctx, me: &mut Mind) {
    let world = ctx.world;
    let tick = world.tick();
    if tick < me.next_guard || !me.skill.punishes {
        return;
    }
    let exposed = ctx.pockets.iter().find(|p| {
        p.owner == me.id
            && p.cells >= 150
            && (1..=world.nations().len() as NationId)
                .any(|o| p.touches(o) && !world.allied(me.id, o))
    });
    let Some(pocket) = exposed else {
        return;
    };
    let cells = world.pocket_cells(pocket.cell);
    for &cell in cells.iter().step_by((cells.len() / 12).max(1)) {
        let kind = K::Outpost;
        if ctx.order(me.id, Command::Build { kind, cell }) {
            me.next_guard = tick + 90 * u64::from(crate::balance::TICKS_PER_SECOND);
            return;
        }
    }
}

/// How many Flak Towers to have, and the level worth taking them to.
fn flak_plan(ctx: &Ctx, me: &Mind) -> (u16, u32) {
    let world = ctx.world;
    let minutes = ctx.board.seconds / 60.0;
    let silos = |min: u16| {
        world
            .neighbours(me.id)
            .filter(|n| n.nation != 0 && !world.allied(me.id, n.nation))
            .any(|n| ctx.board.get(n.nation).count(K::Silo) >= min)
    };
    if !me.skill.strikes || !(me.struck || silos(1) || minutes > 15.0) {
        return (0, 1);
    }
    let buildings: u16 = K::ALL.iter().map(|&k| ctx.board.get(me.id).count(k)).sum();
    // More for more to protect, and for being shot at often.
    let towers = (1 + buildings / 35 + u16::from(me.hits >= 4) + u16::from(me.hits >= 12)).min(6);
    // Nukes are answered only by a taller tower, and so are volleys.
    let level = if me.nuked || me.hits >= 10 {
        3
    } else if me.hits >= 3 || silos(3) {
        2
    } else {
        1
    };
    (towers, level)
}

/// The middle of the thickest patch of valuable buildings no tower covers.
fn flak_site(world: &World, me: NationId) -> Option<u32> {
    let mine = |wanted: fn(K) -> bool| {
        world
            .buildings()
            .iter()
            .filter(move |b| b.owner == me && wanted(b.kind))
    };
    let towers: Vec<u32> = mine(|k| k == K::FlakTower).map(|b| b.cell).collect();
    let width = world.map().width;
    let apart = |a: u32, b: u32| {
        ((a % width) as f32 - (b % width) as f32).hypot((a / width) as f32 - (b / width) as f32)
    };
    let reach = FLAK_RADIUS as f32;
    let bare: Vec<(u32, f32)> = world
        .buildings()
        .iter()
        .filter(|b| b.owner == me && towers.iter().all(|&t| apart(t, b.cell) > reach))
        .filter_map(|b| {
            let worth = match b.kind {
                K::Silo => 3.0,
                K::City | K::Bank => 2.0,
                K::Factory | K::Base | K::Port => 1.0,
                K::Market | K::Hospital => 0.5,
                K::Outpost | K::FlakTower => return None,
            };
            Some((b.cell, worth * b.level as f32))
        })
        .collect();
    // A few dozen candidates find the thick of it as well as all would.
    let densest = bare
        .iter()
        .step_by(bare.len().div_ceil(40).max(1))
        .map(|&(at, _)| {
            let covered: f32 = bare
                .iter()
                .filter(|o| apart(at, o.0) <= reach - 4.0)
                .map(|o| o.1)
                .sum();
            (covered, at)
        })
        .max_by(|a, b| a.0.total_cmp(&b.0))?;
    world.placement_near(me, K::FlakTower, densest.1, 14)
}

pub(super) fn think(ctx: &mut Ctx, me: &mut Mind, threat: Option<Threat>) {
    garrison(ctx, me);
    let world = ctx.world;
    let Some(nation) = world.nation(me.id) else {
        return;
    };
    let gold = nation.gold;
    let storage = nation.storage();
    // Cheap early exit: nothing costs less than a tenth of this.
    if gold < 0.4 * world.build_cost(me.id, K::Market) {
        return;
    }
    if threat.is_none() && me.rng.next_f32() > me.skill.diligence && gold < storage * 0.95 {
        return;
    }
    let mut want = wants(ctx, me, threat);
    // Under attack it still spends, unless the end is near enough to gamble.
    if (threat.is_none() || ctx.board.living <= 4) && strategic::hoarding(ctx, me) {
        let price = world.strike_price(me.id, StrikeKind::Mirv);
        // Make the vaults big enough, then touch nothing.
        if storage >= price * 1.02 {
            me.say(Stance::Preparing, None, || {
                "Hoarding: something large is planned".into()
            });
            return;
        }
        want = [0.0; KINDS];
        want[slot(K::Bank)] = 1.0;
    }
    // The best upgrade of each kind: the lowest level, preferring boosted.
    let mut upgrade: [Option<(u32, u32)>; KINDS] = [None; KINDS];
    let mut owned = [0u32; KINDS];
    for b in world.buildings() {
        if b.owner != me.id {
            continue;
        }
        let i = slot(b.kind);
        owned[i] += 1;
        if b.ready_at.is_none() && b.kind.upgradable() {
            let rank = b.level * 2 + u32::from(!b.boosted);
            if upgrade[i].is_none_or(|u| rank < u.0) {
                upgrade[i] = Some((rank, b.id));
            }
        }
    }

    // (score, price, kind, upgrade id)
    let mut options: Vec<(f64, f64, K, Option<u32>)> = Vec::with_capacity(KINDS);
    for kind in K::ALL {
        let i = slot(kind);
        if want[i] <= 0.0 {
            continue;
        }
        let fresh = world.build_cost(me.id, kind);
        // Three of a kind for the cluster first; bases help most by number.
        let enough = if me.skill.clusters { 3 } else { 2 };
        let mut more = owned[i] < enough || kind == K::Outpost;
        if kind == K::Silo {
            more = owned[i] < u32::from(me.skill.silos);
        }
        if kind == K::FlakTower {
            more = owned[i] < u32::from(flak_plan(ctx, me).0);
        }
        let better = upgrade[i]
            .filter(|_| !more)
            .and_then(|u| Some((world.upgrade_cost(u.1)?, u.1)));
        let (price, id) = match better {
            Some((price, id)) => (price, Some(id)),
            None => (fresh, None),
        };
        options.push((f64::from(want[i]) / price.max(1.0), price, kind, id));
    }
    options.sort_by(|a, b| b.0.total_cmp(&a.0));

    // Raise a tower that is too low for what is coming.
    if me.skill.strikes && want[slot(K::FlakTower)] <= 0.0 {
        let level = flak_plan(ctx, me).1;
        let low = world
            .buildings()
            .iter()
            .filter(|b| b.owner == me.id && b.kind == K::FlakTower && b.ready_at.is_none())
            .find(|b| b.level < level);
        if let Some(tower) = low
            && world
                .upgrade_cost(tower.id)
                .is_some_and(|c| c <= gold * 0.6)
            && ctx.order(me.id, Command::Upgrade { id: tower.id })
        {
            return;
        }
    }

    // Posts are built up where the enemy will come, rather than sprinkled.
    if want[slot(K::Outpost)] > 0.0
        && owned[slot(K::Outpost)] >= 3
        && let Some(id) = post_to_raise(ctx, me)
        && let Some(price) = world.upgrade_cost(id)
    {
        for option in &mut options {
            if option.2 == K::Outpost {
                let score = f64::from(want[slot(K::Outpost)]) / price.max(1.0);
                *option = (score, price, K::Outpost, Some(id));
            }
        }
        options.sort_by(|a, b| b.0.total_cmp(&a.0));
    }

    let mut ground: Option<Ground> = None;
    let mut tries = 0;
    for (n, &(_, price, kind, id)) in options.iter().enumerate() {
        if price > storage {
            // It will never fit in the vaults: enlarge them.
            if n == 0
                && buy(
                    ctx,
                    me,
                    &mut ground,
                    threat,
                    K::Bank,
                    upgrade[slot(K::Bank)],
                )
            {
                return;
            }
            continue;
        }
        if price > gold {
            // Save for the best, unless the vaults are about to overflow.
            if gold < storage * 0.9 && price < storage * 0.9 {
                return;
            }
            continue;
        }
        let done = match id {
            Some(id) => ctx.order(me.id, Command::Upgrade { id }),
            None => place(ctx, me, &mut ground, threat, kind),
        };
        tries += 1;
        if done || tries >= 2 {
            return;
        }
    }
}

fn place(
    ctx: &mut Ctx,
    me: &mut Mind,
    ground: &mut Option<Ground>,
    threat: Option<Threat>,
    kind: K,
) -> bool {
    let survey = ground.get_or_insert_with(|| survey(ctx, me, threat.map(|t| t.by)));
    let cell = if kind == K::FlakTower {
        flak_site(ctx.world, me.id)
    } else {
        site(ctx, me, survey, kind)
    };
    match cell {
        Some(cell) => ctx.order(me.id, Command::Build { kind, cell }),
        None => false,
    }
}

/// A bank, new or upgraded, whichever is allowed and cheaper.
fn buy(
    ctx: &mut Ctx,
    me: &mut Mind,
    ground: &mut Option<Ground>,
    threat: Option<Threat>,
    kind: K,
    upgrade: Option<(u32, u32)>,
) -> bool {
    if let Some((_, id)) = upgrade
        && ctx.board.get(me.id).count(kind) >= 2
        && ctx.order(me.id, Command::Upgrade { id })
    {
        return true;
    }
    place(ctx, me, ground, threat, kind)
}
