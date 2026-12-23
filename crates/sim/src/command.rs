//! The only way players and AI act on the world.

use std::fmt;

use crate::state::{NationId, Phase, Target, World};
use crate::systems::buildings::{BuildingId, BuildingKind};
use crate::systems::diplomacy::check_offer;
use crate::systems::strikes::StrikeKind;
use crate::systems::units::UnitKind;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Command {
    /// Before the match: move to spawn `map.spawns[index]`, swapping with
    /// whoever holds it.
    PickSpawn(usize),
    /// End the spawn choice and start the clock.
    Begin,
    /// Share of troops, 1 to 100 percent, willing to be lost in war.
    SetCommitment(u8),
    Attack {
        target: NationId,
    },
    CancelAttack {
        target: NationId,
    },
    /// Take the pocket holding `cell`, and only that: an act of war that
    /// opens no front.
    Seize {
        cell: u32,
    },
    /// Open a front against adjacent wasteland.
    ClearWaste,
    CancelClearWaste,
    Build {
        kind: BuildingKind,
        cell: u32,
    },
    Upgrade {
        id: BuildingId,
    },
    Demolish {
        id: BuildingId,
    },
    /// Also renews, in the last minute of an alliance.
    OfferAlliance {
        to: NationId,
    },
    AcceptAlliance {
        from: NationId,
    },
    RejectAlliance {
        from: NationId,
    },
    LeaveAlliance {
        with: NationId,
    },
    Embargo {
        target: NationId,
    },
    LiftEmbargo {
        target: NationId,
    },
    /// Send `percent` of the committed pool (default
    /// [`crate::balance::BOAT_LOAD_PERCENT`]) to the shore cell.
    LaunchBoat {
        cell: u32,
        percent: Option<u8>,
    },
    RecallBoat {
        id: u32,
    },
    /// Buy a tank at an outpost, or a warship at a port, that is in a cluster.
    BuyUnit {
        kind: UnitKind,
        at: BuildingId,
    },
    /// Send a tank or warship to a cell.
    MoveUnit {
        id: u32,
        cell: u32,
    },
    /// Follow another nation's unit of the same kind and fire on it: an act
    /// of war.
    ChaseUnit {
        id: u32,
        target: u32,
    },
    /// Fire on a cell. A MIRV takes the whole nation that holds it.
    Strike {
        kind: StrikeKind,
        cell: u32,
    },
}

/// Why a command cannot be carried out. `Display` gives player-readable text.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Refusal {
    NoSuchNation,
    Eliminated,
    MatchNotStarted,
    MatchStarted,
    MatchOver,
    NoSuchSpawn,
    BadCommitment,
    NoSuchTarget,
    OwnNation,
    TargetEliminated,
    NoSharedBorder,
    /// The ground is held, or too large to fall by itself.
    NotAPocket,
    PocketOutOfReach,
    AlreadyAttacking,
    NotAttacking,
    NoAdjacentWaste,
    AlreadyClearing,
    NotClearing,
    CannotLandThere,
    OnWater,
    OnWaste,
    NotYourLand,
    TooClose,
    NotOnCoast,
    NotEnoughGold,
    NoSuchBuilding,
    NotYourBuilding,
    StillBuilding,
    NotUpgradable,
    AlreadyOffered,
    AlreadyAllied,
    NoOffer,
    NotAllied,
    AlreadyLeaving,
    AlreadyEmbargoed,
    NotEmbargoed,
    NoPort,
    NotAShore,
    ShoreUnreachable,
    AllBoatsAtSea,
    TooFewTroops,
    OwnShore,
    NoSuchBoat,
    AlreadyReturning,
    WrongBuilding,
    NoCluster,
    UnitLimit,
    NoSuchUnit,
    NotReachable,
    TooFarFromCoast,
    NoSilo,
    SilosReloading,
    OutOfRange,
    NoTarget,
    PortTooSmall,
}

impl fmt::Display for Refusal {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::NoSuchNation => "There is no such nation.",
            Self::Eliminated => "Your nation has been eliminated.",
            Self::MatchNotStarted => "The match has not started yet.",
            Self::MatchStarted => "The match has already started.",
            Self::MatchOver => "The match is over.",
            Self::NoSuchSpawn => "There is no such starting position.",
            Self::BadCommitment => "Commitment must be between 1% and 100%.",
            Self::NoSuchTarget => "There is no such nation to attack.",
            Self::OwnNation => "You cannot attack your own nation.",
            Self::TargetEliminated => "That nation has already been eliminated.",
            Self::NoSharedBorder => "You share no land border with that nation.",
            Self::AlreadyAttacking => "You are already attacking that nation.",
            Self::NotAttacking => "You are not attacking that nation.",
            Self::NoAdjacentWaste => "No wasteland borders your territory.",
            Self::AlreadyClearing => "You are already clearing wasteland.",
            Self::NotClearing => "You are not clearing wasteland.",
            Self::CannotLandThere => "Troops cannot land there.",
            Self::OnWater => "You cannot build on water.",
            Self::OnWaste => "The wasteland must be cleared first.",
            Self::NotYourLand => "You can only build on your own land.",
            Self::TooClose => "Too close to another building.",
            Self::NotOnCoast => "A port needs a sea or river within two cells.",
            Self::NotEnoughGold => "You cannot afford that yet.",
            Self::NoSuchBuilding => "There is no such building.",
            Self::NotYourBuilding => "That building is not yours.",
            Self::StillBuilding => "Work there is still under way.",
            Self::NotUpgradable => "That building cannot be upgraded.",
            Self::AlreadyOffered => "Your offer is still waiting for an answer.",
            Self::AlreadyAllied => "You are already allies.",
            Self::NoOffer => "That nation has made you no offer.",
            Self::NotAllied => "You are not allied with that nation.",
            Self::AlreadyLeaving => "Notice has already been given.",
            Self::AlreadyEmbargoed => "You already ban trade with that nation.",
            Self::NotEmbargoed => "You do not ban trade with that nation.",
            Self::NoPort => "You need a finished port to send boats.",
            Self::NotAShore => "Boats can only land on a shore.",
            Self::ShoreUnreachable => "No port of yours can reach that shore by water.",
            Self::AllBoatsAtSea => "All your boats are at sea.",
            Self::TooFewTroops => "Too few troops to fill a boat.",
            Self::OwnShore => "That shore is already yours.",
            Self::NoSuchBoat => "You have no such boat.",
            Self::AlreadyReturning => "That boat is already on its way home.",
            Self::WrongBuilding => "Tanks come from outposts, warships from ports.",
            Self::NoCluster => "That needs three of those buildings close together.",
            Self::UnitLimit => "You already have as many as you may.",
            Self::NoSuchUnit => "You have no such unit.",
            Self::NotReachable => "It cannot get there from where it is.",
            Self::TooFarFromCoast => "Warships stay within sight of a coast.",
            Self::NoSilo => "You need a finished silo.",
            Self::SilosReloading => "Every silo in range is still reloading.",
            Self::OutOfRange => "No silo reaches that far.",
            Self::NoTarget => "There is nothing there to strike.",
            Self::NotAPocket => "That ground is held: it is no pocket.",
            Self::PocketOutOfReach => "The pocket does not touch your land.",
            Self::PortTooSmall => "Warships need a level 2 port, or three ports together.",
        })
    }
}

impl std::error::Error for Refusal {}

/// Whether `nation` may give `command` now. [`World::step`] uses the same test
/// and ignores what it refuses.
pub fn check(world: &World, nation: NationId, command: &Command) -> Result<(), Refusal> {
    let actor = world.nation(nation).ok_or(Refusal::NoSuchNation)?;
    let phase = world.phase();
    if matches!(phase, Phase::Finished { .. }) {
        return Err(Refusal::MatchOver);
    }
    if !actor.alive {
        return Err(Refusal::Eliminated);
    }
    let running = || match phase {
        Phase::Running => Ok(()),
        _ => Err(Refusal::MatchNotStarted),
    };
    let choosing = || match phase {
        Phase::Spawning => Ok(()),
        _ => Err(Refusal::MatchStarted),
    };
    let other_nation = |other: NationId| {
        let n = world.nation(other).ok_or(Refusal::NoSuchTarget)?;
        if other == nation {
            Err(Refusal::OwnNation)
        } else if !n.alive {
            Err(Refusal::TargetEliminated)
        } else {
            Ok(())
        }
    };
    let own_building = |id: BuildingId| {
        let b = world.building(id).ok_or(Refusal::NoSuchBuilding)?;
        if b.owner == nation {
            Ok(b)
        } else {
            Err(Refusal::NotYourBuilding)
        }
    };
    let afford = |cost: f64| {
        if actor.gold >= cost {
            Ok(())
        } else {
            Err(Refusal::NotEnoughGold)
        }
    };
    match *command {
        Command::PickSpawn(index) => {
            choosing()?;
            if index >= world.nations().len() {
                return Err(Refusal::NoSuchSpawn);
            }
        }
        Command::Begin => choosing()?,
        Command::SetCommitment(percent) => {
            if !(1..=100).contains(&percent) {
                return Err(Refusal::BadCommitment);
            }
        }
        Command::Attack { target } => {
            running()?;
            let other = world.nation(target).ok_or(Refusal::NoSuchTarget)?;
            if target == nation {
                return Err(Refusal::OwnNation);
            }
            if !other.alive {
                return Err(Refusal::TargetEliminated);
            }
            if world.is_attacking(nation, Target::Nation(target)) {
                return Err(Refusal::AlreadyAttacking);
            }
            if world.border_length(nation, target) == 0 && !world.grid.craters_of(nation, target) {
                return Err(Refusal::NoSharedBorder);
            }
        }
        Command::CancelAttack { target } => {
            running()?;
            let seizing = |s: &crate::Seizure| s.attacker == nation && s.target == target;
            if !world.is_attacking(nation, Target::Nation(target))
                && !world.seizures().iter().any(seizing)
            {
                return Err(Refusal::NotAttacking);
            }
        }
        Command::Seize { cell } => {
            running()?;
            world.check_seize(nation, cell)?;
        }
        Command::ClearWaste => {
            running()?;
            if world.is_attacking(nation, Target::Waste) {
                return Err(Refusal::AlreadyClearing);
            }
            if world.waste_border(nation) == 0 {
                return Err(Refusal::NoAdjacentWaste);
            }
        }
        Command::CancelClearWaste => {
            running()?;
            if !world.is_attacking(nation, Target::Waste) {
                return Err(Refusal::NotClearing);
            }
        }
        Command::Build { kind, cell } => {
            running()?;
            world.check_site(nation, kind, cell)?;
            afford(world.build_cost(nation, kind))?;
        }
        Command::Upgrade { id } => {
            running()?;
            if own_building(id)?.ready_at.is_some() {
                return Err(Refusal::StillBuilding);
            }
            afford(world.upgrade_cost(id).ok_or(Refusal::NotUpgradable)?)?;
        }
        Command::Demolish { id } => {
            running()?;
            own_building(id)?;
        }
        Command::OfferAlliance { to } => {
            running()?;
            other_nation(to)?;
            check_offer(world, nation, to)?;
        }
        Command::AcceptAlliance { from } | Command::RejectAlliance { from } => {
            running()?;
            other_nation(from)?;
            if world
                .relation(nation, from)
                .offer
                .is_none_or(|o| o.0 != from)
            {
                return Err(Refusal::NoOffer);
            }
        }
        Command::LeaveAlliance { with } => {
            running()?;
            other_nation(with)?;
            let relation = world.relation(nation, with);
            if !relation.allied() {
                return Err(Refusal::NotAllied);
            }
            if relation.leaving.is_some() {
                return Err(Refusal::AlreadyLeaving);
            }
        }
        Command::Embargo { target } => {
            running()?;
            other_nation(target)?;
            if world.relation(nation, target).embargo_by(nation, target) {
                return Err(Refusal::AlreadyEmbargoed);
            }
        }
        Command::LiftEmbargo { target } => {
            running()?;
            other_nation(target)?;
            if !world.relation(nation, target).embargo_by(nation, target) {
                return Err(Refusal::NotEmbargoed);
            }
        }
        Command::LaunchBoat { cell, percent } => {
            running()?;
            world.check_launch(nation, cell, percent)?;
        }
        Command::RecallBoat { id } => {
            running()?;
            let boat = world.boat(id).filter(|b| b.owner == nation);
            if boat.ok_or(Refusal::NoSuchBoat)?.returning {
                return Err(Refusal::AlreadyReturning);
            }
        }
        Command::BuyUnit { kind, at } => {
            running()?;
            world.check_buy(nation, kind, at)?;
            afford(kind.price())?;
        }
        Command::MoveUnit { id, cell } => {
            running()?;
            world.check_move(nation, id, cell)?;
        }
        Command::ChaseUnit { id, target } => {
            running()?;
            world.check_chase(nation, id, target)?;
        }
        Command::Strike { kind, cell } => {
            running()?;
            world.check_strike(nation, kind, cell)?;
            afford(world.strike_price(nation, kind))?;
        }
    }
    Ok(())
}

impl World {
    /// The ally `command` would turn on, so the interface can ask first.
    pub fn would_betray(&self, nation: NationId, command: &Command) -> Option<NationId> {
        let victim = match *command {
            Command::Strike { kind, cell } => {
                return self.strike_quote(nation, kind, Some(cell)).betrays;
            }
            Command::Attack { target } => target,
            Command::LaunchBoat { cell, .. } | Command::Seize { cell } => {
                *self.owner().get(cell as usize)?
            }
            _ => return None,
        };
        self.allied(nation, victim).then_some(victim)
    }
}
