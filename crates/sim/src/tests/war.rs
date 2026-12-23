//! Design section 14: what a war costs and how it goes, measured between two
//! nations of 20,800 cells each, with a third across a channel.

use super::stage2::{finished, give_gold, start};
use super::*;
use crate::CollapseLimit;
use crate::{BuildingKind as K, StrikeKind, Target, UnitKind, Verdict};

pub(super) fn peers() -> World {
    let mut map = plains(520, 130, &[[30, 65], [290, 65], [400, 65]]);
    flood(&mut map, 320, 0, 323, 130);
    let mut world = blank(map);
    world.homeland_hold = HOMELAND_HOLD;
    paint(&mut world, 1, 0, 0, 160, 130);
    paint(&mut world, 2, 160, 0, 320, 130);
    paint(&mut world, 3, 323, 0, 520, 130);
    for id in 1..=3 {
        let max = world.stats(id).unwrap().max_troops;
        set_troops(&mut world, id, max);
    }
    world
}

#[derive(Debug)]
pub(super) struct War {
    /// Seconds until the defender was gone, or the war stopped.
    #[allow(dead_code, reason = "shown in the measurements")]
    pub seconds: u32,
    /// Share of the defender's land taken, percent.
    pub taken: u32,
    /// Share of the attacker's army lost, percent.
    #[allow(dead_code, reason = "shown in the measurements")]
    pub attacker_loss: u32,
    /// Share of the defender's committed troops lost, percent.
    pub defender_loss: u32,
}

/// `attacker` commits `percent` against `defender` and keeps ordering while
/// the front moves, for `limit` seconds.
pub(super) fn fight_out(
    world: &mut World,
    attacker: NationId,
    defender: NationId,
    percent: u8,
    limit: u32,
) -> War {
    let start = troops(world, attacker);
    let committed =
        troops(world, defender) * f32::from(world.nation(defender).unwrap().commitment) / 100.0;
    let land_before = land(world, defender);
    world.step(&[
        (attacker, Command::SetCommitment(percent)),
        (attacker, attack(defender)),
    ]);
    let (mut seconds, mut lost, mut idle) = (0, 0.0, 0);
    while seconds < limit && world.nation(defender).unwrap().alive && idle < 2 {
        let before = land(world, defender);
        run(world, 1);
        seconds += 1;
        if let Some(a) = world.attacks().iter().find(|a| a.attacker == attacker) {
            lost = a.attacker_losses;
        } else if world.nation(defender).unwrap().alive {
            idle = if land(world, defender) == before {
                idle + 1
            } else {
                0
            };
            world.step(&[(attacker, attack(defender))]);
        }
    }
    let left = if world.nation(defender).unwrap().alive {
        troops(world, defender)
    } else {
        0.0
    };
    let initial =
        committed / f32::from(world.nation(defender).map_or(50, |n| n.commitment)) * 100.0;
    War {
        seconds,
        taken: 100 - land(world, defender) * 100 / land_before,
        attacker_loss: (100.0 * lost / start) as u32,
        defender_loss: (100.0 * (initial - left).min(committed) / committed) as u32,
    }
}

/// Three peers in a row, the second in the middle.
fn row() -> World {
    let mut world = blank(plains(480, 130, &[[30, 65], [240, 65], [450, 65]]));
    world.homeland_hold = HOMELAND_HOLD;
    for (id, x) in [(1, 0), (2, 160), (3, 320)] {
        paint(&mut world, id, x, 0, x + 160, 130);
    }
    for id in 1..=3 {
        let max = world.stats(id).unwrap().max_troops;
        set_troops(&mut world, id, max);
    }
    world
}

/// Buildings for both sides of [`peers`], mirrored, and full armies after.
fn built_up() -> World {
    let mut world = peers();
    for (id, x) in [(1, 130), (2, 180)] {
        for (kind, y) in [(K::City, 30), (K::City, 60), (K::Base, 90)] {
            finished(&mut world, id, kind, x, y);
        }
    }
    for id in 1..=3 {
        let max = world.stats(id).unwrap().max_troops;
        set_troops(&mut world, id, max);
    }
    world
}

pub(super) fn refill(world: &mut World) {
    for id in 1..=3 {
        let max = world.stats(id).unwrap().max_troops;
        set_troops(world, id, max);
    }
}

/// Seconds of peace until nation 1 is back to nine tenths of its army.
fn seconds_to_recover(world: &mut World) -> u32 {
    (0..600)
        .find(|_| {
            let max = world.stats(1).unwrap().max_troops;
            let done = troops(world, 1) >= 0.9 * max;
            run(world, 1);
            done
        })
        .unwrap_or(600)
}

/// How one nation's attack on a passive peer goes, to the end.
#[derive(Debug)]
struct Pace {
    quarter: u32,
    full: u32,
    /// Percent of its army the winner lost.
    winner_lost: u32,
    /// Percent each side had lost ten seconds in.
    early: [u32; 2],
}

fn pace(percent: u8) -> Pace {
    let mut world = peers();
    let start = [troops(&world, 1), troops(&world, 2)];
    world.step(&[(1, Command::SetCommitment(percent)), (1, attack(2))]);
    let mut out = Pace {
        quarter: 0,
        full: 600,
        winner_lost: 0,
        early: [0; 2],
    };
    for second in 1..600 {
        run(&mut world, 1);
        if second == 10 {
            out.early = [1, 2].map(|id| {
                let was = start[usize::from(id) - 1];
                (100.0 * (was - troops(&world, id)) / was) as u32
            });
        }
        if let Some(a) = world.attacks().iter().find(|a| a.attacker == 1) {
            out.winner_lost = (100.0 * a.attacker_losses / start[0]) as u32;
        }
        if out.quarter == 0 && land(&world, 2) <= 15_600 {
            out.quarter = second;
        }
        if !world.nation(2).unwrap().alive {
            out.full = second;
            break;
        }
        // It must keep moving to the end by itself; only scraps may need a
        // second order.
        if world.attacks().is_empty() {
            assert!(land(&world, 2) < 1_000, "settled at {second} s");
            world.step(&[(1, attack(2))]);
        }
    }
    out
}

#[test]
fn the_pace_and_price_of_a_war_follow_the_odds() {
    // Commitment, then seconds to a quarter, seconds to conquest, and percent
    // of the winner's army lost.
    for (percent, quarter, full, lost) in [
        (62, 60..=95, 210..=270, 35..=45),
        (75, 35..=55, 115..=150, 25..=35),
        (100, 18..=32, 60..=92, 15..=27),
    ] {
        let p = pace(percent);
        eprintln!("MEASURE war at {percent}%: {p:?}");
        assert!(quarter.contains(&p.quarter), "{p:?}");
        assert!(full.contains(&p.full), "{p:?}");
        assert!(lost.contains(&p.winner_lost), "{p:?}");
        assert!(p.early.iter().all(|&l| l >= 2), "{p:?}");
    }
}

/// A 1.5x attack on a peer that answers `after` seconds by raising its slider
/// to `slider`, then presses on to `until`, the attacker committing everything
/// at `escalate`. Returns the defender's land and troops left.
fn answered(after: u32, slider: u8, extra: Option<K>, escalate: u32, until: u32) -> (u32, f32) {
    let out = answered_at(75, after, slider, extra, escalate, until);
    (out.0, out.1)
}

fn answered_at(
    opening: u8,
    after: u32,
    slider: u8,
    extra: Option<K>,
    escalate: u32,
    until: u32,
) -> (u32, f32, usize) {
    let mut area: Vec<u32> = Vec::new();
    let mut world = peers();
    world.step(&[(1, Command::SetCommitment(opening)), (1, attack(2))]);
    for second in 1..=until {
        run(&mut world, 1);
        if second == after {
            // The threatened area: what a defence placed just behind the
            // front reaches.
            let centre = world.map().index(front_x(&world, 65) + 8, 65) as u32;
            area = crate::systems::units::disc(&world, centre, 16);
            world.step(&[(2, Command::SetCommitment(slider))]);
            match extra {
                Some(K::Outpost) => {
                    for y in [35, 65, 95] {
                        let x = front_x(&world, y) + 8;
                        raised(&mut world, 2, x, y);
                    }
                }
                Some(_) => {
                    for y in [60, 66, 72] {
                        raised(&mut world, 2, 300, y);
                    }
                    let at = world.buildings()[0].id;
                    give_gold(&mut world, 2, 1e5);
                    let kind = UnitKind::Tank;
                    let buy = Command::BuyUnit { kind, at };
                    assert_eq!(check(&world, 2, &buy), Ok(()));
                    world.step(&[(2, buy)]);
                    let x = front_x(&world, 65) + 8;
                    world.units[0].position = [x as f32 + 0.5, 65.5];
                }
                None => {}
            }
        }
        if second == escalate {
            world.step(&[(1, Command::SetCommitment(100))]);
        }
        if world.attacks().is_empty() && world.nation(2).unwrap().alive {
            world.step(&[(1, attack(2))]);
        }
    }
    let kept = area
        .iter()
        .filter(|&&c| world.owner()[c as usize] == 2)
        .count();
    let kept = kept * 100 / area.len().max(1);
    if world.nation(2).unwrap().alive {
        (land(&world, 2) * 100 / 20_800, troops(&world, 2), kept)
    } else {
        (0, 0.0, kept)
    }
}

/// An outpost raised mid-war, its building time already past.
pub(super) fn raised(world: &mut World, id: NationId, x: u32, y: u32) {
    let built = start(world, id, K::Outpost, x, y);
    let at = world.buildings.iter().position(|b| b.id == built).unwrap();
    world.buildings[at].ready_at = None;
    world.buildings[at].level = 1;
    crate::systems::buildings::mark_dirty(world, id);
    crate::systems::buildings::refresh(world);
}

/// The first column of nation 2's ground on a row.
fn front_x(world: &World, y: u32) -> u32 {
    (0..320)
        .find(|&x| world.owner()[world.map().index(x, y)] == 2)
        .unwrap_or(300)
}

#[test]
fn an_attacked_nation_has_time_to_answer() {
    let quick = answered(25, 90, None, 0, 120);
    let late = answered(75, 90, None, 0, 120);
    let never = answered(0, 50, None, 0, 120);
    eprintln!("MEASURE answering 1.5x: at 25 s {quick:?}, at 75 s {late:?}, never {never:?}");
    assert!(quick.0 >= 75);
    assert!((5..70).contains(&late.0) && late.0 < quick.0);
    assert!(never.0 < 15);

    // A nudge of either slider, or calling the attack off and ordering it
    // again, gains nothing.
    let steady = fidget(|_| vec![]);
    let reorder = fidget(|_| vec![(1, Command::CancelAttack { target: 2 }), (1, attack(2))]);
    let wiggle = fidget(|second| {
        let nudge = (second % 2) as u8;
        vec![
            (1, Command::SetCommitment(62 + nudge)),
            (2, Command::SetCommitment(50 - nudge)),
            (2, Command::SetCommitment(50)),
            (1, Command::SetCommitment(62)),
        ]
    });
    eprintln!(
        "MEASURE land taken in 90 s: left alone {steady}, re-ordering {reorder}, wiggling {wiggle}"
    );
    assert!(reorder <= steady + 200 && wiggle <= steady + 200);
}

/// A front at the odds `percent` gives, with a tank of nation 1 behind it and
/// the given order, run for 30 s.
fn spearhead(percent: u8, order_y: Option<u32>, outpost: bool) -> World {
    let mut world = with_tank(1, 140);
    if outpost {
        finished(&mut world, 2, K::Outpost, 172, 25);
        refill(&mut world);
    }
    world.step(&[(1, Command::SetCommitment(percent)), (1, attack(2))]);
    if let Some(y) = order_y {
        let id = world.units()[0].id;
        let cell = world.map().index(175, y) as u32;
        world.step(&[(1, Command::MoveUnit { id, cell })]);
    }
    run(&mut world, 30);
    world
}

/// Cells nation 1 holds of nation 2's old ground within `radius` of a point.
fn gained(world: &World, x: u32, y: u32, radius: i64) -> usize {
    let centre = world.map().index(x, y) as u32;
    crate::systems::units::disc(world, centre, radius)
        .iter()
        .filter(|&&c| c % 520 >= 160 && world.owner()[c as usize] == 1)
        .count()
}

#[test]
fn a_tank_sent_at_a_target_pulls_the_front_towards_it() {
    // Odds that stall without a tank, so that only its pull moves the front.
    let north = spearhead(55, Some(20), false);
    let south = spearhead(55, Some(110), false);
    let (near, far) = (gained(&north, 165, 20, 15), gained(&south, 165, 20, 15));
    eprintln!("MEASURE cells by the northern target: tank sent north {near}, sent south {far}");
    assert!(near > far * 2 + 100);
}

#[test]
fn a_tank_makes_outposts_count_for_little() {
    let beside = spearhead(75, Some(25), true);
    let away = spearhead(75, Some(105), true);
    let (with, without) = (gained(&beside, 172, 25, 16), gained(&away, 172, 25, 16));
    eprintln!("MEASURE ground taken around an outpost: with a tank {with}, without {without}");
    assert!(with > without + 100 && with * 2 > without * 3);
}

#[test]
fn a_clear_advantage_wins_and_an_even_fight_stalls_at_a_price() {
    for (percent, ratio) in [(50, 1.0), (55, 1.1)] {
        let mut world = peers();
        world.step(&[(1, Command::SetCommitment(percent))]);
        let report = world.front_report(1, 2).unwrap();
        assert!((report.ratio - ratio).abs() < 0.03, "{report:?}");
        assert_eq!(report.verdict, Verdict::Stalled);
        assert!(report.stall.is_some());
        let war = fight_out(&mut world, 1, 2, percent, 400);
        eprintln!("MEASURE stalemate at {ratio}x: {war:?}");
        assert!(war.taken < 5);
        assert!(troops(&world, 1) < 0.97 * world.stats(1).unwrap().max_troops);
        assert!(war.defender_loss > 5);
    }
    for (percent, verdict) in [
        (62, Verdict::Advancing),
        (76, Verdict::Winning),
        (100, Verdict::Overrunning),
    ] {
        let mut world = peers();
        world.step(&[(1, Command::SetCommitment(percent))]);
        assert_eq!(world.front_report(1, 2).unwrap().verdict, verdict);
    }
}

/// Peers with a tank of `owner`, if any, at `x` on the middle row.
pub(super) fn with_tank(owner: NationId, x: u32) -> World {
    let mut world = peers();
    if owner != 0 {
        let home = if owner == 1 { 20 } else { 300 };
        for y in [30, 36, 42] {
            finished(&mut world, owner, K::Outpost, home, y);
        }
        let at = world.buildings()[0].id;
        give_gold(&mut world, owner, 1e5);
        world.step(&[(
            owner,
            Command::BuyUnit {
                kind: UnitKind::Tank,
                at,
            },
        )]);
        world.units[0].position = [x as f32 + 0.5, 65.5];
        refill(&mut world);
    }
    world
}

#[test]
fn a_tank_attacks_and_protects_the_ground_it_stands_by() {
    // Attacking: odds that stall without it move with it.
    let without = fight_out(&mut with_tank(0, 0), 1, 2, 55, 40);
    let with = fight_out(&mut with_tank(1, 155), 1, 2, 55, 40);
    eprintln!("MEASURE 1.1x, tank attacking: {without:?} against {with:?}");
    assert!(with.taken >= without.taken + 3);
    assert!(with.defender_loss >= 2 * without.defender_loss);

    // Defending: of the ground within its radius, more is held.
    let held = |owner| {
        let mut world = with_tank(owner, 165);
        fight_out(&mut world, 1, 2, 75, 30);
        let centre = world.map().index(165, 65) as u32;
        let near = crate::systems::units::disc(&world, centre, TANK_RADIUS as i64);
        let kept = near.iter().filter(|&&c| world.owner()[c as usize] == 2);
        kept.count() * 100 / near.len()
    };
    let (bare, guarded) = (held(0), held(2));
    eprintln!("MEASURE ground held within the radius: {bare}% without, {guarded}% with a tank");
    assert!(guarded >= bare + 20);
}

#[test]
fn missiles_then_push_breaks_an_even_front() {
    let run_war = |missiles| {
        let mut world = built_up();
        if missiles {
            for y in [20, 40, 60] {
                finished(&mut world, 1, K::Silo, 40, y);
            }
            give_gold(&mut world, 1, 1e5);
            for y in [30, 60, 90] {
                let cell = world.map().index(180, y) as u32;
                let kind = StrikeKind::Missile;
                give_gold(&mut world, 1, 1e5);
                world.step(&[(1, Command::Strike { kind, cell })]);
            }
            run(&mut world, 8);
        }
        let report = world.front_report(1, 2).unwrap();
        (report.ratio, fight_out(&mut world, 1, 2, 55, 300))
    };
    let (before, held) = run_war(false);
    let (after, broken) = run_war(true);
    eprintln!("MEASURE missiles then push: {before:.2}x {held:?}; {after:.2}x {broken:?}");
    assert!(held.taken < 5 && broken.taken > 80);
    assert!(after > before + 0.25);
}

#[test]
fn a_second_front_turns_an_even_fight() {
    let held = |allies| {
        let mut world = row();
        world.step(&[(1, Command::SetCommitment(55)), (1, attack(2))]);
        if allies {
            world.step(&[(3, Command::SetCommitment(55)), (3, attack(2))]);
        }
        run(&mut world, 60);
        land(&world, 2) * 100 / 20_800
    };
    let (one, two) = (held(false), held(true));
    eprintln!("MEASURE land held after a minute: {one}% on one front, {two}% on two");
    assert!(one > 95 && (40..=55).contains(&two), "{one} {two}");
}

#[test]
fn a_third_party_can_strike_a_weakened_winner() {
    let taken = |rest| {
        let mut world = row();
        fight_out(&mut world, 1, 2, 75, 400);
        run(&mut world, rest);
        let mine = land(&world, 1);
        world.step(&[(3, Command::SetCommitment(90)), (3, attack(1))]);
        let ratio = world.front_report(3, 1).unwrap().ratio;
        run(&mut world, 90);
        (ratio, 100 - land(&world, 1) * 100 / mine)
    };
    let (soon, late) = (taken(5), taken(240));
    eprintln!("MEASURE third party after 5 s {soon:?}, after 240 s {late:?}");
    assert!(soon.0 > late.0 + 0.2);
    assert!(soon.1 >= 10 && late.1 < 5);
}

#[test]
fn an_army_recovers_after_a_war_and_sooner_with_hospitals() {
    let recovery = |hospitals| {
        let mut world = peers();
        for n in 0..hospitals {
            finished(&mut world, 1, K::Hospital, 30, 30 + 10 * n);
        }
        refill(&mut world);
        fight_out(&mut world, 1, 2, 75, 400);
        seconds_to_recover(&mut world)
    };
    let (plain, cared) = (recovery(0), recovery(3));
    eprintln!("MEASURE recovery after a war: {plain}s, with 3 hospitals {cared}s");
    assert!((40..=150).contains(&plain));
    assert!(cared < plain * 3 / 4);
}

#[test]
fn wasteland_clears_fast_for_a_healthy_army() {
    let clear = |world: &mut World, who: NationId, cells: &[u32]| {
        (1..200)
            .find(|_| {
                if !world.is_attacking(who, Target::Waste) && world.waste_border(who) > 0 {
                    world.step(&[(who, Command::ClearWaste)]);
                }
                run(world, 1);
                cells
                    .iter()
                    .all(|&c| world.waste()[c as usize] == Waste::None)
            })
            .unwrap_or(200)
    };
    let crater = |radius: u32, waste| {
        let mut world = peers();
        let centre = world.map().index(159 - radius, 65) as u32;
        let cells = crate::systems::units::disc(&world, centre, i64::from(radius));
        world.lay_waste(&cells, waste);
        let before = troops(&world, 1);
        let seconds = clear(&mut world, 1, &cells);
        (seconds, before - troops(&world, 1))
    };
    let missile = crater(5, Waste::Wasteland);
    let nuke = crater(20, Waste::Nuclear);

    let mut world = peers();
    for n in 0..3 {
        finished(&mut world, 1, K::Silo, 30, 20 + 6 * n);
    }
    give_gold(&mut world, 1, 1e6);
    let cell = world.map().index(240, 65) as u32;
    let kind = StrikeKind::Mirv;
    world.step(&[(1, Command::Strike { kind, cell })]);
    run(&mut world, 25);
    let cells: Vec<u32> = (0..world.waste().len() as u32)
        .filter(|&c| world.waste()[c as usize] != Waste::None)
        .collect();
    let mirv = clear(&mut world, 2, &cells);
    eprintln!(
        "MEASURE clearing: missile {missile:?}, nuke {nuke:?}, MIRV {} cells {mirv}s",
        cells.len()
    );
    assert!(missile.0 <= 8);
    assert!((12..=22).contains(&nuke.0) && nuke.1 > 0.0);
    assert!((28..=48).contains(&mirv));
}

#[test]
fn razed_cities_take_their_troops_with_them() {
    let mut world = built_up();
    let city = *world
        .buildings()
        .iter()
        .find(|b| b.owner == 2 && b.kind == K::City)
        .unwrap();
    let (max, before) = (world.stats(2).unwrap().max_troops, troops(&world, 2));
    crate::systems::buildings::raze(&mut world, city.id);
    let lost = max - world.stats(2).unwrap().max_troops;
    assert!(lost > 1000.0);
    assert!((before - troops(&world, 2) - lost).abs() < lost * 0.1 + 100.0);
}

/// Cells a 1.25x attack takes in 90 s when `orders` are given every 5 s.
fn fidget(orders: impl Fn(u32) -> Vec<(NationId, Command)>) -> u32 {
    let mut world = peers();
    world.step(&[(1, Command::SetCommitment(62)), (1, attack(2))]);
    for second in 1..=90 {
        run(&mut world, 1);
        if second % 5 == 0 {
            // Four ticks either way, so that every run lasts as long.
            let mut given = orders(second).into_iter();
            for _ in 0..4 {
                match given.next() {
                    Some(order) => world.step(&[order]),
                    None => world.step(&[]),
                };
            }
        }
    }
    20_800 - land(&world, 2)
}

#[test]
fn one_tank_sent_in_at_even_odds_takes_ground_you_can_see() {
    for percent in [50, 55, 62] {
        let taken = |tank| {
            let mut world = with_tank(tank, 150);
            world.step(&[(1, Command::SetCommitment(percent)), (1, attack(2))]);
            if tank != 0 {
                let id = world.units()[0].id;
                let cell = world.map().index(250, 65) as u32;
                world.step(&[(1, Command::MoveUnit { id, cell })]);
            }
            for _ in 0..40 {
                run(&mut world, 1);
                if world.attacks().is_empty() {
                    world.step(&[(1, attack(2))]);
                }
            }
            (20_800 - land(&world, 2)) * 100 / 20_800
        };
        let (without, with) = (taken(0), taken(1));
        eprintln!("MEASURE slider {percent}, 40 s: {without}% without a tank, {with}% with one");
        assert!(with >= without + 8, "{percent}: {without} {with}");
        if percent < 60 {
            assert!((8..=16).contains(&with));
        }
    }
}

/// An attack on peers with outposts already standing on the defender's border.
struct Siege {
    /// Seconds until half of the first outpost's ground is gone, and until the
    /// defender is.
    half: u32,
    full: u32,
    /// Percent of that ground, and of all their land, still held at 120 s.
    held: u32,
    land: u32,
}

fn siege(percent: u8, posts: &[(u32, u32)], missile: bool) -> Siege {
    let mut world = peers();
    for &(x, y) in posts {
        raised(&mut world, 2, x, y);
    }
    refill(&mut world);
    if missile {
        finished(&mut world, 1, K::Silo, 40, 65);
        give_gold(&mut world, 1, 1e5);
        let cell = world.map().index(172, 65) as u32;
        let kind = StrikeKind::Missile;
        world.step(&[(1, Command::Strike { kind, cell })]);
        run(&mut world, 6);
        world.step(&[(1, Command::ClearWaste)]);
        run(&mut world, 6);
        refill(&mut world);
    }
    world.step(&[(1, Command::SetCommitment(percent)), (1, attack(2))]);
    let centre = world.map().index(172, 65) as u32;
    let ground = crate::systems::units::disc(&world, centre, outpost_radius(1).into());
    let mut out = Siege {
        half: 0,
        full: 600,
        held: 0,
        land: 0,
    };
    for second in 1..600 {
        run(&mut world, 1);
        let held = ground.iter().filter(|&&c| world.owner()[c as usize] == 2);
        let held = (held.count() * 100 / ground.len()) as u32;
        if out.half == 0 && held <= 50 {
            out.half = second;
        }
        if second == 120 {
            out.held = held;
            out.land = land(&world, 2) * 100 / 20_800;
        }
        if !world.nation(2).unwrap().alive {
            out.full = second;
            break;
        }
        if world.attacks().iter().all(|a| a.attacker != 1) {
            world.step(&[(1, attack(2))]);
        }
    }
    out
}

#[test]
fn an_outpost_slows_an_attack_without_walling_it_off() {
    let [even, slight, clear, double] =
        [(55, 0), (62, 0), (75, 0), (100, 0)].map(|(percent, _)| {
            (
                siege(percent, &[], false),
                siege(percent, &[(172, 65)], false),
            )
        });
    for (name, (bare, post)) in [("1.25x", &slight), ("1.5x", &clear), ("2x", &double)] {
        eprintln!(
            "MEASURE {name}: half the outpost's ground at {} s, {} s with it; \
             conquest {} s, {} s; at 120 s it holds {}%",
            bare.half, post.half, bare.full, post.full, post.held
        );
    }
    assert_eq!(even.1.full, 600);

    // 1.25x barely creeps there while the front moves elsewhere.
    assert!(slight.1.held >= 85 && slight.1.land < 75);
    // 1.5x gets on, but holds only about half there after two minutes.
    assert!((35..=65).contains(&clear.1.held), "{}", clear.1.held);
    assert!(clear.1.half > clear.0.half * 2);
    // 2x goes through, late.
    assert!(double.1.half >= double.0.half + 8 && double.1.half < 60);

    // Stacked outposts do not add up.
    let stacked = siege(75, &[(172, 65), (178, 65), (172, 71)], false);
    assert!(stacked.held <= clear.1.held + 20, "{}", stacked.held);

    // A border lined with them still falls, in well under twice the time.
    let lined = siege(75, &[(172, 35), (172, 65), (172, 95)], false);
    eprintln!(
        "MEASURE 1.5x with three outposts on the border: conquest {} s against {} s",
        lined.full, clear.0.full
    );
    assert!(lined.full < clear.0.full * 8 / 5);

    // A missile on the outpost opens the ground again.
    let struck = siege(75, &[(172, 65)], true);
    assert!(
        struck.half > 0 && struck.half < clear.1.half / 2,
        "{}",
        struck.half
    );
}

fn small(share: f32) -> World {
    // A third across a channel, so that the match does not end with the war.
    let width = 160 + (160.0 * share) as u32;
    let mut map = plains(width + 163, 130, &[[30, 65], [200, 65], [width + 80, 65]]);
    flood(&mut map, width, 0, width + 3, 130);
    let mut world = blank(map);
    world.homeland_hold = HOMELAND_HOLD;
    paint(&mut world, 1, 0, 0, 160, 130);
    paint(&mut world, 2, 160, 0, width, 130);
    paint(&mut world, 3, width + 3, 0, width + 163, 130);
    let max = world.stats(1).unwrap().max_troops;
    set_troops(&mut world, 1, max);
    set_troops(&mut world, 2, max * share);
    world
}

/// A large nation in the middle with peers to its west, east and south.
fn ringed(scale: f32) -> World {
    let spawns = [[240, 65], [60, 65], [420, 65], [240, 200]];
    let mut map = plains(480, 260, &spawns);
    flood(&mut map, 0, 130, 160, 260);
    flood(&mut map, 320, 130, 480, 260);
    let mut world = blank(map);
    world.homeland_hold = HOMELAND_HOLD;
    paint(&mut world, 1, 160, 0, 320, 130);
    paint(&mut world, 2, 0, 0, 160, 130);
    paint(&mut world, 3, 320, 0, 480, 130);
    paint(&mut world, 4, 160, 130, 320, 260);
    for id in 1..=4 {
        let max = world.stats(id).unwrap().max_troops;
        set_troops(&mut world, id, if id == 1 { max } else { max * scale });
    }
    world
}

/// How a war on a nation a `share` of the attacker's size goes: seconds to the
/// end, percent of the army gone on balance, and gone ten seconds in.
fn storm(share: f32, percent: u8) -> (u32, f32, f32) {
    let mut world = small(share);
    let start = troops(&world, 1);
    world.step(&[(1, Command::SetCommitment(percent)), (1, attack(2))]);
    let (mut seconds, mut early) = (0, 0.0);
    while seconds < 300 && world.nation(2).unwrap().alive {
        run(&mut world, 1);
        seconds += 1;
        if seconds == 10 {
            early = 100.0 * (start - troops(&world, 1)) / start;
        }
        if world.attacks().is_empty() && world.nation(2).unwrap().alive {
            world.step(&[(1, attack(2))]);
        }
    }
    (seconds, 100.0 * (start - troops(&world, 1)) / start, early)
}

#[test]
fn storming_a_smaller_nation_takes_a_while_and_is_not_free() {
    for (share, time, loss) in [(0.5, 70..=100, 8.0..=15.0), (0.333, 45..=65, 5.0..=9.0)] {
        for percent in [50, 75, 100] {
            let (seconds, lost, early) = storm(share, percent);
            eprintln!(
                "MEASURE a {share} size nation at {percent}%: {seconds} s, \
                 {lost:.1}% of the army gone, {early:.1}% by 10 s"
            );
            assert!(time.contains(&seconds), "{seconds}");
            assert!(loss.contains(&lost), "{lost}");
            assert!(early >= 1.0);
        }
    }
}

/// Seconds until a large nation in the middle, at `defence`, is down to a
/// twentieth of its land before `attackers` peers at `percent`.
fn ganged_up_on(attackers: u8, percent: u8, defence: u8) -> u32 {
    let mut world = ringed(1.0);
    world.step(&[(1, Command::SetCommitment(defence))]);
    for a in 2..2 + attackers {
        world.step(&[(a, Command::SetCommitment(percent)), (a, attack(1))]);
    }
    let total = land(&world, 1);
    let mut seconds = 0;
    while seconds < 420 && land(&world, 1) > total / 20 {
        run(&mut world, 1);
        seconds += 1;
        for a in 2..2 + attackers {
            if seconds % 10 == 0 && !world.is_attacking(a, Target::Nation(1)) {
                world.step(&[(a, attack(1))]);
            }
        }
    }
    seconds
}

#[test]
fn being_ganged_up_on_is_dire_and_the_lever_decides_how_long_there_is() {
    for attackers in [2, 3] {
        for (defence, time) in [(50, 90..=125), (70, 130..=170), (90, 170..=240)] {
            let seconds = ganged_up_on(attackers, 75, defence);
            eprintln!("MEASURE {attackers} at 75% on one at {defence}%: {seconds} s");
            assert!(time.contains(&seconds), "{seconds}");
        }
    }
}

#[test]
fn a_bare_defence_still_leaves_time_to_raise_the_lever() {
    for defence in [1, 10] {
        let mut world = peers();
        world.step(&[(2, Command::SetCommitment(defence))]);
        let war = fight_out(&mut world, 1, 2, 100, 400);
        eprintln!("MEASURE a peer defending at {defence}%: {war:?}");
        assert!((40..=60).contains(&war.seconds), "{war:?}");
    }
}

#[test]
fn the_fallen_are_counted_in_the_last_front_report() {
    let mut world = small(0.333);
    let theirs = troops(&world, 2);
    world.step(&[(1, Command::SetCommitment(75)), (1, attack(2))]);
    for _ in 0..120 {
        run(&mut world, 1);
    }
    assert!(!world.nation(2).unwrap().alive);
    let report = world.front_report(1, 2).unwrap();
    assert!(!report.active);
    assert!(report.defender_losses > 0.8 * theirs, "{report:?}");
}

/// Cells a large nation has lost to `attackers` (each a slider) after a
/// minute, and seconds until it is down to a twentieth.
fn piled(attackers: &[u8], defence: u8) -> (u32, u32) {
    let mut world = ringed(1.0);
    world.step(&[(1, Command::SetCommitment(defence))]);
    let total = land(&world, 1);
    for (i, &percent) in attackers.iter().enumerate() {
        let a = i as u8 + 2;
        world.step(&[(a, Command::SetCommitment(percent)), (a, attack(1))]);
    }
    let (mut at_minute, mut seconds) = (0, 0);
    while seconds < 300 && land(&world, 1) > total / 20 {
        run(&mut world, 1);
        seconds += 1;
        for a in 2..2 + attackers.len() as u8 {
            if seconds % 10 == 0 && !world.is_attacking(a, Target::Nation(1)) {
                world.step(&[(a, attack(1))]);
            }
        }
        if seconds == 60 {
            at_minute = total - land(&world, 1);
        }
    }
    if seconds < 60 {
        at_minute = total - land(&world, 1);
    }
    (at_minute, seconds)
}

/// `more` is at least as hard on the defender as `less`, give or take the
/// luck of which cells fall.
fn no_easier(less: (u32, u32), more: (u32, u32), what: &str) {
    assert!(
        more.0 * 100 >= less.0 * 93 && more.1 <= less.1 + less.1 / 12 + 3,
        "{what}: {less:?} then {more:?}"
    );
}

#[test]
fn more_attackers_fronts_or_commitment_never_help_the_defender() {
    let (defences, sliders) = ([30, 50, 70, 90], [25, 40, 55, 75, 100]);
    let lineups = |a: u8| {
        [
            vec![a],
            vec![a, 25],
            vec![a, a],
            vec![a, a, 25],
            vec![a, a, a],
        ]
    };
    let results: Vec<Vec<Vec<(u32, u32)>>> = defences
        .iter()
        .map(|&d| {
            let row = |&a: &u8| lineups(a).iter().map(|l| piled(l, d)).collect();
            sliders.iter().map(row).collect()
        })
        .collect();
    for (d, by_slider) in results.iter().enumerate() {
        for (a, by_lineup) in by_slider.iter().enumerate() {
            let at = format!("{}% on {}%", sliders[a], defences[d]);
            // Another attacker: (less, more) by index into the line-ups.
            for (less, more) in [(0, 1), (0, 2), (1, 3), (2, 3), (2, 4)] {
                no_easier(
                    by_lineup[less],
                    by_lineup[more],
                    &format!("{at}, {less}>{more}"),
                );
            }
            for l in 0..by_lineup.len() {
                if a > 0 {
                    no_easier(
                        by_slider[a - 1][l],
                        by_lineup[l],
                        &format!("{at}, slider, {l}"),
                    );
                }
                if d > 0 {
                    no_easier(
                        by_lineup[l],
                        results[d - 1][a][l],
                        &format!("{at}, defence, {l}"),
                    );
                }
            }
        }
    }
}

#[test]
fn raising_the_lever_under_attack_helps_at_once() {
    for attackers in [1, 2, 3] {
        for percent in [75, 100] {
            let lost = |raise| {
                let mut world = ringed(1.0);
                for a in 2..2 + attackers {
                    world.step(&[(a, Command::SetCommitment(percent)), (a, attack(1))]);
                }
                run(&mut world, 20);
                let before = land(&world, 1);
                if raise {
                    world.step(&[(1, Command::SetCommitment(90))]);
                    run(&mut world, 10);
                } else {
                    world.step(&[]);
                    run(&mut world, 10);
                }
                before - land(&world, 1)
            };
            let (held, raised) = (lost(false), lost(true));
            eprintln!(
                "MEASURE {attackers} at {percent}%, next 10 s: {held} cells, {raised} raised"
            );
            assert!(raised * 10 < held * 9, "{held} {raised}");
        }
    }
}

#[test]
fn the_front_report_says_when_the_collapse_limit_sets_the_pace() {
    let report = |world: &World| world.front_report(2, 1).unwrap();
    let under_way = |attackers: u8, percent, defence| {
        let mut world = ringed(1.0);
        world.step(&[(1, Command::SetCommitment(defence))]);
        assert_eq!(report(&world).limit, None);
        for a in 2..2 + attackers {
            world.step(&[(a, Command::SetCommitment(percent)), (a, attack(1))]);
        }
        run(&mut world, 10);
        world
    };
    let held = |world: &World, why| {
        let r = report(world);
        eprintln!(
            "MEASURE limit {:?}: speed {:.2}, in practice {:.2}",
            r.limit, r.speed, r.effective_speed
        );
        assert_eq!(r.limit, Some(why), "{r:?}");
        assert!(r.effective_speed < r.speed * 0.92, "{r:?}");
    };

    // Over three times their slider on three sides: nothing more would help.
    held(&under_way(3, 100, 30), CollapseLimit::GoodOrder);
    // Two at once on an even defence: a higher slider would still tell.
    held(&under_way(2, 75, 50), CollapseLimit::CommitMore);
    // Their lever goes up after the war has opened.
    let mut world = under_way(3, 100, 30);
    world.step(&[(1, Command::SetCommitment(60))]);
    run(&mut world, 5);
    held(&world, CollapseLimit::TheirDefence);
    // An even fight is nowhere near it.
    let even = under_way(1, 55, 50);
    let r = report(&even);
    assert_eq!(r.limit, None);
    assert_eq!(r.effective_speed, r.speed);
}
