//! Trade, tanks, warships, strikes and fading.

use super::stage2::{at, coast, finished, give_gold, gold, straits};
use super::*;
use crate::{BuildingKind as K, StrikeKind, TraderKind, UnitKind, UnitStatus};

fn cluster(world: &mut World, id: NationId, kind: K, x: u32, y: u32) -> u32 {
    let first = finished(world, id, kind, x, y);
    finished(world, id, kind, x, y + 6);
    finished(world, id, kind, x, y + 12);
    assert!(world.building(first).unwrap().clustered);
    first
}

fn order(world: &mut World, id: NationId, command: Command) {
    assert_eq!(check(world, id, &command), Ok(()), "{command:?}");
    world.step(&[(id, command)]);
}

fn arrivals(events: &[Event]) -> Vec<(NationId, NationId, f64)> {
    events
        .iter()
        .filter_map(|e| match *e {
            Event::TradeArrived { from, to, gold, .. } => Some((from, to, gold)),
            _ => None,
        })
        .collect()
}

#[test]
fn ports_trade_and_both_ends_are_paid() {
    let mut world = straits();
    finished(&mut world, 1, K::Port, 48, 20);
    finished(&mut world, 2, K::Port, 111, 20);
    let events = run(&mut world, 40);
    let paid = arrivals(&events);
    assert!(paid.iter().any(|p| p.0 == 1 && p.1 == 2));
    assert!(paid.iter().any(|p| p.0 == 2 && p.1 == 1));
    let plain = paid[0].2;
    assert!(plain > TRADE_BASE + 30.0 * TRADE_PER_CELL, "{plain}");
    assert!(world.nation(1).unwrap().trade_income() > 1.0);
    for trader in world.traders() {
        assert_eq!(trader.kind, TraderKind::Ship);
        let [x, y] = trader.position;
        assert!(world.map().terrain[world.map().index(x as u32, y as u32)].is_water());
    }
    assert!(world.traders().len() <= 4, "bounded by berths");

    // Allies are paid half as much again.
    world.set_alliance(1, 2, true);
    let events = run(&mut world, 40);
    assert!(arrivals(&events).iter().any(|p| p.2 > plain * 1.4));

    // A ban stops new departures; those at sea still arrive.
    world.set_alliance(1, 2, false);
    world.step(&[(2, Command::Embargo { target: 1 })]);
    let at_sea = world.traders().len();
    let events = run(&mut world, 30);
    assert_eq!(arrivals(&events).len(), at_sea);
    assert!(world.traders().is_empty());
}

#[test]
fn markets_need_a_land_path() {
    let mut world = straits();
    finished(&mut world, 1, K::Market, 20, 20);
    finished(&mut world, 2, K::Market, 140, 20);
    run(&mut world, 30);
    assert!(world.traders().is_empty(), "a sea lies between");

    let mut world = coast();
    finished(&mut world, 1, K::Market, 10, 20);
    finished(&mut world, 2, K::Market, 70, 20);
    let events = run(&mut world, 40);
    assert!(!arrivals(&events).is_empty());
    assert!(
        world
            .traders()
            .iter()
            .all(|t| t.kind == TraderKind::Caravan)
    );
}

#[test]
fn tanks_need_a_cluster_and_shell_only_enemies() {
    let mut world = coast();
    let first = finished(&mut world, 1, K::Outpost, 30, 10);
    let buy = Command::BuyUnit {
        kind: UnitKind::Tank,
        at: first,
    };
    give_gold(&mut world, 1, 20_000.0);
    assert_eq!(check(&world, 1, &buy), Err(Refusal::NoCluster));
    finished(&mut world, 1, K::Outpost, 30, 16);
    finished(&mut world, 1, K::Outpost, 30, 22);
    for _ in 0..UNIT_LIMIT {
        give_gold(&mut world, 1, TANK_PRICE);
        order(&mut world, 1, buy);
    }
    give_gold(&mut world, 1, TANK_PRICE);
    assert_eq!(check(&world, 1, &buy), Err(Refusal::UnitLimit));

    let id = world.units()[0].id;
    let into = at(&world, 60, 16);
    let sea = at(&world, 95, 16);
    assert_eq!(
        check(&world, 1, &Command::MoveUnit { id, cell: sea }),
        Err(Refusal::NotReachable)
    );
    assert_eq!(world.would_start_war(1, id, into), Some(2));
    // Standing in their land in peace, it holds its fire.
    world.units[0].position = [60.5, 16.5];
    let theirs = land(&world, 2);
    run(&mut world, 20);
    assert_eq!(land(&world, 2), theirs, "no quarrel, no shelling");
    assert_eq!(world.unit_report(id).unwrap().status, UnitStatus::Holding);

    world.set_alliance(1, 2, true);
    world.step(&[(1, Command::Embargo { target: 2 })]);
    run(&mut world, 10);
    assert_eq!(land(&world, 2), theirs, "never an ally");
    world.set_alliance(1, 2, false);
    run(&mut world, 10);
    assert!(land(&world, 2) < theirs, "a banned nation is fair game");

    // Ordering it onto their ground starts a war, and it spearheads.
    world.set_alliance(1, 2, false);
    world.step(&[(1, Command::LiftEmbargo { target: 2 })]);
    assert!(!world.at_war(1, 2));
    let onto = at(&world, 66, 16);
    order(&mut world, 1, Command::MoveUnit { id, cell: onto });
    assert!(world.at_war(1, 2));
    run(&mut world, 5);
    assert!(matches!(
        world.unit_report(id).unwrap().status,
        UnitStatus::Spearheading(2) | UnitStatus::Moving
    ));
    assert_counts(&world);
}

#[test]
fn outposts_shoot_at_tanks_and_fall_to_them() {
    let mut world = coast();
    let yard = cluster(&mut world, 1, K::Outpost, 20, 10);
    let post = finished(&mut world, 2, K::Outpost, 70, 30);
    give_gold(&mut world, 1, TANK_PRICE);
    order(
        &mut world,
        1,
        Command::BuyUnit {
            kind: UnitKind::Tank,
            at: yard,
        },
    );
    let id = world.units()[0].id;
    world.step(&[(1, Command::Embargo { target: 2 })]);
    let cell = at(&world, 66, 30);
    order(&mut world, 1, Command::MoveUnit { id, cell });
    let mut hurt = UNIT_HEALTH;
    let mut events = Vec::new();
    for _ in 0..60 {
        if world.building(post).is_none() && hurt < UNIT_HEALTH {
            break;
        }
        events.extend(run(&mut world, 1));
        hurt = hurt.min(world.unit(id).unwrap().health);
    }
    assert!(
        events
            .iter()
            .any(|e| matches!(e, Event::BuildingDestroyed { id, .. } if *id == post))
    );
    assert!(hurt < UNIT_HEALTH, "{hurt}");
    let health = world.unit(id).unwrap().health;

    // Home again, it is repaired.
    let home = at(&world, 10, 10);
    order(&mut world, 1, Command::MoveUnit { id, cell: home });
    run(&mut world, 60);
    assert!(world.unit(id).unwrap().health >= health);
}

#[test]
fn warships_stay_near_coasts_and_sink_enemy_shipping() {
    let mut world = straits();
    let yard = cluster(&mut world, 1, K::Port, 48, 20);
    finished(&mut world, 2, K::Port, 111, 30);
    give_gold(&mut world, 1, WARSHIP_PRICE);
    order(
        &mut world,
        1,
        Command::BuyUnit {
            kind: UnitKind::Warship,
            at: yard,
        },
    );
    let id = world.units()[0].id;
    let open = at(&world, 62, 5);
    assert_eq!(
        check(&world, 1, &Command::MoveUnit { id, cell: open }),
        Err(Refusal::TooFarFromCoast)
    );
    let cell = at(&world, 104, 30);
    order(&mut world, 1, Command::MoveUnit { id, cell });
    run(&mut world, 15);
    let theirs = land(&world, 2);
    set_troops(&mut world, 2, 8_000.0);
    // Ban them with one of their ships already on its way.
    while !world.traders().iter().any(|t| t.owner == 2) {
        world.step(&[]);
    }
    world.step(&[(1, Command::Embargo { target: 2 })]);
    let events = run(&mut world, 40);
    assert!(events.contains(&Event::TraderSunk { owner: 2, by: 1 }));
    assert!(land(&world, 2) < theirs, "the shore is shelled");
    assert_counts(&world);
}

/// Nation 1 with a silo (or three) and money; nation 2 across the map.
fn silos(count: u32) -> (World, u32) {
    let mut world = coast();
    for n in 0..count {
        finished(&mut world, 1, K::Silo, 20, 10 + 6 * n);
    }
    give_gold(&mut world, 1, 1e6);
    let target = at(&world, 70, 30);
    (world, target)
}

fn strike(kind: StrikeKind, cell: u32) -> Command {
    Command::Strike { kind, cell }
}

#[test]
fn a_missile_warns_flies_and_leaves_waste_that_heals() {
    let (mut world, target) = silos(0);
    assert_eq!(
        check(&world, 1, &strike(StrikeKind::Missile, target)),
        Err(Refusal::NoSilo)
    );
    finished(&mut world, 1, K::Silo, 20, 10);
    give_gold(&mut world, 1, 1e6);
    assert_eq!(
        check(&world, 1, &strike(StrikeKind::Nuke, target)),
        Err(Refusal::NoCluster)
    );
    let factory = finished(&mut world, 2, K::Factory, 70, 30);
    let quote = world.strike_quote(1, StrikeKind::Missile, Some(target));
    assert_eq!((quote.silos, quote.ready, quote.buildings), (1, 1, 1));
    assert!(quote.cells > 60 && quote.troops_killed > 0.0 && quote.flight >= 4.0);
    assert_eq!(quote.betrays, None);

    give_gold(&mut world, 1, 1e6);
    let troops_before = troops(&world, 2);
    order(&mut world, 1, strike(StrikeKind::Missile, target));
    assert!(world.events().iter().any(|e| matches!(
        e,
        Event::StrikeLaunched {
            against: Some(2),
            ..
        }
    )));
    let flying = world.strikes()[0];
    assert!(flying.progress(world.tick()) < 0.1 && flying.arrives > world.tick());
    assert_eq!(
        check(&world, 1, &strike(StrikeKind::Missile, target)),
        Err(Refusal::SilosReloading)
    );
    let events = run(&mut world, 8);
    assert!(
        events
            .iter()
            .any(|e| matches!(e, Event::StrikeLanded { .. }))
    );
    assert!(world.strikes().is_empty());
    assert_eq!(world.waste()[target as usize], Waste::Wasteland);
    assert_eq!(world.owner()[target as usize], 0);
    assert!(world.building(factory).is_none());
    assert!(troops(&world, 2) < troops_before + 200.0);
    assert_counts(&world);

    run(&mut world, 250);
    assert_eq!(world.waste()[target as usize], Waste::None);
}

#[test]
fn silos_have_range_and_nukes_kill_in_proportion() {
    let mut map = plains(600, 100, &[[10, 50], [590, 50]]);
    flood(&mut map, 300, 0, 303, 100);
    let mut world = blank(map);
    paint(&mut world, 1, 0, 0, 300, 100);
    paint(&mut world, 2, 303, 0, 600, 100);
    let silo = cluster(&mut world, 1, K::Silo, 100, 40);
    give_gold(&mut world, 1, 1e6);
    set_troops(&mut world, 2, 40_000.0);
    let far = at(&world, 480, 50);
    assert_eq!(
        check(&world, 1, &strike(StrikeKind::Nuke, far)),
        Err(Refusal::OutOfRange)
    );
    // Upgrades reach further.
    for _ in 0..3 {
        give_gold(&mut world, 1, 1e7);
        world.step(&[(1, Command::Upgrade { id: silo })]);
        run(&mut world, 30);
    }
    give_gold(&mut world, 1, 1e6);
    order(&mut world, 1, strike(StrikeKind::Nuke, far));
    let land_before = land(&world, 2) as f32;
    let troops_before = troops(&world, 2);
    let events = run(&mut world, 15);
    let Some(Event::StrikeLanded {
        cells,
        troops_killed,
        ..
    }) = events
        .iter()
        .find(|e| matches!(e, Event::StrikeLanded { .. }))
    else {
        panic!("did not land");
    };
    assert!(*cells > 1_200);
    let expected = troops_before * *cells as f32 / land_before;
    assert!(
        (*troops_killed / expected - 1.0).abs() < 0.3,
        "{troops_killed} {expected}"
    );
    assert_eq!(world.waste()[far as usize], Waste::Nuclear);
    assert_counts(&world);
}

#[test]
fn striking_an_ally_is_treason() {
    let (mut world, target) = silos(1);
    world.set_alliance(1, 2, true);
    assert_eq!(
        world.would_betray(1, &strike(StrikeKind::Missile, target)),
        Some(2)
    );
    order(&mut world, 1, strike(StrikeKind::Missile, target));
    assert!(world.is_traitor(1) && !world.allied(1, 2));
}

#[test]
fn a_mirv_costs_the_hoard_and_cripples_without_conquering() {
    let (mut world, target) = silos(3);
    assert_eq!(world.strike_price(1, StrikeKind::Mirv), MIRV_FLOOR);
    give_gold(&mut world, 1, MIRV_FLOOR - 1.0);
    assert_eq!(
        check(&world, 1, &strike(StrikeKind::Mirv, target)),
        Err(Refusal::NotEnoughGold)
    );
    // A rich nation pays nearly all it can hold.
    world.nations[0].bonuses.storage += 100_000.0;
    let price = world.strike_price(1, StrikeKind::Mirv);
    assert_eq!(price, (world.nation(1).unwrap().storage() * 0.9).floor());
    give_gold(&mut world, 1, price);
    let own = at(&world, 10, 40);
    assert_eq!(
        check(&world, 1, &strike(StrikeKind::Mirv, own)),
        Err(Refusal::NoTarget)
    );
    set_troops(&mut world, 2, 20_000.0);
    let theirs = land(&world, 2);
    let mine = land(&world, 1);
    order(&mut world, 1, strike(StrikeKind::Mirv, target));
    assert!(gold(&world, 1) < 100.0);
    let events = run(&mut world, 25);
    assert!(events.iter().any(|e| matches!(
        e,
        Event::MirvSplit { against: 2, warheads, .. } if *warheads >= 6
    )));
    assert!(
        land(&world, 2) < theirs / 2,
        "{} of {theirs}",
        land(&world, 2)
    );
    assert!(troops(&world, 2) < 10_000.0);
    assert!(land(&world, 1) <= mine + 50, "no ground handed over");
    assert!(world.strike_quote(1, StrikeKind::Mirv, None).ready == 0);
    assert_counts(&world);
}

#[test]
fn one_level_two_port_builds_two_warships_that_patrol_by_themselves() {
    let mut world = straits();
    let port = finished(&mut world, 1, K::Port, 48, 20);
    give_gold(&mut world, 1, 1e5);
    let offer = world.unit_offer(1, UnitKind::Warship);
    assert_eq!(offer.refusal, Some(Refusal::PortTooSmall));
    world.step(&[(1, Command::Upgrade { id: port })]);
    run(&mut world, 60);
    give_gold(&mut world, 1, 1e5);
    let offer = world.unit_offer(1, UnitKind::Warship);
    assert_eq!(
        (offer.refusal, offer.limit, offer.yard),
        (None, 2, Some(port))
    );
    let buy = Command::BuyUnit {
        kind: UnitKind::Warship,
        at: port,
    };
    order(&mut world, 1, buy);
    give_gold(&mut world, 1, WARSHIP_PRICE);
    order(&mut world, 1, buy);
    give_gold(&mut world, 1, WARSHIP_PRICE);
    assert_eq!(check(&world, 1, &buy), Err(Refusal::UnitLimit));
    let start = world.units()[0].position;
    let mut far = 0.0f32;
    for _ in 0..60 {
        run(&mut world, 1);
        let ship = &world.units()[0];
        far = far.max((ship.position[0] - start[0]).hypot(ship.position[1] - start[1]));
        let report = world.unit_report(ship.id).unwrap();
        assert_ne!(report.status, UnitStatus::Holding, "{report:?}");
    }
    assert!(far > 8.0, "{far}");

    // Two more ports beside it raise the limit to five.
    finished(&mut world, 1, K::Port, 48, 26);
    finished(&mut world, 1, K::Port, 48, 32);
    assert_eq!(world.unit_limit(1, UnitKind::Warship), UNIT_LIMIT);
    assert_counts(&world);
}

#[test]
fn the_interface_can_explain_population_clusters_and_fronts() {
    let mut world = coast();
    let before = world.population_breakdown(1).unwrap();
    let spot = at(&world, 20, 10);
    let gain = world.build_gain(1, K::City, spot);
    let city = finished(&mut world, 1, K::City, 20, 10);
    run(&mut world, 1);
    let after = world.population_breakdown(1).unwrap();
    assert!((after.population - before.population - gain.population).abs() < 1.0);
    assert_eq!(after.cities, CITY_POPULATION);
    let parts = after.base + after.land + after.cities + after.city_clusters;
    assert!((parts + after.other_buildings - after.population).abs() < 1.0);
    // Every level adds the same stated amount: no ceiling.
    for level in 1..6 {
        let gain = world.upgrade_gain(city);
        assert!(gain.population >= CITY_POPULATION, "{level}: {gain:?}");
        world.buildings[0].level += 1;
    }

    let next = at(&world, 20, 16);
    let preview = world.cluster_preview(1, K::City, next);
    assert_eq!(
        (preview.count, preview.completes, preview.members.len()),
        (2, false, 1)
    );
    finished(&mut world, 1, K::City, 20, 16);
    let third = at(&world, 20, 22);
    let preview = world.cluster_preview(1, K::City, third);
    assert_eq!((preview.count, preview.completes), (3, true));

    let report = world.front_report(1, 2).unwrap();
    assert!(!report.active && report.border > 0);
    assert!(report.attacker_committed > 0.0 && report.defender_committed > 0.0);
    finished(&mut world, 2, K::Outpost, 45, 20);
    let report = world.front_report(1, 2).unwrap();
    assert!(
        report
            .modifiers
            .iter()
            .any(|m| m.name == "Outpost" && !m.helps_attacker)
    );
}

#[test]
fn a_nuke_destroys_the_tank_under_it() {
    let mut world = coast();
    let yard = cluster(&mut world, 2, K::Outpost, 70, 10);
    give_gold(&mut world, 2, 1e5);
    let kind = UnitKind::Tank;
    order(&mut world, 2, Command::BuyUnit { kind, at: yard });
    cluster(&mut world, 1, K::Silo, 10, 10);
    give_gold(&mut world, 1, 1e6);
    let cell = world.cell_of(world.units()[0].position);
    order(&mut world, 1, strike(StrikeKind::Nuke, cell));
    let events = run(&mut world, 20);
    assert!(
        events
            .iter()
            .any(|e| matches!(e, Event::UnitDestroyed { .. }))
    );
    assert!(world.units().is_empty());
    assert_counts(&world);
}

#[test]
fn only_kinds_that_gain_from_it_report_a_cluster() {
    let mut world = coast();
    for y in [10, 16, 22] {
        finished(&mut world, 1, K::Bank, 20, y);
    }
    assert!(world.buildings().iter().all(|b| !b.clustered));
    assert!(!world.has_cluster(1, K::Bank));
    let next = at(&world, 20, 28);
    let preview = world.cluster_preview(1, K::Bank, next);
    assert!(preview.members.is_empty() && !preview.completes && !preview.joins);
}
