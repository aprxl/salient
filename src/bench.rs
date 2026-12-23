//! Offscreen timing: GPU time of the world pass, CPU time to prepare it, and
//! the cost of keeping territory and borders up to date.

use crate::{
    headless::Gpu,
    scenario::{Scenario, Stage},
};
use std::time::Instant;

const FRAMES: usize = 120;

fn summary(mut ms: Vec<f64>) -> String {
    ms.sort_by(f64::total_cmp);
    let at = |q: f64| ms[((ms.len() - 1) as f64 * q) as usize];
    format!(
        "median {:.2} ms, 95th {:.2} ms, worst {:.2} ms",
        at(0.5),
        at(0.95),
        at(1.)
    )
}

pub fn run(scenario: &Scenario) -> Result<(), String> {
    let gpu = Gpu::new(scenario.adapter.as_deref())?;
    let (device, queue) = (&gpu.device, &gpu.queue);
    println!(
        "adapter: {} ({:?}, {:?})",
        gpu.info.name, gpu.info.device_type, gpu.info.backend
    );
    let start = Instant::now();
    let mut stage = Stage::new(device, queue, scenario)?;
    println!(
        "setup (map, demo, bake, {} ticks): {:.0} ms",
        (scenario.time * 10.) as u32,
        start.elapsed().as_secs_f64() * 1000.
    );
    stage.settle(device, queue, scenario.time);

    let queries = gpu.timestamps.then(|| {
        device.create_query_set(&wgpu::QuerySetDescriptor {
            label: Some("frame time"),
            ty: wgpu::QueryType::Timestamp,
            count: 2,
        })
    });
    let buffer = |usage| {
        device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("timestamps"),
            size: 16,
            usage,
            mapped_at_creation: false,
        })
    };
    let resolve = buffer(wgpu::BufferUsages::QUERY_RESOLVE | wgpu::BufferUsages::COPY_SRC);
    let read = buffer(wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST);
    let period = f64::from(queue.get_timestamp_period());

    let (mut gpu_ms, mut cpu_ms, mut wall_ms) = (Vec::new(), Vec::new(), Vec::new());
    for frame in 0..FRAMES {
        let time = scenario.time + frame as f32 / 60.;
        let start = Instant::now();
        // The game ticks ten times a second.
        if frame % 6 == 5 {
            stage.demo.tick();
            stage.world.update_territory(queue, stage.demo.view(), time);
        }
        stage.overlay = stage.demo.overlay(time);
        let mut encoder = device.create_command_encoder(&Default::default());
        let writes = queries.as_ref().map(|q| wgpu::RenderPassTimestampWrites {
            query_set: q,
            beginning_of_pass_write_index: Some(0),
            end_of_pass_write_index: Some(1),
        });
        stage.draw(device, queue, &mut encoder, time, writes);
        if let Some(queries) = &queries {
            encoder.resolve_query_set(queries, 0..2, &resolve, 0);
            encoder.copy_buffer_to_buffer(&resolve, 0, &read, 0, 16);
        }
        let commands = encoder.finish();
        cpu_ms.push(start.elapsed().as_secs_f64() * 1000.);
        queue.submit([commands]);
        gpu.wait()?;
        wall_ms.push(start.elapsed().as_secs_f64() * 1000.);
        if queries.is_some() {
            let bytes = gpu.fetch(&read)?;
            let stamp = |i: usize| u64::from_le_bytes(std::array::from_fn(|k| bytes[i * 8 + k]));
            gpu_ms.push(stamp(1).saturating_sub(stamp(0)) as f64 * period / 1e6);
        }
    }
    let [w, h] = scenario.out;
    let stats = stage.world.stats();
    println!(
        "{w}x{h} scale {} MSAA {}x, map {}x{}, zoom {}: {} terrain triangles, {} border segments, {} pieces, {} strike sprites",
        scenario.scale,
        scenario.samples,
        scenario.map[0],
        scenario.map[1],
        scenario.zoom,
        stats.terrain_triangles,
        stats.border_segments,
        stats.markers,
        stats.sprites
    );
    if !gpu_ms.is_empty() {
        println!("GPU world pass: {}", summary(gpu_ms));
    }
    println!("CPU update and encode: {}", summary(cpu_ms));
    println!("frame, CPU then GPU, serialised: {}", summary(wall_ms));

    let (mut update, mut traced) = (Vec::new(), Vec::new());
    for _ in 0..40 {
        stage.demo.tick();
        let start = Instant::now();
        stage
            .world
            .update_territory(queue, stage.demo.view(), stage.demo.now());
        update.push(start.elapsed().as_secs_f64() * 1000.);
        stage.world.flush(device, queue);
        traced.push(start.elapsed().as_secs_f64() * 1000.);
        queue.submit([]);
        gpu.wait()?;
    }
    println!("territory update on the main thread: {}", summary(update));
    println!("until new borders are ready: {}", summary(traced));
    Ok(())
}
