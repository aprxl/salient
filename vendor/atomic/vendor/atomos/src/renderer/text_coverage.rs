//! Grayscale edge coverage for an sRGB target that blends in linear light.
//! Only mask texels are adjusted. Glyphon applies the actual ink and its
//! opacity when drawing, so fades reuse the same atlas entry.

use std::sync::LazyLock;

use super::color::srgb_to_linear;

// Adjacent ink tones share atlas entries. An even number of intervals gives
// middle gray an exact identity curve.
const TONE_INTERVALS: u8 = 32;
const PERCEPTUAL_BLEND: f32 = 0.72;

pub(super) fn ink_tone(ink: glyphon::Color) -> u8 {
    let luma =
        0.2126 * f32::from(ink.r()) + 0.7152 * f32::from(ink.g()) + 0.0722 * f32::from(ink.b());
    (luma * (f32::from(TONE_INTERVALS) / 255.0)).round() as u8
}

static CURVES: LazyLock<[[u8; 256]; TONE_INTERVALS as usize + 1]> = LazyLock::new(|| {
    std::array::from_fn(|tone| {
        let ink = tone as f32 / f32::from(TONE_INTERVALS);
        let paper = 1.0 - ink;
        let paper_linear = srgb_to_linear(paper);
        let range = srgb_to_linear(ink) - paper_linear;
        std::array::from_fn(|sample| {
            if range == 0.0 || sample == 0 || sample == 255 {
                return sample as u8;
            }
            let coverage = sample as f32 / 255.0;
            // Estimate the opposing background from the foreground alone,
            // so this also works over gradients and transparent layers.
            let edge = srgb_to_linear(paper + (ink - paper) * coverage);
            let perceptual = (edge - paper_linear) / range;
            ((coverage + PERCEPTUAL_BLEND * (perceptual - coverage)) * 255.0).round() as u8
        })
    })
});

pub(super) fn mask_for_ink(data: &[u8], tone: u8) -> Vec<u8> {
    let curve = &CURVES[usize::from(tone)];
    data.iter()
        .map(|&alpha| curve[usize::from(alpha)])
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn coverage_preserves_endpoints_order_and_neutral_ink() {
        for curve in CURVES.iter() {
            assert_eq!((curve[0], curve[255]), (0, 255));
            assert!(curve.windows(2).all(|pair| pair[0] <= pair[1]));
        }
        assert!(CURVES[0][128] > 128);
        assert!(CURVES[usize::from(TONE_INTERVALS)][128] < 128);
        assert!(
            CURVES[usize::from(TONE_INTERVALS / 2)]
                .iter()
                .copied()
                .eq(0..=255)
        );
    }
}
