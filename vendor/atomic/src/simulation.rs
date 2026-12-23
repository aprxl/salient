use crate::{
    camera::Camera,
    collision::{Collider, EPS, RADIUS},
    controller::{ControllerSettings, Setting::*},
    equipment::{Equipment, Item},
    math::{add, mul},
    model::{BodyPose, CarryPose, GesturePose, Model, ModelRef, Sample},
    scene::{Kind, Material, Object, Scene, Vec3},
};
use glam::{Mat4, Vec3 as Vector};
use std::sync::{Arc, OnceLock};

const STANDING: f32 = 1.78;
const CROUCHED: f32 = 1.13;
const STEP: f32 = 0.22;
pub const LOOK_DOWN: f32 = 104_f32.to_radians();

#[derive(Default, Debug, Clone, Copy)]
pub struct PlayerInput {
    /// Strafe right, forward.
    pub movement: [f32; 2],
    /// Yaw and pitch delta in radians for the whole frame.
    pub look: [f32; 2],
    pub sprint: bool,
    pub crouch: bool,
    pub lean: f32,
    /// Press edge, not the held state.
    pub jump: bool,
}

fn approach(current: f32, target: f32, amount: f32) -> f32 {
    current + (target - current).clamp(-amount, amount)
}

fn ease(x: f32) -> f32 {
    x * x * (3. - 2. * x)
}

pub struct Player {
    pub settings: ControllerSettings,
    pub feet: Vec3,
    pub yaw: f32,
    pub pitch: f32,
    velocity: Vec3,
    grounded: bool,
    crouch: f32,
    ducking: bool,
    lean: f32,
    sprint_fraction: f32,
    stride: f32,
    bob: f32,
    landing: f32,
    eye_offset: Vec3,
    hip_turn: f32,
}

impl Player {
    fn new(feet: Vec3, yaw: f32, settings: ControllerSettings) -> Self {
        Self {
            settings,
            feet,
            yaw,
            pitch: 0.,
            velocity: [0.; 3],
            grounded: true,
            crouch: 0.,
            ducking: false,
            lean: 0.,
            sprint_fraction: 0.,
            stride: 0.,
            bob: 0.,
            landing: 0.,
            eye_offset: [0.; 3],
            hip_turn: 0.,
        }
    }
    pub fn grounded(&self) -> bool {
        self.grounded
    }
    pub fn speed(&self) -> f32 {
        self.velocity[0].hypot(self.velocity[2])
    }
    pub fn moving_backwards(&self) -> bool {
        let (s, c) = self.yaw.sin_cos();
        s * self.velocity[0] - c * self.velocity[2] < -self.speed() * 0.35
    }
    pub fn height(&self) -> f32 {
        STANDING - (STANDING - CROUCHED) * ease(self.crouch)
    }
    pub fn leaning(&self) -> f32 {
        self.lean.signum() * ease(self.lean.abs())
    }
    pub fn sprinting(&self) -> bool {
        self.sprint_fraction > 0.
    }
    pub fn crouching(&self) -> bool {
        self.crouch > 0.
    }
    pub fn ducking(&self) -> bool {
        self.ducking
    }
    pub fn crouch_weight(&self) -> f32 {
        ease(self.crouch)
    }
    pub fn camera(&self) -> Camera {
        Camera {
            position: add(
                add(self.feet, [0., self.height() - 0.16, 0.]),
                self.eye_offset,
            ),
            yaw: self.yaw,
            pitch: self.pitch,
            roll: self.leaning() * self.settings[LeanAngle].to_radians(),
        }
    }

    fn stance(&mut self, near: &[&Collider], input: PlayerInput, dt: f32) {
        let must_duck = self.crouching() && near.iter().any(|b| b.blocks(self.feet, STANDING));
        self.ducking = input.crouch || must_duck;
        let target = if self.ducking { 1. } else { 0. };
        self.crouch = approach(self.crouch, target, dt / self.settings[CrouchTime]);
        self.lean = approach(
            self.lean,
            input.lean.clamp(-1., 1.),
            dt / self.settings[LeanTime],
        );
    }

    fn accelerate(&mut self, input: PlayerInput, dt: f32) {
        let [x, z] = input.movement;
        let length = x.hypot(z);
        let restricted = self.crouching() || self.lean != 0.;
        let sprint = input.sprint && !restricted && length > 0.;
        if !sprint {
            self.sprint_fraction = 0.;
        } else if self.grounded {
            self.sprint_fraction = (self.sprint_fraction + dt / self.settings[SprintRamp]).min(1.);
        }
        let walk = self.settings[WalkSpeed];
        let speed = walk
            + (self.settings[CrouchSpeed] - walk) * ease(self.crouch)
            + (self.settings[SprintSpeed] - walk) * self.sprint_fraction;
        if !self.grounded {
            if length > 0. {
                self.steer_in_air(self.yaw + x.atan2(z), speed * length.min(1.), dt);
            }
            return;
        }
        let (sin, cos) = self.yaw.sin_cos();
        let k = speed / length.max(1.);
        let dx = (x * cos + z * sin) * k - self.velocity[0];
        let dz = (x * sin - z * cos) * k - self.velocity[2];
        let rate = if length == 0. {
            self.settings[Braking]
        } else {
            self.settings[Acceleration]
        };
        let fraction = (rate * dt / dx.hypot(dz).max(EPS)).min(1.);
        self.velocity[0] += dx * fraction;
        self.velocity[2] += dz * fraction;
        if restricted && self.speed() > walk {
            let ratio = walk / self.speed();
            self.velocity[0] *= ratio;
            self.velocity[2] *= ratio;
        }
    }

    fn steer_in_air(&mut self, target: f32, desired_speed: f32, dt: f32) {
        // Turn the velocity without braking. A standing jump can still build speed.
        let speed = self.speed();
        let heading = self.velocity[0].atan2(-self.velocity[2]);
        let (sin, cos) = (target - heading).sin_cos();
        let limit = self.settings[AirControl] * dt / speed.max(EPS);
        let turn = sin.atan2(cos).clamp(-limit, limit);
        let (sin, cos) = (heading + turn).sin_cos();
        let speed = speed + (desired_speed - speed).clamp(0., self.settings[AirControl] * dt);
        self.velocity[0] = sin * speed;
        self.velocity[2] = -cos * speed;
    }

    fn slide(&mut self, near: &[&Collider], axis: usize, dt: f32) {
        let d = self.velocity[axis] * dt;
        if d.abs() < 1e-8 {
            return;
        }
        let h = self.height();
        let mut next = self.feet;
        next[axis] += d;
        let mut blocked = false;
        for b in near {
            let Some((lo, hi)) = b.span(axis, self.feet, h, RADIUS) else {
                continue;
            };
            if next[axis] <= lo + EPS || next[axis] >= hi - EPS {
                continue;
            }
            if self.grounded
                && let Some((_, top)) = b.span(1, next, h, RADIUS)
                && top >= self.feet[1] - EPS
                && top <= self.feet[1] + STEP
            {
                next[1] = next[1].max(top);
                continue;
            }
            next[axis] = if d > 0. { lo } else { hi };
            blocked = true;
        }
        if next[1] > self.feet[1] + EPS && near.iter().any(|b| b.blocks(next, h)) {
            self.velocity[axis] = 0.;
            return;
        }
        if blocked {
            self.velocity[axis] = 0.;
        }
        self.feet = next;
    }

    fn vertical(&mut self, near: &[&Collider], dt: f32) {
        let y = self.feet[1];
        let mut floor = f32::NEG_INFINITY;
        let mut ceiling = f32::INFINITY;
        for b in near {
            if let Some((bottom, top)) = b.span(1, self.feet, self.height(), RADIUS) {
                if top <= y + EPS {
                    floor = floor.max(top);
                }
                if bottom >= y - EPS {
                    ceiling = ceiling.min(bottom);
                }
            }
        }
        let gravity = self.settings[Gravity];
        let next = y + self.velocity[1] * dt - 0.5 * gravity * dt * dt;
        self.velocity[1] = (self.velocity[1] - gravity * dt).max(-32.);
        if next >= ceiling {
            self.feet[1] = ceiling;
            self.velocity[1] = 0.;
            self.grounded = false;
        } else if next <= floor || self.grounded && y - floor <= STEP {
            if !self.grounded {
                self.landing = (self.velocity[1].abs() * 0.0025).min(0.018);
            }
            self.feet[1] = floor;
            self.velocity[1] = 0.;
            self.grounded = true;
        } else {
            self.feet[1] = next;
            self.grounded = false;
        }
    }

    fn animate(&mut self, dt: f32) {
        let speed = self.speed();
        let (s, c) = self.yaw.sin_cos();
        let lateral = (c * self.velocity[0] + s * self.velocity[2]) / speed.max(0.35);
        let turn = if self.moving_backwards() {
            -lateral
        } else {
            lateral
        };
        self.hip_turn = approach(self.hip_turn, turn * 0.95, dt * 6.);
        let gait = (speed / self.settings[WalkSpeed]).min(1.);
        let amplitude = if self.grounded {
            self.stride = (self.stride
                + dt * speed * (2.35 + self.crouch * 0.7) * self.settings[BobCadence] / 100.)
                % std::f32::consts::TAU;
            (0.006 - 0.003 * self.crouch + 0.004 * self.sprint_fraction)
                * gait
                * self.settings[BobStrength]
                / 100.
        } else {
            0.
        };
        self.bob = approach(self.bob, amplitude, dt * 0.085);
        self.landing = approach(self.landing, 0., dt * 0.09);
    }

    fn position_eye(&mut self, near: &[&Collider]) {
        let lean = self.leaning();
        let reach = self.settings[LeanReach];
        let side = reach * lean + self.bob * 0.55 * self.stride.sin();
        let lift = self.bob * (2. * self.stride).sin() - 0.15 * reach * lean * lean - self.landing;
        // Pivot the eye ahead of the collar when bending the neck, within the wall probe.
        let forward = 0.34 * ease((-self.pitch / LOOK_DOWN).clamp(0., 1.));
        let offset = [
            self.yaw.cos() * side + self.yaw.sin() * forward,
            lift,
            self.yaw.sin() * side - self.yaw.cos() * forward,
        ];
        let eye = add(self.feet, [0., self.height() - 0.16, 0.]);
        let limit = near
            .iter()
            .map(|b| b.eye_limit(eye, offset))
            .fold(1., f32::min);
        self.eye_offset = mul(offset, limit);
    }
}

struct Gesture {
    sample: Sample,
    duration: f32,
    door: Option<usize>,
    contact: Option<(Vector, Vector)>,
}

fn default_body() -> Result<Object, String> {
    static BODY: OnceLock<Result<Arc<Model>, String>> = OnceLock::new();
    let asset = BODY
        .get_or_init(|| {
            Model::parse(include_bytes!("../scenes/models/field_body.glb")).map(Arc::new)
        })
        .clone()?;
    let clip = asset.clip("Idle").unwrap_or(0);
    Ok(Object {
        id: "player.body".into(),
        group: "Player".into(),
        name: "Field operator".into(),
        kind: Kind::Model,
        position: [0.; 3],
        size: [1.; 3],
        rotation: [0.; 3],
        material: Material::Enamel,
        solid: false,
        open: false,
        model: Some(ModelRef {
            file: "models/field_body.glb".into(),
            first_person: true,
            clip,
            asset: Some(asset),
        }),
    })
}

pub struct Play {
    pub locomotion: crate::model::Playback,
    rig_index: usize,
    equipment: Equipment,
    gesture: Option<Gesture>,
    pub scene: Scene,
    pub player: Player,
    colliders: Vec<Collider>,
    pub revision: u64,
    spawn: Vec3,
    spawn_yaw: f32,
}

impl Play {
    pub fn at(scene: &Scene, mut point: Vec3, yaw: f32) -> Result<Self, String> {
        let colliders: Vec<_> = scene.objects.iter().filter_map(Collider::new).collect();
        let floor = colliders
            .iter()
            .filter_map(|b| b.span(1, point, STANDING, RADIUS))
            .map(|(_, top)| top)
            .filter(|y| (*y - point[1]).abs() <= STEP)
            .max_by(f32::total_cmp);
        if !point.iter().all(|v| v.is_finite()) || !yaw.is_finite() || floor.is_none() {
            return Err("Choose a clear spot on a floor".into());
        }
        point[1] = floor.unwrap();
        if colliders.iter().any(|b| b.blocks(point, STANDING)) {
            return Err("Not enough space to stand here".into());
        }
        let mut scene = scene.clone();
        let rig_index = if let Some(i) = scene.objects.iter().position(Object::first_person) {
            i
        } else {
            let mut body = default_body()?;
            while scene.index(&body.id).is_ok() {
                body.id.push('_');
            }
            scene.objects.push(body);
            scene.objects.len() - 1
        };
        let mut locomotion = crate::model::Playback::default();
        let link = scene.objects[rig_index].model.as_ref().unwrap();
        locomotion.current.clip = link
            .asset
            .as_ref()
            .and_then(|a| a.clip("Idle"))
            .unwrap_or(link.clip);
        Ok(Self {
            locomotion,
            rig_index,
            equipment: Equipment::default(),
            gesture: None,
            scene,
            player: Player::new(point, yaw, ControllerSettings::default()),
            colliders,
            revision: 0,
            spawn: point,
            spawn_yaw: yaw,
        })
    }

    pub fn below(scene: &Scene, camera: Camera) -> Result<Self, String> {
        let hit = scene
            .cast(camera.position, [0., -1., 0.])
            .ok_or("No ground below camera")?;
        Self::at(scene, hit.point, camera.yaw)
    }

    pub fn reset(&mut self) {
        self.gesture = None;
        self.equipment = Equipment::default();
        self.player = Player::new(self.spawn, self.spawn_yaw, self.player.settings);
        self.locomotion = crate::model::Playback::default();
        self.animate_body(0.13);
    }
    pub fn equip(&mut self, item: Option<Item>) -> Result<(), String> {
        if let Some(item) = item {
            if !self.scene.objects[self.rig_index]
                .model
                .as_ref()
                .is_some_and(ModelRef::is_body)
            {
                return Err("Carrying items requires the AtomicBody rig".into());
            }
            item.asset()?;
        }
        self.equipment.selected = item;
        Ok(())
    }

    pub fn equipped(&self) -> Option<Item> {
        self.equipment.selected
    }

    fn animate_body(&mut self, dt: f32) {
        if let Some(link) = &self.scene.objects[self.rig_index].model
            && let Some(model) = &link.asset
        {
            self.locomotion.advance(model, link.clip, &self.player, dt);
        }
        self.equipment.advance(dt, self.gesture.is_some());
        if self.equipment.held.is_some() {
            return;
        }
        if let Some(g) = &mut self.gesture {
            g.sample.seconds += dt;
            let contact = if g.sample.seconds >= g.duration * 0.4 {
                g.door.take()
            } else {
                None
            };
            if g.sample.seconds >= g.duration {
                self.gesture = None;
            }
            if let Some(i) = contact
                && self.door() == Some(i)
                && self.clear_to_toggle(i)
            {
                self.toggle(i);
            }
        }
    }

    pub fn body_pose(&self, placement: Mat4) -> BodyPose {
        let p = &self.player;
        let side = p.eye_offset[0] * p.yaw.cos() + p.eye_offset[2] * p.yaw.sin();
        BodyPose {
            hip_turn: p.hip_turn,
            lean: if p.lean == 0. {
                0.
            } else {
                (side / 0.61).atan()
            },
            carry: self.equipment.held.map(|item| CarryPose {
                item,
                weight: ease(self.equipment.lift),
                aim: (0.8 * p.pitch).clamp(-1.18, 1.15) + self.carry_lift(),
            }),
            gesture: self
                .gesture
                .as_ref()
                .filter(|_| self.equipment.held.is_none())
                .map(|g| {
                    let phase = g.sample.seconds / g.duration;
                    let weight = ease((phase.min(1. - phase) * 6.).clamp(0., 1.));
                    GesturePose {
                        sample: g.sample,
                        contact_weight: ease(((phase - 0.035) / 0.27).clamp(0., 1.))
                            * ease(((0.72 - phase) / 0.27).clamp(0., 1.)),
                        weight,
                        aim: p.pitch.clamp(-0.95, 0.95),
                        contact: g.contact.map(|(point, normal)| {
                            (
                                placement.inverse().transform_point3(point),
                                placement.transpose().transform_vector3(normal).normalize(),
                            )
                        }),
                    }
                }),
        }
    }

    // The walk and sprint clips lower the shoulders. Blend the compensation
    // on the same clock as the torso, even when changing stance mid-stride.
    fn carry_lift(&self) -> f32 {
        let Some(model) = self.scene.objects[self.rig_index]
            .model
            .as_ref()
            .and_then(|m| m.asset.as_ref())
        else {
            return 0.;
        };
        let lift = |s: Sample| match model.clips.get(s.clip).map(|c| c.name.as_str()) {
            Some("Walk") => 0.08,
            Some("Sprint") => 0.26,
            Some("Crouch" | "CrouchWalk") => -0.01,
            _ => 0.,
        };
        let target = lift(self.locomotion.current);
        self.locomotion.fade.map_or(target, |(from, weight)| {
            lift(from) * (1. - weight) + target * weight
        })
    }

    fn gesture(
        &mut self,
        name: &str,
        door: Option<usize>,
        contact: Option<(Vector, Vector)>,
    ) -> bool {
        if self.gesture.is_some() {
            return false;
        }
        let Some(link) = &self.scene.objects[self.rig_index].model else {
            return false;
        };
        if !link.is_body() {
            return false;
        }
        let asset = link.asset.as_ref().unwrap();
        let Some(clip) = asset.clip(name) else {
            return false;
        };
        let duration = asset.clips[clip].duration;
        if duration <= 0. {
            return false;
        }
        self.gesture = Some(Gesture {
            sample: Sample { clip, seconds: 0. },
            duration,
            door,
            contact,
        });
        true
    }

    pub fn punch(&mut self) -> bool {
        self.equipped().is_none()
            && self.equipment.held.is_none()
            && self.gesture("Punch", None, None)
    }

    pub fn step(&mut self, seconds: f32, input: PlayerInput) {
        let p = &mut self.player;
        p.yaw = (p.yaw + input.look[0]).rem_euclid(std::f32::consts::TAU);
        p.pitch = (p.pitch + input.look[1]).clamp(-LOOK_DOWN, 1.54);
        let frame = seconds.clamp(0., 0.1);
        let steps = (frame * 120.).ceil() as usize;
        let dt = frame / steps.max(1) as f32;
        let near: Vec<_> = self.colliders.iter().filter(|b| b.nearby(p.feet)).collect();
        for i in 0..steps {
            p.stance(&near, input, dt);
            if i == 0 && input.jump && p.grounded && p.settings[JumpHeight] > 0. {
                p.velocity[1] = (2. * p.settings[Gravity] * p.settings[JumpHeight]).sqrt();
                p.grounded = false;
            }
            p.accelerate(input, dt);
            p.slide(&near, 0, dt);
            p.slide(&near, 2, dt);
            p.vertical(&near, dt);
            p.animate(dt);
        }
        p.position_eye(&near);
        if p.feet[1] < self.spawn[1] - 50. {
            self.reset();
        }
        self.animate_body(frame);
    }

    pub fn door(&self) -> Option<usize> {
        let c = self.player.camera();
        let hit = self.scene.cast(c.position, c.basis().1)?;
        (hit.distance <= 2.6 && self.scene.objects[hit.index].kind == Kind::Door)
            .then_some(hit.index)
    }

    pub fn interact(&mut self) -> Result<(), String> {
        if self.gesture.is_some() {
            return Ok(());
        }
        let index = self.door().ok_or("Face a nearby door")?;
        if !self.clear_to_toggle(index) {
            return Err("Step away from the door".into());
        }
        let camera = self.player.camera();
        let (right, dir) = camera.basis();
        let (distance, normal) = self.scene.objects[index].ray(camera.position, dir).unwrap();
        let point = Vector::from_array(camera.position) + Vector::from_array(dir) * distance;
        let n = Vector::from_array(normal);
        let offset = Vector::from_array(right) * 0.1 - Vector::Y * (0.12 * distance).min(0.13);
        let target = point + offset - n * n.dot(offset) + n * 0.035;
        if !self.gesture("Reach", Some(index), Some((target, n))) {
            self.toggle(index);
        }
        Ok(())
    }
    fn clear_to_toggle(&self, index: usize) -> bool {
        let mut door = self.scene.objects[index].clone();
        door.open = !door.open;
        !Collider::new(&door).is_some_and(|b| b.blocks(self.player.feet, self.player.height()))
    }
    fn toggle(&mut self, index: usize) {
        self.scene.objects[index].open = !self.scene.objects[index].open;
        self.colliders = self
            .scene
            .objects
            .iter()
            .filter_map(Collider::new)
            .collect();
        self.revision += 1;
    }
}
