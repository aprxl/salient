//! The teleprinter: turns simulation events into short staff-room messages.

use salient_sim::{Event, NationId, StrikeKind, Target, UnitKind, World};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tone {
    /// Something is wrong for us.
    Alarm,
    /// Our own affairs.
    Ours,
    /// News from elsewhere.
    World,
}

#[derive(Clone, Debug)]
pub struct Line {
    pub tick: u64,
    pub text: String,
    pub tone: Tone,
    /// The nation to look at when the line is clicked.
    pub about: Option<NationId>,
}

const KEPT: usize = 40;

fn unit(kind: UnitKind) -> &'static str {
    match kind {
        UnitKind::Tank => "TANK COLUMN",
        UnitKind::Warship => "WARSHIP",
    }
}

fn weapon(kind: StrikeKind) -> &'static str {
    match kind {
        StrikeKind::Missile => "MISSILE",
        StrikeKind::Nuke => "NUKE",
        StrikeKind::Mirv => "MIRV",
    }
}

#[derive(Default)]
pub struct Feed {
    pub lines: Vec<Line>,
    /// Lines ever written, so the tape knows when to move.
    pub written: u64,
}

impl Feed {
    pub fn push(&mut self, tick: u64, tone: Tone, about: Option<NationId>, text: String) {
        if self.lines.iter().rev().take(4).any(|l| l.text == text) {
            return;
        }
        self.lines.push(Line {
            tick,
            text,
            tone,
            about,
        });
        self.written += 1;
        if self.lines.len() > KEPT {
            self.lines.remove(0);
        }
    }

    /// Write up whatever of `event` the player should hear about.
    pub fn report(&mut self, world: &World, player: NationId, event: &Event) {
        use Tone::{Alarm, Ours, World as News};
        let name = |id: NationId| {
            world
                .nation(id)
                .map_or_else(|| "UNKNOWN".to_string(), |n| n.name.to_uppercase())
        };
        let other =
            |a: NationId, b: NationId| (a == player).then_some(b).or((b == player).then_some(a));
        let (tone, about, text) = match *event {
            Event::MatchStarted => (Ours, None, "HOSTILITIES MAY COMMENCE".to_string()),
            Event::WarStarted { attacker, defender } if defender == player => (
                Alarm,
                Some(attacker),
                format!("{} HAS ATTACKED US", name(attacker)),
            ),
            Event::WarStarted { attacker, defender } if attacker == player => (
                Ours,
                Some(defender),
                format!("ADVANCE ON {} ORDERED", name(defender)),
            ),
            Event::WarStarted { attacker, defender } => (
                News,
                Some(attacker),
                format!("{} ATTACKS {}", name(attacker), name(defender)),
            ),
            Event::AttackSettled {
                attacker,
                target: Target::Nation(t),
            } if attacker == player => (
                Alarm,
                Some(t),
                format!("OUR ATTACK ON {} HAS STALLED", name(t)),
            ),
            Event::AttackSettled {
                attacker,
                target: Target::Nation(t),
            } if t == player => (
                Ours,
                Some(attacker),
                format!("{}'S ATTACK HAS STALLED", name(attacker)),
            ),
            Event::AttackEnded {
                attacker,
                target: Target::Nation(t),
            } if attacker == player => (
                Ours,
                Some(t),
                format!("OPERATIONS AGAINST {} CONCLUDED", name(t)),
            ),
            Event::Landed {
                nation,
                against: Some(t),
                ..
            } if t == player => (
                Alarm,
                Some(nation),
                format!("{} HAS LANDED ON OUR SHORE", name(nation)),
            ),
            Event::StrikeIntercepted {
                by, owner, kind, ..
            } if owner == player => (
                Ours,
                Some(by),
                format!(
                    "OUR FLAK BURST {}'S {}",
                    name(by),
                    format!("{kind:?}").to_uppercase()
                ),
            ),
            Event::StrikeIntercepted {
                by, owner, kind, ..
            } if by == player => (
                Alarm,
                Some(owner),
                format!(
                    "{}'S FLAK SHOT DOWN OUR {}",
                    name(owner),
                    format!("{kind:?}").to_uppercase()
                ),
            ),
            Event::Landed { nation, .. } if nation == player => {
                (Ours, None, "OUR EXPEDITION IS ASHORE".to_string())
            }
            Event::PoolExhausted { nation } if nation == player => (
                Alarm,
                None,
                "COMMITTED TROOPS SPENT - RAISE THE LEVER".to_string(),
            ),
            Event::LosingLand { nation, to, .. } if nation == player => (
                Alarm,
                Some(to),
                format!("LOSING GROUND FAST TO {}", name(to)),
            ),
            Event::Surrounded { nation, by } if nation == player => (
                Alarm,
                Some(by),
                format!("WE ARE SURROUNDED BY {}", name(by)),
            ),
            Event::Surrounded { nation, by } if by == player => (
                Ours,
                Some(nation),
                format!("{} IS SURROUNDED", name(nation)),
            ),
            Event::AllianceOffered { from, to } if to == player => (
                Ours,
                Some(from),
                format!("TELEGRAM FROM {}: ALLIANCE?", name(from)),
            ),
            Event::AllianceOffered { from, to } if from == player => {
                (Ours, Some(to), format!("OFFER SENT TO {}", name(to)))
            }
            Event::AllianceRejected { by, from } if from == player => {
                (Alarm, Some(by), format!("{} DECLINES OUR OFFER", name(by)))
            }
            Event::AllianceFormed { a, b } => match other(a, b) {
                Some(t) => (Ours, Some(t), format!("ALLIANCE SIGNED WITH {}", name(t))),
                None => (News, Some(a), format!("{} AND {} ALLY", name(a), name(b))),
            },
            Event::AllianceRenewed { a, b } => match other(a, b) {
                Some(t) => (Ours, Some(t), format!("ALLIANCE WITH {} RENEWED", name(t))),
                None => return,
            },
            Event::AllianceLeaving { by, other: o, .. } if o == player => (
                Alarm,
                Some(by),
                format!("{} GIVES NOTICE OF LEAVING", name(by)),
            ),
            Event::AllianceEnded { a, b } => match other(a, b) {
                Some(t) => (
                    Alarm,
                    Some(t),
                    format!("ALLIANCE WITH {} HAS ENDED", name(t)),
                ),
                None => return,
            },
            Event::AllianceBroken { by, other: o } => (
                if o == player { Alarm } else { News },
                Some(by),
                format!("{} BETRAYS {}", name(by), name(o)),
            ),
            Event::EmbargoChanged { by, against, on } if against == player => (
                if on { Alarm } else { Ours },
                Some(by),
                format!(
                    "{} {} TRADE WITH US",
                    name(by),
                    if on { "BANS" } else { "RESUMES" }
                ),
            ),
            Event::BuildingFinished { nation, level, id } if nation == player => {
                let Some(b) = world.building(id) else { return };
                let kind = b.kind.name().to_uppercase();
                (Ours, None, format!("{kind} READY, LEVEL {level}"))
            }
            Event::BuildingCaptured { from, to, .. } if from == player => (
                Alarm,
                Some(to),
                format!("{} HAS SEIZED OUR WORKS", name(to)),
            ),
            Event::ClusterFormed { nation, kind } if nation == player => (
                Ours,
                None,
                format!("{} CLUSTER COMPLETE", kind.name().to_uppercase()),
            ),
            Event::BoatLaunched {
                nation,
                against: Some(t),
                ..
            } if t == player => (
                Alarm,
                Some(nation),
                format!("BOATS FROM {} SIGHTED", name(nation)),
            ),
            Event::BoatLaunched { nation, .. } if nation == player => {
                (Ours, None, "EXPEDITION HAS SAILED".to_string())
            }
            Event::BoatReturned { nation, .. } if nation == player => {
                (Ours, None, "EXPEDITION IS HOME".to_string())
            }
            Event::BoatLost { nation, .. } if nation == player => {
                (Alarm, None, "AN EXPEDITION HAS BEEN LOST".to_string())
            }
            Event::StrikeLaunched {
                kind, by, against, ..
            } => {
                let weapon = weapon(kind);
                if against == Some(player) {
                    (
                        Alarm,
                        Some(by),
                        format!("{weapon} INBOUND FROM {}", name(by)),
                    )
                } else if by == player {
                    (Ours, against, format!("OUR {weapon} IS AWAY"))
                } else if kind != StrikeKind::Missile {
                    let at = against.map_or_else(|| "OPEN GROUND".to_string(), name);
                    (
                        News,
                        Some(by),
                        format!("{} FIRES {weapon} AT {at}", name(by)),
                    )
                } else {
                    return;
                }
            }
            Event::StrikeLanded {
                kind, by, cells, ..
            } if by == player && kind != StrikeKind::Mirv => (
                Ours,
                None,
                format!("OUR {} STRUCK: {cells} CELLS LAID WASTE", weapon(kind)),
            ),
            Event::UnitBought { nation, kind, .. } if nation == player => {
                (Ours, None, format!("{} DELIVERED", unit(kind)))
            }
            Event::UnitDestroyed { owner, kind, .. } if owner == player => {
                (Alarm, None, format!("WE HAVE LOST A {}", unit(kind)))
            }
            Event::TraderSunk { owner, by } if owner == player => (
                Alarm,
                Some(by),
                format!("{} SINKS OUR MERCHANTMAN", name(by)),
            ),
            Event::TraderSunk { owner, by } if by == player => (
                Ours,
                Some(owner),
                format!("MERCHANTMAN OF {} SUNK", name(owner)),
            ),
            Event::NationEliminated { nation, by, gold } => {
                if by == Some(player) {
                    (
                        Ours,
                        Some(nation),
                        format!("{} HAS FALLEN - {gold:.0} GOLD TAKEN", name(nation)),
                    )
                } else {
                    (News, by, format!("{} HAS FALLEN", name(nation)))
                }
            }
            Event::LeaderAlert { nation } => (
                Alarm,
                Some(nation),
                format!("ALL STATIONS: {} HOLDS 60% OF THE LAND", name(nation)),
            ),
            Event::Victory { nation } => (
                News,
                Some(nation),
                format!("{} IS VICTORIOUS", name(nation)),
            ),
            _ => return,
        };
        self.push(world.tick(), tone, about, text);
    }
}
