//! The AI opponents (design section 9).
//!
//! The [`Director`] reads the public state of a [`World`] and returns
//! [`Command`]s, exactly as a player would. It is deterministic, spreads its
//! thinking over ticks and gives no nation anything it does not earn.

mod board;
mod diplomacy;
mod economy;
mod geo;
mod naval;
mod profile;
mod strategic;
#[cfg(test)]
mod tests;
mod war;

pub use diplomacy::Stand;
pub use profile::{Difficulty, Personality};

use crate::Pocket;
use crate::StrikeKind;
use crate::balance::TICKS_PER_SECOND;
use crate::command::{Command, check};
use crate::event::Event;
use crate::rng::Rng;
use crate::state::{MAX_NATIONS, NationId, Phase, Target, World};

use board::Board;
use geo::Geo;
use profile::{Skill, Traits};

/// Ticks between looks for pockets.
const POCKET_LOOK: u64 = 5 * TICKS_PER_SECOND as u64;
/// Ticks between one thing noticed and the next.
const NOTICE_GAP: u64 = 2 * TICKS_PER_SECOND as u64;

/// The matters a nation has to see to.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Matter {
    War,
    Treaties,
    Economy,
    Sea,
    Strikes,
    Units,
}

const MATTERS: usize = 6;
/// The order the lesser matters come round in: building most often.
const ROUND: [Matter; 7] = [
    Matter::Economy,
    Matter::War,
    Matter::Sea,
    Matter::Economy,
    Matter::Treaties,
    Matter::Strikes,
    Matter::Units,
];
/// Most nations that think in one tick; the rest wait for the next.
const THOUGHTS_PER_TICK: usize = 3;
/// Seconds of peace a nation keeps after a war of its own...
const REST: u64 = 40;
/// ...until this far into the match, in seconds.
const REST_UNTIL: u64 = 600;
/// An offer is weighed for this many ticks, at least and at most.
const ANSWER_MIN: u32 = 3 * TICKS_PER_SECOND;
const ANSWER_MAX: u32 = 8 * TICKS_PER_SECOND;
/// Ticks of peace from offers the human gets after turning one down.
const HUMAN_REFUSED: u64 = 240 * TICKS_PER_SECOND as u64;
/// Seconds after which even a novice goes for the win.
const ENDGAME: f32 = 1500.0;

/// What a nation is about, for debugging and the interface.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Stance {
    #[default]
    Expanding,
    Building,
    Preparing,
    Attacking,
    Defending,
    Retreating,
    Colonising,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Intent {
    pub stance: Stance,
    /// The nation it is mainly concerned with.
    pub target: Option<NationId>,
    /// One short sentence, such as "Attacking Norrland: its army is spent".
    pub reason: String,
    /// Why it went to war although it would rather be settling land.
    pub exception: Option<&'static str>,
}

type Commands = Vec<(NationId, Command)>;

/// Issues a command if the world would accept it.
fn order(world: &World, out: &mut Commands, id: NationId, command: Command) -> bool {
    let fine = check(world, id, &command).is_ok();
    if fine {
        out.push((id, command));
    }
    fine
}

/// One nation's character and memory.
struct Mind {
    id: NationId,
    personality: Personality,
    traits: Traits,
    skill: Skill,
    rng: Rng,
    /// Tick of the next thought.
    next: u64,
    /// Thoughts so far.
    thoughts: u64,
    /// How much it holds against each nation.
    grudge: [f32; MAX_NATIONS + 1],
    /// Tick before which it will not try the same nation again.
    shun: [u64; MAX_NATIONS + 1],
    /// Tick before which it will not offer that nation an alliance again.
    courted: [u64; MAX_NATIONS + 1],
    /// Tick until which a truce it accepted under pressure is safe.
    truce: [u64; MAX_NATIONS + 1],
    /// Its last answer to each nation's offer.
    answered: [Option<Stand>; MAX_NATIONS + 1],
    /// Its land half a minute to a minute ago, and most recently.
    land_then: [u32; 2],
    /// Consecutive thoughts an attack on each nation has looked bad.
    failing: [u8; MAX_NATIONS + 1],
    /// Tick until which it has given up holding its ground.
    hopeless_until: u64,
    /// No new wars before this: after a serious invasion, or to draw
    /// breath after a war of its own.
    calm_until: u64,
    /// Second at which its appetite for war begins to grow.
    quiet: f32,
    /// Tick before which it will not offer anyone another alliance.
    next_offer: u64,
    /// Tick at which it will have made up its mind about each nation's offer.
    answer_at: [u64; MAX_NATIONS + 1],
    /// Tick before which it holds its fire.
    next_strike: u64,
    /// Volleys sent so far.
    salvos: u64,
    /// Strikes that have been aimed at it.
    hits: u32,
    /// Whether anything has been fired at it, and whether a nuke has.
    struck: bool,
    nuked: bool,
    /// Tick until which it will not ally again with a nation it left for room.
    parted: [u64; MAX_NATIONS + 1],
    /// Tick before which it will not send another invasion fleet.
    next_landing: u64,
    /// The same for settlers.
    next_colony: u64,
    /// The same for another MIRV.
    next_mirv: u64,
    /// Commitment the current wars call for.
    war_commit: u8,
    /// Tick it last gained ground from another nation or began a war.
    last_progress: u64,
    /// Orders in hand, and the tick they were last topped up.
    tokens: f32,
    refilled: u64,
    /// Where the round of lesser matters has got to, and how often each has
    /// had its turn.
    rotor: usize,
    visits: [u64; MATTERS],
    /// Tick from which each invader is perceived; 0 for one not there.
    noticed: [u64; MAX_NATIONS + 1],
    last_noticed: u64,
    /// Ticks it last saw to its war, its units and its slider.
    campaigned: u64,
    last_units: u64,
    last_slider: u64,
    /// Ticks before which it seizes no pocket, and garrisons none of its own.
    next_seize: u64,
    next_guard: u64,
    /// Chance that only attention draws on.
    wits: Rng,
    intent: Intent,
}

impl Mind {
    /// Whether it has taken in that `by`, invading since `since`, is there.
    fn perceives(&self, by: NationId, since: u64, tick: u64) -> bool {
        match self.skill.attention {
            None => tick >= since + self.skill.reaction,
            Some(_) => {
                let at = self.noticed[usize::from(by)];
                at != 0 && tick >= at
            }
        }
    }

    /// Whether the slider may be moved: a great change will not wait.
    fn slider_due(&self, tick: u64, change: u8) -> bool {
        self.skill
            .attention
            .is_none_or(|a| change >= 15 || tick >= self.last_slider + a.slider_every)
    }

    /// How long until it takes something in.
    fn delay(&mut self, later: bool) -> u64 {
        match self.skill.attention {
            None => self.skill.reaction,
            Some(a) => {
                let span = self.wits.range(a.notice[0], a.notice[1] + 1);
                u64::from(span + if later { a.later } else { 0 })
            }
        }
    }

    fn say(&mut self, stance: Stance, target: Option<NationId>, reason: impl FnOnce() -> String) {
        if self.intent.stance != stance || self.intent.target != target {
            self.intent = Intent {
                stance,
                target,
                reason: reason(),
                exception: None,
            };
        }
    }
}

pub struct Director {
    geo: Geo,
    minds: Vec<Mind>,
    human: Option<NationId>,
    board: Board,
    seed: u64,
    spawns_chosen: bool,
    /// Tick before which nobody else troubles the human with an offer.
    human_quiet: u64,
    /// The pockets on the map, as of the last look.
    pockets: Vec<Pocket>,
    /// Tick before which nobody else seizes ground from each nation.
    nibbled: [u64; MAX_NATIONS + 1],
    /// Tick of the last war an opponent opened on each nation.
    warred: [u64; MAX_NATIONS + 1],
}

impl Director {
    pub fn new(seed: u64, difficulty: Difficulty, world: &World, human: Option<NationId>) -> Self {
        let root = Rng::new(seed ^ 0x5A11_E47A_1D00_D1CE);
        let count = world.nations().len();
        // Deal personalities evenly, in a shuffled order.
        let mut deal: Vec<Personality> = (0..count).map(|i| Personality::ALL[i % 4]).collect();
        let mut shuffle = root.fork(0);
        for i in (1..deal.len()).rev() {
            deal.swap(i, shuffle.range(0, i as u32 + 1) as usize);
        }
        let skill = Skill::new(difficulty);
        let minds = (0..count)
            .map(|i| {
                let id = i as NationId + 1;
                let mut rng = root.fork(1 + u64::from(id));
                let traits = Traits::new(deal[i], &mut rng);
                // Each in its own time, so that wars do not start together.
                let quiet = (150.0 + 330.0 * rng.next_f32()) / traits.aggression;
                Mind {
                    id,
                    personality: deal[i],
                    traits,
                    skill,
                    next: 2 + rng.range(0, skill.interval as u32) as u64,
                    rng,
                    quiet,
                    next_offer: 0,
                    answer_at: [0; MAX_NATIONS + 1],
                    next_strike: 0,
                    salvos: 0,
                    hits: 0,
                    struck: false,
                    nuked: false,
                    parted: [0; MAX_NATIONS + 1],
                    thoughts: 0,
                    grudge: [0.0; MAX_NATIONS + 1],
                    shun: [0; MAX_NATIONS + 1],
                    courted: [0; MAX_NATIONS + 1],
                    truce: [0; MAX_NATIONS + 1],
                    answered: std::array::from_fn(|_| None),
                    land_then: [0; 2],
                    failing: [0; MAX_NATIONS + 1],
                    hopeless_until: 0,
                    calm_until: 0,
                    next_landing: 0,
                    next_colony: 0,
                    next_mirv: 0,
                    war_commit: 0,
                    last_progress: 0,
                    tokens: skill.attention.map_or(0.0, |a| a.burst + a.reserve),
                    refilled: 0,
                    rotor: i,
                    visits: [0; MATTERS],
                    noticed: [0; MAX_NATIONS + 1],
                    last_noticed: 0,
                    campaigned: 0,
                    last_units: 0,
                    last_slider: 0,
                    next_seize: 0,
                    next_guard: 0,
                    wits: root.fork(1000 + u64::from(id)),
                    intent: Intent::default(),
                }
            })
            .collect();
        Self {
            geo: Geo::new(world.map()),
            minds,
            human,
            board: Board::default(),
            seed,
            spawns_chosen: false,
            human_quiet: 0,
            pockets: Vec::new(),
            nibbled: [0; MAX_NATIONS + 1],
            warred: [0; MAX_NATIONS + 1],
        }
    }

    /// Overrides the difficulty of one nation, for mixed matches.
    pub fn set_difficulty(&mut self, id: NationId, difficulty: Difficulty) {
        if let Some(mind) = self.mind_mut(id) {
            mind.skill = Skill::new(difficulty);
        }
    }

    pub fn personality(&self, id: NationId) -> Option<Personality> {
        Some(self.mind(id)?.personality)
    }

    /// What a nation is doing and why; `None` for the human.
    pub fn intent(&self, id: NationId) -> Option<&Intent> {
        (self.human != Some(id))
            .then(|| self.mind(id))
            .flatten()
            .map(|m| &m.intent)
    }

    /// How `nation` would answer an offer of alliance from `from` made now;
    /// `None` if it is the human or out of the match.
    pub fn treaty_stand(&self, world: &World, nation: NationId, from: NationId) -> Option<Stand> {
        let mind = self.mind(nation)?;
        let present = |id| world.nation(id).is_some_and(|n| n.alive);
        if self.human == Some(nation) || nation == from || !present(nation) || !present(from) {
            return None;
        }
        let mut board = Board::default();
        board.refresh(world);
        Some(diplomacy::assess(world, &board, mind, from))
    }

    /// The answer `nation` last gave to an offer from `from`, with its reason.
    pub fn last_answer(&self, nation: NationId, from: NationId) -> Option<&Stand> {
        self.mind(nation)?.answered.get(usize::from(from))?.as_ref()
    }

    fn mind(&self, id: NationId) -> Option<&Mind> {
        self.minds.get(usize::from(id).checked_sub(1)?)
    }

    fn mind_mut(&mut self, id: NationId) -> Option<&mut Mind> {
        self.minds.get_mut(usize::from(id).checked_sub(1)?)
    }

    /// The orders of every AI nation due to think. Call once per tick, before
    /// [`World::step`].
    pub fn think(&mut self, world: &World) -> Vec<(NationId, Command)> {
        let mut out = Vec::new();
        match world.phase() {
            Phase::Spawning => {
                if !self.spawns_chosen {
                    self.spawns_chosen = true;
                    self.choose_spawns(world, &mut out);
                }
                return out;
            }
            Phase::Finished { .. } => return out,
            Phase::Running => {}
        }
        self.listen(world);
        let tick = world.tick();
        let count = self.minds.len();
        let mut thought = 0;
        let mut fresh = false;
        // Start somewhere new each tick so that nobody is always last.
        for turn in 0..count {
            if thought == THOUGHTS_PER_TICK {
                break;
            }
            let i = (turn + tick as usize) % count;
            let mind = &mut self.minds[i];
            let alive = world.nations()[i].alive;
            if !alive || self.human == Some(mind.id) || mind.next > tick {
                continue;
            }
            if !fresh {
                fresh = true;
                self.board.refresh(world);
            }
            mind.next = tick + mind.skill.interval;
            mind.thoughts += 1;
            thought += 1;
            if self.board.seconds > ENDGAME {
                mind.skill.finish();
            }
            let id = usize::from(mind.id);
            // What it has not yet noticed, it does not act on. An offer from
            // an invader is notice enough.
            let mut hidden = 0u64;
            if mind.skill.attention.is_some() {
                for by in 1..=count as NationId {
                    let at = mind.noticed[usize::from(by)];
                    let offered = || {
                        let offer = world.relation(mind.id, by).offer;
                        offer.is_some_and(|o| o.0 == by)
                    };
                    if at > tick && !offered() {
                        hidden |= 1 << by;
                    }
                }
            }
            let known = self.board.seen[id].attacked_by;
            self.board.seen[id].attacked_by = known & !hidden;
            let mut ctx = Ctx {
                world,
                board: &self.board,
                geo: &self.geo,
                seed: self.seed,
                out: &mut out,
                human: self.human,
                human_quiet: &mut self.human_quiet,
                pockets: &self.pockets,
                nibbled: &mut self.nibbled,
                warred: &mut self.warred,
                tokens: f32::INFINITY,
                floor: 0.0,
            };
            if mind.skill.attention.is_some() {
                attend(&mut ctx, mind);
            } else {
                let attacked = war::defend(&mut ctx, mind);
                war::campaign(&mut ctx, mind, attacked);
                war::seize(&mut ctx, mind, attacked);
                diplomacy::think(&mut ctx, mind, attacked);
                economy::think(&mut ctx, mind, attacked);
                naval::think(&mut ctx, mind, attacked);
                strategic::think(&mut ctx, mind, attacked);
                strategic::units(&mut ctx, mind, attacked);
            }
            self.board.seen[id].attacked_by = known;
        }
        out
    }

    /// Remembers what the last step did, and wakes whoever was struck.
    fn listen(&mut self, world: &World) {
        let tick = world.tick();
        self.look(world);
        // Pockets come and go slowly; one look serves everyone.
        if tick.is_multiple_of(POCKET_LOOK) {
            self.pockets = world.pockets();
        }
        for event in world.events() {
            match *event {
                Event::WarStarted { attacker, defender } => {
                    // A nation of limited attention has yet to look up.
                    if self
                        .mind(defender)
                        .is_some_and(|m| m.skill.attention.is_none())
                    {
                        self.wake(defender, tick);
                    }
                    if let Some(m) = self.mind_mut(defender) {
                        m.grudge[usize::from(attacker)] += 0.3;
                        // Under attack it looks for help at once.
                        m.next_offer = m.next_offer.min(tick + 5 * u64::from(TICKS_PER_SECOND));
                    }
                }
                Event::StrikeLaunched {
                    against: Some(victim),
                    kind,
                    ..
                } => {
                    if let Some(m) = self.mind_mut(victim) {
                        m.struck = true;
                        m.hits += 1;
                        m.nuked |= kind == StrikeKind::Nuke;
                    }
                }
                Event::BoatLaunched {
                    against: Some(victim),
                    ..
                } => self.wake(victim, tick),
                Event::Landed {
                    nation,
                    against: Some(victim),
                    ..
                } => {
                    if self
                        .mind(victim)
                        .is_some_and(|m| m.skill.attention.is_none())
                    {
                        self.wake(victim, tick);
                    }
                    if let Some(m) = self.mind_mut(victim) {
                        m.grudge[usize::from(nation)] += 0.3;
                    }
                }
                Event::AttackEnded {
                    attacker,
                    target: Target::Nation(_),
                }
                | Event::AttackCancelled {
                    attacker,
                    target: Target::Nation(_),
                } => self.rest(attacker, tick),
                Event::AllianceOffered { from, to } => {
                    // Nobody answers on the instant.
                    if let Some(m) = self.mind_mut(to) {
                        let pause = u64::from(m.rng.range(ANSWER_MIN, ANSWER_MAX));
                        m.answer_at[usize::from(from)] = tick + pause;
                        m.next = m.next.min(tick + pause);
                    }
                }
                Event::AllianceBroken { by, other } => {
                    self.wake(other, tick);
                    for m in &mut self.minds {
                        // Everyone trusts a traitor less; the victim much less.
                        m.grudge[usize::from(by)] += if m.id == other { 2.5 } else { 0.25 };
                    }
                }
                Event::AttackSettled {
                    attacker,
                    target: Target::Nation(t),
                } => {
                    if let Some(m) = self.mind_mut(attacker) {
                        m.shun[usize::from(t)] = tick + 400;
                    }
                    self.rest(attacker, tick);
                }
                Event::AllianceRejected { by, from } if self.human == Some(by) => {
                    // A person's no is remembered, by all of them.
                    self.human_quiet = tick + HUMAN_REFUSED;
                    if let Some(m) = self.mind_mut(from) {
                        m.courted[usize::from(by)] = tick + 3 * HUMAN_REFUSED;
                    }
                }
                Event::AllianceRejected { by, from } => {
                    if let Some(m) = self.mind_mut(from) {
                        m.courted[usize::from(by)] = tick + 1500;
                    }
                }
                _ => {}
            }
        }
        if tick.is_multiple_of(300) {
            for (m, n) in self.minds.iter_mut().zip(world.nations()) {
                m.land_then = [m.land_then[1], n.land];
            }
        }
        // Old quarrels fade.
        if tick.is_multiple_of(100) {
            for m in &mut self.minds {
                for g in &mut m.grudge {
                    *g *= 0.97;
                }
            }
        }
    }

    /// A breath between one war and the next, until late in the match.
    fn rest(&mut self, id: NationId, tick: u64) {
        if tick >= REST_UNTIL * u64::from(TICKS_PER_SECOND) {
            return;
        }
        if let Some(m) = self.mind_mut(id) {
            let pause = (REST as f32 / m.traits.aggression) as u64;
            m.calm_until = m.calm_until.max(tick + pause * u64::from(TICKS_PER_SECOND));
        }
    }

    fn wake(&mut self, id: NationId, tick: u64) {
        if let Some(mind) = self.mind_mut(id) {
            let delay = mind.delay(false);
            mind.next = mind.next.min(tick + delay);
        }
    }

    /// Lets the nations of limited attention catch sight of their invaders,
    /// one after another.
    fn look(&mut self, world: &World) {
        let tick = world.tick().max(1);
        let mut there = [0u64; MAX_NATIONS + 1];
        let mut ashore = [0u64; MAX_NATIONS + 1];
        for a in world.attacks() {
            if let Target::Nation(t) = a.target {
                there[usize::from(t)] |= 1 << a.attacker;
            }
        }
        for l in world.landings() {
            if let Some(t) = l.target {
                ashore[usize::from(t)] |= 1 << l.nation;
            }
        }
        for m in &mut self.minds {
            if m.skill.attention.is_none() {
                continue;
            }
            let id = usize::from(m.id);
            let all = there[id] | ashore[id];
            for by in 1..=MAX_NATIONS as NationId {
                let i = usize::from(by);
                if all >> by & 1 == 0 {
                    m.noticed[i] = 0;
                } else if m.noticed[i] == 0 {
                    // Slower for what comes by sea, or on top of other work.
                    let busy = (all & !(1 << by)) != 0
                        || world.attacks().iter().any(|a| a.attacker == m.id);
                    let by_sea = there[id] >> by & 1 == 0;
                    let at = (tick + m.delay(busy || by_sea)).max(m.last_noticed + NOTICE_GAP);
                    m.noticed[i] = at;
                    m.last_noticed = at;
                    m.next = m.next.min(at);
                }
            }
        }
    }

    /// Swaps AI nations between AI-held spawns to suit their characters.
    fn choose_spawns(&mut self, world: &World, out: &mut Commands) {
        let map = world.map();
        let spawns = &map.spawns;
        let count = self.minds.len().min(spawns.len());
        // Room, coast and rough ground around each spawn.
        let taste: Vec<[f32; 3]> = spawns
            .iter()
            .map(|&[x, y]| {
                let (mut room, mut coast, mut rough, mut seen) = (0.0, 0.0, 0.0, 0.0f32);
                for dy in (-40i32..=40).step_by(8) {
                    for dx in (-40i32..=40).step_by(8) {
                        seen += 1.0;
                        let (nx, ny) = (x as i32 + dx, y as i32 + dy);
                        if nx < 0 || ny < 0 || nx >= map.width as i32 || ny >= map.height as i32 {
                            continue;
                        }
                        let t = map.terrain[map.index(nx as u32, ny as u32)];
                        if t.is_water() {
                            coast += 1.0;
                        } else {
                            room += 1.0;
                            rough += 1.0 - crate::balance::terrain_speed(t);
                        }
                    }
                }
                [room / seen, coast / seen, rough / seen]
            })
            .collect();
        let mut held: Vec<NationId> = (0..spawns.len()).map(|i| world.spawn_holder(i)).collect();
        for i in 0..count {
            let id = i as NationId + 1;
            if self.human == Some(id) {
                continue;
            }
            let score = |s: usize| {
                let [room, coast, rough] = taste[s];
                match self.minds[i].personality {
                    Personality::Expansionist => room,
                    Personality::Merchant => room + coast.min(0.4),
                    Personality::Defender => room + 3.0 * rough,
                    Personality::Opportunist => room,
                }
            };
            let Some(mine) = held.iter().position(|&h| h == id) else {
                continue;
            };
            // Only from nations still to choose, so each settles once.
            let better = (0..spawns.len())
                .filter(|&s| held[s] > id && self.human != Some(held[s]))
                .max_by(|&a, &b| score(a).total_cmp(&score(b)));
            if let Some(best) = better
                && score(best) > score(mine) + 0.05
                && order(world, out, id, Command::PickSpawn(best))
            {
                held.swap(mine, best);
            }
        }
    }
}

/// One thought of a nation with a person's attention: the most pressing
/// matter, a few of the others in their turn, and no more orders than it has.
fn attend(ctx: &mut Ctx, me: &mut Mind) {
    let Some(a) = me.skill.attention else {
        return;
    };
    let world = ctx.world;
    let tick = world.tick();
    let topped = (tick - me.refilled) as f32 * a.per_minute / (60 * TICKS_PER_SECOND) as f32;
    me.tokens = (me.tokens + topped).min(a.burst + a.reserve);
    me.refilled = tick;
    ctx.tokens = me.tokens;

    // An invasion comes before everything, and may draw on the reserve.
    let attacked = war::defend(ctx, me);
    let offered = (1..=world.nations().len() as NationId).any(|o| {
        tick >= me.answer_at[usize::from(o)]
            && world.relation(me.id, o).offer.is_some_and(|x| x.0 == o)
    });
    let pressing = if attacked.is_some() {
        Matter::War
    } else if offered {
        Matter::Treaties
    } else if world.attacks().iter().any(|x| x.attacker == me.id) {
        Matter::War
    } else {
        Matter::Economy
    };
    ctx.floor = if attacked.is_some() { 0.0 } else { a.reserve };
    see_to(ctx, me, pressing, attacked);
    ctx.floor = a.reserve;
    let mut seen = 0;
    // An invader holding out its hand is not left waiting on the rotation.
    if offered && pressing != Matter::Treaties {
        ctx.floor = 0.0;
        see_to(ctx, me, Matter::Treaties, attacked);
        ctx.floor = a.reserve;
        seen = 1;
    }
    for _ in 0..ROUND.len() {
        if seen == a.matters {
            break;
        }
        let matter = ROUND[me.rotor % ROUND.len()];
        me.rotor += 1;
        if matter != pressing && !(offered && matter == Matter::Treaties) {
            see_to(ctx, me, matter, attacked);
            seen += 1;
        }
    }
    me.tokens = ctx.tokens;
}

/// Gives one matter its turn. The count of thoughts it goes by is that of its
/// own turns, so that what it does every so often still comes round.
fn see_to(ctx: &mut Ctx, me: &mut Mind, matter: Matter, attacked: Option<war::Threat>) {
    let tick = ctx.world.tick();
    let (thoughts, interval) = (me.thoughts, me.skill.interval);
    let slot = matter as usize;
    me.visits[slot] += 1;
    me.thoughts = me.visits[slot];
    match matter {
        Matter::War => {
            // Its appetite for war has had all this time to act on.
            me.skill.interval = (tick - me.campaigned).min(600);
            me.campaigned = tick;
            war::campaign(ctx, me, attacked);
            war::seize(ctx, me, attacked);
        }
        Matter::Treaties => diplomacy::think(ctx, me, attacked),
        Matter::Economy => economy::think(ctx, me, attacked),
        Matter::Sea => naval::think(ctx, me, attacked),
        Matter::Strikes => strategic::think(ctx, me, attacked),
        Matter::Units => {
            if me
                .skill
                .attention
                .is_some_and(|a| tick >= me.last_units + a.unit_every)
            {
                me.last_units = tick;
                strategic::units(ctx, me, attacked);
            }
        }
    }
    me.thoughts = thoughts;
    me.skill.interval = interval;
}

/// What one thought works with.
struct Ctx<'a> {
    world: &'a World,
    board: &'a Board,
    geo: &'a Geo,
    seed: u64,
    out: &'a mut Commands,
    human: Option<NationId>,
    human_quiet: &'a mut u64,
    pockets: &'a [Pocket],
    nibbled: &'a mut [u64; MAX_NATIONS + 1],
    warred: &'a mut [u64; MAX_NATIONS + 1],
    /// Orders the thinking nation has in hand, and how many it must leave.
    tokens: f32,
    floor: f32,
}

impl Ctx<'_> {
    fn order(&mut self, id: NationId, command: Command) -> bool {
        let fine = self.tokens - 1.0 >= self.floor && order(self.world, self.out, id, command);
        if fine {
            if let Command::Attack { target } = command {
                self.warred[usize::from(target)] = self.world.tick();
            }
            self.tokens -= 1.0;
        }
        fine
    }

    /// `value` as `me` judges it: off by up to its noise, and steadily so for
    /// a while.
    fn guess(&self, me: &Mind, about: NationId, value: f32) -> f32 {
        let period = self.world.tick() / 250;
        let key = u64::from(me.id) << 40 | u64::from(about) << 32 | period;
        let n = Rng::new(self.seed ^ key).next_f32() * 2.0 - 1.0;
        value * (1.0 + me.skill.noise * n)
    }
}
