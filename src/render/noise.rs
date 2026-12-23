//! Deterministic value noise, on the CPU and baked into a tiling texture.

pub fn hash(x: i32, y: i32, seed: u32) -> u32 {
    let mut h = seed ^ 0x9E37_79B9;
    for v in [x as u32, y as u32] {
        h ^= v.wrapping_mul(0x85EB_CA6B);
        h = h.rotate_left(15).wrapping_mul(0xC2B2_AE35);
    }
    h ^= h >> 16;
    h = h.wrapping_mul(0x7FEB_352D);
    h ^ (h >> 15)
}

/// Uniform in `0..1`.
pub fn unit(x: i32, y: i32, seed: u32) -> f32 {
    (hash(x, y, seed) >> 8) as f32 / (1 << 24) as f32
}

/// Smooth value noise in `0..1`, repeating every `period` lattice steps
/// (0 = never).
pub fn value(x: f32, y: f32, period: i32, seed: u32) -> f32 {
    let (ix, iy) = (x.floor(), y.floor());
    let (fx, fy) = (x - ix, y - iy);
    let (ix, iy) = (ix as i32, iy as i32);
    let at = |dx: i32, dy: i32| {
        let (mut a, mut b) = (ix + dx, iy + dy);
        if period > 0 {
            a = a.rem_euclid(period);
            b = b.rem_euclid(period);
        }
        unit(a, b, seed)
    };
    let smooth = |t: f32| t * t * (3. - 2. * t);
    let (sx, sy) = (smooth(fx), smooth(fy));
    let top = at(0, 0) + (at(1, 0) - at(0, 0)) * sx;
    let bottom = at(0, 1) + (at(1, 1) - at(0, 1)) * sx;
    top + (bottom - top) * sy
}

pub fn fbm(x: f32, y: f32, octaves: u32, seed: u32) -> f32 {
    let (mut sum, mut amp, mut freq, mut total) = (0., 0.5, 1., 0.);
    for i in 0..octaves {
        sum += amp * value(x * freq, y * freq, 0, seed.wrapping_add(i));
        total += amp;
        amp *= 0.5;
        freq *= 2.03;
    }
    sum / total
}

/// Gradient noise about `0.5`, repeating every `period` lattice steps. Used
/// for textures, where value noise would show its grid as a weave.
fn gradient(x: f32, y: f32, period: i32, seed: u32) -> f32 {
    let (ix, iy) = (x.floor(), y.floor());
    let (fx, fy) = (x - ix, y - iy);
    let (ix, iy) = (ix as i32, iy as i32);
    let at = |dx: i32, dy: i32| {
        let a = unit(
            (ix + dx).rem_euclid(period),
            (iy + dy).rem_euclid(period),
            seed,
        ) * std::f32::consts::TAU;
        a.cos() * (fx - dx as f32) + a.sin() * (fy - dy as f32)
    };
    let fade = |t: f32| t * t * t * (t * (t * 6. - 15.) + 10.);
    let (sx, sy) = (fade(fx), fade(fy));
    let top = at(0, 0) + (at(1, 0) - at(0, 0)) * sx;
    let bottom = at(0, 1) + (at(1, 1) - at(0, 1)) * sx;
    0.5 + (top + (bottom - top) * sy) * 0.85
}

pub const TEXTURE_SIZE: u32 = 256;

/// Four independent tiling fractal noise channels.
pub fn texture() -> Vec<u8> {
    let n = TEXTURE_SIZE as usize;
    let mut out = vec![0; n * n * 4];
    for channel in 0..4 {
        for y in 0..n {
            for x in 0..n {
                let (mut sum, mut amp) = (0., 0.5);
                for octave in 0..5 {
                    let period = 8 << octave;
                    let scale = period as f32 / n as f32;
                    sum += amp
                        * gradient(
                            x as f32 * scale,
                            y as f32 * scale,
                            period,
                            channel as u32 * 17 + octave,
                        );
                    amp *= 0.55;
                }
                // Sum of amplitudes is about 1.06; stretch for contrast.
                let v = ((sum / 1.06 - 0.5) * 1.5 + 0.5).clamp(0., 1.);
                out[(y * n + x) * 4 + channel] = (v * 255.) as u8;
            }
        }
    }
    out
}
