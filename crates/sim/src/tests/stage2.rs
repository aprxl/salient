//! Buildings, diplomacy and expedition boats.

use super::*;
use crate::systems::{buildings, landing};
use crate::{BuildingId, BuildingKind as K};

pub(super) fn at(world: &World, x: u32, y: u32) -> u32 {
    world.map().index(x, y) as u32
}

pub(super) fn give_gold(world: &mut World, id: NationId, gold: f64) {
    world.nations[usize::from(id) - 1].gold = gold;
}

pub(super) fn gold(world: &World, id: NationId) -> f64 {
    world.nation(id).unwrap().gold
}

/// Builds with gold supplied, without waiting.
pub(super) fn start(world: &mut World, id: NationId, kind: K, x: u32, y: u32) -> BuildingId {
    let cell = at(world, x, y);
    let cost = world.build_cost(id, kind);
    let before = gold(world, id);
    give_gold(world, id, cost);
    world.step(&[(id, Command::Build { kind, cell })]);
    give_gold(world, id, before);
    world.building_at(cell).expect("built").id
}

pub(super) fn finished(world: &mut World, id: NationId, kind: K, x: u32, y: u32) -> BuildingId {
    let building = start(world, id, kind, x, y);
    run(world, 30);
    assert!(world.building(building).unwrap().active());
    building
}

/// A 100 x 60 map with a sea in the right-hand ten columns: nation 1 holds
/// x < 45, nation 2 the rest of the land.
pub(super) fn coast() -> World {
    let mut map = plains(100, 60, &[[10, 30], [70, 30]]);
    flood(&mut map, 90, 0, 100, 60);
    let mut world = blank(map);
    paint(&mut world, 1, 0, 0, 45, 60);
    paint(&mut world, 2, 45, 0, 90, 60);
    set_troops(&mut world, 1, 8_000.0);
    set_troops(&mut world, 2, 8_000.0);
    world
}

#[test]
fn sites_are_checked_with_reasons() {
    let mut world = coast();
    give_gold(&mut world, 1, 10_000.0);
    let waste = [at(&world, 30, 30)];
    world.lay_waste(&waste, Waste::Wasteland);
    let build = |kind, cell| Command::Build { kind, cell };
    let cases = [
        (at(&world, 95, 5), K::Factory, Refusal::OnWater),
        (waste[0], K::Factory, Refusal::OnWaste),
        (at(&world, 60, 5), K::Factory, Refusal::NotYourLand),
        (at(&world, 10, 10), K::Port, Refusal::NotOnCoast),
    ];
    for (cell, kind, refusal) in cases {
        assert_eq!(check(&world, 1, &build(kind, cell)), Err(refusal));
        assert!(!refusal.to_string().is_empty());
    }
    // Ports reach water two cells away, not three.
    assert_eq!(check(&world, 2, &build(K::Port, at(&world, 88, 5))), {
        give_gold(&mut world, 2, 10_000.0);
        Ok(())
    });
    assert_eq!(
        world.check_site(2, K::Port, at(&world, 87, 5)),
        Err(Refusal::NotOnCoast)
    );

    // Spacing holds across nations.
    start(&mut world, 1, K::Factory, 44, 10);
    assert_eq!(
        world.check_site(2, K::City, at(&world, 48, 10)),
        Err(Refusal::TooClose)
    );
    assert_eq!(world.check_site(2, K::City, at(&world, 49, 10)), Ok(()));

    give_gold(&mut world, 1, 0.0);
    assert_eq!(
        check(&world, 1, &build(K::City, at(&world, 10, 40))),
        Err(Refusal::NotEnoughGold)
    );

    let near = world
        .placement_near(1, K::Factory, at(&world, 44, 10), 10)
        .expect("a site");
    assert_eq!(world.check_site(1, K::Factory, near), Ok(()));
    assert_eq!(world.placement_near(1, K::Port, at(&world, 5, 5), 10), None);
}

#[test]
fn building_takes_time_and_prices_rise() {
    let mut world = coast();
    assert!(gold(&world, 1) >= world.build_cost(1, K::Market));
    assert!(gold(&world, 1) >= world.build_cost(1, K::Factory));
    let before = world.nation(1).unwrap().income();
    let first_price = world.build_cost(1, K::Factory);
    let id = start(&mut world, 1, K::Factory, 10, 10);
    assert!(world.events().contains(&Event::BuildingStarted {
        id,
        nation: 1,
        kind: K::Factory
    }));
    assert_eq!(world.nation(1).unwrap().income(), before, "not yet working");
    assert_eq!(
        world.build_cost(1, K::Factory),
        (first_price * price_factor(1)).round()
    );
    assert_eq!(
        world.build_cost(1, K::City),
        crate::balance::building_cost(K::City)
    );
    assert_eq!(
        check(&world, 1, &Command::Upgrade { id }),
        Err(Refusal::StillBuilding)
    );
    assert_eq!(
        check(&world, 2, &Command::Upgrade { id }),
        Err(Refusal::NotYourBuilding)
    );
    let events = run(&mut world, 10);
    assert!(events.contains(&Event::BuildingFinished {
        id,
        nation: 1,
        level: 1
    }));
    let working = world.nation(1).unwrap().income();
    assert!((working - before - FACTORY_INCOME - EXPLORATION_INCOME).abs() < 1e-9);

    let first_upgrade = world.upgrade_cost(id).unwrap();
    give_gold(&mut world, 1, first_upgrade);
    world.step(&[(1, Command::Upgrade { id })]);
    assert!(gold(&world, 1) < 5.0);
    assert_eq!(
        world.building(id).unwrap().level,
        1,
        "old level works meanwhile"
    );
    run(&mut world, 10);
    assert_eq!(world.building(id).unwrap().level, 2);
    assert!(world.upgrade_cost(id).unwrap() > first_upgrade);

    let outpost = finished(&mut world, 1, K::Outpost, 30, 10);
    // Outposts have levels too.
    assert!(world.upgrade_cost(outpost).is_some());

    world.step(&[(1, Command::Demolish { id })]);
    assert!(world.building(id).is_none());
    assert_eq!(world.build_cost(1, K::Factory), first_price);
    let next = start(&mut world, 1, K::Factory, 10, 10);
    assert!(next > outpost, "ids are never reused");
}

#[test]
fn three_close_together_make_a_cluster_once() {
    let mut world = coast();
    let base = world.nation(1).unwrap().income();
    let income = |world: &World| world.nation(1).unwrap().income() - base;
    let each = FACTORY_INCOME + EXPLORATION_INCOME;
    finished(&mut world, 1, K::Factory, 10, 10);
    finished(&mut world, 1, K::Factory, 16, 10);
    assert!((income(&world) - 2.0 * each).abs() < 1e-9);
    let start_third = start(&mut world, 1, K::Factory, 10, 16);
    let events = run(&mut world, 10);
    assert!(events.contains(&Event::ClusterFormed {
        nation: 1,
        kind: K::Factory
    }));
    assert!(world.building(start_third).unwrap().clustered);
    let bonus = f64::from(CLUSTER_BONUS) * FACTORY_INCOME;
    assert!((income(&world) - 3.0 * (each + bonus)).abs() < 1e-9);
    finished(&mut world, 1, K::Factory, 16, 16);
    assert!(
        (income(&world) - 4.0 * (each + bonus)).abs() < 1e-9,
        "no stacking"
    );

    // A far one gains nothing; a metropolis lifts a neighbouring city.
    let far = finished(&mut world, 1, K::Factory, 40, 50);
    assert!(!world.building(far).unwrap().boosted);
    for (x, y) in [(10, 30), (20, 30), (15, 38)] {
        finished(&mut world, 1, K::City, x, y);
    }
    let beside = finished(&mut world, 1, K::City, 33, 30);
    let city = *world.building(beside).unwrap();
    assert!(!city.clustered && city.boosted);
    assert!(world.has_cluster(1, K::City) && !world.has_cluster(1, K::Port));
}

#[test]
fn every_kind_contributes_as_designed() {
    let mut world = coast();
    let before = world.stats(1).unwrap();
    let sites = [(10, 5), (10, 15), (10, 25), (10, 35), (10, 45), (20, 55)];
    let kinds = [K::Market, K::Bank, K::City, K::Base, K::Hospital, K::Silo];
    for ((x, y), kind) in sites.into_iter().zip(kinds) {
        finished(&mut world, 1, kind, x, y);
    }
    let after = world.stats(1).unwrap();
    assert!(after.income > before.income + MARKET_INCOME);
    assert!(after.storage >= before.storage + BANK_STORAGE);
    assert!(after.population >= before.population + CITY_POPULATION);
    assert!(after.availability >= before.availability + BASE_AVAILABILITY);
    let bonuses = world.nation(1).unwrap().bonuses;
    assert!(bonuses.replenish >= BASE_REPLENISH + HOSPITAL_REPLENISH);
}

#[test]
fn capture_costs_a_level_and_banks_are_looted() {
    let mut world = coast();
    let factory = finished(&mut world, 2, K::Factory, 60, 10);
    give_gold(&mut world, 2, 5_000.0);
    let cost = world.upgrade_cost(factory).unwrap();
    world.step(&[(2, Command::Upgrade { id: factory })]);
    run(&mut world, 10);
    let bank = finished(&mut world, 2, K::Bank, 60, 30);
    let unfinished = start(&mut world, 2, K::City, 60, 50);
    assert!(cost > 0.0);

    give_gold(&mut world, 1, 0.0);
    give_gold(&mut world, 2, 1_000.0);
    let cell = at(&world, 60, 10) as usize;
    territory::set_cell(&mut world, cell, 1, Waste::None);
    let taken = *world.building(factory).unwrap();
    assert_eq!((taken.owner, taken.level), (1, 1));

    world.events.clear();
    let cell = at(&world, 60, 30) as usize;
    territory::set_cell(&mut world, cell, 1, Waste::None);
    assert!((gold(&world, 1) - 1_000.0 * BANK_LOOT).abs() < 1e-6);
    assert!((gold(&world, 2) - 1_000.0 * (1.0 - BANK_LOOT)).abs() < 1e-6);

    let cell = at(&world, 60, 50) as usize;
    territory::set_cell(&mut world, cell, 1, Waste::None);
    assert!(
        world.building(unfinished).is_none(),
        "unfinished work is lost"
    );

    // Laying waste destroys.
    let cell = [at(&world, 60, 10)];
    world.lay_waste(&cell, Waste::Nuclear);
    assert!(world.building(factory).is_none());
    assert!(world.building_at(cell[0]).is_none());
    let _ = bank;
    buildings::refresh(&mut world);
    assert_counts(&world);

    // A level 1 building survives capture about half the time.
    let mut survived = 0;
    let mut world = coast();
    for round in 0..40 {
        let y = 5 + (round % 8) * 6;
        let id = finished(&mut world, 2, K::Market, 70, y);
        let cell = at(&world, 70, y) as usize;
        territory::set_cell(&mut world, cell, 1, Waste::None);
        if world.building(id).is_some() {
            survived += 1;
            world.step(&[(1, Command::Demolish { id })]);
        }
        territory::set_cell(&mut world, cell, 2, Waste::None);
    }
    assert!((10..=30).contains(&survived), "{survived}");
}

#[test]
fn ports_and_cities_supply_cut_off_land() {
    let mut world = coast();
    // Two detached pieces of 2 inside 1's half, one with a city.
    paint(&mut world, 2, 5, 5, 20, 20);
    // Too large to be a pocket, which would fall to the attack at once.
    paint(&mut world, 2, 5, 35, 20, 60);
    finished(&mut world, 2, K::City, 12, 12);
    set_troops(&mut world, 1, 8_000.0);
    set_troops(&mut world, 2, 8_000.0);
    world.step(&[(1, Command::SetCommitment(1)), (1, attack(2))]);
    run(&mut world, 3);
    assert!(
        !world.is_cut_off(at(&world, 8, 8) as usize),
        "city supplies"
    );
    assert!(world.is_cut_off(at(&world, 8, 40) as usize));
    run(&mut world, 30);
    assert!(!world.is_cut_off(at(&world, 8, 40) as usize), "only in war");
}

#[test]
fn an_outpost_holds_the_ground_around_it() {
    let lost_near = |outpost: bool| {
        let mut world = coast();
        if outpost {
            finished(&mut world, 2, K::Outpost, 55, 30);
        }
        set_troops(&mut world, 1, 8_000.0);
        set_troops(&mut world, 2, 6_000.0);
        world.step(&[(1, Command::SetCommitment(90)), (1, attack(2))]);
        run(&mut world, 8);
        (45..65)
            .flat_map(|x| (20..40).map(move |y| (x, y)))
            .filter(|&(x, y)| world.owner()[world.map().index(x, y)] == 1)
            .count()
    };
    let (open, guarded) = (lost_near(false), lost_near(true));
    assert!(guarded * 3 < open * 2, "{guarded} v {open}");
}

#[test]
fn alliances_are_offered_accepted_renewed_and_run_out() {
    let mut world = duel(6_000.0, 6_000.0);
    let offer = |to| Command::OfferAlliance { to };
    assert_eq!(
        check(&world, 2, &Command::AcceptAlliance { from: 1 }),
        Err(Refusal::NoOffer)
    );
    world.step(&[(1, offer(2))]);
    assert!(
        world
            .events()
            .contains(&Event::AllianceOffered { from: 1, to: 2 })
    );
    assert_eq!(check(&world, 1, &offer(2)), Err(Refusal::AlreadyOffered));
    world.step(&[(2, Command::RejectAlliance { from: 1 })]);
    assert!(
        world
            .events()
            .contains(&Event::AllianceRejected { by: 2, from: 1 })
    );

    world.step(&[(1, offer(2))]);
    run(&mut world, 31);
    assert_eq!(
        check(&world, 2, &Command::AcceptAlliance { from: 1 }),
        Err(Refusal::NoOffer),
        "offers lapse"
    );

    // An existing war ends when they ally.
    world.step(&[(1, attack(2))]);
    assert!(world.at_war(1, 2) && !world.may_trade(1, 2));
    world.step(&[(1, offer(2)), (2, offer(1))]);
    assert!(
        world
            .events()
            .contains(&Event::AllianceFormed { a: 2, b: 1 })
            || world.allied(1, 2)
    );
    assert!(world.allied(2, 1) && world.attacks().is_empty() && world.may_trade(1, 2));
    assert_eq!(check(&world, 1, &offer(2)), Err(Refusal::AlreadyAllied));

    run(&mut world, 250);
    world.step(&[(2, offer(1))]);
    world.step(&[(1, Command::AcceptAlliance { from: 2 })]);
    assert!(
        world
            .events()
            .contains(&Event::AllianceRenewed { a: 2, b: 1 })
    );
    run(&mut world, 250);
    assert!(world.allied(1, 2), "renewed for another five minutes");
    let events = run(&mut world, 60);
    assert!(events.contains(&Event::AllianceEnded { a: 1, b: 2 }));
    assert!(!world.allied(1, 2) && !world.is_traitor(1) && !world.is_traitor(2));
}

#[test]
fn leaving_takes_notice_and_embargoes_stop_trade() {
    let mut world = duel(6_000.0, 6_000.0);
    world.set_alliance(1, 2, true);
    world.step(&[(1, Command::LeaveAlliance { with: 2 })]);
    assert_eq!(
        check(&world, 2, &Command::LeaveAlliance { with: 1 }),
        Err(Refusal::AlreadyLeaving)
    );
    run(&mut world, 29);
    assert!(world.allied(1, 2));
    run(&mut world, 2);
    assert!(!world.allied(1, 2) && !world.is_traitor(1));

    world.step(&[(2, Command::Embargo { target: 1 })]);
    assert!(world.embargoed(1, 2) && !world.may_trade(1, 2));
    assert!(world.relation(1, 2).embargo_by(2, 1));
    assert!(!world.relation(1, 2).embargo_by(1, 2));
    assert_eq!(
        check(&world, 1, &Command::LiftEmbargo { target: 2 }),
        Err(Refusal::NotEmbargoed)
    );
    world.step(&[(2, Command::LiftEmbargo { target: 1 })]);
    assert!(world.may_trade(1, 2));
}

#[test]
fn attacking_an_ally_brands_a_traitor_and_is_remembered() {
    let mut world = duel(6_000.0, 6_000.0);
    world.set_alliance(1, 2, true);
    assert_eq!(world.would_betray(1, &attack(2)), Some(2));
    assert_eq!(check(&world, 1, &attack(2)), Ok(()));
    world.step(&[(1, attack(2))]);
    assert!(world.is_traitor(1) && !world.is_traitor(2) && !world.allied(1, 2));
    let relation = world.relation(2, 1);
    assert_eq!(
        (relation.betrayals_by(1, 2), relation.betrayals_by(2, 1)),
        (1, 0)
    );
    assert_eq!(relation.wars, 1);
    assert_eq!(world.nation(1).unwrap().betrayals, 1);
    assert_eq!(world.would_betray(1, &attack(2)), None);
    run(&mut world, 91);
    assert!(!world.is_traitor(1));
    world.step(&[(1, attack(2))]);
    assert_eq!(world.relation(1, 2).wars, 2, "a later war counts again");
}

/// Two mainlands-and-islands: nation 1 on the left coast, nation 2 to the
/// right of a strait, an island between, and a lake that goes nowhere.
pub(super) fn straits() -> World {
    let mut map = plains(160, 80, &[[10, 40], [140, 40]]);
    flood(&mut map, 50, 0, 110, 80);
    for y in 30..50 {
        for x in 70..90 {
            let i = map.index(x, y);
            map.terrain[i] = Terrain::Plains;
            map.land_cells += 1;
        }
    }
    flood(&mut map, 5, 5, 15, 15);
    let mut world = blank(map);
    paint(&mut world, 1, 0, 0, 50, 80);
    paint(&mut world, 2, 110, 0, 160, 80);
    set_troops(&mut world, 1, 12_000.0);
    set_troops(&mut world, 2, 8_000.0);
    world
}

pub(super) fn sail(cell: u32) -> Command {
    Command::LaunchBoat {
        cell,
        percent: None,
    }
}

/// Every position of every boat must be on water until it arrives.
pub(super) fn run_at_sea(world: &mut World, seconds: u32) -> Vec<Event> {
    let mut events = Vec::new();
    for _ in 0..seconds * SECOND {
        world.step(&[]);
        events.extend_from_slice(world.events());
        for boat in world.boats() {
            let [x, y] = boat.position;
            let i = world.map().index(x as u32, y as u32);
            assert!(world.map().terrain[i].is_water(), "ashore at {x} {y}");
        }
    }
    events
}

#[test]
fn boats_need_a_port_and_a_reachable_shore() {
    let mut world = straits();
    let island = at(&world, 70, 40);
    assert_eq!(check(&world, 1, &sail(island)), Err(Refusal::NoPort));
    finished(&mut world, 1, K::Port, 48, 40);
    let cases = [
        (at(&world, 60, 10), Refusal::NotAShore),
        (at(&world, 130, 40), Refusal::NotAShore),
        (at(&world, 49, 10), Refusal::OwnShore),
    ];
    for (cell, refusal) in cases {
        assert_eq!(check(&world, 1, &sail(cell)), Err(refusal), "{cell}");
    }
    // The lake shore is nation 1's; give it away to test reachability.
    paint(&mut world, 2, 15, 5, 17, 15);
    assert_eq!(
        check(&world, 1, &sail(at(&world, 15, 8))),
        Err(Refusal::ShoreUnreachable)
    );
    set_troops(&mut world, 1, 100.0);
    assert_eq!(check(&world, 1, &sail(island)), Err(Refusal::TooFewTroops));
}

#[test]
fn a_boat_founds_a_colony_on_an_island() {
    let mut world = straits();
    let port = finished(&mut world, 1, K::Port, 48, 40);
    set_troops(&mut world, 1, 12_000.0);
    let island = at(&world, 70, 40);
    let load = world.boat_load(1, None);
    assert_eq!(world.boat_capacity(1), (2, 2));
    world.step(&[(1, sail(island))]);
    let boat = world.boats()[0].clone();
    assert!(world.events().contains(&Event::BoatLaunched {
        id: boat.id,
        nation: 1,
        target: island,
        against: None
    }));
    assert_eq!((boat.port, boat.troops), (port, load));
    assert!(boat.health > 0.0 && boat.path.len() >= 2);
    assert!((troops(&world, 1) + load - 12_000.0).abs() < 100.0);
    assert_eq!(world.stats(1).unwrap().at_sea, load);
    assert_eq!(world.boat_capacity(1), (1, 2));
    world.step(&[(1, sail(island))]);
    assert_eq!(check(&world, 1, &sail(island)), Err(Refusal::AllBoatsAtSea));
    let events = run_at_sea(&mut world, 10);
    assert!(events.contains(&Event::BoatArrived {
        id: boat.id,
        nation: 1,
        cell: island
    }));
    assert_eq!(world.owner()[island as usize], 1);
    assert!(world.boats().is_empty());
    run_at_sea(&mut world, 60);
    assert_eq!(world.owner()[at(&world, 89, 49) as usize], 1, "colony grew");
    assert_counts(&world);
}

#[test]
fn a_boat_opens_a_beachhead_on_an_enemy_shore() {
    let mut world = straits();
    finished(&mut world, 1, K::Port, 48, 40);
    set_troops(&mut world, 1, 30_000.0);
    let shore = at(&world, 110, 40);
    world.step(&[(
        1,
        Command::LaunchBoat {
            cell: shore,
            percent: Some(80),
        },
    )]);
    assert!(matches!(
        world.events().last(),
        Some(Event::BoatLaunched {
            against: Some(2),
            ..
        })
    ));
    let events = run_at_sea(&mut world, 8);
    assert!(events.contains(&Event::WarStarted {
        attacker: 1,
        defender: 2
    }));
    assert_eq!(world.owner()[shore as usize], 1);
    assert_eq!(world.landings()[0].target, Some(2));
}

#[test]
fn boats_come_home_on_recall_or_a_friendly_shore() {
    let mut world = straits();
    finished(&mut world, 1, K::Port, 48, 40);
    set_troops(&mut world, 1, 12_000.0);
    let shore = at(&world, 110, 40);
    world.step(&[(1, sail(shore))]);
    let id = world.boats()[0].id;
    run_at_sea(&mut world, 2);
    assert_eq!(
        check(&world, 2, &Command::RecallBoat { id }),
        Err(Refusal::NoSuchBoat)
    );
    world.step(&[(1, Command::RecallBoat { id })]);
    assert_eq!(
        check(&world, 1, &Command::RecallBoat { id }),
        Err(Refusal::AlreadyReturning)
    );
    let before = troops(&world, 1);
    let events = run_at_sea(&mut world, 5);
    assert!(events.contains(&Event::BoatReturned { id, nation: 1 }));
    assert!(troops(&world, 1) > before + 1_000.0);

    // Allied while under way: the troops come back.
    world.step(&[(1, sail(shore))]);
    world.set_alliance(1, 2, true);
    let events = run_at_sea(&mut world, 20);
    assert!(
        events
            .iter()
            .any(|e| matches!(e, Event::BoatReturned { .. }))
    );
    assert_eq!(world.owner()[shore as usize], 2);
    assert!(!world.is_traitor(1));

    // Sailing at an ally is a betrayal from the moment of launch.
    assert_eq!(world.would_betray(1, &sail(shore)), Some(2));
    world.step(&[(1, sail(shore))]);
    assert!(world.is_traitor(1) && !world.allied(1, 2));
}

#[test]
fn boats_of_the_dead_are_lost_and_a_shore_that_changed_hands_is_fought() {
    let mut map_world = straits();
    let world = &mut map_world;
    finished(world, 1, K::Port, 48, 40);
    set_troops(world, 1, 12_000.0);
    let island = at(world, 70, 40);
    world.step(&[(1, sail(island))]);
    // Someone else gets there first.
    paint(world, 2, 70, 30, 90, 50);
    let events = run_at_sea(world, 10);
    assert!(events.contains(&Event::WarStarted {
        attacker: 1,
        defender: 2
    }));

    world.step(&[(1, sail(at(world, 110, 40)))]);
    let id = world.boats()[0].id;
    paint(world, 2, 0, 0, 50, 80);
    landing::update(world);
    for i in 0..world.owner().len() {
        if world.owner()[i] == 1 {
            territory::set_cell(world, i, 2, Waste::None);
        }
    }
    world.step(&[]);
    assert!(world.events().contains(&Event::BoatLost { id, nation: 1 }));
    assert!(world.boats().is_empty() && world.buildings().iter().all(|b| b.owner == 2));
}

#[test]
fn routes_cross_the_large_map_over_water() {
    let map = Map::generate(&crate::map::MapConfig {
        width: 640,
        height: 400,
        seed: 4,
        setting: Setting::Taiga,
        nations: 8,
    });
    let water = crate::systems::water::Water::new(&map);
    let mut rng = Rng::new(1);
    let cells: Vec<u32> = (0..map.terrain.len() as u32)
        .filter(|&c| !water.landing_water(c as usize).is_empty())
        .filter(|&c| !map.terrain[c as usize].is_water())
        .collect();
    assert!(!cells.is_empty());
    let mut routed = 0;
    for _ in 0..200 {
        let pick = |rng: &mut Rng| cells[rng.range(0, cells.len() as u32) as usize];
        let (a, b) = (pick(&mut rng), pick(&mut rng));
        let start = water.landing_water(a as usize)[0];
        let goals = water.landing_water(b as usize);
        let connected = goals.iter().any(|&g| water.body(g) == water.body(start));
        let route = water.route(&[start], &goals);
        assert_eq!(route.is_some(), connected);
        if let Some((_, path)) = route {
            routed += 1;
            for step in path.windows(2) {
                assert!(water.clear(step[0], step[1]), "crosses land: {step:?}");
            }
        }
    }
    assert!(routed > 20, "{routed}");
}
