//! Pixel-level regression tests against a headless GPU. Each skips (passes)
//! when no adapter is available; see [`super::test_support`].

use super::test_support::Scene;
use super::{ClipShape, Color, ColorMatrix, Rounding, ShaderEffect};

fn scene() -> Option<Scene> {
    Scene::new((64, 64))
}

/// Within `tolerance` per channel: GPU blending rounds differently across
/// vendors.
fn assert_near(actual: [u8; 4], expected: [u8; 4], tolerance: u8) {
    for channel in 0..4 {
        assert!(
            actual[channel].abs_diff(expected[channel]) <= tolerance,
            "pixel {actual:?} is not within {tolerance} of {expected:?}"
        );
    }
}

#[test]
fn authored_srgb_colors_reach_the_surface_unchanged() {
    let Some(mut scene) = scene() else { return };
    let layer = scene.layer();
    layer.draw_rectangle(
        (0.0, 0.0),
        (64.0, 64.0),
        Color::rgb(27, 27, 27),
        Rounding::NONE,
    );
    scene.frame(1.0);
    assert_near(scene.pixel(4, 4), [27, 27, 27, 255], 1);
}

#[test]
fn a_translucent_shape_tints_what_is_under_it() {
    let Some(mut scene) = scene() else { return };
    let layer = scene.layer();
    layer.draw_rectangle(
        (0.0, 0.0),
        (20.0, 20.0),
        Color::rgb(0, 0, 255),
        Rounding::NONE,
    );
    layer.draw_rectangle(
        (0.0, 0.0),
        (20.0, 20.0),
        Color::rgba(255, 0, 0, 128),
        Rounding::NONE,
    );
    scene.frame(1.0);
    // Linear-light mix of red and blue at 50%, re-encoded to sRGB: ~188.
    assert_near(scene.pixel(4, 4), [188, 0, 188, 255], 2);
}

#[test]
fn a_translucent_shape_over_nothing_composites_once() {
    let Some(mut scene) = scene() else { return };
    let layer = scene.layer();
    layer.draw_rectangle(
        (0.0, 0.0),
        (20.0, 20.0),
        Color::rgba(255, 255, 255, 128),
        Rounding::NONE,
    );
    scene.frame(1.0);
    // 50% white over black, mixed in linear light: ~188. Applying alpha
    // twice (a straight-alpha composite of a premultiplied layer) gives ~137.
    assert_near(scene.pixel(4, 4), [188, 188, 188, 255], 2);
}

#[test]
fn a_clip_shape_cuts_the_layer_outside_it() {
    let Some(mut scene) = scene() else { return };
    let layer = scene.layer();
    layer.draw_rectangle(
        (0.0, 0.0),
        (64.0, 64.0),
        Color::rgb(255, 255, 255),
        Rounding::NONE,
    );
    layer
        .set_clip(Some(ClipShape::Circle {
            center: (32.0, 32.0),
            radius: 10.0,
        }))
        .expect("circle clip is valid");
    scene.frame(1.0);
    assert_near(scene.pixel(32, 32), [255, 255, 255, 255], 1);
    assert_near(scene.pixel(2, 2), [0, 0, 0, 255], 0);
}

#[test]
fn retained_content_follows_a_dpi_change() {
    let Some(mut scene) = scene() else { return };
    let layer = scene.layer();
    layer.draw_rectangle(
        (0.0, 0.0),
        (8.0, 8.0),
        Color::rgb(255, 0, 0),
        Rounding::NONE,
    );
    scene.frame(1.0);
    assert_near(scene.pixel(12, 4), [0, 0, 0, 255], 0);

    // No redraw: the layer holds logical commands, so doubling the scale
    // must double the rectangle to 16x16 physical pixels.
    scene.frame(2.0);
    assert_near(scene.pixel(12, 4), [255, 0, 0, 255], 1);
    assert_near(scene.pixel(20, 4), [0, 0, 0, 255], 0);
}

#[test]
fn content_drawn_before_the_first_render_uses_the_scale_it_renders_at() {
    let Some(mut scene) = scene() else { return };
    let layer = scene.layer();
    layer.draw_rectangle(
        (0.0, 0.0),
        (8.0, 8.0),
        Color::rgb(255, 0, 0),
        Rounding::NONE,
    );
    scene.frame(2.0);
    // Drawn while the layer still reported scale 1, rendered at 2.
    assert_near(scene.pixel(12, 4), [255, 0, 0, 255], 1);
}

#[test]
fn a_color_matrix_leaves_transparent_texels_transparent() {
    let Some(mut scene) = scene() else { return };
    let layer = scene.layer();
    layer.draw_rectangle(
        (0.0, 0.0),
        (8.0, 8.0),
        Color::rgb(255, 0, 0),
        Rounding::NONE,
    );
    layer.set_effect(Some(ShaderEffect::ColorMatrix(ColorMatrix::invert())));
    scene.frame(1.0);
    // Inverting transparent black yields white at alpha zero, which must
    // not leak into the frame.
    assert_near(scene.pixel(32, 32), [0, 0, 0, 255], 0);
    // Inside the content, red inverts to cyan.
    assert_near(scene.pixel(4, 4), [0, 255, 255, 255], 1);
}

#[test]
fn an_identity_matrix_preserves_translucent_edges() {
    let Some(mut scene) = scene() else { return };
    let layer = scene.layer();
    layer.draw_rectangle(
        (0.0, 0.0),
        (20.0, 20.0),
        Color::rgba(255, 255, 255, 128),
        Rounding::NONE,
    );
    layer.set_effect(Some(ShaderEffect::ColorMatrix(ColorMatrix::IDENTITY)));
    scene.frame(1.0);
    assert_near(scene.pixel(4, 4), [188, 188, 188, 255], 3);
}

#[test]
fn a_matrix_can_generate_alpha_from_nothing() {
    let Some(mut scene) = scene() else { return };
    let layer = scene.layer();
    // Constant opaque blue regardless of input.
    layer.set_effect(Some(ShaderEffect::ColorMatrix(ColorMatrix([
        0.0, 0.0, 0.0, 0.0, 0.0, //
        0.0, 0.0, 0.0, 0.0, 0.0, //
        0.0, 0.0, 0.0, 0.0, 1.0, //
        0.0, 0.0, 0.0, 0.0, 1.0,
    ]))));
    scene.frame(1.0);
    assert_near(scene.pixel(32, 32), [0, 0, 255, 255], 0);
}

#[test]
fn the_glyph_id_space_is_recycled_before_it_runs_out() {
    let Some(mut scene) = scene() else { return };
    let layer = scene.layer();
    scene.text().set_glyph_ids_in_use_for_test(62_000);
    layer.draw_text(
        "hi",
        (0.0, 0.0),
        Color::rgb(255, 255, 255),
        super::Alignment::default(),
        super::Font::Named("sans-serif".into()),
        super::FontParameters::new(16.0),
    );
    scene.frame(1.0);
    assert!(
        scene.text().glyph_ids_in_use_for_test() < 1_000,
        "IDs should restart from zero after the reset"
    );
}

#[test]
fn glyph_ink_follows_each_quarter_pixel_of_the_shaped_origin() {
    use super::{Alignment, Font, FontParameters};

    const SLOT: usize = 24;
    let Some(mut scene) = Scene::new(((5 * SLOT) as u32, 32)) else {
        return;
    };
    let layer = scene.layer();
    for dpi in [1.0, 1.25, 1.5] {
        layer.clear();
        for slot in 0..5 {
            let x = (slot * SLOT + 3) as f32 + slot as f32 * 0.25;
            layer.draw_text(
                "i",
                (x / dpi, 0.0),
                Color::rgb(128, 128, 128),
                Alignment::TOP_LEFT,
                Font::Named("sans-serif".into()),
                FontParameters::new(13.0),
            );
        }
        scene.frame(dpi);
        let mut ink = [0.0; 5];
        let mut moment = [0.0; 5];
        for (index, pixel) in scene.pixels().chunks_exact(4).enumerate() {
            let x = index % (5 * SLOT);
            let coverage = super::to_linear(pixel[0]);
            ink[x / SLOT] += coverage;
            moment[x / SLOT] += coverage * (x % SLOT) as f32;
        }
        let origin = moment[0] / ink[0];
        for slot in 1..5 {
            let shift = moment[slot] / ink[slot] - origin;
            let expected = slot as f32 * 0.25;
            assert!(
                (shift - expected).abs() < 0.15,
                "{dpi}×: {shift} vs {expected}"
            );
        }
    }
}

fn passes(layer: &super::Layer) -> (u32, u32) {
    let inner = layer.0.borrow();
    (inner.content_passes, inner.effect_passes)
}

#[test]
fn a_clean_layer_is_composited_without_re_rendering() {
    let Some(mut scene) = scene() else { return };
    let layer = scene.layer();
    layer.draw_rectangle(
        (0.0, 0.0),
        (8.0, 8.0),
        Color::rgb(255, 0, 0),
        Rounding::NONE,
    );
    layer.set_effect(Some(ShaderEffect::ColorMatrix(ColorMatrix::IDENTITY)));
    scene.frame(1.0);
    assert_eq!(passes(&layer), (1, 1));

    scene.frame(1.0);
    scene.frame(1.0);
    assert_eq!(passes(&layer), (1, 1), "clean frames run no layer passes");
    assert_near(scene.pixel(4, 4), [255, 0, 0, 255], 1);

    // The layer clip applies when the group is composited, so changing it
    // costs no content or effect pass.
    layer
        .set_clip(Some(ClipShape::Rectangle {
            top_left: (0.0, 0.0),
            size: (4.0, 4.0),
            rounding: Rounding::NONE,
        }))
        .unwrap();
    scene.frame(1.0);
    assert_eq!(passes(&layer), (1, 1));
    assert_near(scene.pixel(6, 6), [0, 0, 0, 255], 0);
    assert_near(scene.pixel(2, 2), [255, 0, 0, 255], 1);
}

#[test]
fn changing_only_the_effect_reruns_only_the_effect() {
    let Some(mut scene) = scene() else { return };
    let layer = scene.layer();
    layer.draw_rectangle(
        (0.0, 0.0),
        (8.0, 8.0),
        Color::rgb(255, 0, 0),
        Rounding::NONE,
    );
    layer.set_effect(Some(ShaderEffect::ColorMatrix(ColorMatrix::IDENTITY)));
    scene.frame(1.0);
    layer.set_effect(Some(ShaderEffect::ColorMatrix(ColorMatrix::invert())));
    scene.frame(1.0);
    assert_eq!(passes(&layer), (1, 2));
    assert_near(scene.pixel(4, 4), [0, 255, 255, 255], 1);
}

#[test]
fn a_dpi_change_rerenders_a_retained_layer() {
    let Some(mut scene) = scene() else { return };
    let layer = scene.layer();
    layer.set_cache_policy(super::CachePolicy::Always);
    layer.draw_rectangle(
        (0.0, 0.0),
        (8.0, 8.0),
        Color::rgb(255, 0, 0),
        Rounding::NONE,
    );
    scene.frame(1.0);
    scene.frame(2.0);
    assert_eq!(passes(&layer).0, 2);
    assert_near(scene.pixel(12, 4), [255, 0, 0, 255], 1);
}

#[test]
fn animating_effect_parameters_reuses_the_effect_textures() {
    let Some(mut scene) = scene() else { return };
    let layer = scene.layer();
    layer.draw_rectangle(
        (0.0, 0.0),
        (8.0, 8.0),
        Color::rgb(255, 0, 0),
        Rounding::NONE,
    );
    layer.set_effect(Some(ShaderEffect::ColorMatrix(ColorMatrix::IDENTITY)));
    scene.frame(1.0);
    let before = layer.0.borrow().effect_rebuilds;
    layer.set_effect(Some(ShaderEffect::ColorMatrix(ColorMatrix::invert())));
    scene.frame(1.0);
    assert_eq!(layer.0.borrow().effect_rebuilds, before);
    assert_near(scene.pixel(4, 4), [0, 255, 255, 255], 1);
}

mod text_layout {
    use super::*;
    use crate::renderer::{Alignment, Font, FontParameters, TextLayout};

    /// Lay out `text` with a system font, or `None` on a machine with no
    /// adapter or no usable font (the tests then pass vacuously).
    fn laid_out(text: &str) -> Option<TextLayout> {
        let mut scene = scene()?;
        let layer = scene.layer();
        let layout = layer.layout_text(
            text,
            &Font::Named("sans-serif".into()),
            &FontParameters::new(20.0),
        );
        (layout.size().0 > 0.0).then_some(layout)
    }

    #[test]
    fn carets_advance_across_a_line_and_end_at_its_width() {
        let Some(layout) = laid_out("hello") else {
            return;
        };
        let xs: Vec<f32> = (0..=5).map(|b| layout.caret_rect(b).x).collect();
        assert_eq!(xs[0], 0.0);
        assert!(xs.windows(2).all(|w| w[1] > w[0]), "{xs:?}");
        assert!((xs[5] - layout.size().0).abs() < 0.5, "{xs:?}");
    }

    #[test]
    fn hit_testing_inverts_caret_positions() {
        let Some(layout) = laid_out("hello") else {
            return;
        };
        for byte in 0..=5 {
            let rect = layout.caret_rect(byte);
            let y = rect.y + rect.height / 2.0;
            assert_eq!(layout.hit_test((rect.x, y)), byte);
        }
        assert_eq!(layout.hit_test((-50.0, 5.0)), 0);
        assert_eq!(layout.hit_test((5000.0, 5.0)), 5);
    }

    #[test]
    fn a_selection_spans_its_carets() {
        let Some(layout) = laid_out("hello") else {
            return;
        };
        let rects = layout.selection_rects(1..4);
        assert_eq!(rects.len(), 1);
        let (a, b) = (layout.caret_rect(1).x, layout.caret_rect(4).x);
        assert!((rects[0].x - a).abs() < 0.5);
        assert!((rects[0].x + rects[0].width - b).abs() < 0.5);
        assert!(layout.selection_rects(2..2).is_empty());
    }

    #[test]
    fn lines_split_at_newlines_including_empty_ones() {
        let Some(layout) = laid_out("ab\n\ncd") else {
            return;
        };
        assert_eq!(layout.lines().len(), 3);
        assert_eq!(layout.lines()[2].range, 4..6);
        let (first, third) = (layout.caret_rect(0), layout.caret_rect(4));
        assert!(third.y > first.y);
        assert_eq!(layout.hit_test((5000.0, 10_000.0)), 6);
        let across = layout.selection_rects(1..5);
        assert_eq!(across.len(), 2, "the empty line paints nothing: {across:?}");
    }

    #[test]
    fn a_combining_mark_is_not_a_caret_stop() {
        // "e" + combining acute shapes as one cluster of 3 bytes.
        let Some(layout) = laid_out("e\u{301}x") else {
            return;
        };
        assert_eq!(layout.caret_rect(1).x, layout.caret_rect(0).x);
        assert!(layout.caret_rect(3).x > layout.caret_rect(0).x);
    }

    #[test]
    fn right_to_left_text_runs_leftward() {
        let Some(layout) = laid_out("\u{5d0}\u{5d1}\u{5d2}") else {
            return;
        };
        let (start, end) = (layout.caret_rect(0).x, layout.caret_rect(6).x);
        assert!(start > end, "logical start is on the right: {start} {end}");
    }

    const WRAP_TEXT: &str = "alpha beta gamma delta epsilon zeta eta theta";

    /// Wrap [`WRAP_TEXT`] at half its natural width. `None` on a machine
    /// with no adapter or font.
    fn wrapped() -> Option<(TextLayout, TextLayout, f32)> {
        let mut scene = scene()?;
        let layer = scene.layer();
        let font = Font::Named("sans-serif".into());
        let params = FontParameters::new(20.0);
        let natural = layer.layout_text(WRAP_TEXT, &font, &params);
        if natural.size().0 <= 0.0 {
            return None;
        }
        let max = natural.size().0 / 2.0;
        let wrapped = layer.layout_wrapped_text(WRAP_TEXT, max, &font, &params);
        let size = layer.get_wrapped_text_size(WRAP_TEXT, max, &font, &params);
        assert_eq!(size, wrapped.size());
        Some((natural, wrapped, max))
    }

    #[test]
    fn wrapping_breaks_a_long_line_within_the_width() {
        let Some((natural, wrapped, max)) = wrapped() else {
            return;
        };
        let lines = wrapped.lines();
        assert!(lines.len() >= 2, "{} lines", lines.len());
        assert!(lines.iter().all(|l| l.width <= max + 0.5));
        assert!(wrapped.size().1 > natural.size().1);
        // Lines tile the text and stack downwards.
        assert_eq!(lines[0].range.start, 0);
        assert_eq!(lines.last().unwrap().range.end, WRAP_TEXT.len());
        for pair in lines.windows(2) {
            assert_eq!(pair[0].range.end, pair[1].range.start);
            assert!(pair[1].top > pair[0].top);
        }
    }

    #[test]
    fn carets_and_hit_tests_follow_wrapped_lines() {
        let Some((_, wrapped, _)) = wrapped() else {
            return;
        };
        let second = wrapped.lines()[1].clone();
        // A wrap boundary is the start of the next line.
        let at_wrap = wrapped.caret_rect(second.range.start);
        assert_eq!(at_wrap.y, second.top);
        assert_eq!(at_wrap.x, 0.0);
        for byte in [second.range.start + 1, second.range.end - 1] {
            let rect = wrapped.caret_rect(byte);
            assert_eq!(rect.y, second.top);
            let y = rect.y + rect.height / 2.0;
            assert_eq!(wrapped.hit_test((rect.x, y)), byte, "{rect:?} {second:?}");
        }
        // A click far right of a wrapped line stays on it.
        let y = second.top + second.height / 2.0;
        let end = wrapped.hit_test((5000.0, y));
        assert!(
            second.range.contains(&end),
            "{end} not in {:?}",
            second.range
        );
        assert_eq!(wrapped.hit_test((5000.0, 10_000.0)), WRAP_TEXT.len());
    }

    #[test]
    fn a_selection_across_a_wrap_has_a_rect_per_line() {
        let Some((_, wrapped, _)) = wrapped() else {
            return;
        };
        let (a, b) = (wrapped.lines()[0].range.start, wrapped.lines()[1].range.end);
        let rects = wrapped.selection_rects(a + 1..b - 1);
        assert_eq!(rects.len(), 2, "{rects:?}");
        assert!(rects[1].y > rects[0].y);
    }

    #[test]
    fn wrapped_text_draws_on_every_line() {
        let Some(mut scene) = scene() else { return };
        let layer = scene.layer();
        let font = Font::Named("sans-serif".into());
        let params = FontParameters::new(10.0);
        let text = "MMM MMM MMM";
        let natural = layer.layout_text(text, &font, &params);
        if natural.size().0 <= 0.0 {
            return;
        }
        let max = natural.size().0 / 2.0;
        let wrapped = layer.layout_wrapped_text(text, max, &font, &params);
        assert!(wrapped.lines().len() >= 3);
        layer.draw_wrapped_text(
            text,
            (0.0, 0.0),
            max,
            Color::rgb(255, 255, 255),
            Alignment::default(),
            font,
            params,
        );
        scene.frame(1.0);
        let mut inked_rows = 0;
        for line in wrapped.lines() {
            let rows = (line.top as u32)..((line.top + line.height) as u32);
            let inked = rows
                .clone()
                .any(|y| (0..(max as u32 + 1)).any(|x| scene.pixel(x, y)[0] > 128));
            inked_rows += usize::from(inked);
        }
        assert_eq!(inked_rows, wrapped.lines().len());
    }
}

mod painter_order {
    use super::*;
    use crate::renderer::{Alignment, Font, FontParameters, Pixels};

    fn text(layer: &super::super::Layer, at: (f32, f32), size: f32) {
        layer.draw_text(
            "MMMM",
            at,
            Color::rgb(255, 255, 255),
            Alignment::default(),
            Font::Named("sans-serif".into()),
            FontParameters::new(size),
        );
    }

    #[test]
    fn an_image_then_a_covering_rect_shows_the_rect() {
        let Some(mut scene) = scene() else { return };
        let layer = scene.layer();
        layer.draw_image(
            Pixels::new(1, 1, vec![255; 4]),
            (0.0, 0.0),
            (20.0, 20.0),
            Color::rgb(255, 255, 255),
        );
        layer.draw_rectangle(
            (0.0, 0.0),
            (20.0, 20.0),
            Color::rgb(0, 0, 255),
            Rounding::NONE,
        );
        scene.frame(1.0);
        assert_near(scene.pixel(4, 4), [0, 0, 255, 255], 1);
    }

    #[test]
    fn a_rect_then_an_image_shows_the_image() {
        let Some(mut scene) = scene() else { return };
        let layer = scene.layer();
        layer.draw_rectangle(
            (0.0, 0.0),
            (20.0, 20.0),
            Color::rgb(0, 0, 255),
            Rounding::NONE,
        );
        layer.draw_image(
            Pixels::new(1, 1, vec![255; 4]),
            (0.0, 0.0),
            (20.0, 20.0),
            Color::rgb(255, 255, 255),
        );
        scene.frame(1.0);
        assert_near(scene.pixel(4, 4), [255, 255, 255, 255], 1);
    }

    /// First pixel inside the glyph run that is clearly inked, if any.
    fn inked(scene: &Scene) -> Option<(u32, u32)> {
        (0..40u32)
            .flat_map(|y| (0..64u32).map(move |x| (x, y)))
            .find(|&(x, y)| scene.pixel(x, y)[0] > 200)
    }

    #[test]
    fn text_then_a_covering_rect_hides_the_text() {
        let Some(mut scene) = scene() else { return };
        let layer = scene.layer();
        text(&layer, (0.0, 0.0), 30.0);
        scene.frame(1.0);
        let Some((x, y)) = inked(&scene) else { return };

        layer.clear();
        text(&layer, (0.0, 0.0), 30.0);
        layer.draw_rectangle(
            (0.0, 0.0),
            (64.0, 64.0),
            Color::rgb(0, 0, 255),
            Rounding::NONE,
        );
        scene.frame(1.0);
        assert_near(scene.pixel(x, y), [0, 0, 255, 255], 1);
    }

    #[test]
    fn a_rect_text_rect_sandwich_keeps_the_text_between() {
        let Some(mut scene) = scene() else { return };
        let layer = scene.layer();
        text(&layer, (0.0, 0.0), 30.0);
        scene.frame(1.0);
        let Some((x, y)) = inked(&scene) else { return };

        layer.clear();
        layer.draw_rectangle(
            (0.0, 0.0),
            (64.0, 64.0),
            Color::rgb(255, 0, 0),
            Rounding::NONE,
        );
        text(&layer, (0.0, 0.0), 30.0);
        layer.draw_rectangle(
            (60.0, 60.0),
            (4.0, 4.0),
            Color::rgb(0, 0, 255),
            Rounding::NONE,
        );
        scene.frame(1.0);
        assert_near(scene.pixel(x, y), [255, 255, 255, 255], 60);
        assert_near(scene.pixel(62, 62), [0, 0, 255, 255], 1);
        assert_near(scene.pixel(1, 63), [255, 0, 0, 255], 1);
    }

    #[test]
    fn two_text_layers_in_one_frame_both_draw() {
        let Some(mut scene) = scene() else { return };
        let first = scene.layer();
        text(&first, (0.0, 0.0), 30.0);
        scene.frame(1.0);
        let Some((x, y)) = inked(&scene) else { return };

        let second = scene.layer();
        text(&second, (0.0, 30.0), 30.0);
        first.clear();
        text(&first, (0.0, 0.0), 30.0);
        scene.frame(1.0);
        assert!(scene.pixel(x, y)[0] > 200, "first layer text survived");
        assert!(
            (30..64u32)
                .flat_map(|y| (0..64u32).map(move |x| (x, y)))
                .any(|(x, y)| scene.pixel(x, y)[0] > 200),
            "second layer text drew"
        );
    }

    #[test]
    fn an_atlas_reset_mid_prepare_keeps_earlier_text() {
        let Some(mut scene) = scene() else { return };
        let layer = scene.layer();
        // Two text runs separated by a shape: two batches in one layer.
        text(&layer, (0.0, 0.0), 30.0);
        layer.draw_rectangle(
            (60.0, 60.0),
            (2.0, 2.0),
            Color::rgb(0, 0, 255),
            Rounding::NONE,
        );
        text(&layer, (0.0, 32.0), 30.0);
        scene.frame(1.0);
        let Some((x, y)) = inked(&scene) else { return };

        // Force the next prepare to reset the shared atlas partway through.
        layer.clear();
        scene.text().set_glyph_ids_in_use_for_test(62_000);
        text(&layer, (0.0, 0.0), 30.0);
        layer.draw_rectangle(
            (60.0, 60.0),
            (2.0, 2.0),
            Color::rgb(0, 0, 255),
            Rounding::NONE,
        );
        text(&layer, (0.0, 32.0), 31.0);
        scene.frame(1.0);
        assert!(scene.pixel(x, y)[0] > 100, "first batch survived a reset");
    }

    #[test]
    fn an_unchanged_text_batch_is_not_prepared_again() {
        let Some(mut scene) = scene() else { return };
        let layer = scene.layer();
        text(&layer, (0.0, 0.0), 30.0);
        scene.frame(1.0);
        let prepared = layer.0.borrow().text_batch_states_for_test();
        assert_eq!(prepared.len(), 1);
        scene.frame(1.0);
        assert_eq!(layer.0.borrow().text_batch_states_for_test(), prepared);
        assert_eq!(layer.0.borrow().geometry_rebuilds, 1);
    }
}

#[test]
fn a_clean_direct_layer_does_no_cpu_work_and_owns_no_target() {
    let Some(mut scene) = scene() else { return };
    let layer = scene.layer();
    layer.draw_rectangle(
        (0.0, 0.0),
        (8.0, 8.0),
        Color::rgb(255, 0, 0),
        Rounding::NONE,
    );
    scene.frame(1.0);
    scene.frame(1.0);
    scene.frame(1.0);
    let inner = layer.0.borrow();
    assert_eq!(inner.geometry_rebuilds, 1);
    assert_eq!(
        inner.content_passes, 0,
        "direct layers have no content pass"
    );
    assert_eq!(inner.texture_size_for_test(), (1, 1));
    drop(inner);
    assert_near(scene.pixel(4, 4), [255, 0, 0, 255], 1);

    layer.clear();
    layer.clear();
    scene.frame(1.0);
    assert_near(scene.pixel(4, 4), [0, 0, 0, 255], 1);
    assert_eq!(scene.stats().rebuilt_layers, 1);
    layer.clear();
    scene.frame(1.0);
    assert_eq!(scene.stats().rebuilt_layers, 0);
}

#[test]
fn a_direct_layer_follows_a_dpi_change_with_one_rebuild() {
    let Some(mut scene) = scene() else { return };
    let layer = scene.layer();
    layer.draw_rectangle(
        (0.0, 0.0),
        (8.0, 8.0),
        Color::rgb(255, 0, 0),
        Rounding::NONE,
    );
    scene.frame(1.0);
    scene.frame(2.0);
    scene.frame(2.0);
    assert_eq!(layer.0.borrow().geometry_rebuilds, 2);
    assert_near(scene.pixel(12, 4), [255, 0, 0, 255], 1);
}

#[test]
fn a_layer_with_an_effect_becomes_a_group_and_back() {
    let Some(mut scene) = scene() else { return };
    let layer = scene.layer();
    layer.draw_rectangle(
        (0.0, 0.0),
        (8.0, 8.0),
        Color::rgb(255, 0, 0),
        Rounding::NONE,
    );
    layer.set_effect(Some(ShaderEffect::ColorMatrix(ColorMatrix::invert())));
    scene.frame(1.0);
    assert_eq!(layer.0.borrow().texture_size_for_test(), (64, 64));
    assert_near(scene.pixel(4, 4), [0, 255, 255, 255], 1);

    layer.set_effect(None);
    scene.frame(1.0);
    assert_eq!(layer.0.borrow().texture_size_for_test(), (1, 1));
    assert_near(scene.pixel(4, 4), [255, 0, 0, 255], 1);
}

#[test]
fn groups_and_direct_layers_keep_their_z_order() {
    let Some(mut scene) = scene() else { return };
    let bottom = scene.layer();
    let middle = scene.layer();
    let top = scene.layer();
    for (layer, color) in [
        (&bottom, Color::rgb(255, 0, 0)),
        (&middle, Color::rgb(0, 255, 0)),
        (&top, Color::rgb(0, 0, 255)),
    ] {
        layer.draw_rectangle((0.0, 0.0), (20.0, 20.0), color, Rounding::NONE);
    }
    // The middle layer is a cached group; the others draw directly.
    middle.set_cache_policy(super::CachePolicy::Always);
    scene.frame(1.0);
    assert_near(scene.pixel(4, 4), [0, 0, 255, 255], 1);
    top.clear();
    scene.frame(1.0);
    assert_near(scene.pixel(4, 4), [0, 255, 0, 255], 1);
}

#[test]
fn a_blurred_layer_is_clipped_after_the_blur() {
    let Some(mut scene) = scene() else { return };
    let layer = scene.layer();
    layer.draw_rectangle(
        (0.0, 0.0),
        (64.0, 64.0),
        Color::rgb(255, 255, 255),
        Rounding::NONE,
    );
    layer.set_effect(Some(ShaderEffect::Blur { radius: 4.0 }));
    layer
        .set_clip(Some(ClipShape::Circle {
            center: (32.0, 32.0),
            radius: 10.0,
        }))
        .unwrap();
    scene.frame(1.0);
    assert_near(scene.pixel(32, 32), [255, 255, 255, 255], 2);
    assert_near(scene.pixel(32, 50), [0, 0, 0, 255], 0);
}

#[test]
fn twelve_plain_layers_cost_no_surface_sized_textures() {
    let Some(mut scene) = scene() else { return };
    let layers: Vec<_> = (0..12).map(|_| scene.layer()).collect();
    for (i, layer) in layers.iter().enumerate() {
        layer.draw_rectangle(
            (i as f32, 0.0),
            (4.0, 4.0),
            Color::rgb(255, 255, 255),
            Rounding::NONE,
        );
    }
    scene.frame(1.0);
    let stats = scene.stats();
    assert_eq!(
        (stats.layers, stats.direct_layers, stats.group_layers),
        (12, 12, 0)
    );
    // Twelve 1x1 placeholders, nothing surface-sized.
    assert_eq!(stats.bytes.group_textures, 12 * 4);
    assert_eq!(stats.bytes.effect_textures, 0);
    assert!(stats.bytes.msaa_color >= 64 * 64 * 4 * 4, "{stats:?}");
    assert_eq!(stats.bytes.msaa_stencil * 4, stats.bytes.msaa_color);
    // The old design: twelve 64x64 RGBA textures on top of the shared MSAA.
    assert!(stats.bytes.total() < stats.bytes.msaa_color + 12 * 64 * 64 * 4);
}

#[test]
fn stats_report_groups_passes_and_rebuilds() {
    let Some(mut scene) = scene() else { return };
    let plain = scene.layer();
    let cached = scene.layer();
    for layer in [&plain, &cached] {
        layer.draw_rectangle(
            (0.0, 0.0),
            (4.0, 4.0),
            Color::rgb(255, 255, 255),
            Rounding::NONE,
        );
    }
    cached.set_effect(Some(ShaderEffect::Blur { radius: 2.0 }));
    scene.frame(1.0);
    let first = scene.stats();
    assert_eq!((first.direct_layers, first.group_layers), (1, 1));
    assert_eq!(first.rebuilt_layers, 2);
    assert_eq!(
        (first.group_content_passes, first.group_effect_passes),
        (1, 1)
    );
    assert_eq!(
        first.bytes.effect_textures,
        64 * 64 * 4 * 2,
        "blur: output + ping"
    );

    scene.frame(1.0);
    let clean = scene.stats();
    assert_eq!(clean.rebuilt_layers, 0);
    assert_eq!(
        (clean.group_content_passes, clean.group_effect_passes),
        (0, 0)
    );
}

mod slant {
    use super::*;
    use crate::renderer::{Alignment, Font, FontParameters};

    /// Mean x of inked pixels within rows `rows` of the 64x64 target.
    fn ink_center(scene: &Scene, rows: std::ops::Range<u32>) -> Option<f32> {
        let (mut weighted, mut total) = (0.0f32, 0.0f32);
        for y in rows {
            for x in 0..64 {
                let v = scene.pixel(x, y)[0] as f32 / 255.0;
                weighted += v * x as f32;
                total += v;
            }
        }
        (total > 0.5).then(|| weighted / total)
    }

    fn draw(layer: &super::super::Layer, slant: f32) {
        layer.draw_text(
            "l",
            (20.0, 4.0),
            Color::rgb(255, 255, 255),
            Alignment::default(),
            Font::Named("sans-serif".into()),
            FontParameters {
                slant,
                ..FontParameters::new(48.0)
            },
        );
    }

    #[test]
    fn slant_shears_upper_parts_to_the_right() {
        let Some(mut scene) = scene() else { return };
        let layer = scene.layer();
        draw(&layer, 0.0);
        scene.frame(1.0);
        let (Some(top), Some(bottom)) = (ink_center(&scene, 6..18), ink_center(&scene, 34..46))
        else {
            return;
        };
        let upright_lean = top - bottom;

        layer.clear();
        draw(&layer, 0.35);
        scene.frame(1.0);
        let (Some(top), Some(bottom)) = (ink_center(&scene, 6..18), ink_center(&scene, 34..46))
        else {
            return;
        };
        let slanted_lean = top - bottom;
        assert!(
            slanted_lean > upright_lean + 3.0,
            "upright {upright_lean}, slanted {slanted_lean}"
        );
    }

    #[test]
    fn a_slant_only_change_redraws() {
        let Some(mut scene) = scene() else { return };
        let layer = scene.layer();
        draw(&layer, 0.0);
        scene.frame(1.0);
        let before: Vec<[u8; 4]> = (0..64).map(|x| scene.pixel(x, 8)).collect();
        if before.iter().all(|p| p[0] < 20) {
            return;
        }
        layer.clear();
        draw(&layer, 0.5);
        scene.frame(1.0);
        let after: Vec<[u8; 4]> = (0..64).map(|x| scene.pixel(x, 8)).collect();
        assert_ne!(before, after, "slant is part of the draw hash");
    }
}

/// `crate::layout` through the real `Layer`: measurement, wrapping, paint
/// and clipping against actual pixels.
mod layout_paint {
    use super::*;
    use crate::layout::{Layout, Overflow, Paint, Rect, Style, Text, px};
    use crate::renderer::{Font, FontParameters};

    const WHITE: Color = Color::rgb(255, 255, 255);

    #[test]
    fn backgrounds_land_on_the_solved_rects_and_hidden_overflow_is_clipped() {
        let Some(mut scene) = Scene::new((200, 120)) else {
            return;
        };
        let layer = scene.layer();
        let mut ui = Layout::new();
        let panel = ui.add(
            ui.root(),
            Style::new()
                .size(60.0, 40.0)
                .margin(10.0)
                .overflow(Overflow::Hidden),
        );
        ui.set_paint(panel, Some(Paint::background(Color::rgb(0, 0, 200))));
        // Taller than the panel: the part below must be cut off.
        let spill = ui.add(panel, Style::new().size(60.0, 100.0).shrink(0.0));
        ui.set_paint(spill, Some(Paint::background(Color::rgb(0, 200, 0))));
        ui.compute(Rect::new(0.0, 0.0, 200.0, 120.0), &layer);
        assert_eq!(ui.rect(panel), Rect::new(10.0, 10.0, 60.0, 40.0));
        layer.clear();
        ui.paint(&layer);
        scene.frame(1.0);
        assert_near(scene.pixel(40, 30), [0, 200, 0, 255], 2); // inside
        assert_near(scene.pixel(40, 70), [0, 0, 0, 255], 0); // spill clipped
        assert_near(scene.pixel(5, 30), [0, 0, 0, 255], 0); // outside left
    }

    #[test]
    fn a_border_is_a_ring_over_a_background_that_fills_the_whole_box() {
        for radius in [0.0, 8.0] {
            let Some(mut scene) = Scene::new((100, 100)) else {
                return;
            };
            let layer = scene.layer();
            let mut ui = Layout::new();
            let boxed = ui.add(ui.root(), Style::new().size(60.0, 60.0).margin(10.0));
            ui.set_paint(
                boxed,
                Some(
                    Paint::background(Color::rgb(0, 0, 200))
                        .radius(radius)
                        .border(4.0, Color::rgb(200, 0, 0)),
                ),
            );
            ui.compute(Rect::new(0.0, 0.0, 100.0, 100.0), &layer);
            layer.clear();
            ui.paint(&layer);
            scene.frame(1.0);
            assert_near(scene.pixel(40, 40), [0, 0, 200, 255], 2); // interior: background
            assert_near(scene.pixel(40, 12), [200, 0, 0, 255], 2); // top border band
            assert_near(scene.pixel(12, 40), [200, 0, 0, 255], 2); // left border band
            assert_near(scene.pixel(5, 40), [0, 0, 0, 255], 0); // outside
        }
    }

    #[test]
    fn wrapped_text_is_measured_painted_and_stays_inside_its_box() {
        let Some(mut scene) = Scene::new((200, 160)) else {
            return;
        };
        let layer = scene.layer();
        let font = Font::Named("sans-serif".into());
        let params = FontParameters::new(14.0);
        if layer.get_text_size("M", &font, &params).0 <= 0.0 {
            return; // no usable font on this machine
        }
        let sentence = "alpha beta gamma delta epsilon zeta eta theta";
        let mut ui = Layout::new();
        let column = ui.add(ui.root(), Style::new().width(px(90.0)).padding(4.0));
        let paragraph = ui.add_text(
            column,
            Style::new(),
            Text::new(sentence, font.clone(), params, WHITE),
        );
        ui.compute(Rect::new(0.0, 0.0, 200.0, 160.0), &layer);

        // The leaf is as tall as the renderer says the wrapped text is.
        let rect = ui.rect(paragraph);
        let (_, wrapped_height) = layer.get_wrapped_text_size(sentence, rect.width, &font, &params);
        let (_, one_line) = layer.get_text_size(sentence, &font, &params);
        assert!(wrapped_height > one_line * 1.5, "it should have wrapped");
        assert!(
            (rect.height - wrapped_height).abs() <= 1.0,
            "{rect:?} vs {wrapped_height}"
        );
        assert_eq!(rect.width, 82.0, "column 90 minus 4px padding each side");

        layer.clear();
        ui.paint(&layer);
        scene.frame(1.0);
        let inked = |x0: u32, x1: u32, y0: u32, y1: u32| {
            (y0..y1).any(|y| (x0..x1).any(|x| scene.pixel(x, y)[0] > 128))
        };
        let (left, top) = (rect.x as u32, rect.y as u32);
        let bottom = (rect.y + rect.height) as u32;
        // Every line has ink...
        for line in 0..(wrapped_height / one_line).round() as u32 {
            let y = top + (line as f32 * one_line) as u32;
            assert!(
                inked(left, left + rect.width as u32, y, y + one_line as u32),
                "line {line} is blank"
            );
        }
        // ...none leaks past the box's right edge or below its bottom.
        assert!(
            !inked(left + rect.width as u32 + 2, 200, 0, 160),
            "ink right of the box"
        );
        assert!(!inked(0, 200, bottom + 2, 160), "ink below the box");
    }
}

#[test]
#[ignore = "explicit backdrop GPU gate"]
fn cropped_backdrop_filters_only_its_surface_and_reuses_unchanged_regions() {
    use super::BackdropOptions;
    let mut scene = Scene::new((128, 64)).expect("GPU required for backdrop gate");
    let source = scene.layer();
    let backdrop = scene.backdrop(&source);
    let paint = |outside: bool, inside: bool| {
        source.clear();
        source.draw_rectangle(
            (0., 0.),
            (128., 64.),
            Color::rgb(16, 16, 16),
            Rounding::NONE,
        );
        source.draw_rectangle(
            (40., 0.),
            (4., 64.),
            if inside {
                Color::rgb(255, 0, 0)
            } else {
                Color::rgb(255, 255, 255)
            },
            Rounding::NONE,
        );
        if outside {
            source.draw_rectangle((120., 0.), (8., 64.), Color::rgb(0, 255, 0), Rounding::NONE);
        }
    };
    paint(false, false);
    assert!(backdrop.set(BackdropOptions {
        bounds: [32., 16., 48., 32.],
        radius: 16.,
        maximum_radius: 16.,
        ..Default::default()
    }));
    scene.frame(1.);
    let blurred = scene.pixel(36, 32);
    assert!(
        blurred[0] > 16 && blurred[0] < 200,
        "blurred pixel {blurred:?}"
    );
    assert_near(scene.pixel(24, 32), [16, 16, 16, 255], 1);
    assert_eq!(backdrop.stats().updates, 1);
    paint(true, false);
    scene.frame(1.);
    assert_eq!(
        backdrop.stats().updates,
        1,
        "outside damage must not refresh the crop"
    );
    assert_eq!(scene.stats().group_effect_passes, 0);
    assert_near(scene.pixel(124, 32), [0, 255, 0, 255], 1);
    paint(true, true);
    scene.frame(1.);
    assert_eq!(backdrop.stats().updates, 2);
    assert!(scene.pixel(36, 32)[0] > scene.pixel(36, 32)[1]);
    let bytes = backdrop.stats().texture_bytes;
    assert!(
        bytes < 128 * 64 * 8,
        "only the reduced crop is allocated: {bytes}"
    );
    backdrop.clear();
    scene.frame(1.);
    assert_eq!(scene.stats().group_layers, 0);
    assert_eq!(scene.stats().bytes.effect_textures, 0);
}
#[test]
#[ignore = "explicit presentation GPU gate"]
fn presentation_transforms_visuals_and_fades_premultiplied_content_once() {
    use super::Presentation;
    let mut scene = Scene::new((64, 64)).expect("GPU required for presentation gate");
    let layer = scene.layer();
    layer.draw_rectangle((8., 8.), (16., 16.), Color::rgb(255, 0, 0), Rounding::NONE);
    layer.set_presentation(Presentation {
        scale: 0.5,
        anchor: (8., 8.),
        offset: (16., 0.),
        opacity: 0.5,
        ..Default::default()
    });
    scene.frame(1.);
    assert_near(scene.pixel(28, 12), [188, 0, 0, 255], 2);
    assert_near(scene.pixel(12, 12), [0, 0, 0, 255], 1);
    layer.set_presentation(Presentation::default());
    scene.frame(1.);
    assert_near(scene.pixel(12, 12), [255, 0, 0, 255], 1);
    assert_eq!(scene.stats().group_layers, 0);
}
#[test]
#[ignore = "explicit procedural material GPU gate"]
fn procedural_surface_respects_clip_dpi_and_alpha() {
    let mut scene = Scene::new((64, 64)).expect("GPU required for material gate");
    let layer = scene.layer();
    let shader = layer
        .create_surface_shader(
            "fn shade(uv:vec2<f32>,p:vec2<f32>)->vec4<f32>{return quad.data[0];}",
            1,
        )
        .expect("shader");
    layer
        .with_clip(
            ClipShape::Rectangle {
                top_left: (4., 4.),
                size: (8., 16.),
                rounding: Rounding::NONE,
            },
            |l| {
                l.draw_surface(
                    &shader,
                    (4., 4.),
                    (16., 16.),
                    vec![[0.5, 0., 0., 0.5]].into(),
                )
                .unwrap();
            },
        )
        .unwrap();
    scene.frame(1.);
    assert_near(scene.pixel(8, 8), [188, 0, 0, 255], 2);
    assert_near(scene.pixel(16, 8), [0, 0, 0, 255], 1);
    scene.frame(1.5);
    assert_near(scene.pixel(12, 12), [188, 0, 0, 255], 2);
    assert_near(scene.pixel(20, 12), [0, 0, 0, 255], 1);
}

#[test]
#[ignore = "explicit animated paint clip GPU gate"]
fn paint_only_clip_preserves_logical_click_targets() {
    use crate::ui::{self, prelude::*};
    use std::time::Duration;
    let mut scene = Scene::new((64, 64)).expect("GPU required for paint-clip gate");
    let layer = scene.layer();
    let mut ui = ui::Ui::new();
    let root = ui::div()
        .id("button")
        .w(40.)
        .h(20.)
        .bg(Color::rgb(255, 0, 0))
        .paint_clip(ui::Bounds::new(0., 0., 10., 20.))
        .on_click(|_, _, _| {});
    ui.draw(
        root,
        ui::Bounds::new(0., 0., 64., 64.),
        ui::TextStyle::default(),
        &layer,
        Duration::ZERO,
    );
    scene.frame(1.);
    assert_near(scene.pixel(5, 5), [255, 0, 0, 255], 1);
    assert_near(scene.pixel(30, 5), [0, 0, 0, 255], 1);
    ui.pointer_move(Some((30., 5.)), Duration::ZERO);
    ui.pointer_down(Duration::ZERO);
    ui.pointer_up(Duration::from_millis(16));
    assert!(ui.responses().any(|r| r.event == ui::Event::Click));
    assert_eq!(ui.bounds("button").unwrap().width, 40.);
}
#[test]
#[ignore = "explicit backdrop resource budget GPU gate"]
fn backdrop_quota_budget_and_cleanup_are_bounded() {
    use super::BackdropOptions;
    let mut scene = Scene::new((64, 64)).expect("GPU required for backdrop-budget gate");
    let source = scene.layer();
    source.draw_rectangle(
        (0., 0.),
        (64., 64.),
        Color::rgb(100, 100, 100),
        Rounding::NONE,
    );
    let a = scene.backdrop(&source);
    let b = scene.backdrop(&source);
    let c = scene.backdrop(&source);
    let options = BackdropOptions {
        bounds: [8., 8., 24., 24.],
        radius: 16.,
        maximum_radius: 16.,
        ..Default::default()
    };
    assert!(a.set(options));
    assert!(b.set(options));
    assert!(!c.set(options));
    scene.frame(1.);
    assert!(a.stats().active && b.stats().active);
    a.clear();
    assert!(c.set(options));
    c.clear();
    a.clear();
    assert!(a.set(BackdropOptions {
        maximum_bytes: 32,
        ..options
    }));
    scene.frame(1.);
    assert!(a.stats().budget_fallback);
    assert_eq!(a.stats().texture_bytes, 0);
    assert!(!a.set(options));
    a.clear();
    assert!(a.set(options));
    scene.frame(1.);
    assert!(a.stats().active);
    a.clear();
    b.clear();
    c.clear();
    scene.frame(1.);
    assert_eq!(scene.stats().group_layers, 0);
    assert_eq!(scene.stats().bytes.effect_textures, 0);
}

#[test]
#[ignore = "explicit reusable paint-list GPU gate"]
fn recorded_paint_replays_translated_clipped_and_faded_without_a_group_texture() {
    let mut scene = Scene::new((96, 64)).expect("GPU required");
    let layer = scene.layer();
    let shader = layer
        .create_surface_shader(
            "fn shade(uv:vec2<f32>,position:vec2<f32>)->vec4<f32>{return vec4<f32>(0.,1.,0.,1.);}",
            1,
        )
        .unwrap();
    let (_, paint) = layer.capture(|l| {
        l.with_clip(
            ClipShape::Rectangle {
                top_left: (0., 0.),
                size: (24., 20.),
                rounding: Rounding::NONE,
            },
            |l| {
                l.draw_rectangle((0., 0.), (16., 20.), Color::rgb(255, 0, 0), Rounding::NONE);
                l.draw_surface(&shader, (16., 0.), (16., 20.), vec![[0.; 4]].into())
                    .unwrap();
            },
        )
        .unwrap();
    });
    layer.replay(&paint, (32., 8.), 0.5).unwrap();
    let retained = layer
        .with_clip(
            ClipShape::Rectangle {
                top_left: (0., 32.),
                size: (8., 12.),
                rounding: Rounding::NONE,
            },
            |layer| {
                layer.retain_paint(|layer| {
                    layer.draw_rectangle(
                        (0., 32.),
                        (16., 12.),
                        Color::rgb(0, 0, 255),
                        Rounding::NONE,
                    );
                })
            },
        )
        .unwrap();
    layer.replay(&retained, (32., 0.), 1.).unwrap();
    scene.frame(1.);
    assert_near(scene.pixel(36, 12), [188, 0, 0, 255], 2);
    assert_near(scene.pixel(52, 12), [0, 188, 0, 255], 2);
    assert_near(scene.pixel(60, 12), [0, 0, 0, 255], 1);
    assert_near(scene.pixel(4, 4), [0, 0, 0, 255], 1);
    assert_near(scene.pixel(4, 36), [0, 0, 255, 255], 1);
    assert_near(scene.pixel(12, 36), [0, 0, 0, 255], 1);
    assert_near(scene.pixel(44, 36), [0, 0, 255, 255], 1);
    assert_eq!(scene.stats().group_layers, 0);
}

#[test]
#[ignore = "explicit fixed-cell batched text GPU gate"]
fn batched_cell_rows_match_individual_reference_positions_at_fractional_dpi() {
    use super::{Alignment, Font, FontParameters, TextSpan};
    for dpi in [1., 1.25, 1.5] {
        let mut scene = Scene::new((384, 192)).expect("GPU required");
        let layer = scene.layer();
        let font = Font::Named("monospace".into());
        let params = FontParameters::new(14.);
        let ink = Color::rgb(220, 230, 240);
        let width = layer.get_text_size("M", &font, &params).0;
        let spans = ["AB", "日", "e\u{301}", "CD"]
            .map(|s| TextSpan::new(s, font.clone(), params, ink.clone()));
        layer
            .draw_cell_text(&spans, &[0, 2, 4, 5], width, (8., 8.))
            .unwrap();
        for (column, text) in [
            (0, "A"),
            (1, "B"),
            (2, "日"),
            (4, "e\u{301}"),
            (5, "C"),
            (6, "D"),
        ] {
            layer.draw_text(
                text,
                (8. + column as f32 * width, 48.),
                ink.clone(),
                Alignment::TOP_LEFT,
                font.clone(),
                params,
            );
        }
        scene.frame(dpi);
        let pixels = scene.pixels();
        let pixel = |x: u32, y: u32| -> [u8; 4] {
            pixels[((y * 384 + x) * 4) as usize..((y * 384 + x) * 4 + 4) as usize]
                .try_into()
                .unwrap()
        };
        let offset = (40. * dpi) as u32;
        let mut lit = 0;
        for y in 0..(36. * dpi) as u32 {
            for x in 0..(100. * dpi) as u32 {
                let a = pixel(x, y);
                let b = pixel(x, y + offset);
                if a[0] > 0 {
                    lit += 1;
                }
                assert!(
                    (0..4).all(|i| a[i].abs_diff(b[i]) <= 2),
                    "dpi={dpi} x={x} y={y} width={width}: {a:?} vs {b:?}"
                );
            }
        }
        assert!(lit > 100, "row must contain real rasterized glyphs");
        // Colours change on the same shaped-buffer cache entry. Both the
        // fixed-cell and ordinary rich-text paths must use the current ink.
        layer.clear();
        let green = spans.map(|mut s| {
            s.color = Color::rgb(0, 255, 0);
            s
        });
        layer
            .draw_cell_text(&green, &[0, 2, 4, 5], width, (8., 8.))
            .unwrap();
        layer.draw_styled_text(&green, (8., 48.), Alignment::TOP_LEFT);
        scene.frame(dpi);
        let image = scene.pixels();
        let mut coloured = 0;
        for pixel in image.as_chunks::<4>().0 {
            assert_eq!(pixel[0], 0);
            assert_eq!(pixel[2], 0);
            coloured += usize::from(pixel[1] > 0);
        }
        assert!(coloured > 200);
    }
}

#[test]
#[ignore = "explicit paint-offset hit-geometry GPU gate"]
fn paint_offset_keeps_input_at_the_target_geometry() {
    use crate::ui::{self, prelude::*};
    use std::time::Duration;
    let mut scene = Scene::new((96, 64)).expect("GPU required");
    let layer = scene.layer();
    let mut ui = ui::Ui::new();
    ui.draw(
        ui::div()
            .id("target")
            .w(20.)
            .h(20.)
            .paint_offset(32., 8.)
            .bg(Color::rgb(255, 0, 0))
            .on_click(|_, _, _| {}),
        ui::Bounds::new(0., 0., 96., 64.),
        ui::TextStyle::default(),
        &layer,
        Duration::ZERO,
    );
    scene.frame(1.);
    assert_near(scene.pixel(36, 12), [255, 0, 0, 255], 1);
    assert_near(scene.pixel(4, 4), [0, 0, 0, 255], 1);
    ui.pointer_move(Some((4., 4.)), Duration::ZERO);
    ui.pointer_down(Duration::ZERO);
    ui.pointer_up(Duration::from_millis(16));
    assert!(ui.responses().any(|r| r.event == ui::Event::Click));
    assert_eq!(ui.bounds("target").unwrap().x, 0.);
}
