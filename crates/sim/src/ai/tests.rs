use std::time::{Duration, Instant};

use super::{Difficulty, Director, Stance};
use crate::balance::TICKS_PER_SECOND;
use crate::map::{Map, MapConfig, Setting, Terrain};
use crate::systems::territory;
use crate::*;

const SECOND: u32 = TICKS_PER_SECOND;

fn generated(width: u32, height: u32, nations: usize, seed: u64) -> World {
    let map = Map::generate(&MapConfig {
        width,
        height,
        seed,
        setting: Setting::Taiga,
        nations,
    });
    World::new(
        map,
        MatchConfig {
            seed,
            ..MatchConfig::default()
        },
    )
}

/// A plains map already at war stage: nations hold the given rectangles.
fn painted(width: u32, height: u32, realms: &[[u32; 4]]) -> World {
    let cells = (width * height) as usize;
    let map = Map {
        width,
        height,
        seed: 1,
        setting: Setting::Taiga,
        terrain: vec![Terrain::Plains; cells],
        elevation: vec![0.1; cells],
        spawns: realms
            .iter()
            .map(|r| [(r[0] + r[2]) / 2, (r[1] + r[3]) / 2])
            .collect(),
        land_cells: width * height,
    };
    let mut world = World::new(
        map,
        MatchConfig {
            homeland_hold: 1.0,
            ..MatchConfig::default()
        },
    );
    for i in 0..cells {
        if world.owner()[i] != 0 {
            territory::set_cell(&mut world, i, 0, Waste::None);
        }
    }
    for (n, &[x0, y0, x1, y1]) in realms.iter().enumerate() {
        for y in y0..y1 {
            for x in x0..x1 {
                let i = world.map().index(x, y);
                territory::set_cell(&mut world, i, n as NationId + 1, Waste::None);
            }
        }
    }
    world.begin();
    world
}

/// Runs the Director alone, checking that everything it orders is accepted.
fn play(world: &mut World, director: &mut Director, ticks: u32) -> Vec<(u64, NationId, Command)> {
    let mut log = Vec::new();
    for _ in 0..ticks {
        let commands = director.think(world);
        for &(id, command) in &commands {
            assert_eq!(check(world, id, &command), Ok(()), "{id} {command:?}");
            log.push((world.tick(), id, command));
        }
        world.step(&commands);
    }
    log
}

#[test]
fn the_same_seed_gives_the_same_orders() {
    let run = || {
        let mut world = generated(640, 400, 12, 4);
        let mut director = Director::new(9, Difficulty::Hard, &world, None);
        let spawns = director.think(&world);
        world.step(&spawns);
        world.begin();
        let log = play(&mut world, &mut director, 240 * SECOND);
        (log, world.state_hash())
    };
    let (first, second) = (run(), run());
    assert!(!first.0.is_empty());
    assert_eq!(first, second);
}

#[test]
fn a_whole_match_of_orders_is_legal_and_builds_an_economy() {
    let mut world = generated(640, 400, 12, 7);
    let mut director = Director::new(7, Difficulty::Normal, &world, None);
    let spawns = director.think(&world);
    world.step(&spawns);
    world.begin();
    // Long enough for the quiet opening to be over.
    let log = play(&mut world, &mut director, 1200 * SECOND);
    let count = |f: fn(&Command) -> bool| log.iter().filter(|c| f(&c.2)).count();
    assert!(count(|c| matches!(c, Command::Build { .. })) > 60);
    assert!(count(|c| matches!(c, Command::Attack { .. })) > 0);
    assert!(
        world.nations().iter().any(|n| !n.alive),
        "nobody has fallen"
    );
}

#[test]
fn the_human_is_left_to_play_and_keeps_its_spawn() {
    let mut world = generated(640, 400, 12, 5);
    let held = world.nation(3).unwrap().spawn;
    let mut director = Director::new(5, Difficulty::Normal, &world, Some(3));
    let spawns = director.think(&world);
    world.step(&spawns);
    assert_eq!(world.nation(3).unwrap().spawn, held);
    world.begin();
    let log = play(&mut world, &mut director, 60 * SECOND);
    assert!(log.iter().all(|c| c.1 != 3));
    assert!(director.intent(3).is_none());
    assert!(director.intent(2).is_some());
}

#[test]
fn an_invasion_is_answered_within_a_few_seconds() {
    let mut world = painted(160, 80, &[[0, 0, 80, 80], [80, 0, 160, 80]]);
    world.nations[0].troops = 30_000.0;
    world.nations[1].troops = 30_000.0;
    let mut director = Director::new(1, Difficulty::Normal, &world, Some(1));
    play(&mut world, &mut director, SECOND);
    world.step(&[
        (1, Command::SetCommitment(90)),
        (1, Command::Attack { target: 2 }),
    ]);
    let before = world.nation(2).unwrap().commitment;
    play(&mut world, &mut director, 5 * SECOND);
    let after = world.nation(2).unwrap().commitment;
    assert!(after > before, "{before} -> {after}");
    let intent = director.intent(2).unwrap();
    assert!(
        matches!(intent.stance, Stance::Defending | Stance::Attacking),
        "{intent:?}"
    );
}

#[test]
fn an_ally_is_not_attacked() {
    // A strong nation beside a weak ally and nothing else to do.
    let mut world = painted(160, 80, &[[0, 0, 100, 80], [100, 0, 160, 80]]);
    world.nations[0].troops = 40_000.0;
    world.nations[1].troops = 3_000.0;
    world.step(&[(1, Command::OfferAlliance { to: 2 })]);
    world.step(&[(2, Command::AcceptAlliance { from: 1 })]);
    assert!(world.allied(1, 2));
    // Easy never betrays, and with two left an alliance is only ever left
    // with notice.
    let mut director = Director::new(1, Difficulty::Easy, &world, Some(2));
    for _ in 0..200 * SECOND {
        let commands = director.think(&world);
        for &(_, command) in &commands {
            if matches!(command, Command::Attack { target: 2 }) {
                assert!(!world.allied(1, 2), "attacked an ally");
            }
        }
        world.step(&commands);
    }
    assert_eq!(world.nation(1).unwrap().betrayals, 0);
}

#[test]
fn thinking_stays_within_budget() {
    let mut world = generated(1280, 800, 32, 2);
    let mut director = Director::new(2, Difficulty::Hard, &world, None);
    let spawns = director.think(&world);
    world.step(&spawns);
    world.begin();
    let mut total = Duration::ZERO;
    let ticks = 300 * SECOND;
    for _ in 0..ticks {
        let started = Instant::now();
        let commands = director.think(&world);
        total += started.elapsed();
        world.step(&commands);
    }
    let mean = total / ticks;
    assert!(mean < Duration::from_millis(1), "{mean:?}");
}

#[test]
fn the_opening_is_spent_on_land_not_war() {
    let mut world = generated(640, 400, 12, 7);
    let mut director = Director::new(7, Difficulty::Hard, &world, None);
    let spawns = director.think(&world);
    world.step(&spawns);
    world.begin();
    let log = play(&mut world, &mut director, 100 * SECOND);
    assert!(log.iter().all(|c| !matches!(c.2, Command::Attack { .. })));
}

#[test]
fn a_nation_under_invasion_takes_the_peace_it_says_it_will() {
    // The human is by far the stronger and is coming in.
    let mut world = painted(
        240,
        80,
        &[[0, 0, 80, 80], [80, 0, 160, 80], [160, 0, 240, 80]],
    );
    world.nations[0].troops = 40_000.0;
    world.nations[1].troops = 8_000.0;
    world.nations[2].troops = 20_000.0;
    let mut director = Director::new(1, Difficulty::Normal, &world, Some(1));
    world.step(&[(1, Command::Attack { target: 2 })]);
    let stand = director.treaty_stand(&world, 2, 1).unwrap();
    assert!(stand.accepts, "{stand:?}");
    world.step(&[(1, Command::OfferAlliance { to: 2 })]);
    // Not on the instant, but within the offer's life.
    play(&mut world, &mut director, SECOND);
    assert!(!world.allied(1, 2));
    play(&mut world, &mut director, 11 * SECOND);
    assert!(world.allied(1, 2));
    assert_eq!(director.last_answer(2, 1), Some(&stand));
}
