//! Read-only answers for the interface (design section 14): why a front goes
//! as it does, where the population comes from, what a building would add and
//! join, and what each unit is up to.

use crate::balance::*;
use crate::command::Refusal;
use crate::state::{NationId, Target, Waste, World};

use super::buildings::{Building, BuildingId, BuildingKind};
use super::combat::{
    Ground, Speeds, collapse_rate, comeback_bonus, demand_on, front_share, pace, paced,
};
use super::pockets::bare_among;
use super::territory::neighbours4;
use super::units::{UnitKind, UnitStatusInput};

/// What an outpost of one level does.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct OutpostStats {
    pub level: u32,
    /// Cells it defends.
    pub reach: f32,
    /// What an attack's odds are divided by within reach.
    pub odds: f32,
    /// How much longer ground there takes.
    pub hold: f32,
    /// Tank hits that destroy it.
    pub hits: u8,
    /// Damage a second to hostile tanks, and how close they must be.
    pub guns: f32,
    pub gun_range: f32,
}

impl OutpostStats {
    pub fn of(level: u32) -> Self {
        let level = level.clamp(1, 3);
        Self {
            level,
            reach: outpost_radius(level) as f32,
            odds: outpost_odds(level),
            hold: outpost_hold(level),
            hits: outpost_hits(level),
            guns: outpost_gun_damage(level),
            gun_range: OUTPOST_GUN_RANGE as f32,
        }
    }
}

/// One named thing changing a front.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Modifier {
    pub name: &'static str,
    /// Whether it helps the attacker.
    pub helps_attacker: bool,
    /// Multiplier on strength, speed or defence.
    pub value: f32,
    /// Share of the front it applies to, 0 to 1.
    pub share: f32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Verdict {
    /// Twice their strength or more.
    Overrunning,
    /// Half as much again: this wins.
    Winning,
    /// Gaining ground steadily.
    Advancing,
    /// Not moving; see [`FrontReport::stall`].
    Stalled,
}

/// Why an attack is taking ground more slowly than its odds would: a nation
/// can only lose so much in a second, however hard it is hit.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CollapseLimit {
    /// They have raised their slider since the war opened, and it holds the
    /// retreat to a slower pace.
    TheirDefence,
    /// Committing more would speed it up.
    CommitMore,
    /// They fall back in good order: more force from here will not speed it.
    GoodOrder,
}

/// Everything about one attack, or what it would be if ordered now.
#[derive(Clone, Debug, PartialEq)]
pub struct FrontReport {
    pub attacker: NationId,
    pub defender: NationId,
    /// Whether the order has been given.
    pub active: bool,
    /// Committed troops each side has on this front, before modifiers.
    pub attacker_committed: f32,
    pub defender_committed: f32,
    /// Attacking strength over defending, modifiers included.
    pub ratio: f32,
    /// Cells of depth per second on open ground.
    pub speed: f32,
    /// What it comes to in practice: less than `speed` when `limit` is set.
    pub effective_speed: f32,
    /// Set when the collapse limit is what sets the pace of this attack.
    pub limit: Option<CollapseLimit>,
    /// Cell edges the two share.
    pub border: u32,
    pub modifiers: Vec<Modifier>,
    pub verdict: Verdict,
    /// Why it is not moving.
    pub stall: Option<&'static str>,
    /// Since the order was given.
    pub attacker_losses: f32,
    pub defender_losses: f32,
    pub captured: u32,
    /// Cells of the defender's pockets on this front, which fall whether the
    /// front moves or not.
    pub pocket_cells: u32,
}

/// Where a nation's population cap and army cap come from.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct PopulationBreakdown {
    pub base: f32,
    pub land: f32,
    /// City levels, without the cluster bonus.
    pub cities: f32,
    /// What standing together adds to cities.
    pub city_clusters: f32,
    /// A little from every city, base and hospital.
    pub other_buildings: f32,
    pub population: f32,
    /// Share of the population that may be troops, and what bases add to it.
    pub availability: f32,
    pub from_bases: f32,
    pub max_troops: f32,
}

/// What a build or upgrade would add.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Gain {
    pub population: f32,
    pub max_troops: f32,
    /// Gold per second, trade aside.
    pub income: f64,
    pub storage: f64,
    pub replenish: f32,
}

/// How a new building would stand with others of its kind.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ClusterPreview {
    /// Own buildings of the kind within [`CLUSTER_RADIUS`].
    pub members: Vec<BuildingId>,
    /// How many of the three there would be, the new one included.
    pub count: usize,
    /// Whether building here completes a cluster.
    pub completes: bool,
    /// Whether it would join one that exists.
    pub joins: bool,
}

/// Why a unit can or cannot be bought.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct UnitOffer {
    pub kind: UnitKind,
    pub price: u32,
    pub owned: usize,
    pub limit: usize,
    /// The building to buy it at, if any is fit.
    pub yard: Option<BuildingId>,
    pub refusal: Option<Refusal>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UnitStatus {
    Moving,
    Spearheading(NationId),
    Guarding,
    Firing,
    Patrolling,
    Repairing,
    Holding,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct UnitReport {
    pub status: UnitStatus,
    /// The same in words, with what to do about it when it does nothing.
    pub text: &'static str,
    /// Radius in cells within which it acts.
    pub radius: f32,
    pub health: f32,
    /// Where its current order ends.
    pub destination: Option<[f32; 2]>,
}

impl World {
    /// Why the front between two nations goes as it does.
    pub fn front_report(&self, attacker: NationId, defender: NationId) -> Option<FrontReport> {
        if attacker == defender
            || self.nation(attacker).is_none()
            || self.nation(defender).is_none()
        {
            return None;
        }
        // A war that ended with the defender's fall keeps its tally.
        if let Some(f) = self
            .fallen
            .iter()
            .find(|f| f.attacker == attacker && f.defender == defender)
        {
            return Some(FrontReport {
                attacker,
                defender,
                active: false,
                attacker_committed: 0.0,
                defender_committed: 0.0,
                ratio: 0.0,
                speed: 0.0,
                effective_speed: 0.0,
                limit: None,
                border: 0,
                modifiers: Vec::new(),
                verdict: Verdict::Stalled,
                stall: Some("They have fallen."),
                attacker_losses: f.attacker_losses,
                defender_losses: f.defender_losses,
                captured: f.captured,
                pocket_cells: 0,
            });
        }
        let order = self
            .attacks
            .iter()
            .find(|a| a.attacker == attacker && a.target == Target::Nation(defender));
        let mine = front_share(self, attacker, defender);
        let theirs = front_share(self, defender, attacker);
        let momentum = order.map_or(0.0, |a| a.momentum);
        let surround = if self.surrounded_by(defender) == Some(attacker) {
            1.0 + SURROUND_BONUS
        } else {
            1.0
        };
        let comeback = comeback_bonus(self, defender, attacker);
        let strength = mine * surround * (1.0 + momentum);
        let ratio = strength / (theirs * comeback).max(1.0);
        // A front under way runs no faster than the odds it opened at allow.
        let paced = pace(self, attacker, defender)
            .map_or(ratio, |p| ratio.min(paced(self, attacker, defender, p.cap)));
        let border = self.border_length(attacker, defender);

        // Which defences cover how much of the front.
        let ground = Ground::new(self, attacker, defender);
        let width = self.map.width as usize;
        let height = self.map.height as usize;
        let mut cells = 0u32;
        let mut covered = [0u32; 5];
        let mut held = 0.0;
        let mut facing = Vec::new();
        for &cell in self.border_cells(attacker) {
            neighbours4(width, height, cell as usize, |n| {
                if self.grid.owner[n] != defender || self.grid.waste[n] != Waste::None {
                    return;
                }
                facing.push(n as u32);
                let spot = ground.at(self, n as u32);
                cells += 1;
                covered[0] += u32::from(spot.post > 0);
                if spot.post > 0 {
                    held += spot.outpost;
                }
                covered[1] += u32::from(spot.homeland > 1.0);
                covered[2] += u32::from(spot.supply < 1.0);
                covered[3] += u32::from(spot.spear);
                covered[4] += u32::from(spot.guard);
            });
        }
        let share = |n: u32| n as f32 / cells.max(1) as f32;
        let mut modifiers = Vec::new();
        let mut note = |name, helps_attacker, value: f32, share: f32| {
            if (value - 1.0).abs() > 0.005 && share > 0.0 {
                modifiers.push(Modifier {
                    name,
                    helps_attacker,
                    value,
                    share,
                });
            }
        };
        note("Momentum", true, 1.0 + momentum, 1.0);
        note("Surrounded", true, surround, 1.0);
        note("Underdog's defence", false, comeback, 1.0);
        // The mean strength of the posts over the ground they cover.
        let post = held / covered[0].max(1) as f32;
        note("Outpost", false, post, share(covered[0]));
        note("Homeland", false, self.homeland_hold, share(covered[1]));
        note("Cut off", true, 1.0 / CUT_OFF_DEFENCE, share(covered[2]));
        note("Tank spearhead", true, TANK_ASSAULT, share(covered[3]));
        note("Tank guard", false, TANK_GUARD, share(covered[4]));

        let density = strength / border.max(1) as f32;
        let speeds = Speeds::new(paced, density);
        let moving = speeds.plain > 0.0 || covered[3] > 0 && speeds.assault > 0.0;
        let verdict = if !moving {
            Verdict::Stalled
        } else if ratio >= 2.0 {
            Verdict::Overrunning
        } else if ratio >= 1.5 {
            Verdict::Winning
        } else {
            Verdict::Advancing
        };
        facing.sort_unstable();
        facing.dedup();
        let pocket_cells = bare_among(self, defender, facing.into_iter()).len() as u32;
        let stall = if moving {
            None
        } else if pocket_cells > 0 {
            Some("Their line holds, but undefended pockets are falling.")
        } else {
            Some(if border == 0 {
                "No open border: wasteland or water lies between."
            } else if mine < 1.0 {
                "The committed troops are spent. Raise commitment or let the army recover."
            } else if density < MIN_DENSITY {
                "Too few troops for so long a front."
            } else if ratio <= 1.0 {
                "Their defence is stronger than the attack."
            } else {
                "The attack is not strong enough: it needs about a quarter more than the defence."
            })
        };
        // Held back by a tenth or more counts; less is not worth a line.
        let demand = order.map_or(0.0, |_| demand_on(self, defender));
        let most = collapse_rate(self, defender, None);
        let limit = pace(self, attacker, defender)
            .filter(|_| moving && demand > most * 1.1)
            .map(|p| {
                let now = self.nation(defender).map_or(0, |n| n.commitment);
                if now > p.defence {
                    CollapseLimit::TheirDefence
                } else if collapse_rate(self, defender, Some(attacker)) > most * 1.02 {
                    CollapseLimit::CommitMore
                } else {
                    CollapseLimit::GoodOrder
                }
            });
        let effective_speed = match limit {
            Some(_) => speeds.plain * most / demand,
            None => speeds.plain,
        };
        Some(FrontReport {
            attacker,
            defender,
            active: order.is_some(),
            attacker_committed: mine,
            defender_committed: theirs,
            ratio,
            speed: speeds.plain,
            effective_speed,
            limit,
            border,
            modifiers,
            verdict,
            stall,
            attacker_losses: order.map_or(0.0, |a| a.attacker_losses),
            defender_losses: order.map_or(0.0, |a| a.defender_losses),
            captured: order.map_or(0, |a| a.captured),
            pocket_cells,
        })
    }

    /// How far in cells a building acts: what an outpost defends, a Flak
    /// Tower watches or a silo can fire. `None` for the others. A building
    /// still going up answers for its first level.
    pub fn building_reach(&self, id: BuildingId) -> Option<f32> {
        let b = self.building(id)?;
        match b.kind {
            BuildingKind::Outpost => Some(outpost_radius(b.level) as f32),
            BuildingKind::FlakTower => Some(FLAK_RADIUS as f32),
            BuildingKind::Silo => {
                Some(SILO_RANGE + SILO_RANGE_PER_LEVEL * b.level.saturating_sub(1) as f32)
            }
            _ => None,
        }
    }

    /// What outpost `id` does now, and what the next level would, if any.
    pub fn outpost_stats(&self, id: BuildingId) -> Option<(OutpostStats, Option<OutpostStats>)> {
        let b = self
            .building(id)
            .filter(|b| b.kind == BuildingKind::Outpost)?;
        let now = OutpostStats::of(b.level);
        let next = (b.level.max(1) < b.kind.max_level()).then(|| OutpostStats::of(now.level + 1));
        Some((now, next))
    }

    fn holdings(&self, nation: NationId) -> Vec<Building> {
        self.buildings
            .iter()
            .filter(|b| b.owner == nation)
            .copied()
            .collect()
    }

    pub fn population_breakdown(&self, nation: NationId) -> Option<PopulationBreakdown> {
        let n = self.nation(nation)?;
        let mut mine = self.holdings(nation);
        let total = self.assess(&mut mine);
        let mut out = PopulationBreakdown {
            base: BASE_POPULATION,
            population: n.population(),
            availability: n.availability(),
            max_troops: n.max_troops(),
            ..Default::default()
        };
        out.land = out.population - BASE_POPULATION - total.population;
        for b in mine.iter().filter(|b| b.active()) {
            match b.kind {
                BuildingKind::City => {
                    let own = CITY_POPULATION * b.level as f32;
                    out.cities += own;
                    out.city_clusters += if b.boosted { own * CLUSTER_BONUS } else { 0.0 };
                    out.other_buildings += POPULATIONAL_POPULATION;
                }
                BuildingKind::Base => {
                    out.from_bases += BASE_AVAILABILITY;
                    out.other_buildings += POPULATIONAL_POPULATION;
                }
                BuildingKind::Hospital => out.other_buildings += POPULATIONAL_POPULATION,
                _ => {}
            }
        }
        Some(out)
    }

    fn gain(&self, nation: NationId, change: impl FnOnce(&mut Vec<Building>)) -> Gain {
        let Some(n) = self.nation(nation) else {
            return Gain::default();
        };
        let mut mine = self.holdings(nation);
        let before = self.assess(&mut mine);
        change(&mut mine);
        let after = self.assess(&mut mine);
        let mut then = n.clone();
        then.bonuses = after;
        let mut now = n.clone();
        now.bonuses = before;
        Gain {
            population: then.population() - now.population(),
            max_troops: then.max_troops() - now.max_troops(),
            income: after.income - before.income,
            storage: after.storage - before.storage,
            replenish: after.replenish - before.replenish,
        }
    }

    /// What a new building of `kind` at `cell` would add, once finished.
    pub fn build_gain(&self, nation: NationId, kind: BuildingKind, cell: u32) -> Gain {
        self.gain(nation, |mine| {
            mine.push(Building {
                id: u32::MAX,
                kind,
                owner: nation,
                cell,
                level: 1,
                ready_at: None,
                clustered: false,
                boosted: false,
                reload_until: 0,
                damage: 0,
                body: 0,
            });
        })
    }

    /// What the next level of a building would add.
    pub fn upgrade_gain(&self, id: BuildingId) -> Gain {
        let Some(b) = self.building(id) else {
            return Gain::default();
        };
        self.gain(b.owner, |mine| {
            if let Some(b) = mine.iter_mut().find(|b| b.id == id) {
                b.level += 1;
            }
        })
    }

    /// Which buildings one of `kind` at `cell` would stand with.
    pub fn cluster_preview(
        &self,
        nation: NationId,
        kind: BuildingKind,
        cell: u32,
    ) -> ClusterPreview {
        if !kind.clusters() {
            return ClusterPreview {
                members: Vec::new(),
                count: 1,
                completes: false,
                joins: false,
            };
        }
        let near = CLUSTER_RADIUS * CLUSTER_RADIUS;
        let close: Vec<&Building> = self
            .buildings
            .iter()
            .filter(|b| {
                b.owner == nation
                    && b.kind == kind
                    && b.cell != cell
                    && self.distance2(b.cell, cell) <= near
            })
            .collect();
        let pair = close.iter().enumerate().any(|(n, a)| {
            close[n + 1..]
                .iter()
                .any(|b| self.distance2(a.cell, b.cell) <= near)
        });
        let joins = close.iter().any(|b| b.clustered);
        ClusterPreview {
            members: close.iter().map(|b| b.id).collect(),
            count: if pair { 3 } else { 1 + close.len().min(1) },
            completes: pair && !joins,
            joins,
        }
    }

    /// Whether `nation` can buy a unit now, where, and if not why.
    pub fn unit_offer(&self, nation: NationId, kind: UnitKind) -> UnitOffer {
        let mut yard = None;
        let mut refusal = Some(match kind {
            UnitKind::Tank => Refusal::NoCluster,
            UnitKind::Warship => Refusal::PortTooSmall,
        });
        for b in self.buildings.iter().filter(|b| b.owner == nation) {
            match self.check_buy(nation, kind, b.id) {
                Ok(()) => {
                    yard = Some(b.id);
                    refusal = None;
                    break;
                }
                Err(Refusal::UnitLimit) => refusal = Some(Refusal::UnitLimit),
                Err(_) => {}
            }
        }
        if refusal.is_none() && self.nation(nation).is_none_or(|n| n.gold < kind.price()) {
            refusal = Some(Refusal::NotEnoughGold);
        }
        UnitOffer {
            kind,
            price: kind.price() as u32,
            owned: self.unit_count(nation, kind),
            limit: self.unit_limit(nation, kind),
            yard,
            refusal,
        }
    }

    /// What a tank or warship is doing, or why it is not.
    pub fn unit_report(&self, id: u32) -> Option<UnitReport> {
        let unit = self.unit(id)?;
        let input = UnitStatusInput::of(self, unit);
        let (status, text) = input.status();
        Some(UnitReport {
            status,
            text,
            radius: match unit.kind {
                UnitKind::Tank => TANK_RADIUS,
                UnitKind::Warship => WARSHIP_RANGE,
            },
            health: unit.health,
            destination: unit.path.last().copied().filter(|_| unit.moving()),
        })
    }
}
