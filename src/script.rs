//! Captures of the game's own screens: a match is played forward without a
//! window, the scene asked for is staged, and the interface is painted over
//! the map exactly as the window would.

use crate::{
    game::{
        Difficulty, PLAYER, Session,
        adapter::{self, Selection},
    },
    render::Options,
    scenario::{Focus, Scenario},
    shell::Shell,
    ui::{
        Action, Aim, Screen,
        canvas::{Canvas, PANES},
    },
};
use atomos::renderer::test_support::Scene;
use salient_sim::{
    BuildingKind, Command, Phase, StrikeKind,
    ai::Director,
    map::{Map, MapConfig},
};

/// Gold to start with when a scene needs works already standing.
const RICH: f64 = 200_000.;

/// Play the match forward, the player's side run by an AI of its own.
pub(crate) fn play(session: &mut Session, seconds: f32, rich: bool) {
    let mut proxy = Director::new(7, Difficulty::Brutal, &session.world, None);
    let _ = session.order(Command::Begin);
    let ticks = (seconds * 10.) as u32;
    let wanted = [
        BuildingKind::Bank,
        BuildingKind::Bank,
        BuildingKind::City,
        BuildingKind::Port,
        BuildingKind::Factory,
        BuildingKind::Outpost,
        BuildingKind::Outpost,
        BuildingKind::Outpost,
        BuildingKind::Silo,
        BuildingKind::Silo,
        BuildingKind::Silo,
        BuildingKind::Base,
        BuildingKind::Port,
        BuildingKind::Bank,
    ];
    let mut next = 0;
    for tick in 0..ticks {
        for (nation, command) in proxy.think(&session.world) {
            if nation == PLAYER {
                let _ = session.order(command);
            }
        }
        if rich && tick % 15 == 14 && next < wanted.len() {
            let kind = wanted[next];
            let world = &session.world;
            let width = world.map().width;
            if let Some(n) = world.nation(PLAYER) {
                let turn = next as f32 * 2.1;
                let x = (n.centre[0] + 11. * turn.cos()).max(0.) as u32;
                let y = (n.centre[1] + 11. * turn.sin()).max(0.) as u32;
                let at = y.min(world.map().height - 1) * width + x.min(width - 1);
                if let Some(cell) = world.placement_near(PLAYER, kind, at, 14)
                    && session.order(Command::Build { kind, cell }).is_ok()
                {
                    next += 1;
                } else if tick % 150 == 149 && kind != BuildingKind::Silo {
                    next += 1;
                }
            }
        }
        session.step();
        if matches!(session.world.phase(), Phase::Finished { .. }) {
            break;
        }
    }
}

/// The neighbour with the longest shared border.
fn neighbour(session: &Session) -> Option<u8> {
    session
        .world
        .neighbours(PLAYER)
        .filter(|n| n.nation != 0)
        .max_by_key(|n| n.border)
        .map(|n| n.nation)
}

fn selection(session: &Session, what: &str) -> Option<Selection> {
    let world = &session.world;
    let width = world.map().width;
    let cell_of = |p: [f32; 2]| p[1] as u32 * width + p[0] as u32;
    match what {
        "own" => Some(Selection::Nation(
            PLAYER,
            cell_of(world.nation(PLAYER)?.centre),
        )),
        "nation" => {
            let other = neighbour(session).or_else(|| {
                world
                    .nations()
                    .iter()
                    .find(|n| n.alive && n.id != PLAYER)
                    .map(|n| n.id)
            })?;
            Some(Selection::Nation(
                other,
                cell_of(world.nation(other)?.centre),
            ))
        }
        "building" => world
            .buildings()
            .iter()
            .find(|b| b.owner == PLAYER)
            .map(|b| Selection::Building(b.id)),
        "ground" => {
            let i = (0..world.owner().len())
                .find(|&i| world.owner()[i] == 0 && !world.map().terrain[i].is_water())?;
            Some(Selection::Ground(i as u32))
        }
        "silo" => world
            .buildings()
            .iter()
            .find(|b| b.owner == PLAYER && b.kind == BuildingKind::Silo && b.level > 0)
            .map(|b| Selection::Building(b.id)),
        "cluster" => world
            .buildings()
            .iter()
            .find(|b| b.owner == PLAYER && b.clustered && b.kind == BuildingKind::Factory)
            .map(|b| Selection::Building(b.id)),
        "boat" => world.boats().first().map(|b| Selection::Boat(b.id)),
        "unit" => world.units().first().map(|u| Selection::Unit(u.id)),
        "ship" => ship(session).map(|u| Selection::Unit(u.id)),
        "firing" => firing(session).map(|u| Selection::Unit(u.id)),
        "outpost" => world
            .buildings()
            .iter()
            .find(|b| b.owner == PLAYER && b.kind == BuildingKind::Outpost)
            .map(|b| Selection::Building(b.id)),
        "flak" => world
            .buildings()
            .iter()
            .find(|b| b.owner == PLAYER && b.kind == BuildingKind::FlakTower)
            .map(|b| Selection::Building(b.id)),
        _ => None,
    }
}

/// Make the things happen that the picture is meant to show.
fn stage_events(session: &mut Session, attacked: bool, spent: bool, offer: bool) {
    if (attacked || spent)
        && let Some(enemy) = neighbour(session)
    {
        session.scripted.push((enemy, Command::SetCommitment(90)));
        session
            .scripted
            .push((enemy, Command::Attack { target: PLAYER }));
        if spent {
            let _ = session.order(Command::SetCommitment(1));
        }
        for _ in 0..40 {
            session.step();
        }
    }
    if offer {
        // Whoever will take the question.
        for other in 2..=session.world.nations().len() as u8 {
            let command = Command::OfferAlliance { to: PLAYER };
            if salient_sim::check(&session.world, other, &command).is_ok() {
                session.scripted.push((other, command));
                break;
            }
        }
        session.step();
    }
}

/// Two Flak Towers of ours raised to their best, a neighbour's missile fired
/// at them, and the moment it is shot down.
pub(crate) fn flak(session: &mut Session) -> Result<(), String> {
    use BuildingKind as K;
    let width = session.world.map().width;
    let us = session.world.nation(PLAYER).ok_or("we are gone")?.centre;
    let seat = us[1] as u32 * width + us[0] as u32;
    session.passive = true;
    let mut wanted = vec![K::FlakTower, K::FlakTower, K::Bank, K::Bank, K::Bank];
    for _ in 0..12_000 {
        if let Some(&kind) = wanted.last() {
            let near = if wanted.len() == 1 { seat + 20 } else { seat };
            if let Some(cell) = session.world.placement_near(PLAYER, kind, near, 40)
                && session.order(Command::Build { kind, cell }).is_ok()
            {
                wanted.pop();
            }
        }
        let low: Vec<u32> = session
            .world
            .buildings()
            .iter()
            .filter(|b| b.owner == PLAYER && b.kind == K::FlakTower && b.level < 3)
            .map(|b| b.id)
            .collect();
        session.step();
        if wanted.is_empty() && low.is_empty() {
            break;
        }
        for id in low {
            let _ = session.order(Command::Upgrade { id });
        }
    }
    incoming(session)?;
    for _ in 0..600 {
        session.step();
        if !session.intercepts.is_empty() {
            for _ in 0..4 {
                session.step();
            }
            return Ok(());
        }
    }
    Err("the missile was not shot down".into())
}

/// Two silos of ours side by side, finished.
fn silos(session: &mut Session) -> Result<(), String> {
    use BuildingKind as K;
    let width = session.world.map().width;
    let us = session.world.nation(PLAYER).ok_or("we are gone")?.centre;
    let seat = us[1] as u32 * width + us[0] as u32;
    session.passive = true;
    let mut wanted = vec![K::Silo, K::Silo, K::Bank, K::Bank, K::Bank];
    for _ in 0..6_000 {
        if let Some(&kind) = wanted.last()
            && let Some(cell) = session.world.placement_near(PLAYER, kind, seat, 40)
            && session.order(Command::Build { kind, cell }).is_ok()
        {
            wanted.pop();
        }
        session.step();
        let standing = session
            .world
            .buildings()
            .iter()
            .filter(|b| b.owner == PLAYER && b.kind == K::Silo && b.level > 0)
            .count();
        if standing >= 2 {
            return Ok(());
        }
    }
    Err("the silos were not built".into())
}

/// The neighbours of ours, the longest border first.
fn neighbours(session: &Session) -> Vec<u8> {
    let mut found: Vec<_> = session
        .world
        .neighbours(PLAYER)
        .filter(|n| n.nation != 0)
        .collect();
    found.sort_by_key(|n| u32::MAX - n.border);
    found.iter().map(|n| n.nation).collect()
}

/// Up to `count` neighbours march on us, and are let get under way.
pub(crate) fn invade(session: &mut Session, count: usize) -> Result<(), String> {
    session.passive = true;
    let enemies: Vec<u8> = neighbours(session).into_iter().take(count).collect();
    if enemies.len() < count {
        return Err(format!("only {} neighbours", enemies.len()));
    }
    for &enemy in &enemies {
        session.scripted.push((enemy, Command::SetCommitment(60)));
        session
            .scripted
            .push((enemy, Command::Attack { target: PLAYER }));
    }
    for _ in 0..30 {
        session.step();
    }
    Ok(())
}

/// Somebody with a coast puts up a port and ships troops to our shore.
pub(crate) fn landing(session: &mut Session) -> Result<(), String> {
    session.passive = true;
    let world = &session.world;
    let width = world.map().width;
    let us = world.nation(PLAYER).ok_or("we are gone")?.centre;
    let far = |p: [f32; 2]| (p[0] - us[0]).hypot(p[1] - us[1]);
    let mut others: Vec<(u8, u32)> = world
        .nations()
        .iter()
        .filter(|n| n.alive && n.id != PLAYER)
        .map(|n| (n.id, n.centre[1] as u32 * width + n.centre[0] as u32))
        .collect();
    others.sort_by(|a, b| {
        let at = |c: u32| adapter::cell_position(world, c);
        far(at(a.1)).total_cmp(&far(at(b.1)))
    });
    let mut shore: Vec<u32> = world.border_cells(PLAYER).to_vec();
    shore.sort_unstable();
    for (enemy, seat) in others {
        let Some(at) = session
            .world
            .placement_near(enemy, BuildingKind::Port, seat, 120)
        else {
            continue;
        };
        session.scripted.push((
            enemy,
            Command::Build {
                kind: BuildingKind::Port,
                cell: at,
            },
        ));
        for _ in 0..200 {
            session.step();
        }
        session.scripted.push((enemy, Command::SetCommitment(90)));
        session.step();
        let aim = shore.iter().step_by(3).copied().find(|&cell| {
            let command = Command::LaunchBoat {
                cell,
                percent: Some(60),
            };
            salient_sim::check(&session.world, enemy, &command).is_ok()
        });
        let Some(cell) = aim else { continue };
        session.scripted.push((
            enemy,
            Command::LaunchBoat {
                cell,
                percent: Some(60),
            },
        ));
        for _ in 0..3000 {
            session.step();
            let ashore = session
                .world
                .landings()
                .iter()
                .any(|l| l.nation == enemy && l.target == Some(PLAYER));
            if ashore {
                for _ in 0..8 {
                    session.step();
                }
                return Ok(());
            }
        }
    }
    Err("nobody could land on us".into())
}

/// Missiles from one neighbour, a nuke from another and a MIRV from a third,
/// all in the air at once. Needs a rich start.
pub(crate) fn salvo(session: &mut Session, mirv: bool, alone: bool) -> Result<(), String> {
    session.passive = true;
    let enemies = neighbours(session);
    if enemies.is_empty() {
        return Err("nobody to fire".into());
    }
    let pick = |i: usize| enemies[i % enemies.len()];
    let (first, second, third) = (pick(0), pick(1), pick(2));
    for _ in 0..12_000 {
        let tick = session.world.tick();
        for enemy in [first, second, third] {
            let world = &session.world;
            let Some(n) = world.nation(enemy) else {
                continue;
            };
            // As near our country as their own goes, so as to be in range.
            let us = world.nation(PLAYER).map_or([0.; 2], |n| n.centre);
            let far = |c: u32| {
                let p = adapter::cell_position(world, c);
                (p[0] - us[0]).hypot(p[1] - us[1])
            };
            let seat = world
                .border_cells(enemy)
                .iter()
                .copied()
                .min_by(|&a, &b| far(a).total_cmp(&far(b)))
                .unwrap_or(n.centre[1] as u32 * world.map().width + n.centre[0] as u32);
            let have = |kind| {
                world
                    .buildings()
                    .iter()
                    .filter(|b| b.owner == enemy && b.kind == kind)
                    .count()
            };
            let kind = if have(BuildingKind::Bank) < if enemy == third { 13 } else { 4 } {
                BuildingKind::Bank
            } else if have(BuildingKind::Silo) < 3 {
                BuildingKind::Silo
            } else {
                continue;
            };
            let near = world
                .buildings()
                .iter()
                .find(|b| b.owner == enemy && b.kind == kind)
                .map_or(seat, |b| b.cell);
            if tick.is_multiple_of(5)
                && let Some(cell) = world.placement_near(enemy, kind, near, 60)
            {
                session
                    .scripted
                    .push((enemy, Command::Build { kind, cell }));
            }
        }
        session.step();
        let ready = |e: u8, kind| {
            let world = &session.world;
            let us = world.nation(PLAYER).map_or([0.; 2], |n| n.centre);
            let cell = us[1] as u32 * world.map().width + us[0] as u32;
            salient_sim::check(world, e, &Command::Strike { kind, cell }).is_ok()
        };
        if ready(first, StrikeKind::Missile)
            && ready(second, StrikeKind::Nuke)
            && (!mirv || ready(third, StrikeKind::Mirv))
        {
            break;
        }
    }
    let world = &session.world;
    let width = world.map().width;
    let ours: Vec<u32> = world
        .buildings()
        .iter()
        .filter(|b| b.owner == PLAYER)
        .map(|b| b.cell)
        .collect();
    let us = world.nation(PLAYER).ok_or("we are gone")?.centre;
    let seat = us[1] as u32 * width + us[0] as u32;
    let target = |i: usize| ours.get(i).copied().unwrap_or(seat);
    let mut orders = vec![
        (second, StrikeKind::Nuke, seat),
        (first, StrikeKind::Missile, target(1)),
    ];
    if mirv {
        orders.insert(0, (third, StrikeKind::Mirv, seat));
    }
    if alone {
        orders.truncate(1);
    }
    let mut fired = 0;
    for (enemy, kind, cell) in orders {
        let command = Command::Strike { kind, cell };
        if let Err(why) = salient_sim::check(&session.world, enemy, &command) {
            eprintln!("salvo: no {kind:?}: {why}");
        }
        if salient_sim::check(&session.world, enemy, &command).is_ok() {
            session.scripted.push((enemy, command));
            session.step();
            fired += 1;
        }
    }
    // Let the MIRV split and the rest get under way.
    for _ in 0..6 {
        session.step();
    }
    if fired == 0 {
        return Err("nothing could be fired".into());
    }
    Ok(())
}

/// Have a neighbour put up a silo and fire a missile at us, by its own orders.
pub(crate) fn incoming(session: &mut Session) -> Result<(), String> {
    let width = session.world.map().width;
    let cell_of = |p: [f32; 2]| p[1] as u32 * width + p[0] as u32;
    let us = session.world.nation(PLAYER).ok_or("we are gone")?.centre;
    let far = |p: [f32; 2]| (p[0] - us[0]).hypot(p[1] - us[1]);
    let enemy = session
        .world
        .nations()
        .iter()
        .filter(|n| n.alive && n.id != PLAYER)
        .min_by(|a, b| far(a.centre).total_cmp(&far(b.centre)))
        .ok_or("nobody to fire")?;
    let (enemy, seat) = (enemy.id, cell_of(enemy.centre));
    // Only the orders given here, or their AI spends what the silo needs.
    session.passive = true;
    // Gold is capped by storage, so their vaults come before their silo.
    let mut wanted = vec![BuildingKind::Silo, BuildingKind::Bank, BuildingKind::Bank];
    for _ in 0..6_000 {
        if let Some(&kind) = wanted.last()
            && let Some(at) = session.world.placement_near(enemy, kind, seat, 60)
        {
            let order = Command::Build { kind, cell: at };
            if salient_sim::check(&session.world, enemy, &order).is_ok() {
                session.scripted.push((enemy, order));
                wanted.pop();
            }
        }
        session.step();
        let Some(us) = session.world.nation(PLAYER) else {
            return Err("we are gone".to_string());
        };
        let strike = Command::Strike {
            kind: StrikeKind::Missile,
            cell: cell_of(us.centre),
        };
        if salient_sim::check(&session.world, enemy, &strike).is_ok() {
            session.scripted.push((enemy, strike));
            session.step();
            break;
        }
    }
    session.passive = false;
    if session
        .world
        .strikes()
        .iter()
        .any(|s| s.victim == Some(PLAYER))
    {
        Ok(())
    } else {
        let us = session
            .world
            .nation(PLAYER)
            .map_or(0, |n| cell_of(n.centre));
        let strike = Command::Strike {
            kind: StrikeKind::Missile,
            cell: us,
        };
        Err(format!(
            "they could not fire on us: {:?}, gold {:?}, {:?}",
            salient_sim::check(&session.world, enemy, &strike),
            session
                .world
                .nation(enemy)
                .map(|n| (n.gold, n.storage(), n.land)),
            session
                .world
                .buildings()
                .iter()
                .filter(|b| b.owner == enemy)
                .map(|b| (b.kind, b.level))
                .collect::<Vec<_>>()
        ))
    }
}

/// Put a crowded base round our seat: works, tanks among them and, where
/// there is a coast, ships; one tank sent on its way.
pub(crate) fn army(session: &mut Session) {
    use BuildingKind as K;
    session.passive = true;
    let width = session.world.map().width;
    let Some(centre) = session.world.nation(PLAYER).map(|n| n.centre) else {
        return;
    };
    let seat = centre[1] as u32 * width + centre[0] as u32;
    let mut wanted = [
        K::Bank,
        K::Bank,
        K::Outpost,
        K::Outpost,
        K::Outpost,
        K::Factory,
        K::Factory,
        K::City,
        K::City,
        K::Port,
        K::Port,
        K::Port,
    ]
    .to_vec();
    wanted.reverse();
    for _ in 0..3_000 {
        if let Some(&kind) = wanted.last() {
            // Ports go wherever the coast is.
            let from = if kind == K::Port {
                shore(session, seat).unwrap_or(seat)
            } else {
                seat
            };
            match session.world.placement_near(PLAYER, kind, from, 40) {
                Some(cell) => {
                    let build = Command::Build { kind, cell };
                    if session.order(build).is_ok() {
                        wanted.pop();
                    }
                }
                None => {
                    wanted.pop();
                }
            }
        }
        let yards: Vec<u32> = session
            .world
            .buildings()
            .iter()
            .filter(|b| b.owner == PLAYER && matches!(b.kind, K::Outpost | K::Port))
            .map(|b| b.id)
            .collect();
        // A warship needs a port of the second level.
        let small = session
            .world
            .buildings()
            .iter()
            .find(|b| b.owner == PLAYER && b.kind == K::Port && b.level == 1)
            .map(|b| b.id);
        if wanted.is_empty()
            && let Some(id) = small
        {
            let _ = session.order(Command::Upgrade { id });
        }
        if wanted.is_empty() && session.world.units().len() < 5 {
            for at in yards {
                let kind = match session.world.building(at).map(|b| b.kind) {
                    Some(K::Port) => salient_sim::UnitKind::Warship,
                    _ => salient_sim::UnitKind::Tank,
                };
                let count = session.world.unit_count(PLAYER, kind);
                let most = if kind == salient_sim::UnitKind::Tank {
                    3
                } else {
                    2
                };
                if count < most && session.order(Command::BuyUnit { kind, at }).is_ok() {
                    session.step();
                }
            }
        }
        session.step();
        if wanted.is_empty() && session.world.units().len() >= 5 {
            break;
        }
    }
    let first = session
        .world
        .units()
        .iter()
        .find(|u| u.owner == PLAYER && u.kind == salient_sim::UnitKind::Tank)
        .map(|u| u.id);
    if let Some(id) = first {
        let cell = seat + 30 + 8 * width;
        if session.order(Command::MoveUnit { id, cell }).is_ok() {
            for _ in 0..8 {
                session.step();
            }
        }
    }
}

/// Our first tank, the one the scenes of orders are about.
fn first_tank(session: &Session) -> Option<&salient_sim::Unit> {
    session
        .world
        .units()
        .iter()
        .find(|u| u.owner == PLAYER && u.kind == salient_sim::UnitKind::Tank)
}

/// A neighbour's tanks driven in among ours.
pub(crate) fn melee(session: &mut Session) -> Result<(), String> {
    use salient_sim::{BuildingKind as K, UnitKind};
    army(session);
    let them = neighbour(session).ok_or("no neighbour")?;
    let width = session.world.map().width;
    let cell_of = |p: [f32; 2]| p[1] as u32 * width + p[0] as u32;
    let seat = cell_of(session.world.nation(them).ok_or("they fell")?.centre);
    for _ in 0..12_000 {
        let world = &session.world;
        let posts: Vec<u32> = world
            .buildings()
            .iter()
            .filter(|b| b.owner == them && b.kind == K::Outpost)
            .map(|b| b.id)
            .collect();
        if world.unit_count(them, UnitKind::Tank) >= 3 {
            break;
        }
        let order = if posts.len() < 3 {
            world
                .placement_near(them, K::Outpost, seat, 60)
                .map(|cell| Command::Build {
                    kind: K::Outpost,
                    cell,
                })
        } else {
            posts
                .iter()
                .map(|&at| Command::BuyUnit {
                    kind: UnitKind::Tank,
                    at,
                })
                .find(|c| salient_sim::check(world, them, c).is_ok())
        };
        if let Some(order) = order
            && salient_sim::check(world, them, &order).is_ok()
        {
            session.scripted.push((them, order));
        }
        session.step();
    }
    let ours = first_tank(session).ok_or("we have no tank")?.position;
    let theirs: Vec<u32> = session
        .world
        .units()
        .iter()
        .filter(|u| u.owner == them && u.kind == UnitKind::Tank)
        .map(|u| u.id)
        .collect();
    if theirs.is_empty() {
        return Err("they built no tank".into());
    }
    for (i, &id) in theirs.iter().enumerate() {
        let at = [ours[0] + 5. - 4. * i as f32, ours[1] + 3. + 2. * i as f32];
        let cell = cell_of(at);
        session
            .scripted
            .push((them, Command::MoveUnit { id, cell }));
    }
    for _ in 0..1_500 {
        session.step();
        let near = session.world.units().iter().any(|u| {
            u.owner == them && (u.position[0] - ours[0]).hypot(u.position[1] - ours[1]) < 9.
        });
        if near {
            break;
        }
    }
    Ok(())
}

/// Another nation's pocket on our border, the largest once there is one.
pub(crate) fn pocket_to_seize(session: &Session) -> Option<salient_sim::Pocket> {
    let world = &session.world;
    world
        .pockets()
        .into_iter()
        .filter(|p| p.owner != PLAYER && p.cells >= 40)
        .filter(|p| salient_sim::check(world, PLAYER, &Command::Seize { cell: p.cell }).is_ok())
        .max_by_key(|p| p.cells)
}

/// The order that would send our first tank into a neighbour at peace with us.
fn war_question(session: &Session) -> Option<crate::ui::Confirm> {
    let world = &session.world;
    let tank = world
        .units()
        .iter()
        .find(|u| u.owner == PLAYER && u.kind == salient_sim::UnitKind::Tank)?;
    (0..world.owner().len() as u32).step_by(7).find_map(|cell| {
        let them = world.would_start_war(PLAYER, tank.id, cell)?;
        let command = Command::MoveUnit { id: tank.id, cell };
        salient_sim::check(world, PLAYER, &command).ok()?;
        Some(crate::ui::Confirm::War(command, them))
    })
}

/// A real war: our tank driven into a neighbour until its guns speak.
fn battle(session: &mut Session) -> Result<(), String> {
    let Some(crate::ui::Confirm::War(command, _)) = war_question(session) else {
        return Err("no tank to send to war".into());
    };
    session.order(command).map_err(|e| e.to_string())?;
    for _ in 0..3_000 {
        session.step();
        if firing(session).is_some() {
            return Ok(());
        }
    }
    Err("our tank never fired".into())
}

/// Our unit that has just fired.
fn firing(session: &Session) -> Option<&salient_sim::Unit> {
    let tick = session.world.tick();
    session.world.units().iter().find(|u| {
        u.owner == PLAYER
            && u.last_shot
                .is_some_and(|(_, at)| tick.saturating_sub(at) <= 2)
    })
}

/// An attack of ours, called off after some fighting.
fn skirmish(session: &mut Session) -> Result<(), String> {
    let them = neighbour(session).ok_or("no neighbour")?;
    let _ = session.order(Command::SetCommitment(70));
    session
        .order(Command::Attack { target: them })
        .map_err(|e| e.to_string())?;
    for _ in 0..80 {
        session.step();
    }
    let _ = session.order(Command::CancelAttack { target: them });
    for _ in 0..3 {
        session.step();
    }
    Ok(())
}

/// A war of ours going as fast as the defender can give way; their file.
fn pressed(session: &mut Session) -> Result<Selection, String> {
    session.passive = true;
    let them = (2..=session.world.nations().len() as u8)
        .filter(|&n| {
            salient_sim::check(&session.world, PLAYER, &Command::Attack { target: n }).is_ok()
        })
        .min_by(|&a, &b| {
            let troops = |n| session.world.nation(n).map_or(0., |n| n.troops);
            troops(a).total_cmp(&troops(b))
        })
        .ok_or("no neighbour")?;
    let _ = session.order(Command::SetCommitment(90));
    session
        .order(Command::Attack { target: them })
        .map_err(|e| e.to_string())?;
    for _ in 0..600 {
        session.step();
        if session.limit(PLAYER, them).is_some() {
            let n = session.world.nation(them).ok_or("they fell")?;
            let width = session.world.map().width;
            let cell = n.centre[1] as u32 * width + n.centre[0] as u32;
            return Ok(Selection::Nation(them, cell));
        }
    }
    Err("the attack was never held to a pace".into())
}

/// An offer of ours turned down.
fn refused(session: &mut Session) -> Result<(), String> {
    // Whoever we are at war with has the best reason.
    let them = session
        .invaders()
        .into_iter()
        .chain(2..=session.world.nations().len() as u8)
        .find(|&id| {
            session.stand(id).is_some_and(|s| !s.accepts)
                && salient_sim::check(&session.world, PLAYER, &Command::OfferAlliance { to: id })
                    .is_ok()
        })
        .ok_or("nobody would refuse")?;
    session
        .order(Command::OfferAlliance { to: them })
        .map_err(|e| e.to_string())?;
    for _ in 0..400 {
        session.step();
        if session.feed.lines.iter().any(|l| l.text.starts_with('"')) {
            return Ok(());
        }
    }
    Err("no answer came".into())
}

fn ship(session: &Session) -> Option<&salient_sim::Unit> {
    session
        .world
        .units()
        .iter()
        .find(|u| u.owner == PLAYER && u.kind == salient_sim::UnitKind::Warship)
}

/// Our coast nearest `seat` where a port could stand.
fn shore(session: &Session, seat: u32) -> Option<u32> {
    let world = &session.world;
    let width = world.map().width;
    let apart = |a: u32| {
        let [dx, dy] =
            [(a % width, seat % width), (a / width, seat / width)].map(|(x, y)| x.abs_diff(y));
        dx * dx + dy * dy
    };
    (0..world.owner().len() as u32)
        .filter(|&cell| {
            world.owner()[cell as usize] == PLAYER
                && world.check_site(PLAYER, BuildingKind::Port, cell).is_ok()
        })
        .min_by_key(|&cell| apart(cell))
}

/// Play on until something is in the air that the player must be warned of.
fn await_strike(session: &mut Session) -> Result<(), String> {
    for _ in 0..12_000 {
        let threat =
            session.world.strikes().iter().any(|s| {
                s.owner != PLAYER && (s.victim == Some(PLAYER) || s.kind == StrikeKind::Mirv)
            });
        if threat {
            return Ok(());
        }
        session.step();
    }
    Err("nothing was fired at us".to_string())
}

fn stage(shell: &mut Shell, scenario: &Scenario) -> Result<(), String> {
    let has = |what: &str| scenario.show.iter().any(|s| s == what);
    let screen = scenario.screen.as_deref().unwrap_or("match");
    if let Some(session) = &mut shell.session
        && screen != "ground"
    {
        stage_events(session, has("attacked"), has("spent"), has("offer"));
        if has("inbound") {
            await_strike(session)?;
        }
        if has("army") {
            army(session);
        }
        if has("melee") {
            melee(session)?;
        }
        if has("battle") {
            battle(session)?;
        }
        if has("skirmish") {
            skirmish(session)?;
        }
        if has("refused") {
            refused(session)?;
        }
        if has("pressed") {
            shell.state.selection = pressed(session)?;
        }
        if has("flak") {
            flak(session)?;
        }
        if has("silos") {
            silos(session)?;
        }
        if has("incoming") {
            incoming(session)?;
        }
        if has("landing") {
            landing(session)?;
        }
        if has("onset") {
            // The order is given and nothing more: the frames show it unfold.
            session.passive = true;
            let enemy = neighbour(session).ok_or("nobody to march")?;
            session.scripted.push((enemy, Command::SetCommitment(90)));
            session
                .scripted
                .push((enemy, Command::Attack { target: PLAYER }));
        }
        if has("invade") {
            invade(session, 1)?;
        }
        if has("invade3") {
            invade(session, 3)?;
        }
        if has("salvo") {
            salvo(session, true, has("split") || has("splitting"))?;
        }
        if has("splitting") {
            // On to half a second short of the MIRV coming apart.
            while session.world.strikes().iter().any(|s| {
                let flown = (session.world.tick() + 5).saturating_sub(s.launched) as f32;
                s.kind == StrikeKind::Mirv
                    && s.radius == 0
                    && flown < 0.62 * (s.arrives - s.launched) as f32
            }) {
                session.step();
            }
        }
        if has("split") {
            // On until the MIRV has come apart.
            for _ in 0..600 {
                let warheads = session
                    .world
                    .strikes()
                    .iter()
                    .any(|s| s.kind == StrikeKind::Mirv && s.radius > 0);
                if warheads {
                    for _ in 0..4 {
                        session.step();
                    }
                    break;
                }
                session.step();
            }
        }
        if has("pocket") {
            let found = (0..6_000).find_map(|_| {
                let pocket = pocket_to_seize(session);
                if pocket.is_none() {
                    session.step();
                }
                pocket
            });
            let pocket = found.ok_or("no pocket came up on our border")?;
            shell.state.selection = Selection::Nation(pocket.owner, pocket.cell);
            if has("seizing") {
                let command = Command::Seize { cell: pocket.cell };
                session.order(command).map_err(|e| e.to_string())?;
                for _ in 0..25 {
                    session.step();
                }
            }
        }
        if has("ownpocket") || has("seized") {
            // Ground of ours cut off; for "seized", with a neighbour in reach.
            let found = (0..12_000).find_map(|_| {
                let world = &session.world;
                let found = world
                    .pockets()
                    .into_iter()
                    .filter(|p| p.owner == PLAYER && p.cells >= 30)
                    .find_map(|p| {
                        if !has("seized") {
                            return Some((p.cell, None));
                        }
                        let seize = Command::Seize { cell: p.cell };
                        let them = world.nations().iter().find(|n| {
                            n.id != PLAYER && salient_sim::check(world, n.id, &seize).is_ok()
                        })?;
                        Some((p.cell, Some((them.id, seize))))
                    });
                if found.is_none() {
                    session.step();
                }
                found
            });
            let (cell, seize) = found.ok_or("no pocket of ours came up")?;
            shell.state.selection = Selection::Nation(PLAYER, cell);
            if let Some(order) = seize {
                session.scripted.push(order);
                for _ in 0..3 {
                    session.step();
                }
            }
        }
        if has("defeat") {
            session.fallen_at = Some(session.world.tick());
        }
    }
    match screen {
        "match" => shell.state.screen = Screen::Match,
        "report" => shell.act(Action::Report),
        "replay" => {
            shell.act(Action::Replay);
            if let (Some(r), Some(rec)) = (
                &mut shell.state.replay,
                shell.session.as_ref().and_then(|s| s.recorder.as_ref()),
            ) {
                r.at = rec.frames() as f32 * 0.55;
                r.playing = false;
            }
        }
        _ => {}
    }
    if let Some(what) = &scenario.select {
        let session = shell.session.as_ref().ok_or("nothing to select")?;
        shell.state.hand.muster(&session.world);
        let tanks = shell.state.hand.tanks();
        shell.state.selection = match what.as_str() {
            "tank" if !tanks.is_empty() => shell.state.hand.take(&tanks[..1]),
            "group" if tanks.len() > 1 => shell.state.hand.take(&tanks),
            _ => selection(session, what).ok_or_else(|| format!("there is no {what} to select"))?,
        };
    }
    if has("bound")
        && let Some(session) = &mut shell.session
    {
        // The units in hand, on their way somewhere.
        let picked = shell
            .state
            .hand
            .picked(&session.world, shell.state.selection);
        let to = first_tank(session).map(|u| {
            let [x, y] = u.position;
            (y as u32 + 14) * session.world.map().width + x as u32 + 12
        });
        if let Some(to) = to {
            let to = crate::ui::hand::Target {
                cell: to,
                foe: None,
            };
            for command in crate::ui::hand::orders(&session.world, &picked, to)? {
                session.order(command).map_err(|e| e.to_string())?;
            }
            for _ in 0..6 {
                session.step();
            }
        }
    }
    if has("drag")
        && let Selection::Unit(id) = shell.state.selection
    {
        shell.state.hand.drag = Some(id);
    }
    if has("build") {
        shell.state.aim = Some(Aim::Build(BuildingKind::City));
    }
    if has("silosite") {
        shell.state.aim = Some(Aim::Build(BuildingKind::Silo));
    }
    if has("tower") {
        shell.state.aim = Some(Aim::Build(BuildingKind::FlakTower));
    }
    if has("post") {
        shell.state.aim = Some(Aim::Build(BuildingKind::Outpost));
    }
    if has("aim") || has("blast") {
        shell.state.aim = Some(Aim::Strike(StrikeKind::Missile));
    }
    if has("warask") {
        let session = shell.session.as_ref().ok_or("nothing to ask")?;
        shell.state.confirm = Some(war_question(session).ok_or("no tank to send to war")?);
    }
    if has("menu") {
        shell.act(Action::Menu);
    }
    if let Some(session) = &shell.session
        && (has("mirv") || has("betray"))
    {
        let other = neighbour(session).unwrap_or(2);
        let cell = session.world.nation(other).map_or(0, |n| {
            n.centre[1] as u32 * session.world.map().width + n.centre[0] as u32
        });
        shell.state.confirm = Some(if has("mirv") {
            debug_assert!(session.world.strike_price(PLAYER, StrikeKind::Mirv) > 0.);
            crate::ui::Confirm::Mirv(cell)
        } else {
            crate::ui::Confirm::Betray(Command::Attack { target: other }, other)
        });
    }
    Ok(())
}

pub fn run(scenario: &Scenario) -> Result<Vec<u8>, String> {
    let mut picture = Vec::new();
    film(scenario, 1, |frame| picture = frame)?;
    Ok(picture)
}

/// The same scene as it moves: `frames` moments `scenario.step` seconds apart,
/// each handed to `keep`.
pub fn film(scenario: &Scenario, frames: u32, mut keep: impl FnMut(Vec<u8>)) -> Result<(), String> {
    let [width, height] = scenario.out;
    let mut canvas = Scene::new((width, height)).ok_or("no usable GPU adapter")?;
    let mut shell = Shell::new(
        scenario.out,
        scenario.dpi,
        Options {
            samples: scenario.samples,
            scale: scenario.scale,
        },
    );
    let scale = shell.scale();
    let layers: Vec<_> = (0..PANES).map(|_| canvas.layer()).collect();
    shell.cache.scribe = Some(canvas.layer());
    // Layers learn the display's scale from their first frame.
    canvas.frame(scale);

    let screen = scenario.screen.as_deref().unwrap_or("match");
    shell.state.time = 2.1;
    shell.state.setup.seed = scenario.seed.to_string();
    let has = |what: &str| scenario.show.iter().any(|s| s == what);
    if screen == "start" {
        shell.survey_now();
    }
    // The lever's first-time note shows only in a young match.
    // A veteran has put the early notes away.
    if scenario.time > 30. {
        use crate::ui::notes::Note;
        for note in [Note::Expansion, Note::Building, Note::Lever, Note::Border] {
            shell.state.notes.dismiss(note);
        }
    }
    if screen == "loading" {
        shell.state.screen = Screen::Loading;
    } else if screen != "start" {
        let map = Map::generate(&MapConfig {
            width: scenario.map[0],
            height: scenario.map[1],
            seed: scenario.seed,
            setting: scenario.setting,
            nations: scenario.nations,
        });
        let rich = has("rich") || has("mirv") || has("melee");
        let gold = if rich { RICH } else { 500. };
        let difficulty = if has("finish") {
            Difficulty::Easy
        } else {
            Difficulty::Normal
        };
        let mut session = Session::with_start(map, difficulty, gold);
        if screen != "ground" {
            play(&mut session, scenario.time, rich);
        }
        let (device, queue) = canvas.gpu();
        shell.lay_out(device, queue, session);
    }
    stage(&mut shell, scenario)?;
    // A still shows the boards where they settle, not mid-slam.
    if let Some(session) = &mut shell.session
        && frames == 1
    {
        session.danger.stamp(-10.);
    }
    // What was staged happened off the table; it is not fresh fighting.
    shell.lay_afresh();

    // Ground an outpost could take, or one of theirs under a missile.
    let target = (has("post") || has("blast")).then(|| {
        let s = shell.session.as_ref()?;
        let world = &s.world;
        let home = world.nation(PLAYER)?.centre;
        let off = |p: [f32; 2]| (p[0] - home[0]).hypot(p[1] - home[1]);
        if has("post") {
            let width = world.map().width;
            let seat = home[1] as u32 * width + home[0] as u32;
            let cell = world.placement_near(PLAYER, BuildingKind::Outpost, seat, 60)?;
            Some(adapter::cell_position(world, cell))
        } else {
            world
                .buildings()
                .iter()
                .filter(|b| b.owner != PLAYER && b.kind == BuildingKind::Outpost)
                .map(|b| adapter::cell_position(world, b.cell))
                .min_by(|a, b| off(*a).total_cmp(&off(*b)))
        }
    });
    let target = target.flatten();
    // The camera, as the player would have left it.
    if matches!(screen, "match") {
        let zoom = scenario.zoom;
        let focus = match &scenario.focus {
            Focus::Cell(cell) => Some(*cell),
            _ if target.is_some() => target,
            _ => shell.session.as_ref().and_then(|s| {
                // A scene about the army looks at its crowded yard, or at
                // the ship picked out.
                if let Selection::Nation(_, cell) = shell.state.selection
                    && (has("pocket") || has("ownpocket") || has("seized"))
                {
                    return Some(adapter::cell_position(&s.world, cell));
                }
                match scenario.select.as_deref() {
                    Some("tank" | "group") => return first_tank(s).map(|u| u.position),
                    Some("ship") => return ship(s).map(|u| u.position),
                    Some("firing") => return firing(s).map(|u| u.position),
                    _ => {}
                }
                let yard = has("army").then(|| {
                    s.world
                        .buildings()
                        .iter()
                        .find(|b| b.owner == PLAYER && b.kind == BuildingKind::Outpost)
                        .map(|b| adapter::cell_position(&s.world, b.cell))
                });
                yard.flatten()
                    .or_else(|| s.world.nation(PLAYER).map(|n| n.centre))
            }),
        };
        if let Some(camera) = shell.camera_mut() {
            // The default, the whole map, is no way to look at a match.
            camera.set_zoom(if zoom >= 1. { 0.4 } else { zoom });
            if let Some(at) = focus {
                camera.look_at(at);
            }
        }
    }

    let ui_size = shell.ui_size();
    // With a unit dragged or aimed at them, the pointer rests on their tank.
    let at_foe = (has("drag") || has("point")).then(|| {
        let s = shell.session.as_ref()?;
        let ours = first_tank(s)?.position;
        let off = |p: [f32; 2]| (p[0] - ours[0]).hypot(p[1] - ours[1]);
        let foe = s
            .world
            .units()
            .iter()
            .filter(|u| u.owner != PLAYER)
            .min_by(|a, b| off(a.position).total_cmp(&off(b.position)))?;
        shell.screen_of(foe.position)
    });
    let pointer = scenario
        .pointer
        .or_else(|| at_foe.flatten())
        .or_else(|| target.and_then(|at| shell.screen_of(at)))
        .map(|p| [p[0].min(ui_size[0]), p[1].min(ui_size[1])]);
    let (device, queue) = canvas.gpu();
    let (device, queue) = (device.clone(), queue.clone());
    // One pass to lay out, so the pointer has something to be over, and more
    // until the terrain in view has been built.
    for _ in 0..60 {
        shell.update(&device, &queue, 0.);
        shell.interface();
        if let Some(p) = pointer {
            shell.pointer_moved(p);
        }
        let mut encoder = device.create_command_encoder(&Default::default());
        shell.render(&device, &queue, &mut encoder);
        queue.submit([encoder.finish()]);
        if shell.settled() {
            break;
        }
    }
    for frame in 0..frames {
        // Time passes in the slices a window would give it.
        let mut left = if frame == 0 { 0. } else { scenario.step };
        while left > 1e-4 {
            let dt = left.min(0.05);
            shell.update(&device, &queue, dt);
            left -= dt;
        }
        let mut encoder = device.create_command_encoder(&Default::default());
        shell.render(&device, &queue, &mut encoder);
        queue.submit([encoder.finish()]);
        canvas.set_background(shell.world_view());
        let panes = shell.interface();
        for (layer, ops) in layers.iter().zip(&panes) {
            layer.clear();
            Canvas::paint(ops, layer);
        }
        canvas.frame(scale);
        keep(canvas.pixels());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::game::ground;
    use std::time::{Duration, Instant};

    /// `cargo test --release -p salient --lib frame_cost -- --ignored --nocapture`
    #[test]
    #[ignore = "a measurement, and it needs a GPU"]
    fn frame_cost_of_a_match() {
        let size = [1920, 1080];
        let mut canvas = Scene::new((size[0], size[1])).unwrap();
        let mut shell = Shell::new(
            size,
            1.,
            Options {
                samples: 4,
                scale: 1.,
            },
        );
        let scale = shell.scale();
        let layers: Vec<_> = (0..PANES).map(|_| canvas.layer()).collect();
        shell.cache.scribe = Some(canvas.layer());
        canvas.frame(scale);
        let map = Map::generate(&MapConfig {
            width: 1280,
            height: 800,
            seed: 1944,
            setting: crate::ui::Setup::default().setting,
            nations: 32,
        });
        let mut session = Session::from_map(map, Difficulty::Brutal);
        play(&mut session, 120., false);
        let (device, queue) = canvas.gpu();
        let (device, queue) = (device.clone(), queue.clone());
        shell.lay_out(&device, &queue, session);
        shell.state.screen = Screen::Match;
        let at = shell.session.as_ref().unwrap().world.nation(PLAYER);
        let at = at.map(|n| n.centre);
        if let (Some(camera), Some(at)) = (shell.camera_mut(), at) {
            camera.set_zoom(0.4);
            camera.look_at(at);
        }
        shell.pointer_moved([700., 400.]);

        const FRAMES: u32 = 240;
        let mut spent = [Duration::ZERO; 4];
        let mut worst = [Duration::ZERO; 4];
        let mut background = false;
        let mut compose_worst = (0, Duration::ZERO);
        for frame in 0..FRAMES {
            let mut times = [Duration::ZERO; 4];
            let t = Instant::now();
            shell.update(&device, &queue, 1. / 60.);
            times[0] = t.elapsed();
            let t = Instant::now();
            let panes = shell.interface();
            for (layer, ops) in layers.iter().zip(&panes) {
                // Rebuilding every pane every frame: the window skips those
                // that have not changed, so this is the upper bound.
                layer.clear();
                Canvas::paint(ops, layer);
            }
            times[1] = t.elapsed();
            let t = Instant::now();
            let mut encoder = device.create_command_encoder(&Default::default());
            shell.render(&device, &queue, &mut encoder);
            queue.submit([encoder.finish()]);
            device.poll(wgpu::PollType::wait_indefinitely()).unwrap();
            times[2] = t.elapsed();
            if !background {
                canvas.set_background(shell.world_view());
                background = true;
            }
            let t = Instant::now();
            canvas.frame(scale);
            times[3] = t.elapsed();
            // The first frame builds the compositor's pipelines.
            if frame > 0 {
                compose_worst = (compose_worst.0, compose_worst.1.max(times[3]));
                if times[3] == compose_worst.1 {
                    compose_worst.0 = frame;
                }
            }
            for i in 0..4 {
                spent[i] += times[i];
                worst[i] = worst[i].max(times[i]);
            }
        }
        for (i, name) in ["update", "interface", "map and GPU", "compose"]
            .iter()
            .enumerate()
        {
            println!(
                "{name:>11}: average {:?}, worst {:?}",
                spent[i] / FRAMES,
                worst[i]
            );
        }
        println!(
            "compose after the first frame: worst {:?} at frame {}",
            compose_worst.1, compose_worst.0
        );

        // A building in hand over a settled base.
        let session = shell.session.as_mut().unwrap();
        army(session);
        let world = &session.world;
        let t = Instant::now();
        let painted = ground::placement(world, BuildingKind::City).len();
        println!("placement wash: {:?} for {painted} squares", t.elapsed());
        let t = Instant::now();
        let painted = ground::clusters(world, |_| true).len();
        println!("cluster ground: {:?} for {painted} squares", t.elapsed());
        shell.state.aim = Some(Aim::Build(BuildingKind::City));
        let mut held = [Duration::ZERO; 2];
        for _ in 0..60 {
            shell.update(&device, &queue, 1. / 60.);
            let t = Instant::now();
            shell.interface();
            held[0] += t.elapsed();
            let t = Instant::now();
            let mut encoder = device.create_command_encoder(&Default::default());
            shell.render(&device, &queue, &mut encoder);
            queue.submit([encoder.finish()]);
            device.poll(wgpu::PollType::wait_indefinitely()).unwrap();
            held[1] += t.elapsed();
        }
        println!(
            "placing: interface {:?}, map and GPU {:?}",
            held[0] / 60,
            held[1] / 60
        );
    }

    /// Three neighbours with silos march on us. With `war` off they build the
    /// same and then hold their fire.
    fn barrage(war: bool) -> Session {
        const SILOS: usize = 5;
        let map = Map::generate(&MapConfig {
            width: 1280,
            height: 800,
            seed: 1944,
            setting: crate::ui::Setup::default().setting,
            nations: 32,
        });
        let mut session = Session::with_start(map, Difficulty::Brutal, RICH);
        play(&mut session, 120., true);
        session.passive = true;
        let enemies: Vec<u8> = neighbours(&session).into_iter().take(3).collect();
        assert_eq!(enemies.len(), 3);
        for _ in 0..12_000 {
            let mut short = false;
            for &enemy in &enemies {
                let world = &session.world;
                let have = |kind| {
                    world
                        .buildings()
                        .iter()
                        .filter(|b| b.owner == enemy && b.kind == kind)
                        .count()
                };
                // Banks first: a silo costs more than a poor vault holds.
                let kind = if have(BuildingKind::Bank) < 8 {
                    BuildingKind::Bank
                } else if have(BuildingKind::Silo) < SILOS {
                    BuildingKind::Silo
                } else {
                    continue;
                };
                short = true;
                let us = world.nation(PLAYER).unwrap().centre;
                let far = |c: u32| {
                    let p = adapter::cell_position(world, c);
                    (p[0] - us[0]).hypot(p[1] - us[1])
                };
                let seat = world
                    .border_cells(enemy)
                    .iter()
                    .copied()
                    .min_by(|&a, &b| far(a).total_cmp(&far(b)))
                    .unwrap();
                if world.tick().is_multiple_of(5)
                    && let Some(cell) = world.placement_near(enemy, kind, seat, 120)
                {
                    session
                        .scripted
                        .push((enemy, Command::Build { kind, cell }));
                }
            }
            session.step();
            if !short {
                break;
            }
        }
        // Long enough for every silo to be built and loaded.
        for _ in 0..600 {
            session.step();
        }
        if war {
            for &enemy in &enemies {
                session.scripted.push((enemy, Command::SetCommitment(60)));
                session
                    .scripted
                    .push((enemy, Command::Attack { target: PLAYER }));
            }
        }
        for _ in 0..30 {
            session.step();
        }
        if war {
            let ours: Vec<u32> = session
                .world
                .buildings()
                .iter()
                .filter(|b| b.owner == PLAYER)
                .map(|b| b.cell)
                .collect();
            assert!(!ours.is_empty());
            let mut aim = ours.iter().cycle();
            for &enemy in &enemies {
                for _ in 0..SILOS {
                    let &cell = aim.next().unwrap();
                    let kind = StrikeKind::Missile;
                    session
                        .scripted
                        .push((enemy, Command::Strike { kind, cell }));
                }
            }
        }
        for _ in 0..3 {
            session.step();
        }
        if war {
            let silos = session.world.buildings().iter();
            let silos = silos.filter(|b| b.kind == BuildingKind::Silo).count();
            println!(
                "{silos} silos stand; {} in the air",
                session.world.strikes().len()
            );
        }
        session
    }

    /// What three invasions and a sky full of missiles add to a frame.
    /// `cargo test --release -p salient --lib frame_cost -- --ignored --nocapture`
    #[test]
    #[ignore = "a measurement, and it needs a GPU"]
    fn frame_cost_of_danger() {
        const FRAMES: u32 = 90;
        for (zoom, view) in [(0.4, "near home"), (0.97, "whole map")] {
            for war in [false, true] {
                let size = [1920, 1080];
                let mut canvas = Scene::new((size[0], size[1])).unwrap();
                let options = Options {
                    samples: 4,
                    scale: 1.,
                };
                let mut shell = Shell::new(size, 1., options);
                let scale = shell.scale();
                let layers: Vec<_> = (0..PANES).map(|_| canvas.layer()).collect();
                shell.cache.scribe = Some(canvas.layer());
                canvas.frame(scale);
                let session = barrage(war);
                let (device, queue) = canvas.gpu();
                let (device, queue) = (device.clone(), queue.clone());
                shell.lay_out(&device, &queue, session);
                shell.state.screen = Screen::Match;
                let at = shell.session.as_ref().unwrap().world.nation(PLAYER);
                let at = at.map(|n| n.centre);
                if let (Some(camera), Some(at)) = (shell.camera_mut(), at) {
                    camera.set_zoom(zoom);
                    camera.look_at(at);
                }
                // Let the terrain be built before the clock is read.
                for _ in 0..60 {
                    shell.update(&device, &queue, 0.);
                    shell.interface();
                    let mut encoder = device.create_command_encoder(&Default::default());
                    shell.render(&device, &queue, &mut encoder);
                    queue.submit([encoder.finish()]);
                    if shell.settled() {
                        break;
                    }
                }
                let session = shell.session.as_ref().unwrap();
                let invasions = session.danger.invasions.len();
                let inbound = session.danger.incoming.len();
                // The average, as a pane that only changes now and then costs
                // little; and the dearer frames beside it.
                let mut spent: [Vec<Duration>; 4] = Default::default();
                // As the window does it: a pane that says what it said before
                // is not built again.
                let mut said = vec![Vec::new(); PANES];
                // The first half second, when the signs slam in, is not counted.
                for frame in 0..30 + FRAMES {
                    if frame == 30 {
                        spent.iter_mut().for_each(Vec::clear);
                    }
                    let t = Instant::now();
                    shell.update(&device, &queue, 1. / 60.);
                    spent[0].push(t.elapsed());
                    let t = Instant::now();
                    let panes = shell.interface();
                    for ((layer, ops), said) in layers.iter().zip(&panes).zip(&mut said) {
                        if *ops != *said {
                            layer.clear();
                            Canvas::paint(ops, layer);
                            said.clone_from(ops);
                        }
                    }
                    spent[1].push(t.elapsed());
                    let t = Instant::now();
                    let mut encoder = device.create_command_encoder(&Default::default());
                    shell.render(&device, &queue, &mut encoder);
                    queue.submit([encoder.finish()]);
                    device.poll(wgpu::PollType::wait_indefinitely()).unwrap();
                    spent[2].push(t.elapsed());
                    let t = Instant::now();
                    canvas.set_background(shell.world_view());
                    canvas.frame(scale);
                    device.poll(wgpu::PollType::wait_indefinitely()).unwrap();
                    spent[3].push(t.elapsed());
                }
                let [update, interface, world, compose] = spent.map(|mut v| {
                    v.sort();
                    let mean = v.iter().sum::<Duration>() / FRAMES;
                    (mean, v[v.len() * 9 / 10])
                });
                println!(
                    "{view}, {invasions} invasions, {inbound} inbound: update {update:?}, \
                     interface {interface:?}, world {world:?}, compose {compose:?}"
                );
            }
        }
    }
}
