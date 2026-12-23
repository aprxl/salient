//! Missiles that fly often, and prices that follow a nation's size (design
//! section 16).

use super::stage2::{finished, start};
use super::*;
use crate::systems::buildings::{BuildingKind as K, PriceCut};
use crate::systems::strikes::StrikeKind;

/// Nation 1 holds the left of a plain, nation 2 the right, both alike.
fn halves() -> World {
    let mut world = blank(plains(200, 100, &[[30, 50], [150, 50]]));
    paint(&mut world, 1, 0, 0, 100, 100);
    paint(&mut world, 2, 100, 0, 200, 100);
    world
}

#[test]
fn silos_standing_together_reload_sooner() {
    for (silos, seconds) in [(1, 45.0), (3, 30.0), (5, 22.5), (7, 22.5)] {
        let mut world = halves();
        let spots = [
            [20, 20],
            [27, 20],
            [34, 20],
            [20, 27],
            [27, 27],
            [34, 27],
            [27, 33],
        ];
        let ids: Vec<BuildingId> = spots[..silos]
            .iter()
            .map(|&[x, y]| finished(&mut world, 1, K::Silo, x, y))
            .collect();
        // One far off helps none of them, and reloads alone.
        let lone = finished(&mut world, 1, K::Silo, 10, 90);
        for &id in &ids {
            let reload = world.silo_reload(id, StrikeKind::Missile).unwrap();
            assert_eq!(reload, seconds);
            assert!(reload <= 60.0);
        }
        assert_eq!(world.silo_reload(lone, StrikeKind::Missile), Some(45.0));
        assert_eq!(
            world.strike_quote(1, StrikeKind::Missile, None).reload,
            seconds
        );

        let cell = world.map().index(130, 20) as u32;
        assert_eq!(
            world
                .strike_quote(1, StrikeKind::Missile, Some(cell))
                .reload,
            seconds
        );
        world.nations[0].gold = MISSILE_PRICE;
        world.step(&[(
            1,
            Command::Strike {
                kind: StrikeKind::Missile,
                cell,
            },
        )]);
        let fired = world
            .buildings()
            .iter()
            .find(|b| b.reload_until > world.tick);
        let wait = fired.expect("fired").reload_until - world.tick;
        // One tick of it has already run.
        let ticks = (seconds * TICKS_PER_SECOND as f32).round() as u64;
        assert_eq!(wait, ticks - 1);
    }
}

#[test]
fn prices_rise_in_a_straight_line() {
    for n in 0..8 {
        assert!((price_factor(n) - (1.0 + 0.35 * f64::from(n))).abs() < 1e-9);
    }
}

#[test]
fn prices_fall_with_lost_ground_and_recover_with_it() {
    let mut world = halves();
    let full = world.build_cost(1, K::City);
    assert_eq!(world.price_scale(1), 1.0);
    assert_eq!(world.price_scale_reason(1), None);

    paint(&mut world, 2, 80, 0, 100, 100);
    assert!((world.price_scale(1) - 0.8).abs() < 0.001);
    assert_eq!(world.price_scale_reason(1), Some(PriceCut::LostLand));
    assert_eq!(world.build_cost(1, K::City), (full * 0.8).round());
    // Strikes and units cost what they did.
    assert_eq!(world.strike_price(1, StrikeKind::Missile), MISSILE_PRICE);

    paint(&mut world, 2, 20, 0, 80, 100);
    assert_eq!(world.price_scale(1), 0.5);
    assert_eq!(world.build_cost(1, K::City), (full * 0.5).round());

    paint(&mut world, 1, 20, 0, 100, 100);
    assert_eq!(world.price_scale(1), 1.0);
    assert_eq!(world.build_cost(1, K::City), full);
}

#[test]
fn a_small_nation_builds_cheaper_once_the_opening_is_over() {
    let mut world = blank(plains(200, 100, &[[30, 50], [150, 50]]));
    paint(&mut world, 1, 0, 0, 60, 100);
    paint(&mut world, 2, 60, 0, 200, 100);
    // Nation 1 has 6,000 cells against an average of 10,000.
    assert_eq!(world.price_scale(1), 1.0);
    run(&mut world, 75);
    let half_way = world.price_scale(1);
    assert!((half_way - 0.8).abs() < 0.02, "{half_way}");
    run(&mut world, 30);
    assert!((world.price_scale(1) - 0.6).abs() < 0.001);
    assert_eq!(world.price_scale_reason(1), Some(PriceCut::SmallNation));
    assert_eq!(world.price_scale(2), 1.0);
}

#[test]
fn what_is_lost_leaves_the_price_at_once() {
    let mut world = halves();
    let first = world.build_cost(1, K::Factory);
    finished(&mut world, 1, K::Factory, 20, 20);
    start(&mut world, 1, K::Factory, 20, 40);
    assert_eq!(world.build_cost(1, K::Factory), (first * 1.7).round());
    // Work under way is razed with its ground, and a finished one of the
    // first level changes hands or is razed: none stays on the count.
    paint(&mut world, 2, 10, 10, 30, 50);
    let cut = f64::from(world.price_scale(1));
    assert_eq!(world.build_cost(1, K::Factory), (first * cut).round());
}
