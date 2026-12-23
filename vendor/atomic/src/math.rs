use crate::scene::Vec3;

pub const AXES: [Vec3; 3] = [[1., 0., 0.], [0., 1., 0.], [0., 0., 1.]];
pub fn add(a: Vec3, b: Vec3) -> Vec3 {
    std::array::from_fn(|i| a[i] + b[i])
}
pub fn sub(a: Vec3, b: Vec3) -> Vec3 {
    std::array::from_fn(|i| a[i] - b[i])
}
pub fn mul(a: Vec3, k: f32) -> Vec3 {
    a.map(|v| v * k)
}
pub fn dot(a: Vec3, b: Vec3) -> f32 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}
pub fn cross(a: Vec3, b: Vec3) -> Vec3 {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}

/// Columns are local axes in world space. Apply X, then Y, then Z.
#[derive(Clone, Copy, Debug)]
pub struct Rotation(pub [Vec3; 3]);

impl Rotation {
    pub fn from_degrees(angles: Vec3) -> Self {
        if angles == [0.; 3] {
            return Self(AXES);
        }
        let [(sx, cx), (sy, cy), (sz, cz)] = angles.map(|a| a.to_radians().sin_cos());
        Self([
            [cy * cz, cy * sz, -sy],
            [sx * sy * cz - cx * sz, sx * sy * sz + cx * cz, sx * cy],
            [cx * sy * cz + sx * sz, cx * sy * sz - sx * cz, cx * cy],
        ])
    }
    pub fn apply(self, v: Vec3) -> Vec3 {
        let [x, y, z] = self.0;
        add(add(mul(x, v[0]), mul(y, v[1])), mul(z, v[2]))
    }
    pub fn inverse(self, v: Vec3) -> Vec3 {
        self.0.map(|axis| dot(axis, v))
    }
    pub fn extent(self, half_size: Vec3, axis: Vec3) -> f32 {
        dot(self.inverse(axis).map(f32::abs), half_size)
    }

    pub fn rotate_local(self, axis: usize, angle: f32) -> Vec3 {
        let (sin, cos) = angle.sin_cos();
        let mut cols = self.0;
        let (a, b) = ((axis + 1) % 3, (axis + 2) % 3);
        cols[a] = add(mul(self.0[a], cos), mul(self.0[b], sin));
        cols[b] = sub(mul(self.0[b], cos), mul(self.0[a], sin));
        let [x, y, z] = cols;
        let flat = x[0].hypot(x[1]);
        let pitch = (-x[2]).atan2(flat);
        let angles = if flat > 1e-5 {
            [y[2].atan2(z[2]), pitch, x[1].atan2(x[0])]
        } else {
            [(-z[1]).atan2(y[1]), pitch, 0.]
        };
        angles.map(f32::to_degrees)
    }
}
