//! The rules, one system per file, and the order they run in each tick.

pub(crate) mod boats;
pub(crate) mod buildings;
pub(crate) mod combat;
pub(crate) mod diplomacy;
pub(crate) mod economy;
pub(crate) mod landing;
pub(crate) mod pockets;
pub(crate) mod queries;
pub(crate) mod strikes;
pub(crate) mod territory;
pub(crate) mod trade;
pub(crate) mod units;
pub(crate) mod victory;
pub(crate) mod water;

use crate::balance;
use crate::command::{Command, check};
use crate::event::Event;
use crate::map::Map;
use crate::rng::Rng;
use crate::state::{
    Attack, Bonuses, MAX_NATIONS, MatchConfig, Nation, NationId, Phase, Target, Waste, World,
};

impl World {
    /// A match in its spawn-choice phase: one nation per map spawn (at most
    /// 60), nation `i + 1` on `map.spawns[i]`.
    pub fn new(map: Map, config: MatchConfig) -> Self {
        let count = map.spawns.len().min(MAX_NATIONS);
        let rng = Rng::new(config.seed);
        let names = names::shuffled(&mut rng.fork(1));
        let nations = (0..count)
            .map(|i| Nation {
                id: i as NationId + 1,
                name: names[i],
                alive: true,
                spawn: i,
                troops: config.start_troops,
                gold: config.start_gold,
                commitment: balance::DEFAULT_COMMITMENT,
                land: 0,
                peak_land: 0,
                pocket_bled: 0.0,
                baseline: None,
                centre: [map.spawns[i][0] as f32, map.spawns[i][1] as f32],
                bonuses: Bonuses::default(),
                traitor_until: 0,
                betrayals: 0,
                weariness: 0.0,
                struck: 0,
                exhausted: false,
                losing: false,
                land_history: [0; balance::LOSS_WINDOW],
                last_fight: 0,
                last_taker: 0,
                alerted: false,
                surrounded_by: None,
                trade_rate: 0.0,
            })
            .collect();
        let grid = territory::Grid::new(&map, &mut rng.fork(2));
        let water = water::Water::new(&map);
        let land = water::Water::land(&map);
        let waste_until = vec![0; map.terrain.len()];
        let work = territory::Workspace::new(&map);
        let size = map.terrain.len();
        let mut world = Self {
            scanner: territory::Scanner::new(&map),
            map,
            rng: rng.fork(3),
            grid,
            nations,
            attacks: Vec::new(),
            landings: Vec::new(),
            next_landing: 0,
            relations: vec![Default::default(); diplomacy::PAIRS],
            buildings: Vec::new(),
            next_building: 0,
            dirty: 0,
            boats: Vec::new(),
            next_boat: 0,
            water,
            searched: 0,
            land,
            traders: Vec::new(),
            next_trader: 0,
            routes: Default::default(),
            units: Vec::new(),
            next_unit: 0,
            strikes: Vec::new(),
            next_strike: 0,
            fading: Default::default(),
            waste_until,
            events: Vec::new(),
            tick: 0,
            phase: Phase::Spawning,
            paces: Vec::new(),
            fallen: Vec::new(),
            homeland_hold: config.homeland_hold,
            work,
            pockets: pockets::Pockets::new(size),
            seizures: Vec::new(),
        };
        world.grid.begin_changes();
        for id in 1..=count as NationId {
            territory::claim_spawn(&mut world, id);
        }
        world
    }

    /// Ends the spawn choice and starts the clock.
    pub fn begin(&mut self) {
        if self.phase == Phase::Spawning {
            self.phase = Phase::Running;
            // Starting ground given up for another does not count as lost.
            for n in &mut self.nations {
                n.peak_land = n.land;
            }
            self.events.push(Event::MatchStarted);
        }
    }

    /// Applies the commands (ignoring refused ones), then advances one tick if
    /// the match is running.
    pub fn step(&mut self, commands: &[(NationId, Command)]) {
        self.events.clear();
        self.grid.begin_changes();
        self.searched = 0;
        for &(nation, command) in commands {
            if check(self, nation, &command).is_ok() {
                self.apply(nation, command);
            }
        }
        if self.phase != Phase::Running {
            return;
        }
        self.tick += 1;
        diplomacy::update(self);
        boats::update(self);
        trade::update(self);
        units::update(self);
        strikes::update(self);
        territory::expand(self);
        combat::resolve(self);
        landing::update(self);
        pockets::update(self);
        territory::scan(self);
        buildings::update(self);
        economy::update(self);
        victory::update(self);
    }

    /// Turns cells into wasteland (or back into free land with [`Waste::None`]).
    /// Strikes use this; water is skipped. The cells lose their owner, and the
    /// change is reported until the next step.
    pub fn lay_waste(&mut self, cells: &[u32], waste: Waste) {
        for &cell in cells {
            let i = cell as usize;
            if i < self.map.terrain.len() && !self.map.terrain[i].is_water() {
                let owner = if waste == Waste::None {
                    self.grid.owner[i]
                } else {
                    0
                };
                territory::set_cell(self, i, owner, waste);
                self.schedule_fade(cell, waste);
            }
        }
        buildings::refresh(self);
    }

    fn apply(&mut self, id: NationId, command: Command) {
        let index = usize::from(id) - 1;
        match command {
            Command::PickSpawn(spawn) => territory::pick_spawn(self, id, spawn),
            Command::Begin => self.begin(),
            Command::SetCommitment(percent) => self.nations[index].commitment = percent,
            Command::Attack { target } => {
                if self.allied(id, target) {
                    diplomacy::betray(self, id, target);
                }
                self.open_attack(id, Target::Nation(target));
                self.events.push(Event::WarStarted {
                    attacker: id,
                    defender: target,
                });
                combat::engage(self, id);
                combat::engage(self, target);
            }
            Command::ClearWaste => {
                self.open_attack(id, Target::Waste);
                combat::engage(self, id);
            }
            Command::Seize { cell } => pockets::seize(self, id, cell),
            Command::CancelAttack { target } => {
                self.seizures
                    .retain(|s| s.attacker != id || s.target != target);
                self.cancel(id, Target::Nation(target));
            }
            Command::CancelClearWaste => self.cancel(id, Target::Waste),
            Command::Build { kind, cell } => buildings::build(self, id, kind, cell),
            Command::Upgrade { id } => buildings::upgrade(self, id),
            Command::Demolish { id } => {
                buildings::remove(self, id);
                buildings::refresh(self);
            }
            Command::OfferAlliance { to } => diplomacy::offer(self, id, to),
            Command::AcceptAlliance { from } => diplomacy::accept(self, id, from),
            Command::RejectAlliance { from } => diplomacy::reject(self, id, from),
            Command::LeaveAlliance { with } => diplomacy::leave(self, id, with),
            Command::Embargo { target } => diplomacy::set_embargo(self, id, target, true),
            Command::LiftEmbargo { target } => diplomacy::set_embargo(self, id, target, false),
            Command::LaunchBoat { cell, percent } => boats::launch(self, id, cell, percent),
            Command::RecallBoat { id } => boats::recall(self, id),
            Command::BuyUnit { kind, at } => units::buy(self, id, kind, at),
            Command::MoveUnit { id, cell } => units::order(self, id, cell),
            Command::ChaseUnit { id, target } => units::chase(self, id, target),
            Command::Strike { kind, cell } => strikes::launch(self, id, kind, cell),
        }
    }

    fn open_attack(&mut self, attacker: NationId, target: Target) {
        self.attacks.push(Attack {
            attacker,
            target,
            started: self.tick,
            last_capture: self.tick,
            attacker_strength: 0.0,
            defender_strength: 0.0,
            border: 0,
            captured: 0,
            rate: 0.0,
            momentum: 0.0,
            pace_cap: 0.0,
            demand: 0.0,
            attacker_losses: 0.0,
            defender_losses: 0.0,
        });
    }

    fn cancel(&mut self, attacker: NationId, target: Target) {
        self.attacks
            .retain(|a| !(a.attacker == attacker && a.target == target));
        self.events
            .push(Event::AttackCancelled { attacker, target });
    }
}

mod names {
    use crate::rng::Rng;
    use crate::state::MAX_NATIONS;

    const NAMES: [&str; MAX_NATIONS] = [
        "Aldmark",
        "Brevia",
        "Castellan",
        "Dornholt",
        "Esmora",
        "Fenwick",
        "Galdria",
        "Hesperin",
        "Istvale",
        "Jorund",
        "Kestrel",
        "Lumaria",
        "Morcant",
        "Nerith",
        "Ostrava Reach",
        "Pellam",
        "Quorra",
        "Rhovan",
        "Selvane",
        "Tarsis",
        "Umbrel",
        "Valdemar",
        "Wessmark",
        "Xanthe",
        "Yelland",
        "Zerava",
        "Ambrosk",
        "Belcourt",
        "Corvane",
        "Drusk",
        "Elberon",
        "Fjellund",
        "Gorsemoor",
        "Halvard",
        "Ilmara",
        "Jessop",
        "Kalvenia",
        "Lorrach",
        "Meridia",
        "Novakar",
        "Orlen",
        "Praxis",
        "Quillon",
        "Ravensgard",
        "Sorrel",
        "Thornby",
        "Ulvik",
        "Vantria",
        "Wyverne",
        "Ysolde",
        "Zandor",
        "Arkenfel",
        "Brisa",
        "Cindral",
        "Dunmere",
        "Evrault",
        "Farrowdale",
        "Grisholm",
        "Hollin",
        "Ivrea",
    ];

    pub(super) fn shuffled(rng: &mut Rng) -> [&'static str; MAX_NATIONS] {
        let mut names = NAMES;
        for i in (1..names.len()).rev() {
            names.swap(i, rng.range(0, i as u32 + 1) as usize);
        }
        names
    }
}
