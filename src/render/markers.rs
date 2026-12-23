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
/// Someone else's: a duller paint and no flag.
const THEIRS: u32 = 512;
/// Of no concern just now: seen through.
const HUSH: u32 = 1024;
/// Where the number of signs merged into one sits.
const COUNT_SHIFT: u32 = 11;

/// Zoom past which a quiet sign shrinks to a dot and trade is put away.
const MID: f32 = 0.3;
/// Zoom past which the view is the whole map.
const FAR: f32 = 0.55;
/// Places tried around a parked model, in steps across and down.
const BERTHS: [[f32; 2]; 9] = [
    [0., 0.],
    [1., 0.],
    [-1., 0.],
    [0., 1.],
    [1., 1.],
    [-1., 1.],
    [2., 0.],
    [-2., 0.],
    [0., 2.],
];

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

/// What an attack has to get past.
fn defence(kind: MarkerKind) -> bool {
    use MarkerKind::*;
    matches!(kind, Outpost | FlakTower | Silo)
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
    (13.8 - 6.2 * camera.zoom_level()) * scale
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
        let pad = unit * 6.;
        (screen[0] > -pad
            && screen[1] > -pad
            && screen[0] < width + pad
            && screen[1] < height + pad * 2.)
            .then_some((anchor, screen))
    };
    let ours = |nation: u8| nation != 0 && nation == player;
    let seed = |pos: [f32; 2]| (pos[0] * 0.371 + pos[1] * 0.917).rem_euclid(1.) + 0.01;
    let model = |kind| matches!(kind, MarkerKind::Tank | MarkerKind::Warship);

    let zoom = camera.zoom_level();
    let far = zoom > FAR;
    let mut order: Vec<usize> = (0..overlay.markers.len()).collect();
    order.sort_by_key(|&i| {
        let m = &overlay.markers[i];
        let mine = m.ours || ours(m.nation);
        let rank = (
            u32::from(m.selected),
            u32::from(mine),
            // An enemy's defences, when they matter, come next.
            u32::from(!m.quiet && defence(m.kind)),
            u32::from(!m.quiet),
            priority(m.kind),
            u32::from(m.level),
        );
        (std::cmp::Reverse(rank), i)
    });
    let mut full: Vec<Area> = Vec::new();
    let mut dots: Vec<Area> = Vec::new();
    // Signs that others of their sort may be folded into.
    let mut heads: Vec<(MarkerKind, u8, Area, usize)> = Vec::new();
    // Where models already stand, and how much room each takes.
    let mut models: Vec<([f32; 2], f32)> = Vec::new();
    let feet: Vec<[f32; 2]> = overlay
        .markers
        .iter()
        .filter(|m| !model(m.kind) && !(m.quiet && zoom > MID))
        .filter_map(|m| place(m.pos).map(|p| p.1))
        .collect();
    // Screen height and piece, to paint from the back.
    let mut pieces: Vec<(f32, Piece)> = Vec::new();
    for i in order {
        let m = &overlay.markers[i];
        let Some((anchor, [x, y])) = place(m.pos) else {
            continue;
        };
        let spawn = m.kind == MarkerKind::Spawn;
        let mine = m.ours || ours(m.nation);
        let quiet = m.quiet && !mine && !m.selected && !spawn;
        if quiet && far {
            continue;
        }
        let mut flags = if mine { MINE } else { 0 };
        if !mine && m.nation != 0 && !spawn {
            flags |= THEIRS;
        }
        if quiet {
            flags |= HUSH;
        }
        if m.selected {
            flags |= SELECTED;
        }
        if m.faded {
            flags |= FADED;
        }
        let dot_piece = |size: f32, flags: u32| {
            (
                // Tokens lie flat, under any standing sign.
                y - 1e5,
                Piece {
                    anchor,
                    unit: size,
                    info: m.kind as u32 | u32::from(m.nation) << 8 | (flags | DOT) << 16,
                    state: [0., 1., 1., seed(m.pos)],
                },
            )
        };
        if quiet && zoom > MID {
            let size = unit * 0.34;
            let dot = [x - size, y - size, x + size, y + size];
            if covered(dot, &dots) < 0.05 && covered(dot, &full) < 0.3 {
                dots.push(dot);
                pieces.push(dot_piece(size, flags));
                if model(m.kind) {
                    spots.push((m.unit, m.pos));
                }
            }
            continue;
        }
        if model(m.kind) {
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
            if m.firing {
                flags |= FIRING;
            }
            let mut size = (unit * 1.45).max(11. * scale);
            if !mine && !m.selected {
                size *= if quiet { 0.66 } else { 0.8 };
            }
            // One parked in a yard stands in front of it, not over it.
            let mut low = y;
            // From far off a step down would put a tank out to sea.
            for _ in 0..if far { 0 } else { 3 } {
                let over_a_sign = feet.iter().any(|&[ox, oy]| {
                    (ox - x).abs() < size * 1.8
                        && oy > low - size * 1.2
                        && oy - unit * 3.2 < low + size * 0.5
                });
                if !over_a_sign {
                    break;
                }
                low += size * 1.2;
            }
            // Ours are set clear of each other; a crowd of others may lap.
            let step = if mine { [2.7, 2.1] } else { [1.6, 1.3] };
            let at = BERTHS
                .iter()
                .map(|b| [x + b[0] * step[0] * size, low + b[1] * step[1] * size])
                .find(|p| {
                    models.iter().all(|&(o, room)| {
                        let apart = (size * step[0] * 0.95).min(room);
                        (o[0] - p[0]).abs() >= apart || (o[1] - p[1]).abs() >= apart * 0.7
                    })
                })
                .unwrap_or([x, low]);
            models.push((at, size * step[0] * 0.95));
            // Screen pixels to cells, across and down.
            let pixels = camera
                .project(heights.world([m.pos[0] + 1., m.pos[1]], 0.05))
                .map_or(1., |[bx, _]| (bx - x).abs().max(0.1));
            let rows = camera
                .project(heights.world([m.pos[0], m.pos[1] + 1.], 0.05))
                .map_or(1., |[_, by]| (by - y).abs().max(0.1));
            let drawn = [
                m.pos[0] + (at[0] - x) / pixels,
                m.pos[1] + (at[1] - y) / rows,
            ];
            spots.push((m.unit, drawn));
            let layer = if m.selected {
                3e6
            } else if mine {
                2e6
            } else {
                1e6
            };
            pieces.push((
                at[1] + layer,
                Piece {
                    anchor: heights.world(drawn, 0.05),
                    unit: size,
                    info: m.kind as u32 | u32::from(m.nation) << 8 | (flags | UNIT) << 16,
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
        if m.progress.is_some() {
            flags |= BUILDING;
        }
        let threat = !mine && !quiet && defence(m.kind);
        let mut size = unit
            * if spawn {
                1.2
            } else if mine || m.selected {
                1.
            } else if threat {
                0.94
            } else {
                0.8
            };
        let area = [
            x - size * 1.2,
            y - size * 3.4,
            x + size * 1.2,
            y + size * 0.4,
        ];
        let lesser = far && !mine && !threat && !major(m.kind);
        let crowded = covered(area, &full) > if far { 0.1 } else { 0.22 };
        if !m.selected && !spawn && (lesser || crowded) {
            // Fold it into a sign of its own sort that stands in the way.
            let head = heads.iter().find(|h| {
                h.0 == m.kind && h.1 == m.nation && covered(area, std::slice::from_ref(&h.2)) > 0.1
            });
            if let Some(&(.., at)) = head
                && m.progress.is_none()
                && !lesser
            {
                let info = &mut pieces[at].1.info;
                let count = (*info >> (16 + COUNT_SHIFT) & 15).max(1) + 1;
                *info &= !(15 << (16 + COUNT_SHIFT));
                *info |= count.min(9) << (16 + COUNT_SHIFT);
                continue;
            }
            size = unit * if far { 0.45 } else { 0.55 };
            let dot = [x - size, y - size, x + size, y + size];
            if covered(dot, &dots) > 0.05 || covered(dot, &full) > 0.3 {
                continue;
            }
            dots.push(dot);
            pieces.push(dot_piece(size, flags));
            continue;
        }
        full.push(area);
        if m.progress.is_none() && !m.selected {
            heads.push((m.kind, m.nation, area, pieces.len()));
        }
        pieces.push((
            if m.selected { y + 3e6 } else { y },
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
    for c in &overlay.counters {
        let troops = c.kind == CounterKind::TroopBoat;
        // Passing trade is only worth seeing close to.
        if !troops && !c.selected && zoom > MID {
            continue;
        }
        let Some((anchor, [_, y])) = place(c.pos) else {
            continue;
        };
        let kind = match c.kind {
            CounterKind::TradeBoat => 13,
            CounterKind::Trader => 14,
            CounterKind::TroopBoat => 15,
        };
        let mine = ours(c.nation);
        let mut flags = COUNTER | if mine { MINE } else { THEIRS };
        if c.selected {
            flags |= SELECTED;
        } else if !troops {
            flags |= HUSH;
        }
        let size = unit
            * match (troops, mine) {
                (true, true) => 0.95,
                (true, false) => 0.75,
                (false, _) => 0.5,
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
