//! Low-poly trees, rocks and tufts, instanced over the ground when the view is
//! close enough to tell them apart.

use super::{
    field::Heightfield,
    noise::{fbm, unit},
    terrain::Visible,
};
use salient_sim::map::{Map, Setting, Terrain};
use std::collections::HashMap;
use std::collections::hash_map::Entry;
use wgpu::util::DeviceExt;

const CHUNK: u32 = 64;
/// Pixels a unit-sized object must cover before it is drawn.
const FADE_IN_PIXELS: f32 = 4.5;

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
pub struct ModelVertex {
    position: [f32; 3],
    normal: [f32; 3],
    color: [f32; 3],
}

impl ModelVertex {
    pub const ATTRIBUTES: [wgpu::VertexAttribute; 3] =
        wgpu::vertex_attr_array![0 => Float32x3, 1 => Float32x3, 2 => Float32x3];
}

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
pub struct Plant {
    position: [f32; 3],
    scale: f32,
    angle: f32,
    shade: f32,
}

impl Plant {
    pub const ATTRIBUTES: [wgpu::VertexAttribute; 4] = wgpu::vertex_attr_array![
        3 => Float32x3, 4 => Float32, 5 => Float32, 6 => Float32
    ];
}

const PINE: usize = 0;
const BUSH: usize = 1;
const ROCK: usize = 2;
const SLAB: usize = 3;
const SCRUB: usize = 4;
const TUFT: usize = 5;
const FROSTED: usize = 6;
const KINDS: usize = 7;

struct Model(Vec<ModelVertex>);

impl Model {
    fn triangle(&mut self, p: [[f32; 3]; 3], color: [u8; 3]) {
        let u: [f32; 3] = std::array::from_fn(|i| p[1][i] - p[0][i]);
        let v: [f32; 3] = std::array::from_fn(|i| p[2][i] - p[0][i]);
        let n = [
            u[1] * v[2] - u[2] * v[1],
            u[2] * v[0] - u[0] * v[2],
            u[0] * v[1] - u[1] * v[0],
        ];
        let length = (n[0] * n[0] + n[1] * n[1] + n[2] * n[2]).sqrt().max(1e-6);
        let color = color.map(|c| (f32::from(c) / 255.).powf(2.2));
        for position in p {
            self.0.push(ModelVertex {
                position,
                normal: n.map(|c| c / length),
                color,
            });
        }
    }

    /// A cone from a ring at `base` to a point `height` above it.
    fn cone(&mut self, base: f32, radius: f32, height: f32, sides: u32, color: [u8; 3]) {
        for i in 0..sides {
            let at = |k: u32| {
                let a = k as f32 / sides as f32 * std::f32::consts::TAU;
                [a.cos() * radius, base, a.sin() * radius]
            };
            self.triangle([at(i), [0., base + height, 0.], at(i + 1)], color);
        }
    }

    /// A lumpy octahedron.
    fn lump(&mut self, centre: [f32; 3], radius: [f32; 3], seed: u32, color: [u8; 3]) {
        let mut points = Vec::new();
        for (i, axis) in [
            [1., 0., 0.],
            [0., 0., 1.],
            [-1., 0., 0.],
            [0., 0., -1.],
            [0., 1., 0.],
            [0., -1., 0.],
        ]
        .into_iter()
        .enumerate()
        {
            let k = 0.75 + 0.5 * unit(i as i32, seed as i32, 3);
            points.push(std::array::from_fn(|a| centre[a] + axis[a] * radius[a] * k));
        }
        for i in 0..4 {
            let (a, b) = (points[i], points[(i + 1) % 4]);
            self.triangle([a, points[4], b], color);
            self.triangle([b, points[5], a], color);
        }
    }
}

fn models(setting: Setting) -> [Vec<ModelVertex>; KINDS] {
    let rock = match setting {
        Setting::Taiga => [142, 136, 126],
        Setting::Desert => [180, 128, 88],
        Setting::Tundra => [136, 136, 140],
    };
    std::array::from_fn(|kind| {
        let mut m = Model(Vec::new());
        match kind {
            PINE => {
                m.cone(0., 0.09, 0.45, 4, [96, 66, 42]);
                m.cone(0.25, 0.48, 0.75, 7, [48, 82, 52]);
                m.cone(0.66, 0.37, 0.66, 7, [58, 96, 60]);
                m.cone(1.02, 0.25, 0.55, 7, [74, 112, 68]);
            }
            BUSH => {
                m.lump([0., 0.34, 0.], [0.42, 0.34, 0.42], 1, [96, 116, 64]);
                m.lump([0.24, 0.24, 0.14], [0.26, 0.22, 0.26], 2, [116, 132, 72]);
            }
            ROCK => {
                m.lump([0., 0.16, 0.], [0.45, 0.32, 0.38], 4, rock);
                m.lump([0.34, 0.06, 0.2], [0.2, 0.16, 0.2], 5, rock);
            }
            SLAB => {
                m.lump([0., 0.2, 0.], [0.7, 0.3, 0.42], 6, [186, 116, 76]);
                m.lump([0.06, 0.52, 0.], [0.42, 0.16, 0.3], 7, [204, 138, 90]);
            }
            SCRUB => {
                for i in 0..5 {
                    let a = i as f32 * 1.26;
                    let (x, z) = (a.cos() * 0.2, a.sin() * 0.2);
                    m.triangle(
                        [[x * 0.3, 0., z * 0.3], [x * 2., 0.34, z * 2.], [z, 0., -x]],
                        [120, 120, 66],
                    );
                }
            }
            TUFT => {
                for i in 0..4 {
                    let a = i as f32 * 1.7;
                    let (x, z) = (a.cos() * 0.18, a.sin() * 0.18);
                    m.triangle(
                        [
                            [x - 0.05, 0., z],
                            [x * 1.9, 0.36, z * 1.9],
                            [x + 0.05, 0., z],
                        ],
                        [150, 132, 78],
                    );
                }
            }
            _ => {
                m.cone(0., 0.08, 0.4, 4, [96, 70, 48]);
                m.cone(0.22, 0.34, 0.62, 6, [70, 98, 74]);
                m.cone(0.62, 0.24, 0.52, 6, [196, 208, 210]);
            }
        }
        m.0
    })
}

/// What may grow on a cell: model, chance per cell and size.
fn flora(setting: Setting, terrain: Terrain) -> &'static [(usize, f32, f32)] {
    use Setting::{Desert, Taiga, Tundra};
    use Terrain::*;
    match (setting, terrain) {
        (Taiga, Forest) => &[(PINE, 0.85, 1.0), (BUSH, 0.08, 0.7)],
        (Taiga, Plains) => &[
            (PINE, 0.008, 0.8),
            (BUSH, 0.03, 0.55),
            (TUFT, 0.17, 0.9),
            (ROCK, 0.008, 0.45),
        ],
        (Taiga, Hills) => &[(PINE, 0.07, 0.85), (ROCK, 0.035, 0.8)],
        (_, Mountain) => &[(ROCK, 0.09, 0.75)],
        (Desert, Sand) => &[(SCRUB, 0.016, 0.9), (ROCK, 0.006, 0.55), (TUFT, 0.012, 0.8)],
        (Desert, Sandstone) => &[(SLAB, 0.035, 1.4), (ROCK, 0.04, 0.9), (SCRUB, 0.01, 0.8)],
        (Desert, Forest | Plains) => &[(SCRUB, 0.13, 1.1), (BUSH, 0.02, 0.6)],
        (Desert, Hills) => &[(ROCK, 0.07, 1.1), (SLAB, 0.01, 1.0)],
        (Tundra, Plains | RedGrass) => &[(TUFT, 0.08, 0.9), (ROCK, 0.003, 0.55)],
        (Tundra, Forest) => &[(FROSTED, 0.4, 0.8), (TUFT, 0.1, 0.8)],
        (Tundra, Hills) => &[(TUFT, 0.07, 0.9), (ROCK, 0.035, 0.8)],
        (Tundra, Snow) => &[(ROCK, 0.01, 0.7), (FROSTED, 0.003, 0.7)],
        _ => &[],
    }
}

struct Patch {
    buffers: [Option<(wgpu::Buffer, u32)>; KINDS],
}

pub struct Scatter {
    mesh: wgpu::Buffer,
    ranges: [std::ops::Range<u32>; KINDS],
    patches: HashMap<[u32; 2], Patch>,
    drawn: Vec<[u32; 2]>,
}

impl Scatter {
    pub fn new(device: &wgpu::Device, setting: Setting) -> Self {
        let models = models(setting);
        let mut vertices = Vec::new();
        let ranges = std::array::from_fn(|i| {
            let start = vertices.len() as u32;
            vertices.extend_from_slice(&models[i]);
            start..vertices.len() as u32
        });
        Self {
            mesh: device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some("vegetation models"),
                contents: bytemuck::cast_slice(&vertices),
                usage: wgpu::BufferUsages::VERTEX,
            }),
            ranges,
            patches: HashMap::new(),
            drawn: Vec::new(),
        }
    }

    /// The distance at which vegetation has faded out entirely.
    pub fn range(focal: f32) -> f32 {
        focal / FADE_IN_PIXELS
    }

    /// Plant any chunk that has come within range.
    pub fn prepare(
        &mut self,
        device: &wgpu::Device,
        map: &Map,
        heights: &Heightfield,
        visible: &[Visible],
        focal: f32,
    ) {
        let range = Self::range(focal);
        self.drawn.clear();
        // Planting a chunk takes under a millisecond; a few per frame avoids a
        // hitch when a whole screenful comes into range at once.
        let mut budget = 6;
        for v in visible.iter().filter(|v| v.distance < range) {
            if let Entry::Vacant(patch) = self.patches.entry(v.chunk) {
                if budget == 0 {
                    continue;
                }
                budget -= 1;
                patch.insert(plant(device, map, heights, v.chunk));
            }
            self.drawn.push(v.chunk);
        }
    }

    /// Plant everything within range at once, for captures.
    pub fn is_complete(&self, visible: &[Visible], focal: f32) -> bool {
        visible
            .iter()
            .filter(|v| v.distance < Self::range(focal))
            .all(|v| self.patches.contains_key(&v.chunk))
    }

    pub fn draw(&self, pass: &mut wgpu::RenderPass<'_>) {
        pass.set_vertex_buffer(0, self.mesh.slice(..));
        for chunk in &self.drawn {
            let Some(patch) = self.patches.get(chunk) else {
                continue;
            };
            for (buffer, range) in patch.buffers.iter().zip(&self.ranges) {
                if let Some((buffer, count)) = buffer {
                    pass.set_vertex_buffer(1, buffer.slice(..));
                    pass.draw(range.clone(), 0..*count);
                }
            }
        }
    }
}

/// The share of forest in the country around a cell.
fn wooded(map: &Map, x: u32, y: u32) -> f32 {
    let mut forest = 0;
    for dy in [-5, -2, 1, 4] {
        for dx in [-5, -2, 1, 4] {
            let nx = x.saturating_add_signed(dx).min(map.width - 1);
            let ny = y.saturating_add_signed(dy).min(map.height - 1);
            forest += u32::from(map.terrain[map.index(nx, ny)] == Terrain::Forest);
        }
    }
    forest as f32 / 16.
}

fn plant(device: &wgpu::Device, map: &Map, heights: &Heightfield, chunk: [u32; 2]) -> Patch {
    let mut lists: [Vec<Plant>; KINDS] = std::array::from_fn(|_| Vec::new());
    let seed = map.seed as u32;
    for y in chunk[1] * CHUNK..((chunk[1] + 1) * CHUNK).min(map.height) {
        for x in chunk[0] * CHUNK..((chunk[0] + 1) * CHUNK).min(map.width) {
            let (ix, iy) = (x as i32, y as i32);
            // Look up a wandering neighbour so woods have ragged edges.
            let wander = |salt| (unit(ix, iy, seed ^ salt) - 0.5) * 2.4;
            let sx = (x as f32 + 0.5 + wander(91)).clamp(0., map.width as f32 - 1.) as u32;
            let sy = (y as f32 + 0.5 + wander(92)).clamp(0., map.height as f32 - 1.) as u32;
            let terrain = map.terrain[map.index(sx, sy)];
            if map.terrain[map.index(x, y)].is_water() {
                continue;
            }
            let clump = fbm(x as f32 / 7., y as f32 / 7., 3, seed ^ 77);
            let wooded = wooded(map, sx, sy);
            for (slot, &(kind, chance, size)) in flora(map.setting, terrain).iter().enumerate() {
                let salt = seed ^ ((slot as u32 + 1) * 1013);
                // Sparse things gather in drifts.
                let tree = kind == PINE || kind == FROSTED;
                // Woods thin and shorten towards their edges.
                let (chance, size) = if tree && terrain == Terrain::Forest {
                    let core = ((wooded - 0.2) / 0.65).clamp(0., 1.);
                    (
                        chance * (0.08 + 0.92 * core * core),
                        size * (0.7 + 0.3 * core),
                    )
                } else {
                    (chance, size)
                };
                let chance = if chance < 0.3 {
                    chance * ((clump - 0.4) * 9.).clamp(0., 3.)
                } else {
                    chance * (0.55 + clump)
                };
                if unit(ix, iy, salt) >= chance {
                    continue;
                }
                let pos = [
                    x as f32 + unit(ix, iy, salt ^ 1),
                    y as f32 + unit(ix, iy, salt ^ 2),
                ];
                lists[kind].push(Plant {
                    position: heights.world(
                        pos,
                        if kind == PINE || kind == FROSTED {
                            -0.04
                        } else {
                            -0.12 * size
                        },
                    ),
                    scale: size * (0.75 + 0.6 * unit(ix, iy, salt ^ 3)),
                    angle: unit(ix, iy, salt ^ 4) * std::f32::consts::TAU,
                    shade: 0.82 + 0.34 * unit(ix, iy, salt ^ 5),
                });
            }
            // Outliers straggle out from a wood onto open ground.
            if terrain != Terrain::Forest
                && map.setting == Setting::Taiga
                && unit(ix, iy, seed ^ 31) < wooded * wooded * 0.35
            {
                let pos = [
                    x as f32 + unit(ix, iy, seed ^ 32),
                    y as f32 + unit(ix, iy, seed ^ 33),
                ];
                lists[PINE].push(Plant {
                    position: heights.world(pos, -0.04),
                    scale: 0.5 + 0.35 * unit(ix, iy, seed ^ 34),
                    angle: unit(ix, iy, seed ^ 35) * std::f32::consts::TAU,
                    shade: 0.82 + 0.34 * unit(ix, iy, seed ^ 36),
                });
            }
        }
    }
    Patch {
        buffers: lists.map(|list| {
            (!list.is_empty()).then(|| {
                let buffer = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                    label: Some("vegetation"),
                    contents: bytemuck::cast_slice(&list),
                    usage: wgpu::BufferUsages::VERTEX,
                });
                (buffer, list.len() as u32)
            })
        }),
    }
}
