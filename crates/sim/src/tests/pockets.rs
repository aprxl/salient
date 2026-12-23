//! Pockets (design section 17): land has to be held to be defended.

use super::stage2::{finished, give_gold};
use super::war::raised;
use super::*;
use crate::systems::buildings::BuildingKind as K;

/// Nation 1 on the left with 1.3 million under arms, nation 2 on the right with
/// 2.3 million and a desolate tongue of 1,200 cells reaching into 1's land,
/// shut off from the rest of its ground by two cities at the root.
fn april() -> World {
    let mut world = blank(plains(400, 200, &[[30, 40], [300, 100]]));
    world.homeland_hold = HOMELAND_HOLD;
    paint(&mut world, 1, 0, 0, 100, 200);
    paint(&mut world, 2, 100, 0, 400, 200);
    paint(&mut world, 2, 60, 80, 100, 110);
    for y in [85, 105] {
        finished(&mut world, 2, K::City, 108, y);
    }
    set_troops(&mut world, 1, 1.3e6);
    set_troops(&mut world, 2, 2.3e6);
    run(&mut world, 3);
    world
}

fn cell(world: &World, x: u32, y: u32) -> u32 {
    world.map().index(x, y) as u32
}

/// How much of the tongue nation 2 still has, short of its root.
fn tongue(world: &World) -> usize {
    (80..110)
        .flat_map(|y| (60..94).map(move |x| (x, y)))
        .filter(|&(x, y)| world.owner()[world.map().index(x, y)] == 2)
        .count()
}

/// Seconds until the order to seize is over, and the cells it took.
fn seized(world: &mut World) -> (u32, u32) {
    for second in 1..200 {
        for e in run(world, 1) {
            if let Event::SeizeEnded { cells, .. } = e {
                return (second, cells);
            }
        }
    }
    panic!("never ended");
}

#[test]
fn an_empty_pocket_falls_quickly_whatever_the_armies_weigh() {
    let mut world = april();
    let at = cell(&world, 70, 95);
    let pocket = world.pocket_at(at).expect("a pocket");
    assert!(pocket.owner == 2 && pocket.touches(1), "{pocket:?}");
    assert_eq!(world.pockets().iter().filter(|p| p.owner == 2).count(), 1);
    // The great empty country behind the cities is no pocket.
    assert_eq!(world.pocket_at(cell(&world, 180, 30)), None);
    // The price is judged with armies their land can keep, so that upkeep
    // does not drown it.
    set_troops(&mut world, 1, 8_000.0);
    set_troops(&mut world, 2, 14_150.0);
    let estimate = world.seize_estimate(1, at).unwrap();
    // The same seconds left in peace, to tell the price from the upkeep.
    let mut peace = april();
    set_troops(&mut peace, 1, 8_000.0);
    set_troops(&mut peace, 2, 14_150.0);
    let (theirs, land_before) = (troops(&world, 2), land(&world, 2));
    world.step(&[(1, Command::Seize { cell: at })]);
    assert!(world.events().contains(&Event::WarStarted {
        attacker: 1,
        defender: 2
    }));
    let (seconds, cells) = seized(&mut world);
    run(&mut peace, seconds + 1);
    let lost = (
        troops(&peace, 1) - troops(&world, 1),
        troops(&peace, 2) - troops(&world, 2),
    );
    eprintln!(
        "MEASURE April's pocket: {cells} cells in {seconds} s (estimate {estimate:?}), \
         troops down {:.0} and {:.0}, their land down {}",
        lost.0,
        lost.1,
        land_before - land(&world, 2)
    );
    assert!(seconds < 25 && cells >= 1_000 && tongue(&world) == 0);
    assert!(lost.0 < 1_500.0 && lost.1 < 0.1 * theirs, "{lost:?}");
    // It stops at the pocket's edge: no front was opened.
    assert!(world.attacks().is_empty());
    assert_eq!(land_before - land(&world, 2), cells);
}

#[test]
fn a_full_attack_takes_the_pocket_while_the_front_stands_still() {
    let mut world = april();
    let land_before = land(&world, 2);
    world.step(&[(1, Command::SetCommitment(50)), (1, attack(2))]);
    let report = world.front_report(1, 2).unwrap();
    assert_eq!(report.verdict, Verdict::Stalled);
    assert!(report.pocket_cells > 0, "{report:?}");
    run(&mut world, 20);
    assert_eq!(tongue(&world), 0);
    // Nothing but the pocket has moved.
    assert!(land_before - land(&world, 2) < 1_400);
}

#[test]
fn a_tank_or_a_building_holds_it_at_once() {
    for keep in ["outpost", "tank", "attack"] {
        let mut world = april();
        let at = cell(&world, 70, 95);
        let mut spare = tank(&mut world, 2);
        spare.position = [68.5, 95.5];
        set_troops(&mut world, 1, 1.3e6);
        run(&mut world, 2);
        world.step(&[(1, Command::Seize { cell: at })]);
        run(&mut world, 1);
        let left = tongue(&world);
        match keep {
            "outpost" => raised(&mut world, 2, 68, 95),
            "tank" => world.units.push(spare),
            _ => {
                world.step(&[(2, attack(1))]);
            }
        }
        run(&mut world, 1);
        assert!(world.seizures().is_empty(), "{keep}");
        // At most the step the order took before it heard.
        assert!(tongue(&world) + 150 >= left && left > 500, "{keep}: {left}");
        assert_eq!(
            check(&world, 1, &Command::Seize { cell: at }),
            Err(Refusal::NotAPocket),
            "{keep}"
        );
    }
}

/// A tank of `owner`'s, bought at home and taken off the field to be placed.
fn tank(world: &mut World, owner: NationId) -> crate::Unit {
    for y in [90, 96, 102] {
        finished(world, owner, K::Outpost, 390, y);
    }
    let at = world.buildings().last().unwrap().id;
    give_gold(world, owner, 1e5);
    let kind = UnitKind::Tank;
    world.step(&[(owner, Command::BuyUnit { kind, at })]);
    world.units.pop().expect("bought")
}

/// Nation 1, huge and built over thinly, with three small neighbours who seize
/// every pocket they can reach, every second.
#[test]
fn a_thinly_held_empire_is_not_peeled_away() {
    let mut world = blank(plains(
        600,
        400,
        &[[300, 200], [40, 200], [560, 200], [300, 370]],
    ));
    paint(&mut world, 1, 100, 0, 500, 320);
    paint(&mut world, 2, 0, 0, 100, 320);
    paint(&mut world, 3, 500, 0, 600, 320);
    paint(&mut world, 4, 0, 320, 600, 400);
    // Lines of outposts wall the empty country into fifteen great rooms.
    for y in (8..320).step_by(24) {
        for x in [180, 260, 340, 420] {
            raised(&mut world, 1, x, y);
        }
    }
    for x in (108..500).step_by(24) {
        for y in [106, 214] {
            if [180, 260, 340, 420]
                .iter()
                .all(|&w: &u32| w.abs_diff(x) >= 5)
            {
                raised(&mut world, 1, x, y);
            }
        }
    }
    run(&mut world, 3);
    let start = land(&world, 1);
    let found: u32 = world.pockets().iter().map(|p| p.cells).sum();
    let mut marks = Vec::new();
    for second in 1..=300 {
        let mut orders = Vec::new();
        for pocket in world.pockets() {
            for id in 2..=4 {
                if pocket.touches(id) {
                    orders.push((id, Command::Seize { cell: pocket.cell }));
                }
            }
        }
        world.step(&orders);
        run(&mut world, 1);
        if [60, 180, 300].contains(&second) {
            marks.push((start - land(&world, 1)) * 100 / start);
        }
    }
    eprintln!(
        "MEASURE worst case: {start} cells, {found} of them in pockets at first; lost {marks:?}% \
         at 1, 3, 5 minutes"
    );
    assert!(
        marks[0] <= 13 && marks[1] <= 18 && marks[2] <= 23,
        "{marks:?}"
    );
}
