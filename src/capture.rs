//! Offscreen rendering of the same frame the window shows, saved as a PNG.

use crate::{
    headless::Gpu,
    scenario::{Focus, Scenario, Stage},
    script,
};
use atomos::renderer::test_support::Scene;
use std::path::Path;

pub fn run(path: &Path, scenario: &Scenario) -> Result<(), String> {
    let [mut width, mut height] = scenario.out;
    let pixels = if scenario.frames > 1 {
        let (sheet, size) = contact_sheet(scenario)?;
        [width, height] = size;
        sheet
    } else if scenario.screen.is_some() {
        script::run(scenario)?
    } else if scenario.adapter.is_some() || !scenario.ui {
        // Choosing an adapter needs a device of our own.
        let gpu = Gpu::new(scenario.adapter.as_deref())?;
        let mut stage = Stage::new(&gpu.device, &gpu.queue, scenario)?;
        stage.settle(&gpu.device, &gpu.queue, scenario.time);
        gpu.read(stage.world.view(), scenario.out)?
    } else {
        let mut canvas = Scene::new((width, height)).ok_or("no usable GPU adapter")?;
        let (device, queue) = canvas.gpu();
        let mut stage = Stage::new(device, queue, scenario)?;
        stage.settle(device, queue, scenario.time);
        canvas.set_background(Some(stage.world.view()));
        canvas.frame(1.);
        canvas.pixels()
    };
    if let Some(parent) = path.parent().filter(|p| !p.as_os_str().is_empty()) {
        std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }
    image::save_buffer_with_format(
        path,
        &pixels,
        width,
        height,
        image::ExtendedColorType::Rgba8,
        image::ImageFormat::Png,
    )
    .map_err(|e| format!("cannot write {}: {e}", path.display()))
}

/// Moments of the demo side by side, halved, read left to right and down.
fn contact_sheet(s: &Scenario) -> Result<(Vec<u8>, [u32; 2]), String> {
    let gpu = Gpu::new(s.adapter.as_deref())?;
    let mut stage = Stage::new(&gpu.device, &gpu.queue, s)?;
    let cell = s.out.map(|n| n / 2);
    let columns = s.frames.min(4);
    let rows = s.frames.div_ceil(columns);
    let size = [cell[0] * columns, cell[1] * rows];
    let mut sheet = vec![0; (size[0] * size[1] * 4) as usize];
    for i in 0..s.frames {
        let time = s.time + s.step * i as f32;
        if let Some(to) = s.zoom_to {
            let share = i as f32 / (s.frames - 1) as f32;
            stage.camera.set_zoom(s.zoom + (to - s.zoom) * share);
        }
        if let Focus::Named(name) = &s.focus
            && let Some(point) = stage.demo.point(name)
        {
            stage.camera.look_at(point);
        }
        stage.advance(&gpu.device, &gpu.queue, time);
        stage.settle(&gpu.device, &gpu.queue, time);
        let frame = gpu.read(stage.world.view(), s.out)?;
        let frame = image::RgbaImage::from_raw(s.out[0], s.out[1], frame).ok_or("bad frame")?;
        let small = image::imageops::thumbnail(&frame, cell[0], cell[1]);
        let at = [i % columns * cell[0], i / columns * cell[1]];
        for y in 0..cell[1] {
            let from = (y * cell[0] * 4) as usize;
            let to = (((at[1] + y) * size[0] + at[0]) * 4) as usize;
            let row = (cell[0] * 4) as usize;
            sheet[to..to + row].copy_from_slice(&small.as_raw()[from..from + row]);
        }
        // A rule between cells.
        for y in 0..cell[1] {
            let to = (((at[1] + y) * size[0] + at[0]) * 4) as usize;
            sheet[to..to + 8].copy_from_slice(&[255; 8]);
        }
        for x in 0..cell[0] {
            let to = ((at[1] * size[0] + at[0] + x) * 4) as usize;
            sheet[to..to + 4].copy_from_slice(&[255; 4]);
        }
    }
    Ok((sheet, size))
}
