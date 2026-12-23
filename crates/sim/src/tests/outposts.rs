//! Outposts in three levels (design section 17).

use super::stage2::{finished, give_gold};
use super::war::{peers, raised, refill, with_tank};
use super::*;
use crate::systems::buildings::BuildingKind as K;
use crate::systems::strikes::StrikeKind;
use crate::systems::units::disc;

#[derive(Clone, Copy, Debug, PartialEq)]
enum With {
    Nothing,
    Missile,
    Tank,
}

#[derive(Debug)]
struct Assault {
    /// Seconds until the post was no longer theirs.
    post: Option<u32>,
    /// Seconds until nine tenths of the ground around it was taken.
    crossed: Option<u32>,
}

/// Nation 1 attacks a peer that has a post of `level` (0 for none) a little
/// behind its border, both sliders as given.
fn assault(mine: u8, theirs: u8, level: u32, with: With) -> Assault {
    let mut world = if with == With::Tank {
        with_tank(1, 150)
    } else {
        peers()
    };
    let mut post = None;
    if level > 0 {
        raised(&mut world, 2, 185, 65);
        let built = world.buildings.last_mut().expect("raised");
        built.level = level;
        post = Some(built.id);
    }
    world.step(&[(2, Command::SetCommitment(theirs))]);
    refill(&mut world);
    let cell = world.map().index(185, 65) as u32;
    if with == With::Missile {
        finished(&mut world, 1, K::Silo, 40, 65);
        give_gold(&mut world, 1, 1e5);
        let kind = StrikeKind::Missile;
        world.step(&[(1, Command::Strike { kind, cell })]);
        run(&mut world, 6);
        // Gone, whatever its level.
        assert!(post.is_none_or(|id| world.building(id).is_none()));
        refill(&mut world);
    }
    world.step(&[(1, Command::SetCommitment(mine)), (1, attack(2))]);
    if with == With::Tank {
        let id = world.units()[0].id;
        world.step(&[(1, Command::MoveUnit { id, cell })]);
    }
    let ground = disc(&world, cell, 20);
    let mut out = Assault {
        post: None,
        crossed: None,
    };
    for second in 1..400 {
        run(&mut world, 1);
        let gone = post.is_some_and(|id| world.building(id).is_none_or(|b| b.owner != 2));
        if gone && out.post.is_none() {
            out.post = Some(second);
        }
        let held = ground.iter().filter(|&&c| world.owner()[c as usize] == 2);
        if held.count() * 10 <= ground.len() {
            out.crossed = Some(second);
            break;
        }
        if world.attacks().iter().all(|a| a.attacker != 1) {
            world.step(&[(1, attack(2))]);
        }
    }
    out
}

#[test]
fn each_level_holds_longer_and_none_is_a_wall() {
    let odds = [("1.5x", 75, 50), ("2x", 100, 50), ("3x", 99, 33)];
    for (name, mine, theirs) in odds {
        let mut plain = Vec::new();
        for level in 0..=3 {
            let [bare, missile, tank] = [With::Nothing, With::Missile, With::Tank]
                .map(|with| assault(mine, theirs, level, with));
            eprintln!(
                "MEASURE {name} on level {level}: plain {:?}, missile first {:?}, tank {:?}",
                bare.crossed, missile.crossed, tank.crossed
            );
            // Strikes and tanks open any of them.
            let open = assault(mine, theirs, 0, With::Nothing).crossed.unwrap();
            assert!(missile.crossed.unwrap() <= open + 5);
            assert!(tank.crossed.unwrap() <= open);
            assert!(level == 0 || tank.post.is_some());
            plain.push(bare.crossed.unwrap_or(400));
        }
        // Higher is never easier, and three times their army gets through all.
        assert!(plain.windows(2).all(|w| w[0] <= w[1]), "{plain:?}");
        if name == "3x" {
            assert!(plain.windows(2).all(|w| w[0] < w[1]), "{plain:?}");
            assert!(plain[3] < 60, "{plain:?}");
        }
    }
}

#[test]
fn an_upgrade_works_on_and_stops_at_three() {
    let mut world = peers();
    raised(&mut world, 2, 165, 65);
    let id = world.buildings()[0].id;
    let felt = |world: &World| {
        let report = world.front_report(1, 2).unwrap();
        let post = report.modifiers.iter().find(|m| m.name == "Outpost");
        post.unwrap().value
    };
    world.buildings[0].damage = 3;
    for (level, hold) in [(1, 2.0), (2, 2.5), (3, 3.0)] {
        assert_eq!(world.building(id).unwrap().level, level);
        assert_eq!(felt(&world), hold);
        assert_eq!(world.building_reach(id), Some(outpost_radius(level) as f32));
        let (now, next) = world.outpost_stats(id).unwrap();
        assert_eq!((now.level, next.is_some()), (level, level < 3));
        let Some(price) = world.upgrade_cost(id) else {
            break;
        };
        give_gold(&mut world, 2, price);
        world.step(&[(2, Command::Upgrade { id })]);
        // Still the old post while the works go on.
        assert_eq!(felt(&world), hold);
        run(&mut world, 10);
        assert_eq!(world.building(id).unwrap().damage, 0);
    }
    assert_eq!(world.upgrade_cost(id), None);
    assert!(check(&world, 2, &Command::Upgrade { id }).is_err());
    // Its levels all count towards the price of the next.
    let first = building_cost(K::Outpost);
    let cut = f64::from(world.price_scale(2));
    assert_eq!(
        world.build_cost(2, K::Outpost),
        (first * price_factor(3) * cut).round()
    );
}
