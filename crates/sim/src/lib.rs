//! Salient's game simulation: pure, deterministic Rust with no GPU, window or
//! engine dependencies.
//!
//! A match is a [`World`]. Players and AI act on it only through [`Command`]s
//! given to [`World::step`]; everything else is a read-only query.

pub mod ai;
pub mod balance;
pub mod command;
pub mod event;
pub mod map;
pub mod rng;
pub mod state;
mod systems;

pub use command::{Command, Refusal, check};
pub use event::Event;
pub use state::{
    Attack, Bonuses, Landing, MAX_NATIONS, MatchConfig, Nation, NationId, Neighbour, Phase, Stats,
    Target, Waste, World,
};
pub use systems::boats::Boat;
pub use systems::buildings::{Building, BuildingId, BuildingKind, PriceCut};
pub use systems::diplomacy::Relation;
pub use systems::pockets::{Pocket, SeizeEstimate, Seizure};
pub use systems::queries::{
    ClusterPreview, CollapseLimit, FrontReport, Gain, Modifier, OutpostStats, PopulationBreakdown,
    UnitOffer, UnitReport, UnitStatus, Verdict,
};
pub use systems::strikes::{FlakArea, Strike, StrikeKind, StrikeQuote};
pub use systems::trade::{Trader, TraderKind};
pub use systems::units::{Unit, UnitKind};

#[cfg(test)]
mod tests;
