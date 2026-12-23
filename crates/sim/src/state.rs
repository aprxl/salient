//! The world, its nations and the read-only queries on them.

use std::cmp::Reverse;
use std::collections::{BTreeMap, BinaryHeap};
use std::sync::Arc;

use crate::balance;
use crate::event::Event;
use crate::map::Map;
use crate::rng::Rng;
use crate::systems::boats::Boat;
use crate::systems::buildings::Building;
use crate::systems::diplomacy::Relation;
use crate::systems::pockets::{Pockets, Seizure};
use crate::systems::strikes::Strike;
use crate::systems::territory::{Grid, Scanner, WASTE_CONTACT, Workspace};
use crate::systems::trade::Trader;
use crate::systems::units::Unit;
use crate::systems::water::Water;

/// 0 is nobody, 1..=60 are nations.
pub type NationId = u8;

/// The most nations a match can hold.
pub const MAX_NATIONS: usize = 60;

#[repr(u8)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Waste {
    #[default]
    None,
    Wasteland,
    Nuclear,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Phase {
    /// Nations hold their starting discs; spawns may still be swapped.
    Spawning,
    Running,
    Finished {
        winner: NationId,
    },
}

/// What a front is opened against.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Target {
    Nation(NationId),
    Waste,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MatchConfig {
    pub seed: u64,
    pub start_gold: f64,
    pub start_troops: f32,
    /// How many times slower and dearer a nation's homeland, around its
    /// starting place, is to take; 1 for none. The main knob for how long
    /// nations last.
    pub homeland_hold: f32,
}

impl Default for MatchConfig {
    fn default() -> Self {
        Self {
            seed: 0,
            start_gold: balance::START_GOLD,
            start_troops: balance::START_TROOPS,
            homeland_hold: balance::HOMELAND_HOLD,
        }
    }
}

/// Additions from buildings (and later traitor status and the like) to the
/// land-based values of design section 3. All zero without buildings.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Bonuses {
    pub population: f32,
    /// Added to the minimum availability of 0.5.
    pub availability: f32,
    /// Share of the replenishment rate added, so 0.5 is half as fast again.
    pub replenish: f32,
    /// Gold per second.
    pub income: f64,
    pub storage: f64,
}

/// A nation. Outside the simulation it is only ever seen by shared reference.
#[derive(Clone, Debug)]
pub struct Nation {
    pub id: NationId,
    pub name: &'static str,
    pub alive: bool,
    /// Index into `map.spawns`.
    pub spawn: usize,
    pub troops: f32,
    pub gold: f64,
    /// Percent, 1 to 100.
    pub commitment: u8,
    /// Owned cells.
    pub land: u32,
    /// The most cells it has owned since the match began.
    pub(crate) peak_land: u32,
    /// Cells lost on pocket terms that it has not yet rallied from.
    pub(crate) pocket_bled: f32,
    /// Troop count when the current war began; `None` at peace.
    pub baseline: Option<f32>,
    /// Where to put the label, in cell coordinates. Inside the largest
    /// territory, refreshed every few seconds.
    pub centre: [f32; 2],
    pub bonuses: Bonuses,
    /// Tick until which it is branded a traitor.
    pub traitor_until: u64,
    /// Alliances it has broken by attacking.
    pub betrayals: u16,
    /// 0 to 1: how much recent war slows recovery once it is over.
    pub weariness: f32,
    /// Strikes that have hit this nation.
    pub(crate) struck: u32,
    pub(crate) exhausted: bool,
    pub(crate) losing: bool,
    /// Land at each of the last few seconds.
    pub(crate) land_history: [u32; balance::LOSS_WINDOW],
    pub(crate) last_fight: u64,
    pub(crate) last_taker: NationId,
    pub(crate) alerted: bool,
    pub(crate) surrounded_by: Option<NationId>,
    /// Smoothed gold per second from trade.
    pub(crate) trade_rate: f64,
}

impl Nation {
    pub fn population(&self) -> f32 {
        let land = self.land as f32;
        balance::BASE_POPULATION
            // Each further cell of a great empire counts for a little less.
            + land * balance::POPULATION_PER_CELL / (1.0 + land / balance::LAND_POPULATION_KNEE)
            + self.bonuses.population
    }

    pub fn availability(&self) -> f32 {
        (balance::MIN_AVAILABILITY + self.bonuses.availability)
            .clamp(balance::MIN_AVAILABILITY, 1.0)
    }

    pub fn max_troops(&self) -> f32 {
        self.population() * self.availability()
    }

    pub fn storage(&self) -> f64 {
        balance::BASE_STORAGE
            + f64::from(self.land) * balance::STORAGE_PER_CELL
            + self.bonuses.storage
    }

    /// Gold per second lately earned by trade, on top of [`Self::income`].
    pub fn trade_income(&self) -> f64 {
        self.trade_rate
    }

    /// Gold per second.
    pub fn income(&self) -> f64 {
        if !self.alive {
            return 0.0;
        }
        balance::BASE_INCOME + f64::from(self.land) * balance::INCOME_PER_CELL + self.bonuses.income
    }

    /// Troops that fighting cannot take.
    pub fn reserve(&self) -> f32 {
        let kept = 1.0 - f32::from(self.commitment) / 100.0;
        kept * self.baseline.unwrap_or(self.troops)
    }

    /// Troops available to fight with.
    pub fn committed(&self) -> f32 {
        (self.troops - self.reserve()).max(0.0)
    }

    /// War losses, which also leave the nation weary.
    pub(crate) fn bleed(&mut self, troops: f32) {
        let before = self.troops;
        self.lose(troops);
        let share = (before - self.troops) / self.max_troops().max(1.0);
        self.weariness = (self.weariness + share * balance::WEARINESS_PER_LOSS).min(1.0);
    }

    /// Fighting losses come from the committed pool only.
    pub(crate) fn lose(&mut self, troops: f32) {
        let lost = troops.min(self.committed());
        self.troops -= lost;
    }
}

/// The odds one nation's war on another may run at, kept through cancelled
/// orders until the two have been at peace for a while.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Pace {
    pub attacker: NationId,
    pub target: NationId,
    pub cap: f32,
    /// The odds last tick, without momentum: what a change is measured from.
    pub odds: f32,
    /// What, when it changes, moves the cap by as much as it moves the odds.
    pub key: [u64; 3],
    pub last_order: u64,
    /// The target's land and its density of troops when the war opened, and
    /// its size against the attacker's (by the most troops each could field).
    pub land: u32,
    pub density: f32,
    pub size: f32,
    /// The target's slider then.
    pub defence: u8,
}

/// What a front cost and took, kept after the defender is gone.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Fallen {
    pub attacker: NationId,
    pub defender: NationId,
    pub attacker_losses: f32,
    pub defender_losses: f32,
    pub captured: u32,
}

/// A live attack order and how it is going.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Attack {
    pub attacker: NationId,
    pub target: Target,
    /// Tick the order was given.
    pub started: u64,
    /// Tick ground was last taken (or `started`).
    pub last_capture: u64,
    /// The attacker's committed troops on this front, bonuses included.
    pub attacker_strength: f32,
    /// The defender's, bonuses included. Zero against waste.
    pub defender_strength: f32,
    /// Cells of the attacker's territory touching the target.
    pub border: u32,
    /// Cells taken since the order was given.
    pub captured: u32,
    /// Smoothed cells taken per second.
    pub rate: f32,
    /// Extra strength, 0 to [`balance::MOMENTUM_MAX`], built by winning.
    pub momentum: f32,
    /// Most the odds count for when setting the pace: those the front opened
    /// at, plus a little. A beaten defender does not speed its own collapse.
    pub pace_cap: f32,
    /// Cells it would have taken last tick with nothing holding it back.
    pub(crate) demand: f32,
    /// Troops each side has lost on this front since the order.
    pub attacker_losses: f32,
    pub defender_losses: f32,
}

/// Troops put ashore from the sea. They are not part of the nation's pool: they
/// attack from, and defend, the ground that grew out of their landing.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Landing {
    pub nation: NationId,
    /// The nation the beachhead is attacking; `None` once it only holds.
    pub target: Option<NationId>,
    pub troops: f32,
    /// Where they came ashore.
    pub cell: u32,
    /// Tick of the landing.
    pub landed: u64,
    /// Tick this force last took or lost ground.
    pub last_action: u64,
    /// Cells still belonging to the beachhead.
    pub cells: u32,
    /// Enemy cells currently facing it.
    pub front: u32,
    pub(crate) serial: u32,
}

/// Everything the interface and AI ask about one nation.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Stats {
    pub id: NationId,
    pub alive: bool,
    pub land: u32,
    /// Share of all land on the map, 0 to 1.
    pub land_share: f32,
    pub troops: f32,
    /// Troops ashore in beachheads, on top of `troops`.
    pub landed: f32,
    /// Troops aboard boats, on top of `troops`.
    pub at_sea: f32,
    pub max_troops: f32,
    pub population: f32,
    pub availability: f32,
    pub gold: f64,
    pub storage: f64,
    /// Gold per second.
    pub income: f64,
    /// Gold per second lately earned by trade, not in `income`.
    pub trade_income: f64,
    pub commitment: u8,
    pub committed: f32,
    pub reserve: f32,
    pub baseline: Option<f32>,
    pub surrounded_by: Option<NationId>,
    pub centre: [f32; 2],
}

/// A nation sharing a land border; `nation` 0 is unclaimed land.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Neighbour {
    pub nation: NationId,
    /// Length of the shared border in cell edges.
    pub border: u32,
}

pub struct World {
    pub(crate) map: Map,
    pub(crate) rng: Rng,
    pub(crate) grid: Grid,
    pub(crate) nations: Vec<Nation>,
    pub(crate) attacks: Vec<Attack>,
    pub(crate) landings: Vec<Landing>,
    pub(crate) next_landing: u32,
    /// Indexed by pair, see the diplomacy system.
    pub(crate) relations: Vec<Relation>,
    pub(crate) buildings: Vec<Building>,
    pub(crate) next_building: u32,
    /// One bit per nation whose building effects are out of date.
    pub(crate) dirty: u64,
    pub(crate) boats: Vec<Boat>,
    pub(crate) next_boat: u32,
    pub(crate) water: Water,
    /// Routes worked out in the current tick.
    pub(crate) searched: u32,
    /// The same graph over dry land.
    pub(crate) land: Water,
    pub(crate) traders: Vec<Trader>,
    pub(crate) next_trader: u32,
    /// Trade routes by (from cell, to cell); terrain never changes.
    pub(crate) routes: BTreeMap<(u32, u32), Arc<[[f32; 2]]>>,
    pub(crate) units: Vec<Unit>,
    pub(crate) next_unit: u32,
    pub(crate) strikes: Vec<Strike>,
    pub(crate) next_strike: u32,
    /// Wasteland waiting to heal, soonest first.
    pub(crate) fading: BinaryHeap<Reverse<(u64, u32)>>,
    pub(crate) waste_until: Vec<u64>,
    pub(crate) events: Vec<Event>,
    pub(crate) tick: u64,
    pub(crate) phase: Phase,
    pub(crate) paces: Vec<Pace>,
    /// The last word on each front that ended with its defender's fall.
    pub(crate) fallen: Vec<Fallen>,
    pub(crate) homeland_hold: f32,
    pub(crate) scanner: Scanner,
    pub(crate) work: Workspace,
    pub(crate) pockets: Pockets,
    pub(crate) seizures: Vec<Seizure>,
}

impl World {
    pub fn map(&self) -> &Map {
        &self.map
    }

    /// Owner of every cell, row-major like the map.
    pub fn owner(&self) -> &[NationId] {
        &self.grid.owner
    }

    /// Waste state of every cell.
    pub fn waste(&self) -> &[Waste] {
        &self.grid.waste
    }

    /// Cells whose owner or waste changed in the last step, without repeats.
    pub fn changed_cells(&self) -> &[u32] {
        &self.grid.changed
    }

    /// What happened in the last step.
    pub fn events(&self) -> &[Event] {
        &self.events
    }

    pub fn tick(&self) -> u64 {
        self.tick
    }

    pub fn phase(&self) -> Phase {
        self.phase
    }

    pub fn winner(&self) -> Option<NationId> {
        match self.phase {
            Phase::Finished { winner } => Some(winner),
            _ => None,
        }
    }

    /// All nations; nation `id` is at index `id - 1`.
    pub fn nations(&self) -> &[Nation] {
        &self.nations
    }

    pub fn nation(&self, id: NationId) -> Option<&Nation> {
        self.nations.get(usize::from(id).checked_sub(1)?)
    }

    pub fn stats(&self, id: NationId) -> Option<Stats> {
        let n = self.nation(id)?;
        Some(Stats {
            id,
            alive: n.alive,
            land: n.land,
            land_share: n.land as f32 / self.map.land_cells.max(1) as f32,
            troops: n.troops,
            landed: self.landed_troops(id),
            at_sea: self.troops_at_sea(id),
            max_troops: n.max_troops(),
            population: n.population(),
            availability: n.availability(),
            gold: n.gold,
            storage: n.storage(),
            income: n.income(),
            trade_income: n.trade_income(),
            commitment: n.commitment,
            committed: n.committed(),
            reserve: n.reserve(),
            baseline: n.baseline,
            surrounded_by: self.surrounded_by(id),
            centre: n.centre,
        })
    }

    /// Nations (and unclaimed land, as 0) touching `id`, in id order.
    pub fn neighbours(&self, id: NationId) -> impl Iterator<Item = Neighbour> + '_ {
        let known = self.nation(id).is_some();
        (0..=self.nations.len() as u8).filter_map(move |other| {
            let border = if known && other != id {
                self.grid.contact(id, other)
            } else {
                0
            };
            (border > 0).then_some(Neighbour {
                nation: other,
                border,
            })
        })
    }

    /// Cell edges between the territory of `a` and that of `b`.
    pub fn border_length(&self, a: NationId, b: NationId) -> u32 {
        if a == b || self.nation(a).is_none() || usize::from(b) > self.nations.len() {
            return 0;
        }
        self.grid.contact(a, b)
    }

    /// Cell edges between `id` and wasteland.
    pub fn waste_border(&self, id: NationId) -> u32 {
        if self.nation(id).is_none() {
            return 0;
        }
        self.grid.contact(id, WASTE_CONTACT)
    }

    /// Landed forces still in the field.
    pub fn landings(&self) -> &[Landing] {
        &self.landings
    }

    /// Troops of `id` ashore in beachheads.
    pub fn landed_troops(&self, id: NationId) -> f32 {
        self.landings
            .iter()
            .filter(|l| l.nation == id)
            .map(|l| l.troops)
            .sum()
    }

    /// Owned cells of `id` on its edge: next to water, the map edge or land it
    /// does not own.
    pub fn border_cells(&self, id: NationId) -> &[u32] {
        match self.nation(id) {
            Some(_) => self.grid.border(id),
            None => &[],
        }
    }

    /// Every live attack order.
    pub fn attacks(&self) -> &[Attack] {
        &self.attacks
    }

    pub fn is_attacking(&self, attacker: NationId, target: Target) -> bool {
        self.attacks
            .iter()
            .any(|a| a.attacker == attacker && a.target == target)
    }

    /// The nation whose land is all that surrounds `id`, if any.
    pub fn surrounded_by(&self, id: NationId) -> Option<NationId> {
        self.nation(id)?;
        self.grid.surrounder(id, self.nations.len())
    }

    /// Whether this cell is cut off from its owner's supply. Supply only
    /// matters while the owner is at war.
    pub fn is_cut_off(&self, cell: usize) -> bool {
        self.grid.cut.get(cell).copied().unwrap_or(false)
            && self
                .nation(self.grid.owner[cell])
                .is_some_and(|n| n.baseline.is_some())
    }

    /// Who starts at `map.spawns[index]` (0 if nobody).
    pub fn spawn_holder(&self, index: usize) -> NationId {
        self.nations
            .iter()
            .find(|n| n.spawn == index)
            .map_or(0, |n| n.id)
    }

    /// A digest of the whole match state, for replay and determinism checks.
    pub fn state_hash(&self) -> u64 {
        fn mix(hash: &mut u64, value: u64) {
            *hash = (*hash ^ value).wrapping_mul(0x0000_0100_0000_01B3);
        }
        let mut hash = 0xCBF2_9CE4_8422_2325;
        for (&owner, &waste) in self.grid.owner.iter().zip(&self.grid.waste) {
            mix(&mut hash, u64::from(owner) | (waste as u64) << 8);
        }
        mix(&mut hash, self.tick);
        mix(&mut hash, self.rng.clone().next_u64());
        for n in &self.nations {
            mix(&mut hash, u64::from(n.troops.to_bits()));
            mix(&mut hash, n.gold.to_bits());
            mix(&mut hash, u64::from(n.land) | u64::from(n.peak_land) << 32);
            mix(&mut hash, u64::from(n.commitment));
            mix(&mut hash, u64::from(n.weariness.to_bits()));
            mix(&mut hash, u64::from(n.baseline.map_or(0, f32::to_bits)));
        }
        for n in &self.nations {
            mix(&mut hash, u64::from(n.pocket_bled.to_bits()));
        }
        for s in &self.seizures {
            mix(&mut hash, u64::from(s.cell) | u64::from(s.attacker) << 32);
            mix(&mut hash, u64::from(s.captured));
        }
        for a in &self.attacks {
            let target = match a.target {
                Target::Nation(id) => u64::from(id),
                Target::Waste => 255,
            };
            mix(&mut hash, u64::from(a.attacker) | target << 8);
            mix(&mut hash, a.last_capture);
            mix(&mut hash, u64::from(a.momentum.to_bits()));
        }
        for p in &self.paces {
            mix(&mut hash, u64::from(p.cap.to_bits()) | p.last_order << 32);
        }
        for b in &self.buildings {
            mix(&mut hash, u64::from(b.cell) | u64::from(b.owner) << 32);
            mix(&mut hash, u64::from(b.level) | (b.kind as u64) << 32);
        }
        for b in &self.boats {
            mix(&mut hash, u64::from(b.troops.to_bits()));
            mix(&mut hash, u64::from(b.position[0].to_bits()));
            mix(&mut hash, u64::from(b.position[1].to_bits()));
        }
        for t in &self.traders {
            mix(&mut hash, u64::from(t.from) | u64::from(t.to) << 32);
            mix(&mut hash, u64::from(t.position[0].to_bits()));
        }
        for u in &self.units {
            mix(&mut hash, u64::from(u.chasing.unwrap_or(0)));
            mix(&mut hash, u64::from(u.health.to_bits()));
            mix(&mut hash, u64::from(u.position[0].to_bits()));
            mix(&mut hash, u64::from(u.position[1].to_bits()));
            mix(
                &mut hash,
                u64::from(u.objective.unwrap_or(0)) | u64::from(u.patrol) << 8,
            );
        }
        for s in &self.strikes {
            mix(&mut hash, u64::from(s.cell) | s.arrives << 32);
        }
        for r in &self.relations {
            if *r != Relation::default() {
                mix(&mut hash, r.allied_until.unwrap_or(0));
                mix(&mut hash, u64::from(r.wars));
            }
        }
        for l in &self.landings {
            mix(&mut hash, u64::from(l.nation) | u64::from(l.cell) << 8);
            mix(&mut hash, u64::from(l.troops.to_bits()));
        }
        hash
    }
}
