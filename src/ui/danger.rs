//! Danger, impossible to miss: warning boards where we are being invaded,
//! targets where strikes will fall, the missiles themselves, and signs at the
//! screen's edge for whatever is out of sight.

use super::{
    Action, View,
    canvas::{Align, Canvas, Pane, Rect, rgba},
    fonts::{self, Face},
    hud::{Layout, ink, swatch},
    kit::materials::{INK, PAPER},
    labels::ground_point,
};
use crate::{
    game::{
        Session,
        danger::{Incoming, Invasion, Pressed},
    },
    render::{Heightfield, flight_point},
};
use salient_sim::{NationId, Phase, StrikeKind, balance::TICKS_PER_SECOND};

const YELLOW: [u8; 3] = [255, 204, 36];
const ALARM: [u8; 3] = [214, 36, 24];
const DEEP: [u8; 3] = [146, 22, 16];
const DARK: [u8; 3] = [22, 14, 10];

/// An invasion board and an incoming card, in interface units.
pub const BOARD: [f32; 2] = [164., 56.];
const CARD: [f32; 2] = [152., 44.];
const EDGE: [f32; 2] = [156., 40.];
/// Height of the small flag a settled invasion flies.
const FLAG: f32 = 22.;
/// How far from its target a course is still drawn.
const RUN_IN: f32 = 260.;
/// Room outside an edge sign for the point on it.
const OUT: f32 = 37.;
/// Seconds a new board takes to slam down.
const SLAM: f32 = 0.35;
/// The smallest a target is drawn, however far off the view is.
const LEAST: f32 = 17.;

/// Finds room for signs, clear of the fixed panels and of one another.
pub struct Placer {
    size: [f32; 2],
    taken: Vec<Rect>,
}

impl Placer {
    pub fn new(size: [f32; 2], panels: &[Rect]) -> Self {
        Self {
            size,
            // A veil over everything is no panel to steer round.
            taken: panels
                .iter()
                .filter(|p| p.w < size[0] - 1. || p.h < size[1] - 1.)
                .copied()
                .collect(),
        }
    }

    pub fn taken(&self) -> &[Rect] {
        &self.taken
    }

    pub fn claim(&mut self, r: Rect) {
        self.taken.push(r);
    }

    /// Whether a screen point is `margin` inside the screen and `clear` of
    /// the first `among` places taken.
    pub fn shows(&self, p: [f32; 2], margin: f32, clear: f32, among: usize) -> bool {
        p[0] > margin
            && p[1] > margin
            && p[0] < self.size[0] - margin
            && p[1] < self.size[1] - margin
            && !self.taken[..among]
                .iter()
                .any(|r| r.inset(-clear).contains(p))
    }

    fn crowding(&self, r: Rect) -> f32 {
        let outside = r.w * r.h - overlap(r, Rect::new(0., 0., self.size[0], self.size[1]));
        outside * 4. + self.taken.iter().map(|&t| overlap(r, t)).sum::<f32>()
    }

    /// Put a `w` by `h` sign `reach` or more from `anchor`, towards `away` if
    /// there is room there, otherwise swung round it.
    pub fn place(&mut self, anchor: [f32; 2], away: [f32; 2], reach: f32, size: [f32; 2]) -> Rect {
        let [w, h] = size;
        let mut best: Option<(f32, Rect)> = None;
        'search: for extra in [0., 46., 104., 180.] {
            for turn in [
                0.0f32,
                0.7,
                -0.7,
                1.4,
                -1.4,
                2.2,
                -2.2,
                std::f32::consts::PI,
            ] {
                let (sin, cos) = turn.sin_cos();
                let d = [away[0] * cos - away[1] * sin, away[0] * sin + away[1] * cos];
                let far = reach + extra + d[0].abs() * w * 0.5 + d[1].abs() * h * 0.5;
                let r = Rect::new(
                    anchor[0] + d[0] * far - w * 0.5,
                    anchor[1] + d[1] * far - h * 0.5,
                    w,
                    h,
                );
                let cost = self.crowding(r);
                if best.is_none_or(|b| cost < b.0 - 1.) {
                    best = Some((cost, r));
                }
                if cost < 1. {
                    break 'search;
                }
            }
        }
        let r = best.expect("tried somewhere").1;
        self.claim(r);
        r
    }

    /// A sign against the screen's edge in the direction `dir`, slid along the
    /// edge until it is clear.
    pub fn edge(&mut self, dir: [f32; 2], size: [f32; 2]) -> Rect {
        let [w, h] = size;
        // Room is left outside the sign for its point.
        let inset = [w * 0.5 + OUT, h * 0.5 + OUT];
        let at = edge_point(self.size, inset, dir);
        let sideways = (at[0] - self.size[0] * 0.5).abs() / (self.size[0] * 0.5 - inset[0])
            > (at[1] - self.size[1] * 0.5).abs() / (self.size[1] * 0.5 - inset[1]);
        let mut best: Option<(f32, Rect)> = None;
        // Along the edge first; a row further in if the edge is all taken.
        'search: for row in 0..4 {
            let depth = row as f32 * (h + 8.);
            for step in 0..80 {
                let k = (step + 1) / 2;
                let shift = k as f32 * if step % 2 == 0 { 1. } else { -1. };
                let (dx, dy) = if sideways {
                    (-dir[0].signum() * depth, shift * (h + 6.))
                } else {
                    (shift * (w * 0.5), -dir[1].signum() * depth)
                };
                let x = (at[0] + dx).clamp(inset[0], self.size[0] - inset[0]);
                let y = (at[1] + dy).clamp(inset[1], self.size[1] - inset[1]);
                let r = Rect::new(x - w * 0.5, y - h * 0.5, w, h);
                let cost = self.crowding(r);
                if best.is_none_or(|b| cost < b.0 - 1.) {
                    best = Some((cost, r));
                }
                if cost < 1. {
                    break 'search;
                }
            }
        }
        let r = best.expect("tried somewhere").1;

        self.claim(r);
        r
    }
}

fn overlap(a: Rect, b: Rect) -> f32 {
    let w = (a.x + a.w).min(b.x + b.w) - a.x.max(b.x);
    let h = (a.y + a.h).min(b.y + b.h) - a.y.max(b.y);
    w.max(0.) * h.max(0.)
}

/// Where a ray from the middle of the screen towards `dir` meets the frame
/// `inset` inside its edges.
pub fn edge_point(size: [f32; 2], inset: [f32; 2], dir: [f32; 2]) -> [f32; 2] {
    let half = [size[0] * 0.5 - inset[0], size[1] * 0.5 - inset[1]];
    let t = (half[0] / dir[0].abs().max(1e-4)).min(half[1] / dir[1].abs().max(1e-4));
    [size[0] * 0.5 + dir[0] * t, size[1] * 0.5 + dir[1] * t]
}

fn unit(v: [f32; 2]) -> [f32; 2] {
    let n = v[0].hypot(v[1]);
    if n < 1e-4 {
        [0., -1.]
    } else {
        [v[0] / n, v[1] / n]
    }
}

/// What the drawing of danger needs at every turn.
struct Scene<'a> {
    view: &'a View<'a>,
    session: &'a Session,
    heights: &'a Heightfield,
    /// The tick, with the part of it already gone.
    now: f32,
    /// Orders are not being given with the pointer, so signs may take clicks.
    clickable: bool,
    /// How many of the places taken are fixed panels.
    panels: usize,
}

impl Scene<'_> {
    fn point(&self, c: &Canvas, at: [f32; 2], lift: f32) -> Option<[f32; 2]> {
        ground_point(self.view, self.session, c.scale, at, lift)
    }

    fn name(&self, nation: NationId) -> String {
        self.session
            .world
            .nation(nation)
            .map_or("?", |n| n.name)
            .to_uppercase()
    }

    fn cell(&self, at: [f32; 2]) -> u32 {
        let map = self.session.world.map();
        let x = (at[0].max(0.) as u32).min(map.width - 1);
        let y = (at[1].max(0.) as u32).min(map.height - 1);
        y * map.width + x
    }

    fn goes_to(&self, c: &mut Canvas, r: Rect, at: [f32; 2]) {
        if self.clickable {
            c.hit(r, Action::GotoCell(self.cell(at)));
        }
    }

    /// Which way on screen an out of sight place lies.
    fn bearing(&self, at: [f32; 2]) -> [f32; 2] {
        let Some((camera, _)) = self.view.map else {
            return [0., -1.];
        };
        let map = self.session.world.map();
        let focus = camera.focus();
        unit([
            at[0] - focus[0] - map.width as f32 * 0.5,
            at[1] - focus[1] - map.height as f32 * 0.5,
        ])
    }

    /// The screen direction of a map direction, taken at `at`.
    fn heading(&self, c: &Canvas, at: [f32; 2], dir: [f32; 2]) -> [f32; 2] {
        let ahead = [at[0] + dir[0] * 4., at[1] + dir[1] * 4.];
        match (self.point(c, at, 0.5), self.point(c, ahead, 0.5)) {
            (Some(a), Some(b)) => unit([b[0] - a[0], b[1] - a[1]]),
            _ => dir,
        }
    }
}

/// Draw it all. Whatever panels have been laid are steered round.
pub fn draw(view: &View, session: &Session, c: &mut Canvas) {
    let Some((_, heights)) = view.map else {
        return;
    };
    if session.world.phase() == Phase::Spawning {
        return;
    }
    // Every panel and button laid, and the fixed furniture besides.
    let l = Layout::new(c.size, session.world.nations().len());
    let mut panels = vec![l.ledger, l.board, l.tape, l.tray, l.chart, l.keys, l.lever];
    panels.extend(c.blockers.iter().copied());
    panels.extend(c.hits.iter().map(|h| h.rect));
    let mut placer = Placer::new(c.size, &panels);
    let scene = Scene {
        view,
        session,
        heights,
        now: session.world.tick() as f32 + session.clock.fraction(),
        clickable: view.state.aim.is_none()
            && !matches!(
                view.state.selection,
                crate::game::adapter::Selection::Unit(_)
            ),
        panels: placer.taken().len(),
    };
    // In steps, and likewise everything below that need not move smoothly: a
    // pane that says what it said last frame costs nothing to show again.
    let pulse = 0.5 + 0.5 * ((view.state.time * 6.).floor()).sin();
    let danger = &session.danger;
    c.on(Pane::Danger, |c| {
        for invasion in &danger.invasions {
            let loud = invasion.loud(view.state.time);
            front(&scene, c, invasion, loud.then_some(pulse));
        }
        flights(&scene, c);
        // A salvo on one spot is one marked spot, closing for the first.
        let mut marked: Vec<&Incoming> = Vec::new();
        for strike in &danger.incoming {
            let same = |m: &&Incoming| {
                let (dx, dy) = (
                    m.target[0] - strike.target[0],
                    m.target[1] - strike.target[1],
                );
                m.radius >= strike.radius && dx.hypot(dy) < 3.
            };
            if !marked.iter().any(same) {
                target(&scene, c, strike, pulse);
                marked.push(strike);
            }
        }
    });
    c.on(Pane::Darts, |c| heads(&scene, c));
    c.on(Pane::Signs, |c| {
        threatened(&scene, c, &mut Vec::new(), pulse);
        // No sign is laid over a missile, or over where it will fall.
        for spot in in_the_way(&scene, c) {
            placer.claim(spot);
            c.keepout.push(spot);
        }
        boards(&scene, c, &mut placer, pulse);
        cards(&scene, c, &mut placer, pulse);
    });
}

/// The pressed stretch of border: one smooth hazard line with teeth pointing
/// into our land, unlike any ordinary frontier. Once the news is old (`loud`
/// is `None`) it thins to a still red line with a tooth here and there.
fn front(scene: &Scene, c: &mut Canvas, invasion: &Invasion, loud: Option<f32>) {
    let pulse = loud.unwrap_or(0.);
    let lines: Vec<Vec<([f32; 2], Pressed)>> = invasion
        .lines
        .iter()
        .map(|line| {
            line.iter()
                .filter_map(|&p| Some((scene.point(c, p.at, 0.5)?, p)))
                .collect()
        })
        .collect();
    let (under, over) = if loud.is_some() {
        (11. + 3. * pulse, 5.5 + 2.5 * pulse)
    } else {
        (5.5, 2.5)
    };
    let points: Vec<Vec<[f32; 2]>> = lines
        .iter()
        .map(|line| {
            let mut out: Vec<[f32; 2]> = Vec::new();
            // Points closer than the line is wide would only kink it.
            for &(q, _) in line {
                if out
                    .last()
                    .is_none_or(|l| (q[0] - l[0]).hypot(q[1] - l[1]) > under * 0.4)
                {
                    out.push(q);
                }
            }
            out
        })
        .collect();
    for line in &points {
        stroke(c, line, under, rgba(DARK, 235));
    }
    let bright = [255, (150. + 80. * pulse) as u8, 30];
    for line in &points {
        stroke(c, line, over, rgba(ALARM, 255));
        if loud.is_some() {
            for piece in line.chunks(5).step_by(2) {
                stroke(c, piece, over, rgba(bright, 255));
            }
        }
    }
    let size = c.size;
    let apart = if loud.is_some() { 34. } else { 90. };
    for line in &lines {
        let mut run = apart * 0.5;
        for pair in line.windows(2) {
            let ((a, p), (b, _)) = (pair[0], pair[1]);
            run += (b[0] - a[0]).hypot(b[1] - a[1]);
            if run < apart || a[0] < 0. || a[1] < 0. || a[0] > size[0] || a[1] > size[1] {
                continue;
            }
            run = 0.;
            let d = scene.heading(c, p.at, p.inward);
            let reach = if loud.is_some() { 9. + 5. * pulse } else { 6. };
            let tip = [a[0] + d[0] * (reach + 5.), a[1] + d[1] * (reach + 5.)];
            let base = [a[0] + d[0] * 4., a[1] + d[1] * 4.];
            let side = [-d[1] * 6., d[0] * 6.];
            c.poly(
                &[
                    [base[0] + side[0], base[1] + side[1]],
                    tip,
                    [base[0] - side[0], base[1] - side[1]],
                ],
                rgba(YELLOW, 240),
            );
        }
    }
}

/// A closed ring of screen points on the ground, no smaller than `least`.
fn circle(scene: &Scene, c: &Canvas, at: [f32; 2], radius: f32, least: f32) -> Vec<[f32; 2]> {
    let Some(centre) = scene.point(c, at, 0.5) else {
        return Vec::new();
    };
    let wide = scene
        .point(c, [at[0] + radius, at[1]], 0.5)
        .map_or(0., |p| (p[0] - centre[0]).abs());
    // Only as round as its size needs: there can be dozens at once.
    let sides = ((wide.max(least) * 0.6) as u32).clamp(22, 36);
    let angle = |i: u32| i as f32 / sides as f32 * std::f32::consts::TAU;
    (0..sides)
        .filter_map(|i| {
            let (sin, cos) = angle(i).sin_cos();
            if wide < least {
                Some([centre[0] + cos * least, centre[1] + sin * least * 0.85])
            } else {
                scene.point(c, [at[0] + cos * radius, at[1] + sin * radius], 0.5)
            }
        })
        .collect()
}

/// The two sides of a line of `width` along `points`, mitred at the joints.
fn sides(points: &[[f32; 2]], width: f32, closed: bool) -> [Vec<[f32; 2]>; 2] {
    let n = points.len();
    let mut out = [Vec::with_capacity(n + 1), Vec::with_capacity(n + 1)];
    for i in 0..n {
        let before = if closed || i > 0 {
            points[(i + n - 1) % n]
        } else {
            points[i]
        };
        let after = if closed || i + 1 < n {
            points[(i + 1) % n]
        } else {
            points[i]
        };
        let at = points[i];
        let a = unit([at[0] - before[0], at[1] - before[1]]);
        let b = unit([after[0] - at[0], after[1] - at[1]]);
        let d = unit([a[0] + b[0], a[1] + b[1]]);
        let half = width * 0.5;
        let normal = [-d[1] * half, d[0] * half];
        out[0].push([at[0] + normal[0], at[1] + normal[1]]);
        out[1].push([at[0] - normal[0], at[1] - normal[1]]);
    }
    out
}

/// A whole line as one shape. There are many of these in the air at once, and
/// a shape per segment costs the compositor milliseconds.
fn stroke(c: &mut Canvas, points: &[[f32; 2]], width: f32, color: [u8; 4]) {
    if points.len() < 2 {
        return;
    }
    let [mut outline, back] = sides(points, width, false);
    outline.extend(back.into_iter().rev());
    c.poly(&outline, color);
}

/// A closed line as one shape: out round one side and back round the other.
fn ring(c: &mut Canvas, points: &[[f32; 2]], width: f32, color: [u8; 4]) {
    if points.len() < 3 {
        return;
    }
    let [mut outline, mut back] = sides(points, width, true);
    outline.push(outline[0]);
    back.push(back[0]);
    outline.extend(back.into_iter().rev());
    c.poly(&outline, color);
}

/// A strike that will hit none of our works, and so is only marked.
fn quiet(strike: &Incoming) -> bool {
    strike.kind == StrikeKind::Missile && strike.threatened.is_empty()
}

/// The ground a strike will take, filled and pulsing, with a ring closing in
/// on it as the time runs out.
fn target(scene: &Scene, c: &mut Canvas, strike: &Incoming, pulse: f32) {
    let warhead = strike.kind == StrikeKind::Mirv && !strike.carrier;
    let least = if warhead { LEAST * 0.6 } else { LEAST };
    let area = circle(scene, c, strike.target, strike.radius, least);
    let Some(centre) = scene.point(c, strike.target, 0.5) else {
        return;
    };
    if area.len() < 3 {
        return;
    }
    if quiet(strike) {
        // Nothing of ours is under it: say where, and no more.
        ring(c, &area, 3., rgba(DARK, 150));
        ring(c, &area, 1.5, rgba(YELLOW, 190));
        return;
    }
    let fill = rgba(ALARM, (55. + 55. * pulse) as u8);
    c.poly(&area, fill);
    ring(c, &area, if warhead { 4. } else { 7. }, rgba(DARK, 220));
    ring(c, &area, if warhead { 2. } else { 3.5 }, rgba(YELLOW, 255));
    if warhead {
        return;
    }
    // By whole ticks, for the same reason as the pulse.
    let tick = scene.now.floor() - strike.launched as f32;
    let flown = (tick / (strike.arrives - strike.launched).max(1) as f32).clamp(0., 1.);
    let left = 1. - (flown * 8.).floor() / 8.;
    let closing: Vec<[f32; 2]> = area
        .iter()
        .map(|p| {
            let k = 1. + 1.5 * left;
            [
                centre[0] + (p[0] - centre[0]) * k,
                centre[1] + (p[1] - centre[1]) * k,
            ]
        })
        .collect();
    ring(c, &closing, 5., rgba(DARK, 170));
    ring(c, &closing, 2.5, rgba(PAPER, 255));
    for [dx, dy] in [[1., 0.], [-1., 0.], [0., 1.], [0., -1.]] {
        let a = [centre[0] + dx * 4., centre[1] + dy * 4.];
        let b = [centre[0] + dx * 13., centre[1] + dy * 13.];
        c.line(a, b, 5., rgba(DARK, 230));
        c.line(a, b, 2., rgba(PAPER, 255));
    }
}

/// Every strike in the air that has a course to show, and whether it is meant
/// for us.
struct Flight {
    from: [f32; 2],
    to: [f32; 2],
    by: NationId,
    kind: StrikeKind,
    at: f32,
    ours_to_fear: bool,
}

fn each_flight(scene: &Scene) -> Vec<Flight> {
    let world = &scene.session.world;
    let incoming = &scene.session.danger.incoming;
    let all = world
        .strikes()
        .iter()
        // Warheads fall under the renderer's own eye.
        .filter(|s| s.kind != StrikeKind::Mirv || s.radius == 0)
        .map(|s| Flight {
            from: s.origin,
            to: s.target,
            by: s.owner,
            kind: s.kind,
            // Thirds of a tick: thirty steps a second, not sixty.
            at: (((scene.now * 3.).floor() / 3. - s.launched as f32)
                / s.arrives.saturating_sub(s.launched).max(1) as f32)
                .clamp(0., 1.),
            ours_to_fear: incoming.iter().any(|i| i.id == s.id),
        });
    // Missiles flying as one, from the same yard to the same spot, are drawn
    // as one.
    let near = |a: [f32; 2], b: [f32; 2], by: f32| (a[0] - b[0]).hypot(a[1] - b[1]) < by;
    let mut found: Vec<Flight> = Vec::new();
    for f in all {
        let twin = found.iter().any(|g| {
            g.ours_to_fear == f.ours_to_fear
                && g.kind == f.kind
                && (g.at - f.at).abs() < 0.06
                && near(g.from, f.from, 12.)
                && near(g.to, f.to, 3.)
        });
        if !twin {
            found.push(f);
        }
    }
    found
}

/// Where a flight is, `t` of the way, in screen units.
fn along(scene: &Scene, c: &Canvas, f: &Flight, t: f32) -> Option<[f32; 2]> {
    let (camera, _) = scene.view.map?;
    let world = flight_point(scene.heights, f.from, f.to, f.kind == StrikeKind::Mirv, t);
    camera
        .project(world)
        .map(|[x, y]| [x / c.scale, y / c.scale])
}

/// The last stretch of each course that ends on us: a short trail behind the
/// missile, and dashes on to the target once it is near. The rest of a long
/// flight says nothing the dart does not.
fn flights(scene: &Scene, c: &mut Canvas) {
    for f in each_flight(scene).into_iter().filter(|f| f.ours_to_fear) {
        const PIECES: u32 = 20;
        let share = (f.at * 10.).floor() / 10.;
        let Some(end) = along(scene, c, &f, 1.) else {
            continue;
        };
        let near = |p: &[f32; 2]| (p[0] - end[0]).hypot(p[1] - end[1]) < RUN_IN;
        let part = |from: f32, to: f32| -> Vec<[f32; 2]> {
            (0..=PIECES)
                .filter_map(|i| along(scene, c, &f, from + (to - from) * i as f32 / PIECES as f32))
                .collect()
        };
        let trail = part((share - 0.12).max(0.), share);
        let ahead: Vec<_> = part(share, 1.).into_iter().filter(near).collect();
        stroke(c, &trail, 6., rgba(DARK, 200));
        stroke(c, &trail, 3., rgba([255, 150, 30], 255));
        for pair in ahead.windows(2).step_by(2) {
            c.line(pair[0], pair[1], 4., rgba(DARK, 180));
            c.line(pair[0], pair[1], 2., rgba(PAPER, 255));
        }
    }
}

/// The missiles themselves, never smaller than can be followed.
fn heads(scene: &Scene, c: &mut Canvas) {
    let mut flights = each_flight(scene);
    flights.retain(|f| f.ours_to_fear);
    for f in flights {
        let (Some(at), Some(next)) = (
            along(scene, c, &f, f.at),
            along(scene, c, &f, (f.at + 0.02).min(1.)),
        ) else {
            continue;
        };
        let d = unit([next[0] - at[0], next[1] - at[1]]);
        let long = if f.kind == StrikeKind::Missile {
            26.
        } else {
            36.
        };
        dart(c, at, d, long, ink(f.by));
    }
}

fn dart(c: &mut Canvas, at: [f32; 2], d: [f32; 2], long: f32, team: [u8; 3]) {
    let n = [-d[1], d[0]];
    let p = |along: f32, side: f32| {
        [
            at[0] + (d[0] * along + n[0] * side) * long,
            at[1] + (d[1] * along + n[1] * side) * long,
        ]
    };
    c.disc(at, long * 0.72, rgba(DARK, 90));
    c.poly(
        &[p(-0.45, 0.14), p(-1.05, 0.), p(-0.45, -0.14)],
        rgba([255, 170, 40], 255),
    );
    let body = [
        p(0.55, 0.),
        p(0.2, 0.17),
        p(-0.45, 0.17),
        p(-0.45, -0.17),
        p(0.2, -0.17),
    ];
    let fins = [
        [p(-0.12, 0.14), p(-0.5, 0.42), p(-0.45, 0.14)],
        [p(-0.12, -0.14), p(-0.45, -0.14), p(-0.5, -0.42)],
    ];
    for fin in &fins {
        ring(c, fin, 5., rgba(DARK, 240));
        c.poly(fin, rgba(team, 255));
    }
    ring(c, &body, 5., rgba(DARK, 240));
    c.poly(&body, rgba(PAPER, 255));
    c.poly(
        &[p(0.55, 0.), p(0.2, 0.17), p(0.2, -0.17)],
        rgba(ALARM, 255),
    );
}

/// What no sign may hide: the missiles coming at us and their targets.
fn in_the_way(scene: &Scene, c: &Canvas) -> Vec<Rect> {
    let square = |p: [f32; 2], half: f32| Rect::new(p[0] - half, p[1] - half, half * 2., half * 2.);
    let heads = each_flight(scene)
        .into_iter()
        .filter(|f| f.ours_to_fear)
        .filter_map(|f| along(scene, c, &f, f.at))
        .map(|p| square(p, 26.));
    let targets = scene
        .session
        .danger
        .incoming
        .iter()
        .filter(|s| s.kind != StrikeKind::Mirv || s.carrier)
        .filter_map(|s| {
            let at = scene.point(c, s.target, 0.5)?;
            let edge = scene.point(c, [s.target[0] + s.radius, s.target[1]], 0.5)?;
            Some(square(at, (edge[0] - at[0]).abs().clamp(22., 60.)))
        });
    heads.chain(targets).collect()
}

/// A warning triangle over each of our buildings in the way.
fn threatened(scene: &Scene, c: &mut Canvas, marked: &mut Vec<[f32; 2]>, pulse: f32) {
    // A carpet's circles say it already; a triangle on each work does not.
    let ours = scene.session.danger.incoming.iter();
    let ours = ours.filter(|s| s.kind != StrikeKind::Mirv || s.carrier);
    for &at in ours.flat_map(|s| &s.threatened) {
        let Some(p) = scene.point(c, at, 0.5) else {
            continue;
        };
        // Far off, one triangle stands for a huddle of works.
        if marked
            .iter()
            .any(|m| (m[0] - p[0]).abs() < 48. && (m[1] - p[1]).abs() < 40.)
        {
            continue;
        }
        marked.push(p);
        let y = p[1] - 30. - 3. * pulse;
        let tri = [[p[0], y - 11.], [p[0] + 11., y + 8.], [p[0] - 11., y + 8.]];
        ring(c, &tri, 5., rgba(DARK, 240));
        c.poly(&tri, rgba(YELLOW, 255));
        c.fill(Rect::new(p[0] - 1.5, y - 4., 3., 7.), rgba(DARK, 255));
        c.fill(Rect::new(p[0] - 1.5, y + 4.5, 3., 2.5), rgba(DARK, 255));
    }
}

/// An enamel board in a barrier's yellow and black.
fn enamel(c: &mut Canvas, r: Rect, rim: f32, pulse: f32) {
    c.fill(Rect::new(r.x + 4., r.y + 5., r.w, r.h), [12, 6, 2, 130]);
    c.fill(r.inset(-2.), rgba(DARK, 255));
    let yellow = rgba([255, (188. + 50. * pulse) as u8, 36], 255);
    c.fill(r, yellow);
    // Slanted bars round the rim.
    let step = rim * 2.4;
    let mut x = r.x;
    while x < r.x + r.w {
        let w = step * 0.5;
        for (y, lean) in [(r.y, rim), (r.y + r.h - rim, rim)] {
            let clip = |v: f32| v.min(r.x + r.w);
            c.poly(
                &[
                    [clip(x + lean), y],
                    [clip(x + lean + w), y],
                    [clip(x + w), y + rim],
                    [clip(x), y + rim],
                ],
                rgba(DARK, 255),
            );
        }
        x += step;
    }
    let mut y = r.y + rim;
    while y + step * 0.5 < r.y + r.h {
        for x in [r.x, r.x + r.w - rim] {
            c.fill(Rect::new(x, y, rim, step * 0.5), rgba(DARK, 255));
        }
        y += step;
    }
    let face = r.inset(rim);
    let red: [u8; 3] = std::array::from_fn(|k| {
        (f32::from(DEEP[k]) + (f32::from(ALARM[k]) - f32::from(DEEP[k])) * pulse) as u8
    });
    c.fill(face, rgba(red, 255));
    c.frame(face.inset(1.5), 1., rgba(PAPER, 190));
}

/// Lettering shrunk, if need be, to fit `room`.
fn fitted(c: &mut Canvas, text: &str, at: [f32; 2], size: f32, room: f32, align: Align) {
    let wide = fonts::width(text, Face::Stencil, size);
    let size = size * (room / wide.max(1.)).min(1.);
    c.stencil(text, at, size, rgba(PAPER, 255), align);
}

/// The heavy arrow that crosses the border the way the enemy is pushing.
fn arrow(c: &mut Canvas, at: [f32; 2], d: [f32; 2], scale: f32, team: [u8; 3]) {
    let n = [-d[1], d[0]];
    let p = |along: f32, side: f32| {
        [
            at[0] + (d[0] * along + n[0] * side) * scale,
            at[1] + (d[1] * along + n[1] * side) * scale,
        ]
    };
    // Outlines first, each shape a little larger, then the fills.
    let shaft = [p(-34., 11.), p(6., 11.), p(6., -11.), p(-34., -11.)];
    let head = [p(4., 27.), p(38., 0.), p(4., -27.)];
    for (width, color) in [(11., rgba(DARK, 255)), (6., rgba(PAPER, 255))] {
        ring(c, &shaft, width * scale, color);
        ring(c, &head, width * scale, color);
    }
    c.poly(&shaft, rgba(team, 255));
    c.poly(&head, rgba(team, 255));
}

fn leader(c: &mut Canvas, r: Rect, to: [f32; 2]) {
    let from = [to[0].clamp(r.x, r.x + r.w), to[1].clamp(r.y, r.y + r.h)];
    if (from[0] - to[0]).hypot(from[1] - to[1]) > 14. {
        c.line(from, to, 6., rgba(DARK, 235));
        c.line(from, to, 2.5, rgba(YELLOW, 255));
    }
}

/// The point on a sign at the screen's edge, on the side facing the way it
/// points.
fn pointer(c: &mut Canvas, r: Rect, dir: [f32; 2], pulse: f32, size: f32) {
    let mid = r.centre();
    let reach = (r.w * 0.5 / dir[0].abs().max(1e-4)).min(r.h * 0.5 / dir[1].abs().max(1e-4));
    let out = reach + 3. + 3. * pulse;
    let base = [mid[0] + dir[0] * out, mid[1] + dir[1] * out];
    let tip = [base[0] + dir[0] * 30. * size, base[1] + dir[1] * 30. * size];
    let side = [-dir[1] * 15. * size, dir[0] * 15. * size];
    // Notched at the back, so that it cannot be read as pointing any other way.
    let tri = [
        [base[0] + side[0], base[1] + side[1]],
        tip,
        [base[0] - side[0], base[1] - side[1]],
        [base[0] + dir[0] * 11. * size, base[1] + dir[1] * 11. * size],
    ];
    ring(c, &tri, 6., rgba(DARK, 255));
    c.poly(&tri, rgba(YELLOW, 255));
}

fn boards(scene: &Scene, c: &mut Canvas, placer: &mut Placer, pulse: f32) {
    let time = scene.view.state.time;
    // Arrows first, so that no board is laid over another's.
    let mut pinned = Vec::new();
    let mut away = Vec::new();
    for invasion in &scene.session.danger.invasions {
        // The sign goes on whatever part of the front is in sight: well clear
        // of edges, panels and other arrows to move there, merely in sight to
        // stay.
        let sees = |margin: f32, clear: f32, among: usize| {
            let placer = &*placer;
            let c = &*c;
            move |p: [f32; 2]| {
                scene
                    .point(c, p, 0.5)
                    .is_some_and(|q| placer.shows(q, margin, clear, among))
            }
        };
        let found = invasion.spot(
            sees(62., 30., placer.taken().len()),
            sees(30., 6., scene.panels),
        );
        invasion.spot.set(found.map(|f| f.0));
        match found.and_then(|(spot, p)| Some((spot, p, scene.point(c, p, 0.5)?))) {
            Some((spot, p, at)) => {
                let d = scene.heading(c, p, invasion.push_at(spot));
                placer.claim(Rect::new(at[0] - 28., at[1] - 28., 56., 56.));
                pinned.push((invasion, at, d));
            }
            None => away.push(invasion),
        }
    }
    for &(invasion, at, d) in &pinned {
        if !invasion.loud(time) {
            let size = flag_size(scene, invasion);
            let room = placer.place(at, [-d[0], -d[1]], 20., size);
            // Pointed at, the whole board comes back where the flag flew.
            let [mx, my] = room.centre();
            let grown = Rect::new(mx - BOARD[0] * 0.5, my - BOARD[1] * 0.5, BOARD[0], BOARD[1]);
            let back = c.hovered(room.inset(-8.));
            let small = [at[0] - d[0] * 6., at[1] - d[1] * 6.];
            arrow(c, small, d, 0.55, ink(invasion.nation));
            if back {
                board(scene, c, grown, invasion, 1., pulse);
                c.keepout.push(grown);
            } else {
                // Crowded out of its place, it is tied back to its arrow.
                if !room.inset(-60.).contains(at) {
                    leader(c, room, [at[0] - d[0] * 16., at[1] - d[1] * 16.]);
                }
                flag(scene, c, room, invasion);
                c.keepout.push(room);
            }
            c.keepout
                .push(Rect::new(at[0] - 20., at[1] - 20., 40., 40.));
            scene.goes_to(c, room, invasion.anchor);
            continue;
        }
        let slam = invasion
            .since
            .map_or(1., |s| ((time - s) / SLAM).clamp(0., 1.));
        let grow = 1. + (1. - slam) * (1. - slam) * 1.3;
        let bob = (pulse - 0.5) * 8.;
        let tip = [at[0] + d[0] * bob, at[1] + d[1] * bob];
        arrow(c, tip, d, grow, ink(invasion.nation));
        // Behind the arrow, on the enemy's side.
        let room = placer.place(at, [-d[0], -d[1]], 34., BOARD);
        let [mx, my] = room.centre();
        let r = Rect::new(
            mx - BOARD[0] * 0.5 * grow,
            my - BOARD[1] * 0.5 * grow,
            BOARD[0] * grow,
            BOARD[1] * grow,
        );
        leader(c, r, [at[0] - d[0] * 30., at[1] - d[1] * 30.]);
        board(scene, c, r, invasion, grow, pulse);
        c.keepout.push(room);
        c.keepout
            .push(Rect::new(at[0] - 34., at[1] - 34., 68., 68.));
        scene.goes_to(c, room, invasion.anchor);
    }
    for invasion in away {
        let dir = scene.bearing(invasion.anchor);
        if !invasion.loud(time) {
            let r = placer.edge(dir, flag_size(scene, invasion));
            flag(scene, c, r, invasion);
            pointer(c, r, dir, 0., 0.6);
            c.keepout.push(r);
            scene.goes_to(c, r, invasion.anchor);
            continue;
        }
        let r = placer.edge(dir, EDGE);
        enamel(c, r, 5., pulse);
        pointer(c, r, dir, pulse, 1.);
        let word = if invasion.landing {
            "LANDING"
        } else {
            "INVASION"
        };
        fitted(
            c,
            word,
            [r.x + r.w * 0.5, r.y + 4.],
            15.,
            r.w - 18.,
            Align::Centre,
        );
        named(
            scene,
            c,
            invasion.nation,
            r.x + r.w * 0.5,
            r.y + 21.,
            r.w - 18.,
            12.,
        );
        c.keepout.push(r);
        scene.goes_to(c, r, invasion.anchor);
    }
}

/// The invader's name, cut to its first word for a flag.
fn short(scene: &Scene, nation: NationId) -> String {
    let name = scene.name(nation);
    name.split(' ').next().unwrap_or("?").to_string()
}

fn flag_size(scene: &Scene, invasion: &Invasion) -> [f32; 2] {
    let name = short(scene, invasion.nation);
    [fonts::width(&name, Face::Stencil, 13.) + 40., FLAG]
}

/// A settled invasion: a swallow-tailed flag with the invader's colour and
/// name, barred at the hoist like the board it came from.
fn flag(scene: &Scene, c: &mut Canvas, r: Rect, invasion: &Invasion) {
    let cloth = [
        [r.x, r.y],
        [r.x + r.w, r.y],
        [r.x + r.w - 7., r.y + r.h * 0.5],
        [r.x + r.w, r.y + r.h],
        [r.x, r.y + r.h],
    ];
    ring(c, &cloth, 4., rgba(DARK, 250));
    c.poly(&cloth, rgba(DEEP, 255));
    c.fill(Rect::new(r.x, r.y, 6., r.h), rgba(YELLOW, 255));
    for i in 0..3 {
        c.fill(
            Rect::new(r.x, r.y + 2. + i as f32 * 7., 6., 3.),
            rgba(DARK, 255),
        );
    }
    swatch(c, [r.x + 11., r.y + 6.], 10., invasion.nation);
    c.frame(
        Rect::new(r.x + 10., r.y + 5., 12., 12.),
        1.5,
        rgba(PAPER, 255),
    );
    c.stencil(
        &short(scene, invasion.nation),
        [r.x + 27., r.y + 3.],
        13.,
        rgba(PAPER, 255),
        Align::Left,
    );
}

/// A swatch and a name, centred.
fn named(scene: &Scene, c: &mut Canvas, nation: NationId, x: f32, y: f32, room: f32, size: f32) {
    let name = scene.name(nation);
    let wide = fonts::width(&name, Face::Stencil, size);
    let size = size * ((room - 20.) / wide.max(1.)).min(1.);
    let wide = fonts::width(&name, Face::Stencil, size);
    let left = x - (wide + size + 6.) * 0.5;
    let square = Rect::new(left, y + size * 0.12, size, size);
    swatch(c, [square.x, square.y], size, nation);
    c.frame(square.inset(-1.), 1.5, rgba(PAPER, 255));
    c.stencil(
        &name,
        [left + size + 6., y],
        size,
        rgba(PAPER, 255),
        Align::Left,
    );
}

fn board(scene: &Scene, c: &mut Canvas, r: Rect, invasion: &Invasion, grow: f32, pulse: f32) {
    enamel(c, r, 7. * grow, pulse);
    let word = if invasion.landing {
        "LANDING"
    } else {
        "INVASION"
    };
    let x = r.x + r.w * 0.5;
    fitted(
        c,
        word,
        [x, r.y + 6. * grow],
        23. * grow,
        r.w - 24. * grow,
        Align::Centre,
    );
    named(
        scene,
        c,
        invasion.nation,
        x,
        r.y + 32. * grow,
        r.w - 22. * grow,
        13. * grow,
    );
}

/// Strikes close together on screen, told in one card.
struct Volley<'a> {
    /// Where the card hangs from: a screen point, or the direction off it.
    at: [f32; 2],
    seen: bool,
    strikes: Vec<&'a Incoming>,
}

/// One strike as the cards are dealt: where it shows, and whose carpet it is
/// if it is one warhead of many.
struct Mark {
    /// A screen point, or the direction off the screen.
    at: [f32; 2],
    seen: bool,
    carpet: Option<NationId>,
}

/// The most cards hung over the map at once.
const CARDS: usize = 4;

/// Which strikes share a card: all the warheads of one carpet, and whatever
/// lands close together. The reach grows until the cards are few.
fn gather(marks: &[Mark]) -> Vec<Vec<usize>> {
    let mut reach = 220.0f32;
    loop {
        let mut groups: Vec<Vec<usize>> = Vec::new();
        for (i, m) in marks.iter().enumerate() {
            let near = if m.seen { reach } else { 0.5 };
            let found = groups.iter_mut().find(|g| {
                let other = &marks[g[0]];
                other.seen == m.seen
                    && (m.carpet.is_some() && other.carpet == m.carpet
                        || (other.at[0] - m.at[0]).hypot(other.at[1] - m.at[1]) < near)
            });
            match found {
                Some(g) => g.push(i),
                None => groups.push(vec![i]),
            }
        }
        if groups.iter().filter(|g| marks[g[0]].seen).count() <= CARDS || reach > 4000. {
            return groups;
        }
        reach *= 1.6;
    }
}

fn weapon(strikes: &[&Incoming]) -> String {
    let count = |k| strikes.iter().filter(|s| s.kind == k).count();
    let missiles = count(StrikeKind::Missile);
    let nukes = count(StrikeKind::Nuke);
    let mirv = count(StrikeKind::Mirv);
    let carrier = strikes
        .iter()
        .all(|s| s.kind != StrikeKind::Mirv || s.carrier);
    let mut parts = Vec::new();
    for (n, one) in [
        (mirv, if carrier { "MIRV" } else { "WARHEAD" }),
        (nukes, "NUKE"),
        (missiles, "MISSILE"),
    ] {
        match n {
            0 => {}
            1 => parts.push(one.to_string()),
            n => parts.push(format!("{n} {one}S")),
        }
    }
    // More than two kinds at once are counted.
    if parts.len() > 2 {
        format!("{} STRIKES", strikes.len())
    } else {
        parts.join(" + ")
    }
}

fn cards(scene: &Scene, c: &mut Canvas, placer: &mut Placer, pulse: f32) {
    let marks: Vec<Mark> = scene
        .session
        .danger
        .incoming
        .iter()
        .filter(|strike| !quiet(strike))
        .map(|strike| {
            let point = scene
                .point(c, strike.target, 0.5)
                .filter(|&p| placer.shows(p, 40., 0., scene.panels));
            Mark {
                at: point.unwrap_or_else(|| scene.bearing(strike.target)),
                seen: point.is_some(),
                carpet: (strike.kind == StrikeKind::Mirv && !strike.carrier).then_some(strike.by),
            }
        })
        .collect();
    let told: Vec<&Incoming> = scene
        .session
        .danger
        .incoming
        .iter()
        .filter(|strike| !quiet(strike))
        .collect();
    let volleys = gather(&marks).into_iter().map(|group| {
        // The card hangs from the middle of what it speaks for.
        let n = group.len() as f32;
        let sum = group.iter().fold([0.; 2], |s, &i| {
            [s[0] + marks[i].at[0], s[1] + marks[i].at[1]]
        });
        let seen = marks[group[0]].seen;
        Volley {
            at: if seen {
                [sum[0] / n, sum[1] / n]
            } else {
                marks[group[0]].at
            },
            seen,
            strikes: group.iter().map(|&i| told[i]).collect(),
        }
    });
    for volley in volleys {
        let strikes = &volley.strikes;
        let first = strikes[0];
        let what = weapon(strikes);
        let left = (first.arrives as f32 - scene.now).max(0.) / TICKS_PER_SECOND as f32;
        let eta = format!("{}s", left.ceil());
        let mut from: Vec<NationId> = strikes.iter().map(|s| s.by).collect();
        from.sort_unstable();
        from.dedup();
        let low = strikes.iter().fold(1.0f32, |m, s| m.min(s.chance));
        let high = strikes.iter().fold(0.0f32, |m, s| m.max(s.chance));
        if !volley.seen {
            let r = placer.edge(volley.at, EDGE);
            enamel(c, r, 4., pulse);
            pointer(c, r, volley.at, pulse, 0.8);
            // The pocket version counts rather than lists.
            let short = if what.contains('+') {
                format!("{} STRIKES", strikes.len())
            } else {
                what
            };
            fitted(c, &short, [r.x + 9., r.y + 4.], 15., r.w - 54., Align::Left);
            c.stencil(
                &eta,
                [r.x + r.w - 9., r.y + 3.],
                18.,
                rgba(YELLOW, 255),
                Align::Right,
            );
            if let [one] = from[..] {
                named(scene, c, one, r.x + r.w * 0.5, r.y + 22., r.w - 18., 11.5);
            } else {
                let many = format!("FROM {} NATIONS", from.len());
                let x = r.x + r.w * 0.5;
                fitted(c, &many, [x, r.y + 23.], 11.5, r.w - 18., Align::Centre);
            }
            c.keepout.push(r);
            scene.goes_to(c, r, first.target);
            continue;
        }
        let radius = circle(scene, c, first.target, first.radius, LEAST)
            .iter()
            .map(|p| volley.at[1] - p[1])
            .fold(LEAST, f32::max)
            .min(120.);
        // On the far side from where it comes, so the missile never has to
        // cross its own card and push it somewhere else.
        let away = if strikes.len() == 1 && first.radius > 0. {
            unit([
                first.target[0] - first.origin[0],
                first.target[1] - first.origin[1],
            ])
        } else {
            [0., -1.]
        };
        // A third line only where there is flak to speak of.
        let size = [CARD[0], CARD[1] + if high > 0. { 14. } else { 0. }];
        let r = placer.place(volley.at, away, radius + 14., size);
        leader(c, r, volley.at);
        enamel(c, r, 4., pulse);
        fitted(c, &what, [r.x + 9., r.y + 5.], 16., r.w - 54., Align::Left);
        c.stencil(
            &eta,
            [r.x + r.w - 9., r.y + 3.],
            21.,
            rgba(YELLOW, 255),
            Align::Right,
        );
        let sender = match from[..] {
            [one] => format!("FROM {}", scene.name(one)),
            _ => format!("FROM {} NATIONS", from.len()),
        };
        swatch(c, [r.x + 9., r.y + 27.], 10., from[0]);
        c.frame(
            Rect::new(r.x + 8., r.y + 26., 12., 12.),
            1.5,
            rgba(PAPER, 255),
        );
        fitted(
            c,
            &sender,
            [r.x + 25., r.y + 25.],
            12.,
            r.w - 34.,
            Align::Left,
        );
        if high > 0. {
            let flak = if high - low < 0.01 {
                format!("flak stops it {:.0}%", high * 100.)
            } else {
                format!("flak stops {:.0}-{:.0}%", low * 100., high * 100.)
            };
            c.figure(
                flak,
                [r.x + 9., r.y + 40.],
                11.5,
                [190, 240, 200],
                Align::Left,
            );
        }
        c.keepout.push(r);
        scene.goes_to(c, r, first.target);
    }
}

/// Flashing marks on the pocket map.
pub fn pocket(session: &Session, picture: Rect, time: f32, c: &mut Canvas) {
    let map = session.world.map();
    let at = |p: [f32; 2]| {
        [
            picture.x + p[0] / map.width as f32 * picture.w,
            picture.y + p[1] / map.height as f32 * picture.h,
        ]
    };
    let on = ((time * 3.) as u32).is_multiple_of(2);
    let color = if on { YELLOW } else { ALARM };
    for invasion in &session.danger.invasions {
        let p = at(invasion.anchor);
        let big = if on { 7. } else { 5.5 };
        c.disc(p, big + 2., rgba(DARK, 255));
        c.disc(p, big, rgba(color, 255));
        c.fill(Rect::new(p[0] - 1., p[1] - 4., 2., 5.), rgba(INK, 255));
        c.fill(Rect::new(p[0] - 1., p[1] + 2., 2., 2.), rgba(INK, 255));
    }
    for strike in &session.danger.incoming {
        let p = at(strike.target);
        let reach = (strike.radius / map.width as f32 * picture.w).max(4.5);
        for (grow, width, ink) in [(0., 4., DARK), (0., 2., color)] {
            let r = reach + grow;
            let corners = [
                [p[0] - r, p[1]],
                [p[0], p[1] - r],
                [p[0] + r, p[1]],
                [p[0], p[1] + r],
            ];
            ring(c, &corners, width, rgba(ink, 255));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_edge_sign_sits_on_the_side_it_points_to() {
        let size = [1000., 600.];
        let inset = [50., 30.];
        assert_eq!(edge_point(size, inset, [1., 0.]), [950., 300.]);
        assert_eq!(edge_point(size, inset, [0., -1.]), [500., 30.]);
        let corner = edge_point(size, inset, unit([-1., 1.]));
        assert_eq!(corner[1], 570.);
        assert!(corner[0] < 500.);
    }

    #[test]
    fn strikes_told_together_are_named_together() {
        let strike = |kind, carrier| Incoming {
            id: 0,
            by: 2,
            kind,
            origin: [0.; 2],
            target: [0.; 2],
            radius: 5.,
            launched: 0,
            arrives: 10,
            chance: 0.,
            carrier,
            threatened: Vec::new(),
        };
        let m = strike(StrikeKind::Missile, false);
        let n = strike(StrikeKind::Nuke, false);
        let w = strike(StrikeKind::Mirv, false);
        assert_eq!(weapon(&[&m]), "MISSILE");
        assert_eq!(weapon(&[&m, &m, &m]), "3 MISSILES");
        assert_eq!(weapon(&[&n, &m]), "NUKE + MISSILE");
        assert_eq!(weapon(&[&w, &w]), "2 WARHEADS");
        assert_eq!(weapon(&[&w, &n, &m]), "3 STRIKES");
    }

    #[test]
    fn a_carpet_of_warheads_has_one_card_and_many_strikes_have_few() {
        let mark = |x: f32, carpet| Mark {
            at: [x, 100.],
            seen: true,
            carpet,
        };
        let carpet: Vec<Mark> = (0..30).map(|i| mark(i as f32 * 40., Some(3))).collect();
        assert_eq!(gather(&carpet).len(), 1);
        let apart: Vec<Mark> = (0..12).map(|i| mark(i as f32 * 200., None)).collect();
        let cards = gather(&apart);
        assert!(cards.len() <= CARDS, "{}", cards.len());
        assert_eq!(cards.iter().map(Vec::len).sum::<usize>(), 12);
    }

    #[test]
    fn signs_give_way_to_panels_and_to_each_other() {
        let panel = Rect::new(0., 0., 340., 140.);
        let mut placer = Placer::new([1360., 800.], &[panel]);
        let anchor = [300., 160.];
        let a = placer.place(anchor, [0., -1.], 30., BOARD);
        let b = placer.place(anchor, [0., -1.], 30., BOARD);
        assert!(!a.overlaps(&panel) && !b.overlaps(&panel) && !a.overlaps(&b));
        assert!(!a.contains(anchor));
        // Off to the west, past the panels, the sign slides clear of them.
        let c = placer.edge(unit([-1., -0.9]), EDGE);
        assert!(!c.overlaps(&panel) && c.x >= 0. && c.y >= 0.);
        assert!(!placer.shows([100., 100.], 40., 0., 1));
    }
}
