//! Every tuning constant of the simulation.

use crate::map::Terrain;
use crate::systems::buildings::BuildingKind;

/// Simulation ticks per second at 1x speed.
pub const TICKS_PER_SECOND: u32 = 10;
/// Seconds covered by one tick.
pub const DT: f32 = 1.0 / TICKS_PER_SECOND as f32;

// ---- Start of a match ----

/// Gold each nation starts with.
pub const START_GOLD: f64 = 500.0;
/// Troops each nation starts with.
pub const START_TROOPS: f32 = 1500.0;
/// Radius in cells of the starting disc.
pub const SPAWN_RADIUS: i32 = 6;

// ---- Economy (design section 3) ----

/// Gold per second every living nation earns.
pub const BASE_INCOME: f64 = 4.0;
/// Extra gold per second for each owned cell.
pub const INCOME_PER_CELL: f64 = 0.0012;
/// Gold storage every nation has.
pub const BASE_STORAGE: f64 = 1_200.0;
/// Extra storage for each owned cell.
pub const STORAGE_PER_CELL: f64 = 0.03;
/// Population cap without land or buildings.
pub const BASE_POPULATION: f32 = 5_000.0;
/// Population cap added by each cell.
pub const POPULATION_PER_CELL: f32 = 5.0;
/// Land at which a further cell is worth a quarter of the first.
// Set high enough that conquest still grows an army: at 60,000 two halves of
// a map fielded nearly the same troops however uneven they were, and most
// AI matches on the large map never ended.
pub const LAND_POPULATION_KNEE: f32 = 300_000.0;
/// Share of the population that may be troops, before bases.
pub const MIN_AVAILABILITY: f32 = 0.5;
/// Troops regained per second when nearly empty or full, as a share of the maximum.
pub const REPLENISH_SLOW: f32 = 0.003;
/// Additional share per second at half strength.
pub const REPLENISH_PEAK: f32 = 0.012;
/// Replenishment while at war, relative to peace, so that an invasion leaves a
/// nation exposed for a while.
pub const WAR_REPLENISH: f32 = 0.1;
/// Share of the troops above the maximum that drains away each second.
pub const OVERFLOW_DRAIN: f32 = 0.05;

// ---- Commitment (design section 4) ----

/// Commitment a nation starts with, percent.
pub const DEFAULT_COMMITMENT: u8 = 50;
/// Ticks without fighting after which the baseline is forgotten.
pub const BASELINE_CLEAR_TICKS: u64 = 5 * TICKS_PER_SECOND as u64;

// ---- Expansion into neutral land ----

/// Cells of depth per second a border advances into open plains.
pub const EXPAND_SPEED: f32 = 0.68;
/// Troops spent per neutral cell taken.
pub const EXPAND_COST: f32 = 0.2;

// ---- Ragged capture order ----

/// Weight of a candidate cell by how many of its 8 neighbours the taker holds.
/// Rising steeply fills notches, which keeps tongues connected and ragged
/// rather than dusty.
pub const NEIGHBOUR_WEIGHT: [f32; 9] = [0.05, 0.35, 0.7, 1.0, 1.4, 2.4, 5.0, 10.0, 16.0];
/// Size in cells of the broad surges that make tongues and salients.
pub const SURGE_SCALE: f32 = 30.0;
/// Spacing in cells of the fast channels that fingers of a front follow.
pub const CHANNEL_SCALE: f32 = 20.0;
/// Size in cells of the fine grain of a front.
pub const GRAIN_SCALE: f32 = 8.0;
/// Natural logarithm of the fastest-to-slowest capture rate from noise.
pub const SURGE_CONTRAST: f32 = 5.5;
/// Ticks for the surge field to drift one cell, so salients move along fronts.
pub const SURGE_DRIFT_TICKS: u64 = 12;

// ---- Fronts (design section 5) ----

/// Border cells added to every front when sharing the committed pool, so that
/// short fronts still receive something.
pub const MIN_FRONT_WEIGHT: f32 = 24.0;
/// Strength ratio an attacker must exceed to advance at all.
pub const STALL_RATIO: f32 = 1.14;
/// Ratio above [`STALL_RATIO`] at which the advance reaches half speed.
pub const HALF_SPEED_MARGIN: f32 = 5.0;
/// Cells of depth per second against no resistance.
pub const MAX_ADVANCE: f32 = 6.0;
/// Advances slower than this count as none, so near-equal fights settle.
pub const MIN_ADVANCE: f32 = 0.03;
/// Committed troops per border cell below which an attack cannot move.
pub const MIN_DENSITY: f32 = 1.0;
/// Committed troops per border cell at which an attack moves at full speed.
pub const FULL_DENSITY: f32 = 5.0;
/// Share of the smaller engaged force lost per second by each side when equal
/// and ground is moving. The weaker side loses this times the strength ratio,
/// the stronger this divided by it.
pub const ATTRITION: f32 = 0.007;
/// The same when neither side can advance: a deadlock is expensive.
pub const DEADLOCK_ATTRITION: f32 = 0.012;
/// Largest ratio that counts towards attrition.
pub const ATTRITION_RATIO_CAP: f32 = 3.0;
/// Token troops an attacker loses per cell against no resistance.
pub const CAPTURE_COST_FLAT: f32 = 0.2;
/// Attacker loss per cell per defending troop per defending cell.
pub const CAPTURE_COST_DENSITY: f32 = 0.18;
/// Defender loss per lost cell per troop per cell.
pub const DEFENDER_CELL_LOSS: f32 = 0.2;
/// Ticks without a capture after which a front settles.
pub const SETTLE_TICKS: u64 = 8 * TICKS_PER_SECOND as u64;
/// Attack bonus against a surrounded nation.
pub const SURROUND_BONUS: f32 = 0.8;
/// Defence of cut-off land relative to supplied land.
pub const CUT_OFF_DEFENCE: f32 = 0.5;
/// Cut-off pieces smaller than this fall at once to an enemy at war.
pub const POCKET_CELLS: usize = 200;

// ---- Pockets (design section 17): land has to be held to be defended ----

/// The largest a pocket may be, as a share of its owner's land; also the share
/// a nation can lose on pocket terms before it has to rally.
pub const POCKET_SHARE: f32 = 0.1;
/// A patch new to being a pocket must be this much under the limit, so that
/// one does not flicker in and out.
pub const POCKET_ENTER: f32 = 0.9;
/// Ticks in which a nation rallies from nothing left to lose to its full share.
pub const POCKET_RALLY_TICKS: u64 = 300 * TICKS_PER_SECOND as u64;
/// Ticks ground lately lost still counts to the size of the patch beside it.
pub const POCKET_MEMORY_TICKS: u64 = 90 * TICKS_PER_SECOND as u64;
/// Cells around a building other than an outpost that it holds.
pub const HELD_RADIUS: u32 = 14;
/// Cells of depth per second a pocket is taken at, on open ground.
pub const POCKET_SPEED: f32 = 4.0;
/// Troops a cell of pocket costs its taker.
pub const POCKET_COST: f32 = 0.5;
/// Fewest ticks between two looks over the map for pockets.
pub const POCKET_LOOK_TICKS: u64 = 10;
/// Cells of reach marked, and cells walked, in one tick.
pub const POCKET_STAMP_BUDGET: usize = 60_000;
pub const POCKET_WALK_BUDGET: usize = 30_000;

// ---- Chasing ----

/// Ticks between two looks at where a chased unit has got to.
pub const CHASE_TICKS: u64 = TICKS_PER_SECOND as u64;
/// Share of its range a chaser closes to before it halts.
pub const CHASE_STAND: f32 = 0.9;
/// Land ratio above which the smaller nation gets a comeback bonus.
pub const COMEBACK_FROM: f32 = 2.0;
/// Land ratio at which that bonus is largest.
pub const COMEBACK_FULL: f32 = 4.0;
/// Largest comeback defence bonus.
pub const COMEBACK_BONUS: f32 = 0.2;

// ---- Landings from the sea ----

/// Landed troops per cell of the first foothold.
pub const FOOTHOLD_TROOPS_PER_CELL: f32 = 25.0;
/// Smallest and largest first foothold, in cells.
pub const FOOTHOLD_CELLS: (usize, usize) = (20, 160);
/// Ticks a fresh beachhead is spared the cut-off penalty and pocket collapse.
pub const SUPPLY_GRACE_TICKS: u64 = 60 * TICKS_PER_SECOND as u64;
/// Quiet ticks after which a landed force goes home to the nation's pool.
pub const GARRISON_TICKS: u64 = 90 * TICKS_PER_SECOND as u64;
/// Ticks before a force that has linked up with the main territory may disband.
pub const LINK_UP_TICKS: u64 = 5 * TICKS_PER_SECOND as u64;
/// Most that a garrison multiplies the time and cost of taking its ground.
pub const GARRISON_HOLD_CAP: f32 = 4.0;

// ---- Warnings ----

/// A defender's pool counts as exhausted below this share of its troops...
pub const EXHAUSTED_BELOW: f32 = 0.03;
/// ...and the warning can be raised again above this share.
pub const EXHAUSTED_REARM: f32 = 0.15;
/// Seconds over which land loss is measured.
pub const LOSS_WINDOW: usize = 10;
/// Share of its land lost within the window that raises the alarm.
pub const LOSING_FAST: f32 = 0.08;
/// Fewest cells lost within the window that raise the alarm.
pub const LOSING_FAST_CELLS: u32 = 150;
/// Share below which the alarm can be raised again.
pub const LOSING_REARM: f32 = 0.02;

// ---- Buildings (design section 6) ----

/// Least distance in cells between any two buildings.
pub const BUILDING_SPACING: u32 = 5;
/// A port needs navigable water within this many cells.
pub const PORT_REACH: i32 = 2;
/// Smallest body of water a port can use.
pub const NAVIGABLE_CELLS: u32 = 60;
/// Distance within which three of a kind form a cluster.
pub const CLUSTER_RADIUS: u32 = 18;
/// Cluster bonus to the main effect.
pub const CLUSTER_BONUS: f32 = 0.5;
/// The next level of a kind costs the first price times `1 + this * n`, where
/// n counts every level of the kind the nation already has, so that stacking
/// one thing pays less and less, whether by building more or upgrading.
pub const COST_GROWTH: f64 = 0.35;
/// A nation smaller than its own peak, or than the average living nation,
/// never builds for less than this share of the price.
pub const PRICE_CUT_FLOOR: f32 = 0.5;
/// The cut for being smaller than average starts this long into the match...
pub const SMALL_CUT_FROM_TICKS: u64 = 60 * TICKS_PER_SECOND as u64;
/// ...and is whole this much later.
pub const SMALL_CUT_FADE_TICKS: u64 = 30 * TICKS_PER_SECOND as u64;
/// An upgrade costs this much of what a new building would.
pub const UPGRADE_COST: f64 = 0.8;
/// Chance a level 1 building survives capture.
pub const CAPTURE_SURVIVES: f32 = 0.5;
/// Share of the loser's gold taken per level of a captured bank...
pub const BANK_LOOT: f64 = 0.2;
/// ...up to this share.
pub const BANK_LOOT_CAP: f64 = 0.6;
/// Gold per second per factory level.
pub const FACTORY_INCOME: f64 = 4.0;
/// Gold per second per market level.
pub const MARKET_INCOME: f64 = 2.0;
/// Gold per second per port level, before trade.
pub const PORT_INCOME: f64 = 1.5;
/// Storage per bank level.
pub const BANK_STORAGE: f64 = 3_000.0;
/// Population per city level.
pub const CITY_POPULATION: f32 = 10_000.0;
/// Availability added by each base.
pub const BASE_AVAILABILITY: f32 = 0.08;
/// Replenishment added per base level.
pub const BASE_REPLENISH: f32 = 0.15;
/// Replenishment added per hospital level.
pub const HOSPITAL_REPLENISH: f32 = 0.25;
/// Most that buildings can add to the replenishment rate.
pub const REPLENISH_CAP: f32 = 1.0;
/// Gold per second added by any exploration building.
pub const EXPLORATION_INCOME: f64 = 0.4;
/// Storage added by any exploration building.
pub const EXPLORATION_STORAGE: f64 = 60.0;
/// Population added by any populational building.
pub const POPULATIONAL_POPULATION: f32 = 1_000.0;
/// Availability added by any populational building.
pub const POPULATIONAL_AVAILABILITY: f32 = 0.005;
/// Replenishment added by any populational building.
pub const POPULATIONAL_REPLENISH: f32 = 0.02;
// Outposts have three levels (design section 17); each table is by level.
/// Radius in cells an outpost defends.
pub const OUTPOST_RADIUS: [u32; 3] = [16, 18, 20];
/// The entry of an outpost table for a building of `level`.
fn outpost_step(level: u32) -> usize {
    level.clamp(1, 3) as usize - 1
}
pub fn outpost_radius(level: u32) -> u32 {
    OUTPOST_RADIUS[outpost_step(level)]
}
pub fn outpost_odds(level: u32) -> f32 {
    OUTPOST_ODDS[outpost_step(level)]
}
pub fn outpost_hold(level: u32) -> f32 {
    OUTPOST_HOLD[outpost_step(level)]
}
pub fn outpost_hits(level: u32) -> u8 {
    OUTPOST_HITS[outpost_step(level)]
}
pub fn outpost_gun_damage(level: u32) -> f32 {
    OUTPOST_GUN_DAMAGE[outpost_step(level)]
}
/// How much slower and dearer ground near an outpost is to take.
pub const OUTPOST_HOLD: [f32; 3] = [2.0, 2.5, 3.0];

/// How many times the base price the next level costs after `n` of them.
pub fn price_factor(n: u32) -> f64 {
    1.0 + COST_GROWTH * f64::from(n)
}

/// Gold price of the first building of a kind.
pub fn building_cost(kind: BuildingKind) -> f64 {
    match kind {
        BuildingKind::Market => 150.0,
        BuildingKind::Factory => 250.0,
        BuildingKind::Port => 400.0,
        BuildingKind::City => 350.0,
        BuildingKind::Base => 400.0,
        BuildingKind::Hospital => 350.0,
        BuildingKind::Bank => 300.0,
        BuildingKind::Outpost => 250.0,
        BuildingKind::Silo => 2_500.0,
        BuildingKind::FlakTower => 1_500.0,
    }
}

/// Seconds to build or upgrade.
pub fn build_seconds(kind: BuildingKind) -> u64 {
    match kind {
        BuildingKind::Market => 5,
        BuildingKind::Factory | BuildingKind::Base | BuildingKind::Hospital => 8,
        BuildingKind::Port | BuildingKind::City => 10,
        BuildingKind::Bank | BuildingKind::Outpost => 6,
        BuildingKind::Silo => 25,
        BuildingKind::FlakTower => 12,
    }
}

// ---- Flak Tower (design section 15) ----

/// Cells a tower watches over, at every level.
pub const FLAK_RADIUS: u32 = 24;
/// Chance of stopping a missile, by level.
pub const FLAK_MISSILE: [f32; 3] = [0.75, 0.9, 1.0];
/// Chance of stopping a nuke, by level.
pub const FLAK_NUKE: [f32; 3] = [0.0, 0.25, 0.75];
/// Ticks before it would land that a stopped strike bursts.
pub const FLAK_LEAD_TICKS: u64 = 5;

// ---- Diplomacy (design section 8) ----

/// Ticks an alliance lasts.
pub const ALLIANCE_TICKS: u64 = 300 * TICKS_PER_SECOND as u64;
/// Ticks before expiry from which it may be renewed.
pub const RENEW_WINDOW_TICKS: u64 = 60 * TICKS_PER_SECOND as u64;
/// Ticks an offer waits for an answer.
pub const OFFER_TICKS: u64 = 30 * TICKS_PER_SECOND as u64;
/// Ticks of notice before leaving takes effect.
pub const NOTICE_TICKS: u64 = 30 * TICKS_PER_SECOND as u64;
/// Ticks an attacker of an ally stays a traitor.
pub const TRAITOR_TICKS: u64 = 90 * TICKS_PER_SECOND as u64;
/// Trade income a traitor keeps.
pub const TRAITOR_TRADE: f64 = 0.5;
/// Quiet ticks after which renewed fighting counts as another war.
pub const NEW_WAR_TICKS: u64 = 30 * TICKS_PER_SECOND as u64;

// ---- Expedition boats (design section 7) ----

/// Cells a boat sails per second.
pub const BOAT_SPEED: f32 = 16.0;
/// Health of a boat, for warships to take away.
pub const BOAT_HEALTH: f32 = 100.0;
/// Percent of the committed pool a boat carries when none is given.
pub const BOAT_LOAD_PERCENT: u8 = 30;
/// Fewest troops worth sending.
pub const BOAT_MIN_TROOPS: f32 = 100.0;
/// Boats a level 1 port keeps at sea; each further level adds one.
pub const BOATS_PER_PORT: u32 = 2;
/// Most cells of a route that one straight leg may replace.
pub const SMOOTH_REACH: usize = 96;
/// Room a straight leg keeps from the far side of a cell edge, in cells.
pub const CORNER_MARGIN: f32 = 0.05;
/// Side of the blocks the water graph is made of.
pub const WATER_BLOCK: usize = 8;

// ---- Wasteland ----

/// Cells of depth per second while clearing wasteland.
pub const WASTE_SPEED: f32 = 1.6;
/// The same for nuclear wasteland.
pub const NUCLEAR_SPEED: f32 = 1.5;
/// Troops lost per wasteland cell cleared.
pub const WASTE_COST: f32 = 0.2;
/// Troops lost per nuclear wasteland cell cleared.
pub const NUCLEAR_COST: f32 = 1.0;

// ---- Supply scans ----

/// Cells the connectivity scan may visit in one tick.
pub const SCAN_BUDGET: usize = 20_000;
/// Fewest ticks between two scans of the same nation.
pub const SCAN_INTERVAL: u64 = 10;

// ---- Victory ----

/// Percent of all land needed to win.
pub const VICTORY_LAND_PERCENT: u64 = 80;
/// Land share at which everyone is warned about a leader.
pub const LEADER_ALERT_PERCENT: u64 = 60;
/// Share below which the warning can be raised again.
pub const LEADER_REARM_PERCENT: u64 = 55;
/// Share of an eliminated nation's gold its conqueror takes.
pub const CONQUEST_GOLD: f64 = 0.5;

/// Capture speed on a terrain, relative to plains. Water is never captured.
pub fn terrain_speed(terrain: Terrain) -> f32 {
    match terrain {
        Terrain::Plains | Terrain::RedGrass => 1.0,
        Terrain::Sand | Terrain::Sandstone => 0.9,
        Terrain::Forest | Terrain::Hills => 0.75,
        Terrain::Mountain => 0.45,
        Terrain::Snow => 0.85,
        Terrain::Ice => 0.8,
        Terrain::DeepWater | Terrain::ShallowWater | Terrain::River => 0.0,
    }
}

/// Attacker losses on a terrain, relative to plains.
pub fn terrain_loss(terrain: Terrain) -> f32 {
    match terrain {
        Terrain::Forest | Terrain::Hills => 1.2,
        Terrain::Mountain => 1.5,
        Terrain::Snow => 1.1,
        Terrain::Ice => 1.2,
        _ => 1.0,
    }
}

// ---- Match pace ----
//
// The knobs for how long nations last, besides MAX_ADVANCE, ATTRITION,
// WAR_REPLENISH and the comeback bonus above.

/// Radius in cells of a nation's homeland, around its starting place...
pub const HOMELAND_RADIUS: u32 = 45;
/// ...where ground is this much slower and dearer to take.
pub const HOMELAND_HOLD: f32 = 2.0;

// ---- Trade (design section 8) ----

/// Ticks between departures from one port or market.
pub const TRADE_PERIOD_TICKS: u64 = 12 * TICKS_PER_SECOND as u64;
/// Gold each end gets for one arrival, plus this much per cell travelled...
pub const TRADE_BASE: f64 = 20.0;
pub const TRADE_PER_CELL: f64 = 0.25;
/// ...counting no more than this many cells.
pub const TRADE_MAX_LENGTH: f32 = 600.0;
/// Extra cargo per level above the first.
pub const TRADE_LEVEL_BONUS: f64 = 0.4;
/// A caravan's cargo relative to a ship's.
pub const CARAVAN_VALUE: f64 = 0.6;
/// Between allies.
pub const ALLY_TRADE: f64 = 1.5;
/// Traders a building has out at once, plus one per this many levels.
pub const TRADER_SLOTS: u32 = 2;
pub const TRADER_SLOT_LEVELS: u32 = 3;
/// Most ships, and most caravans, one nation has out.
pub const TRADERS_PER_NATION: u32 = 16;
/// Cells per second.
pub const SHIP_SPEED: f32 = 14.0;
pub const CARAVAN_SPEED: f32 = 7.0;
pub const TRADER_HEALTH: f32 = 50.0;
/// Seconds over which [`crate::Stats::trade_income`] is smoothed.
pub const TRADE_RATE_SECONDS: f64 = 30.0;
/// Routes worked out per tick, for traders, boats and units together, and
/// most trade routes kept.
pub const ROUTE_SEARCHES_PER_TICK: u32 = 1;
pub const ROUTE_CACHE: usize = 4_000;

// ---- Tanks and warships (design section 7) ----

pub const TANK_PRICE: f64 = 1_500.0;
pub const WARSHIP_PRICE: f64 = 2_000.0;
/// Most of each a nation may have.
pub const UNIT_LIMIT: usize = 5;
pub const UNIT_HEALTH: f32 = 100.0;
/// Cells per second.
pub const TANK_SPEED: f32 = 5.0;
pub const WARSHIP_SPEED: f32 = 10.0;
/// Cells.
pub const TANK_RANGE: f32 = 8.0;
pub const WARSHIP_RANGE: f32 = 14.0;
pub const UNIT_RELOAD_TICKS: u64 = 2 * TICKS_PER_SECOND as u64;
/// Per shot against its own kind, and against boats and trade ships.
pub const UNIT_DAMAGE: f32 = 12.0;
pub const SHIP_DAMAGE: f32 = 50.0;
/// Radius of the ground one shot turns neutral.
pub const SHELL_RADIUS: i64 = 2;
/// Tank hits that destroy an outpost.
pub const OUTPOST_HITS: [u8; 3] = [4, 6, 8];
/// An outpost's guns against hostile tanks: reach and damage per second.
pub const OUTPOST_GUN_RANGE: u32 = 10;
/// Damage an outpost does to hostile tanks in range each second.
pub const OUTPOST_GUN_DAMAGE: [f32; 3] = [3.0, 5.0, 7.0];
/// Health regained per second at home.
pub const UNIT_REPAIR: f32 = 2.0;
/// A warship is at home this near one of its ports.
pub const HARBOUR_RANGE: u32 = 20;
/// Warships may be stationed this far from land.
pub const WARSHIP_COAST_RANGE: i64 = 10;

// ---- Strikes (design section 7) ----

pub const MISSILE_PRICE: f64 = 2_200.0;
pub const NUKE_PRICE: f64 = 6_000.0;
/// A MIRV costs the larger of this and [`MIRV_SHARE`] of the storage cap.
pub const MIRV_FLOOR: f64 = 30_000.0;
pub const MIRV_SHARE: f64 = 0.9;
/// Cells a level 1 silo reaches, and more per level. MIRVs reach anywhere.
pub const SILO_RANGE: f32 = 160.0;
pub const SILO_RANGE_PER_LEVEL: f32 = 80.0;
/// Seconds a lone silo takes to reload.
pub const MISSILE_RELOAD: u64 = 45;
pub const NUKE_RELOAD: u64 = 90;
pub const MIRV_RELOAD: u64 = 300;
/// Each other working silo within [`CLUSTER_RADIUS`] divides a missile or nuke
/// reload by this much more...
pub const SILO_GROUP_BONUS: f32 = 0.25;
/// ...counting this many at most.
pub const SILO_GROUP_MOST: usize = 4;
/// Cells per second.
pub const MISSILE_SPEED: f32 = 60.0;
pub const NUKE_SPEED: f32 = 45.0;
pub const MIRV_SPEED: f32 = 35.0;
pub const MIN_FLIGHT_SECONDS: f32 = 4.0;
/// Blast radii in cells.
pub const MISSILE_RADIUS: u32 = 5;
pub const NUKE_RADIUS: u32 = 20;
pub const WARHEAD_RADIUS: u32 = 14;
/// Share of a nation's troops killed per share of its land hit.
pub const MISSILE_LETHALITY: f32 = 0.5;
pub const NUKE_LETHALITY: f32 = 1.0;
/// Harm a missile does to a tank or warship in its blast (nukes destroy).
pub const MISSILE_DAMAGE: f32 = 60.0;
/// Share of the target's land a MIRV aims to cover, and its warhead limits.
pub const MIRV_COVER: f32 = 0.7;
pub const MIRV_MIN_WARHEADS: usize = 6;
pub const MIRV_MAX_WARHEADS: usize = 60;
/// Ticks from the split to the first warhead, and between warheads.
pub const WARHEAD_TICKS: u64 = 15;
pub const WARHEAD_STAGGER_TICKS: u64 = 2;

// ---- Fading (design section 7) ----

pub const WASTE_FADE_TICKS: u64 = 150 * TICKS_PER_SECOND as u64;
pub const NUCLEAR_FADE_TICKS: u64 = 300 * TICKS_PER_SECOND as u64;
/// Cells heal at scattered times within this span.
pub const FADE_SPREAD_TICKS: u64 = 90 * TICKS_PER_SECOND as u64;

// ---- Momentum, the slow opening, and tanks (design section 14) ----

/// Most that a front which keeps winning adds to its attacker's strength...
pub const MOMENTUM_MAX: f32 = 0.25;
/// ...reached after this many seconds of taking ground, and lost as fast.
pub const MOMENTUM_SECONDS: f32 = 25.0;
/// Radius in cells around a tank within which it shapes the fight.
pub const TANK_RADIUS: f32 = 18.0;
/// How much stronger an attack counts near the attacker's tank...
pub const TANK_ASSAULT: f32 = 2.2;
/// ...and how much weaker near the defender's.
pub const TANK_GUARD: f32 = 2.5;
/// Price of ground taken near the attacker's tank.
pub const TANK_PRICE_FACTOR: f32 = 0.5;
/// Share of an outpost's or homeland's extra defence left near an enemy tank.
pub const TANK_PIERCES: f32 = 0.25;
/// How far a tank sent at an enemy pulls the front towards itself, and how
/// strongly.
pub const TANK_PULL_RANGE: f32 = 45.0;
pub const TANK_PULL: f32 = 2.0;
/// Level from which a single port builds warships.
pub const WARSHIP_PORT_LEVEL: u32 = 2;
/// Warships allowed with one such port, and with a cluster of ports.
pub const WARSHIPS_PER_PORT: usize = 2;
/// How far from its home port a warship patrols.
pub const PATROL_RANGE: i64 = 35;
/// Ticks between a patrolling warship's looks for somewhere to go.
pub const PATROL_TICKS: u64 = 3 * TICKS_PER_SECOND as u64;
/// Weariness gained per share of the maximum army lost in war (1 at most)...
pub const WEARINESS_PER_LOSS: f32 = 3.0;
/// ...how much of the replenishment full weariness takes away...
pub const WEARINESS_SLOW: f32 = 0.75;
/// ...and the seconds of peace in which it wears off.
pub const WEARINESS_SECONDS: f32 = 120.0;
/// How far above its opening odds a front may run.
pub const PACE_SLACK: f32 = 1.1;
/// ...and how much higher once it has taken nearly all they had.
pub const PACE_GAIN: f32 = 0.5;
/// Odds past which an advance speeds up further, and by how much per unit.
pub const ROUT_RATIO: f32 = 2.4;
pub const ROUT_SPEED: f32 = 1.0;
/// Seconds (in ticks) of peace before a war's opening odds are forgotten.
pub const PACE_MEMORY: u64 = 30 * TICKS_PER_SECOND as u64;
/// How far ahead of its own ground, in cells, a tank at war will drive.
pub const TANK_LEAD: i64 = 8;
/// An outpost also takes this much off the odds against the ground it covers.
pub const OUTPOST_ODDS: [f32; 3] = [1.75, 2.25, 2.75];

// ---- Floors under a collapse, and the price of storming the weak ----

// A nation takes at least so long to fall, to all its attackers together,
// whatever compounds: by the strongest attacker's slider over its own,
// FALL_AT_NO_ODDS - FALL_PER_ODDS * that, within FALL_PEER and FALL_SLOWEST;
// by size instead for a much smaller defender.
/// See above: seconds at no odds at all...
pub const FALL_AT_NO_ODDS: f32 = 295.0;
/// ...less this many for each time over the defender's slider...
pub const FALL_PER_ODDS: f32 = 110.0;
/// ...and the least and most it can come to.
pub const FALL_PEER: f32 = 50.0;
pub const FALL_SLOWEST: f32 = 200.0;
/// Attacked by two or more, seconds for each percent of its own slider, in full
/// once the others weigh as much as its defence (slider over slider, over size).
pub const FALL_TWO_FRONTS: f32 = 2.7;
/// A nation under half its attacker's size takes this many seconds times its
/// relative size...
pub const FALL_PER_SIZE: f32 = 180.0;
/// ...never less than this.
pub const FALL_LEAST: f32 = 20.0;
/// Relative size below which storming a nation costs extra, in full at half...
pub const STORM_UNTIL: f32 = 0.9;
/// ...this share of its troops per cell of its land, on every cell taken.
pub const STORM_COST: f32 = 0.27;
/// Cells per second that no floor ever holds an advance below.
pub const FALL_SCRAPS: f32 = 40.0;
