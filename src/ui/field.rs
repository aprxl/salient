//! Aids drawn over the ground itself: which buildings stand together and where
//! the next one would, what a tank or warship reaches and what an order would
//! do, and the roster of our units.

use std::collections::{BTreeMap, HashSet};

use super::{
    Action, Aim, View,
    canvas::{Align, Canvas, Pane, Rect, rgba, wrap},
    hand::{self, Sight},
    hud::{self, Layout, ink},
    kit::materials::{Edge, GREEN, INK, PAPER, RED, Sheet},
    labels::{ground_point, ring},
};
use crate::game::{PLAYER, Session, adapter, adapter::Selection, ground};
use salient_sim::{
    BuildingKind, Phase, Refusal, StrikeKind, Unit, UnitKind, UnitStatus, World,
    balance::{CLUSTER_RADIUS, outpost_radius},
};

/// What three of a kind standing together are called and give.
pub fn cluster_words(kind: BuildingKind) -> Option<(&'static str, &'static str)> {
    use BuildingKind as K;
    match kind {
        K::Factory => Some(("an industrial complex", "+50% income")),
        K::Port => Some(("a naval yard", "five warships")),
        K::Market => Some(("a market quarter", "+50% to markets near")),
        K::City => Some(("a metropolis", "+50% to cities near")),
        K::Outpost => Some(("an armoured depot", "allows tanks")),
        K::Silo => Some(("a missile field", "allows nukes and MIRVs")),
        K::Bank | K::Base | K::Hospital | K::FlakTower => None,
    }
}

/// The name without its article.
pub fn cluster_title(kind: BuildingKind) -> Option<&'static str> {
    cluster_words(kind).map(|(name, _)| name.split_once(' ').map_or(name, |n| n.1))
}

/// How a building of `kind` at `cell` would stand with its own kind.
pub fn progress(world: &World, kind: BuildingKind, cell: u32) -> Option<String> {
    let (name, gives) = cluster_words(kind)?;
    let preview = world.cluster_preview(PLAYER, kind, cell);
    Some(if preview.completes {
        format!("Completes {name}: {gives}")
    } else if preview.joins {
        format!("Joins the {}", cluster_title(kind)?)
    } else {
        format!("{} of 3 toward {name}", preview.count.min(2))
    })
}

fn centre(world: &World, cell: u32) -> [f32; 2] {
    adapter::cell_position(world, cell)
}

/// A strap between two places, ink under `color`.
fn strap(view: &View, session: &Session, c: &mut Canvas, a: [f32; 2], b: [f32; 2], color: [u8; 4]) {
    let scale = c.scale;
    let steps = 10;
    let at = |i: u32| {
        let t = i as f32 / steps as f32;
        let p = [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t];
        ground_point(view, session, scale, p, 0.8)
    };
    c.on(Pane::Labels, |c| {
        for (width, color) in [(6., rgba(INK, 190)), (3., color)] {
            for i in 0..steps {
                if let (Some(p), Some(q)) = (at(i), at(i + 1)) {
                    c.line(p, q, width, color);
                }
            }
        }
    });
}

/// How large [`card`] will be.
fn card_size(words: &[(String, [u8; 3])]) -> [f32; 2] {
    let lines: Vec<String> = words.iter().flat_map(|(text, _)| wrap(text, 34)).collect();
    let widest = lines.iter().map(String::len).max().unwrap_or(0);
    [widest as f32 * 7.4 + 18., lines.len() as f32 * 15. + 9.]
}

/// A small card of words standing at a screen point.
pub fn card(c: &mut Canvas, at: [f32; 2], words: &[(String, [u8; 3])]) {
    let lines: Vec<(String, [u8; 3])> = words
        .iter()
        .flat_map(|(text, color)| wrap(text, 34).into_iter().map(|l| (l, *color)))
        .collect();
    let widest = lines.iter().map(|l| l.0.len()).max().unwrap_or(0);
    let w = widest as f32 * 7.4 + 18.;
    let h = lines.len() as f32 * 15. + 9.;
    let x = at[0].clamp(6. + w * 0.5, (c.size[0] - w * 0.5 - 6.).max(6. + w * 0.5));
    let r = Rect::new(x - w * 0.5, at[1].min(c.size[1] - h - 6.), w, h);
    c.fill(Rect::new(r.x + 3., r.y + 3., r.w, r.h), [10, 6, 2, 100]);
    c.fill(r, rgba(PAPER, 248));
    c.frame(r, 1.5, rgba(INK, 200));
    for (i, (line, color)) in lines.into_iter().enumerate() {
        c.worn(line, [r.x + 9., r.y + 4. + i as f32 * 15.], 12., color);
    }
}

/// The cell under the pointer, when it is over the map.
pub fn pointed(view: &View, session: &Session, c: &Canvas) -> Option<u32> {
    let (p, (camera, heights)) = (c.pointer?, view.map?);
    if c.blockers.iter().any(|b| b.contains(p)) {
        return None;
    }
    let [x, y] = camera.pick([p[0] / c.size[0], p[1] / c.size[1]], heights)?;
    Some(y * session.world.map().width + x)
}

/// While a building is in hand: a live cord to each building it would join.
/// The ground itself is painted by the renderer.
fn placing(view: &View, session: &Session, c: &mut Canvas, kind: BuildingKind) {
    if cluster_words(kind).is_none() {
        return;
    }
    let world = &session.world;
    let Some(cell) = pointed(view, session, c) else {
        return;
    };
    let Ok(cell) = hud::site(world, kind, cell) else {
        return;
    };
    let at = centre(world, cell);
    let preview = world.cluster_preview(PLAYER, kind, cell);
    let color = if preview.completes || preview.joins {
        rgba([110, 235, 120], 255)
    } else {
        rgba(PAPER, 255)
    };
    for id in preview.members {
        if let Some(b) = world.building(id) {
            strap(view, session, c, at, centre(world, b.cell), color);
        }
    }
    ring(view, session, c, at, 2.6, color);
}

/// A building of ours picked out: the reach of its cluster.
fn picked_building(view: &View, session: &Session, c: &mut Canvas, id: u32) {
    let world = &session.world;
    let Some(b) = world.building(id).copied() else {
        return;
    };
    if b.owner != PLAYER || cluster_words(b.kind).is_none() {
        return;
    }
    let at = centre(world, b.cell);
    ring(
        view,
        session,
        c,
        at,
        CLUSTER_RADIUS as f32,
        rgba(PAPER, 210),
    );
}

/// Where each building's sign stands on screen.
fn signs(view: &View, session: &Session, scale: f32) -> Vec<Rect> {
    session
        .world
        .buildings()
        .iter()
        .filter_map(|b| {
            let p = ground_point(view, session, scale, centre(&session.world, b.cell), 0.)?;
            Some(sign_at(p, sign_unit(view)))
        })
        .collect()
}

/// Where the signs of our own buildings stand on screen.
pub fn own_signs(view: &View, session: &Session, scale: f32) -> Vec<Rect> {
    session
        .world
        .buildings()
        .iter()
        .filter(|b| b.owner == PLAYER)
        .filter_map(|b| {
            let p = ground_point(view, session, scale, centre(&session.world, b.cell), 0.)?;
            Some(sign_at(p, sign_unit(view)))
        })
        .collect()
}

/// A place by the pointer for a tag of this size that hides as little as may
/// be of the buildings, and none of the spot itself.
pub fn beside(view: &View, session: &Session, c: &Canvas, [w, h]: [f32; 2]) -> Option<Rect> {
    let [x, y] = c.pointer?;
    let signs = signs(view, session, c.scale);
    let hidden = |r: &Rect| {
        let off = f32::max(0., -r.x)
            + f32::max(0., r.x + r.w - c.size[0])
            + f32::max(0., -r.y)
            + f32::max(0., r.y + r.h - c.size[1]);
        let covered: f32 = signs
            .iter()
            .map(|s| {
                let across = (r.x + r.w).min(s.x + s.w) - r.x.max(s.x);
                let down = (r.y + r.h).min(s.y + s.h) - r.y.max(s.y);
                across.max(0.) * down.max(0.)
            })
            .sum();
        // Nor should it lie over a file or the furniture.
        let furniture = c
            .blockers
            .iter()
            .filter(|b| b.w < c.size[0])
            .filter(|b| b.overlaps(r));
        covered + off * 1000. + furniture.count() as f32 * 4_000.
    };
    [30., 70., 130.]
        .into_iter()
        .flat_map(|gap: f32| {
            [
                Rect::new(x + gap, y - gap - h, w, h),
                Rect::new(x - gap - w, y - gap - h, w, h),
                Rect::new(x + gap, y + gap, w, h),
                Rect::new(x - gap - w, y + gap, w, h),
            ]
        })
        .min_by(|a, b| hidden(a).total_cmp(&hidden(b)))
}

/// A tag beside the pointer, out of the way of what is being judged.
pub fn tag(view: &View, session: &Session, c: &mut Canvas, words: &[(String, [u8; 3])]) {
    let [w, h] = card_size(words);
    if let (Some(r), Some(p)) = (beside(view, session, c, [w, h]), c.pointer) {
        let near = [p[0].clamp(r.x, r.x + r.w), p[1].clamp(r.y, r.y + r.h)];
        c.line(p, near, 1.5, rgba(INK, 200));
        card(c, [r.x + r.w * 0.5, r.y], words);
    }
}

/// The name on a cluster's badge.
fn badge_words(kind: BuildingKind, members: usize, short: bool) -> String {
    use BuildingKind as K;
    let (many, gives) = match kind {
        K::Factory => ("factories", " +50%"),
        K::Port => ("ports", ": 5 warships"),
        K::Market => ("markets", " +50%"),
        K::City => ("cities", " +50%"),
        K::Outpost => ("outposts", ": tanks"),
        K::Silo => ("silos", ": nukes"),
        K::Bank | K::Base | K::Hospital | K::FlakTower => ("", ""),
    };
    if short {
        format!("{members}")
    } else {
        format!("{members} {many}{gives}")
    }
}

/// The colour each kind of cluster is painted in, as in `patch.wgsl`.
fn kind_ink(kind: BuildingKind) -> [u8; 3] {
    use BuildingKind as K;
    match kind {
        K::Factory => [240, 112, 24],
        K::Port => [48, 132, 240],
        K::Market => [24, 196, 176],
        K::City => [252, 222, 40],
        K::Outpost => [116, 204, 44],
        K::Silo => [180, 92, 230],
        K::Bank | K::Base | K::Hospital | K::FlakTower => [230, 190, 100],
    }
}

/// Half the width of a sign's foot, as the renderer sizes it.
fn sign_unit(view: &View) -> f32 {
    13.8 - 6.2 * view.map.map_or(0., |(camera, _)| camera.zoom_level())
}

/// The room a building's sign takes, standing on screen point `p`.
fn sign_at(p: [f32; 2], unit: f32) -> Rect {
    Rect::new(p[0] - unit * 1.3, p[1] - unit * 3.5, unit * 2.6, unit * 4.)
}

fn union(a: Rect, b: Rect) -> Rect {
    let (x, y) = (a.x.min(b.x), a.y.min(b.y));
    Rect::new(
        x,
        y,
        (a.x + a.w).max(b.x + b.w) - x,
        (a.y + a.h).max(b.y + b.h) - y,
    )
}

/// The point of `r` closest to `p`.
fn nearest(r: Rect, p: [f32; 2]) -> [f32; 2] {
    [p[0].clamp(r.x, r.x + r.w), p[1].clamp(r.y, r.y + r.h)]
}

fn middle(r: Rect) -> [f32; 2] {
    [r.x + r.w * 0.5, r.y + r.h * 0.5]
}

/// A completed cluster of ours as it stands on screen.
struct Badge {
    kind: BuildingKind,
    words: String,
    wide: f32,
    /// The signs of its buildings.
    signs: Vec<Rect>,
    around: Rect,
}

/// Where a badge went, and the short thread back to its cluster.
struct Placed {
    r: Rect,
    kind: BuildingKind,
    words: String,
    thread: [[f32; 2]; 2],
}

const BADGE_TALL: f32 = 19.;

/// Each badge stands close by its own cluster, over no sign, and lines up
/// under or over its neighbours where there are several.
fn stack(
    mut badges: Vec<Badge>,
    signs: &[Rect],
    screen: [f32; 2],
    taken: &mut Vec<Rect>,
) -> Vec<Placed> {
    badges.sort_by(|a, b| middle(a.around)[1].total_cmp(&middle(b.around)[1]));
    let mut out: Vec<Placed> = Vec::new();
    for badge in badges {
        let (wide, tall) = (badge.wide, BADGE_TALL);
        let near = badge.around;
        let [cx, cy] = middle(near);
        let mut places = Vec::new();
        for gap in [6., 34., 70., 120.] {
            let right = near.x + near.w + gap;
            let left = near.x - gap - wide;
            for y in [cy - tall * 0.5, near.y, near.y + near.h - tall] {
                places.push(Rect::new(right, y, wide, tall));
                places.push(Rect::new(left, y, wide, tall));
            }
            places.push(Rect::new(cx - wide * 0.5, near.y - gap - tall, wide, tall));
            places.push(Rect::new(
                cx - wide * 0.5,
                near.y + near.h + gap,
                wide,
                tall,
            ));
        }
        // In a column with those already placed.
        for p in &out {
            for y in [p.r.y + tall + 3., p.r.y - tall - 3.] {
                places.push(Rect::new(p.r.x, y, wide, tall));
                places.push(Rect::new(p.r.x + p.r.w - wide, y, wide, tall));
            }
        }
        // The shortest way from a badge at `r` back to its buildings.
        let thread = |r: &Rect| {
            let from = middle(*r);
            badge
                .signs
                .iter()
                .map(|&s| {
                    let to = nearest(s, from);
                    [nearest(*r, to), to]
                })
                .min_by(|a, b| length(a).total_cmp(&length(b)))
                .unwrap_or([from, from])
        };
        let cost = |r: &Rect| {
            let off = f32::max(0., -r.x)
                + f32::max(0., r.x + r.w - screen[0])
                + f32::max(0., -r.y)
                + f32::max(0., r.y + r.h - screen[1]);
            let furniture = taken.iter().filter(|t| t.overlaps(r)).count();
            let covered = signs.iter().filter(|s| s.overlaps(r)).count();
            let in_column = out.iter().any(|p| {
                ((p.r.y - r.y).abs() - tall - 3.).abs() < 0.5
                    && ((p.r.x - r.x).abs() < 0.5 || (p.r.x + p.r.w - r.x - r.w).abs() < 0.5)
            });
            off * 1000. + furniture as f32 * 100_000. + covered as f32 * 150. + length(&thread(r))
                - if in_column { 40. } else { 0. }
        };
        let Some(r) = places
            .into_iter()
            .min_by(|a, b| cost(a).total_cmp(&cost(b)))
        else {
            continue;
        };
        let thread = thread(&r);
        taken.push(r);
        out.push(Placed {
            r,
            kind: badge.kind,
            words: badge.words,
            thread,
        });
    }
    out
}

fn length([a, b]: &[[f32; 2]; 2]) -> f32 {
    (a[0] - b[0]).hypot(a[1] - b[1])
}

/// Where the count over two of a kind goes: between them or beside their
/// feet, never over a sign. `None` when there is no clear spot.
fn count_place(feet: &[[f32; 2]], [w, h]: [f32; 2], unit: f32, clear_of: &[Rect]) -> Option<Rect> {
    let n = feet.len() as f32;
    let x = feet.iter().map(|p| p[0]).sum::<f32>() / n;
    let y = feet.iter().map(|p| p[1]).sum::<f32>() / n;
    let around = feet.iter().map(|&p| sign_at(p, unit)).reduce(union)?;
    let mut places = vec![
        Rect::new(x - w * 0.5, y - h * 0.5, w, h),
        Rect::new(x - w * 0.5, around.y + around.h + 1., w, h),
    ];
    for p in feet {
        places.push(Rect::new(p[0] + 23., p[1] - h * 0.5, w, h));
        places.push(Rect::new(p[0] - 23. - w, p[1] - h * 0.5, w, h));
        places.push(Rect::new(p[0] - w * 0.5, p[1] + 11., w, h));
    }
    places.push(Rect::new(x - w * 0.5, around.y - h - 1., w, h));
    places
        .into_iter()
        .find(|r| !clear_of.iter().any(|s| s.overlaps(r)))
}

/// One badge beside each of our clusters, and a quiet count by those still
/// short of three. From far off only the clusters, and small.
fn badges(view: &View, session: &Session, c: &mut Canvas) {
    let Some((camera, _)) = view.map else {
        return;
    };
    let far = camera.zoom_level() > 0.55;
    let world = &session.world;
    let scale = c.scale;
    let layout = Layout::new(c.size, world.nations().len());
    let mut taken = vec![
        layout.ledger,
        layout.board,
        layout.tape,
        layout.tray,
        layout.chart,
        layout.keys,
        layout.lever,
    ];
    taken.extend(roster_rect(session, &layout));
    // And the papers lying over the map: notes, telegrams, files.
    taken.extend(c.blockers.iter().copied().filter(|b| b.w < c.size[0]));
    // Name plates too.
    taken.extend(c.hits.iter().map(|h| h.rect).filter(|r| r.w < c.size[0]));
    // Signs and the pieces of tanks and ships: nothing may hide them.
    let mut obstacles = if far {
        Vec::new()
    } else {
        signs(view, session, scale)
    };
    obstacles.extend(view.spots.iter().filter_map(|&(_, at)| {
        let p = ground_point(view, session, scale, at, 0.)?;
        Some(Rect::new(p[0] - 24., p[1] - 30., 48., 40.))
    }));
    let mut complete = Vec::new();
    let mut counts = Vec::new();
    // Names and counts only for the kind in hand, the cluster picked out and
    // the one under the pointer.
    let placing = match view.state.aim {
        Some(Aim::Build(kind)) => Some(kind),
        _ => None,
    };
    let picked = match view.state.selection {
        Selection::Building(id) => world.building(id).map(|b| (b.kind, centre(world, b.cell))),
        _ => None,
    };
    let under = pointed(view, session, c).map(|cell| centre(world, cell));
    for g in ground::groups(world) {
        if g.owner != PLAYER
            || (far && !g.complete)
            || (placing != Some(g.kind) && !g.looked_at(picked, under))
        {
            continue;
        }
        let feet: Vec<[f32; 2]> = g
            .members
            .iter()
            .filter_map(|&m| ground_point(view, session, scale, m, 0.))
            .collect();
        let on_screen =
            |p: &[f32; 2]| (0. ..c.size[0]).contains(&p[0]) && (0. ..c.size[1]).contains(&p[1]);
        if !feet.iter().any(on_screen) {
            continue;
        }
        if !g.complete {
            counts.push((feet, format!("{}/3", g.members.len().min(2))));
            continue;
        }
        // From far off the signs shrink to flags.
        let signs: Vec<Rect> = feet
            .iter()
            .map(|&p| {
                if far {
                    Rect::new(p[0] - 9., p[1] - 20., 18., 26.)
                } else {
                    sign_at(p, sign_unit(view))
                }
            })
            .collect();
        let Some(around) = signs.iter().copied().reduce(union) else {
            continue;
        };
        let words = badge_words(g.kind, g.members.len(), far);
        complete.push(Badge {
            kind: g.kind,
            wide: words.len() as f32 * 7.4 + 28.,
            words,
            signs,
            around,
        });
    }
    let placed = stack(complete, &obstacles, c.size, &mut taken);
    let mut clear_of = obstacles;
    clear_of.extend(taken);
    let mut marks = Vec::new();
    for (feet, words) in counts {
        let size = [words.len() as f32 * 7.4 + 10., 15.];
        if let Some(r) = count_place(&feet, size, sign_unit(view), &clear_of) {
            clear_of.push(r);
            marks.push((r, words));
        }
    }
    c.on(Pane::Labels, |c| {
        for (r, words) in marks {
            c.fill(r, rgba(PAPER, 200));
            c.typed(words, [r.x + 5., r.y + 1.], 11., [92, 74, 52]);
        }
        // Threads first, so that none crosses another's badge.
        for b in &placed {
            let [from, to] = b.thread;
            c.line(from, to, 4., rgba(INK, 140));
            c.line(from, to, 2., rgba(kind_ink(b.kind), 255));
        }
        for Placed { r, kind, words, .. } in placed {
            c.fill(Rect::new(r.x + 2., r.y + 2., r.w, r.h), [10, 6, 2, 110]);
            c.fill(r, rgba(PAPER, 250));
            let chip = Rect::new(r.x + 3., r.y + 3., 13., r.h - 6.);
            c.fill(chip, rgba(kind_ink(kind), 255));
            c.frame(chip, 1., rgba(INK, 220));
            c.frame(r, 1.5, rgba(INK, 220));
            c.typed(words, [r.x + 21., r.y + 3.], 12., INK);
        }
    });
}

/// Zoom past which the view is the whole map, as the renderer has it.
const FAR: f32 = 0.55;
/// Its number plate's colours: ours is brass, one in hand is red.
const BRASS: [u8; 3] = [232, 196, 104];
/// How far a number plate hangs below the foot of its model.
const PLATE_DROP: f32 = 9.;

fn sight<'a>(view: &View<'a>, session: &'a Session, c: &Canvas) -> Option<Sight<'a>> {
    let (camera, heights) = view.map?;
    Some(Sight {
        session,
        camera,
        heights,
        spots: view.spots,
        scale: c.scale,
        size: c.size,
    })
}

/// Red wax corners about a model, so that what is in hand cannot be missed.
fn corners_of(c: &mut Canvas, [x, y]: [f32; 2], size: f32, color: [u8; 4]) {
    let r = Rect::new(x - 40. * size, y - 36. * size, 80. * size, 62. * size);
    for (width, color) in [(6., rgba(INK, 220)), (3., color)] {
        for (cx, dx) in [(r.x, 11.), (r.x + r.w, -11.)] {
            for (cy, dy) in [(r.y, 11.), (r.y + r.h, -11.)] {
                c.line([cx, cy], [cx + dx, cy], width, color);
                c.line([cx, cy], [cx, cy + dy], width, color);
            }
        }
    }
}

fn corners(c: &mut Canvas, at: [f32; 2], size: f32) {
    corners_of(c, at, size, rgba(RED, 255));
}

/// The roster number under one of our models.
fn plate(c: &mut Canvas, [x, y]: [f32; 2], words: &str, held: bool) {
    let wide = 12. + words.len() as f32 * 8.;
    let r = Rect::new(x - wide * 0.5, y + PLATE_DROP, wide, 18.);
    c.fill(Rect::new(r.x + 2., r.y + 2., r.w, r.h), [10, 6, 2, 120]);
    c.fill(r, rgba(if held { RED } else { BRASS }, 255));
    c.frame(r, 1.5, rgba(INK, 255));
    c.stencil(
        words,
        [x, r.y],
        14.,
        rgba(if held { PAPER } else { INK }, 255),
        Align::Centre,
    );
}

/// A numbered flag on a pole where an order ends.
fn flag(c: &mut Canvas, [x, y]: [f32; 2], words: &str, held: bool) {
    let cloth = if held { RED } else { BRASS };
    let wide = words.len() as f32 * 8. + 10.;
    c.line([x, y], [x, y - 30.], 4., rgba(INK, 230));
    c.line([x, y], [x, y - 30.], 1.5, rgba(PAPER, 255));
    let r = Rect::new(x + 1., y - 31., wide, 17.);
    c.fill(r, rgba(cloth, 255));
    c.frame(r, 1.5, rgba(INK, 255));
    c.stencil(
        words,
        [r.x + wide * 0.5, r.y],
        13.,
        rgba(if held { PAPER } else { INK }, 255),
        Align::Centre,
    );
    c.fill(Rect::new(x - 3., y - 2., 6., 4.), rgba(INK, 255));
}

/// Flags where our units are bound, with a line from each one in hand.
fn orders_given(view: &View, session: &Session, c: &mut Canvas, picked: &[u32]) {
    let world = &session.world;
    let scale = c.scale;
    // Flags for one spot are listed together.
    let mut flags: Vec<([f32; 2], String, bool)> = Vec::new();
    for id in view.state.hand.roster() {
        // A patrol goes where it likes; only orders are flagged.
        let Some(unit) = world.unit(id).filter(|u| !u.patrol) else {
            continue;
        };
        // A chaser's flag goes with what it is after, halted or not.
        let prey = unit.chasing.and_then(|p| world.unit(p));
        let to = prey.map(|p| {
            let drawn = view.spots.iter().find(|s| s.0 == p.id);
            drawn.map_or(p.position, |s| s.1)
        });
        let Some(to) = to.or_else(|| world.unit_report(id).and_then(|r| r.destination)) else {
            continue;
        };
        let held = picked.contains(&id);
        if held {
            strap(view, session, c, unit.position, to, rgba(BRASS, 255));
        }
        let Some(p) = ground_point(view, session, scale, to, 0.) else {
            continue;
        };
        let number = view.state.hand.number(id).to_string();
        let near = flags
            .iter_mut()
            .find(|f| (f.0[0] - p[0]).hypot(f.0[1] - p[1]) < 16.);
        match near {
            Some(f) => {
                f.1 = format!("{},{number}", f.1);
                f.2 |= held;
            }
            None => flags.push((p, number, held)),
        }
    }
    c.on(Pane::Labels, |c| {
        for (at, words, held) in flags {
            flag(c, at, &words, held);
        }
    });
}

/// The numbers our units carry, and the marks on those in hand.
fn our_units(view: &View, session: &Session, c: &mut Canvas, picked: &[u32]) {
    let world = &session.world;
    let scale = c.scale;
    let mut plates = Vec::new();
    for unit in world.units().iter().filter(|u| u.owner == PLAYER) {
        let spot = view
            .spots
            .iter()
            .find(|s| s.0 == unit.id)
            .map_or(unit.position, |s| s.1);
        let Some(p) = ground_point(view, session, scale, spot, 0.) else {
            continue;
        };
        plates.push((
            picked.contains(&unit.id),
            p,
            view.state.hand.number(unit.id),
        ));
    }
    // Those in hand lie on top.
    plates.sort_by_key(|p| p.0);
    let far = view
        .map
        .is_some_and(|(camera, _)| camera.zoom_level() > FAR);
    // From the whole map, numbers that would bunch are counted instead.
    let mut piles: Vec<(bool, [f32; 2], u32, u32)> = Vec::new();
    for (held, at, number) in plates {
        let near = piles
            .iter_mut()
            .find(|p| far && (p.1[0] - at[0]).hypot(p.1[1] - at[1]) < 24.);
        match near {
            Some(p) => {
                p.0 |= held;
                p.2 += 1;
            }
            None => piles.push((held, at, 1, number)),
        }
    }
    c.on(Pane::Labels, |c| {
        for (held, at, count, number) in piles {
            if held {
                corners(c, at, if far { 0.55 } else { 1. });
            }
            let words = if count > 1 {
                format!("x{count}")
            } else {
                number.to_string()
            };
            plate(c, at, &words, held);
        }
    });
}

/// What the pointer promises: a unit to pick up, or where those in hand would
/// go.
fn pointer_aid(view: &View, session: &Session, c: &mut Canvas, picked: &[u32]) {
    let state = view.state;
    let marching = matches!(state.aim, Some(Aim::March(_)));
    if state.menu || state.confirm.is_some() || (state.aim.is_some() && !marching) {
        return;
    }
    let (Some(p), Some(sight)) = (c.pointer, sight(view, session, c)) else {
        return;
    };
    let world = &session.world;
    let carried = state.hand.drag;
    if !hand::open_map(&c.hits, &c.blockers, p) {
        if carried.is_some() {
            tag(view, session, c, &[("Let go to cancel.".into(), INK)]);
        }
        return;
    }
    let under = sight.own_units(p);
    if let Some(id) = carried {
        if sight.on_unit(p, id) {
            tag(view, session, c, &[("Let go to cancel.".into(), INK)]);
            return;
        }
    } else if !marching
        && let Some(&(_, id)) = under.first()
        && let Some(unit) = world.unit(id)
    {
        let name = state.hand.name(unit);
        if let Some(at) = ground_point(view, session, c.scale, sight.spot(unit), 0.) {
            c.on(Pane::Labels, |c| corners_of(c, at, 1., rgba(PAPER, 255)));
        }
        let words = if under.iter().any(|u| picked.contains(&u.1)) {
            format!("{name}: drag to send")
        } else {
            format!("{name}: click to pick up, or drag")
        };
        tag(view, session, c, &[(words, INK)]);
        return;
    }
    let Some(&leader) = picked.first() else {
        return;
    };
    let Some(target) = sight.target(p, leader) else {
        return;
    };
    let at = target
        .foe
        .map_or_else(|| adapter::cell_position(world, target.cell), |foe| foe.at);
    let (words, color) = match hand::describe(session, picked, target) {
        Ok((words, hostile)) => (words, if hostile { RED } else { GREEN }),
        Err(why) => (why, RED),
    };
    if hand::orders(world, picked, target).is_ok() {
        for unit in picked.iter().filter_map(|&id| world.unit(id)) {
            strap(view, session, c, unit.position, at, rgba(PAPER, 220));
        }
    }
    let size = if target.foe.is_some() { 4.5 } else { 2.5 };
    ring(view, session, c, at, size, rgba(color, 255));
    let verb = if carried.is_some() {
        "Drop"
    } else if marching {
        "Click"
    } else {
        "Right click"
    };
    tag(view, session, c, &[(words, color), (verb.into(), INK)]);
}

/// The reach of the unit picked out, and where its model stands aside.
fn picked_unit(view: &View, session: &Session, c: &mut Canvas, id: u32) {
    let world = &session.world;
    let Some(unit) = world.unit(id) else {
        return;
    };
    let radius = world.unit_report(id).map_or(0., |r| r.radius);
    ring(
        view,
        session,
        c,
        unit.position,
        radius,
        rgba(ink(unit.owner), 235),
    );
    // A model standing aside from where the unit is gets a thread back.
    if let Some(&(_, drawn)) = view.spots.iter().find(|s| s.0 == id)
        && (drawn[0] - unit.position[0]).hypot(drawn[1] - unit.position[1]) > 1.5
    {
        strap(
            view,
            session,
            c,
            unit.position,
            drawn,
            rgba(ink(unit.owner), 255),
        );
        ring(view, session, c, unit.position, 1.4, rgba(PAPER, 255));
    }
}

/// A thin pencil line about our finished clusters, seen close in.
fn outlines(view: &View, session: &Session, c: &mut Canvas) {
    const MARGIN: f32 = 4.;
    const SIDES: u32 = 40;
    if view.map.is_none_or(|(camera, _)| camera.zoom_level() > 0.3) {
        return;
    }
    let scale = c.scale;
    for g in ground::groups(&session.world) {
        if g.owner != PLAYER || !g.complete {
            continue;
        }
        // The farthest building each way round, pushed out a little.
        let edge: Vec<_> = (0..SIDES)
            .filter_map(|i| {
                let a = i as f32 / SIDES as f32 * std::f32::consts::TAU;
                let [dx, dy] = [a.cos(), a.sin()];
                let m = g
                    .members
                    .iter()
                    .max_by(|p, q| (p[0] * dx + p[1] * dy).total_cmp(&(q[0] * dx + q[1] * dy)))?;
                let at = [m[0] + dx * MARGIN, m[1] + dy * MARGIN];
                ground_point(view, session, scale, at, 0.4)
            })
            .collect();
        let color = rgba(kind_ink(g.kind), 150);
        c.on(Pane::Labels, |c| {
            for i in 0..edge.len() {
                c.line(edge[i], edge[(i + 1) % edge.len()], 1.5, color);
            }
        });
    }
}

/// How far an outpost of ours, or one being placed, defends.
fn outpost_reach(view: &View, session: &Session, c: &mut Canvas) {
    let world = &session.world;
    let (cell, radius) = match (view.state.aim, view.state.selection) {
        (Some(Aim::Build(BuildingKind::Outpost)), _) => {
            let kind = BuildingKind::Outpost;
            let Some(cell) = pointed(view, session, c) else {
                return;
            };
            // The reach is worth seeing before we can pay for it.
            let cell = match hud::site(world, kind, cell) {
                Ok(at) => at,
                Err(Refusal::NotEnoughGold) => cell,
                Err(_) => return,
            };
            (cell, outpost_radius(1) as f32)
        }
        (None, Selection::Building(id)) => {
            let Some((now, _)) = world.outpost_stats(id) else {
                return;
            };
            let Some(b) = world.building(id) else { return };
            (b.cell, now.reach)
        }
        _ => return,
    };
    ring(
        view,
        session,
        c,
        centre(world, cell),
        radius,
        rgba(GREEN, 255),
    );
}

/// While a missile or nuke is aimed: the outposts it would take with it.
fn outposts_in_blast(view: &View, session: &Session, c: &mut Canvas, kind: StrikeKind) {
    if kind == StrikeKind::Mirv {
        return;
    }
    let world = &session.world;
    let Some(cell) = pointed(view, session, c) else {
        return;
    };
    let radius = world.strike_quote(PLAYER, kind, Some(cell)).radius as f32;
    let at = centre(world, cell);
    for b in world.buildings() {
        let spot = centre(world, b.cell);
        if b.owner == PLAYER
            || b.kind != BuildingKind::Outpost
            || (spot[0] - at[0]).hypot(spot[1] - at[1]) > radius
        {
            continue;
        }
        ring(view, session, c, spot, 3., rgba(RED, 255));
        if let Some([x, y]) = ground_point(view, session, c.scale, spot, 0.) {
            // Over its sign: the pointer's own words hang below.
            card(c, [x, y - 72.], &[("OUTPOST IN THE BLAST".into(), RED)]);
        }
    }
}

/// What the player is told about ground of ours that nothing holds.
pub const UNDEFENDED: &str = "undefended: build here or park a tank";
/// The smallest pocket of ours worth a word unasked, and the most spoken of.
const WORTH_TELLING: u32 = 30;
const TOLD: usize = 3;

/// Those of `cells` with all four neighbours among them.
fn eroded(cells: &HashSet<u32>, width: u32) -> HashSet<u32> {
    cells
        .iter()
        .copied()
        .filter(|&c| {
            c % width > 0
                && c % width + 1 < width
                && cells.contains(&(c - 1))
                && cells.contains(&(c + 1))
                && c >= width
                && cells.contains(&(c - width))
                && cells.contains(&(c + width))
        })
        .collect()
}

/// The closed outlines of a set of cells, as eased curves: a point to the
/// middle of each cell side, with the stair steps smoothed away.
fn outline_of(cells: &HashSet<u32>, width: u32) -> Vec<Vec<[f32; 2]>> {
    let mut next: BTreeMap<(u32, u32), Vec<(u32, u32)>> = BTreeMap::new();
    for &cell in cells {
        let (x, y) = (cell % width, cell / width);
        let sides = [
            (y > 0 && cells.contains(&(cell - width)), (x, y), (x + 1, y)),
            (
                x + 1 < width && cells.contains(&(cell + 1)),
                (x + 1, y),
                (x + 1, y + 1),
            ),
            (cells.contains(&(cell + width)), (x + 1, y + 1), (x, y + 1)),
            (x > 0 && cells.contains(&(cell - 1)), (x, y + 1), (x, y)),
        ];
        for (_, from, to) in sides.into_iter().filter(|s| !s.0) {
            next.entry(from).or_default().push(to);
        }
    }
    let mut loops = Vec::new();
    while let Some((&start, _)) = next.iter().next() {
        let mut at = start;
        let mut points = Vec::new();
        while let Some(ends) = next.get_mut(&at) {
            let Some(to) = ends.pop() else { break };
            if ends.is_empty() {
                next.remove(&at);
            }
            points.push([(at.0 + to.0) as f32 * 0.5, (at.1 + to.1) as f32 * 0.5]);
            at = to;
        }
        let n = points.len();
        for _ in 0..4 {
            points = (0..n)
                .map(|i| {
                    let [a, b, c] = [points[(i + n - 1) % n], points[i], points[(i + 1) % n]];
                    [0, 1].map(|k| 0.25 * a[k] + 0.5 * b[k] + 0.25 * c[k])
                })
                .collect();
        }
        loops.push(points);
    }
    loops
}

/// The ground in `cells` still held by `owner`, ringed and hatched in wax
/// pencil, a cell inside the border so that the border stays clear. Returns
/// the highest point of the ring in view, for a card to stand over.
fn hatch(
    view: &View,
    session: &Session,
    c: &mut Canvas,
    cells: &[u32],
    owner: u8,
    color: [u8; 3],
) -> Option<[f32; 2]> {
    let world = &session.world;
    let width = world.map().width;
    let held: HashSet<u32> = cells
        .iter()
        .copied()
        .filter(|&i| world.owner()[i as usize] == owner)
        .collect();
    let mut within = eroded(&held, width);
    // Too thin to draw inside: draw it where it is.
    if within.len() * 4 < held.len() {
        within = held;
    }
    let scale = c.scale;
    let point = |at| ground_point(view, session, scale, at, 0.5);
    let rings: Vec<Vec<Option<[f32; 2]>>> = outline_of(&within, width)
        .into_iter()
        .map(|ring| ring.into_iter().map(point).collect())
        .collect();
    // Strokes that run on from cell to cell, short of the ring.
    let strokes: Vec<_> = eroded(&within, width)
        .into_iter()
        .filter(|&i| (i % width + i / width).is_multiple_of(5))
        .filter_map(|i| {
            let [x, y] = [(i % width) as f32, (i / width) as f32];
            Some((point([x, y + 1.])?, point([x + 1., y])?))
        })
        .collect();
    c.on(Pane::Labels, |c| {
        for (a, b) in strokes {
            c.line(a, b, 1.5, rgba(color, 170));
        }
        for ring in &rings {
            for i in 0..ring.len() {
                if let (Some(a), Some(b)) = (ring[i], ring[(i + 1) % ring.len()]) {
                    c.line(a, b, 2.5, rgba(color, 240));
                }
            }
        }
    });
    rings
        .iter()
        .flatten()
        .flatten()
        .copied()
        .filter(|p| {
            (0. ..c.size[0]).contains(&p[0])
                && (40. ..c.size[1]).contains(&p[1])
                && !c.blockers.iter().any(|b| b.w < c.size[0] && b.contains(*p))
        })
        .min_by(|a, b| a[1].total_cmp(&b[1]))
}

/// Pockets, but only those that matter now: the one looked at, those being
/// seized from or by us, and ours that an enemy could walk into.
fn pockets(view: &View, session: &Session, c: &mut Canvas) {
    let world = &session.world;
    let mut cards = Vec::new();
    let mut shown = Vec::new();
    for s in world.seizures() {
        if s.attacker != PLAYER && s.target != PLAYER {
            continue;
        }
        let whole = s.ground().len().max(1);
        let left = s
            .ground()
            .iter()
            .filter(|&&i| world.owner()[i as usize] == s.target)
            .count();
        let done = 100 - left * 100 / whole;
        shown.extend(s.ground().first().copied());
        if let Some(at) = hatch(view, session, c, s.ground(), s.target, RED) {
            let words = if s.attacker == PLAYER {
                format!("SEIZING {done}%")
            } else {
                let them = world.nation(s.attacker).map_or("?", |n| n.name);
                format!("{} IS SEIZING THIS", them.to_uppercase())
            };
            cards.push((at, words, RED));
        }
    }
    if let Selection::Nation(id, cell) = view.state.selection
        && let Some(pocket) = world.pocket_at(cell)
        && pocket.owner == id
    {
        let cells = world.pocket_cells(cell);
        if !cells.iter().any(|i| shown.contains(i)) {
            shown.extend(cells.first().copied());
            if let Some(at) = hatch(view, session, c, cells, id, RED) {
                let words = if id == PLAYER {
                    UNDEFENDED.to_string()
                } else {
                    format!("{} cells, undefended", pocket.cells)
                };
                cards.push((at, words, if id == PLAYER { RED } else { INK }));
            }
        }
    }
    let enemies: Vec<u8> = world
        .nations()
        .iter()
        .filter(|n| n.alive && world.at_war(PLAYER, n.id))
        .map(|n| n.id)
        .collect();
    if !enemies.is_empty() {
        let mut ours = world.pockets();
        ours.retain(|p| {
            p.owner == PLAYER && p.cells >= WORTH_TELLING && enemies.iter().any(|&e| p.touches(e))
        });
        ours.sort_by_key(|p| std::cmp::Reverse(p.cells));
        for p in ours.into_iter().take(TOLD) {
            let cells = world.pocket_cells(p.cell);
            if cells.iter().any(|i| shown.contains(i)) {
                continue;
            }
            if let Some(at) = hatch(view, session, c, cells, PLAYER, BRASS) {
                cards.push((at, UNDEFENDED.to_string(), RED));
            }
        }
    }
    for (at, words, color) in cards {
        // Over the pocket, never on what the pointer is after.
        let words = [(words, color)];
        let [w, h] = card_size(&words);
        let mut top = [at[0], at[1] - h - 6.];
        let spot = Rect::new(top[0] - w * 0.5 - 10., top[1] - 10., w + 20., h + 20.);
        if c.pointer.is_some_and(|p| spot.contains(p)) {
            top[1] -= h + 24.;
        }
        // Nor under a panel.
        let under = Rect::new(top[0] - w * 0.5, top[1], w, h);
        if let Some(b) = c.blockers.iter().find(|b| {
            b.w < c.size[0]
                && under.x < b.x + b.w
                && b.x < under.x + under.w
                && under.y < b.y + b.h
                && b.y < under.y + under.h
                && b.y > h + 6.
        }) {
            top[1] = b.y - h - 6.;
        }
        card(c, top, &words);
    }
}

/// The aids for whatever is in hand or picked out.
pub fn draw(view: &View, session: &Session, c: &mut Canvas) {
    let live = view.state.replay.is_none() && session.world.phase() == Phase::Running;
    let picked = view.state.hand.picked(&session.world, view.state.selection);
    if live {
        pockets(view, session, c);
        outlines(view, session, c);
        badges(view, session, c);
    }
    outpost_reach(view, session, c);
    if let Some(Aim::Build(kind)) = view.state.aim {
        placing(view, session, c, kind);
    }
    if let Some(Aim::Strike(kind)) = view.state.aim {
        outposts_in_blast(view, session, c, kind);
    }
    match view.state.selection {
        Selection::Building(id) if view.state.aim.is_none() => {
            picked_building(view, session, c, id);
        }
        Selection::Unit(id) if picked.len() < 2 => picked_unit(view, session, c, id),
        _ => {}
    }
    if live {
        orders_given(view, session, c, &picked);
        our_units(view, session, c, &picked);
        pointer_aid(view, session, c, &picked);
    }
}

const CHIP: [f32; 2] = [190., 36.];

/// The widest a typed letter runs, as a share of its size.
const TYPED_ADVANCE: f32 = 0.66;

/// Where the roster lies; `None` while we have no units. Its chips close up
/// to stay above the keys.
pub fn roster_rect(session: &Session, layout: &Layout) -> Option<Rect> {
    let ours = || session.world.units().iter().filter(|u| u.owner == PLAYER);
    // One more row for ALL TANKS, once there is more than one.
    let tanks = ours().filter(|u| u.kind == UnitKind::Tank).count();
    let count = ours().count() + usize::from(tanks > 1);
    let room = layout.keys.y - layout.lever.y - 6.;
    let pitch = (room / count.max(1) as f32).min(CHIP[1] + 2.).floor();
    (count > 0).then(|| {
        Rect::new(
            layout.lever.x - CHIP[0] - 8.,
            layout.lever.y,
            CHIP[0],
            count as f32 * pitch,
        )
    })
}

/// What a unit is doing, short enough for its chip.
fn status_words(world: &World, unit: &Unit, status: UnitStatus) -> &'static str {
    if unit.chasing.is_some() && status != UnitStatus::Firing {
        return "chasing";
    }
    match status {
        UnitStatus::Moving => "on the move",
        UnitStatus::Spearheading(_) => "spearheading",
        UnitStatus::Guarding => "guarding the front",
        UnitStatus::Firing => "firing",
        UnitStatus::Patrolling => "patrolling",
        UnitStatus::Repairing => "repairing",
        UnitStatus::Holding if unit.kind == UnitKind::Warship => "waiting: no target",
        UnitStatus::Holding => {
            let [x, y] = unit.position;
            let cell = y as u32 * world.map().width + x as u32;
            if world.owner()[cell as usize] == unit.owner {
                "on guard, no enemy"
            } else {
                "idle, no enemy"
            }
        }
    }
}

/// A tank or a warship in profile, for the roster.
fn profile(c: &mut Canvas, kind: UnitKind, at: [f32; 2], color: [u8; 4]) {
    let [x, y] = at;
    match kind {
        UnitKind::Tank => {
            c.fill(Rect::new(x - 11., y + 1., 22., 6.), color);
            c.fill(Rect::new(x - 5., y - 5., 10., 6.), color);
            c.line([x + 4., y - 3.], [x + 14., y - 3.], 2., color);
        }
        UnitKind::Warship => {
            c.poly(
                &[
                    [x - 13., y],
                    [x + 14., y],
                    [x + 9., y + 7.],
                    [x - 9., y + 7.],
                ],
                color,
            );
            c.fill(Rect::new(x - 5., y - 5., 8., 5.), color);
            c.line([x, y - 10.], [x, y - 5.], 1.8, color);
        }
    }
}

/// Every unit of ours, what it is doing and how it fares; a click jumps to it.
pub fn roster(view: &View, session: &Session, layout: &Layout, c: &mut Canvas) {
    let Some(r) = roster_rect(session, layout) else {
        return;
    };
    let world = &session.world;
    let held = view.state.hand.picked(world, view.state.selection);
    let ours: Vec<&Unit> = view
        .state
        .hand
        .roster()
        .into_iter()
        .filter_map(|id| world.unit(id))
        .collect();
    let tanks = view.state.hand.tanks();
    let all = usize::from(tanks.len() > 1);
    let pitch = r.h / (ours.len() + all) as f32;
    // Too many for two lines each: one line, and the bar under it.
    let tight = pitch < CHIP[1];
    let tall = (pitch - 2.).max(12.);
    if all == 1 {
        let chip = Rect::new(r.x, r.y, CHIP[0], tall);
        let whole = tanks.iter().all(|id| held.contains(id));
        c.paper(chip, Sheet::Manila, Edge::Cut, 90);
        if c.place(
            chip,
            Action::AllTanks,
            Some("Pick up every tank. Right click then sends them together.".into()),
            None,
        ) {
            c.fill(chip, [255, 250, 225, 70]);
        }
        if whole {
            c.frame(chip, 2.5, rgba(RED, 255));
        }
        c.stencil(
            "ALL TANKS  [E]",
            [chip.x + CHIP[0] * 0.5, chip.y + (tall - 17.).max(0.) * 0.5],
            (tall - 5.).min(14.),
            rgba(INK, 255),
            Align::Centre,
        );
    }
    for (i, unit) in ours.into_iter().enumerate() {
        let Some(report) = world.unit_report(unit.id) else {
            continue;
        };
        let chip = Rect::new(r.x, r.y + (i + all) as f32 * pitch, CHIP[0], tall);
        c.paper(chip, Sheet::Manila, Edge::Cut, 91 + i as u32 % 3);
        let over = c.place(
            chip,
            Action::GotoUnit(unit.id),
            Some(format!("{} Shift click adds it.", report.text)),
            None,
        );
        if over {
            c.fill(chip, [255, 250, 225, 70]);
        }
        if held.contains(&unit.id) {
            c.frame(chip, 2.5, rgba(RED, 255));
        }
        if !tight {
            profile(
                c,
                unit.kind,
                [chip.x + 20., chip.y + 15.],
                rgba(ink(PLAYER), 255),
            );
        }
        let title = view.state.hand.name(unit);
        let size = (tall - 5.).min(13.);
        let left = if tight { 6. } else { 40. };
        c.stencil(
            &title,
            [chip.x + left, chip.y + 1.],
            size,
            rgba(INK, 255),
            Align::Left,
        );
        let at = if tight {
            [chip.x + 58., chip.y + 2.]
        } else {
            [chip.x + 40., chip.y + 17.]
        };
        let words = status_words(world, unit, report.status);
        // Never past the edge of the chip.
        let fits = (chip.x + chip.w - 5. - at[0]) / (words.len() as f32 * TYPED_ADVANCE);
        let idle = report.status == UnitStatus::Holding;
        c.typed(
            words,
            at,
            fits.min(11.).min(size),
            if idle { [140, 90, 20] } else { INK },
        );
        let bar = Rect::new(chip.x + 6., chip.y + tall - 4., CHIP[0] - 12., 2.5);
        c.fill(bar, rgba(INK, 90));
        let health = (report.health / salient_sim::balance::UNIT_HEALTH).clamp(0., 1.);
        c.fill(
            Rect::new(bar.x, bar.y, bar.w * health, bar.h),
            rgba(if health > 0.4 { GREEN } else { RED }, 255),
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_count_never_lies_over_a_sign() {
        for gap in [10., 40., 70., 140.] {
            let feet = [[500., 400.], [500. + gap, 405.]];
            let signs = feet.map(|p| sign_at(p, 11.));
            let r = count_place(&feet, [32., 15.], 11., &signs).expect("somewhere is clear");
            assert!(signs.iter().all(|s| !s.overlaps(&r)), "{gap}");
        }
    }

    #[test]
    fn several_badges_stand_close_and_clear() {
        let badge = |x: f32, y: f32| {
            let signs = vec![sign_at([x, y], 11.), sign_at([x + 30., y], 11.)];
            Badge {
                kind: BuildingKind::Factory,
                words: "3".into(),
                wide: 120.,
                around: union(signs[0], signs[1]),
                signs,
            }
        };
        let badges = vec![badge(600., 400.), badge(640., 430.)];
        let signs: Vec<Rect> = badges.iter().flat_map(|b| b.signs.clone()).collect();
        let placed = stack(badges, &signs, [1360., 800.], &mut Vec::new());
        assert_eq!(placed.len(), 2);
        assert!(!placed[0].r.overlaps(&placed[1].r));
        for p in &placed {
            assert!(signs.iter().all(|s| !s.overlaps(&p.r)));
            let [from, to] = p.thread;
            assert!((from[0] - to[0]).hypot(from[1] - to[1]) < 90.);
        }
    }
}
