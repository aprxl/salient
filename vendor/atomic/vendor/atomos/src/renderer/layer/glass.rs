//! Compositor presentation, procedural quads and cached, cropped backdrop blur.
//! Geometry and input stay in the caller's logical layout; presentation is paint.
use super::*;
use std::{
    cell::Cell,
    collections::hash_map::DefaultHasher,
    hash::{Hash, Hasher},
    rc::Weak,
};

/// Paint-only transform. Identity keeps an ordinary layer on the direct path.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Presentation {
    pub scale: f32,
    pub anchor: (f32, f32),
    pub offset: (f32, f32),
    pub opacity: f32,
    pub saturation: f32,
}
impl Default for Presentation {
    fn default() -> Self {
        Self {
            scale: 1.,
            anchor: (0., 0.),
            offset: (0., 0.),
            opacity: 1.,
            saturation: 1.,
        }
    }
}
impl Presentation {
    fn sanitized(self) -> Self {
        if ![
            self.scale,
            self.anchor.0,
            self.anchor.1,
            self.offset.0,
            self.offset.1,
            self.opacity,
            self.saturation,
        ]
        .iter()
        .all(|v| v.is_finite())
        {
            return Self::default();
        }
        Self {
            scale: self.scale.max(0.),
            opacity: self.opacity.clamp(0., 1.),
            saturation: self.saturation.max(0.),
            ..self
        }
    }
    pub(super) fn identity(self) -> bool {
        self.scale == 1. && self.offset == (0., 0.) && self.opacity == 1. && self.saturation == 1.
    }
}
#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct PresentUniform {
    transform: [f32; 4],
    colour: [f32; 4],
}
pub(super) struct PresentGpu {
    buffer: wgpu::Buffer,
    pub(super) bind: wgpu::BindGroup,
}
impl PresentGpu {
    fn new(device: &wgpu::Device, layout: &wgpu::BindGroupLayout) -> Self {
        let buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("presentation-uniform"),
            size: 32,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let bind = uniform_bind(device, layout, &buffer);
        Self { buffer, bind }
    }
    fn write(
        &self,
        queue: &wgpu::Queue,
        p: Presentation,
        size: (u32, u32),
        dpi: f32,
        max_luma: f32,
    ) {
        let ax = 2. * p.anchor.0 * dpi / size.0.max(1) as f32 - 1.;
        let ay = 1. - 2. * p.anchor.1 * dpi / size.1.max(1) as f32;
        let u = PresentUniform {
            transform: [
                p.scale,
                p.scale,
                (1. - p.scale) * ax + 2. * p.offset.0 * dpi / size.0.max(1) as f32,
                (1. - p.scale) * ay - 2. * p.offset.1 * dpi / size.1.max(1) as f32,
            ],
            colour: [p.opacity, p.saturation, max_luma, 0.],
        };
        queue.write_buffer(&self.buffer, 0, bytemuck::bytes_of(&u));
    }
}
const PRESENT: &str = r#"
struct U { transform:vec4<f32>, colour:vec4<f32> };
@group(0) @binding(0) var tex:texture_2d<f32>;
@group(0) @binding(1) var samp:sampler;
@group(1) @binding(0) var<uniform> u:U;
struct V { @builtin(position) pos:vec4<f32>, @location(0) uv:vec2<f32> };
@vertex fn vs_main(@location(0) pos:vec2<f32>,@location(1) uv:vec2<f32>)->V {
 var o:V;o.pos=vec4<f32>(pos*u.transform.xy+u.transform.zw,0.,1.);o.uv=uv;return o;
}
@fragment fn fs_main(v:V)->@location(0) vec4<f32> {
 let c=textureSample(tex,samp,v.uv);let a=c.a;
 if a<=0.00001{return vec4<f32>(0.);}
 let rgb=c.rgb/a;let l=dot(rgb,vec3<f32>(0.2126,0.7152,0.0722));
 var out=clamp(mix(vec3<f32>(l),rgb,u.colour.y),vec3<f32>(0.),vec3<f32>(1.));
 let ol=dot(out,vec3<f32>(0.2126,0.7152,0.0722));
 if u.colour.z>0.&&ol>u.colour.z {out*=u.colour.z/max(ol,0.00001);}
 return vec4<f32>(out*a,a)*u.colour.x;
}
"#;
pub(super) struct Pipelines {
    pub(super) present: wgpu::RenderPipeline,
    present_layout: wgpu::BindGroupLayout,
    down: wgpu::RenderPipeline,
    blur: wgpu::RenderPipeline,
    filter_layout: wgpu::BindGroupLayout,
}
impl Pipelines {
    pub(super) fn new(
        device: &wgpu::Device,
        format: wgpu::TextureFormat,
        samples: u32,
        texture_layout: &wgpu::BindGroupLayout,
    ) -> Self {
        let present_layout = uniform_layout(
            device,
            "presentation-layout",
            wgpu::ShaderStages::VERTEX_FRAGMENT,
        );
        let present = quad_pipeline(
            device,
            format,
            samples,
            PRESENT,
            &[texture_layout, &present_layout],
            Some(wgpu::BlendState::PREMULTIPLIED_ALPHA_BLENDING),
        );
        let filter_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("backdrop-filter-layout"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: true },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 2,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                    count: None,
                },
            ],
        });
        let down = quad_pipeline(device, format, 1, DOWN, &[&filter_layout], None);
        let blur = quad_pipeline(device, format, 1, BLUR, &[&filter_layout], None);
        Self {
            present,
            present_layout,
            down,
            blur,
            filter_layout,
        }
    }
}
fn uniform_layout(
    d: &wgpu::Device,
    label: &str,
    visibility: wgpu::ShaderStages,
) -> wgpu::BindGroupLayout {
    d.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
        label: Some(label),
        entries: &[wgpu::BindGroupLayoutEntry {
            binding: 0,
            visibility,
            ty: wgpu::BindingType::Buffer {
                ty: wgpu::BufferBindingType::Uniform,
                has_dynamic_offset: false,
                min_binding_size: None,
            },
            count: None,
        }],
    })
}
fn uniform_bind(
    d: &wgpu::Device,
    layout: &wgpu::BindGroupLayout,
    b: &wgpu::Buffer,
) -> wgpu::BindGroup {
    d.create_bind_group(&wgpu::BindGroupDescriptor {
        label: Some("quad-uniform-bind"),
        layout,
        entries: &[wgpu::BindGroupEntry {
            binding: 0,
            resource: b.as_entire_binding(),
        }],
    })
}
fn quad_pipeline(
    d: &wgpu::Device,
    format: wgpu::TextureFormat,
    samples: u32,
    src: &str,
    layouts: &[&wgpu::BindGroupLayout],
    blend: Option<wgpu::BlendState>,
) -> wgpu::RenderPipeline {
    let module = d.create_shader_module(wgpu::ShaderModuleDescriptor {
        label: Some("surface-quad-shader"),
        source: wgpu::ShaderSource::Wgsl(src.into()),
    });
    let layouts: Vec<_> = layouts.iter().map(|v| Some(*v)).collect();
    let layout = d.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
        label: Some("surface-quad-layout"),
        bind_group_layouts: &layouts,
        immediate_size: 0,
    });
    d.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some("surface-quad-pipeline"),
        layout: Some(&layout),
        vertex: wgpu::VertexState {
            module: &module,
            entry_point: Some("vs_main"),
            buffers: &[CompositeVertex::layout()],
            compilation_options: Default::default(),
        },
        fragment: Some(wgpu::FragmentState {
            module: &module,
            entry_point: Some("fs_main"),
            targets: &[Some(wgpu::ColorTargetState {
                format,
                blend,
                write_mask: wgpu::ColorWrites::ALL,
            })],
            compilation_options: Default::default(),
        }),
        primitive: wgpu::PrimitiveState::default(),
        depth_stencil: blend.is_some().then(content_stencil_state),
        multisample: wgpu::MultisampleState {
            count: samples,
            mask: !0,
            alpha_to_coverage_enabled: false,
        },
        multiview_mask: None,
        cache: None,
    })
}

/// A renderer-owned procedural quad. `shade(uv, device_position)` returns
/// premultiplied linear RGBA. The uniform `quad` provides physical bounds,
/// screen size/DPI, and the caller's fixed-length vec4 data array.
#[derive(Clone)]
pub struct SurfaceShader(Rc<SurfaceShaderGpu>);
struct SurfaceShaderGpu {
    pipeline: wgpu::RenderPipeline,
    layout: wgpu::BindGroupLayout,
    owner: Rc<RefCell<TextStack>>,
    vectors: usize,
}
impl std::fmt::Debug for SurfaceShader {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_tuple("SurfaceShader")
            .field(&Rc::as_ptr(&self.0))
            .finish()
    }
}
impl PartialEq for SurfaceShader {
    fn eq(&self, other: &Self) -> bool {
        Rc::ptr_eq(&self.0, &other.0)
    }
}
impl SurfaceShader {
    pub(crate) fn hash<H: Hasher>(&self, h: &mut H) {
        std::ptr::hash(Rc::as_ptr(&self.0), h);
    }
}
pub(super) struct SurfaceDraw {
    pub(super) shader: SurfaceShader,
    uniform: wgpu::Buffer,
    bind: wgpu::BindGroup,
    previous: Vec<[f32; 4]>,
}
impl SurfaceDraw {
    pub(super) fn new(d: &wgpu::Device, shader: SurfaceShader) -> Self {
        let uniform = d.create_buffer(&wgpu::BufferDescriptor {
            label: Some("procedural-surface-uniform"),
            size: ((shader.0.vectors + 2) * 16) as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let bind = uniform_bind(d, &shader.0.layout, &uniform);
        Self {
            shader,
            uniform,
            bind,
            previous: Vec::new(),
        }
    }
    pub(super) fn update(
        &mut self,
        q: &wgpu::Queue,
        rect: [f32; 4],
        screen: (u32, u32),
        dpi: f32,
        data: &[[f32; 4]],
        opacity: f32,
    ) {
        let mut values = Vec::with_capacity(data.len() + 2);
        values.push(rect);
        values.push([screen.0 as f32, screen.1 as f32, dpi, opacity]);
        values.extend_from_slice(data);
        if self.previous != values {
            q.write_buffer(&self.uniform, 0, bytemuck::cast_slice(&values));
            self.previous = values;
        }
    }
    pub(super) fn record(&self, pass: &mut wgpu::RenderPass<'_>, quad: &wgpu::Buffer, depth: u32) {
        pass.set_pipeline(&self.shader.0.pipeline);
        pass.set_bind_group(0, &self.bind, &[]);
        pass.set_vertex_buffer(0, quad.slice(..));
        pass.set_stencil_reference(depth);
        pass.draw(0..6, 0..1);
    }
}

/// Parameters for one floating surface. Bounds are logical x/y/width/height.
/// Source capture is half resolution, falling back to quarter for the byte cap.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BackdropOptions {
    pub bounds: [f32; 4],
    pub radius: f32,
    pub maximum_radius: f32,
    pub opacity: f32,
    pub saturation: f32,
    pub maximum_luminance: f32,
    pub maximum_bytes: u64,
    pub maximum_surfaces: u32,
    pub cpu_budget_micros: u64,
}
impl Default for BackdropOptions {
    fn default() -> Self {
        Self {
            bounds: [0.; 4],
            radius: 0.,
            maximum_radius: 0.,
            opacity: 1.,
            saturation: 1.,
            maximum_luminance: 0.,
            maximum_bytes: 8 * 1024 * 1024,
            maximum_surfaces: 2,
            cpu_budget_micros: 0,
        }
    }
}
#[derive(Clone, Copy, Default, Debug, PartialEq, Eq)]
pub struct BackdropStats {
    pub updates: u64,
    pub texture_bytes: u64,
    pub active: bool,
    pub budget_fallback: bool,
}
/// Cached blur of an earlier, plain scene layer. It never borrows UI closures.
pub struct Backdrop {
    layer: Layer,
    source: Weak<RefCell<LayerInner>>,
    failed: Cell<bool>,
}
impl Backdrop {
    pub(crate) fn new(layer: Layer, source: &Layer) -> Result<Self, String> {
        if !Rc::ptr_eq(&layer.0.borrow().text_stack, &source.0.borrow().text_stack) {
            return Err("backdrop source belongs to another renderer".into());
        }
        Ok(Self {
            layer,
            source: Rc::downgrade(&source.0),
            failed: Cell::new(false),
        })
    }
    /// Returns false when the caller must paint its opaque fallback. A CPU/byte
    /// budget failure is latched until clear(), i.e. the end of this surface life.
    pub fn set(&self, options: BackdropOptions) -> bool {
        if self.failed.get() {
            return false;
        }
        if !options
            .bounds
            .iter()
            .chain([
                &options.radius,
                &options.maximum_radius,
                &options.opacity,
                &options.saturation,
                &options.maximum_luminance,
            ])
            .all(|v| v.is_finite())
            || options.bounds[2] <= 0.
            || options.bounds[3] <= 0.
        {
            self.clear();
            return false;
        }
        let Some(source) = self.source.upgrade() else {
            self.clear();
            return false;
        };
        let source = source.borrow();
        if source.backdrop.is_some()
            || source.effect.is_some()
            || source.clip.is_some()
            || !source.presentation.identity()
        {
            return false;
        }
        let mut target = self.layer.0.borrow_mut();
        if let Some(state) = &target.backdrop
            && state.failed
        {
            self.failed.set(true);
            return false;
        }
        if target.backdrop.is_none() {
            if source.backdrop_users.get() >= options.maximum_surfaces {
                return false;
            }
            source.backdrop_users.set(source.backdrop_users.get() + 1);
            target.backdrop = Some(BackdropState {
                source: self.source.clone(),
                _lease: Some(Lease(source.backdrop_users.clone())),
                options,
                gpu: None,
                hash: None,
                updates: 0,
                failed: false,
            });
        }
        let state = target.backdrop.as_mut().unwrap();
        state.options = options;
        let shape = Some(ClipShape::Rectangle {
            top_left: (options.bounds[0], options.bounds[1]),
            size: (options.bounds[2], options.bounds[3]),
            rounding: Rounding::NONE,
        });
        if target.clip != shape {
            target.clip = shape;
            target.rebuild_layer_clip();
        }
        true
    }
    pub fn clear(&self) {
        let mut inner = self.layer.0.borrow_mut();
        inner.backdrop = None;
        inner.clip = None;
        inner.layer_clip = None;
        self.failed.set(false);
    }
    pub fn stats(&self) -> BackdropStats {
        let inner = self.layer.0.borrow();
        match &inner.backdrop {
            Some(s) => BackdropStats {
                updates: s.updates,
                texture_bytes: s.gpu.as_ref().map_or(0, |g| g.bytes()),
                active: s.gpu.is_some() && !s.failed,
                budget_fallback: s.failed,
            },
            None => BackdropStats {
                budget_fallback: self.failed.get(),
                ..Default::default()
            },
        }
    }
}
struct Lease(Rc<Cell<u32>>);
impl Drop for Lease {
    fn drop(&mut self) {
        self.0.set(self.0.get().saturating_sub(1));
    }
}
pub(super) struct Stamp {
    bounds: Option<Rect>,
    hash: u64,
}
impl Stamp {
    pub(super) fn new(hash: u64, bounds: Option<Rect>, clip: Option<Rect>) -> Self {
        Self {
            bounds: match (bounds, clip) {
                (Some(a), Some(b)) => Some([
                    a[0].max(b[0]),
                    a[1].max(b[1]),
                    a[2].min(b[2]),
                    a[3].min(b[3]),
                ]),
                (Some(a), None) | (None, Some(a)) => Some(a),
                _ => None,
            },
            hash,
        }
    }
}
pub(super) fn command_hash(command: &DrawCommand) -> u64 {
    let mut h = DefaultHasher::new();
    command.hash(&mut h);
    h.finish()
}
pub(super) fn clip_bounds(shape: &ClipShape, dpi: f32) -> Option<Rect> {
    match shape {
        ClipShape::Rectangle { top_left, size, .. } => Some([
            top_left.0 * dpi,
            top_left.1 * dpi,
            (top_left.0 + size.0) * dpi,
            (top_left.1 + size.1) * dpi,
        ]),
        ClipShape::Circle { center, radius } => Some([
            (center.0 - radius) * dpi,
            (center.1 - radius) * dpi,
            (center.0 + radius) * dpi,
            (center.1 + radius) * dpi,
        ]),
        ClipShape::Polygon { vertices } => {
            let mut b = [
                f32::INFINITY,
                f32::INFINITY,
                f32::NEG_INFINITY,
                f32::NEG_INFINITY,
            ];
            for &(x, y) in vertices {
                b[0] = b[0].min(x * dpi);
                b[1] = b[1].min(y * dpi);
                b[2] = b[2].max(x * dpi);
                b[3] = b[3].max(y * dpi);
            }
            Some(b)
        }
        ClipShape::Path { .. } => None,
    }
}
fn intersects(a: Rect, b: Rect) -> bool {
    a[0] < b[2] && b[0] < a[2] && a[1] < b[3] && b[1] < a[3] && a[0] < a[2] && a[1] < a[3]
}
impl LayerInner {
    pub(super) fn sync_presentation(&self) {
        if let Some(gpu) = &self.presentation_gpu {
            gpu.write(
                &self.queue,
                self.presentation,
                self.size,
                self.scale_factor,
                0.,
            );
        }
    }
    fn region_hash(&self, region: Rect) -> u64 {
        let mut hash = DefaultHasher::new();
        self.size.hash(&mut hash);
        self.scale_factor.to_bits().hash(&mut hash);
        for stamp in &self.region_stamps {
            if stamp.bounds.is_none_or(|b| intersects(b, region)) {
                stamp.hash.hash(&mut hash);
            }
        }
        hash.finish()
    }
}
#[derive(Clone, Copy, Debug, PartialEq)]
struct Region {
    crop: [f32; 4],
    active: (u32, u32),
    allocated: (u32, u32),
    factor: f32,
}
fn region(options: BackdropOptions, size: (u32, u32), dpi: f32, factor: f32) -> Option<Region> {
    let [x, y, w, h] = options.bounds;
    let pad = options.maximum_radius.max(options.radius).max(0.) * dpi;
    let left = (x * dpi - pad).floor().max(0.);
    let top = (y * dpi - pad).floor().max(0.);
    let right = ((x + w) * dpi + pad).ceil().min(size.0 as f32);
    let bottom = ((y + h) * dpi + pad).ceil().min(size.1 as f32);
    if right <= left || bottom <= top {
        return None;
    }
    let active = (
        ((right - left) * factor).ceil().max(1.) as u32,
        ((bottom - top) * factor).ceil().max(1.) as u32,
    );
    Some(Region {
        crop: [left, top, right - left, bottom - top],
        active,
        allocated: (active.0.div_ceil(32) * 32, active.1.div_ceil(32) * 32),
        factor,
    })
}
pub(super) struct BackdropState {
    source: Weak<RefCell<LayerInner>>,
    _lease: Option<Lease>,
    options: BackdropOptions,
    gpu: Option<BackdropGpu>,
    hash: Option<(u64, Region, u32)>,
    updates: u64,
    failed: bool,
}
impl BackdropState {
    pub(super) fn encode(&mut self, inner: &LayerInner, encoder: &mut wgpu::CommandEncoder) -> u32 {
        if self.failed {
            return 0;
        }
        let started = std::time::Instant::now();
        let Some(source) = self.source.upgrade() else {
            self.gpu = None;
            return 0;
        };
        let source = source.borrow();
        let Some(mut plan) = region(self.options, inner.size, inner.scale_factor, 0.5) else {
            self.gpu = None;
            return 0;
        };
        if plan.allocated.0 as u64 * plan.allocated.1 as u64 * 8 > self.options.maximum_bytes {
            plan = region(self.options, inner.size, inner.scale_factor, 0.25).unwrap();
        }
        if plan.allocated.0 as u64 * plan.allocated.1 as u64 * 8 > self.options.maximum_bytes
            || plan.allocated.0 > inner.device.limits().max_texture_dimension_2d
            || plan.allocated.1 > inner.device.limits().max_texture_dimension_2d
        {
            self.failed = true;
            self.gpu = None;
            self._lease = None;
            return 0;
        }
        let resize = self.gpu.as_ref().is_none_or(|g| {
            g.plan.allocated != plan.allocated || g.source_epoch != source.texture_epoch
        });
        if resize {
            self.gpu = Some(BackdropGpu::new(inner, &source, plan));
            self.hash = None;
        }
        let signature = (
            source.region_hash([
                plan.crop[0],
                plan.crop[1],
                plan.crop[0] + plan.crop[2],
                plan.crop[1] + plan.crop[3],
            ]),
            plan,
            self.options.radius.to_bits(),
        );
        let gpu = self.gpu.as_mut().unwrap();
        gpu.configure(inner, plan, self.options);
        let passes = if self.hash != Some(signature) {
            gpu.encode(inner, encoder);
            self.hash = Some(signature);
            self.updates += 1;
            5
        } else {
            0
        };
        if self.options.cpu_budget_micros > 0
            && started.elapsed().as_micros() > u128::from(self.options.cpu_budget_micros)
        {
            self.failed = true;
            self.gpu = None;
            self._lease = None;
        }
        passes
    }
    pub(super) fn record(
        &self,
        inner: &LayerInner,
        pass: &mut wgpu::RenderPass<'_>,
        surface: [u32; 4],
    ) {
        let Some(gpu) = self.gpu.as_ref().filter(|_| !self.failed) else {
            return;
        };
        let mut clip = ClipStack::new(surface);
        if let Some(c) = &inner.layer_clip {
            inner.clip_open(pass, &mut clip, &c.op, (&c.vertex_buffer, &c.index_buffer));
        }
        if clip.skipping == 0 {
            pass.set_pipeline(&inner.glass.present);
            pass.set_bind_group(0, &gpu.output_bind, &[]);
            pass.set_bind_group(1, &gpu.present.bind, &[]);
            pass.set_vertex_buffer(0, gpu.quad.slice(..));
            pass.set_stencil_reference(clip.depth);
            pass.draw(0..6, 0..1);
        }
        inner.clip_close_all(pass, &mut clip);
    }
    pub(super) fn bytes(&self) -> u64 {
        self.gpu.as_ref().map_or(0, |g| g.bytes())
    }
}
struct BackdropGpu {
    _a: wgpu::Texture,
    a: wgpu::TextureView,
    _b: wgpu::Texture,
    b: wgpu::TextureView,
    down_uniform: wgpu::Buffer,
    blur_uniform: wgpu::Buffer,
    down_bind: wgpu::BindGroup,
    blur_a: wgpu::BindGroup,
    blur_b: wgpu::BindGroup,
    output_bind: wgpu::BindGroup,
    quad: wgpu::Buffer,
    present: PresentGpu,
    plan: Region,
    source_epoch: u64,
}
impl BackdropGpu {
    fn new(inner: &LayerInner, source: &LayerInner, plan: Region) -> Self {
        let (a, av) = create_layer_texture(&inner.device, inner.format, plan.allocated);
        let (b, bv) = create_layer_texture(&inner.device, inner.format, plan.allocated);
        let make = |label| {
            inner.device.create_buffer(&wgpu::BufferDescriptor {
                label: Some(label),
                size: 48,
                usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            })
        };
        let down_uniform = make("backdrop-crop-uniform");
        let blur_uniform = make("backdrop-kawase-uniform");
        let bind = |uniform, view| {
            create_effect_bind_group(
                &inner.device,
                &inner.glass.filter_layout,
                uniform,
                view,
                &inner.composite_sampler,
            )
        };
        let down_bind = bind(&down_uniform, &source.composite_source_view);
        let blur_a = bind(&blur_uniform, &av);
        let blur_b = bind(&blur_uniform, &bv);
        let output_bind = create_composite_bind_group(
            &inner.device,
            &inner.composite_bind_group_layout,
            &inner.composite_sampler,
            &av,
        );
        let quad = inner.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("backdrop-region-quad"),
            size: (6 * size_of::<CompositeVertex>()) as u64,
            usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let present = PresentGpu::new(&inner.device, &inner.glass.present_layout);
        Self {
            _a: a,
            a: av,
            _b: b,
            b: bv,
            down_uniform,
            blur_uniform,
            down_bind,
            blur_a,
            blur_b,
            output_bind,
            quad,
            present,
            plan,
            source_epoch: source.texture_epoch,
        }
    }
    fn configure(&mut self, inner: &LayerInner, plan: Region, options: BackdropOptions) {
        self.plan = plan;
        let crop = plan.crop;
        let alloc = [plan.allocated.0 as f32, plan.allocated.1 as f32];
        let down = [
            crop,
            [
                inner.size.0 as f32,
                inner.size.1 as f32,
                plan.active.0 as f32,
                plan.active.1 as f32,
            ],
            [alloc[0], alloc[1], 0., 0.],
        ];
        let offset = options.radius.max(0.) * inner.scale_factor * plan.factor / (8.0f32).sqrt();
        let blur = [
            [
                plan.active.0 as f32,
                plan.active.1 as f32,
                alloc[0],
                alloc[1],
            ],
            [offset, 0., 0., 0.],
            [0.; 4],
        ];
        inner
            .queue
            .write_buffer(&self.down_uniform, 0, bytemuck::cast_slice(&down));
        inner
            .queue
            .write_buffer(&self.blur_uniform, 0, bytemuck::cast_slice(&blur));
        let mut quad = COMPOSITE_QUAD.to_vec();
        for v in &mut quad {
            let uv = v.uv;
            v.position = [
                2. * (crop[0] + uv[0] * crop[2]) / inner.size.0 as f32 - 1.,
                1. - 2. * (crop[1] + uv[1] * crop[3]) / inner.size.1 as f32,
            ];
            v.uv = [
                uv[0] * plan.active.0 as f32 / alloc[0],
                uv[1] * plan.active.1 as f32 / alloc[1],
            ];
        }
        inner
            .queue
            .write_buffer(&self.quad, 0, bytemuck::cast_slice(&quad));
        self.present.write(
            &inner.queue,
            Presentation {
                opacity: options.opacity.clamp(0., 1.),
                saturation: options.saturation.max(0.),
                ..Default::default()
            },
            inner.size,
            inner.scale_factor,
            options.maximum_luminance,
        );
    }
    fn encode(&self, inner: &LayerInner, encoder: &mut wgpu::CommandEncoder) {
        filter_pass(
            encoder,
            &inner.glass.down,
            &self.down_bind,
            &self.a,
            &inner.composite_quad_vbuf,
            self.plan.active,
        );
        for (to, bind) in [
            (&self.b, &self.blur_a),
            (&self.a, &self.blur_b),
            (&self.b, &self.blur_a),
            (&self.a, &self.blur_b),
        ] {
            filter_pass(
                encoder,
                &inner.glass.blur,
                bind,
                to,
                &inner.composite_quad_vbuf,
                self.plan.active,
            );
        }
    }
    fn bytes(&self) -> u64 {
        self.plan.allocated.0 as u64 * self.plan.allocated.1 as u64 * 8
    }
}
fn filter_pass(
    encoder: &mut wgpu::CommandEncoder,
    pipeline: &wgpu::RenderPipeline,
    bind: &wgpu::BindGroup,
    target: &wgpu::TextureView,
    quad: &wgpu::Buffer,
    size: (u32, u32),
) {
    let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
        label: Some("cropped-backdrop-filter"),
        color_attachments: &[Some(wgpu::RenderPassColorAttachment {
            view: target,
            depth_slice: None,
            resolve_target: None,
            ops: wgpu::Operations {
                load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT),
                store: wgpu::StoreOp::Store,
            },
        })],
        depth_stencil_attachment: None,
        timestamp_writes: None,
        occlusion_query_set: None,
        multiview_mask: None,
    });
    pass.set_pipeline(pipeline);
    pass.set_bind_group(0, bind, &[]);
    pass.set_vertex_buffer(0, quad.slice(..));
    pass.set_viewport(0., 0., size.0 as f32, size.1 as f32, 0., 1.);
    pass.set_scissor_rect(0, 0, size.0, size.1);
    pass.draw(0..6, 0..1);
}
const DOWN: &str = r#"
struct U { crop:vec4<f32>, size:vec4<f32>, allocated:vec4<f32> };
@group(0) @binding(0) var<uniform> u:U;
@group(0) @binding(1) var tex:texture_2d<f32>;
@group(0) @binding(2) var samp:sampler;
struct V { @builtin(position) pos:vec4<f32>, @location(0) uv:vec2<f32> };
@vertex fn vs_main(@location(0) pos:vec2<f32>,@location(1) uv:vec2<f32>)->V {var o:V;o.pos=vec4<f32>(pos,0.,1.);o.uv=uv;return o;}
@fragment fn fs_main(v:V)->@location(0) vec4<f32> {
 let uv=(u.crop.xy+v.uv*u.crop.zw)/u.size.xy;let d=0.5/u.size.xy;
 return (textureSampleLevel(tex,samp,uv+vec2<f32>(-d.x,-d.y),0.)+textureSampleLevel(tex,samp,uv+vec2<f32>(d.x,-d.y),0.)+textureSampleLevel(tex,samp,uv+vec2<f32>(-d.x,d.y),0.)+textureSampleLevel(tex,samp,uv+d,0.))*0.25;
}
"#;
const BLUR: &str = r#"
struct U { size:vec4<f32>, kernel:vec4<f32>, unused:vec4<f32> };
@group(0) @binding(0) var<uniform> u:U;
@group(0) @binding(1) var tex:texture_2d<f32>;
@group(0) @binding(2) var samp:sampler;
struct V { @builtin(position) pos:vec4<f32>, @location(0) uv:vec2<f32> };
@vertex fn vs_main(@location(0) pos:vec2<f32>,@location(1) uv:vec2<f32>)->V {var o:V;o.pos=vec4<f32>(pos,0.,1.);o.uv=uv;return o;}
fn sample_at(uv:vec2<f32>)->vec4<f32>{return textureSampleLevel(tex,samp,clamp(uv,0.5/u.size.zw,(u.size.xy-0.5)/u.size.zw),0.);}
@fragment fn fs_main(v:V)->@location(0) vec4<f32>{let uv=v.uv*u.size.xy/u.size.zw;let d=vec2<f32>(u.kernel.x)/u.size.zw;return(sample_at(uv)*4.+sample_at(uv+d)+sample_at(uv-d)+sample_at(uv+vec2<f32>(d.x,-d.y))+sample_at(uv+vec2<f32>(-d.x,d.y)))*0.125;}
"#;
impl Layer {
    pub fn set_presentation(&self, value: Presentation) {
        let mut inner = self.0.borrow_mut();
        let value = value.sanitized();
        if inner.presentation == value {
            return;
        }
        inner.presentation = value;
        if !value.identity() {
            if inner.presentation_gpu.is_none() {
                inner.presentation_gpu =
                    Some(PresentGpu::new(&inner.device, &inner.glass.present_layout));
            }
            inner.presentation_gpu.as_ref().unwrap().write(
                &inner.queue,
                value,
                inner.size,
                inner.scale_factor,
                0.,
            );
        }
        inner.sync_target();
    }
    pub fn create_surface_shader(
        &self,
        source: &str,
        vectors: usize,
    ) -> Result<SurfaceShader, String> {
        self.create_quad_shader(
            source,
            vectors,
            "return shade(v.uv,v.pos.xy)*quad.screen.w;",
            wgpu::BlendState::PREMULTIPLIED_ALPHA_BLENDING,
        )
    }

    /// Builds a quad whose shader returns linear RGB gains in 0..=2 and
    /// their strength in alpha. The blend unit scales the already-drawn
    /// pixels in place, so the caller needs no offscreen target or copy.
    pub fn create_color_filter_shader(
        &self,
        source: &str,
        vectors: usize,
    ) -> Result<SurfaceShader, String> {
        self.create_quad_shader(
            source,
            vectors,
            "let gain = shade(v.uv,v.pos.xy); return vec4<f32>(mix(vec3<f32>(1.),gain.rgb,clamp(gain.a*quad.screen.w,0.,1.))*0.5,0.);",
            wgpu::BlendState {
                // Dst × Src + Src × Dst = 2 × Src × Dst. The shader
                // supplies half the gain so values above one are possible.
                color: wgpu::BlendComponent {
                    src_factor: wgpu::BlendFactor::Dst,
                    dst_factor: wgpu::BlendFactor::Src,
                    operation: wgpu::BlendOperation::Add,
                },
                alpha: wgpu::BlendComponent {
                    src_factor: wgpu::BlendFactor::Zero,
                    dst_factor: wgpu::BlendFactor::One,
                    operation: wgpu::BlendOperation::Add,
                },
            },
        )
    }

    fn create_quad_shader(
        &self,
        source: &str,
        vectors: usize,
        fragment: &str,
        blend: wgpu::BlendState,
    ) -> Result<SurfaceShader, String> {
        if vectors == 0 || vectors > 1024 {
            return Err("surface uniform vector count must be 1..1024".into());
        }
        let inner = self.0.borrow();
        let code = format!(
            r#"
struct QuadData {{ bounds:vec4<f32>, screen:vec4<f32>, data:array<vec4<f32>,{vectors}> }};
@group(0) @binding(0) var<uniform> quad:QuadData;
struct V {{ @builtin(position) pos:vec4<f32>, @location(0) uv:vec2<f32> }};
@vertex fn vs_main(@location(0) pos:vec2<f32>,@location(1) uv:vec2<f32>)->V {{var o:V;let p=quad.bounds.xy+uv*quad.bounds.zw;o.pos=vec4<f32>(2.*p.x/quad.screen.x-1.,1.-2.*p.y/quad.screen.y,0.,1.);o.uv=uv;return o;}}
{source}
@fragment fn fs_main(v:V)->@location(0) vec4<f32>{{{fragment}}}
"#
        );
        let layout = uniform_layout(
            &inner.device,
            "procedural-surface-layout",
            wgpu::ShaderStages::VERTEX_FRAGMENT,
        );
        let scope = inner.device.push_error_scope(wgpu::ErrorFilter::Validation);
        let pipeline = quad_pipeline(
            &inner.device,
            inner.format,
            inner.samples,
            &code,
            &[&layout],
            Some(blend),
        );
        if let Some(error) = pollster::block_on(scope.pop()) {
            return Err(error.to_string());
        }
        Ok(SurfaceShader(Rc::new(SurfaceShaderGpu {
            pipeline,
            layout,
            owner: inner.text_stack.clone(),
            vectors,
        })))
    }
    pub fn draw_surface(
        &self,
        shader: &SurfaceShader,
        top_left: (f32, f32),
        size: (f32, f32),
        data: Rc<[[f32; 4]]>,
    ) -> Result<(), String> {
        let mut inner = self.0.borrow_mut();
        if !Rc::ptr_eq(&inner.text_stack, &shader.0.owner) {
            return Err("surface shader belongs to another renderer".into());
        }
        if data.len() != shader.0.vectors {
            return Err("surface uniform length mismatch".into());
        }
        if ![top_left.0, top_left.1, size.0, size.1]
            .iter()
            .all(|v| v.is_finite())
            || size.0 <= 0.
            || size.1 <= 0.
        {
            return Ok(());
        }
        inner.push(DrawCommand::Surface {
            shader: shader.clone(),
            top_left: [top_left.0, top_left.1],
            size: [size.0, size.1],
            data,
            opacity: 1.,
        });
        Ok(())
    }
}
