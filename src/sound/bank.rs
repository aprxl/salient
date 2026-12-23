//! Every sound the game has, and how each is made from its recording: which
//! part is taken, how loud it is set and how it is faded or looped. The files
//! are embedded in the program and never edited.

use super::{
    analysis::{self, Biquad},
    clip::{self, Clip, Wave},
    synth,
};
use std::sync::{
    Arc, OnceLock,
    atomic::{AtomicUsize, Ordering},
};

/// Where the sound of a clip comes from.
#[derive(Clone, Copy)]
pub enum Source {
    File(&'static str, &'static [u8]),
    Made(fn() -> Wave),
}

/// How loud to set it.
#[derive(Clone, Copy, Debug)]
pub enum Level {
    /// Loudness in decibels, as [`analysis::loudness`] measures it.
    Loud(f32),
    /// Peak in decibels; for clicks, too short to have a loudness.
    Peak(f32),
}

#[derive(Clone, Copy, Debug)]
pub enum Cut {
    /// Seconds taken from the source, and the fades at each end.
    Once {
        from: f32,
        length: f32,
        fade_in: f32,
        fade_out: f32,
    },
    /// A seamless loop of `length` seconds, its end crossfaded into its start
    /// over `overlap`.
    Loop {
        from: f32,
        length: f32,
        overlap: f32,
    },
}

pub struct Recipe {
    pub id: Id,
    pub source: Source,
    pub cut: Cut,
    pub level: Level,
}

/// The highest a processed clip may peak.
pub const CEILING_DB: f32 = -3.;

macro_rules! ids {
    ($($name:ident),* $(,)?) => {
        #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
        pub enum Id { $($name),* }
        impl Id {
            pub const ALL: &[Id] = &[$(Id::$name),*];
        }
    };
}

ids!(
    // Objects in the room.
    Counter,
    BrassTick,
    Stamp,
    HeavyWood,
    Snare,
    Telephone,
    TelephoneAgain,
    TelegramBell,
    WaxSeal,
    PaperSlip,
    PaperTear,
    ShipHorn,
    PieceFalls,
    LowBell,
    Trumpet,
    LampClick,
    Siren,
    LowTone,
    Impact,
    // The interface.
    Ratchet,
    BrassKey,
    Dossier,
    Switch,
    // The sparse bell of a harbour.
    HarbourBell,
    // Ambient loops.
    Rumble,
    Taiga,
    Desert,
    Sand,
    Tundra,
    Ice,
    Stream,
    Waves,
    Gulls,
    Factory,
    Market,
    Geiger,
);

macro_rules! file {
    ($name:literal) => {
        Source::File(
            $name,
            include_bytes!(concat!(
                env!("CARGO_MANIFEST_DIR"),
                "/assets/sounds/",
                $name
            )),
        )
    };
}

const fn once(from: f32, length: f32, fade_in: f32, fade_out: f32) -> Cut {
    Cut::Once {
        from,
        length,
        fade_in,
        fade_out,
    }
}

const fn looped(from: f32, length: f32, overlap: f32) -> Cut {
    Cut::Loop {
        from,
        length,
        overlap,
    }
}

const fn recipe(id: Id, source: Source, cut: Cut, level: Level) -> Recipe {
    Recipe {
        id,
        source,
        cut,
        level,
    }
}

/// Seconds of loop kept: long enough not to be heard coming round.
const LOOP: f32 = 22.;

/// One row for each [`Id`], in order.
pub static RECIPES: &[Recipe] = {
    use Level::{Loud, Peak};
    &[
        recipe(
            Id::Counter,
            file!("piece_down.mp3"),
            once(0., 0.2, 0.002, 0.02),
            Peak(-9.),
        ),
        recipe(
            Id::BrassTick,
            file!("metal_hit_01.ogg"),
            once(0., 0.22, 0.002, 0.12),
            Peak(-14.),
        ),
        recipe(
            Id::Stamp,
            file!("stamp.mp3"),
            once(0.47, 0.55, 0.008, 0.15),
            Loud(-20.),
        ),
        recipe(
            Id::HeavyWood,
            file!("wood_slam_04.ogg"),
            once(0.04, 0.35, 0.004, 0.1),
            Loud(-21.),
        ),
        recipe(
            Id::Snare,
            file!("snare.ogg"),
            once(0., 0.35, 0.003, 0.15),
            Loud(-25.),
        ),
        recipe(
            Id::Telephone,
            file!("telephone.mp3"),
            once(0., 1.9, 0.015, 0.25),
            Loud(-17.),
        ),
        recipe(
            Id::TelephoneAgain,
            file!("telephone.mp3"),
            once(3.1, 1.6, 0.015, 0.2),
            Loud(-15.),
        ),
        recipe(
            Id::TelegramBell,
            file!("desk_bell.ogg"),
            once(0.01, 2.2, 0.002, 1.0),
            Loud(-26.),
        ),
        recipe(
            Id::WaxSeal,
            file!("wax_seal.mp3"),
            once(0.2, 1.05, 0.02, 0.15),
            Loud(-24.),
        ),
        recipe(
            Id::PaperSlip,
            file!("paper.ogg"),
            once(8.14, 0.55, 0.02, 0.15),
            Loud(-27.),
        ),
        recipe(
            Id::PaperTear,
            file!("paper_tear.ogg"),
            once(1.83, 1.05, 0.01, 0.1),
            Loud(-20.),
        ),
        recipe(
            Id::ShipHorn,
            file!("ship_horn.ogg"),
            once(0., 7.5, 0.25, 2.0),
            Loud(-24.),
        ),
        recipe(
            Id::PieceFalls,
            file!("piece_falls.mp3"),
            once(0.15, 3.0, 0.01, 0.8),
            Peak(-3.),
        ),
        recipe(
            Id::LowBell,
            file!("low_bell.ogg"),
            once(9.99, 6.0, 0.005, 3.0),
            Loud(-22.),
        ),
        recipe(
            Id::Trumpet,
            file!("trumpet.mp3"),
            once(0., 5.6, 0.03, 1.2),
            Loud(-19.),
        ),
        recipe(
            Id::LampClick,
            file!("lamp_switch.ogg"),
            once(0.07, 0.45, 0.003, 0.1),
            Peak(-5.),
        ),
        recipe(
            Id::Siren,
            Source::Made(synth::siren),
            once(0., 8., 0.01, 0.3),
            Loud(-17.),
        ),
        recipe(
            Id::LowTone,
            Source::Made(synth::low_tone),
            once(0., 6., 0.01, 0.1),
            Loud(-21.),
        ),
        recipe(
            Id::Impact,
            Source::Made(synth::impact),
            once(0., 3., 0.004, 0.3),
            Loud(-21.),
        ),
        recipe(
            Id::Ratchet,
            file!("ratchet.ogg"),
            once(0.785, 0.07, 0.003, 0.02),
            Peak(-19.),
        ),
        recipe(
            Id::BrassKey,
            file!("typewriter_key.ogg"),
            once(0.14, 0.16, 0.003, 0.05),
            Peak(-17.),
        ),
        recipe(
            Id::Dossier,
            file!("paper.ogg"),
            once(5.18, 0.4, 0.02, 0.15),
            Loud(-33.),
        ),
        recipe(
            Id::Switch,
            file!("heavy_switch.ogg"),
            once(1.66, 0.3, 0.003, 0.08),
            Peak(-14.),
        ),
        recipe(
            Id::HarbourBell,
            file!("harbour_bell.mp3"),
            once(0.1, 3.0, 0.004, 1.2),
            Loud(-31.),
        ),
        recipe(
            Id::Rumble,
            Source::Made(|| synth::rumble(LOOP + 3.)),
            looped(0.5, LOOP, 2.),
            Loud(-31.),
        ),
        recipe(
            Id::Taiga,
            file!("taiga_wind.ogg"),
            looped(58., LOOP, 3.),
            Loud(-31.),
        ),
        recipe(
            Id::Desert,
            file!("desert_wind.mp3"),
            looped(40., LOOP, 3.),
            Loud(-31.),
        ),
        recipe(
            Id::Sand,
            Source::Made(|| synth::hiss(LOOP + 3.)),
            looped(0.5, LOOP, 2.),
            Loud(-37.),
        ),
        recipe(
            Id::Tundra,
            file!("tundra_wind.ogg"),
            looped(36., LOOP, 3.),
            Loud(-32.),
        ),
        recipe(
            Id::Ice,
            file!("ice_cracks.mp3"),
            looped(8., LOOP, 2.),
            Loud(-31.),
        ),
        recipe(
            Id::Stream,
            file!("stream.ogg"),
            looped(24., LOOP, 2.),
            Loud(-32.),
        ),
        recipe(
            Id::Waves,
            file!("waves.ogg"),
            looped(2., LOOP, 3.),
            Loud(-30.),
        ),
        recipe(
            Id::Gulls,
            file!("gulls.ogg"),
            looped(34., LOOP, 2.),
            Loud(-34.),
        ),
        recipe(
            Id::Factory,
            file!("factory_hum.ogg"),
            looped(12., 14., 2.),
            Loud(-36.),
        ),
        recipe(
            Id::Market,
            file!("market.ogg"),
            looped(4., 18., 2.),
            Loud(-35.),
        ),
        recipe(
            Id::Geiger,
            Source::Made(|| synth::geiger(LOOP + 2.)),
            looped(0., LOOP, 0.2),
            Peak(-13.),
        ),
    ]
};

/// Press peaks under the ceiling, leaving what is below 70% of it alone.
fn tame(w: &mut Wave) {
    let ceiling = analysis::from_db(CEILING_DB);
    let knee = ceiling * 0.7;
    for s in &mut w.data {
        let x = s.abs();
        if x > knee {
            let over = ((x - knee) / (ceiling - knee)).tanh();
            *s = s.signum() * (knee + (ceiling - knee) * over);
        }
    }
}

/// Take out rumble and offset below hearing.
fn block_offset(w: &mut Wave) {
    for channel in 0..w.channels {
        let mut filter = Biquad::high_pass(w.rate as f32, 25., std::f32::consts::FRAC_1_SQRT_2);
        for s in w.data.iter_mut().skip(channel).step_by(w.channels) {
            *s = filter.run(*s);
        }
    }
}

/// Join the end of `w` to its start so that it goes round without a seam. The
/// result is `w` less the overlap.
pub fn close_loop(w: &Wave, overlap: usize) -> Wave {
    let overlap = overlap.min(w.frames() / 2);
    let length = w.frames() - overlap;
    let mut out = w.slice(0, length);
    for i in 0..overlap {
        // Equal power: the two ends are different noise.
        let angle = (i as f32 / overlap as f32) * std::f32::consts::FRAC_PI_2;
        let (rise, fall) = angle.sin_cos();
        for c in 0..w.channels {
            out.data[i * w.channels + c] =
                w.data[i * w.channels + c] * rise + w.data[(length + i) * w.channels + c] * fall;
        }
    }
    out
}

/// Make one clip from its source.
pub fn build(recipe: &Recipe) -> Result<Wave, String> {
    let (from, length, extra) = match recipe.cut {
        Cut::Once { from, length, .. } => (from, length, 0.),
        Cut::Loop {
            from,
            length,
            overlap,
        } => (from, length, overlap),
    };
    let mut wave = match recipe.source {
        // Nothing past the part wanted is decoded.
        Source::File(name, bytes) => {
            clip::decode(bytes, from + length + extra).map_err(|e| format!("{name}: {e}"))?
        }
        Source::Made(make) => make(),
    };
    block_offset(&mut wave);
    let at = |seconds: f32| (seconds * wave.rate as f32) as usize;
    let mut part = wave.slice(at(from), at(from + length + extra));
    if part.frames() == 0 {
        return Err(format!("{:?}: nothing left after the cut", recipe.id));
    }
    if let Cut::Loop { overlap, .. } = recipe.cut {
        part = close_loop(&part, (overlap * part.rate as f32) as usize);
    }
    let gain = match recipe.level {
        Level::Loud(db) => db - analysis::loudness(&part),
        Level::Peak(db) => db - analysis::db(part.peak()),
    };
    part.scale(analysis::from_db(gain));
    tame(&mut part);
    if let Cut::Once {
        fade_in, fade_out, ..
    } = recipe.cut
    {
        part.fade(fade_in, fade_out);
    }
    Ok(part)
}

/// The clips, filled in as they are decoded. Anything asked for before it is
/// ready is simply not heard.
pub struct Bank {
    clips: Vec<OnceLock<Clip>>,
}

impl Default for Bank {
    fn default() -> Self {
        Self {
            clips: Id::ALL.iter().map(|_| OnceLock::new()).collect(),
        }
    }
}

impl Bank {
    pub fn get(&self, id: Id) -> Option<&Clip> {
        self.clips[id as usize].get()
    }

    pub fn put(&self, id: Id, clip: Clip) {
        // A second copy of the same clip is of no use.
        let _ = self.clips[id as usize].set(clip);
    }

    /// Make every clip on `workers` threads, and wait. A clip that fails is
    /// reported and left silent.
    pub fn load(&self, workers: usize) {
        let next = AtomicUsize::new(0);
        std::thread::scope(|scope| {
            for _ in 0..workers.max(1) {
                scope.spawn(|| {
                    while let Some(recipe) = RECIPES.get(next.fetch_add(1, Ordering::Relaxed)) {
                        match build(recipe) {
                            Ok(wave) => self.put(recipe.id, wave.into_clip()),
                            Err(e) => eprintln!("Salient: sound left out: {e}"),
                        }
                    }
                });
            }
        });
    }

    /// Start loading in the background.
    pub fn load_behind() -> Arc<Bank> {
        let bank = Arc::new(Bank::default());
        let filling = bank.clone();
        std::thread::spawn(move || filling.load(2));
        bank
    }

    /// Bytes of sound held.
    pub fn bytes(&self) -> usize {
        self.clips
            .iter()
            .filter_map(|c| c.get())
            .map(|c| c.data.len() * 2)
            .sum()
    }
}
