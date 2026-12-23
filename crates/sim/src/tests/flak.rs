//! Flak Towers (design section 15).

use super::stage2::finished;
use super::*;
use crate::systems::buildings::BuildingKind as K;
use crate::systems::strikes::{Strike, StrikeKind, update};

/// Nation 1 holds the left of a plain, nation 2 the right, with a tower of 2's
/// in the middle of its ground.
fn watched() -> (World, BuildingId) {
    let mut world = blank(plains(200, 100, &[[30, 50], [150, 50]]));
    paint(&mut world, 1, 0, 0, 100, 100);
    paint(&mut world, 2, 100, 0, 200, 100);
    let tower = finished(&mut world, 2, K::FlakTower, 130, 50);
    (world, tower)
}

fn at(world: &World, x: u32, y: u32) -> u32 {
    world.map().index(x, y) as u32
}

fn level(world: &mut World, tower: BuildingId, level: u32) {
    let t = world.buildings.iter_mut().find(|b| b.id == tower);
    t.unwrap().level = level;
}

/// Lets `shots` strikes by nation 1 on `cell` come in, and says what share of
/// them were stopped.
fn stopped(world: &mut World, kind: StrikeKind, cell: u32, shots: u32) -> f32 {
    let mut count = 0;
    for _ in 0..shots {
        world.strikes.push(Strike {
            id: 1,
            kind,
            owner: 1,
            victim: Some(2),
            origin: [10.0, 50.0],
            target: [130.5, 50.5],
            cell,
            launched: world.tick.saturating_sub(40),
            arrives: world.tick + FLAK_LEAD_TICKS,
            radius: 4,
        });
        update(world);
        count += u32::from(world.strikes.is_empty());
        world.strikes.clear();
    }
    count as f32 / shots as f32
}

#[test]
fn each_level_stops_its_share_and_a_mirv_passes() {
    let (mut world, tower) = watched();
    let cell = at(&world, 135, 50);
    let cases = [(1, 0.75, 0.0), (2, 0.9, 0.25), (3, 1.0, 0.75)];
    for (n, missile, nuke) in cases {
        level(&mut world, tower, n);
        for (kind, want) in [
            (StrikeKind::Missile, missile),
            (StrikeKind::Nuke, nuke),
            (StrikeKind::Mirv, 0.0),
        ] {
            assert_eq!(world.stop_chance(1, kind, cell), want);
            let share = stopped(&mut world, kind, cell, 2_000);
            assert!((share - want).abs() < 0.03, "{n} {kind:?}: {share}");
        }
    }
    assert_eq!(world.flak_area(2).len(), 1);
}

#[test]
fn towers_do_not_stack_and_spare_their_friends() {
    let (mut world, _) = watched();
    finished(&mut world, 2, K::FlakTower, 140, 50);
    let cell = at(&world, 135, 50);
    let share = stopped(&mut world, StrikeKind::Missile, cell, 2_000);
    assert!((share - 0.75).abs() < 0.03, "{share}");
    // The owner's own strike goes through.
    assert_eq!(world.stop_chance(2, StrikeKind::Missile, cell), 0.0);
    // An ally's does not get engaged for touching someone else's ground.
    world.step(&[(1, Command::OfferAlliance { to: 2 })]);
    world.step(&[(2, Command::AcceptAlliance { from: 1 })]);
    assert!(world.allied(1, 2));
    assert_eq!(stopped(&mut world, StrikeKind::Missile, cell, 50), 0.0);
}

#[test]
fn a_blast_touching_the_area_from_outside_is_engaged() {
    let (world, _) = watched();
    let chance = |x| world.stop_chance(1, StrikeKind::Missile, at(&world, x, 50));
    let edge = 130 + FLAK_RADIUS;
    assert_eq!(chance(edge + MISSILE_RADIUS), 0.75);
    assert_eq!(chance(edge + MISSILE_RADIUS + 1), 0.0);
}
