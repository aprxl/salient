//! Aids drawn over the ground itself: which buildings stand together and where
//! the next one would, what a tank or warship reaches and what an order would
//! do, and the roster of our units.

use super::{
    Action, Aim, View,
    canvas::{Align, Canvas, Pane, Rect, rgba, wrap},
    hud::{self, Layout, ink},
    kit::materials::{Edge, GREEN, INK, PAPER, RED, Sheet},
    labels::{ground_point, ring},
};
use crate::game::{PLAYER, Session, adapter, adapter::Selection, ground};
use salient_sim::{
    BuildingKind, Command, Phase, Unit, UnitKind, UnitStatus, World, balance::CLUSTER_RADIUS, check,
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
            Some(sign_at(p))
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
            Some(sign_at(p))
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

/// The room a building's sign takes, standing on screen point `p`.
fn sign_at(p: [f32; 2]) -> Rect {
    Rect::new(p[0] - 22., p[1] - 52., 44., 62.)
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
fn count_place(feet: &[[f32; 2]], [w, h]: [f32; 2], clear_of: &[Rect]) -> Option<Rect> {
    let n = feet.len() as f32;
    let x = feet.iter().map(|p| p[0]).sum::<f32>() / n;
    let y = feet.iter().map(|p| p[1]).sum::<f32>() / n;
    let around = feet.iter().map(|&p| sign_at(p)).reduce(union)?;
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
    for g in ground::groups(world) {
        if g.owner != PLAYER || (far && !g.complete) {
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
                    sign_at(p)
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
        if let Some(r) = count_place(&feet, size, &clear_of) {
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

/// What sending unit `id` to `cell` would do: the colour and the words, and
/// whether it can be done at all.
fn order_words(session: &Session, id: u32, cell: u32) -> ([u8; 3], String) {
    let world = &session.world;
    let command = Command::MoveUnit { id, cell };
    if let Err(e) = check(world, PLAYER, &command) {
        return (RED, e.to_string());
    }
    let Some(unit) = world.unit(id) else {
        return (RED, "There is no such unit.".into());
    };
    let name = |n| world.nation(n).map_or("?", |n| n.name);
    if unit.kind == UnitKind::Warship {
        return (GREEN, "Station here and fire on enemies in reach.".into());
    }
    if let Some(them) = world.would_start_war(PLAYER, id, cell) {
        return (
            RED,
            format!("Attack: this starts a war with {}.", name(them)),
        );
    }
    match world.owner()[cell as usize] {
        PLAYER => (GREEN, "Guard here: our ground near it holds harder.".into()),
        0 => (INK, "Move here.".into()),
        them if world.allied(PLAYER, them) => (INK, format!("Visit our ally {}.", name(them))),
        them => (
            RED,
            format!("Spearhead into {}: their ground falls faster.", name(them)),
        ),
    }
}

/// Whether a click on `cell` orders this unit there rather than picking out
/// what stands on it.
pub fn orders(world: &World, unit: &Unit, cell: u32) -> bool {
    let water = world.map().terrain[cell as usize].is_water();
    unit.owner == PLAYER
        && water == (unit.kind == UnitKind::Warship)
        && world.building_at(cell).is_none_or(|b| b.owner != PLAYER)
}

fn radius_of(world: &World, id: u32) -> f32 {
    world.unit_report(id).map_or(0., |r| r.radius)
}

/// The reach of the unit picked out, where it is bound, and what a click would
/// send it to do.
fn picked_unit(view: &View, session: &Session, c: &mut Canvas, id: u32) {
    let world = &session.world;
    let Some(unit) = world.unit(id) else {
        return;
    };
    let radius = radius_of(world, id);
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
    if let Some(to) = world.unit_report(id).and_then(|r| r.destination) {
        ring(view, session, c, to, 2.5, rgba(PAPER, 255));
        ring(view, session, c, to, radius, rgba(PAPER, 120));
    }
    let aiming = view.state.aim == Some(Aim::March(id));
    if view.state.menu || view.state.confirm.is_some() || (view.state.aim.is_some() && !aiming) {
        return;
    }
    let Some(cell) = pointed(view, session, c) else {
        return;
    };
    // Over a name plate the click opens a file instead.
    let over_plate = c
        .pointer
        .is_some_and(|p| Canvas::hit_at(&c.hits, p).is_some());
    if over_plate || (!aiming && !orders(world, unit, cell)) {
        return;
    }
    let at = centre(world, cell);
    let (color, words) = order_words(session, id, cell);
    let can = check(world, PLAYER, &Command::MoveUnit { id, cell }).is_ok();
    if can {
        strap(view, session, c, unit.position, at, rgba(PAPER, 200));
        ring(view, session, c, at, radius, rgba(color, 210));
    }
    ring(view, session, c, at, 2.5, rgba(color, 255));
    tag(view, session, c, &[(words, color)]);
}

/// The aids for whatever is in hand or picked out.
pub fn draw(view: &View, session: &Session, c: &mut Canvas) {
    if let Some(Aim::Build(kind)) = view.state.aim {
        placing(view, session, c, kind);
        return;
    }
    if view.state.replay.is_none() && session.world.phase() == Phase::Running {
        badges(view, session, c);
    }
    match view.state.selection {
        Selection::Building(id) if view.state.aim.is_none() => {
            picked_building(view, session, c, id);
        }
        Selection::Unit(id) => picked_unit(view, session, c, id),
        _ => {}
    }
}

const CHIP: [f32; 2] = [190., 36.];

/// The widest a typed letter runs, as a share of its size.
const TYPED_ADVANCE: f32 = 0.66;

/// Where the roster lies; `None` while we have no units. Its chips close up
/// to stay above the keys.
pub fn roster_rect(session: &Session, layout: &Layout) -> Option<Rect> {
    let count = session
        .world
        .units()
        .iter()
        .filter(|u| u.owner == PLAYER)
        .count();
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
    let mut counts = [0; 2];
    let ours: Vec<&Unit> = world.units().iter().filter(|u| u.owner == PLAYER).collect();
    let pitch = r.h / ours.len() as f32;
    // Too many for two lines each: one line, and the bar under it.
    let tight = pitch < CHIP[1];
    let tall = (pitch - 2.).max(12.);
    for (i, unit) in ours.into_iter().enumerate() {
        let Some(report) = world.unit_report(unit.id) else {
            continue;
        };
        let chip = Rect::new(r.x, r.y + i as f32 * pitch, CHIP[0], tall);
        let (slot, name) = match unit.kind {
            UnitKind::Tank => (0, "TANK"),
            UnitKind::Warship => (1, "SHIP"),
        };
        counts[slot] += 1;
        c.paper(chip, Sheet::Manila, Edge::Cut, 91 + i as u32 % 3);
        let over = c.place(
            chip,
            Action::GotoUnit(unit.id),
            Some(report.text.to_string()),
            None,
        );
        if over {
            c.fill(chip, [255, 250, 225, 70]);
        }
        if view.state.selection == Selection::Unit(unit.id) {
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
        let title = format!("{name} {}", counts[slot]);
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
            let signs = feet.map(sign_at);
            let r = count_place(&feet, [32., 15.], &signs).expect("somewhere is clear");
            assert!(signs.iter().all(|s| !s.overlaps(&r)), "{gap}");
        }
    }

    #[test]
    fn several_badges_stand_close_and_clear() {
        let badge = |x: f32, y: f32| {
            let signs = vec![sign_at([x, y]), sign_at([x + 30., y])];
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
