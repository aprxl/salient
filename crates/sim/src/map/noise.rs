//! Seeded gradient noise built from `+ - * floor sqrt` only, so it gives the
//! same bits on every platform (no libm trigonometry or powers).

/// Sixteen evenly spread unit vectors, written out to avoid `sin`/`cos`.
const GRADIENTS: [[f32; 2]; 16] = [
    [1.0, 0.0],
    [0.923_879_5, 0.382_683_43],
    [0.707_106_77, 0.707_106_77],
    [0.382_683_43, 0.923_879_5],
    [0.0, 1.0],
    [-0.382_683_43, 0.923_879_5],
    [-0.707_106_77, 0.707_106_77],
    [-0.923_879_5, 0.382_683_43],
    [-1.0, 0.0],
    [-0.923_879_5, -0.382_683_43],
    [-0.707_106_77, -0.707_106_77],
    [-0.382_683_43, -0.923_879_5],
    [0.0, -1.0],
    [0.382_683_43, -0.923_879_5],
    [0.707_106_77, -0.707_106_77],
    [0.923_879_5, -0.382_683_43],
];

#[derive(Clone, Copy)]
pub(super) struct Noise(pub u32);

pub(super) fn smoothstep(low: f32, high: f32, x: f32) -> f32 {
    let t = ((x - low) / (high - low)).clamp(0., 1.);
    t * t * (3. - 2. * t)
}

impl Noise {
    fn corner(self, ix: i32, iy: i32, dx: f32, dy: f32) -> f32 {
        let mut h = self.0 ^ (ix as u32).wrapping_mul(0x8DA6_B343);
        h ^= (iy as u32).wrapping_mul(0xD816_3841);
        h = (h ^ (h >> 15)).wrapping_mul(0x2C1B_3C6D);
        h = (h ^ (h >> 12)).wrapping_mul(0x297A_2D39);
        let g = GRADIENTS[(h >> 28) as usize];
        g[0] * dx + g[1] * dy
    }

    /// Gradient noise, roughly in -1..1.
    pub fn at(self, x: f32, y: f32) -> f32 {
        let (fx, fy) = (x.floor(), y.floor());
        let (ix, iy) = (fx as i32, fy as i32);
        let (dx, dy) = (x - fx, y - fy);
        let fade = |t: f32| t * t * t * (t * (t * 6. - 15.) + 10.);
        let (u, v) = (fade(dx), fade(dy));
        let a = self.corner(ix, iy, dx, dy);
        let b = self.corner(ix + 1, iy, dx - 1., dy);
        let c = self.corner(ix, iy + 1, dx, dy - 1.);
        let d = self.corner(ix + 1, iy + 1, dx - 1., dy - 1.);
        let top = a + (b - a) * u;
        let bottom = c + (d - c) * u;
        (top + (bottom - top) * v) * 1.5
    }

    /// Fractal sum, roughly in -1..1. Each octave is rotated so the lattice
    /// never lines up with the map's axes.
    pub fn fbm(self, x: f32, y: f32, octaves: u32) -> f32 {
        let (mut x, mut y) = (0.8 * x - 0.6 * y, 0.6 * x + 0.8 * y);
        let (mut sum, mut amplitude, mut total) = (0., 1., 0.);
        for octave in 0..octaves {
            sum += amplitude * Noise(self.0.wrapping_add(octave * 101)).at(x, y);
            total += amplitude;
            amplitude *= 0.5;
            (x, y) = (1.6 * x - 1.2 * y + 17.3, 1.2 * x + 1.6 * y + 5.1);
        }
        sum / total
    }

    /// Sharp crests, in 0..1.
    pub fn ridged(self, x: f32, y: f32, octaves: u32) -> f32 {
        let (mut x, mut y) = (0.6 * x - 0.8 * y, 0.8 * x + 0.6 * y);
        let (mut sum, mut amplitude, mut total) = (0., 1., 0.);
        for octave in 0..octaves {
            let n = 1.
                - Noise(self.0.wrapping_add(octave * 131))
                    .at(x, y)
                    .abs()
                    .min(1.);
            sum += amplitude * n * n;
            total += amplitude;
            amplitude *= 0.5;
            (x, y) = (1.6 * x - 1.2 * y + 9.7, 1.2 * x + 1.6 * y + 3.3);
        }
        sum / total
    }
}
