//! Which one-shot sounds the match calls for: what concerns the player, how
//! repeats merge, what comes first, and the silence a MIRV brings.

use super::{
    bank::Id,
    mixer::{Bus, Message, Shot},
};
use salient_sim::{BuildingId, Event, NationId, StrikeKind};

/// Where things are, in map cells.
pub trait Places {
    fn nation(&self, id: NationId) -> Option<[f32; 2]>;
    fn building(&self, id: BuildingId) -> Option<[f32; 2]>;
    fn cell(&self, cell: u32) -> [f32; 2];
}

/// What the screen shows, for panning and distance.
#[derive(Clone, Copy, Debug, Default)]
pub struct Listener {
    pub centre: [f32; 2],
    /// Half the width and depth of the ground in view.
    pub half: [f32; 2],
}

impl Listener {
    /// Gain, pan and muffling of a sound at `at`, on `bus`.
    pub fn place(&self, at: Option<[f32; 2]>, bus: Bus) -> (f32, f32, f32) {
        let Some(at) = at else { return (1., 0., 0.) };
        let [x, y] = [0, 1].map(|i| (at[i] - self.centre[i]) / self.half[i].max(1.));
        if x.abs() <= 1. && y.abs() <= 1. {
            return (1., x * 0.3, 0.);
        }
        // Off the table's edge: towards its direction, and from further away.
        let length = x.hypot(y).max(1e-3);
        let pan = (x / length) * 0.75;
        match bus {
            // An alarm must stay unmistakable.
            Bus::Alarms => (0.85, pan, 3200.),
            _ => (0.7, pan, 1800.),
        }
    }
}

/// The interface's own small sounds.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Touch {
    /// The commitment lever moving a notch.
    Lever,
    /// A brass key.
    Key,
    /// A file opened or put away.
    Paper,
    /// A switch thrown: the menu.
    Switch,
}

/// One kind of cue, for merging.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Kind {
    Counter,
    Tick,
    Attack,
    Phone,
    Offer,
    Alliance,
    Betrayal,
    Horn,
    Siren,
    Impact,
    Toppled,
    Nearing,
    Lever,
    Key,
    Paper,
    Switch,
    Harbour,
}

const KINDS: usize = Kind::Harbour as usize + 1;

impl Kind {
    /// Seconds during which a repeat is folded into the one before, and
    /// whether faster play stretches that.
    fn merge(self) -> (f32, bool) {
        match self {
            Kind::Counter => (0.15, false),
            Kind::Tick => (1.5, true),
            Kind::Attack => (2., true),
            // Several fronts opening together make one call.
            Kind::Phone => (6., true),
            Kind::Offer | Kind::Alliance | Kind::Betrayal => (3., true),
            Kind::Horn => (9., true),
            // A siren is still winding.
            Kind::Siren => (9., true),
            Kind::Impact => (0.4, false),
            Kind::Toppled => (4., true),
            Kind::Nearing => (10., true),
            Kind::Lever => (0.07, false),
            Kind::Key => (0.05, false),
            Kind::Paper => (0.2, false),
            Kind::Switch => (0.2, false),
            // Its own irregular timing is in [`Cues::harbour`].
            Kind::Harbour => (0., false),
        }
    }
}

/// How bad things are for us.
const CALM: u8 = 0;
const INVADED: u8 = 1;
const LOSING: u8 = 2;
const SPENT: u8 = 3;

/// Game seconds without an invader before the next one is news again.
const FORGET: f32 = 30.;
/// Seconds of silence after a MIRV's last warhead.
const AFTERMATH: f32 = 2.8;

/// Everything remembered between sounds.
pub struct Cues {
    player: NationId,
    /// Real seconds.
    now: f32,
    /// Seconds of game, for what the game's pace decides.
    played: f32,
    speed: f32,
    last: [f32; KINDS],
    /// Who is invading, and when last seen doing it.
    invaders: Vec<(NationId, f32)>,
    alarm: u8,
    /// Kept until the silence a MIRV brings has passed.
    quiet_until: f32,
    in_flight: bool,
    /// When the harbour's bell may next ring, and how often it has.
    bell_at: f32,
    bells: u32,
    defeated: bool,
    won: bool,
    out: Vec<Message>,
}

impl Cues {
    pub fn new(player: NationId) -> Self {
        Self {
            player,
            now: 0.,
            played: 0.,
            speed: 1.,
            last: [f32::NEG_INFINITY; KINDS],
            invaders: Vec::new(),
            alarm: CALM,
            quiet_until: f32::NEG_INFINITY,
            in_flight: false,
            bell_at: 0.,
            bells: 0,
            defeated: false,
            won: false,
            out: Vec::new(),
        }
    }

    /// Advance by `dt` real seconds at `speed` times the game's pace.
    pub fn advance(&mut self, dt: f32, speed: u32, mirv_in_flight: bool) {
        self.now += dt;
        self.played += dt * speed as f32;
        self.speed = speed.max(1) as f32;
        self.in_flight = mirv_in_flight;
    }

    /// Whether a MIRV has silenced everything else.
    pub fn silence(&self) -> bool {
        self.in_flight || self.now < self.quiet_until
    }

    /// What has been called for since last asked.
    pub fn take(&mut self) -> Vec<Message> {
        std::mem::take(&mut self.out)
    }

    /// Whether this kind may sound now; if so it is noted as having done.
    fn fresh(&mut self, kind: Kind) -> bool {
        let (mut window, stretches) = kind.merge();
        if stretches {
            window *= self.speed;
        }
        let at = &mut self.last[kind as usize];
        if self.now - *at < window {
            return false;
        }
        *at = self.now;
        true
    }

    fn shot(&mut self, id: Id, bus: Bus, gain: f32, delay: f32, priority: u8) -> Shot {
        Shot {
            id,
            bus,
            gain,
            pan: 0.,
            muffle: 0.,
            delay,
            priority,
            through_silence: false,
        }
    }

    fn play(&mut self, shot: Shot, at: Option<[f32; 2]>, listener: &Listener) {
        if self.silence() && !shot.through_silence {
            return;
        }
        let (gain, pan, muffle) = listener.place(at, shot.bus);
        self.out.push(Message::Play(Shot {
            gain: shot.gain * gain,
            pan,
            muffle,
            ..shot
        }));
    }

    /// An object in the room: an event sound of ordinary importance.
    fn object(&mut self, id: Id, delay: f32, at: Option<[f32; 2]>, listener: &Listener) {
        let shot = self.shot(id, Bus::Events, 1., delay, 2);
        self.play(shot, at, listener);
    }

    pub fn hear(&mut self, event: &Event, places: &dyn Places, listener: &Listener) {
        let us = self.player;
        // Nothing is noted while silenced, so it can still be said after.
        let silent = self.silence();
        match *event {
            Event::StrikeLaunched {
                kind: StrikeKind::Mirv,
                ..
            } => {
                // Everything else stops, and one low tone sounds.
                self.out.push(Message::Cut);
                self.quiet_until = self.now + 1.;
                let mut tone = self.shot(Id::LowTone, Bus::Alarms, 1., 0.3, 5);
                tone.through_silence = true;
                self.play(tone, None, listener);
            }
            Event::StrikeLanded {
                kind: StrikeKind::Mirv,
                cell,
                ..
            } => {
                self.quiet_until = self.now + AFTERMATH;
                if self.fresh(Kind::Impact) {
                    let mut boom = self.shot(Id::Impact, Bus::Alarms, 1., 0., 5);
                    boom.through_silence = true;
                    self.play(boom, Some(places.cell(cell)), listener);
                }
            }
            _ if silent => {}
            Event::StrikeLaunched { against, cell, .. } if against == Some(us) => {
                if self.fresh(Kind::Siren) {
                    let siren = self.shot(Id::Siren, Bus::Alarms, 1., 0., 4);
                    self.play(siren, Some(places.cell(cell)), listener);
                }
            }
            Event::BuildingStarted { id, nation, .. } if nation == us => {
                if self.fresh(Kind::Counter) {
                    self.object(Id::Counter, 0., places.building(id), listener);
                }
            }
            Event::BuildingFinished { id, nation, .. } if nation == us => {
                if self.fresh(Kind::Tick) {
                    self.object(Id::BrassTick, 0., places.building(id), listener);
                }
            }
            Event::StrikeIntercepted {
                by,
                owner,
                position,
                ..
            } if by == us || owner == us => {
                if self.fresh(Kind::Attack) {
                    // A rattle of guns and the thud of the burst.
                    let at = Some(position);
                    self.object(Id::Snare, 0., at, listener);
                    self.object(Id::HeavyWood, 0.32, at, listener);
                }
            }
            Event::UnitBought { nation, .. } if nation == us => {
                if self.fresh(Kind::Counter) {
                    self.object(Id::Counter, 0., None, listener);
                }
            }
            Event::UnitDestroyed { owner, .. } if owner == us => {
                if self.fresh(Kind::Toppled) {
                    self.object(Id::PieceFalls, 0., None, listener);
                }
            }
            Event::ClusterFormed { nation, .. } if nation == us => {
                if self.fresh(Kind::Tick) {
                    self.object(Id::HeavyWood, 0., None, listener);
                }
            }
            Event::AllianceRejected { from, .. } if from == us => {
                if self.fresh(Kind::Alliance) {
                    self.object(Id::PaperSlip, 0., None, listener);
                }
            }
            Event::WarStarted { attacker, defender } if attacker == us => {
                if self.fresh(Kind::Attack) {
                    let at = places.nation(defender);
                    self.object(Id::Stamp, 0., at, listener);
                    self.object(Id::Snare, 0.42, at, listener);
                }
            }
            Event::AllianceOffered { from, to } if from == us || to == us => {
                if self.fresh(Kind::Offer) {
                    // Our own going out is the fainter.
                    let gain = if to == us { 1. } else { 0.55 };
                    let bell = self.shot(Id::TelegramBell, Bus::Events, gain, 0., 2);
                    self.play(bell, None, listener);
                }
            }
            Event::AllianceFormed { a, b } | Event::AllianceRenewed { a, b }
                if a == us || b == us =>
            {
                if self.fresh(Kind::Alliance) {
                    self.object(Id::WaxSeal, 0., None, listener);
                    self.object(Id::PaperSlip, 0.95, None, listener);
                }
            }
            Event::AllianceBroken { by, other } if by == us || other == us => {
                if self.fresh(Kind::Betrayal) {
                    let at = places.nation(if by == us { other } else { by });
                    self.object(Id::PaperTear, 0., at, listener);
                    self.object(Id::Stamp, 1.05, at, listener);
                    self.object(Id::HeavyWood, 1.05, at, listener);
                }
            }
            Event::Landed { nation, cell, .. } if nation == us => {
                if self.fresh(Kind::Horn) {
                    self.object(Id::ShipHorn, 0., Some(places.cell(cell)), listener);
                }
            }
            Event::LosingLand { nation, to, .. } if nation == us => {
                self.worsen(LOSING, places.nation(to), listener);
            }
            Event::PoolExhausted { nation } if nation == us => {
                let at = self.invaders.last().and_then(|i| places.nation(i.0));
                self.worsen(SPENT, at, listener);
            }
            Event::NationEliminated { nation, .. } if nation == us => self.defeat(listener),
            Event::NationEliminated { nation, .. } => {
                if self.fresh(Kind::Toppled) {
                    self.object(Id::PieceFalls, 0., places.nation(nation), listener);
                }
            }
            Event::LeaderAlert { nation } => {
                if self.fresh(Kind::Nearing) {
                    self.object(Id::LowBell, 0., places.nation(nation), listener);
                }
            }
            Event::Victory { nation } if nation == us => {
                if !std::mem::replace(&mut self.won, true) {
                    let fanfare = self.shot(Id::Trumpet, Bus::Events, 1., 0.2, 4);
                    self.play(fanfare, None, listener);
                }
            }
            Event::Victory { .. } => self.defeat(listener),
            _ => {}
        }
    }

    fn defeat(&mut self, listener: &Listener) {
        if !std::mem::replace(&mut self.defeated, true) {
            let lamp = self.shot(Id::LampClick, Bus::Events, 1., 0.1, 4);
            self.play(lamp, None, listener);
        }
    }

    /// Things have become worse: the telephone again, more insistent.
    fn worsen(&mut self, to: u8, at: Option<[f32; 2]>, listener: &Listener) {
        if to <= self.alarm || self.silence() || self.defeated {
            return;
        }
        self.alarm = to;
        // Not over a call just made.
        let since = self.now - self.last[Kind::Phone as usize];
        let wait = (2.2 - since).max(0.);
        self.last[Kind::Phone as usize] = self.now;
        for delay in [wait, wait + 1.75] {
            let ring = self.shot(Id::TelephoneAgain, Bus::Alarms, 1., delay, 4);
            self.play(ring, at, listener);
        }
    }

    /// Look at who is invading now. The telephone rings once for each new
    /// invasion, and not again while it goes on.
    pub fn watch(&mut self, invaders: &[NationId], places: &dyn Places, listener: &Listener) {
        if self.silence() || self.defeated {
            return;
        }
        let now = self.played;
        self.invaders.retain(|i| now - i.1 < FORGET);
        if self.invaders.is_empty() && invaders.is_empty() {
            self.alarm = CALM;
        }
        for &id in invaders {
            if let Some(known) = self.invaders.iter_mut().find(|i| i.0 == id) {
                known.1 = now;
                continue;
            }
            self.invaders.push((id, now));
            self.alarm = self.alarm.max(INVADED);
            if self.fresh(Kind::Phone) {
                let ring = self.shot(Id::Telephone, Bus::Alarms, 1., 0., 4);
                self.play(ring, places.nation(id), listener);
            }
        }
    }

    pub fn touch(&mut self, touch: Touch) {
        let (kind, id) = match touch {
            Touch::Lever => (Kind::Lever, Id::Ratchet),
            Touch::Key => (Kind::Key, Id::BrassKey),
            Touch::Paper => (Kind::Paper, Id::Dossier),
            Touch::Switch => (Kind::Switch, Id::Switch),
        };
        if self.fresh(kind) {
            let shot = self.shot(id, Bus::Events, 1., 0., 1);
            self.play(shot, None, &Listener::default());
        }
    }

    /// The bell of a port in view, now and then. `loud` is 0 to 1.
    pub fn harbour(&mut self, loud: f32) {
        if loud > 0.05 && self.now >= self.bell_at && self.fresh(Kind::Harbour) {
            // Between 11 and 23 seconds, never in a steady beat.
            self.bells += 1;
            self.bell_at = self.now + 11. + (self.bells * 7 % 13) as f32;
            let bell = self.shot(Id::HarbourBell, Bus::Ambience, loud, 0., 0);
            self.play(bell, None, &Listener::default());
        }
    }
}
