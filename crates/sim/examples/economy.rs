//! Scripted build orders, to judge the economy curve and match length.
//!
//! `cargo run --release -p salient-sim --example economy -- [seed] [peace|war] [minutes]`
//!
//! `peace` follows three nations (a balanced builder, one that only stacks
//! factories, one that builds nothing) with no attacks. `war` has every
//! nation build and attack weaker neighbours until someone wins. The scripts
//! are deliberately simple; they are not the AI.

use std::time::{Duration, Instant};

use salient_sim::balance::{BOAT_MIN_TROOPS, TICKS_PER_SECOND};
use salient_sim::map::{Map, MapConfig, Setting};
use salient_sim::{
    BuildingKind as K, Command, Event, MatchConfig, NationId, StrikeKind, Target, UnitKind, World,
    check,
};

#[derive(Clone, Copy, PartialEq)]
enum Style {
    Balanced,
    Factories,
    Idle,
}

/// The balanced builder's order of wishes, repeated; an upgrade is offered
/// for a kind it already has whenever that is cheaper than another one.
const ORDER: [K; 22] = [
    K::Market,
    K::Factory,
    K::City,
    K::Port,
    K::Factory,
    K::Base,
    K::Market,
    K::Factory,
    K::City,
    K::Hospital,
    K::Market,
    K::Bank,
    K::City,
    K::Outpost,
    K::Factory,
    K::City,
    K::Silo,
    K::Port,
    K::Outpost,
    K::Bank,
    K::Silo,
    K::Outpost,
];

struct Builder {
    style: Style,
    next: usize,
    /// Seconds at which it bought something.
    bought: Vec<u64>,
    /// Seconds spent with gold at the cap.
    capped: u64,
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let seed: u64 = args.first().and_then(|s| s.parse().ok()).unwrap_or(7);
    let war = args.get(1).is_some_and(|m| m == "war");
    let minutes: u64 =
        args.get(2)
            .and_then(|s| s.parse().ok())
            .unwrap_or(if war { 60 } else { 30 });
    let map = Map::generate(&MapConfig {
        width: 1280,
        height: 800,
        seed,
        setting: Setting::Taiga,
        nations: 32,
    });
    let mut world = World::new(
        map,
        MatchConfig {
            seed,
            ..MatchConfig::default()
        },
    );
    world.begin();
    let mut builders: Vec<Builder> = (0..32)
        .map(|i| Builder {
            style: match i {
                _ if war => Style::Balanced,
                1 => Style::Factories,
                2 => Style::Idle,
                _ => Style::Balanced,
            },
            next: 0,
            bought: Vec::new(),
            capped: 0,
        })
        .collect();

    let per_second = u64::from(TICKS_PER_SECOND);
    let mut eliminated = Vec::new();
    let mut strikes = [0u32; 3];
    let mut times = Vec::new();
    for second in 1..=minutes * 60 {
        let mut commands = Vec::new();
        for n in world.nations() {
            if !n.alive {
                continue;
            }
            let builder = &mut builders[usize::from(n.id) - 1];
            if n.gold >= n.storage() - 1.0 {
                builder.capped += 1;
            }
            if let Some(command) = decide(&world, n.id, builder) {
                builder.bought.push(second);
                commands.push((n.id, command));
            }
        }
        if war && second > 150 && second % 3 == 0 {
            commands.extend(warfare(&world));
            commands.extend(war_machines(&world, second));
        }
        for tick in 0..per_second {
            let started = Instant::now();
            world.step(if tick == 0 { &commands } else { &[] });
            times.push(started.elapsed());
            for event in world.events() {
                if let Event::StrikeLaunched { kind, .. } = event {
                    strikes[*kind as usize] += 1;
                }
                if let Event::NationEliminated { nation, .. } = event {
                    eliminated.push((*nation, second));
                }
            }
        }
        if second % 60 == 0 {
            let minute = second / 60;
            if war {
                if minute % 5 == 0 || minute == 2 {
                    summary(&world, minute);
                }
            } else {
                for (id, label) in [(1, "balanced"), (2, "factories"), (3, "idle")] {
                    line(&world, id, label, minute);
                }
            }
        }
        if let Some(winner) = world.winner() {
            println!(
                "nation {winner} wins after {}:{:02}; {} eliminated",
                second / 60,
                second % 60,
                eliminated.len()
            );
            break;
        }
    }
    println!(
        "missiles {}, nukes {}, MIRVs {}",
        strikes[0], strikes[1], strikes[2]
    );
    if world.winner().is_none() {
        println!("no winner after {minutes} minutes");
        summary(&world, minutes);
    }
    times.sort_unstable();
    println!(
        "steps {}: mean {:?}, p99.9 {:?}, worst {:?}",
        times.len(),
        times.iter().sum::<Duration>() / times.len() as u32,
        times[times.len() * 999 / 1000],
        times[times.len() - 1]
    );
    for (id, label) in [(1, "balanced"), (2, "factories")] {
        let b = &builders[id - 1];
        let gap = |from: u64, to: u64| {
            let n = b.bought.iter().filter(|&&s| s > from && s <= to).count();
            (to - from) as f64 / n.max(1) as f64
        };
        println!(
            "{label}: one purchase per {:.0}s in minutes 0-3, {:.0}s in 3-10, {:.0}s in 10-20; {} s at the storage cap",
            gap(0, 180),
            gap(180, 600),
            gap(600, 1200),
            b.capped
        );
    }
}

fn line(world: &World, id: NationId, label: &str, minute: u64) {
    let s = world.stats(id).expect("nation");
    let mut counts = String::new();
    for kind in K::ALL {
        let mine: Vec<u32> = world
            .buildings()
            .iter()
            .filter(|b| b.owner == id && b.kind == kind)
            .map(|b| b.level)
            .collect();
        if !mine.is_empty() {
            counts += &format!(
                " {}{}/{}",
                &kind.name()[..3],
                mine.len(),
                mine.iter().sum::<u32>()
            );
        }
    }
    println!(
        "{minute:3}m {label:9} land {:6} gold {:6.0}/{:6.0} +{:4.0}/s trade {:4.0}/s troops {:6.0}/{:6.0}{counts}",
        s.land, s.gold, s.storage, s.income, s.trade_income, s.troops, s.max_troops
    );
}

fn summary(world: &World, minute: u64) {
    let living: Vec<_> = world.nations().iter().filter(|n| n.alive).collect();
    let full = living
        .iter()
        .filter(|n| n.gold >= n.storage() - 1.0)
        .count();
    let top = living.iter().max_by_key(|n| n.land).expect("someone");
    println!(
        "{minute:3}m living {:2} leader {:.0}% land, {:.0} troops (cap {:.0}, gold {:.0}/{:.0}, trade {:.0}/s of {:.0}/s) of {:.0} total; {full} at gold cap; buildings {} boats {} traders {} units {}",
        living.len(),
        100.0 * f64::from(top.land) / f64::from(world.map().land_cells),
        top.troops,
        top.max_troops(),
        top.gold,
        top.storage(),
        top.trade_income(),
        top.income() + top.trade_income(),
        living.iter().map(|n| n.troops).sum::<f32>(),
        world.buildings().len(),
        world.boats().len(),
        world.traders().len(),
        world.units().len()
    );
}

/// The nearest legal site to a good starting point for this kind.
fn site(world: &World, id: NationId, kind: K, salt: usize) -> Option<u32> {
    let border = world.border_cells(id);
    if kind == K::Port {
        return border
            .iter()
            .copied()
            .find(|&c| world.check_site(id, kind, c).is_ok());
    }
    // Beside others of its kind first, to form clusters.
    let beside = world
        .buildings()
        .iter()
        .filter(|b| b.owner == id && b.kind == kind)
        .find_map(|b| world.placement_near(id, kind, b.cell, 10));
    beside.or_else(|| {
        let s = world.stats(id)?;
        let width = world.map().width;
        let centre = s.centre[1] as u32 * width + s.centre[0] as u32;
        world.placement_near(id, kind, centre, 40).or_else(|| {
            (0..8).find_map(|i| {
                let from = *border.get((salt + i * 97) % border.len().max(1))?;
                world.placement_near(id, kind, from, 12)
            })
        })
    })
}

/// One purchase, if the next wish can be afforded.
fn decide(world: &World, id: NationId, builder: &mut Builder) -> Option<Command> {
    let gold = world.nation(id)?.gold;
    let storage = world.nation(id)?.storage();
    let wish = match builder.style {
        Style::Idle => return None,
        Style::Factories => K::Factory,
        Style::Balanced => ORDER[builder.next % ORDER.len()],
    };
    let cheapest_upgrade = world
        .buildings()
        .iter()
        .filter(|b| b.owner == id && b.kind == wish && b.ready_at.is_none())
        .filter_map(|b| Some((world.upgrade_cost(b.id)?, b.id)))
        .min_by(|a, b| a.0.total_cmp(&b.0));
    let fresh = world.build_cost(id, wish);
    // Two buildings for the cluster bonus come before any upgrade.
    let owned = world
        .buildings()
        .iter()
        .filter(|b| b.owner == id && b.kind == wish)
        .count();
    let (mut cost, mut command) = match cheapest_upgrade {
        Some((price, building)) if owned >= 3 && !builder.next.is_multiple_of(3) => {
            (price, Some(Command::Upgrade { id: building }))
        }
        _ => (
            fresh,
            site(world, id, wish, builder.next * 31)
                .map(|cell| Command::Build { kind: wish, cell }),
        ),
    };
    if command.is_none() {
        // Nowhere to put it (no coast, say): move on.
        builder.next += 1;
        return None;
    }
    // Too dear for the vaults: enlarge them first.
    if cost > storage {
        cost = world.build_cost(id, K::Bank);
        command = site(world, id, K::Bank, builder.next).map(|cell| Command::Build {
            kind: K::Bank,
            cell,
        });
    }
    let command = command.filter(|c| gold >= cost && check(world, id, c).is_ok())?;
    builder.next += 1;
    Some(command)
}

/// Idle nations attack their weakest neighbour, and island colonies are tried.
fn warfare(world: &World) -> Vec<(NationId, Command)> {
    let mut commands = Vec::new();
    for n in world.nations().iter().filter(|n| n.alive) {
        let busy = world.attacks().iter().any(|a| a.attacker == n.id);
        let attacked = world
            .attacks()
            .iter()
            .any(|a| a.target == Target::Nation(n.id));
        if attacked {
            commands.push((n.id, Command::SetCommitment(75)));
        }
        if busy || n.troops < n.max_troops() * 0.55 {
            continue;
        }
        let weakest = world
            .neighbours(n.id)
            .filter_map(|x| world.nation(x.nation))
            .min_by(|a, b| a.troops.total_cmp(&b.troops));
        match weakest {
            Some(target) if n.troops > target.troops * 1.2 || n.troops > n.max_troops() * 0.9 => {
                commands.push((n.id, Command::SetCommitment(75)));
                commands.push((n.id, Command::Attack { target: target.id }));
            }
            // No easy neighbour: send a boat at a weak nation's port.
            _ if world.boat_capacity(n.id).0 > 0 && n.committed() > 4.0 * BOAT_MIN_TROOPS => {
                let shore = world
                    .buildings()
                    .iter()
                    .filter(|b| b.kind == K::Port && b.owner != n.id)
                    .filter(|b| {
                        world
                            .nation(b.owner)
                            .is_some_and(|o| o.troops * 1.5 < n.troops)
                    })
                    .map(|b| Command::LaunchBoat {
                        cell: b.cell,
                        percent: Some(60),
                    })
                    .find(|c| check(world, n.id, c).is_ok());
                commands.extend(shore.map(|c| (n.id, c)));
            }
            _ => {}
        }
    }
    commands
}

/// Tanks, warships and strikes, used crudely against whoever leads.
fn war_machines(world: &World, second: u64) -> Vec<(NationId, Command)> {
    let mut commands = Vec::new();
    let mut add = |id: NationId, command: Command| {
        if check(world, id, &command).is_ok() {
            commands.push((id, command));
            true
        } else {
            false
        }
    };
    let living = world.nations().iter().filter(|n| n.alive);
    for n in living.clone() {
        let Some(rival) = living
            .clone()
            .filter(|o| o.id != n.id)
            .max_by_key(|o| o.land)
        else {
            continue;
        };
        for b in world.buildings().iter().filter(|b| b.owner == n.id) {
            for kind in [UnitKind::Tank, UnitKind::Warship] {
                if b.clustered && n.gold > 2.0 * kind.price() {
                    add(n.id, Command::BuyUnit { kind, at: b.id });
                }
            }
        }
        let targets: Vec<u32> = world
            .buildings()
            .iter()
            .filter(|b| b.owner == rival.id)
            .map(|b| b.cell)
            .collect();
        if targets.is_empty() {
            continue;
        }
        let pick = |salt: u64| targets[(salt as usize) % targets.len()];
        for unit in world
            .units()
            .iter()
            .filter(|u| u.owner == n.id && !u.moving())
        {
            let cell = pick(second + u64::from(unit.id));
            if add(n.id, Command::MoveUnit { id: unit.id, cell }) {
                add(n.id, Command::Embargo { target: rival.id });
            }
        }
        for kind in [StrikeKind::Mirv, StrikeKind::Nuke, StrikeKind::Missile] {
            let cell = pick(second + u64::from(n.id));
            // Keep a margin, or nothing else is ever bought.
            let dear = kind != StrikeKind::Mirv && n.gold < 1.5 * world.strike_price(n.id, kind);
            if !dear && add(n.id, Command::Strike { kind, cell }) {
                break;
            }
        }
    }
    commands
}
