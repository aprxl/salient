//! What the renderer draws, in its own terms. The game adapts its world state
//! to these; nothing here depends on simulation internals.
//!
//! Positions are in map-cell coordinates: `[0.5, 0.5]` is the centre of the
//! first cell, x grows east and y grows south (towards the viewer).

/// Highest number of nations the palette and relation tables hold.
pub const MAX_NATIONS: usize = 60;

/// Wasteland values in [`TerritoryView::waste`].
pub const WASTE_NONE: u8 = 0;
pub const WASTE_LAND: u8 = 1;
pub const WASTE_NUCLEAR: u8 = 2;

/// The territory grids, row-major like the map's.
#[derive(Clone, Copy)]
pub struct TerritoryView<'a> {
    /// 0 = nobody, 1..=60 = nations.
    pub owner: &'a [u8],
    /// One of the `WASTE_*` values per cell.
    pub waste: &'a [u8],
    /// Cells whose owner or waste changed since the previous update. Ignored
    /// by the first update, which uploads everything.
    pub changed: &'a [u32],
    /// Cells being fought over that did not change hands. They glow like
    /// freshly captured ones.
    pub contested: &'a [u32],
}

/// Which pairs of nations are allied.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Relations {
    allies: [u64; MAX_NATIONS + 1],
}

impl Default for Relations {
    fn default() -> Self {
        Self {
            allies: [0; MAX_NATIONS + 1],
        }
    }
}

impl Relations {
    /// Mark `a` and `b` as allied, or not. Out-of-range ids are ignored.
    pub fn set_allied(&mut self, a: u8, b: u8, allied: bool) {
        let (a, b) = (usize::from(a), usize::from(b));
        if a == 0 || b == 0 || a == b || a > MAX_NATIONS || b > MAX_NATIONS {
            return;
        }
        for (x, y) in [(a, b), (b, a)] {
            if allied {
                self.allies[x] |= 1 << y;
            } else {
                self.allies[x] &= !(1 << y);
            }
        }
    }

    pub fn allied(&self, a: u8, b: u8) -> bool {
        self.allies
            .get(usize::from(a))
            .is_some_and(|row| b < 64 && row & (1 << b) != 0)
    }

    pub(crate) fn rows(&self) -> &[u64; MAX_NATIONS + 1] {
        &self.allies
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MarkerKind {
    Factory,
    Port,
    Market,
    Bank,
    City,
    Base,
    Hospital,
    Outpost,
    Silo,
    Tank,
    Warship,
    /// An unclaimed or chosen starting position.
    Spawn,
    FlakTower,
}

/// A building, unit or spawn pole.
#[derive(Clone, Copy, Debug)]
pub struct Marker {
    pub pos: [f32; 2],
    pub kind: MarkerKind,
    pub nation: u8,
    /// Shown as pips; 0 shows none.
    pub level: u16,
    /// `Some(0.0..1.0)` while under construction.
    pub progress: Option<f32>,
    /// `Some(0.0..=1.0)` for damageable units.
    pub health: Option<f32>,
    pub selected: bool,
    /// Part of a cluster of three.
    pub cluster: bool,
    /// Stood back while something else is being judged.
    pub faded: bool,
    /// Units only: direction faced, in radians from +x towards +y.
    pub heading: f32,
    /// Which tank or warship, so that a click can find the model.
    pub unit: u32,
    /// Units only: its guns are going.
    pub firing: bool,
    /// The player's own.
    pub ours: bool,
    /// Someone else's and of no concern just now: a dot at mid zoom, nothing
    /// from the whole map.
    pub quiet: bool,
}

impl Marker {
    pub fn new(pos: [f32; 2], kind: MarkerKind, nation: u8) -> Self {
        Self {
            pos,
            kind,
            nation,
            level: 0,
            progress: None,
            health: None,
            selected: false,
            cluster: false,
            faded: false,
            unit: 0,
            heading: 0.,
            firing: false,
            ours: false,
            quiet: false,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CounterKind {
    TradeBoat,
    Trader,
    TroopBoat,
}

/// A small flat counter moving over the map.
#[derive(Clone, Copy, Debug)]
pub struct Counter {
    pub pos: [f32; 2],
    pub kind: CounterKind,
    pub nation: u8,
    pub selected: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Warhead {
    Missile,
    Nuke,
}

/// A missile or nuke in flight.
#[derive(Clone, Copy, Debug)]
pub struct Arc {
    pub from: [f32; 2],
    pub to: [f32; 2],
    /// Renderer time of launch.
    pub launched: f32,
    /// Seconds from launch to impact.
    pub flight: f32,
    pub warhead: Warhead,
}

/// A detonation, drawn from `started` until it has burnt out.
#[derive(Clone, Copy, Debug)]
pub struct Explosion {
    pub at: [f32; 2],
    pub started: f32,
    /// Blast radius in cells.
    pub radius: f32,
    pub warhead: Warhead,
}

/// One warhead of a MIRV.
#[derive(Clone, Copy, Debug)]
pub struct Submunition {
    pub at: [f32; 2],
    /// Extra seconds after the nominal arrival.
    pub delay: f32,
}

/// A multiple warhead missile: rises on one arc, splits above `to` and
/// carpets the targets. The renderer draws the impacts itself.
#[derive(Clone, Debug)]
pub struct Mirv {
    pub from: [f32; 2],
    pub to: [f32; 2],
    pub launched: f32,
    /// Seconds from launch to the first impacts.
    pub flight: f32,
    pub warheads: Vec<Submunition>,
    /// Blast radius of each warhead in cells.
    pub radius: f32,
}

/// A planned or ongoing movement path.
#[derive(Clone, Debug)]
pub struct PathLine {
    pub points: Vec<[f32; 2]>,
    pub nation: u8,
}

/// How a patch of ground is painted.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Wash {
    /// A building there would join others: a light wash.
    Join,
    /// A building there would complete or extend a cluster.
    Complete,
    /// The ground a completed cluster stands on, in its kind's colour.
    Cluster,
    /// The ground our Flak Towers watch between them.
    Cover,
}

/// One square of painted ground. Its corners say how far inside the painted
/// shape they are, in about cells, so that the outline runs smoothly between
/// them.
#[repr(C)]
#[derive(Clone, Copy, Debug, bytemuck::Pod, bytemuck::Zeroable)]
pub struct Patch {
    /// The corner nearest the map's origin, in cells.
    pub cell: [f32; 2],
    pub size: f32,
    /// Wash and building kind.
    info: u32,
    /// At low x low y, high x low y, low x high y, high x high y.
    inside: [f32; 4],
    /// The same for whatever else is painted here and may take precedence.
    other: [f32; 4],
}

impl Patch {
    pub const ATTRIBUTES: [wgpu::VertexAttribute; 5] = wgpu::vertex_attr_array![
        0 => Float32x2, 1 => Float32, 2 => Uint32, 3 => Float32x4, 4 => Float32x4
    ];

    pub fn new(
        cell: [f32; 2],
        size: f32,
        wash: Wash,
        kind: MarkerKind,
        inside: [f32; 4],
        other: [f32; 4],
    ) -> Self {
        Self {
            cell,
            size,
            info: wash as u32 | (kind as u32) << 8,
            inside,
            other,
        }
    }
}

/// A round fired this instant.
#[derive(Clone, Copy, Debug)]
pub struct Shot {
    pub from: [f32; 2],
    pub to: [f32; 2],
}

/// A strike shot down: tracers from a tower and a puff in the air.
#[derive(Clone, Copy, Debug)]
pub struct Burst {
    pub from: [f32; 2],
    pub at: [f32; 2],
    /// Renderer time of the interception.
    pub started: f32,
}

/// Everything besides the grids, as of this frame.
#[derive(Clone, Debug, Default)]
pub struct Overlay {
    pub markers: Vec<Marker>,
    pub counters: Vec<Counter>,
    pub arcs: Vec<Arc>,
    pub mirvs: Vec<Mirv>,
    pub explosions: Vec<Explosion>,
    pub paths: Vec<PathLine>,
    pub patches: Vec<Patch>,
    pub shots: Vec<Shot>,
    pub bursts: Vec<Burst>,
}
