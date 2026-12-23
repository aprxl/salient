//! The game-owned world pass: terrain, territory, borders, war, markers and
//! strikes, drawn into a texture that Atomos composites behind the UI.
//!
//! The renderer knows the generated [`Map`] and its own input types
//! ([`types`]); a game adapts its state to those each tick and frame:
//!
//! 1. [`WorldRenderer::new`] bakes the map.
//! 2. [`WorldRenderer::update_territory`] after the grids change.
//! 3. [`WorldRenderer::set_player`] / [`WorldRenderer::set_relations`] when
//!    those change.
//! 4. [`WorldRenderer::render`] every frame with the current [`Overlay`].

mod borders;
mod field;
mod fx;
mod gpu;
pub mod icons;
mod markers;
mod noise;
mod palette;
mod ribbon;
mod scatter;
mod stretch;
mod terrain;
mod territory;
mod types;
mod view;

pub use field::{Baked, Heightfield, bake};
pub use fx::flight_point;
pub use palette::nation_colors;
pub use types::*;

use crate::camera::GameCamera;
use gpu::{Buffer, COLOR, DEPTH};
use salient_sim::map::{Map, Setting};
use std::sync::Arc as Shared;
use wgpu::util::DeviceExt;

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct Globals {
    view_proj: [[f32; 4]; 4],
    eye: [f32; 4],
    right: [f32; 4],
    up: [f32; 4],
    viewport: [f32; 4],
    map: [f32; 4],
    sun: [f32; 4],
    palette: [[f32; 4]; 64],
    allies: [[u32; 4]; 64],
}

/// Choices fixed for the life of a renderer.
#[derive(Clone, Copy, Debug)]
pub struct Options {
    /// MSAA samples: 4, or 1 for weak GPUs.
    pub samples: u32,
    /// Resolution the world is drawn at, as a fraction of the output's, before
    /// being stretched to fit. Layout does not change with it.
    pub scale: f32,
}

impl Options {
    /// Full quality, or the cheap settings for a GPU sharing system memory.
    pub fn for_device(kind: wgpu::DeviceType) -> Self {
        match kind {
            wgpu::DeviceType::IntegratedGpu | wgpu::DeviceType::Cpu => Self {
                samples: 1,
                scale: 0.67,
            },
            _ => Self::default(),
        }
    }
}

impl Default for Options {
    fn default() -> Self {
        Self {
            samples: 4,
            scale: 1.,
        }
    }
}

/// What the last frame drew.
#[derive(Clone, Copy, Debug, Default)]
pub struct Stats {
    pub terrain_triangles: u32,
    pub border_segments: u32,
    pub markers: u32,
    pub sprites: u32,
}

struct Targets {
    size: [u32; 2],
    color: wgpu::TextureView,
    /// What the world is drawn into when smaller than `color`.
    reduced: Option<wgpu::TextureView>,
    multisampled: Option<wgpu::TextureView>,
    depth: wgpu::TextureView,
}

impl Targets {
    fn new(device: &wgpu::Device, size: [u32; 2], options: Options) -> Self {
        let size = size.map(|n| n.max(1));
        let scale = options.scale.clamp(0.25, 1.);
        let drawn = size.map(|n| ((n as f32 * scale).round() as u32).max(1));
        let samples = options.samples;
        let target = |size: [u32; 2], format, samples, sampled: bool| {
            let mut usage = wgpu::TextureUsages::RENDER_ATTACHMENT;
            if sampled {
                usage |= wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_SRC;
            }
            device
                .create_texture(&wgpu::TextureDescriptor {
                    label: Some("world target"),
                    size: wgpu::Extent3d {
                        width: size[0],
                        height: size[1],
                        depth_or_array_layers: 1,
                    },
                    mip_level_count: 1,
                    sample_count: samples,
                    dimension: wgpu::TextureDimension::D2,
                    format,
                    usage,
                    view_formats: &[],
                })
                .create_view(&Default::default())
        };
        Self {
            size,
            color: target(size, COLOR, 1, true),
            reduced: (drawn != size).then(|| target(drawn, COLOR, 1, true)),
            multisampled: (samples > 1).then(|| target(drawn, COLOR, samples, false)),
            depth: target(drawn, DEPTH, samples, false),
        }
    }
}

struct Pipelines {
    table: wgpu::RenderPipeline,
    terrain: wgpu::RenderPipeline,
    scatter: wgpu::RenderPipeline,
    ribbon: wgpu::RenderPipeline,
    patch: wgpu::RenderPipeline,
    fx: wgpu::RenderPipeline,
    marker: wgpu::RenderPipeline,
}

#[derive(Clone, Copy)]
enum Depth {
    Solid,
    /// Tested but not written, blended over.
    Overlay,
    /// Always on top.
    Front,
}

fn pipelines(device: &wgpu::Device, layout: &wgpu::PipelineLayout, samples: u32) -> Pipelines {
    use wgpu::VertexStepMode::{Instance, Vertex};
    let build = |label, source: &str, buffers: &[wgpu::VertexBufferLayout], depth| {
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some(label),
            source: wgpu::ShaderSource::Wgsl(source.into()),
        });
        let (write, compare, blend) = match depth {
            Depth::Solid => (true, wgpu::CompareFunction::Greater, None),
            Depth::Overlay => (
                false,
                wgpu::CompareFunction::GreaterEqual,
                Some(wgpu::BlendState::PREMULTIPLIED_ALPHA_BLENDING),
            ),
            Depth::Front => (
                false,
                wgpu::CompareFunction::Always,
                Some(wgpu::BlendState::PREMULTIPLIED_ALPHA_BLENDING),
            ),
        };
        device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some(label),
            layout: Some(layout),
            vertex: wgpu::VertexState {
                module: &shader,
                entry_point: Some("vertex"),
                buffers,
                compilation_options: Default::default(),
            },
            fragment: Some(wgpu::FragmentState {
                module: &shader,
                entry_point: Some("fragment"),
                targets: &[Some(wgpu::ColorTargetState {
                    format: COLOR,
                    blend,
                    write_mask: wgpu::ColorWrites::ALL,
                })],
                compilation_options: Default::default(),
            }),
            primitive: Default::default(),
            depth_stencil: Some(wgpu::DepthStencilState {
                format: DEPTH,
                depth_write_enabled: Some(write),
                depth_compare: Some(compare),
                stencil: Default::default(),
                bias: Default::default(),
            }),
            multisample: wgpu::MultisampleState {
                count: samples,
                ..Default::default()
            },
            multiview_mask: None,
            cache: None,
        })
    };
    let buffer = |stride: usize, step_mode, attributes| wgpu::VertexBufferLayout {
        array_stride: stride as u64,
        step_mode,
        attributes,
    };
    macro_rules! source {
        ($name:literal) => {
            concat!(include_str!("common.wgsl"), include_str!($name))
        };
    }
    Pipelines {
        table: build(
            "table",
            source!("table.wgsl"),
            &[buffer(
                size_of::<terrain::TableVertex>(),
                Vertex,
                &terrain::TableVertex::ATTRIBUTES,
            )],
            Depth::Solid,
        ),
        terrain: build(
            "terrain",
            source!("terrain.wgsl"),
            &[buffer(
                size_of::<terrain::ChunkInstance>(),
                Instance,
                &terrain::ChunkInstance::ATTRIBUTES,
            )],
            Depth::Solid,
        ),
        scatter: build(
            "vegetation",
            source!("scatter.wgsl"),
            &[
                buffer(
                    size_of::<scatter::ModelVertex>(),
                    Vertex,
                    &scatter::ModelVertex::ATTRIBUTES,
                ),
                buffer(
                    size_of::<scatter::Plant>(),
                    Instance,
                    &scatter::Plant::ATTRIBUTES,
                ),
            ],
            Depth::Solid,
        ),
        ribbon: build(
            "lines",
            source!("ribbon.wgsl"),
            &[buffer(
                size_of::<ribbon::Ribbon>(),
                Instance,
                &ribbon::Ribbon::ATTRIBUTES,
            )],
            Depth::Overlay,
        ),
        patch: build(
            "painted ground",
            source!("patch.wgsl"),
            &[buffer(size_of::<Patch>(), Instance, &Patch::ATTRIBUTES)],
            Depth::Overlay,
        ),
        fx: build(
            "effects",
            source!("fx.wgsl"),
            &[buffer(
                size_of::<fx::Sprite>(),
                Instance,
                &fx::Sprite::ATTRIBUTES,
            )],
            Depth::Overlay,
        ),
        marker: build(
            "markers",
            source!("marker.wgsl"),
            &[buffer(
                size_of::<markers::Piece>(),
                Instance,
                &markers::Piece::ATTRIBUTES,
            )],
            Depth::Front,
        ),
    }
}

pub struct WorldRenderer {
    options: Options,
    stretch: stretch::Stretch,
    targets: Targets,
    pipelines: Pipelines,
    bindings: wgpu::BindGroup,
    globals: wgpu::Buffer,
    map: Map,
    heights: Shared<Heightfield>,
    terrain: terrain::Terrain,
    table: (wgpu::Buffer, u32),
    scatter: scatter::Scatter,
    territory: territory::Territory,
    war: fx::War,
    war_buffer: wgpu::Buffer,
    strike_draped: Buffer,
    patches: Buffer,
    strike_flat: Buffer,
    strike_lines: Buffer,
    pieces: Buffer,
    palette: [[f32; 4]; 64],
    relations: Relations,
    player: u8,
    stats: Stats,
    spots: Vec<(u32, [f32; 2])>,
}

impl WorldRenderer {
    /// Bake `map` and create everything needed to draw it at `size` physical
    /// pixels.
    pub fn new(
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        map: &Map,
        size: [u32; 2],
        options: Options,
    ) -> Self {
        let baked = field::bake(map);
        let heights = Shared::new(baked.heights);
        let cells = [map.width, map.height];
        let fine = cells.map(|n| n * 2);

        let geo = gpu::texture(device, "geo", cells, wgpu::TextureFormat::Rgba16Float);
        let halves: Vec<u16> = baked.geo.iter().flatten().map(|&v| gpu::half(v)).collect();
        gpu::write(
            queue,
            &geo,
            [0, 0],
            cells.map(|n| n as usize),
            8,
            bytemuck::cast_slice(&halves),
        );
        let geo = geo.create_view(&Default::default());
        let linear = wgpu::TextureFormat::Rgba8Unorm;
        let noise_side = [noise::TEXTURE_SIZE; 2];
        let noise_data = noise::texture();
        let noise_view = gpu::mipped(
            device,
            queue,
            "noise",
            noise_side,
            linear,
            bytemuck::cast_slice(&noise_data),
        );
        let water = gpu::mipped(device, queue, "water", fine, linear, &baked.water);
        let albedo = gpu::mipped(
            device,
            queue,
            "albedo",
            cells,
            wgpu::TextureFormat::Rgba8UnormSrgb,
            &baked.albedo,
        );
        let material = gpu::mipped(device, queue, "material", cells, linear, &baked.material);
        let (icon_side, icon_data) = icons::atlas();
        let icon_pixels: Vec<[u8; 4]> = icon_data.iter().map(|&v| [v; 4]).collect();
        let icon_view = gpu::mipped(device, queue, "icons", [icon_side; 2], linear, &icon_pixels);
        let territory = territory::Territory::new(device, queue, map, heights.clone());

        let globals = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("world globals"),
            size: size_of::<Globals>() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let sampler = |address| {
            device.create_sampler(&wgpu::SamplerDescriptor {
                address_mode_u: address,
                address_mode_v: address,
                mag_filter: wgpu::FilterMode::Linear,
                min_filter: wgpu::FilterMode::Linear,
                mipmap_filter: wgpu::MipmapFilterMode::Linear,
                ..Default::default()
            })
        };
        let clamped = sampler(wgpu::AddressMode::ClampToEdge);
        let tiled = sampler(wgpu::AddressMode::Repeat);

        let entry = |binding, ty| wgpu::BindGroupLayoutEntry {
            binding,
            visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
            ty,
            count: None,
        };
        let texture = |sample_type| wgpu::BindingType::Texture {
            sample_type,
            view_dimension: wgpu::TextureViewDimension::D2,
            multisampled: false,
        };
        let filtered = texture(wgpu::TextureSampleType::Float { filterable: true });
        let filtering = wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering);
        let types = [
            wgpu::BindingType::Buffer {
                ty: wgpu::BufferBindingType::Uniform,
                has_dynamic_offset: false,
                min_binding_size: None,
            },
            filtering,
            filtering,
            filtered,
            filtered,
            filtered,
            filtered,
            filtered,
            texture(wgpu::TextureSampleType::Uint),
            texture(wgpu::TextureSampleType::Float { filterable: false }),
            filtered,
            filtered,
        ];
        let entries: Vec<_> = types
            .into_iter()
            .enumerate()
            .map(|(i, ty)| entry(i as u32, ty))
            .collect();
        let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("world"),
            entries: &entries,
        });
        let (owner, heat, edge) = (
            territory.owner_view(),
            territory.heat_view(),
            territory.edge_view(),
        );
        let resources = [
            globals.as_entire_binding(),
            wgpu::BindingResource::Sampler(&clamped),
            wgpu::BindingResource::Sampler(&tiled),
            wgpu::BindingResource::TextureView(&noise_view),
            wgpu::BindingResource::TextureView(&geo),
            wgpu::BindingResource::TextureView(&water),
            wgpu::BindingResource::TextureView(&albedo),
            wgpu::BindingResource::TextureView(&material),
            wgpu::BindingResource::TextureView(&owner),
            wgpu::BindingResource::TextureView(&heat),
            wgpu::BindingResource::TextureView(&edge),
            wgpu::BindingResource::TextureView(&icon_view),
        ];
        let entries: Vec<_> = resources
            .into_iter()
            .enumerate()
            .map(|(i, resource)| wgpu::BindGroupEntry {
                binding: i as u32,
                resource,
            })
            .collect();
        let bindings = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("world"),
            layout: &layout,
            entries: &entries,
        });
        let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("world"),
            bind_group_layouts: &[Some(&layout)],
            immediate_size: 0,
        });

        let table = terrain::table(heights.size());
        let war = fx::War::new();
        let war_buffer = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("war sprites"),
            contents: bytemuck::cast_slice(&war.sprites),
            usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
        });
        let mut palette = [[0.; 4]; 64];
        for (slot, rgb) in palette.iter_mut().skip(1).zip(nation_colors()) {
            let c = rgb.map(|c| (f32::from(c) / 255.).powf(2.2));
            *slot = [c[0], c[1], c[2], 1.];
        }
        let instances = |label| Buffer::new(label, wgpu::BufferUsages::VERTEX);
        Self {
            options,
            stretch: stretch::Stretch::new(device),
            targets: Targets::new(device, size, options),
            pipelines: pipelines(device, &pipeline_layout, options.samples),
            bindings,
            globals,
            map: map.clone(),
            terrain: terrain::Terrain::new(device, &heights),
            table: (
                device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                    label: Some("table"),
                    contents: bytemuck::cast_slice(&table),
                    usage: wgpu::BufferUsages::VERTEX,
                }),
                table.len() as u32,
            ),
            scatter: scatter::Scatter::new(device, map.setting),
            territory,
            war,
            war_buffer,
            strike_draped: instances("draped strikes"),
            patches: instances("painted ground"),
            strike_flat: instances("strikes"),
            strike_lines: instances("strike lines"),
            pieces: instances("markers"),
            palette,
            relations: Relations::default(),
            player: 0,
            stats: Stats::default(),
            spots: Vec::new(),
            heights,
        }
    }

    /// The finished frame, for Atomos to composite.
    pub fn view(&self) -> &wgpu::TextureView {
        &self.targets.color
    }

    pub fn size(&self) -> [u32; 2] {
        self.targets.size
    }

    /// Returns true when [`view`](Self::view) was replaced.
    pub fn resize(&mut self, device: &wgpu::Device, size: [u32; 2]) -> bool {
        if size.map(|n| n.max(1)) == self.targets.size {
            return false;
        }
        self.targets = Targets::new(device, size, self.options);
        true
    }

    /// Ground heights, for the camera and for placing labels.
    pub fn heights(&self) -> &Heightfield {
        &self.heights
    }

    /// A camera over this map, showing all of it.
    pub fn camera(&self) -> GameCamera {
        GameCamera::new(
            self.heights.size(),
            self.heights.max(),
            self.targets.size.map(|n| n as f32),
        )
    }

    /// Whose territory, borders and pieces stand out; 0 for nobody.
    pub fn set_player(&mut self, nation: u8) {
        self.player = nation.min(MAX_NATIONS as u8);
    }

    pub fn set_relations(&mut self, relations: &Relations) {
        self.relations = *relations;
    }

    /// Lay the grids afresh, as when a replay is moved to another moment:
    /// nothing is taken to have been fought over, so nothing glows.
    ///
    /// # Panics
    /// If the grids are not the map's size.
    pub fn reload_territory(&mut self, queue: &wgpu::Queue, view: TerritoryView) {
        self.territory.reload(queue, view);
        self.war = fx::War::new();
        queue.write_buffer(&self.war_buffer, 0, bytemuck::cast_slice(&self.war.sprites));
    }

    /// Upload what changed on the grids at time `now` (seconds).
    ///
    /// # Panics
    /// If the grids are not the map's size.
    pub fn update_territory(&mut self, queue: &wgpu::Queue, view: TerritoryView, now: f32) {
        let fronts = self.territory.update(queue, view, now);
        let stride = size_of::<fx::Sprite>() as u64;
        for range in self.war.emit(&fronts, &self.heights, now) {
            if !range.is_empty() {
                queue.write_buffer(
                    &self.war_buffer,
                    range.start as u64 * stride,
                    bytemuck::cast_slice(&self.war.sprites[range]),
                );
            }
        }
    }

    /// Wait until borders match the grids. Play never needs this; captures do.
    pub fn flush(&mut self, device: &wgpu::Device, queue: &wgpu::Queue) {
        self.territory.flush(device, queue);
    }

    /// Whether everything in view has been built. Vegetation is planted a few
    /// chunks per frame.
    pub fn settled(&self, camera: &GameCamera) -> bool {
        self.scatter
            .is_complete(&self.terrain.visible, camera.focal())
    }

    /// Where each tank and warship was last drawn, in map cells: models step
    /// aside from signs and from each other.
    pub fn unit_spots(&self) -> &[(u32, [f32; 2])] {
        &self.spots
    }

    pub fn stats(&self) -> Stats {
        self.stats
    }

    fn write_globals(&self, queue: &wgpu::Queue, camera: &GameCamera, now: f32, scale: f32) {
        let eye = camera.eye();
        let [width, height] = self.targets.size.map(|n| n as f32);
        let size = self.heights.size();
        let setting = match self.map.setting {
            Setting::Taiga => 0.,
            Setting::Desert => 1.,
            Setting::Tundra => 2.,
        };
        let sun = field::SUN;
        let length = (sun[0] * sun[0] + sun[1] * sun[1] + sun[2] * sun[2]).sqrt();
        let v = |a: [f32; 3], w: f32| [a[0], a[1], a[2], w];
        let allies = std::array::from_fn(|i| {
            let row = self.relations.rows().get(i).copied().unwrap_or(0);
            [row as u32, (row >> 32) as u32, 0, 0]
        });
        let globals = Globals {
            view_proj: eye.view_proj,
            eye: v(eye.position, now),
            right: v(eye.right, scale),
            up: v(eye.up, camera.zoom_level()),
            viewport: [width, height, camera.focal(), setting],
            map: [size[0], size[1], self.heights.max(), f32::from(self.player)],
            sun: v(sun.map(|n| n / length), 0.),
            palette: self.palette,
            allies,
        };
        queue.write_buffer(&self.globals, 0, bytemuck::bytes_of(&globals));
    }

    /// Record one frame. `ui_scale` is the window's scale factor; `now` is the
    /// clock the grids and strikes are timed by.
    #[allow(clippy::too_many_arguments)]
    pub fn render(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        encoder: &mut wgpu::CommandEncoder,
        camera: &GameCamera,
        overlay: &Overlay,
        now: f32,
        ui_scale: f32,
        timestamps: Option<wgpu::RenderPassTimestampWrites<'_>>,
    ) {
        // Pieces and lines grow gently with the window, on top of its scale.
        let ui_scale = ui_scale.max(0.1);
        let scale = ui_scale * (self.targets.size[1] as f32 / ui_scale / 1080.).clamp(0.85, 1.35);
        self.territory.collect(device, queue);
        self.write_globals(queue, camera, now, scale);
        // Mesh detail follows the pixels actually drawn.
        let drawn_focal = camera.focal() * self.options.scale.clamp(0.25, 1.);
        let culler = view::Culler::new(&camera.eye(), drawn_focal);
        self.terrain.prepare(device, queue, &culler);
        self.scatter.prepare(
            device,
            &self.map,
            &self.heights,
            &self.terrain.visible,
            camera.focal(),
        );
        let strikes = fx::strikes(overlay, &self.war, &self.heights, camera, now, self.player);
        let pieces = markers::layout(
            overlay,
            camera,
            &self.heights,
            scale,
            self.player,
            &mut self.spots,
        );
        self.strike_draped.fill(device, queue, &strikes.draped);
        self.patches.fill(device, queue, &overlay.patches);
        self.strike_flat.fill(device, queue, &strikes.flat);
        self.strike_lines.fill(device, queue, &strikes.lines);
        self.pieces.fill(device, queue, &pieces);
        self.stats = Stats {
            terrain_triangles: self.terrain.triangles,
            border_segments: self.territory.segments(),
            markers: pieces.len() as u32,
            sprites: (strikes.draped.len() + strikes.flat.len()) as u32,
        };

        let drawn = self.targets.reduced.as_ref().unwrap_or(&self.targets.color);
        let (view, resolve) = match &self.targets.multisampled {
            Some(multi) => (multi, Some(drawn)),
            None => (drawn, None),
        };
        // A stretch afterwards is part of the frame's time.
        let (timestamps, after) = match (timestamps, &self.targets.reduced) {
            (Some(t), Some(_)) => (
                Some(wgpu::RenderPassTimestampWrites {
                    query_set: t.query_set,
                    beginning_of_pass_write_index: t.beginning_of_pass_write_index,
                    end_of_pass_write_index: None,
                }),
                Some(wgpu::RenderPassTimestampWrites {
                    query_set: t.query_set,
                    beginning_of_pass_write_index: None,
                    end_of_pass_write_index: t.end_of_pass_write_index,
                }),
            ),
            (t, _) => (t, None),
        };
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("world"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view,
                depth_slice: None,
                resolve_target: resolve,
                ops: wgpu::Operations {
                    // The dim operations room around the table.
                    load: wgpu::LoadOp::Clear(wgpu::Color {
                        r: 0.008,
                        g: 0.009,
                        b: 0.01,
                        a: 1.,
                    }),
                    store: if resolve.is_some() {
                        wgpu::StoreOp::Discard
                    } else {
                        wgpu::StoreOp::Store
                    },
                },
            })],
            depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                view: &self.targets.depth,
                depth_ops: Some(wgpu::Operations {
                    load: wgpu::LoadOp::Clear(0.),
                    store: wgpu::StoreOp::Discard,
                }),
                stencil_ops: None,
            }),
            timestamp_writes: timestamps,
            ..Default::default()
        });
        pass.set_bind_group(0, &self.bindings, &[]);

        pass.set_pipeline(&self.pipelines.terrain);
        self.terrain.draw(&mut pass);
        pass.set_pipeline(&self.pipelines.scatter);
        self.scatter.draw(&mut pass);
        // After the map, so early depth testing skips the covered table.
        pass.set_pipeline(&self.pipelines.table);
        pass.set_vertex_buffer(0, self.table.0.slice(..));
        pass.draw(0..self.table.1, 0..1);

        pass.set_pipeline(&self.pipelines.ribbon);
        for layer in [0..6, 6..12] {
            for (buffer, count) in self.territory.borders() {
                pass.set_vertex_buffer(0, buffer.slice(..));
                pass.draw(layer.clone(), 0..count);
            }
        }
        // Painted ground lies under everything that stands on it.
        if let Some((buffer, count)) = self.patches.slice() {
            pass.set_pipeline(&self.pipelines.patch);
            pass.set_vertex_buffer(0, buffer.slice(..));
            // Every fill, then every outline over them.
            pass.draw(0..6, 0..count);
            pass.draw(6..12, 0..count);
        }
        pass.set_pipeline(&self.pipelines.fx);
        if let Some((buffer, count)) = self.strike_draped.slice() {
            pass.set_vertex_buffer(0, buffer.slice(..));
            pass.draw(0..fx::DRAPED_VERTICES, 0..count);
        }
        pass.set_vertex_buffer(0, self.war_buffer.slice(..));
        pass.draw(0..fx::FLAT_VERTICES, 0..self.war.sprites.len() as u32);
        // Movement paths run under the pieces; flight trails over them.
        if let Some((buffer, count)) = self.strike_lines.slice() {
            pass.set_pipeline(&self.pipelines.ribbon);
            pass.set_vertex_buffer(0, buffer.slice(..));
            let ground = 0..strikes.ground_lines.min(count);
            pass.draw(0..6, ground.clone());
            pass.draw(6..12, ground);
        }
        if let Some((buffer, count)) = self.pieces.slice() {
            pass.set_pipeline(&self.pipelines.marker);
            pass.set_vertex_buffer(0, buffer.slice(..));
            pass.draw(0..6, 0..count);
        }
        if let Some((buffer, count)) = self.strike_lines.slice() {
            pass.set_pipeline(&self.pipelines.ribbon);
            pass.set_vertex_buffer(0, buffer.slice(..));
            pass.draw(6..12, strikes.ground_lines.min(count)..count);
        }
        if let Some((buffer, count)) = self.strike_flat.slice() {
            pass.set_pipeline(&self.pipelines.fx);
            pass.set_vertex_buffer(0, buffer.slice(..));
            pass.draw(0..fx::FLAT_VERTICES, 0..count);
        }
        drop(pass);
        if let Some(reduced) = &self.targets.reduced {
            self.stretch
                .draw(device, encoder, reduced, &self.targets.color, after);
        }
    }
}
