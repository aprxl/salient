//! Chasing a unit.

use super::stage2::{finished, give_gold};
use super::war::peers;
use super::*;
use crate::systems::buildings::BuildingKind as K;

/// Tanks of 1 and 2 at the given places, both sides at peace.
fn two_tanks(mine: [f32; 2], theirs: [f32; 2]) -> (World, u32, u32) {
    let mut world = peers();
    let mut ids = Vec::new();
    for (owner, home, position) in [(1, 20, mine), (2, 300, theirs)] {
        for y in [30, 36, 42] {
            finished(&mut world, owner, K::Outpost, home, y);
        }
        let at = world.buildings().last().unwrap().id;
        give_gold(&mut world, owner, 1e5);
        let kind = UnitKind::Tank;
        world.step(&[(owner, Command::BuyUnit { kind, at })]);
        let tank = world.units.last_mut().unwrap();
        tank.position = position;
        ids.push(tank.id);
    }
    (world, ids[0], ids[1])
}

fn apart(world: &World, a: u32, b: u32) -> f32 {
    let p = |id| world.unit(id).unwrap().position;
    (p(a)[0] - p(b)[0]).hypot(p(a)[1] - p(b)[1])
}

#[test]
fn a_chaser_closes_in_fires_and_stops_when_its_prey_is_gone() {
    let (mut world, a, b) = two_tanks([40.5, 100.5], [130.5, 40.5]);
    assert_eq!(world.would_chase_start_war(1, b), Some(2));
    world.step(&[(1, Command::ChaseUnit { id: a, target: b })]);
    assert_eq!(world.unit(a).unwrap().chasing, Some(b));
    // It is war for as long as the chase lasts.
    assert!(world.at_war(1, 2) && world.would_chase_start_war(1, b).is_none());
    let health = world.unit(b).unwrap().health;
    run(&mut world, 30);
    assert!(apart(&world, a, b) <= TANK_RANGE);
    assert!(!world.unit(a).unwrap().moving());
    assert!(world.unit(b).unwrap().health < health);
    // It moves off; the chaser goes after it.
    let cell = world.map().index(130, 100) as u32;
    world.step(&[(2, Command::MoveUnit { id: b, cell })]);
    run(&mut world, 40);
    assert!(
        world
            .unit(b)
            .is_none_or(|_| apart(&world, a, b) <= TANK_RANGE)
    );
    world.units.retain(|u| u.id != b);
    run(&mut world, 2);
    let chaser = world.unit(a).unwrap();
    assert!(chaser.chasing.is_none() && !chaser.moving());
}

#[test]
fn a_chase_ends_with_another_order_or_an_alliance_and_repeats_exactly() {
    let play = |how: &str| {
        let (mut world, a, b) = two_tanks([40.5, 100.5], [130.5, 40.5]);
        world.step(&[(1, Command::ChaseUnit { id: a, target: b })]);
        run(&mut world, 3);
        match how {
            "order" => {
                let cell = world.map().index(20, 100) as u32;
                world.step(&[(1, Command::MoveUnit { id: a, cell })]);
            }
            "peace" => {
                world.step(&[(2, Command::OfferAlliance { to: 1 })]);
                world.step(&[(1, Command::AcceptAlliance { from: 2 })]);
                run(&mut world, 1);
                assert_eq!(
                    check(&world, 1, &Command::ChaseUnit { id: a, target: b }),
                    Err(Refusal::AlreadyAllied)
                );
            }
            _ => {
                run(&mut world, 10);
            }
        }
        let chasing = world.unit(a).unwrap().chasing;
        assert_eq!(chasing.is_some(), how == "on", "{how}");
        world.state_hash()
    };
    for how in ["order", "peace", "on"] {
        assert_eq!(play(how), play(how));
    }
}
