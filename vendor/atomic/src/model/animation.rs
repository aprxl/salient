use super::{BodyPose, Model};
use crate::simulation::Player;
use glam::{Mat4, Quat, Vec3, Vec4};
use gltf::animation::{Interpolation, Property};

#[derive(Clone, Copy, Debug)]
pub(super) struct Transform {
    pub translation: Vec3,
    pub rotation: Quat,
    pub scale: Vec3,
    pub matrix: Option<Mat4>,
}
impl Transform {
    fn matrix(self) -> Mat4 {
        self.matrix.unwrap_or_else(|| {
            Mat4::from_scale_rotation_translation(self.scale, self.rotation, self.translation)
        })
    }
}

#[derive(Debug)]
pub struct Clip {
    pub name: String,
    pub duration: f32,
    pub(super) tracks: Vec<Track>,
}

#[derive(Debug)]
pub(super) struct Track {
    pub node: usize,
    pub property: Property,
    pub interpolation: Interpolation,
    pub times: Vec<f32>,
    pub values: Vec<Vec4>,
}
impl Track {
    fn value(&self, t: f32) -> Vec4 {
        let end = self.times.partition_point(|&key| key <= t);
        let i = end.saturating_sub(1);
        let cubic = self.interpolation == Interpolation::CubicSpline;
        let a = self.values[if cubic { 3 * i + 1 } else { i }];
        if end == 0 || end == self.times.len() || self.interpolation == Interpolation::Step {
            return a;
        }
        let dt = self.times[end] - self.times[i];
        let f = (t - self.times[i]) / dt;
        if cubic {
            let b = self.values[3 * end + 1];
            let out = self.values[3 * i + 2] * dt;
            let incoming = self.values[3 * end] * dt;
            return a
                + (out
                    + ((b - a) * 3. - out * 2. - incoming + ((a - b) * 2. + out + incoming) * f)
                        * f)
                    * f;
        }
        let b = self.values[end];
        if self.property == Property::Rotation {
            let qa = Quat::from_array(a.to_array()).normalize();
            let qb = Quat::from_array(b.to_array()).normalize();
            return Vec4::from_array(qa.slerp(qb, f).to_array());
        }
        a.lerp(b, f)
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Sample {
    pub clip: usize,
    pub seconds: f32,
}

/// Scratch buffers belong to the instance, while meshes and clips are shared.
#[derive(Default)]
pub struct Pose {
    local: Vec<Transform>,
    previous: Vec<Transform>,
    global: Vec<Mat4>,
    matrices: Vec<Mat4>,
}

impl Model {
    /// Final wrist transform in actor space, before inverse bind matrices.
    pub fn right_hand(&self, pose: &Pose) -> Option<Mat4> {
        pose.global.get(self.body.as_ref()?.wrist).copied()
    }

    fn locals(&self, s: Sample, locals: &mut Vec<Transform>) {
        locals.clone_from(&self.rest);
        if let Some(clip) = self.clips.get(s.clip) {
            for track in &clip.tracks {
                let v = track.value(s.seconds);
                let node = &mut locals[track.node];
                match track.property {
                    Property::Translation => node.translation = v.truncate(),
                    Property::Scale => node.scale = v.truncate(),
                    Property::Rotation if v.length_squared() > 1e-10 => {
                        node.rotation = Quat::from_array(v.normalize().to_array())
                    }
                    _ => {}
                }
            }
        }
    }
    pub fn palette(&self, sample: Sample, fade: Option<(Sample, f32)>) -> Vec<Mat4> {
        let mut scratch = Pose::default();
        self.evaluate(sample, fade, &mut scratch);
        scratch.matrices
    }
    /// Evaluate joint space directly. Skinned primitives ignore their mesh node's transform.
    pub fn evaluate<'a>(
        &self,
        sample: Sample,
        fade: Option<(Sample, f32)>,
        scratch: &'a mut Pose,
    ) -> &'a [Mat4] {
        self.evaluate_body(sample, fade, BodyPose::default(), scratch)
    }

    pub fn evaluate_body<'a>(
        &self,
        sample: Sample,
        fade: Option<(Sample, f32)>,
        body: BodyPose,
        scratch: &'a mut Pose,
    ) -> &'a [Mat4] {
        let Pose {
            local,
            previous,
            global,
            matrices,
        } = scratch;
        self.locals(sample, local);
        if let Some((from, weight)) = fade {
            self.locals(from, previous);
            for (dst, src) in local.iter_mut().zip(previous.iter()) {
                dst.translation = src.translation.lerp(dst.translation, weight);
                dst.scale = src.scale.lerp(dst.scale, weight);
                dst.rotation = src.rotation.slerp(dst.rotation, weight);
            }
        }
        if let Some(rig) = &self.body {
            if let Some(g) = body.gesture {
                self.locals(g.sample, previous);
            }
            rig.apply(local, previous, body);
        }
        global.resize(local.len(), Mat4::IDENTITY);
        for &(i, parent) in &self.order {
            let m = local[i].matrix();
            global[i] = parent.map_or(m, |p| global[p] * m);
        }
        if let Some(rig) = &self.body
            && let Some(g) = body.gesture
            && let Some(point) = g.contact
        {
            rig.reach(global, point, g.contact_weight);
        }
        matrices.clear();
        matrices.extend(self.bindings.iter().map(|b| global[b.node] * b.inverse));
        matrices
    }
    pub fn looped(&self, clip: usize, time: f32) -> Sample {
        let d = self.clips.get(clip).map_or(0., |c| c.duration);
        Sample {
            clip,
            seconds: if d > 0. { time.rem_euclid(d) } else { 0. },
        }
    }
}

#[derive(Default, Debug)]
pub struct Playback {
    pub current: Sample,
    pub fade: Option<(Sample, f32)>,
}
impl Playback {
    pub fn advance(&mut self, model: &Model, default: usize, player: &Player, dt: f32) {
        let action = if model.body.is_some() && player.ducking() {
            if player.speed() > 0.08 && model.clip("CrouchWalk").is_some() {
                "CrouchWalk"
            } else {
                "Crouch"
            }
        } else if !player.grounded() {
            "Jump"
        } else if player.crouching() && model.body.is_none() {
            "Crouch"
        } else if player.speed() < 0.08 {
            "Idle"
        } else if player.sprinting() {
            "Sprint"
        } else {
            "Walk"
        };
        let clip = model.clip(action).unwrap_or(default);
        let crouch = |i: usize| {
            model
                .clips
                .get(i)
                .is_some_and(|c| c.name.starts_with("Crouch"))
        };
        let cycle_distance = |i: usize| match model.clips.get(i)?.name.as_str() {
            "Walk" => Some(0.65 / 0.38),
            "Sprint" => Some(0.8 / 0.34),
            "CrouchWalk" => Some(0.48 / 0.45),
            _ => None,
        };
        if self.current.clip != clip {
            // Changing gait must not restart a crouch transition or switch planted feet.
            let changing_stance = model.body.is_some()
                && self.fade.is_some_and(|(previous, _)| {
                    crouch(previous.clip) != crouch(clip)
                        && crouch(self.current.clip) == crouch(clip)
                });
            if !changing_stance {
                self.fade = Some((self.current, 0.));
            }
            let seconds = if model.body.is_some()
                && cycle_distance(clip).is_some()
                && cycle_distance(self.current.clip).is_some()
            {
                self.current.seconds / model.clips[self.current.clip].duration.max(0.001)
                    * model.clips[clip].duration
            } else {
                0.
            };
            self.current = Sample { clip, seconds };
        }
        let rate = if model.body.is_some()
            && let Some(distance) = cycle_distance(clip)
        {
            // The authored stance interval moves the foot back by exactly one step.
            let direction = if player.moving_backwards() { -1. } else { 1. };
            direction * player.speed() * model.clips[clip].duration / distance
        } else {
            match action {
                "Walk" => (player.speed() / 3.1).clamp(0.35, 1.8),
                "Sprint" => (player.speed() / 5.4).clamp(0.55, 1.8),
                "CrouchWalk" => (player.speed() / 1.55).clamp(0.35, 1.8),
                _ => 1.,
            }
        };
        let time = self.current.seconds + dt * rate;
        self.current = if action == "Jump"
            && model
                .clips
                .get(clip)
                .is_some_and(|c| c.name.eq_ignore_ascii_case("Jump"))
        {
            Sample {
                clip,
                seconds: time.min(model.clips[clip].duration),
            }
        } else {
            model.looped(clip, time)
        };
        if let Some((previous, f)) = &mut self.fade {
            *previous = model.looped(previous.clip, previous.seconds + dt);
            if model.body.is_some() && crouch(previous.clip) != crouch(clip) {
                *f = if crouch(clip) {
                    player.crouch_weight()
                } else {
                    1. - player.crouch_weight()
                };
            } else {
                *f += dt / 0.13;
            }
            if *f >= 1. {
                self.fade = None;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn step_linear_and_cubic_respect_nonzero_start_and_time_scale() {
        let mut track = Track {
            node: 0,
            property: Property::Translation,
            interpolation: Interpolation::Step,
            times: vec![1., 3.],
            values: vec![Vec4::ZERO, Vec4::X],
        };
        assert_eq!(track.value(0.), Vec4::ZERO);
        assert_eq!(track.value(2.), Vec4::ZERO);
        assert_eq!(track.value(3.), Vec4::X);
        assert_eq!(track.value(5.), Vec4::X);
        track.interpolation = Interpolation::Linear;
        assert_eq!(track.value(2.), Vec4::X * 0.5);
        track.interpolation = Interpolation::CubicSpline;
        track.values = vec![
            Vec4::ZERO,
            Vec4::ZERO,
            Vec4::X,
            Vec4::ZERO,
            Vec4::X,
            Vec4::ZERO,
        ];
        assert_eq!(track.value(2.), Vec4::X * 0.75);
        assert_eq!(track.value(3.), Vec4::X);
    }

    #[test]
    fn rotation_takes_the_short_path() {
        let track = Track {
            node: 0,
            property: Property::Rotation,
            interpolation: Interpolation::Linear,
            times: vec![0., 1.],
            values: vec![
                Vec4::W,
                -Vec4::from_array(Quat::from_rotation_y(1.).to_array()),
            ],
        };
        let result = Quat::from_array(track.value(0.5).to_array());
        assert!(result.abs_diff_eq(Quat::from_rotation_y(0.5), 0.0001));
    }
}
