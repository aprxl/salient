//! Buildings (design section 6): placement, costs, construction, clusters,
//! what each contributes, and what happens when the ground changes hands.

use crate::balance::*;
use crate::command::Refusal;
use crate::event::Event;
use crate::state::{Bonuses, NationId, Waste, World};

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum BuildingKind {
    Factory,
    Port,
    Market,
    Bank,
    City,
    Base,
    Hospital,
    Outpost,
    Silo,
    FlakTower,
}

impl BuildingKind {
    /// Whether three of a kind standing together give anything.
    pub fn clusters(self) -> bool {
        !matches!(
            self,
            Self::Bank | Self::Base | Self::Hospital | Self::FlakTower
        )
    }

    pub const ALL: [Self; 10] = [
        Self::Factory,
        Self::Port,
        Self::Market,
        Self::Bank,
        Self::City,
        Self::Base,
        Self::Hospital,
        Self::Outpost,
        Self::Silo,
        Self::FlakTower,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Self::Factory => "Factory",
            Self::Port => "Port",
            Self::Market => "Market",
            Self::Bank => "Bank",
            Self::City => "City",
            Self::Base => "Base",
            Self::Hospital => "Hospital",
            Self::Outpost => "Outpost",
            Self::Silo => "Silo",
            Self::FlakTower => "Flak Tower",
        }
    }

    pub fn upgradable(self) -> bool {
        self.max_level() > 1
    }

    /// The highest level one may be raised to.
    pub fn max_level(self) -> u32 {
        match self {
            Self::Outpost | Self::FlakTower => 3,
            _ => u32::MAX,
        }
    }
}

/// Why a nation builds more cheaply.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PriceCut {
    /// It holds less ground than it once did.
    LostLand,
    /// It is smaller than the average living nation.
    SmallNation,
}

/// Never reused within a match.
pub type BuildingId = u32;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Building {
    pub id: BuildingId,
    pub kind: BuildingKind,
    pub owner: NationId,
    pub cell: u32,
    /// Finished level; 0 while first being built.
    pub level: u32,
    /// Tick the current construction or upgrade completes.
    pub ready_at: Option<u64>,
    /// One of three or more of its kind close together.
    pub clustered: bool,
    /// Receives the cluster bonus (for cities and markets, neighbours too).
    pub boosted: bool,
    /// Tick a silo is loaded again.
    pub reload_until: u64,
    /// Tank hits taken (outposts).
    pub damage: u8,
    /// Which water (ports) or landmass (everything else) it can trade over.
    pub(crate) body: u32,
}

impl Building {
    /// Whether it has any effect yet.
    pub fn active(&self) -> bool {
        self.level > 0
    }
}

impl World {
    /// Every building, in id order.
    pub fn buildings(&self) -> &[Building] {
        &self.buildings
    }

    pub fn building(&self, id: BuildingId) -> Option<&Building> {
        let at = self.buildings.binary_search_by_key(&id, |b| b.id).ok()?;
        Some(&self.buildings[at])
    }

    pub fn building_at(&self, cell: u32) -> Option<&Building> {
        match self.grid.structure.get(cell as usize) {
            Some(&id) if id != 0 => self.building(id),
            _ => None,
        }
    }

    /// Levels of `kind` the nation has, counting work under way.
    fn levels(&self, nation: NationId, kind: BuildingKind) -> u32 {
        self.buildings
            .iter()
            .filter(|b| b.owner == nation && b.kind == kind)
            .map(|b| b.level + u32::from(b.ready_at.is_some()))
            .sum()
    }

    /// Price of `nation`'s next building of `kind`, rising with every level of
    /// that kind it has, less any cut for its size.
    pub fn build_cost(&self, nation: NationId, kind: BuildingKind) -> f64 {
        let full = building_cost(kind) * price_factor(self.levels(nation, kind));
        (full * f64::from(self.price_scale(nation))).round()
    }

    /// What building and upgrading prices are multiplied by: below 1 for a
    /// nation that has lost ground or is smaller than most.
    pub fn price_scale(&self, nation: NationId) -> f32 {
        self.price_cut(nation).map_or(1.0, |(scale, _)| scale)
    }

    /// Why prices are cut, if they are.
    pub fn price_scale_reason(&self, nation: NationId) -> Option<PriceCut> {
        self.price_cut(nation).map(|(_, why)| why)
    }

    /// The deeper of the two cuts. No look at the map: it is asked often.
    fn price_cut(&self, nation: NationId) -> Option<(f32, PriceCut)> {
        let n = self.nation(nation).filter(|n| n.alive && n.land > 0)?;
        let land = n.land as f32;
        let lost = land / n.peak_land.max(n.land) as f32;
        let living = self.nations.iter().filter(|o| o.alive && o.land > 0);
        let (count, total) = living.fold((0u32, 0u64), |(count, total), o| {
            (count + 1, total + u64::from(o.land))
        });
        let average = total as f32 / count as f32;
        // Eased in once the opening scramble has had time to sort itself out.
        let since = self.tick.saturating_sub(SMALL_CUT_FROM_TICKS);
        let fade = (since as f32 / SMALL_CUT_FADE_TICKS as f32).min(1.0);
        let small = 1.0 - fade * (1.0 - (land / average).min(1.0));
        let (scale, why) = if lost <= small {
            (lost, PriceCut::LostLand)
        } else {
            (small, PriceCut::SmallNation)
        };
        // A sliver of a cut is no cut: it would only make the label flicker.
        (scale < 0.99).then_some((scale.max(PRICE_CUT_FLOOR), why))
    }

    /// Price of the next level, if the building can have one.
    pub fn upgrade_cost(&self, id: BuildingId) -> Option<f64> {
        let b = self.building(id)?;
        (b.level < b.kind.max_level())
            .then(|| (self.build_cost(b.owner, b.kind) * UPGRADE_COST).round())
    }

    /// Whether `nation` has a finished cluster of `kind`, which unlocks
    /// warships (ports), tanks (outposts) and nukes (silos).
    pub fn has_cluster(&self, nation: NationId, kind: BuildingKind) -> bool {
        self.buildings
            .iter()
            .any(|b| b.owner == nation && b.kind == kind && b.clustered)
    }

    /// Whether the ground at `cell` would take a building, gold aside.
    pub fn check_site(
        &self,
        nation: NationId,
        kind: BuildingKind,
        cell: u32,
    ) -> Result<(), Refusal> {
        let i = cell as usize;
        if i >= self.map.terrain.len() || self.map.terrain[i].is_water() {
            return Err(Refusal::OnWater);
        }
        if self.grid.waste[i] != Waste::None {
            return Err(Refusal::OnWaste);
        }
        if self.grid.owner[i] != nation {
            return Err(Refusal::NotYourLand);
        }
        if self
            .buildings
            .iter()
            .any(|b| self.distance2(b.cell, cell) < BUILDING_SPACING * BUILDING_SPACING)
        {
            return Err(Refusal::TooClose);
        }
        if kind == BuildingKind::Port && !self.water.coastal(i) {
            return Err(Refusal::NotOnCoast);
        }
        Ok(())
    }

    /// The valid site nearest to `cell` within `radius` cells.
    pub fn placement_near(
        &self,
        nation: NationId,
        kind: BuildingKind,
        cell: u32,
        radius: u32,
    ) -> Option<u32> {
        let width = self.map.width;
        let (cx, cy) = ((cell % width) as i64, (cell / width) as i64);
        let r = i64::from(radius);
        let mut sites = Vec::new();
        for y in (cy - r).max(0)..=(cy + r).min(i64::from(self.map.height) - 1) {
            for x in (cx - r).max(0)..=(cx + r).min(i64::from(width) - 1) {
                let d = (x - cx) * (x - cx) + (y - cy) * (y - cy);
                let at = (y * i64::from(width) + x) as u32;
                if d <= r * r && self.grid.owner[at as usize] == nation {
                    sites.push((d, at));
                }
            }
        }
        sites.sort_unstable();
        sites
            .into_iter()
            .map(|s| s.1)
            .find(|&at| self.check_site(nation, kind, at).is_ok())
    }

    pub(crate) fn distance2(&self, a: u32, b: u32) -> u32 {
        let width = self.map.width;
        let dx = (a % width).abs_diff(b % width);
        let dy = (a / width).abs_diff(b / width);
        dx * dx + dy * dy
    }
}

pub(crate) fn mark_dirty(world: &mut World, nation: NationId) {
    world.dirty |= 1 << nation;
}

pub(crate) fn build(world: &mut World, nation: NationId, kind: BuildingKind, cell: u32) {
    let cost = world.build_cost(nation, kind);
    world.nations[usize::from(nation) - 1].gold -= cost;
    world.next_building += 1;
    let id = world.next_building;
    world.buildings.push(Building {
        id,
        kind,
        owner: nation,
        cell,
        level: 0,
        ready_at: Some(world.tick + build_seconds(kind) * u64::from(TICKS_PER_SECOND)),
        clustered: false,
        boosted: false,
        reload_until: 0,
        damage: 0,
        body: match kind {
            BuildingKind::Port => world
                .water
                .berths(cell as usize)
                .next()
                .map_or(u32::MAX, |b| world.water.body(b)),
            _ => world.land.body(cell),
        },
    });
    world.grid.structure[cell as usize] = id;
    world
        .events
        .push(Event::BuildingStarted { id, nation, kind });
}

pub(crate) fn upgrade(world: &mut World, id: BuildingId) {
    let Some(cost) = world.upgrade_cost(id) else {
        return;
    };
    let tick = world.tick;
    let Ok(at) = world.buildings.binary_search_by_key(&id, |b| b.id) else {
        return;
    };
    let b = &mut world.buildings[at];
    b.ready_at = Some(tick + build_seconds(b.kind) * u64::from(TICKS_PER_SECOND));
    let owner = b.owner;
    world.nations[usize::from(owner) - 1].gold -= cost;
}

pub(crate) fn remove(world: &mut World, id: BuildingId) {
    if let Ok(at) = world.buildings.binary_search_by_key(&id, |b| b.id) {
        let b = world.buildings.remove(at);
        world.grid.structure[b.cell as usize] = 0;
        mark_dirty(world, b.owner);
    }
}

/// The cell under a building was taken (or `new_owner` is 0: wasted or
/// cleared).
pub(crate) fn ground_lost(world: &mut World, cell: usize, new_owner: NationId) {
    let id = world.grid.structure[cell];
    let Ok(at) = world.buildings.binary_search_by_key(&id, |b| b.id) else {
        return;
    };
    let old = world.buildings[at];
    mark_dirty(world, old.owner);
    // Unfinished work is lost; a finished building drops a level.
    let survives = new_owner != 0
        && match old.level {
            0 => false,
            1 => world.rng.next_f32() < CAPTURE_SURVIVES,
            _ => true,
        };
    let mut loot = 0.0;
    if old.kind == BuildingKind::Bank && old.active() && new_owner != 0 {
        let share = (BANK_LOOT * f64::from(old.level)).min(BANK_LOOT_CAP);
        let loser = &mut world.nations[usize::from(old.owner) - 1];
        loot = loser.gold * share;
        loser.gold -= loot;
        let winner = &mut world.nations[usize::from(new_owner) - 1];
        winner.gold = (winner.gold + loot).min(winner.storage().max(winner.gold));
    }
    if survives {
        with_housed(world, old.owner, |world| {
            let b = &mut world.buildings[at];
            b.owner = new_owner;
            b.level = (b.level - 1).max(1);
            b.ready_at = None;
            b.damage = 0;
        });
        mark_dirty(world, new_owner);
        world.events.push(Event::BuildingCaptured {
            id,
            from: old.owner,
            to: new_owner,
            loot,
        });
    } else {
        raze(world, id);
    }
}

impl World {
    /// Marks which of one nation's buildings are clustered, and sums what
    /// they contribute.
    pub(crate) fn assess(&self, mine: &mut [Building]) -> Bonuses {
        let near = CLUSTER_RADIUS * CLUSTER_RADIUS;
        for i in 0..mine.len() {
            let b = mine[i];
            let close: Vec<u32> = mine
                .iter()
                .filter(|c| {
                    c.id != b.id
                        && c.kind == b.kind
                        && c.active()
                        && self.distance2(b.cell, c.cell) <= near
                })
                .map(|c| c.cell)
                .collect();
            mine[i].clustered = b.kind.clusters()
                && b.active()
                && close
                    .iter()
                    .enumerate()
                    .any(|(n, &c)| close[n + 1..].iter().any(|&d| self.distance2(c, d) <= near));
        }
        let mut total = Bonuses::default();
        for i in 0..mine.len() {
            let b = mine[i];
            // Metropolises and market quarters lift their neighbours too.
            let spreads = matches!(b.kind, BuildingKind::City | BuildingKind::Market);
            mine[i].boosted = b.clustered
                || spreads
                    && mine.iter().any(|c| {
                        c.kind == b.kind && c.clustered && self.distance2(b.cell, c.cell) <= near
                    });
            if b.active() {
                add_effects(&mut total, &mine[i]);
            }
        }
        total.replenish = total.replenish.min(REPLENISH_CAP);
        total
    }
}

/// Changes a nation's buildings by force: the troops that were housed in what
/// it loses die with it.
fn with_housed(world: &mut World, owner: NationId, change: impl FnOnce(&mut World)) {
    let index = usize::from(owner) - 1;
    let before = world.nations[index].max_troops();
    change(world);
    mark_dirty(world, owner);
    refresh(world);
    let nation = &mut world.nations[index];
    let lost = (before - nation.max_troops()).max(0.0);
    let fill = (nation.troops / before.max(1.0)).min(1.0);
    nation.troops = (nation.troops - lost * fill).max(0.0);
}

/// Destroys a building by enemy action.
pub(crate) fn raze(world: &mut World, id: BuildingId) {
    let Some(b) = world.building(id).copied() else {
        return;
    };
    with_housed(world, b.owner, |world| remove(world, id));
    world.events.push(Event::BuildingDestroyed {
        id,
        owner: b.owner,
        kind: b.kind,
        cell: b.cell,
    });
}

/// Finishes what is due, then brings clusters and bonuses up to date.
pub(crate) fn update(world: &mut World) {
    let tick = world.tick;
    for b in &mut world.buildings {
        if b.ready_at.is_some_and(|ready| ready <= tick) {
            b.ready_at = None;
            b.level += 1;
            // New works: what the old ones took is made good.
            b.damage = 0;
            world.dirty |= 1 << b.owner;
            world.events.push(Event::BuildingFinished {
                id: b.id,
                nation: b.owner,
                level: b.level,
            });
        }
    }
    refresh(world);
}

/// Recomputes clusters and [`Bonuses`] of every nation whose buildings changed.
pub(crate) fn refresh(world: &mut World) {
    let dirty = std::mem::take(&mut world.dirty);
    if dirty == 0 {
        return;
    }
    for id in 1..=world.nations.len() as NationId {
        if dirty >> id & 1 == 0 {
            continue;
        }
        let had: Vec<BuildingKind> = BuildingKind::ALL
            .into_iter()
            .filter(|&k| world.has_cluster(id, k))
            .collect();
        let mut mine: Vec<Building> = world
            .buildings
            .iter()
            .filter(|b| b.owner == id)
            .copied()
            .collect();
        let total = world.assess(&mut mine);
        for now in mine {
            if let Ok(at) = world.buildings.binary_search_by_key(&now.id, |b| b.id) {
                world.buildings[at] = now;
            }
        }
        world.nations[usize::from(id) - 1].bonuses = total;
        for kind in BuildingKind::ALL {
            if !had.contains(&kind) && world.has_cluster(id, kind) {
                world.events.push(Event::ClusterFormed { nation: id, kind });
            }
        }
    }
}

fn add_effects(total: &mut Bonuses, b: &Building) {
    use BuildingKind as K;
    let level = b.level as f32;
    let boost = if b.boosted && matches!(b.kind, K::Factory | K::City | K::Market) {
        1.0 + CLUSTER_BONUS
    } else {
        1.0
    };
    let gold = f64::from(level * boost);
    match b.kind {
        K::Factory => total.income += FACTORY_INCOME * gold,
        K::Market => total.income += MARKET_INCOME * gold,
        K::Port => total.income += PORT_INCOME * gold,
        K::Bank => total.storage += BANK_STORAGE * gold,
        K::City => total.population += CITY_POPULATION * level * boost,
        K::Base => {
            total.availability += BASE_AVAILABILITY;
            total.replenish += BASE_REPLENISH * level;
        }
        K::Hospital => total.replenish += HOSPITAL_REPLENISH * level,
        K::Outpost | K::Silo | K::FlakTower => {}
    }
    match b.kind {
        K::Factory | K::Port | K::Market | K::Bank => {
            total.income += EXPLORATION_INCOME;
            total.storage += EXPLORATION_STORAGE;
        }
        K::City | K::Base | K::Hospital => {
            total.population += POPULATIONAL_POPULATION;
            total.availability += POPULATIONAL_AVAILABILITY;
            total.replenish += POPULATIONAL_REPLENISH;
        }
        K::Outpost | K::Silo | K::FlakTower => {}
    }
}
