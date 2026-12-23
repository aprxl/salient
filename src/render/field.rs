//! CPU fields derived from a [`Map`]: the heightfield the camera, borders and
//! markers stand on, and the textures the terrain is shaded from.

use super::noise::{fbm, unit, value};
use salient_sim::map::{Map, Setting, Terrain};

/// Direction towards the sun: north-west, the cartographer's convention.
pub const SUN: [f32; 3] = [-0.56, 0.62, -0.55];

/// Surface height above sea level, one sample per cell centre.
#[derive(Clone, Debug)]
pub struct Heightfield {
    width: u32,
    height: u32,
    data: Vec<f32>,
    max: f32,
}

impl Heightfield {
    pub fn flat(width: u32, height: u32) -> Self {
        Self {
            width,
            height,
            data: vec![0.; width as usize * height as usize],
            max: 0.,
        }
    }

    pub fn size(&self) -> [f32; 2] {
        [self.width as f32, self.height as f32]
    }

    pub fn max(&self) -> f32 {
        self.max
    }

    pub fn samples(&self) -> &[f32] {
        &self.data
    }

    /// Bilinear height at a map-cell position, clamped to the map. Matches
    /// what the terrain shader samples.
    pub fn at(&self, pos: [f32; 2]) -> f32 {
        bilinear(&self.data, self.width, self.height, pos)
    }

    /// Height at a world `x`, `z`.
    pub fn at_world(&self, x: f32, z: f32) -> f32 {
        self.at([x + self.width as f32 * 0.5, z + self.height as f32 * 0.5])
    }

    /// The world position of a map-cell point standing `lift` above ground.
    pub fn world(&self, pos: [f32; 2], lift: f32) -> [f32; 3] {
        [
            pos[0] - self.width as f32 * 0.5,
            self.at(pos) + lift,
            pos[1] - self.height as f32 * 0.5,
        ]
    }
}

fn bilinear(data: &[f32], width: u32, height: u32, pos: [f32; 2]) -> f32 {
    let x = (pos[0] - 0.5).clamp(0., width as f32 - 1.);
    let y = (pos[1] - 0.5).clamp(0., height as f32 - 1.);
    let (ix, iy) = (x as u32, y as u32);
    let (jx, jy) = ((ix + 1).min(width - 1), (iy + 1).min(height - 1));
    let (fx, fy) = (x - ix as f32, y - iy as f32);
    let at = |x: u32, y: u32| data[(y * width + x) as usize];
    let top = at(ix, iy) + (at(jx, iy) - at(ix, iy)) * fx;
    let bottom = at(ix, jy) + (at(jx, jy) - at(ix, jy)) * fx;
    top + (bottom - top) * fy
}

/// Textures describing a map, row-major.
pub struct Baked {
    pub heights: Heightfield,
    /// Per cell: height, raw elevation, sunlight, ambient openness.
    pub geo: Vec<[f32; 4]>,
    /// Per half cell: water coverage, river, ice coverage, shore distance.
    pub water: Vec<[u8; 4]>,
    /// Per cell, sRGB ground colour.
    pub albedo: Vec<[u8; 4]>,
    /// Per cell: sand, rock, snow, forest weights.
    pub material: Vec<[u8; 4]>,
}

/// Cells the shore distance in the water texture saturates at.
pub const SHORE_RANGE: f32 = 12.;

/// Run `fill` over horizontal bands of `out` on several threads.
fn rows<T: Send>(out: &mut [T], width: usize, fill: impl Fn(usize, &mut [T]) + Sync) {
    let threads = std::thread::available_parallelism().map_or(4, |n| n.get());
    let band = (out.len() / width).div_ceil(threads).max(1);
    std::thread::scope(|scope| {
        for (i, chunk) in out.chunks_mut(band * width).enumerate() {
            let fill = &fill;
            scope.spawn(move || {
                for (j, row) in chunk.chunks_mut(width).enumerate() {
                    fill(i * band + j, row);
                }
            });
        }
    });
}

fn blur(data: &mut [f32], w: usize, h: usize, radius: usize) {
    let mut tmp = vec![0.; data.len()];
    let n = (2 * radius + 1) as f32;
    for y in 0..h {
        for x in 0..w {
            let sum: f32 = (0..=2 * radius)
                .map(|k| data[y * w + (x + k).saturating_sub(radius).min(w - 1)])
                .sum();
            tmp[y * w + x] = sum / n;
        }
    }
    for y in 0..h {
        for x in 0..w {
            let sum: f32 = (0..=2 * radius)
                .map(|k| tmp[(y + k).saturating_sub(radius).min(h - 1) * w + x])
                .sum();
            data[y * w + x] = sum / n;
        }
    }
}

/// Signed distance in samples to the edge of `mask`, positive inside, by two
/// chamfer passes.
fn signed_distance(mask: &[bool], w: usize, h: usize) -> Vec<f32> {
    let pass = |target: bool| {
        let mut d: Vec<f32> = mask
            .iter()
            .map(|&m| if m == target { 0. } else { 1e6 })
            .collect();
        let relax = |d: &mut Vec<f32>, x: usize, y: usize, dx: isize, dy: isize, cost: f32| {
            let (nx, ny) = (x as isize + dx, y as isize + dy);
            if nx >= 0 && ny >= 0 && (nx as usize) < w && (ny as usize) < h {
                let other = d[ny as usize * w + nx as usize] + cost;
                if other < d[y * w + x] {
                    d[y * w + x] = other;
                }
            }
        };
        for y in 0..h {
            for x in 0..w {
                relax(&mut d, x, y, -1, 0, 1.);
                relax(&mut d, x, y, 0, -1, 1.);
                relax(&mut d, x, y, -1, -1, 1.414);
                relax(&mut d, x, y, 1, -1, 1.414);
            }
        }
        for y in (0..h).rev() {
            for x in (0..w).rev() {
                relax(&mut d, x, y, 1, 0, 1.);
                relax(&mut d, x, y, 0, 1, 1.);
                relax(&mut d, x, y, 1, 1, 1.414);
                relax(&mut d, x, y, -1, 1, 1.414);
            }
        }
        d
    };
    let (to_in, to_out) = (pass(true), pass(false));
    mask.iter()
        .zip(to_in.iter().zip(&to_out))
        .map(|(&m, (&i, &o))| if m { o - 0.5 } else { 0.5 - i })
        .collect()
}

fn heights(map: &Map) -> Heightfield {
    let (w, h) = (map.width as usize, map.height as usize);
    let scale = 26. * (map.width as f32 / 1280.).sqrt();
    let seed = map.seed as u32;
    // Terrain-specific relief, blurred so classes meet in slopes, not steps.
    let weight = |want: Terrain| {
        let mut m: Vec<f32> = map
            .terrain
            .iter()
            .map(|&t| f32::from(u8::from(t == want)))
            .collect();
        blur(&mut m, w, h, 2);
        blur(&mut m, w, h, 2);
        m
    };
    let mountain = weight(Terrain::Mountain);
    let hills = weight(Terrain::Hills);
    let sand = weight(Terrain::Sand);
    let sandstone = weight(Terrain::Sandstone);
    let mut base: Vec<f32> = map.elevation.iter().map(|&e| e.max(0.)).collect();
    blur(&mut base, w, h, 1);
    blur(&mut base, w, h, 1);

    let mut data = vec![0.; w * h];
    rows(&mut data, w, |y, row| {
        for (x, out) in row.iter_mut().enumerate() {
            let i = y * w + x;
            let t = map.terrain[i];
            if matches!(t, Terrain::DeepWater | Terrain::ShallowWater) {
                continue;
            }
            let e = base[i];
            let (fx, fy) = (x as f32, y as f32);
            let mut rise = scale * (0.14 * e + 0.86 * e.powf(1.7));
            // Sharp ridges on mountains.
            let ridge = 1. - (value(fx / 9., fy / 9., 0, seed ^ 11) * 2. - 1.).abs();
            let crag = 1. - (value(fx / 4., fy / 4., 0, seed ^ 12) * 2. - 1.).abs();
            rise += mountain[i] * scale * (0.20 * ridge * ridge + 0.07 * crag);
            rise += hills[i] * scale * 0.09 * fbm(fx / 6., fy / 6., 3, seed ^ 13);
            // Dune crests run across a prevailing wind, wandering, forking
            // and dying out into flats so no two stretches match.
            let bend = fbm(fx / 61., fy / 61., 4, seed ^ 14) * 90.
                + fbm(fx / 17., fy / 17., 2, seed ^ 17) * 11.;
            let phase = ((fx * 0.83 + fy * 0.55 + bend) / 16.).rem_euclid(1.);
            let dune = if phase < 0.72 {
                (phase / 0.72).powf(1.7)
            } else {
                (1. - (phase - 0.72) / 0.28).powf(1.2)
            };
            let drift = ((fbm(fx / 43., fy / 43., 3, seed ^ 18) - 0.38) * 3.6).clamp(0.08, 1.);
            rise += sand[i] * scale * 0.055 * dune * drift;
            // Flat-topped sandstone.
            let mesa = fbm(fx / 11., fy / 11., 3, seed ^ 15);
            rise += sandstone[i] * scale * 0.09 * ((mesa - 0.42) * 7.).clamp(0., 1.);
            if map.setting == Setting::Tundra {
                let hummock = value(fx / 5., fy / 5., 0, seed ^ 16);
                rise += 0.55 * (hummock - 0.55).max(0.);
            }
            *out = 0.35 + rise;
        }
    });
    // Rivers lie a little below their banks, wherever those are.
    let banks = data.clone();
    for y in 0..h {
        for x in 0..w {
            let i = y * w + x;
            if !matches!(map.terrain[i], Terrain::River | Terrain::Ice) {
                continue;
            }
            let mut low = f32::MAX;
            for ny in y.saturating_sub(2)..(y + 3).min(h) {
                for nx in x.saturating_sub(2)..(x + 3).min(w) {
                    let t = map.terrain[ny * w + nx];
                    if !t.is_water() && t != Terrain::Ice {
                        low = low.min(banks[ny * w + nx]);
                    }
                }
            }
            data[i] = if low < f32::MAX {
                (low - 0.25).max(0.05)
            } else {
                banks[i] * 0.5
            };
        }
    }
    blur(&mut data, w, h, 1);
    let max = data.iter().copied().fold(0., f32::max);
    Heightfield {
        width: map.width,
        height: map.height,
        data,
        max,
    }
}

/// Horizon-marched sun shadow and a cheap openness term, both `0..1`.
fn lighting(heights: &Heightfield) -> (Vec<f32>, Vec<f32>) {
    let (w, h) = (heights.width as usize, heights.height as usize);
    let flat = (SUN[0] * SUN[0] + SUN[2] * SUN[2]).sqrt();
    let step = [SUN[0] / flat, SUN[2] / flat];
    let climb = SUN[1] / flat;
    let mut sun = vec![1.; w * h];
    rows(&mut sun, w, |y, row| {
        for (x, out) in row.iter_mut().enumerate() {
            let here = heights.data[y * w + x];
            let mut block: f32 = 0.;
            let mut d = 1.2;
            while d < heights.max / climb && d < 60. {
                let p = [x as f32 + 0.5 + step[0] * d, y as f32 + 0.5 + step[1] * d];
                // Softer the farther the occluder.
                block = block.max((heights.at(p) - here - d * climb) / (0.5 + d * 0.12));
                d += 1. + d * 0.08;
            }
            *out = 1. - block.clamp(0., 1.);
        }
    });
    // Crags cast needle-thin shadows along the sun; spread them into masses.
    blur(&mut sun, w, h, 2);
    blur(&mut sun, w, h, 1);
    let mut near = heights.data.clone();
    blur(&mut near, w, h, 4);
    let open = near
        .iter()
        .zip(&heights.data)
        .map(|(&n, &here)| (1. - (n - here) * 0.22).clamp(0.45, 1.15))
        .collect();
    (sun, open)
}

/// Water coverage at two samples per cell. Seas come from a smoothed cell
/// mask; rivers are drawn as strokes joining neighbouring river cells, so
/// that one-cell diagonals stay connected.
fn water_texture(map: &Map) -> Vec<[u8; 4]> {
    let (w, h) = (map.width as usize, map.height as usize);
    let (fw, fh) = (w * 2, h * 2);
    let mut sea: Vec<f32> = map
        .terrain
        .iter()
        .map(|t| {
            f32::from(u8::from(matches!(
                t,
                Terrain::DeepWater | Terrain::ShallowWater
            )))
        })
        .collect();
    blur(&mut sea, w, h, 1);

    let stroke = |want: Terrain, radius: f32| {
        let mut cover = vec![0f32; fw * fh];
        let is = |x: isize, y: isize| {
            x >= 0
                && y >= 0
                && (x as usize) < w
                && (y as usize) < h
                && map.terrain[y as usize * w + x as usize] == want
        };
        let mouth = |x: isize, y: isize| {
            x >= 0
                && y >= 0
                && (x as usize) < w
                && (y as usize) < h
                && matches!(
                    map.terrain[y as usize * w + x as usize],
                    Terrain::DeepWater | Terrain::ShallowWater
                )
        };
        for y in 0..h as isize {
            for x in 0..w as isize {
                if !is(x, y) {
                    continue;
                }
                let a = [x as f32 + 0.5, y as f32 + 0.5];
                let mut ends = vec![a];
                for (dx, dy) in [(1, 0), (0, 1), (1, 1), (-1, 1)] {
                    let diagonal = dx != 0 && dy != 0;
                    // Skip diagonals already joined through a side cell.
                    if diagonal && (is(x + dx, y) || is(x, y + dy)) {
                        continue;
                    }
                    if is(x + dx, y + dy) {
                        ends.push([a[0] + dx as f32, a[1] + dy as f32]);
                    }
                }
                for (dx, dy) in [(1, 0), (0, 1), (-1, 0), (0, -1)] {
                    if mouth(x + dx, y + dy) {
                        ends.push([a[0] + dx as f32, a[1] + dy as f32]);
                    }
                }
                let width = radius * (0.85 + 0.3 * unit(x as i32 / 3, y as i32 / 3, 5));
                for &b in &ends {
                    segment(&mut cover, fw, fh, a, b, width);
                }
            }
        }
        cover
    };
    let river = stroke(Terrain::River, 0.72);
    let ice = stroke(Terrain::Ice, 0.8);

    let mut cover = vec![0f32; fw * fh];
    rows(&mut cover, fw, |y, row| {
        for (x, out) in row.iter_mut().enumerate() {
            let p = [(x as f32 + 0.5) * 0.5, (y as f32 + 0.5) * 0.5];
            let s = bilinear(&sea, map.width, map.height, p);
            *out = s.max(river[y * fw + x]);
        }
    });
    let mask: Vec<bool> = cover.iter().map(|&c| c > 0.5).collect();
    let distance = signed_distance(&mask, fw, fh);
    let byte = |v: f32| (v.clamp(0., 1.) * 255.) as u8;
    (0..fw * fh)
        .map(|i| {
            [
                byte(cover[i]),
                byte(river[i]),
                byte(ice[i]),
                byte(0.5 + distance[i] * 0.5 / (2. * SHORE_RANGE)),
            ]
        })
        .collect()
}

/// Raise `cover` (two samples per cell) along the segment `a`-`b`.
fn segment(cover: &mut [f32], fw: usize, fh: usize, a: [f32; 2], b: [f32; 2], radius: f32) {
    let reach = radius + 0.6;
    let lo = [a[0].min(b[0]) - reach, a[1].min(b[1]) - reach];
    let hi = [a[0].max(b[0]) + reach, a[1].max(b[1]) + reach];
    let ab = [b[0] - a[0], b[1] - a[1]];
    let len2 = (ab[0] * ab[0] + ab[1] * ab[1]).max(1e-6);
    for y in (lo[1] * 2.).max(0.) as usize..((hi[1] * 2.) as usize + 1).min(fh) {
        for x in (lo[0] * 2.).max(0.) as usize..((hi[0] * 2.) as usize + 1).min(fw) {
            let p = [(x as f32 + 0.5) * 0.5, (y as f32 + 0.5) * 0.5];
            let ap = [p[0] - a[0], p[1] - a[1]];
            let t = ((ap[0] * ab[0] + ap[1] * ab[1]) / len2).clamp(0., 1.);
            let d = (ap[0] - ab[0] * t).hypot(ap[1] - ab[1] * t);
            let c = (0.5 + (radius - d) * 1.1).clamp(0., 1.);
            let slot = &mut cover[y * fw + x];
            *slot = slot.max(c);
        }
    }
}

/// Ground colour and material weights (sand, rock, snow, forest) of a
/// terrain class. `None` for water.
fn ground(setting: Setting, terrain: Terrain) -> Option<([u8; 3], [f32; 4])> {
    use Setting::{Desert, Taiga, Tundra};
    use Terrain::*;
    let color = match (setting, terrain) {
        (_, DeepWater | ShallowWater | River) => return None,
        (Taiga, Plains) => [138, 150, 92],
        (Taiga, Forest) => [78, 104, 72],
        (Taiga, Hills) => [146, 136, 92],
        (Taiga, Mountain) => [142, 134, 124],
        (Desert, Plains) => [186, 164, 104],
        (Desert, Sand) => [222, 186, 122],
        (Desert, Sandstone) => [188, 122, 82],
        (Desert, Forest) => [140, 138, 84],
        (Desert, Hills) => [196, 146, 94],
        (Desert, Mountain) => [160, 108, 80],
        (Tundra, Plains) => [140, 146, 106],
        (Tundra, RedGrass) => [158, 108, 84],
        (Tundra, Forest) => [96, 112, 88],
        (Tundra, Hills) => [138, 134, 108],
        (Tundra, Mountain) => [134, 132, 132],
        (_, RedGrass) => [156, 112, 86],
        (_, Sand) => [204, 180, 128],
        (_, Sandstone) => [184, 126, 90],
        (_, Snow) => [228, 232, 234],
        (_, Ice) => [190, 212, 222],
    };
    let material = match terrain {
        Sand => [1., 0., 0., 0.],
        Sandstone => [0.3, 0.7, 0., 0.],
        Mountain => [0., 1., 0., 0.],
        Hills => [0., 0.35, 0., 0.],
        Snow => [0., 0., 1., 0.],
        Forest => [0., 0., 0., 1.],
        _ => [0.; 4],
    };
    Some((color, material))
}

fn colors(map: &Map) -> (Vec<[u8; 4]>, Vec<[u8; 4]>) {
    let (w, h) = (map.width as usize, map.height as usize);
    let mut sum = vec![[0f32; 8]; w * h];
    rows(&mut sum, w, |y, row| {
        for (x, out) in row.iter_mut().enumerate() {
            // Gaussian over land neighbours, so water never tints the shore
            // and classes meet in a soft ramp.
            let mut total = 0.;
            for dy in -2i32..=2 {
                for dx in -2i32..=2 {
                    let nx = (x as i32 + dx).clamp(0, w as i32 - 1) as usize;
                    let ny = (y as i32 + dy).clamp(0, h as i32 - 1) as usize;
                    let t = map.terrain[ny * w + nx];
                    let Some((color, material)) = ground(map.setting, t) else {
                        continue;
                    };
                    let weight = (-((dx * dx + dy * dy) as f32) / 2.2).exp();
                    total += weight;
                    for c in 0..3 {
                        out[c] += weight * f32::from(color[c]);
                    }
                    for c in 0..4 {
                        out[4 + c] += weight * material[c];
                    }
                }
            }
            if total > 0. {
                out.iter_mut().for_each(|v| *v /= total);
            } else {
                // Open water: a muted bed colour for the shallows.
                out[..3].copy_from_slice(&[150., 140., 104.]);
            }
        }
    });
    let albedo = sum
        .iter()
        .map(|s| [s[0] as u8, s[1] as u8, s[2] as u8, 255])
        .collect();
    let material = sum
        .iter()
        .map(|s| [4, 5, 6, 7].map(|c| (s[c].clamp(0., 1.) * 255.) as u8))
        .collect();
    (albedo, material)
}

pub fn bake(map: &Map) -> Baked {
    let heights = heights(map);
    let (sun, open) = lighting(&heights);
    let geo = (0..heights.data.len())
        .map(|i| [heights.data[i], map.elevation[i], sun[i], open[i]])
        .collect();
    let water = water_texture(map);
    let (albedo, material) = colors(map);
    Baked {
        heights,
        geo,
        water,
        albedo,
        material,
    }
}
