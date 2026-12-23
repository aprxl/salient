//! The world in the renderer's terms.

use super::{PLAYER, Session};
use crate::render::{
    Arc, Burst, Counter, CounterKind, Explosion, MAX_NATIONS, Marker, MarkerKind, Mirv, Overlay,
    PathLine, Relations, Shot, Submunition, TerritoryView, Warhead,
};
use salient_sim::{
    BuildingId, BuildingKind, NationId, Phase, StrikeKind, Target, TraderKind, UnitKind, World,
    balance::{
        MISSILE_RADIUS, NUKE_RADIUS, TICKS_PER_SECOND, UNIT_HEALTH, WARHEAD_RADIUS, build_seconds,
    },
};

/// Ticks for which a unit is seen to be firing after a shot.
const FIRING_TICKS: u64 = 8;
/// Most contested cells made to glow in one update.
const CONTESTED_LIMIT: usize = 4000;

/// What the player has picked out on the map.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Selection {
    #[default]
    None,
    /// A nation, and the cell that was clicked.
    Nation(NationId, u32),
    Building(BuildingId),
    Boat(u32),
    /// A tank or warship.
    Unit(u32),
    /// Unclaimed or waste ground.
    Ground(u32),
}

pub fn marker_kind(kind: BuildingKind) -> MarkerKind {
    match kind {
        BuildingKind::Factory => MarkerKind::Factory,
        BuildingKind::Port => MarkerKind::Port,
        BuildingKind::Market => MarkerKind::Market,
        BuildingKind::Bank => MarkerKind::Bank,
        BuildingKind::City => MarkerKind::City,
        BuildingKind::Base => MarkerKind::Base,
        BuildingKind::Hospital => MarkerKind::Hospital,
        BuildingKind::Outpost => MarkerKind::Outpost,
        BuildingKind::Silo => MarkerKind::Silo,
        // Until it has a sign of its own.
        BuildingKind::FlakTower => MarkerKind::FlakTower,
    }
}

pub fn cell_position(world: &World, cell: u32) -> [f32; 2] {
    let width = world.map().width;
    [(cell % width) as f32 + 0.5, (cell / width) as f32 + 0.5]
}

pub fn relations(world: &World) -> Relations {
    let mut relations = Relations::default();
    let count = world.nations().len() as u8;
    for a in 1..=count {
        for b in a + 1..=count {
            if world.allied(a, b) {
                relations.set_allied(a, b, true);
            }
        }
    }
    relations
}

/// Share of the current building work done, if any is under way.
fn progress(world: &World, kind: BuildingKind, ready_at: Option<u64>) -> Option<f32> {
    let total = (build_seconds(kind) * u64::from(TICKS_PER_SECOND)) as f32;
    let left = ready_at?.saturating_sub(world.tick()) as f32;
    Some((1. - left / total).clamp(0., 0.99))
}

/// Which signs and pieces matter just now: our own, and the defences and
/// forces of nations we are fighting. The rest keep quiet on the map.
fn stand_back(world: &World, markers: &mut [Marker]) {
    let mut fought = [None; MAX_NATIONS + 1];
    for m in markers {
        m.ours = m.nation == PLAYER;
        let armed = matches!(
            m.kind,
            MarkerKind::Outpost
                | MarkerKind::FlakTower
                | MarkerKind::Silo
                | MarkerKind::Tank
                | MarkerKind::Warship
        );
        let mut enemy = || {
            *fought[usize::from(m.nation).min(MAX_NATIONS)]
                .get_or_insert_with(|| world.at_war(PLAYER, m.nation))
        };
        m.quiet = !m.ours && m.kind != MarkerKind::Spawn && !(armed && enemy());
    }
}

/// Everything besides the grids, at renderer time `now`.
pub fn overlay(session: &Session, selection: Selection, now: f32) -> Overlay {
    let world = &session.world;
    let mut overlay = Overlay::default();
    for b in world.buildings() {
        let mut marker = Marker::new(cell_position(world, b.cell), marker_kind(b.kind), b.owner);
        marker.level = b.level.min(u32::from(u16::MAX)) as u16;
        marker.progress = progress(world, b.kind, b.ready_at);
        marker.cluster = b.clustered && crate::ui::cluster_words(b.kind).is_some();
        marker.selected = selection == Selection::Building(b.id);
        overlay.markers.push(marker);
    }
    if world.phase() == Phase::Spawning {
        for (index, &[x, y]) in world.map().spawns.iter().enumerate() {
            let holder = world.spawn_holder(index);
            let mut marker =
                Marker::new([x as f32 + 0.5, y as f32 + 0.5], MarkerKind::Spawn, holder);
            marker.selected = holder == PLAYER;
            overlay.markers.push(marker);
        }
    }
    let t = session.clock.fraction();
    for boat in world.boats() {
        let from = session
            .boats_before
            .iter()
            .find(|b| b.0 == boat.id)
            .map_or(boat.position, |b| b.1);
        let pos = std::array::from_fn(|i| from[i] + (boat.position[i] - from[i]) * t);
        let selected = selection == Selection::Boat(boat.id);
        overlay.counters.push(Counter {
            pos,
            kind: CounterKind::TroopBoat,
            nation: boat.owner,
            selected,
        });
        if boat.owner == PLAYER || selected {
            let mut points = vec![pos];
            points.extend(boat.path.iter().skip(boat.next).copied());
            overlay.paths.push(PathLine {
                points,
                nation: boat.owner,
            });
        }
    }
    for trader in world.traders() {
        overlay.counters.push(Counter {
            pos: trader.position,
            kind: match trader.kind {
                TraderKind::Ship => CounterKind::TradeBoat,
                TraderKind::Caravan => CounterKind::Trader,
            },
            nation: trader.owner,
            selected: false,
        });
    }
    for unit in world.units() {
        let kind = match unit.kind {
            UnitKind::Tank => MarkerKind::Tank,
            UnitKind::Warship => MarkerKind::Warship,
        };
        let mut marker = Marker::new(unit.position, kind, unit.owner);
        marker.health = Some((unit.health / UNIT_HEALTH).clamp(0., 1.));
        marker.heading = unit.heading;
        marker.unit = unit.id;
        marker.selected = selection == Selection::Unit(unit.id);
        // A patrol's wanderings are drawn only when it is picked out.
        if (marker.selected || unit.owner == PLAYER && !unit.patrol) && unit.moving() {
            let mut points = vec![unit.position];
            points.extend(&unit.path);
            overlay.paths.push(PathLine {
                points,
                nation: unit.owner,
            });
        }
        if let Some((at, tick)) = unit.last_shot
            && world.tick().saturating_sub(tick) < FIRING_TICKS
        {
            marker.firing = true;
            marker.heading = (at[1] - unit.position[1]).atan2(at[0] - unit.position[0]);
            overlay.shots.push(Shot {
                from: unit.position,
                to: at,
            });
        }
        overlay.markers.push(marker);
    }

    // Times in the renderer's seconds. While paused everything holds still.
    let speed = session.clock.speed.max(1) as f32;
    let second = TICKS_PER_SECOND as f32 * speed;
    let tick = world.tick() as f32 + t;
    for strike in world.strikes() {
        let warhead = match strike.kind {
            StrikeKind::Missile => Warhead::Missile,
            StrikeKind::Nuke => Warhead::Nuke,
            StrikeKind::Mirv => continue,
        };
        overlay.arcs.push(Arc {
            from: strike.origin,
            to: strike.target,
            launched: now - (tick - strike.launched as f32).max(0.) / second,
            flight: (strike.arrives - strike.launched) as f32 / second,
            warhead,
        });
    }
    for blast in &session.blasts {
        let (radius, warhead) = match blast.kind {
            StrikeKind::Missile => (MISSILE_RADIUS, Warhead::Missile),
            _ => (NUKE_RADIUS, Warhead::Nuke),
        };
        overlay.explosions.push(Explosion {
            at: cell_position(world, blast.cell),
            started: now - (tick - blast.tick as f32).max(0.) / second,
            radius: radius as f32,
            warhead,
        });
    }
    for i in &session.intercepts {
        overlay.bursts.push(Burst {
            from: i.from,
            at: i.at,
            started: now - (tick - i.tick as f32).max(0.) / second,
        });
    }
    for c in &session.carriers {
        overlay.mirvs.push(Mirv {
            from: c.from,
            to: c.to,
            launched: now - (tick - c.launched as f32).max(0.) / second,
            flight: (c.arrives - c.launched) as f32 / second,
            warheads: c
                .warheads
                .iter()
                .map(|&(at, lands)| Submunition {
                    at,
                    delay: lands.saturating_sub(c.arrives) as f32 / second,
                })
                .collect(),
            radius: WARHEAD_RADIUS as f32,
        });
    }
    stand_back(world, &mut overlay.markers);
    overlay
}

impl Session {
    /// The grids, with everything that changed since [`Session::seen`].
    pub fn territory(&self) -> TerritoryView<'_> {
        TerritoryView {
            owner: self.world.owner(),
            waste: &self.waste,
            changed: &self.changed,
            contested: &self.contested,
        }
    }

    /// The renderer has taken the changes.
    pub fn seen(&mut self) {
        self.changed.clear();
    }

    /// Pick the cells along every front that should flicker this tick.
    pub fn find_contested(&mut self) {
        self.contested.clear();
        let world = &self.world;
        let owner = world.owner();
        let (width, cells) = (world.map().width as usize, owner.len());
        let turn = world.tick() as u32 / 3;
        let fronts = world
            .attacks()
            .iter()
            .filter_map(|a| match a.target {
                Target::Nation(t) => Some((a.attacker, t)),
                Target::Waste => None,
            })
            .chain(
                world
                    .landings()
                    .iter()
                    .filter_map(|l| Some((l.nation, l.target?))),
            );
        for (attacker, defender) in fronts {
            for &cell in world.border_cells(defender) {
                if self.contested.len() >= CONTESTED_LIMIT {
                    return;
                }
                let i = cell as usize;
                let pressed = (!i.is_multiple_of(width) && owner[i - 1] == attacker)
                    || (i % width + 1 < width && owner[i + 1] == attacker)
                    || (i >= width && owner[i - width] == attacker)
                    || (i + width < cells && owner[i + width] == attacker);
                if pressed && (cell.wrapping_mul(0x9E37_79B1) >> 16).wrapping_add(turn) % 4 == 0 {
                    self.contested.push(cell);
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::game::Difficulty;
    use salient_sim::{
        Command,
        map::{MapConfig, Setting},
    };

    fn session() -> Session {
        Session::new(
            &MapConfig {
                width: 320,
                height: 200,
                seed: 11,
                setting: Setting::Taiga,
                nations: 4,
            },
            Difficulty::Normal,
        )
    }

    #[test]
    fn spawn_poles_follow_the_choice_before_the_match() {
        let mut s = session();
        let other = s.world.spawn_holder(1);
        s.order(Command::PickSpawn(1)).unwrap();
        assert_eq!(s.world.spawn_holder(1), PLAYER);
        assert_ne!(other, PLAYER);
        let o = overlay(&s, Selection::None, 0.);
        let mine: Vec<_> = o.markers.iter().filter(|m| m.selected).collect();
        assert_eq!(mine.len(), 1);
        let [x, y] = s.world.map().spawns[1];
        assert_eq!(mine[0].pos, [x as f32 + 0.5, y as f32 + 0.5]);
        assert!(!s.territory().changed.is_empty());
        s.seen();
        assert!(s.territory().changed.is_empty());
    }

    #[test]
    fn a_match_runs_records_and_reaches_the_renderer() {
        let mut s = session();
        s.order(Command::Begin).unwrap();
        for _ in 0..400 {
            s.step();
        }
        assert!(s.world.tick() >= 400);
        let view = s.territory();
        assert_eq!(view.owner.len(), 320 * 200);
        assert!(view.changed.len() > 100);
        let recorder = s.recorder.as_ref().unwrap();
        assert!(recorder.frames() >= 39);
        let mut playback = crate::game::replay::Playback::new(recorder);
        playback.seek(recorder, recorder.frames());
        assert_eq!(playback.owner, s.world.owner());
        assert!(s.history.len() > 5);
        assert!(
            !overlay(&s, Selection::None, 0.).markers.is_empty(),
            "the opponents build"
        );
    }

    #[test]
    fn the_lever_shows_an_order_before_the_tick_carries_it_out() {
        let mut s = session();
        s.order(Command::Begin).unwrap();
        s.order(Command::SetCommitment(20)).unwrap();
        s.order(Command::SetCommitment(80)).unwrap();
        assert_eq!(s.commitment(), 80);
        s.step();
        assert_eq!(s.world.nation(PLAYER).unwrap().commitment, 80);
        assert!(s.order(Command::SetCommitment(0)).is_err());
    }
}
