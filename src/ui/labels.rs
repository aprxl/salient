//! Names pinned to the map: nation, troops and what stands between us, sized
//! by the territory and left off where they would crowd each other.

use super::{
    Action, View,
    canvas::{Align, Canvas, Pane, Rect, rgba},
    field,
    fonts::{self, Face},
    hud::{self, Layout, ink},
    kit::materials::{BLUE, GREEN, INK, PAPER, RED},
    widgets::brief,
};
use crate::game::{
    PLAYER, Session,
    adapter::{Selection, cell_position},
};
use salient_sim::{NationId, Phase, StrikeKind, Target, balance::HOMELAND_RADIUS};

/// A name placed on the screen.
pub struct Tag {
    pub nation: NationId,
    pub rect: Rect,
    pub size: f32,
}

/// Choose which names fit, the player's and the largest first.
pub fn place(wanted: &[Tag], avoid: &[Rect]) -> Vec<usize> {
    let mut kept: Vec<usize> = Vec::new();
    for (i, tag) in wanted.iter().enumerate() {
        if !avoid.iter().any(|a| a.overlaps(&tag.rect))
            && !kept.iter().any(|&k| wanted[k].rect.overlaps(&tag.rect))
        {
            kept.push(i);
        }
    }
    kept
}

/// Where a map position, raised `lift` above the ground, falls on screen.
pub fn ground_point(
    view: &View,
    session: &Session,
    scale: f32,
    at: [f32; 2],
    lift: f32,
) -> Option<[f32; 2]> {
    let (camera, heights) = view.map?;
    let map = session.world.map();
    let x = at[0] - map.width as f32 * 0.5;
    let z = at[1] - map.height as f32 * 0.5;
    camera
        .project([x, heights.at_world(x, z) + lift, z])
        .map(|[px, py]| [px / scale, py / scale])
}

/// A broken ring lying on the ground, `radius` cells about a map position.
pub fn ring(
    view: &View,
    session: &Session,
    c: &mut Canvas,
    at: [f32; 2],
    radius: f32,
    ink: [u8; 4],
) {
    let scale = c.scale;
    let point = |i: u32| {
        let a = i as f32 / 96. * std::f32::consts::TAU;
        let p = [at[0] + a.cos() * radius, at[1] + a.sin() * radius];
        ground_point(view, session, scale, p, 0.4)
    };
    c.on(Pane::Labels, |c| {
        for i in (0..96).step_by(2) {
            if let (Some(a), Some(b)) = (point(i), point(i + 1)) {
                c.line(a, b, 2.5, ink);
            }
        }
    });
}

/// Ground each nation fights hardest for, marked for the file that is open
/// and for those we are pushing into.
fn homelands(view: &View, session: &Session, c: &mut Canvas) {
    let world = &session.world;
    let picked = match view.state.selection {
        Selection::Nation(id, _) => Some(id),
        _ => None,
    };
    for n in world.nations().iter().filter(|n| n.alive) {
        let pushed = n.id != PLAYER && world.is_attacking(PLAYER, Target::Nation(n.id));
        if picked != Some(n.id) && !pushed {
            continue;
        }
        let [x, y] = world.map().spawns[n.spawn];
        let at = [x as f32 + 0.5, y as f32 + 0.5];
        ring(
            view,
            session,
            c,
            at,
            HOMELAND_RADIUS as f32,
            rgba(ink(n.id), 235),
        );
    }
}

pub fn draw(view: &View, session: &Session, c: &mut Canvas) {
    let Some((camera, heights)) = view.map else {
        return;
    };
    let world = &session.world;
    let map = world.map();
    let spawning = world.phase() == Phase::Spawning;
    if !spawning && view.state.replay.is_none() {
        homelands(view, session, c);
    }
    let ppu = camera.focal() / camera.distance() / c.scale;
    let owner = view
        .state
        .replay
        .as_ref()
        .map(|r| r.playback.owner.as_slice());
    // In the replay, names follow the borders of the moment.
    let replayed = owner.map(|owner| centres(owner, map.width as usize, world.nations().len()));
    let mut order: Vec<&salient_sim::Nation> = world.nations().iter().collect();
    order.sort_by_key(|n| (n.id != PLAYER, u32::MAX - n.land, n.id));
    let mut tags = Vec::new();
    for n in order {
        let (land, centre) = match &replayed {
            Some(r) => {
                let (land, at) = r[usize::from(n.id)];
                (land, at)
            }
            None => (n.land, n.centre),
        };
        let shown = if replayed.is_some() {
            land > 0
        } else {
            n.alive
        };
        if !shown || land == 0 {
            continue;
        }
        let [x, z] = [
            centre[0] - map.width as f32 * 0.5,
            centre[1] - map.height as f32 * 0.5,
        ];
        let Some([px, py]) = camera.project([x, heights.at_world(x, z), z]) else {
            continue;
        };
        let at = [px / c.scale, py / c.scale];
        let radius = (land as f32).sqrt() * 0.56 * ppu;
        if radius < 20. && n.id != PLAYER && !spawning {
            continue;
        }
        if at[0] < 0. || at[1] < 0. || at[0] > c.size[0] || at[1] > c.size[1] {
            continue;
        }
        let size = (radius * 0.2).clamp(11., 22.).round();
        let w = fonts::width(&n.name.to_uppercase(), Face::Stencil, size) + 14.;
        // Spawn poles and the replay show names alone.
        let h = if spawning || replayed.is_some() {
            size + 9.
        } else {
            size * 2.1 + 8.
        };
        let lift = if spawning { 30. } else { 0. };
        tags.push(Tag {
            nation: n.id,
            rect: Rect::new(at[0] - w * 0.5, at[1] - h * 0.5 - lift, w, h),
            size,
        });
    }
    let avoid = if spawning || replayed.is_some() {
        Vec::new()
    } else {
        let l = Layout::new(c.size, world.nations().len());
        let mut furniture = vec![l.ledger, l.board, l.tape, l.tray, l.chart, l.keys, l.lever];
        furniture.extend(field::roster_rect(session, &l));
        furniture
    };
    let kept = place(&tags, &avoid);
    // A name steps down off a place about to be hit, and stays down while it
    // burns.
    if replayed.is_none() {
        let coming = session
            .danger
            .incoming
            .iter()
            .filter(|s| s.kind != StrikeKind::Mirv)
            .map(|s| s.target);
        let landed = session
            .blasts
            .iter()
            .filter(|b| b.kind != StrikeKind::Mirv)
            .map(|b| cell_position(world, b.cell));
        for hit in coming.chain(landed) {
            let [x, z] = [
                hit[0] - map.width as f32 * 0.5,
                hit[1] - map.height as f32 * 0.5,
            ];
            let Some(p) = camera.project([x, heights.at_world(x, z), z]) else {
                continue;
            };
            let p = [p[0] / c.scale, p[1] / c.scale];
            for &i in &kept {
                if tags[i].rect.inset(-18.).contains(p) {
                    tags[i].rect.y = p[1] + 24.;
                }
            }
        }
    }
    // With a unit picked out a click on their ground is an order, so their
    // name plate is the way to their file.
    if matches!(view.state.selection, Selection::Unit(_)) && view.state.aim.is_none() {
        for &i in &kept {
            let tag = &tags[i];
            let Some(n) = world.nation(tag.nation).filter(|n| n.id != PLAYER) else {
                continue;
            };
            let cell = n.centre[1] as u32 * map.width + n.centre[0] as u32;
            if c.place(
                tag.rect,
                Action::Select(Selection::Nation(n.id, cell)),
                Some(format!("Open the file on {}", n.name)),
                None,
            ) {
                c.on(Pane::Labels, |c| {
                    c.frame(tag.rect.inset(-3.), 2.5, rgba(PAPER, 255));
                });
            }
        }
    }
    c.on(Pane::Labels, |c| {
        for i in kept {
            let tag = &tags[i];
            plate(session, c, tag, replayed.is_some(), spawning);
        }
    });
}

fn plate(session: &Session, c: &mut Canvas, tag: &Tag, replay: bool, spawning: bool) {
    let world = &session.world;
    let Some(n) = world.nation(tag.nation) else {
        return;
    };
    let r = tag.rect;
    let mine = n.id == PLAYER;
    let alpha = if tag.size < 13. && !mine { 190 } else { 232 };
    c.fill(Rect::new(r.x + 2., r.y + 3., r.w, r.h), [16, 10, 4, 80]);
    c.fill(r, rgba(if mine { [250, 232, 200] } else { PAPER }, alpha));
    // A band of the nation's ink along the top.
    c.fill(Rect::new(r.x, r.y, r.w, 3.5), rgba(hud::ink(n.id), 255));
    c.frame(r, 1., rgba(INK, 170));
    let cx = r.x + r.w * 0.5;
    c.stencil(
        &n.name.to_uppercase(),
        [cx, r.y + 1.],
        tag.size,
        rgba(INK, 255),
        Align::Centre,
    );
    if spawning {
        return;
    }
    if !replay {
        c.figure(
            brief(f64::from(n.troops)),
            [cx, r.y + tag.size * 1.2 + 2.],
            (tag.size * 0.95).max(11.),
            INK,
            Align::Centre,
        );
    }
    if replay || mine {
        return;
    }
    // Status marks pinned above the plate.
    let mut x = r.x + 2.;
    let y = r.y - 15.;
    let mut mark = |c: &mut Canvas, color: [u8; 3], symbol: u8| {
        let box_ = Rect::new(x, y, 14., 14.);
        c.fill(box_, rgba(color, 250));
        c.frame(box_, 1., rgba(INK, 200));
        let light = rgba(PAPER, 255);
        match symbol {
            // Crossed blades.
            0 => {
                c.line([x + 3., y + 3.], [x + 11., y + 11.], 1.8, light);
                c.line([x + 11., y + 3.], [x + 3., y + 11.], 1.8, light);
            }
            // Joined rings, as a clasp.
            1 => {
                c.line([x + 3., y + 7.], [x + 6., y + 10.], 2., light);
                c.line([x + 6., y + 10.], [x + 11., y + 4.], 2., light);
            }
            // A bar.
            2 => c.fill(Rect::new(x + 3., y + 5.5, 8., 3.), light),
            _ => {
                c.fill(Rect::new(x + 6., y + 2.5, 2.4, 6.), light);
                c.fill(Rect::new(x + 6., y + 10., 2.4, 2.), light);
            }
        }
        x += 16.;
    };
    if world.at_war(PLAYER, n.id) {
        mark(c, RED, 0);
    }
    if world.allied(PLAYER, n.id) {
        mark(c, GREEN, 1);
    }
    if world.embargoed(PLAYER, n.id) {
        mark(c, BLUE, 2);
    }
    if world.is_traitor(n.id) {
        mark(c, [120, 40, 90], 3);
    }
}

/// Land and a label point for every nation in a replayed map.
fn centres(owner: &[u8], width: usize, nations: usize) -> Vec<(u32, [f32; 2])> {
    let mut sums = vec![(0u32, [0f64; 2]); nations + 1];
    // Every fourth cell of every fourth row is plenty.
    for (row, line) in owner.chunks(width).enumerate().step_by(4) {
        for (col, &o) in line.iter().enumerate().step_by(4) {
            if let Some(s) = sums.get_mut(usize::from(o)) {
                s.0 += 16;
                s.1[0] += col as f64 * 16.;
                s.1[1] += row as f64 * 16.;
            }
        }
    }
    sums.into_iter()
        .map(|(n, [x, y])| {
            let k = f64::from(n.max(1));
            (n, [(x / k) as f32, (y / k) as f32])
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn crowded_names_give_way_to_the_larger() {
        let tag = |nation, x: f32| Tag {
            nation,
            rect: Rect::new(x, 0., 100., 30.),
            size: 12.,
        };
        let wanted = [tag(1, 0.), tag(2, 50.), tag(3, 120.), tag(4, 400.)];
        assert_eq!(place(&wanted, &[Rect::new(390., 0., 50., 50.)]), [0, 2]);
    }
}
