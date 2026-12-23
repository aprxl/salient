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
    let mut proxy = Director::new(7, Difficulty::Hard, &session.world, None);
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
        "cluster" => world
            .buildings()
            .iter()
            .find(|b| b.owner == PLAYER && b.clustered && b.kind == BuildingKind::Factory)
            .map(|b| Selection::Building(b.id)),
        "boat" => world.boats().first().map(|b| Selection::Boat(b.id)),
        "unit" => world.units().first().map(|u| Selection::Unit(u.id)),
        "ship" => ship(session).map(|u| Selection::Unit(u.id)),
        "firing" => firing(session).map(|u| Selection::Unit(u.id)),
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
        if has("incoming") {
            incoming(session)?;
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
        shell.state.selection =
            selection(session, what).ok_or_else(|| format!("there is no {what} to select"))?;
    }
    if has("build") {
        shell.state.aim = Some(Aim::Build(BuildingKind::City));
    }
    if has("tower") {
        shell.state.aim = Some(Aim::Build(BuildingKind::FlakTower));
    }
    if has("aim") {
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
        let rich = has("rich") || has("mirv");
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
    // What was staged happened off the table; it is not fresh fighting.
    shell.lay_afresh();

    // The camera, as the player would have left it.
    if matches!(screen, "match") {
        let zoom = scenario.zoom;
        let focus = match &scenario.focus {
            Focus::Cell(cell) => Some(*cell),
            _ => shell.session.as_ref().and_then(|s| {
                // A scene about the army looks at its crowded yard, or at
                // the ship picked out.
                match scenario.select.as_deref() {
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
    let pointer = scenario
        .pointer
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
    canvas.set_background(shell.world_view());
    let panes = shell.interface();
    for (layer, ops) in layers.iter().zip(&panes) {
        Canvas::paint(ops, layer);
    }
    canvas.frame(scale);
    Ok(canvas.pixels())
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
        let mut session = Session::from_map(map, Difficulty::Hard);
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
        let painted = ground::clusters(world).len();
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
}
