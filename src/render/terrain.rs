//! Chunked levels of detail for the map surface, and the table it lies on.
//!
//! Vertices come from their index in the shader, so a level is just an index
//! buffer. Where two levels meet, the finer chunk's edge follows the coarser.

use super::{field::Heightfield, gpu::Buffer, view::Culler};
use wgpu::util::DeviceExt;

/// Cells on a chunk's side.
const CHUNK: f32 = 64.;
/// Cells between vertices at each level, finest first.
const STEPS: [f32; 5] = [0.5, 1., 2., 4., 8.];
/// Screen pixels a mesh quad aims to cover.
const QUAD_PIXELS: f32 = 4.5;

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
pub struct ChunkInstance {
    origin: [f32; 2],
    step: f32,
    sides: [f32; 4],
    quads: u32,
}

impl ChunkInstance {
    pub const ATTRIBUTES: [wgpu::VertexAttribute; 4] = wgpu::vertex_attr_array![
        0 => Float32x2, 1 => Float32, 2 => Float32x4, 3 => Uint32
    ];
}

struct Level {
    indices: wgpu::Buffer,
    count: u32,
    instances: Buffer,
}

/// A visible chunk and its distance from the eye.
#[derive(Clone, Copy)]
pub struct Visible {
    pub chunk: [u32; 2],
    pub distance: f32,
}

pub struct Terrain {
    size: [f32; 2],
    grid: [usize; 2],
    /// Highest ground in each chunk.
    tops: Vec<f32>,
    levels: Vec<Level>,
    pub visible: Vec<Visible>,
    pub triangles: u32,
}

impl Terrain {
    pub fn new(device: &wgpu::Device, heights: &Heightfield) -> Self {
        let size = heights.size();
        let grid = size.map(|n| (n / CHUNK).ceil() as usize);
        let width = size[0] as usize;
        let mut tops = vec![0f32; grid[0] * grid[1]];
        for (i, &h) in heights.samples().iter().enumerate() {
            let at = (i / width / CHUNK as usize) * grid[0] + i % width / CHUNK as usize;
            tops[at] = tops[at].max(h);
        }
        let levels = STEPS
            .iter()
            .map(|&step| {
                let quads = (CHUNK / step) as u32;
                let row = quads + 1;
                let indices: Vec<u32> = (0..quads)
                    .flat_map(|y| (0..quads).map(move |x| y * row + x))
                    .flat_map(|a| [a, a + row, a + 1, a + 1, a + row, a + row + 1])
                    .collect();
                Level {
                    count: indices.len() as u32,
                    indices: device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                        label: Some("terrain indices"),
                        contents: bytemuck::cast_slice(&indices),
                        usage: wgpu::BufferUsages::INDEX,
                    }),
                    instances: Buffer::new("terrain chunks", wgpu::BufferUsages::VERTEX),
                }
            })
            .collect();
        Self {
            size,
            grid,
            tops,
            levels,
            visible: Vec::new(),
            triangles: 0,
        }
    }

    /// Choose each chunk's level for this view.
    pub fn prepare(&mut self, device: &wgpu::Device, queue: &wgpu::Queue, culler: &Culler) {
        let mut chosen = vec![0; self.grid[0] * self.grid[1]];
        let mut seen = Vec::new();
        for y in 0..self.grid[1] {
            for x in 0..self.grid[0] {
                let i = y * self.grid[0] + x;
                let min = [x as f32, y as f32].map(|n| n * CHUNK);
                let lo = [min[0] - self.size[0] * 0.5, 0., min[1] - self.size[1] * 0.5];
                let hi = [
                    (min[0] + CHUNK).min(self.size[0]) - self.size[0] * 0.5,
                    self.tops[i] + 1.,
                    (min[1] + CHUNK).min(self.size[1]) - self.size[1] * 0.5,
                ];
                let distance = culler.distance(lo, hi);
                let step = QUAD_PIXELS * distance / culler.focal;
                chosen[i] = STEPS.iter().rposition(|&s| s <= step).unwrap_or(0);
                if culler.sees(lo, hi) {
                    seen.push((x, y, distance));
                }
            }
        }
        let mut instances: Vec<Vec<ChunkInstance>> = vec![Vec::new(); STEPS.len()];
        self.visible.clear();
        for (x, y, distance) in seen {
            let level = chosen[y * self.grid[0] + x];
            let side = |dx: isize, dy: isize| {
                let (nx, ny) = (x as isize + dx, y as isize + dy);
                if nx < 0 || ny < 0 || nx >= self.grid[0] as isize || ny >= self.grid[1] as isize {
                    STEPS[level]
                } else {
                    STEPS[chosen[ny as usize * self.grid[0] + nx as usize]]
                }
            };
            instances[level].push(ChunkInstance {
                origin: [x as f32 * CHUNK, y as f32 * CHUNK],
                step: STEPS[level],
                sides: [side(0, -1), side(0, 1), side(-1, 0), side(1, 0)],
                quads: (CHUNK / STEPS[level]) as u32,
            });
            self.visible.push(Visible {
                chunk: [x as u32, y as u32],
                distance,
            });
        }
        self.triangles = 0;
        for (level, data) in self.levels.iter_mut().zip(&instances) {
            level.instances.fill(device, queue, data);
            self.triangles += level.count / 3 * data.len() as u32;
        }
    }

    pub fn draw(&self, pass: &mut wgpu::RenderPass<'_>) {
        for level in &self.levels {
            if let Some((instances, count)) = level.instances.slice() {
                pass.set_index_buffer(level.indices.slice(..), wgpu::IndexFormat::Uint32);
                pass.set_vertex_buffer(0, instances.slice(..));
                pass.draw_indexed(0..level.count, 0, 0..count);
            }
        }
    }
}

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
pub struct TableVertex {
    position: [f32; 3],
    normal: [f32; 3],
    surface: u32,
}

impl TableVertex {
    pub const ATTRIBUTES: [wgpu::VertexAttribute; 3] =
        wgpu::vertex_attr_array![0 => Float32x3, 1 => Float32x3, 2 => Uint32];
}

const WOOD: u32 = 0;
const FRAME: u32 = 1;
const BRASS: u32 = 2;
const EDGE: u32 = 3;

fn quad(out: &mut Vec<TableVertex>, corners: [[f32; 3]; 4], normal: [f32; 3], surface: u32) {
    out.extend([0, 1, 2, 0, 2, 3].map(|i| TableVertex {
        position: corners[i],
        normal,
        surface,
    }));
}

/// A box without its underside.
fn cuboid(out: &mut Vec<TableVertex>, lo: [f32; 3], hi: [f32; 3], surface: u32) {
    let [x0, y0, z0] = lo;
    let [x1, y1, z1] = hi;
    let top = [[x0, y1, z0], [x1, y1, z0], [x1, y1, z1], [x0, y1, z1]];
    quad(out, top, [0., 1., 0.], surface);
    for (a, b, normal) in [
        ([x0, z1], [x1, z1], [0., 0., 1.]),
        ([x1, z1], [x1, z0], [1., 0., 0.]),
        ([x1, z0], [x0, z0], [0., 0., -1.]),
        ([x0, z0], [x0, z1], [-1., 0., 0.]),
    ] {
        let side = [
            [a[0], y0, a[1]],
            [b[0], y0, b[1]],
            [b[0], y1, b[1]],
            [a[0], y1, a[1]],
        ];
        quad(out, side, normal, surface);
    }
}

/// The table, the slab's card edges and the frame around a `size` map.
pub fn table(size: [f32; 2]) -> Vec<TableVertex> {
    let [w, d] = size.map(|n| n * 0.5);
    let scale = size[0] / 1280.;
    let floor = -9. * scale;
    let rim = size[0] * 0.016;
    let lip = 1.6 * scale;
    let mut out = Vec::new();
    let far = size[0] * 4.;
    quad(
        &mut out,
        [
            [-far, floor, -far],
            [far, floor, -far],
            [far, floor, far],
            [-far, floor, far],
        ],
        [0., 1., 0.],
        WOOD,
    );
    // Card edges: strips from the table up to the ground along each side.
    let top = 1000.;
    let mut edge = |a: [f32; 2], b: [f32; 2], normal: [f32; 3]| {
        let pieces = ((b[0] - a[0]).abs().max((b[1] - a[1]).abs()) / 4.).ceil() as u32;
        for i in 0..pieces {
            let at = |k: u32| {
                let t = k as f32 / pieces as f32;
                [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t]
            };
            let (p, q) = (at(i), at(i + 1));
            // The shader lowers these upper corners to the ground.
            let corners = [
                [p[0], floor, p[1]],
                [q[0], floor, q[1]],
                [q[0], top, q[1]],
                [p[0], top, p[1]],
            ];
            quad(&mut out, corners, normal, EDGE);
        }
    };
    edge([-w, d], [w, d], [0., 0., 1.]);
    edge([w, d], [w, -d], [1., 0., 0.]);
    edge([w, -d], [-w, -d], [0., 0., -1.]);
    edge([-w, -d], [-w, d], [-1., 0., 0.]);
    for (lo, hi) in [
        ([-w - rim, -d - rim], [w + rim, -d]),
        ([-w - rim, d], [w + rim, d + rim]),
        ([-w - rim, -d], [-w, d]),
        ([w, -d], [w + rim, d]),
    ] {
        cuboid(&mut out, [lo[0], floor, lo[1]], [hi[0], lip, hi[1]], FRAME);
    }
    // Brass corner fittings: an angle strap with a gusset in the elbow. The
    // shader bevels it, cuts its ends and sets the screws, measuring from the
    // corner as `table.wgsl` does.
    let wide = rim * 1.24;
    let long = rim * 4.4;
    let over = rim * 0.12;
    for (sx, sz) in [(-1f32, -1f32), (1., -1.), (-1., 1.), (1., 1.)] {
        let outer = [sx * (w + rim + over), sz * (d + rim + over)];
        for (from, to) in [
            ([0., 0.], [long, wide]),
            ([0., wide], [wide, long]),
            ([wide, wide], [wide * 2.1, wide * 2.1]),
        ] {
            let a = [outer[0] - sx * from[0], outer[1] - sz * from[1]];
            let b = [outer[0] - sx * to[0], outer[1] - sz * to[1]];
            cuboid(
                &mut out,
                [a[0].min(b[0]), lip - 0.3, a[1].min(b[1])],
                [a[0].max(b[0]), lip + 0.5 * scale, a[1].max(b[1])],
                BRASS,
            );
        }
    }
    out
}
