//! Sixty nation inks. They are picked in OKLab by repeatedly taking the
//! candidate farthest from those already chosen, so the first few nations of
//! any match are the easiest to tell apart.

use super::types::MAX_NATIONS;
use std::sync::LazyLock;

/// Hand-picked first inks: strong, warm-paper friendly and unlike terrain.
/// Nation 1 is the usual player colour.
const SEEDS: [[u8; 3]; 8] = [
    [200, 52, 48],  // signal red
    [48, 92, 176],  // royal blue
    [232, 172, 40], // marigold
    [124, 62, 150], // violet
    [28, 142, 138], // teal
    [226, 112, 34], // orange
    [190, 66, 128], // raspberry
    [92, 172, 220], // sky
];

fn linear(c: u8) -> f32 {
    let c = f32::from(c) / 255.;
    if c <= 0.04045 {
        c / 12.92
    } else {
        ((c + 0.055) / 1.055).powf(2.4)
    }
}

fn oklab(rgb: [u8; 3]) -> [f32; 3] {
    let [r, g, b] = rgb.map(linear);
    let l = (0.412_221_47 * r + 0.536_332_55 * g + 0.051_445_995 * b).cbrt();
    let m = (0.211_903_5 * r + 0.680_699_5 * g + 0.107_396_96 * b).cbrt();
    let s = (0.088_302_46 * r + 0.281_718_85 * g + 0.629_978_7 * b).cbrt();
    [
        0.210_454_26 * l + 0.793_617_8 * m - 0.004_072_047 * s,
        1.977_998_5 * l - 2.428_592_2 * m + 0.450_593_7 * s,
        0.025_904_037 * l + 0.782_771_77 * m - 0.808_675_77 * s,
    ]
}

fn distance(a: [f32; 3], b: [f32; 3]) -> f32 {
    // Lightness separates inks less than hue does once they tint terrain.
    let d = [(a[0] - b[0]) * 0.8, a[1] - b[1], a[2] - b[2]];
    d.iter().map(|n| n * n).sum()
}

/// sRGB colour of nation `index + 1`.
pub fn nation_colors() -> [[u8; 3]; MAX_NATIONS] {
    // Spreading sixty inks apart takes half a millisecond, so it is done once.
    static INKS: LazyLock<[[u8; 3]; MAX_NATIONS]> = LazyLock::new(mix_inks);
    *INKS
}

fn mix_inks() -> [[u8; 3]; MAX_NATIONS] {
    let mut candidates = Vec::new();
    for r in (24..=240).step_by(12) {
        for g in (24..=240).step_by(12) {
            for b in (24..=240).step_by(12) {
                let rgb = [r as u8, g as u8, b as u8];
                let [l, a, b] = oklab(rgb);
                let chroma = a.hypot(b);
                // Printing inks: not neon, not grey, not near black or white.
                if (0.42..=0.82).contains(&l) && (0.085..=0.19).contains(&chroma) {
                    candidates.push((rgb, [l, a, b]));
                }
            }
        }
    }
    let mut out = [[0; 3]; MAX_NATIONS];
    let mut nearest = vec![f32::MAX; candidates.len()];
    for (i, ink) in out.iter_mut().enumerate() {
        let rgb = if let Some(&seed) = SEEDS.get(i) {
            seed
        } else {
            let best = (0..candidates.len())
                .max_by(|&a, &b| nearest[a].total_cmp(&nearest[b]))
                .expect("candidate inks");
            candidates[best].0
        };
        *ink = rgb;
        let lab = oklab(rgb);
        for (near, candidate) in nearest.iter_mut().zip(&candidates) {
            *near = near.min(distance(lab, candidate.1));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn all_sixty_inks_are_distinct() {
        let inks = nation_colors();
        for (i, &a) in inks.iter().enumerate() {
            for &b in &inks[i + 1..] {
                let d = distance(oklab(a), oklab(b)).sqrt();
                assert!(d > 0.028, "{a:?} and {b:?} are only {d} apart");
            }
        }
    }
}
