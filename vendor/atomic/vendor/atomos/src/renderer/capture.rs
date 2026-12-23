//! On-demand readback of the production compositor, independent of the swapchain.
use super::*;
use std::sync::mpsc;

/// A submitted frame copy. Waiting and conversion can run on a worker thread.
pub struct Capture {
    device: wgpu::Device,
    buffer: wgpu::Buffer,
    submission: wgpu::SubmissionIndex,
    mapped: mpsc::Receiver<Result<(), wgpu::BufferAsyncError>>,
    size: (u32, u32),
    stride: u32,
    bgra: bool,
    linear: bool,
}

impl Renderer {
    pub fn capture(&mut self, size: (u32, u32)) -> Result<Capture, &'static str> {
        let (width, height) = size;
        let limits = self.device.limits();
        if width == 0 || height == 0 {
            return Err("The window has no drawable viewport");
        }
        if u64::from(width) * u64::from(height) > 16_777_216
            || width.max(height) > limits.max_texture_dimension_2d
        {
            return Err("The window is too large to capture");
        }
        let format = self.surface_config.format;
        let bgra = match format {
            wgpu::TextureFormat::Bgra8Unorm | wgpu::TextureFormat::Bgra8UnormSrgb => true,
            wgpu::TextureFormat::Rgba8Unorm | wgpu::TextureFormat::Rgba8UnormSrgb => false,
            _ => return Err("The surface format cannot be captured as RGBA"),
        };
        let stride = (width * 4).next_multiple_of(wgpu::COPY_BYTES_PER_ROW_ALIGNMENT);
        let bytes = u64::from(stride) * u64::from(height);
        if bytes > limits.max_buffer_size {
            return Err("The capture exceeds the GPU readback limit");
        }
        let extent = wgpu::Extent3d {
            width,
            height,
            depth_or_array_layers: 1,
        };
        let target = self.device.create_texture(&wgpu::TextureDescriptor {
            label: Some("atomos-capture"),
            size: extent,
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
            view_formats: &[],
        });
        let buffer = self.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("atomos-capture-readback"),
            size: bytes,
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });
        let mut encoder = self
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("atomos-capture-encoder"),
            });
        self.prepare_frame_target(size);
        self.compose(&mut encoder, &target.create_view(&Default::default()), size);
        encoder.copy_texture_to_buffer(
            target.as_image_copy(),
            wgpu::TexelCopyBufferInfo {
                buffer: &buffer,
                layout: wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(stride),
                    rows_per_image: Some(height),
                },
            },
            extent,
        );
        let submission = self.queue.submit([encoder.finish()]);
        let (send, mapped) = mpsc::sync_channel(1);
        buffer
            .slice(..)
            .map_async(wgpu::MapMode::Read, move |result| {
                let _ = send.send(result);
            });
        Ok(Capture {
            device: self.device.clone(),
            buffer,
            submission,
            mapped,
            size,
            stride,
            bgra,
            linear: !format.is_srgb(),
        })
    }
}

impl Capture {
    pub fn read(self, timeout: Duration) -> Result<Vec<u8>, &'static str> {
        self.device
            .poll(wgpu::PollType::Wait {
                submission_index: Some(self.submission),
                timeout: Some(timeout),
            })
            .map_err(|_| "GPU capture did not finish")?;
        self.mapped
            .try_recv()
            .map_err(|_| "GPU capture returned no pixels")?
            .map_err(|_| "GPU readback could not be mapped")?;
        let data = self.buffer.slice(..).get_mapped_range();
        let row_bytes = self.size.0 as usize * 4;
        let mut pixels = Vec::with_capacity(row_bytes * self.size.1 as usize);
        for row in data.chunks_exact(self.stride as usize) {
            pixels.extend_from_slice(&row[..row_bytes]);
        }
        if self.bgra || self.linear {
            let srgb: [u8; 256] = std::array::from_fn(|index| {
                let value = index as f32 / 255.0;
                let converted = if value <= 0.0031308 {
                    12.92 * value
                } else {
                    1.055 * value.powf(1.0 / 2.4) - 0.055
                };
                (converted * 255.0).round() as u8
            });
            for pixel in pixels.chunks_exact_mut(4) {
                if self.bgra {
                    pixel.swap(0, 2);
                }
                if self.linear {
                    for channel in &mut pixel[..3] {
                        *channel = srgb[*channel as usize];
                    }
                }
            }
        }
        Ok(pixels)
    }
}
