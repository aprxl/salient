//! The pocket map: the whole theatre with its borders and the part in view.

use super::{
    Action, View,
    canvas::{Canvas, Pane, Rect},
};
use crate::{camera::GameCamera, render::nation_colors};
use atomos::renderer::Pixels;
use salient_sim::{Waste, map::Map, map::Terrain};

/// The pocket map's picture, in pixels.
pub const SIZE: [usize; 2] = [384, 240];

fn ground(terrain: Terrain) -> [u8; 3] {
    match terrain {
        Terrain::DeepWater => [70, 98, 112],
        Terrain::ShallowWater | Terrain::River => [104, 138, 146],
        Terrain::Forest => [138, 140, 96],
        Terrain::Mountain => [146, 126, 104],
        Terrain::Hills => [174, 156, 110],
        Terrain::Sand | Terrain::Sandstone => [214, 188, 132],
        Terrain::Snow | Terrain::Ice => [222, 222, 212],
        Terrain::RedGrass => [186, 148, 112],
        Terrain::Plains => [196, 184, 134],
    }
}

/// Print the map with the given ownership.
pub fn render(map: &Map, owner: &[u8], waste: impl Fn(usize) -> u8) -> Pixels {
    let [w, h] = SIZE;
    let (mw, mh) = (map.width as usize, map.height as usize);
    let palette = nation_colors();
    let cell = |x: usize, y: usize| (y * mh / h) * mw + x * mw / w;
    let mut data = Vec::with_capacity(w * h * 4);
    for y in 0..h {
        for x in 0..w {
            let i = cell(x, y);
            let mut c = ground(map.terrain[i]);
            let o = owner[i];
            if o != 0 {
                let ink = palette[usize::from(o - 1) % palette.len()];
                let edge = (x + 1 < w && owner[cell(x + 1, y)] != o)
                    || (y + 1 < h && owner[cell(x, y + 1)] != o)
                    || (x > 0 && owner[cell(x - 1, y)] != o)
                    || (y > 0 && owner[cell(x, y - 1)] != o);
                let share = if edge { 0.95 } else { 0.62 };
                c = std::array::from_fn(|k| {
                    (f32::from(c[k]) * (1. - share) + f32::from(ink[k]) * share) as u8
                });
            }
            if waste(i) != Waste::None as u8 {
                c = if waste(i) == Waste::Nuclear as u8 {
                    [86, 74, 40]
                } else {
                    [110, 92, 74]
                };
            }
            data.extend_from_slice(&[c[0], c[1], c[2], 255]);
        }
    }
    Pixels::new(w as u32, h as u32, data)
}

/// Where the picture sits within its wooden frame.
pub fn picture_rect(frame: Rect) -> Rect {
    frame.inset(6.)
}

/// The map position a point of the picture stands for.
pub fn cell_at(picture: Rect, p: [f32; 2], map: [u32; 2]) -> [f32; 2] {
    [
        ((p[0] - picture.x) / picture.w).clamp(0., 1.) * map[0] as f32,
        ((p[1] - picture.y) / picture.h).clamp(0., 1.) * map[1] as f32,
    ]
}

/// The corners of the ground on screen, in picture coordinates.
fn view_box(camera: &GameCamera, picture: Rect, map: [f32; 2]) -> Vec<[f32; 2]> {
    [[0., 0.], [1., 0.], [1., 1.], [0., 1.]]
        .into_iter()
        .filter_map(|uv| {
            let (origin, dir) = camera.ray(uv);
            let t = -origin[1] / dir[1];
            (t > 0.).then(|| {
                let x = (origin[0] + dir[0] * t) / map[0] + 0.5;
                let y = (origin[2] + dir[2] * t) / map[1] + 0.5;
                [
                    picture.x + x.clamp(0., 1.) * picture.w,
                    picture.y + y.clamp(0., 1.) * picture.h,
                ]
            })
        })
        .collect()
}

pub fn frame(view: &View, frame: Rect, c: &mut Canvas) {
    c.block_of_wood(frame, 13);
    let picture = picture_rect(frame);
    if let Some(pixels) = view.chart {
        c.picture(picture, pixels.clone());
    }
    if let (Some((camera, _)), Some(session)) = (view.map, view.session) {
        let map = session.world.map();
        let corners = view_box(camera, picture, [map.width as f32, map.height as f32]);
        c.on(Pane::ChartInk, |c| {
            for i in 0..corners.len() {
                let (a, b) = (corners[i], corners[(i + 1) % corners.len()]);
                c.line(a, b, 3., [30, 20, 10, 230]);
                c.line(a, b, 1.2, [250, 238, 200, 255]);
            }
        });
    }
    if let Some(session) = view.session
        && view.map.is_some()
    {
        c.on(Pane::ChartInk, |c| {
            super::danger::pocket(session, picture, view.state.time, c);
        });
    }
    c.hit(picture, Action::Chart);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_click_on_the_pocket_map_names_a_place() {
        let picture = Rect::new(100., 200., 192., 120.);
        assert_eq!(cell_at(picture, [100., 200.], [1280, 800]), [0., 0.]);
        assert_eq!(cell_at(picture, [196., 260.], [1280, 800]), [640., 400.]);
        assert_eq!(cell_at(picture, [900., 900.], [1280, 800]), [1280., 800.]);
    }
}
