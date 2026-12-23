//! A small software canvas for the interface's textures: anti-aliased shapes,
//! per-pixel shading and value noise. Straight (unmultiplied) alpha.

pub type Rgb = [u8; 3];

pub fn mix(a: Rgb, b: Rgb, t: f32) -> Rgb {
    let t = t.clamp(0., 1.);
    std::array::from_fn(|i| (f32::from(a[i]) + (f32::from(b[i]) - f32::from(a[i])) * t) as u8)
}

/// Lighten (above 1) or darken (below 1).
pub fn scale(a: Rgb, k: f32) -> Rgb {
    a.map(|c| (f32::from(c) * k).clamp(0., 255.) as u8)
}

fn hash(x: i32, y: i32, seed: u32) -> f32 {
    let mut h = (x as u32).wrapping_mul(0x9E37_79B9) ^ (y as u32).wrapping_mul(0x85EB_CA6B) ^ seed;
    h ^= h >> 15;
    h = h.wrapping_mul(0x2C1B_3C6D);
    h ^= h >> 13;
    (h >> 8) as f32 / (1 << 24) as f32
}

/// Smooth noise, 0 to 1.
pub fn noise(x: f32, y: f32, seed: u32) -> f32 {
    let (ix, iy) = (x.floor(), y.floor());
    let (fx, fy) = (x - ix, y - iy);
    let (fx, fy) = (fx * fx * (3. - 2. * fx), fy * fy * (3. - 2. * fy));
    let (ix, iy) = (ix as i32, iy as i32);
    let top = hash(ix, iy, seed) * (1. - fx) + hash(ix + 1, iy, seed) * fx;
    let bottom = hash(ix, iy + 1, seed) * (1. - fx) + hash(ix + 1, iy + 1, seed) * fx;
    top + (bottom - top) * fy
}

/// Signed distance to a rectangle `[x0, y0, x1, y1]` with rounded corners,
/// negative inside.
pub fn box_distance(x: f32, y: f32, r: [f32; 4], radius: f32) -> f32 {
    let qx = (r[0] + radius - x).max(x - (r[2] - radius));
    let qy = (r[1] + radius - y).max(y - (r[3] - radius));
    qx.max(0.).hypot(qy.max(0.)) + qx.max(qy).min(0.) - radius
}

pub struct Bitmap {
    pub width: usize,
    pub height: usize,
    pub data: Vec<u8>,
}

impl Bitmap {
    pub fn new(width: f32, height: f32) -> Self {
        let width = (width.ceil() as usize).clamp(1, 4096);
        let height = (height.ceil() as usize).clamp(1, 4096);
        Self {
            width,
            height,
            data: vec![0; width * height * 4],
        }
    }

    /// Paint `color` over the pixel with opacity `alpha`.
    pub fn blend(&mut self, x: usize, y: usize, color: Rgb, alpha: f32) {
        if x >= self.width || y >= self.height || alpha <= 0. {
            return;
        }
        let p = &mut self.data[(y * self.width + x) * 4..][..4];
        let alpha = alpha.min(1.);
        let under = f32::from(p[3]) / 255.;
        let out = alpha + under * (1. - alpha);
        for i in 0..3 {
            let c = f32::from(color[i]) * alpha + f32::from(p[i]) * under * (1. - alpha);
            p[i] = (c / out).round() as u8;
        }
        p[3] = (out * 255.).round() as u8;
    }

    /// Cover every pixel: `shade` gets its centre and returns colour and alpha.
    pub fn shade(&mut self, mut shade: impl FnMut(f32, f32) -> (Rgb, f32)) {
        self.shade_in([0., 0., self.width as f32, self.height as f32], &mut shade);
    }

    /// [`Bitmap::shade`] restricted to a box.
    pub fn shade_in(&mut self, b: [f32; 4], mut shade: impl FnMut(f32, f32) -> (Rgb, f32)) {
        let clamp = |v: f32, max: usize| (v.max(0.) as usize).min(max);
        for y in clamp(b[1], self.height)..clamp(b[3].ceil(), self.height) {
            for x in clamp(b[0], self.width)..clamp(b[2].ceil(), self.width) {
                let (color, alpha) = shade(x as f32 + 0.5, y as f32 + 0.5);
                self.blend(x, y, color, alpha);
            }
        }
    }

    pub fn disc(&mut self, c: [f32; 2], r: f32, color: Rgb, alpha: f32) {
        self.shade_in(
            [c[0] - r - 1., c[1] - r - 1., c[0] + r + 1., c[1] + r + 1.],
            |x, y| {
                let d = (x - c[0]).hypot(y - c[1]) - r;
                (color, (0.5 - d).clamp(0., 1.) * alpha)
            },
        );
    }

    /// Fill a polygon (even-odd), its alpha shaped by `weight` per pixel.
    pub fn polygon_with(
        &mut self,
        points: &[[f32; 2]],
        color: Rgb,
        weight: impl Fn(f32, f32) -> f32,
    ) {
        const ROWS: usize = 4;
        let top = points.iter().fold(f32::MAX, |a, p| a.min(p[1])).max(0.);
        let bottom = points
            .iter()
            .fold(0f32, |a, p| a.max(p[1]))
            .min(self.height as f32);
        let mut coverage = vec![0f32; self.width];
        for y in top as usize..bottom.ceil() as usize {
            coverage.fill(0.);
            for row in 0..ROWS {
                let at = y as f32 + (row as f32 + 0.5) / ROWS as f32;
                let mut cuts: Vec<f32> = (0..points.len())
                    .filter_map(|i| {
                        let (a, b) = (points[i], points[(i + 1) % points.len()]);
                        ((a[1] <= at) != (b[1] <= at))
                            .then(|| a[0] + (at - a[1]) / (b[1] - a[1]) * (b[0] - a[0]))
                    })
                    .collect();
                cuts.sort_by(f32::total_cmp);
                for span in cuts.as_chunks::<2>().0 {
                    let (from, to) = (span[0].max(0.), span[1].min(self.width as f32));
                    let (first, last) = (from as usize, to.ceil().max(0.) as usize);
                    for (x, cell) in coverage.iter_mut().enumerate().take(last).skip(first) {
                        let inside = (to.min(x as f32 + 1.) - from.max(x as f32)).max(0.);
                        *cell += inside / ROWS as f32;
                    }
                }
            }
            for (x, &c) in coverage.iter().enumerate() {
                if c > 0. {
                    let w = weight(x as f32 + 0.5, y as f32 + 0.5);
                    self.blend(x, y, color, c.min(1.) * w);
                }
            }
        }
    }

    pub fn polygon(&mut self, points: &[[f32; 2]], color: Rgb, alpha: f32) {
        self.polygon_with(points, color, |_, _| alpha);
    }

    pub fn line(&mut self, a: [f32; 2], b: [f32; 2], width: f32, color: Rgb, alpha: f32) {
        let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
        let length = dx.hypot(dy).max(1e-3);
        let (nx, ny) = (-dy / length * width * 0.5, dx / length * width * 0.5);
        self.polygon(
            &[
                [a[0] + nx, a[1] + ny],
                [b[0] + nx, b[1] + ny],
                [b[0] - nx, b[1] - ny],
                [a[0] - nx, a[1] - ny],
            ],
            color,
            alpha,
        );
    }
}
