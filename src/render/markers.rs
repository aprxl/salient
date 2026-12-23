//! Lays out this frame's pieces on screen: sizes, crowding and draw order.

use super::{
    field::Heightfield,
    types::{CounterKind, MarkerKind, Overlay},
};
use crate::camera::GameCamera;

const SELECTED: u32 = 1;
const BUILDING: u32 = 4;
const DOT: u32 = 8;
const COUNTER: u32 = 16;
const MINE: u32 = 32;
const UNIT: u32 = 64;
const FIRING: u32 = 128;
const FADED: u32 = 256;

/// How foreshortened the table's north to south looks.
const LEAN: f32 = 0.75;

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
pub struct Piece {
    anchor: [f32; 3],
    /// Half the sign's width in pixels.
    unit: f32,
    /// Kind, nation, flags.
    info: u32,
    /// Level, progress, health, lean seed.
    state: [f32; 4],
}

impl Piece {
    pub const ATTRIBUTES: [wgpu::VertexAttribute; 4] = wgpu::vertex_attr_array![
        0 => Float32x3, 1 => Float32, 2 => Uint32, 3 => Float32x4
    ];
}

fn priority(kind: MarkerKind) -> u32 {
    use MarkerKind::*;
    match kind {
        Spawn => 12,
        FlakTower => 9,
        Tank | Warship => 11,
        City => 10,
        Silo => 9,
        Base => 8,
        Bank => 7,
        Factory => 6,
        Port => 5,
        Market => 4,
        Hospital => 3,
        Outpost => 2,
    }
}

/// Kinds that keep a sign of their own on the whole-map view.
fn major(kind: MarkerKind) -> bool {
    use MarkerKind::*;
    matches!(kind, City | Silo | Base | Tank | Warship | Spawn)
}

/// Screen rectangle `[x0, y0, x1, y1]`.
type Area = [f32; 4];

fn covered(a: Area, placed: &[Area]) -> f32 {
    let size = (a[2] - a[0]) * (a[3] - a[1]);
    placed
        .iter()
        .map(|b| {
            (a[2].min(b[2]) - a[0].max(b[0])).max(0.) * (a[3].min(b[3]) - a[1].max(b[1])).max(0.)
        })
        .fold(0., f32::max)
        / size
}

/// Sign half width in pixels for this view.
pub fn unit(camera: &GameCamera, scale: f32) -> f32 {
    let far = camera.zoom_level();
    (19. - 9. * far) * scale
}

pub fn layout(
    overlay: &Overlay,
    camera: &GameCamera,
    heights: &Heightfield,
    scale: f32,
    player: u8,
    spots: &mut Vec<(u32, [f32; 2])>,
) -> Vec<Piece> {
    spots.clear();
    let unit = unit(camera, scale);
    let [width, height] = camera.viewport();
    let place = |pos: [f32; 2]| {
        let anchor = heights.world(pos, 0.05);
        let screen = camera.project(anchor)?;
        let pad = unit * 5.;
        (screen[0] > -pad
            && screen[1] > -pad
            && screen[0] < width + pad
            && screen[1] < height + pad * 2.)
            .then_some((anchor, screen))
    };
    let mine = |nation: u8| {
        if nation != 0 && nation == player {
            MINE
        } else {
            0
        }
    };
    let seed = |pos: [f32; 2]| (pos[0] * 0.371 + pos[1] * 0.917).rem_euclid(1.) + 0.01;

    // From far off only what matters keeps a sign.
    let far = camera.zoom_level() > 0.55;
    let mut order: Vec<usize> = (0..overlay.markers.len()).collect();
    order.sort_by_key(|&i| {
        let m = &overlay.markers[i];
        let rank = (
            u32::from(m.selected),
            // The player's own crowd is placed first on the whole map.
            u32::from(far && m.nation == player),
            priority(m.kind),
            u32::from(m.nation == player),
            u32::from(m.level),
        );
        (std::cmp::Reverse(rank), i)
    });
    let mut full: Vec<Area> = Vec::new();
    let mut dots: Vec<Area> = Vec::new();
    // Where models already stand, so that none hides another.
    let mut models: Vec<[f32; 2]> = Vec::new();
    let feet: Vec<[f32; 2]> = overlay
        .markers
        .iter()
        .filter(|m| !matches!(m.kind, MarkerKind::Tank | MarkerKind::Warship))
        .filter_map(|m| place(m.pos).map(|p| p.1))
        .collect();
    // Screen height and piece, to paint from the back.
    let mut pieces: Vec<(f32, Piece)> = Vec::new();
    for i in order {
        let m = &overlay.markers[i];
        let Some((anchor, [x, y])) = place(m.pos) else {
            continue;
        };
        let area = [
            x - unit * 1.2,
            y - unit * 3.4,
            x + unit * 1.2,
            y + unit * 0.4,
        ];
        let mut flags = mine(m.nation);
        if m.selected {
            flags |= SELECTED;
        }
        if m.faded {
            flags |= FADED;
        }
        if m.progress.is_some() {
            flags |= BUILDING;
        }
        if matches!(m.kind, MarkerKind::Tank | MarkerKind::Warship) {
            // Models stand above every sign, at a size of their own.
            let ahead = heights.world(
                [
                    m.pos[0] + m.heading.cos() * 3.,
                    m.pos[1] + m.heading.sin() * 3.,
                ],
                0.05,
            );
            let facing = camera
                .project(ahead)
                .map_or(0., |[ax, ay]| ((y - ay) / LEAN).atan2(ax - x));
            let firing = if m.firing { FIRING } else { 0 };
            let size = (unit * 1.35).max(13.5 * scale);
            // Stacked models are set side by side.
            let pixels = camera
                .project(heights.world([m.pos[0] + 1., m.pos[1]], 0.05))
                .map_or(1., |[bx, _]| (bx - x).abs().max(0.1));
            // One parked in a yard stands in front of it, not over it.
            let mut low = y;
            // From far off a step down would put a tank out to sea.
            for _ in 0..if far { 0 } else { 4 } {
                let over_a_sign = feet.iter().any(|&[ox, oy]| {
                    (ox - x).abs() < size * 2.2
                        && oy > low - size * 1.4
                        && oy - unit * 3.2 < low + size * 0.6
                });
                if !over_a_sign {
                    break;
                }
                low += size * 1.3;
            }
            let rows = camera
                .project(heights.world([m.pos[0], m.pos[1] + 1.], 0.05))
                .map_or(1., |[_, by]| (by - y).abs().max(0.1));
            let south = (low - y) / rows;
            let mut shift = 0.;
            while models.iter().any(|&[ox, oy]| {
                (ox - x - shift).abs() < size * 2.6 && (oy - low).abs() < size * 1.8
            }) {
                shift += size * 2.7;
            }
            models.push([x + shift, low]);
            let drawn = [m.pos[0] + shift / pixels, m.pos[1] + south];
            spots.push((m.unit, drawn));
            let anchor = heights.world(drawn, 0.05);
            pieces.push((
                low + 1e6,
                Piece {
                    anchor,
                    unit: size,
                    info: m.kind as u32 | u32::from(m.nation) << 8 | (flags | UNIT | firing) << 16,
                    state: [
                        facing,
                        0.,
                        m.health.unwrap_or(1.).clamp(0., 1.),
                        seed(m.pos),
                    ],
                },
            ));
            continue;
        }
        let mut size = unit;
        let lesser = far && m.nation != player && !major(m.kind);
        let crowding = if far { 0.14 } else { 0.28 };
        if !m.selected && (lesser || covered(area, &full) > crowding) {
            size = unit * if far { 0.42 } else { 0.55 };
            let dot = [x - size, y - size, x + size, y + size];
            if covered(dot, &dots) > if far { 0.05 } else { 0.4 }
                || (far && covered(dot, &full) > 0.3)
            {
                continue;
            }
            dots.push(dot);
            flags |= DOT;
        } else {
            full.push(area);
        }
        pieces.push((
            // Tokens lie flat, under any standing sign.
            if flags & DOT != 0 { y - 1e5 } else { y },
            Piece {
                anchor,
                unit: size,
                info: m.kind as u32 | u32::from(m.nation) << 8 | flags << 16,
                state: [
                    f32::from(m.level),
                    m.progress.unwrap_or(1.).clamp(0., 1.),
                    m.health.unwrap_or(1.).clamp(0., 1.),
                    seed(m.pos),
                ],
            },
        ));
    }
    let mut chits: Vec<Area> = Vec::new();
    for c in &overlay.counters {
        let Some((anchor, [x, y])) = place(c.pos) else {
            continue;
        };
        // Passing trade merges when far; troops at sea are always shown.
        if far && c.kind != CounterKind::TroopBoat && !c.selected {
            let chit = [x - unit * 0.6, y - unit, x + unit * 0.6, y];
            if covered(chit, &chits) > 0.02 || covered(chit, &full) > 0.2 {
                continue;
            }
            chits.push(chit);
        }
        let kind = match c.kind {
            CounterKind::TradeBoat => 13,
            CounterKind::Trader => 14,
            CounterKind::TroopBoat => 15,
        };
        let flags = COUNTER | mine(c.nation) | if c.selected { SELECTED } else { 0 };
        let size = unit
            * if c.kind == CounterKind::TroopBoat {
                0.78
            } else {
                0.6
            };
        pieces.push((
            y - 5e4,
            Piece {
                anchor,
                unit: size,
                info: kind | u32::from(c.nation) << 8 | flags << 16,
                state: [0., 1., 1., seed(c.pos)],
            },
        ));
    }
    pieces.sort_by(|a, b| a.0.total_cmp(&b.0));
    pieces.into_iter().map(|(_, p)| p).collect()
}
