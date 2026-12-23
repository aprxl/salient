//! Alliances, trade bans, traitors and the history between each pair of
//! nations (design section 8).

use crate::balance::*;
use crate::command::Refusal;
use crate::event::Event;
use crate::state::{MAX_NATIONS, NationId, Target, World};

/// Everything between two nations. The arrays are indexed with [`side`].
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Relation {
    /// Tick the alliance expires; `None` when not allied.
    pub allied_until: Option<u64>,
    /// Who gave notice, and the tick the alliance then ends.
    pub leaving: Option<(NationId, u64)>,
    /// Who offers an alliance (or renewal), and the tick the offer lapses.
    pub offer: Option<(NationId, u64)>,
    embargo: [bool; 2],
    betrayals: [u16; 2],
    /// Separate wars fought between the two.
    pub wars: u16,
    /// Tick they last fought.
    pub last_war: Option<u64>,
}

fn side(nation: NationId, other: NationId) -> usize {
    usize::from(nation > other)
}

impl Relation {
    pub fn allied(&self) -> bool {
        self.allied_until.is_some()
    }

    /// Whether `nation` bans trade with `other`.
    pub fn embargo_by(&self, nation: NationId, other: NationId) -> bool {
        self.embargo[side(nation, other)]
    }

    /// Times `nation` has attacked `other` while they were allies.
    pub fn betrayals_by(&self, nation: NationId, other: NationId) -> u16 {
        self.betrayals[side(nation, other)]
    }
}

const STRIDE: usize = MAX_NATIONS + 1;
pub(crate) const PAIRS: usize = STRIDE * STRIDE;

fn index(a: NationId, b: NationId) -> usize {
    usize::from(a.min(b)) * STRIDE + usize::from(a.max(b))
}

impl World {
    pub fn relation(&self, a: NationId, b: NationId) -> Relation {
        if usize::from(a) > MAX_NATIONS || usize::from(b) > MAX_NATIONS {
            return Relation::default();
        }
        self.relations[index(a, b)]
    }

    pub fn allied(&self, a: NationId, b: NationId) -> bool {
        a != b && self.relation(a, b).allied()
    }

    /// Whether either bans trade with the other.
    pub fn embargoed(&self, a: NationId, b: NationId) -> bool {
        self.relation(a, b).embargo != [false; 2]
    }

    /// Whether either is attacking the other, on land or from a beachhead, or
    /// seizing a pocket of its ground.
    pub fn at_war(&self, a: NationId, b: NationId) -> bool {
        let pair = |x: NationId, y: NationId| (x == a && y == b) || (x == b && y == a);
        self.attacks
            .iter()
            .any(|o| matches!(o.target, Target::Nation(t) if pair(o.attacker, t)))
            || self
                .landings
                .iter()
                .any(|l| l.target.is_some_and(|t| pair(l.nation, t)))
            || self.seizures.iter().any(|s| pair(s.attacker, s.target))
            || self.units.iter().any(|u| {
                [u.objective, u.quarry]
                    .iter()
                    .any(|t| t.is_some_and(|t| pair(u.owner, t)))
            })
    }

    pub fn is_traitor(&self, id: NationId) -> bool {
        self.nation(id).is_some_and(|n| n.traitor_until > self.tick)
    }

    /// The single rule trade asks: allowed unless banned or at war.
    pub fn may_trade(&self, a: NationId, b: NationId) -> bool {
        a != b && !self.embargoed(a, b) && !self.at_war(a, b)
    }

    pub(crate) fn relation_mut(&mut self, a: NationId, b: NationId) -> &mut Relation {
        &mut self.relations[index(a, b)]
    }

    /// Makes or ends an alliance. Allying stops any war between the two.
    pub(crate) fn set_alliance(&mut self, a: NationId, b: NationId, allied: bool) {
        let until = self.tick + ALLIANCE_TICKS;
        let relation = self.relation_mut(a, b);
        relation.allied_until = allied.then_some(until);
        relation.leaving = None;
        relation.offer = None;
        if !allied {
            return;
        }
        let pair = |x: NationId, y: NationId| (x == a && y == b) || (x == b && y == a);
        for landing in &mut self.landings {
            if landing.target.is_some_and(|t| pair(landing.nation, t)) {
                landing.target = None;
            }
        }
        for unit in &mut self.units {
            if unit.objective.is_some_and(|t| pair(unit.owner, t)) {
                unit.objective = None;
            }
        }
        self.seizures.retain(|s| !pair(s.attacker, s.target));
        let events = &mut self.events;
        self.attacks.retain(|attack| {
            let between = matches!(attack.target, Target::Nation(t) if pair(attack.attacker, t));
            if between {
                events.push(Event::AttackCancelled {
                    attacker: attack.attacker,
                    target: attack.target,
                });
            }
            !between
        });
    }
}

/// `traitor` attacked an ally: the alliance ends at once.
pub(crate) fn betray(world: &mut World, traitor: NationId, victim: NationId) {
    world.set_alliance(traitor, victim, false);
    let at = side(traitor, victim);
    world.relation_mut(traitor, victim).betrayals[at] += 1;
    let until = world.tick + TRAITOR_TICKS;
    let nation = &mut world.nations[usize::from(traitor) - 1];
    nation.traitor_until = until;
    nation.betrayals += 1;
    world.events.push(Event::AllianceBroken {
        by: traitor,
        other: victim,
    });
}

/// Records that the two are fighting this tick.
pub(crate) fn note_war(world: &mut World, a: NationId, b: NationId) {
    let tick = world.tick;
    let relation = world.relation_mut(a, b);
    if relation
        .last_war
        .is_none_or(|last| tick - last > NEW_WAR_TICKS)
    {
        relation.wars += 1;
    }
    relation.last_war = Some(tick);
}

pub(crate) fn check_offer(world: &World, from: NationId, to: NationId) -> Result<(), Refusal> {
    let relation = world.relation(from, to);
    if relation.offer.is_some_and(|(by, _)| by == from) {
        return Err(Refusal::AlreadyOffered);
    }
    let fresh = relation
        .allied_until
        .is_some_and(|until| until > world.tick + RENEW_WINDOW_TICKS);
    if fresh && relation.leaving.is_none() {
        return Err(Refusal::AlreadyAllied);
    }
    Ok(())
}

pub(crate) fn offer(world: &mut World, from: NationId, to: NationId) {
    // Two offers crossing are an agreement.
    if world
        .relation(from, to)
        .offer
        .is_some_and(|(by, _)| by == to)
    {
        accept(world, from, to);
        return;
    }
    let lapses = world.tick + OFFER_TICKS;
    world.relation_mut(from, to).offer = Some((from, lapses));
    world.events.push(Event::AllianceOffered { from, to });
}

pub(crate) fn accept(world: &mut World, by: NationId, from: NationId) {
    let renewal = world.allied(by, from);
    world.set_alliance(by, from, true);
    world.events.push(if renewal {
        Event::AllianceRenewed { a: from, b: by }
    } else {
        Event::AllianceFormed { a: from, b: by }
    });
}

pub(crate) fn reject(world: &mut World, by: NationId, from: NationId) {
    world.relation_mut(by, from).offer = None;
    world.events.push(Event::AllianceRejected { by, from });
}

pub(crate) fn leave(world: &mut World, by: NationId, other: NationId) {
    let ends = world.tick + NOTICE_TICKS;
    world.relation_mut(by, other).leaving = Some((by, ends));
    world
        .events
        .push(Event::AllianceLeaving { by, other, ends });
}

pub(crate) fn set_embargo(world: &mut World, by: NationId, against: NationId, on: bool) {
    world.relation_mut(by, against).embargo[side(by, against)] = on;
    world.events.push(Event::EmbargoChanged { by, against, on });
}

/// An eliminated nation has no standing with anyone.
pub(crate) fn forget(world: &mut World, gone: NationId) {
    for other in 1..=world.nations.len() as NationId {
        if other != gone {
            let relation = world.relation_mut(gone, other);
            relation.allied_until = None;
            relation.leaving = None;
            relation.offer = None;
            relation.embargo = [false; 2];
        }
    }
}

/// Lapses offers and ends alliances that have run out or been left.
pub(crate) fn update(world: &mut World) {
    let tick = world.tick;
    let count = world.nations.len() as NationId;
    for a in 1..=count {
        for b in a + 1..=count {
            let relation = &mut world.relations[index(a, b)];
            if relation.offer.is_some_and(|(_, lapses)| lapses <= tick) {
                relation.offer = None;
            }
            let over = relation.allied_until.is_some_and(|until| until <= tick)
                || relation.leaving.is_some_and(|(_, ends)| ends <= tick);
            if over {
                relation.allied_until = None;
                relation.leaving = None;
                world.events.push(Event::AllianceEnded { a, b });
            }
        }
    }
}
