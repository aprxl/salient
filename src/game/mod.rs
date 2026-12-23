//! One match: the world, its clock, the player's orders and what the interface
//! remembers about them.

pub mod adapter;
pub mod clock;
pub mod danger;
pub mod feed;
pub mod ground;
pub mod replay;

use clock::Clock;
use feed::Feed;
use replay::Recorder;
pub use salient_sim::ai::Difficulty;
use salient_sim::{
    Attack, CollapseLimit, Command, Event, MatchConfig, NationId, Phase, Refusal, StrikeKind,
    Target, World,
    ai::{Director, Stand},
    balance::TICKS_PER_SECOND,
    check,
    map::{Map, MapConfig},
};
use std::time::{Duration, Instant};

/// The player is always the first nation, drawn in signal red.
pub const PLAYER: NationId = 1;
/// How often trade takings are summed up on the tape.
const TRADE_REPORT_TICKS: u64 = 600;
/// Ticks between samples of the land each nation holds.
const SAMPLE_EVERY: u64 = 50;

pub const DIFFICULTIES: [(Difficulty, &str); 3] = [
    (Difficulty::Easy, "Easy"),
    (Difficulty::Normal, "Normal"),
    (Difficulty::Hard, "Hard"),
];

/// A detonation the map should still show.
#[derive(Clone, Copy, Debug)]
pub struct Blast {
    pub tick: u64,
    pub cell: u32,
    pub kind: StrikeKind,
}

/// A multiple warhead missile, from launch until its last warhead.
#[derive(Clone, Debug)]
pub struct Carrier {
    pub id: u32,
    pub from: [f32; 2],
    pub to: [f32; 2],
    pub launched: u64,
    pub arrives: u64,
    /// Where each warhead falls and on which tick, known once it splits.
    pub warheads: Vec<([f32; 2], u64)>,
}

/// Ticks a detonation stays in the list; the renderer has burnt it out by then.
const BLAST_TICKS: u64 = 200;

/// What the player achieved, for the closing report.
#[derive(Clone, Debug, Default)]
pub struct Tallies {
    pub peak_land: u32,
    pub peak_troops: f32,
    pub built: u32,
    pub conquered: u32,
    pub betrayals: u32,
    pub expeditions: u32,
}

/// A strike shot down, kept long enough to be seen.
#[derive(Clone, Copy, Debug)]
pub struct Intercept {
    pub tick: u64,
    /// The tower that fired, and where the strike burst.
    pub from: [f32; 2],
    pub at: [f32; 2],
}

/// One front we are a party to, followed so that its cost can be told.
#[derive(Clone, Copy, Debug)]
pub struct Front {
    pub attacker: NationId,
    pub defender: NationId,
    pub attacker_losses: f32,
    pub defender_losses: f32,
    pub captured: u32,
}

impl Front {
    fn of(a: &Attack, defender: NationId) -> Self {
        Self {
            attacker: a.attacker,
            defender,
            attacker_losses: a.attacker_losses,
            defender_losses: a.defender_losses,
            captured: a.captured,
        }
    }

    pub fn ours(&self) -> f32 {
        if self.attacker == PLAYER {
            self.attacker_losses
        } else {
            self.defender_losses
        }
    }

    fn theirs(&self) -> f32 {
        if self.attacker == PLAYER {
            self.defender_losses
        } else {
            self.attacker_losses
        }
    }

    /// The note filed when the front closes; `None` if nothing came of it.
    pub fn after_action(&self, name: &str) -> Option<String> {
        if self.ours() + self.theirs() < 1. && self.captured == 0 {
            return None;
        }
        let (what, ground) = if self.attacker == PLAYER {
            (format!("OUR ATTACK ON {name} IS OVER"), "TAKEN")
        } else {
            (format!("{name} ENDS THEIR ATTACK"), "LOST")
        };
        Some(format!(
            "{what}: {} CELLS {ground}, {} OF OURS LOST, {} OF THEIRS",
            self.captured,
            crate::ui::brief(f64::from(self.ours())),
            crate::ui::brief(f64::from(self.theirs())),
        ))
    }
}

/// What we had in the field before a tick, to tell what fell during it.
#[derive(Default)]
struct Field {
    pool: f32,
    /// Boat number and men aboard.
    boats: Vec<(u32, f32)>,
    /// Where and when each of our forces landed, and its men.
    beaches: Vec<(u32, u64, f32)>,
}

impl Field {
    fn of(world: &World) -> Self {
        Self {
            pool: world.nation(PLAYER).map_or(0., |n| n.troops),
            boats: world
                .boats()
                .iter()
                .filter(|b| b.owner == PLAYER)
                .map(|b| (b.id, b.troops))
                .collect(),
            beaches: world
                .landings()
                .iter()
                .filter(|l| l.nation == PLAYER)
                .map(|l| (l.cell, l.landed, l.troops))
                .collect(),
        }
    }

    /// Our losses of a tick: on the fronts, at sea, on beaches, and out of
    /// the army itself when weapons or raiders reach it.
    fn fallen(&self, world: &World, on_fronts: f32) -> f32 {
        let now = Self::of(world);
        let sunk: f32 = world
            .events()
            .iter()
            .filter_map(|e| match *e {
                Event::BoatLost { id, nation: PLAYER } => {
                    self.boats.iter().find(|b| b.0 == id).map(|b| b.1)
                }
                _ => None,
            })
            .sum();
        let ashore: f32 = now
            .beaches
            .iter()
            .filter_map(|l| {
                let was = self.beaches.iter().find(|w| (w.0, w.1) == (l.0, l.1))?;
                Some((was.2 - l.2).max(0.))
            })
            .sum();
        let struck = world.events().iter().any(|e| match *e {
            Event::StrikeLanded { .. } => true,
            Event::BuildingDestroyed { owner, .. } => owner == PLAYER,
            _ => false,
        });
        let raided = world.landings().iter().any(|l| l.target == Some(PLAYER));
        let sent = world
            .events()
            .iter()
            .any(|e| matches!(e, Event::BoatLaunched { nation: PLAYER, .. }));
        // The army's own fall covers the fronts too, so it is not added.
        let army = if (struck || raided) && !sent {
            (self.pool - now.pool).max(0.)
        } else {
            0.
        };
        on_fronts.max(army) + sunk + ashore
    }
}

/// Ticks a burst of flak stays to be drawn.
const BURST_TICKS: u64 = 50;

/// Ticks over which the rate of loss is taken.
const LOSS_WINDOW: usize = 30;

/// Time spent inside `World::step`, AI included.
#[derive(Clone, Copy, Debug, Default)]
pub struct StepCost {
    pub ticks: u32,
    pub total: Duration,
    pub worst: Duration,
}

impl StepCost {
    pub fn average(&self) -> Duration {
        self.total / self.ticks.max(1)
    }
}

/// Real seconds, in ticks at speed 1, that a line about a front's limit stays
/// up, so that it does not flicker near the threshold.
const LIMIT_HOLD: u64 = 2 * TICKS_PER_SECOND as u64;

/// The collapse limit as last told for one front.
#[derive(Clone, Copy, Debug, Default)]
pub struct Held {
    pub limit: Option<CollapseLimit>,
    since: u64,
}

impl Held {
    /// Take in what the world says at `tick`. A new line shows at once; one
    /// that is up stays for `hold` ticks before it changes or goes.
    fn take(&mut self, limit: Option<CollapseLimit>, tick: u64, hold: u64) {
        if limit != self.limit && (self.limit.is_none() || tick - self.since >= hold) {
            *self = Self { limit, since: tick };
        }
    }
}

pub struct Session {
    pub world: World,
    pub clock: Clock,
    pub difficulty: Difficulty,
    director: Director,
    pub blasts: Vec<Blast>,
    pub carriers: Vec<Carrier>,
    pub intercepts: Vec<Intercept>,
    /// Invasions and strikes on us, as of the last tick.
    pub danger: danger::Danger,
    pub feed: Feed,
    pub recorder: Option<Recorder>,
    /// Land share of every nation, one row per sample.
    pub history: Vec<Vec<f32>>,
    /// Gold paid us by trade since the tape last said so.
    trade_takings: f64,
    pub tallies: Tallies,
    pub cost: StepCost,
    /// Orders waiting for the next tick.
    queued: Vec<Command>,
    /// Orders put in other nations' mouths, to stage a scene for a capture.
    pub(crate) scripted: Vec<(NationId, Command)>,
    /// The opponents hold still, so that a scene can be staged.
    pub(crate) passive: bool,
    /// Cells changed since the renderer last looked.
    changed: Vec<u32>,
    contested: Vec<u32>,
    waste: Vec<u8>,
    /// Where each boat was before the last tick, for smooth movement.
    boats_before: Vec<(u32, [f32; 2])>,
    /// Alliances may have changed.
    pub relations_stale: bool,
    /// Tick the player's committed pool last ran out.
    pub exhausted_at: Option<u64>,
    /// Tick the player was eliminated.
    pub fallen_at: Option<u64>,
    /// Events not yet passed to the sound.
    heard: Vec<Event>,
    fronts: Vec<Front>,
    /// By attacker and defender, for the fronts in `fronts`.
    limits: Vec<((NationId, NationId), Held)>,
    /// The painted ground of the clusters, and what it was made from.
    painted: (u64, Vec<crate::render::Patch>),
    /// Our losses in each of the last ticks, newest last.
    fallen: std::collections::VecDeque<f32>,
}

/// Events kept for a listener that never comes, as in captures and tests.
const HEARD: usize = 512;

impl Session {
    pub fn new(config: &MapConfig, difficulty: Difficulty) -> Self {
        Self::from_map(Map::generate(config), difficulty)
    }

    pub fn from_map(map: Map, difficulty: Difficulty) -> Self {
        Self::with_start(map, difficulty, MatchConfig::default().start_gold)
    }

    pub(crate) fn with_start(map: Map, difficulty: Difficulty, start_gold: f64) -> Self {
        let seed = map.seed;
        let mut world = World::new(
            map,
            MatchConfig {
                seed,
                start_gold,
                ..MatchConfig::default()
            },
        );
        // The opponents take their starting positions before the player does.
        let mut director = Director::new(seed, difficulty, &world, Some(PLAYER));
        let choices = director.think(&world);
        world.step(&choices);
        let waste = world.waste().iter().map(|&w| w as u8).collect();
        Self {
            director,
            blasts: Vec::new(),
            carriers: Vec::new(),
            intercepts: Vec::new(),
            danger: Default::default(),
            world,
            clock: Clock::default(),
            difficulty,
            feed: Feed::default(),
            recorder: None,
            history: Vec::new(),
            trade_takings: 0.,
            tallies: Tallies::default(),
            cost: StepCost::default(),
            queued: Vec::new(),
            scripted: Vec::new(),
            passive: false,
            changed: Vec::new(),
            contested: Vec::new(),
            waste,
            boats_before: Vec::new(),
            relations_stale: true,
            exhausted_at: None,
            fallen_at: None,
            heard: Vec::new(),
            fronts: Vec::new(),
            limits: Vec::new(),
            painted: (0, Vec::new()),
            fallen: std::collections::VecDeque::new(),
        }
    }

    /// Troops of ours falling each second, over the last few.
    pub fn losses_per_second(&self) -> f32 {
        let ticks = self.fallen.len().max(1) as f32;
        self.fallen.iter().sum::<f32>() / ticks * TICKS_PER_SECOND as f32
    }

    /// Troops of ours lost in the last few seconds.
    pub fn recent_losses(&self) -> f32 {
        self.fallen.iter().sum()
    }

    /// What is holding back the attack of one nation on another, one of them
    /// ours, steadied for reading.
    pub fn limit(&self, attacker: NationId, defender: NationId) -> Option<CollapseLimit> {
        self.limits
            .iter()
            .find(|l| l.0 == (attacker, defender))
            .and_then(|l| l.1.limit)
    }

    /// The ground each completed cluster stands on.
    pub fn painted(&self) -> &[crate::render::Patch] {
        &self.painted.1
    }

    /// How `nation` would answer an alliance offered now, and why.
    pub fn stand(&self, nation: NationId) -> Option<Stand> {
        self.director.treaty_stand(&self.world, nation, PLAYER)
    }

    /// Follow the fronts we are party to: what falls on them, and the note
    /// when one closes.
    fn follow_fronts(&mut self, field: &Field) {
        let world = &self.world;
        let now: Vec<Front> = world
            .attacks()
            .iter()
            .filter_map(|a| match a.target {
                Target::Nation(d) if a.attacker == PLAYER || d == PLAYER => Some(Front::of(a, d)),
                _ => None,
            })
            .collect();
        let same = |a: &Front, b: &Front| a.attacker == b.attacker && a.defender == b.defender;
        let mut fell = 0.;
        let mut closed: Vec<Front> = self
            .fronts
            .iter()
            .filter(|f| !now.iter().any(|n| same(n, f)))
            .cloned()
            .collect();
        // A war that ended with the defender's fall took their last troops
        // with it, which only the world's final tally has.
        for event in world.events() {
            let Event::NationEliminated { nation, .. } = *event else {
                continue;
            };
            for front in closed.iter_mut().filter(|f| f.defender == nation) {
                let Some(last) = world.front_report(front.attacker, nation) else {
                    continue;
                };
                let before = front.ours();
                front.attacker_losses = last.attacker_losses;
                front.defender_losses = last.defender_losses;
                front.captured = last.captured;
                fell += (front.ours() - before).max(0.);
            }
        }
        for front in &now {
            let before = self.fronts.iter().find(|f| same(f, front));
            fell += (front.ours() - before.map_or(0., Front::ours)).max(0.);
        }
        for gone in &closed {
            let them = if gone.attacker == PLAYER {
                gone.defender
            } else {
                gone.attacker
            };
            let name = world.nation(them).map_or("?", |n| n.name).to_uppercase();
            if let Some(note) = gone.after_action(&name) {
                self.feed
                    .push(world.tick(), feed::Tone::Ours, Some(them), note);
            }
        }
        let hold = LIMIT_HOLD * u64::from(self.clock.speed.max(1));
        self.limits
            .retain(|(key, _)| now.iter().any(|f| (f.attacker, f.defender) == *key));
        for front in &now {
            let key = (front.attacker, front.defender);
            let limit = world.front_report(key.0, key.1).and_then(|r| r.limit);
            let at = match self.limits.iter().position(|l| l.0 == key) {
                Some(at) => at,
                None => {
                    self.limits.push((key, Held::default()));
                    self.limits.len() - 1
                }
            };
            self.limits[at].1.take(limit, world.tick(), hold);
        }
        self.fronts = now;
        self.fallen.push_back(field.fallen(world, fell));
        while self.fallen.len() > LOSS_WINDOW {
            self.fallen.pop_front();
        }
    }

    /// Give an order. It takes effect on the next tick, or at once while the
    /// starting ground is still being chosen.
    pub fn order(&mut self, command: Command) -> Result<(), Refusal> {
        check(&self.world, PLAYER, &command)?;
        match command {
            // Only the latest setting matters.
            Command::SetCommitment(_) => self
                .queued
                .retain(|c| !matches!(c, Command::SetCommitment(_))),
            _ if self.queued.contains(&command) => return Ok(()),
            _ => {}
        }
        self.queued.push(command);
        if self.world.phase() == Phase::Spawning {
            self.step();
        }
        Ok(())
    }

    /// What has happened since last asked, for the sound.
    pub fn take_heard(&mut self) -> Vec<Event> {
        std::mem::take(&mut self.heard)
    }

    /// Whether this order is already waiting for the next tick.
    pub fn pending(&self, command: &Command) -> bool {
        self.queued.contains(command)
    }

    /// The lever's setting, including an order not yet carried out.
    pub fn commitment(&self) -> u8 {
        self.queued
            .iter()
            .rev()
            .find_map(|c| match c {
                Command::SetCommitment(p) => Some(*p),
                _ => None,
            })
            .or_else(|| self.world.nation(PLAYER).map(|n| n.commitment))
            .unwrap_or(50)
    }

    /// Run the ticks due after `dt` real seconds. Returns how many ran.
    pub fn advance(&mut self, dt: f32) -> u32 {
        if self.world.phase() != Phase::Running {
            return 0;
        }
        let due = self.clock.advance(dt);
        for _ in 0..due {
            self.step();
            if self.world.phase() != Phase::Running {
                return due;
            }
        }
        due
    }

    /// One tick, with the player's orders and the opponents'.
    pub fn step(&mut self) {
        let started = Instant::now();
        let mut commands: Vec<(NationId, Command)> =
            self.queued.drain(..).map(|c| (PLAYER, c)).collect();
        let running = self.world.phase() == Phase::Running;
        if running && !self.passive {
            commands.extend(self.director.think(&self.world));
        }
        commands.append(&mut self.scripted);
        self.boats_before.clear();
        self.boats_before
            .extend(self.world.boats().iter().map(|b| (b.id, b.position)));
        let field = Field::of(&self.world);
        self.world.step(&commands);
        let elapsed = started.elapsed();
        if running {
            self.cost.ticks += 1;
            self.cost.total += elapsed;
            self.cost.worst = self.cost.worst.max(elapsed);
        }
        self.absorb();
        self.follow_fronts(&field);
        self.danger.update(&self.world);
        let signature = ground::signature(&self.world);
        if signature != self.painted.0 {
            self.painted = (signature, ground::clusters(&self.world));
        }
    }

    /// Take in what the last step did.
    fn absorb(&mut self) {
        let world = &self.world;
        let changed = world.changed_cells();
        for &cell in changed {
            self.waste[cell as usize] = world.waste()[cell as usize] as u8;
        }
        self.changed.extend_from_slice(changed);
        if let Some(recorder) = &mut self.recorder {
            recorder.record(changed, world.owner(), world.waste());
        }
        let tick = world.tick();
        self.blasts.retain(|b| b.tick + BLAST_TICKS > tick);
        self.intercepts.retain(|i| i.tick + BURST_TICKS > tick);
        self.carriers.retain(|c| {
            c.warheads.iter().map(|w| w.1).max().unwrap_or(c.arrives) + BLAST_TICKS > tick
        });
        if tick.is_multiple_of(TRADE_REPORT_TICKS) && self.trade_takings >= 1. {
            let text = format!(
                "TRADE: {:.0} GOLD TAKEN THIS MINUTE",
                std::mem::take(&mut self.trade_takings)
            );
            self.feed.push(tick, feed::Tone::Ours, None, text);
        }
        if self.heard.len() > HEARD {
            self.heard.clear();
        }
        self.heard.extend_from_slice(world.events());
        for event in world.events() {
            self.feed.report(world, PLAYER, event);
            // A refusal comes with its reason.
            if let Event::AllianceRejected { by, from: PLAYER } = *event
                && let Some(answer) = self.director.last_answer(by, PLAYER)
            {
                let text = format!("\"{}\"", answer.reason.to_uppercase());
                self.feed.push(tick, feed::Tone::Alarm, Some(by), text);
            }
            if let Event::StrikeIntercepted {
                position, tower, ..
            } = *event
            {
                let from = world
                    .building(tower)
                    .map_or(position, |b| adapter::cell_position(world, b.cell));
                let at = position;
                self.intercepts.push(Intercept { tick, from, at });
            }
            match *event {
                Event::StrikeLaunched {
                    id,
                    kind: StrikeKind::Mirv,
                    ..
                } => {
                    if let Some(s) = world.strikes().iter().find(|s| s.id == id) {
                        self.carriers.push(Carrier {
                            id,
                            from: s.origin,
                            to: s.target,
                            launched: s.launched,
                            arrives: s.arrives,
                            warheads: Vec::new(),
                        });
                    }
                }
                Event::MirvSplit { id, by, .. } => {
                    if let Some(c) = self.carriers.iter_mut().find(|c| c.id == id) {
                        c.warheads = world
                            .strikes()
                            .iter()
                            .filter(|s| {
                                s.owner == by && s.kind == StrikeKind::Mirv && s.launched == tick
                            })
                            .map(|s| (s.target, s.arrives))
                            .collect();
                    }
                }
                // The renderer draws a MIRV's own impacts.
                Event::StrikeLanded { kind, cell, .. } if kind != StrikeKind::Mirv => {
                    self.blasts.push(Blast { tick, cell, kind });
                }
                _ => {}
            }
            match *event {
                Event::MatchStarted => {
                    self.recorder = Some(Recorder::new(world.owner(), world.waste()));
                    self.history.push(shares(world));
                }
                Event::AllianceFormed { .. }
                | Event::AllianceEnded { .. }
                | Event::AllianceBroken { .. }
                | Event::NationEliminated { .. } => self.relations_stale = true,
                _ => {}
            }
            match *event {
                Event::PoolExhausted { nation: PLAYER } => self.exhausted_at = Some(tick),
                Event::TradeArrived { from, to, gold, .. } if from == PLAYER || to == PLAYER => {
                    self.trade_takings += gold;
                }
                Event::BuildingStarted { nation: PLAYER, .. } => self.tallies.built += 1,
                Event::BoatLaunched { nation: PLAYER, .. } => self.tallies.expeditions += 1,
                Event::AllianceBroken { by: PLAYER, .. } => self.tallies.betrayals += 1,
                Event::NationEliminated {
                    by: Some(PLAYER), ..
                } => self.tallies.conquered += 1,
                Event::NationEliminated { nation: PLAYER, .. } => self.fallen_at = Some(tick),
                Event::Victory { .. } => {
                    if let Some(recorder) = &mut self.recorder {
                        recorder.close(world.owner(), world.waste());
                    }
                    self.history.push(shares(world));
                }
                _ => {}
            }
        }
        if let Some(me) = world.nation(PLAYER) {
            self.tallies.peak_land = self.tallies.peak_land.max(me.land);
            self.tallies.peak_troops = self.tallies.peak_troops.max(me.troops);
        }
        if world.phase() == Phase::Running && tick.is_multiple_of(SAMPLE_EVERY) {
            self.history.push(shares(world));
        }
    }

    /// Nations attacking the player now, on land or from a beachhead.
    pub fn invaders(&self) -> Vec<NationId> {
        let mut found: Vec<NationId> = self
            .world
            .attacks()
            .iter()
            .filter(|a| a.target == Target::Nation(PLAYER))
            .map(|a| a.attacker)
            .chain(
                self.world
                    .landings()
                    .iter()
                    .filter(|l| l.target == Some(PLAYER))
                    .map(|l| l.nation),
            )
            .collect();
        found.sort_unstable();
        found.dedup();
        found
    }

    /// Whether the player is at war with nothing left to fight with.
    pub fn spent(&self) -> bool {
        let Some(me) = self.world.nation(PLAYER) else {
            return false;
        };
        let fighting = !self.invaders().is_empty()
            || self.world.attacks().iter().any(|a| a.attacker == PLAYER);
        me.alive && fighting && me.committed() < me.max_troops() * 0.01
    }
}

fn shares(world: &World) -> Vec<f32> {
    let land = world.map().land_cells.max(1) as f32;
    world
        .nations()
        .iter()
        .map(|n| n.land as f32 / land)
        .collect()
}

#[cfg(test)]
mod tests {
    #[test]
    fn the_note_on_a_war_that_felled_us_counts_our_last_troops() {
        let mut s = Session::new(
            &MapConfig {
                width: 640,
                height: 400,
                seed: 1,
                setting: Setting::Taiga,
                nations: 22,
            },
            Difficulty::Normal,
        );
        s.order(Command::Begin).expect("begin");
        for _ in 0..900 {
            s.step();
        }
        s.passive = true;
        s.order(Command::SetCommitment(1)).expect("lever");
        let strongest = (2..=s.world.nations().len() as u8)
            .filter(|&n| {
                salient_sim::check(&s.world, n, &Command::Attack { target: PLAYER }).is_ok()
            })
            .max_by(|&a, &b| {
                let troops = |n| s.world.nation(n).map_or(0., |n| n.troops);
                troops(a).total_cmp(&troops(b))
            })
            .expect("a neighbour");
        for tick in 0..3_000 {
            if tick % 100 == 0 {
                s.scripted.push((strongest, Command::SetCommitment(90)));
                s.scripted
                    .push((strongest, Command::Attack { target: PLAYER }));
            }
            s.step();
            if s.fallen_at.is_some() {
                break;
            }
        }
        assert!(s.fallen_at.is_some(), "we should have fallen");
        let last = s
            .world
            .front_report(strongest, PLAYER)
            .expect("the final tally");
        let ours = crate::ui::brief(f64::from(last.defender_losses));
        let note = s
            .feed
            .lines
            .iter()
            .rev()
            .find(|l| l.text.contains("ENDS THEIR ATTACK"))
            .expect("an after-action note");
        assert!(
            note.text.contains(&format!("{ours} OF OURS")),
            "{ours}: {}",
            note.text
        );
    }

    #[test]
    fn a_line_about_a_limit_stays_two_seconds() {
        let mut held = super::Held::default();
        let commit = Some(super::CollapseLimit::CommitMore);
        held.take(commit, 100, 20);
        assert_eq!(held.limit, commit, "a new line shows at once");
        held.take(None, 110, 20);
        assert_eq!(held.limit, commit);
        held.take(commit, 115, 20);
        held.take(None, 119, 20);
        assert_eq!(held.limit, commit);
        held.take(None, 120, 20);
        assert_eq!(held.limit, None);
    }

    #[test]
    fn a_closed_front_is_written_up_only_if_something_came_of_it() {
        let quiet = super::Front {
            attacker: super::PLAYER,
            defender: 2,
            attacker_losses: 0.,
            defender_losses: 0.,
            captured: 0,
        };
        assert_eq!(quiet.after_action("BREVIA"), None);
        let fought = super::Front {
            attacker: 2,
            defender: super::PLAYER,
            attacker_losses: 1_200.,
            defender_losses: 3_400.,
            captured: 57,
        };
        let note = fought.after_action("BREVIA").expect("a note");
        assert!(note.contains("57 CELLS LOST"), "{note}");
        assert!(note.contains("3.4k OF OURS"), "{note}");
    }

    use super::*;
    use salient_sim::map::Setting;

    /// `cargo test --release step_cost -- --ignored --nocapture`
    #[test]
    #[ignore = "a measurement, not a check"]
    fn step_cost_of_a_large_match() {
        let start = Instant::now();
        let mut s = Session::new(
            &MapConfig {
                width: 1280,
                height: 800,
                seed: 1944,
                setting: Setting::Taiga,
                nations: 32,
            },
            Difficulty::Hard,
        );
        println!("world {:?}", start.elapsed());
        s.order(Command::Begin).unwrap();
        for minute in 1..=15 {
            s.cost = StepCost::default();
            for _ in 0..600 {
                s.step();
                s.find_contested();
                s.seen();
            }
            println!(
                "minute {minute}: average {:?} worst {:?} attacks {} alive {} replay {} KB",
                s.cost.average(),
                s.cost.worst,
                s.world.attacks().len(),
                s.world.nations().iter().filter(|n| n.alive).count(),
                s.recorder.as_ref().unwrap().bytes() / 1024,
            );
            if s.world.phase() != Phase::Running {
                break;
            }
        }
    }
}
