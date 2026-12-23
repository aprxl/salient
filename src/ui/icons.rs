//! The pictures on the tray and in the files: the very stamps the map signs
//! are printed with, so the two can never drift apart.

use super::canvas::{Canvas, Rect};
use crate::{game::adapter::marker_kind, render::icons as stamps};
use atomos::renderer::Pixels;
use salient_sim::BuildingKind;

/// Pixels across one printed picture.
const SIDE: u32 = 64;
/// An atlas tile reaches this far beyond the icon's own extent of one unit.
const MARGIN: f32 = 1.14;

/// White pictures with their shape in the alpha, to be tinted when drawn.
fn printed() -> Vec<Pixels> {
    let (side, atlas) = stamps::atlas();
    // Sharpen the atlas's distance field back into an edge one pixel wide.
    let per_step = 2. * 0.12 / 255. * (SIDE as f32 / (2. * MARGIN));
    BuildingKind::ALL
        .iter()
        .map(|&kind| {
            // Tiles lie in the order of the marker kinds.
            let i = marker_kind(kind) as u32;
            let (left, top) = (
                i % stamps::COLUMNS * stamps::TILE,
                i / stamps::COLUMNS * stamps::TILE,
            );
            let step = stamps::TILE / SIDE;
            let mut data = Vec::with_capacity((SIDE * SIDE * 4) as usize);
            for y in 0..SIDE {
                for x in 0..SIDE {
                    let mut sum = 0.;
                    for dy in 0..step {
                        for dx in 0..step {
                            let at = (top + y * step + dy) * side + left + x * step + dx;
                            sum += f32::from(atlas[at as usize]);
                        }
                    }
                    let mean = sum / (step * step) as f32;
                    let alpha = (0.5 + (mean - 127.5) * per_step).clamp(0., 1.);
                    data.extend_from_slice(&[255, 255, 255, (alpha * 255.) as u8]);
                }
            }
            Pixels::new(SIDE, SIDE, data)
        })
        .collect()
}

thread_local! {
    /// Printed once, so that each picture keeps its identity between frames.
    static PRINTS: Vec<Pixels> = printed();
}

/// Draw a picture of `kind`, `size` across, centred on `at`.
pub fn building(c: &mut Canvas, kind: BuildingKind, at: [f32; 2], size: f32, ink: [u8; 4]) {
    let index = BuildingKind::ALL.iter().position(|&k| k == kind);
    let Some(picture) = index.map(|i| PRINTS.with(|p| p[i].clone())) else {
        return;
    };
    let side = size * MARGIN;
    let rect = Rect::new(at[0] - side * 0.5, at[1] - side * 0.5, side, side);
    c.stamped(picture, rect, ink);
}
