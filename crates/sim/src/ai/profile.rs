//! Who a nation is (personality) and how well it plays (difficulty).

use crate::rng::Rng;

/// How well an opponent plays. It never changes what it owns or earns.
///
/// Easy and Normal have a person's attention: they notice things late, see to
/// a few matters at a time and give a limited number of orders a minute. Hard
/// and Brutal see to everything at once.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Difficulty {
    Easy,
    #[default]
    Normal,
    Hard,
    Brutal,
}

/// What one mind can see to. Orders, prices and income are the same for all.
#[derive(Clone, Copy, Debug)]
pub(super) struct Attention {
    /// Matters a thought sees to beyond the most pressing one.
    pub matters: usize,
    /// Orders a minute, over time.
    pub per_minute: f32,
    /// ...and once the match is in its closing stage.
    pub late: f32,
    /// How many it can give at once after a quiet spell...
    pub burst: f32,
    /// ...and as many again that only an invasion may draw on.
    pub reserve: f32,
    /// Ticks before an invasion is noticed, at least and at most.
    pub notice: [u32; 2],
    /// Ticks more for a landing, or when already busy.
    pub later: u32,
    /// Ticks between two looks at its tanks and ships.
    pub unit_every: u64,
    /// Ticks between two changes of the slider, short of a great one.
    pub slider_every: u64,
    /// Seconds between two pockets seized.
    pub seize_every: u64,
}

impl Attention {
    /// The most orders any minute can hold, the closing stage included.
    #[cfg(test)]
    pub(super) const fn cap(&self) -> f32 {
        self.late + self.burst + self.reserve
    }

    pub(super) const NORMAL: Self = Self {
        matters: 2,
        per_minute: 17.0,
        late: 26.0,
        burst: 5.0,
        reserve: 3.0,
        notice: [40, 80],
        later: 40,
        unit_every: 100,
        slider_every: 60,
        seize_every: 150,
    };

    pub(super) const EASY: Self = Self {
        matters: 1,
        per_minute: 11.0,
        late: 20.0,
        burst: 3.0,
        reserve: 2.0,
        notice: [80, 140],
        later: 60,
        unit_every: 200,
        slider_every: 100,
        seize_every: 300,
    };
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Personality {
    Expansionist,
    Merchant,
    Defender,
    Opportunist,
}

impl Personality {
    pub const ALL: [Self; 4] = [
        Self::Expansionist,
        Self::Merchant,
        Self::Defender,
        Self::Opportunist,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Self::Expansionist => "expansionist",
            Self::Merchant => "merchant",
            Self::Defender => "defender",
            Self::Opportunist => "opportunist",
        }
    }
}

/// Weights over the shared utility model. 1.0 is neutral.
#[derive(Clone, Copy, Debug)]
pub(super) struct Traits {
    /// Appetite for war.
    pub aggression: f32,
    /// Weight on gold-earning buildings.
    pub industry: f32,
    /// Weight on population, readiness and outposts.
    pub muster: f32,
    /// Share of strength kept back against neighbours.
    pub caution: f32,
    /// Extra interest in targets that are busy or spent.
    pub opportunism: f32,
    /// Readiness to make and keep alliances.
    pub diplomacy: f32,
    /// Chance to betray when it would pay.
    pub treachery: f32,
}

impl Traits {
    /// A personality's weights with small individual variation.
    pub fn new(personality: Personality, rng: &mut Rng) -> Self {
        let base = match personality {
            Personality::Expansionist => [1.12, 1.0, 1.05, 0.8, 1.0, 0.8, 0.5],
            Personality::Merchant => [0.9, 1.3, 0.95, 1.05, 1.0, 1.25, 0.2],
            Personality::Defender => [0.9, 1.0, 1.1, 1.25, 0.9, 1.15, 0.1],
            Personality::Opportunist => [1.05, 1.05, 1.0, 0.95, 1.5, 0.9, 1.0],
        };
        let mut vary = |v: f32| v * (0.9 + 0.2 * rng.next_f32());
        Self {
            aggression: vary(base[0]),
            industry: vary(base[1]),
            muster: vary(base[2]),
            caution: vary(base[3]),
            opportunism: vary(base[4]),
            diplomacy: vary(base[5]),
            treachery: vary(base[6]),
        }
    }
}

/// What a difficulty changes: speed, accuracy and tactics.
#[derive(Clone, Copy, Debug)]
pub(super) struct Skill {
    /// Ticks between two thoughts.
    pub interval: u64,
    /// Ticks before an invasion is noticed.
    pub reaction: u64,
    /// Relative error in estimates of other nations.
    pub noise: f32,
    /// Highest commitment it will set in an ordinary war.
    pub max_commit: u8,
    /// Strength ratio wanted before attacking.
    pub need: f32,
    /// How readily it acts on an appetite for war.
    pub vigour: f32,
    /// Most attacks it runs at once.
    pub fronts: usize,
    /// Chance a purchase is made when one is due.
    pub diligence: f32,
    /// Places buildings to form clusters and away from the front.
    pub clusters: bool,
    /// Attacks over the sea, not only colonies.
    pub invasions: bool,
    /// Joins against a runaway leader.
    pub coalition: bool,
    /// May turn on an ally.
    pub betrays: bool,
    /// Picks on the distracted and the spent.
    pub punishes: bool,
    /// Uses tanks, warships and strikes.
    pub strikes: bool,
    /// Missiles sent at once, at most.
    pub salvo: u32,
    /// Seconds between volleys, beyond what the silos need.
    pub strike_pause: u32,
    /// Times the price of a strike it wants in hand before firing.
    pub reserve: f32,
    /// Silos it cares to build.
    pub silos: u16,
    /// `None` sees to everything, at once.
    pub attention: Option<Attention>,
    /// Attackers one victim may have at once, short of the closing stage.
    /// `None` leaves it to the looser rule of the opening.
    pub max_attackers: Option<u32>,
}

impl Skill {
    /// The tactics that bring a long match to an end, which every nation
    /// learns eventually. Speed and accuracy stay as they were.
    pub fn finish(&mut self) {
        self.invasions = true;
        self.coalition = true;
        self.fronts = self.fronts.max(2);
        self.max_commit = self.max_commit.max(85);
        // With the match nearly decided there is less to distract anyone,
        // and every mind is on finishing it.
        if let Some(a) = &mut self.attention {
            a.per_minute = a.per_minute.max(a.late);
            self.vigour = self.vigour.max(0.85);
            self.need = self.need.min(1.45);
        }
    }

    pub fn new(difficulty: Difficulty) -> Self {
        match difficulty {
            Difficulty::Easy => Self {
                interval: 40,
                reaction: 60,
                noise: 0.35,
                max_commit: 70,
                need: 2.0,
                vigour: 0.5,
                fronts: 1,
                diligence: 0.45,
                clusters: false,
                invasions: false,
                coalition: false,
                betrays: false,
                punishes: false,
                strikes: false,
                salvo: 1,
                strike_pause: 100,
                reserve: 2.5,
                silos: 1,
                attention: Some(Attention::EASY),
                max_attackers: Some(1),
            },
            // The tactics of Hard, with one person's attention to spend on
            // them.
            Difficulty::Normal => Self {
                salvo: 1,
                strike_pause: 25,
                need: 1.55,
                vigour: 0.65,
                attention: Some(Attention::NORMAL),
                max_attackers: Some(2),
                ..Self::new(Difficulty::Hard)
            },
            Difficulty::Hard => Self {
                interval: 24,
                reaction: 25,
                noise: 0.24,
                max_commit: 80,
                need: 1.45,
                vigour: 0.85,
                fronts: 2,
                diligence: 0.65,
                clusters: true,
                invasions: true,
                coalition: true,
                betrays: true,
                punishes: true,
                strikes: true,
                salvo: 2,
                strike_pause: 12,
                reserve: 1.2,
                silos: 3,
                attention: None,
                max_attackers: None,
            },
            Difficulty::Brutal => Self {
                interval: 8,
                reaction: 4,
                noise: 0.04,
                max_commit: 95,
                need: 1.3,
                vigour: 1.15,
                fronts: 3,
                diligence: 1.0,
                clusters: true,
                invasions: true,
                coalition: true,
                betrays: true,
                punishes: true,
                strikes: true,
                salvo: 5,
                strike_pause: 0,
                reserve: 1.0,
                silos: 5,
                attention: None,
                max_attackers: None,
            },
        }
    }
}
