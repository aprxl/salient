use crate::{mesh, textures};
use atomic::{
    camera::{Camera, FOV_Y},
    scene::{Material, Scene},
};
use wgpu::{util::DeviceExt, *};

pub(crate) const COLOR: TextureFormat = TextureFormat::Rgba8UnormSrgb;
pub(crate) const DEPTH: TextureFormat = TextureFormat::Depth32Float;

pub struct WorldRenderer {
    studio: [f32; 4],
    models: Option<crate::model_render::Models>,
    pub color: TextureView,
    depth: TextureView,
    pipeline: RenderPipeline,
    bindings: BindGroup,
    camera: Buffer,
    vertices: Buffer,
    offsets: Vec<usize>,
    count: u32,
    shadow_count: u32,
    sun: RenderPipeline,
    shadow: TextureView,
    shadow_dirty: bool,
    viewport: [f32; 4],
}

fn view_size(width: u32, height: u32) -> [u32; 2] {
    let scale = (1280. / width as f32).min(720. / height as f32).min(1.);
    [width, height].map(|n| ((n as f32 * scale).round() as u32).max(1))
}

fn target(device: &Device, [width, height]: [u32; 2], format: TextureFormat) -> TextureView {
    device
        .create_texture(&TextureDescriptor {
            label: Some("world render target"),
            size: Extent3d {
                width,
                height,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: TextureDimension::D2,
            format,
            usage: TextureUsages::RENDER_ATTACHMENT | TextureUsages::TEXTURE_BINDING,
            view_formats: &[],
        })
        .create_view(&Default::default())
}

fn pipeline(device: &Device, shader: &ShaderModule, shadow: bool) -> RenderPipeline {
    let colors = [Some(ColorTargetState {
        format: COLOR,
        blend: Some(BlendState::ALPHA_BLENDING),
        write_mask: ColorWrites::ALL,
    })];
    let attributes =
        vertex_attr_array![0 => Float32x3, 1 => Float32x3, 2 => Float32x2, 3 => Uint32];
    device.create_render_pipeline(&RenderPipelineDescriptor {
        label: Some(if shadow { "sun depth" } else { "world" }),
        layout: None,
        vertex: VertexState {
            module: shader,
            entry_point: Some(if shadow { "sun_vertex" } else { "vertex" }),
            buffers: &[VertexBufferLayout {
                array_stride: size_of::<mesh::Vertex>() as u64,
                step_mode: VertexStepMode::Vertex,
                attributes: &attributes,
            }],
            compilation_options: Default::default(),
        },
        fragment: (!shadow).then_some(FragmentState {
            module: shader,
            entry_point: Some("fragment"),
            targets: &colors,
            compilation_options: Default::default(),
        }),
        primitive: PrimitiveState::default(),
        depth_stencil: Some(DepthStencilState {
            format: DEPTH,
            depth_write_enabled: Some(true),
            depth_compare: Some(CompareFunction::Less),
            stencil: Default::default(),
            bias: if shadow {
                DepthBiasState {
                    constant: 2,
                    slope_scale: 1.5,
                    clamp: 0.,
                }
            } else {
                Default::default()
            },
        }),
        multisample: Default::default(),
        multiview_mask: None,
        cache: None,
    })
}

fn depth_attachment(view: &TextureView, store: StoreOp) -> RenderPassDepthStencilAttachment<'_> {
    RenderPassDepthStencilAttachment {
        view,
        depth_ops: Some(Operations {
            load: LoadOp::Clear(1.),
            store,
        }),
        stencil_ops: None,
    }
}

impl WorldRenderer {
    pub fn new(device: &Device, queue: &Queue, width: u32, height: u32, scene: &Scene) -> Self {
        let (mesh, shadow_count, offsets) = mesh::build(scene);
        let count = mesh.len() as u32;
        let vertices = device.create_buffer_init(&util::BufferInitDescriptor {
            label: Some("world vertices"),
            contents: bytemuck::cast_slice(&mesh),
            usage: BufferUsages::VERTEX | BufferUsages::COPY_DST,
        });
        let shader = device.create_shader_module(ShaderModuleDescriptor {
            label: Some("world shader"),
            source: ShaderSource::Wgsl(
                concat!(
                    include_str!("projection.wgsl"),
                    "\n",
                    include_str!("world.wgsl")
                )
                .into(),
            ),
        });
        let sun = pipeline(device, &shader, true);
        let shadow = target(device, [2048; 2], DEPTH);
        let surfaces = device
            .create_texture_with_data(
                queue,
                &TextureDescriptor {
                    label: Some("world surfaces"),
                    size: Extent3d {
                        width: textures::SIZE,
                        height: textures::SIZE,
                        depth_or_array_layers: Material::ALL.len() as u32,
                    },
                    mip_level_count: textures::MIPS,
                    sample_count: 1,
                    dimension: TextureDimension::D2,
                    format: COLOR,
                    usage: TextureUsages::TEXTURE_BINDING,
                    view_formats: &[],
                },
                util::TextureDataOrder::LayerMajor,
                &textures::layers(),
            )
            .create_view(&Default::default());
        let sampler = device.create_sampler(&SamplerDescriptor {
            address_mode_u: AddressMode::Repeat,
            address_mode_v: AddressMode::Repeat,
            min_filter: FilterMode::Linear,
            mipmap_filter: MipmapFilterMode::Linear,
            mag_filter: FilterMode::Nearest,
            ..Default::default()
        });
        let comparison = device.create_sampler(&SamplerDescriptor {
            compare: Some(CompareFunction::LessEqual),
            min_filter: FilterMode::Linear,
            mag_filter: FilterMode::Linear,
            ..Default::default()
        });
        let camera = device.create_buffer(&BufferDescriptor {
            label: Some("camera"),
            size: 4 * 16,
            usage: BufferUsages::UNIFORM | BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let pipeline = pipeline(device, &shader, false);
        let bindings = device.create_bind_group(&BindGroupDescriptor {
            label: Some("world"),
            layout: &pipeline.get_bind_group_layout(0),
            entries: &[
                BindGroupEntry {
                    binding: 0,
                    resource: camera.as_entire_binding(),
                },
                BindGroupEntry {
                    binding: 1,
                    resource: BindingResource::TextureView(&surfaces),
                },
                BindGroupEntry {
                    binding: 2,
                    resource: BindingResource::Sampler(&sampler),
                },
                BindGroupEntry {
                    binding: 3,
                    resource: BindingResource::TextureView(&shadow),
                },
                BindGroupEntry {
                    binding: 4,
                    resource: BindingResource::Sampler(&comparison),
                },
            ],
        });
        let size = view_size(width, height);
        Self {
            models: None,
            studio: [0.; 4],
            color: target(device, size, COLOR),
            depth: target(device, size, DEPTH),
            pipeline,
            bindings,
            camera,
            vertices,
            offsets,
            count,
            shadow_count,
            sun,
            shadow,
            shadow_dirty: true,
            viewport: [0., 0., size[0] as f32, size[1] as f32],
        }
    }

    pub fn resize(&mut self, device: &Device, width: u32, height: u32) -> bool {
        let size = view_size(width, height);
        let texture = self.color.texture();
        if size == [texture.width(), texture.height()] {
            return false;
        }
        self.color = target(device, size, COLOR);
        self.depth = target(device, size, DEPTH);
        true
    }

    // A transform drag cannot change topology or move an object between material passes.
    pub fn preview(&mut self, queue: &Queue, index: usize, obj: &atomic::scene::Object) {
        if obj.model.is_some() {
            return;
        }
        let mut vertices = Vec::with_capacity(mesh::BOX_VERTICES as usize);
        mesh::append(&mut vertices, index, obj);
        let offset = self.offsets[index] * size_of::<mesh::Vertex>();
        queue.write_buffer(
            &self.vertices,
            offset as u64,
            bytemuck::cast_slice(&vertices),
        );
        self.shadow_dirty = true;
    }

    pub fn rebuild(&mut self, device: &Device, scene: &Scene) {
        let (mesh, shadow_count, offsets) = mesh::build(scene);
        self.offsets = offsets;
        self.shadow_count = shadow_count;
        self.vertices = device.create_buffer_init(&util::BufferInitDescriptor {
            label: Some("scene geometry"),
            contents: bytemuck::cast_slice(&mesh),
            usage: BufferUsages::VERTEX | BufferUsages::COPY_DST,
        });
        self.count = mesh.len() as u32;
        self.shadow_dirty = true;
    }

    pub fn update_camera(
        &mut self,
        queue: &Queue,
        camera: &Camera,
        area: [f32; 4],
        screen: [f32; 2],
        selected: Option<usize>,
    ) {
        let texture = self.color.texture();
        let [x, y, w, h] = area;
        let sx = texture.width() as f32 / screen[0];
        let sy = texture.height() as f32 / screen[1];
        self.viewport = [
            x * sx,
            y * sy,
            (w * sx).min(texture.width() as f32 - x * sx),
            (h * sy).min(texture.height() as f32 - y * sy),
        ];
        let aspect = w / h;
        let [x, y, z] = camera.position;
        let ([rx, ry, rz], [fx, fy, fz]) = camera.basis();
        let fov = if self.studio[0] > 0. {
            crate::editor::viewer::STUDIO_FOV
        } else {
            FOV_Y
        };
        let data = [
            [x, y, z, aspect],
            [rx, ry, rz, selected.map_or(0., |i| (i + 1) as f32)],
            [fx, fy, fz, (fov * 0.5).tan()],
            self.studio,
        ];
        queue.write_buffer(&self.camera, 0, bytemuck::cast_slice(&data));
    }

    pub fn update_models(&mut self, device: &Device, queue: &Queue, e: &crate::editor::Editor) {
        self.studio = e.viewer.as_ref().map_or([0.; 4], |viewer| {
            [
                1.,
                f32::from(viewer.grid),
                viewer.scene.objects[0].bounds().min[1] - 0.025,
                0.,
            ]
        });
        if self.models.is_none() && !e.scene().objects.iter().any(|o| o.model.is_some()) {
            return;
        }
        let models = self.models.get_or_insert_with(|| {
            crate::model_render::Models::new(device, &self.camera, &self.shadow)
        });
        self.shadow_dirty |= models.update(device, queue, e);
    }

    pub fn draw(&mut self, encoder: &mut CommandEncoder) {
        if self.shadow_dirty && self.studio[0] == 0. {
            let mut pass = encoder.begin_render_pass(&RenderPassDescriptor {
                label: Some("sun shadows"),
                depth_stencil_attachment: Some(depth_attachment(&self.shadow, StoreOp::Store)),
                ..Default::default()
            });
            pass.set_pipeline(&self.sun);
            pass.set_vertex_buffer(0, self.vertices.slice(..));
            pass.draw(0..self.shadow_count, 0..1);
            if let Some(models) = &self.models {
                models.draw(&mut pass, true, false);
            }
            self.shadow_dirty = false;
        }
        let mut pass = encoder.begin_render_pass(&RenderPassDescriptor {
            label: Some("world view"),
            color_attachments: &[Some(RenderPassColorAttachment {
                view: &self.color,
                depth_slice: None,
                resolve_target: None,
                ops: Operations {
                    load: LoadOp::Clear(Color::BLACK),
                    store: StoreOp::Store,
                },
            })],
            depth_stencil_attachment: Some(depth_attachment(&self.depth, StoreOp::Discard)),
            ..Default::default()
        });
        let [x, y, w, h] = self.viewport;
        pass.set_viewport(x, y, w, h, 0., 1.);
        pass.set_pipeline(&self.pipeline);
        pass.set_bind_group(0, &self.bindings, &[]);
        pass.set_vertex_buffer(0, self.vertices.slice(..));
        let opaque = self.shadow_count + mesh::BOX_VERTICES;
        pass.draw(0..opaque, 0..1);
        if let Some(models) = &self.models {
            models.draw(&mut pass, false, false);
        }
        if self.count > opaque {
            pass.set_pipeline(&self.pipeline);
            pass.set_bind_group(0, &self.bindings, &[]);
            pass.set_vertex_buffer(0, self.vertices.slice(..));
            pass.draw(opaque..self.count, 0..1);
        }
        if let Some(models) = &self.models
            && models.has_arms()
        {
            drop(pass);
            let mut hands = encoder.begin_render_pass(&RenderPassDescriptor {
                label: Some("first-person arms"),
                color_attachments: &[Some(RenderPassColorAttachment {
                    view: &self.color,
                    depth_slice: None,
                    resolve_target: None,
                    ops: Operations {
                        load: LoadOp::Load,
                        store: StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: Some(depth_attachment(&self.depth, StoreOp::Discard)),
                ..Default::default()
            });
            hands.set_viewport(x, y, w, h, 0., 1.);
            models.draw(&mut hands, false, true);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fits_landscape_and_portrait_views() {
        assert_eq!(view_size(2560, 1440), [1280, 720]);
        assert_eq!(view_size(900, 1200), [540, 720]);
        assert_eq!(view_size(800, 600), [800, 600]);
        assert_eq!(view_size(0, 0), [1, 1]);
    }
}
