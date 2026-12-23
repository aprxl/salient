//! What ambience there should be: from what is under the camera to a gain for
//! each loop. Plain arithmetic, apart from playback.

use super::bank::Id;
use salient_sim::map::Setting;

macro_rules! layers {
    ($($name:ident = $gain:literal),* $(,)?) => {
        /// An ambient loop.
        #[derive(Clone, Copy, Debug, PartialEq, Eq)]
        pub enum Layer { $($name),* }
        impl Layer {
            pub const ALL: &[Layer] = &[$(Layer::$name),*];

            pub fn clip(self) -> Id {
                match self { $(Layer::$name => Id::$name),* }
            }

            /// Its gain when wholly present.
            fn most(self) -> f32 {
                match self { $(Layer::$name => $gain),* }
            }
        }
    };
}

layers!(
    Rumble = 0.6,
    Taiga = 1.0,
    Desert = 0.9,
    Sand = 1.0,
    Tundra = 0.85,
    Ice = 0.9,
    Stream = 1.0,
    Waves = 1.0,
    Gulls = 0.8,
    Factory = 0.9,
    Market = 0.9,
    Geiger = 1.0,
);

pub const LAYERS: usize = Layer::ALL.len();

pub type Gains = [f32; LAYERS];

/// Zoom levels (0 near, 1 whole map) between which the close ambience comes in.
const CLOSE: [f32; 2] = [0.14, 0.36];
/// And those between which the sound of a front does.
const DISTANT: [f32; 2] = [0.5, 0.72];
/// Seconds for a gain to cover 63% of the way to its target; 95% takes three
/// times as long.
const SMOOTHING: f32 = 0.45;

/// What is in view. Shares are of the samples that fell on the map.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Scene {
    pub setting: Setting,
    pub zoom: f32,
    /// Share of the view that is on the map at all.
    pub on_map: f32,
    /// Dry land, frozen rivers included.
    pub land: f32,
    /// Sea and lake water.
    pub sea: f32,
    pub river: f32,
    pub ice: f32,
    pub forest: f32,
    pub sand: f32,
    /// Wasteland of either kind.
    pub waste: f32,
    pub nuclear: f32,
    /// How much of each building is near the middle of the view, 0 to 1.
    pub factory: f32,
    pub port: f32,
    pub market: f32,
    /// Whether there is fighting in view.
    pub front: bool,
}

impl Default for Scene {
    fn default() -> Self {
        Self {
            setting: Setting::Taiga,
            zoom: 1.,
            on_map: 1.,
            land: 1.,
            sea: 0.,
            river: 0.,
            ice: 0.,
            forest: 0.,
            sand: 0.,
            waste: 0.,
            nuclear: 0.,
            factory: 0.,
            port: 0.,
            market: 0.,
            front: false,
        }
    }
}

/// 1 at `near` and closer, 0 at `far` and beyond, smoothly between.
fn within(zoom: f32, [near, far]: [f32; 2]) -> f32 {
    let t = ((far - zoom) / (far - near)).clamp(0., 1.);
    t * t * (3. - 2. * t)
}

/// How close to the ground the view is, 0 to 1.
pub fn closeness(zoom: f32) -> f32 {
    within(zoom, CLOSE)
}

pub fn targets(scene: &Scene) -> Gains {
    let mut out = [0.; LAYERS];
    let close = closeness(scene.zoom) * scene.on_map.clamp(0., 1.);
    // Wasteland has almost nothing left to hear.
    let life = 1. - 0.9 * scene.waste.clamp(0., 1.);
    let mut set = |layer: Layer, share: f32| {
        out[layer as usize] = share.clamp(0., 1.) * layer.most();
    };
    let front = if scene.front {
        within(scene.zoom, DISTANT)
    } else {
        0.
    };
    set(Layer::Rumble, front * (1. - 0.35 * closeness(scene.zoom)));

    // Wind belongs to the land; a little carries out over the water.
    let wind = close * life * (0.3 + 0.7 * scene.land);
    match scene.setting {
        Setting::Taiga => set(Layer::Taiga, wind * (0.6 + 0.8 * scene.forest)),
        Setting::Desert => {
            set(Layer::Desert, wind * (0.9 - 0.3 * scene.sand));
            set(Layer::Sand, close * life * scene.sand * 1.3);
        }
        Setting::Tundra => set(Layer::Tundra, wind * 0.85),
    }
    // Rivers are thin, so a little of one in view is a river close by.
    set(Layer::Ice, close * life * scene.ice * 9.);
    set(Layer::Stream, close * life * scene.river * 8.);
    // Both sea and shore in view make a coast.
    let coast = (scene.sea.min(scene.land) * 4.).clamp(0., 1.);
    set(
        Layer::Waves,
        close * (coast + (scene.sea - 0.6).max(0.)) * (1. - 0.6 * scene.waste),
    );
    set(Layer::Gulls, close * life * coast);
    set(Layer::Factory, close * scene.factory);
    set(Layer::Market, close * scene.market);
    set(Layer::Geiger, close * scene.nuclear * 2.5);
    out
}

/// How loud the harbour's bell should be, when it rings at all.
pub fn harbour(scene: &Scene) -> f32 {
    closeness(scene.zoom) * scene.port.clamp(0., 1.)
}

/// Gains as they glide from one target to the next.
#[derive(Clone, Copy, Debug, Default)]
pub struct Smoother {
    pub gains: Gains,
}

impl Smoother {
    pub fn step(&mut self, targets: &Gains, dt: f32) -> Gains {
        let k = 1. - (-dt.max(0.) / SMOOTHING).exp();
        for (gain, &to) in self.gains.iter_mut().zip(targets) {
            *gain += (to - *gain) * k;
            // Silence is silence, not a very small number.
            if (*gain - to).abs() < 0.003 {
                *gain = to;
            }
        }
        self.gains
    }
}
