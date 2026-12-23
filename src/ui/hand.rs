//! Picking up and sending our pieces: what lies under the pointer, which
//! units are in hand, the numbers they carry and what an order would do
//! (design section 17).

use super::{
    Action,
    canvas::{Hit, Rect},
};
use crate::{
    camera::GameCamera,
    game::{PLAYER, Session, adapter, adapter::Selection},
    render::Heightfield,
};
use salient_sim::{Building, BuildingKind, Command, NationId, Unit, UnitKind, World, check};

/// How near the pointer our own unit answers, in interface units, and another
/// nation's. A model stands a little above its foot.
const OURS: f32 = 28.;
const THEIRS: f32 = 18.;
const LIFT: f32 = 14.;
/// Units this much farther than the nearest still count as one pile.
const PILE: f32 = 16.;
/// Zoom past which the renderer leaves quiet pieces out.
const FAR: f32 = 0.55;
/// Where the units of a group stand about the place they are sent, in cells.
const SPREAD: [[i32; 2]; 9] = [
    [0, 0],
    [4, 0],
    [-4, 0],
    [0, 4],
    [0, -4],
    [3, 3],
    [-3, -3],
    [3, -3],
    [-3, 3],
];

/// What the player is carrying about the table.
#[derive(Default)]
pub struct Hand {
    /// Units picked up together, the leader among them; empty for one.
    group: Vec<u32>,
    /// The unit being dragged.
    pub drag: Option<u32>,
    /// Orders that go out with the one being asked about.
    pub held: Vec<Command>,
    /// The number each of our units carries for as long as it lives.
    numbers: Vec<(u32, UnitKind, u32)>,
}

impl Hand {
    /// Number new units of ours and forget the fallen.
    pub fn muster(&mut self, world: &World) {
        let ours = world.units().iter().filter(|u| u.owner == PLAYER);
        self.enrol(ours.map(|u| (u.id, u.kind)));
    }

    /// Those listed keep their numbers; newcomers take the lowest free.
    fn enrol(&mut self, serving: impl Iterator<Item = (u32, UnitKind)> + Clone) {
        self.numbers.retain(|n| serving.clone().any(|u| u.0 == n.0));
        for (id, kind) in serving {
            if self.numbers.iter().any(|n| n.0 == id) {
                continue;
            }
            let free = (1..)
                .find(|&i| !self.numbers.iter().any(|n| (n.1, n.2) == (kind, i)))
                .unwrap_or(1);
            self.numbers.push((id, kind, free));
        }
    }

    pub fn number(&self, id: u32) -> u32 {
        self.numbers.iter().find(|n| n.0 == id).map_or(0, |n| n.2)
    }

    /// "TANK 2".
    pub fn name(&self, unit: &Unit) -> String {
        let kind = match unit.kind {
            UnitKind::Tank => "TANK",
            UnitKind::Warship => "SHIP",
        };
        format!("{kind} {}", self.number(unit.id))
    }

    /// Our units in roster order: tanks first, each by number.
    pub fn roster(&self) -> Vec<u32> {
        let mut all = self.numbers.clone();
        all.sort_by_key(|n| (n.1 == UnitKind::Warship, n.2));
        all.into_iter().map(|n| n.0).collect()
    }

    /// Our tanks in roster order.
    pub fn tanks(&self) -> Vec<u32> {
        let mut all = self.numbers.clone();
        all.retain(|n| n.1 == UnitKind::Tank);
        all.sort_by_key(|n| n.2);
        all.into_iter().map(|n| n.0).collect()
    }

    /// Our units in hand, the leader first.
    pub fn picked(&self, world: &World, selection: Selection) -> Vec<u32> {
        let ours = |id| world.unit(id).is_some_and(|u| u.owner == PLAYER);
        let Selection::Unit(leader) = selection else {
            return Vec::new();
        };
        if !ours(leader) {
            return Vec::new();
        }
        let mut picked = vec![leader];
        if self.group.contains(&leader) {
            picked.extend(
                self.group
                    .iter()
                    .copied()
                    .filter(|&id| id != leader && ours(id)),
            );
        }
        picked
    }

    /// Pick up these units, the first leading.
    pub fn take(&mut self, ids: &[u32]) -> Selection {
        self.group = if ids.len() > 1 {
            ids.to_vec()
        } else {
            Vec::new()
        };
        ids.first()
            .map_or(Selection::None, |&id| Selection::Unit(id))
    }

    /// Forget the fallen, and a group whose leader has been put down.
    pub fn tidy(&mut self, world: &World, selection: Selection) {
        self.group
            .retain(|&id| world.unit(id).is_some_and(|u| u.owner == PLAYER));
        if !matches!(selection, Selection::Unit(id) if self.group.contains(&id)) {
            self.group.clear();
        }
        if self.drag.is_some_and(|id| world.unit(id).is_none()) {
            self.drag = None;
        }
    }
}

/// Another nation's piece an order is aimed at.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Foe {
    pub nation: NationId,
    pub what: &'static str,
    pub at: [f32; 2],
    /// The unit to be followed, when it is one.
    pub unit: Option<u32>,
}

/// Where an order given at the pointer would go.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Target {
    pub cell: u32,
    pub foe: Option<Foe>,
}

/// The table as the pointer sees it. Points are in interface units.
pub struct Sight<'a> {
    pub session: &'a Session,
    pub camera: &'a GameCamera,
    pub heights: &'a Heightfield,
    pub spots: &'a [(u32, [f32; 2])],
    pub scale: f32,
    /// The screen's size.
    pub size: [f32; 2],
}

impl Sight<'_> {
    pub fn cell(&self, at: [f32; 2]) -> Option<u32> {
        let uv = [at[0] / self.size[0], at[1] / self.size[1]];
        let [x, y] = self.camera.pick(uv, self.heights)?;
        Some(y * self.session.world.map().width + x)
    }

    /// Where a map position falls on screen.
    pub fn screen(&self, at: [f32; 2]) -> Option<[f32; 2]> {
        let map = self.session.world.map();
        let x = at[0] - map.width as f32 * 0.5;
        let z = at[1] - map.height as f32 * 0.5;
        let [px, py] = self.camera.project([x, self.heights.at_world(x, z), z])?;
        Some([px / self.scale, py / self.scale])
    }

    /// Where a unit's model stands.
    pub fn spot(&self, unit: &Unit) -> [f32; 2] {
        self.spots
            .iter()
            .find(|s| s.0 == unit.id)
            .map_or(unit.position, |s| s.1)
    }

    /// Where another nation's unit is drawn, if it is.
    fn seen(&self, unit: &Unit) -> Option<[f32; 2]> {
        self.spots.iter().find(|s| s.0 == unit.id).map(|s| s.1)
    }

    /// Whether another nation's building has a sign to point at. From the
    /// whole map only the defences and guns of an enemy are drawn.
    fn signed(&self, b: &Building) -> bool {
        let world = &self.session.world;
        let armed = matches!(
            b.kind,
            BuildingKind::Outpost | BuildingKind::FlakTower | BuildingKind::Silo
        );
        b.owner == PLAYER
            || self.camera.zoom_level() <= FAR
            || armed && world.at_war(PLAYER, b.owner)
    }

    /// How far `at` is from a piece standing at map position `cell`, if
    /// within `reach`: anywhere from its foot up to `lift` above counts.
    fn near(&self, at: [f32; 2], cell: [f32; 2], lift: f32, reach: f32) -> Option<f32> {
        let [x, y] = self.screen(cell)?;
        let dy = at[1] - at[1].clamp(y - lift, y);
        let d = (at[0] - x).hypot(dy);
        (d < reach).then_some(d)
    }

    /// Whether the pointer is on this unit of ours.
    pub fn on_unit(&self, at: [f32; 2], id: u32) -> bool {
        self.session
            .world
            .unit(id)
            .is_some_and(|u| self.near(at, self.spot(u), LIFT, OURS).is_some())
    }

    /// Our units under the pointer, nearest first.
    pub fn own_units(&self, at: [f32; 2]) -> Vec<(f32, u32)> {
        let mut found: Vec<(f32, u32)> = self
            .session
            .world
            .units()
            .iter()
            .filter(|u| u.owner == PLAYER)
            .filter_map(|u| Some((self.near(at, self.spot(u), LIFT, OURS)?, u.id)))
            .collect();
        found.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)));
        found
    }

    /// A building or boat: its own ground first, and the sign above it only
    /// close in, where every sign is shown.
    fn thing(&self, at: [f32; 2], ground: Option<[f32; 2]>, pos: [f32; 2]) -> Option<f32> {
        let lift = if self.camera.zoom_level() < 0.45 {
            34.
        } else {
            0.
        };
        let sign = self.near(at, pos, lift, 18.);
        match ground.map(|g| (g[0] - pos[0]).hypot(g[1] - pos[1])) {
            Some(d) if d <= 2.5 => Some(sign.map_or(d, |s| s.min(d))),
            _ => sign,
        }
    }

    /// Buildings and boats under the pointer that are ours, or are not.
    fn things(&self, at: [f32; 2], ours: bool) -> Vec<(f32, Selection)> {
        let world = &self.session.world;
        let ground = self.cell(at).map(|c| adapter::cell_position(world, c));
        let boats = world
            .boats()
            .iter()
            .filter(|b| (b.owner == PLAYER) == ours)
            .filter_map(|b| Some((self.thing(at, ground, b.position)?, Selection::Boat(b.id))));
        let buildings = world
            .buildings()
            .iter()
            .filter(|b| (b.owner == PLAYER) == ours && self.signed(b))
            .filter_map(|b| {
                let pos = adapter::cell_position(world, b.cell);
                Some((self.thing(at, ground, pos)?, Selection::Building(b.id)))
            });
        let mut found: Vec<_> = boats.chain(buildings).collect();
        found.sort_by(|a, b| a.0.total_cmp(&b.0));
        found
    }

    /// What a left click at `at` picks out: our units, then our other pieces,
    /// then anyone's. Clicking a pile again goes on to the next of ours.
    pub fn piece(&self, at: [f32; 2], current: Selection) -> Option<Selection> {
        let units = self.own_units(at);
        let close = units.first().map_or(f32::MAX, |u| u.0 + PILE);
        let mut pile: Vec<u32> = units.iter().filter(|u| u.0 <= close).map(|u| u.1).collect();
        pile.sort_unstable();
        let mut ours: Vec<Selection> = pile.into_iter().map(Selection::Unit).collect();
        ours.extend(self.things(at, true).into_iter().map(|t| t.1));
        if let Some(i) = ours.iter().position(|&s| s == current) {
            return Some(ours[(i + 1) % ours.len()]);
        }
        if let Some(&(_, id)) = units.first() {
            return Some(Selection::Unit(id));
        }
        if let Some(&first) = ours.first() {
            return Some(first);
        }
        let their_unit = self
            .session
            .world
            .units()
            .iter()
            .filter(|u| u.owner != PLAYER)
            .filter_map(|u| Some((self.near(at, self.seen(u)?, LIFT, THEIRS)?, u.id)))
            .min_by(|a, b| a.0.total_cmp(&b.0));
        their_unit
            .map(|u| Selection::Unit(u.1))
            .or_else(|| self.things(at, false).first().map(|t| t.1))
    }

    /// Where `unit` would be sent by an order given at `at`: onto the enemy
    /// piece there if one is near, else the ground itself.
    pub fn target(&self, at: [f32; 2], unit: u32) -> Option<Target> {
        let world = &self.session.world;
        let kind = world.unit(unit)?.kind;
        let foe = |n: NationId| n != PLAYER && !world.allied(PLAYER, n);
        let width = world.map().width;
        let cell_of = |p: [f32; 2]| p[1] as u32 * width + p[0] as u32;
        let tank = kind == UnitKind::Tank;
        let units = world
            .units()
            .iter()
            .filter(|u| u.kind == kind && foe(u.owner))
            .filter_map(|u| {
                let d = self.near(at, self.seen(u)?, LIFT, OURS)?;
                let aimed = Foe {
                    nation: u.owner,
                    what: if tank { "tank" } else { "warship" },
                    at: u.position,
                    unit: Some(u.id),
                };
                Some((d, cell_of(u.position), aimed))
            })
            .min_by(|a, b| a.0.total_cmp(&b.0));
        let ground = self.cell(at).map(|c| adapter::cell_position(world, c));
        let found = units.or_else(|| {
            if tank {
                world
                    .buildings()
                    .iter()
                    .filter(|b| foe(b.owner) && self.signed(b))
                    .filter_map(|b| {
                        let pos = adapter::cell_position(world, b.cell);
                        let aimed = Foe {
                            nation: b.owner,
                            what: b.kind.name(),
                            at: pos,
                            unit: None,
                        };
                        Some((self.thing(at, ground, pos)?, b.cell, aimed))
                    })
                    .min_by(|a, b| a.0.total_cmp(&b.0))
            } else {
                world
                    .boats()
                    .iter()
                    .filter(|b| foe(b.owner))
                    .filter_map(|b| {
                        let aimed = Foe {
                            nation: b.owner,
                            what: "expedition",
                            at: b.position,
                            unit: None,
                        };
                        let d = self.thing(at, ground, b.position)?;
                        Some((d, cell_of(b.position), aimed))
                    })
                    .min_by(|a, b| a.0.total_cmp(&b.0))
            }
        });
        Some(match found {
            Some((_, cell, foe)) => Target {
                cell,
                foe: Some(foe),
            },
            None => Target {
                cell: self.cell(at)?,
                foe: None,
            },
        })
    }
}

/// The orders sending `ids` after the unit aimed at, or else to the target's
/// cell, spread out a little about it, leaving out those that cannot go. An
/// error says why none can.
pub fn orders(world: &World, ids: &[u32], target: Target) -> Result<Vec<Command>, String> {
    let cell = target.cell;
    let prey = target.foe.and_then(|f| f.unit);
    let width = world.map().width as i32;
    let height = world.map().height as i32;
    let (x, y) = (cell as i32 % width, cell as i32 / width);
    let holder = world.owner().get(cell as usize).copied();
    let mut spots = SPREAD.iter();
    let mut out = Vec::new();
    let mut why = None;
    for &id in ids {
        let direct = match prey {
            Some(target) => Command::ChaseUnit { id, target },
            None => Command::MoveUnit { id, cell },
        };
        if let Err(e) = check(world, PLAYER, &direct) {
            why.get_or_insert_with(|| e.to_string());
            continue;
        }
        if prey.is_some() {
            out.push(direct);
            continue;
        }
        // A place of its own, on the same nation's ground: spreading out must
        // never start a second war.
        let own = spots.by_ref().find_map(|&[dx, dy]| {
            let (x, y) = (x + dx, y + dy);
            if !(0..width).contains(&x) || !(0..height).contains(&y) {
                return None;
            }
            let at = (y * width + x) as u32;
            let command = Command::MoveUnit { id, cell: at };
            (world.owner().get(at as usize).copied() == holder
                && check(world, PLAYER, &command).is_ok())
            .then_some(command)
        });
        out.push(own.unwrap_or(direct));
    }
    match why {
        Some(why) if out.is_empty() => Err(why),
        _ => Ok(out),
    }
}

/// Whether `at` is on the map rather than on a panel or a control. Name
/// plates lie on the map and count as map.
pub fn open_map(hits: &[Hit], blockers: &[Rect], at: [f32; 2]) -> bool {
    let panel = |r: &Rect| blockers.iter().any(|b| b.contains(r.centre()));
    !blockers.iter().any(|b| b.contains(at))
        && hits
            .iter()
            .all(|h| !h.rect.contains(at) || is_plate(h) && !panel(&h.rect))
}

/// A nation's name plate; the ledger's row for our own file is on a panel.
pub fn is_plate(h: &Hit) -> bool {
    matches!(h.action, Action::Select(Selection::Nation(..)))
}

/// What the pointer over the map promises.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Pointer {
    #[default]
    Arrow,
    /// A click picks this up.
    Select,
    /// An order can be given here.
    Send,
    /// Nothing in hand can go here.
    Barred,
    /// A unit is being dragged.
    Carry,
}

/// The nation this order to a unit would start a war with, so as to ask first.
/// Following a unit can also lead into a third nation's land.
pub fn war_with(world: &World, command: &Command, prey_cell: u32) -> Option<NationId> {
    match *command {
        Command::MoveUnit { id, cell } => world.would_start_war(PLAYER, id, cell),
        Command::ChaseUnit { id, target } => world
            .would_chase_start_war(PLAYER, target)
            .or_else(|| world.would_start_war(PLAYER, id, prey_cell)),
        _ => None,
    }
}

/// Short words for what sending the units in hand to `target` would do, and
/// whether it is hostile. An error says why it cannot be done.
pub fn describe(session: &Session, ids: &[u32], target: Target) -> Result<(String, bool), String> {
    let world = &session.world;
    let commands = orders(world, ids, target)?;
    let gone = || "There is no such unit.".to_string();
    let first = commands.first().ok_or_else(gone)?;
    let (id, cell) = match *first {
        Command::MoveUnit { id, cell } => (id, cell),
        Command::ChaseUnit { id, .. } => (id, target.cell),
        _ => return Err(gone()),
    };
    let unit = world.unit(id).ok_or_else(gone)?;
    let name = |n| world.nation(n).map_or("?", |n| n.name);
    let war = war_with(world, first, cell);
    let many = if commands.len() > 1 {
        format!("{} units: ", commands.len())
    } else {
        String::new()
    };
    let (words, hostile) = if let Some(foe) = target.foe {
        let what = foe.what.to_lowercase();
        let whose = name(foe.nation);
        if foe.unit.is_some() {
            let starts = war.map_or(String::new(), |them| {
                format!(": this starts a war with {}", name(them))
            });
            (format!("Chase {whose}'s {what}{starts}"), true)
        } else if war.is_some() {
            (format!("Attack {whose}'s {what}: this starts a war"), true)
        } else if world.hostile(PLAYER, foe.nation) {
            (format!("Attack {whose}'s {what}"), true)
        } else {
            (
                format!("Move up to {whose}'s {what}: we are at peace"),
                false,
            )
        }
    } else if unit.kind == UnitKind::Warship {
        ("Station here".into(), false)
    } else if let Some(them) = war {
        (
            format!("Attack: this starts a war with {}", name(them)),
            true,
        )
    } else {
        match world.owner()[cell as usize] {
            PLAYER => ("Guard here".into(), false),
            0 => ("Move here".into(), false),
            them if world.allied(PLAYER, them) => (format!("Visit our ally {}", name(them)), false),
            them => (format!("Spearhead into {}", name(them)), true),
        }
    };
    Ok((format!("{many}{words}"), hostile))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_number_stays_with_its_unit_for_life() {
        let mut hand = Hand::default();
        let tank = |id| (id, UnitKind::Tank);
        hand.enrol([tank(4), tank(7), (9, UnitKind::Warship)].into_iter());
        assert_eq!([4, 7, 9].map(|id| hand.number(id)), [1, 2, 1]);
        // The first tank falls: the second is still the second.
        hand.enrol([tank(7), (9, UnitKind::Warship)].into_iter());
        assert_eq!(hand.number(7), 2);
        // A new one takes the number left free, after it in no one's way.
        hand.enrol([tank(7), tank(12), tank(13)].into_iter());
        assert_eq!([7, 12, 13].map(|id| hand.number(id)), [2, 1, 3]);
        assert_eq!(hand.roster(), [12, 7, 13]);
    }
}
