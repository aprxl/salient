use crate::math::{AXES, cross, dot, mul, sub};
use crate::scene::{Bounds, Object, Vec3};

pub const RADIUS: f32 = 0.27;
pub const EPS: f32 = 0.0001;

// Each separating axis restricts the interval in which the player's
// upright box overlaps a rotated box. Axis-aligned solids take the fast path.
#[derive(Clone, Copy)]
struct Plane {
    n: Vec3,
    extent: f32,
}

pub struct Collider {
    bounds: Bounds,
    center: Vec3,
    planes: Vec<Plane>,
}

impl Collider {
    pub fn new(o: &Object) -> Option<Self> {
        let bounds = o.collider()?;
        let (center, size) = o.solid_pose();
        let mut planes = vec![];
        if o.rotation != [0.; 3] {
            let r = o.orientation();
            let edges = AXES
                .into_iter()
                .flat_map(|axis| r.0.map(move |a| cross(a, axis)));
            for n in r.0.into_iter().chain(edges) {
                let length = dot(n, n).sqrt();
                if length < 1e-5 {
                    continue;
                }
                let n = mul(n, 1. / length);
                planes.push(Plane {
                    n,
                    extent: r.extent(mul(size, 0.5), n),
                });
            }
        }
        Some(Self {
            bounds,
            center,
            planes,
        })
    }

    pub fn nearby(&self, p: Vec3) -> bool {
        (0..3).all(|i| self.bounds.min[i] < p[i] + 4. && self.bounds.max[i] > p[i] - 4.)
    }

    /// The forbidden range for the feet along one axis with the others held fixed.
    pub fn span(&self, axis: usize, feet: Vec3, height: f32, radius: f32) -> Option<(f32, f32)> {
        let min = [radius, height, radius];
        let max = [radius, 0., radius];
        let mut low = self.bounds.min[axis] - min[axis];
        let mut high = self.bounds.max[axis] + max[axis];
        for i in 0..3 {
            if i != axis
                && (feet[i] <= self.bounds.min[i] - min[i] + EPS
                    || feet[i] >= self.bounds.max[i] + max[i] - EPS)
            {
                return None;
            }
        }
        if self.planes.is_empty() {
            return Some((low, high));
        }
        let mut relative = sub(feet, self.center);
        relative[1] += height * 0.5;
        relative[axis] -= feet[axis];
        for &Plane { n, extent } in &self.planes {
            let reach = extent + radius * (n[0].abs() + n[2].abs()) + 0.5 * height * n[1].abs();
            let center = -dot(n, relative);
            if n[axis].abs() < 1e-6 {
                if center.abs() >= reach - EPS {
                    return None;
                }
            } else {
                let middle = center / n[axis];
                let half = reach / n[axis].abs();
                low = low.max(middle - half);
                high = high.min(middle + half);
                if high <= low + EPS {
                    return None;
                }
            }
        }
        Some((low, high))
    }
    pub fn blocks(&self, p: Vec3, h: f32) -> bool {
        self.span(1, p, h, RADIUS)
            .is_some_and(|(lo, hi)| p[1] > lo + EPS && p[1] < hi - EPS)
    }

    // Clip the camera segment against a slightly padded solid.
    pub fn eye_limit(&self, origin: Vec3, dir: Vec3) -> f32 {
        let mut enter = 0.0_f32;
        let mut exit = 1.0_f32;
        let offset = sub(origin, self.center);
        let half = mul(sub(self.bounds.max, self.bounds.min), 0.5);
        let world = (0..3).map(|i| Plane {
            n: AXES[i],
            extent: half[i],
        });
        for Plane { n, extent } in world.chain(self.planes.iter().copied()) {
            let x = dot(n, offset);
            let d = dot(n, dir);
            let e = extent + 0.065;
            if d.abs() < 1e-6 {
                if x.abs() > e {
                    return 1.;
                }
            } else {
                let a = (-e - x) / d;
                let b = (e - x) / d;
                enter = enter.max(a.min(b));
                exit = exit.min(a.max(b));
                if exit < enter {
                    return 1.;
                }
            }
        }
        enter
    }
}
