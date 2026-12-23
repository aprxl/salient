//! The owner, heat and frontier-distance textures, kept in step with the game
//! by partial uploads, and the worker thread that traces borders.

use super::{
    borders::{self, CHUNK, MARGIN, Region, Traced, WATER},
    field::Heightfield,
    gpu::{self, Buffer},
    types::{MAX_NATIONS, TerritoryView},
};
use salient_sim::map::Map;
use std::{
    sync::{Arc, mpsc},
    thread::JoinHandle,
};

/// Side of the squares dirty cells are uploaded in.
const TILE: usize = 32;
/// Set beside a cell's waste when its whole 3x3 neighbourhood matches it, so
/// the shader can skip the vote. Matches `SETTLED` in `terrain.wgsl`.
const SETTLED: u8 = 4;

/// A cell that was just fought over, for the war effects.
#[derive(Clone, Copy, Debug)]
pub struct Front {
    pub cell: [f32; 2],
    pub attacker: u8,
    /// Which way the attacker is pushing, unit length.
    pub push: [f32; 2],
    /// Taken from another nation rather than from nobody.
    pub war: bool,
    /// Who lost the cell, 0 for nobody.
    pub defender: u8,
}

struct Worker {
    jobs: Option<mpsc::Sender<Region>>,
    done: mpsc::Receiver<Traced>,
    thread: Option<JoinHandle<()>>,
}

impl Worker {
    fn new(heights: Arc<Heightfield>) -> Self {
        let (jobs, inbox) = mpsc::channel::<Region>();
        let (outbox, done) = mpsc::channel();
        let thread = std::thread::Builder::new()
            .name("borders".into())
            .spawn(move || {
                for region in inbox {
                    if outbox.send(borders::trace(&region, &heights)).is_err() {
                        break;
                    }
                }
            })
            .expect("cannot start the border thread");
        Self {
            jobs: Some(jobs),
            done,
            thread: Some(thread),
        }
    }
}

impl Drop for Worker {
    fn drop(&mut self) {
        self.jobs = None;
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

#[derive(Default)]
struct Chunk {
    ribbons: Option<Buffer>,
    /// Needs tracing once it is not already being traced.
    dirty: bool,
    busy: bool,
}

pub struct Territory {
    size: [usize; 2],
    water: Vec<bool>,
    owner: Vec<u8>,
    waste: Vec<u8>,
    loaded: bool,
    owner_texture: wgpu::Texture,
    heat_texture: wgpu::Texture,
    edge_texture: wgpu::Texture,
    grid: [usize; 2],
    chunks: Vec<Chunk>,
    worker: Worker,
    stamps: Vec<f32>,
}

impl Territory {
    pub fn new(
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        map: &Map,
        heights: Arc<Heightfield>,
    ) -> Self {
        let size = [map.width as usize, map.height as usize];
        let cells = size[0] * size[1];
        let water: Vec<bool> = map.terrain.iter().map(|t| t.is_water()).collect();
        let owner: Vec<u8> = water.iter().map(|&w| if w { WATER } else { 0 }).collect();
        let texture = |label, format| gpu::texture(device, label, [map.width, map.height], format);
        let owner_texture = texture("owner", wgpu::TextureFormat::Rg8Uint);
        let heat_texture = texture("heat", wgpu::TextureFormat::R32Float);
        let edge_texture = texture("frontier distance", wgpu::TextureFormat::R8Unorm);
        let stamps = vec![-1000.; cells];
        gpu::write(
            queue,
            &heat_texture,
            [0, 0],
            size,
            4,
            bytemuck::cast_slice(&stamps),
        );
        gpu::write(queue, &edge_texture, [0, 0], size, 1, &vec![255; cells]);
        let grid = size.map(|n| n.div_ceil(CHUNK));
        let territory = Self {
            size,
            water,
            waste: vec![0; cells],
            owner,
            loaded: false,
            owner_texture,
            heat_texture,
            edge_texture,
            grid,
            chunks: (0..grid[0] * grid[1]).map(|_| Chunk::default()).collect(),
            worker: Worker::new(heights),
            stamps,
        };
        territory.upload_owner(queue, [0, 0], size);
        territory
    }

    pub fn owner_view(&self) -> wgpu::TextureView {
        self.owner_texture.create_view(&Default::default())
    }

    pub fn heat_view(&self) -> wgpu::TextureView {
        self.heat_texture.create_view(&Default::default())
    }

    pub fn edge_view(&self) -> wgpu::TextureView {
        self.edge_texture.create_view(&Default::default())
    }

    fn upload_owner(&self, queue: &wgpu::Queue, at: [usize; 2], size: [usize; 2]) {
        let mut data = Vec::with_capacity(size[0] * size[1] * 2);
        for y in at[1]..at[1] + size[1] {
            for i in y * self.size[0] + at[0]..y * self.size[0] + at[0] + size[0] {
                let settled = if self.settled(i) { SETTLED } else { 0 };
                data.extend([self.owner[i], self.waste[i] | settled]);
            }
        }
        gpu::write(queue, &self.owner_texture, at, size, 2, &data);
    }

    fn settled(&self, i: usize) -> bool {
        let [w, h] = self.size;
        let (x, y) = (i % w, i / w);
        (y.saturating_sub(1)..=(y + 1).min(h - 1)).all(|ny| {
            (x.saturating_sub(1)..=(x + 1).min(w - 1)).all(|nx| {
                let n = ny * w + nx;
                self.owner[n] == self.owner[i] && self.waste[n] == self.waste[i]
            })
        })
    }

    /// Store one cell, returning whether it differs.
    fn store(&mut self, view: &TerritoryView, i: usize) -> bool {
        let owner = if self.water[i] {
            WATER
        } else {
            view.owner[i].min(MAX_NATIONS as u8)
        };
        let waste = if self.water[i] { 0 } else { view.waste[i] };
        let differs = owner != self.owner[i] || waste != self.waste[i];
        self.owner[i] = owner;
        self.waste[i] = waste;
        differs
    }

    fn push_direction(&self, i: usize, from: u8, to: u8) -> [f32; 2] {
        let [w, h] = self.size;
        let (x, y) = ((i % w) as isize, (i / w) as isize);
        let mut sum = [0.; 2];
        for dy in -3..=3isize {
            for dx in -3..=3isize {
                let (nx, ny) = (x + dx, y + dy);
                if nx < 0 || ny < 0 || nx >= w as isize || ny >= h as isize {
                    continue;
                }
                let other = self.owner[ny as usize * w + nx as usize];
                let sign = if other == from {
                    1.
                } else if other == to {
                    -1.
                } else {
                    continue;
                };
                sum[0] += sign * dx as f32;
                sum[1] += sign * dy as f32;
            }
        }
        let length = f32::hypot(sum[0], sum[1]);
        if length > 0.01 {
            [sum[0] / length, sum[1] / length]
        } else {
            [1., 0.]
        }
    }

    /// Take every cell of `view` again, forgetting what glowed.
    pub fn reload(&mut self, queue: &wgpu::Queue, view: TerritoryView) {
        self.stamps.fill(-1000.);
        gpu::write(
            queue,
            &self.heat_texture,
            [0, 0],
            self.size,
            4,
            bytemuck::cast_slice(&self.stamps),
        );
        self.loaded = false;
        self.update(queue, view, 0.);
    }

    /// Bring the textures up to `view`. The first call takes every cell; later
    /// ones only `view.changed`.
    ///
    /// # Panics
    /// If the grids are not the map's size.
    pub fn update(&mut self, queue: &wgpu::Queue, view: TerritoryView, now: f32) -> Vec<Front> {
        let [w, h] = self.size;
        assert_eq!(view.owner.len(), w * h, "owner grid size");
        assert_eq!(view.waste.len(), w * h, "waste grid size");
        let mut fronts = Vec::new();
        if !self.loaded {
            self.loaded = true;
            for i in 0..w * h {
                self.store(&view, i);
            }
            self.upload_owner(queue, [0, 0], self.size);
            self.chunks.iter_mut().for_each(|c| c.dirty = true);
            self.submit();
            return fronts;
        }
        let tiles = self.size.map(|n| n.div_ceil(TILE));
        let mut touched = vec![false; tiles[0] * tiles[1]];
        let mut warmed = vec![false; tiles[0] * tiles[1]];
        let mut moved = Vec::new();
        for &cell in view.changed {
            let i = cell as usize;
            if i >= w * h {
                continue;
            }
            let before = self.owner[i];
            if !self.store(&view, i) {
                continue;
            }
            let (x, y) = (i % w, i / w);
            // Neighbours may have gained or lost `SETTLED`, across tiles too.
            for ty in y.saturating_sub(1) / TILE..=(y + 1).min(h - 1) / TILE {
                for tx in x.saturating_sub(1) / TILE..=(x + 1).min(w - 1) / TILE {
                    touched[ty * tiles[0] + tx] = true;
                }
            }
            for cy in y.saturating_sub(MARGIN) / CHUNK..=(y + MARGIN).min(h - 1) / CHUNK {
                for cx in x.saturating_sub(MARGIN) / CHUNK..=(x + MARGIN).min(w - 1) / CHUNK {
                    self.chunks[cy * self.grid[0] + cx].dirty = true;
                }
            }
            if self.owner[i] != before && self.owner[i] != 0 {
                moved.push((i, before));
            }
        }
        // Directions are read once every change is in.
        for &(i, before) in &moved {
            let attacker = self.owner[i];
            fronts.push(Front {
                cell: [(i % w) as f32 + 0.5, (i / w) as f32 + 0.5],
                attacker,
                push: self.push_direction(i, before, attacker),
                war: before != 0,
                defender: before,
            });
        }
        for i in moved
            .iter()
            .map(|&(i, _)| i)
            .chain(view.contested.iter().map(|&c| c as usize))
        {
            if i < w * h {
                self.stamps[i] = now;
                warmed[i / w / TILE * tiles[0] + i % w / TILE] = true;
            }
        }
        // Neutral ground taken in passing glows less than a battle.
        for &(i, before) in &moved {
            if before == 0 {
                self.stamps[i] = now - 1.45;
            }
        }
        for ty in 0..tiles[1] {
            for tx in 0..tiles[0] {
                let at = [tx * TILE, ty * TILE];
                let size = [TILE.min(w - at[0]), TILE.min(h - at[1])];
                if touched[ty * tiles[0] + tx] {
                    self.upload_owner(queue, at, size);
                }
                if warmed[ty * tiles[0] + tx] {
                    let data: Vec<f32> = (at[1]..at[1] + size[1])
                        .flat_map(|y| &self.stamps[y * w + at[0]..y * w + at[0] + size[0]])
                        .copied()
                        .collect();
                    gpu::write(
                        queue,
                        &self.heat_texture,
                        at,
                        size,
                        4,
                        bytemuck::cast_slice(&data),
                    );
                }
            }
        }
        self.submit();
        fronts
    }

    fn submit(&mut self) {
        let Some(jobs) = &self.worker.jobs else {
            return;
        };
        for (i, chunk) in self.chunks.iter_mut().enumerate() {
            if chunk.dirty && !chunk.busy {
                chunk.dirty = false;
                chunk.busy = true;
                let at = [i % self.grid[0], i / self.grid[0]];
                // The receiver only goes away if tracing panicked.
                let _ = jobs.send(Region::cut(&self.owner, self.size, at));
            }
        }
    }

    fn apply(&mut self, device: &wgpu::Device, queue: &wgpu::Queue, traced: Traced) {
        let at = traced.chunk.map(|c| c * CHUNK);
        let size = [0, 1].map(|a| CHUNK.min(self.size[a] - at[a]));
        let edge: Vec<u8> = (0..size[1])
            .flat_map(|y| &traced.edge[y * CHUNK..y * CHUNK + size[0]])
            .copied()
            .collect();
        gpu::write(queue, &self.edge_texture, at, size, 1, &edge);
        let chunk = &mut self.chunks[traced.chunk[1] * self.grid[0] + traced.chunk[0]];
        chunk.busy = false;
        chunk
            .ribbons
            .get_or_insert_with(|| Buffer::new("borders", wgpu::BufferUsages::VERTEX))
            .fill(device, queue, &traced.ribbons);
    }

    /// Take whatever the worker has finished.
    pub fn collect(&mut self, device: &wgpu::Device, queue: &wgpu::Queue) {
        while let Ok(traced) = self.worker.done.try_recv() {
            self.apply(device, queue, traced);
        }
        self.submit();
    }

    /// Wait for every outstanding trace, for captures and measurements.
    pub fn flush(&mut self, device: &wgpu::Device, queue: &wgpu::Queue) {
        self.submit();
        while self.chunks.iter().any(|c| c.busy) {
            let Ok(traced) = self.worker.done.recv() else {
                return;
            };
            self.apply(device, queue, traced);
            self.submit();
        }
    }

    /// The border instances of every chunk that has some.
    pub fn borders(&self) -> impl Iterator<Item = (&wgpu::Buffer, u32)> {
        self.chunks
            .iter()
            .filter_map(|c| c.ribbons.as_ref().and_then(Buffer::slice))
    }

    pub fn segments(&self) -> u32 {
        self.borders().map(|(_, n)| n).sum()
    }
}
