//! What everyone can see, gathered once per tick in which anyone thinks.

use crate::balance::{MIN_FRONT_WEIGHT, TICKS_PER_SECOND};
use crate::state::{MAX_NATIONS, NationId, Target, World};
use crate::systems::buildings::BuildingKind;

pub(super) const KINDS: usize = BuildingKind::ALL.len();

/// The position of a kind in [`BuildingKind::ALL`].
pub(super) fn slot(kind: BuildingKind) -> usize {
    BuildingKind::ALL
        .iter()
        .position(|&k| k == kind)
        .unwrap_or(0)
}

#[derive(Clone, Default)]
pub(super) struct Seen {
    pub alive: bool,
    pub land: u32,
    pub troops: f32,
    pub max_troops: f32,
    /// Share of the map's land.
    pub share: f32,
    /// Weight of all its fronts, as the simulation shares a pool between them.
    pub fronts: f32,
    /// Bit `n`: it is attacking nation `n`, by land or from a beachhead.
    pub attacking: u64,
    /// Bit `n`: nation `n` is attacking it.
    pub attacked_by: u64,
    /// Buildings of each kind.
    pub count: [u16; KINDS],
    pub levels: u32,
    pub outposts: u16,
    pub allies: u8,
}

impl Seen {
    pub fn at_war(&self) -> bool {
        self.attacking | self.attacked_by != 0
    }

    pub fn count(&self, kind: BuildingKind) -> u16 {
        self.count[slot(kind)]
    }
}

#[derive(Default)]
pub(super) struct Board {
    /// Indexed by nation id; 0 is empty.
    pub seen: Vec<Seen>,
    pub living: usize,
    /// The nation with the most land.
    pub leader: NationId,
    pub leader_share: f32,
    pub seconds: f32,
}

impl Board {
    pub fn get(&self, id: NationId) -> &Seen {
        &self.seen[usize::from(id)]
    }

    pub fn refresh(&mut self, world: &World) {
        let count = world.nations().len();
        self.seen.clear();
        self.seen.resize(MAX_NATIONS + 1, Seen::default());
        self.seconds = world.tick() as f32 / TICKS_PER_SECOND as f32;
        self.living = 0;
        self.leader = 0;
        self.leader_share = 0.0;
        let land = world.map().land_cells.max(1) as f32;
        for n in world.nations() {
            let s = &mut self.seen[usize::from(n.id)];
            s.alive = n.alive;
            s.land = n.land;
            s.troops = n.troops;
            s.max_troops = n.max_troops();
            s.share = n.land as f32 / land;
            if n.alive {
                self.living += 1;
                if s.share > self.leader_share {
                    self.leader_share = s.share;
                    self.leader = n.id;
                }
            }
        }
        let pair = |seen: &mut Vec<Seen>, a: NationId, t: NationId, edges: u32| {
            let (a, t) = (usize::from(a), usize::from(t));
            let fresh = seen[a].attacking >> t & 1 == 0 && seen[a].attacked_by >> t & 1 == 0;
            seen[a].attacking |= 1 << t;
            seen[t].attacked_by |= 1 << a;
            // Attacks in both directions are one front.
            if fresh {
                seen[a].fronts += edges as f32 + MIN_FRONT_WEIGHT;
                seen[t].fronts += edges as f32 + MIN_FRONT_WEIGHT;
            }
        };
        for attack in world.attacks() {
            match attack.target {
                Target::Nation(t) => {
                    let edges = world.border_length(attack.attacker, t);
                    pair(&mut self.seen, attack.attacker, t, edges);
                }
                Target::Waste => {
                    let edges = world.waste_border(attack.attacker);
                    self.seen[usize::from(attack.attacker)].fronts +=
                        edges as f32 + MIN_FRONT_WEIGHT;
                }
            }
        }
        for landing in world.landings() {
            if let Some(t) = landing.target {
                pair(&mut self.seen, landing.nation, t, landing.front);
            }
        }
        for b in world.buildings() {
            let s = &mut self.seen[usize::from(b.owner)];
            s.count[slot(b.kind)] += 1;
            s.levels += b.level;
            if b.kind == BuildingKind::Outpost && b.active() {
                s.outposts += 1;
            }
        }
        for a in 1..=count as NationId {
            for b in a + 1..=count as NationId {
                if world.allied(a, b) {
                    self.seen[usize::from(a)].allies += 1;
                    self.seen[usize::from(b)].allies += 1;
                }
            }
        }
    }
}
