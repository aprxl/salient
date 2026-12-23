use crate::editor::Editor;
use atomic::{
    equipment::Item,
    model::{Model, Sample, Vertex},
    scene::Object,
};
use std::sync::Arc;
use wgpu::{util::DeviceExt, *};

fn pipeline(device: &Device, module: &ShaderModule, shadow: bool) -> RenderPipeline {
    let colors = [Some(super::render::COLOR.into())];
    let attributes = vertex_attr_array![0=>Float32x3,1=>Float32x3,2=>Float32x2,3=>Uint32x4,4=>Float32x4,5=>Float32x4];
    device.create_render_pipeline(&RenderPipelineDescriptor {
        label: Some("GLB skinning"),
        layout: None,
        vertex: VertexState {
            module,
            entry_point: Some(if shadow {
                "model_shadow"
            } else {
                "model_vertex"
            }),
            buffers: &[VertexBufferLayout {
                array_stride: size_of::<Vertex>() as u64,
                step_mode: VertexStepMode::Vertex,
                attributes: &attributes,
            }],
            compilation_options: Default::default(),
        },
        fragment: (!shadow).then_some(FragmentState {
            module,
            entry_point: Some("model_fragment"),
            targets: &colors,
            compilation_options: Default::default(),
        }),
        primitive: Default::default(),
        multisample: Default::default(),
        depth_stencil: Some(DepthStencilState {
            format: super::render::DEPTH,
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
        multiview_mask: None,
        cache: None,
    })
}

struct Geometry {
    asset: Arc<Model>,
    vertices: Buffer,
    indices: Buffer,
    textures: Vec<BindGroup>,
}
impl Geometry {
    fn new(model: Arc<Model>, device: &Device, queue: &Queue, layout: &BindGroupLayout) -> Self {
        let buffer = |contents, usage| {
            device.create_buffer_init(&util::BufferInitDescriptor {
                label: Some("GLB geometry"),
                contents,
                usage,
            })
        };
        let vertices = buffer(bytemuck::cast_slice(&model.vertices), BufferUsages::VERTEX);
        let indices = buffer(bytemuck::cast_slice(&model.indices), BufferUsages::INDEX);
        let white = image::RgbaImage::from_pixel(1, 1, image::Rgba([255; 4]));
        let textures = model
            .images
            .iter()
            .chain([&white])
            .map(|image| {
                let texture = device.create_texture_with_data(
                    queue,
                    &TextureDescriptor {
                        label: Some("GLB base color"),
                        size: Extent3d {
                            width: image.width(),
                            height: image.height(),
                            depth_or_array_layers: 1,
                        },
                        dimension: TextureDimension::D2,
                        format: TextureFormat::Rgba8UnormSrgb,
                        view_formats: &[],
                        sample_count: 1,
                        mip_level_count: 1,
                        usage: TextureUsages::TEXTURE_BINDING,
                    },
                    util::TextureDataOrder::LayerMajor,
                    image.as_raw(),
                );
                let view = texture.create_view(&Default::default());
                device.create_bind_group(&BindGroupDescriptor {
                    label: Some("GLB texture"),
                    layout,
                    entries: &[BindGroupEntry {
                        binding: 0,
                        resource: BindingResource::TextureView(&view),
                    }],
                })
            })
            .collect();
        Self {
            asset: model,
            vertices,
            indices,
            textures,
        }
    }
}

#[derive(PartialEq)]
struct DrawState {
    placement: glam::Mat4,
    sample: Sample,
    fade: Option<(Sample, f32)>,
    first_person: bool,
    body: atomic::model::BodyPose,
}
struct Instance {
    last: Option<DrawState>,
    scratch: atomic::model::Pose,
    bytes: Vec<f32>,
    index: usize,
    mesh: Arc<Geometry>,
    bones: Buffer,
    pose: BindGroup,
    sun_pose: BindGroup,
    first_person: bool,
    hide_head: bool,
    visible: bool,
}
impl Instance {
    fn new(index: usize, mesh: Arc<Geometry>, device: &Device, renderer: &Models) -> Self {
        let bones = device.create_buffer(&BufferDescriptor {
            label: Some("joint palette"),
            size: 16 + mesh.asset.palette_len() as u64 * 64,
            usage: BufferUsages::STORAGE | BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let bind = |pipe: &RenderPipeline| {
            device.create_bind_group(&BindGroupDescriptor {
                label: Some("skin"),
                layout: &pipe.get_bind_group_layout(0),
                entries: &[BindGroupEntry {
                    binding: 0,
                    resource: bones.as_entire_binding(),
                }],
            })
        };
        Self {
            index,
            last: None,
            scratch: Default::default(),
            bytes: Vec::with_capacity(4 + 16 * mesh.asset.palette_len()),
            mesh,
            pose: bind(&renderer.color),
            sun_pose: bind(&renderer.sun),
            bones,
            first_person: false,
            hide_head: false,
            visible: false,
        }
    }
    fn update(&mut self, queue: &Queue, object: &Object, e: &Editor) -> bool {
        let link = object.model.as_ref().unwrap();
        let model = &self.mesh.asset;
        let body = link.is_body();
        let was_visible = self.visible;
        self.first_person = link.first_person && !body;
        self.hide_head = body && e.play.is_some();
        self.visible = !link.first_person || e.play.is_some() || e.selected == Some(self.index);
        if !self.visible {
            self.last = None;
            return was_visible && body;
        }
        let (sample, fade) = if let Some(viewer) = &e.viewer {
            (viewer.sample(), None)
        } else if let Some(play) = &e.play
            && link.first_person
        {
            (play.locomotion.current, play.locomotion.fade)
        } else if e.play.is_none() && e.selected == Some(self.index) {
            (
                Sample {
                    clip: link.clip,
                    seconds: e.animation.time,
                },
                None,
            )
        } else {
            (model.looped(link.clip, e.animation.clock), None)
        };
        let mut placement = model.placement(object);
        let mut pose = atomic::model::BodyPose::default();
        if body {
            if let Some(play) = &e.play {
                placement = glam::Mat4::from_translation(play.player.feet.into())
                    * glam::Mat4::from_rotation_y(-play.player.yaw)
                    * placement;
                pose = play.body_pose(placement);
            } else {
                let (feet, yaw) = e.preview_body();
                placement = glam::Mat4::from_translation(feet.into())
                    * glam::Mat4::from_rotation_y(-yaw)
                    * placement;
            }
        }
        let state = DrawState {
            placement,
            sample,
            fade,
            first_person: self.first_person,
            body: pose,
        };
        self.upload(queue, state)
    }

    fn upload(&mut self, queue: &Queue, state: DrawState) -> bool {
        if self.last.as_ref() == Some(&state) {
            return false;
        }
        let bytes = &mut self.bytes;
        bytes.clear();
        bytes.extend([
            (self.index + 1) as f32,
            f32::from(self.first_person),
            0.,
            0.,
        ]);
        for m in
            self.mesh
                .asset
                .evaluate_body(state.sample, state.fade, state.body, &mut self.scratch)
        {
            bytes.extend((state.placement * *m).to_cols_array());
        }
        self.last = Some(state);
        queue.write_buffer(&self.bones, 0, bytemuck::cast_slice(bytes));
        !self.first_person
    }

    fn attachment(&self) -> Option<(Item, glam::Mat4)> {
        let state = self.last.as_ref()?;
        let item = state.body.carry?.item;
        let hand = self.mesh.asset.right_hand(&self.scratch)?;
        Some((item, state.placement * hand * item.grip()))
    }
}

pub struct Models {
    color: RenderPipeline,
    sun: RenderPipeline,
    frame: BindGroup,
    instances: Vec<Instance>,
    props: Vec<(Item, Instance)>,
}

impl Models {
    pub fn new(device: &Device, camera: &Buffer, shadow: &TextureView) -> Self {
        let shader = device.create_shader_module(ShaderModuleDescriptor {
            label: Some("model shader"),
            source: ShaderSource::Wgsl(
                concat!(
                    include_str!("projection.wgsl"),
                    "\n",
                    include_str!("model.wgsl")
                )
                .into(),
            ),
        });
        let color = pipeline(device, &shader, false);
        let sun = pipeline(device, &shader, true);
        let sampler = device.create_sampler(&SamplerDescriptor {
            address_mode_u: AddressMode::Repeat,
            address_mode_v: AddressMode::Repeat,
            min_filter: FilterMode::Linear,
            mag_filter: FilterMode::Linear,
            ..Default::default()
        });
        let compare = device.create_sampler(&SamplerDescriptor {
            compare: Some(CompareFunction::LessEqual),
            min_filter: FilterMode::Linear,
            mag_filter: FilterMode::Linear,
            ..Default::default()
        });
        let frame = device.create_bind_group(&BindGroupDescriptor {
            label: Some("model view"),
            layout: &color.get_bind_group_layout(1),
            entries: &[
                BindGroupEntry {
                    binding: 0,
                    resource: camera.as_entire_binding(),
                },
                BindGroupEntry {
                    binding: 1,
                    resource: BindingResource::TextureView(shadow),
                },
                BindGroupEntry {
                    binding: 2,
                    resource: BindingResource::Sampler(&compare),
                },
                BindGroupEntry {
                    binding: 3,
                    resource: BindingResource::Sampler(&sampler),
                },
            ],
        });
        Self {
            color,
            sun,
            frame,
            instances: vec![],
            props: Vec::new(),
        }
    }

    pub fn update(&mut self, device: &Device, queue: &Queue, e: &Editor) -> bool {
        let mut active = 0;
        let mut redraw_shadow = false;
        for (i, obj) in e.scene().objects.iter().enumerate() {
            let Some(asset) = obj.model.as_ref().and_then(|m| m.asset.as_ref()) else {
                continue;
            };
            if !self
                .instances
                .get(active)
                .is_some_and(|s| s.index == i && Arc::ptr_eq(&s.mesh.asset, asset))
            {
                let mesh = self
                    .instances
                    .iter()
                    .find(|s| Arc::ptr_eq(&s.mesh.asset, asset))
                    .map(|s| s.mesh.clone())
                    .unwrap_or_else(|| {
                        Arc::new(Geometry::new(
                            asset.clone(),
                            device,
                            queue,
                            &self.color.get_bind_group_layout(2),
                        ))
                    });
                let instance = Instance::new(i, mesh, device, self);
                if active == self.instances.len() {
                    self.instances.push(instance);
                } else {
                    self.instances[active] = instance;
                }
            }
            let obj = e
                .preview()
                .filter(|(index, _)| *index == i)
                .map_or(obj, |(_, v)| v);
            redraw_shadow |= self.instances[active].update(queue, obj, e);
            active += 1;
        }
        redraw_shadow |= self.instances[active..]
            .iter()
            .any(|s| s.visible && !s.first_person);
        self.instances.truncate(active);
        // Cache each prop once per play session, including while the hand
        // is briefly free for a reach. Both passes use the final wrist.
        let attachment = self.instances.iter().find_map(Instance::attachment);
        if e.play.is_none() {
            redraw_shadow |= self.props.iter().any(|(_, s)| s.visible);
            self.props.clear();
        } else if let Some((item, _)) = attachment
            && !self.props.iter().any(|(id, _)| *id == item)
            && let Ok(asset) = item.asset()
        {
            let mesh = Geometry::new(asset, device, queue, &self.color.get_bind_group_layout(2));
            let instance = Instance::new(e.scene().objects.len(), Arc::new(mesh), device, self);
            self.props.push((item, instance));
        }
        for (id, held) in &mut self.props {
            let Some((_, placement)) = attachment.filter(|(item, _)| item == id) else {
                redraw_shadow |= held.visible;
                held.visible = false;
                continue;
            };
            redraw_shadow |= !held.visible;
            held.visible = true;
            redraw_shadow |= held.upload(
                queue,
                DrawState {
                    placement,
                    first_person: false,
                    sample: Sample::default(),
                    fade: None,
                    body: Default::default(),
                },
            );
        }
        redraw_shadow
    }

    pub fn has_arms(&self) -> bool {
        self.instances.iter().any(|s| s.visible && s.first_person)
    }

    pub fn draw(&self, pass: &mut RenderPass<'_>, shadow: bool, first_person: bool) {
        for s in self
            .instances
            .iter()
            .chain(self.props.iter().map(|(_, instance)| instance))
            .filter(|s| s.visible && s.first_person == first_person)
        {
            let mesh = &s.mesh;
            pass.set_vertex_buffer(0, mesh.vertices.slice(..));
            pass.set_index_buffer(mesh.indices.slice(..), IndexFormat::Uint32);
            if shadow {
                pass.set_pipeline(&self.sun);
                pass.set_bind_group(0, &s.sun_pose, &[]);
                pass.draw_indexed(0..mesh.asset.indices.len() as u32, 0, 0..1);
            } else {
                pass.set_pipeline(&self.color);
                pass.set_bind_group(0, &s.pose, &[]);
                pass.set_bind_group(1, &self.frame, &[]);
                for b in &mesh.asset.batches {
                    if s.hide_head && b.hide_from_owner {
                        continue;
                    }
                    let texture = b.image.unwrap_or(mesh.asset.images.len());
                    pass.set_bind_group(2, &mesh.textures[texture], &[]);
                    pass.draw_indexed(b.indices.clone(), 0, 0..1);
                }
            }
        }
    }
}
