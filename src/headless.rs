//! A device with no window, for captures and measurements.

pub struct Gpu {
    pub device: wgpu::Device,
    pub queue: wgpu::Queue,
    pub info: wgpu::AdapterInfo,
    pub timestamps: bool,
}

impl Gpu {
    /// `want` is `integrated`, `discrete` or part of an adapter's name.
    pub fn new(want: Option<&str>) -> Result<Self, String> {
        let instance = wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle());
        let adapters = pollster::block_on(instance.enumerate_adapters(wgpu::Backends::all()));
        let matches = |a: &wgpu::Adapter| {
            let info = a.get_info();
            match want {
                Some("integrated") => info.device_type == wgpu::DeviceType::IntegratedGpu,
                Some("discrete") => info.device_type == wgpu::DeviceType::DiscreteGpu,
                Some(name) => info.name.to_lowercase().contains(&name.to_lowercase()),
                None => info.device_type == wgpu::DeviceType::DiscreteGpu,
            }
        };
        // Vulkan first: it has the dependable timestamps on Windows.
        let chosen = adapters
            .iter()
            .filter(|a| matches(a))
            .min_by_key(|a| u8::from(a.get_info().backend != wgpu::Backend::Vulkan))
            .cloned()
            .or_else(|| {
                if want.is_some() {
                    None
                } else {
                    adapters.first().cloned()
                }
            })
            .ok_or_else(|| {
                let names: Vec<String> = adapters
                    .iter()
                    .map(|a| {
                        let i = a.get_info();
                        format!("{} ({:?}, {:?})", i.name, i.device_type, i.backend)
                    })
                    .collect();
                format!("no matching GPU adapter among: {}", names.join(", "))
            })?;
        let timestamps = chosen.features().contains(wgpu::Features::TIMESTAMP_QUERY);
        let (device, queue) = pollster::block_on(chosen.request_device(&wgpu::DeviceDescriptor {
            label: Some("salient headless"),
            required_features: if timestamps {
                wgpu::Features::TIMESTAMP_QUERY
            } else {
                wgpu::Features::empty()
            },
            ..Default::default()
        }))
        .map_err(|e| e.to_string())?;
        Ok(Self {
            info: chosen.get_info(),
            device,
            queue,
            timestamps,
        })
    }

    pub fn wait(&self) -> Result<(), String> {
        self.device
            .poll(wgpu::PollType::wait_indefinitely())
            .map(drop)
            .map_err(|e| e.to_string())
    }

    /// Copy a mapped buffer's bytes back.
    pub fn fetch(&self, buffer: &wgpu::Buffer) -> Result<Vec<u8>, String> {
        let (tx, rx) = std::sync::mpsc::channel();
        buffer.slice(..).map_async(wgpu::MapMode::Read, move |r| {
            let _ = tx.send(r);
        });
        self.wait()?;
        rx.recv()
            .map_err(|e| e.to_string())?
            .map_err(|e| e.to_string())?;
        let bytes = buffer.slice(..).get_mapped_range().to_vec();
        buffer.unmap();
        Ok(bytes)
    }

    /// The tightly packed RGBA rows of a texture view's texture.
    pub fn read(&self, view: &wgpu::TextureView, size: [u32; 2]) -> Result<Vec<u8>, String> {
        let row = size[0] * 4;
        let padded = row.next_multiple_of(wgpu::COPY_BYTES_PER_ROW_ALIGNMENT);
        let buffer = self.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("readback"),
            size: u64::from(padded) * u64::from(size[1]),
            usage: wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let mut encoder = self.device.create_command_encoder(&Default::default());
        encoder.copy_texture_to_buffer(
            view.texture().as_image_copy(),
            wgpu::TexelCopyBufferInfo {
                buffer: &buffer,
                layout: wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(padded),
                    rows_per_image: None,
                },
            },
            wgpu::Extent3d {
                width: size[0],
                height: size[1],
                depth_or_array_layers: 1,
            },
        );
        self.queue.submit([encoder.finish()]);
        let bytes = self.fetch(&buffer)?;
        Ok(bytes
            .chunks(padded as usize)
            .flat_map(|r| &r[..row as usize])
            .copied()
            .collect())
    }
}
