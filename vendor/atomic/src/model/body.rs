use super::{Sample, animation::Transform};
use crate::equipment::Item;
use glam::{Mat4, Quat, Vec3};

/// Per-frame offsets to a locomotion pose. Distances are in the actor's local space.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct BodyPose {
    pub lean: f32,
    pub hip_turn: f32,
    pub gesture: Option<GesturePose>,
    pub carry: Option<CarryPose>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CarryPose {
    pub item: Item,
    pub weight: f32,
    pub aim: f32,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GesturePose {
    pub sample: Sample,
    pub weight: f32,
    pub aim: f32,
    pub contact: Option<(Vec3, Vec3)>,
    pub contact_weight: f32,
}

#[derive(Debug)]
pub(super) struct BodyRig {
    pelvis: usize,
    spine: usize,
    upper: usize,
    elbow: usize,
    pub(super) wrist: usize,
    arm: Vec<usize>,
    fingers: Vec<usize>,
    grip: Vec<(usize, Quat, Quat)>,
}

impl BodyRig {
    pub fn from_nodes(
        nodes: &[gltf::Node<'_>],
        order: &[(usize, Option<usize>)],
    ) -> Result<Option<Self>, String> {
        if !order
            .iter()
            .any(|(i, _)| nodes[*i].name() == Some("AtomicBody"))
        {
            return Ok(None);
        }
        let joint = |name: &str| {
            order
                .iter()
                .map(|(i, _)| *i)
                .find(|&i| nodes[i].name() == Some(name))
                .ok_or_else(|| format!("AtomicBody needs a {name} joint"))
        };
        let upper = joint("UpperArm.R")?;
        let elbow = joint("Forearm.R")?;
        let wrist = joint("Hand.R")?;
        let mut arm = vec![];
        let mut fingers = vec![];
        for &(i, parent) in order {
            if i == upper || parent.is_some_and(|p| arm.contains(&p)) {
                arm.push(i);
            }
            if parent.is_some_and(|p| p == wrist || fingers.contains(&p)) {
                fingers.push(i);
            }
        }
        if !arm.contains(&elbow) || !arm.contains(&wrist) {
            return Err("Broken AtomicBody right arm chain".into());
        }
        // AtomicBody fingers are straight in bind space. Leave the index
        // extended alongside the compact prop and curl it for the bar.
        let mut grip = Vec::new();
        for &i in &fingers {
            let Some(name) = nodes[i].name() else {
                continue;
            };
            if name.starts_with("Thumb.") {
                let thumb = Quat::from_rotation_x(-0.48) * Quat::from_rotation_y(0.38);
                let pistol = if name.starts_with("Thumb.01.") {
                    Quat::from_rotation_x(-0.65) * Quat::from_rotation_y(1.05)
                } else {
                    Quat::from_rotation_y(-1.32)
                };
                grip.push((i, thumb, pistol));
            } else if let Some(angle) = match name.split('.').nth(1) {
                Some("01") => Some(0.85),
                Some("02") => Some(1.16),
                Some("03") => Some(0.72),
                _ => None,
            } {
                let curl = Quat::from_rotation_y(angle);
                let pistol = if name.starts_with("Index.") {
                    Quat::from_rotation_y(0.06)
                } else {
                    Quat::from_rotation_y(angle * 0.87)
                };
                grip.push((i, curl, pistol));
            }
        }
        Ok(Some(Self {
            pelvis: joint("Pelvis")?,
            spine: joint("Spine")?,
            upper,
            elbow,
            wrist,
            arm,
            fingers,
            grip,
        }))
    }

    pub fn apply(&self, local: &mut [Transform], action: &[Transform], pose: BodyPose) {
        // The exported armature's bone-local up axis is Z, forward is Y.
        let hips = Quat::from_rotation_z(-pose.hip_turn);
        local[self.pelvis].rotation = hips * local[self.pelvis].rotation;
        local[self.spine].rotation =
            hips.inverse() * Quat::from_rotation_y(pose.lean) * local[self.spine].rotation;
        if let Some(g) = pose.gesture {
            for &i in &self.arm {
                local[i].rotation = local[i].rotation.slerp(action[i].rotation, g.weight);
                local[i].translation = local[i].translation.lerp(action[i].translation, g.weight);
            }
            local[self.upper].rotation =
                Quat::from_rotation_x(g.aim * g.weight) * local[self.upper].rotation;
        } else if let Some(c) = pose.carry {
            let mut blend = |i: usize, target| {
                local[i].rotation = local[i].rotation.slerp(target, c.weight);
            };
            let bar = c.item == Item::Crowbar;
            let (upper, elbow, wrist, turn) = if bar {
                (0.96, 1.22, -0.64, 0.04)
            } else {
                (1.16, 0.91, -0.52, 0.15)
            };
            blend(
                self.upper,
                Quat::from_rotation_x(c.aim)
                    * Quat::from_rotation_z(turn)
                    * Quat::from_rotation_x(upper),
            );
            blend(self.elbow, Quat::from_rotation_x(elbow));
            blend(
                self.wrist,
                Quat::from_rotation_x(wrist)
                    * Quat::from_rotation_y(if bar { 0.43 } else { 0.18 })
                    * Quat::from_rotation_z(if bar { -0.26 } else { 0. }),
            );
            for &(i, bar_grip, pistol_grip) in &self.grip {
                blend(i, if bar { bar_grip } else { pistol_grip });
            }
        }
    }

    /// Face the palm into the surface, then solve the arm to the base of the palm.
    pub fn reach(&self, global: &mut [Mat4], (target, normal): (Vec3, Vec3), weight: f32) {
        if weight <= 0. {
            return;
        }
        let shoulder = global[self.upper].w_axis.truncate();
        let elbow = global[self.elbow].w_axis.truncate();
        let wrist = global[self.wrist].w_axis.truncate();
        let upper_len = shoulder.distance(elbow);
        let fore_len = elbow.distance(wrist);
        if upper_len < 0.001 || fore_len < 0.001 {
            return;
        }
        let thumb = Vec3::new(-0.88, -0.47, 0.);
        let z = normal
            .cross(thumb)
            .try_normalize()
            .unwrap_or_else(|| normal.any_orthonormal_vector());
        let target_rotation = Quat::from_mat3(&glam::Mat3::from_cols(normal, z.cross(normal), z));
        let (_, original, _) = global[self.wrist].to_scale_rotation_translation();
        let turn = original.slerp(target_rotation, weight) * original.inverse();
        let offset = target + z * 0.085 - shoulder;
        let dir = offset.try_normalize().unwrap_or(Vec3::NEG_Z);
        let d = offset.length().clamp(
            (upper_len - fore_len).abs() + 0.0001,
            upper_len + fore_len - 0.0001,
        );
        let along = (upper_len * upper_len - fore_len * fore_len + d * d) / (2. * d);
        let pole = Vec3::new(0.52, -1., 0.15);
        let bend = (pole - dir * dir.dot(pole))
            .try_normalize()
            .unwrap_or_else(|| dir.any_orthonormal_vector());
        let target_elbow =
            dir * along + bend * (upper_len * upper_len - along * along).max(0.).sqrt();
        let target_fore = dir * d - target_elbow;
        let correct = |old: Vec3, new: Vec3| {
            let rotation = Quat::from_rotation_arc(old.normalize(), new.normalize());
            Mat4::from_quat(Quat::IDENTITY.slerp(rotation, weight))
        };
        let r1 = correct(elbow - shoulder, target_elbow);
        let r2 = correct(wrist - elbow, target_fore);
        let new_elbow = shoulder + r1.transform_vector3(elbow - shoulder);
        let new_wrist = new_elbow + r2.transform_vector3(wrist - elbow);
        let translate = Mat4::from_translation;
        global[self.upper] = translate(shoulder) * r1 * translate(-shoulder) * global[self.upper];
        global[self.elbow] = translate(new_elbow) * r2 * translate(-elbow) * global[self.elbow];
        let hand = translate(new_wrist) * Mat4::from_quat(turn) * translate(-wrist);
        global[self.wrist] = hand * global[self.wrist];
        for &i in &self.fingers {
            global[i] = hand * global[i];
        }
    }
}
