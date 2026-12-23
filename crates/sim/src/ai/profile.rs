//! Who a nation is (personality) and how well it plays (difficulty).

use crate::rng::Rng;

/// How well an opponent plays. It never changes what it owns or earns.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Difficulty {
    Easy,
    #[default]
    Normal,
    Hard,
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
}

impl Skill {
    /// The tactics that bring a long match to an end, which every nation
    /// learns eventually. Speed and accuracy stay as they were.
    pub fn finish(&mut self) {
        self.invasions = true;
        self.coalition = true;
        self.fronts = self.fronts.max(2);
        self.max_commit = self.max_commit.max(85);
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
            },
            Difficulty::Normal => Self {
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
            },
            Difficulty::Hard => Self {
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
            },
        }
    }
}
