//! What happened during a step, for the interface, sound and AI.

use crate::state::{NationId, Target};
use crate::systems::buildings::{BuildingId, BuildingKind};
use crate::systems::strikes::StrikeKind;
use crate::systems::units::UnitKind;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Event {
    MatchStarted,
    /// An attack order was accepted.
    WarStarted {
        attacker: NationId,
        defender: NationId,
    },
    /// Nothing was captured for long enough; the order is gone.
    /// An order to seize a pocket is over: taken, held again, or out of reach.
    SeizeEnded {
        attacker: NationId,
        target: NationId,
        cell: u32,
        /// Cells it took.
        cells: u32,
    },
    AttackSettled {
        attacker: NationId,
        target: Target,
    },
    /// The attacker withdrew the order.
    AttackCancelled {
        attacker: NationId,
        target: Target,
    },
    /// Nothing is left to take: no shared border, no waste or no enemy.
    AttackEnded {
        attacker: NationId,
        target: Target,
    },
    /// Troops came ashore; `against` is the owner of the shore, if any.
    Landed {
        nation: NationId,
        cell: u32,
        against: Option<NationId>,
    },
    /// A beachhead stopped advancing; its troops now only hold it.
    BeachheadSettled {
        nation: NationId,
        target: NationId,
    },
    AllianceBroken {
        by: NationId,
        other: NationId,
    },
    AllianceOffered {
        from: NationId,
        to: NationId,
    },
    AllianceRejected {
        by: NationId,
        from: NationId,
    },
    AllianceFormed {
        a: NationId,
        b: NationId,
    },
    AllianceRenewed {
        a: NationId,
        b: NationId,
    },
    /// `by` gave notice; the alliance ends at tick `ends`.
    AllianceLeaving {
        by: NationId,
        other: NationId,
        ends: u64,
    },
    /// Ran out, or the notice period is over.
    AllianceEnded {
        a: NationId,
        b: NationId,
    },
    EmbargoChanged {
        by: NationId,
        against: NationId,
        on: bool,
    },
    /// A nation under attack has nothing left in its committed pool: its land
    /// is falling with token resistance.
    PoolExhausted {
        nation: NationId,
    },
    /// `lost` cells went in the last few seconds, the latest to `to`.
    LosingLand {
        nation: NationId,
        to: NationId,
        lost: u32,
    },
    BuildingStarted {
        id: BuildingId,
        nation: NationId,
        kind: BuildingKind,
    },
    BuildingFinished {
        id: BuildingId,
        nation: NationId,
        level: u32,
    },
    BuildingCaptured {
        id: BuildingId,
        from: NationId,
        to: NationId,
        /// Gold looted from a bank.
        loot: f64,
    },
    BuildingDestroyed {
        id: BuildingId,
        owner: NationId,
        kind: BuildingKind,
        cell: u32,
    },
    ClusterFormed {
        nation: NationId,
        kind: BuildingKind,
    },
    /// `against` owns the shore it is bound for.
    BoatLaunched {
        id: u32,
        nation: NationId,
        target: u32,
        against: Option<NationId>,
    },
    BoatRecalled {
        id: u32,
        nation: NationId,
    },
    BoatArrived {
        id: u32,
        nation: NationId,
        cell: u32,
    },
    /// Home again, troops back in the pool.
    BoatReturned {
        id: u32,
        nation: NationId,
    },
    BoatLost {
        id: u32,
        nation: NationId,
    },
    /// A trade ship or caravan arrived; both ends were paid about `gold`.
    TradeArrived {
        from: NationId,
        to: NationId,
        gold: f64,
        cell: u32,
    },
    TraderSunk {
        owner: NationId,
        by: NationId,
    },
    UnitBought {
        id: u32,
        nation: NationId,
        kind: UnitKind,
    },
    UnitDestroyed {
        id: u32,
        owner: NationId,
        kind: UnitKind,
    },
    /// Announced to everyone; `against` is the warning to the target.
    StrikeLaunched {
        id: u32,
        kind: StrikeKind,
        by: NationId,
        cell: u32,
        against: Option<NationId>,
        /// Tick it lands (for a MIRV, splits).
        arrives: u64,
    },
    MirvSplit {
        id: u32,
        by: NationId,
        against: NationId,
        warheads: u32,
    },
    StrikeLanded {
        id: u32,
        kind: StrikeKind,
        by: NationId,
        cell: u32,
        /// Land cells laid waste.
        cells: u32,
        troops_killed: f32,
    },
    /// A Flak Tower of `owner` burst the strike of `by` in the air.
    StrikeIntercepted {
        by: NationId,
        owner: NationId,
        kind: StrikeKind,
        position: [f32; 2],
        tower: BuildingId,
    },
    /// Every neighbour of `nation` is now land of `by`.
    Surrounded {
        nation: NationId,
        by: NationId,
    },
    NationEliminated {
        nation: NationId,
        by: Option<NationId>,
        /// Gold taken by the conqueror.
        gold: f64,
    },
    /// A nation reached [`crate::balance::LEADER_ALERT_PERCENT`] of the land.
    LeaderAlert {
        nation: NationId,
    },
    Victory {
        nation: NationId,
    },
}
