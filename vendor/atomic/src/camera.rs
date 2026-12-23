use crate::math::{add, cross, dot, mul, sub};
const MAX_DELTA: f32 = 0.05;
pub const FOV_Y: f32 = 64_f32.to_radians();
#[derive(Debug, Clone, Copy, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Camera {
    pub position: [f32; 3],
    pub yaw: f32,
    pub pitch: f32,
    #[serde(default, skip_serializing_if = "zero_roll")]
    pub roll: f32,
}
fn zero_roll(v: &f32) -> bool {
    *v == 0.
}

impl Default for Camera {
    fn default() -> Self {
        Self {
            position: [0., 2., 6.],
            yaw: 0.,
            pitch: -0.15,
            roll: 0.,
        }
    }
}

impl Camera {
    pub fn basis(&self) -> ([f32; 3], [f32; 3]) {
        let (sin, cos) = self.yaw.sin_cos();
        let (rise, flat) = self.pitch.sin_cos();
        let forward = [sin * flat, rise, -cos * flat];
        let horizontal = [cos, 0., sin];
        let (s, c) = self.roll.sin_cos();
        (
            sub(mul(horizontal, c), mul(cross(horizontal, forward), s)),
            forward,
        )
    }

    pub fn ray(&self, uv: [f32; 2], aspect: f32) -> [f32; 3] {
        let (right, forward) = self.basis();
        let up = cross(right, forward);
        let half = (FOV_Y * 0.5).tan();
        let x = (2. * uv[0] - 1.) * half * aspect;
        let y = (1. - 2. * uv[1]) * half;
        let length = (1. + x * x + y * y).sqrt();
        mul(add(forward, add(mul(right, x), mul(up, y))), 1. / length)
    }

    pub fn project(&self, point: [f32; 3], area: [f32; 4]) -> Option<[f32; 2]> {
        let [x, y, w, h] = area;
        let (right, forward) = self.basis();
        let offset = sub(point, self.position);
        let z = dot(offset, forward);
        if z <= 0.035 {
            return None;
        }
        let scale = h / (2. * z * (FOV_Y * 0.5).tan());
        Some([
            x + w * 0.5 + dot(offset, right) * scale,
            y + h * 0.5 - dot(offset, cross(right, forward)) * scale,
        ])
    }

    pub fn step(&mut self, seconds: f32, movement: [f32; 3], boost: bool, look: [f32; 2]) {
        self.yaw = (self.yaw + look[0]).rem_euclid(std::f32::consts::TAU);
        self.pitch = (self.pitch + look[1]).clamp(-1.56, 1.56);
        let (right, forward) = self.basis();
        let [strafe, up, fly] = movement;
        let delta = [
            strafe * right[0] + fly * forward[0],
            up + fly * forward[1],
            strafe * right[2] + fly * forward[2],
        ];
        let length = delta.iter().map(|n| n * n).sum::<f32>().sqrt();
        let speed = if boost { 13. } else { 4.5 };
        let distance = seconds.min(MAX_DELTA) * speed / length.max(1.);
        for (pos, step) in self.position.iter_mut().zip(delta) {
            *pos += step * distance;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn origin() -> Camera {
        Camera {
            position: [0.; 3],
            yaw: 0.,
            pitch: 0.,
            roll: 0.,
        }
    }

    #[test]
    fn forward_follows_pitch_and_yaw() {
        let mut c = origin();
        c.step(
            0.05,
            [0., 0., 1.],
            false,
            [std::f32::consts::FRAC_PI_2, 0.6],
        );
        assert!(c.position[0] > 0.18 && c.position[1] > 0.12);
        assert!(c.position[2].abs() < 0.0001);
    }

    #[test]
    fn diagonal_flight_is_frame_rate_independent() {
        for fps in [30, 60, 120] {
            let mut c = origin();
            for _ in 0..fps {
                c.step(1. / fps as f32, [1.; 3], false, [0.; 2]);
            }
            let [x, y, z] = c.position;
            assert!((x.hypot(y).hypot(z) - 4.5).abs() < 0.0001);
        }
    }

    #[test]
    fn vertical_boost_ignores_pitch_and_bounds_stalls() {
        let mut c = origin();
        c.step(10., [0., -1., 0.], true, [0., 80.]);
        assert!((c.position[1] + 0.65).abs() < 0.0001);
        assert!(c.pitch < std::f32::consts::FRAC_PI_2);
    }
}
