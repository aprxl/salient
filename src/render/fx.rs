//! Fighting and strikes: the swarm along active fronts, missiles, explosions,
//! the MIRV and movement paths. No soldiers, only ink, sparks and smoke.
//!
//! Strikes are a pure function of time, so a frame can be captured at any
//! moment. The front swarm is emitted as cells change hands.

use std::collections::BTreeMap;

use super::{
    field::Heightfield,
    noise::unit,
    ribbon::{Line, Ribbon},
    territory::Front,
    types::{Overlay, Warhead},
};
use crate::camera::GameCamera;

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
pub struct Sprite {
    position: [f32; 3],
    birth: f32,
    /// World x, z direction.
    direction: [f32; 2],
    size: f32,
    kind: u32,
    nation: u32,
    seed: f32,
}

impl Sprite {
    pub const ATTRIBUTES: [wgpu::VertexAttribute; 7] = wgpu::vertex_attr_array![
        0 => Float32x3, 1 => Float32, 2 => Float32x2, 3 => Float32, 4 => Uint32,
        5 => Uint32, 6 => Float32
    ];
}

// Kinds, as in `fx.wgsl`.
const DASH: u32 = 0;
const EMBER: u32 = 1;
const SWARM: u32 = 2;
const FLASH: u32 = 3;
const SHOCK: u32 = 4;
const SMOKE: u32 = 5;
const FIRE: u32 = 6;
const DEBRIS: u32 = 7;
const RETICLE: u32 = 8;
const HEAD: u32 = 9;
const BLOB: u32 = 10;
const HATCH: u32 = 11;
const SCORCH: u32 = 12;
const ARROW: u32 = 13;
const GLOW: u32 = 14;
const CHEVRON: u32 = 15;
const MUSHROOM: u32 = 17;

/// Side of the squares fighting is gathered into for the far view, in cells.
const FRONT_CELL: f32 = 30.;
/// Seconds a quiet stretch of front keeps its far-view arrow.
const FRONT_SECONDS: f32 = 2.2;

/// One stretch of one nation's attack, seen from far off.
struct Cluster {
    position: [f32; 2],
    push: [f32; 2],
    last: f32,
    defender: u8,
}

/// Vertices of a sprite that hugs the ground over a wide area, and of others.
pub const DRAPED_VERTICES: u32 = 12 * 12 * 6;
pub const FLAT_VERTICES: u32 = 6;

const WAR_SLOTS: usize = 6144;
/// Fronts turned into sprites per update, so a landslide stays cheap.
const PER_UPDATE: usize = 500;

/// The swarm: a ring of short-lived sprites.
pub struct War {
    pub sprites: Vec<Sprite>,
    next: usize,
    serial: u32,
    /// By bucket and attacker; ordered so that frames are repeatable.
    clusters: BTreeMap<(u32, u32, u8), Cluster>,
}

impl War {
    pub fn new() -> Self {
        Self {
            sprites: vec![bytemuck::Zeroable::zeroed(); WAR_SLOTS],
            next: 0,
            serial: 0,
            clusters: BTreeMap::new(),
        }
    }

    /// Emit sprites for freshly fought cells. Returns the slots written, as up
    /// to two ranges.
    pub fn emit(
        &mut self,
        fronts: &[Front],
        heights: &Heightfield,
        now: f32,
    ) -> [std::ops::Range<usize>; 2] {
        self.gather(fronts, now);
        let start = self.next;
        let mut written = 0;
        let stride = fronts.len().div_ceil(PER_UPDATE).max(1);
        for front in fronts.iter().step_by(stride) {
            self.serial = self.serial.wrapping_add(1);
            let n = self.serial as i32;
            let roll = |salt| unit(n, salt, 0xF00D);
            let kinds: &[(u32, f32, f32)] = if front.war {
                &[
                    (DASH, 0.5, 1.75),
                    (SWARM, 1., 0.55),
                    (SWARM, 0.6, 0.4),
                    (EMBER, 0.55, 0.6),
                ]
            } else {
                &[(SWARM, 0.07, 0.4)]
            };
            for (i, &(kind, chance, size)) in kinds.iter().enumerate() {
                if roll(i as i32) >= chance || written == WAR_SLOTS {
                    continue;
                }
                let spread = |salt| (roll(salt) - 0.5) * 2.2;
                let pos = [front.cell[0] + spread(10), front.cell[1] + spread(11)];
                self.sprites[self.next] = Sprite {
                    position: heights.world(pos, 0.2),
                    birth: now - 0.35 + roll(12) * 0.5,
                    direction: front.push,
                    size: size * (0.7 + 0.6 * roll(13)),
                    kind,
                    nation: u32::from(front.attacker),
                    seed: roll(14),
                };
                self.next = (self.next + 1) % WAR_SLOTS;
                written += 1;
            }
        }
        if start + written <= WAR_SLOTS {
            [start..start + written, 0..0]
        } else {
            [start..WAR_SLOTS, 0..start + written - WAR_SLOTS]
        }
    }
}

impl War {
    /// Fold fresh fighting into the far view's clusters. Positions are eased
    /// so that arrows glide with the front instead of jumping.
    fn gather(&mut self, fronts: &[Front], now: f32) {
        for front in fronts.iter().filter(|f| f.war) {
            let key = (
                (front.cell[0] / FRONT_CELL) as u32,
                (front.cell[1] / FRONT_CELL) as u32,
                front.attacker,
            );
            let cluster = self.clusters.entry(key).or_insert(Cluster {
                position: front.cell,
                push: front.push,
                last: now,
                defender: front.defender,
            });
            for a in 0..2 {
                cluster.position[a] += (front.cell[a] - cluster.position[a]) * 0.12;
                cluster.push[a] += (front.push[a] - cluster.push[a]) * 0.12;
            }
            cluster.last = now;
            cluster.defender = front.defender;
        }
        self.clusters.retain(|_, c| now - c.last < FRONT_SECONDS);
    }
}

#[derive(Default)]
pub struct Strikes {
    pub draped: Vec<Sprite>,
    pub flat: Vec<Sprite>,
    pub lines: Vec<Ribbon>,
    /// How many of `lines`, from the start, lie on the ground.
    pub ground_lines: u32,
}

/// Seconds after detonation at which nothing is left to draw.
const BURNT_OUT: f32 = 9.;

fn radius_of(warhead: Warhead) -> f32 {
    match warhead {
        Warhead::Missile => 7.,
        Warhead::Nuke => 24.,
    }
}

fn length(a: [f32; 2], b: [f32; 2]) -> f32 {
    (b[0] - a[0]).hypot(b[1] - a[1])
}

fn lerp(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t
}

struct Builder<'a> {
    out: Strikes,
    heights: &'a Heightfield,
    camera: &'a GameCamera,
    now: f32,
}

impl Builder<'_> {
    /// Glow and pushing arrows over active fronts, for when the single
    /// sparks are too small to see. All glows go under all arrows.
    fn far_fronts(&mut self, war: &War, player: u8) {
        let weight = ((self.camera.zoom_level() - 0.3) / 0.45).clamp(0., 1.);
        if weight <= 0. {
            return;
        }
        for kind in [GLOW, CHEVRON] {
            for (&(x, y, attacker), cluster) in &war.clusters {
                let quiet = self.now - cluster.last;
                // Other people's wars are told more softly than ours.
                let ours = player != 0 && (attacker == player || cluster.defender == player);
                let share = if ours { 1. } else { 0.55 };
                let strength = share * weight * ((FRONT_SECONDS - quiet) / 1.2).clamp(0., 1.);
                let length = cluster.push[0].hypot(cluster.push[1]);
                if strength <= 0. || length < 0.2 {
                    continue;
                }
                let push = cluster.push.map(|n| n / length);
                let seed = unit(x as i32, y as i32, u32::from(attacker));
                self.sprite(
                    kind,
                    self.heights.world(cluster.position, 0.4),
                    self.now,
                    push,
                    if kind == GLOW {
                        FRONT_CELL * (0.4 + 0.35 * strength)
                    } else {
                        strength
                    },
                    attacker,
                    seed,
                );
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn sprite(
        &mut self,
        kind: u32,
        position: [f32; 3],
        birth: f32,
        direction: [f32; 2],
        size: f32,
        nation: u8,
        seed: f32,
    ) {
        let sprite = Sprite {
            position,
            birth,
            direction,
            size,
            kind,
            nation: u32::from(nation),
            seed,
        };
        if matches!(kind, SHOCK | RETICLE | HATCH | SCORCH | GLOW | CHEVRON) {
            self.out.draped.push(sprite);
        } else {
            self.out.flat.push(sprite);
        }
    }

    /// A missile head, turned the way it is moving on screen.
    fn head(&mut self, at: [f32; 3], next: [f32; 3], size: f32) {
        let angle = match (self.camera.project(at), self.camera.project(next)) {
            (Some(a), Some(b)) => (a[1] - b[1]).atan2(b[0] - a[0]),
            _ => 0.,
        };
        self.sprite(HEAD, at, self.now, [angle.cos(), angle.sin()], size, 0, 0.);
    }

    /// Draw `point` over `from..to` as a trail that brightens towards its tip.
    fn trail(
        &mut self,
        point: &dyn Fn(f32) -> [f32; 3],
        from: f32,
        to: f32,
        line: Line,
        width: f32,
    ) {
        const PIECES: u32 = 24;
        for i in 0..PIECES {
            let k = |i: u32| i as f32 / PIECES as f32;
            let (a, b) = (point(lerp(from, to, k(i))), point(lerp(from, to, k(i + 1))));
            let fade = [k(i).powf(0.7), k(i + 1).powf(0.7)];
            let taper = width * (0.4 + 0.6 * k(i + 1));
            self.out
                .lines
                .push(Ribbon::new(a, b, fade, [0, 0], line, taper));
        }
    }

    fn explosion(
        &mut self,
        at: [f32; 2],
        started: f32,
        radius: f32,
        warhead: Warhead,
        small: bool,
    ) {
        let age = self.now - started;
        if !(0. ..BURNT_OUT).contains(&age) {
            return;
        }
        let ground = self.heights.world(at, 0.3);
        let salt = (at[0] * 13.) as i32 + (at[1] * 7919.) as i32;
        let roll = |i: i32, k: u32| unit(salt.wrapping_add(i * 31), i, k);
        let lifted = |dx: f32, dy: f32, dz: f32| [ground[0] + dx, ground[1] + dy, ground[2] + dz];
        let none = [0.; 2];
        // Past 2 the scorch mark throws no rays.
        let rays = if small { 2. } else { 0. };
        self.sprite(
            SCORCH,
            ground,
            started,
            none,
            radius * 1.25,
            0,
            roll(0, 1) + rays,
        );
        if small && roll(0, 40) < 0.22 {
            self.sprite(
                FLASH,
                lifted(0., radius * 0.35, 0.),
                started,
                none,
                radius * 1.6,
                0,
                roll(0, 22),
            );
        }
        let nuke = warhead == Warhead::Nuke && !small;
        // A carpet of warheads is one event, so each of its craters stays
        // quiet; the whole of it is flashed and clouded once.
        let (fires, smokes, debris) = if small {
            (i32::from(roll(0, 41) < 0.4), 0, 0)
        } else if nuke {
            (0, 4, 34)
        } else {
            (6, 8, 10)
        };
        if !small {
            self.sprite(SHOCK, ground, started, none, radius * 2.0, 0, 0.);
        }
        for i in 0..fires {
            let a = roll(i, 2) * std::f32::consts::TAU;
            let r = roll(i, 3).sqrt() * radius * 0.55;
            self.sprite(
                FIRE,
                lifted(a.cos() * r, radius * 0.12, a.sin() * r),
                started + roll(i, 4) * 0.25,
                [a.cos() * radius * 0.2, a.sin() * radius * 0.2],
                radius * (0.45 + 0.35 * roll(i, 5)),
                0,
                roll(i, 6),
            );
        }
        for i in 0..smokes {
            let a = roll(i, 7) * std::f32::consts::TAU;
            // Round a nuke the dust rolls out along the rim, not over the
            // crater.
            let r = if nuke {
                radius * 0.95
            } else {
                roll(i, 8).sqrt() * radius * 0.7
            };
            self.sprite(
                SMOKE,
                lifted(a.cos() * r, radius * 0.06, a.sin() * r),
                started + 0.15 + roll(i, 9) * 0.7,
                [a.cos() * radius * 0.25, a.sin() * radius * 0.25],
                radius * (0.3 + 0.3 * roll(i, 10)) * if nuke { 0.4 } else { 1. },
                0,
                roll(i, 11),
            );
        }
        for i in 0..debris {
            let a = roll(i, 12) * std::f32::consts::TAU;
            let speed = radius * (0.6 + 1.1 * roll(i, 13));
            self.sprite(
                DEBRIS,
                ground,
                started,
                [a.cos() * speed, a.sin() * speed],
                radius * 0.022,
                0,
                roll(i, 14),
            );
        }
        if nuke {
            self.sprite(
                MUSHROOM,
                ground,
                started + 0.12,
                none,
                radius * 1.4,
                0,
                roll(0, 15),
            );
        }
        if !small {
            self.sprite(
                FLASH,
                lifted(0., radius * 0.35, 0.),
                started,
                none,
                radius * 2.2,
                0,
                roll(0, 22),
            );
        }
    }

    /// Tracers up from the tower, and the puff where the strike bursts.
    fn burst(&mut self, burst: &super::types::Burst) {
        let age = self.now - burst.started;
        if !(0. ..5.).contains(&age) {
            return;
        }
        let a = self.heights.world(burst.from, 3.5);
        let b = self.heights.world(burst.at, 10.);
        let salt = (burst.at[0] * 31.) as i32 + (burst.at[1] * 977.) as i32;
        let roll = |i: i32, k: u32| unit(salt.wrapping_add(i * 17), i, k) - 0.5;
        const ROUNDS: i32 = 8;
        for i in 0..ROUNDS {
            let end = [0, 1, 2].map(|c| b[c] + roll(i, c as u32) * 5.);
            let fired = i as f32 * 0.09;
            let t = (age - fired) * 2.6;
            if (0. ..1.).contains(&t) {
                let point = move |t: f32| [0, 1, 2].map(|c| lerp(a[c], end[c], t));
                self.trail(&point, (t - 0.3).max(0.), t, Line::Warhead, 1.5);
            }
            let born = burst.started + fired + 1. / 2.6;
            self.sprite(FLASH, end, born, [0.; 2], 3.2, 0, roll(i, 9) + 0.5);
        }
        let puff = burst.started + 0.3;
        self.sprite(FLASH, b, puff, [0.; 2], 9., 0, 0.3);
        for i in 0..7 {
            let at = [0, 1, 2].map(|c| b[c] + roll(i, c as u32 + 3) * 4.);
            let drift = [roll(i, 6) * 2., roll(i, 7) * 2.];
            let born = puff + (roll(i, 8) + 0.5) * 0.4;
            self.sprite(
                SMOKE,
                at,
                born,
                drift,
                3. + roll(i, 9),
                0,
                roll(i, 10) + 0.5,
            );
        }
    }

    fn missile(&mut self, arc: &super::types::Arc) {
        let t = (self.now - arc.launched) / arc.flight.max(0.01);
        if t >= 1. {
            return;
        }
        let t = t.max(0.);
        let heights = self.heights;
        let b = heights.world(arc.to, 0.3);
        let point = move |t: f32| flight_point(heights, arc.from, arc.to, false, t);
        let nuke = arc.warhead == Warhead::Nuke;
        self.sprite(
            RETICLE,
            b,
            arc.launched,
            [0.; 2],
            radius_of(arc.warhead),
            0,
            0.,
        );
        // The course still to fly, pencilled.
        let mut travelled = 0.;
        for i in 0..40 {
            let k = |i: u32| lerp(t, 1., i as f32 / 40.);
            let (p, q) = (point(k(i)), point(k(i + 1)));
            let step = (0..3).map(|c| (q[c] - p[c]).powi(2)).sum::<f32>().sqrt();
            self.out.lines.push(Ribbon::new(
                p,
                q,
                [travelled, travelled + step],
                [0, 0],
                Line::Ahead,
                1.,
            ));
            travelled += step;
        }
        self.trail(
            &point,
            (t - 0.45).max(0.),
            t,
            Line::Trail,
            if nuke { 1.8 } else { 1.2 },
        );
        let at = point(t);
        let under = [at[0], heights.at_world(at[0], at[2]) + 0.3, at[2]];
        self.sprite(
            BLOB,
            under,
            self.now,
            [0.; 2],
            if nuke { 3. } else { 1.8 },
            0,
            0.,
        );
        self.head(at, point((t + 0.01).min(1.)), if nuke { 3.6 } else { 2.4 });
    }

    fn mirv(&mut self, mirv: &super::types::Mirv) {
        let flight = mirv.flight.max(0.1);
        let split_at = mirv.launched + flight * MIRV_SPLIT;
        let last = mirv.warheads.iter().fold(0f32, |m, w| m.max(w.delay));
        if self.now < mirv.launched || self.now > mirv.launched + flight + last + BURNT_OUT {
            return;
        }
        let heights = self.heights;
        let target = heights.world(mirv.to, 0.4);
        let split = flight_point(heights, mirv.from, mirv.to, true, MIRV_SPLIT);
        let bus = move |t: f32| flight_point(heights, mirv.from, mirv.to, true, t * MIRV_SPLIT);
        let spread = mirv
            .warheads
            .iter()
            .map(|w| length(w.at, mirv.to))
            .fold(mirv.radius, f32::max);
        if self.now < mirv.launched + flight + last {
            self.sprite(
                HATCH,
                target,
                mirv.launched,
                [0.; 2],
                spread + mirv.radius,
                0,
                0.,
            );
        }
        let t = (self.now - mirv.launched) / (flight * MIRV_SPLIT);
        if t < 1. {
            self.trail(&bus, (t - 0.7).max(0.), t, Line::Trail, 2.6);
            let at = bus(t);
            let under = [at[0], heights.at_world(at[0], at[2]) + 0.3, at[2]];
            self.sprite(BLOB, under, self.now, [0.; 2], 5., 0, 0.);
            self.head(at, bus((t + 0.02).min(1.)), 6.);
            return;
        }
        let linger = 1. - (self.now - split_at) / 1.6;
        if linger > 0. {
            self.trail(&bus, 1. - 0.7 * linger, 1., Line::Trail, 2.6 * linger);
        }
        // A sharp crack in the sky, and soon over: the ground below is what
        // has to be read now. Born a little old, it starts near full size.
        self.sprite(FLASH, split, split_at - 0.2, [0.; 2], 5., 0, 0.);
        for i in 0..11 {
            let a = i as f32 / 11. * std::f32::consts::TAU + unit(i, 1, 9) * 0.9;
            let r = 1. + 4. * unit(i, 2, 9);
            self.sprite(
                SMOKE,
                [
                    split[0] + a.cos() * r,
                    split[1] + unit(i, 3, 9) * 3. - 1.5,
                    split[2] + a.sin() * r,
                ],
                split_at + unit(i, 4, 9) * 0.15,
                [a.cos() * r * 1.4, a.sin() * r * 1.4],
                1.2 + 2.2 * unit(i, 5, 9),
                0,
                unit(i, 6, 9),
            );
        }
        // The carpet is one event: a flash and two waves across the whole
        // target, then columns that stand long after.
        // `flight` ends where the sim breaks the carrier up, and the warheads
        // come down a while later. Nothing is lit until the first one lands:
        // until then the ground has to be read.
        let impact = mirv.launched + flight;
        let first = mirv
            .warheads
            .iter()
            .map(|w| w.delay)
            .fold(f32::MAX, f32::min);
        let landing = impact + if first == f32::MAX { 0. } else { first };
        if self.now >= landing {
            let reach = spread + mirv.radius;
            self.sprite(SCORCH, target, landing, [0.; 2], reach * 1.1, 0, 0.5);
            self.sprite(SHOCK, target, landing, [0.; 2], reach * 2.1, 0, 0.);
        }
        for (i, warhead) in mirv.warheads.iter().enumerate() {
            let arrive = mirv.launched + flight + warhead.delay;
            if self.now >= arrive {
                self.explosion(warhead.at, arrive, mirv.radius, Warhead::Nuke, true);
                continue;
            }
            let s = (self.now - split_at) / (arrive - split_at).max(0.05);
            let end = heights.world(warhead.at, 0.3);
            // Fan out first, then plunge.
            let lob = 7. + 9. * unit(i as i32, 3, 7);
            let point = move |s: f32| {
                let out = 1. - (1. - s) * (1. - s);
                [
                    lerp(split[0], end[0], out),
                    lerp(split[1], end[1], s * s) + lob * (s * std::f32::consts::PI).sin(),
                    lerp(split[2], end[2], out),
                ]
            };
            self.trail(&point, (s - 0.45).max(0.), s, Line::Warhead, 1.35);
            self.head(point(s), point((s + 0.02).min(1.)), 1.7);
            self.sprite(
                RETICLE,
                end,
                mirv.launched,
                [0.; 2],
                mirv.radius * 0.55,
                0,
                1.,
            );
        }
        // A few clouds stand over the carpet, one for each part of it.
        let apart = (mirv.warheads.len() / 4).max(1);
        for (i, warhead) in mirv.warheads.iter().enumerate().step_by(apart) {
            let arrive = impact + warhead.delay;
            if self.now >= arrive {
                let tall = 1.5 + 0.7 * unit(i as i32, 7, 41);
                self.sprite(
                    MUSHROOM,
                    heights.world(warhead.at, 0.3),
                    arrive + 0.15,
                    [0.; 2],
                    mirv.radius * tall,
                    0,
                    unit(i as i32, 8, 41),
                );
            }
        }
        let flare = landing + 0.1;
        if self.now >= flare {
            let high = [target[0], target[1] + spread * 0.4, target[2]];
            self.sprite(FLASH, high, flare, [0.; 2], spread * 1.4, 0, 0.2);
        }
    }
}

/// Share of a MIRV's flight before the bus splits.
const MIRV_SPLIT: f32 = 0.62;

/// Where a strike is, `t` of the way from launch to impact. A MIRV climbs to
/// where it splits and then comes down.
pub fn flight_point(
    heights: &Heightfield,
    from: [f32; 2],
    to: [f32; 2],
    mirv: bool,
    t: f32,
) -> [f32; 3] {
    if !mirv {
        let (a, b) = (heights.world(from, 1.), heights.world(to, 0.3));
        let rise = 10. + length(from, to) * 0.2;
        return [
            lerp(a[0], b[0], t),
            lerp(a[1], b[1], t) + 4. * rise * t * (1. - t),
            lerp(a[2], b[2], t),
        ];
    }
    let (start, target) = (heights.world(from, 1.), heights.world(to, 0.4));
    // Above and a little short of the target.
    let split = [
        lerp(start[0], target[0], 0.82),
        55. + length(from, to) * 0.08,
        lerp(start[2], target[2], 0.82),
    ];
    if t <= MIRV_SPLIT {
        let k = t / MIRV_SPLIT;
        let up = (k * std::f32::consts::FRAC_PI_2).sin();
        [
            lerp(start[0], split[0], k),
            lerp(start[1], split[1], up),
            lerp(start[2], split[2], k),
        ]
    } else {
        let k = (t - MIRV_SPLIT) / (1. - MIRV_SPLIT);
        [
            lerp(split[0], target[0], k),
            lerp(split[1], target[1], k * k),
            lerp(split[2], target[2], k),
        ]
    }
}

pub fn strikes(
    overlay: &Overlay,
    war: &War,
    heights: &Heightfield,
    camera: &GameCamera,
    now: f32,
    player: u8,
) -> Strikes {
    let mut build = Builder {
        out: Strikes::default(),
        heights,
        camera,
        now,
    };
    build.far_fronts(war, player);
    for path in &overlay.paths {
        let mut travelled = 0.;
        for leg in path.points.windows(2) {
            let n = length(leg[0], leg[1]).ceil().max(1.);
            for i in 0..n as u32 {
                let at = |i: u32| {
                    let t = i as f32 / n;
                    [lerp(leg[0][0], leg[1][0], t), lerp(leg[0][1], leg[1][1], t)]
                };
                let step = length(at(i), at(i + 1));
                build.out.lines.push(Ribbon::new(
                    heights.world(at(i), 0.3),
                    heights.world(at(i + 1), 0.3),
                    [travelled, travelled + step],
                    [path.nation, 0],
                    Line::Path,
                    1.,
                ));
                travelled += step;
            }
        }
        if let [.., before, end] = path.points[..] {
            let d = [end[0] - before[0], end[1] - before[1]];
            let n = d[0].hypot(d[1]).max(1e-4);
            build.sprite(
                ARROW,
                heights.world(end, 0.4),
                now,
                [d[0] / n, d[1] / n],
                1.3,
                path.nation,
                0.,
            );
        }
    }
    build.out.ground_lines = build.out.lines.len() as u32;
    for shot in &overlay.shots {
        let (a, b) = (heights.world(shot.from, 2.2), heights.world(shot.to, 1.0));
        // Tracers run out from the muzzle and strike.
        for round in 0..2 {
            let t = (now * 2.2 + round as f32 * 0.5).fract();
            let point = move |t: f32| [0, 1, 2].map(|i| lerp(a[i], b[i], t));
            build.trail(&point, (t - 0.35).max(0.), t, Line::Warhead, 1.6);
            if t > 0.82 {
                build.sprite(FLASH, b, now - (t - 0.82), [0.; 2], 2.6, 0, t);
            }
        }
    }
    for arc in &overlay.arcs {
        build.missile(arc);
    }
    for burst in &overlay.bursts {
        build.burst(burst);
    }
    for blast in &overlay.explosions {
        build.explosion(blast.at, blast.started, blast.radius, blast.warhead, false);
    }
    for mirv in &overlay.mirvs {
        build.mirv(mirv);
    }
    build.out
}
