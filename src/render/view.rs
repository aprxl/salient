//! What the current camera can see, for culling and levels of detail.

use crate::camera::Eye;

pub struct Culler {
    rows: [[f32; 4]; 4],
    eye: [f32; 3],
    pub focal: f32,
}

impl Culler {
    pub fn new(eye: &Eye, focal: f32) -> Self {
        Self {
            rows: std::array::from_fn(|r| std::array::from_fn(|c| eye.view_proj[c][r])),
            eye: eye.position,
            focal,
        }
    }

    /// Whether any of the box may be on screen.
    pub fn sees(&self, lo: [f32; 3], hi: [f32; 3]) -> bool {
        // Outside only if every corner is beyond the same side plane.
        let mut outside = [true; 5];
        for i in 0..8 {
            let p = [
                if i & 1 == 0 { lo[0] } else { hi[0] },
                if i & 2 == 0 { lo[1] } else { hi[1] },
                if i & 4 == 0 { lo[2] } else { hi[2] },
            ];
            let clip: [f32; 4] = std::array::from_fn(|r| {
                let row = self.rows[r];
                row[0] * p[0] + row[1] * p[1] + row[2] * p[2] + row[3]
            });
            let [x, y, _, w] = clip;
            for (out, inside) in outside
                .iter_mut()
                .zip([x >= -w, x <= w, y >= -w, y <= w, w > 0.])
            {
                *out &= !inside;
            }
        }
        !outside.contains(&true)
    }

    /// Distance from the eye to the nearest point of the box.
    pub fn distance(&self, lo: [f32; 3], hi: [f32; 3]) -> f32 {
        let d: [f32; 3] =
            std::array::from_fn(|a| self.eye[a] - self.eye[a].clamp(lo[a], hi[a].max(lo[a])));
        (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt()
    }
}
