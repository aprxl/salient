//! One test per rule, on small hand-made maps.

use crate::balance::*;
use crate::map::{Map, Setting, Terrain};
use crate::rng::Rng;
use crate::systems::{combat, territory};
use crate::*;
use crate::{BuildingKind, StrikeKind, TraderKind, UnitKind};

mod chase;
mod flak;
mod outposts;
mod pockets;
mod rules16;
mod stage2;
mod stage3;
mod war;

const SECOND: u32 = TICKS_PER_SECOND;

/// A plains map with one spawn per entry.
fn plains(width: u32, height: u32, spawns: &[[u32; 2]]) -> Map {
    let cells = (width * height) as usize;
    Map {
        width,
        height,
        seed: 1,
        setting: Setting::Taiga,
        terrain: vec![Terrain::Plains; cells],
        elevation: vec![0.1; cells],
        spawns: spawns.to_vec(),
        land_cells: width * height,
    }
}

fn flood(map: &mut Map, x0: u32, y0: u32, x1: u32, y1: u32) {
    for y in y0..y1 {
        for x in x0..x1 {
            let i = map.index(x, y);
            if !map.terrain[i].is_water() {
                map.terrain[i] = Terrain::DeepWater;
                map.land_cells -= 1;
            }
        }
    }
}

/// A running match with every starting disc removed, ready to be painted.
fn blank(map: Map) -> World {
    // Rule tests measure the open front; the homeland has its own test.
    let config = MatchConfig {
        homeland_hold: 1.0,
        ..MatchConfig::default()
    };
    let mut world = World::new(map, config);
    for i in 0..world.owner().len() {
        if world.owner()[i] != 0 {
            territory::set_cell(&mut world, i, 0, Waste::None);
        }
    }
    world.begin();
    world
}

fn paint(world: &mut World, id: NationId, x0: u32, y0: u32, x1: u32, y1: u32) {
    for y in y0..y1 {
        for x in x0..x1 {
            let i = world.map().index(x, y);
            if !world.map().terrain[i].is_water() {
                territory::set_cell(world, i, id, Waste::None);
            }
        }
    }
}

fn set_troops(world: &mut World, id: NationId, troops: f32) {
    world.nations[usize::from(id) - 1].troops = troops;
}

/// Two nations splitting an 80 x 40 map down the middle.
fn duel(a: f32, b: f32) -> World {
    let mut world = blank(plains(80, 40, &[[10, 20], [70, 20]]));
    paint(&mut world, 1, 0, 0, 40, 40);
    paint(&mut world, 2, 40, 0, 80, 40);
    set_troops(&mut world, 1, a);
    set_troops(&mut world, 2, b);
    world
}

/// Like [`duel`], with a third nation across a channel so that taking the
/// other half is not yet victory.
fn duel_with_bystander(a: f32, b: f32) -> World {
    let mut map = plains(123, 40, &[[10, 20], [70, 20], [100, 20]]);
    flood(&mut map, 80, 0, 83, 40);
    let mut world = blank(map);
    paint(&mut world, 1, 0, 0, 40, 40);
    paint(&mut world, 2, 40, 0, 80, 40);
    paint(&mut world, 3, 83, 0, 123, 40);
    set_troops(&mut world, 1, a);
    set_troops(&mut world, 2, b);
    world
}

fn attack(target: NationId) -> Command {
    Command::Attack { target }
}

/// Runs for up to `seconds`, returning every event.
fn run(world: &mut World, seconds: u32) -> Vec<Event> {
    let mut events = Vec::new();
    for _ in 0..seconds * SECOND {
        world.step(&[]);
        events.extend_from_slice(world.events());
    }
    events
}

fn land(world: &World, id: NationId) -> u32 {
    world.nation(id).unwrap().land
}

fn troops(world: &World, id: NationId) -> f32 {
    world.nation(id).unwrap().troops
}

/// Recounts everything the world keeps incrementally.
fn assert_counts(world: &World) {
    let (width, height) = (world.map().width as usize, world.map().height as usize);
    let water = |i: usize| world.map().terrain[i].is_water();
    let count = world.nations().len();
    let mut land = vec![0u32; count + 1];
    let mut contacts = vec![[0u32; 64]; count + 1];
    let mut borders = vec![Vec::new(); count + 1];
    for i in 0..width * height {
        let owner = usize::from(world.owner()[i]);
        if water(i) || world.waste()[i] != Waste::None {
            assert_eq!(owner, 0, "cell {i} is owned water or waste");
        }
        if owner == 0 {
            continue;
        }
        land[owner] += 1;
        let (x, y) = (i % width, i / width);
        let mut touches = x == 0 || y == 0 || x == width - 1 || y == height - 1;
        territory::neighbours4(width, height, i, |n| {
            let category = if water(n) {
                62
            } else if world.waste()[n] != Waste::None {
                usize::from(territory::WASTE_CONTACT)
            } else {
                usize::from(world.owner()[n])
            };
            if category != owner {
                contacts[owner][category] += 1;
            }
            touches |= water(n) || usize::from(world.owner()[n]) != owner;
        });
        contacts[owner][62] += [x == 0, x == width - 1, y == 0, y == height - 1]
            .iter()
            .filter(|&&edge| edge)
            .count() as u32;
        if touches {
            borders[owner].push(i as u32);
        }
    }
    for nation in world.nations() {
        let id = usize::from(nation.id);
        assert_eq!(nation.land, land[id], "land of {id}");
        for (category, &expected) in contacts[id].iter().enumerate().take(63) {
            assert_eq!(
                world.grid.contact(nation.id, category as u8),
                expected,
                "contacts of {id} with {category}"
            );
        }
        let mut held = world.border_cells(nation.id).to_vec();
        held.sort_unstable();
        assert_eq!(held, borders[id], "border of {id}");
    }
    assert_buildings(world);
}

fn assert_buildings(world: &World) {
    let mut listed = 0;
    for (n, b) in world.buildings().iter().enumerate() {
        assert_eq!(world.owner()[b.cell as usize], b.owner, "{b:?}");
        assert_eq!(world.waste()[b.cell as usize], Waste::None);
        assert_eq!(world.building_at(b.cell), Some(b));
        assert!(b.level > 0 || b.ready_at.is_some());
        for other in &world.buildings()[n + 1..] {
            assert!(other.id > b.id);
            assert!(world.distance2(b.cell, other.cell) >= BUILDING_SPACING.pow(2));
        }
        listed += 1;
    }
    let marked = world.grid.structure.iter().filter(|&&s| s != 0).count();
    assert_eq!(marked, listed);
    for boat in world.boats() {
        let [x, y] = boat.position;
        let i = world.map().index(x as u32, y as u32);
        assert!(world.map().terrain[i].is_water(), "boat ashore");
        assert!(boat.troops > 0.0 && world.nation(boat.owner).unwrap().alive);
    }
    for unit in world.units() {
        let [x, y] = unit.position;
        let wet = world.map().terrain[world.map().index(x as u32, y as u32)].is_water();
        assert_eq!(wet, unit.kind == UnitKind::Warship, "{unit:?}");
        assert!(unit.health > 0.0 && unit.health <= UNIT_HEALTH);
        assert!(world.nation(unit.owner).unwrap().alive);
        assert!(world.unit_count(unit.owner, unit.kind) <= UNIT_LIMIT);
    }
    for trader in world.traders() {
        let [x, y] = trader.position;
        let wet = world.map().terrain[world.map().index(x as u32, y as u32)].is_water();
        assert_eq!(wet, trader.kind == TraderKind::Ship, "{trader:?}");
        assert!(world.nation(trader.owner).unwrap().alive);
    }
    for n in world.nations() {
        assert!(n.gold >= 0.0 && n.troops >= 0.0, "{n:?}");
    }
}

fn assert_unique(cells: &[u32]) {
    let mut sorted = cells.to_vec();
    sorted.sort_unstable();
    sorted.dedup();
    assert_eq!(sorted.len(), cells.len(), "repeated changed cells");
}

#[test]
fn spawns_are_swapped_before_the_match() {
    let spawns = [[10, 10], [50, 10], [30, 30]];
    let mut world = World::new(plains(60, 40, &spawns), MatchConfig::default());
    assert_eq!(world.phase(), Phase::Spawning);
    assert!(!world.changed_cells().is_empty());
    let at = |world: &World, spawn: [u32; 2]| world.owner()[world.map().index(spawn[0], spawn[1])];
    assert_eq!(at(&world, spawns[0]), 1);
    let before = land(&world, 1);
    assert_eq!(check(&world, 1, &attack(2)), Err(Refusal::MatchNotStarted));

    world.step(&[(1, Command::PickSpawn(1))]);
    assert_eq!((at(&world, spawns[0]), at(&world, spawns[1])), (2, 1));
    assert_eq!(world.nation(1).unwrap().spawn, 1);
    assert_eq!(world.spawn_holder(0), 2);
    assert_eq!(land(&world, 1), before);
    assert_eq!(world.tick(), 0, "no time passes while choosing");
    assert_unique(world.changed_cells());
    assert_counts(&world);

    world.step(&[(1, Command::Begin)]);
    assert_eq!(world.phase(), Phase::Running);
    assert!(world.events().contains(&Event::MatchStarted));
    assert_eq!(world.tick(), 1);
    assert_eq!(
        check(&world, 1, &Command::PickSpawn(0)),
        Err(Refusal::MatchStarted)
    );
}

#[test]
fn refused_commands_say_why_and_change_nothing() {
    let mut world = blank(plains(60, 20, &[[5, 5], [30, 5], [55, 5]]));
    paint(&mut world, 1, 0, 0, 10, 20);
    paint(&mut world, 2, 10, 0, 20, 20);
    paint(&mut world, 3, 40, 0, 60, 20);
    let cases = [
        (attack(1), Refusal::OwnNation),
        (attack(3), Refusal::NoSharedBorder),
        (attack(9), Refusal::NoSuchTarget),
        (Command::CancelAttack { target: 2 }, Refusal::NotAttacking),
        (Command::ClearWaste, Refusal::NoAdjacentWaste),
        (Command::CancelClearWaste, Refusal::NotClearing),
        (Command::SetCommitment(0), Refusal::BadCommitment),
        (Command::SetCommitment(101), Refusal::BadCommitment),
    ];
    for (command, refusal) in cases {
        assert_eq!(check(&world, 1, &command), Err(refusal), "{command:?}");
        assert!(!refusal.to_string().is_empty());
        world.step(&[(1, command), (0, command), (200, command)]);
    }
    assert!(world.attacks().is_empty());
    assert_eq!(world.nation(1).unwrap().commitment, DEFAULT_COMMITMENT);
}

#[test]
fn gold_is_capped_and_troops_fill_towards_the_maximum() {
    let mut world = blank(plains(60, 40, &[[10, 10], [50, 10]]));
    paint(&mut world, 1, 0, 0, 20, 20);
    paint(&mut world, 2, 40, 0, 60, 20);
    let stats = world.stats(1).unwrap();
    assert_eq!(
        stats.population,
        BASE_POPULATION + 400.0 * POPULATION_PER_CELL / (1.0 + 400.0 / LAND_POPULATION_KNEE)
    );
    assert_eq!(stats.max_troops, stats.population * MIN_AVAILABILITY);
    assert_eq!(stats.storage, BASE_STORAGE + 400.0 * STORAGE_PER_CELL);

    world.nations[0].gold = stats.storage + 100.0;
    world.step(&[]);
    assert_eq!(
        world.stats(1).unwrap().gold,
        world.stats(1).unwrap().storage
    );

    let max = world.stats(1).unwrap().max_troops;
    let gain = |world: &mut World, from: f32| {
        set_troops(world, 1, from);
        world.step(&[]);
        troops(world, 1) - from
    };
    let (low, middle, high) = (
        gain(&mut world, max * 0.01),
        gain(&mut world, max * 0.5),
        gain(&mut world, max * 0.99),
    );
    assert!(middle > 3.0 * low && middle > 3.0 * high && low > 0.0 && high > 0.0);

    // Buildings will raise these through the bonuses.
    world.nations[0].bonuses.availability = 0.9;
    assert_eq!(world.stats(1).unwrap().availability, 1.0);
    world.nations[0].bonuses.availability = 0.0;

    set_troops(&mut world, 1, max * 2.0);
    world.step(&[]);
    assert!(troops(&world, 1) < max * 2.0 && troops(&world, 1) > max);
    run(&mut world, 120);
    assert!((troops(&world, 1) - world.stats(1).unwrap().max_troops).abs() < 1.0);
}

#[test]
fn expansion_is_automatic_and_stops_at_water_and_waste() {
    let mut map = plains(90, 40, &[[10, 20], [60, 20]]);
    flood(&mut map, 30, 0, 33, 40);
    let mut world = World::new(map, MatchConfig::default());
    let wall: Vec<u32> = (0..40).map(|y| world.map().index(20, y) as u32).collect();
    world.lay_waste(&wall, Waste::Wasteland);
    world.begin();
    run(&mut world, 90);
    assert_eq!(land(&world, 1), 20 * 40, "fills up to the waste line");
    assert!(wall.iter().all(|&c| world.owner()[c as usize] == 0));
    world.lay_waste(&wall, Waste::None);
    run(&mut world, 90);
    assert_eq!(land(&world, 1), 30 * 40, "but never crosses water");
    assert_counts(&world);
}

#[test]
fn a_strong_attack_eliminates_a_nation() {
    let mut world = duel_with_bystander(12_000.0, 3_000.0);
    world.nations[1].gold = 4_000.0;
    let gold = world.nation(1).unwrap().gold;
    world.step(&[(1, Command::SetCommitment(80)), (1, attack(2))]);
    assert!(world.events().contains(&Event::WarStarted {
        attacker: 1,
        defender: 2
    }));
    assert_eq!(check(&world, 1, &attack(2)), Err(Refusal::AlreadyAttacking));
    let events = run(&mut world, 60);
    assert!(events.iter().any(|e| matches!(
        e,
        Event::NationEliminated { nation: 2, by: Some(1), gold: taken } if *taken > 0.0
    )));
    assert!(events.contains(&Event::LeaderAlert { nation: 1 }));
    assert_eq!(world.winner(), None, "half the land is not enough");
    assert!(world.nation(1).unwrap().gold > gold);
    assert!(!world.nation(2).unwrap().alive);
    assert!(world.attacks().is_empty());
    assert_eq!(check(&world, 1, &attack(2)), Err(Refusal::TargetEliminated));
    assert_counts(&world);
}

#[test]
fn fighting_never_takes_troops_below_the_reserve() {
    let mut rng = Rng::new(5);
    for round in 0..8 {
        let mut world = duel(4_000.0 + 1_000.0 * round as f32, 5_000.0);
        let orders = [(1, attack(2)), (2, attack(1))];
        world.step(&orders[..1 + round % 2]);
        for tick in 0..600 {
            if tick % 40 == 0 {
                let id = 1 + (rng.next_u32() % 2) as u8;
                let percent = rng.range(1, 101) as u8;
                world.nations[usize::from(id) - 1].commitment = percent;
            }
            if tick % 100 == 0 {
                world.step(&orders);
            }
            let floors: Vec<f32> = world
                .nations()
                .iter()
                .map(|n| n.reserve().min(n.troops))
                .collect();
            combat::resolve(&mut world);
            for (nation, floor) in world.nations().iter().zip(floors) {
                assert!(nation.troops >= floor - 0.5, "{} < {floor}", nation.troops);
                assert!(nation.committed() >= 0.0);
            }
        }
    }
}

#[test]
fn the_slider_takes_effect_at_once() {
    let mut world = duel(8_000.0, 6_000.0);
    world.step(&[(1, Command::SetCommitment(90)), (1, attack(2))]);
    run(&mut world, 3);
    let early = land(&world, 1);
    assert!(early > 1_600);
    let baseline = world.nation(1).unwrap().baseline.expect("at war");
    assert!(baseline >= 8_000.0);

    world.step(&[(1, Command::SetCommitment(1))]);
    let held = world.stats(1).unwrap();
    assert!(held.reserve > 0.98 * baseline);
    let at_change = land(&world, 1);
    run(&mut world, 3);
    assert!(land(&world, 1) - at_change < 20, "a held-back army stops");

    world.step(&[(1, Command::SetCommitment(100))]);
    if !world.is_attacking(1, Target::Nation(2)) {
        world.step(&[(1, attack(2))]);
    }
    let before = land(&world, 1);
    run(&mut world, 3);
    assert!(land(&world, 1) > before + 100);
}

#[test]
fn the_baseline_clears_after_five_quiet_seconds() {
    let mut world = duel(8_000.0, 6_000.0);
    world.step(&[(1, attack(2))]);
    assert!(world.nation(2).unwrap().baseline.is_some());
    world.step(&[(1, Command::CancelAttack { target: 2 })]);
    assert!(world.events().contains(&Event::AttackCancelled {
        attacker: 1,
        target: Target::Nation(2)
    }));
    run(&mut world, 4);
    assert!(world.nation(1).unwrap().baseline.is_some());
    run(&mut world, 2);
    assert_eq!(world.nation(1).unwrap().baseline, None);
}

#[test]
fn an_even_fight_bleeds_both_and_settles() {
    let mut world = duel(6_000.0, 6_000.0);
    let start = land(&world, 1);
    world.step(&[(1, attack(2)), (2, attack(1))]);
    let events = run(&mut world, 9);
    for attacker in [1, 2] {
        let target = Target::Nation(3 - attacker);
        assert!(events.contains(&Event::AttackSettled { attacker, target }));
    }
    assert!(world.attacks().is_empty());
    assert_eq!(land(&world, 1), start);
    // Replenishment would have added troops in peace.
    assert!(troops(&world, 1) < 6_000.0 && troops(&world, 2) < 6_000.0);
}

#[test]
fn a_slight_edge_is_not_enough_to_advance() {
    let mut world = duel(6_400.0, 6_000.0);
    let start = land(&world, 1);
    world.step(&[(1, attack(2))]);
    let events = run(&mut world, 9);
    assert!(events.contains(&Event::AttackSettled {
        attacker: 1,
        target: Target::Nation(2)
    }));
    assert_eq!(land(&world, 1), start);
}

#[test]
fn surrounded_nations_suffer_unless_they_touch_water() {
    let mut map = plains(93, 40, &[[5, 5], [30, 20], [80, 20]]);
    flood(&mut map, 60, 0, 63, 40);
    let mut world = blank(map);
    paint(&mut world, 1, 0, 0, 60, 40);
    paint(&mut world, 2, 25, 15, 35, 25);
    paint(&mut world, 3, 63, 0, 93, 40);
    assert_eq!(world.surrounded_by(2), Some(1));
    assert_eq!(world.surrounded_by(1), None, "1 also borders nothing else");
    world.step(&[]);
    assert!(
        world
            .events()
            .contains(&Event::Surrounded { nation: 2, by: 1 })
    );
    set_troops(&mut world, 1, 8_000.0);
    set_troops(&mut world, 2, 8_000.0);
    // An even fight, so only the bonus lets it move.
    world.step(&[(1, attack(2))]);
    run(&mut world, 20);
    assert!(land(&world, 2) < 100);

    let mut map = plains(60, 40, &[[5, 5], [30, 20]]);
    flood(&mut map, 29, 19, 31, 21);
    let mut world = blank(map);
    paint(&mut world, 1, 0, 0, 60, 40);
    paint(&mut world, 2, 25, 15, 35, 25);
    assert_eq!(world.surrounded_by(2), None);
}

#[test]
fn cut_off_land_is_weak_and_small_pockets_collapse() {
    let mut world = blank(plains(100, 60, &[[5, 5], [90, 5]]));
    paint(&mut world, 2, 0, 0, 100, 60);
    paint(&mut world, 1, 0, 0, 40, 60);
    paint(&mut world, 1, 60, 10, 80, 30); // 400 cells, detached
    paint(&mut world, 1, 85, 40, 90, 45); // a 25 cell pocket
    run(&mut world, 3);
    let large = world.map().index(70, 20);
    let pocket = world.map().index(87, 42);
    assert!(world.grid.cut[large] && world.grid.cut[pocket]);
    assert!(!world.grid.cut[world.map().index(10, 10)]);
    assert!(!world.is_cut_off(large), "not while at peace");
    assert_eq!(world.owner()[pocket], 1, "safe while at peace");
    let centre = world.stats(1).unwrap().centre;
    assert!(
        centre[0] < 40.0,
        "label sits in the main territory: {centre:?}"
    );

    set_troops(&mut world, 1, 3_000.0);
    set_troops(&mut world, 2, 9_000.0);
    world.step(&[(2, attack(1))]);
    run(&mut world, 3);
    assert_eq!(world.owner()[pocket], 2);
    assert_counts(&world);
}

#[test]
fn a_far_smaller_defender_gets_the_comeback_bonus() {
    let mut world = blank(plains(100, 10, &[[5, 5], [95, 5]]));
    paint(&mut world, 1, 0, 0, 10, 10);
    paint(&mut world, 2, 10, 0, 30, 10);
    assert_eq!(combat::comeback_bonus(&world, 1, 2), 1.0, "2x exactly");
    paint(&mut world, 2, 10, 0, 100, 10);
    assert_eq!(combat::comeback_bonus(&world, 1, 2), 1.0 + COMEBACK_BONUS);
    assert_eq!(combat::comeback_bonus(&world, 2, 1), 1.0);
}

#[test]
fn victory_needs_both_land_and_troops() {
    let scene = |split: u32, mine: f32, theirs: f32| {
        let mut world = blank(plains(100, 10, &[[5, 5], [95, 5]]));
        paint(&mut world, 1, 0, 0, split, 10);
        paint(&mut world, 2, split, 0, 100, 10);
        set_troops(&mut world, 1, mine);
        set_troops(&mut world, 2, theirs);
        world.step(&[]);
        let won = world.events().contains(&Event::Victory { nation: 1 });
        assert_eq!(won, world.winner() == Some(1));
        if won {
            assert_eq!(check(&world, 1, &attack(2)), Err(Refusal::MatchOver));
        }
        world.winner()
    };
    assert_eq!(scene(85, 1_000.0, 2_000.0), None, "land without troops");
    assert_eq!(scene(75, 3_000.0, 1_000.0), None, "troops without land");
    assert_eq!(scene(85, 3_000.0, 1_000.0), Some(1));
}

#[test]
fn waste_counts_against_the_victory_share() {
    let mut world = blank(plains(100, 10, &[[5, 5], [95, 5]]));
    paint(&mut world, 1, 0, 0, 70, 10);
    let waste: Vec<u32> = (0..10)
        .flat_map(|y| (70..90).map(move |x| y * 100 + x))
        .collect();
    world.lay_waste(&waste, Waste::Wasteland);
    paint(&mut world, 2, 90, 0, 100, 10);
    set_troops(&mut world, 1, 4_000.0);
    world.step(&[]);
    assert_eq!(
        world.winner(),
        None,
        "70 of 100, though 87% of claimed land"
    );
}

#[test]
fn waste_is_cleared_by_order_and_nuclear_waste_is_worse() {
    let clear = |kind: Waste| {
        let mut world = blank(plains(60, 20, &[[5, 5], [55, 5]]));
        paint(&mut world, 1, 0, 0, 20, 20);
        paint(&mut world, 2, 50, 0, 60, 20);
        let waste: Vec<u32> = (0..20)
            .flat_map(|y| (20..40).map(move |x| y * 60 + x))
            .collect();
        world.lay_waste(&waste, kind);
        run(&mut world, 10);
        assert_eq!(land(&world, 1), 400, "expansion leaves waste alone");
        set_troops(&mut world, 1, 3_000.0);
        world.step(&[(1, Command::ClearWaste)]);
        assert_eq!(
            check(&world, 1, &Command::ClearWaste),
            Err(Refusal::AlreadyClearing)
        );
        run(&mut world, 2);
        assert_counts(&world);
        (land(&world, 1) - 400, troops(&world, 1))
    };
    let (plain, plain_troops) = clear(Waste::Wasteland);
    let (nuclear, nuclear_troops) = clear(Waste::Nuclear);
    assert!(plain > 20 && nuclear > 0 && plain > nuclear);
    assert!(nuclear_troops < plain_troops);
}

#[test]
fn attacking_an_ally_breaks_the_alliance() {
    let mut world = duel(6_000.0, 6_000.0);
    world.set_alliance(1, 2, true);
    assert!(world.allied(2, 1));
    world.step(&[(1, attack(2))]);
    assert!(
        world
            .events()
            .contains(&Event::AllianceBroken { by: 1, other: 2 })
    );
    assert!(!world.allied(1, 2) && !world.allied(2, 1));
    world.set_alliance(2, 1, true);
    assert!(world.attacks().is_empty(), "allying withdraws attacks");
}

#[test]
fn queries_describe_the_front() {
    let mut world = duel(12_000.0, 6_000.0);
    let neighbours: Vec<Neighbour> = world.neighbours(1).collect();
    assert_eq!(
        neighbours,
        [Neighbour {
            nation: 2,
            border: 40
        }]
    );
    world.step(&[(1, attack(2))]);
    run(&mut world, 2);
    let front = world.attacks()[0];
    assert!(front.attacker_strength > front.defender_strength);
    assert!(front.captured > 0 && front.rate > 0.0 && front.border > 0);
}

/// A small map with lakes and six nations playing random moves.
fn skirmish(seed: u64, ticks: u32, mut inspect: impl FnMut(&World)) -> World {
    let spawns = [[10, 10], [45, 10], [80, 10], [10, 45], [45, 45], [80, 45]];
    let mut map = plains(96, 60, &spawns);
    flood(&mut map, 25, 20, 40, 34);
    flood(&mut map, 60, 0, 63, 25);
    for (i, terrain) in map.terrain.iter_mut().enumerate() {
        if !terrain.is_water() && i % 7 == 0 {
            *terrain = Terrain::Mountain;
        }
    }
    let mut world = World::new(
        map,
        MatchConfig {
            seed,
            ..MatchConfig::default()
        },
    );
    world.begin();
    for nation in &mut world.nations {
        nation.gold = 4_000.0;
    }
    let mut rng = Rng::new(seed);
    for tick in 0..ticks {
        let mut commands = Vec::new();
        if tick % 15 == 0 {
            // Money for the dear things, which storage would not otherwise hold.
            if tick % 45 == 0 {
                for nation in &mut world.nations {
                    nation.gold = 20_000.0;
                }
            }
            let id = rng.range(1, 7) as u8;
            let other = rng.range(1, 7) as u8;
            commands.push((id, Command::SetCommitment(rng.range(1, 101) as u8)));
            commands.push((id, attack(other)));
            commands.push((other, Command::CancelAttack { target: id }));
            commands.push((other, Command::ClearWaste));
        }
        if tick % 170 == 100 {
            let (x, y) = (rng.range(0, 88), rng.range(0, 52));
            let patch: Vec<u32> = (y..y + 8)
                .flat_map(|y| (x..x + 8).map(move |x| y * 96 + x))
                .collect();
            let kind = [Waste::Wasteland, Waste::Nuclear, Waste::None][tick as usize % 3];
            world.lay_waste(&patch, kind);
            inspect(&world);
        }
        if tick % 9 == 4 {
            commands.extend(random_move(&world, &mut rng));
            commands.extend(random_war_machine(&world, &mut rng));
        }
        // Later in the match, money is no object, so that the dear things get
        // tried. (The economy caps it again within the same step.)
        if tick > 1_200 && tick % 9 == 4 {
            for nation in &mut world.nations {
                nation.gold = 100_000.0;
            }
        }
        if tick % 210 == 50 {
            let id = rng.range(1, 7) as u8;
            let cell = rng.range(0, 96 * 60);
            let _ = world.land_troops(id, cell, rng.range(100, 3_000) as f32);
            inspect(&world);
        }
        world.step(&commands);
        for landing in world.landings() {
            let held = world
                .grid
                .beach
                .iter()
                .filter(|&&b| b == landing.serial)
                .count();
            assert_eq!(held as u32, landing.cells, "beachhead cell count");
        }
        inspect(&world);
    }
    world
}

#[test]
fn incremental_counts_match_a_recount() {
    // Finished buildings, boats seen at sea, captures, alliances: the random
    // matches must actually reach the things they claim to check.
    let mut seen = [0usize; 9];
    for seed in 0..22 {
        let mut checks = 0;
        skirmish(seed, 2_500, |world| {
            assert_unique(world.changed_cells());
            checks += 1;
            if checks % 23 == 0 {
                assert_counts(world);
            }
            for event in world.events() {
                match event {
                    Event::BuildingFinished { .. } => seen[0] += 1,
                    Event::BoatLaunched { .. } => seen[1] += 1,
                    Event::BuildingCaptured { .. } | Event::BuildingDestroyed { .. } => {
                        seen[2] += 1;
                    }
                    Event::AllianceFormed { .. } => seen[3] += 1,
                    Event::TradeArrived { .. } => seen[4] += 1,
                    Event::UnitBought { .. } => seen[5] += 1,
                    Event::UnitDestroyed { .. } => seen[6] += 1,
                    Event::StrikeLanded { .. } => seen[7] += 1,
                    Event::MirvSplit { .. } => seen[8] += 1,
                    _ => {}
                }
            }
        });
    }
    // Units die too seldom here to insist on; a strike test covers that.
    assert!(
        seen.iter().enumerate().all(|(i, &n)| n > 0 || i == 6),
        "{seen:?}"
    );
}

#[test]
fn changed_cells_are_exactly_what_changed() {
    let mut last: Vec<(u8, Waste)> = Vec::new();
    let mut tick = 0;
    skirmish(9, 600, |world| {
        let now: Vec<(u8, Waste)> = world
            .owner()
            .iter()
            .copied()
            .zip(world.waste().iter().copied())
            .collect();
        // Waste laid between steps is inspected separately.
        if world.tick() != tick && !last.is_empty() {
            for (i, (&a, &b)) in last.iter().zip(&now).enumerate() {
                if a != b {
                    assert!(world.changed_cells().contains(&(i as u32)), "missed {i}");
                }
            }
        }
        tick = world.tick();
        last = now;
    });
}

#[test]
fn the_same_inputs_give_the_same_match() {
    let a = skirmish(3, 1_200, |_| {});
    let b = skirmish(3, 1_200, |_| {});
    assert_eq!(a.state_hash(), b.state_hash());
    assert_eq!(a.owner(), b.owner());
    assert_ne!(a.state_hash(), skirmish(4, 1_200, |_| {}).state_hash());
}

/// A mainland 60 cells wide, a channel, and an island 30 x 40.
fn archipelago() -> World {
    let mut map = plains(100, 40, &[[10, 20], [50, 20], [2, 2]]);
    flood(&mut map, 60, 0, 70, 40);
    let mut world = blank(map);
    paint(&mut world, 1, 0, 0, 30, 40);
    paint(&mut world, 2, 30, 0, 60, 40);
    set_troops(&mut world, 1, 8_000.0);
    set_troops(&mut world, 2, 8_000.0);
    world
}

fn cell(world: &World, x: u32, y: u32) -> u32 {
    world.map().index(x, y) as u32
}

#[test]
fn landing_on_a_neutral_island_founds_a_colony() {
    let mut world = archipelago();
    paint(&mut world, 1, 30, 0, 35, 40);
    let shore = cell(&world, 72, 20);
    let before = troops(&world, 1);
    world.land_troops(1, shore, 2_000.0).unwrap();
    assert!(world.events().contains(&Event::Landed {
        nation: 1,
        cell: shore,
        against: None
    }));
    assert_eq!(world.owner()[shore as usize], 1);
    let foothold = land(&world, 1) - 1_400;
    assert!((20..=160).contains(&foothold), "{foothold}");
    assert_eq!(troops(&world, 1), before, "the force is not in the pool");
    assert_eq!(world.stats(1).unwrap().landed, 2_000.0);

    run(&mut world, 10);
    assert!(
        land(&world, 1) > 1_400 + 3 * foothold,
        "it expands by itself"
    );
    assert!(!world.is_cut_off(shore as usize), "grace period");
    assert_eq!(world.surrounded_by(1), None);
    assert_counts(&world);

    run(&mut world, 100);
    assert_eq!(land(&world, 1), 1_400 + 1_200, "fills the island");
    assert!(world.grid.cut[shore as usize], "no port: supply runs out");
    assert!(world.landings().is_empty(), "the force went home");
    let centre = world.stats(1).unwrap().centre;
    assert!(centre[0] != 0.0, "{centre:?}");
}

#[test]
fn the_label_sits_on_the_largest_piece_even_a_whole_island() {
    let mut world = archipelago();
    paint(&mut world, 1, 70, 0, 100, 40); // the whole island, 1200 cells
    paint(&mut world, 2, 5, 0, 30, 40); // leaving 1 only 200 on the mainland
    run(&mut world, 3);
    assert!(world.stats(1).unwrap().centre[0] >= 70.0);
    assert!(world.grid.cut[world.map().index(2, 20)]);
    assert!(!world.grid.cut[world.map().index(85, 20)]);
}

#[test]
fn landing_on_an_enemy_island_opens_a_beachhead_front() {
    let mut world = archipelago();
    paint(&mut world, 1, 0, 0, 60, 40);
    paint(&mut world, 2, 70, 0, 100, 40);
    set_troops(&mut world, 2, 4_000.0);
    assert_eq!(world.border_length(1, 2), 0);
    let shore = cell(&world, 71, 20);
    let pool = troops(&world, 1);
    world.land_troops(1, shore, 6_000.0).unwrap();
    assert_eq!(world.owner()[shore as usize], 1);
    assert!(world.events().contains(&Event::WarStarted {
        attacker: 1,
        defender: 2
    }));
    let foothold = land(&world, 1) - 2_400;
    run(&mut world, 6);
    assert!(land(&world, 1) > 2_400 + foothold + 100, "it pushes inland");
    assert!(world.attacks().is_empty(), "no order over a shared border");
    assert!(troops(&world, 1) >= pool, "the mainland pool is not spent");
    assert!(world.stats(1).unwrap().landed < 6_000.0);
    assert!(troops(&world, 2) < 4_000.0);
    assert!(!world.is_cut_off(shore as usize));
    assert_counts(&world);

    // 80% of the land, taken from across the water, wins.
    run(&mut world, 120);
    assert_eq!(world.winner(), Some(1));
}

#[test]
fn a_repelled_landing_settles_and_can_be_thrown_back() {
    let mut world = archipelago();
    // A third nation, so that winning the island back is not yet victory.
    paint(&mut world, 3, 0, 0, 20, 40);
    paint(&mut world, 2, 70, 0, 100, 40);
    let shore = cell(&world, 71, 20);
    world.land_troops(1, shore, 600.0).unwrap();
    let events = run(&mut world, 12);
    assert!(events.contains(&Event::BeachheadSettled {
        nation: 1,
        target: 2
    }));
    assert_eq!(world.landings()[0].target, None);
    let held = land(&world, 1) - 400;
    assert!(held > 0);
    set_troops(&mut world, 2, 8_000.0);
    world.step(&[(2, Command::SetCommitment(90)), (2, attack(1))]);
    run(&mut world, 30);
    assert_eq!(world.owner()[shore as usize], 2);
    assert!(world.landings().is_empty(), "no ground, no force");
    assert_counts(&world);
}

#[test]
fn bad_landings_are_refused() {
    let mut world = archipelago();
    let water = cell(&world, 65, 20);
    assert_eq!(
        world.land_troops(1, water, 100.0),
        Err(Refusal::CannotLandThere)
    );
    assert_eq!(
        world.land_troops(9, water, 100.0),
        Err(Refusal::NoSuchNation)
    );
    let home = cell(&world, 5, 5);
    let before = troops(&world, 1);
    world.land_troops(1, home, 100.0).unwrap();
    assert_eq!(troops(&world, 1), before + 100.0, "own land: they rejoin");
}

/// Something from the later systems, legal or not.
fn random_move(world: &World, rng: &mut Rng) -> Vec<(NationId, Command)> {
    let id = rng.range(1, 7) as u8;
    let other = rng.range(1, 7) as u8;
    let cell = rng.range(0, 96 * 60);
    let near = |kind| {
        let from = *world
            .border_cells(id)
            .get(cell as usize % world.border_cells(id).len().max(1))?;
        world.placement_near(id, kind, from, 8)
    };
    let kind = BuildingKind::ALL[rng.range(0, 9) as usize];
    let building = world
        .buildings()
        .get(cell as usize % world.buildings().len().max(1));
    // Land beside water, where ports and landings happen.
    let shores: Vec<u32> = (0..96 * 60)
        .filter(|&c| {
            !world.map().terrain[c as usize].is_water()
                && !world.water.landing_water(c as usize).is_empty()
        })
        .collect();
    let shore = shores[cell as usize % shores.len()];
    let home = shores
        .iter()
        .copied()
        .cycle()
        .skip(cell as usize % shores.len())
        .take(shores.len())
        .find(|&c| world.check_site(id, BuildingKind::Port, c).is_ok());
    let command = match rng.range(0, 13) {
        0 | 1 => near(kind).map(|cell| Command::Build { kind, cell }),
        2 => home.map(|cell| Command::Build {
            kind: BuildingKind::Port,
            cell,
        }),
        3 => building.map(|b| Command::Upgrade { id: b.id }),
        4 => Some(Command::OfferAlliance { to: other }),
        5 => Some(Command::AcceptAlliance { from: other }),
        6 => Some(Command::LeaveAlliance { with: other }),
        7 => Some(Command::Embargo { target: other }),
        8 => world
            .boats()
            .first()
            .map(|b| Command::RecallBoat { id: b.id }),
        _ => Some(Command::LaunchBoat {
            cell: shore,
            percent: Some(60),
        }),
    };
    // Gifts, so that there is something to check.
    let id = match command {
        Some(Command::Upgrade { .. }) => building.map_or(id, |b| b.owner),
        _ => id,
    };
    command.map(|c| (id, c)).into_iter().collect()
}

/// Clusters, units and strikes, legal or not.
fn random_war_machine(world: &World, rng: &mut Rng) -> Vec<(NationId, Command)> {
    let id = rng.range(1, 7) as u8;
    let pick = rng.range(0, 96 * 60) as usize;
    let cell = pick as u32;
    let kinds = [
        BuildingKind::Outpost,
        BuildingKind::Port,
        BuildingKind::Silo,
        BuildingKind::Silo,
        BuildingKind::Silo,
        BuildingKind::Market,
    ];
    let kind = kinds[rng.range(0, 6) as usize];
    let mine: Vec<_> = world.buildings().iter().filter(|b| b.owner == id).collect();
    let command = match rng.range(0, 10) {
        // Beside one it has, so that clusters form.
        0..=2 => mine
            .iter()
            .filter(|b| b.kind == kind)
            .find_map(|b| world.placement_near(id, kind, b.cell, 12))
            .or_else(|| {
                let from = *world
                    .border_cells(id)
                    .get(pick % world.border_cells(id).len().max(1))?;
                world.placement_near(id, kind, from, 8)
            })
            .map(|cell| Command::Build { kind, cell }),
        3 => mine.iter().find(|b| b.clustered).map(|b| Command::BuyUnit {
            kind: if b.kind == BuildingKind::Port {
                UnitKind::Warship
            } else {
                UnitKind::Tank
            },
            at: b.id,
        }),
        4 | 5 => world
            .units()
            .get(pick % world.units().len().max(1))
            .map(|u| (u.owner, Command::MoveUnit { id: u.id, cell }))
            .map(|(_, c)| c),
        6..=8 => Some(Command::Strike {
            kind: [StrikeKind::Missile, StrikeKind::Nuke, StrikeKind::Mirv][pick % 3],
            // Now and then straight at a unit.
            cell: world
                .units()
                .get(pick / 3 % world.units().len().max(1))
                .filter(|_| pick.is_multiple_of(2))
                .map_or(cell, |u| world.cell_of(u.position)),
        }),
        _ => Some(Command::Embargo {
            target: rng.range(1, 7) as u8,
        }),
    };
    let id = match command {
        Some(Command::MoveUnit { id: unit, .. }) => world.unit(unit).map_or(id, |u| u.owner),
        _ => id,
    };
    command.map(|c| (id, c)).into_iter().collect()
}
